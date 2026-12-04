//! Execution engine for `Instruction::AdjustLife`, `Instruction::DealDamage`,
//! and `Instruction::MutatePlayer`.

use super::{EffectError, EffectWindow, RuleStepContext, StepOutcome};
use crate::{
    damage::{DamageInput, DamageKind, DamageOrigin, DamageRecipient, DamageSource},
    effects::RuleCompletion,
    life::LifeAdjustment,
    object_identity::{GameObject, ObjectId, ObjectZone},
    occurrence::{EventCause, PlayerLossReason, RulesOccurrence},
    priority::SeatId,
    program::{AffectedPlayers, DamageAmountSpec, DamageRecipientsRef, ResolvingPlayer},
    stack_window::{StackEntry, StackKind},
    targets::TargetRef,
    toolbox::{
        AdjustLifeSpec, DamageSourceQuery, DamageTargetQuery, DealDamageSpec, ExecValue, LifeOp,
        MutatePlayerSpec, PlayerDesignationOp, PlayerGameOutcome, PlayerKeywordAction,
        PlayerMutation, TurnFlowOp,
    },
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

impl EffectWindow {
    /// Execute `Instruction::AdjustLife`.
    pub(in crate::effects) fn execute_adjust_life(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &AdjustLifeSpec,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        if let Some(cursor) = self.resolution_cursor_mut() {
            cursor.env.bind(
                crate::toolbox::BindingId::LAST_DAMAGED_PLAYERS,
                crate::toolbox::ExecValue::Players(Vec::new()),
            );
            cursor.env.bind(
                crate::toolbox::BindingId::LAST_DAMAGED_OBJECTS,
                crate::toolbox::ExecValue::Objects(Vec::new()),
            );
        }
        let cursor_snap = self.resolution_cursor().cloned();
        let seats = self.eval_player_selector_at(
            controller,
            Some(entry),
            &spec.players,
            cursor_snap.as_ref(),
        )?;
        let mut total_changed: RulesInteger = 0.into();
        match &spec.op {
            LifeOp::Gain(expr) => {
                let amt = self.resolve_value_expr(controller, expr)?;
                if amt.is_positive() && !seats.is_empty() {
                    let adjustments: BTreeMap<SeatId, LifeAdjustment> = seats
                        .iter()
                        .copied()
                        .map(|p| (p, LifeAdjustment::Gain(amt.clone())))
                        .collect();
                    let count = RulesInteger::from_usize(adjustments.len());
                    self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    total_changed = amt.times(&count);
                }
            }
            LifeOp::Lose(expr) => {
                let amt = self.resolve_value_expr(controller, expr)?;
                if amt.is_positive() && !seats.is_empty() {
                    let adjustments: BTreeMap<SeatId, LifeAdjustment> = seats
                        .iter()
                        .copied()
                        .map(|p| (p, LifeAdjustment::Lose(amt.clone())))
                        .collect();
                    let count = RulesInteger::from_usize(adjustments.len());
                    self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    total_changed = amt.times(&count);
                }
            }
            LifeOp::Set(expr) => {
                let amt = self.resolve_value_expr(controller, expr)?;
                if !seats.is_empty() {
                    if let Some(src) = match entry.kind() {
                        crate::stack_window::StackKind::ActivatedAbility { source }
                        | crate::stack_window::StackKind::TriggeredAbility { source } => {
                            Some(source.id())
                        }
                        crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    } && seats.len() == 1
                        && let Some(old_life) = self.life.get(seats[0])
                    {
                        let lost = old_life.minus(&amt).max(0.into());
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Object(
                                src,
                                "life_lost_on_entry".to_owned(),
                            ),
                            crate::toolbox::StateTrackValue::Int(lost),
                        );
                    }
                    let adjustments: BTreeMap<SeatId, LifeAdjustment> = seats
                        .iter()
                        .copied()
                        .map(|p| (p, LifeAdjustment::Set(amt.clone())))
                        .collect();
                    self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    total_changed = amt;
                }
            }
            LifeOp::Pay(expr) => {
                let cost = self.resolve_value_expr(controller, expr)?.max(0.into());
                let evaluated = self.evaluated_characteristics()?;
                let mut all_paid = !seats.is_empty();
                for seat in seats {
                    if !cost.is_positive()
                        || (!evaluated.life_and_creature_costs_prohibited()
                            && self.can_pay_life_at(&evaluated, seat, &cost))
                    {
                        if cost.is_positive() {
                            self.pay_life_at_cut(
                                seat,
                                cost.clone(),
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                None,
                                ctx.append,
                            )?;
                            total_changed = total_changed.plus(&cost);
                        }
                    } else {
                        all_paid = false;
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = all_paid;
                    cursor.results.last_action_count = Some(total_changed.clone());
                }
            }
            LifeOp::Drain {
                amount,
                gain_to,
                per_loss,
            } => {
                let amt = self.resolve_value_expr(controller, amount)?;
                let gainers = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    gain_to,
                    cursor_snap.as_ref(),
                )?;
                if amt.is_positive() {
                    let before = self.rules_snapshot(None)?;
                    let prohibited = self.life_gain_prohibitions(&before.view().evaluated)?;
                    let mut components: Vec<(
                        SeatId,
                        crate::life::LifeChangeKind,
                        Option<crate::life::LifelinkOrigin>,
                        RulesInteger,
                    )> = Vec::new();
                    let mut total_lost: RulesInteger = 0.into();
                    for seat in &seats {
                        if self.window.participants().contains(seat) {
                            components.push((
                                *seat,
                                crate::life::LifeChangeKind::Loss,
                                None,
                                amt.clone(),
                            ));
                            total_lost = total_lost.plus(&amt);
                        }
                    }
                    let gain_amt = if *per_loss {
                        total_lost.clone()
                    } else if !seats.is_empty() {
                        amt.clone()
                    } else {
                        0.into()
                    };
                    if gain_amt.is_positive() {
                        for gainer in gainers {
                            if self.window.participants().contains(&gainer)
                                && !prohibited.contains(&gainer)
                            {
                                components.push((
                                    gainer,
                                    crate::life::LifeChangeKind::Gain,
                                    None,
                                    gain_amt.clone(),
                                ));
                            }
                        }
                    }
                    if !components.is_empty() {
                        let changes = self
                            .life
                            .apply_life_components(components)
                            .map_err(|_| EffectError::InconsistentProgram)?;
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(changes
                                    .into_iter()
                                    .map(RulesOccurrence::LifeChanged)
                                    .collect())
                            },
                        )?;
                    }
                    total_changed = total_lost;
                }
            }
            LifeOp::LoseHalf { round_up } => {
                let mut adjustments: BTreeMap<SeatId, LifeAdjustment> = BTreeMap::new();
                for seat in seats {
                    if let Some(current) = self.life.get(seat).cloned()
                        && current.is_positive()
                    {
                        let half = if *round_up {
                            current.nonnegative_half_rounded_up()
                        } else {
                            current.nonnegative_half_rounded_down()
                        };
                        if half.is_positive() {
                            total_changed = total_changed.plus(&half);
                            adjustments.insert(seat, LifeAdjustment::Lose(half));
                        }
                    }
                }
                if !adjustments.is_empty() {
                    self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                }
            }
            LifeOp::ExchangeTotals { other } => {
                let p1_opt = seats.first().copied();
                let p2_opt = self
                    .eval_player_selector_at(controller, Some(entry), other, cursor_snap.as_ref())?
                    .into_iter()
                    .next();
                if let (Some(p1), Some(p2)) = (p1_opt, p2_opt)
                    && p1 != p2
                    && let (Some(l1), Some(l2)) =
                        (self.life.get(p1).cloned(), self.life.get(p2).cloned())
                {
                    let evaluated = self.evaluated_characteristics()?;
                    let prohibited = self.life_gain_prohibitions(&evaluated)?;
                    let blocked = (l2 > l1 && prohibited.contains(&p1))
                        || (l1 > l2 && prohibited.contains(&p2));
                    if !blocked {
                        self.adjust_players_at_cut(
                            entry.id(),
                            index,
                            BTreeMap::from([
                                (p1, LifeAdjustment::Set(l2)),
                                (p2, LifeAdjustment::Set(l1)),
                            ]),
                            ctx.append,
                        )?;
                    }
                }
            }
            LifeOp::ExchangeWithStat { object, stat } => {
                if let Some(seat) = seats.first().copied() {
                    let obj_opt = if matches!(object.as_ref(), crate::toolbox::ObjectQuery::Targets)
                        && self.window.target_assessment().is_some()
                    {
                        self.legal_permanent_targets()?.into_iter().next()
                    } else {
                        self.eval_object_query_at(
                            controller,
                            Some(entry),
                            object,
                            cursor_snap.as_ref(),
                        )?
                        .into_iter()
                        .next()
                    };
                    if let Some(obj_id) = obj_opt {
                        let before = self.rules_snapshot(None)?;
                        let current = &before.view().evaluated;
                        let stats_opt = current
                            .get(obj_id)
                            .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
                            .and_then(|o| o.power_toughness.as_ref())
                            .map(|pt| (pt.derived.power.clone(), pt.derived.toughness.clone()));
                        if let (Some((pwr, tgh)), Some(life)) =
                            (stats_opt, self.life.get(seat).cloned())
                        {
                            let use_power = *stat == crate::program::ObjectStatKind::Power;
                            let stat_val = if use_power { pwr } else { tgh.clone() };
                            let blocked = stat_val > life
                                && self.life_gain_prohibitions(current)?.contains(&seat);
                            if !blocked {
                                let part = if use_power {
                                    crate::characteristics::ResolvedPart::SetPT(
                                        crate::characteristics::PowerToughness {
                                            power: life,
                                            toughness: tgh,
                                        },
                                    )
                                } else {
                                    crate::characteristics::ResolvedPart::SetToughness(life)
                                };
                                let effect = self.characteristics.add_effect(
                                    entry.id(),
                                    obj_id,
                                    crate::characteristics::ResolvedParts(vec![part]),
                                    crate::characteristics::ResolvedDuration::NoStatedDuration,
                                )?;
                                let life_changes = self
                                    .life
                                    .apply_adjustments(
                                        &[(seat, LifeAdjustment::Set(stat_val))].into(),
                                    )
                                    .map_err(|_| EffectError::InconsistentProgram)?;
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before,
                                    None,
                                    ctx.append,
                                    |old, new, _| {
                                        let appearances =
                                            crate::effects::occurrence_flow::characteristic_appearance_changes(
                                                old,
                                                new,
                                                effect.affected.iter().copied(),
                                            )?;
                                        let mut occs = life_changes
                                            .into_iter()
                                            .map(RulesOccurrence::LifeChanged)
                                            .collect::<Vec<_>>();
                                        occs.push(RulesOccurrence::ContinuousEffectCreated {
                                            effect,
                                            appearances,
                                        });
                                        Ok(occs)
                                    },
                                )?;
                            }
                        }
                    }
                }
            }
            LifeOp::RedistributeTotals { assignment } => {
                let assigned = cursor_snap
                    .as_ref()
                    .and_then(|c| c.env.get(*assignment))
                    .and_then(|v| match v {
                        ExecValue::Players(players) => Some(players.as_slice()),
                        _ => None,
                    });
                if let Some(assigned) = assigned
                    && assigned.len() == seats.len()
                {
                    let mut adjustments = BTreeMap::new();
                    for (&recipient, &donor) in seats.iter().zip(assigned.iter()) {
                        if let (Some(old_life), Some(new_life)) = (
                            self.life.get(recipient).cloned(),
                            self.life.get(donor).cloned(),
                        ) && old_life != new_life
                        {
                            adjustments.insert(recipient, LifeAdjustment::Set(new_life));
                        }
                    }
                    if !adjustments.is_empty() {
                        self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    }
                }
            }
        }
        if let Some(binding) = spec.bind_amount
            && let Some(cursor) = self.resolution_cursor_mut()
        {
            cursor.env.bind(binding, ExecValue::Int(total_changed));
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }
}

