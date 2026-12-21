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
    /// Authoritative fixed-recipient resolver shared by `execute_deal_damage` and
    /// `MandatoryEventLoopTracker`'s empirical progress guard so recipient eligibility never
    /// diverges from execution semantics.
    pub(in crate::effects) fn resolve_fixed_damage_recipients(
        &self,
        entry: &StackEntry,
        controller: SeatId,
        effective_recipients: &DamageTargetQuery,
        cursor: Option<&crate::effects::ResolutionCursor>,
        current: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Result<Option<Vec<DamageRecipient>>, EffectError> {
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
                let mode = cursor.and_then(|c| self.instruction_mode(c.entry, c.instruction));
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
                if let Some(cur) = cursor {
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
                let ids = self.eval_object_query_at(controller, Some(entry), q, cursor)?;
                Some(
                    ids.into_iter()
                        .filter_map(|id| current.get(id).and_then(|v| v.damage_recipient()))
                        .collect(),
                )
            }
            DamageTargetQuery::Players(p) => {
                let seats = self.eval_player_selector_at(controller, Some(entry), p, cursor)?;
                Some(seats.into_iter().map(DamageRecipient::Player).collect())
            }
            DamageTargetQuery::Both { objects, players } => {
                let mut out: Vec<DamageRecipient> = self
                    .eval_player_selector_at(controller, Some(entry), players, cursor)?
                    .into_iter()
                    .map(DamageRecipient::Player)
                    .collect();
                let ids = self.eval_object_query_at(controller, Some(entry), objects, cursor)?;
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
                    | StackKind::TriggeredAbility { source } => {
                        match self.attachment_host_for_ability(source.id()) {
                            Some(TargetRef::Object(host)) => current
                                .get(host)
                                .and_then(|v| v.damage_recipient())
                                .into_iter()
                                .collect(),
                            Some(TargetRef::Player(p)) => vec![DamageRecipient::Player(p)],
                            _ => Vec::new(),
                        }
                    }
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
        Ok(fixed_targets)
    }

    /// Check whether a `DealDamage` recipient query has at least one legal, damageable recipient
    /// matching `execute_deal_damage`'s exact eligibility rules.
    pub(in crate::effects) fn damage_target_has_eligible_recipient(
        &self,
        entry: &StackEntry,
        controller: SeatId,
        source: &DamageSourceQuery,
        recipients: &DamageTargetQuery,
        cursor: Option<&crate::effects::ResolutionCursor>,
    ) -> bool {
        let Ok(current) = self.evaluated_characteristics() else {
            return false;
        };
        let recipient_active = |r: &DamageRecipient| match *r {
            DamageRecipient::Player(p) => self.window.participants().contains(&p),
            DamageRecipient::Creature(_)
            | DamageRecipient::Planeswalker(_)
            | DamageRecipient::Battle(_) => true,
        };
        let legal_target_damageable = || -> bool {
            let mode = cursor.and_then(|c| self.instruction_mode(c.entry, c.instruction));
            entry.targets().targets().iter().any(|t| {
                let legal = self.window.target_assessment().is_none_or(|assessment| {
                    assessment
                        .get(t.choice().id)
                        .is_some_and(|row| row.legality == crate::targets::TargetLegality::Legal)
                });
                if !legal {
                    return false;
                }
                if let Some(m) = mode
                    && !m.targets().any(|(id, _)| id == t.choice().id)
                {
                    return false;
                }
                match t.choice().target {
                    TargetRef::Player(p) => self.window.participants().contains(&p),
                    TargetRef::Object(id) => {
                        current.get(id).and_then(|v| v.damage_recipient()).is_some()
                    }
                    TargetRef::Stack(_) => false,
                }
            })
        };
        match recipients {
            DamageTargetQuery::Targets
            | DamageTargetQuery::BoundTargets(_)
            | DamageTargetQuery::Objects(_)
            | DamageTargetQuery::Players(_)
            | DamageTargetQuery::Both { .. }
            | DamageTargetQuery::Relative(_) => {
                match self.resolve_fixed_damage_recipients(
                    entry, controller, recipients, cursor, &current,
                ) {
                    Ok(Some(list)) => list.iter().any(recipient_active),
                    Ok(None) => {
                        // Per-source relative variants only deal damage under `DamageSourceQuery::Objects`.
                        let DamageSourceQuery::Objects(src_q) = source else {
                            return false;
                        };
                        let DamageTargetQuery::Relative(rel) = recipients else {
                            return false;
                        };
                        let Ok(source_ids) =
                            self.eval_object_query_at(controller, Some(entry), src_q, cursor)
                        else {
                            return false;
                        };
                        source_ids.into_iter().any(|src_id| {
                            let src_view = current.get(src_id);
                            let lki = self
                                .resolution_cursor()
                                .and_then(|c| c.results.target_lki.get(&src_id));
                            let has_card =
                                self.window.cards().get(src_id).is_some() || lki.is_some();
                            if !has_card {
                                return false;
                            }
                            let src_controller = src_view
                                .and_then(|v| v.controller)
                                .or_else(|| {
                                    lki.and_then(|info| info.controller.or(Some(info.owner)))
                                })
                                .unwrap_or(controller);
                            if !self.window.participants().contains(&src_controller) {
                                return false;
                            }
                            match rel.as_ref() {
                                DamageRecipientsRef::OtherCreaturesAndEachPlayer => {
                                    !self.window.participants().is_empty()
                                        || current.objects.values().any(|o| {
                                            o.zone == ObjectZone::Battlefield
                                                && o.is_creature()
                                                && o.object != src_id
                                        })
                                }
                                DamageRecipientsRef::EachOtherPlayer => self
                                    .window
                                    .participants()
                                    .iter()
                                    .any(|&p| p != src_controller),
                                DamageRecipientsRef::EachOtherOpponent => {
                                    self.opponents_of(src_controller).ok().is_some_and(|opps| {
                                        opps.into_iter().any(|p| {
                                            !crate::variants::are_teammates(
                                                &self.seat_teams,
                                                src_controller,
                                                p,
                                            )
                                        })
                                    })
                                }
                                DamageRecipientsRef::EachSourceToItself => {
                                    src_view.and_then(|v| v.damage_recipient()).is_some()
                                }
                                DamageRecipientsRef::EachSourceController => true,
                                _ => false,
                            }
                        })
                    }
                    Err(_) => false,
                }
            }
            DamageTargetQuery::AnnouncedTargets { .. } | DamageTargetQuery::Divided { .. } => {
                legal_target_damageable()
            }
            DamageTargetQuery::TargetControllersCreatures { include_target, .. } => {
                let Ok(t) = self.instruction_target(entry) else {
                    return false;
                };
                let legal = self.window.target_assessment().is_none_or(|assessment| {
                    assessment
                        .get(t.choice().id)
                        .is_some_and(|row| row.legality == crate::targets::TargetLegality::Legal)
                });
                if !legal {
                    return false;
                }
                self.target_controller_damage_recipients(t.choice().target, *include_target)
                    .ok()
                    .is_some_and(|list| list.iter().any(recipient_active))
            }
            DamageTargetQuery::FromGrantingPermanent => true,
            DamageTargetQuery::ExcessToController { inner, .. } => {
                self.damage_target_has_eligible_recipient(entry, controller, source, inner, cursor)
            }
            DamageTargetQuery::DividedEvenly { objects, .. }
            | DamageTargetQuery::DividedAmong { objects, .. } => self
                .eval_object_query_at(controller, Some(entry), objects, cursor)
                .ok()
                .is_some_and(|ids| {
                    ids.into_iter()
                        .any(|id| current.get(id).and_then(|v| v.damage_recipient()).is_some())
                }),
            DamageTargetQuery::Fight { .. }
            | DamageTargetQuery::FightPairwise { .. }
            | DamageTargetQuery::FromPower(_)
            | DamageTargetQuery::CreaturePowerToOther { .. }
            | DamageTargetQuery::OrderedTargets { .. }
            | DamageTargetQuery::DivideThree => false,
        }
    }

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
                    let before_life: BTreeMap<SeatId, RulesInteger> = seats
                        .iter()
                        .filter_map(|&p| self.life.get(p).cloned().map(|l| (p, l)))
                        .collect();
                    let adjustments: BTreeMap<SeatId, LifeAdjustment> = seats
                        .iter()
                        .copied()
                        .map(|p| (p, LifeAdjustment::Gain(amt.clone())))
                        .collect();
                    self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    total_changed = before_life
                        .iter()
                        .filter_map(|(&p, before)| {
                            self.life
                                .get(p)
                                .map(|after| after.minus(before).max(0.into()))
                        })
                        .fold(RulesInteger::from(0), |acc, v| acc.plus(&v));
                }
            }
            LifeOp::Lose(expr) => {
                let amt = self.resolve_value_expr(controller, expr)?;
                if amt.is_positive() && !seats.is_empty() {
                    let before_life: BTreeMap<SeatId, RulesInteger> = seats
                        .iter()
                        .filter_map(|&p| self.life.get(p).cloned().map(|l| (p, l)))
                        .collect();
                    let adjustments: BTreeMap<SeatId, LifeAdjustment> = seats
                        .iter()
                        .copied()
                        .map(|p| (p, LifeAdjustment::Lose(amt.clone())))
                        .collect();
                    self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    total_changed = before_life
                        .iter()
                        .filter_map(|(&p, before)| {
                            self.life
                                .get(p)
                                .map(|after| before.minus(after).max(0.into()))
                        })
                        .fold(RulesInteger::from(0), |acc, v| acc.plus(&v));
                }
            }
            LifeOp::GainHalfUnits(expr) => {
                let halves = self.resolve_value_expr(controller, expr)?;
                if halves.is_positive() && !seats.is_empty() {
                    total_changed = self.adjust_players_half_units_at_cut(
                        entry.id(),
                        index,
                        &seats,
                        &halves,
                        true,
                        ctx.append,
                    )?;
                }
            }
            LifeOp::LoseHalfUnits(expr) => {
                let halves = self.resolve_value_expr(controller, expr)?;
                if halves.is_positive() && !seats.is_empty() {
                    total_changed = self.adjust_players_half_units_at_cut(
                        entry.id(),
                        index,
                        &seats,
                        &halves,
                        false,
                        ctx.append,
                    )?;
                }
            }
            LifeOp::Set(expr) => {
                // CR 810.9d: In Two-Headed Giant (shared team life), if an effect would set the
                // life total of each player on a team to a number, that team chooses one of its
                // members; only that player is affected.
                let mut effective_seats = seats;
                if self.life.has_shared_team_life() && !self.seat_teams().is_empty() {
                    if let Some(reply) = self
                        .resolution_cursor_mut()
                        .and_then(|c| c.pending_prompt_reply.take())
                    {
                        let crate::toolbox::PromptChoiceReply::Players(chosen) = reply else {
                            return Err(EffectError::WrongDecisionKind);
                        };
                        if let Some(&picked) = chosen.first()
                            && let Some(&team) = self.seat_teams().get(&picked)
                            && let Some(cur) = self.resolution_cursor_mut()
                        {
                            cur.chosen_team_life_recipients.insert(team, picked);
                        }
                    }
                    let mut by_team: BTreeMap<crate::variants::TeamId, Vec<SeatId>> =
                        BTreeMap::new();
                    for &seat in &effective_seats {
                        if let Some(&team) = self.seat_teams().get(&seat) {
                            let list = by_team.entry(team).or_default();
                            if !list.contains(&seat) {
                                list.push(seat);
                            }
                        }
                    }
                    let already_chosen = self
                        .resolution_cursor()
                        .map(|c| c.chosen_team_life_recipients.clone())
                        .unwrap_or_default();
                    for (team, members) in &by_team {
                        if members.len() > 1 && !already_chosen.contains_key(team) {
                            let frame = crate::toolbox::PromptChoiceFrame {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: members[0],
                                category: crate::toolbox::ChoiceCategory::Generic,
                                domain: crate::toolbox::ResolvedPromptDomain::Players {
                                    candidates: members.clone(),
                                    min: 1,
                                    max: 1,
                                },
                            };
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.pending_prompt_frame = Some(frame.clone());
                            }
                            return Ok(StepOutcome::Pending(
                                crate::effects::EffectDecision::PromptChoice(frame),
                            ));
                        }
                    }
                    if !already_chosen.is_empty() {
                        let seat_teams = self.seat_teams().clone();
                        effective_seats.retain(|seat| {
                            seat_teams
                                .get(seat)
                                .and_then(|t| already_chosen.get(t))
                                .is_none_or(|picked| picked == seat)
                        });
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.chosen_team_life_recipients.clear();
                        }
                    }
                }
                let amt = self.resolve_value_expr(controller, expr)?;
                if !effective_seats.is_empty() {
                    if let Some(src) = match entry.kind() {
                        crate::stack_window::StackKind::ActivatedAbility { source }
                        | crate::stack_window::StackKind::TriggeredAbility { source } => {
                            Some(source.id())
                        }
                        crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    } && effective_seats.len() == 1
                        && let Some(old_life) = self.life.get(effective_seats[0])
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
                    let adjustments: BTreeMap<SeatId, LifeAdjustment> = effective_seats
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
                    if !cost.is_positive() || self.can_pay_life_at(&evaluated, seat, &cost) {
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
                    let cant_change = self.life_total_cant_change_players(&before.view().evaluated);
                    let loss_prohibited = self.life_loss_prohibitions();
                    let mut components: Vec<(
                        SeatId,
                        crate::life::LifeChangeKind,
                        Option<crate::life::LifelinkOrigin>,
                        RulesInteger,
                    )> = Vec::new();
                    let mut total_lost: RulesInteger = 0.into();
                    for seat in &seats {
                        if self.window.participants().contains(seat)
                            && !cant_change.contains(seat)
                            && !loss_prohibited.contains(seat)
                        {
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
                                && !cant_change.contains(&gainer)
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
                    .find(|&seat| Some(seat) != p1_opt);
                if let (Some(p1), Some(p2)) = (p1_opt, p2_opt)
                    && p1 != p2
                    && let (Some(l1), Some(l2)) =
                        (self.life.get(p1).cloned(), self.life.get(p2).cloned())
                {
                    let evaluated = self.evaluated_characteristics()?;
                    let gain_prohibited = self.life_gain_prohibitions(&evaluated)?;
                    let loss_prohibited = self.life_loss_prohibitions();
                    let cant_change = self.life_total_cant_change_players(&evaluated);
                    // CR 119.7 / 701.12a: An exchange is atomic; if either player cannot gain,
                    // lose, or change their life total as required, neither life total changes.
                    let blocked = (l1 != l2
                        && (cant_change.contains(&p1) || cant_change.contains(&p2)))
                        || (l2 > l1
                            && (gain_prohibited.contains(&p1) || loss_prohibited.contains(&p2)))
                        || (l1 > l2
                            && (gain_prohibited.contains(&p2) || loss_prohibited.contains(&p1)));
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
                            let gain_prohibited = self.life_gain_prohibitions(current)?;
                            let loss_prohibited = self.life_loss_prohibitions();
                            let cant_change = self.life_total_cant_change_players(current);
                            // CR 119.7 / 701.12a: An exchange is atomic; if the player cannot
                            // gain, lose, or change their life total to match the stat, neither
                            // the player's life total nor the creature's stat changes.
                            let blocked = (stat_val != life && cant_change.contains(&seat))
                                || (stat_val > life && gain_prohibited.contains(&seat))
                                || (stat_val < life && loss_prohibited.contains(&seat));
                            if !blocked {
                                let part = if use_power {
                                    crate::characteristics::ResolvedPart::SetPower(life)
                                } else {
                                    crate::characteristics::ResolvedPart::SetToughness(life)
                                };
                                let effect = self.characteristics.add_effect(
                                    entry.id(),
                                    obj_id,
                                    crate::characteristics::ResolvedParts(vec![part]),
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
                                        let appearances =
                                            crate::effects::occurrence_flow::characteristic_appearance_changes(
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
                                // CR 119.5 / 701.12a: Setting a player's life total during an
                                // exchange is life gain or life loss and applies life replacements
                                // (e.g. Boon Reflection, Rain of Gore, Tainted Remedy).
                                self.adjust_players_at_cut(
                                    entry.id(),
                                    index,
                                    BTreeMap::from([(seat, LifeAdjustment::Set(stat_val))]),
                                    ctx.append,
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
                    let evaluated = self.evaluated_characteristics()?;
                    let gain_prohibited = self.life_gain_prohibitions(&evaluated)?;
                    let loss_prohibited = self.life_loss_prohibitions();
                    let cant_change = self.life_total_cant_change_players(&evaluated);
                    let mut adjustments = BTreeMap::new();
                    let mut forbidden = false;
                    for (&recipient, &donor) in seats.iter().zip(assigned.iter()) {
                        if let (Some(old_life), Some(new_life)) = (
                            self.life.get(recipient).cloned(),
                            self.life.get(donor).cloned(),
                        ) && old_life != new_life
                        {
                            if cant_change.contains(&recipient)
                                || (new_life > old_life && gain_prohibited.contains(&recipient))
                                || (new_life < old_life && loss_prohibited.contains(&recipient))
                            {
                                forbidden = true;
                                break;
                            }
                            adjustments.insert(recipient, LifeAdjustment::Set(new_life));
                        }
                    }
                    if !forbidden && !adjustments.is_empty() {
                        self.adjust_players_at_cut(entry.id(), index, adjustments, ctx.append)?;
                    }
                }
            }
        }
        if let Some(cursor) = self.resolution_cursor_mut() {
            if matches!(
                spec.op,
                LifeOp::Gain(_)
                    | LifeOp::Lose(_)
                    | LifeOp::GainHalfUnits(_)
                    | LifeOp::LoseHalfUnits(_)
                    | LifeOp::Drain { .. }
                    | LifeOp::LoseHalf { .. }
            ) || (!matches!(spec.op, LifeOp::Pay(_)) && total_changed.is_positive())
            {
                cursor.results.last_action_count = Some(total_changed.clone());
            }
            if let Some(binding) = spec.bind_amount {
                cursor.env.bind(binding, ExecValue::Int(total_changed));
            }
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
            payload.snapshot_body_before_splice();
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
                    if spec.exile_if_dies.even_if_prevented() {
                        let assessment = self
                            .window
                            .target_assessment()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let current = self.evaluated_characteristics()?;
                        for result in assessment.results() {
                            if result.legality != crate::targets::TargetLegality::Legal {
                                continue;
                            }
                            if let TargetRef::Object(object) = result.choice.target
                                && let Some(view) = current.get(object)
                                && view.zone == ObjectZone::Battlefield
                                && view.damage_recipient().is_some()
                                && (!spec.exile_if_dies.creature_only() || view.is_creature())
                            {
                                self.damage_exile_until_cleanup
                                    .entry(object)
                                    .or_default()
                                    .insert((entry.id(), index));
                            }
                        }
                    }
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
                {
                    payload.snapshot_body_before_splice();
                    if let Some(slot) = payload.body.instructions.get_mut(index) {
                        let mut rewritten =
                            DealDamageSpec::ordered_targets(resolved.clone(), resolved);
                        rewritten.exile_if_dies = spec.exile_if_dies;
                        *slot = crate::program::Instruction::DealDamage(Box::new(rewritten));
                    }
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
                // In a single two-target clause both operands use Targets.
                // Fight the two distinct legal targets once (CR 701.12).
                let (first_objs, second_objs) = if matches!(
                    (&**first, &**second),
                    (
                        crate::toolbox::ObjectQuery::Targets,
                        crate::toolbox::ObjectQuery::Targets
                    )
                ) {
                    match self
                        .legal_permanent_targets()?
                        .into_iter()
                        .collect::<Vec<_>>()
                        .as_slice()
                    {
                        [a, b] => (vec![*a], vec![*b]),
                        _ => (Vec::new(), Vec::new()),
                    }
                } else {
                    (resolve_side(first)?, resolve_side(second)?)
                };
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
                let fought = self.emit_fight_occurrences(entry.id(), index, &pairs, ctx.append)?;
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_fought_objects = fought;
                }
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
        let fixed_targets = self.resolve_fixed_damage_recipients(
            entry,
            controller,
            effective_recipients,
            cursor_snap.as_ref(),
            &current,
        )?;

        let (fixed_amount, extra_half_remainder, extra_pi_units) = match &spec.amount {
            DamageAmountSpec::Expr(expr) => (
                Some(self.resolve_value_expr(controller, expr)?),
                false,
                0u32,
            ),
            DamageAmountSpec::HalfUnits(expr) => {
                let halves = self.resolve_value_expr(controller, expr)?;
                if halves.is_positive() {
                    let (whole, rem_half) = halves.div_rem_euclid_two();
                    (Some(whole), rem_half, 0u32)
                } else {
                    (Some(0.into()), false, 0u32)
                }
            }
            DamageAmountSpec::PiUnits(expr) => {
                let pi_count = self.resolve_value_expr(controller, expr)?;
                let pi_u32 = pi_count
                    .to_usize()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                (
                    Some(RulesInteger::from(i64::from(pi_u32) * 3)),
                    false,
                    pi_u32,
                )
            }
            DamageAmountSpec::SourcePower | DamageAmountSpec::SourceToughness => {
                (None, false, 0u32)
            }
        };

        let mut inputs = Vec::new();
        match &spec.source {
            DamageSourceQuery::EntrySource => {
                let dmg_source = self.resolution_damage_source(entry)?;
                let dmg_amount = match &spec.amount {
                    DamageAmountSpec::Expr(_)
                    | DamageAmountSpec::HalfUnits(_)
                    | DamageAmountSpec::PiUnits(_) => fixed_amount.unwrap_or_else(|| 0.into()),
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
                if (dmg_amount.is_positive() || extra_half_remainder)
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
                        DamageAmountSpec::Expr(_)
                        | DamageAmountSpec::HalfUnits(_)
                        | DamageAmountSpec::PiUnits(_) => {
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
                    if !dmg_amount.is_positive() && !extra_half_remainder {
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
                                .opponents_of(src_controller)?
                                .into_iter()
                                .filter(|&p| {
                                    !crate::variants::are_teammates(
                                        &self.seat_teams,
                                        src_controller,
                                        p,
                                    )
                                })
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
            if spec.exile_if_dies.even_if_prevented()
                && let Some(target_list) = &fixed_targets
            {
                for recipient in target_list {
                    let id = match *recipient {
                        DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id) => id,
                        DamageRecipient::Player(_) => continue,
                    };
                    if spec.exile_if_dies.creature_only()
                        && !current
                            .get(id)
                            .is_some_and(|permanent| permanent.is_creature())
                    {
                        continue;
                    }
                    self.damage_exile_until_cleanup
                        .entry(id)
                        .or_default()
                        .insert((entry.id(), index));
                }
            }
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
        if extra_half_remainder || extra_pi_units > 0 {
            self.pending_batch_half_remainders.clear();
            self.pending_batch_pi_excess.clear();
            let mut whole_inputs = Vec::with_capacity(inputs.len());
            for mut input in inputs {
                let mut deferred_half = false;
                if extra_half_remainder {
                    let total_halves = input.amount.times(&2.into()).plus(&1.into());
                    let rem_halves = if self.is_half_damage_preventable(
                        &current,
                        Some(&input.source),
                        input.target,
                        DamageKind::Noncombat,
                    ) {
                        self.apply_half_prevention_shields(
                            input.target,
                            DamageKind::Noncombat,
                            total_halves,
                        )
                    } else {
                        total_halves
                    };
                    let (new_whole, new_half) = rem_halves.div_rem_euclid_two();
                    input.amount = new_whole;
                    deferred_half = new_half;
                }
                if input.amount.is_positive() {
                    if deferred_half {
                        self.pending_batch_half_remainders.push(input.target);
                    }
                    if extra_pi_units > 0
                        && let DamageRecipient::Creature(id) = input.target
                    {
                        self.pending_batch_pi_excess.push((id, extra_pi_units));
                    }
                    whole_inputs.push(input);
                } else if deferred_half {
                    self.apply_half_damage_remainder(input.target);
                }
            }
            if whole_inputs.is_empty() {
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = true;
                    cursor.results.dealt_damage_this_resolution = true;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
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
                whole_inputs,
                ctx.journal,
            )?;
            return Ok(StepOutcome::Continue);
        }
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
                        let win_cause = EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        };
                        if self.record_effect_win(winner, source, win_cause, None, ctx.append)? {
                            return Ok(StepOutcome::Complete(RuleCompletion::GameEnded));
                        }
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
            PlayerMutation::TurnFlow(
                op @ (TurnFlowOp::TakeExtraTurn | TurnFlowOp::TakeExtraTurnNoSchemes),
            ) => {
                let schemes_cant_be_set_in_motion =
                    matches!(op, TurnFlowOp::TakeExtraTurnNoSchemes);
                let before = self.rules_snapshot(None)?;
                let current = &before.view().evaluated;
                let mut created_occs = Vec::new();
                // CR 805.8: If one effect gives multiple teammates an extra turn, it gives that
                // team only ONE extra turn.
                let mut seen_extra_teams = BTreeSet::new();
                for player in seats {
                    if self.table_variant.uses_shared_team_turns()
                        && let Some(&team) = self.seat_teams.get(&player)
                        && !seen_extra_teams.insert(team)
                    {
                        continue;
                    }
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
                                            AffectedPlayers::EachOtherPlayer => player != ctrl,
                                            AffectedPlayers::EachOpponent => {
                                                !crate::variants::are_teammates(
                                                    &self.seat_teams,
                                                    ctrl,
                                                    player,
                                                )
                                            }
                                            AffectedPlayers::YourTeam => crate::variants::are_teammates(&self.seat_teams, ctrl, player),
                                            AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
                                            AffectedPlayers::OpponentsOf(_) | AffectedPlayers::EachPlayerExcept(_) => true,
                                            AffectedPlayers::EachPlayer
                                            | AffectedPlayers::One(_)
                                            | AffectedPlayers::BoundSlot(_) => true,
                                        }
                                    )
                                })
                        });
                    if !skip_extra_turn {
                        self.extra_turns.push(crate::effects::QueuedExtraTurn {
                            seat: player,
                            schemes_cant_be_set_in_motion,
                        });
                        created_occs.push(RulesOccurrence::ExtraTurnCreated { player });
                    }
                }
                if !created_occs.is_empty() {
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(created_occs),
                    )?;
                }
            }
            PlayerMutation::TurnFlow(TurnFlowOp::EndTurn) => {
                if !seats.iter().any(|s| self.is_active_seat(*s)) {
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
            PlayerMutation::TurnFlow(TurnFlowOp::RestartTurn) => {
                let active = self.window.active_player();
                let keep_exiled: BTreeSet<crate::object_identity::CardId> = self
                    .resolution_cursor()
                    .map(|cur| {
                        cur.results
                            .last_moved_objects
                            .iter()
                            .filter_map(|id| self.window.cards().get(*id).and_then(|c| c.card_id()))
                            .collect()
                    })
                    .unwrap_or_default();
                let before = self.rules_snapshot(None)?;
                self.triggers.clear_waiting_at_end_turn();
                let entries = self.window.entries().iter().map(|e| e.id()).collect();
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
                let zone_snap = self.characteristics.ext.turn_start_card_zones.clone();
                let mut restore_moves = Vec::new();
                for (cid, orig_zone) in zone_snap {
                    if keep_exiled.contains(&cid) {
                        continue;
                    }
                    let Some(obj_id) = self.window.cards().current_identity(cid) else {
                        continue;
                    };
                    let Some(card) = self.window.cards().get(obj_id) else {
                        continue;
                    };
                    if card.zone() == orig_zone {
                        continue;
                    }
                    let dest = match orig_zone {
                        ObjectZone::Battlefield => {
                            crate::object_identity::ObjectDestination::Battlefield {
                                controller: card.owner(),
                            }
                        }
                        ObjectZone::Hand(_) => crate::object_identity::ObjectDestination::Hand,
                        ObjectZone::Graveyard(_) => {
                            crate::object_identity::ObjectDestination::Graveyard
                        }
                        ObjectZone::Library(_) => {
                            crate::object_identity::ObjectDestination::LibraryTop
                        }
                        ObjectZone::Exile => crate::object_identity::ObjectDestination::Exile,
                        _ => continue,
                    };
                    restore_moves.push((obj_id, dest));
                }
                if !restore_moves.is_empty()
                    && let Ok(movements) = self.move_zone_op_batch(&restore_moves)
                {
                    let entered: Vec<ObjectId> = movements
                        .iter()
                        .filter(|mv| {
                            mv.before.zone() != ObjectZone::Battlefield
                                && mv.after.zone() == ObjectZone::Battlefield
                        })
                        .map(|mv| mv.after.id())
                        .collect();
                    if !entered.is_empty() {
                        let _ = self.characteristics.register_battlefield_entries(&entered);
                    }
                }
                let life_snap = self.characteristics.ext.turn_start_life.clone();
                for (seat, orig_life) in life_snap {
                    self.life.restore_total(seat, orig_life);
                }
                let active_tapped: Vec<ObjectId> = self
                    .window
                    .cards()
                    .iter()
                    .filter(|c| {
                        c.zone() == ObjectZone::Battlefield
                            && c.controller() == Some(active)
                            && c.tapped() == Some(true)
                    })
                    .map(GameObject::id)
                    .collect();
                if !active_tapped.is_empty()
                    && let Ok((window, _)) =
                        self.window.untap_for_effect(entry.id(), &active_tapped)
                {
                    self.window = window;
                }
                self.damage.clear();
                self.characteristics.lands_played_this_turn.clear();
                self.pending_work = None;
                self.prune_payloads();
                self.additional_combats = 0;
                self.additional_combats_no_main = 0;
                self.additional_steps
                    .push_front(crate::turn::Step::PrecombatMain);
                self.additional_steps.push_front(crate::turn::Step::Draw);
                self.additional_steps.push_front(crate::turn::Step::Upkeep);
                self.additional_steps.push_front(crate::turn::Step::Untap);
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
            PlayerMutation::Designation(PlayerDesignationOp::ClaimBounty) => {
                self.characteristics.bounty_claimed_this_turn = true;
                self.characteristics.bounty_reward_level = 1;
            }
            PlayerMutation::Designation(PlayerDesignationOp::StartSpeedIfNone) => {
                for seat in seats {
                    if self.speed(seat) == 0 {
                        let before = self.rules_snapshot(None)?;
                        self.characteristics.speed.insert(seat, 1);
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![RulesOccurrence::SpeedChanged {
                                    player: seat,
                                    before: 0,
                                    after: 1,
                                }])
                            },
                        )?;
                    }
                }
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
                    let departed_plane = self
                        .planechase
                        .as_ref()
                        .and_then(|pc| pc.active_plane())
                        .is_some_and(|p| !p.is_phenomenon);
                    let mut events = self
                        .planechase
                        .as_mut()
                        .and_then(|pc| pc.planeswalk(actor_seat).ok())
                        .unwrap_or_default();
                    self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                    if !events.is_empty() {
                        if departed_plane {
                            let phased_in = self.expire_on_planeswalk();
                            if !phased_in.is_empty() {
                                events.push(RulesOccurrence::Phased {
                                    objects: phased_in,
                                    out: false,
                                });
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
                            |_, _, _| Ok(events.clone()),
                        )?;
                    }
                } else {
                    self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::PlanarDeckOp(op)) => {
                let actor_seat = seats.first().copied().unwrap_or(entry.controller());
                if self.planechase.is_some() {
                    match op {
                        crate::toolbox::PlanarDeckOp::RevealTopOptionalBottom => {
                            let top_name = self
                                .planechase
                                .as_ref()
                                .and_then(|pc| pc.planar_deck().front())
                                .map(|card| card.name.clone());
                            if let Some(name) = top_name {
                                let chosen = self
                                    .resolution_cursor_mut()
                                    .and_then(|c| c.chosen_option_index.take());
                                let Some(choice) = chosen else {
                                    let labels = vec![
                                        format!("Keep {name} on top"),
                                        format!("Put {name} on bottom"),
                                    ];
                                    return Ok(StepOutcome::Pending(self.option_frame(
                                        entry.id(),
                                        index,
                                        actor_seat,
                                        labels,
                                    )?));
                                };
                                if choice == 1
                                    && let Some(pc) = self.planechase.as_mut()
                                {
                                    pc.put_top_on_bottom();
                                }
                            }
                        }
                        crate::toolbox::PlanarDeckOp::RevealTopTriggerChaos {
                            count,
                            any_order_bottom,
                        } => {
                            let revealed = self
                                .planechase
                                .as_ref()
                                .map(|pc| pc.peek_top(usize::from(*count)))
                                .unwrap_or_default();
                            let revealed_len = revealed.len();
                            let bottom_order = if *any_order_bottom && revealed_len > 1 {
                                if let Some(choice) = self
                                    .resolution_cursor_mut()
                                    .and_then(|c| c.chosen_option_index.take())
                                {
                                    let remaining: Vec<usize> = (0..revealed_len)
                                        .filter(|i| !self.planar_bottom_order.contains(i))
                                        .collect();
                                    if let Some(&picked) = remaining
                                        .get(usize::from(choice))
                                        .or_else(|| remaining.first())
                                    {
                                        self.planar_bottom_order.push(picked);
                                    }
                                }
                                let remaining: Vec<usize> = (0..revealed_len)
                                    .filter(|i| !self.planar_bottom_order.contains(i))
                                    .collect();
                                if remaining.len() > 1 {
                                    let labels: Vec<String> = remaining
                                        .iter()
                                        .filter_map(|&idx| revealed.get(idx))
                                        .map(|card| format!("Put {} on bottom next", card.name))
                                        .collect();
                                    return Ok(StepOutcome::Pending(self.option_frame(
                                        entry.id(),
                                        index,
                                        actor_seat,
                                        labels,
                                    )?));
                                }
                                let mut order = std::mem::take(&mut self.planar_bottom_order);
                                order.extend(remaining);
                                Some(order)
                            } else {
                                self.planar_bottom_order.clear();
                                None
                            };
                            let before = self.rules_snapshot(None)?;
                            if revealed_len > 0
                                && let Some(pc) = self.planechase.as_mut()
                            {
                                if let Some(order) = bottom_order {
                                    pc.put_revealed_bottom_ordered(revealed_len, &order);
                                } else {
                                    pc.reveal_top_and_put_bottom(revealed_len);
                                }
                            }
                            let events: Vec<RulesOccurrence> = revealed
                                .into_iter()
                                .filter(|card| !card.is_phenomenon)
                                .map(|card| RulesOccurrence::PlanarEvent {
                                    event: crate::program::PlanarTriggerEvent::ChaosEnsues,
                                    plane: card.object_id,
                                    player: actor_seat,
                                })
                                .collect();
                            if !events.is_empty() {
                                self.chaos_count =
                                    self.chaos_count.saturating_add(events.len() as u32);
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
                        crate::toolbox::PlanarDeckOp::RevealUntilPlanesTriggerChaos {
                            plane_count,
                            any_order_bottom,
                        } => {
                            let (revealed, plane_indices) = self
                                .planechase
                                .as_ref()
                                .map(|pc| pc.peek_until_planes(usize::from(*plane_count)))
                                .unwrap_or_default();
                            let revealed_len = revealed.len();
                            let bottom_order = if *any_order_bottom && revealed_len > 1 {
                                if let Some(choice) = self
                                    .resolution_cursor_mut()
                                    .and_then(|c| c.chosen_option_index.take())
                                {
                                    let remaining: Vec<usize> = (0..revealed_len)
                                        .filter(|i| !self.planar_bottom_order.contains(i))
                                        .collect();
                                    if let Some(&picked) = remaining
                                        .get(usize::from(choice))
                                        .or_else(|| remaining.first())
                                    {
                                        self.planar_bottom_order.push(picked);
                                    }
                                }
                                let remaining: Vec<usize> = (0..revealed_len)
                                    .filter(|i| !self.planar_bottom_order.contains(i))
                                    .collect();
                                if remaining.len() > 1 {
                                    let labels: Vec<String> = remaining
                                        .iter()
                                        .filter_map(|&idx| revealed.get(idx))
                                        .map(|card| format!("Put {} on bottom next", card.name))
                                        .collect();
                                    return Ok(StepOutcome::Pending(self.option_frame(
                                        entry.id(),
                                        index,
                                        actor_seat,
                                        labels,
                                    )?));
                                }
                                let mut order = std::mem::take(&mut self.planar_bottom_order);
                                order.extend(remaining);
                                Some(order)
                            } else {
                                self.planar_bottom_order.clear();
                                None
                            };
                            let before = self.rules_snapshot(None)?;
                            if revealed_len > 0
                                && let Some(pc) = self.planechase.as_mut()
                            {
                                if let Some(order) = bottom_order {
                                    pc.put_revealed_bottom_ordered(revealed_len, &order);
                                } else {
                                    pc.apply_reveal_choose_top_rest_bottom(
                                        revealed_len,
                                        None,
                                        None,
                                    );
                                }
                            }
                            let events: Vec<RulesOccurrence> = plane_indices
                                .into_iter()
                                .filter_map(|idx| revealed.get(idx))
                                .map(|card| RulesOccurrence::PlanarEvent {
                                    event: crate::program::PlanarTriggerEvent::ChaosEnsues,
                                    plane: card.object_id,
                                    player: actor_seat,
                                })
                                .collect();
                            if !events.is_empty() {
                                self.chaos_count =
                                    self.chaos_count.saturating_add(events.len() as u32);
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
                        crate::toolbox::PlanarDeckOp::RevealUntilPlanesChooseTop {
                            plane_count,
                            random_rest_bottom,
                        } => {
                            let (revealed, plane_indices) = self
                                .planechase
                                .as_ref()
                                .map(|pc| pc.peek_until_planes(usize::from(*plane_count)))
                                .unwrap_or_default();
                            let revealed_len = revealed.len();
                            if revealed_len > 0 {
                                let chosen_revealed_idx = if plane_indices.is_empty() {
                                    None
                                } else if plane_indices.len() == 1 {
                                    Some(plane_indices[0])
                                } else {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(choice) = chosen else {
                                        let labels: Vec<String> = plane_indices
                                            .iter()
                                            .filter_map(|&idx| revealed.get(idx))
                                            .map(|card| format!("Put {} on top", card.name))
                                            .collect();
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            actor_seat,
                                            labels,
                                        )?));
                                    };
                                    plane_indices
                                        .get(usize::from(choice))
                                        .copied()
                                        .or_else(|| plane_indices.first().copied())
                                };
                                let seed = random_rest_bottom.then(|| {
                                    self.window.revision().wrapping_mul(0x9E37_79B9_7F4A_7C15)
                                        ^ (index as u64)
                                });
                                if let Some(pc) = self.planechase.as_mut() {
                                    pc.apply_reveal_choose_top_rest_bottom(
                                        revealed_len,
                                        chosen_revealed_idx,
                                        seed,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::ChaosEnsues) => {
                self.chaos_count = self.chaos_count.saturating_add(1);
                let active_ids: Vec<ObjectId> = self
                    .planechase
                    .as_ref()
                    .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
                    .unwrap_or_default();
                if !active_ids.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let mut events: Vec<RulesOccurrence> =
                        Vec::with_capacity(seats.len() * active_ids.len());
                    for &seat in &seats {
                        for &active_id in &active_ids {
                            events.push(RulesOccurrence::PlanarEvent {
                                event: crate::program::PlanarTriggerEvent::ChaosEnsues,
                                plane: active_id,
                                player: seat,
                            });
                        }
                    }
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
                }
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
                        let mut events = vec![RulesOccurrence::PlanarDieRolled {
                            player: seat,
                            outcome: crate::variants::PlanarDieOutcome::Planeswalk,
                        }];
                        let departed_plane = self
                            .planechase
                            .as_ref()
                            .and_then(|pc| pc.active_plane())
                            .is_some_and(|p| !p.is_phenomenon);
                        if let Some(pw_events) = self
                            .planechase
                            .as_mut()
                            .and_then(|pc| pc.planeswalk(seat).ok())
                        {
                            events.extend(pw_events);
                            if departed_plane {
                                let phased_in = self.expire_on_planeswalk();
                                if !phased_in.is_empty() {
                                    events.push(RulesOccurrence::Phased {
                                        objects: phased_in,
                                        out: false,
                                    });
                                }
                            }
                        }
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
                    let blank_is_chaos =
                        self.has_planar_die_blank_is_chaos(&before.view().evaluated);
                    let planeswalk_is_chaos =
                        self.has_planar_die_planeswalk_is_chaos(&before.view().evaluated);
                    let mut chosen_entropy = mix(0);
                    if extra_rolls > 0 {
                        let rank = |w: u64| -> u8 {
                            match crate::variants::PlanarDieOutcome::from_entropy(w) {
                                crate::variants::PlanarDieOutcome::Blank if blank_is_chaos => 1,
                                crate::variants::PlanarDieOutcome::Blank => 0,
                                crate::variants::PlanarDieOutcome::Chaos => 1,
                                crate::variants::PlanarDieOutcome::Planeswalk
                                    if planeswalk_is_chaos =>
                                {
                                    1
                                }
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
                    if !planeswalk_is_chaos
                        && crate::variants::PlanarDieOutcome::from_entropy(chosen_entropy)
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
                    let departed_plane = self
                        .planechase
                        .as_ref()
                        .and_then(|pc| pc.active_plane())
                        .is_some_and(|p| !p.is_phenomenon);
                    let outcome = self.planechase.as_mut().and_then(|pc| {
                        pc.roll_from_effect(
                            seat,
                            chosen_entropy,
                            blank_is_chaos,
                            planeswalk_is_chaos,
                        )
                        .ok()
                    });
                    if let Some(res) = outcome {
                        let mut events = res.occurrences;
                        match res.outcome {
                            crate::variants::PlanarDieOutcome::Planeswalk => {
                                self.planeswalk_count = self.planeswalk_count.saturating_add(1);
                                if departed_plane {
                                    let phased_in = self.expire_on_planeswalk();
                                    if !phased_in.is_empty() {
                                        events.push(RulesOccurrence::Phased {
                                            objects: phased_in,
                                            out: false,
                                        });
                                    }
                                }
                            }
                            crate::variants::PlanarDieOutcome::Chaos => {
                                self.chaos_count = self.chaos_count.saturating_add(1);
                            }
                            crate::variants::PlanarDieOutcome::Blank => {}
                        }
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
                    }
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::SetTriggeringSchemeInMotionAgain) => {
                if self.can_set_scheme_in_motion()? {
                    let triggering_scheme = self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|member| match member.related {
                            crate::occurrence::TriggerRelated::SchemeSetInMotion { scheme } => {
                                Some(scheme)
                            }
                            _ => None,
                        });
                    if let Some(scheme) = triggering_scheme {
                        for &seat in &seats {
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
                                    Ok(vec![RulesOccurrence::SchemeSetInMotion {
                                        scheme,
                                        archenemy: seat,
                                    }])
                                },
                            )?;
                        }
                    }
                }
            }
            PlayerMutation::Designation(PlayerDesignationOp::ReplaceNextSetSchemeInMotion {
                count,
            }) => {
                for &seat in &seats {
                    self.next_set_scheme_in_motion_count
                        .entry(seat)
                        .or_default()
                        .push_back(*count);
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
                extra_turn_after,
            }) => {
                let ctrl_seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    ctrl_sel,
                    cursor_snap.as_ref(),
                )?;
                let ctrl_seat = ctrl_seats.first().copied().unwrap_or(controller);
                match *scope {
                    crate::toolbox::TurnControlScope::NextTurn
                    | crate::toolbox::TurnControlScope::NextCombatPhase => {
                        for target_seat in seats {
                            self.pending_turn_controls.push((
                                target_seat,
                                ctrl_seat,
                                *scope,
                                *extra_turn_after,
                            ));
                        }
                    }
                    crate::toolbox::TurnControlScope::UntilSourceFinishesResolving => {
                        for target_seat in seats {
                            self.resolution_player_controls.push((
                                entry.id(),
                                target_seat,
                                ctrl_seat,
                            ));
                        }
                    }
                    crate::toolbox::TurnControlScope::WhileLastCastSpellResolves => {
                        if let Some(&cast_entry_id) = cursor_snap
                            .as_ref()
                            .and_then(|c| c.results.cast_stack_entries_this_resolution.last())
                        {
                            for target_seat in seats {
                                self.resolution_player_controls.push((
                                    cast_entry_id,
                                    target_seat,
                                    ctrl_seat,
                                ));
                            }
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
                let preserve_commander_cards = self.characteristics.commander_cards.clone();
                let preserve_commander_colors =
                    self.characteristics.commander_chosen_colors.clone();
                let preserve_nonlegendary_creature_names = self
                    .characteristics
                    .nonlegendary_creature_card_names
                    .clone();
                let mut restarted = crate::characteristics::CharacteristicState::default();
                if let Some(ae) = &self.archenemy {
                    restarted.initialize_schemes(ae);
                    for scheme in ae.ongoing_schemes() {
                        if let Some(&seat) = self
                            .characteristics
                            .entry_player_choices
                            .get(&scheme.object_id)
                        {
                            restarted
                                .entry_player_choices
                                .insert(scheme.object_id, seat);
                        }
                    }
                }
                *self.characteristics = restarted;
                self.characteristics.track_damage_dealt_by = preserve_damage_track;
                self.characteristics.commander_cards = preserve_commander_cards;
                self.characteristics.commander_chosen_colors = preserve_commander_colors;
                self.characteristics.nonlegendary_creature_card_names =
                    preserve_nonlegendary_creature_names;
                self.characteristics.seat_teams = self.seat_teams.clone();

                self.mana.clear();
                self.restricted_mana.clear();
                self.pending_mana_conversion = None;
                self.resolved_step_mana_conversions = None;
                self.resolved_empty_mana_conversions.clear();
                self.triggered_mana_queue.clear();
                self.combat = None;
                self.characteristics.finish_current_combat();
                self.damage.clear();
                self.damage_by_source.clear();
                self.deathtouch_damage.clear();
                self.regeneration_shields.clear();
                self.damaged_cant_regenerate_this_turn.clear();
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
                self.characteristics
                    .pending_turn_face_up_before_events
                    .clear();
                self.characteristics.turn_face_up_before_events.clear();
                self.skip_turns_remaining.clear();
                self.skip_steps_remaining.clear();
                self.skipped_turns.clear();
                self.triggers.clear_waiting_at_end_turn();
                self.current_turn_number = 1;
                self.cards_drawn_this_turn.clear();
                self.characteristics.objects_drawn_this_turn.clear();
                self.extra_draws_this_turn.clear();
                self.creatures_died_this_turn = 0.into();
                self.token_creators_this_turn.clear();
                self.spells_cast_by_player.clear();
                self.activated_this_turn.clear();
                self.temporary_rules.clear();
                self.sync_stoned_players();
                self.goaded.clear();
                self.permanent_goaded.clear();
                self.timed_goads.clear();
                self.object_tags = Default::default();
                self.state_tracks = Default::default();
                self.contraption_sprockets.clear();
                self.crank_counters.clear();
                self.revealed_companions.clear();
                self.used_companion_action.clear();
                self.qualify_companions();
                self.characteristics.turns_started_by_seat.clear();
                self.characteristics.roi_turn_start_seats = self.window.participants().to_vec();
                self.characteristics
                    .turns_started_by_seat
                    .insert(self.window.active_player(), 1);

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
                                        option_objects: Vec::new(),
                                        revision: self.revision,
                                        origin: crate::effects::OptionOrigin::Resolution {
                                            entry: entry.id(),
                                            instruction: index,
                                        },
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
            PlayerMutation::KeywordAction(PlayerKeywordAction::DeliverGift(gift_kind)) => {
                let recipient = entry.cast_summary().gift_recipient.or_else(|| {
                    let src = match entry.kind() {
                        StackKind::CardSpell(id) => Some(*id),
                        StackKind::TriggeredAbility { source }
                        | StackKind::ActivatedAbility { source } => Some(source.id()),
                        StackKind::SpellCopy { .. } => self.window.spell_object(entry),
                        _ => None,
                    }?;
                    self.characteristics
                        .cast_summaries
                        .get(&src)
                        .and_then(|s| s.gift_recipient)
                });
                let Some(recipient) =
                    recipient.filter(|seat| self.window.participants().contains(seat))
                else {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                match gift_kind {
                    crate::program::GiftKind::Card => {
                        let draw = crate::toolbox::DrawCardsSpec::simple(
                            crate::toolbox::PlayerSelector::Fixed(recipient),
                            crate::program::ValueExpr::Literal(1.into()),
                        );
                        return self.execute_draw_cards(ctx, entry, index, &draw);
                    }
                    crate::program::GiftKind::ExtraTurn => {
                        let extra_turn = crate::toolbox::MutatePlayerSpec::take_extra_turn(
                            crate::toolbox::PlayerSelector::Fixed(recipient),
                        );
                        return self.execute_mutate_player(ctx, entry, index, &extra_turn);
                    }
                    crate::program::GiftKind::Monarchy => {
                        let monarch = crate::toolbox::MutatePlayerSpec::become_monarch(
                            crate::toolbox::PlayerSelector::Fixed(recipient),
                        );
                        return self.execute_mutate_player(ctx, entry, index, &monarch);
                    }
                    crate::program::GiftKind::Treasure
                    | crate::program::GiftKind::Food
                    | crate::program::GiftKind::Fish
                    | crate::program::GiftKind::TappedFish
                    | crate::program::GiftKind::Octopus => {
                        if let Some(creation) = self.build_gift_token_creation(*gift_kind) {
                            return Ok(StepOutcome::Next(
                                crate::program::Instruction::CreateTokens {
                                    creations: vec![creation],
                                },
                            ));
                        }
                    }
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
            PlayerMutation::KeywordAction(PlayerKeywordAction::SetTriggerStackX(new_x)) => {
                let target_entry = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|member| match &member.related {
                        crate::occurrence::TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                        crate::occurrence::TriggerRelated::TargetingEntry(id)
                        | crate::occurrence::TriggerRelated::SpellCopied { entry: id, .. } => {
                            Some(*id)
                        }
                        _ => None,
                    })
                    .filter(|&id| id != entry.id());
                if let Some(target_id) = target_entry {
                    self.window
                        .set_stack_entry_chosen_x(target_id, RulesInteger::from(i64::from(*new_x)));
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
            PlayerMutation::WriteTriggerSubjectTypeOnBuddyList => {
                let subj_id = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| c.subject_object_id());
                if let Some(oid) = subj_id {
                    let evaluated = self.evaluated_characteristics()?;
                    let types: Vec<_> = evaluated
                        .objects
                        .get(&oid)
                        .map(|o| o.current_creature_subtypes.iter().copied().collect())
                        .unwrap_or_default();
                    for &seat in &seats {
                        if let Some(&ct) = types
                            .iter()
                            .find(|&&ct| !self.is_on_buddy_list(seat, ct))
                            .or_else(|| types.first())
                        {
                            self.add_buddy_list_type(seat, ct);
                        }
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::RecordNotedLetterFromSlot(slot) => {
                let src = match entry.kind() {
                    StackKind::CardSpell(id) => Some(*id),
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                let letter = self
                    .resolution_cursor()
                    .and_then(|c| c.env.option_index(*slot))
                    .and_then(|idx| {
                        crate::toolbox::choice::ALL_LETTER_LABELS
                            .get(usize::from(idx))
                            .and_then(|l| l.as_bytes().first().copied())
                    });
                if let (Some(src_id), Some(ch)) = (src, letter) {
                    self.record_noted_letter(src_id, ch);
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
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
                // Deduplicate target seats while preserving deterministic order.
                let mut unique_seats: Vec<SeatId> = Vec::new();
                for &seat in &seats {
                    if !unique_seats.contains(&seat) {
                        unique_seats.push(seat);
                    }
                }
                let evaluated = self.evaluated_characteristics()?;
                let conversion_options = self.converted_unspent_mana_options(&evaluated);
                // CR 616.1: If any affected player controls multiple distinct ConvertUnspentMana
                // replacement effects (e.g. Kruphix + Omnath, Locus of All) and has unspent mana
                // that would be lost, let that player choose which replacement applies.
                let mut pending_queue: Vec<(SeatId, Vec<crate::mana::ManaType>)> = Vec::new();
                for &seat in &unique_seats {
                    if let Some(opts) = conversion_options.get(&seat)
                        && opts.len() >= 2
                        && self.seat_has_any_unspent_mana(seat)
                        && !self.resolved_empty_mana_conversions.contains_key(&seat)
                    {
                        pending_queue.push((seat, opts.clone()));
                    }
                }
                if !pending_queue.is_empty() {
                    let chosen = std::mem::take(&mut self.resolved_empty_mana_conversions);
                    self.pending_mana_conversion = Some(Box::new(
                        crate::effects::lifecycle_flow::PendingManaConversion {
                            continuation:
                                crate::effects::lifecycle_flow::ManaConversionContinuation::EmptyManaPool,
                            queue: pending_queue,
                            chosen,
                        },
                    ));
                    let frame = self
                        .pending_mana_conversion_decision()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    return Ok(StepOutcome::Pending(frame));
                }
                let chosen_conversions = std::mem::take(&mut self.resolved_empty_mana_conversions);
                let mana_loss_burns = self.has_unspent_mana_burn(&evaluated);
                let mut lost_by_type: [RulesInteger; 6] = [
                    RulesInteger::from(0),
                    RulesInteger::from(0),
                    RulesInteger::from(0),
                    RulesInteger::from(0),
                    RulesInteger::from(0),
                    RulesInteger::from(0),
                ];
                let mut total_lost = RulesInteger::from(0);
                let mut mana_burn_losses: BTreeMap<SeatId, crate::life::LifeAdjustment> =
                    BTreeMap::new();
                for &seat in &unique_seats {
                    let convert_target = conversion_options.get(&seat).and_then(|opts| {
                        chosen_conversions
                            .get(&seat)
                            .copied()
                            .filter(|mt| opts.contains(mt))
                            .or_else(|| opts.first().copied())
                    });
                    if let Some(target) = convert_target {
                        // Replacement effect ("If you would lose unspent mana, that mana becomes
                        // <target> instead"): convert all of this seat's unspent mana instead of
                        // losing it (so 0 mana is lost for Drain Power / Yurlok).
                        if self.seat_has_any_unspent_mana(seat) {
                            self.convert_unspent_mana_for_seat(seat, target);
                        }
                        continue;
                    }
                    let mut seat_lost = RulesInteger::from(0);
                    for (idx, (mt, _)) in MANA_TAGS.iter().enumerate() {
                        let amt = self.mana(seat, *mt);
                        if amt.is_positive() {
                            lost_by_type[idx] = lost_by_type[idx].plus(&amt);
                            seat_lost = seat_lost.plus(&amt);
                        }
                    }
                    total_lost = total_lost.plus(&seat_lost);
                    self.floating_mana.clear_player(seat);
                    self.mana.retain(|&(player, _), _| player != seat);
                    self.restricted_mana
                        .retain(|&(player, _, _), _| player != seat);
                    if mana_loss_burns && seat_lost.is_positive() {
                        mana_burn_losses.insert(seat, crate::life::LifeAdjustment::Lose(seat_lost));
                    }
                }
                for (idx, (_, tag)) in MANA_TAGS.iter().enumerate() {
                    self.state_tracks.set(
                        crate::toolbox::StateTrackKey::Global((*tag).to_owned()),
                        crate::toolbox::StateTrackValue::Int(lost_by_type[idx].clone()),
                    );
                }
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Global("mana_lost_this_way".to_owned()),
                    crate::toolbox::StateTrackValue::Int(total_lost),
                );
                if !mana_burn_losses.is_empty() {
                    let burn_before = self.rules_snapshot(None)?;
                    let _ = self.restrict_life_gains(
                        &burn_before.view().evaluated,
                        &mut mana_burn_losses,
                        &BTreeSet::new(),
                        None,
                    )?;
                    if !mana_burn_losses.is_empty() {
                        let changes = self
                            .life
                            .apply_adjustments(&mana_burn_losses)
                            .map_err(|_| EffectError::InconsistentProgram)?;
                        if !changes.is_empty() {
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &burn_before,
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
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::SetNamedChoice { label } => {
                if let Some(src) = match entry.kind() {
                    crate::stack_window::StackKind::ActivatedAbility { source }
                    | crate::stack_window::StackKind::TriggeredAbility { source } => {
                        Some(source.id())
                    }
                    crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                } {
                    let normalized = label.to_ascii_lowercase();
                    for &seat in &seats {
                        self.characteristics
                            .player_named_choices
                            .insert((src, seat), normalized.clone());
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::SwapNamedChoice { first, second } => {
                if let Some(src) = match entry.kind() {
                    crate::stack_window::StackKind::ActivatedAbility { source }
                    | crate::stack_window::StackKind::TriggeredAbility { source } => {
                        Some(source.id())
                    }
                    crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                } {
                    let first_norm = first.to_ascii_lowercase();
                    let second_norm = second.to_ascii_lowercase();
                    for &seat in &seats {
                        if let Some(existing) = self
                            .characteristics
                            .player_named_choices
                            .get_mut(&(src, seat))
                        {
                            if existing.eq_ignore_ascii_case(&first_norm) {
                                *existing = second_norm.clone();
                            } else if existing.eq_ignore_ascii_case(&second_norm) {
                                *existing = first_norm.clone();
                            }
                        }
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::LoseAllCounters(kind) => {
                let cause = EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                };
                for &seat in &seats {
                    self.remove_all_player_counters(seat, *kind, cause.clone(), ctx.append)?;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::AddTapSymbols(count) => {
                for &seat in &seats {
                    let slot = self
                        .characteristics
                        .floating_tap_symbols
                        .entry(seat)
                        .or_insert(0);
                    *slot = slot.saturating_add(u32::from(*count));
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::StealPhaseNextTurn {
                target_player,
                phase_binding,
            } => {
                let victims = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    target_player,
                    self.resolution_cursor(),
                )?;
                let phase = phase_binding
                    .and_then(|slot| {
                        self.resolution_cursor().and_then(|c| {
                            c.env
                                .text(slot)
                                .map(str::to_owned)
                                .or_else(|| c.env.card_name(slot).map(str::to_owned))
                        })
                    })
                    .unwrap_or_else(|| "Beginning".to_owned());
                for victim in victims {
                    self.characteristics
                        .stolen_phases
                        .push((victim, controller, phase.clone()));
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::ChooseRandomCardName {
                nonland_only,
                bind_to,
            } => {
                let mut candidates: Vec<String> = self
                    .programs
                    .values()
                    .filter(|p| {
                        !*nonland_only || !p.card_types.contains(&crate::program::CardType::Land)
                    })
                    .filter_map(|p| p.names.iter().next().map(|n| n.as_str().to_owned()))
                    .collect();
                candidates.sort();
                candidates.dedup();
                let chosen = if candidates.is_empty() {
                    "Lightning Bolt".to_owned()
                } else {
                    let seed = (self.window.cards().iter().count()).wrapping_add(index);
                    candidates[seed % candidates.len()].clone()
                };
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env
                        .bind(*bind_to, crate::toolbox::ExecValue::CardName(chosen));
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::RemoveSourceEmblem => {
                if let crate::stack_window::StackKind::Emblem { emblem } = entry.kind() {
                    self.characteristics.emblems.remove(emblem);
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::CommitSubgameOutcome {
                winners_binding,
                shuffle_libraries,
            } => {
                let winners: BTreeSet<SeatId> = self
                    .resolution_cursor()
                    .map(|c| c.env.players(*winners_binding).iter().copied().collect())
                    .unwrap_or_default();
                self.last_subgame_winners = winners;
                if *shuffle_libraries {
                    let participants: Vec<SeatId> = self.window.participants().to_vec();
                    let cause = crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    };
                    for seat in participants {
                        if !self.window.cards().library(seat).is_empty() {
                            self.pending_post_resolution_shuffles
                                .push_back((seat, cause.clone()));
                        }
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::CommitPhysicalFlip {
                turned_over_binding,
                touched_binding,
            } => {
                let src = match entry.kind() {
                    StackKind::CardSpell(id) => *id,
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => source.id(),
                    _ => ObjectId::SENTINEL,
                };
                let turned_over = self
                    .resolution_cursor()
                    .and_then(|c| c.env.option_index(*turned_over_binding))
                    == Some(0);
                self.characteristics
                    .last_physical_flip_turned_over
                    .insert(src, turned_over);
                let touched: BTreeSet<ObjectId> = if turned_over && let Some(tb) = touched_binding {
                    self.resolution_cursor()
                        .map(|c| c.env.objects(*tb).iter().copied().collect())
                        .unwrap_or_default()
                } else {
                    BTreeSet::new()
                };
                self.characteristics
                    .last_physical_flip_touched
                    .insert(src, touched);
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::ExchangeControlAndZones {
                other,
                include_permanents,
                include_hands,
                include_libraries,
                include_graveyards,
            } => {
                let others = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    other,
                    self.resolution_cursor(),
                )?;
                if let (Some(&seat_a), Some(&seat_b)) = (seats.first(), others.first())
                    && seat_a != seat_b
                {
                    if *include_permanents {
                        let before = self.rules_snapshot(None)?;
                        let current = &before.view().evaluated;
                        let perms_a: Vec<ObjectId> = current
                            .objects
                            .iter()
                            .filter(|(_, o)| {
                                o.zone == ObjectZone::Battlefield && o.controller == Some(seat_a)
                            })
                            .map(|(&id, _)| id)
                            .collect();
                        let perms_b: Vec<ObjectId> = current
                            .objects
                            .iter()
                            .filter(|(_, o)| {
                                o.zone == ObjectZone::Battlefield && o.controller == Some(seat_b)
                            })
                            .map(|(&id, _)| id)
                            .collect();
                        let mut created_effects = Vec::new();
                        for perm_id in perms_a {
                            created_effects.push(self.characteristics.add_effect(
                                entry.id(),
                                perm_id,
                                crate::characteristics::ResolvedParts(vec![
                                    crate::characteristics::ResolvedPart::Control(seat_b),
                                ]),
                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                            )?);
                        }
                        for perm_id in perms_b {
                            created_effects.push(self.characteristics.add_effect(
                                entry.id(),
                                perm_id,
                                crate::characteristics::ResolvedParts(vec![
                                    crate::characteristics::ResolvedPart::Control(seat_a),
                                ]),
                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                            )?);
                        }
                        if !created_effects.is_empty() {
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |old, new, _| {
                                    let mut occurrences = Vec::with_capacity(created_effects.len());
                                    for effect in created_effects {
                                        let appearances =
                                            super::super::characteristic_appearance_changes(
                                                old,
                                                new,
                                                effect.affected.iter().copied(),
                                            )?;
                                        occurrences.push(
                                            RulesOccurrence::ContinuousEffectCreated {
                                                effect,
                                                appearances,
                                            },
                                        );
                                    }
                                    Ok(occurrences)
                                },
                            )?;
                        }
                    }
                    if *include_hands || *include_libraries || *include_graveyards {
                        self.window.exchange_player_zones(
                            seat_a,
                            seat_b,
                            *include_hands,
                            *include_libraries,
                            *include_graveyards,
                        )?;
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::SetGameWinnerWinsMatch
            | PlayerMutation::RemoveOtherCommanders { .. }
            | PlayerMutation::RedistributeExiledByPriorController { .. }
            | PlayerMutation::RevealRandomFromZoneUntil { .. }
            | PlayerMutation::ShuffleObjectsFaceDown { .. }
            | PlayerMutation::UpdateCounterTrack { .. }
            | PlayerMutation::CopySagaChapter { .. }
            | PlayerMutation::DeleteFirstLetterOfName
            | PlayerMutation::SplitLibrary { .. }
            | PlayerMutation::MergeLibraries
            | PlayerMutation::AdjustLastDieRoll { .. }
            | PlayerMutation::GrantCastCopyOfNamedCard { .. } => {
                return self.execute_mutate_player_wave5_r3(
                    ctx, entry, index, controller, seats, &spec.op,
                );
            }
            PlayerMutation::SwitchStepWithOpponent { .. }
            | PlayerMutation::HandBecomesProgram
            | PlayerMutation::PlaceInProgram { .. }
            | PlayerMutation::TransformOwnedOffBattlefieldCards { .. }
            | PlayerMutation::ShuffleWhammyDeck
            | PlayerMutation::RevealNextWhammyCard { .. }
            | PlayerMutation::ExileFromLibraryBottomUntil { .. } => {
                return self.execute_mutate_player_wave5_r4_b(
                    ctx, entry, index, controller, seats, &spec.op,
                );
            }
            PlayerMutation::ConjureCards(conjure) => {
                let raw_count = self.resolve_value_expr(controller, &conjure.count)?;
                let count = if raw_count.is_positive() {
                    raw_count.to_usize().unwrap_or(0)
                } else {
                    0
                };
                let mut random_indices = Vec::new();
                if conjure.random && count > 0 && !seats.is_empty() {
                    let ready = self
                        .resolution_cursor()
                        .is_some_and(|cur| cur.results.random_conjure_ready);
                    if !ready {
                        self.suspend_for_random_resolution(controller)?;
                        return Ok(StepOutcome::Continue);
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.random_conjure_ready = false;
                        random_indices = std::mem::take(&mut cur.results.random_conjure_indices);
                    }
                }
                // Resolve every requested card name up-front before mutating state so
                // missing conjure-catalog definitions fail closed atomically.
                let mut per_seat_programs: Vec<(SeatId, Vec<crate::program::Program>)> =
                    Vec::with_capacity(seats.len());
                let mut rand_iter = random_indices.into_iter();
                for &seat in &seats {
                    let mut programs_for_seat = Vec::new();
                    if conjure.random {
                        for _ in 0..count {
                            let idx = rand_iter.next().ok_or(EffectError::InconsistentProgram)?;
                            let name = conjure
                                .card_names
                                .get(idx)
                                .ok_or(EffectError::InconsistentProgram)?;
                            let program = self
                                .lookup_conjure_program(name)
                                .ok_or(EffectError::UnknownConjureCard)?;
                            programs_for_seat.push(program);
                        }
                    } else {
                        for name in &conjure.card_names {
                            let program = self
                                .lookup_conjure_program(name)
                                .ok_or(EffectError::UnknownConjureCard)?;
                            for _ in 0..count {
                                programs_for_seat.push(program.clone());
                            }
                        }
                    }
                    per_seat_programs.push((seat, programs_for_seat));
                }
                let attach_hosts: Vec<ObjectId> = match conjure.attached_to.as_deref() {
                    Some(query) => {
                        let cursor_snap = self.resolution_cursor().cloned();
                        self.eval_object_query_at(
                            controller,
                            Some(entry),
                            query,
                            cursor_snap.as_ref(),
                        )?
                    }
                    None => Vec::new(),
                };
                let cause = EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                };
                let mut conjured_ids = Vec::new();
                for (seat, programs_for_seat) in per_seat_programs {
                    for program in programs_for_seat {
                        let is_aura = program
                            .enchantment_subtypes
                            .contains(&crate::program::EnchantmentSubtype::Aura);
                        let is_daybound = program.nightbound_back.is_some();
                        let max_prog_id = self.programs.keys().next_back().map_or(0, |c| c.0);
                        let max_obj_id = self.window.cards().max_card_id().map_or(0, |c| c.0);
                        let card_id = max_prog_id
                            .max(max_obj_id)
                            .checked_add(1)
                            .map(crate::object_identity::CardId)
                            .ok_or(EffectError::InconsistentProgram)?;
                        let dest = match conjure.destination {
                            crate::toolbox::ConjureDestination::Hand => {
                                crate::object_identity::ObjectDestination::Hand
                            }
                            crate::toolbox::ConjureDestination::LibraryTop => {
                                crate::object_identity::ObjectDestination::LibraryTop
                            }
                            crate::toolbox::ConjureDestination::LibraryBottom => {
                                crate::object_identity::ObjectDestination::LibraryBottom
                            }
                            crate::toolbox::ConjureDestination::Battlefield => {
                                crate::object_identity::ObjectDestination::Battlefield {
                                    controller: seat,
                                }
                            }
                            crate::toolbox::ConjureDestination::Graveyard => {
                                crate::object_identity::ObjectDestination::Graveyard
                            }
                            crate::toolbox::ConjureDestination::Exile => {
                                crate::object_identity::ObjectDestination::Exile
                            }
                        };
                        let chosen_host = if conjure.destination
                            == crate::toolbox::ConjureDestination::Battlefield
                            && conjure.attached_to.is_some()
                        {
                            if is_aura {
                                let mut probe = self.clone();
                                std::sync::Arc::make_mut(&mut probe.programs)
                                    .insert(card_id, program.clone());
                                let probe_obj =
                                    probe
                                        .window
                                        .conjure_card(card_id, seat, dest, is_daybound)?;
                                probe
                                    .characteristics
                                    .register_battlefield_entry(probe_obj.id())?;
                                let probe_eval = probe.evaluated_characteristics()?;
                                let host = probe_eval.get(probe_obj.id()).and_then(|aura_view| {
                                    attach_hosts.iter().copied().find(|&h| {
                                        probe.aura_can_enchant_object(
                                            aura_view,
                                            h,
                                            seat,
                                            &probe_eval,
                                        )
                                    })
                                });
                                if host.is_none() {
                                    continue;
                                }
                                host
                            } else {
                                attach_hosts.iter().copied().find(|&h| {
                                    self.window
                                        .cards()
                                        .get(h)
                                        .is_some_and(|obj| obj.zone() == ObjectZone::Battlefield)
                                })
                            }
                        } else {
                            None
                        };
                        let before = self.rules_snapshot(None)?;
                        std::sync::Arc::make_mut(&mut self.programs).insert(card_id, program);
                        let created = self.window.conjure_card(card_id, seat, dest, is_daybound)?;
                        let new_id = created.id();
                        if created.zone() == ObjectZone::Battlefield {
                            self.characteristics.register_battlefield_entry(new_id)?;
                            self.apply_battlefield_entry_replacements(&[new_id])?;
                            self.apply_entry_counters(
                                &before,
                                new_id,
                                crate::characteristics::PowerToughnessCounters::default(),
                                0,
                            )?;
                            if let Some(host) = chosen_host {
                                let _ = self.attach_if_legal(
                                    entry.id(),
                                    new_id,
                                    TargetRef::Object(host),
                                );
                            }
                            let after_snap = self.rules_snapshot(None)?;
                            if let Some(after_app) = after_snap.view().appearance(new_id) {
                                let mut before_app = after_app.clone();
                                before_app.object = after_app.object.as_outside_the_game();
                                before_app.attached_to = None;
                                self.emit_from(
                                    cause.clone(),
                                    &before,
                                    None,
                                    ctx.append,
                                    |_, _, _| {
                                        Ok(vec![RulesOccurrence::ZoneChange(Box::new(
                                            crate::occurrence::ZoneOccurrence {
                                                additional_arrivals: Vec::new(),
                                                madness: false,
                                                before: before_app.clone(),
                                                after: after_app.clone(),
                                                reason: crate::occurrence::ZoneReason::Conjure,
                                            },
                                        ))])
                                    },
                                )?;
                            }
                        }
                        if conjure.reveal {
                            let reveal_occ = match conjure.destination {
                                crate::toolbox::ConjureDestination::Hand => {
                                    Some(RulesOccurrence::HandCardRevealed {
                                        object: created.clone(),
                                    })
                                }
                                crate::toolbox::ConjureDestination::LibraryTop
                                | crate::toolbox::ConjureDestination::LibraryBottom => {
                                    Some(RulesOccurrence::LibraryCardRevealed {
                                        object: created.clone(),
                                    })
                                }
                                _ => None,
                            };
                            if let Some(occ) = reveal_occ {
                                let snap = self.rules_snapshot(None)?;
                                self.emit_from(
                                    cause.clone(),
                                    &snap,
                                    None,
                                    ctx.append,
                                    |_, _, _| Ok(vec![occ.clone()]),
                                )?;
                            }
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results
                                    .revealed_by_player
                                    .entry(seat)
                                    .or_default()
                                    .push(new_id);
                            }
                        }
                        conjured_ids.push(new_id);
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_moved_objects = conjured_ids.clone();
                    cur.results.last_action_succeeded = !conjured_ids.is_empty();
                    cur.results.last_action_count =
                        Some(RulesInteger::from_usize(conjured_ids.len()));
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::PlaneswalkRevealUntil {
                plane_count,
                keep_current_planes,
            } => {
                for &seat in &seats {
                    let before = self.rules_snapshot(None)?;
                    let events = self
                        .planechase
                        .as_mut()
                        .and_then(|pc| {
                            pc.planeswalk_reveal_until(
                                seat,
                                usize::from(plane_count.get()),
                                *keep_current_planes,
                            )
                            .ok()
                        })
                        .unwrap_or_default();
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
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::PlaneswalkToNamed { plane_name } => {
                for &seat in &seats {
                    let before = self.rules_snapshot(None)?;
                    let events = self
                        .planechase
                        .as_mut()
                        .map(|pc| pc.planeswalk_to_named(seat, plane_name))
                        .unwrap_or_default();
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
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            PlayerMutation::LibraryTop(_)
            | PlayerMutation::Designation(
                PlayerDesignationOp::TakeInitiative
                | PlayerDesignationOp::CompleteDungeon(_)
                | PlayerDesignationOp::RingTemptsYou,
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

    /// Return true when an active static or temporary rule matches `predicate`.
    fn has_planar_die_modifier(
        &self,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        predicate: impl Fn(&crate::characteristics::StaticContinuousAbility) -> bool,
    ) -> bool {
        let active_plane_ids: Vec<ObjectId> = self
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        if evaluated
            .objects
            .values()
            .filter(|perm| {
                perm.zone == ObjectZone::Battlefield
                    || (perm.zone == ObjectZone::Command
                        && !perm.is_face_down
                        && active_plane_ids.contains(&perm.object))
            })
            .any(|perm| perm.active_battlefield_rules().any(&predicate))
        {
            return true;
        }
        if evaluated
            .emblem_rules
            .iter()
            .any(|(_, ability)| predicate(ability))
        {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            self.active_temporary_static(active, evaluated)
                .is_some_and(&predicate)
        })
    }

    /// Remove all counters of `kind` from `player` and emit `PlayerCounterChanged` when positive.
    pub(in crate::effects) fn remove_all_player_counters(
        &mut self,
        player: SeatId,
        kind: crate::effects::CounterKind,
        cause: EventCause,
        append: &mut crate::occurrence::RulesJournal,
    ) -> Result<(), EffectError> {
        if kind.is_permanent() || !self.window.participants().contains(&player) {
            return Ok(());
        }
        let prev = self.player_counters_of_kind(player, kind);
        if !prev.is_positive() {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        match kind {
            crate::effects::CounterKind::Poison => {
                self.set_poison_counters(player, 0.into());
            }
            crate::effects::CounterKind::Experience => {
                self.characteristics.experience.remove(&player);
            }
            other => {
                if let Some(map) = self.characteristics.player_counters.get_mut(&other) {
                    map.remove(&player);
                }
            }
        }
        self.emit_from(cause, &before, None, append, |_, _, _| {
            Ok(vec![RulesOccurrence::PlayerCounterChanged {
                player,
                kind,
                before: prev,
                after: 0.into(),
            }])
        })
    }

    /// Return true when an active static or temporary rule turns blank planar die rolls
    /// into `{CHAOS}` rolls (Planechase: Chaotic Aether).
    pub(crate) fn has_planar_die_blank_is_chaos(
        &self,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> bool {
        self.has_planar_die_modifier(evaluated, |ability| {
            matches!(
                ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::PlanarDieBlankIsChaos,
                    ..
                }
            )
        })
    }

    /// Return true when an active static or temporary rule turns planeswalk rolls of the
    /// planar die into `{CHAOS}` instead (Planechase: Fixed Point in Time).
    pub(crate) fn has_planar_die_planeswalk_is_chaos(
        &self,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> bool {
        self.has_planar_die_modifier(evaluated, |ability| {
            matches!(
                ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::PlanarDiePlaneswalkIsChaos,
                    ..
                }
            )
        })
    }

    #[inline(never)]
    fn execute_mutate_player_wave5_r3(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        controller: SeatId,
        seats: Vec<SeatId>,
        op: &PlayerMutation,
    ) -> Result<StepOutcome, EffectError> {
        match op {
            PlayerMutation::SetGameWinnerWinsMatch => {
                self.match_winner_on_game_win = true;
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::RemoveOtherCommanders { keep } => {
                let keep_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    keep,
                    self.resolution_cursor(),
                )?;
                let keep_cards: BTreeSet<crate::object_identity::CardId> = keep_ids
                    .iter()
                    .filter_map(|id| self.window.cards().get(*id).and_then(|c| c.card_id()))
                    .collect();
                let owned_by_seats: BTreeSet<crate::object_identity::CardId> = self
                    .window
                    .cards()
                    .iter()
                    .filter(|c| seats.contains(&c.owner()))
                    .filter_map(|c| c.card_id())
                    .collect();
                self.commanders
                    .retain(|cid, _| !owned_by_seats.contains(cid) || keep_cards.contains(cid));
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::RedistributeExiledByPriorController { exiled_binding } => {
                let (mut exiled_ids, snaps) = self
                    .resolution_cursor()
                    .map(|cur| {
                        (
                            cur.env.objects(*exiled_binding).to_vec(),
                            cur.env.snapshots(*exiled_binding).to_vec(),
                        )
                    })
                    .unwrap_or_default();
                let mut counts_by_seat: BTreeMap<SeatId, usize> = BTreeMap::new();
                for snap in &snaps {
                    *counts_by_seat.entry(snap.controller).or_insert(0) += 1;
                }
                if counts_by_seat.is_empty() {
                    for &id in &exiled_ids {
                        if let Some(card) = self.window.cards().get(id) {
                            *counts_by_seat.entry(card.owner()).or_insert(0) += 1;
                        }
                    }
                }
                let mut salt = 0u64;
                for i in (1..exiled_ids.len()).rev() {
                    salt = salt.wrapping_add(1);
                    let mut z = self
                        .revision
                        .wrapping_add(
                            self.characteristics
                                .current_turn_number
                                .wrapping_mul(0x9E37_79B9_7F4A_7C15),
                        )
                        .wrapping_add(salt.wrapping_mul(0xD6E8_FEB8_6659_FD93));
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                    z ^= z >> 31;
                    let j = (z as usize) % (i + 1);
                    exiled_ids.swap(i, j);
                }
                let mut to_move = Vec::new();
                let mut cursor_idx = 0usize;
                for (seat, cnt) in counts_by_seat {
                    for _ in 0..cnt {
                        if let Some(&id) = exiled_ids.get(cursor_idx) {
                            cursor_idx += 1;
                            if self.window.cards().get(id).is_some() {
                                to_move.push((
                                    id,
                                    crate::object_identity::ObjectDestination::Battlefield {
                                        controller: seat,
                                    },
                                ));
                            }
                        }
                    }
                }
                if !to_move.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_move)?;
                    let entered: Vec<ObjectId> = movements
                        .iter()
                        .filter(|mv| {
                            mv.before.zone() != ObjectZone::Battlefield
                                && mv.after.zone() == ObjectZone::Battlefield
                        })
                        .map(|mv| mv.after.id())
                        .collect();
                    if !entered.is_empty() {
                        self.characteristics
                            .register_battlefield_entries(&entered)?;
                    }
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        crate::occurrence::ZoneReason::HandToBattlefield,
                        ctx.append,
                    )?;
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::RevealRandomFromZoneUntil {
                zone,
                until_filter,
                bind_found,
            } => {
                let candidates = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    &crate::toolbox::ObjectQuery::ZoneScan {
                        zone: (**zone).clone(),
                        filter: Box::new(crate::program::ObjectFilter::any()),
                        slice: crate::toolbox::QuerySlice::All,
                    },
                    self.resolution_cursor(),
                )?;
                let mut shuffled = candidates;
                for i in (1..shuffled.len()).rev() {
                    let mut z = self
                        .revision
                        .wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    z ^= z >> 31;
                    let j = (z as usize) % (i + 1);
                    shuffled.swap(i, j);
                }
                let evaluated = self.evaluated_characteristics()?;
                let src_id = match entry.kind() {
                    StackKind::CardSpell(id) => Some(*id),
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                let found = shuffled.into_iter().find(|&id| {
                    evaluated.get(id).is_some_and(|view| {
                        self.matches_object_filter(
                            **until_filter,
                            view,
                            controller,
                            src_id,
                            &BTreeSet::new(),
                            &evaluated,
                        )
                    })
                });
                if let Some(cur) = self.resolution_cursor_mut() {
                    if let Some(fid) = found {
                        cur.env
                            .bind(*bind_found, crate::toolbox::ExecValue::Objects(vec![fid]));
                        cur.results.last_action_succeeded = true;
                    } else {
                        cur.env
                            .bind(*bind_found, crate::toolbox::ExecValue::Objects(Vec::new()));
                        cur.results.last_action_succeeded = false;
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::ShuffleObjectsFaceDown {
                objects,
                bind_shuffled,
            } => {
                let mut ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    objects,
                    self.resolution_cursor(),
                )?;
                for &id in &ids {
                    if let Some(card) = self.window.cards().get(id)
                        && card.zone() == ObjectZone::Battlefield
                        && card.face_down().is_none()
                    {
                        self.window
                            .set_orientation(id, Some(crate::face_down::FaceDownKind::Morph))?;
                    }
                }
                for i in (1..ids.len()).rev() {
                    let mut z = self
                        .revision
                        .wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    z ^= z >> 31;
                    let j = (z as usize) % (i + 1);
                    ids.swap(i, j);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env
                        .bind(*bind_shuffled, crate::toolbox::ExecValue::Objects(ids));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::UpdateCounterTrack {
                counter_type,
                steps,
                set_position,
                reset_all,
            } => {
                let src_id = match entry.kind() {
                    StackKind::CardSpell(id) => Some(*id),
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                let Some(src_id) = src_id else {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                let target_seats: Vec<SeatId> = if *reset_all {
                    self.window.participants().to_vec()
                } else {
                    seats.clone()
                };
                let before = self.rules_snapshot(None)?;
                let mut occs = Vec::new();
                for seat in target_seats {
                    let key = crate::toolbox::StateTrackKey::Player(
                        seat,
                        format!("counter_track:{src_id:?}:{counter_type}"),
                    );
                    let prev_val = match self.state_tracks.get(&key) {
                        Some(crate::toolbox::StateTrackValue::Int(v)) => {
                            v.to_usize().unwrap_or(0) as i64
                        }
                        _ => 0,
                    };
                    let next_val = if let Some(pos) = set_position {
                        pos.parse::<i64>().unwrap_or(0)
                    } else {
                        prev_val.saturating_add(i64::from(*steps))
                    };
                    self.state_tracks.set(
                        key,
                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(next_val)),
                    );
                    occs.push(RulesOccurrence::CounterTrackMoved {
                        source: src_id,
                        player: Some(seat),
                        counter_type: counter_type.clone(),
                        from_position: Some(prev_val.to_string()),
                        to_position: Some(next_val.to_string()),
                    });
                }
                if !occs.is_empty() {
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(occs),
                    )?;
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::CopySagaChapter {
                source_object,
                chapter,
            } => {
                let target_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    source_object,
                    self.resolution_cursor(),
                )?;
                if let Some(&tid) = target_ids.first()
                    && let Some(prog) = self.copiable_program(tid).cloned()
                {
                    let matching_trig = prog.triggered.iter().find(|t| {
                        t.condition.event.any_leaf(&mut |ev| {
                            matches!(
                                ev,
                                crate::program::TriggerEvent::CountersChanged {
                                    kind: crate::program::CounterTriggerKind::SagaChapter(ch),
                                    ..
                                } if *ch == *chapter
                            )
                        })
                    });
                    if let Some(trig) = matching_trig {
                        let new_ctrl = seats.first().copied().unwrap_or(controller);
                        let snapshot = self.rules_snapshot(None)?;
                        if let Some(appearance) = snapshot.view().appearance(tid) {
                            let body = trig.body.clone();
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
                                        controller: new_ctrl,
                                        body: Box::new(body.clone()),
                                        chosen_x: None,
                                        subject: None,
                                        related_player: None,
                                    }])
                                },
                            )?;
                        }
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::DeleteFirstLetterOfName => {
                for &seat in &seats {
                    let count = self
                        .characteristics
                        .ext
                        .player_deleted_first_letter_counts
                        .entry(seat)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::SplitLibrary { count } => {
                let piles = usize::from((*count).max(1));
                for &seat in &seats {
                    let mut lib_ids: Vec<ObjectId> = self.window.cards().library(seat).to_vec();
                    // Shuffle the library deterministically BEFORE dealing into `count` piles.
                    for i in (1..lib_ids.len()).rev() {
                        let j = ((seat.0 as usize).wrapping_add(i).wrapping_add(index)) % (i + 1);
                        lib_ids.swap(i, j);
                    }
                    let mut dealt: Vec<Vec<ObjectId>> = vec![Vec::new(); piles];
                    for (idx, oid) in lib_ids.into_iter().enumerate() {
                        dealt[idx % piles].push(oid);
                    }
                    self.characteristics.ext.split_libraries.insert(seat, dealt);
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::MergeLibraries => {
                let cause = EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                };
                for &seat in &seats {
                    self.characteristics.ext.split_libraries.remove(&seat);
                    if !self.window.cards().library(seat).is_empty() {
                        self.pending_post_resolution_shuffles
                            .push_back((seat, cause.clone()));
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::AdjustLastDieRoll { delta } => {
                if let Some(cur_val) = self.characteristics.ext.last_die_roll_result.as_mut() {
                    let next = i32::from(*cur_val) + i32::from(*delta);
                    *cur_val = u16::try_from(next.max(0)).unwrap_or(0);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    if let Some(last) = cur.results.last_die_rolls.last_mut() {
                        let next = i32::from(*last) + i32::from(*delta);
                        *last = u16::try_from(next.max(0)).unwrap_or(0);
                    }
                    if let Some(val) = cur.results.last_die_roll.as_mut() {
                        *val = val.plus(&RulesInteger::from(i64::from(*delta)));
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::GrantCastCopyOfNamedCard {
                card_name_binding,
                duration,
                any_type_mana,
            } => {
                let chosen_name = self
                    .resolution_cursor()
                    .and_then(|c| c.env.card_name(*card_name_binding))
                    .map(str::to_owned);
                let mut granted_ids = Vec::new();
                if let Some(name) = chosen_name {
                    let program_opt = self
                        .conjure_overrides
                        .get(&name)
                        .or_else(|| self.conjure_catalog.get(&name).map(std::sync::Arc::as_ref))
                        .cloned()
                        .or_else(|| {
                            self.programs
                                .values()
                                .find(|p| p.names.iter().any(|n| n.as_str() == name))
                                .cloned()
                        });
                    if let Some(program) = program_opt {
                        let is_daybound = program.nightbound_back.is_some();
                        for &seat in &seats {
                            let play_duration = match duration {
                                crate::characteristics::ResolvedDuration::UntilEndOfTurn => {
                                    crate::effects::CardPlayDuration::ThroughTurn
                                }
                                crate::characteristics::ResolvedDuration::UntilControllerNextEndStep
                                | crate::characteristics::ResolvedDuration::UntilPlayerNextEndStep {
                                    ..
                                } => crate::effects::CardPlayDuration::UntilNextEndStep(seat),
                                _ => crate::effects::CardPlayDuration::WhileInZone,
                            };
                            let max_prog_id = self.programs.keys().next_back().map_or(0, |c| c.0);
                            let max_obj_id = self.window.cards().max_card_id().map_or(0, |c| c.0);
                            let card_id = max_prog_id
                                .max(max_obj_id)
                                .checked_add(1)
                                .map(crate::object_identity::CardId)
                                .ok_or(EffectError::InconsistentProgram)?;
                            std::sync::Arc::make_mut(&mut self.programs)
                                .insert(card_id, program.clone());
                            let created = self.window.conjure_card(
                                card_id,
                                seat,
                                crate::object_identity::ObjectDestination::Exile,
                                is_daybound,
                            )?;
                            let new_id = created.id();
                            self.grant_card_play_permission(crate::effects::CardPlayPermission {
                                zone: crate::effects::CardPlayZone::Exile,
                                object: new_id,
                                player: seat,
                                duration: play_duration,
                                any_color: *any_type_mana,
                                any_type: *any_type_mana,
                                free: false,
                                cast_only: true,
                                one_shot_group: None,
                                alt_cost: None,
                                exile_if_would_go_to_graveyard: false,
                                cost_reduction: None,
                            });
                            granted_ids.push(new_id);
                        }
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_moved_objects = granted_ids.clone();
                    cur.results.last_action_succeeded = !granted_ids.is_empty();
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            _ => unreachable!("dispatched only for wave5 round3/4 PlayerMutation variants"),
        }
    }

    #[inline(never)]
    fn execute_mutate_player_wave5_r4_b(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        controller: SeatId,
        seats: Vec<SeatId>,
        op: &PlayerMutation,
    ) -> Result<StepOutcome, EffectError> {
        let source_id = match entry.kind() {
            StackKind::CardSpell(id) => Some(*id),
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            _ => None,
        };
        match op {
            PlayerMutation::SwitchStepWithOpponent {
                step,
                while_source_on_battlefield,
            } => {
                if let Some(src_id) = source_id {
                    for opp in seats {
                        if opp != controller {
                            self.characteristics.ext.step_swaps.push(
                                crate::characteristics::StepSwapEntry {
                                    source: src_id,
                                    step: *step,
                                    player_a: controller,
                                    player_b: opp,
                                    while_source_on_battlefield: *while_source_on_battlefield,
                                },
                            );
                        }
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::HandBecomesProgram => {
                for seat in seats {
                    self.characteristics.ext.program_hands.insert(seat);
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::PlaceInProgram { object } => {
                let ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    object,
                    self.resolution_cursor(),
                )?;
                let mut to_move = Vec::new();
                for id in ids {
                    if let Some(card) = self.window.cards().get(id)
                        && !matches!(card.zone(), ObjectZone::Hand(_))
                    {
                        to_move.push((id, crate::object_identity::ObjectDestination::Hand));
                    }
                }
                if !to_move.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_move)?;
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        crate::occurrence::ZoneReason::LookTopToHand,
                        ctx.append,
                    )?;
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::TransformOwnedOffBattlefieldCards {
                replacement,
                until_end_of_turn,
            } => {
                for seat in seats {
                    self.characteristics.ext.off_battlefield_transforms.push(
                        crate::characteristics::OffBattlefieldCardTransform {
                            owner: seat,
                            replacement: std::sync::Arc::clone(replacement),
                            until_end_of_turn: *until_end_of_turn,
                        },
                    );
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::ShuffleWhammyDeck => {
                let basic_lands = [
                    ("Plains", crate::land::LandType::Plains),
                    ("Island", crate::land::LandType::Island),
                    ("Swamp", crate::land::LandType::Swamp),
                    ("Mountain", crate::land::LandType::Mountain),
                    ("Forest", crate::land::LandType::Forest),
                ];
                for seat in seats {
                    let needs_init = self
                        .characteristics
                        .ext
                        .whammy_decks
                        .get(&seat)
                        .is_none_or(|d| d.len() != 5);
                    if needs_init {
                        let mut deck = Vec::with_capacity(5);
                        for (name, subtype) in basic_lands {
                            let max_prog_id = self.programs.keys().next_back().map_or(0, |c| c.0);
                            let max_obj_id = self.window.cards().max_card_id().map_or(0, |c| c.0);
                            let card_id = max_prog_id
                                .max(max_obj_id)
                                .checked_add(1)
                                .map(crate::object_identity::CardId)
                                .ok_or(EffectError::InconsistentProgram)?;
                            let mut prog = crate::program::Program::land(
                                BTreeSet::from([subtype]),
                                Vec::new(),
                            );
                            prog.supertypes.insert(crate::program::Supertype::Basic);
                            if let Ok(en) =
                                spellwake_contracts::names::EnglishCardName::new(name.to_string())
                            {
                                prog.names = spellwake_contracts::names::ObjectNames::single(en);
                            }
                            std::sync::Arc::make_mut(&mut self.programs).insert(card_id, prog);
                            let obj = self.window.conjure_card(
                                card_id,
                                seat,
                                crate::object_identity::ObjectDestination::OutsideTheGame,
                                false,
                            )?;
                            deck.push(obj.id());
                        }
                        self.characteristics.ext.whammy_decks.insert(seat, deck);
                    }
                    if let Some(deck) = self.characteristics.ext.whammy_decks.get_mut(&seat) {
                        for i in (1..deck.len()).rev() {
                            let mut z = self
                                .revision
                                .wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                            z ^= z >> 31;
                            let j = (z as usize) % (i + 1);
                            deck.swap(i, j);
                        }
                    }
                    self.characteristics
                        .ext
                        .whammy_reveal_cursor
                        .insert(seat, 0);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_moved_objects.clear();
                    cur.results.last_action_count = Some(RulesInteger::from(0));
                    cur.results.last_action_succeeded = true;
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::RevealNextWhammyCard { stop_filter } => {
                let mut can_continue = false;
                if let Some(&seat) = seats.first() {
                    let cursor = self
                        .characteristics
                        .ext
                        .whammy_reveal_cursor
                        .get(&seat)
                        .copied()
                        .unwrap_or(0);
                    let card_and_len = self
                        .characteristics
                        .ext
                        .whammy_decks
                        .get(&seat)
                        .and_then(|deck| deck.get(cursor).copied().map(|id| (id, deck.len())));
                    if let Some((revealed_id, deck_len)) = card_and_len {
                        self.characteristics
                            .ext
                            .whammy_reveal_cursor
                            .insert(seat, cursor + 1);
                        let evaluated = self.evaluated_characteristics()?;
                        let matched_stop = evaluated.get(revealed_id).is_some_and(|obj| {
                            self.matches_object_filter(
                                **stop_filter,
                                obj,
                                controller,
                                source_id,
                                &BTreeSet::new(),
                                &evaluated,
                            )
                        });
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_moved_objects.push(revealed_id);
                            cur.results.last_action_count = Some(RulesInteger::from_usize(
                                cur.results.last_moved_objects.len(),
                            ));
                            can_continue = !matched_stop && (cursor + 1) < deck_len;
                            cur.results.last_action_succeeded = can_continue;
                        }
                    } else if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_action_succeeded = false;
                    }
                }
                let _ = can_continue;
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            PlayerMutation::ExileFromLibraryBottomUntil { filter, count } => {
                let mut matched_exiled: Vec<ObjectId> = Vec::new();
                let mut all_exiled: Vec<ObjectId> = Vec::new();
                for seat in seats {
                    let mut found: u32 = 0;
                    while found < *count {
                        let Some(bottom_id) = self.window.cards().library(seat).last().copied()
                        else {
                            break;
                        };
                        let evaluated = self.evaluated_characteristics()?;
                        let is_match = evaluated.get(bottom_id).is_some_and(|obj| {
                            self.matches_object_filter(
                                **filter,
                                obj,
                                controller,
                                source_id,
                                &BTreeSet::new(),
                                &evaluated,
                            )
                        });
                        let before = self.rules_snapshot(None)?;
                        let movements = self.move_zone_op_batch(&[(
                            bottom_id,
                            crate::object_identity::ObjectDestination::Exile,
                        )])?;
                        self.emit_zone_op_moves(
                            entry,
                            index,
                            &before,
                            &movements,
                            crate::occurrence::ZoneReason::ExiledByEffect,
                            ctx.append,
                        )?;
                        if let Some(m) = movements.first() {
                            let new_id = m.after.id();
                            all_exiled.push(new_id);
                            if is_match {
                                found += 1;
                                matched_exiled.push(new_id);
                                if let Some(src_id) = source_id {
                                    self.characteristics
                                        .linked_exiles
                                        .entry(src_id)
                                        .or_default()
                                        .push(new_id);
                                }
                            }
                        }
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_moved_objects = matched_exiled.clone();
                    cur.results.last_action_count =
                        Some(RulesInteger::from_usize(matched_exiled.len()));
                    cur.results.last_action_succeeded = !all_exiled.is_empty();
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            _ => unreachable!("dispatched only for wave5 round4 batch b PlayerMutation variants"),
        }
    }

    /// Build the canonical CR 702.174 token creation for a token-producing `GiftKind`,
    /// targeting `ResolvingPlayer::GiftRecipient`.
    fn build_gift_token_creation(
        &self,
        kind: crate::program::GiftKind,
    ) -> Option<crate::token::TokenCreation> {
        use crate::{
            activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
            characteristics::Color,
            mana::{ManaAbility, ManaAbilityId, ManaCost, ManaOutput, ManaSacrificeCost},
            program::{
                ArtifactSubtype, BodyTarget, ExecutableBody, GiftKind, Instruction, Program,
                ResolvingPlayer, ValueExpr,
            },
            token::{TokenCreation, TokenDefinition, TokenName, TokenRecipients, TokenSubtype},
            toolbox::{AdjustLifeSpec, PlayerSelector},
        };
        let vocabulary = self.creature_vocabulary();
        let (def, name, enters_tapped) = match kind {
            GiftKind::Treasure => {
                let mut p = Program::artifact(None, vec![]);
                p.artifact_subtypes.insert(ArtifactSubtype::Treasure);
                p.effect_defined_colors = Some(BTreeSet::new());
                p.mana.push(ManaAbility {
                    id: ManaAbilityId(1),
                    output: ManaOutput::ChooseColor {
                        amount: 1.into(),
                        colors: ManaOutput::all_colors(),
                    }
                    .sacrifice(ManaSacrificeCost::Source { tap: true }),
                });
                (
                    p,
                    TokenName::Default {
                        ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Treasure)],
                    },
                    false,
                )
            }
            GiftKind::Food => {
                let mut p = Program::artifact(
                    None,
                    vec![ActivatedAbility {
                        id: ActivatedAbilityId(1),
                        mana_cost: ManaCost::generic(2.into()),
                        source_cost: SourceCost::TapSacrifice,
                        body: ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                ValueExpr::Literal(3.into()),
                            )))],
                        ),
                    }],
                );
                p.artifact_subtypes.insert(ArtifactSubtype::Food);
                p.effect_defined_colors = Some(BTreeSet::new());
                (
                    p,
                    TokenName::Default {
                        ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Food)],
                    },
                    false,
                )
            }
            GiftKind::Fish | GiftKind::TappedFish => {
                let id = vocabulary.resolve_label("Fish")?;
                let mut p = Program::creature(None, 1.into(), 1.into(), BTreeSet::from([id]));
                p.effect_defined_colors = Some(BTreeSet::from([Color::Blue]));
                (
                    p,
                    TokenName::Default {
                        ordered_subtypes: vec![TokenSubtype::Creature(id)],
                    },
                    matches!(kind, GiftKind::TappedFish),
                )
            }
            GiftKind::Octopus => {
                let id = vocabulary.resolve_label("Octopus")?;
                let mut p = Program::creature(None, 8.into(), 8.into(), BTreeSet::from([id]));
                p.effect_defined_colors = Some(BTreeSet::from([Color::Blue]));
                (
                    p,
                    TokenName::Default {
                        ordered_subtypes: vec![TokenSubtype::Creature(id)],
                    },
                    false,
                )
            }
            GiftKind::Card | GiftKind::ExtraTurn | GiftKind::Monarchy => return None,
        };
        let td = TokenDefinition::new(def, name, vocabulary).ok()?;
        let mut creation = TokenCreation::one(td);
        creation.enters_tapped = enters_tapped;
        creation.recipients = TokenRecipients::Player(ResolvingPlayer::GiftRecipient);
        Some(creation)
    }
}
