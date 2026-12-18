//! Atomic validation and payment of composable `ExtraActivationCost` atoms
//! shared by activated abilities and mandatory additional spell casting costs.
use super::*;
use crate::activated::{
    CostExileZone, CounterCostDelta, ExtraActivationCost, ExtraLifeCost, LifeGainCostRecipient,
    RevealCostTarget, SourceActivationCost,
};
use crate::occurrence::{EventCause, RulesOccurrence, StatusReason, ZoneReason};

impl EffectWindow {
    /// Compute unrestricted floating mana already committed to a base mana payment
    /// so supplementary `ExtraActivationCost::PayMana` / `PaySnowMana` checks cannot
    /// double-spend mana before `debit_mana_at_cut` runs.
    pub(super) fn reserved_unrestricted_from_spend(
        spend: &[ManaSpend],
        restricted: &[crate::mana::RestrictedManaSpend],
    ) -> BTreeMap<ManaType, RulesInteger> {
        let mut reserved: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
        for unit in spend {
            let slot = reserved.entry(unit.mana_type).or_insert_with(|| 0.into());
            *slot = slot.plus(&unit.amount);
        }
        for item in restricted {
            if let Some(slot) = reserved.get_mut(&item.mana_type) {
                *slot = slot.minus(&item.amount).max(0.into());
            }
        }
        reserved
    }

