//! Execution of the universal `ZoneOp` pipeline (`Source -> Select -> Move -> Bind/Tag`).

use crate::{
    characteristics::{KeywordAbility, PowerToughnessCounters},
    effects::StackPayload,
    effects::{
        CounterKind, EffectDecision, EffectError, EffectWindow, LinkedReturnOrigin,
        PendingZoneOpReplacement,
        progress_rules::{RuleStepContext, StepOutcome},
        zone_replacement,
    },
    object_identity::{GameObject, ObjectDestination, ObjectId, ObjectZone},
    occurrence::{EventCause, RulesOccurrence, ZoneOccurrence, ZoneReason},
    priority::SeatId,
    program::{
        BodyTarget, DelayedReturnTiming, ExecutableBody, Instruction, LibraryPlacement,
        PublicZoneDestination, TemporaryRuleKind, ZoneActionKind,
    },
    stack_window::{StackEntry, StackKind},
    targets::TargetRef,
    toolbox::{
        ChoiceCategory, ExecValue, GraveyardSemantics, LibraryOrderPos, ObjectSnapshot,
        PromptChoiceFrame, PromptChoiceReply, ResolvedPromptDomain, TagKey, TagValue,
        ZoneController, ZoneDest, ZoneOpSpec, ZoneSelection,
    },
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

fn query_scans_library(query: &crate::toolbox::ObjectQuery) -> bool {
    match query {
        crate::toolbox::ObjectQuery::ZoneScan {
            zone: crate::toolbox::QueryZone::Library(_),
            ..
        } => true,
        crate::toolbox::ObjectQuery::Filtered { source, .. }
        | crate::toolbox::ObjectQuery::Take { source, .. } => query_scans_library(source),
        _ => false,
    }
}

impl EffectWindow {
    pub(in crate::effects) fn reorder_library_cards(
        &mut self,
        owner: SeatId,
        entry: crate::stack_window::StackEntryId,
        ids: &[ObjectId],
        to_top: bool,
        nth_from_top: Option<usize>,
    ) -> Result<(), EffectError> {
        let library = self.window.cards().library(owner);
        let present: Vec<ObjectId> = ids
            .iter()
            .copied()
            .filter(|id| library.contains(id))
            .collect();
        if present.is_empty() {
            return Ok(());
        }
        let max_idx = present
            .iter()
            .filter_map(|id| library.iter().position(|c| c == id))
            .max()
            .ok_or(EffectError::InvalidLibraryPartition)?;
        let prefix_len = match nth_from_top {
            Some(offset) => (max_idx + 1)
                .max(offset.saturating_add(present.len()))
                .min(library.len()),
            None => max_idx + 1,
        };
        let frozen = library
            .get(..prefix_len)
            .ok_or(EffectError::InvalidLibraryPartition)?
            .to_vec();
        let present_set: BTreeSet<ObjectId> = present.iter().copied().collect();
        let others: Vec<ObjectId> = frozen
            .iter()
            .copied()
            .filter(|id| !present_set.contains(id))
            .collect();
        let (top, bottom): (Vec<ObjectId>, Vec<ObjectId>) = if let Some(offset) = nth_from_top {
            let insert_at = offset.saturating_sub(1).min(others.len());
            let mut combined = Vec::with_capacity(frozen.len());
            combined.extend_from_slice(&others[..insert_at]);
            combined.extend_from_slice(&present);
            combined.extend_from_slice(&others[insert_at..]);
            (combined, Vec::new())
        } else if to_top {
            let mut combined = Vec::with_capacity(frozen.len());
            combined.extend_from_slice(&present);
            combined.extend_from_slice(&others);
            (combined, Vec::new())
        } else {
            (others, present)
        };
        let (window, _) = self.window.record_library_top(
            self.window.revision(),
            entry,
            crate::stack_window::LibraryTopCommit {
                player: owner,
                frozen: &frozen,
                top: &top,
                bottom: &bottom,
                moves_application: &[],
            },
        )?;
        self.window = window;
        Ok(())
    }

    pub(in crate::effects) fn emit_zone_op_moves(
        &mut self,
        entry: &StackEntry,
        index: usize,
        before: &crate::effects::occurrence_flow::RulesSnapshot,
        movements: &[crate::object_identity::ObjectMovement],
        reason: ZoneReason,
        append: &mut crate::occurrence::RulesJournal,
    ) -> Result<(), EffectError> {
        let moved_refs = movements.to_vec();
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            before,
            None,
            append,
            |before_snap, after_snap, _| {
                let mut occs = Vec::with_capacity(moved_refs.len());
                for mv in &moved_refs {
                    if let (Some(b), Some(a)) = (
                        before_snap.appearance(mv.before.id()),
                        after_snap.appearance(mv.after.id()),
                    ) {
                        let effective_reason = if mv.after.zone() == ObjectZone::Command {
                            ZoneReason::CommanderReturn
                        } else {
                            reason
                        };
                        occs.push(RulesOccurrence::ZoneChange(Box::new(ZoneOccurrence {
                            additional_arrivals: Vec::new(),
                            madness: false,
                            before: b,
                            after: a,
                            reason: effective_reason,
                        })));
                    }
                }
                Ok(occs)
            },
        )
    }

    pub(in crate::effects) fn move_zone_op_batch(
        &mut self,
        to_move: &[(ObjectId, ObjectDestination)],
    ) -> Result<Vec<crate::object_identity::ObjectMovement>, EffectError> {
        // CR 111.8 / CR 707.10a / CR 101.2 / CR 614.6:
        // - A token/spell-copy that has left the battlefield/stack cannot move again.
        // - A move prevented by a prohibition or zone replacement that leaves the object in its
        //   current zone (e.g. Grafdigger's Cage keeping a creature card in graveyard/library) is
        //   a clean no-op rather than an ObjectIdentityError::SameZone fault.
        let filtered: Vec<(ObjectId, ObjectDestination)> = to_move
            .iter()
            .copied()
            .filter(|(id, dest)| {
                self.window.cards().get(*id).is_some_and(|obj| {
                    if self.window.cards().is_departed_token_or_copy(obj) {
                        return false;
                    }
                    let (target_zone, _) = dest.placement(obj.owner());
                    target_zone != obj.zone()
                        || matches!(target_zone, ObjectZone::Exile | ObjectZone::Command)
                })
            })
            .collect();
        if filtered.is_empty() {
            return Ok(Vec::new());
        }
        let to_move = filtered.as_slice();
        let pre_move_donors: Vec<(ObjectId, (crate::program::Program, bool))> = to_move
            .iter()
            .filter_map(|&(id, _)| {
                self.window
                    .cards()
                    .get(id)
                    .filter(|o| o.zone() == ObjectZone::Battlefield)
                    .and_then(|_| self.token_copy_donor(id).map(|donor| (id, donor)))
            })
            .collect();
        let has_stack_card = to_move.iter().any(|(id, _)| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|card| card.zone() == ObjectZone::Stack)
        });
        let movements = if !has_stack_card {
            let (window, movements) = self.window.record_linked_return_moves(to_move)?;
            self.window = window;
            movements
        } else {
            let mut stack_moves = Vec::new();
            let mut non_stack_moves = Vec::new();
            for &(id, dest) in to_move {
                if self
                    .window
                    .cards()
                    .get(id)
                    .is_some_and(|card| card.zone() == ObjectZone::Stack)
                {
                    stack_moves.push((id, dest));
                } else {
                    non_stack_moves.push((id, dest));
                }
            }
            let removed_entries: Vec<(
                crate::stack_window::StackEntryId,
                SeatId,
                Option<RulesInteger>,
            )> = stack_moves
                .iter()
                .filter_map(|(id, _)| {
                    self.window.entries().iter().find_map(|e| match e.kind() {
                        StackKind::CardSpell(obj) if *obj == *id => {
                            Some((e.id(), e.controller(), self.entry_spell_mana_value(e.id())))
                        }
                        _ => None,
                    })
                })
                .collect();
            let mut movements = Vec::with_capacity(to_move.len());
            for (id, dest) in stack_moves {
                let (window, exit) =
                    self.window
                        .resolution_move_with_exit(self.window.revision(), id, dest)?;
                self.window = window;
                if let crate::stack_window::StackExit::Object(movement) = exit {
                    movements.push(movement);
                }
            }
            for (entry_id, spell_ctrl, spell_mv) in removed_entries {
                let spliced = match self.payloads.remove(&entry_id) {
                    Some(StackPayload::Instructions(payload)) => payload.spliced_cards,
                    _ => Vec::new(),
                };
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.countered_spell_controller = Some((entry_id, spell_ctrl));
                    cur.results.counter_target_entry = Some(entry_id);
                    if let Some(mv) = spell_mv {
                        cur.results.counter_target_mana_value = Some(mv);
                    }
                    if !spliced.is_empty() {
                        cur.results.countered_spell_spliced_cards = spliced;
                    }
                }
            }
            if !non_stack_moves.is_empty() {
                let (window, rest) = self.window.record_linked_return_moves(&non_stack_moves)?;
                self.window = window;
                movements.extend(rest);
            }
            movements
        };
        if !pre_move_donors.is_empty()
            && let Some(cur) = self.resolution_cursor_mut()
        {
            for mv in &movements {
                if mv.before.zone() == ObjectZone::Battlefield
                    && mv.after.zone() != ObjectZone::Battlefield
                    && let Some((_, donor)) =
                        pre_move_donors.iter().find(|(id, _)| *id == mv.before.id())
                {
                    cur.results
                        .departed_battlefield_copy_donors
                        .insert(mv.before.id(), donor.clone());
                    cur.results
                        .departed_battlefield_copy_donors
                        .insert(mv.after.id(), donor.clone());
                }
            }
        }
        Ok(movements)
    }

    fn move_targeted_spell_copies(
        &mut self,
        entry: &StackEntry,
        index: usize,
        dest: ObjectDestination,
    ) -> Result<usize, EffectError> {
        let mode = self.instruction_mode(entry.id(), index);
        let copy_targets: Vec<(crate::TargetId, crate::stack_window::StackEntryId, SeatId)> = self
            .window
            .target_assessment()
            .map(|assessment| {
                assessment
                    .results()
                    .iter()
                    .filter(|row| {
                        row.legality == crate::targets::TargetLegality::Legal
                            && mode.is_none_or(|m| m.targets().any(|(id, _)| id == row.choice.id))
                    })
                    .filter_map(|row| match row.choice.target {
                        TargetRef::Stack(sid) => self
                            .window
                            .entries()
                            .iter()
                            .find(|e| {
                                e.id() == sid && matches!(e.kind(), StackKind::SpellCopy { .. })
                            })
                            .map(|e| (row.choice.id, sid, e.controller())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut moved = 0usize;
        for (target_id, entry_id, spell_ctrl) in copy_targets {
            let (window, _) = self.window.record_targeted_resolution_move_with_exit(
                self.window.revision(),
                target_id,
                dest,
            )?;
            self.window = window;
            let spliced = match self.payloads.remove(&entry_id) {
                Some(StackPayload::Instructions(payload)) => payload.spliced_cards,
                _ => Vec::new(),
            };
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.countered_spell_controller = Some((entry_id, spell_ctrl));
                if !spliced.is_empty() {
                    cur.results.countered_spell_spliced_cards = spliced;
                }
            }
            moved += 1;
        }
        Ok(moved)
    }

    fn apply_exile_if_leaves_replacement(&self, moves: &mut [(ObjectId, ObjectDestination)]) {
        let evaluated = self.evaluated_characteristics().ok();
        for (obj_id, dest) in moves {
            if !matches!(dest, ObjectDestination::Exile)
                && let Some(card) = self
                    .window
                    .cards()
                    .get(*obj_id)
                    .filter(|c| c.zone() == ObjectZone::Battlefield)
                && (card.is_unearthed()
                    || card.has_corpse_return()
                    || evaluated.as_ref().and_then(|e| e.get(*obj_id)).is_some_and(|v| {
                        v.active_battlefield_rules().any(|ab| {
                            matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::Modifier {
                                    rule: crate::characteristics::StaticModifierRule::ExileSelfIfWouldLeaveBattlefield,
                                    ..
                                }
                            )
                        })
                    })
                    || self.temporary_rules.iter().any(|active| {
                        matches!(
                            active.rule,
                            TemporaryRuleKind::ExileReplacement {
                                trigger: crate::program::TemporaryExileTrigger::LeavesBattlefield,
                                ..
                            }
                        ) && active.resolved_objects.contains(obj_id)
                    }))
            {
                *dest = ObjectDestination::Exile;
            }
        }
    }

    pub(in crate::effects) fn execute_zone_op(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &ZoneOpSpec,
    ) -> Result<StepOutcome, EffectError> {
        self.sync_persistent_token_owners();
        let controller = entry.controller();
        let source_id = self.entry_source_object(Some(entry));
        if matches!(spec.source, crate::toolbox::ObjectQuery::DestroyedThisWay)
            && matches!(spec.destination, ZoneDest::Battlefield { .. })
        {
            let cards = std::mem::take(
                &mut self
                    .resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .results
                    .destroyed_cards_to_graveyard,
            );
            self.begin_linked_cohort_return(
                LinkedReturnOrigin::Graveyard {
                    player: None,
                    controller: Some(controller),
                    subtype_counters: None,
                    entry_additions: crate::program::EntryAdditions::default(),
                    entry: entry.id(),
                    instruction: index,
                    tapped: false,
                    forest: false,
                    corpse: false,
                },
                cards,
                ctx.append,
            )?;
            return Ok(StepOutcome::Continue);
        }

        let chosen_library_pos: Option<LibraryOrderPos> = if let ZoneDest::Library {
            position: LibraryOrderPos::ChoiceTopOrBottom { chooser },
        } = &spec.destination
        {
            let reply = self
                .resolution_cursor_mut()
                .and_then(|c| c.pending_prompt_reply.take());
            if let Some(PromptChoiceReply::Options(idxs)) = reply {
                let actor = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        chooser,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                self.record_choice_and_emit(
                    entry,
                    index,
                    super::prompt::ChoiceEventMeta {
                        chooser: actor,
                        category: ChoiceCategory::Generic,
                        option_indices: idxs.clone(),
                        chosen_count: idxs.len(),
                    },
                    ctx.append,
                )?;
                let pick = idxs.first().copied().unwrap_or(0);
                Some(if pick == 0 {
                    LibraryOrderPos::Top
                } else {
                    LibraryOrderPos::Bottom
                })
            } else {
                let candidates_check = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    &spec.source,
                    self.resolution_cursor(),
                )?;
                if candidates_check.is_empty() {
                    Some(LibraryOrderPos::Top)
                } else {
                    let actor = self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            chooser,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                        .unwrap_or(controller);
                    let frame = PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: actor,
                        category: ChoiceCategory::Generic,
                        domain: ResolvedPromptDomain::Options {
                            labels: vec![
                                "Put on top of library".to_owned(),
                                "Put on bottom of library".to_owned(),
                            ],
                            min: 1,
                            max: 1,
                            allow_repeat: false,
                        },
                    };
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                }
            }
        } else {
            None
        };

        let mut candidates = if matches!(
            spec.destination,
            ZoneDest::Graveyard {
                semantics: GraveyardSemantics::Mill
            }
        ) && let crate::toolbox::ObjectQuery::ZoneScan {
            zone: crate::toolbox::QueryZone::Library(players),
            filter,
            slice: crate::toolbox::QuerySlice::Top(expr),
        } = &spec.source
        {
            let cursor = self.resolution_cursor();
            let evaluated = self.evaluated_characteristics()?;
            let bound_filter =
                self.bind_filter_chosen_x(**filter, controller, Some(entry), cursor, source_id);
            let raw_amount =
                self.resolve_value_expr_with_source(controller, expr, cursor, source_id)?;
            let seats = self.eval_player_selector_at(controller, Some(entry), players, cursor)?;
            let cards = self.window.cards();
            let mut collected = Vec::new();
            let mut seen = BTreeSet::new();
            for seat in seats {
                let adjusted = self.adjusted_library_action_amount(
                    crate::effects::library_top::LibraryActionKind::Mill,
                    seat,
                    raw_amount.clone(),
                )?;
                let count = adjusted.to_usize().unwrap_or(0);
                for &id in cards
                    .library(seat)
                    .iter()
                    .filter(|&&id| cards.get(id).is_some_and(|o| !o.is_token()))
                    .take(count)
                {
                    if self.object_passes_filter(
                        id,
                        bound_filter,
                        controller,
                        source_id,
                        &evaluated,
                    ) && seen.insert(id)
                    {
                        collected.push(id);
                    }
                }
            }
            collected
        } else {
            self.eval_object_query_at(
                controller,
                Some(entry),
                &spec.source,
                self.resolution_cursor(),
            )?
        };
        // CR 400.7e / 603.10a / 730.3c: When a triggered ability (such as an Aura's "When enchanted
        // creature dies, return this card from its owner's graveyard to the battlefield" or a
        // mutated creature's dies trigger) triggers while its source is on the battlefield and the
        // source moves to a new zone before resolution, track the source card (and all merged
        // components per CR 730.3c) to its current graveyard identity.
        if candidates.is_empty()
            && spec.source == crate::toolbox::ObjectQuery::Source
            && matches!(
                spec.destination,
                ZoneDest::Battlefield { .. }
                    | ZoneDest::Hand
                    | ZoneDest::Library { .. }
                    | ZoneDest::Exile { .. }
            )
            && let Some(trigger) = self
                .execution_bindings(entry.id())
                .and_then(|b| b.trigger.as_ref())
        {
            let source_id = trigger.source.object.id();
            for member in trigger.causes.members() {
                if let crate::occurrence::TriggerRelated::ZoneChange { before, after } =
                    &member.related
                    && before.object.id() == source_id
                {
                    let zone = after.object.zone();
                    let mut ids = vec![after.object.id()];
                    ids.extend(after.object.other_arrival_ids().iter().copied());
                    for id in ids {
                        if !candidates.contains(&id)
                            && self
                                .window
                                .cards()
                                .get(id)
                                .is_some_and(|o| o.zone() == zone)
                        {
                            candidates.push(id);
                        }
                    }
                }
            }
            if candidates.is_empty()
                && let Some(card_id) = trigger.source.object.card_id()
                && let Some(cur_id) = self.window.cards().current_identity(card_id)
                && self
                    .window
                    .cards()
                    .get(cur_id)
                    .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)))
            {
                candidates.push(cur_id);
            }
        }
        if matches!(
            spec.destination,
            ZoneDest::Graveyard {
                semantics: GraveyardSemantics::Discard | GraveyardSemantics::DiscardCost
            } | ZoneDest::CollectGraveyard {
                semantics: GraveyardSemantics::Discard
            }
        ) && !candidates.is_empty()
        {
            let pre_eval = self.evaluated_characteristics()?;
            let mut filtered = Vec::with_capacity(candidates.len());
            for id in candidates {
                if let Some(owner) = self.window.cards().get(id).map(|c| c.owner())
                    && self.opposing_discard_prohibited(&pre_eval, owner, controller)?
                {
                    continue;
                }
                filtered.push(id);
            }
            candidates = filtered;
        }
        if matches!(
            spec.destination,
            ZoneDest::Graveyard {
                semantics: GraveyardSemantics::Sacrifice
            } | ZoneDest::CollectGraveyard {
                semantics: GraveyardSemantics::Sacrifice
            }
        ) && !candidates.is_empty()
        {
            let pre_eval = self.evaluated_characteristics()?;
            let mut filtered = Vec::with_capacity(candidates.len());
            for id in candidates {
                if pre_eval.sacrifice_prohibited(id)
                    || self.triggered_ability_prohibits_zone_action(&pre_eval, id, false)
                {
                    continue;
                }
                if let Some(obj_ctrl) = pre_eval.get(id).and_then(|o| o.controller)
                    && self.opposing_sacrifice_prohibited(&pre_eval, obj_ctrl, controller)?
                {
                    continue;
                }
                filtered.push(id);
            }
            candidates = filtered;
        }
        // CR 608.2d: When an untargeted choice instructs a player to choose permanent(s) to
        // destroy (e.g. Drop of Honey), a permanent that can't be destroyed (such as one with
        // indestructible) cannot be chosen over one that can.
        if matches!(
            spec.destination,
            ZoneDest::Graveyard {
                semantics: GraveyardSemantics::Destroy { .. }
            }
        ) && matches!(spec.selection, ZoneSelection::Prompt { .. })
            && !candidates.is_empty()
        {
            let pre_eval = self.evaluated_characteristics()?;
            candidates.retain(|&id| {
                !pre_eval.get(id).is_some_and(|c| {
                    c.has_keyword(KeywordAbility::Indestructible)
                        || c.cant_die
                        || c.controller_effects_cant_affect
                            .get(&controller)
                            .is_some_and(|&(cant_destroy, _, _, _)| cant_destroy)
                })
            });
        }

        // A mandatory sacrifice does as much as possible (CR 609.3), but
        // "if you can't" still tests the original, unclamped requirement.
        // Only costs marked require_exact_min skip the partial move itself.
        let check_sacrifice_count = spec.bind_succeeded.is_some()
            && matches!(
                spec.destination,
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Sacrifice
                }
            );
        let required_for_success = if spec.require_exact_min || check_sacrifice_count {
            match &spec.selection {
                ZoneSelection::Prompt { min, .. } => {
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
                }
                ZoneSelection::Random { count, .. } => {
                    let req = self
                        .resolve_value_expr_with_source(
                            controller,
                            count,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(0);
                    (req > 0).then_some(req)
                }
                ZoneSelection::All => None,
            }
        } else {
            None
        };

        let remaining_compound_steps =
            if spec.require_exact_min && !matches!(spec.destination, ZoneDest::RevealOnly) {
                self.remaining_compound_cost_steps(entry, self.resolution_cursor(), index, None)?
            } else {
                Vec::new()
            };
        let has_remaining_compound = !remaining_compound_steps.is_empty();

        let mut search_exile_replacement: Option<(SeatId, bool, bool)> = None;
        let resumed_from_replacement = self
            .resolution_cursor_mut()
            .and_then(|c| c.pending_zone_op_selected.take());
        let (mut selected, unchosen): (Vec<ObjectId>, Vec<ObjectId>) = if let Some(saved) =
            resumed_from_replacement
        {
            saved
        } else {
            match &spec.selection {
                ZoneSelection::All => (candidates, Vec::new()),
                ZoneSelection::Random { count, .. } => {
                    let raw_want = self
                        .resolve_value_expr_with_source(
                            controller,
                            count,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(0);
                    if spec.require_exact_min && raw_want > 0 && candidates.len() < raw_want {
                        (Vec::new(), candidates)
                    } else if has_remaining_compound && raw_want > 0 {
                        // CR 118.3 / 608.2d / 701.9b: Pick random elements iteratively, re-filtering
                        // at each step so the complete multi-card selection cannot strand any
                        // remaining compound cost (e.g. `Discard two at random, Discard a land`).
                        let mut chosen_set = BTreeSet::new();
                        let mut picked = Vec::with_capacity(raw_want);
                        let mut seed =
                            self.revision ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                        let mut failed = false;
                        for step in 0..raw_want {
                            let rem_for_this_op = raw_want - 1 - step;
                            let safe_pool: Vec<ObjectId> = candidates
                                .iter()
                                .copied()
                                .filter(|id| {
                                    if chosen_set.contains(id) {
                                        return false;
                                    }
                                    let mut trial = chosen_set.clone();
                                    trial.insert(*id);
                                    let mut check_steps = Vec::with_capacity(
                                        remaining_compound_steps.len()
                                            + usize::from(rem_for_this_op > 0),
                                    );
                                    if rem_for_this_op > 0 {
                                        check_steps.push(super::super::resolution_choices::CompoundCostStep::ZoneRemove {
                                            candidates: candidates.clone(),
                                            need: rem_for_this_op,
                                            req_tapped: None,
                                        });
                                    }
                                    check_steps.extend(remaining_compound_steps.iter().cloned());
                                    self.can_complete_compound_steps(&check_steps, &trial, &[])
                                })
                                .collect();
                            if safe_pool.is_empty() {
                                failed = true;
                                break;
                            }
                            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                            let idx = usize::try_from(seed % (safe_pool.len() as u64)).unwrap_or(0);
                            let choice = safe_pool[idx];
                            chosen_set.insert(choice);
                            picked.push(choice);
                        }
                        if failed && spec.require_exact_min {
                            (Vec::new(), candidates)
                        } else {
                            let rest: Vec<ObjectId> = candidates
                                .into_iter()
                                .filter(|id| !chosen_set.contains(id))
                                .collect();
                            (picked, rest)
                        }
                    } else {
                        let want = raw_want.min(candidates.len());
                        let mut pool = candidates.clone();
                        let mut picked = Vec::with_capacity(want);
                        let mut seed =
                            self.revision ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                        for _ in 0..want {
                            if pool.is_empty() {
                                break;
                            }
                            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                            let idx = usize::try_from(seed % (pool.len() as u64)).unwrap_or(0);
                            picked.push(pool.remove(idx));
                        }
                        let picked_set: BTreeSet<ObjectId> = picked.iter().copied().collect();
                        let rest: Vec<ObjectId> = candidates
                            .into_iter()
                            .filter(|id| !picked_set.contains(id))
                            .collect();
                        (picked, rest)
                    }
                }
                ZoneSelection::Prompt {
                    chooser,
                    min,
                    max,
                    constraint,
                    category,
                    hidden,
                } => {
                    let searcher = self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            chooser,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                        .unwrap_or(controller);
                    // CR 701.19 / 614.1a: Apply library-search replacements (Opposition Agent,
                    // Aven Mindcensor) to `ZoneOp` searches over `QueryZone::Library` (including
                    // multi-zone `Union` searches like Doomsday).
                    fn query_searches_library(q: &crate::toolbox::ObjectQuery) -> bool {
                        match q {
                            crate::toolbox::ObjectQuery::ZoneScan {
                                zone: crate::toolbox::QueryZone::Library(_),
                                slice: crate::toolbox::QuerySlice::All,
                                ..
                            } => true,
                            crate::toolbox::ObjectQuery::Filtered { source, .. } => {
                                query_searches_library(source)
                            }
                            crate::toolbox::ObjectQuery::Union(parts) => {
                                parts.iter().any(query_searches_library)
                            }
                            _ => false,
                        }
                    }
                    let is_library_search = (*category == ChoiceCategory::Search || *hidden)
                        && query_searches_library(&spec.source);
                    let actor = if is_library_search {
                        let search_eval = self.evaluated_characteristics()?;
                        if let Some(limit) =
                            self.search_library_top_n_limit(&search_eval, searcher)?
                        {
                            let cards = self.window.cards();
                            candidates.retain(|&id| {
                                if let Some(ObjectZone::Library(owner)) =
                                    cards.get(id).map(GameObject::zone)
                                {
                                    let lib = cards.library(owner);
                                    lib[..lib.len().min(limit)].contains(&id)
                                } else {
                                    true
                                }
                            });
                        }
                        search_exile_replacement =
                            self.search_library_exile_replacement(&search_eval, searcher)?;
                        self.search_library_controller_override(&search_eval, searcher)?
                            .unwrap_or(searcher)
                    } else {
                        searcher
                    };
                    let raw_min = self
                        .resolve_value_expr_with_source(
                            controller,
                            min,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(0);
                    let raw_max = self
                        .resolve_value_expr_with_source(
                            controller,
                            max,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(candidates.len());
                    let all_candidates = candidates.clone();
                    if has_remaining_compound && raw_min > 0 {
                        let rem_for_this_op = raw_min - 1;
                        candidates = candidates
                            .iter()
                            .copied()
                            .filter(|&x| {
                                let excluded = BTreeSet::from([x]);
                                let mut check_steps = Vec::with_capacity(
                                    remaining_compound_steps.len()
                                        + usize::from(rem_for_this_op > 0),
                                );
                                if rem_for_this_op > 0 {
                                    check_steps.push(
                                        super::super::resolution_choices::CompoundCostStep::ZoneRemove {
                                            candidates: candidates.clone(),
                                            need: rem_for_this_op,
                                            req_tapped: None,
                                        },
                                    );
                                }
                                check_steps.extend(remaining_compound_steps.iter().cloned());
                                self.can_complete_compound_steps(&check_steps, &excluded, &[])
                            })
                            .collect();
                    }
                    let clamped_max = raw_max.min(candidates.len());
                    let clamped_min = raw_min.min(clamped_max);
                    let reply = self
                        .resolution_cursor_mut()
                        .and_then(|c| c.pending_prompt_reply.take());
                    let chosen = if let Some(PromptChoiceReply::Objects(ids)) = reply {
                        if let Some(constraint) = *constraint
                            && !self.satisfies_selection_constraint(&ids, constraint)?
                        {
                            return Err(EffectError::SelectionOutsideDomain);
                        }
                        if has_remaining_compound {
                            let excluded: BTreeSet<ObjectId> = ids.iter().copied().collect();
                            if !self.can_complete_compound_steps(
                                &remaining_compound_steps,
                                &excluded,
                                &[],
                            ) {
                                return Err(EffectError::SelectionOutsideDomain);
                            }
                        }
                        self.record_choice_and_emit(
                            entry,
                            index,
                            super::prompt::ChoiceEventMeta {
                                chooser: actor,
                                category: *category,
                                option_indices: Vec::new(),
                                chosen_count: ids.len(),
                            },
                            ctx.append,
                        )?;
                        ids
                    } else if (spec.require_exact_min
                        && raw_min > 0
                        && (candidates.len() < raw_min || clamped_max < raw_min))
                        || (matches!(spec.destination, ZoneDest::Exile { .. })
                            && spec.bind_succeeded.is_some()
                            && raw_min > 0
                            && raw_min == raw_max
                            && candidates.len() < raw_min)
                        // A dynamic count can be zero even with eligible objects.
                        // Preserve the unchosen remainder without issuing a choice.
                        || clamped_max == 0
                    {
                        Vec::new()
                    } else if clamped_min == clamped_max
                        && clamped_min == candidates.len()
                        && !(matches!(
                            spec.destination,
                            ZoneDest::Library {
                                position: LibraryOrderPos::Top | LibraryOrderPos::Bottom
                            }
                        ) && candidates.len() > 1)
                        && match *constraint {
                            None => true,
                            Some(constraint) => {
                                self.satisfies_selection_constraint(&candidates, constraint)?
                            }
                        }
                    {
                        candidates.clone()
                    } else {
                        let frame = PromptChoiceFrame {
                            revision: self.revision,
                            entry: entry.id(),
                            instruction: index,
                            chooser: actor,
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
                    };
                    let chosen_set: BTreeSet<ObjectId> = chosen.iter().copied().collect();
                    let rest: Vec<ObjectId> = all_candidates
                        .into_iter()
                        .filter(|id| !chosen_set.contains(id))
                        .collect();
                    (chosen, rest)
                }
            }
        };

        let evaluated = self.evaluated_characteristics()?;
        let mut snapshots_by_id: BTreeMap<ObjectId, ObjectSnapshot> = selected
            .iter()
            .filter_map(|&id| {
                self.capture_object_snapshot(id, &evaluated)
                    .map(|snap| (id, snap))
            })
            .collect();
        let mut before_lki_by_id: BTreeMap<
            ObjectId,
            crate::characteristics::ObjectCharacteristics,
        > = selected
            .iter()
            .filter_map(|&id| evaluated.get(id).cloned().map(|chars| (id, chars)))
            .collect();
        let target_lkis_by_id: BTreeMap<ObjectId, crate::effects::TargetLki> =
            if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                selected
                    .iter()
                    .filter_map(|&id| self.capture_target_lki(id, &evaluated).map(|t| (id, t)))
                    .collect()
            } else {
                BTreeMap::new()
            };
        let unchosen_snapshots: Vec<ObjectSnapshot> = unchosen
            .iter()
            .filter_map(|&id| self.capture_object_snapshot(id, &evaluated))
            .collect();

        let mut moved_ids = Vec::new();
        let mut moved_pre_ids = Vec::new();
        let mut moved_copies = 0usize;
        let mut destroyed_pre_ids = Vec::new();
        let mut shuffle_owners: BTreeSet<SeatId> = BTreeSet::new();
        let resolving_spell_id = match entry.kind() {
            StackKind::CardSpell(id)
                if self
                    .window
                    .cards()
                    .get(*id)
                    .is_some_and(|c| c.zone() == ObjectZone::Stack) =>
            {
                Some(*id)
            }
            _ => None,
        };

        if !matches!(
            spec.destination,
            ZoneDest::None
                | ZoneDest::RevealOnly
                | ZoneDest::LookOnly { .. }
                | ZoneDest::Battlefield { .. }
        ) {
            selected.retain(|&id| {
                !(self
                    .window
                    .cards()
                    .get(id)
                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    && evaluated.get(id).is_some_and(|o| o.cant_leave_battlefield))
            });
        }

        let effective_dest;
        let active_dest: &ZoneDest =
            if let Some((exile_ctrl, play_while_exiled, spend_as_any_color)) =
                search_exile_replacement
            {
                // CR 701.19 / 614.1a: When a search-library exile replacement (Opposition Agent)
                // applies, the found cards are exiled face up with play permission granted to the
                // replacement's controller, and are NOT visible to subsequent instructions of the
                // replaced search effect (CR 400.7).
                for id in selected.drain(..) {
                    let before = self.rules_snapshot(None)?;
                    let Some(original) = self.window.cards().get(id).cloned() else {
                        continue;
                    };
                    self.window = self.window.record_resolution_move(
                        self.window.revision(),
                        id,
                        ObjectDestination::Exile,
                    )?;
                    let Some(card) = original.card_id() else {
                        continue;
                    };
                    let Some(current) = self
                        .window
                        .cards()
                        .current_identity(card)
                        .and_then(|new_id| self.window.cards().get(new_id))
                        .cloned()
                    else {
                        continue;
                    };
                    if play_while_exiled {
                        self.grant_card_play_permission(crate::effects::CardPlayPermission {
                            zone: crate::effects::CardPlayZone::Exile,
                            object: current.id(),
                            player: exile_ctrl,
                            duration: crate::effects::CardPlayDuration::WhileInZone,
                            any_color: spend_as_any_color,
                            any_type: false,
                            free: false,
                            cast_only: false,
                            one_shot_group: None,
                            alt_cost: None,
                            exile_if_would_go_to_graveyard: false,
                            cost_reduction: None,
                        });
                    }
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |previous, current_view, controllers| {
                            Ok(vec![crate::effects::zone_occurrence_at(
                                previous,
                                current_view,
                                &crate::object_identity::ObjectMovement {
                                    before: original.clone(),
                                    after: current.clone(),
                                },
                                ZoneReason::SearchToExile,
                                controllers,
                            )?])
                        },
                    )?;
                }
                effective_dest = ZoneDest::None;
                &effective_dest
            } else {
                &spec.destination
            };
        match active_dest {
            ZoneDest::None | ZoneDest::CollectGraveyard { .. } => {
                moved_pre_ids = selected.clone();
                moved_ids = selected;
            }
            ZoneDest::RevealOnly => {
                if !selected.is_empty() {
                    let count = u32::try_from(selected.len()).unwrap_or(u32::MAX);
                    let entry = self
                        .characteristics
                        .cards_revealed_this_turn
                        .entry(controller)
                        .or_insert(0);
                    *entry = entry.saturating_add(count);
                }
                if selected.is_empty() {
                    if query_scans_library(&spec.source)
                        && let Some(cur) = self.resolution_cursor_mut()
                    {
                        cur.results.revealed_top_card = None;
                        cur.results.revealed_top_types.clear();
                    }
                } else if let Some(&first) = selected.first() {
                    let first_in_library = self
                        .window
                        .cards()
                        .get(first)
                        .is_some_and(|c| matches!(c.zone(), ObjectZone::Library(_)));
                    if first_in_library {
                        let revealed_types: BTreeSet<crate::program::CardType> = selected
                            .iter()
                            .filter(|&&id| {
                                self.window
                                    .cards()
                                    .get(id)
                                    .is_some_and(|c| matches!(c.zone(), ObjectZone::Library(_)))
                            })
                            .filter_map(|&id| evaluated.get(id))
                            .flat_map(|c| c.current_types.iter().copied())
                            .collect();
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.revealed_top_card = Some(first);
                            cur.results.revealed_top_types = revealed_types;
                        }
                    } else if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.revealed_top_card = Some(first);
                    }
                }
                if !selected.is_empty() {
                    let mut by_owner: BTreeMap<SeatId, Vec<ObjectId>> = BTreeMap::new();
                    for &id in &selected {
                        if let Some(card) = self.window.cards().get(id) {
                            by_owner.entry(card.owner()).or_default().push(id);
                        }
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        for (owner, ids) in by_owner {
                            cur.results.revealed_by_player.insert(owner, ids);
                        }
                    }
                }
                let library_cards: Vec<GameObject> = selected
                    .iter()
                    .copied()
                    .filter_map(|id| {
                        self.window
                            .cards()
                            .get(id)
                            .filter(|c| matches!(c.zone(), ObjectZone::Library(_)))
                            .cloned()
                    })
                    .collect();
                if !library_cards.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| {
                            Ok(library_cards
                                .iter()
                                .cloned()
                                .map(|object| RulesOccurrence::LibraryCardRevealed { object })
                                .collect())
                        },
                    )?;
                }
                let hand_cards: Vec<GameObject> = selected
                    .iter()
                    .copied()
                    .filter_map(|id| {
                        self.window
                            .cards()
                            .get(id)
                            .filter(|c| matches!(c.zone(), ObjectZone::Hand(_)))
                            .cloned()
                    })
                    .collect();
                if !hand_cards.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| {
                            Ok(hand_cards
                                .iter()
                                .cloned()
                                .map(|object| RulesOccurrence::HandCardRevealed { object })
                                .collect())
                        },
                    )?;
                }
                moved_pre_ids = selected.clone();
                moved_ids = selected;
            }
            ZoneDest::LookOnly { .. } => {
                moved_pre_ids = selected.clone();
                moved_ids = selected;
            }
            ZoneDest::Graveyard { semantics } => {
                let resumed_zone_op = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.pending_zone_op_batch.take())
                    .map(|b| *b);
                let (mut to_move, batch_opt) = if let Some(mut resumed) = resumed_zone_op {
                    if let Some(zframe) = resumed.awaiting_confirm_optional.take() {
                        let apply = match self
                            .resolution_cursor_mut()
                            .and_then(|c| c.pending_prompt_reply.take())
                        {
                            Some(PromptChoiceReply::Options(idxs)) => {
                                idxs.first().copied() == Some(0)
                            }
                            _ => return Err(EffectError::WrongResolutionFrame),
                        };
                        let ans = if apply {
                            zone_replacement::ZoneOptionalAnswer::Apply
                        } else {
                            zone_replacement::ZoneOptionalAnswer::Decline
                        };
                        resumed.batch.accept(
                            zframe.revision(),
                            &zframe,
                            zframe.chooser(),
                            zone_replacement::ZoneReplacementReply::Optional(ans),
                        )?;
                    }
                    (resumed.to_move, Some(resumed.batch))
                } else {
                    let mut to_move = Vec::new();
                    let mut regenerated_occurrences: Vec<RulesOccurrence> = Vec::new();
                    let regen_before = matches!(
                        semantics,
                        GraveyardSemantics::Destroy {
                            allow_regenerate: true
                        }
                    )
                    .then(|| self.rules_snapshot(None))
                    .transpose()?;
                    for &id in &selected {
                        if self.window.cards().get(id).is_none() {
                            continue;
                        }
                        if self
                            .window
                            .cards()
                            .get(id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                            && evaluated.get(id).is_some_and(|c| c.cant_die)
                        {
                            continue;
                        }
                        if let GraveyardSemantics::Destroy { allow_regenerate } = semantics {
                            if !self
                                .window
                                .cards()
                                .get(id)
                                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                            {
                                continue;
                            }
                            if evaluated.get(id).is_some_and(|c| {
                                c.has_keyword(KeywordAbility::Indestructible)
                                    || c.cant_die
                                    || c.controller_effects_cant_affect
                                        .get(&controller)
                                        .is_some_and(|&(cant_destroy, _, _, _)| cant_destroy)
                            }) {
                                continue;
                            }
                            if self.try_replace_destroy_permanent(id)? {
                                continue;
                            }
                            let cant_regenerate = self.damaged_cant_regenerate_this_turn.contains(&id)
                                || evaluated.get(id).is_some_and(|c| {
                                    c.blocking_restrictions.contains(
                                        &crate::characteristics::BlockingRestriction::CannotBeRegenerated,
                                    )
                                });
                            if *allow_regenerate
                                && !cant_regenerate
                                && let Some(shields) = self.regeneration_shields.get_mut(&id)
                                && let Some(first) = shields.iter().next().copied()
                            {
                                shields.remove(&first);
                                if shields.is_empty() {
                                    self.regeneration_shields.remove(&id);
                                }
                                let removed_damage =
                                    self.damage.remove(&id).unwrap_or_else(|| 0.into());
                                self.damage_by_source.remove(&id);
                                self.deathtouch_damage.remove(&id);
                                let in_combat = self.combat.as_ref().is_some_and(|combat| {
                                    combat.attacker(id).is_some() || combat.blocker(id).is_some()
                                });
                                if in_combat && let Some(combat) = &mut self.combat {
                                    combat.remove_from_combat(|obj| obj == id);
                                }
                                if let Some(before_obj) = self
                                    .window
                                    .cards()
                                    .get(id)
                                    .filter(|o| o.zone() == ObjectZone::Battlefield)
                                    .cloned()
                                    && before_obj.tapped() == Some(false)
                                {
                                    let after_obj = self.window.enter_tapped(id)?;
                                    regenerated_occurrences.push(RulesOccurrence::StatusChange {
                                        change: crate::object_identity::ObjectStatusChange {
                                            before: before_obj,
                                            after: after_obj,
                                        },
                                        reason: crate::occurrence::StatusReason::Regeneration,
                                    });
                                }
                                regenerated_occurrences.push(
                                    RulesOccurrence::PermanentRegenerated {
                                        object: id,
                                        entry: first.0,
                                        instruction: first.1,
                                        removed_damage,
                                        removed_from_combat: in_combat,
                                    },
                                );
                                continue;
                            }
                        }
                        if matches!(
                            semantics,
                            GraveyardSemantics::Discard | GraveyardSemantics::DiscardCost
                        ) && let Some(owner) = self.window.cards().get(id).map(|c| c.owner())
                            && self.opposing_discard_prohibited(&evaluated, owner, controller)?
                        {
                            continue;
                        }
                        if matches!(semantics, GraveyardSemantics::Sacrifice) {
                            // CR 701.21a: A player can sacrifice only a permanent they control.
                            // Enforce controller ownership on self-sacrifice and delayed-bound
                            // sacrifice instructions (e.g. copied Cumulative Upkeep or Reins of Power).
                            let mut base_src = &spec.source;
                            while let crate::toolbox::ObjectQuery::Filtered { source, .. } =
                                base_src
                            {
                                base_src = source;
                            }
                            if spec.actor.is_none()
                                && matches!(
                                    base_src,
                                    crate::toolbox::ObjectQuery::Source
                                        | crate::toolbox::ObjectQuery::Fixed(_)
                                        | crate::toolbox::ObjectQuery::Tagged { .. }
                                )
                                && evaluated.get(id).and_then(|o| o.controller) != Some(controller)
                            {
                                continue;
                            }
                            if evaluated.sacrifice_prohibited(id)
                                || self
                                    .triggered_ability_prohibits_zone_action(&evaluated, id, false)
                            {
                                continue;
                            }
                            if let Some(obj_ctrl) = evaluated.get(id).and_then(|o| o.controller)
                                && self.opposing_sacrifice_prohibited(
                                    &evaluated, obj_ctrl, controller,
                                )?
                            {
                                continue;
                            }
                        }
                        to_move.push((id, ObjectDestination::Graveyard));
                    }
                    if !regenerated_occurrences.is_empty()
                        && let Some(ref regen_cut) = regen_before
                    {
                        let regen_occs = std::mem::take(&mut regenerated_occurrences);
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            regen_cut,
                            None,
                            ctx.append,
                            |_, _, _| Ok(regen_occs),
                        )?;
                    }
                    let created_batch = if !to_move.is_empty() {
                        let action = match semantics {
                            GraveyardSemantics::Move => ZoneActionKind::EffectRevealedToGraveyard,
                            GraveyardSemantics::Destroy { .. } => ZoneActionKind::EffectDestroy,
                            GraveyardSemantics::Sacrifice => ZoneActionKind::EffectSacrifice,
                            GraveyardSemantics::Discard => ZoneActionKind::EffectDiscard,
                            GraveyardSemantics::DiscardCost => ZoneActionKind::DiscardCost,
                            GraveyardSemantics::Mill => ZoneActionKind::EffectMill,
                        };
                        if matches!(
                            semantics,
                            GraveyardSemantics::Discard | GraveyardSemantics::DiscardCost
                        ) && let Ok(current) = self.evaluated_characteristics()
                            && let Some(cur) = self.resolution_cursor_mut()
                        {
                            cur.results.discarded_types.clear();
                            for &(obj_id, _) in &to_move {
                                if let Some(card) = current.get(obj_id) {
                                    cur.results
                                        .discarded_types
                                        .extend(card.current_types.iter().copied());
                                    cur.results
                                        .discarded_types_by_player
                                        .entry(card.owner)
                                        .or_default()
                                        .extend(card.current_types.iter().copied());
                                }
                            }
                        }
                        let mut intents = Vec::with_capacity(to_move.len());
                        for &(obj_id, _) in &to_move {
                            if let Some(obj) = self.window.cards().get(obj_id) {
                                let reason = match semantics {
                                    GraveyardSemantics::Move => {
                                        ZoneReason::PutLibraryCohortIntoGraveyard
                                    }
                                    GraveyardSemantics::Destroy { .. } => ZoneReason::Destroyed,
                                    GraveyardSemantics::Sacrifice => ZoneReason::Sacrifice {
                                        player: obj.controller().unwrap_or_else(|| obj.owner()),
                                    },
                                    GraveyardSemantics::Discard
                                    | GraveyardSemantics::DiscardCost => ZoneReason::Discard {
                                        player: obj.owner(),
                                    },
                                    GraveyardSemantics::Mill => ZoneReason::Mill {
                                        player: obj.owner(),
                                    },
                                };
                                intents.push(zone_replacement::ZoneMoveIntent {
                                    before: obj_id,
                                    reason,
                                });
                            }
                        }
                        if !intents.is_empty() {
                            let mut created = self.begin_zone_replacements_with_entry(
                                zone_replacement::AuthorizedZoneBatch {
                                    cause: EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    action,
                                    intents,
                                },
                                None,
                            )?;
                            if matches!(
                                semantics,
                                GraveyardSemantics::Destroy {
                                    allow_regenerate: false
                                }
                            ) {
                                created.set_prohibit_regenerate(true);
                            }
                            Some(created)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    (to_move, created_batch)
                };
                let mut replacement_batch = None;
                if let Some(mut batch) = batch_opt {
                    let batch_ready = match batch.progress(self.revision)? {
                        None => true,
                        Some(EffectDecision::ZoneReplacement(zframe)) => {
                            if matches!(
                                zframe.request(),
                                zone_replacement::ZoneReplacementRequest::ConfirmOptional { .. }
                            ) {
                                let frame = PromptChoiceFrame {
                                    revision: self.revision,
                                    entry: entry.id(),
                                    instruction: index,
                                    chooser: zframe.chooser(),
                                    category: ChoiceCategory::Generic,
                                    domain: ResolvedPromptDomain::Options {
                                        labels: vec![
                                            "Put on top of library".to_owned(),
                                            "Put into graveyard".to_owned(),
                                        ],
                                        min: 1,
                                        max: 1,
                                        allow_repeat: false,
                                    },
                                };
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.pending_zone_op_selected =
                                        Some((selected.clone(), unchosen.clone()));
                                    cur.pending_prompt_frame = Some(frame.clone());
                                    cur.pending_zone_op_batch =
                                        Some(Box::new(PendingZoneOpReplacement {
                                            batch,
                                            to_move,
                                            awaiting_confirm_optional: Some(zframe),
                                        }));
                                }
                                return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(
                                    frame,
                                )));
                            }
                            if matches!(
                                zframe.request(),
                                zone_replacement::ZoneReplacementRequest::Select { .. }
                            ) {
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.pending_zone_op_selected =
                                        Some((selected.clone(), unchosen.clone()));
                                    cur.pending_zone_op_batch =
                                        Some(Box::new(PendingZoneOpReplacement {
                                            batch,
                                            to_move,
                                            awaiting_confirm_optional: None,
                                        }));
                                }
                                return Ok(StepOutcome::Pending(EffectDecision::ZoneReplacement(
                                    zframe,
                                )));
                            }
                            false
                        }
                        _ => false,
                    };
                    if batch_ready {
                        if batch.has_destruction_saves() {
                            let before = self.rules_snapshot(None)?;
                            let regenerated = self.apply_regenerations(Some(&batch))?;
                            if !regenerated.is_empty() {
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before,
                                    None,
                                    ctx.append,
                                    |_, _, _| Ok(regenerated),
                                )?;
                            }
                        }
                        to_move.retain(|(obj_id, _)| !batch.saved_from_destruction(*obj_id));
                        for (obj_id, dest) in &mut to_move {
                            if let Ok(replaced) = batch.destination(*obj_id) {
                                match replaced {
                                    PublicZoneDestination::Graveyard => {}
                                    PublicZoneDestination::Command => {
                                        *dest = ObjectDestination::Command;
                                    }
                                    PublicZoneDestination::Exile => {
                                        *dest = ObjectDestination::Exile;
                                    }
                                    PublicZoneDestination::Hand => {
                                        *dest = ObjectDestination::Hand;
                                    }
                                    PublicZoneDestination::Battlefield => {
                                        if let Some(owner) =
                                            self.window.cards().get(*obj_id).map(GameObject::owner)
                                        {
                                            *dest = ObjectDestination::Battlefield {
                                                controller: owner,
                                            };
                                        }
                                    }
                                    PublicZoneDestination::Library => {
                                        match self.library_placement_for(&batch, *obj_id) {
                                            Some(
                                                crate::program::LibraryPlacement::Bottom
                                                | crate::program::LibraryPlacement::BottomRandom,
                                            ) => {
                                                *dest = ObjectDestination::LibraryBottom;
                                            }
                                            Some(crate::program::LibraryPlacement::Top) => {
                                                *dest = ObjectDestination::LibraryTop;
                                            }
                                            Some(crate::program::LibraryPlacement::FromTop(
                                                offset,
                                            )) => {
                                                *dest = ObjectDestination::LibraryFromTop(offset);
                                            }
                                            None
                                            | Some(
                                                crate::program::LibraryPlacement::ChoiceTopOrBottom {
                                                    ..
                                                },
                                            ) => {
                                                *dest = ObjectDestination::LibraryTop;
                                                if let Some(owner) = self
                                                    .window
                                                    .cards()
                                                    .get(*obj_id)
                                                    .map(GameObject::owner)
                                                {
                                                    shuffle_owners.insert(owner);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        replacement_batch = Some(batch);
                    }
                    // CR 101.2 / CR 614.6: If a zone-entry prohibition (e.g. Grafdigger's Cage)
                    // kept an object in its current zone, drop it before prompting EntryChoice
                    // or calling move_zone_op_batch.
                    to_move.retain(|&(obj_id, dest)| {
                        self.window.cards().get(obj_id).is_some_and(|obj| {
                            let (target_zone, _) = dest.placement(obj.owner());
                            target_zone != obj.zone()
                                || matches!(target_zone, ObjectZone::Exile | ObjectZone::Command)
                        })
                    });
                }
                self.apply_exile_if_leaves_replacement(&mut to_move);
                if !to_move.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_move)?;
                    let newly_entered_battlefield: Vec<ObjectId> = movements
                        .iter()
                        .filter(|m| {
                            m.after.zone() == ObjectZone::Battlefield
                                && m.before.zone() != ObjectZone::Battlefield
                        })
                        .map(|m| m.after.id())
                        .collect();
                    if !newly_entered_battlefield.is_empty() {
                        self.characteristics
                            .register_battlefield_entries(&newly_entered_battlefield)?;
                    }
                    moved_pre_ids = movements.iter().map(|m| m.before.id()).collect();
                    moved_ids = movements.iter().map(|m| m.after.id()).collect();
                    if let Some(cur) = self.resolution_cursor_mut() {
                        for mv in &movements {
                            cur.results
                                .moved_from_id
                                .insert(mv.after.id(), mv.before.id());
                        }
                    }
                    if matches!(semantics, GraveyardSemantics::Destroy { .. }) {
                        destroyed_pre_ids = moved_pre_ids.clone();
                        let destroyed_cards: Vec<ObjectId> = movements
                            .iter()
                            .flat_map(crate::object_identity::ObjectMovement::arrivals)
                            .filter(|id| {
                                self.window.cards().get(*id).is_some_and(|card| {
                                    card.card_id().is_some()
                                        && matches!(card.zone(), ObjectZone::Graveyard(_))
                                })
                            })
                            .collect();
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.destroyed_cards_to_graveyard = destroyed_cards;
                        }
                    }
                    let moved_refs = movements.clone();
                    let sem = *semantics;
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |before_snap, after_snap, _| {
                            let mut occs = Vec::with_capacity(moved_refs.len());
                            for mv in &moved_refs {
                                if let (Some(b), Some(a)) = (
                                    before_snap.appearance(mv.before.id()),
                                    after_snap.appearance(mv.after.id()),
                                ) {
                                    let reason = match sem {
                                        GraveyardSemantics::Move => {
                                            ZoneReason::PutLibraryCohortIntoGraveyard
                                        }
                                        GraveyardSemantics::Destroy { .. } => ZoneReason::Destroyed,
                                        GraveyardSemantics::Sacrifice => ZoneReason::Sacrifice {
                                            player: mv
                                                .before
                                                .controller()
                                                .unwrap_or_else(|| mv.before.owner()),
                                        },
                                        GraveyardSemantics::Discard
                                        | GraveyardSemantics::DiscardCost => ZoneReason::Discard {
                                            player: mv.before.owner(),
                                        },
                                        GraveyardSemantics::Mill => ZoneReason::Mill {
                                            player: mv.before.owner(),
                                        },
                                    };
                                    let madness = replacement_batch
                                        .as_ref()
                                        .is_some_and(|b| b.used_madness(mv.before.id()));
                                    occs.push(RulesOccurrence::ZoneChange(Box::new(
                                        ZoneOccurrence {
                                            additional_arrivals: Vec::new(),
                                            madness,
                                            before: b,
                                            after: a,
                                            reason,
                                        },
                                    )));
                                }
                            }
                            if matches!(
                                semantics,
                                GraveyardSemantics::Discard | GraveyardSemantics::DiscardCost
                            ) && matches!(spec.selection, ZoneSelection::Random { .. })
                            {
                                let random_discarders: BTreeSet<SeatId> = movements
                                    .iter()
                                    .filter(|mv| {
                                        !mv.before.is_token()
                                            && matches!(mv.before.zone(), ObjectZone::Hand(_))
                                    })
                                    .map(|mv| mv.before.owner())
                                    .collect();
                                for discarder in random_discarders {
                                    occs.push(RulesOccurrence::KeywordActionPerformed {
                                        player: discarder,
                                        action:
                                            crate::program::PlayerTriggerAction::DiscardedAtRandom,
                                    });
                                }
                            }
                            Ok(occs)
                        },
                    )?;
                    if let Some(batch) = replacement_batch.as_ref() {
                        self.apply_zone_replacement_extras_from_movements(
                            Some(batch),
                            &movements,
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )?;
                    }
                }
            }
            ZoneDest::Exile {
                face_down,
                viewer,
                link_to_source,
                delayed_return,
                link_group,
            } => {
                let skip_until_leaves =
                    matches!(delayed_return, Some(DelayedReturnTiming::UntilSourceLeaves))
                        && !source_id.is_some_and(|src| {
                            self.window
                                .cards()
                                .get(src)
                                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                        });
                let mut deferred_self = false;
                let mut already_exiled = Vec::new();
                let mut to_move: Vec<(ObjectId, ObjectDestination)> = if skip_until_leaves {
                    Vec::new()
                } else {
                    let exile_eval = self.evaluated_characteristics()?;
                    selected
                        .iter()
                        .copied()
                        .filter(|id| {
                            if self.triggered_ability_prohibits_zone_action(&exile_eval, *id, true)
                            {
                                false
                            } else if Some(*id) == resolving_spell_id {
                                deferred_self = true;
                                false
                            } else if let Some(card) = self.window.cards().get(*id) {
                                if card.zone() == ObjectZone::Exile {
                                    already_exiled.push(*id);
                                    false
                                } else {
                                    true
                                }
                            } else {
                                false
                            }
                        })
                        .map(|id| (id, ObjectDestination::Exile))
                        .collect()
                };
                if deferred_self
                    && let Some(StackPayload::Instructions(payload)) =
                        self.payloads.get_mut(&entry.id())
                {
                    payload.exile_on_resolve = true;
                    if let Some(sid) = resolving_spell_id {
                        moved_pre_ids.push(sid);
                        moved_ids.push(sid);
                    }
                }
                if !to_move.is_empty() || !already_exiled.is_empty() {
                    let viewer_seat = match viewer {
                        Some(sel) => self
                            .eval_player_selector_at(
                                controller,
                                Some(entry),
                                sel,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                            .unwrap_or(controller),
                        None => controller,
                    };
                    let mut newly_exiled = Vec::new();
                    if !to_move.is_empty() {
                        let evaluated = self.evaluated_characteristics().ok();
                        let empty_excluded = BTreeSet::new();
                        let zone_matches_kind =
                            |z: ObjectZone, k: crate::program::SourceZoneKind| {
                                matches!(
                                    (z, k),
                                    (
                                        ObjectZone::Battlefield,
                                        crate::program::SourceZoneKind::Battlefield
                                    ) | (
                                        ObjectZone::Graveyard(_),
                                        crate::program::SourceZoneKind::Graveyard
                                    ) | (ObjectZone::Hand(_), crate::program::SourceZoneKind::Hand)
                                        | (
                                            ObjectZone::Exile,
                                            crate::program::SourceZoneKind::Exile
                                        )
                                        | (
                                            ObjectZone::Command,
                                            crate::program::SourceZoneKind::Command
                                        )
                                        | (
                                            ObjectZone::Stack,
                                            crate::program::SourceZoneKind::Stack
                                        )
                                        | (
                                            ObjectZone::Library(_),
                                            crate::program::SourceZoneKind::Library
                                        )
                                )
                            };
                        for (id, dest) in &mut to_move {
                            let Some(card_obj) = self.window.cards().get(*id) else {
                                continue;
                            };
                            if card_obj.card_id().is_none() {
                                continue;
                            }
                            let Some(pub_dest) = (match *dest {
                                ObjectDestination::Exile => {
                                    Some(crate::program::PublicZoneDestination::Exile)
                                }
                                ObjectDestination::Graveyard => {
                                    Some(crate::program::PublicZoneDestination::Graveyard)
                                }
                                _ => None,
                            }) else {
                                continue;
                            };
                            for active in &self.temporary_rules {
                                if active.consumed {
                                    continue;
                                }
                                let crate::program::TemporaryRuleKind::TemporaryZoneReplacement {
                                    ability,
                                    extra,
                                } = &active.rule
                                else {
                                    continue;
                                };
                                if ability.destination != pub_dest
                                    || ability.choice
                                        != crate::program::ZoneReplacementChoice::Mandatory
                                    || !matches!(
                                        ability.actions,
                                        crate::program::ZoneActionPredicate::Any
                                            | crate::program::ZoneActionPredicate::AnyExceptCycleDiscard
                                    )
                                    || ability
                                        .from_zone
                                        .is_some_and(|k| !zone_matches_kind(card_obj.zone(), k))
                                    || ability
                                        .exclude_from_zone
                                        .is_some_and(|k| zone_matches_kind(card_obj.zone(), k))
                                {
                                    continue;
                                }
                                let subject_ok = match &ability.subject {
                                    crate::program::ZoneReplacementSubject::AnyObject => true,
                                    crate::program::ZoneReplacementSubject::Matching {
                                        filter,
                                        owner_relation,
                                    } => {
                                        let owner_ok = match owner_relation {
                                            None => true,
                                            Some(crate::program::PlayerRelation::Controller) => {
                                                card_obj.owner() == active.controller
                                            }
                                            Some(crate::program::PlayerRelation::Opponent) => self
                                                .opponents_of(active.controller)
                                                .is_ok_and(|opps| opps.contains(&card_obj.owner())),
                                            Some(crate::program::PlayerRelation::OtherPlayer) => {
                                                card_obj.owner() != active.controller
                                            }
                                            Some(
                                                crate::program::PlayerRelation::AnyParticipant,
                                            ) => true,
                                        };
                                        let filter_ok = evaluated.as_ref().is_some_and(|eval| {
                                            eval.get(*id).is_some_and(|view| {
                                                self.matches_object_filter(
                                                    **filter,
                                                    view,
                                                    active.controller,
                                                    active.source_object,
                                                    &empty_excluded,
                                                    eval,
                                                )
                                            })
                                        });
                                        owner_ok && filter_ok
                                    }
                                    _ => false,
                                };
                                if subject_ok {
                                    *dest = match ability.replace_with {
                                        crate::program::PublicZoneDestination::Library => {
                                            if extra.as_deref().and_then(|e| e.library_placement)
                                                == Some(crate::program::LibraryPlacement::Bottom)
                                            {
                                                ObjectDestination::LibraryBottom
                                            } else {
                                                ObjectDestination::LibraryTop
                                            }
                                        }
                                        crate::program::PublicZoneDestination::Exile => {
                                            ObjectDestination::Exile
                                        }
                                        crate::program::PublicZoneDestination::Hand => {
                                            ObjectDestination::Hand
                                        }
                                        _ => *dest,
                                    };
                                    break;
                                }
                            }
                        }
                        let exile_reason = if *link_group
                            == Some(crate::program::LinkedExileGroup::Champion)
                            && let Some(src) = source_id
                        {
                            ZoneReason::Champion { source: src }
                        } else {
                            ZoneReason::ExiledByEffect
                        };
                        let sequential_exile = matches!(
                            spec.source,
                            crate::toolbox::ObjectQuery::ZoneScan {
                                slice: crate::toolbox::QuerySlice::UntilMatch { .. },
                                ..
                            }
                        ) && to_move.len() > 1;
                        let movements = if sequential_exile {
                            // CR 603.2c / 701.13a: "Exile cards from the top of your library until..."
                            // exiles one card at a time, emitting a separate exile event per card.
                            let mut all_moves = Vec::with_capacity(to_move.len());
                            for item in &to_move {
                                let step_before = self.rules_snapshot(None)?;
                                let step_moves =
                                    self.move_zone_op_batch(std::slice::from_ref(item))?;
                                self.emit_zone_op_moves(
                                    entry,
                                    index,
                                    &step_before,
                                    &step_moves,
                                    exile_reason,
                                    ctx.append,
                                )?;
                                all_moves.extend(step_moves);
                            }
                            all_moves
                        } else {
                            let before = self.rules_snapshot(None)?;
                            let movements = self.move_zone_op_batch(&to_move)?;
                            self.emit_zone_op_moves(
                                entry,
                                index,
                                &before,
                                &movements,
                                exile_reason,
                                ctx.append,
                            )?;
                            movements
                        };
                        newly_exiled = movements
                            .iter()
                            .flat_map(crate::object_identity::ObjectMovement::arrivals)
                            .collect();
                        if matches!(delayed_return, Some(DelayedReturnTiming::UntilSourceLeaves)) {
                            for m in &movements {
                                if matches!(m.before.zone(), ObjectZone::Hand(_))
                                    && m.after.zone() == ObjectZone::Exile
                                {
                                    self.characteristics
                                        .linked_exile_return_to_hand
                                        .insert(m.after.id());
                                }
                            }
                        }
                        moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                        moved_ids.extend(newly_exiled.iter().copied());
                        if matches!(
                            self.payloads
                                .get(&entry.id())
                                .and_then(StackPayload::instructions)
                                .and_then(|ops| ops.get(index + 1)),
                            Some(Instruction::ZoneOp(next_spec))
                                if matches!(
                                    next_spec.destination,
                                    ZoneDest::Delayed(
                                        crate::toolbox::DelayedZoneAction::ReturnExiledTargetCohort {
                                            ..
                                        }
                                    )
                                )
                        ) {
                            let flickered: Vec<ObjectId> = movements
                                .iter()
                                .filter(|m| m.after.zone() == ObjectZone::Exile)
                                .flat_map(crate::object_identity::ObjectMovement::arrivals)
                                .filter(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|card| card.card_id().is_some())
                                })
                                .collect();
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.impulse.flickered = flickered;
                            }
                        }
                    }
                    moved_pre_ids.extend(already_exiled.iter().copied());
                    moved_ids.extend(already_exiled.iter().copied());
                    let exiler_seat = match &spec.actor {
                        Some(sel) => self
                            .eval_player_selector_at(
                                controller,
                                Some(entry),
                                sel,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                            .unwrap_or(controller),
                        None => controller,
                    };
                    for &exiled_id in newly_exiled.iter().chain(&already_exiled) {
                        self.record_exiled_by_source_name(exiled_id, source_id, Some(entry.id()));
                        self.object_tags.set(
                            exiled_id,
                            TagKey::Label("exiled_by".to_owned()),
                            TagValue::Seat(exiler_seat),
                        );
                        if *face_down {
                            self.face_down_exile.insert(exiled_id, viewer_seat);
                        }
                        if *link_to_source && let Some(src) = source_id {
                            let linked = self.characteristics.linked_exiles.entry(src).or_default();
                            if !linked.contains(&exiled_id) {
                                linked.push(exiled_id);
                            }
                            if !matches!(
                                delayed_return,
                                Some(DelayedReturnTiming::UntilSourceLeaves)
                            ) {
                                self.characteristics
                                    .linked_exile_no_auto_return
                                    .insert(exiled_id);
                            }
                            self.object_tags.set(
                                exiled_id,
                                TagKey::LinkedSource(src),
                                TagValue::Object(src),
                            );
                        }
                        if let Some(group) = link_group
                            && let Some(src) = source_id
                        {
                            self.independent_exile_links
                                .entry((src, *group))
                                .or_default()
                                .insert(exiled_id);
                        }
                        if let Some(grant) = &spec.post_exile_grant
                            && let Some(owner) =
                                self.window.cards().get(exiled_id).map(|c| c.owner())
                        {
                            self.grant_card_play_permission(crate::effects::CardPlayPermission {
                                zone: crate::effects::CardPlayZone::Exile,
                                object: exiled_id,
                                player: owner,
                                duration: crate::effects::CardPlayDuration::WhileInZone,
                                any_color: false,
                                any_type: false,
                                free: false,
                                cast_only: true,
                                one_shot_group: None,
                                alt_cost: Some(grant.owner_alt_cost.clone()),
                                exile_if_would_go_to_graveyard: false,
                                cost_reduction: None,
                            });
                        }
                    }
                    if let Some(grant) = &spec.post_exile_grant
                        && let Some(action) = &grant.keyword_action
                        && !newly_exiled.is_empty()
                    {
                        let before_kw = self.rules_snapshot(None)?;
                        let action = action.clone();
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before_kw,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![RulesOccurrence::KeywordActionPerformed {
                                    player: controller,
                                    action,
                                }])
                            },
                        )?;
                    }
                    if let Some(timing) = delayed_return
                        && !newly_exiled.is_empty()
                    {
                        match timing {
                            DelayedReturnTiming::Immediately => {
                                self.begin_linked_cohort_return(
                                    LinkedReturnOrigin::ChosenExile {
                                        controller: None,
                                        tapped: false,
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    newly_exiled.clone(),
                                    ctx.append,
                                )?;
                            }
                            DelayedReturnTiming::NextEndStep => {
                                let snapshot = self.rules_snapshot(None)?;
                                let appearance = source_id
                                    .and_then(|sid| {
                                        snapshot.view().appearance(sid).or_else(|| {
                                            self.departed_reflexive_sources.get(&sid).cloned()
                                        })
                                    })
                                    .or_else(|| {
                                        self.execution_bindings(entry.id())
                                            .and_then(|b| b.trigger.as_ref())
                                            .map(|t| t.source.clone())
                                    });
                                if let Some(app) = appearance {
                                    self.triggers.delay_step_body(
                                        app,
                                        entry.controller(),
                                        crate::turn::Step::End,
                                        false,
                                        Box::new(ExecutableBody::new(
                                            BodyTarget::None,
                                            vec![Instruction::ZoneOp(Box::new(
                                                ZoneOpSpec::return_fixed_to_battlefield(
                                                    newly_exiled.clone(),
                                                    false,
                                                ),
                                            ))],
                                        )),
                                    );
                                }
                            }
                            DelayedReturnTiming::UntilSourceLeaves => {
                                if !*link_to_source && let Some(src) = source_id {
                                    self.characteristics
                                        .linked_exiles
                                        .entry(src)
                                        .or_default()
                                        .extend(newly_exiled.iter().copied());
                                }
                            }
                            DelayedReturnTiming::UntilOpponentBecomesMonarch => {
                                for &exiled_id in &newly_exiled {
                                    self.monarch_linked_exiles
                                        .push((exiled_id, entry.controller()));
                                }
                            }
                            DelayedReturnTiming::LinkedGroup(group) => {
                                if link_group.is_none()
                                    && let Some(src) = source_id
                                {
                                    self.independent_exile_links
                                        .entry((src, *group))
                                        .or_default()
                                        .extend(newly_exiled.iter().copied());
                                }
                            }
                        }
                    }
                    if !skip_until_leaves
                        && matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
                    {
                        moved_copies += self.move_targeted_spell_copies(
                            entry,
                            index,
                            ObjectDestination::Exile,
                        )?;
                    }
                } else if !skip_until_leaves
                    && matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
                {
                    moved_copies +=
                        self.move_targeted_spell_copies(entry, index, ObjectDestination::Exile)?;
                }
            }
            ZoneDest::Hand => {
                let resumed_zone_op = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.pending_zone_op_batch.take())
                    .map(|b| *b);
                let mut deferred_self = false;
                let (mut to_move, batch_opt) = if let Some(resumed) = resumed_zone_op {
                    (resumed.to_move, Some(resumed.batch))
                } else {
                    let to_move: Vec<(ObjectId, ObjectDestination)> = selected
                        .iter()
                        .copied()
                        .filter(|id| {
                            if Some(*id) == resolving_spell_id {
                                deferred_self = true;
                                false
                            } else {
                                self.window.cards().get(*id).is_some_and(|obj| {
                                    !self.window.cards().is_departed_token_or_copy(obj)
                                })
                            }
                        })
                        .map(|id| (id, ObjectDestination::Hand))
                        .collect();
                    let has_commander = to_move.iter().any(|(id, _)| {
                        self.window.cards().get(*id).is_some_and(|obj| {
                            obj.component_origins().any(|origin| match origin {
                                crate::object_identity::ObjectOrigin::Card(cid) => {
                                    self.commanders.contains_key(cid)
                                }
                                _ => false,
                            })
                        })
                    });
                    let created_batch = if has_commander {
                        let intents: Vec<_> = to_move
                            .iter()
                            .map(|(obj_id, _)| zone_replacement::ZoneMoveIntent {
                                before: *obj_id,
                                reason: ZoneReason::ReturnToOwnersHand,
                            })
                            .collect();
                        Some(self.begin_zone_replacements_with_entry(
                            zone_replacement::AuthorizedZoneBatch {
                                cause: EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                action: ZoneActionKind::EffectReturnSelected,
                                intents,
                            },
                            None,
                        )?)
                    } else {
                        None
                    };
                    (to_move, created_batch)
                };
                if deferred_self
                    && let Some(StackPayload::Instructions(payload)) =
                        self.payloads.get_mut(&entry.id())
                {
                    payload.return_to_hand_on_resolve = true;
                    if let Some(sid) = resolving_spell_id {
                        moved_pre_ids.push(sid);
                        moved_ids.push(sid);
                    }
                }
                let mut commander_splits: Vec<(ObjectId, ObjectDestination)> = Vec::new();
                if let Some(mut batch) = batch_opt {
                    if let Some(EffectDecision::ZoneReplacement(zframe)) =
                        batch.progress(self.revision)?
                    {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.pending_zone_op_selected =
                                Some((selected.clone(), unchosen.clone()));
                            cur.pending_zone_op_batch = Some(Box::new(PendingZoneOpReplacement {
                                batch,
                                to_move,
                                awaiting_confirm_optional: None,
                            }));
                        }
                        return Ok(StepOutcome::Pending(EffectDecision::ZoneReplacement(
                            zframe,
                        )));
                    }
                    let mut remaining = Vec::with_capacity(to_move.len());
                    for (obj_id, mut dest) in to_move {
                        if let Ok(replaced) = batch.destination(obj_id) {
                            match replaced {
                                PublicZoneDestination::Command => {
                                    let is_combined = self
                                        .window
                                        .cards()
                                        .get(obj_id)
                                        .is_some_and(|obj| obj.component_origins().count() > 1);
                                    if is_combined {
                                        commander_splits.push((obj_id, dest));
                                        continue;
                                    }
                                    dest = ObjectDestination::Command;
                                }
                                PublicZoneDestination::Exile => {
                                    dest = ObjectDestination::Exile;
                                }
                                PublicZoneDestination::Graveyard => {
                                    dest = ObjectDestination::Graveyard;
                                }
                                _ => {}
                            }
                        }
                        remaining.push((obj_id, dest));
                    }
                    to_move = remaining;
                }
                self.apply_exile_if_leaves_replacement(&mut to_move);
                if !to_move.is_empty() || !commander_splits.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let mut movements = if !to_move.is_empty() {
                        self.move_zone_op_batch(&to_move)?
                    } else {
                        Vec::new()
                    };
                    if !commander_splits.is_empty() {
                        let commander_cards: BTreeSet<crate::object_identity::CardId> =
                            self.commanders.keys().copied().collect();
                        for (obj_id, orig_dest) in commander_splits {
                            let (window, mv) = self.window.record_commander_split_move(
                                obj_id,
                                orig_dest,
                                &commander_cards,
                            )?;
                            self.window = window;
                            movements.push(mv);
                        }
                    }
                    moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                    moved_ids.extend(movements.iter().map(|m| m.after.id()));
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        ZoneReason::ReturnToOwnersHand,
                        ctx.append,
                    )?;
                }
                if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                    moved_copies +=
                        self.move_targeted_spell_copies(entry, index, ObjectDestination::Hand)?;
                }
            }
            ZoneDest::Command => {
                let mut to_move: Vec<(ObjectId, ObjectDestination)> = selected
                    .iter()
                    .copied()
                    .filter(|id| self.window.cards().get(*id).is_some())
                    .map(|id| (id, ObjectDestination::Command))
                    .collect();
                self.apply_exile_if_leaves_replacement(&mut to_move);
                if !to_move.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_move)?;
                    moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                    moved_ids.extend(movements.iter().map(|m| m.after.id()));
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        ZoneReason::CommanderReturn,
                        ctx.append,
                    )?;
                }
            }
            ZoneDest::Ante => {
                if self.playing_for_ante {
                    let to_move: Vec<(ObjectId, ObjectDestination)> = selected
                        .iter()
                        .copied()
                        .filter(|id| self.window.cards().get(*id).is_some())
                        .map(|id| (id, ObjectDestination::Ante))
                        .collect();
                    if !to_move.is_empty() {
                        let before = self.rules_snapshot(None)?;
                        let movements = self.move_zone_op_batch(&to_move)?;
                        moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                        moved_ids.extend(movements.iter().map(|m| m.after.id()));
                        self.emit_zone_op_moves(
                            entry,
                            index,
                            &before,
                            &movements,
                            ZoneReason::CommanderReturn,
                            ctx.append,
                        )?;
                    }
                }
            }
            ZoneDest::OutsideTheGame => {
                let to_move: Vec<(ObjectId, ObjectDestination)> = selected
                    .iter()
                    .copied()
                    .filter(|id| self.window.cards().get(*id).is_some())
                    .map(|id| (id, ObjectDestination::OutsideTheGame))
                    .collect();
                if !to_move.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_move)?;
                    moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                    moved_ids.extend(movements.iter().map(|m| m.after.id()));
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        ZoneReason::CommanderReturn,
                        ctx.append,
                    )?;
                }
            }
            ZoneDest::AbsolutelyRemovedFromTheFreakingGameForever => {
                let to_move: Vec<(ObjectId, ObjectDestination)> = selected
                    .iter()
                    .copied()
                    .filter(|id| self.window.cards().get(*id).is_some())
                    .map(|id| {
                        (
                            id,
                            ObjectDestination::AbsolutelyRemovedFromTheFreakingGameForever,
                        )
                    })
                    .collect();
                if !to_move.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_move)?;
                    moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                    moved_ids.extend(movements.iter().map(|m| m.after.id()));
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        ZoneReason::CommanderReturn,
                        ctx.append,
                    )?;
                }
            }
            ZoneDest::Library { position } => {
                let effective_pos = chosen_library_pos.as_ref().unwrap_or(position);
                let mut nth_offset: Option<usize> = None;
                let (dest, placement) = match effective_pos {
                    LibraryOrderPos::Top => (ObjectDestination::LibraryTop, LibraryPlacement::Top),
                    LibraryOrderPos::Bottom
                    | LibraryOrderPos::ShuffleInto
                    | LibraryOrderPos::ShuffleIntoTransformed => {
                        (ObjectDestination::LibraryBottom, LibraryPlacement::Bottom)
                    }
                    LibraryOrderPos::BottomRandom => (
                        ObjectDestination::LibraryBottom,
                        LibraryPlacement::BottomRandom,
                    ),
                    LibraryOrderPos::NthFromTop(expr) => {
                        let offset = self
                            .resolve_value_expr_with_source(
                                controller,
                                expr,
                                self.resolution_cursor(),
                                source_id,
                            )?
                            .to_usize()
                            .unwrap_or(0);
                        nth_offset = Some(offset);
                        // NthFromTop is 1-based (1 = top); LibraryFromTop / FromTop are 0-based.
                        let offset_u8 = u8::try_from(offset.saturating_sub(1)).unwrap_or(u8::MAX);
                        (
                            ObjectDestination::LibraryFromTop(offset_u8),
                            LibraryPlacement::FromTop(offset_u8),
                        )
                    }
                    LibraryOrderPos::ChoiceTopOrBottom { .. } => {
                        (ObjectDestination::LibraryTop, LibraryPlacement::Top)
                    }
                };
                let resumed_zone_op = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.pending_zone_op_batch.take())
                    .map(|b| *b);
                let mut deferred_self = false;
                let mut same_zone_by_owner: BTreeMap<SeatId, Vec<ObjectId>> = BTreeMap::new();
                let (mut to_move, batch_opt) = if let Some(resumed) = resumed_zone_op {
                    if matches!(
                        effective_pos,
                        LibraryOrderPos::ShuffleInto | LibraryOrderPos::ShuffleIntoTransformed
                    ) {
                        for &(obj_id, _) in &resumed.to_move {
                            if let Some(obj) = self.window.cards().get(obj_id) {
                                shuffle_owners.insert(obj.owner());
                            }
                        }
                    }
                    (resumed.to_move, Some(resumed.batch))
                } else {
                    let mut to_move = Vec::new();
                    for &id in &selected {
                        if Some(id) == resolving_spell_id {
                            deferred_self = true;
                            if matches!(
                                effective_pos,
                                LibraryOrderPos::ShuffleInto
                                    | LibraryOrderPos::ShuffleIntoTransformed
                            ) && let Some(obj) = self.window.cards().get(id)
                            {
                                shuffle_owners.insert(obj.owner());
                            }
                            continue;
                        }
                        if let Some(obj) = self.window.cards().get(id) {
                            if self.window.cards().is_departed_token_or_copy(obj) {
                                continue;
                            }
                            if matches!(
                                effective_pos,
                                LibraryOrderPos::ShuffleInto
                                    | LibraryOrderPos::ShuffleIntoTransformed
                            ) {
                                shuffle_owners.insert(obj.owner());
                            }
                            if obj.zone() == ObjectZone::Library(obj.owner()) {
                                same_zone_by_owner.entry(obj.owner()).or_default().push(id);
                            } else {
                                to_move.push((id, dest));
                            }
                        }
                    }
                    let has_commander = to_move.iter().any(|(id, _)| {
                        self.window.cards().get(*id).is_some_and(|obj| {
                            obj.component_origins().any(|origin| match origin {
                                crate::object_identity::ObjectOrigin::Card(cid) => {
                                    self.commanders.contains_key(cid)
                                }
                                _ => false,
                            })
                        })
                    });
                    let created_batch = if has_commander {
                        let intents: Vec<_> = to_move
                            .iter()
                            .map(|(obj_id, _)| zone_replacement::ZoneMoveIntent {
                                before: *obj_id,
                                reason: ZoneReason::PutIntoOwnersLibrary(placement),
                            })
                            .collect();
                        Some(self.begin_zone_replacements_with_entry(
                            zone_replacement::AuthorizedZoneBatch {
                                cause: EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                action: ZoneActionKind::EffectPutIntoLibrary,
                                intents,
                            },
                            None,
                        )?)
                    } else {
                        None
                    };
                    (to_move, created_batch)
                };
                if deferred_self
                    && let Some(StackPayload::Instructions(payload)) =
                        self.payloads.get_mut(&entry.id())
                {
                    payload.library_on_resolve = Some(placement);
                    if matches!(effective_pos, LibraryOrderPos::ShuffleIntoTransformed) {
                        payload.shuffle_transformed_on_resolve = true;
                    }
                    if let Some(sid) = resolving_spell_id {
                        moved_pre_ids.push(sid);
                        moved_ids.push(sid);
                    }
                }
                let mut commander_splits: Vec<(ObjectId, ObjectDestination)> = Vec::new();
                if let Some(mut batch) = batch_opt {
                    if let Some(EffectDecision::ZoneReplacement(zframe)) =
                        batch.progress(self.revision)?
                    {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.pending_zone_op_selected =
                                Some((selected.clone(), unchosen.clone()));
                            cur.pending_zone_op_batch = Some(Box::new(PendingZoneOpReplacement {
                                batch,
                                to_move,
                                awaiting_confirm_optional: None,
                            }));
                        }
                        return Ok(StepOutcome::Pending(EffectDecision::ZoneReplacement(
                            zframe,
                        )));
                    }
                    let mut remaining = Vec::with_capacity(to_move.len());
                    for (obj_id, mut move_dest) in to_move {
                        if let Ok(replaced) = batch.destination(obj_id) {
                            match replaced {
                                PublicZoneDestination::Command => {
                                    let is_combined = self
                                        .window
                                        .cards()
                                        .get(obj_id)
                                        .is_some_and(|obj| obj.component_origins().count() > 1);
                                    if is_combined {
                                        commander_splits.push((obj_id, move_dest));
                                        continue;
                                    }
                                    move_dest = ObjectDestination::Command;
                                }
                                PublicZoneDestination::Exile => {
                                    move_dest = ObjectDestination::Exile;
                                }
                                PublicZoneDestination::Graveyard => {
                                    move_dest = ObjectDestination::Graveyard;
                                }
                                PublicZoneDestination::Hand => {
                                    move_dest = ObjectDestination::Hand;
                                }
                                _ => {}
                            }
                        }
                        remaining.push((obj_id, move_dest));
                    }
                    to_move = remaining;
                }
                for (owner, ids) in same_zone_by_owner {
                    match effective_pos {
                        LibraryOrderPos::Top | LibraryOrderPos::ChoiceTopOrBottom { .. } => {
                            self.reorder_library_cards(owner, entry.id(), &ids, true, None)?;
                        }
                        LibraryOrderPos::Bottom | LibraryOrderPos::BottomRandom => {
                            self.reorder_library_cards(owner, entry.id(), &ids, false, None)?;
                        }
                        LibraryOrderPos::NthFromTop(_) => {
                            self.reorder_library_cards(owner, entry.id(), &ids, true, nth_offset)?;
                        }
                        LibraryOrderPos::ShuffleInto | LibraryOrderPos::ShuffleIntoTransformed => {
                            self.reorder_library_cards(owner, entry.id(), &ids, false, None)?;
                        }
                    }
                    moved_pre_ids.extend(ids.iter().copied());
                    moved_ids.extend(ids);
                }
                self.apply_exile_if_leaves_replacement(&mut to_move);
                if !to_move.is_empty() || !commander_splits.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let mut movements = if !to_move.is_empty() {
                        self.move_zone_op_batch(&to_move)?
                    } else {
                        Vec::new()
                    };
                    if !commander_splits.is_empty() {
                        let commander_cards: BTreeSet<crate::object_identity::CardId> =
                            self.commanders.keys().copied().collect();
                        for (obj_id, orig_dest) in commander_splits {
                            let (window, mv) = self.window.record_commander_split_move(
                                obj_id,
                                orig_dest,
                                &commander_cards,
                            )?;
                            self.window = window;
                            movements.push(mv);
                        }
                    }
                    if matches!(effective_pos, LibraryOrderPos::ShuffleIntoTransformed) {
                        for m in &movements {
                            let _ = self.window.set_transformed_in_zone(m.after.id(), true);
                        }
                    }
                    moved_pre_ids.extend(movements.iter().map(|m| m.before.id()));
                    moved_ids.extend(movements.iter().map(|m| m.after.id()));
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        ZoneReason::PutIntoOwnersLibrary(placement),
                        ctx.append,
                    )?;
                }
                if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                    moved_copies += self.move_targeted_spell_copies(entry, index, dest)?;
                }
            }
            ZoneDest::Battlefield {
                controller: dest_ctrl,
                tapped,
                attacking,
                transformed,
                face_down,
                entering_counters,
                attach_to,
            } => {
                let explicit_ctrl = match dest_ctrl {
                    ZoneController::Owner => None,
                    ZoneController::Player(sel) => self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            sel,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next(),
                };
                let attach_hosts: Vec<ObjectId> = match attach_to {
                    Some(q) => self.eval_object_query_at(
                        controller,
                        Some(entry),
                        q,
                        self.resolution_cursor(),
                    )?,
                    None => Vec::new(),
                };
                let attach_host = attach_hosts.first().copied();
                let blocking_target: Option<ObjectId> = match spec.blocking_attacker.as_ref() {
                    Some(q) => self
                        .eval_object_query_at(controller, Some(entry), q, self.resolution_cursor())?
                        .into_iter()
                        .next(),
                    None => None,
                };
                let mut evaluated_counters: Vec<(CounterKind, RulesInteger)> = Vec::new();
                for (ck, expr) in entering_counters {
                    let amt = self.resolve_value_expr_with_source(
                        controller,
                        expr,
                        self.resolution_cursor(),
                        source_id,
                    )?;
                    if amt.is_positive() {
                        evaluated_counters.push((*ck, amt));
                    }
                }
                let eval_entry = self.evaluated_characteristics()?;
                let active_plane_ids: Vec<ObjectId> = self
                    .planechase
                    .as_ref()
                    .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
                    .unwrap_or_default();
                let active_player = self.window.active_player();
                let mut to_move = Vec::new();
                for &id in &selected {
                    if let Some(obj) = self.window.cards().get(id) {
                        if self.window.cards().is_departed_token_or_copy(obj) {
                            continue;
                        }
                        // CR 304.4 / 307.4 / 400.4a / 712.14a: Instant and sorcery cards can't
                        // enter the battlefield face up; they remain in their previous zone.
                        if face_down.is_none() {
                            let entering_prog = self.copiable_program(id).map(|p| {
                                if *transformed {
                                    p.back_face().unwrap_or(p)
                                } else {
                                    p
                                }
                            });
                            if entering_prog.is_some_and(|p| {
                                (p.card_types.contains(&crate::program::CardType::Instant)
                                    || p.card_types.contains(&crate::program::CardType::Sorcery))
                                    && !p.card_types.iter().any(|t| {
                                        matches!(
                                            t,
                                            crate::program::CardType::Artifact
                                                | crate::program::CardType::Battle
                                                | crate::program::CardType::Creature
                                                | crate::program::CardType::Enchantment
                                                | crate::program::CardType::Land
                                                | crate::program::CardType::Planeswalker
                                        )
                                    })
                            }) {
                                continue;
                            }
                        }
                        let from_zone = obj.zone();
                        if from_zone == ObjectZone::Battlefield {
                            continue;
                        }
                        let matches_prohibition =
                            |ab: &crate::characteristics::StaticContinuousAbility,
                             rule_ctrl: SeatId,
                             rule_source: Option<ObjectId>| {
                                let crate::characteristics::StaticContinuousAbility::ZoneEntryProhibition {
                                    filter,
                                    from_zones,
                                    ..
                                } = ab
                                else {
                                    return false;
                                };
                                let zone_matches = from_zones.is_empty()
                                    || from_zones.iter().any(|z| {
                                        matches!(
                                            (z, from_zone),
                                            (
                                                crate::program::ZoneKind::Graveyard,
                                                ObjectZone::Graveyard(_),
                                            ) | (
                                                crate::program::ZoneKind::Library,
                                                ObjectZone::Library(_),
                                            ) | (
                                                crate::program::ZoneKind::Hand,
                                                ObjectZone::Hand(_),
                                            ) | (
                                                crate::program::ZoneKind::Exile,
                                                ObjectZone::Exile,
                                            ) | (
                                                crate::program::ZoneKind::Stack,
                                                ObjectZone::Stack,
                                            ) | (
                                                crate::program::ZoneKind::Command,
                                                ObjectZone::Command,
                                            ) | (
                                                crate::program::ZoneKind::Battlefield,
                                                ObjectZone::Battlefield,
                                            )
                                        )
                                    });
                                if !zone_matches {
                                    return false;
                                }
                                let empty_subtypes = BTreeSet::new();
                                eval_entry.get(id).is_some_and(|cand| {
                                    self.matches_object_filter(
                                        **filter,
                                        cand,
                                        rule_ctrl,
                                        rule_source,
                                        &empty_subtypes,
                                        &eval_entry,
                                    )
                                })
                            };
                        let prohibited = eval_entry
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    || (p.zone == ObjectZone::Command
                                        && active_plane_ids.contains(&p.object))
                            })
                            .any(|p| {
                                if p.zone == ObjectZone::Command {
                                    p.printed_text
                                        .continuous
                                        .as_deref()
                                        .into_iter()
                                        .chain(&p.printed_text.additional_battlefield_abilities)
                                        .any(|ab| {
                                            matches_prohibition(ab, active_player, Some(p.object))
                                        })
                                } else {
                                    let Some(rule_ctrl) = p.controller else {
                                        return false;
                                    };
                                    p.active_battlefield_rules().any(|ab| {
                                        matches_prohibition(ab, rule_ctrl, Some(p.object))
                                    })
                                }
                            })
                            || self.temporary_rules.iter().any(|active| {
                                let crate::program::TemporaryRuleKind::TemporaryStatic {
                                    ability,
                                    ..
                                } = &active.rule
                                else {
                                    return false;
                                };
                                matches_prohibition(
                                    ability.as_ref(),
                                    active.controller,
                                    active.source_object,
                                )
                            });
                        if prohibited {
                            continue;
                        }
                        let seat = explicit_ctrl.unwrap_or_else(|| obj.owner());
                        if attach_to.is_some()
                            && let Some(view) = eval_entry.get(id)
                            && matches!(
                                view.attachment_kind
                                    .clone()
                                    .or_else(|| self.attachment_kind(id)),
                                Some(crate::attachment::AttachmentKind::Aura(_))
                            )
                            && !attach_hosts.iter().any(|&host| {
                                self.aura_can_enchant_object(view, host, seat, &eval_entry)
                            })
                        {
                            continue;
                        }
                        to_move.push((id, ObjectDestination::Battlefield { controller: seat }));
                    }
                }
                let resumed_zone_op = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.pending_zone_op_batch.take())
                    .map(|b| *b);
                let (mut to_move, mut replacement_batch) = if let Some(resumed) = resumed_zone_op {
                    (resumed.to_move, Some(resumed.batch))
                } else {
                    (to_move, None)
                };
                if !to_move.is_empty() {
                    if replacement_batch.is_none() {
                        let mut entering_controllers = BTreeMap::new();
                        let mut intents = Vec::new();
                        for &(obj_id, dest) in &to_move {
                            if let ObjectDestination::Battlefield { controller: seat } = dest {
                                entering_controllers.insert(obj_id, seat);
                                intents.push(zone_replacement::ZoneMoveIntent {
                                    before: obj_id,
                                    reason: ZoneReason::ReturnFromGraveyardToBattlefield,
                                });
                            }
                        }
                        if !intents.is_empty() {
                            replacement_batch = Some(self.begin_zone_replacements_with_entry(
                                zone_replacement::AuthorizedZoneBatch {
                                    cause: EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    action: ZoneActionKind::EffectEnterBattlefield,
                                    intents,
                                },
                                Some(&entering_controllers),
                            )?);
                        }
                    }
                    if let Some(mut batch) = replacement_batch.take() {
                        if let Some(zframe) = batch.progress(self.revision)? {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.pending_zone_op_selected =
                                    Some((selected.clone(), unchosen.clone()));
                                cur.pending_zone_op_batch =
                                    Some(Box::new(PendingZoneOpReplacement {
                                        batch,
                                        to_move,
                                        awaiting_confirm_optional: None,
                                    }));
                            }
                            return Ok(StepOutcome::Pending(zframe));
                        }
                        self.prospective_entry_copies.extend(batch.entry_copies());
                        self.prospective_entry_controllers
                            .extend(batch.entry_controllers());
                        for (obj_id, dest) in &mut to_move {
                            if let Ok(replaced) = batch.destination(*obj_id) {
                                match replaced {
                                    PublicZoneDestination::Battlefield
                                    | PublicZoneDestination::Command => {}
                                    PublicZoneDestination::Exile => {
                                        *dest = ObjectDestination::Exile;
                                    }
                                    PublicZoneDestination::Graveyard => {
                                        *dest = ObjectDestination::Graveyard;
                                    }
                                    PublicZoneDestination::Hand => {
                                        *dest = ObjectDestination::Hand;
                                    }
                                    PublicZoneDestination::Library => {
                                        *dest = match self.library_placement_for(&batch, *obj_id) {
                                            Some(
                                                crate::program::LibraryPlacement::Bottom
                                                | crate::program::LibraryPlacement::BottomRandom,
                                            ) => ObjectDestination::LibraryBottom,
                                            Some(crate::program::LibraryPlacement::FromTop(
                                                offset,
                                            )) => ObjectDestination::LibraryFromTop(offset),
                                            _ => ObjectDestination::LibraryTop,
                                        };
                                    }
                                }
                            }
                        }
                        replacement_batch = Some(batch);
                    }
                    // CR 101.2 / CR 614.6: If a zone-entry prohibition (e.g. Grafdigger's Cage)
                    // kept an object in its current zone, drop it before prompting EntryChoice
                    // or calling move_zone_op_batch.
                    to_move.retain(|&(obj_id, dest)| {
                        self.window.cards().get(obj_id).is_some_and(|obj| {
                            let (target_zone, _) = dest.placement(obj.owner());
                            target_zone != obj.zone()
                                || matches!(target_zone, ObjectZone::Exile | ObjectZone::Command)
                        })
                    });

                    for &(obj_id, dest) in &to_move {
                        if let ObjectDestination::Battlefield { controller: seat } = dest
                            && !self.resolution_entry_choices.contains_key(&obj_id)
                            && let Some(eframe) = self.object_entry_choice_frame(seat, obj_id)?
                        {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.pending_zone_op_selected =
                                    Some((selected.clone(), unchosen.clone()));
                                if let Some(batch) = replacement_batch {
                                    cur.pending_zone_op_batch =
                                        Some(Box::new(PendingZoneOpReplacement {
                                            batch,
                                            to_move,
                                            awaiting_confirm_optional: None,
                                        }));
                                }
                                cur.pending_zone_op_entry_frame = Some(eframe.clone());
                            }
                            return Ok(StepOutcome::Pending(EffectDecision::EntryChoice(eframe)));
                        }
                    }

                    // Pre-settle any optional life-loss replacement for entering shocklands/boltlands
                    // BEFORE moving them onto the battlefield or publishing entry triggers (CR 614.12a / 616.1g).
                    for &(obj_id, dest) in &to_move {
                        if let ObjectDestination::Battlefield { controller: seat } = dest
                            && matches!(
                                self.resolution_entry_choices.get(&obj_id),
                                Some(crate::land::EntryChoice::PayLife(true))
                            )
                            && !self.entry_life_payment_settled_objects.contains(&obj_id)
                            && let Some(front) = self.prospective_definition(obj_id)
                        {
                            let land_face = if front
                                .has_type(crate::characteristics::CardType::Land)
                            {
                                front
                            } else if let Some(back) = front.modal_back.as_deref().filter(|back| {
                                back.has_type(crate::characteristics::CardType::Land)
                            }) {
                                back
                            } else {
                                front
                            };
                            let amount = land_face.permanent().and_then(|p| match p.entry_tap {
                                Some(crate::land::EntryTap::UnlessPayLife(amt)) => Some(amt),
                                _ => p.entry_tap_unless_pay_life,
                            });
                            if let Some(amount) = amount {
                                let evaluated = self.evaluated_characteristics()?;
                                if !self.entering_land_loses_printed_abilities(&evaluated, obj_id) {
                                    let payer = self
                                        .prospective_entry_controllers
                                        .get(&obj_id)
                                        .copied()
                                        .unwrap_or(seat);
                                    let cost: RulesInteger = i64::from(amount).into();
                                    if !cost.is_positive()
                                        || !self.can_pay_life_at(&evaluated, payer, &cost)
                                    {
                                        return Err(EffectError::InvalidCastResource);
                                    }
                                    if !self.pay_life_exile_top_active(&evaluated, payer, &cost) {
                                        let declined = self
                                            .entry_declined_life_replacements_by_object
                                            .get(&obj_id)
                                            .cloned()
                                            .unwrap_or_default();
                                        let mut adjustments = BTreeMap::from([(
                                            payer,
                                            crate::life::LifeAdjustment::Lose(cost),
                                        )]);
                                        let outcome = self.restrict_life_gains(
                                            &evaluated,
                                            &mut adjustments,
                                            &declined,
                                            Some(payer),
                                        )?;
                                        if let Some((opt_player, opt_adj, candidate)) =
                                            outcome.optional
                                        {
                                            let instruction_idx = self
                                                .resolution_cursor()
                                                .map_or(0, |c| c.instruction);
                                            if let Some(cur) = self.resolution_cursor_mut() {
                                                cur.pending_zone_op_selected =
                                                    Some((selected.clone(), unchosen.clone()));
                                                if let Some(batch) = replacement_batch {
                                                    cur.pending_zone_op_batch =
                                                        Some(Box::new(PendingZoneOpReplacement {
                                                            batch,
                                                            to_move,
                                                            awaiting_confirm_optional: None,
                                                        }));
                                                }
                                            }
                                            self.pending_life_replacement = Some(Box::new(
                                                super::super::event_replacement::PendingLifeReplacement {
                                                    cause: crate::occurrence::EventCause::Instruction {
                                                        entry: entry.id(),
                                                        instruction: instruction_idx,
                                                    },
                                                    player: opt_player,
                                                    adjustment: opt_adj,
                                                    event_amount: outcome.optional_event_amount,
                                                    candidate: Some(candidate),
                                                    order_candidates: Vec::new(),
                                                    remaining: BTreeMap::new(),
                                                    queued_events: Vec::new(),
                                                    declined,
                                                    entry_object: Some(obj_id),
                                                },
                                            ));
                                            let frame = self
                                                .pending_life_replacement_decision()
                                                .ok_or(EffectError::InconsistentProgram)?;
                                            return Ok(StepOutcome::Pending(frame));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let before = self.rules_snapshot(None)?;
                    let mut face_up_origins = BTreeMap::new();
                    if let Some(kind) = *face_down {
                        for (obj_id, dest) in &to_move {
                            if matches!(dest, ObjectDestination::Battlefield { .. })
                                && let Some(card) = self.window.cards().get(*obj_id).cloned()
                            {
                                face_up_origins.insert(*obj_id, card);
                                self.window.set_orientation(*obj_id, Some(kind))?;
                            }
                        }
                    }
                    let (window, mut movements) =
                        self.window.record_linked_return_moves(&to_move)?;
                    for movement in &mut movements {
                        if let Some(original) = face_up_origins.remove(&movement.before.id()) {
                            movement.before = original;
                        }
                    }
                    self.window = window;
                    let mut entered_bf_ids = Vec::new();
                    for mv in &mut movements {
                        if mv.after.zone() == ObjectZone::Battlefield {
                            let new_id = mv.after.id();
                            self.stage_resolution_entry_choice(mv.before.id(), new_id)?;
                            if *transformed
                                && self.window.transform(new_id).is_ok()
                                && let Some(updated) = self.window.cards().get(new_id).cloned()
                            {
                                mv.after = updated;
                            }
                            self.characteristics.register_battlefield_entry(new_id)?;
                            entered_bf_ids.push(new_id);
                        }
                    }
                    if *transformed
                        && !entered_bf_ids.is_empty()
                        && let Some(crate::effects::StackPayload::Instructions(payload)) =
                            self.payloads.get(&entry.id())
                        && !payload.exiled_cost_objects.is_empty()
                    {
                        let exiled_cost_ids: Vec<ObjectId> = payload
                            .exiled_cost_objects
                            .iter()
                            .copied()
                            .filter(|&id| {
                                self.window
                                    .cards()
                                    .get(id)
                                    .is_some_and(|c| c.zone() == ObjectZone::Exile)
                            })
                            .collect();
                        if !exiled_cost_ids.is_empty() {
                            for &new_id in &entered_bf_ids {
                                self.independent_exile_links
                                    .entry((new_id, crate::program::LinkedExileGroup::SourceLinked))
                                    .or_default()
                                    .extend(exiled_cost_ids.iter().copied());
                                let linked = self
                                    .characteristics
                                    .linked_exiles
                                    .entry(new_id)
                                    .or_default();
                                for &exiled_id in &exiled_cost_ids {
                                    if !linked.contains(&exiled_id) {
                                        linked.push(exiled_id);
                                    }
                                    self.characteristics
                                        .linked_exile_no_auto_return
                                        .insert(exiled_id);
                                }
                            }
                        }
                    }
                    if !entered_bf_ids.is_empty() {
                        // CR 306.5b / 614.12: When the returning effect simultaneously applies an
                        // indefinite Layer 4 type replacement to the returning permanent (e.g.,
                        // Vraska, the Silencer returning a planeswalker card as a non-planeswalker
                        // Treasure artifact), apply those Layer 4 type changes before initial entry
                        // counters (such as starting loyalty) are evaluated.
                        if let Some(Instruction::ApplyContinuous(next_spec)) = self
                            .payloads
                            .get(&entry.id())
                            .and_then(StackPayload::instructions)
                            .and_then(|ops| {
                                ops.get(index + 1..)
                                    .into_iter()
                                    .flatten()
                                    .take(4)
                                    .find(|ins| {
                                        !matches!(
                                            ins,
                                            Instruction::BindEnv { .. }
                                                | Instruction::BranchCondition { .. }
                                                | Instruction::Jump { .. }
                                        )
                                    })
                            })
                            && next_spec.condition.is_none()
                            && matches!(
                                next_spec.duration,
                                crate::characteristics::ResolvedDuration::NoStatedDuration
                            )
                            && next_spec.selector.as_ref().is_some_and(|sel| {
                                matches!(sel, crate::toolbox::ObjectQuery::LastMoved)
                                    || matches!(
                                        (sel, spec.bind_moved),
                                        (crate::toolbox::ObjectQuery::Bound(a), Some(b)) if *a == b
                                    )
                            })
                            && let crate::toolbox::ContinuousPayload::ResolvedParts(parts_spec) =
                                &next_spec.payload
                        {
                            let type_only_specs: Vec<crate::characteristics::ResolvedPartSpec> =
                                parts_spec
                                    .0
                                    .iter()
                                    .filter(|p| {
                                        matches!(
                                            p,
                                            crate::characteristics::ResolvedPartSpec::Type(_)
                                                | crate::characteristics::ResolvedPartSpec::TypeWithSubtypes { .. }
                                                | crate::characteristics::ResolvedPartSpec::Abilities(
                                                    crate::characteristics::AbilityChange {
                                                        removal: Some(_),
                                                        ..
                                                    }
                                                    | crate::characteristics::AbilityChange {
                                                        granted_attachment: Some(_),
                                                        ..
                                                    },
                                                )
                                        )
                                    })
                                    .cloned()
                                    .collect();
                            if !type_only_specs.is_empty()
                                && let Some(locals) =
                                    self.resolution_state().map(|r| r.locals().clone())
                            {
                                let type_parts_spec =
                                    crate::characteristics::ResolvedPartsSpec(type_only_specs);
                                for &new_id in &entered_bf_ids {
                                    if let Some(card) = self.window.cards().get(new_id) {
                                        let owner = card.owner();
                                        if let Ok(parts) = self.materialize_resolved_parts(
                                            entry,
                                            &type_parts_spec,
                                            &locals,
                                            owner,
                                            source_id,
                                        ) && !parts.0.is_empty()
                                        {
                                            let mut affected = BTreeSet::new();
                                            affected.insert(new_id);
                                            self.characteristics.add_effect_for_objects(
                                                entry.id(),
                                                affected,
                                                parts,
                                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                        self.apply_battlefield_entry_replacements(&entered_bf_ids)?;
                        for &new_id in &entered_bf_ids {
                            self.apply_entry_counters(
                                &before,
                                new_id,
                                PowerToughnessCounters::default(),
                                0,
                            )?;
                        }
                    }
                    for mv in &mut movements {
                        if mv.after.zone() != ObjectZone::Battlefield {
                            continue;
                        }
                        let new_id = mv.after.id();
                        if *tapped && let Ok(updated) = self.window.enter_tapped(new_id) {
                            mv.after = updated;
                        }
                        for (ck, amount) in &evaluated_counters {
                            match *ck {
                                CounterKind::PlusOne => {
                                    let _ = self.characteristics.place_counters(
                                        new_id,
                                        &PowerToughnessCounters {
                                            plus_one: amount.clone(),
                                            minus_one: 0.into(),
                                        },
                                    );
                                }
                                CounterKind::MinusOne => {
                                    let _ = self.characteristics.place_counters(
                                        new_id,
                                        &PowerToughnessCounters {
                                            plus_one: 0.into(),
                                            minus_one: amount.clone(),
                                        },
                                    );
                                }
                                other => {
                                    if let Some(map) =
                                        self.characteristics.named_permanent_counters_mut(other)
                                    {
                                        let cur =
                                            map.get(&new_id).cloned().unwrap_or_else(|| 0.into());
                                        map.insert(new_id, cur.plus(amount));
                                    }
                                    if other.keyword_counter_ability().is_some() {
                                        self.characteristics.refresh_keyword_counter_grant(
                                            entry.id(),
                                            new_id,
                                            other,
                                        )?;
                                    }
                                }
                            }
                        }
                        if spec.enter_with_noted_counters
                            && let Some(noted) = self
                                .characteristics
                                .noted_counters_by_exiled_card
                                .remove(&mv.before.id())
                        {
                            for (ck, amt) in noted {
                                if !amt.is_positive() {
                                    continue;
                                }
                                match ck {
                                    CounterKind::PlusOne => {
                                        let _ = self.characteristics.place_counters(
                                            new_id,
                                            &PowerToughnessCounters {
                                                plus_one: amt,
                                                minus_one: 0.into(),
                                            },
                                        );
                                    }
                                    CounterKind::MinusOne => {
                                        let _ = self.characteristics.place_counters(
                                            new_id,
                                            &PowerToughnessCounters {
                                                plus_one: 0.into(),
                                                minus_one: amt,
                                            },
                                        );
                                    }
                                    other => {
                                        if let Some(map) =
                                            self.characteristics.named_permanent_counters_mut(other)
                                        {
                                            let cur = map
                                                .get(&new_id)
                                                .cloned()
                                                .unwrap_or_else(|| 0.into());
                                            map.insert(new_id, cur.plus(&amt));
                                        }
                                        if other.keyword_counter_ability().is_some() {
                                            self.characteristics.refresh_keyword_counter_grant(
                                                entry.id(),
                                                new_id,
                                                other,
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                        if !spec.conditional_entering_counters.is_empty()
                            && let Ok(post_eval) = self.evaluated_characteristics()
                            && let Some(view) = post_eval.get(new_id)
                        {
                            for (cond_filter, ck, amt_expr) in &spec.conditional_entering_counters {
                                if !self.matches_object_filter(
                                    *cond_filter,
                                    view,
                                    controller,
                                    source_id,
                                    &BTreeSet::new(),
                                    &post_eval,
                                ) {
                                    continue;
                                }
                                let amt = self.resolve_value_expr_with_source(
                                    controller,
                                    amt_expr,
                                    self.resolution_cursor(),
                                    source_id,
                                )?;
                                if !amt.is_positive() {
                                    continue;
                                }
                                match *ck {
                                    CounterKind::PlusOne => {
                                        let _ = self.characteristics.place_counters(
                                            new_id,
                                            &PowerToughnessCounters {
                                                plus_one: amt,
                                                minus_one: 0.into(),
                                            },
                                        );
                                    }
                                    CounterKind::MinusOne => {
                                        let _ = self.characteristics.place_counters(
                                            new_id,
                                            &PowerToughnessCounters {
                                                plus_one: 0.into(),
                                                minus_one: amt,
                                            },
                                        );
                                    }
                                    other => {
                                        if let Some(map) =
                                            self.characteristics.named_permanent_counters_mut(other)
                                        {
                                            let cur = map
                                                .get(&new_id)
                                                .cloned()
                                                .unwrap_or_else(|| 0.into());
                                            map.insert(new_id, cur.plus(&amt));
                                        }
                                        if other.keyword_counter_ability().is_some() {
                                            self.characteristics.refresh_keyword_counter_grant(
                                                entry.id(),
                                                new_id,
                                                other,
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(chosen_host) =
                            self.resolution_aura_choices.remove(&mv.before.id())
                        {
                            let _ = self.attach_if_legal(entry.id(), new_id, chosen_host);
                        } else if let Some(host) = attach_hosts
                            .iter()
                            .copied()
                            .find(|&h| {
                                self.evaluated_characteristics().ok().is_some_and(|ev| {
                                    ev.get(new_id).is_some_and(|v| {
                                        if matches!(
                                            v.attachment_kind
                                                .clone()
                                                .or_else(|| self.attachment_kind(new_id)),
                                            Some(crate::attachment::AttachmentKind::Aura(_))
                                        ) {
                                            self.aura_can_enchant_object(
                                                v,
                                                h,
                                                v.controller.unwrap_or(controller),
                                                &ev,
                                            )
                                        } else {
                                            true
                                        }
                                    })
                                })
                            })
                            .or(attach_host)
                        {
                            let _ =
                                self.attach_if_legal(entry.id(), new_id, TargetRef::Object(host));
                        }
                        if *attacking
                            && self.combat.is_some()
                            && let Some(ctrl) = self
                                .window
                                .cards()
                                .get(new_id)
                                .and_then(GameObject::controller)
                                .filter(|&ctrl| self.is_active_seat(ctrl))
                            && let Ok(current_eval) = self.evaluated_characteristics()
                            && let Ok(defenders) = self.attack_destinations(ctrl, &current_eval)
                        {
                            let preferred_seats: Option<Vec<SeatId>> =
                                spec.attacking_defender.as_ref().and_then(|sel| {
                                    self.eval_player_selector_at(
                                        entry.controller(),
                                        Some(entry),
                                        sel,
                                        self.resolution_cursor(),
                                    )
                                    .ok()
                                });
                            let chosen = preferred_seats
                                .as_ref()
                                .and_then(|seats| {
                                    defenders
                                        .iter()
                                        .find(|&(_, seat)| seats.contains(seat))
                                        .map(|(&t, &s)| (t, s))
                                })
                                .or_else(|| defenders.first_key_value().map(|(&t, &s)| (t, s)));
                            if let Some((target, seat)) = chosen {
                                let _ = self.put_attacking_at(new_id, seat, target);
                            }
                        }
                        if let Some(attacker_id) = blocking_target {
                            let _ = self.put_blocking(new_id, attacker_id);
                        }
                    }
                    moved_pre_ids = movements.iter().map(|m| m.before.id()).collect();
                    moved_ids = movements.iter().map(|m| m.after.id()).collect();
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        ZoneReason::ReturnFromGraveyardToBattlefield,
                        ctx.append,
                    )?;
                    if let Some(batch) = replacement_batch.as_ref() {
                        self.apply_zone_replacement_extras_from_movements(
                            Some(batch),
                            &movements,
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )?;
                    }
                    if !entered_bf_ids.is_empty() {
                        self.apply_entry_excess_sacrifice_replacements(
                            &entered_bf_ids,
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )?;
                    }
                }
            }
            ZoneDest::ExileOnResolve { on_exiled } => {
                let rider_appearance = if on_exiled.is_some() {
                    let snapshot = self.rules_snapshot(None)?;
                    source_id
                        .and_then(|sid| snapshot.view().appearance(sid))
                        .or_else(|| {
                            self.execution_bindings(entry.id())
                                .and_then(|b| b.trigger.as_ref())
                                .map(|t| t.source.clone())
                        })
                } else {
                    None
                };
                for &obj_id in &selected {
                    let target_entry_id = self
                        .window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .find(|e| matches!(e.kind(), StackKind::CardSpell(id) if *id == obj_id))
                        .map(crate::stack_window::StackEntry::id);
                    if let Some(eid) = target_entry_id
                        && let Some(StackPayload::Instructions(payload)) =
                            self.payloads.get_mut(&eid)
                    {
                        payload.exile_on_resolve = true;
                        if let (Some(body), Some(appearance)) =
                            (on_exiled.as_deref(), rider_appearance.as_ref())
                        {
                            payload.exile_on_resolve_riders.push((
                                appearance.clone(),
                                controller,
                                body.clone(),
                            ));
                        }
                        moved_pre_ids.push(obj_id);
                        moved_ids.push(obj_id);
                    }
                }
            }
            ZoneDest::SwapZones { other } => {
                let crate::toolbox::ObjectQuery::ZoneScan {
                    zone: from_zone, ..
                } = &spec.source
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                fn zone_player(
                    z: &crate::toolbox::QueryZone,
                ) -> Option<&crate::toolbox::PlayerSelector> {
                    match z {
                        crate::toolbox::QueryZone::Hand(p)
                        | crate::toolbox::QueryZone::Library(p)
                        | crate::toolbox::QueryZone::Graveyard(p)
                        | crate::toolbox::QueryZone::ExileOwnedBy(p)
                        | crate::toolbox::QueryZone::BattlefieldControlledBy(p)
                        | crate::toolbox::QueryZone::OutsideTheGame(p) => Some(p.as_ref()),
                        _ => None,
                    }
                }
                let seat = match zone_player(from_zone).or_else(|| zone_player(other)) {
                    Some(sel) => self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            sel,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                        .unwrap_or(controller),
                    None => controller,
                };
                let to_dest =
                    |z: &crate::toolbox::QueryZone| -> Option<crate::program::SubjectDestination> {
                        match z {
                            crate::toolbox::QueryZone::Hand(_) => {
                                Some(crate::program::SubjectDestination::Hand)
                            }
                            crate::toolbox::QueryZone::Graveyard(_) => {
                                Some(crate::program::SubjectDestination::Graveyard)
                            }
                            crate::toolbox::QueryZone::Library(_) => Some(
                                crate::program::SubjectDestination::Library(LibraryPlacement::Top),
                            ),
                            crate::toolbox::QueryZone::Exile
                            | crate::toolbox::QueryZone::ExileOwnedBy(_) => {
                                Some(crate::program::SubjectDestination::Exile {
                                    delayed_return: None,
                                })
                            }
                            _ => None,
                        }
                    };
                let (Some(from_dest), Some(other_dest)) = (to_dest(from_zone), to_dest(other))
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let from_cards: Vec<ObjectId> =
                    if matches!(from_zone, crate::toolbox::QueryZone::Exile) {
                        selected
                            .into_iter()
                            .filter(|id| {
                                self.window
                                    .cards()
                                    .get(*id)
                                    .is_some_and(|c| c.owner() == seat)
                            })
                            .collect()
                    } else {
                        selected
                    };
                let mut to_cards = self.collect_zone_objects(
                    controller,
                    Some(entry),
                    other,
                    self.resolution_cursor(),
                )?;
                if matches!(other, crate::toolbox::QueryZone::Exile) {
                    to_cards.retain(|id| {
                        self.window
                            .cards()
                            .get(*id)
                            .is_some_and(|c| c.owner() == seat)
                    });
                }
                for &id in &to_cards {
                    if let Some(snap) = self.capture_object_snapshot(id, &evaluated) {
                        snapshots_by_id.entry(id).or_insert(snap);
                    }
                    if let Some(chars) = evaluated.get(id).cloned() {
                        before_lki_by_id.entry(id).or_insert(chars);
                    }
                }
                if !from_cards.is_empty() {
                    let moved = self.move_objects_to_subject_destination_ids(
                        entry,
                        index,
                        seat,
                        &from_cards,
                        other_dest,
                        ctx.append,
                    )?;
                    moved_pre_ids.extend(from_cards.iter().copied());
                    moved_ids.extend(moved);
                }
                if !to_cards.is_empty() {
                    let moved = self.move_objects_to_subject_destination_ids(
                        entry, index, seat, &to_cards, from_dest, ctx.append,
                    )?;
                    moved_pre_ids.extend(to_cards.iter().copied());
                    moved_ids.extend(moved);
                }
            }
            ZoneDest::Delayed(_) => return Err(EffectError::InconsistentProgram),
        }

        let snapshots: Vec<ObjectSnapshot> = moved_pre_ids
            .iter()
            .filter_map(|id| snapshots_by_id.get(id).cloned())
            .collect();
        let before_lki: Vec<_> = moved_pre_ids
            .iter()
            .filter_map(|id| before_lki_by_id.get(id).cloned())
            .collect();
        let destroyed_lki: Vec<ObjectSnapshot> = destroyed_pre_ids
            .iter()
            .filter_map(|id| snapshots_by_id.get(id).cloned())
            .collect();
        let before_controllers: Vec<SeatId> = snapshots.iter().map(|s| s.controller).collect();

        if let Some((tag_key, tag_val)) = &spec.tag_moved {
            let source_id = self.entry_source_object(Some(entry));
            if let Some(resolved_key) =
                tag_key.resolve_for_context(source_id, Some(entry.id().raw()))
            {
                for &id in &moved_ids {
                    self.object_tags
                        .set(id, resolved_key.clone(), tag_val.clone());
                }
            }
        }

        let target_lkis: Vec<_> = if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
            before_lki
                .iter()
                .filter_map(|lki| {
                    target_lkis_by_id
                        .get(&lki.object)
                        .cloned()
                        .or_else(|| self.capture_target_lki(lki.object, &evaluated))
                        .map(|t| (lki.object, t))
                })
                .collect()
        } else {
            Vec::new()
        };

        let look_only_library_owners: BTreeSet<SeatId> = if matches!(
            spec.destination,
            ZoneDest::LookOnly { .. } | ZoneDest::RevealOnly
        ) {
            moved_ids
                .iter()
                .filter_map(|&id| match self.window.cards().get(id)?.zone() {
                    ObjectZone::Library(owner) => Some(owner),
                    _ => None,
                })
                .collect()
        } else {
            BTreeSet::new()
        };
        let propagated_look_only_src: Option<crate::toolbox::BindingId> =
            if matches!(spec.destination, ZoneDest::None) {
                match &spec.source {
                    crate::toolbox::ObjectQuery::Bound(b)
                    | crate::toolbox::ObjectQuery::BoundFiltered { binding: b, .. } => Some(*b),
                    crate::toolbox::ObjectQuery::Difference(lhs, _) => match lhs.as_ref() {
                        crate::toolbox::ObjectQuery::Bound(b)
                        | crate::toolbox::ObjectQuery::BoundFiltered { binding: b, .. } => Some(*b),
                        _ => None,
                    },
                    _ => None,
                }
            } else {
                None
            };
        let moved_total = moved_ids.len() + moved_copies;
        let succeeded = required_for_success.map_or(moved_total > 0, |req| moved_total >= req);
        if let Some(cur) = self.resolution_cursor_mut() {
            if let Some(slot) = spec.bind_moved {
                if spec.append_bindings {
                    cur.env.append_objects(slot, moved_ids.clone());
                    cur.env.append_snapshots(slot, snapshots.clone());
                } else {
                    cur.env.bind(slot, ExecValue::Objects(moved_ids.clone()));
                    cur.env.bind_snapshots(slot, snapshots.clone());
                }
                if !look_only_library_owners.is_empty() {
                    cur.env
                        .mark_look_only_library(slot, look_only_library_owners);
                } else if let Some(src_slot) = propagated_look_only_src {
                    cur.env.propagate_look_only_library(src_slot, slot);
                }
            }
            if let Some(slot) = spec.bind_snapshots {
                if spec.append_bindings {
                    cur.env.append_snapshots(slot, snapshots.clone());
                } else {
                    cur.env
                        .bind(slot, ExecValue::ObjectSnapshots(snapshots.clone()));
                    cur.env.bind_snapshots(slot, snapshots.clone());
                }
            }
            if let Some(slot) = spec.bind_unchosen {
                if spec.append_bindings {
                    cur.env.append_objects(slot, unchosen);
                    cur.env.append_snapshots(slot, unchosen_snapshots);
                } else {
                    cur.env.bind(slot, ExecValue::Objects(unchosen));
                    cur.env.bind_snapshots(slot, unchosen_snapshots);
                }
            }
            if let Some(slot) = spec.bind_succeeded {
                cur.env.bind(slot, ExecValue::Bool(succeeded));
            }
            if matches!(
                spec.destination,
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Destroy { .. }
                }
            ) {
                cur.results.last_destroyed_lki = destroyed_lki;
                cur.destroyed_permanents = Some(moved_ids.len());
            }
            if matches!(
                spec.destination,
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Sacrifice
                }
            ) {
                if !moved_ids.is_empty() {
                    cur.results.last_sacrifice = true;
                    cur.results.last_sacrificed_creature = before_lki
                        .first()
                        .filter(|permanent| permanent.is_creature())
                        .and_then(|permanent| permanent.power_toughness.as_ref())
                        .map(|stats| stats.derived.clone());
                    cur.results.last_sacrificed_mv =
                        snapshots.first().map(|snap| snap.mana_value.clone());
                } else if !spec.append_bindings {
                    cur.results.last_sacrifice = false;
                    cur.results.last_sacrificed_creature = None;
                    cur.results.last_sacrificed_mv = None;
                }
            }
            if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                for (oid, tlki) in target_lkis {
                    cur.results.target_lki.insert(oid, tlki);
                }
                if matches!(spec.destination, ZoneDest::Exile { .. })
                    && let Some(first) = before_lki.first()
                    && let Some(ctrl) = first.controller
                {
                    cur.exiled_target = Some(crate::effects::DepartedTarget {
                        controller: ctrl,
                        power: first
                            .power_toughness
                            .as_ref()
                            .map(|pt| pt.derived.power.clone()),
                    });
                }
            }
            let is_first_append = spec
                .bind_moved
                .is_some_and(|slot| cur.env.objects(slot).is_empty());
            if spec.append_bindings && !is_first_append {
                cur.results.last_action_lki.extend(before_lki);
                cur.results.last_action_snapshots.extend(snapshots);
            } else {
                cur.results.last_action_lki = before_lki;
                cur.results.last_action_snapshots = snapshots;
            }
            let first_bf_moved = if matches!(spec.destination, ZoneDest::Battlefield { .. }) {
                moved_ids.first().copied()
            } else {
                None
            };
            cur.results.last_moved_controllers = before_controllers;
            if !(matches!(spec.destination, ZoneDest::None)
                && spec.bind_moved.is_some()
                && !cur.results.last_moved_objects.is_empty())
            {
                cur.results.last_moved_objects = moved_ids;
            }
            cur.results.last_action_succeeded = succeeded;
            cur.results.last_action_count = Some(RulesInteger::from_usize(
                cur.results.last_moved_objects.len() + moved_copies,
            ));
            let _ = first_bf_moved;
        }
        if matches!(spec.destination, ZoneDest::Battlefield { .. })
            && let Some(src) = match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    Some(source.id())
                }
                _ => None,
            }
            && let Some(first_moved) = self
                .resolution_cursor()
                .and_then(|c| c.results.last_moved_objects.first().copied())
        {
            self.characteristics
                .source_returned_permanent
                .insert(src, first_moved);
        }

        if let Some(shuf_sel) = &spec.shuffle_library {
            for seat in self.eval_player_selector_at(
                controller,
                Some(entry),
                shuf_sel,
                self.resolution_cursor(),
            )? {
                shuffle_owners.insert(seat);
            }
        }
        if !shuffle_owners.is_empty() {
            let seats: std::collections::VecDeque<SeatId> = self
                .window
                .apnap_players()?
                .filter(|seat| shuffle_owners.contains(seat))
                .collect();
            if !seats.is_empty() {
                self.begin_library_shuffles(seats)?;
                return Ok(StepOutcome::Continue);
            }
        }

        if matches!(spec.destination, ZoneDest::Battlefield { .. })
            && let Some(first_moved) = self
                .resolution_cursor()
                .and_then(|c| c.results.last_moved_objects.first().copied())
            && let Some(as_enters_ops) = self
                .copiable_program(first_moved)
                .and_then(crate::program::Program::permanent)
                .and_then(|perm| perm.as_enters_body.as_deref())
                .filter(|ae| {
                    ae.body.instructions.iter().any(|op| {
                        matches!(
                            op,
                            crate::program::Instruction::PromptChoice(ps)
                                if matches!(
                                    ps.domain,
                                    crate::toolbox::PromptDomain::CardType {
                                        shared_among_linked_min: Some(_),
                                        ..
                                    }
                                )
                        )
                    })
                })
                .map(|ae| ae.body.instructions.to_vec())
        {
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.as_enters_target = Some(first_moved);
            }
            self.splice_replacing_current(entry.id(), index, &as_enters_ops)?;
            return Ok(StepOutcome::Continue);
        }

        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }
}