impl EffectWindow {
    /// Split excess damage dealt to a creature recipient to its controller instead (CR 120.4a).
    /// Returns the rewritten damage inputs and whether any positive excess damage was overflowed.
    fn apply_excess_damage_overflow(
        &self,
        inputs: Vec<DamageInput>,
        require_trample: bool,
        current: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Result<(Vec<DamageInput>, bool), EffectError> {
        let mut out = Vec::with_capacity(inputs.len());
        let mut any_excess = false;
        for input in inputs {
            let DamageRecipient::Creature(target_id) = input.target else {
                out.push(input);
                continue;
            };
            let Some(target_view) = current.get(target_id) else {
                out.push(input);
                continue;
            };
            if !target_view.is_creature() {
                out.push(input);
                continue;
            }
            let source_view = match &input.source {
                crate::damage::DamageSource::Object { object, .. } => current.get(object.id()),
                _ => None,
            };
            if require_trample
                && !source_view
                    .is_some_and(|v| v.has_keyword(crate::characteristics::KeywordAbility::Trample))
            {
                out.push(input);
                continue;
            }
            let marked = self
                .damage
                .get(&target_id)
                .cloned()
                .unwrap_or_else(|| 0.into());
            let mut lethal = current
                .lethal_damage_threshold(target_view)
                .ok_or(EffectError::InconsistentProgram)?
                .minus(&marked)
                .max(0.into());
            if source_view
                .is_some_and(|v| v.has_keyword(crate::characteristics::KeywordAbility::Deathtouch))
            {
                lethal = lethal.min(1.into());
            }
            let to_target = input.amount.clone().min(lethal);
            let excess = input.amount.minus(&to_target);
            if to_target.is_positive() {
                out.push(DamageInput {
                    source: input.source.clone(),
                    target: input.target,
                    amount: to_target,
                });
            }
            if excess.is_positive()
                && let Some(target_controller) = target_view.controller
            {
                any_excess = true;
                out.push(DamageInput {
                    source: input.source,
                    target: DamageRecipient::Player(target_controller),
                    amount: excess,
                });
            }
        }
        Ok((out, any_excess))
    }

    fn splice_excess_rider(
        &mut self,
        entry_id: crate::effects::StackEntryId,
        index: usize,
        rider: Option<&crate::program::ExecutableBody>,
    ) {
        if let Some(rider) = rider
            && !rider.instructions.is_empty()
            && let Some(crate::effects::StackPayload::Instructions(payload)) =
                self.payloads.get_mut(&entry_id)
        {
            let insert_at = (index + 1).min(payload.body.instructions.len());
            payload
                .body
                .instructions
                .splice(insert_at..insert_at, rider.instructions.iter().cloned());
        }
    }

    /// Execute `Instruction::DealDamage`.
    pub(in crate::effects) fn execute_deal_damage(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &DealDamageSpec,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        let cursor_snap = self.resolution_cursor().cloned();
        let (effective_recipients, excess_overflow) = match &spec.recipients {
            DamageTargetQuery::ExcessToController {
                inner,
                require_trample,
                excess_rider,
            } => (
                inner.as_ref(),
                Some((*require_trample, excess_rider.as_deref())),
            ),
            other => (other, None),
        };
        match effective_recipients {
            DamageTargetQuery::AnnouncedTargets { .. } => {
                let amount_expr = match &spec.amount {
                    DamageAmountSpec::Expr(e) => e,
                    _ => return Err(EffectError::InconsistentProgram),
                };
                let resolved = self.resolve_value_expr(controller, amount_expr)?;
                if !resolved.is_positive() {
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let assessment = self
                    .window
                    .target_assessment()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let source = self.resolution_damage_source(entry)?;
                let current = self.evaluated_characteristics()?;
                let mut inputs = Vec::new();
                for result in assessment.results() {
                    if result.legality != crate::targets::TargetLegality::Legal {
                        continue;
                    }
                    let recipient = match result.choice.target {
                        TargetRef::Player(player)
                            if self.window.participants().contains(&player) =>
                        {
                            Some(DamageRecipient::Player(player))
                        }
                        TargetRef::Object(object) => current
                            .get(object)
                            .filter(|view| view.zone == ObjectZone::Battlefield)
                            .and_then(|view| view.damage_recipient()),
                        TargetRef::Player(_) | TargetRef::Stack(_) => None,
                    };
                    if let Some(target) = recipient {
                        inputs.push(DamageInput {
                            source: source.clone(),
                            target,
                            amount: resolved.clone(),
                        });
                    }
                }
                if inputs.is_empty() {
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let count = RulesInteger::from_usize(inputs.len());
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = true;
                    cursor.results.last_action_count = Some(count);
                    cursor.results.dealt_damage_this_resolution = true;
                }
                if let Some(crate::effects::StackPayload::Instructions(payload)) =
                    self.payloads.get_mut(&entry.id())
                    && let Some(slot) = payload.body.instructions.get_mut(index)
                {
                    *slot = crate::program::Instruction::DealDamage(Box::new(
                        DealDamageSpec::ordered_targets(resolved.clone(), resolved),
                    ));
                }
                let inputs = if let Some((require_trample, excess_rider)) = excess_overflow {
                    let current = self.evaluated_characteristics()?;
                    let (out, any_excess) =
                        self.apply_excess_damage_overflow(inputs, require_trample, &current)?;
                    if any_excess {
                        self.splice_excess_rider(entry.id(), index, excess_rider);
                    }
                    out
                } else {
                    inputs
                };
                self.install_damage_batch(
                    DamageOrigin::Resolution {
                        entry: entry.id(),
                        instruction: index,
                    },
                    DamageKind::Noncombat,
                    inputs,
                    ctx.journal,
                )?;
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::FromPower(source_kind) => {
                let Some((dealer, power)) = self.damage_dealer_power(entry, *source_kind)? else {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                if *source_kind == crate::program::PowerDamageSource::TargetCreatureToAbilitySource
                {
                    if let Some(target) = self.ability_source_damage_recipient(entry)? {
                        self.install_damage_batch(
                            DamageOrigin::Resolution {
                                entry: entry.id(),
                                instruction: index,
                            },
                            DamageKind::Noncombat,
                            vec![DamageInput {
                                source: dealer,
                                target,
                                amount: power,
                            }],
                            ctx.journal,
                        )?;
                    } else {
                        self.advance_instruction()?;
                    }
                    return Ok(StepOutcome::Continue);
                }
                let target = match self.instruction_target(entry)?.choice().target {
                    TargetRef::Object(target) => self
                        .current_characteristics(target)?
                        .and_then(|view| view.damage_recipient())
                        .ok_or(EffectError::IllegalTarget)?,
                    TargetRef::Player(player) => DamageRecipient::Player(player),
                    TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                };
                let inputs = vec![DamageInput {
                    source: dealer,
                    target,
                    amount: power,
                }];
                let inputs = if let Some((require_trample, excess_rider)) = excess_overflow {
                    let current = self.evaluated_characteristics()?;
                    let (out, any_excess) =
                        self.apply_excess_damage_overflow(inputs, require_trample, &current)?;
                    if any_excess {
                        self.splice_excess_rider(entry.id(), index, excess_rider);
                    }
                    out
                } else {
                    inputs
                };
                self.install_damage_batch(
                    DamageOrigin::Resolution {
                        entry: entry.id(),
                        instruction: index,
                    },
                    DamageKind::Noncombat,
                    inputs,
                    ctx.journal,
                )?;
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::CreaturePowerToOther { trample_overflow } => {
                let inputs = self.linked_creature_power_damage(*trample_overflow)?;
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::TargetControllersCreatures { include_target, .. } => {
                let amount_expr = match &spec.amount {
                    DamageAmountSpec::Expr(e) => e,
                    _ => return Err(EffectError::InconsistentProgram),
                };
                let quantity = self.resolve_value_expr(controller, amount_expr)?;
                let mut inputs = Vec::new();
                if quantity.is_positive() {
                    let source = self.resolution_damage_source(entry)?;
                    let target = self.instruction_target(entry)?.choice().target;
                    inputs = self
                        .target_controller_damage_recipients(target, *include_target)?
                        .into_iter()
                        .map(|target| DamageInput {
                            source: source.clone(),
                            target,
                            amount: quantity.clone(),
                        })
                        .collect();
                }
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::OrderedTargets { first, others } => {
                let assessment = self
                    .window
                    .target_assessment()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let source = self.resolution_damage_source(entry)?;
                let mut inputs = Vec::new();
                for result in assessment.results() {
                    if result.legality != crate::targets::TargetLegality::Legal {
                        continue;
                    }
                    let target = match result.choice.target {
                        TargetRef::Player(player) => DamageRecipient::Player(player),
                        TargetRef::Object(object) => self
                            .current_characteristics(object)?
                            .and_then(|view| view.damage_recipient())
                            .ok_or(EffectError::IllegalTarget)?,
                        TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                    };
                    inputs.push(DamageInput {
                        source: source.clone(),
                        target,
                        amount: if result.choice.id == crate::TargetId(0) {
                            first.clone()
                        } else {
                            others.clone()
                        },
                    });
                }
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::DivideThree => {
                let assessment = self
                    .window
                    .target_assessment()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let source = self.resolution_damage_source(entry)?;
                let allocated_to_first = match entry.targets().targets().len() {
                    1 => 3,
                    2 => 2,
                    3 => 1,
                    _ => return Err(EffectError::InconsistentProgram),
                };
                let (first, others): (RulesInteger, RulesInteger) =
                    (allocated_to_first.into(), 1.into());
                let mut inputs = Vec::new();
                for result in assessment.results() {
                    if result.legality != crate::targets::TargetLegality::Legal {
                        continue;
                    }
                    let target = match result.choice.target {
                        TargetRef::Player(player) => DamageRecipient::Player(player),
                        TargetRef::Object(object) => self
                            .current_characteristics(object)?
                            .and_then(|view| view.damage_recipient())
                            .ok_or(EffectError::IllegalTarget)?,
                        TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                    };
                    inputs.push(DamageInput {
                        source: source.clone(),
                        target,
                        amount: if result.choice.id == crate::TargetId(0) {
                            first.clone()
                        } else {
                            others.clone()
                        },
                    });
                }
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::Divided { total, .. } => {
                let resolved = self.resolve_value_expr(controller, total)?.max(0.into());
                let total_u16 = u16::try_from(resolved.to_usize().unwrap_or(0)).unwrap_or(u16::MAX);
                let assessment = self
                    .window
                    .target_assessment()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let source = self.resolution_damage_source(entry)?;
                let division = match self.payloads.get(&entry.id()) {
                    Some(crate::effects::StackPayload::Instructions(bound)) => {
                        bound.target_division.clone()
                    }
                    _ => BTreeMap::new(),
                };
                let total_targets = entry.targets().targets().len();
                let mut inputs = Vec::new();
                for result in assessment.results() {
                    if result.legality != crate::targets::TargetLegality::Legal {
                        continue;
                    }
                    let share = division.get(&result.choice.id).copied().unwrap_or_else(|| {
                        if total_targets <= 1 {
                            total_u16
                        } else {
                            let base = total_u16 / u16::try_from(total_targets).unwrap_or(1);
                            let rem = total_u16 % u16::try_from(total_targets).unwrap_or(1);
                            if result.choice.id == crate::TargetId(0) {
                                base.saturating_add(rem)
                            } else {
                                base
                            }
                        }
                    });
                    if share == 0 {
                        continue;
                    }
                    let target = match result.choice.target {
                        TargetRef::Player(player) => DamageRecipient::Player(player),
                        TargetRef::Object(object) => self
                            .current_characteristics(object)?
                            .and_then(|view| view.damage_recipient())
                            .ok_or(EffectError::IllegalTarget)?,
                        TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                    };
                    inputs.push(DamageInput {
                        source: source.clone(),
                        target,
                        amount: i64::from(share).into(),
                    });
                }
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::Fight { first, second }
            | DamageTargetQuery::FightPairwise { first, second } => {
                let pairwise = matches!(
                    effective_recipients,
                    DamageTargetQuery::FightPairwise { .. }
                );
                let resolve_side =
                    |q: &crate::toolbox::ObjectQuery| -> Result<Vec<ObjectId>, EffectError> {
                        if matches!(q, crate::toolbox::ObjectQuery::Targets)
                            && self.window.target_assessment().is_some()
                        {
                            Ok(self
                                .legal_permanent_targets()?
                                .into_iter()
                                .next()
                                .into_iter()
                                .collect())
                        } else {
                            self.eval_object_query_at(
                                controller,
                                Some(entry),
                                q,
                                cursor_snap.as_ref(),
                            )
                        }
                    };
                let first_objs = resolve_side(first)?;
                let second_objs = resolve_side(second)?;
                let mut pairs = Vec::new();
                if pairwise {
                    for (a, b) in first_objs.into_iter().zip(second_objs) {
                        if a != b {
                            pairs.push((a, b));
                        }
                    }
                } else {
                    for &a in &first_objs {
                        for &b in &second_objs {
                            if a != b {
                                pairs.push((a, b));
                            }
                        }
                    }
                }
                self.emit_fight_occurrences(entry.id(), index, &pairs, ctx.append)?;
                let inputs = self.fight_damage_inputs(&pairs)?;
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::DividedEvenly { objects, total } => {
                let recipients = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    objects,
                    cursor_snap.as_ref(),
                )?;
                let total_amt = self.resolve_value_expr(controller, total)?;
                let per_target = if recipients.is_empty() || !total_amt.is_positive() {
                    0usize
                } else {
                    total_amt.to_usize().unwrap_or(0) / recipients.len()
                };
                let mut inputs = Vec::new();
                if per_target > 0 {
                    let per_target_int: RulesInteger =
                        i64::try_from(per_target).unwrap_or(i64::MAX).into();
                    let sources: Vec<crate::damage::DamageSource> = match &spec.source {
                        DamageSourceQuery::EntrySource => {
                            vec![self.resolution_damage_source(entry)?]
                        }
                        DamageSourceQuery::Objects(q) => {
                            let src_ids = self.eval_object_query_at(
                                controller,
                                Some(entry),
                                q,
                                cursor_snap.as_ref(),
                            )?;
                            let current_views = self.evaluated_characteristics()?;
                            let mut out = Vec::with_capacity(src_ids.len());
                            for src_id in src_ids {
                                let Some(src_card) = self.window.cards().get(src_id).cloned()
                                else {
                                    continue;
                                };
                                let src_controller = current_views
                                    .get(src_id)
                                    .and_then(|v| v.controller)
                                    .unwrap_or(controller);
                                out.push(DamageSource::Object {
                                    object: src_card,
                                    controller: src_controller,
                                });
                            }
                            out
                        }
                    };
                    for src in &sources {
                        for &obj_id in &recipients {
                            if let Some(target) = self
                                .current_characteristics(obj_id)?
                                .and_then(|view| view.damage_recipient())
                            {
                                inputs.push(DamageInput {
                                    source: src.clone(),
                                    target,
                                    amount: per_target_int.clone(),
                                });
                            }
                        }
                    }
                }
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            DamageTargetQuery::DividedAmong {
                objects,
                chooser,
                total,
            } => {
                let recipients: Vec<ObjectId> = self
                    .eval_object_query_at(controller, Some(entry), objects, cursor_snap.as_ref())?
                    .into_iter()
                    .filter(|&obj_id| {
                        self.current_characteristics(obj_id)
                            .ok()
                            .flatten()
                            .and_then(|view| view.damage_recipient())
                            .is_some()
                    })
                    .collect();
                let total_amt = self.resolve_value_expr(controller, total)?.max(0.into());
                let total_u16 =
                    u16::try_from(total_amt.to_usize().unwrap_or(0)).unwrap_or(u16::MAX);
                let sources: Vec<crate::damage::DamageSource> = match &spec.source {
                    DamageSourceQuery::EntrySource => {
                        vec![self.resolution_damage_source(entry)?]
                    }
                    DamageSourceQuery::Objects(q) => {
                        let src_ids = self.eval_object_query_at(
                            controller,
                            Some(entry),
                            q,
                            cursor_snap.as_ref(),
                        )?;
                        let current_views = self.evaluated_characteristics()?;
                        let mut out = Vec::with_capacity(src_ids.len());
                        for src_id in src_ids {
                            let Some(src_card) = self.window.cards().get(src_id).cloned() else {
                                continue;
                            };
                            let src_controller = current_views
                                .get(src_id)
                                .and_then(|v| v.controller)
                                .unwrap_or(controller);
                            out.push(DamageSource::Object {
                                object: src_card,
                                controller: src_controller,
                            });
                        }
                        out
                    }
                };
                if recipients.is_empty() || total_u16 == 0 || sources.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let distribution: BTreeMap<ObjectId, u16> = if let Some(reply) = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.pending_prompt_reply.take())
                {
                    let crate::toolbox::PromptChoiceReply::Distribution(dist) = reply else {
                        return Err(EffectError::WrongDecisionKind);
                    };
                    dist
                } else if recipients.len() == 1 {
                    let mut dist = BTreeMap::new();
                    dist.insert(recipients[0], total_u16);
                    dist
                } else {
                    let chooser_seat = self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            chooser,
                            cursor_snap.as_ref(),
                        )?
                        .into_iter()
                        .next()
                        .unwrap_or(controller);
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: chooser_seat,
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain: crate::toolbox::ResolvedPromptDomain::Distribute {
                            candidates: recipients,
                            total: total_u16,
                        },
                    };
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(
                        crate::effects::EffectDecision::PromptChoice(frame),
                    ));
                };
                let mut inputs = Vec::new();
                for src in &sources {
                    for (&obj_id, &share) in &distribution {
                        if share == 0 {
                            continue;
                        }
                        if let Some(target) = self
                            .current_characteristics(obj_id)?
                            .and_then(|view| view.damage_recipient())
                        {
                            inputs.push(DamageInput {
                                source: src.clone(),
                                target,
                                amount: i64::from(share).into(),
                            });
                        }
                    }
                }
                if inputs.is_empty() {
                    self.advance_instruction()?;
                } else {
                    self.install_damage_batch(
                        DamageOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        DamageKind::Noncombat,
                        inputs,
                        ctx.journal,
                    )?;
                }
                return Ok(StepOutcome::Continue);
            }
            _ => {}
        }
        let current = self.evaluated_characteristics()?;
        let legal_target = |t: &&crate::targets::BoundTarget| {
            self.window.target_assessment().is_none_or(|assessment| {
                assessment
                    .get(t.choice().id)
                    .is_some_and(|row| row.legality == crate::targets::TargetLegality::Legal)
            })
        };

        let fixed_targets: Option<Vec<DamageRecipient>> = match effective_recipients {
            DamageTargetQuery::Targets => {
                let mut out = Vec::new();
                let mode = cursor_snap
                    .as_ref()
                    .and_then(|c| self.instruction_mode(c.entry, c.instruction));
                for t in entry.targets().targets() {
                    if !legal_target(&t) {
                        continue;
                    }
                    if let Some(m) = mode
                        && !m.targets().any(|(id, _)| id == t.choice().id)
                    {
                        continue;
                    }
                    match t.choice().target {
                        TargetRef::Player(p) => out.push(DamageRecipient::Player(p)),
                        TargetRef::Object(id) => {
                            if let Some(r) = current.get(id).and_then(|v| v.damage_recipient()) {
                                out.push(r);
                            }
                        }
                        TargetRef::Stack(_) => {}
                    }
                }
                Some(out)
            }
            DamageTargetQuery::BoundTargets(binding) => {
                let mut out = Vec::new();
                if let Some(cur) = cursor_snap.as_ref() {
                    match cur.env.get(*binding) {
                        Some(crate::toolbox::ExecValue::Targets(targets)) => {
                            for target in targets {
                                match *target {
                                    TargetRef::Player(p) => out.push(DamageRecipient::Player(p)),
                                    TargetRef::Object(id) => {
                                        if let Some(r) =
                                            current.get(id).and_then(|v| v.damage_recipient())
                                        {
                                            out.push(r);
                                        }
                                    }
                                    TargetRef::Stack(_) => {}
                                }
                            }
                        }
                        Some(crate::toolbox::ExecValue::Objects(ids)) => {
                            for &id in ids {
                                if let Some(r) = current.get(id).and_then(|v| v.damage_recipient())
                                {
                                    out.push(r);
                                }
                            }
                        }
                        Some(crate::toolbox::ExecValue::Players(seats)) => {
                            for &seat in seats {
                                out.push(DamageRecipient::Player(seat));
                            }
                        }
                        _ => {}
                    }
                }
                Some(out)
            }
            DamageTargetQuery::Objects(q) => {
                let ids =
                    self.eval_object_query_at(controller, Some(entry), q, cursor_snap.as_ref())?;
                Some(
                    ids.into_iter()
                        .filter_map(|id| current.get(id).and_then(|v| v.damage_recipient()))
                        .collect(),
                )
            }
            DamageTargetQuery::Players(p) => {
                let seats =
                    self.eval_player_selector_at(controller, Some(entry), p, cursor_snap.as_ref())?;
                Some(seats.into_iter().map(DamageRecipient::Player).collect())
            }
            DamageTargetQuery::Both { objects, players } => {
                let mut out: Vec<DamageRecipient> = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        players,
                        cursor_snap.as_ref(),
                    )?
                    .into_iter()
                    .map(DamageRecipient::Player)
                    .collect();
                let ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    objects,
                    cursor_snap.as_ref(),
                )?;
                out.extend(
                    ids.into_iter()
                        .filter_map(|id| current.get(id).and_then(|v| v.damage_recipient())),
                );
                Some(out)
            }
            DamageTargetQuery::Relative(rel) => match rel.as_ref() {
                DamageRecipientsRef::Target => Some(
                    self.instruction_target(entry)
                        .ok()
                        .filter(legal_target)
                        .and_then(|t| match t.choice().target {
                            TargetRef::Player(p) => Some(DamageRecipient::Player(p)),
                            TargetRef::Object(id) => {
                                current.get(id).and_then(|v| v.damage_recipient())
                            }
                            TargetRef::Stack(_) => None,
                        })
                        .into_iter()
                        .collect(),
                ),
                DamageRecipientsRef::TargetController => Some(
                    self.instruction_target(entry)
                        .ok()
                        .filter(legal_target)
                        .and_then(|t| match t.choice().target {
                            TargetRef::Object(id) => current
                                .get(id)
                                .and_then(|v| v.controller)
                                .or_else(|| self.window.cards().get(id).map(GameObject::owner))
                                .map(DamageRecipient::Player),
                            TargetRef::Player(p) => Some(DamageRecipient::Player(p)),
                            TargetRef::Stack(_) => None,
                        })
                        .into_iter()
                        .collect(),
                ),
                DamageRecipientsRef::AbilitySource => Some(match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => current
                        .get(source.id())
                        .and_then(|v| v.damage_recipient())
                        .into_iter()
                        .collect(),
                    _ => Vec::new(),
                }),
                DamageRecipientsRef::TriggeringObject => Some(
                    self.execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .map(|t| {
                            t.causes
                                .members()
                                .iter()
                                .filter_map(|m| m.subject_object_id())
                                .filter_map(|id| current.get(id).and_then(|v| v.damage_recipient()))
                                .collect()
                        })
                        .unwrap_or_default(),
                ),
                DamageRecipientsRef::TriggeringDamageRecipient => Some(
                    self.execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .map(|t| {
                            t.causes
                                .members()
                                .iter()
                                .filter_map(|m| {
                                    match &m.related {
                                    crate::occurrence::TriggerRelated::DamageDealtToPermanent {
                                        recipient,
                                        ..
                                    } => current.get(*recipient).and_then(|v| v.damage_recipient()),
                                    crate::occurrence::TriggerRelated::CombatDamageToPlaneswalker {
                                        planeswalker,
                                        ..
                                    } => current
                                        .get(*planeswalker)
                                        .and_then(|v| v.damage_recipient()),
                                    crate::occurrence::TriggerRelated::CombatDamageToPlayer {
                                        player,
                                        ..
                                    }
                                    | crate::occurrence::TriggerRelated::DamageToOpponent {
                                        player,
                                        ..
                                    }
                                    | crate::occurrence::TriggerRelated::SubtypeCombatDamage {
                                        player,
                                        ..
                                    } => Some(DamageRecipient::Player(*player)),
                                    _ => None,
                                }
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                ),
                DamageRecipientsRef::AttachedHost => Some(match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => match self.attached_to(source.id())
                    {
                        Some(TargetRef::Object(host)) => current
                            .get(host)
                            .and_then(|v| v.damage_recipient())
                            .into_iter()
                            .collect(),
                        Some(TargetRef::Player(p)) => vec![DamageRecipient::Player(p)],
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                }),
                DamageRecipientsRef::Group(group) => {
                    Some(self.group_damage_recipients(*group, controller)?)
                }
                DamageRecipientsRef::LastMoved => Some(
                    self.resolution_cursor()
                        .map(|c| {
                            let ids: Vec<ObjectId> = if !c.results.last_moved_objects.is_empty() {
                                c.results.last_moved_objects.clone()
                            } else {
                                c.results.returned_target_permanent.into_iter().collect()
                            };
                            ids.into_iter()
                                .filter_map(|id| current.get(id).and_then(|v| v.damage_recipient()))
                                .collect()
                        })
                        .unwrap_or_default(),
                ),
                DamageRecipientsRef::CreatedTokens => Some(
                    self.resolution_cursor()
                        .map(|c| {
                            c.last_created_tokens
                                .iter()
                                .filter_map(|&id| {
                                    current.get(id).and_then(|v| v.damage_recipient())
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                ),
                DamageRecipientsRef::OtherCreaturesAndEachPlayer
                | DamageRecipientsRef::EachOtherPlayer
                | DamageRecipientsRef::EachOtherOpponent
                | DamageRecipientsRef::EachSourceToItself
                | DamageRecipientsRef::EachSourceController => None,
            },
            DamageTargetQuery::AnnouncedTargets { .. }
            | DamageTargetQuery::FromPower(_)
            | DamageTargetQuery::CreaturePowerToOther { .. }
            | DamageTargetQuery::TargetControllersCreatures { .. }
            | DamageTargetQuery::OrderedTargets { .. }
            | DamageTargetQuery::DivideThree
            | DamageTargetQuery::Divided { .. }
            | DamageTargetQuery::DividedEvenly { .. }
            | DamageTargetQuery::DividedAmong { .. }
            | DamageTargetQuery::Fight { .. }
            | DamageTargetQuery::FightPairwise { .. }
            | DamageTargetQuery::FromGrantingPermanent
            | DamageTargetQuery::ExcessToController { .. } => unreachable!("handled above"),
        };

        let fixed_amount = match &spec.amount {
            DamageAmountSpec::Expr(expr) => Some(self.resolve_value_expr(controller, expr)?),
            DamageAmountSpec::SourcePower | DamageAmountSpec::SourceToughness => None,
        };

        let mut inputs = Vec::new();
        match &spec.source {
            DamageSourceQuery::EntrySource => {
                let dmg_source = self.resolution_damage_source(entry)?;
                let dmg_amount = match &spec.amount {
                    DamageAmountSpec::Expr(_) => fixed_amount.unwrap_or_else(|| 0.into()),
                    DamageAmountSpec::SourcePower => self
                        .entry_source_object(Some(entry))
                        .and_then(|id| current.get(id))
                        .and_then(|v| v.power_toughness.as_ref())
                        .map(|pt| pt.derived.power.clone())
                        .unwrap_or_else(|| 0.into()),
                    DamageAmountSpec::SourceToughness => self
                        .entry_source_object(Some(entry))
                        .and_then(|id| current.get(id))
                        .and_then(|v| v.power_toughness.as_ref())
                        .map(|pt| pt.derived.toughness.clone())
                        .unwrap_or_else(|| 0.into()),
                };
                if dmg_amount.is_positive()
                    && let Some(target_list) = &fixed_targets
                {
                    for recipient in target_list {
                        inputs.push(DamageInput {
                            source: dmg_source.clone(),
                            target: *recipient,
                            amount: dmg_amount.clone(),
                        });
                    }
                }
            }
            DamageSourceQuery::Objects(q) => {
                let source_ids =
                    self.eval_object_query_at(controller, Some(entry), q, cursor_snap.as_ref())?;
                for src_id in source_ids {
                    let src_view = current.get(src_id);
                    let lki = self
                        .resolution_cursor()
                        .and_then(|c| c.results.target_lki.get(&src_id));
                    let src_card = self.window.cards().get(src_id).cloned().or_else(|| {
                        lki.map(|info| {
                            GameObject::synthetic_emblem(info.controller.unwrap_or(info.owner))
                        })
                    });
                    let Some(src_card) = src_card else {
                        continue;
                    };
                    let src_controller = src_view
                        .and_then(|v| v.controller)
                        .or_else(|| lki.and_then(|info| info.controller.or(Some(info.owner))))
                        .unwrap_or(controller);
                    if !self.window.participants().contains(&src_controller) {
                        continue;
                    }
                    let dmg_amount = match &spec.amount {
                        DamageAmountSpec::Expr(_) => {
                            fixed_amount.clone().unwrap_or_else(|| 0.into())
                        }
                        DamageAmountSpec::SourcePower => src_view
                            .and_then(|v| v.power_toughness.as_ref())
                            .map(|pt| pt.derived.power.clone())
                            .or_else(|| lki.and_then(|info| info.power.clone()))
                            .unwrap_or_else(|| 0.into()),
                        DamageAmountSpec::SourceToughness => src_view
                            .and_then(|v| v.power_toughness.as_ref())
                            .map(|pt| pt.derived.toughness.clone())
                            .or_else(|| lki.and_then(|info| info.toughness.clone()))
                            .unwrap_or_else(|| 0.into()),
                    };
                    if !dmg_amount.is_positive() {
                        continue;
                    }
                    let dmg_source = DamageSource::Object {
                        object: src_card,
                        controller: src_controller,
                    };
                    if let Some(target_list) = &fixed_targets {
                        for recipient in target_list {
                            inputs.push(DamageInput {
                                source: dmg_source.clone(),
                                target: *recipient,
                                amount: dmg_amount.clone(),
                            });
                        }
                    } else if let DamageTargetQuery::Relative(rel) = effective_recipients {
                        let per_source: Vec<DamageRecipient> = match rel.as_ref() {
                            DamageRecipientsRef::OtherCreaturesAndEachPlayer => {
                                let mut list: Vec<DamageRecipient> = self
                                    .window
                                    .participants()
                                    .iter()
                                    .copied()
                                    .map(DamageRecipient::Player)
                                    .collect();
                                list.extend(
                                    current
                                        .objects
                                        .values()
                                        .filter(|o| {
                                            o.zone == ObjectZone::Battlefield
                                                && o.is_creature()
                                                && o.object != src_id
                                        })
                                        .map(|o| DamageRecipient::Creature(o.object)),
                                );
                                list
                            }
                            DamageRecipientsRef::EachOtherPlayer => self
                                .window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != src_controller)
                                .map(DamageRecipient::Player)
                                .collect(),
                            DamageRecipientsRef::EachOtherOpponent => self
                                .combat_rules
                                .opponents(self.window.participants(), src_controller)?
                                .into_iter()
                                .map(DamageRecipient::Player)
                                .collect(),
                            DamageRecipientsRef::EachSourceToItself => current
                                .get(src_id)
                                .and_then(|v| v.damage_recipient())
                                .into_iter()
                                .collect(),
                            DamageRecipientsRef::EachSourceController => {
                                vec![DamageRecipient::Player(src_controller)]
                            }
                            _ => Vec::new(),
                        };
                        for recipient in per_source {
                            inputs.push(DamageInput {
                                source: dmg_source.clone(),
                                target: recipient,
                                amount: dmg_amount.clone(),
                            });
                        }
                    }
                }
            }
        }

        if inputs.is_empty() {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }

        let inputs = if let Some((require_trample, excess_rider)) = excess_overflow {
            let (out, any_excess) =
                self.apply_excess_damage_overflow(inputs, require_trample, &current)?;
            if any_excess {
                self.splice_excess_rider(entry.id(), index, excess_rider);
            }
            out
        } else {
            inputs
        };
        if let Some(cursor) = self.resolution_cursor_mut() {
            cursor.results.last_action_succeeded = true;
            cursor.results.dealt_damage_this_resolution = true;
        }
        self.install_damage_batch(
            DamageOrigin::Resolution {
                entry: entry.id(),
                instruction: index,
            },
            DamageKind::Noncombat,
            inputs,
            ctx.journal,
        )?;
        Ok(StepOutcome::Continue)
    }
}

impl EffectWindow {
    /// Execute `Instruction::MutatePlayer`.
    pub(in crate::effects) fn execute_mutate_player(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &MutatePlayerSpec,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        let cursor_snap = self.resolution_cursor().cloned();
        let seats = self.eval_player_selector_at(
            controller,
            Some(entry),
            &spec.players,
            cursor_snap.as_ref(),
        )?;
        match &spec.op {
            PlayerMutation::Counter { kind, amount, pay } => {
                let resolved = self.resolve_value_expr(controller, amount)?;
                if *pay {
                    let cost = resolved.max(0.into());
                    let mut all_paid = !seats.is_empty();
                    let mut total_paid: RulesInteger = 0.into();
                    for actor in seats {
                        let before = self.player_counters_of_kind(actor, *kind);
                        if before >= cost {
                            total_paid = total_paid.plus(&cost);
                            if cost.is_positive() {
                                let after = before.minus(&cost);
                                let before_snapshot = self.rules_snapshot(None)?;
                                match kind {
                                    crate::effects::CounterKind::Poison => {
                                        self.set_poison_counters(actor, after.clone());
                                    }
                                    crate::effects::CounterKind::Experience => {
                                        if after.is_positive() {
                                            self.characteristics
                                                .experience
                                                .insert(actor, after.clone());
                                        } else {
                                            self.characteristics.experience.remove(&actor);
                                        }
                                    }
                                    _ => {
                                        let map = self
                                            .characteristics
                                            .player_counters
                                            .entry(*kind)
                                            .or_default();
                                        if after.is_positive() {
                                            map.insert(actor, after.clone());
                                        } else {
                                            map.remove(&actor);
                                        }
                                    }
                                }
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before_snapshot,
                                    None,
                                    ctx.append,
                                    |_, _, _| {
                                        Ok(vec![RulesOccurrence::PlayerCounterChanged {
                                            player: actor,
                                            kind: *kind,
                                            before: before.clone(),
                                            after: after.clone(),
                                        }])
                                    },
                                )?;
                            }
                        } else {
                            all_paid = false;
                        }
                    }
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = all_paid;
                        if *kind == crate::effects::CounterKind::Energy {
                            cursor.results.paid_energy = Some(total_paid);
                        }
                    }
                } else {
                    let source_id = match entry.kind() {
                        StackKind::CardSpell(id) => crate::damage::DamageSourceId::Object(*id),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => {
                            crate::damage::DamageSourceId::Object(source.id())
                        }
                        StackKind::Emblem { emblem, .. } => {
                            crate::damage::DamageSourceId::Emblem(*emblem)
                        }
                        StackKind::SpellCopy { .. }
                        | StackKind::Speed
                        | StackKind::Monarch
                        | StackKind::DelayedCopy { .. } => {
                            crate::damage::DamageSourceId::SpellCopy(entry.id())
                        }
                    };
                    let before = self.rules_snapshot(None)?;
                    let mut occurrences = Vec::new();
                    for player in seats {
                        if let Some(occ) = self.give_player_counters(
                            player,
                            *kind,
                            &resolved,
                            entry.id(),
                            source_id,
                            controller,
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )? {
                            occurrences.push(occ);
                        }
                    }
                    if !occurrences.is_empty() {
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| Ok(occurrences),
                        )?;
                    }
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = resolved.is_positive();
                    }
                }
            }
            PlayerMutation::GameOutcome(PlayerGameOutcome::Win) => {
                if let Some(&winner) = seats.first() {
                    let evaluated = self.evaluated_characteristics()?;
                    if self.window.participants().contains(&winner)
                        && !self.player_cannot_win(&evaluated, winner)?
                    {
                        let source = match entry.kind() {
                            StackKind::CardSpell(id) => *id,
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => source.id(),
                            StackKind::SpellCopy { .. }
                            | StackKind::Emblem { .. }
                            | StackKind::DelayedCopy { .. }
                            | StackKind::Monarch
                            | StackKind::Speed => ObjectId::SENTINEL,
                        };
                        self.won_by_effect = Some((winner, source));
                        return Ok(StepOutcome::Complete(RuleCompletion::GameEnded));
                    }
                }
            }
            PlayerMutation::GameOutcome(PlayerGameOutcome::Lose) => {
                let evaluated = self.evaluated_characteristics()?;
                let mut losing = BTreeSet::new();
                for seat in seats {
                    if self.window.participants().contains(&seat)
                        && !self.player_cannot_lose(&evaluated, seat, false)?
                    {
                        let loss_cause = EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        };
                        if !self
                            .try_replace_player_loss(&evaluated, seat, loss_cause, ctx.append)?
                        {
                            losing.insert(seat);
                        }
                    }
                }
                if !losing.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let mut loss_occs = Vec::with_capacity(losing.len());
                    for &seat in &losing {
                        self.state_based_losses.insert(seat);
                        loss_occs.push(RulesOccurrence::PlayerLost {
                            player: seat,
                            reasons: [PlayerLossReason::Effect].into(),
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
                        |_, _, _| Ok(loss_occs),
                    )?;
                }
            }
            PlayerMutation::GameOutcome(PlayerGameOutcome::Draw) => {
                let participants = self.window.participants().to_vec();
                for seat in participants {
                    self.state_based_losses.insert(seat);
                }
                return Ok(StepOutcome::Complete(RuleCompletion::GameEnded));
            }
            PlayerMutation::TurnFlow(TurnFlowOp::TakeExtraTurn) => {
                let before = self.rules_snapshot(None)?;
                let current = &before.view().evaluated;
                for player in seats {
                    let skip_extra_turn = current.objects.values().any(|perm| {
                        let Some(ctrl) = perm.controller else {
                            return false;
                        };
                        perm.zone == ObjectZone::Battlefield
                            && perm.has_battlefield_rule(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::EventReplacement {
                                        event: crate::characteristics::ReplaceableEvent::ExtraTurn {
                                            player: rel
                                        },
                                        action: crate::characteristics::StaticReplacementAction::Skip,
                                        ..
                                    } if match rel {
                                        AffectedPlayers::One(ResolvingPlayer::Controller) => player == ctrl,
                                        AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => player != ctrl,
                                        AffectedPlayers::OpponentsOf(_) | AffectedPlayers::EachPlayerExcept(_) => true,
                                        AffectedPlayers::ControllersTeam { include_controller } => {
                                            self.seat_in_controllers_team(ctrl, player, *include_controller)
                                        }
                                        AffectedPlayers::EachPlayer
                                        | AffectedPlayers::One(_)
                                        | AffectedPlayers::BoundSlot(_) => true,
                                    }
                                )
                            })
                    });
                    if !skip_extra_turn {
                        self.extra_turns.push(player);
                    }
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::EndTurn) => {
                if !seats.contains(&self.window.active_player()) {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let before = self.rules_snapshot(None)?;
                self.triggers.clear_waiting_at_end_turn();
                let entries = self
                    .window
                    .entries()
                    .iter()
                    .map(|entry| entry.id())
                    .collect();
                let (window, exits) = self.window.exile_stack_to_end_turn(entry.id())?;
                self.window = window;
                self.emit_from(
                    EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before,
                    None,
                    ctx.append,
                    |old, current, controllers| {
                        let mut events = vec![RulesOccurrence::StackExiledToEndTurn { entries }];
                        for exit in exits {
                            events.push(crate::effects::exit_occurrence_at(
                                old,
                                current,
                                exit,
                                crate::occurrence::ZoneReason::ExiledByEffect,
                                controllers,
                            )?);
                        }
                        Ok(events)
                    },
                )?;
                self.pending_work = None;
                self.prune_payloads();
                self.ending_turn = true;
                self.additional_combats = 0;
                self.additional_combats_no_main = 0;
                return Ok(StepOutcome::Complete(RuleCompletion::Resolution));
            }
            PlayerMutation::TurnFlow(TurnFlowOp::EndCombatPhase) => {
                if !self
                    .current_step
                    .is_some_and(|step| step.phase() == crate::turn::Phase::Combat)
                {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let before = self.rules_snapshot(None)?;
                self.triggers.clear_waiting_at_end_turn();
                let entries = self
                    .window
                    .entries()
                    .iter()
                    .map(|entry| entry.id())
                    .collect();
                let (window, exits) = self.window.exile_stack_to_end_turn(entry.id())?;
                self.window = window;
                self.emit_from(
                    EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before,
                    None,
                    ctx.append,
                    |old, current, controllers| {
                        let mut events = vec![RulesOccurrence::StackExiledToEndTurn { entries }];
                        for exit in exits {
                            events.push(crate::effects::exit_occurrence_at(
                                old,
                                current,
                                exit,
                                crate::occurrence::ZoneReason::ExiledByEffect,
                                controllers,
                            )?);
                        }
                        Ok(events)
                    },
                )?;
                self.pending_work = None;
                self.prune_payloads();
                self.ending_combat_phase = true;
                return Ok(StepOutcome::Complete(RuleCompletion::Resolution));
            }
            PlayerMutation::Designation(PlayerDesignationOp::BecomeMonarch) => {
                if let Some(&seat) = seats.first() {
                    self.become_monarch(entry.id(), index, seat, ctx.append)?;
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::Ascend) => {
                for seat in seats {
                    if !self.has_city_blessing(seat) {
                        let evaluated = self.evaluated_characteristics()?;
                        let controlled_count = evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield && p.controller == Some(seat)
                            })
                            .take(10)
                            .count();
                        if controlled_count >= 10 {
                            let before = self.rules_snapshot(None)?;
                            self.characteristics.city_blessing.insert(seat);
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    Ok(vec![RulesOccurrence::CityBlessingGained { player: seat }])
                                },
                            )?;
                        }
                    }
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::IncreaseSpeed) => {
                self.resolve_speed(entry, index, ctx.append)?;
            }
            PlayerMutation::Designation(PlayerDesignationOp::ReduceSpeed { amount, floor }) => {
                for seat in seats {
                    let cur = self.speed(seat);
                    if cur > *floor {
                        let next = cur.saturating_sub(*amount).max(*floor);
                        if next != cur {
                            if next == 0 {
                                self.characteristics.speed.remove(&seat);
                            } else {
                                self.characteristics.speed.insert(seat, next);
                            }
                        }
                    }
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::Planeswalk) => {
                let actor_seat = seats.first().copied().unwrap_or(entry.controller());
                if self.planechase.is_some() {
                    let before = self.rules_snapshot(None)?;
                    let replacements = self.find_planeswalk_look_reorder_replacements(
                        &before.view().evaluated,
                        actor_seat,
                    );
                    if let Some(&(_src_id, look, bottom)) = replacements.first()
                        && look >= 2
                        && bottom >= 1
                    {
                        let deck_len = self
                            .planechase
                            .as_ref()
                            .map_or(0, |pc| pc.planar_deck().len());
                        if deck_len >= 2 {
                            let look_n = usize::from(look).min(deck_len);
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            let Some(choice) = chosen else {
                                let labels: Vec<String> = self
                                    .planechase
                                    .as_ref()
                                    .map(|pc| {
                                        pc.planar_deck()
                                            .iter()
                                            .take(look_n)
                                            .map(|card| format!("Put {} on bottom", card.name))
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    actor_seat,
                                    labels,
                                )?));
                            };
                            if let Some(pc) = self.planechase.as_mut() {
                                let _ = pc.reorder_top_put_bottom(look_n, usize::from(choice));
                            }
                        }
                    }
                    let events = self
                        .planechase
                        .as_mut()
                        .and_then(|pc| pc.planeswalk(actor_seat).ok())
                        .unwrap_or_default();
                    self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                    if !events.is_empty() {
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| Ok(events.clone()),
                        )?;
                    }
                } else {
                    self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::ChaosEnsues) => {
                self.chaos_count = self.chaos_count.saturating_add(1);
            }
            PlayerMutation::Designation(PlayerDesignationOp::RollPlanarDie) => {
                for seat in seats {
                    if self.planechase.is_none() {
                        continue;
                    }
                    let before = self.rules_snapshot(None)?;
                    // Resume from a suspended PlaneswalkLookReorder replacement prompt.
                    if let Some(choice) = self
                        .resolution_cursor_mut()
                        .and_then(|c| c.chosen_option_index.take())
                    {
                        let look_n = self
                            .find_planeswalk_look_reorder_replacements(
                                &before.view().evaluated,
                                seat,
                            )
                            .first()
                            .map_or(2, |&(_, look, _)| usize::from(look));
                        if let Some(pc) = self.planechase.as_mut() {
                            let _ = pc.reorder_top_put_bottom(look_n, usize::from(choice));
                        }
                        let events = self
                            .planechase
                            .as_mut()
                            .and_then(|pc| pc.planeswalk(seat).ok())
                            .unwrap_or_default();
                        self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                        if !events.is_empty() {
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |_, _, _| Ok(events.clone()),
                            )?;
                        }
                        continue;
                    }
                    let (ignore_lowest, ignore_highest, ignore_chosen) =
                        self.count_roll_dice_replacements(&before.view().evaluated, seat, true);
                    let extra_rolls = ignore_lowest + ignore_highest + ignore_chosen;
                    let rolls_before = self
                        .planechase
                        .as_ref()
                        .map_or(0, crate::variants::PlanechaseState::rolls_this_turn);
                    let mix = |salt: u64| -> u64 {
                        let mut z = self
                            .revision
                            .wrapping_add(
                                self.characteristics
                                    .current_turn_number
                                    .wrapping_mul(0x9E37_79B9_7F4A_7C15),
                            )
                            .wrapping_add(
                                u64::from(rolls_before).wrapping_mul(0xBF58_476D_1CE4_E5B9),
                            )
                            .wrapping_add(u64::from(seat.0).wrapping_mul(0x94D0_49BB_1331_11EB))
                            .wrapping_add(salt.wrapping_mul(0xD6E8_FEB8_6659_FD93));
                        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                        z ^ (z >> 31)
                    };
                    let mut chosen_entropy = mix(0);
                    if extra_rolls > 0 {
                        let rank = |w: u64| -> u8 {
                            match crate::variants::PlanarDieOutcome::from_entropy(w) {
                                crate::variants::PlanarDieOutcome::Blank => 0,
                                crate::variants::PlanarDieOutcome::Chaos => 1,
                                crate::variants::PlanarDieOutcome::Planeswalk => 2,
                            }
                        };
                        for k in 1..=extra_rolls {
                            let cand = mix(k as u64);
                            if ignore_highest > 0 && ignore_lowest == 0 && ignore_chosen == 0 {
                                if rank(cand) < rank(chosen_entropy) {
                                    chosen_entropy = cand;
                                }
                            } else if rank(cand) > rank(chosen_entropy) {
                                chosen_entropy = cand;
                            }
                        }
                    }
                    if crate::variants::PlanarDieOutcome::from_entropy(chosen_entropy)
                        == crate::variants::PlanarDieOutcome::Planeswalk
                    {
                        let replacements = self.find_planeswalk_look_reorder_replacements(
                            &before.view().evaluated,
                            seat,
                        );
                        if let Some(&(_src_id, look, bottom)) = replacements.first()
                            && look >= 2
                            && bottom >= 1
                        {
                            let deck_len = self
                                .planechase
                                .as_ref()
                                .map_or(0, |pc| pc.planar_deck().len());
                            if deck_len >= 2 {
                                let look_n = usize::from(look).min(deck_len);
                                if let Some(pc) = self.planechase.as_mut() {
                                    pc.record_planar_die_roll();
                                }
                                let labels: Vec<String> = self
                                    .planechase
                                    .as_ref()
                                    .map(|pc| {
                                        pc.planar_deck()
                                            .iter()
                                            .take(look_n)
                                            .map(|card| format!("Put {} on bottom", card.name))
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    seat,
                                    labels,
                                )?));
                            }
                        }
                    }
                    let outcome = self
                        .planechase
                        .as_mut()
                        .and_then(|pc| pc.roll_planar_die(seat, chosen_entropy).ok());
                    if let Some(res) = outcome {
                        match res.outcome {
                            crate::variants::PlanarDieOutcome::Planeswalk => {
                                self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                            }
                            crate::variants::PlanarDieOutcome::Chaos => {
                                self.chaos_count = self.chaos_count.saturating_add(1);
                            }
                            crate::variants::PlanarDieOutcome::Blank => {}
                        }
                        if !res.occurrences.is_empty() {
                            let events = res.occurrences;
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |_, _, _| Ok(events.clone()),
                            )?;
                        }
                    }
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::RollToVisitAttractions) => {
                for seat in seats {
                    let before = self.rules_snapshot(None)?;
                    let (ignore_lowest, ignore_highest, ignore_chosen) =
                        self.count_roll_dice_replacements(&before.view().evaluated, seat, false);
                    let extra_rolls = ignore_lowest + ignore_highest + ignore_chosen;
                    let mix = |salt: u64| -> u16 {
                        let mut z = self
                            .revision
                            .wrapping_add(
                                self.characteristics
                                    .current_turn_number
                                    .wrapping_mul(0x9E37_79B9_7F4A_7C15),
                            )
                            .wrapping_add(u64::from(seat.0).wrapping_mul(0x94D0_49BB_1331_11EB))
                            .wrapping_add(salt.wrapping_mul(0xD6E8_FEB8_6659_FD93));
                        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                        ((z ^ (z >> 31)) % 6) as u16 + 1
                    };
                    let mut result = mix(0);
                    if extra_rolls > 0 {
                        for k in 1..=extra_rolls {
                            let cand = mix(k as u64);
                            if ignore_highest > 0 && ignore_lowest == 0 && ignore_chosen == 0 {
                                if cand < result {
                                    result = cand;
                                }
                            } else if cand > result {
                                result = cand;
                            }
                        }
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_die_roll = Some(RulesInteger::from(i64::from(result)));
                        cur.results.last_die_rolls = vec![result];
                    }
                    let visited_ids: Vec<ObjectId> = self
                        .window
                        .cards()
                        .iter()
                        .filter(|obj| {
                            obj.zone() == ObjectZone::Battlefield
                                && obj.controller() == Some(seat)
                                && obj
                                    .card_id()
                                    .and_then(|cid| self.programs.get(&cid))
                                    .is_some_and(|prog| {
                                        (prog.attraction_lights & (1u8 << result)) != 0
                                    })
                        })
                        .map(GameObject::id)
                        .collect();
                    if !visited_ids.is_empty() {
                        let delta = RulesInteger::from_usize(visited_ids.len());
                        self.state_tracks.add_int(
                            crate::toolbox::StateTrackKey::Player(
                                seat,
                                "visited_attractions_this_turn".to_owned(),
                            ),
                            &delta,
                        );
                        self.characteristics.add_player_state_track_int(
                            seat,
                            "visited_attractions_this_turn".to_owned(),
                            &delta,
                        );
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
                            let mut occs = Vec::with_capacity(2 + visited_ids.len());
                            occs.push(RulesOccurrence::DieRolled {
                                player: seat,
                                sides: 6,
                                result,
                            });
                            occs.push(RulesOccurrence::AttractionEvent {
                                player: seat,
                                attraction: None,
                                kind: crate::occurrence::AttractionEventKind::RolledToVisit {
                                    result: result as u8,
                                },
                            });
                            for &attr_id in &visited_ids {
                                occs.push(RulesOccurrence::AttractionEvent {
                                    player: seat,
                                    attraction: Some(attr_id),
                                    kind: crate::occurrence::AttractionEventKind::Visited,
                                });
                            }
                            Ok(occs)
                        },
                    )?;
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::SetDayNight(clock)) => {
                let previous = self.day_night();
                if previous != *clock {
                    let before = self.rules_snapshot(None)?;
                    let (_, faces) =
                        self.reconcile_day_night(Some(*clock), &before.view().evaluated)?;
                    self.transform_orders.clear();
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |old, new, _| {
                            Self::day_change_occurrences(previous, *clock, &faces, old, new)
                        },
                    )?;
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalLoyaltyActivation) => {
                let value = self
                    .characteristics
                    .extra_loyalty_activations
                    .entry(controller)
                    .or_insert_with(|| 0.into());
                *value = value.plus(&1.into());
            }
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalLoyaltyActivationForSource) => {
                if let Some(source_id) = self.entry_source_object(Some(entry)) {
                    let value = self
                        .characteristics
                        .extra_loyalty_activations_for_object
                        .entry(source_id)
                        .or_insert_with(|| 0.into());
                    *value = value.plus(&1.into());
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::ControlPlayerTurn {
                controller: ctrl_sel,
                scope,
            }) => {
                let ctrl_seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    ctrl_sel,
                    cursor_snap.as_ref(),
                )?;
                let ctrl_seat = ctrl_seats.first().copied().unwrap_or(controller);
                match *scope {
                    crate::toolbox::TurnControlScope::UntilSourceFinishesResolving => {
                        for target_seat in seats {
                            self.resolution_player_controls.push((
                                target_seat,
                                ctrl_seat,
                                entry.id(),
                            ));
                        }
                    }
                    crate::toolbox::TurnControlScope::WhileLastCastSpellResolves => {
                        if let Some(cast_entry_id) = cursor_snap
                            .as_ref()
                            .and_then(|c| c.results.cast_stack_entries_this_resolution.last())
                            .copied()
                        {
                            for target_seat in seats {
                                self.resolution_player_controls.push((
                                    target_seat,
                                    ctrl_seat,
                                    cast_entry_id,
                                ));
                            }
                        }
                    }
                    crate::toolbox::TurnControlScope::NextTurn
                    | crate::toolbox::TurnControlScope::NextCombatPhase => {
                        for target_seat in seats {
                            self.pending_turn_controls
                                .push((target_seat, ctrl_seat, *scope));
                        }
                    }
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalStep {
                step,
                is_beginning_phase,
                after_phase,
                count,
            }) => {
                let raw = self.resolve_value_expr(controller, count)?;
                let n = if raw.is_positive() {
                    raw.to_usize().unwrap_or(0).min(64)
                } else {
                    0
                };
                if n > 0 {
                    if *after_phase && self.additional_steps.is_empty() {
                        self.additional_step_after_phase = true;
                    }
                    for _ in 0..n {
                        if *is_beginning_phase {
                            self.additional_steps.push_back(crate::turn::Step::Untap);
                            self.additional_steps.push_back(crate::turn::Step::Upkeep);
                            self.additional_steps.push_back(crate::turn::Step::Draw);
                        } else {
                            self.additional_steps.push_back(*step);
                        }
                    }
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::ReverseTurnOrder) => {
                self.window.reverse_turn_order();
            }
            PlayerMutation::TurnFlow(TurnFlowOp::ChooseHowPlayersVote) => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    &spec.players,
                    self.resolution_cursor(),
                )?;
                for seat in seats {
                    self.turn_vote_chooser = Some(seat);
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::RestartGame {
                keep_exiled,
                bind_preserved,
            }) => {
                // CR 725.1-725.4: Collect exiled cards to keep in exile before resetting the game.
                let source_id = self.entry_source_object(Some(entry));
                let preserved: Vec<ObjectId> = if let Some(filter) = keep_exiled.as_deref() {
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    evaluated
                        .objects
                        .iter()
                        .filter(|(_, o)| {
                            o.zone == ObjectZone::Exile
                                && self.matches_object_filter(
                                    *filter, o, controller, source_id, &excluded, &evaluated,
                                )
                        })
                        .map(|(&id, _)| id)
                        .collect()
                } else {
                    Vec::new()
                };
                let preserved_set: BTreeSet<ObjectId> = preserved.iter().copied().collect();

                // Reset stack, objects, active player (CR 725.3), and opening hands (CR 725.2).
                self.window = self
                    .window
                    .restart_game(entry.id(), controller, &preserved_set)?;
                self.prune_payloads();

                // Reset life totals to each player's configured starting life total (CR 725.2).
                self.life.reset_to_starting();

                // Clear all transient/game-scoped state for the restarted game.
                let preserve_damage_track = self.characteristics.track_damage_dealt_by;
                let preserve_commander_colors =
                    self.characteristics.commander_chosen_colors.clone();
                *self.characteristics = crate::characteristics::CharacteristicState::default();
                self.characteristics.track_damage_dealt_by = preserve_damage_track;
                self.characteristics.commander_chosen_colors = preserve_commander_colors;

                self.mana.clear();
                self.restricted_mana.clear();
                self.triggered_mana_queue.clear();
                self.combat = None;
                self.damage.clear();
                self.deathtouch_damage.clear();
                self.regeneration_shields.clear();
                self.damage_exile_until_cleanup.clear();
                self.extra_turns.clear();
                self.additional_combats = 0;
                self.additional_combats_no_main = 0;
                self.additional_steps.clear();
                self.additional_step_after_phase = false;
                self.additional_step_resume = None;
                self.pending_turn_controls.clear();
                self.active_turn_controller = None;
                self.resolution_player_controls.clear();
                self.skip_turns_remaining.clear();
                self.skip_steps_remaining.clear();
                self.skipped_turns.clear();
                self.triggers.clear_waiting_at_end_turn();
                self.current_turn_number = 1;
                self.cards_drawn_this_turn.clear();
                self.extra_draws_this_turn.clear();
                self.creatures_died_this_turn = 0.into();
                self.token_creators_this_turn.clear();
                self.spells_cast_by_player.clear();
                self.activated_this_turn.clear();
                self.temporary_rules.clear();
                self.goaded.clear();
                self.permanent_goaded.clear();
                self.timed_goads.clear();
                self.object_tags = Default::default();
                self.state_tracks = Default::default();

                // Expose preserved exiled cards to follow-up instructions (CR 725.4).
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_moved_objects = preserved.clone();
                    cursor.results.last_action_succeeded = true;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(preserved.len()));
                    if let Some(slot) = bind_preserved {
                        cursor
                            .env
                            .bind(*slot, crate::toolbox::ExecValue::Objects(preserved));
                    }
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalCombat {
                untap,
                followed_by_main,
            }) => {
                let can_schedule_combat = self.current_step.is_some_and(|step| {
                    matches!(
                        step.phase(),
                        crate::turn::Phase::Beginning
                            | crate::turn::Phase::PrecombatMain
                            | crate::turn::Phase::Combat
                            | crate::turn::Phase::PostcombatMain
                    )
                });
                let mut attackers = match untap {
                    crate::program::CombatUntapGroup::None => Vec::new(),
                    crate::program::CombatUntapGroup::ControlledCreatures => self
                        .evaluated_characteristics()?
                        .objects
                        .values()
                        .filter(|p| {
                            p.zone == ObjectZone::Battlefield
                                && p.controller == Some(controller)
                                && p.is_creature()
                        })
                        .map(|p| p.object)
                        .collect::<Vec<_>>(),
                    crate::program::CombatUntapGroup::SourceAndControlledSubtype(subtype) => {
                        let StackKind::TriggeredAbility { source } = entry.kind() else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        self.evaluated_characteristics()?
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && (p.object == source.id()
                                        || (p.controller == Some(controller)
                                            && p.current_creature_subtypes.contains(subtype)))
                            })
                            .map(|p| p.object)
                            .collect()
                    }
                    crate::program::CombatUntapGroup::AttackersIfSourceAttacksHighestLife => {
                        let StackKind::TriggeredAbility { source } = entry.kind() else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let defending = self
                            .combat
                            .as_ref()
                            .and_then(|combat| combat.attacker(source.id()))
                            .map(|member| (member.defender(), member.defending_planeswalker()))
                            .or_else(|| {
                                self.departed_attack_defenders
                                    .as_ref()
                                    .and_then(|old| old.get(&source.id()).copied())
                            });
                        let qualifies = defending
                            .filter(|(_, walker)| walker.is_none())
                            .and_then(|(seat, _)| self.life.get(seat))
                            .is_some_and(|defending| {
                                self.window.participants().iter().all(|&p| {
                                    self.life.get(p).is_some_and(|total| total <= defending)
                                })
                            });
                        if !qualifies {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        self.combat
                            .as_ref()
                            .into_iter()
                            .flat_map(|combat| combat.attackers())
                            .map(|member| member.combatant().object())
                            .collect()
                    }
                };
                attackers.retain(|id| {
                    self.window.cards().get(*id).and_then(GameObject::tapped) == Some(true)
                });
                let before = self.rules_snapshot(None)?;
                let mut values = self.untap_for_effect_with_stun(entry.id(), &attackers)?;
                if can_schedule_combat {
                    if *followed_by_main {
                        self.additional_combats = self
                            .additional_combats
                            .checked_add(1)
                            .ok_or(EffectError::InconsistentProgram)?;
                    } else {
                        self.additional_combats_no_main = self
                            .additional_combats_no_main
                            .checked_add(1)
                            .ok_or(EffectError::InconsistentProgram)?;
                    }
                    values.push(RulesOccurrence::AdditionalCombatCreated);
                }
                if !values.is_empty() {
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(values),
                    )?;
                }
            }
            PlayerMutation::WatchNextSpellOrLoyalty { loyalty_only } => {
                if *loyalty_only {
                    self.watch_ability_copy(
                        entry,
                        crate::occurrence::AbilityCopyWatch::NextLoyalty,
                    )?;
                } else {
                    let colors =
                        self.targeting_entry_colors(entry, &self.evaluated_characteristics()?);
                    self.triggers
                        .watch_next_spell_or_loyalty(controller, entry.id(), colors);
                }
            }
            PlayerMutation::SelectExtremeLife { highest, tie_mode } => {
                let apnap: Vec<SeatId> = self.window.apnap_players()?.collect();
                let mut extreme: Option<RulesInteger> = None;
                let mut tied: Vec<SeatId> = Vec::new();
                for seat in apnap {
                    let Some(life) = self.life.get(seat) else {
                        continue;
                    };
                    match &extreme {
                        None => {
                            extreme = Some(life.clone());
                            tied.push(seat);
                        }
                        Some(best) => {
                            let better = if *highest { life > best } else { life < best };
                            if better {
                                extreme = Some(life.clone());
                                tied.clear();
                                tied.push(seat);
                            } else if life == best {
                                tied.push(seat);
                            }
                        }
                    }
                }
                match tied.as_slice() {
                    [] => {
                        if let Some(cursor) = self.resolution_cursor_mut() {
                            cursor.chosen_opponent = None;
                            cursor.results.last_action_succeeded = false;
                        }
                    }
                    [winner] => {
                        if let Some(cursor) = self.resolution_cursor_mut() {
                            cursor.chosen_opponent = Some(*winner);
                            cursor.results.last_action_succeeded = true;
                        }
                    }
                    _ => match tie_mode {
                        crate::program::ExtremeLifeTieMode::ControllerChooses => {
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|cursor| cursor.chosen_option_index.take());
                            let Some(idx) = chosen else {
                                let count = u8::try_from(tied.len())
                                    .map_err(|_| EffectError::InconsistentProgram)?;
                                let labels = (0..tied.len())
                                    .map(|i| format!("Player {}", i + 1))
                                    .collect();
                                let frame = crate::effects::EffectDecision::OptionIndex(
                                    crate::effects::OptionIndexFrame {
                                        revision: self.revision,
                                        entry: entry.id(),
                                        instruction: index,
                                        chooser: controller,
                                        count,
                                        labels,
                                    },
                                );
                                return Ok(StepOutcome::Pending(frame));
                            };
                            let seat = tied
                                .get(usize::from(idx))
                                .copied()
                                .ok_or(EffectError::InconsistentProgram)?;
                            if let Some(cursor) = self.resolution_cursor_mut() {
                                cursor.chosen_opponent = Some(seat);
                                cursor.results.last_action_succeeded = true;
                            }
                        }
                        crate::program::ExtremeLifeTieMode::DrawGame => {
                            let participants = self.window.participants().to_vec();
                            for seat in participants {
                                self.state_based_losses.insert(seat);
                            }
                            return Ok(StepOutcome::Complete(RuleCompletion::GameEnded));
                        }
                        crate::program::ExtremeLifeTieMode::Skip => {
                            if let Some(cursor) = self.resolution_cursor_mut() {
                                cursor.chosen_opponent = None;
                                cursor.results.last_action_succeeded = false;
                            }
                        }
                    },
                }
            }
            PlayerMutation::KeywordAction(PlayerKeywordAction::DoubleTriggerSpellX) => {
                let trigger_objects: Vec<ObjectId> = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .map(|t| {
                        t.causes
                            .members()
                            .iter()
                            .filter_map(|cause| cause.subject_object_id())
                            .collect()
                    })
                    .unwrap_or_default();
                for obj_id in trigger_objects {
                    if self.window.double_spell_chosen_x(obj_id) {
                        break;
                    }
                }
            }
            PlayerMutation::KeywordAction(PlayerKeywordAction::Proliferate) => {
                if self.pending_proliferates.is_none() {
                    let chooser = seats.first().copied().unwrap_or_else(|| entry.controller());
                    let count = self.proliferate_repeat_count(chooser)?;
                    if count == 0 {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    self.pending_proliferates = Some(count);
                }
                let choice = self.proliferate_choice()?;
                if choice.domain().is_empty() {
                    self.proliferate(&choice, vec![], ctx.append)?;
                    return Ok(StepOutcome::Continue);
                }
                return Ok(StepOutcome::Pending(
                    crate::effects::EffectDecision::Proliferate(choice),
                ));
            }
            PlayerMutation::AddMana(yield_kind) => {
                let Some(&recipient) = seats.first() else {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                if !self.window.participants().contains(&recipient) {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                return self.execute_add_mana(ctx, entry, index, recipient, yield_kind);
            }
            PlayerMutation::EmptyManaPool => {
                const MANA_TAGS: [(crate::mana::ManaType, &str); 6] = [
                    (crate::mana::ManaType::White, "mana_lost_W"),
                    (crate::mana::ManaType::Blue, "mana_lost_U"),
                    (crate::mana::ManaType::Black, "mana_lost_B"),
                    (crate::mana::ManaType::Red, "mana_lost_R"),
                    (crate::mana::ManaType::Green, "mana_lost_G"),
                    (crate::mana::ManaType::Colourless, "mana_lost_C"),
                ];
                let mut total_lost = RulesInteger::from(0);
                for (mt, tag) in MANA_TAGS {
                    let mut lost_of_type = RulesInteger::from(0);
                    for &seat in &seats {
                        lost_of_type = lost_of_type.plus(&self.mana(seat, mt));
                    }
                    total_lost = total_lost.plus(&lost_of_type);
                    self.state_tracks.set(
                        crate::toolbox::StateTrackKey::Global(tag.to_owned()),
                        crate::toolbox::StateTrackValue::Int(lost_of_type),
                    );
                }
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Global("mana_lost_this_way".to_owned()),
                    crate::toolbox::StateTrackValue::Int(total_lost),
                );
                for &seat in &seats {
                    self.floating_mana.clear_player(seat);
                    self.mana.retain(|&(player, _), _| player != seat);
                    self.restricted_mana
                        .retain(|&(player, _, _), _| player != seat);
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::LibraryTop(_)
            | PlayerMutation::Designation(
                PlayerDesignationOp::TakeInitiative | PlayerDesignationOp::RingTemptsYou,
            )
            | PlayerMutation::VentureIntoDungeon { .. }
            | PlayerMutation::ChooseOneLastMoved
            | PlayerMutation::Behold { .. }
            | PlayerMutation::KeywordAction(_)
            | PlayerMutation::Vote { .. }
            | PlayerMutation::RandomEvent(_)
            | PlayerMutation::OfferSourceCounters { .. }
            | PlayerMutation::ChooseRevealedHandCard { .. }
            | PlayerMutation::RevealTopTwoPiles { .. }
            | PlayerMutation::OfferAnyPlayer { .. }
            | PlayerMutation::SacrificeRandomUntilLand
            | PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
            | PlayerMutation::BindResolutionX(_)
            | PlayerMutation::RequireCondition(_) => {
                return Err(EffectError::InconsistentProgram);
            }
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }
}
