//! Round 4 Lane 1 orthogonal toolbox execution handlers (`wave5_r4_a`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_contracts::RulesInteger;

use crate::{
    characteristics::{
        AbilityChange, AbilityRemoval, ResolvedDuration, ResolvedPart, ResolvedParts,
        TextBoxSnapshot, WordTextChange,
    },
    effects::{CounterKind, EffectError, EffectWindow, progress_rules::RuleStepContext},
    object_identity::{ObjectDestination, ObjectId, ObjectZone},
    priority::SeatId,
    stack_window::StackEntry,
    targets::{TargetChoice, TargetRef},
    toolbox::{ExecValue, ObjectStateMarkerOp},
};

impl EffectWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_mutate_object_wave5_r4_a(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        controller: SeatId,
        selected: &[ObjectId],
        op: &ObjectStateMarkerOp,
        mutated: &mut Vec<ObjectId>,
    ) -> Result<bool, EffectError> {
        let mut succeeded = false;
        match op {
            ObjectStateMarkerOp::ChooseRandomDigits { count } => {
                for &id in selected {
                    let mut digits = Vec::with_capacity(*count as usize);
                    for i in 0..*count {
                        let mut z = self.revision.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            ^ u64::from(i).wrapping_mul(0xBF58_476D_1CE4_E5B9)
                            ^ self.current_turn_number.wrapping_mul(0x94D0_49BB_1331_11EB);
                        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                        z ^= z >> 31;
                        let d = (z % 10) as u8;
                        digits.push((d, false));
                    }
                    self.characteristics.chosen_digits.insert(id, digits);
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::CrossOutMatchingDigit => {
                let mv = self
                    .resolution_cursor()
                    .and_then(|c| self.execution_bindings(c.entry))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|cause| match &cause.related {
                        crate::occurrence::TriggerRelated::SpellCast(spell) => {
                            spell.mana_value().to_usize()
                        }
                        _ => Some(0),
                    });
                if let Some(v) = mv
                    && v <= 9
                {
                    let target_digit = v as u8;
                    for &id in selected {
                        if let Some(digits) = self.characteristics.chosen_digits.get_mut(&id)
                            && let Some(slot) = digits
                                .iter_mut()
                                .find(|(d, crossed)| !*crossed && *d == target_digit)
                        {
                            slot.1 = true;
                            mutated.push(id);
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectStateMarkerOp::CombineWithHost { augment } => {
                let aug_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    augment,
                    self.resolution_cursor(),
                )?;
                if let (Some(&host_id), Some(&aug_id)) = (selected.first(), aug_ids.first()) {
                    let evaluated = self.evaluated_characteristics()?;
                    let mut parts = Vec::new();
                    let mut extra_power = RulesInteger::from(0);
                    let mut extra_toughness = RulesInteger::from(0);
                    let mut extra_keywords = BTreeSet::new();
                    let mut aug_snapshot = None;
                    if let Some(aug_ch) = evaluated.get(aug_id) {
                        if let Some(pt) = &aug_ch.power_toughness {
                            extra_power = pt.derived.power.clone();
                            extra_toughness = pt.derived.toughness.clone();
                        }
                        extra_keywords.extend(aug_ch.keywords.iter().copied());
                        aug_snapshot = Some(TextBoxSnapshot::from_characteristics(aug_ch));
                    } else if let Some(card_obj) = self.window.cards().get(aug_id)
                        && let Some(cid) = card_obj.card_id()
                        && let Some(prog) = self.programs.get(&cid)
                    {
                        if let crate::program::ProgramKind::Permanent(def) = &prog.kind
                            && let Some(pt) = &def.printed_pt
                        {
                            if let crate::characteristics::PrintedStat::Number(p) = &pt.power {
                                extra_power = p.clone();
                            }
                            if let crate::characteristics::PrintedStat::Number(t) = &pt.toughness {
                                extra_toughness = t.clone();
                            }
                        }
                        extra_keywords.extend(prog.printed_keywords.iter().copied());
                    }
                    let linked_id = if self
                        .window
                        .cards()
                        .get(aug_id)
                        .is_some_and(|c| c.zone() != ObjectZone::Exile)
                    {
                        if let Ok(movements) =
                            self.move_zone_op_batch(&[(aug_id, ObjectDestination::Exile)])
                        {
                            movements.first().map_or(aug_id, |m| m.after.id())
                        } else {
                            aug_id
                        }
                    } else {
                        aug_id
                    };
                    self.characteristics.combined_permanents.insert(host_id);
                    self.characteristics
                        .linked_exiles
                        .entry(host_id)
                        .or_default()
                        .push(linked_id);
                    if extra_power != RulesInteger::from(0)
                        || extra_toughness != RulesInteger::from(0)
                    {
                        parts.push(ResolvedPart::ModifyPT(
                            crate::characteristics::PowerToughness {
                                power: extra_power,
                                toughness: extra_toughness,
                            },
                        ));
                    }
                    if !extra_keywords.is_empty() {
                        parts.push(ResolvedPart::Abilities(AbilityChange::grant_keywords(
                            extra_keywords,
                        )));
                    }
                    if let Some(snap) = aug_snapshot {
                        parts.push(ResolvedPart::WordTextChange(WordTextChange::AddTextBox(
                            Box::new(snap),
                        )));
                    }
                    if !parts.is_empty() {
                        let _ = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            BTreeSet::from([host_id]),
                            ResolvedParts(parts),
                            ResolvedDuration::NoStatedDuration,
                        );
                    }
                    mutated.push(host_id);
                    succeeded = true;
                }
            }
            ObjectStateMarkerOp::ExchangeFromHandWithPermanentOrSpell {
                chosen,
                bind_exchanged,
            } => {
                let chosen_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    chosen,
                    self.resolution_cursor(),
                )?;
                if let (Some(&hand_id), Some(&other_id)) = (selected.first(), chosen_ids.first())
                    && self
                        .window
                        .cards()
                        .get(hand_id)
                        .is_some_and(|c| matches!(c.zone(), ObjectZone::Hand(_)))
                    && let Some(other_card) = self.window.cards().get(other_id).cloned()
                {
                    match other_card.zone() {
                        ObjectZone::Battlefield => {
                            let bf_ctrl = other_card.controller().unwrap_or(controller);
                            let was_tapped = other_card.tapped() == Some(true);
                            let kinds: Vec<CounterKind> = self
                                .characteristics
                                .present_permanent_counter_kinds(other_id)
                                .into_iter()
                                .collect();
                            let mut saved_counters = BTreeMap::new();
                            for k in kinds {
                                let removed = self.remove_counters_from_objects(
                                    entry,
                                    index,
                                    &[other_id],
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
                                (other_id, ObjectDestination::Hand),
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
                            if let Some(new_bf) =
                                movements.iter().find(|m| m.before.id() == hand_id)
                            {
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
                                self.characteristics.last_exchanged_object_pair =
                                    Some((other_id, new_id));
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.env
                                        .bind(*bind_exchanged, ExecValue::Objects(vec![other_id]));
                                }
                                mutated.push(new_id);
                                succeeded = true;
                            }
                        }
                        ObjectZone::Stack => {
                            let before = self.rules_snapshot(None)?;
                            let movements = self.move_zone_op_batch(&[
                                (other_id, ObjectDestination::Hand),
                                (hand_id, ObjectDestination::Stack { controller }),
                            ])?;
                            self.emit_zone_op_moves(
                                entry,
                                index,
                                &before,
                                &movements,
                                crate::occurrence::ZoneReason::HandToBattlefield,
                                ctx.append,
                            )?;
                            if let Some(new_stack) =
                                movements.iter().find(|m| m.before.id() == hand_id)
                            {
                                let new_id = new_stack.after.id();
                                self.characteristics.last_exchanged_object_pair =
                                    Some((other_id, new_id));
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.env
                                        .bind(*bind_exchanged, ExecValue::Objects(vec![other_id]));
                                }
                                mutated.push(new_id);
                                succeeded = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            ObjectStateMarkerOp::RetargetPriorExchangeTargetToSelf => {
                if let Some((old_id, new_self_id)) =
                    self.characteristics.last_exchanged_object_pair.take()
                {
                    let mut changed_any = false;
                    let pending_changes: Vec<(
                        crate::stack_window::StackEntryId,
                        Vec<TargetChoice>,
                    )> = self
                        .window
                        .entries()
                        .iter()
                        .filter_map(|se| {
                            let changes: Vec<TargetChoice> = se
                                .targets()
                                .targets()
                                .iter()
                                .filter(|t| t.choice().target == TargetRef::Object(old_id))
                                .map(|t| {
                                    let mut ch = t.choice();
                                    ch.target = TargetRef::Object(new_self_id);
                                    ch
                                })
                                .collect();
                            if changes.is_empty() {
                                None
                            } else {
                                Some((se.id(), changes))
                            }
                        })
                        .collect();
                    // `StackWindow::change_targets` replaces only the specified TargetChoice IDs,
                    // leaving all untouched targets on multi-target spells/abilities intact.
                    for (eid, changes) in pending_changes {
                        if self.window.change_targets(eid, changes).is_ok() {
                            changed_any = true;
                        }
                    }
                    if changed_any {
                        mutated.push(new_self_id);
                        succeeded = true;
                    }
                }
            }
            ObjectStateMarkerOp::StealTextBox { victim, duration } => {
                let victim_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    victim,
                    self.resolution_cursor(),
                )?;
                if let (Some(&thief_id), Some(&victim_id)) = (selected.first(), victim_ids.first())
                {
                    let evaluated = self.evaluated_characteristics()?;
                    if let Some(victim_ch) = evaluated.get(victim_id) {
                        let snapshot = TextBoxSnapshot::from_characteristics(victim_ch);
                        let victim_card =
                            self.window.cards().get(victim_id).and_then(|c| c.card_id());
                        let thief_card =
                            self.window.cards().get(thief_id).and_then(|c| c.card_id());
                        let (had_flavor, stolen_watermark) = if let Some(vc) = victim_card {
                            let progs = Arc::make_mut(&mut self.programs);
                            if let Some(vp) = progs.get_mut(&vc) {
                                let f = vp
                                    .extended_printing_metadata
                                    .as_deref()
                                    .is_some_and(|e| e.has_flavor_text);
                                let w = vp
                                    .printing_metadata
                                    .as_deref()
                                    .and_then(|p| p.watermark.clone());
                                if let Some(ext) = vp.extended_printing_metadata.as_deref_mut() {
                                    ext.has_flavor_text = false;
                                }
                                if let Some(pm) = vp.printing_metadata.as_deref_mut() {
                                    pm.watermark = None;
                                }
                                (f, w)
                            } else {
                                (false, None)
                            }
                        } else {
                            (false, None)
                        };
                        if (had_flavor || stolen_watermark.is_some())
                            && let Some(tc) = thief_card
                        {
                            let progs = Arc::make_mut(&mut self.programs);
                            if let Some(tp) = progs.get_mut(&tc) {
                                if had_flavor {
                                    let ext = tp
                                        .extended_printing_metadata
                                        .get_or_insert_with(Default::default);
                                    ext.has_flavor_text = true;
                                }
                                if let Some(wm) = stolen_watermark {
                                    let pm =
                                        tp.printing_metadata.get_or_insert_with(Default::default);
                                    if pm.watermark.is_none() {
                                        pm.watermark = Some(wm);
                                    }
                                }
                            }
                        }
                        let _ = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            BTreeSet::from([victim_id]),
                            ResolvedParts(vec![ResolvedPart::Abilities(AbilityChange::remove(
                                AbilityRemoval::All,
                            ))]),
                            duration.clone(),
                        );
                        let _ = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            BTreeSet::from([thief_id]),
                            ResolvedParts(vec![ResolvedPart::WordTextChange(
                                WordTextChange::AddTextBox(Box::new(snapshot)),
                            )]),
                            duration.clone(),
                        );
                        mutated.push(thief_id);
                        succeeded = true;
                    }
                }
            }
            ObjectStateMarkerOp::SuspendTurnDurationEffectWhileTapped => {
                if let Some(&keeper_id) = selected.first() {
                    let eot_effect_id = self
                        .characteristics
                        .effects()
                        .filter(|eff| matches!(eff.duration, ResolvedDuration::UntilEndOfTurn))
                        .map(|eff| eff.id)
                        .last();
                    if let Some(eff_id) = eot_effect_id {
                        if !self
                            .characteristics
                            .suspended_turn_effects
                            .contains(&(eff_id, keeper_id))
                        {
                            self.characteristics
                                .suspended_turn_effects
                                .push((eff_id, keeper_id));
                        }
                        mutated.push(keeper_id);
                        succeeded = true;
                    }
                }
            }
            ObjectStateMarkerOp::CombineIntoModalDoubleFacedCard {
                cards,
                front_first_binding,
                bind_result,
            } => {
                let looked = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    cards,
                    self.resolution_cursor(),
                )?;
                if looked.len() >= 2 {
                    let front_first = self
                        .resolution_cursor()
                        .and_then(|c| c.env.get(*front_first_binding))
                        .is_none_or(|v| match v {
                            ExecValue::Bool(b) => *b,
                            ExecValue::OptionIndex(idx) => *idx == 0,
                            _ => true,
                        });
                    let (front_id, back_id) = if front_first {
                        (looked[0], looked[1])
                    } else {
                        (looked[1], looked[0])
                    };
                    if let (Some(front_obj), Some(back_obj)) = (
                        self.window.cards().get(front_id).cloned(),
                        self.window.cards().get(back_id).cloned(),
                    ) {
                        let front_card = front_obj.card_id();
                        let back_card = back_obj.card_id();
                        if let (Some(fc), Some(bc)) = (front_card, back_card)
                            && let Some(back_prog) = self.programs.get(&bc).cloned()
                        {
                            let progs = Arc::make_mut(&mut self.programs);
                            if let Some(front_prog) = progs.get_mut(&fc) {
                                front_prog.modal_back = Some(Box::new(back_prog));
                            }
                        }
                        if let Ok(movements) =
                            self.move_zone_op_batch(&[(back_id, ObjectDestination::Exile)])
                            && let Some(m) = movements.first()
                        {
                            self.characteristics
                                .linked_exiles
                                .entry(front_id)
                                .or_default()
                                .push(m.after.id());
                        }
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.env
                                .bind(*bind_result, ExecValue::Objects(vec![front_id]));
                        }
                        mutated.push(front_id);
                        succeeded = true;
                    }
                } else if let Some(&only_id) = looked.first() {
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.env
                            .bind(*bind_result, ExecValue::Objects(vec![only_id]));
                    }
                    mutated.push(only_id);
                    succeeded = true;
                }
            }
            ObjectStateMarkerOp::ValidateSpelledWordFromInitials {
                controller: player_sel,
                word_binding,
                unused_this_game,
                bind_length,
            } => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    player_sel,
                    self.resolution_cursor(),
                )?;
                let target_seat = seats.first().copied().unwrap_or(controller);
                let raw_word = self
                    .resolution_cursor()
                    .and_then(|c| c.env.get(*word_binding))
                    .and_then(|v| match v {
                        ExecValue::Text(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let normalized: String = raw_word
                    .chars()
                    .filter(|c| c.is_ascii_alphabetic())
                    .map(|c| c.to_ascii_uppercase())
                    .collect();
                let mut available: BTreeMap<char, usize> = BTreeMap::new();
                if let Ok(evaluated) = self.evaluated_characteristics() {
                    let bf_ids: Vec<ObjectId> = self
                        .window
                        .cards()
                        .iter()
                        .filter(|c| c.zone() == ObjectZone::Battlefield)
                        .map(|c| c.id())
                        .collect();
                    for bf_id in bf_ids {
                        if let Some(ch) = evaluated.get(bf_id)
                            && ch.controller == Some(target_seat)
                        {
                            for name in ch.current_names.iter() {
                                if let Some(first_ch) = name
                                    .as_str()
                                    .chars()
                                    .find(|c| c.is_ascii_alphabetic())
                                    .map(|c| c.to_ascii_uppercase())
                                {
                                    *available.entry(first_ch).or_insert(0) += 1;
                                    break;
                                }
                            }
                        }
                    }
                }
                let mut needed: BTreeMap<char, usize> = BTreeMap::new();
                for ch in normalized.chars() {
                    *needed.entry(ch).or_insert(0) += 1;
                }
                let letters_ok = !normalized.is_empty()
                    && needed
                        .iter()
                        .all(|(ch, &cnt)| available.get(ch).copied().unwrap_or(0) >= cnt);
                let unique_ok = !*unused_this_game
                    || !self
                        .characteristics
                        .spelled_words_this_game
                        .contains(&normalized);
                let len = if letters_ok && unique_ok {
                    if *unused_this_game {
                        self.characteristics
                            .spelled_words_this_game
                            .insert(normalized.clone());
                    }
                    succeeded = true;
                    normalized.len()
                } else {
                    0
                };
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env
                        .bind(*bind_length, ExecValue::Int(RulesInteger::from_usize(len)));
                }
                if let Some(&src) = selected.first()
                    && succeeded
                {
                    mutated.push(src);
                }
            }
            _ => unreachable!(
                "dispatched only for wave5 round4 batch A ObjectStateMarkerOp variants"
            ),
        }
        Ok(succeeded)
    }
}