    /// Atomically validate and pay every cost atom in `extra_costs`.
    /// Callers run on a cloned `EffectWindow`, so any error rejects the whole transition.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pay_extra_costs_at_cut(
        &mut self,
        actor: SeatId,
        source: Option<ObjectId>,
        entry: StackEntryId,
        cause: EventCause,
        extra_costs: &[ExtraActivationCost],
        selected_objects: &[ObjectId],
        chosen_x: Option<&RulesInteger>,
        turn: Option<&TurnScheduler>,
        reserved_unrestricted: &BTreeMap<ManaType, RulesInteger>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let paid_named_counters = self.pay_extra_costs_with_reserved_mana(
            actor,
            source,
            None,
            entry,
            cause,
            extra_costs,
            selected_objects,
            chosen_x,
            turn,
            reserved_unrestricted,
            append,
        )?;
        if let Some(extra_removed) = paid_named_counters
            && let Some(StackPayload::Instructions(value)) = self.payloads.get_mut(&entry)
        {
            value.paid_named_counters = Some(match &value.paid_named_counters {
                Some(prev) => prev.plus(&extra_removed),
                None => extra_removed,
            });
        }
        Ok(())
    }

    // Forwards activation context and base mana reservation without an extra wrapper allocation.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pay_extra_costs_with_reserved_mana(
        &mut self,
        actor: SeatId,
        source: Option<ObjectId>,
        granting_object: Option<ObjectId>,
        entry: StackEntryId,
        cause: EventCause,
        extra_costs: &[ExtraActivationCost],
        selected_objects: &[ObjectId],
        chosen_x: Option<&RulesInteger>,
        turn: Option<&TurnScheduler>,
        reserved_unrestricted: &BTreeMap<ManaType, RulesInteger>,
        append: &mut RulesJournal,
    ) -> Result<Option<RulesInteger>, EffectError> {
        if extra_costs.is_empty() {
            return Ok(None);
        }
        let mut cursor = 0usize;
        let mut paid_named_counters: Option<RulesInteger> = None;
        for cost in extra_costs {
            self.pay_one_extra_cost(
                actor,
                source,
                granting_object,
                entry,
                &cause,
                cost,
                selected_objects,
                &mut cursor,
                chosen_x,
                turn,
                reserved_unrestricted,
                &mut paid_named_counters,
                append,
            )?;
        }
        if cursor != selected_objects.len() {
            return Err(EffectError::InvalidCastResource);
        }
        Ok(paid_named_counters)
    }

    #[allow(clippy::too_many_arguments)]
    fn pay_one_extra_cost(
        &mut self,
        actor: SeatId,
        source: Option<ObjectId>,
        granting_object: Option<ObjectId>,
        entry: StackEntryId,
        cause: &EventCause,
        cost: &ExtraActivationCost,
        selected: &[ObjectId],
        cursor: &mut usize,
        chosen_x: Option<&RulesInteger>,
        turn: Option<&TurnScheduler>,
        reserved_unrestricted: &BTreeMap<ManaType, RulesInteger>,
        paid_named_counters: &mut Option<RulesInteger>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let record_removed = |slot: &mut Option<RulesInteger>, amount: &RulesInteger| {
            *slot = Some(match slot {
                Some(prev) => prev.plus(amount),
                None => amount.clone(),
            });
        };
        let take_n = |cursor: &mut usize, n: usize| -> Result<Vec<ObjectId>, EffectError> {
            let end = cursor
                .checked_add(n)
                .ok_or(EffectError::InvalidCastResource)?;
            if end > selected.len() {
                return Err(EffectError::InvalidCastResource);
            }
            let slice = selected[*cursor..end].to_vec();
            *cursor = end;
            Ok(slice)
        };
        let resolve_count = |opt: Option<std::num::NonZeroU8>| -> Result<usize, EffectError> {
            match opt {
                Some(nz) => Ok(usize::from(nz.get())),
                None => chosen_x
                    .and_then(|x| x.to_usize())
                    .ok_or(EffectError::InvalidCastResource),
            }
        };
        match cost {
            ExtraActivationCost::TapSource => {
                let id = granting_object
                    .or(source)
                    .ok_or(EffectError::InvalidCastResource)?;
                if self.window.cards().get(id).and_then(GameObject::tapped) != Some(false)
                    || self
                        .evaluated_characteristics()?
                        .get(id)
                        .is_some_and(|view| view.cant_become_tapped_except_attacking)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                self.turn_face_up_if_pending_before_event(
                    id,
                    crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                    cause.clone(),
                    append,
                )?;
                let before = self.rules_snapshot(turn)?;
                let (window, changes) = self.window.tap_for_effect(entry, &[id])?;
                self.window = window;
                self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                    Ok(occurrence_flow::status_occurrences(
                        changes,
                        StatusReason::ActivatedAbilityCost,
                    ))
                })?;
            }
            ExtraActivationCost::SourceAction(SourceActivationCost::Untap) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                if self.window.cards().get(id).and_then(GameObject::tapped) != Some(true) {
                    return Err(EffectError::InvalidCastResource);
                }
                let before = self.rules_snapshot(turn)?;
                let occurrences = self.untap_for_effect_with_stun(entry, &[id])?;
                self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                    Ok(occurrences)
                })?;
            }
            ExtraActivationCost::SourceAction(SourceActivationCost::Exert) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                if self
                    .window
                    .cards()
                    .get(id)
                    .is_none_or(|c| c.zone() != ObjectZone::Battlefield)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                self.skip_next_controller_untap.insert(id);
            }
            ExtraActivationCost::SourceAction(SourceActivationCost::ChooseCreatureType) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                if !self.entry_creature_type_choices.contains_key(&id) {
                    return Err(EffectError::InvalidCastResource);
                }
            }
            ExtraActivationCost::RollDie { sides, count } => {
                let n = usize::from(count.get());
                let evaluated = self.evaluated_characteristics()?;
                let (extra_ignore_lowest, extra_ignore_highest, extra_ignore_chosen) =
                    self.count_roll_dice_replacements(&evaluated, actor, false);
                let total_rolls = n
                    .saturating_add(extra_ignore_lowest)
                    .saturating_add(extra_ignore_highest)
                    .saturating_add(extra_ignore_chosen)
                    .min(64);
                let side_count = u64::from(sides.get());
                let mut rolls = Vec::with_capacity(total_rolls);
                for roll_idx in 0..total_rolls {
                    let mut z = self.revision.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ self.current_turn_number.wrapping_mul(0xBF58_476D_1CE4_E5B9)
                        ^ entry.raw().wrapping_mul(0x94D0_49BB_1331_11EB)
                        ^ ((roll_idx as u64).wrapping_add(1)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                    z ^= z >> 31;
                    let value =
                        u16::try_from((z % side_count) + 1).unwrap_or(u16::from(sides.get()));
                    rolls.push(value);
                }
                for _ in 0..extra_ignore_lowest {
                    if rolls.len() <= n {
                        break;
                    }
                    if let Some((min_idx, _)) = rolls.iter().enumerate().min_by_key(|&(_, &v)| v) {
                        rolls.remove(min_idx);
                    }
                }
                for _ in 0..extra_ignore_highest {
                    if rolls.len() <= n {
                        break;
                    }
                    if let Some((max_idx, _)) = rolls.iter().enumerate().max_by_key(|&(_, &v)| v) {
                        rolls.remove(max_idx);
                    }
                }
                for _ in 0..extra_ignore_chosen {
                    if rolls.len() <= n {
                        break;
                    }
                    if let Some((min_idx, _)) = rolls.iter().enumerate().min_by_key(|&(_, &v)| v) {
                        rolls.remove(min_idx);
                    }
                }
                let before = self.rules_snapshot(turn)?;
                let mut occs: Vec<RulesOccurrence> = rolls
                    .iter()
                    .map(|&result| RulesOccurrence::DieRolled {
                        player: actor,
                        sides: u16::from(sides.get()),
                        result,
                    })
                    .collect();
                if !rolls.is_empty() {
                    occs.push(RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                    });
                }
                self.emit_from(cause.clone(), &before, turn, append, |_, _, _| Ok(occs))?;
                let total = rolls.iter().copied().fold(0u16, u16::saturating_add);
                let final_result = RulesInteger::from(i64::from(total));
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Player(actor, "last_roll_result".to_owned()),
                    crate::toolbox::StateTrackValue::Int(final_result.clone()),
                );
                if let Some(StackPayload::Instructions(value)) = self.payloads.get_mut(&entry) {
                    value.cost_die_roll_result = Some(final_result);
                }
            }
            ExtraActivationCost::TabletopHonorAction { prompt } => {
                self.tabletop_honor_actions_paid
                    .push((actor, prompt.to_string()));
            }
            ExtraActivationCost::Gobble { count } => {
                let needed = match count {
                    Some(n) => usize::from(n.get()),
                    None => chosen_x.and_then(|x| x.to_usize()).unwrap_or(0),
                };
                let mut sacrificed = 0usize;
                if needed > 0 && *cursor < selected.len() {
                    let evaluated = self.evaluated_characteristics()?;
                    let mut food_ids = Vec::new();
                    while sacrificed < needed && *cursor < selected.len() {
                        let cand = selected[*cursor];
                        let is_food = self.window.cards().get(cand).is_some_and(|c| c.is_token())
                            && evaluated.get(cand).is_some_and(|v| {
                                v.zone == ObjectZone::Battlefield
                                    && v.controller == Some(actor)
                                    && v.defined
                                        .artifact_subtypes
                                        .contains(&crate::program::ArtifactSubtype::Food)
                            });
                        if !is_food
                            || evaluated.sacrifice_prohibited(cand)
                            || self.cost_sacrifice_prohibited(&evaluated, cand)
                        {
                            break;
                        }
                        *cursor += 1;
                        food_ids.push(cand);
                        sacrificed += 1;
                    }
                    if !food_ids.is_empty() {
                        let before = self.rules_snapshot(turn)?;
                        let moves: Vec<_> = food_ids
                            .iter()
                            .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                            .collect();
                        let (window, movements) = self.window.pay_selected_activation_costs(
                            entry,
                            actor,
                            crate::program::ZoneActionKind::SacrificeCost,
                            &moves,
                        )?;
                        self.window = window;
                        self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                            movements
                                .iter()
                                .map(|m| {
                                    zone_occurrence_at(
                                        old,
                                        cur,
                                        m,
                                        ZoneReason::SacrificeCost,
                                        ctrls,
                                    )
                                })
                                .collect()
                        })?;
                    }
                }
                let remaining_bites = needed.saturating_sub(sacrificed);
                if remaining_bites > 0 {
                    self.tabletop_honor_actions_paid
                        .push((actor, format!("Gobble {remaining_bites} bite(s) of food")));
                }
            }
            ExtraActivationCost::MarkUnmarkedNodeOfSelf => {
                let id = granting_object
                    .or(source)
                    .ok_or(EffectError::InvalidCastResource)?;
                let total_nodes: u8 = self
                    .window
                    .cards()
                    .get(id)
                    .and_then(|card| card.card_id())
                    .and_then(|cid| self.programs.get(&cid))
                    .map(|program| {
                        program
                            .continuous
                            .iter()
                            .chain(&program.additional_battlefield_abilities)
                            .filter_map(|ab| match ab {
                                crate::characteristics::StaticContinuousAbility::Modifier {
                                    rule:
                                        crate::characteristics::StaticModifierRule::ChecklistNodes {
                                            count,
                                        },
                                    ..
                                } => Some(*count),
                                _ => None,
                            })
                            .max()
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                if total_nodes == 0 {
                    return Err(EffectError::InvalidCastResource);
                }
                let node_kind = CustomCounterKey::from_label("node")
                    .map(CounterKind::Custom)
                    .ok_or(EffectError::InvalidCastResource)?;
                let already_marked = self.counters_of_kind(id, node_kind);
                if already_marked >= RulesInteger::from(i64::from(total_nodes)) {
                    return Err(EffectError::InvalidCastResource);
                }
                let _ = self.pay_counter_delta_at_cut(
                    id,
                    node_kind,
                    CounterCostDelta::Add(std::num::NonZeroU8::MIN),
                    None,
                    cause.clone(),
                    turn,
                    append,
                )?;
            }
            ExtraActivationCost::SacrificeSource => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                let evaluated = self.evaluated_characteristics()?;
                if evaluated.sacrifice_prohibited(id)
                    || self.cost_sacrifice_prohibited(&evaluated, id)
                    || evaluated.get(id).is_none_or(|v| {
                        v.zone != ObjectZone::Battlefield || v.controller != Some(actor)
                    })
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::SacrificeCost,
                    &[(id, crate::object_identity::ObjectDestination::Graveyard)],
                )?;
                self.window = window;
                if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry) {
                    for movement in &movements {
                        payload.sacrificed_cost_objects.push(movement.after.id());
                        if let Some(lki) =
                            before.view().evaluated.get(movement.before.id()).cloned()
                        {
                            payload.sacrificed_cost_lkis.push(lki);
                        }
                    }
                }
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::SacrificeCost, ctrls))
                        .collect()
                })?;
            }
            ExtraActivationCost::ExileSource {
                from_graveyard,
                from_hand,
                granting_source,
            } => {
                let id = if *granting_source {
                    granting_object.ok_or(EffectError::InvalidCastResource)?
                } else {
                    source.ok_or(EffectError::InvalidCastResource)?
                };
                let expected = if *from_graveyard {
                    ObjectZone::Graveyard(actor)
                } else if *from_hand {
                    ObjectZone::Hand(actor)
                } else {
                    ObjectZone::Battlefield
                };
                if self
                    .window
                    .cards()
                    .get(id)
                    .is_none_or(|c| c.zone() != expected)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::ExileCost,
                    &[(id, crate::object_identity::ObjectDestination::Exile)],
                )?;
                self.window = window;
                if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry) {
                    for movement in &movements {
                        if movement.after.zone() == ObjectZone::Exile {
                            payload.exiled_cost_objects.push(movement.after.id());
                            if !*granting_source {
                                payload.exiled_source_object = Some(movement.after.id());
                            }
                        }
                    }
                }
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                        .collect()
                })?;
            }
            ExtraActivationCost::SourceAction(SourceActivationCost::ReturnToHand) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                if self
                    .window
                    .cards()
                    .get(id)
                    .is_none_or(|c| c.zone() != ObjectZone::Battlefield)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::SacrificeCost,
                    &[(id, crate::object_identity::ObjectDestination::Hand)],
                )?;
                self.window = window;
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| {
                            zone_occurrence_at(old, cur, m, ZoneReason::ReturnToOwnersHand, ctrls)
                        })
                        .collect()
                })?;
            }
            ExtraActivationCost::SourceAction(SourceActivationCost::Discard) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                if self
                    .window
                    .cards()
                    .get(id)
                    .is_none_or(|c| c.zone() != ObjectZone::Hand(actor))
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::DiscardCost,
                    &[(id, crate::object_identity::ObjectDestination::Graveyard)],
                )?;
                self.window = window;
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| {
                            zone_occurrence_at(
                                old,
                                cur,
                                m,
                                ZoneReason::Discard { player: actor },
                                ctrls,
                            )
                        })
                        .collect()
                })?;
            }
            ExtraActivationCost::PayLife(ExtraLifeCost::HalfUnits(halves)) => {
                let needed = RulesInteger::from(i64::from(*halves));
                if needed.is_positive() {
                    self.pay_half_life_at_cut(actor, needed, cause.clone(), turn, append)?;
                }
            }
            ExtraActivationCost::PayLife(amount) => {
                let life = match amount {
                    ExtraLifeCost::Fixed(n) => RulesInteger::from(i64::from(*n)),
                    ExtraLifeCost::HalfUnits(_) => unreachable!("handled above"),
                    ExtraLifeCost::CommanderColors => {
                        RulesInteger::from_usize(self.commander_mana_colors(actor)?.len())
                    }
                    ExtraLifeCost::ChosenX => chosen_x
                        .filter(|x| **x >= RulesInteger::from(0))
                        .cloned()
                        .ok_or(EffectError::InvalidCastResource)?,
                    ExtraLifeCost::HalfRoundedUp => {
                        let total = self
                            .life
                            .get(actor)
                            .cloned()
                            .ok_or(EffectError::InvalidCastResource)?;
                        if total.is_positive() {
                            total.nonnegative_half_rounded_up()
                        } else {
                            0.into()
                        }
                    }
                    ExtraLifeCost::Expr(expr) => {
                        if expr.is_chosen_x() {
                            chosen_x
                                .filter(|x| **x >= RulesInteger::from(0))
                                .cloned()
                                .ok_or(EffectError::InvalidCastResource)?
                        } else {
                            self.resolve_value_expr_with_source(actor, expr, None, source)?
                                .max(0.into())
                        }
                    }
                    // Handled directly during command-zone casting in `casting.rs` (CR 903.8).
                    ExtraLifeCost::CommanderTaxInstead { .. } => 0.into(),
                };
                if life.is_positive() {
                    let evaluated = self.evaluated_characteristics()?;
                    if evaluated.life_and_creature_costs_prohibited()
                        || !self.can_pay_life_at(&evaluated, actor, &life)
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                    self.pay_life_at_cut(actor, life, cause.clone(), turn, append)?;
                }
            }
            ExtraActivationCost::PayEnergy(expr) => {
                let needed = if expr.is_chosen_x() {
                    chosen_x.cloned().ok_or(EffectError::InvalidCastResource)?
                } else {
                    self.resolve_value_expr_with_source(actor, expr, None, source)?
                }
                .max(0.into());
                self.pay_energy_at_cut(actor, needed.clone(), cause.clone(), turn, append)?;
                if let Some(StackPayload::Instructions(value)) = self.payloads.get_mut(&entry) {
                    let prev = value.paid_energy.clone().unwrap_or_else(|| 0.into());
                    value.paid_energy = Some(prev.plus(&needed));
                }
            }
            ExtraActivationCost::PayAcorn(expr) => {
                let needed = if expr.is_chosen_x() {
                    chosen_x.cloned().ok_or(EffectError::InvalidCastResource)?
                } else {
                    self.resolve_value_expr_with_source(actor, expr, None, source)?
                }
                .max(0.into());
                self.pay_player_counter_at_cut(
                    actor,
                    CounterKind::Acorn,
                    needed,
                    cause.clone(),
                    turn,
                    append,
                )?;
            }
            ExtraActivationCost::UninstallDieResult { value } => {
                let src = source.ok_or(EffectError::InvalidCastResource)?;
                self.characteristics
                    .remove_stored_die_result(src, *value)
                    .ok_or(EffectError::InvalidCastResource)?;
            }
            ExtraActivationCost::HavePlayerGainLife { recipient, amount } => {
                let recipients: Vec<SeatId> = match recipient {
                    LifeGainCostRecipient::AnOpponent => self
                        .window
                        .apnap_players()?
                        .find(|&seat| seat != actor)
                        .into_iter()
                        .collect(),
                    LifeGainCostRecipient::EachOtherPlayer => self
                        .window
                        .apnap_players()?
                        .filter(|&seat| seat != actor)
                        .collect(),
                    LifeGainCostRecipient::Controller => vec![actor],
                };
                if recipients.is_empty() {
                    return Err(EffectError::InvalidCastResource);
                }
                let gain = RulesInteger::from(i64::from(*amount));
                if gain.is_positive() {
                    let before = self.rules_snapshot(turn)?;
                    let mut adjustments: BTreeMap<SeatId, crate::life::LifeAdjustment> = recipients
                        .into_iter()
                        .map(|seat| (seat, crate::life::LifeAdjustment::Gain(gain.clone())))
                        .collect();
                    let outcome = self.restrict_life_gains_with_mode(
                        &before.view().evaluated,
                        &mut adjustments,
                        &BTreeSet::new(),
                        Some(actor),
                        false,
                    )?;
                    let changes = self
                        .life
                        .apply_adjustments(&adjustments)
                        .map_err(|_| EffectError::InconsistentProgram)?;
                    if !changes.is_empty() {
                        self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                            Ok(changes
                                .into_iter()
                                .map(RulesOccurrence::LifeChanged)
                                .collect())
                        })?;
                    }
                    for (rep, event_amount) in outcome.mandatory {
                        self.execute_inline_replacement_body_with_amount(
                            &rep,
                            event_amount,
                            cause.clone(),
                            append,
                        )?;
                    }
                }
            }
            ExtraActivationCost::Mill(count) => {
                let needed = usize::from(count.get());
                let library = self.window.cards().library(actor);
                if library.len() < needed {
                    return Err(EffectError::InvalidCastResource);
                }
                let moves: Vec<_> = library[..needed]
                    .iter()
                    .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                    .collect();
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::MillCost,
                    &moves,
                )?;
                self.window = window;
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| {
                            zone_occurrence_at(
                                old,
                                cur,
                                m,
                                ZoneReason::Mill { player: actor },
                                ctrls,
                            )
                        })
                        .collect()
                })?;
            }
            ExtraActivationCost::SourceCounter { kind, delta } => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                let removed = self.pay_counter_delta_at_cut(
                    id,
                    *kind,
                    *delta,
                    chosen_x,
                    cause.clone(),
                    turn,
                    append,
                )?;
                if matches!(
                    delta,
                    CounterCostDelta::Remove(_)
                        | CounterCostDelta::RemoveAll
                        | CounterCostDelta::RemoveX
                ) {
                    record_removed(paid_named_counters, &removed);
                    if *kind == CounterKind::Loyalty {
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Global(
                                "last_loyalty_removed".to_owned(),
                            ),
                            crate::toolbox::StateTrackValue::Int(removed),
                        );
                    }
                }
            }
            ExtraActivationCost::RemovePermanentCounters {
                kind,
                count,
                all,
                filter,
            } => {
                let id = *take_n(cursor, 1)?
                    .first()
                    .ok_or(EffectError::InvalidCastResource)?;
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let (c0, c1) = filter.clauses();
                let allows_suspended_exile = std::iter::once(&c0).chain(c1.as_ref()).any(|c| {
                    c.flags
                        .contains(crate::program::ObjectFilterFlags::SUSPENDED)
                });
                let valid = evaluated.get(id).is_some_and(|view| {
                    let zone_ok = (view.zone == ObjectZone::Battlefield
                        && view.controller == Some(actor))
                        || (allows_suspended_exile
                            && view.zone == ObjectZone::Exile
                            && view.owner == actor);
                    zone_ok
                        && self.matches_object_filter(
                            *filter, view, actor, source, &excluded, &evaluated,
                        )
                });
                if !valid {
                    return Err(EffectError::InvalidCastResource);
                }
                if let Some(chosen_kind) = kind {
                    let delta = if *all {
                        CounterCostDelta::RemoveAll
                    } else {
                        let needed = resolve_count(*count)?;
                        let u = u8::try_from(needed)
                            .ok()
                            .and_then(std::num::NonZeroU8::new)
                            .ok_or(EffectError::InvalidCastResource)?;
                        CounterCostDelta::Remove(u)
                    };
                    let removed = self.pay_counter_delta_at_cut(
                        id,
                        *chosen_kind,
                        delta,
                        None,
                        cause.clone(),
                        turn,
                        append,
                    )?;
                    record_removed(paid_named_counters, &removed);
                } else {
                    let present_kinds: Vec<(CounterKind, RulesInteger)> = self
                        .characteristics
                        .present_permanent_counter_kinds(id)
                        .into_iter()
                        .map(|ck| (ck, self.counters_of_kind(id, ck)))
                        .filter(|(_, cnt)| cnt.is_positive())
                        .collect();
                    if *all {
                        if present_kinds.is_empty() {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let mut total_removed = RulesInteger::from(0);
                        for (ck, _) in present_kinds {
                            let removed = self.pay_counter_delta_at_cut(
                                id,
                                ck,
                                CounterCostDelta::RemoveAll,
                                None,
                                cause.clone(),
                                turn,
                                append,
                            )?;
                            total_removed = total_removed.plus(&removed);
                        }
                        record_removed(paid_named_counters, &total_removed);
                    } else {
                        let needed = resolve_count(*count)?;
                        let u = u8::try_from(needed)
                            .ok()
                            .and_then(std::num::NonZeroU8::new)
                            .ok_or(EffectError::InvalidCastResource)?;
                        let req = RulesInteger::from(i64::from(u.get()));
                        let chosen_kind = present_kinds
                            .iter()
                            .find(|(_, cnt)| *cnt >= req)
                            .map(|(ck, _)| *ck)
                            .ok_or(EffectError::InvalidCastResource)?;
                        let removed = self.pay_counter_delta_at_cut(
                            id,
                            chosen_kind,
                            CounterCostDelta::Remove(u),
                            None,
                            cause.clone(),
                            turn,
                            append,
                        )?;
                        record_removed(paid_named_counters, &removed);
                    }
                }
            }
            ExtraActivationCost::PutPermanentCounters {
                kind,
                count,
                filter,
            } => {
                let id = *take_n(cursor, 1)?
                    .first()
                    .ok_or(EffectError::InvalidCastResource)?;
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let valid = evaluated.get(id).is_some_and(|view| {
                    view.zone == ObjectZone::Battlefield
                        && view.controller == Some(actor)
                        && self.matches_object_filter(
                            *filter, view, actor, source, &excluded, &evaluated,
                        )
                });
                if !valid {
                    return Err(EffectError::InvalidCastResource);
                }
                let _ = self.pay_counter_delta_at_cut(
                    id,
                    *kind,
                    CounterCostDelta::Add(*count),
                    None,
                    cause.clone(),
                    turn,
                    append,
                )?;
            }
            ExtraActivationCost::SacrificePermanent {
                filter,
                count,
                distinct_names,
                count_expr,
            } => {
                let needed = if let Some(expr) = count_expr {
                    self.resolve_value_expr_with_source(actor, expr, None, source)?
                        .max(0.into())
                        .to_usize()
                        .ok_or(EffectError::InvalidCastResource)?
                } else if count.is_none() && chosen_x.is_none() {
                    selected.len().saturating_sub(*cursor)
                } else {
                    resolve_count(*count)?
                };
                let ids = take_n(cursor, needed)?;
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                for &id in &ids {
                    if (evaluated.sacrifice_prohibited(id)
                        || self.cost_sacrifice_prohibited(&evaluated, id))
                        || !evaluated.get(id).is_some_and(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(actor)
                                && self.matches_object_filter(
                                    *filter, view, actor, source, &excluded, &evaluated,
                                )
                        })
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                if *distinct_names && !self.objects_have_distinct_names(&ids, &evaluated) {
                    return Err(EffectError::InvalidCastResource);
                }
                if !ids.is_empty() {
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.pay_selected_activation_costs(
                        entry,
                        actor,
                        crate::program::ZoneActionKind::SacrificeCost,
                        &moves,
                    )?;
                    self.window = window;
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for movement in &movements {
                            payload.sacrificed_cost_objects.push(movement.after.id());
                            if let Some(lki) =
                                before.view().evaluated.get(movement.before.id()).cloned()
                            {
                                payload.sacrificed_cost_lkis.push(lki);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(old, cur, m, ZoneReason::SacrificeCost, ctrls)
                            })
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::TapPermanent {
                filter,
                count,
                exclude_source,
                min_total_power,
            } => {
                let needed = if count.is_none() && min_total_power.is_some() && chosen_x.is_none() {
                    selected.len().saturating_sub(*cursor)
                } else {
                    resolve_count(*count)?
                };
                let ids = take_n(cursor, needed)?;
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                for &id in &ids {
                    if (*exclude_source && Some(id) == source)
                        || self.window.cards().get(id).and_then(GameObject::tapped) != Some(false)
                        || !evaluated.get(id).is_some_and(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(actor)
                                && !view.cant_become_tapped_except_attacking
                                && self.matches_object_filter(
                                    *filter, view, actor, source, &excluded, &evaluated,
                                )
                        })
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                if let Some(min_power) = *min_total_power {
                    let mut total = RulesInteger::from(0);
                    for &id in &ids {
                        let Some(power) = evaluated.get(id).and_then(|obj| {
                            obj.power_toughness
                                .as_ref()
                                .map(|pt| pt.derived.power.clone())
                                .or_else(|| {
                                    obj.defined
                                        .printed_pt
                                        .as_ref()
                                        .map(|pt| pt.baseline().power)
                                })
                        }) else {
                            return Err(EffectError::InvalidCastResource);
                        };
                        total = total.plus(&power);
                    }
                    if total < RulesInteger::from(i64::from(min_power)) {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                if !ids.is_empty() {
                    for &id in &ids {
                        self.turn_face_up_if_pending_before_event(
                            id,
                            crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                            cause.clone(),
                            append,
                        )?;
                    }
                    let before = self.rules_snapshot(turn)?;
                    let (window, changes) =
                        if self.window.resolving().is_some_and(|r| r.id() == entry) {
                            self.window.tap_for_effect(entry, &ids)?
                        } else {
                            self.window.tap_for_cast_cost(entry, &ids)?
                        };
                    self.window = window;
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for &tapped_id in &ids {
                            if !payload.tapped_cost_objects.contains(&tapped_id) {
                                payload.tapped_cost_objects.push(tapped_id);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                        Ok(occurrence_flow::status_occurrences(
                            changes,
                            StatusReason::ActivatedAbilityCost,
                        ))
                    })?;
                }
            }
            ExtraActivationCost::UntapPermanent {
                filter,
                count,
                exclude_source,
            } => {
                let ids = take_n(cursor, usize::from(count.get()))?;
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                for &id in &ids {
                    if (*exclude_source && Some(id) == source)
                        || self.window.cards().get(id).and_then(GameObject::tapped) != Some(true)
                        || !evaluated.get(id).is_some_and(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(actor)
                                && self.matches_object_filter(
                                    *filter, view, actor, source, &excluded, &evaluated,
                                )
                        })
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                let before = self.rules_snapshot(turn)?;
                let occurrences = self.untap_for_effect_with_stun(entry, &ids)?;
                self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                    Ok(occurrences)
                })?;
            }
            ExtraActivationCost::BouncePermanent {
                filter,
                count,
                exclude_source,
                for_beam_me_up,
                for_granted_beam_me_up,
            } => {
                let needed = resolve_count(*count)?;
                let ids = take_n(cursor, needed)?;
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                for &id in &ids {
                    if (*exclude_source && Some(id) == source)
                        || !evaluated.get(id).is_some_and(|view| {
                            view.zone == ObjectZone::Battlefield
                                && !view.cant_leave_battlefield
                                && view.controller == Some(actor)
                                && !(*for_beam_me_up && view.cant_be_beamed_up)
                                && !(*for_granted_beam_me_up && view.cant_be_beamed_up_for_granted)
                                && self.matches_object_filter(
                                    *filter, view, actor, source, &excluded, &evaluated,
                                )
                        })
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                let moves: Vec<_> = ids
                    .iter()
                    .map(|&id| (id, crate::object_identity::ObjectDestination::Hand))
                    .collect();
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::ReturnToHand,
                    &moves,
                )?;
                self.window = window;
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| {
                            zone_occurrence_at(old, cur, m, ZoneReason::ReturnToOwnersHand, ctrls)
                        })
                        .collect()
                })?;
            }
            ExtraActivationCost::DiscardCards {
                filter,
                count,
                whole_hand,
                random,
                distinct_names,
            } => {
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let ids: Vec<ObjectId> = if *whole_hand {
                    self.window
                        .cards()
                        .iter()
                        .filter(|c| c.zone() == ObjectZone::Hand(actor) && c.card_id().is_some())
                        .map(GameObject::id)
                        .collect()
                } else if *random {
                    let needed = resolve_count(*count)?;
                    let mut matching: Vec<ObjectId> = self
                        .window
                        .cards()
                        .iter()
                        .filter(|c| {
                            c.zone() == ObjectZone::Hand(actor)
                                && c.card_id().is_some()
                                && Some(c.id()) != source
                                && evaluated.get(c.id()).is_some_and(|view| {
                                    self.matches_object_filter(
                                        *filter, view, actor, source, &excluded, &evaluated,
                                    )
                                })
                        })
                        .map(GameObject::id)
                        .collect();
                    if matching.len() < needed {
                        return Err(EffectError::InvalidCastResource);
                    }
                    if let Some(mut tape) = self.cost_entropy.take() {
                        let mut chosen = Vec::with_capacity(needed);
                        for _ in 0..needed {
                            let (idx, next_tape) =
                                tape.uniform_index(matching.len()).map_err(|error| {
                                    EffectError::Window(StackWindowError::Objects(
                                        crate::object_identity::ObjectIdentityError::Entropy(error),
                                    ))
                                })?;
                            tape = next_tape;
                            chosen.push(matching.remove(idx));
                        }
                        self.cost_entropy = Some(tape);
                        chosen
                    } else {
                        matching.into_iter().take(needed).collect()
                    }
                } else {
                    let needed = resolve_count(*count)?;
                    take_n(cursor, needed)?
                };
                for &id in &ids {
                    if !evaluated.get(id).is_some_and(|view| {
                        view.zone == ObjectZone::Hand(actor)
                            && self.matches_object_filter(
                                *filter, view, actor, source, &excluded, &evaluated,
                            )
                    }) {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                if *distinct_names && !self.objects_have_distinct_names(&ids, &evaluated) {
                    return Err(EffectError::InvalidCastResource);
                }
                if !ids.is_empty() {
                    if let Some(&first_id) = ids.first()
                        && let Some(view) = evaluated.get(first_id).cloned()
                    {
                        let mana_value = self
                            .copiable_program(first_id)
                            .map(Program::mana_value)
                            .unwrap_or_else(|| 0.into());
                        if let Some(StackPayload::Instructions(payload)) =
                            self.payloads.get_mut(&entry)
                        {
                            payload.discarded_cost_card = Some((mana_value, Box::new(view)));
                        }
                    }
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.pay_selected_activation_costs(
                        entry,
                        actor,
                        crate::program::ZoneActionKind::DiscardCost,
                        &moves,
                    )?;
                    self.window = window;
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        let mut occs: Vec<RulesOccurrence> = movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(
                                    old,
                                    cur,
                                    m,
                                    ZoneReason::Discard { player: actor },
                                    ctrls,
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        if *random && !movements.is_empty() {
                            occs.push(RulesOccurrence::KeywordActionPerformed {
                                player: actor,
                                action: crate::program::PlayerTriggerAction::DiscardedAtRandom,
                            });
                        }
                        Ok(occs)
                    })?;
                }
            }
            ExtraActivationCost::ChooseObject { filter, zones } => {
                let ids = take_n(cursor, 1)?;
                let id = ids[0];
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                let in_zone = zones.iter().any(|z| match z {
                    crate::program::SourceZoneKind::Battlefield => {
                        view.zone == ObjectZone::Battlefield
                    }
                    crate::program::SourceZoneKind::Hand => view.zone == ObjectZone::Hand(actor),
                    crate::program::SourceZoneKind::Graveyard => {
                        matches!(view.zone, ObjectZone::Graveyard(_))
                    }
                    crate::program::SourceZoneKind::Exile => view.zone == ObjectZone::Exile,
                    crate::program::SourceZoneKind::Library => {
                        matches!(view.zone, ObjectZone::Library(_))
                    }
                    crate::program::SourceZoneKind::Stack => view.zone == ObjectZone::Stack,
                    crate::program::SourceZoneKind::Command => view.zone == ObjectZone::Command,
                });
                if !in_zone
                    || !self
                        .matches_object_filter(*filter, view, actor, source, &excluded, &evaluated)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let last_power = view
                    .power_toughness
                    .as_ref()
                    .map(|stats| stats.derived.power.clone())
                    .unwrap_or_else(|| 0.into());
                let mana_value = self
                    .copiable_program(id)
                    .map(Program::mana_value)
                    .unwrap_or_else(|| 0.into());
                if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry) {
                    payload.revealed_cost_card = Some(RevealedCostCard {
                        object: id,
                        last_power,
                        mana_value,
                    });
                }
            }
            ExtraActivationCost::RevealHand {
                filter,
                count,
                allow_controlled,
                whole_hand,
            } => {
                let ids: Vec<ObjectId> = if *whole_hand {
                    self.window
                        .cards()
                        .iter()
                        .filter(|c| c.zone() == ObjectZone::Hand(actor) && c.card_id().is_some())
                        .map(GameObject::id)
                        .collect()
                } else {
                    let needed = resolve_count(*count)?;
                    take_n(cursor, needed)?
                };
                let unique: BTreeSet<_> = ids.iter().copied().collect();
                if unique.len() != ids.len() {
                    return Err(EffectError::InvalidCastResource);
                }
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let mut revealed = Vec::new();
                for &id in &ids {
                    let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                    let in_hand = view.zone == ObjectZone::Hand(actor);
                    let controlled_bf = *allow_controlled
                        && view.zone == ObjectZone::Battlefield
                        && view.controller == Some(actor);
                    if (!in_hand && !controlled_bf)
                        || !self.matches_object_filter(
                            *filter, view, actor, source, &excluded, &evaluated,
                        )
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                    if in_hand {
                        revealed.push(
                            self.window
                                .cards()
                                .get(id)
                                .cloned()
                                .ok_or(EffectError::InvalidCastResource)?,
                        );
                    }
                }
                if !revealed.is_empty() {
                    if let [only] = revealed.as_slice() {
                        let last_power = evaluated
                            .get(only.id())
                            .and_then(|o| o.power_toughness.as_ref())
                            .map(|stats| stats.derived.power.clone())
                            .unwrap_or_else(|| 0.into());
                        let mana_value = self
                            .copiable_program(only.id())
                            .map(Program::mana_value)
                            .unwrap_or_else(|| 0.into());
                        if let Some(StackPayload::Instructions(payload)) =
                            self.payloads.get_mut(&entry)
                        {
                            payload.revealed_cost_card = Some(RevealedCostCard {
                                object: only.id(),
                                last_power,
                                mana_value,
                            });
                        }
                    }
                    let before = self.rules_snapshot(turn)?;
                    self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                        Ok(revealed
                            .iter()
                            .map(|object| RulesOccurrence::HandCardRevealed {
                                object: object.clone(),
                            })
                            .collect())
                    })?;
                }
            }
            ExtraActivationCost::ExileObjects {
                zone,
                filter,
                count,
                exclude_source,
                count_expr,
                share_card_type,
                distinct_names,
            } => {
                let needed = if let Some(expr) = count_expr {
                    self.resolve_value_expr_with_source(actor, expr, None, source)?
                        .max(0.into())
                        .to_usize()
                        .ok_or(EffectError::InvalidCastResource)?
                } else if count.is_none() && chosen_x.is_none() {
                    selected.len().saturating_sub(*cursor)
                } else {
                    resolve_count(*count)?
                };
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let ids: Vec<ObjectId> = if *zone == CostExileZone::GraveyardTopMatching {
                    let mut picked = Vec::with_capacity(needed);
                    for &id in self.window.cards().graveyard(actor) {
                        if picked.len() == needed {
                            break;
                        }
                        if *exclude_source && Some(id) == source {
                            continue;
                        }
                        if let Some(view) = evaluated.get(id)
                            && self.matches_object_filter(
                                *filter, view, actor, source, &excluded, &evaluated,
                            )
                        {
                            picked.push(id);
                        }
                    }
                    if picked.len() < needed {
                        return Err(EffectError::InvalidCastResource);
                    }
                    picked
                } else {
                    let ids = take_n(cursor, needed)?;
                    for &id in &ids {
                        if *exclude_source && Some(id) == source {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                        let zone_ok = match zone {
                            CostExileZone::Hand => view.zone == ObjectZone::Hand(actor),
                            CostExileZone::Graveyard | CostExileZone::GraveyardTopMatching => {
                                view.zone == ObjectZone::Graveyard(actor)
                            }
                            CostExileZone::Battlefield => {
                                view.zone == ObjectZone::Battlefield
                                    && view.controller == Some(actor)
                            }
                            CostExileZone::BattlefieldOrGraveyard => {
                                (view.zone == ObjectZone::Battlefield
                                    && view.controller == Some(actor))
                                    || view.zone == ObjectZone::Graveyard(actor)
                            }
                            CostExileZone::OutsideTheGame => {
                                view.zone == ObjectZone::OutsideTheGame(actor)
                            }
                        };
                        if !zone_ok
                            || !self.matches_object_filter(
                                *filter, view, actor, source, &excluded, &evaluated,
                            )
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    if *share_card_type && ids.len() >= 2 {
                        let mut shared: Option<BTreeSet<CardType>> = None;
                        for &id in &ids {
                            let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                            let types: BTreeSet<CardType> =
                                view.current_types.iter().copied().collect();
                            shared = Some(match shared {
                                None => types,
                                Some(prev) => prev.intersection(&types).copied().collect(),
                            });
                        }
                        if shared.is_none_or(|s| s.is_empty()) {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    if *distinct_names && !self.objects_have_distinct_names(&ids, &evaluated) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    ids
                };
                if !ids.is_empty() {
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Exile))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.pay_selected_activation_costs(
                        entry,
                        actor,
                        crate::program::ZoneActionKind::ExileCost,
                        &moves,
                    )?;
                    self.window = window;
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for movement in &movements {
                            if movement.after.zone() == ObjectZone::Exile {
                                payload.exiled_cost_objects.push(movement.after.id());
                            }
                        }
                    }
                    if matches!(
                        *zone,
                        CostExileZone::Graveyard
                            | CostExileZone::Battlefield
                            | CostExileZone::Hand
                            | CostExileZone::OutsideTheGame
                    ) {
                        let link_source = source.or_else(|| {
                            self.window
                                .entries()
                                .iter()
                                .find(|e| e.id() == entry)
                                .and_then(|e| match e.kind() {
                                    StackKind::CardSpell(id) => Some(*id),
                                    _ => None,
                                })
                        });
                        for movement in &movements {
                            if movement.after.zone() == ObjectZone::Exile
                                && let Some(src_id) = link_source
                            {
                                self.independent_exile_links
                                    .entry((src_id, crate::program::LinkedExileGroup::SourceLinked))
                                    .or_default()
                                    .insert(movement.after.id());
                            }
                        }
                        if let [movement] = movements.as_slice()
                            && movement.after.zone() == ObjectZone::Exile
                        {
                            let exiled_id = movement.after.id();
                            let power = self
                                .current_characteristics(exiled_id)?
                                .and_then(|card| {
                                    card.power_toughness.map(|stats| stats.derived.power)
                                })
                                .unwrap_or_else(|| 0.into());
                            if let Some(StackPayload::Instructions(payload)) =
                                self.payloads.get_mut(&entry)
                            {
                                payload.exiled_cost_creature = Some((exiled_id, power));
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::CollectEvidence(min_mv) => {
                let stack_entry = self
                    .window
                    .entries()
                    .iter()
                    .chain(self.window.resolving())
                    .find(|e| e.id() == entry);
                let needed = if let crate::program::ValueExpr::QueryAggregate {
                    query,
                    op: crate::program::QueryAggregateOp::Stat { stat, op },
                } = min_mv.as_ref()
                    && let Some(se) = stack_entry
                {
                    let ids = self.eval_object_query_at(
                        actor,
                        Some(se),
                        query,
                        self.resolution_cursor(),
                    )?;
                    let evaluated = self.evaluated_characteristics()?;
                    let mut acc: Option<RulesInteger> = None;
                    for id in ids {
                        let val = match stat {
                            crate::program::ObjectStatKind::ManaValue => {
                                self.permanent_mana_value(id).unwrap_or_else(|| 0.into())
                            }
                            crate::program::ObjectStatKind::Power => evaluated
                                .get(id)
                                .and_then(|o| o.power_toughness.as_ref())
                                .map(|pt| pt.derived.power.clone())
                                .unwrap_or_else(|| 0.into()),
                            crate::program::ObjectStatKind::Toughness => evaluated
                                .get(id)
                                .and_then(|o| o.power_toughness.as_ref())
                                .map(|pt| pt.derived.toughness.clone())
                                .unwrap_or_else(|| 0.into()),
                            crate::program::ObjectStatKind::Loyalty => {
                                self.counters_of_kind(id, CounterKind::Loyalty)
                            }
                            _ => self.permanent_mana_value(id).unwrap_or_else(|| 0.into()),
                        };
                        acc = Some(match (acc, op) {
                            (None, _) => val,
                            (Some(a), crate::program::StatAggregate::Sum) => a.plus(&val),
                            (Some(a), crate::program::StatAggregate::Max) => a.max(val),
                            (Some(a), crate::program::StatAggregate::Min) => a.min(val),
                            (Some(a), crate::program::StatAggregate::CountDistinct) => {
                                a.plus(&1.into())
                            }
                        });
                    }
                    acc.unwrap_or_else(|| 0.into()).max(0.into())
                } else {
                    self.resolve_value_expr_with_source(
                        actor,
                        min_mv,
                        self.resolution_cursor(),
                        source,
                    )?
                    .max(0.into())
                };
                let mut total = RulesInteger::from(0);
                let mut ids = Vec::new();
                while *cursor < selected.len() && total < needed {
                    let id = selected[*cursor];
                    if self.window.cards().get(id).is_none_or(|c| {
                        c.zone() != ObjectZone::Graveyard(actor) || c.card_id().is_none()
                    }) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let card_mv = self
                        .window
                        .cards()
                        .get(id)
                        .and_then(GameObject::card_id)
                        .and_then(|cid| self.programs.get(&cid))
                        .map(Program::mana_value)
                        .unwrap_or_else(|| 0.into());
                    total = total.plus(&card_mv);
                    ids.push(id);
                    *cursor += 1;
                }
                if total < needed {
                    return Err(EffectError::InvalidCastResource);
                }
                let unique: BTreeSet<_> = ids.iter().copied().collect();
                if unique.len() != ids.len() {
                    return Err(EffectError::InvalidCastResource);
                }
                if !ids.is_empty() {
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Exile))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.pay_selected_activation_costs(
                        entry,
                        actor,
                        crate::program::ZoneActionKind::ExileCost,
                        &moves,
                    )?;
                    self.window = window;
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::Forage => {
                let remaining = &selected[*cursor..];
                if let Some(&first) = remaining.first()
                    && let evaluated = self.evaluated_characteristics()?
                    && evaluated.get(first).is_some_and(|v| {
                        v.zone == ObjectZone::Battlefield
                            && v.controller == Some(actor)
                            && v.current_artifact_subtypes
                                .contains(&crate::program::ArtifactSubtype::Food)
                    })
                {
                    if evaluated.sacrifice_prohibited(first)
                        || self.cost_sacrifice_prohibited(&evaluated, first)
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                    *cursor += 1;
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.pay_selected_activation_costs(
                        entry,
                        actor,
                        crate::program::ZoneActionKind::SacrificeCost,
                        &[(first, crate::object_identity::ObjectDestination::Graveyard)],
                    )?;
                    self.window = window;
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for movement in &movements {
                            payload.sacrificed_cost_objects.push(movement.after.id());
                            if let Some(lki) =
                                before.view().evaluated.get(movement.before.id()).cloned()
                            {
                                payload.sacrificed_cost_lkis.push(lki);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(old, cur, m, ZoneReason::SacrificeCost, ctrls)
                            })
                            .collect()
                    })?;
                } else {
                    let ids = take_n(cursor, 3)?;
                    let unique: BTreeSet<_> = ids.iter().copied().collect();
                    if unique.len() != ids.len() {
                        return Err(EffectError::InvalidCastResource);
                    }
                    for &id in &ids {
                        if self.window.cards().get(id).is_none_or(|c| {
                            c.zone() != ObjectZone::Graveyard(actor) || c.card_id().is_none()
                        }) {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Exile))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.pay_selected_activation_costs(
                        entry,
                        actor,
                        crate::program::ZoneActionKind::ExileCost,
                        &moves,
                    )?;
                    self.window = window;
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::Waterbend {
                mana: waterbend_mana,
                x_symbols,
            } => {
                let mut tapped_helpers = Vec::new();
                let evaluated = self.evaluated_characteristics()?;
                while *cursor < selected.len() {
                    let id = selected[*cursor];
                    if self.window.cards().get(id).and_then(GameObject::tapped) == Some(false)
                        && evaluated.get(id).is_some_and(|v| {
                            v.zone == ObjectZone::Battlefield
                                && v.controller == Some(actor)
                                && !v.cant_become_tapped_except_attacking
                                && (v.has_type(CardType::Artifact) || v.is_creature())
                        })
                    {
                        tapped_helpers.push(id);
                        *cursor += 1;
                    } else {
                        break;
                    }
                }
                if !tapped_helpers.is_empty() {
                    for &id in &tapped_helpers {
                        self.turn_face_up_if_pending_before_event(
                            id,
                            crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                            cause.clone(),
                            append,
                        )?;
                    }
                    let before = self.rules_snapshot(turn)?;
                    let (window, changes) =
                        if self.window.resolving().is_some_and(|r| r.id() == entry) {
                            self.window.tap_for_effect(entry, &tapped_helpers)?
                        } else {
                            self.window.tap_for_cast_cost(entry, &tapped_helpers)?
                        };
                    self.window = window;
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for &tapped_id in &tapped_helpers {
                            if !payload.tapped_cost_objects.contains(&tapped_id) {
                                payload.tapped_cost_objects.push(tapped_id);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                        Ok(occurrence_flow::status_occurrences(
                            changes,
                            StatusReason::ActivatedAbilityCost,
                        ))
                    })?;
                }
                let mut remaining_cost = waterbend_mana.clone();
                if *x_symbols > 0 {
                    let x = chosen_x.ok_or(EffectError::InvalidCastResource)?;
                    if *x < 0.into() {
                        return Err(EffectError::InvalidCastResource);
                    }
                    remaining_cost.generic = remaining_cost
                        .generic
                        .plus(&x.times(&RulesInteger::from(i64::from(*x_symbols))));
                }
                remaining_cost.generic = remaining_cost
                    .generic
                    .minus(&RulesInteger::from_usize(tapped_helpers.len()))
                    .max(0.into());
                if remaining_cost != ManaCost::free() {
                    let mut auto_spend = Vec::new();
                    let mut used_by_type: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    for (&mana_type, req_amt) in &remaining_cost.required {
                        if req_amt.is_positive() {
                            let reserved = reserved_unrestricted
                                .get(&mana_type)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            let avail = self
                                .unrestricted_mana(actor, mana_type)
                                .minus(&reserved)
                                .max(0.into());
                            if avail < *req_amt {
                                return Err(EffectError::InsufficientMana);
                            }
                            used_by_type.insert(mana_type, req_amt.clone());
                            auto_spend.push(ManaSpend {
                                mana_type,
                                amount: req_amt.clone(),
                            });
                        }
                    }
                    let mut gen_needed = remaining_cost.generic.clone();
                    for mana_type in [
                        ManaType::Colourless,
                        ManaType::White,
                        ManaType::Blue,
                        ManaType::Black,
                        ManaType::Red,
                        ManaType::Green,
                    ] {
                        if !gen_needed.is_positive() {
                            break;
                        }
                        let reserved = reserved_unrestricted
                            .get(&mana_type)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        let already = used_by_type
                            .get(&mana_type)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        let avail = self
                            .unrestricted_mana(actor, mana_type)
                            .minus(&reserved)
                            .minus(&already)
                            .max(0.into());
                        if avail.is_positive() {
                            let take = avail.min(gen_needed.clone());
                            gen_needed = gen_needed.minus(&take);
                            if let Some(existing) =
                                auto_spend.iter_mut().find(|s| s.mana_type == mana_type)
                            {
                                existing.amount = existing.amount.plus(&take);
                            } else {
                                auto_spend.push(ManaSpend {
                                    mana_type,
                                    amount: take,
                                });
                            }
                        }
                    }
                    if gen_needed.is_positive() {
                        return Err(EffectError::InsufficientMana);
                    }
                    let auto_payment = ManaPayment {
                        from_lots: Default::default(),
                        spend: auto_spend,
                    };
                    let spend =
                        self.prepare_mana_payment(&remaining_cost, Some(&auto_payment), actor)?;
                    let receipt = ManaPaymentRecord {
                        from_lots: Default::default(),
                        source: entry,
                        payer: actor,
                        cost: remaining_cost,
                        spend,
                        restricted_mana: Vec::new(),
                    };
                    self.debit_mana_at_cut(&receipt, false, turn, append)?;
                }
            }
            ExtraActivationCost::Blight(count) => {
                let amount = resolve_count(*count)?;
                if amount > 0 {
                    let id = *take_n(cursor, 1)?
                        .first()
                        .ok_or(EffectError::InvalidCastResource)?;
                    let evaluated = self.evaluated_characteristics()?;
                    if !evaluated.get(id).is_some_and(|v| {
                        v.zone == ObjectZone::Battlefield
                            && v.controller == Some(actor)
                            && v.is_creature()
                    }) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let u = u8::try_from(amount)
                        .ok()
                        .and_then(std::num::NonZeroU8::new)
                        .ok_or(EffectError::InvalidCastResource)?;
                    let _ = self.pay_counter_delta_at_cut(
                        id,
                        CounterKind::MinusOne,
                        CounterCostDelta::Add(u),
                        None,
                        cause.clone(),
                        turn,
                        append,
                    )?;
                }
            }
            ExtraActivationCost::ProcessExiledCard => {
                let id = *take_n(cursor, 1)?
                    .first()
                    .ok_or(EffectError::InvalidCastResource)?;
                let card = self
                    .window
                    .cards()
                    .get(id)
                    .ok_or(EffectError::InvalidCastResource)?;
                let opponents = self.opponents_of(actor)?;
                if card.zone() != ObjectZone::Exile || !opponents.contains(&card.owner()) {
                    return Err(EffectError::InvalidCastResource);
                }
                let before = self.rules_snapshot(turn)?;
                let (window, movements) = self.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::ExileCost,
                    &[(id, crate::object_identity::ObjectDestination::Graveyard)],
                )?;
                self.window = window;
                self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                        .collect()
                })?;
            }
            ExtraActivationCost::Unattach { self_source } => {
                let id = if *self_source {
                    granting_object
                        .or(source)
                        .ok_or(EffectError::InvalidCastResource)?
                } else {
                    *take_n(cursor, 1)?
                        .first()
                        .ok_or(EffectError::InvalidCastResource)?
                };
                let prev_host = self.characteristics.attachments.get(&id).copied();
                let host_subtypes: Vec<spellwake_contracts::creature_types::CreatureTypeId> =
                    if let Some(TargetRef::Object(host)) = prev_host {
                        self.evaluated_characteristics()?
                            .get(host)
                            .map(|v| v.defined.creature_subtypes.iter().copied().collect())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                if self.characteristics.attachments.remove(&id).is_none() {
                    return Err(EffectError::InvalidCastResource);
                }
                for ct in host_subtypes {
                    self.state_tracks.set(
                        crate::toolbox::StateTrackKey::Object(
                            id,
                            format!("unattached_from_subtype_{ct:?}"),
                        ),
                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(1)),
                    );
                }
            }
            ExtraActivationCost::PayMana(mana_cost) => {
                if *mana_cost != ManaCost::free() {
                    let mut auto_spend: Vec<ManaSpend> = Vec::new();
                    let mut used_by_type: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    for (&mana_type, req_amt) in &mana_cost.required {
                        if req_amt.is_positive() {
                            let reserved = reserved_unrestricted
                                .get(&mana_type)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            let avail = self
                                .unrestricted_mana(actor, mana_type)
                                .minus(&reserved)
                                .max(0.into());
                            if avail < *req_amt {
                                return Err(EffectError::InsufficientMana);
                            }
                            used_by_type.insert(mana_type, req_amt.clone());
                            auto_spend.push(ManaSpend {
                                mana_type,
                                amount: req_amt.clone(),
                            });
                        }
                    }
                    let mut gen_needed = mana_cost.generic.clone();
                    for mana_type in ManaType::ALL {
                        if !gen_needed.is_positive() {
                            break;
                        }
                        let reserved = reserved_unrestricted
                            .get(&mana_type)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        let already = used_by_type
                            .get(&mana_type)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        let avail = self
                            .unrestricted_mana(actor, mana_type)
                            .minus(&reserved)
                            .minus(&already)
                            .max(0.into());
                        if avail.is_positive() {
                            let take = avail.min(gen_needed.clone());
                            gen_needed = gen_needed.minus(&take);
                            if let Some(existing) =
                                auto_spend.iter_mut().find(|s| s.mana_type == mana_type)
                            {
                                existing.amount = existing.amount.plus(&take);
                            } else {
                                auto_spend.push(ManaSpend {
                                    mana_type,
                                    amount: take,
                                });
                            }
                        }
                    }
                    if gen_needed.is_positive() {
                        return Err(EffectError::InsufficientMana);
                    }
                    let auto_payment = ManaPayment {
                        from_lots: Default::default(),
                        spend: auto_spend,
                    };
                    let spend = self.prepare_mana_payment(mana_cost, Some(&auto_payment), actor)?;
                    let receipt = ManaPaymentRecord {
                        from_lots: Default::default(),
                        source: entry,
                        payer: actor,
                        cost: mana_cost.clone(),
                        spend,
                        restricted_mana: Vec::new(),
                    };
                    self.debit_mana_at_cut(&receipt, false, turn, append)?;
                }
            }
            ExtraActivationCost::PaySnowMana(count) => {
                let mut needed = RulesInteger::from(i64::from(count.get()));
                let mut spend = Vec::new();
                for mana_type in ManaType::ALL {
                    if !needed.is_positive() {
                        break;
                    }
                    let reserved = reserved_unrestricted
                        .get(&mana_type)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let available_unrestricted = self
                        .unrestricted_mana(actor, mana_type)
                        .minus(&reserved)
                        .max(0.into());
                    let snow_in_pool = self
                        .floating_mana
                        .source_traits
                        .get(&(actor, mana_type))
                        .map_or_else(
                            || 0.into(),
                            |traits| {
                                traits
                                    .counts
                                    .get(&crate::program::ManaSourceTrait::Snow)
                                    .cloned()
                                    .unwrap_or_else(|| 0.into())
                            },
                        );
                    let available_snow = snow_in_pool.min(available_unrestricted);
                    if available_snow.is_positive() {
                        let take = needed.clone().min(available_snow);
                        spend.push(ManaSpend {
                            mana_type,
                            amount: take.clone(),
                        });
                        needed = needed.minus(&take);
                    }
                }
                if needed.is_positive() {
                    return Err(EffectError::InsufficientMana);
                }
                let receipt = ManaPaymentRecord {
                    from_lots: Default::default(),
                    source: entry,
                    payer: actor,
                    cost: ManaCost::generic(RulesInteger::from(i64::from(count.get()))),
                    spend,
                    restricted_mana: Vec::new(),
                };
                self.debit_mana_at_cut(&receipt, false, turn, append)?;
            }
            ExtraActivationCost::PayLegendaryMana(count)
            | ExtraActivationCost::PayMulticolorSourceMana(count) => {
                let required_trait = if matches!(cost, ExtraActivationCost::PayLegendaryMana(_)) {
                    crate::program::ManaSourceTrait::Legendary
                } else {
                    crate::program::ManaSourceTrait::MulticolorProducer
                };
                let mut needed = RulesInteger::from(i64::from(count.get()));
                let mut spend = Vec::new();
                for mana_type in ManaType::ALL {
                    if !needed.is_positive() {
                        break;
                    }
                    let reserved = reserved_unrestricted
                        .get(&mana_type)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let available_unrestricted = self
                        .unrestricted_mana(actor, mana_type)
                        .minus(&reserved)
                        .max(0.into());
                    let trait_in_pool = self
                        .floating_mana
                        .source_traits
                        .get(&(actor, mana_type))
                        .map_or_else(
                            || 0.into(),
                            |traits| {
                                traits
                                    .counts
                                    .get(&required_trait)
                                    .cloned()
                                    .unwrap_or_else(|| 0.into())
                            },
                        );
                    let available_trait = trait_in_pool.min(available_unrestricted);
                    if available_trait.is_positive() {
                        let take = needed.clone().min(available_trait);
                        spend.push(ManaSpend {
                            mana_type,
                            amount: take.clone(),
                        });
                        needed = needed.minus(&take);
                    }
                }
                if needed.is_positive() {
                    return Err(EffectError::InsufficientMana);
                }
                let receipt = ManaPaymentRecord {
                    from_lots: Default::default(),
                    source: entry,
                    payer: actor,
                    cost: ManaCost::generic(RulesInteger::from(i64::from(count.get()))),
                    spend,
                    restricted_mana: Vec::new(),
                };
                self.debit_mana_at_cut(&receipt, false, turn, append)?;
            }
            ExtraActivationCost::PayLandDrop(count) => {
                if !self.is_active_seat(actor) {
                    return Err(EffectError::InsufficientMana);
                }
                let needed = u16::from(count.get());
                let allowance = self.land_play_allowance(actor)?;
                let played = self
                    .characteristics
                    .lands_played_this_turn
                    .get(&actor)
                    .copied()
                    .unwrap_or(0);
                let played_after = played.saturating_add(needed);
                if RulesInteger::from(i64::from(played_after)) > allowance {
                    return Err(EffectError::InsufficientMana);
                }
                self.characteristics
                    .lands_played_this_turn
                    .insert(actor, played_after);
            }
            ExtraActivationCost::PayHalfMana { mana_type, count } => {
                let mut needed_halves = RulesInteger::from(i64::from(count.get()));
                let existing_halves = self
                    .floating_mana
                    .half_mana
                    .get(&(actor, *mana_type))
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let from_halves = needed_halves.clone().min(existing_halves.clone());
                if from_halves.is_positive() {
                    let rem = existing_halves.minus(&from_halves);
                    if rem.is_positive() {
                        self.floating_mana
                            .half_mana
                            .insert((actor, *mana_type), rem);
                    } else {
                        self.floating_mana.half_mana.remove(&(actor, *mana_type));
                    }
                    needed_halves = needed_halves.minus(&from_halves);
                }
                if needed_halves.is_positive() {
                    let reserved = reserved_unrestricted
                        .get(mana_type)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let available = self
                        .unrestricted_mana(actor, *mana_type)
                        .minus(&reserved)
                        .max(0.into());
                    let halves_usize = needed_halves.to_usize().unwrap_or(1).max(1);
                    let whole_needed =
                        RulesInteger::from(i64::try_from(halves_usize.div_ceil(2)).unwrap_or(1));
                    if available < whole_needed {
                        return Err(EffectError::InsufficientMana);
                    }
                    let receipt = ManaPaymentRecord {
                        from_lots: Default::default(),
                        source: entry,
                        payer: actor,
                        cost: ManaCost::generic(whole_needed.clone()),
                        spend: vec![ManaSpend {
                            mana_type: *mana_type,
                            amount: whole_needed.clone(),
                        }],
                        restricted_mana: Vec::new(),
                    };
                    self.debit_mana_at_cut(&receipt, false, turn, append)?;
                    let change = whole_needed.times(&2.into()).minus(&needed_halves);
                    if change.is_positive() {
                        let slot = self
                            .floating_mana
                            .half_mana
                            .entry((actor, *mana_type))
                            .or_insert_with(|| 0.into());
                        *slot = slot.plus(&change);
                    }
                }
            }
            ExtraActivationCost::RemoveCountersAmong {
                kind,
                count,
                filter,
            } => {
                let needed = resolve_count(*count)?;
                if needed == 0 {
                    record_removed(paid_named_counters, &0.into());
                    return Ok(());
                }
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let mut order: Vec<ObjectId> = Vec::new();
                let mut avail: BTreeMap<ObjectId, Vec<(CounterKind, RulesInteger)>> =
                    BTreeMap::new();
                let mut planned: BTreeMap<(ObjectId, CounterKind), RulesInteger> = BTreeMap::new();
                let mut taken: usize = 0;

                // Pass 1: take 1 counter from each matching selected entry up to `needed`.
                while *cursor < selected.len() && taken < needed {
                    let id = selected[*cursor];
                    let valid = evaluated.get(id).is_some_and(|view| {
                        view.zone == ObjectZone::Battlefield
                            && view.controller == Some(actor)
                            && self.matches_object_filter(
                                *filter, view, actor, source, &excluded, &evaluated,
                            )
                    });
                    if !valid {
                        break;
                    }
                    if let std::collections::btree_map::Entry::Vacant(slot) = avail.entry(id) {
                        let kinds: Vec<(CounterKind, RulesInteger)> = if let Some(ck) = kind {
                            let cnt = self.counters_of_kind(id, *ck);
                            if cnt.is_positive() {
                                vec![(*ck, cnt)]
                            } else {
                                Vec::new()
                            }
                        } else {
                            self.characteristics
                                .present_permanent_counter_kinds(id)
                                .into_iter()
                                .map(|ck| (ck, self.counters_of_kind(id, ck)))
                                .filter(|(_, cnt)| cnt.is_positive())
                                .collect()
                        };
                        if kinds.is_empty() {
                            break;
                        }
                        slot.insert(kinds);
                        order.push(id);
                    }
                    let taken_kind = avail.get_mut(&id).and_then(|kinds| {
                        kinds.iter_mut().find_map(|(ck, rem)| {
                            if rem.is_positive() {
                                *rem = rem.minus(&1.into());
                                Some(*ck)
                            } else {
                                None
                            }
                        })
                    });
                    let Some(ck) = taken_kind else {
                        break;
                    };
                    let slot = planned.entry((id, ck)).or_insert_with(|| 0.into());
                    *slot = slot.plus(&1.into());
                    taken += 1;
                    *cursor += 1;
                }

                // Pass 2: greedily take remaining counters across selected permanents in order.
                let mut remaining = RulesInteger::from_usize(needed.saturating_sub(taken));
                if remaining.is_positive() {
                    for &id in &order {
                        if !remaining.is_positive() {
                            break;
                        }
                        if let Some(kinds) = avail.get_mut(&id) {
                            for (ck, rem) in kinds.iter_mut() {
                                if !remaining.is_positive() {
                                    break;
                                }
                                if rem.is_positive() {
                                    let take = remaining.clone().min(rem.clone());
                                    *rem = rem.minus(&take);
                                    let slot = planned.entry((id, *ck)).or_insert_with(|| 0.into());
                                    *slot = slot.plus(&take);
                                    remaining = remaining.minus(&take);
                                }
                            }
                        }
                    }
                }
                if remaining.is_positive() {
                    return Err(EffectError::InvalidCastResource);
                }
                let mut total_removed = RulesInteger::from(0);
                for id in order {
                    let removals: Vec<(CounterKind, RulesInteger)> = planned
                        .iter()
                        .filter(|((obj, _), _)| *obj == id)
                        .map(|((_, ck), amt)| (*ck, amt.clone()))
                        .collect();
                    for (ck, amt) in removals {
                        let removed = self.pay_counter_delta_at_cut(
                            id,
                            ck,
                            CounterCostDelta::RemoveX,
                            Some(&amt),
                            cause.clone(),
                            turn,
                            append,
                        )?;
                        total_removed = total_removed.plus(&removed);
                    }
                }
                record_removed(paid_named_counters, &total_removed);
            }
            ExtraActivationCost::ExileTopLibrary { count, face_down } => {
                let needed = resolve_count(*count)?;
                let library = self.window.cards().library(actor);
                if library.len() < needed {
                    return Err(EffectError::InvalidCastResource);
                }
                if needed > 0 {
                    let moves: Vec<_> = library[..needed]
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Exile))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    if *face_down {
                        for movement in &movements {
                            if movement.after.zone() == ObjectZone::Exile {
                                self.face_down_exile.insert(movement.after.id(), actor);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::RevealSource(RevealCostTarget::SourceFromHand) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                let card = self
                    .window
                    .cards()
                    .get(id)
                    .filter(|c| c.zone() == ObjectZone::Hand(actor))
                    .cloned()
                    .ok_or(EffectError::InvalidCastResource)?;
                let before = self.rules_snapshot(turn)?;
                self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                    Ok(vec![RulesOccurrence::HandCardRevealed {
                        object: card.clone(),
                    }])
                })?;
            }
            ExtraActivationCost::RevealSource(RevealCostTarget::ChosenPlayer) => {
                let id = source.ok_or(EffectError::InvalidCastResource)?;
                if !self.characteristics.entry_player_choices.contains_key(&id) {
                    return Err(EffectError::InvalidCastResource);
                }
            }
            ExtraActivationCost::SacrificeAnyNumber(filter) => {
                let ids = if let Some(x) = chosen_x {
                    let needed = x.to_usize().ok_or(EffectError::InvalidCastResource)?;
                    take_n(cursor, needed)?
                } else {
                    let remaining = selected.len().saturating_sub(*cursor);
                    take_n(cursor, remaining)?
                };
                let unique: BTreeSet<_> = ids.iter().copied().collect();
                if unique.len() != ids.len() {
                    return Err(EffectError::InvalidCastResource);
                }
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                for &id in &ids {
                    if (evaluated.sacrifice_prohibited(id)
                        || self.cost_sacrifice_prohibited(&evaluated, id))
                        || !evaluated.get(id).is_some_and(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(actor)
                                && self.matches_object_filter(
                                    *filter, view, actor, source, &excluded, &evaluated,
                                )
                        })
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                if chosen_x.is_none() {
                    self.window
                        .set_chosen_x(entry, RulesInteger::from_usize(ids.len()))?;
                }
                if !ids.is_empty() {
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for movement in &movements {
                            payload.sacrificed_cost_objects.push(movement.after.id());
                            if let Some(lki) =
                                before.view().evaluated.get(movement.before.id()).cloned()
                            {
                                payload.sacrificed_cost_lkis.push(lki);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(old, cur, m, ZoneReason::SacrificeCost, ctrls)
                            })
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::ExileAnyNumber {
                zone,
                filter,
                min_one,
                face_down,
            } => {
                let ids = if let Some(x) = chosen_x {
                    let needed = x.to_usize().ok_or(EffectError::InvalidCastResource)?;
                    take_n(cursor, needed)?
                } else {
                    let remaining = selected.len().saturating_sub(*cursor);
                    take_n(cursor, remaining)?
                };
                if *min_one && ids.is_empty() {
                    return Err(EffectError::InvalidCastResource);
                }
                let unique: BTreeSet<_> = ids.iter().copied().collect();
                if unique.len() != ids.len() {
                    return Err(EffectError::InvalidCastResource);
                }
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                for &id in &ids {
                    let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                    let zone_ok = match zone {
                        CostExileZone::Hand => view.zone == ObjectZone::Hand(actor),
                        CostExileZone::Graveyard | CostExileZone::GraveyardTopMatching => {
                            view.zone == ObjectZone::Graveyard(actor)
                        }
                        CostExileZone::Battlefield => {
                            view.zone == ObjectZone::Battlefield && view.controller == Some(actor)
                        }
                        CostExileZone::BattlefieldOrGraveyard => {
                            (view.zone == ObjectZone::Battlefield && view.controller == Some(actor))
                                || view.zone == ObjectZone::Graveyard(actor)
                        }
                        CostExileZone::OutsideTheGame => {
                            view.zone == ObjectZone::OutsideTheGame(actor)
                        }
                    };
                    if !zone_ok
                        || !self.matches_object_filter(
                            *filter, view, actor, source, &excluded, &evaluated,
                        )
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                if chosen_x.is_none() {
                    self.window
                        .set_chosen_x(entry, RulesInteger::from_usize(ids.len()))?;
                }
                if !ids.is_empty() {
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Exile))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    if *face_down {
                        for movement in &movements {
                            if movement.after.zone() == ObjectZone::Exile {
                                self.face_down_exile.insert(movement.after.id(), actor);
                            }
                        }
                    } else if matches!(*zone, CostExileZone::Graveyard | CostExileZone::Battlefield)
                        && let [movement] = movements.as_slice()
                        && movement.after.zone() == ObjectZone::Exile
                    {
                        let exiled_id = movement.after.id();
                        let (power, lki_mv) = if *zone == CostExileZone::Battlefield {
                            let before_snap = before.view();
                            let before_view = before_snap.evaluated.get(movement.before.id());
                            let p = before_view
                                .and_then(|card| {
                                    card.power_toughness
                                        .as_ref()
                                        .map(|stats| stats.derived.power.clone())
                                })
                                .unwrap_or_else(|| 0.into());
                            let mv = before_view
                                .map(|card| card.defined.mana_value.clone())
                                .or_else(|| {
                                    self.copiable_program(exiled_id).map(Program::mana_value)
                                });
                            (p, mv)
                        } else {
                            let p = self
                                .current_characteristics(exiled_id)?
                                .and_then(|card| {
                                    card.power_toughness.map(|stats| stats.derived.power)
                                })
                                .unwrap_or_else(|| 0.into());
                            let mv = self.copiable_program(exiled_id).map(Program::mana_value);
                            (p, mv)
                        };
                        if let Some(StackPayload::Instructions(payload)) =
                            self.payloads.get_mut(&entry)
                        {
                            payload.exiled_cost_creature = Some((exiled_id, power));
                            payload.exiled_cost_mana_value = lki_mv;
                        }
                    }
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        for movement in &movements {
                            if movement.after.zone() == ObjectZone::Exile {
                                payload.exiled_cost_objects.push(movement.after.id());
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
            }
            ExtraActivationCost::Either(a, b) => {
                let has_selected = *cursor < selected.len();
                let (first, second) =
                    if !a.uses_selected_objects() && b.uses_selected_objects() && has_selected {
                        (b.as_ref(), a.as_ref())
                    } else {
                        (a.as_ref(), b.as_ref())
                    };
                let mut try_self = self.clone();
                let mut try_cursor = *cursor;
                let mut try_paid = paid_named_counters.clone();
                let mut try_append = append.clone();
                if try_self
                    .pay_one_extra_cost(
                        actor,
                        source,
                        granting_object,
                        entry,
                        cause,
                        first,
                        selected,
                        &mut try_cursor,
                        chosen_x,
                        turn,
                        reserved_unrestricted,
                        &mut try_paid,
                        &mut try_append,
                    )
                    .is_ok()
                {
                    *self = try_self;
                    *cursor = try_cursor;
                    *paid_named_counters = try_paid;
                    *append = try_append;
                } else {
                    self.pay_one_extra_cost(
                        actor,
                        source,
                        granting_object,
                        entry,
                        cause,
                        second,
                        selected,
                        cursor,
                        chosen_x,
                        turn,
                        reserved_unrestricted,
                        paid_named_counters,
                        append,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn pay_energy_at_cut(
        &mut self,
        actor: SeatId,
        needed: RulesInteger,
        cause: EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.pay_player_counter_at_cut(actor, CounterKind::Energy, needed, cause, turn, append)
    }

    pub(super) fn pay_player_counter_at_cut(
        &mut self,
        actor: SeatId,
        kind: CounterKind,
        needed: RulesInteger,
        cause: EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !needed.is_positive() {
            return Ok(());
        }
        let before = self.player_counters_of_kind(actor, kind);
        if before < needed {
            return Err(EffectError::InvalidCastResource);
        }
        let after = before.minus(&needed);
        let snap = self.rules_snapshot(turn)?;
        let map = self
            .characteristics
            .player_counters
            .entry(kind)
            .or_default();
        if after.is_positive() {
            map.insert(actor, after.clone());
        } else {
            map.remove(&actor);
        }
        self.emit_from(cause, &snap, turn, append, |_, _, _| {
            Ok(vec![RulesOccurrence::PlayerCounterChanged {
                player: actor,
                kind,
                before: before.clone(),
                after: after.clone(),
            }])
        })
    }

    // Internal helper takes counter target, delta, optional X amount, and journal context directly.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pay_counter_delta_at_cut(
        &mut self,
        target: ObjectId,
        kind: CounterKind,
        delta: CounterCostDelta,
        chosen_x: Option<&RulesInteger>,
        cause: EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<RulesInteger, EffectError> {
        let current_count = self.counters_of_kind(target, kind);
        let (change, removed) = match delta {
            CounterCostDelta::Add(n) => (RulesInteger::from(i64::from(n.get())), 0.into()),
            CounterCostDelta::Remove(n) => {
                let amount = RulesInteger::from(i64::from(n.get()));
                if amount > current_count {
                    return Err(EffectError::InvalidCastResource);
                }
                (RulesInteger::from(0).minus(&amount), amount)
            }
            CounterCostDelta::RemoveX => {
                let amount = chosen_x
                    .filter(|x| **x >= RulesInteger::from(0))
                    .ok_or(EffectError::InvalidCastResource)?;
                if *amount > current_count {
                    return Err(EffectError::InvalidCastResource);
                }
                (RulesInteger::from(0).minus(amount), amount.clone())
            }
            CounterCostDelta::RemoveAll => (
                RulesInteger::from(0).minus(&current_count),
                current_count.clone(),
            ),
        };
        if change == 0.into() {
            return Ok(removed);
        }
        let snap = self.rules_snapshot(turn)?;
        match kind {
            CounterKind::PlusOne | CounterKind::MinusOne => {
                let before = self.characteristics.counters(target);
                let magnitude = if change.is_positive() {
                    change.clone()
                } else {
                    RulesInteger::from(0).minus(&change)
                };
                let delta_counters = if kind == CounterKind::PlusOne {
                    crate::characteristics::PowerToughnessCounters {
                        plus_one: magnitude,
                        minus_one: 0.into(),
                    }
                } else {
                    crate::characteristics::PowerToughnessCounters {
                        plus_one: 0.into(),
                        minus_one: magnitude,
                    }
                };
                if change.is_positive() {
                    self.characteristics
                        .place_counters(target, &delta_counters)?;
                    let after = self.characteristics.counters(target);
                    self.emit_from(cause, &snap, turn, append, |prev, cur, _| {
                        Ok(vec![RulesOccurrence::CountersPlaced {
                            object: target,
                            before: before.clone(),
                            added: delta_counters.clone(),
                            after: after.clone(),
                            before_appearance: Box::new(
                                prev.appearance(target)
                                    .ok_or(EffectError::InconsistentProgram)?,
                            ),
                            after_appearance: Box::new(
                                cur.appearance(target)
                                    .ok_or(EffectError::InconsistentProgram)?,
                            ),
                        }])
                    })?;
                } else {
                    let after = self
                        .characteristics
                        .take_power_toughness_counters(target, &delta_counters)
                        .map_err(|_| EffectError::InvalidCastResource)?;
                    self.emit_from(cause, &snap, turn, append, |_, _, _| {
                        Ok(vec![RulesOccurrence::PowerToughnessCountersRemoved {
                            object: target,
                            before: before.clone(),
                            after: after.clone(),
                        }])
                    })?;
                }
            }
            _ => {
                let counters = self
                    .characteristics
                    .named_permanent_counters_mut(kind)
                    .ok_or(EffectError::InconsistentProgram)?;
                let before = counters.get(&target).cloned().unwrap_or_else(|| 0.into());
                let after = before.plus(&change);
                if after < 0.into() {
                    return Err(EffectError::InvalidCastResource);
                }
                if after.is_positive() {
                    counters.insert(target, after.clone());
                } else {
                    counters.remove(&target);
                }
                self.emit_from(cause, &snap, turn, append, |_, _, _| {
                    Ok(vec![RulesOccurrence::PermanentCounterChanged {
                        object: target,
                        kind,
                        before: before.clone(),
                        after: after.clone(),
                    }])
                })?;
            }
        }
        Ok(removed)
    }

    pub(super) fn objects_have_distinct_names(
        &self,
        ids: &[ObjectId],
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if ids.len() <= 1 {
            return true;
        }
        let mut views = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(view) = evaluated.get(id) else {
                return false;
            };
            views.push(view);
        }
        for (i, left) in views.iter().enumerate() {
            for right in &views[i + 1..] {
                if self
                    .name_rules
                    .shares_name(&left.current_names, &right.current_names)
                {
                    return false;
                }
            }
        }
        true
    }
}
