//! Heterogeneous multi-target announcement, stack capture, CR 608.2b re-check, and `ExecEnv` binding.

use super::*;
use crate::program::{
    AffectedPlayers, MultiTargetSpec, ObjectFilter, ObjectFilterFlags, PlayerTargetFilter,
    SingleTargetKind, TargetBound, TargetChooser, TargetRelationConstraint, TargetSlotRelation,
};
use crate::stack_window::StackEntry;
use crate::targets::{TargetAssessment, TargetLegality, TargetSlotDomain};
use crate::toolbox::{BindingId, ExecEnv, ExecValue};
use std::collections::{BTreeMap, BTreeSet};

/// One expanded target clause produced from a [`MultiTargetSpec`] slot (expanding `per_player`
/// into one clause per matching seat in APNAP order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExpandedSlotClause {
    pub(super) clause_id: TargetClauseId,
    pub(super) spec_slot_index: u8,
    pub(super) kind: SingleTargetKind,
    pub(super) min: usize,
    pub(super) max: usize,
    pub(super) bind_to: BindingId,
    pub(super) relations: Vec<TargetSlotRelation>,
    pub(super) seat_scope: Option<SeatId>,
    pub(super) chooser: Option<TargetChooser>,
}

fn object_filter_has_at_random(filter: ObjectFilter) -> bool {
    let has_flag =
        |clause: &crate::program::ObjectClause| clause.flags.contains(ObjectFilterFlags::AT_RANDOM);
    match filter {
        ObjectFilter::Clause(c) => has_flag(&c),
        ObjectFilter::Either(a, b) => has_flag(&a) || has_flag(&b),
        ObjectFilter::AnyOf { clauses, len } => {
            clauses[..usize::from(len).min(4)].iter().any(has_flag)
        }
    }
}

fn single_target_kind_is_at_random(kind: SingleTargetKind) -> bool {
    match kind {
        SingleTargetKind::Object { filter, .. } => object_filter_has_at_random(filter),
        SingleTargetKind::PermanentOrPlayer { permanent, .. } => {
            object_filter_has_at_random(permanent)
        }
        SingleTargetKind::SpellOrPermanent { spell, permanent } => {
            object_filter_has_at_random(spell.object) || object_filter_has_at_random(permanent)
        }
        SingleTargetKind::Spell { filter, .. } => object_filter_has_at_random(filter.object),
        _ => false,
    }
}

pub(super) fn extract_related_player_from_causes(
    causes: &crate::occurrence::TriggerCauseSet,
) -> Option<SeatId> {
    use crate::occurrence::TriggerRelated;
    for member in causes.members() {
        if let Some(seat) = member.related_player {
            return Some(seat);
        }
        match &member.related {
            TriggerRelated::CardDrawn { player, .. }
            | TriggerRelated::PlayerLost(player)
            | TriggerRelated::SubtypeCombatDamage { player, .. }
            | TriggerRelated::DamageToOpponent { player, .. }
            | TriggerRelated::CombatDamageToPlayer { player, .. }
            | TriggerRelated::Discard { player, .. } => return Some(*player),
            TriggerRelated::SpellCast(occ) => return Some(occ.controller()),
            TriggerRelated::LifeChanged(lc) => return Some(lc.player),
            _ => {}
        }
    }
    None
}

fn has_distinct_card_type_assignment(type_sets: &[BTreeSet<CardType>]) -> bool {
    fn dfs(idx: usize, sets: &[BTreeSet<CardType>], used: &mut BTreeSet<CardType>) -> bool {
        if idx == sets.len() {
            return true;
        }
        for &ct in &sets[idx] {
            if used.insert(ct) {
                if dfs(idx + 1, sets, used) {
                    return true;
                }
                used.remove(&ct);
            }
        }
        false
    }
    let mut used = BTreeSet::new();
    dfs(0, type_sets, &mut used)
}

/// Announcement-time LKI captured for each chosen multi-target so CR 608.2b relation checks
/// (e.g. `SameControllerAsSlot`, `DifferentControllerFromSlot`, `SharesCardTypeWithSlot`) can
/// evaluate against an earlier slot's LKI if that target left play before resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SlotTargetLki {
    pub(super) zone: Option<ObjectZone>,
    pub(super) controller: Option<SeatId>,
    pub(super) owner: Option<SeatId>,
    pub(super) card_types: BTreeSet<CardType>,
}

/// Validated announcement result for a [`MultiTargetSpec`], ready for `TargetPlan::capture`
/// and `InstructionPayload` storage.
pub(super) struct CapturedMultiTargets {
    pub(super) clauses: Vec<TargetClause>,
    pub(super) choices: Vec<TargetChoice>,
    pub(super) slot_bindings: Vec<(TargetClauseId, BindingId)>,
    pub(super) slot_clauses: Vec<ExpandedSlotClause>,
    pub(super) slot_target_lki: BTreeMap<TargetId, SlotTargetLki>,
    pub(super) target_division: BTreeMap<TargetId, u16>,
    pub(super) target_controllers: BTreeMap<TargetId, SeatId>,
    pub(super) selected_at_random: bool,
}

impl EffectWindow {
    fn apnap_affected_seats(
        &self,
        actor: SeatId,
        affected: AffectedPlayers,
    ) -> Result<Vec<SeatId>, EffectError> {
        let apnap: Vec<SeatId> = self.window.apnap_players()?.collect();
        Ok(match affected {
            AffectedPlayers::BoundSlot(_) => Vec::new(),
            AffectedPlayers::EachPlayer => apnap,
            AffectedPlayers::EachOtherPlayer => apnap.into_iter().filter(|&s| s != actor).collect(),
            AffectedPlayers::YourTeam => apnap
                .into_iter()
                .filter(|&s| crate::variants::are_teammates(&self.seat_teams, actor, s))
                .collect(),
            AffectedPlayers::StonedPlayers => apnap
                .into_iter()
                .filter(|&s| self.is_player_stoned(s))
                .collect(),
            AffectedPlayers::EachOpponent => {
                let opponents: BTreeSet<SeatId> = self.opponents_of(actor)?.into_iter().collect();
                apnap
                    .into_iter()
                    .filter(|s| opponents.contains(s))
                    .collect()
            }
            AffectedPlayers::OpponentsOf(role) => {
                let resolved: BTreeSet<SeatId> = self
                    .eval_player_selector_at(
                        actor,
                        None,
                        &crate::toolbox::PlayerSelector::Resolving(role),
                        None,
                    )?
                    .into_iter()
                    .collect();
                let mut opps = BTreeSet::new();
                for base in resolved {
                    for opp in self.opponents_of(base)? {
                        opps.insert(opp);
                    }
                }
                apnap.into_iter().filter(|s| opps.contains(s)).collect()
            }
            AffectedPlayers::EachPlayerExcept(role) => {
                let resolved: BTreeSet<SeatId> = self
                    .eval_player_selector_at(
                        actor,
                        None,
                        &crate::toolbox::PlayerSelector::Resolving(role),
                        None,
                    )?
                    .into_iter()
                    .collect();
                apnap
                    .into_iter()
                    .filter(|s| !resolved.contains(s))
                    .collect()
            }
            AffectedPlayers::One(crate::program::ResolvingPlayer::Controller) => vec![actor],
            AffectedPlayers::One(role) => {
                let resolved: BTreeSet<SeatId> = self
                    .eval_player_selector_at(
                        actor,
                        None,
                        &crate::toolbox::PlayerSelector::Resolving(role),
                        None,
                    )?
                    .into_iter()
                    .collect();
                apnap.into_iter().filter(|s| resolved.contains(s)).collect()
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_target_bound(
        &self,
        bound: &TargetBound,
        actor: SeatId,
        source_id: Option<ObjectId>,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        trigger_causes: Option<(
            &crate::occurrence::TriggerCauseSet,
            Option<&crate::occurrence::SupportedAppearance>,
        )>,
        is_min: bool,
    ) -> Result<usize, EffectError> {
        Ok(match bound {
            TargetBound::Fixed(n) => usize::from(*n),
            TargetBound::ChosenX => chosen_x.and_then(RulesInteger::to_usize).unwrap_or(0),
            TargetBound::KickerCount { base } => usize::from(*base).saturating_add(kicker_count),
            TargetBound::Dynamic(expr) => {
                let val = self.eval_announcement_value_expr(
                    expr,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?;
                val.max(0.into()).to_usize().unwrap_or(0)
            }
            TargetBound::AnyNumber | TargetBound::ChosenY | TargetBound::ChosenZ => {
                if is_min {
                    0
                } else {
                    usize::from(u16::MAX)
                }
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn eval_announcement_value_expr(
        &self,
        expr: &crate::program::ValueExpr,
        actor: SeatId,
        source_id: Option<ObjectId>,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        trigger_causes: Option<(
            &crate::occurrence::TriggerCauseSet,
            Option<&crate::occurrence::SupportedAppearance>,
        )>,
    ) -> Result<RulesInteger, EffectError> {
        use crate::program::{CounterSubjectRef, EventValueKind, ValueExpr, ValueZone};
        match expr {
            ValueExpr::Literal(n) => Ok(n.clone()),
            ValueExpr::EventValue(EventValueKind::ChosenX) => {
                Ok(chosen_x.cloned().unwrap_or_else(|| 0.into()))
            }
            ValueExpr::EventValue(EventValueKind::TriggerEventCount) => Ok(trigger_causes
                .map_or_else(
                    || 0.into(),
                    |(c, _)| {
                        c.members()
                            .iter()
                            .fold(RulesInteger::from(0), |acc, member| {
                                acc.plus(&member.event_count())
                            })
                    },
                )),
            ValueExpr::Count {
                zone: ValueZone::TriggerSubjects,
                filter,
                ..
            } => {
                let Some((causes, source_appearance)) = trigger_causes else {
                    return Ok(0.into());
                };
                let evaluated = self.evaluated_characteristics()?;
                let count = self.count_matching_trigger_subjects(
                    causes,
                    source_appearance,
                    **filter,
                    actor,
                    source_id,
                    &evaluated,
                );
                Ok(RulesInteger::from(i64::try_from(count).unwrap_or(i64::MAX)))
            }
            ValueExpr::CounterCount {
                subject:
                    CounterSubjectRef::AbilitySource
                    | CounterSubjectRef::GrantingSource
                    | CounterSubjectRef::TriggerSource
                    | CounterSubjectRef::TriggerSubject,
                kind,
            } => Ok(source_id.map_or_else(
                || 0.into(),
                |id| match kind {
                    Some(k) => self.characteristics.permanent_counter_count(id, *k),
                    None => self.characteristics.total_permanent_counters(id),
                },
            )),
            ValueExpr::EventValue(EventValueKind::KickerCount(idx)) => {
                let fallback = if *idx == 0 && kicker_counts.is_empty() {
                    kicker_count
                } else {
                    0
                };
                let count = kicker_counts.get(idx).copied().unwrap_or(fallback);
                Ok(RulesInteger::from(i64::try_from(count).unwrap_or(i64::MAX)))
            }
            ValueExpr::Add(a, b) => Ok(self
                .eval_announcement_value_expr(
                    a,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?
                .plus(&self.eval_announcement_value_expr(
                    b,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?)),
            ValueExpr::Sub(a, b) => Ok(self
                .eval_announcement_value_expr(
                    a,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?
                .minus(&self.eval_announcement_value_expr(
                    b,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?)),
            ValueExpr::Mul(a, b) => Ok(self
                .eval_announcement_value_expr(
                    a,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?
                .times(&self.eval_announcement_value_expr(
                    b,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?)),
            ValueExpr::Conditional {
                left,
                comparison,
                right,
                then_value,
                else_value,
            } => {
                let lhs = self.eval_announcement_value_expr(
                    left,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?;
                let rhs = self.eval_announcement_value_expr(
                    right,
                    actor,
                    source_id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?;
                let cond = comparison.evaluate(&lhs, &rhs);
                if cond {
                    self.eval_announcement_value_expr(
                        then_value,
                        actor,
                        source_id,
                        chosen_x,
                        kicker_count,
                        kicker_counts,
                        trigger_causes,
                    )
                } else {
                    self.eval_announcement_value_expr(
                        else_value,
                        actor,
                        source_id,
                        chosen_x,
                        kicker_count,
                        kicker_counts,
                        trigger_causes,
                    )
                }
            }
            _ => self.resolve_value_expr_with_source(actor, expr, None, source_id),
        }
    }

    /// Expand a [`MultiTargetSpec`] into concrete [`ExpandedSlotClause`]s (expanding `per_player`
    /// into one clause per matching seat in APNAP order).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn expand_multi_target_clauses(
        &self,
        spec: &MultiTargetSpec,
        actor: SeatId,
        source_id: Option<ObjectId>,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        trigger_causes: Option<(
            &crate::occurrence::TriggerCauseSet,
            Option<&crate::occurrence::SupportedAppearance>,
        )>,
    ) -> Result<Vec<ExpandedSlotClause>, EffectError> {
        let mut clauses = Vec::new();
        let mut next_clause_id: u32 = 0;
        for (slot_idx, slot) in spec.slots.iter().enumerate() {
            let spec_slot_index =
                u8::try_from(slot_idx).map_err(|_| EffectError::InconsistentProgram)?;
            let min = self.eval_target_bound(
                &slot.min,
                actor,
                source_id,
                chosen_x,
                kicker_count,
                kicker_counts,
                trigger_causes,
                true,
            )?;
            let effective_max_bound = if kicker_count > 0 {
                slot.kicker_widened_max.as_ref().unwrap_or(&slot.max)
            } else {
                &slot.max
            };
            let max = self.eval_target_bound(
                effective_max_bound,
                actor,
                source_id,
                chosen_x,
                kicker_count,
                kicker_counts,
                trigger_causes,
                false,
            )?;
            let mut effective_kind = if kicker_count > 0 {
                slot.kicker_widened_kind
                    .as_deref()
                    .copied()
                    .unwrap_or(slot.kind)
            } else {
                slot.kind
            };
            if let Some(x_val) = chosen_x {
                let x_u32 = x_val.to_usize().unwrap_or(0).min(u32::MAX as usize) as u32;
                let x_u16 = x_u32.min(u16::MAX as u32) as u16;
                let bind_filter = |f: ObjectFilter| {
                    f.bind_mana_value_at_most_x(x_u32)
                        .bind_power_at_most_x(x_u16)
                };
                effective_kind = match effective_kind {
                    SingleTargetKind::Object { zone, filter } => SingleTargetKind::Object {
                        zone,
                        filter: bind_filter(filter),
                    },
                    SingleTargetKind::PermanentOrPlayer {
                        permanent,
                        opponents_only,
                    } => SingleTargetKind::PermanentOrPlayer {
                        permanent: bind_filter(permanent),
                        opponents_only,
                    },
                    SingleTargetKind::Spell {
                        mut filter,
                        include_abilities,
                    } => {
                        filter.object = bind_filter(filter.object);
                        SingleTargetKind::Spell {
                            filter,
                            include_abilities,
                        }
                    }
                    SingleTargetKind::SpellOrPermanent {
                        mut spell,
                        permanent,
                    } => {
                        spell.object = bind_filter(spell.object);
                        SingleTargetKind::SpellOrPermanent {
                            spell,
                            permanent: bind_filter(permanent),
                        }
                    }
                    other => other,
                };
            }
            if let Some(affected) = slot.per_player {
                for seat in self.apnap_affected_seats(actor, affected)? {
                    if let Some(ref cond) = slot.per_player_condition {
                        let cursor = super::ResolutionCursor::for_loop_player(seat);
                        if !self.eval_condition_expr_at(actor, None, cond, Some(&cursor))? {
                            continue;
                        }
                    }
                    clauses.push(ExpandedSlotClause {
                        clause_id: TargetClauseId(next_clause_id),
                        spec_slot_index,
                        kind: effective_kind,
                        min,
                        max,
                        bind_to: slot.bind_to,
                        relations: slot.relations.clone(),
                        seat_scope: Some(seat),
                        chooser: slot.chooser,
                    });
                    next_clause_id = next_clause_id
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                }
            } else {
                clauses.push(ExpandedSlotClause {
                    clause_id: TargetClauseId(next_clause_id),
                    spec_slot_index,
                    kind: effective_kind,
                    min,
                    max,
                    bind_to: slot.bind_to,
                    relations: slot.relations.clone(),
                    seat_scope: None,
                    chooser: slot.chooser,
                });
                next_clause_id = next_clause_id
                    .checked_add(1)
                    .ok_or(EffectError::InconsistentProgram)?;
            }
        }
        Ok(clauses)
    }

    fn target_matches_seat_scope(
        &self,
        kind: SingleTargetKind,
        target: TargetRef,
        seat_scope: Option<SeatId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let Some(seat) = seat_scope else {
            return true;
        };
        match target {
            TargetRef::Object(id) => match kind {
                SingleTargetKind::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    ..
                }
                | SingleTargetKind::AnyTarget(_)
                | SingleTargetKind::SpellOrPermanent { .. }
                | SingleTargetKind::PermanentOrPlayer { .. } => {
                    evaluated.get(id).and_then(|v| v.controller) == Some(seat)
                }
                _ => self
                    .window
                    .cards()
                    .get(id)
                    .is_some_and(|card| card.owner() == seat),
            },
            TargetRef::Player(p) => p == seat,
            TargetRef::Stack(entry_id) => self
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == entry_id)
                .is_some_and(|entry| entry.controller() == seat),
        }
    }

    fn target_controller_live(
        &self,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<SeatId> {
        match target {
            TargetRef::Object(id) => evaluated
                .get(id)
                .and_then(|v| v.controller)
                .or_else(|| self.window.cards().get(id).map(GameObject::owner)),
            TargetRef::Player(seat) => Some(seat),
            TargetRef::Stack(entry_id) => self
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == entry_id)
                .map(StackEntry::controller),
        }
    }

    fn target_owner_live(&self, target: TargetRef) -> Option<SeatId> {
        match target {
            TargetRef::Object(id) => self.window.cards().get(id).map(GameObject::owner),
            TargetRef::Player(seat) => Some(seat),
            TargetRef::Stack(entry_id) => self
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == entry_id)
                .map(StackEntry::controller),
        }
    }

    fn target_card_types_live(
        &self,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> BTreeSet<CardType> {
        match target {
            TargetRef::Object(id) => evaluated
                .get(id)
                .map(|v| v.current_types.clone())
                .unwrap_or_default(),
            TargetRef::Stack(entry_id) => {
                if let Some(entry) = self.window.entries().iter().find(|e| e.id() == entry_id) {
                    match entry.kind() {
                        StackKind::CardSpell(obj_id) => evaluated
                            .get(*obj_id)
                            .map(|v| v.current_types.clone())
                            .unwrap_or_default(),
                        StackKind::SpellCopy { .. } => self
                            .stack_copiable_card_types(entry_id)
                            .cloned()
                            .unwrap_or_default(),
                        _ => BTreeSet::new(),
                    }
                } else {
                    BTreeSet::new()
                }
            }
            TargetRef::Player(_) => BTreeSet::new(),
        }
    }

    fn capture_slot_target_lki(
        &self,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> SlotTargetLki {
        let zone = match target {
            TargetRef::Object(id) => self.window.cards().get(id).map(GameObject::zone),
            _ => None,
        };
        SlotTargetLki {
            zone,
            controller: self.target_controller_live(target, evaluated),
            owner: self.target_owner_live(target),
            card_types: self.target_card_types_live(target, evaluated),
        }
    }

    fn target_left_captured_zone(&self, target: TargetRef, lki: Option<&SlotTargetLki>) -> bool {
        match target {
            TargetRef::Object(id) => {
                let current_zone = self.window.cards().get(id).map(GameObject::zone);
                match (current_zone, lki.and_then(|snap| snap.zone)) {
                    (Some(cur), Some(orig)) => cur != orig,
                    (None, _) => true,
                    _ => false,
                }
            }
            TargetRef::Stack(entry_id) => !self
                .window
                .entries()
                .iter()
                .any(|entry| entry.id() == entry_id),
            TargetRef::Player(seat) => !self.window.participants().contains(&seat),
        }
    }

    fn target_controller_with_lki(
        &self,
        tid: Option<TargetId>,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
        lki_map: Option<&BTreeMap<TargetId, SlotTargetLki>>,
    ) -> Option<SeatId> {
        let snap = tid.and_then(|id| lki_map.and_then(|m| m.get(&id)));
        if self.target_left_captured_zone(target, snap) {
            snap.and_then(|s| s.controller)
        } else {
            self.target_controller_live(target, evaluated)
        }
    }

    fn target_card_types_with_lki(
        &self,
        tid: Option<TargetId>,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
        lki_map: Option<&BTreeMap<TargetId, SlotTargetLki>>,
    ) -> BTreeSet<CardType> {
        let snap = tid.and_then(|id| lki_map.and_then(|m| m.get(&id)));
        if self.target_left_captured_zone(target, snap) {
            snap.map(|s| s.card_types.clone()).unwrap_or_default()
        } else {
            self.target_card_types_live(target, evaluated)
        }
    }

    fn target_satisfies_relation(
        &self,
        relation: TargetSlotRelation,
        candidate: TargetRef,
        earlier_slot_targets: &[(Option<TargetId>, TargetRef)],
        evaluated: &EvaluatedCharacteristics,
        lki_map: Option<&BTreeMap<TargetId, SlotTargetLki>>,
    ) -> bool {
        match relation {
            TargetSlotRelation::DistinctFromSlot(_) => !earlier_slot_targets
                .iter()
                .any(|&(_, prev)| prev == candidate),
            TargetSlotRelation::SameControllerAsSlot(_) => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let Some(cand_ctrl) = self.target_controller_live(candidate, evaluated) else {
                    return false;
                };
                earlier_slot_targets.iter().all(|&(tid, prev)| {
                    self.target_controller_with_lki(tid, prev, evaluated, lki_map)
                        == Some(cand_ctrl)
                })
            }
            TargetSlotRelation::OwnedByPlayerSlot(_) => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let Some(owner) = self.target_owner_live(candidate) else {
                    return false;
                };
                earlier_slot_targets
                    .iter()
                    .any(|&(_, prev)| prev == TargetRef::Player(owner))
            }
            TargetSlotRelation::OwnedByControllerOfSlot(_) => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let Some(owner) = self.target_owner_live(candidate) else {
                    return false;
                };
                earlier_slot_targets.iter().all(|&(tid, prev)| {
                    self.target_controller_with_lki(tid, prev, evaluated, lki_map) == Some(owner)
                })
            }
            TargetSlotRelation::DifferentControllerFromSlot(_) => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let Some(cand_ctrl) = self.target_controller_live(candidate, evaluated) else {
                    return false;
                };
                earlier_slot_targets.iter().all(|&(tid, prev)| {
                    self.target_controller_with_lki(tid, prev, evaluated, lki_map)
                        .is_some_and(|other| other != cand_ctrl)
                })
            }
            TargetSlotRelation::SharesCardTypeWithSlot(_) => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let cand_types = self.target_card_types_live(candidate, evaluated);
                if cand_types.is_empty() {
                    return false;
                }
                earlier_slot_targets.iter().all(|&(tid, prev)| {
                    let prev_types = self.target_card_types_with_lki(tid, prev, evaluated, lki_map);
                    !cand_types.is_disjoint(&prev_types)
                })
            }
            TargetSlotRelation::BlockedBySlotThisTurn(_) => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let TargetRef::Object(cand_id) = candidate else {
                    return false;
                };
                earlier_slot_targets.iter().all(|&(_, prev)| {
                    let TargetRef::Object(blocker_id) = prev else {
                        return false;
                    };
                    self.characteristics
                        .was_blocked_by_this_turn(cand_id, blocker_id)
                        || self.combat.as_ref().is_some_and(|combat| {
                            combat
                                .blocker(blocker_id)
                                .is_some_and(|b| b.attackers().contains(&cand_id))
                        })
                })
            }
            TargetSlotRelation::ControlledByPlayerDamagedBySlotThisCombat {
                combat_only, ..
            } => {
                if earlier_slot_targets.is_empty() {
                    return true;
                }
                let Some(cand_ctrl) = self.target_controller_live(candidate, evaluated) else {
                    return false;
                };
                earlier_slot_targets.iter().all(|&(_, prev)| {
                    let TargetRef::Object(dealer) = prev else {
                        return false;
                    };
                    self.characteristics
                        .players_damaged_by_this_combat(dealer, combat_only)
                        .is_some_and(|players| players.contains(&cand_ctrl))
                })
            }
        }
    }

    fn active_trigger_related_player(&self, trigger_entry: Option<StackEntryId>) -> Option<SeatId> {
        if let Some(eid) = trigger_entry
            && let Some(trigger) = self
                .execution_bindings(eid)
                .and_then(|b| b.trigger.as_ref())
            && let Some(seat) = extract_related_player_from_causes(&trigger.causes)
        {
            return Some(seat);
        }
        if let Ok(Some(placement)) = self.pending_trigger_placement()
            && let Some(waiting) = self.triggers.waiting().get(&placement.instance)
            && let Some(seat) = extract_related_player_from_causes(&waiting.causes)
        {
            return Some(seat);
        }
        if let Some(resolving) = self.window.resolving()
            && let Some(trigger) = self
                .execution_bindings(resolving.id())
                .and_then(|b| b.trigger.as_ref())
            && let Some(seat) = extract_related_player_from_causes(&trigger.causes)
        {
            return Some(seat);
        }
        None
    }

    fn resolve_slot_chooser(
        &self,
        chooser: TargetChooser,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        trigger_entry: Option<StackEntryId>,
        prior_slot_target: Option<TargetRef>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Option<SeatId>, EffectError> {
        match chooser {
            TargetChooser::Opponent => Ok(self
                .apnap_affected_seats(actor, AffectedPlayers::EachOpponent)?
                .into_iter()
                .next()),
            TargetChooser::RelatedPlayer => Ok(source_ctx
                .related_player
                .or_else(|| self.active_trigger_related_player(trigger_entry))),
            TargetChooser::ControllerOfSlot(_) => match prior_slot_target {
                Some(TargetRef::Player(seat)) => Ok(Some(seat)),
                Some(TargetRef::Object(id)) => Ok(evaluated
                    .get(id)
                    .and_then(|v| v.controller)
                    .or_else(|| self.window.cards().get(id).map(GameObject::owner))),
                Some(TargetRef::Stack(entry_id)) => Ok(self
                    .window
                    .entries()
                    .iter()
                    .find(|e| e.id() == entry_id)
                    .map(StackEntry::controller)),
                None => Ok(None),
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn legal_multi_target_slot_kind(
        &self,
        kind: SingleTargetKind,
        target: TargetRef,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        trigger_entry: Option<StackEntryId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if !self.target_within_range_of_influence(actor, target, evaluated) {
            return false;
        }
        if let SingleTargetKind::PlayerFiltered(filter) = kind {
            let TargetRef::Player(seat) = target else {
                return false;
            };
            if !self.window.participants().contains(&seat) {
                return false;
            }
            return match filter {
                PlayerTargetFilter::DeploymentTeammate => {
                    self.emperor.as_ref().is_some_and(|emp| {
                        emp.can_deploy_creature(self.window.participants(), actor, seat)
                    })
                }
                PlayerTargetFilter::ExcludeTriggerController => seat != actor,
                PlayerTargetFilter::OpponentsOnly => {
                    !crate::variants::are_teammates(&self.seat_teams, actor, seat)
                        && self
                            .opponents_of(actor)
                            .is_ok_and(|ops| ops.contains(&seat))
                }
                PlayerTargetFilter::OpponentWhoseTurnItIs => {
                    self.is_active_seat(seat)
                        && !crate::variants::are_teammates(&self.seat_teams, actor, seat)
                        && self
                            .opponents_of(actor)
                            .is_ok_and(|ops| ops.contains(&seat))
                }
                PlayerTargetFilter::LostLifeThisTurn => self
                    .characteristics
                    .life_lost_this_turn
                    .get(&seat)
                    .is_some_and(RulesInteger::is_positive),
                PlayerTargetFilter::ExcludeSourceOwner => source_ctx
                    .id
                    .and_then(|src| self.window.cards().get(src))
                    .is_some_and(|card| card.owner() != seat),
                PlayerTargetFilter::ExcludeSourceController => source_ctx
                    .id
                    .and_then(|src| self.window.cards().get(src))
                    .and_then(GameObject::controller)
                    .is_some_and(|ctrl| ctrl != seat),
                PlayerTargetFilter::DealtDamageBySourceThisTurn {
                    combat_only,
                    opponents_only,
                } => {
                    let opp_ok = !opponents_only
                        || self
                            .opponents_of(actor)
                            .is_ok_and(|ops| ops.contains(&seat));
                    opp_ok
                        && source_ctx.id.is_some_and(|src| {
                            if self.range_of_influence.is_some() {
                                self.characteristics.turn_damage_records.iter().any(|rec| {
                                    rec.source == src
                                        && rec.target_player == Some(seat)
                                        && rec.amount > 0
                                        && (!combat_only || rec.combat)
                                        && self.characteristics.turn_damage_record_within_roi(
                                            self.window.participants(),
                                            actor,
                                            rec,
                                            None,
                                        )
                                })
                            } else {
                                self.combat_damaged_players_by_source
                                    .get(&src)
                                    .is_some_and(|damaged| damaged.contains(&seat))
                                    || (!combat_only
                                        && self.characteristics.turn_damage_records.iter().any(
                                            |rec| {
                                                rec.source == src
                                                    && rec.target_player == Some(seat)
                                                    && rec.amount > 0
                                            },
                                        ))
                            }
                        })
                }
                PlayerTargetFilter::DealtDamageBySourcePreviously {
                    combat_only,
                    opponents_only,
                } => {
                    let opp_ok = !opponents_only
                        || (!crate::variants::are_teammates(&self.seat_teams, actor, seat)
                            && self
                                .opponents_of(actor)
                                .is_ok_and(|ops| ops.contains(&seat)));
                    opp_ok
                        && source_ctx.id.is_some_and(|src| {
                            self.characteristics.player_damaged_by_source_previously(
                                src,
                                seat,
                                combat_only,
                            )
                        })
                }
                PlayerTargetFilter::ExcludeRelated => {
                    source_ctx
                        .related_player
                        .or_else(|| self.active_trigger_related_player(trigger_entry))
                        != Some(seat)
                }
                PlayerTargetFilter::MoreLifeThanRelated => {
                    let related = source_ctx
                        .related_player
                        .or_else(|| {
                            source_ctx
                                .related_player
                                .or_else(|| self.active_trigger_related_player(trigger_entry))
                        })
                        .unwrap_or(actor);
                    self.opponents_of(related)
                        .is_ok_and(|ops| ops.contains(&seat))
                        && self
                            .life_total(seat)
                            .zip(self.life_total(related))
                            .is_some_and(|(seat_life, rel_life)| seat_life > rel_life)
                }
                PlayerTargetFilter::MoreLandsThanRelated => {
                    let related = source_ctx
                        .related_player
                        .or_else(|| {
                            source_ctx
                                .related_player
                                .or_else(|| self.active_trigger_related_player(trigger_entry))
                        })
                        .unwrap_or(actor);
                    let count_lands = |player: SeatId| {
                        self.window
                            .cards()
                            .iter()
                            .filter(|obj| {
                                obj.zone() == ObjectZone::Battlefield
                                    && evaluated
                                        .get(obj.id())
                                        .and_then(|v| v.controller)
                                        .or_else(|| obj.controller())
                                        == Some(player)
                                    && evaluated
                                        .get(obj.id())
                                        .is_some_and(|v| v.current_types.contains(&CardType::Land))
                            })
                            .count()
                    };
                    self.opponents_of(related)
                        .is_ok_and(|ops| ops.contains(&seat))
                        && count_lands(seat) > count_lands(related)
                }
                PlayerTargetFilter::MoreCreaturesThanRelated => {
                    let related = source_ctx
                        .related_player
                        .or_else(|| {
                            source_ctx
                                .related_player
                                .or_else(|| self.active_trigger_related_player(trigger_entry))
                        })
                        .unwrap_or(actor);
                    let count_creatures = |player: SeatId| {
                        self.window
                            .cards()
                            .iter()
                            .filter(|obj| {
                                obj.zone() == ObjectZone::Battlefield
                                    && evaluated
                                        .get(obj.id())
                                        .and_then(|v| v.controller)
                                        .or_else(|| obj.controller())
                                        == Some(player)
                                    && evaluated.get(obj.id()).is_some_and(|v| {
                                        v.current_types.contains(&CardType::Creature)
                                    })
                            })
                            .count()
                    };
                    self.opponents_of(related)
                        .is_ok_and(|ops| ops.contains(&seat))
                        && count_creatures(seat) > count_creatures(related)
                }
                PlayerTargetFilter::MoreCardsInHandThanRelated => {
                    let related = source_ctx
                        .related_player
                        .or_else(|| {
                            source_ctx
                                .related_player
                                .or_else(|| self.active_trigger_related_player(trigger_entry))
                        })
                        .unwrap_or(actor);
                    let hand_count = |player: SeatId| {
                        self.window
                            .cards()
                            .iter()
                            .filter(|obj| obj.zone() == ObjectZone::Hand(player))
                            .count()
                    };
                    self.opponents_of(related)
                        .is_ok_and(|ops| ops.contains(&seat))
                        && hand_count(seat) > hand_count(related)
                }
                PlayerTargetFilter::FewerCreaturesInGyThanRelated => {
                    let related = source_ctx
                        .related_player
                        .or_else(|| {
                            source_ctx
                                .related_player
                                .or_else(|| self.active_trigger_related_player(trigger_entry))
                        })
                        .unwrap_or(actor);
                    let gy_creatures = |player: SeatId| {
                        self.window
                            .cards()
                            .iter()
                            .filter(|obj| {
                                obj.zone() == ObjectZone::Graveyard(player)
                                    && evaluated.get(obj.id()).is_some_and(|v| {
                                        v.current_types.contains(&CardType::Creature)
                                    })
                            })
                            .count()
                    };
                    self.opponents_of(related)
                        .is_ok_and(|ops| ops.contains(&seat))
                        && gy_creatures(seat) < gy_creatures(related)
                }
            };
        }
        self.legal_single_target_kind_with_source(kind, target, actor, source_ctx, evaluated)
    }

    fn target_mana_value_live(
        &self,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<RulesInteger> {
        match target {
            TargetRef::Object(id) => evaluated.get(id).map(|v| v.defined.mana_value.clone()),
            TargetRef::Stack(entry_id) => self.entry_spell_mana_value(entry_id),
            TargetRef::Player(_) => None,
        }
    }

    fn target_names_live<'a>(
        &self,
        target: TargetRef,
        evaluated: &'a EvaluatedCharacteristics,
    ) -> Option<&'a spellwake_contracts::names::ObjectNames> {
        match target {
            TargetRef::Object(id) => evaluated.get(id).map(|v| &v.current_names),
            TargetRef::Stack(entry_id) => self
                .window
                .entries()
                .iter()
                .find(|e| e.id() == entry_id)
                .and_then(|entry| match entry.kind() {
                    StackKind::CardSpell(obj_id) => {
                        evaluated.get(*obj_id).map(|v| &v.current_names)
                    }
                    _ => None,
                }),
            TargetRef::Player(_) => None,
        }
    }

    fn target_power_live(
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<RulesInteger> {
        match target {
            TargetRef::Object(id) => evaluated
                .get(id)
                .and_then(|v| v.power_toughness.as_ref())
                .map(|pt| pt.derived.power.clone()),
            _ => None,
        }
    }

    fn targets_satisfy_monotonic_constraints(
        &self,
        constraints: &[TargetRelationConstraint],
        targets: &[TargetRef],
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if targets.is_empty() || constraints.is_empty() {
            return true;
        }
        for constraint in constraints {
            match constraint {
                TargetRelationConstraint::SameController => {
                    let mut common: Option<SeatId> = None;
                    for &t in targets {
                        let Some(ctrl) = self.target_controller_live(t, evaluated) else {
                            return false;
                        };
                        if let Some(prev) = common {
                            if prev != ctrl {
                                return false;
                            }
                        } else {
                            common = Some(ctrl);
                        }
                    }
                }
                TargetRelationConstraint::DifferentControllers => {
                    let mut seen = BTreeSet::new();
                    for &t in targets {
                        let Some(ctrl) = self.target_controller_live(t, evaluated) else {
                            return false;
                        };
                        if !seen.insert(ctrl) {
                            return false;
                        }
                    }
                }
                TargetRelationConstraint::DifferentManaValues => {
                    let mut seen = BTreeSet::new();
                    for &t in targets {
                        let Some(mv) = self.target_mana_value_live(t, evaluated) else {
                            return false;
                        };
                        if !seen.insert(mv) {
                            return false;
                        }
                    }
                }
                TargetRelationConstraint::DifferentCardTypes => {
                    let type_sets: Vec<BTreeSet<CardType>> = targets
                        .iter()
                        .map(|&t| self.target_card_types_live(t, evaluated))
                        .collect();
                    if type_sets.iter().any(BTreeSet::is_empty)
                        || !has_distinct_card_type_assignment(&type_sets)
                    {
                        return false;
                    }
                }
                TargetRelationConstraint::SharedCardType => {
                    let mut iter = targets
                        .iter()
                        .map(|&t| self.target_card_types_live(t, evaluated));
                    if let Some(mut shared) = iter.next() {
                        for next in iter {
                            shared.retain(|ct| next.contains(ct));
                            if shared.is_empty() {
                                return false;
                            }
                        }
                        if shared.is_empty() {
                            return false;
                        }
                    }
                }
                TargetRelationConstraint::DifferentNames => {
                    let mut seen_names: Vec<&spellwake_contracts::names::ObjectNames> = Vec::new();
                    for &t in targets {
                        let Some(names) = self.target_names_live(t, evaluated) else {
                            return false;
                        };
                        if seen_names
                            .iter()
                            .any(|prev| self.name_rules.shares_name(prev, names))
                        {
                            return false;
                        }
                        seen_names.push(names);
                    }
                }
                TargetRelationConstraint::NoSharedCreatureType => {
                    let mut seen_subtypes: Vec<
                        &std::collections::BTreeSet<
                            spellwake_contracts::creature_types::CreatureTypeId,
                        >,
                    > = Vec::new();
                    for &t in targets {
                        let TargetRef::Object(oid) = t else {
                            return false;
                        };
                        let Some(proj) = evaluated.get(oid) else {
                            return false;
                        };
                        if seen_subtypes.iter().any(|prev| {
                            prev.iter()
                                .any(|st| proj.current_creature_subtypes.contains(st))
                        }) {
                            return false;
                        }
                        seen_subtypes.push(&proj.current_creature_subtypes);
                    }
                }
                TargetRelationConstraint::MaxTotalPower(_)
                | TargetRelationConstraint::MinTotalPower(_) => {}
            }
        }
        true
    }

    fn targets_satisfy_constraints(
        &self,
        constraints: &[TargetRelationConstraint],
        targets: &[TargetRef],
        actor: SeatId,
        chosen_x: Option<&RulesInteger>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<bool, EffectError> {
        if constraints.is_empty() {
            return Ok(true);
        }
        if !self.targets_satisfy_monotonic_constraints(constraints, targets, evaluated) {
            return Ok(false);
        }
        for constraint in constraints {
            match constraint {
                TargetRelationConstraint::MaxTotalPower(expr) => {
                    let limit = self.eval_announcement_value_expr(
                        expr,
                        actor,
                        None,
                        chosen_x,
                        0,
                        &BTreeMap::new(),
                        None,
                    )?;
                    let mut total: RulesInteger = 0.into();
                    for &t in targets {
                        if let Some(power) = Self::target_power_live(t, evaluated) {
                            total = total.plus(&power);
                        }
                    }
                    if total > limit {
                        return Ok(false);
                    }
                }
                TargetRelationConstraint::MinTotalPower(expr) => {
                    let limit = self.eval_announcement_value_expr(
                        expr,
                        actor,
                        None,
                        chosen_x,
                        0,
                        &BTreeMap::new(),
                        None,
                    )?;
                    let mut total: RulesInteger = 0.into();
                    for &t in targets {
                        if let Some(power) = Self::target_power_live(t, evaluated) {
                            total = total.plus(&power);
                        }
                    }
                    if total < limit {
                        return Ok(false);
                    }
                }
                TargetRelationConstraint::SameController
                | TargetRelationConstraint::DifferentControllers
                | TargetRelationConstraint::DifferentManaValues
                | TargetRelationConstraint::DifferentCardTypes
                | TargetRelationConstraint::SharedCardType
                | TargetRelationConstraint::DifferentNames
                | TargetRelationConstraint::NoSharedCreatureType => {}
            }
        }
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_single_target_candidates(
        &self,
        kind: SingleTargetKind,
        seat_scope: Option<SeatId>,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Vec<TargetRef> {
        let mut out = Vec::new();
        let mut check = |cand: TargetRef| {
            if let Some(excluded) = excluding_stack_entry
                && cand == TargetRef::Stack(excluded)
            {
                return;
            }
            if self.protected_target_in_window(cand, protection, evaluated) {
                return;
            }
            if !self.target_matches_seat_scope(kind, cand, seat_scope, evaluated) {
                return;
            }
            if self.legal_multi_target_slot_kind(
                kind,
                cand,
                actor,
                source_ctx,
                excluding_stack_entry,
                evaluated,
            ) {
                out.push(cand);
            }
        };
        match kind {
            SingleTargetKind::Player { .. } | SingleTargetKind::PlayerFiltered(_) => {
                for &seat in self.window.participants() {
                    check(TargetRef::Player(seat));
                }
            }
            SingleTargetKind::Object { .. } => {
                for card in self.window.cards().iter() {
                    if card.zone() != ObjectZone::Stack {
                        check(TargetRef::Object(card.id()));
                    }
                }
            }
            SingleTargetKind::AnyTarget(_) => {
                for &seat in self.window.participants() {
                    check(TargetRef::Player(seat));
                }
                for card in self.window.cards().iter() {
                    if card.zone() == ObjectZone::Battlefield {
                        check(TargetRef::Object(card.id()));
                    }
                }
            }
            SingleTargetKind::Spell { .. } | SingleTargetKind::StackEntry(_) => {
                for entry in self.window.entries() {
                    check(TargetRef::Stack(entry.id()));
                }
            }
            SingleTargetKind::PermanentOrPlayer {
                permanent,
                opponents_only,
            } => {
                let player_kind = SingleTargetKind::Player { opponents_only };
                for &seat in self.window.participants() {
                    let cand = TargetRef::Player(seat);
                    if !self.protected_target_in_window(cand, protection, evaluated)
                        && self.target_matches_seat_scope(kind, cand, seat_scope, evaluated)
                        && self.legal_single_target_kind_with_source(
                            player_kind,
                            cand,
                            actor,
                            source_ctx,
                            evaluated,
                        )
                    {
                        out.push(cand);
                    }
                }
                let permanent_kind = SingleTargetKind::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    filter: permanent,
                };
                for card in self.window.cards().iter() {
                    if card.zone() == ObjectZone::Battlefield {
                        let cand = TargetRef::Object(card.id());
                        if !self.protected_target_in_window(cand, protection, evaluated)
                            && self.target_matches_seat_scope(kind, cand, seat_scope, evaluated)
                            && self.legal_single_target_kind_with_source(
                                permanent_kind,
                                cand,
                                actor,
                                source_ctx,
                                evaluated,
                            )
                        {
                            out.push(cand);
                        }
                    }
                }
            }
            SingleTargetKind::SpellOrPermanent { .. } => {
                for entry in self.window.entries() {
                    check(TargetRef::Stack(entry.id()));
                }
                for card in self.window.cards().iter() {
                    if card.zone() == ObjectZone::Battlefield {
                        check(TargetRef::Object(card.id()));
                    }
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn has_legal_multi_target_assignment(
        &self,
        clauses: &[ExpandedSlotClause],
        candidates_per_clause: &[Vec<TargetRef>],
        constraints: &[TargetRelationConstraint],
        actor: SeatId,
        chosen_x: Option<&RulesInteger>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<bool, EffectError> {
        const MAX_DFS_NODES: usize = 4096;

        #[allow(clippy::too_many_arguments)]
        fn dfs(
            win: &EffectWindow,
            clauses: &[ExpandedSlotClause],
            cands: &[Vec<TargetRef>],
            constraints: &[TargetRelationConstraint],
            actor: SeatId,
            chosen_x: Option<&RulesInteger>,
            evaluated: &EvaluatedCharacteristics,
            clause_idx: usize,
            chosen_by_spec_slot: &mut BTreeMap<u8, Vec<(Option<TargetId>, TargetRef)>>,
            all_chosen: &mut Vec<TargetRef>,
            budget: &mut usize,
        ) -> Result<bool, EffectError> {
            if *budget == 0 {
                return Ok(true);
            }
            *budget -= 1;
            if clause_idx == clauses.len() {
                return win.targets_satisfy_constraints(
                    constraints,
                    all_chosen,
                    actor,
                    chosen_x,
                    evaluated,
                );
            }
            let clause = &clauses[clause_idx];
            let has_constraints = !constraints.is_empty();
            let has_min_power = constraints
                .iter()
                .any(|c| matches!(c, TargetRelationConstraint::MinTotalPower(_)));

            if clause.min == 0 && !has_min_power {
                if dfs(
                    win,
                    clauses,
                    cands,
                    constraints,
                    actor,
                    chosen_x,
                    evaluated,
                    clause_idx + 1,
                    chosen_by_spec_slot,
                    all_chosen,
                    budget,
                )? {
                    return Ok(true);
                }
                if !has_constraints {
                    return Ok(false);
                }
            }

            let eligible: Vec<TargetRef> = cands[clause_idx]
                .iter()
                .copied()
                .filter(|&cand| {
                    clause.relations.iter().all(|&rel| {
                        let earlier = chosen_by_spec_slot
                            .get(&rel.referenced_slot())
                            .map_or(&[][..], Vec::as_slice);
                        win.target_satisfies_relation(rel, cand, earlier, evaluated, None)
                    })
                })
                .collect();
            if eligible.len() < clause.min {
                return Ok(false);
            }

            let referenced_later = clauses[clause_idx + 1..].iter().any(|later| {
                later
                    .relations
                    .iter()
                    .any(|rel| rel.referenced_slot() == clause.spec_slot_index)
            });

            if !referenced_later && !has_constraints {
                return dfs(
                    win,
                    clauses,
                    cands,
                    constraints,
                    actor,
                    chosen_x,
                    evaluated,
                    clause_idx + 1,
                    chosen_by_spec_slot,
                    all_chosen,
                    budget,
                );
            }

            #[allow(clippy::too_many_arguments)]
            fn pick_combo(
                win: &EffectWindow,
                clauses: &[ExpandedSlotClause],
                cands: &[Vec<TargetRef>],
                constraints: &[TargetRelationConstraint],
                actor: SeatId,
                chosen_x: Option<&RulesInteger>,
                evaluated: &EvaluatedCharacteristics,
                clause_idx: usize,
                eligible: &[TargetRef],
                start_i: usize,
                remaining: usize,
                chosen_by_spec_slot: &mut BTreeMap<u8, Vec<(Option<TargetId>, TargetRef)>>,
                all_chosen: &mut Vec<TargetRef>,
                budget: &mut usize,
            ) -> Result<bool, EffectError> {
                if *budget == 0 {
                    return Ok(true);
                }
                if remaining == 0 {
                    return dfs(
                        win,
                        clauses,
                        cands,
                        constraints,
                        actor,
                        chosen_x,
                        evaluated,
                        clause_idx + 1,
                        chosen_by_spec_slot,
                        all_chosen,
                        budget,
                    );
                }
                if eligible.len().saturating_sub(start_i) < remaining {
                    return Ok(false);
                }
                let spec_slot_index = clauses[clause_idx].spec_slot_index;
                for i in start_i..=(eligible.len() - remaining) {
                    let pick = eligible[i];
                    all_chosen.push(pick);
                    let monotonic_ok = win.targets_satisfy_monotonic_constraints(
                        constraints,
                        all_chosen,
                        evaluated,
                    );
                    if monotonic_ok {
                        chosen_by_spec_slot
                            .entry(spec_slot_index)
                            .or_default()
                            .push((None, pick));
                        let ok = pick_combo(
                            win,
                            clauses,
                            cands,
                            constraints,
                            actor,
                            chosen_x,
                            evaluated,
                            clause_idx,
                            eligible,
                            i + 1,
                            remaining - 1,
                            chosen_by_spec_slot,
                            all_chosen,
                            budget,
                        )?;
                        if let Some(vec) = chosen_by_spec_slot.get_mut(&spec_slot_index) {
                            vec.pop();
                        }
                        if ok {
                            all_chosen.pop();
                            return Ok(true);
                        }
                    }
                    all_chosen.pop();
                }
                Ok(false)
            }

            let min_k = clause.min;
            let max_k = if has_min_power {
                clause.max.min(eligible.len())
            } else {
                min_k
            };
            for k in min_k..=max_k {
                if pick_combo(
                    win,
                    clauses,
                    cands,
                    constraints,
                    actor,
                    chosen_x,
                    evaluated,
                    clause_idx,
                    &eligible,
                    0,
                    k,
                    chosen_by_spec_slot,
                    all_chosen,
                    budget,
                )? {
                    return Ok(true);
                }
            }
            Ok(false)
        }

        let mut chosen_by_spec_slot = BTreeMap::new();
        let mut all_chosen = Vec::new();
        let mut budget = MAX_DFS_NODES;
        dfs(
            self,
            clauses,
            candidates_per_clause,
            constraints,
            actor,
            chosen_x,
            evaluated,
            0,
            &mut chosen_by_spec_slot,
            &mut all_chosen,
            &mut budget,
        )
    }

    /// Compute announcement-time [`TargetSlotDomain`]s for every expanded slot of `spec`.
    /// Returns `Ok(None)` if no legal target assignment exists (CR 601.2c / 603.3d).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn multi_target_slot_domains(
        &self,
        spec: &MultiTargetSpec,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Result<Option<Vec<TargetSlotDomain>>, EffectError> {
        self.multi_target_slot_domains_with_causes(
            spec,
            actor,
            source_ctx,
            protection,
            chosen_x,
            kicker_count,
            kicker_counts,
            None,
            evaluated,
            excluding_stack_entry,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn multi_target_slot_domains_with_causes(
        &self,
        spec: &MultiTargetSpec,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        trigger_causes: Option<(
            &crate::occurrence::TriggerCauseSet,
            Option<&crate::occurrence::SupportedAppearance>,
        )>,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Result<Option<Vec<TargetSlotDomain>>, EffectError> {
        let clauses = self.expand_multi_target_clauses(
            spec,
            actor,
            source_ctx.id,
            chosen_x,
            kicker_count,
            kicker_counts,
            trigger_causes,
        )?;
        let division_total = if let Some((div_slot, expr)) = &spec.division_slot {
            let total = self
                .eval_announcement_value_expr(
                    expr,
                    actor,
                    source_ctx.id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?
                .max(0.into())
                .to_usize()
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(u16::MAX);
            Some((*div_slot, total))
        } else {
            None
        };
        let mut candidates_per_clause: Vec<Vec<TargetRef>> = Vec::with_capacity(clauses.len());
        let mut resolved_choosers = Vec::with_capacity(clauses.len());
        for clause in &clauses {
            let prior_target = match clause.chooser {
                Some(TargetChooser::ControllerOfSlot(ref_slot)) => clauses
                    .iter()
                    .enumerate()
                    .find(|(_, c)| c.spec_slot_index == ref_slot)
                    .and_then(|(idx, _)| candidates_per_clause.get(idx))
                    .and_then(|cands| cands.first().copied()),
                _ => None,
            };
            let chooser_seat = match clause.chooser {
                Some(chooser) => self.resolve_slot_chooser(
                    chooser,
                    actor,
                    source_ctx,
                    excluding_stack_entry,
                    prior_target,
                    evaluated,
                )?,
                None => None,
            };
            if clause.chooser.is_some() && chooser_seat.is_none() && clause.min > 0 {
                return Ok(None);
            }
            resolved_choosers.push(chooser_seat);
            let cands = self.collect_single_target_candidates(
                clause.kind,
                clause.seat_scope,
                actor,
                source_ctx,
                protection,
                evaluated,
                excluding_stack_entry,
            );
            candidates_per_clause.push(cands);
        }
        if !self.has_legal_multi_target_assignment(
            &clauses,
            &candidates_per_clause,
            &spec.constraints,
            actor,
            chosen_x,
            evaluated,
        )? {
            return Ok(None);
        }
        let mut domains = Vec::with_capacity(clauses.len());
        for ((clause, targets), chooser_seat) in clauses
            .into_iter()
            .zip(candidates_per_clause)
            .zip(resolved_choosers)
        {
            let div = division_total
                .filter(|(idx, _)| *idx == clause.spec_slot_index)
                .map(|(_, total)| total);
            let max_cap = div
                .map_or(clause.max, |total| clause.max.min(usize::from(total)))
                .min(targets.len());
            if clause.min > max_cap && clause.min > 0 {
                return Ok(None);
            }
            domains.push(TargetSlotDomain {
                slot_index: clause.spec_slot_index,
                minimum: clause.min,
                maximum: max_cap,
                targets,
                per_player_seat: clause.seat_scope.or(chooser_seat),
                relations: clause.relations,
                division_total: div,
            });
        }
        Ok(Some(domains))
    }

    /// Validate caller-supplied `slot_targets` (and optional `target_division`) against `spec`
    /// and construct [`CapturedMultiTargets`] ready for `TargetPlan::capture` and stack storage.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn validate_and_capture_multi_targets(
        &self,
        spec: &MultiTargetSpec,
        slot_targets: &[Vec<TargetRef>],
        target_division: &[u16],
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Result<CapturedMultiTargets, EffectError> {
        self.validate_and_capture_multi_targets_with_causes(
            spec,
            slot_targets,
            target_division,
            actor,
            source_ctx,
            protection,
            chosen_x,
            kicker_count,
            kicker_counts,
            None,
            evaluated,
            excluding_stack_entry,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn validate_and_capture_multi_targets_with_causes(
        &self,
        spec: &MultiTargetSpec,
        slot_targets: &[Vec<TargetRef>],
        target_division: &[u16],
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        trigger_causes: Option<(
            &crate::occurrence::TriggerCauseSet,
            Option<&crate::occurrence::SupportedAppearance>,
        )>,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Result<CapturedMultiTargets, EffectError> {
        let expanded = self.expand_multi_target_clauses(
            spec,
            actor,
            source_ctx.id,
            chosen_x,
            kicker_count,
            kicker_counts,
            trigger_causes,
        )?;

        // Normalize `slot_targets` to 1 Vec<TargetRef> per expanded clause.
        let per_clause_targets: Vec<Vec<TargetRef>> = if slot_targets.len() == expanded.len() {
            slot_targets.to_vec()
        } else if slot_targets.is_empty()
            && expanded
                .iter()
                .all(|c| c.min == 0 || single_target_kind_is_at_random(c.kind))
        {
            vec![Vec::new(); expanded.len()]
        } else if slot_targets.len() == spec.slots.len()
            && spec.slots.iter().any(|s| s.per_player.is_some())
        {
            let mut out = vec![Vec::new(); expanded.len()];
            for (spec_idx, chosen) in slot_targets.iter().enumerate() {
                let matching_clauses: Vec<usize> = expanded
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| usize::from(c.spec_slot_index) == spec_idx)
                    .map(|(i, _)| i)
                    .collect();
                if matching_clauses.len() == 1 && expanded[matching_clauses[0]].seat_scope.is_none()
                {
                    out[matching_clauses[0]] = chosen.clone();
                } else {
                    for &t in chosen {
                        let Some(&clause_idx) = matching_clauses.iter().find(|&&ci| {
                            self.target_matches_seat_scope(
                                expanded[ci].kind,
                                t,
                                expanded[ci].seat_scope,
                                evaluated,
                            )
                        }) else {
                            return Err(EffectError::IllegalTarget);
                        };
                        out[clause_idx].push(t);
                    }
                }
            }
            out
        } else {
            return Err(EffectError::TargetRequired);
        };

        let mut clauses = Vec::with_capacity(expanded.len());
        let mut choices = Vec::new();
        let mut slot_bindings = Vec::with_capacity(expanded.len());
        let mut slot_target_lki = BTreeMap::new();
        let mut target_controllers = BTreeMap::new();
        let mut chosen_by_spec_slot: BTreeMap<u8, Vec<(Option<TargetId>, TargetRef)>> =
            BTreeMap::new();
        let mut division_choice_ids = Vec::new();
        let mut all_chosen_targets = Vec::new();
        let mut next_target_id: u32 = 0;
        let mut selected_at_random = false;

        for (clause, picked) in expanded.iter().zip(per_clause_targets.iter()) {
            let prior_target = match clause.chooser {
                Some(TargetChooser::ControllerOfSlot(ref_slot)) => chosen_by_spec_slot
                    .get(&ref_slot)
                    .and_then(|v| v.first().map(|(_, t)| *t)),
                _ => None,
            };
            let chooser_seat = match clause.chooser {
                Some(chooser) => self.resolve_slot_chooser(
                    chooser,
                    actor,
                    source_ctx,
                    excluding_stack_entry,
                    prior_target,
                    evaluated,
                )?,
                None => None,
            };
            if clause.chooser.is_some() && chooser_seat.is_none() && clause.min > 0 {
                return Err(EffectError::IllegalTarget);
            }

            let effective_picked: Vec<TargetRef> = if single_target_kind_is_at_random(clause.kind) {
                let want = if picked.is_empty() {
                    clause.min
                } else {
                    if picked.len() > clause.max {
                        return Err(EffectError::IllegalTarget);
                    }
                    picked.len().max(clause.min)
                };
                let mut pool: Vec<TargetRef> = self
                    .collect_single_target_candidates(
                        clause.kind,
                        clause.seat_scope,
                        actor,
                        source_ctx,
                        protection,
                        evaluated,
                        excluding_stack_entry,
                    )
                    .into_iter()
                    .filter(|&cand| {
                        clause.relations.iter().all(|&rel| {
                            let earlier = chosen_by_spec_slot
                                .get(&rel.referenced_slot())
                                .map_or(&[][..], Vec::as_slice);
                            self.target_satisfies_relation(rel, cand, earlier, evaluated, None)
                        })
                    })
                    .collect();
                if pool.len() < clause.min {
                    return Err(EffectError::TargetRequired);
                }
                let want = want.min(pool.len());
                let mut random_picks = Vec::with_capacity(want);
                let mut seed = self.revision
                    ^ u64::from(clause.clause_id.0).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                for _ in 0..want {
                    if pool.is_empty() {
                        break;
                    }
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    let idx = usize::try_from(seed % (pool.len() as u64)).unwrap_or(0);
                    random_picks.push(pool.remove(idx));
                }
                if !random_picks.is_empty() {
                    selected_at_random = true;
                }
                random_picks
            } else {
                picked.clone()
            };

            if !(clause.min..=clause.max).contains(&effective_picked.len()) {
                return Err(if effective_picked.len() < clause.min {
                    EffectError::TargetRequired
                } else {
                    EffectError::IllegalTarget
                });
            }
            let mut seen_in_clause = BTreeSet::new();
            let mut clause_ids = Vec::with_capacity(effective_picked.len());
            let single_graveyard = matches!(
                clause.kind,
                SingleTargetKind::Object {
                    zone: TargetZone::AnyGraveyard {
                        single_graveyard: true,
                        ..
                    },
                    ..
                }
            );
            let mut required_graveyard_owner: Option<SeatId> = None;
            for &cand in &effective_picked {
                if !seen_in_clause.insert(cand) {
                    return Err(EffectError::IllegalTarget);
                }
                if single_graveyard {
                    let Some(ObjectZone::Graveyard(owner)) = (match cand {
                        TargetRef::Object(id) => self.window.cards().get(id).map(GameObject::zone),
                        _ => None,
                    }) else {
                        return Err(EffectError::IllegalTarget);
                    };
                    match required_graveyard_owner {
                        None => required_graveyard_owner = Some(owner),
                        Some(prev) if prev == owner => {}
                        Some(_) => return Err(EffectError::IllegalTarget),
                    }
                }
                if let Some(excluded) = excluding_stack_entry
                    && cand == TargetRef::Stack(excluded)
                {
                    return Err(EffectError::IllegalTarget);
                }
                if self.protected_target_in_window(cand, protection, evaluated)
                    || !self.target_matches_seat_scope(
                        clause.kind,
                        cand,
                        clause.seat_scope,
                        evaluated,
                    )
                    || !self.legal_multi_target_slot_kind(
                        clause.kind,
                        cand,
                        actor,
                        source_ctx,
                        excluding_stack_entry,
                        evaluated,
                    )
                {
                    return Err(EffectError::IllegalTarget);
                }
                for &rel in &clause.relations {
                    let earlier = chosen_by_spec_slot
                        .get(&rel.referenced_slot())
                        .map_or(&[][..], Vec::as_slice);
                    if !self.target_satisfies_relation(rel, cand, earlier, evaluated, None) {
                        return Err(EffectError::IllegalTarget);
                    }
                }
                let id = TargetId(next_target_id);
                next_target_id = next_target_id
                    .checked_add(1)
                    .ok_or(EffectError::InconsistentProgram)?;
                choices.push(TargetChoice {
                    id,
                    clause: clause.clause_id,
                    target: cand,
                });
                slot_target_lki.insert(id, self.capture_slot_target_lki(cand, evaluated));
                if let Some(seat) = clause.seat_scope.or(chooser_seat) {
                    target_controllers.insert(id, seat);
                }
                clause_ids.push((Some(id), cand));
                all_chosen_targets.push(cand);
                if spec
                    .division_slot
                    .as_ref()
                    .is_some_and(|(div_idx, _)| *div_idx == clause.spec_slot_index)
                {
                    division_choice_ids.push(id);
                }
            }
            chosen_by_spec_slot
                .entry(clause.spec_slot_index)
                .or_default()
                .extend(clause_ids);
            clauses.push(TargetClause {
                id: clause.clause_id,
                minimum: clause.min,
                maximum: clause.max,
            });
            slot_bindings.push((clause.clause_id, clause.bind_to));
        }

        if !self.targets_satisfy_constraints(
            &spec.constraints,
            &all_chosen_targets,
            actor,
            chosen_x,
            evaluated,
        )? {
            return Err(EffectError::IllegalTarget);
        }

        let mut division_map = BTreeMap::new();
        if let Some((div_slot_idx, total_expr)) = &spec.division_slot {
            let total_int = self
                .eval_announcement_value_expr(
                    total_expr,
                    actor,
                    source_ctx.id,
                    chosen_x,
                    kicker_count,
                    kicker_counts,
                    trigger_causes,
                )?
                .max(0.into());
            let total = total_int
                .to_usize()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or(EffectError::InvalidCastResource)?;
            let unkicked_single_target = kicker_count == 0
                && division_choice_ids.len() == 1
                && target_division.is_empty()
                && spec
                    .slots
                    .get(usize::from(*div_slot_idx))
                    .is_some_and(|s| s.kicker_widened_max.is_some());
            if division_choice_ids.is_empty() {
                if !target_division.is_empty() {
                    return Err(EffectError::InvalidCastResource);
                }
            } else if unkicked_single_target {
                division_map.insert(division_choice_ids[0], total);
            } else {
                let sum: usize = target_division.iter().map(|&s| usize::from(s)).sum();
                if target_division.len() != division_choice_ids.len()
                    || target_division.contains(&0)
                    || sum != usize::from(total)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                for (tid, &share) in division_choice_ids.into_iter().zip(target_division) {
                    division_map.insert(tid, share);
                }
            }
            // Record explicit 0 shares for non-division slots (e.g. Fiery Justice's slot 1
            // opponent) so `DamageTargetQuery::Divided` / `CounterOp::Distribute` never falls back
            // to assigning damage/counters to targets outside `spec.division_slot`.
            for choice in &choices {
                division_map.entry(choice.id).or_insert(0);
            }
        } else if !target_division.is_empty() {
            return Err(EffectError::InvalidCastResource);
        }

        Ok(CapturedMultiTargets {
            clauses,
            choices,
            slot_bindings,
            slot_clauses: expanded,
            slot_target_lki,
            target_division: division_map,
            target_controllers,
            selected_at_random,
        })
    }

    /// Partition a flat sequence of targets (e.g., from `CastMode.target` / `CastMode.targets`)
    /// into one `Vec<TargetRef>` per expanded clause of `spec`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn partition_flat_multi_targets(
        &self,
        spec: &MultiTargetSpec,
        flat_targets: &[TargetRef],
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        chosen_x: Option<&RulesInteger>,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Result<Vec<Vec<TargetRef>>, EffectError> {
        let expanded = self.expand_multi_target_clauses(
            spec,
            actor,
            source_ctx.id,
            chosen_x,
            kicker_count,
            kicker_counts,
            None,
        )?;
        if expanded.is_empty() {
            if !flat_targets.is_empty() {
                return Err(EffectError::UnexpectedTarget);
            }
            return Ok(Vec::new());
        }
        if expanded.len() == 1 {
            return Ok(vec![flat_targets.to_vec()]);
        }
        if flat_targets.is_empty()
            && expanded
                .iter()
                .all(|c| c.min == 0 || single_target_kind_is_at_random(c.kind))
        {
            return Ok(vec![Vec::new(); expanded.len()]);
        }
        let mut mandatory_after = vec![0usize; expanded.len()];
        let mut optional_after = vec![0usize; expanded.len()];
        let mut mand = 0usize;
        let mut opt = 0usize;
        for (idx, clause) in expanded.iter().enumerate().rev() {
            mandatory_after[idx] = mand;
            optional_after[idx] = opt;
            let clause_min = if single_target_kind_is_at_random(clause.kind) {
                0
            } else {
                clause.min
            };
            mand = mand.saturating_add(clause_min);
            opt = opt.saturating_add(clause.max.saturating_sub(clause_min));
        }
        let mut iter = flat_targets.iter();
        let mut out = Vec::with_capacity(expanded.len());
        let mut chosen_by_spec_slot: BTreeMap<u8, Vec<(Option<TargetId>, TargetRef)>> =
            BTreeMap::new();
        for (idx, clause) in expanded.iter().enumerate() {
            let mut picked = Vec::with_capacity(clause.max.min(8));
            let required_min = if single_target_kind_is_at_random(clause.kind) {
                0
            } else {
                clause.min
            };
            for _ in 0..required_min {
                let &target = iter.next().ok_or(EffectError::TargetRequired)?;
                picked.push(target);
            }
            while picked.len() < clause.max {
                let rem = iter.as_slice();
                if rem.len() <= mandatory_after[idx] {
                    break;
                }
                let candidate = rem[0];
                let fits = !picked.contains(&candidate)
                    && !excluding_stack_entry.is_some_and(|ex| candidate == TargetRef::Stack(ex))
                    && !self.protected_target_in_window(candidate, protection, evaluated)
                    && self.target_matches_seat_scope(
                        clause.kind,
                        candidate,
                        clause.seat_scope,
                        evaluated,
                    )
                    && self.legal_multi_target_slot_kind(
                        clause.kind,
                        candidate,
                        actor,
                        source_ctx,
                        excluding_stack_entry,
                        evaluated,
                    )
                    && clause.relations.iter().all(|&rel| {
                        let earlier = chosen_by_spec_slot
                            .get(&rel.referenced_slot())
                            .map_or(&[][..], Vec::as_slice);
                        self.target_satisfies_relation(rel, candidate, earlier, evaluated, None)
                    });
                if !fits {
                    if rem.len() <= mandatory_after[idx].saturating_add(optional_after[idx]) {
                        break;
                    }
                    return Err(EffectError::IllegalTarget);
                }
                let &target = iter.next().ok_or(EffectError::TargetRequired)?;
                picked.push(target);
            }
            chosen_by_spec_slot
                .entry(clause.spec_slot_index)
                .or_default()
                .extend(picked.iter().map(|&t| (None, t)));
            out.push(picked);
        }
        if iter.next().is_some() {
            return Err(EffectError::UnexpectedTarget);
        }
        Ok(out)
    }

    /// Re-check every `BoundTarget` of a `BodyTarget::MultiTarget` stack entry at resolution start
    /// (CR 608.2b), validating `SingleTargetKind`, `seat_scope`, protection, and `TargetSlotRelation`
    /// (falling back to captured announcement LKI when an earlier slot's target left play).
    pub(super) fn check_multi_target_resolution_legality(
        &self,
        entry: &StackEntry,
        payload: &InstructionPayload,
        current: &EvaluatedCharacteristics,
        source: &protection::ProtectionSource,
    ) -> Result<Vec<TargetCheck>, EffectError> {
        let entry_source = match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            StackKind::CardSpell(id) => Some(*id),
            _ => None,
        };
        let trigger_source_names = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
            .map(|t| &t.source.current_names);
        let source_ctx = TargetSourceContext {
            id: entry_source,
            names: trigger_source_names,
            related_player: None,
        };
        let clause_by_id: BTreeMap<TargetClauseId, &ExpandedSlotClause> = payload
            .slot_clauses
            .iter()
            .map(|c| (c.clause_id, c))
            .collect();

        let mut targets_by_spec_slot: BTreeMap<u8, Vec<(Option<TargetId>, TargetRef)>> =
            BTreeMap::new();
        for bound in entry.targets().targets() {
            let choice = bound.choice();
            if let Some(clause) = clause_by_id.get(&choice.clause) {
                targets_by_spec_slot
                    .entry(clause.spec_slot_index)
                    .or_default()
                    .push((Some(choice.id), choice.target));
            }
        }

        let mut checks = Vec::with_capacity(entry.targets().targets().len());
        for bound in entry.targets().targets() {
            let choice = bound.choice();
            let target = choice.target;
            let Some(clause) = clause_by_id.get(&choice.clause) else {
                // In a modal spell that mixes regular modes with `BodyTarget::MultiTarget` modes,
                // targets from non-multi-target modes are validated via `existing_entry_target_legal`.
                let legal = if !payload.modes.is_empty() {
                    self.existing_entry_target_legal(entry, choice, current, source)?
                } else {
                    false
                };
                checks.push(TargetCheck {
                    target: choice.id,
                    legal,
                });
                continue;
            };
            let mut legal = target != TargetRef::Stack(entry.id())
                && !self.protected_target_in_window(target, source, current)
                && self.target_matches_seat_scope(clause.kind, target, clause.seat_scope, current)
                && self.legal_multi_target_slot_kind(
                    clause.kind,
                    target,
                    entry.controller(),
                    source_ctx,
                    Some(entry.id()),
                    current,
                );
            if legal {
                for &rel in &clause.relations {
                    let earlier = targets_by_spec_slot
                        .get(&rel.referenced_slot())
                        .map_or(&[][..], Vec::as_slice);
                    if !self.target_satisfies_relation(
                        rel,
                        target,
                        earlier,
                        current,
                        Some(&payload.slot_target_lki),
                    ) {
                        legal = false;
                        break;
                    }
                }
            }
            checks.push(TargetCheck {
                target: choice.id,
                legal,
            });
        }
        if let Some(spec) = payload.body.target.multi_target()
            && !spec.constraints.is_empty()
        {
            let legal_targets: Vec<TargetRef> = entry
                .targets()
                .targets()
                .iter()
                .zip(checks.iter())
                .filter(|(_, chk)| chk.legal)
                .map(|(bound, _)| bound.choice().target)
                .collect();
            if !legal_targets.is_empty()
                && !self.targets_satisfy_constraints(
                    &spec.constraints,
                    &legal_targets,
                    entry.controller(),
                    entry.chosen_x(),
                    current,
                )?
            {
                for chk in &mut checks {
                    chk.legal = false;
                }
            }
        }
        for mode in &payload.modes {
            if mode.multi_target_constraints.is_empty() {
                continue;
            }
            let legal_targets: Vec<TargetRef> = entry
                .targets()
                .targets()
                .iter()
                .zip(checks.iter())
                .filter(|(bound, chk)| {
                    chk.legal && mode.multi_target_clauses.contains(&bound.choice().clause)
                })
                .map(|(bound, _)| bound.choice().target)
                .collect();
            if !legal_targets.is_empty()
                && !self.targets_satisfy_constraints(
                    &mode.multi_target_constraints,
                    &legal_targets,
                    entry.controller(),
                    entry.chosen_x(),
                    current,
                )?
            {
                for (bound, chk) in entry.targets().targets().iter().zip(checks.iter_mut()) {
                    if mode.multi_target_clauses.contains(&bound.choice().clause) {
                        chk.legal = false;
                    }
                }
            }
        }
        Ok(checks)
    }

    fn bind_multi_target_slot_set(
        &self,
        entry: &StackEntry,
        slot_specs: &[(BindingId, SingleTargetKind)],
        clauses: &[&ExpandedSlotClause],
        assessment: Option<&TargetAssessment>,
        current: &EvaluatedCharacteristics,
        env: &mut ExecEnv,
    ) {
        let clause_to_binding: BTreeMap<TargetClauseId, BindingId> =
            clauses.iter().map(|c| (c.clause_id, c.bind_to)).collect();
        let mut legal_by_binding: BTreeMap<BindingId, Vec<TargetRef>> = BTreeMap::new();
        for &(bind_to, _) in slot_specs {
            legal_by_binding.entry(bind_to).or_default();
        }
        for bound in entry.targets().targets() {
            let choice = bound.choice();
            let is_legal = assessment.is_none_or(|a| {
                a.get(choice.id)
                    .is_some_and(|row| row.legality == TargetLegality::Legal)
            });
            if !is_legal {
                continue;
            }
            if let Some(&bind_to) = clause_to_binding.get(&choice.clause) {
                legal_by_binding
                    .entry(bind_to)
                    .or_default()
                    .push(choice.target);
            }
        }
        for &(bind_to, default_kind) in slot_specs {
            let targets = legal_by_binding.remove(&bind_to).unwrap_or_default();
            let snaps: Vec<crate::toolbox::ObjectSnapshot> = targets
                .iter()
                .filter_map(|t| match *t {
                    TargetRef::Object(id) => self.capture_object_snapshot(id, current),
                    _ => None,
                })
                .collect();
            let effective_kind = clauses
                .iter()
                .find(|c| c.bind_to == bind_to)
                .map_or(default_kind, |c| c.kind);
            match effective_kind {
                SingleTargetKind::PlayerFiltered(_) => {
                    let players: Vec<SeatId> = targets
                        .into_iter()
                        .filter_map(|t| match t {
                            TargetRef::Player(s) => Some(s),
                            _ => None,
                        })
                        .collect();
                    env.bind(bind_to, ExecValue::Players(players));
                }
                SingleTargetKind::Object { .. } => {
                    let ids: Vec<ObjectId> = targets
                        .into_iter()
                        .filter_map(|t| match t {
                            TargetRef::Object(id) => Some(id),
                            _ => None,
                        })
                        .collect();
                    env.bind(bind_to, ExecValue::Objects(ids));
                }
                SingleTargetKind::Player { .. } => {
                    let seats: Vec<SeatId> = targets
                        .into_iter()
                        .filter_map(|t| match t {
                            TargetRef::Player(seat) => Some(seat),
                            _ => None,
                        })
                        .collect();
                    env.bind(bind_to, ExecValue::Players(seats));
                }
                SingleTargetKind::AnyTarget(_)
                | SingleTargetKind::Spell { .. }
                | SingleTargetKind::StackEntry(_)
                | SingleTargetKind::SpellOrPermanent { .. }
                | SingleTargetKind::PermanentOrPlayer { .. } => {
                    env.bind(bind_to, ExecValue::Targets(targets));
                }
            }
            if !snaps.is_empty() {
                env.bind_snapshots(bind_to, snaps);
            }
        }
    }

    /// Populate `ExecEnv` bindings for a single `SelectedMode` that carries `BodyTarget::MultiTarget`
    /// slots, binding ONLY still-legal targets for that mode's clauses.
    pub(super) fn bind_multi_target_mode_env(
        &self,
        entry: &StackEntry,
        payload: &InstructionPayload,
        mode: &super::modes::SelectedMode,
        assessment: Option<&TargetAssessment>,
        current: &EvaluatedCharacteristics,
        env: &mut ExecEnv,
    ) {
        if mode.multi_target_slots.is_empty() && mode.multi_target_clauses.is_empty() {
            return;
        }
        let clauses: Vec<&ExpandedSlotClause> = payload
            .slot_clauses
            .iter()
            .filter(|c| mode.multi_target_clauses.contains(&c.clause_id))
            .collect();
        self.bind_multi_target_slot_set(
            entry,
            &mode.multi_target_slots,
            &clauses,
            assessment,
            current,
            env,
        );
    }

    /// Populate `ExecEnv` bindings for every slot of a `BodyTarget::MultiTarget` entry at resolution
    /// start, binding ONLY still-legal targets (merging `per_player` clauses sharing one `BindingId`).
    pub(super) fn bind_multi_target_env(
        &self,
        entry: &StackEntry,
        payload: &InstructionPayload,
        assessment: Option<&TargetAssessment>,
        current: &EvaluatedCharacteristics,
        env: &mut ExecEnv,
    ) {
        if let Some(spec) = payload.body.target.multi_target() {
            let slot_specs: Vec<(BindingId, SingleTargetKind)> =
                spec.slots.iter().map(|s| (s.bind_to, s.kind)).collect();
            let clauses: Vec<&ExpandedSlotClause> = payload.slot_clauses.iter().collect();
            self.bind_multi_target_slot_set(entry, &slot_specs, &clauses, assessment, current, env);
            return;
        }
        // Modal spell / ability with one or more `BodyTarget::MultiTarget` modes:
        // bind in reverse mode order so the earliest multi-target mode wins any colliding `BindingId`
        // at resolution start (and each subsequent mode re-binds its own slots upon entry).
        for mode in payload.modes.iter().rev() {
            self.bind_multi_target_mode_env(entry, payload, mode, assessment, current, env);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::CombatRules,
        game::{
            GameCommand, GameContext, GameError, GameId, GameInput, GameState, NativeCandidate,
            RuleFrame,
        },
        mana::{CastingPayment, ManaCost, ManaPayment},
        object_identity::{CardId, ObjectDestination, ObjectZone},
        program::{
            AffectedPlayers, BodyTarget, DamageAmountSpec, DefinitionError, ExecutableBody,
            Instruction, MultiTargetSpec, ObjectFilter, Program, ResolvingPlayer, SingleTargetKind,
            TargetSlotRelation, TargetSlotSpec, ValueExpr,
        },
        setup::GameSeed,
        targets::TargetRef,
        test_support::characteristic_trajectories as tr,
        toolbox::{
            AdjustLifeSpec, BindingId, CounterOp, DamageSourceQuery, DamageTargetQuery,
            DealDamageSpec, ImmediateCastSpec, MutateObjectSpec, ObjectMutation, ObjectQuery,
            PlayerSelector, PromptChoiceReply, QuerySlice, QueryZone, StackOpSpec, ZoneDest,
            ZoneOpSpec, ZoneSelection,
        },
        turn::{Step, TurnStart},
    };
    use std::collections::BTreeSet;
    use std::sync::Arc;

    const P0: SeatId = tr::P0;
    const P1: SeatId = tr::P1;
    const P2: SeatId = SeatId(2);

    fn vanilla(p: i64, t: i64) -> Program {
        Program::creature(Some(ManaCost::free()), p.into(), t.into(), BTreeSet::new())
    }

    fn validated(program: Program, v: &CreatureTypeVocabulary) -> Program {
        program.validate(v).expect("program must validate");
        program
    }

    fn seed_card(
        id: u64,
        owner: SeatId,
        destination: ObjectDestination,
        program: Program,
    ) -> SeedCard {
        SeedCard {
            card: CardId(id),
            owner,
            destination,
            program,
        }
    }

    fn zone_of(state: &GameState, card_id: u64) -> ObjectZone {
        state
            .execution()
            .window()
            .cards()
            .get(tr::object(state, card_id))
            .expect("card object must exist")
            .zone()
    }

    fn try_submit(
        game: &GameState,
        actor: SeatId,
        command: GameCommand,
    ) -> Result<NativeCandidate, GameError> {
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor,
            command,
        })
    }

    fn cast_with_slots(
        game: &GameState,
        actor: SeatId,
        card_id: u64,
        slot_targets: Vec<Vec<TargetRef>>,
    ) -> Result<NativeCandidate, GameError> {
        try_submit(
            game,
            actor,
            GameCommand::CastWithResources {
                spell: tr::object(game, card_id),
                target: None,
                payment: CastingPayment {
                    slot_targets,
                    mana: Some(ManaPayment::default()),
                    ..CastingPayment::default()
                },
            },
        )
    }

    fn resolve_top(game: &GameState) -> GameState {
        let mut s = game.clone();
        for _ in 0..2 {
            let holder = match s.execution().window().phase() {
                crate::stack_window::WindowPhase::Priority(
                    crate::priority::PriorityPhase::Ready { holder },
                ) => holder,
                other => panic!("expected ready priority: {other:?}"),
            };
            s = tr::submit(&s, holder, GameCommand::Pass).into_state();
        }
        s
    }

    fn world_three_player(
        vocabulary: Arc<CreatureTypeVocabulary>,
        cards: Vec<SeedCard>,
        order: Vec<CardId>,
    ) -> GameState {
        let context = GameContext::new(
            "multi-target-3p-v1".into(),
            vocabulary.rules_revision().into(),
            "literal-frozen-definitions".into(),
            "characteristics-layers-v2".into(),
            "ordinary-first-turn".into(),
            vocabulary.id(),
            spellwake_contracts::names::NameRules::literal_names().id(),
        )
        .unwrap();
        let seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2],
            P0,
            cards,
            order,
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocabulary,
            Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        );
        let start = TurnStart {
            number: 1,
            step: Step::Untap,
        };
        let state = GameState::initialize_scheduled(GameId(20261129), context, seed, start)
            .unwrap()
            .into_state();
        // Advance from Upkeep -> PrecombatMain (P0 has a library card for multiplayer Turn-1 draw).
        let mut s = state;
        while s.turn().unwrap().position().step != Step::PrecombatMain {
            let holder = match s.execution().window().phase() {
                crate::stack_window::WindowPhase::Priority(
                    crate::priority::PriorityPhase::Ready { holder },
                ) => holder,
                other => panic!("unexpected phase while advancing to main: {other:?}"),
            };
            s = tr::submit(&s, holder, GameCommand::Pass).into_state();
        }
        s
    }

    #[test]
    fn multi_target_validation_rejects_empty_forward_relation_and_phantom_binding() {
        let v = tr::vocabulary();
        // Empty slots -> InvalidInstruction
        let empty = Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::multi(MultiTargetSpec::new(vec![])),
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        );
        assert_eq!(empty.validate(&v), Err(DefinitionError::InvalidInstruction));

        // Forward relation referencing j >= i -> InvalidInstruction
        let forward_rel = Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::multi(MultiTargetSpec::new(vec![
                    TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(0))
                        .with_relation(TargetSlotRelation::DistinctFromSlot(1)),
                    TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(1)),
                ])),
                vec![
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Bound(BindingId(0)),
                        ObjectMutation::Counters(CounterOp::Add {
                            kind: CounterKind::PlusOne,
                            amount: ValueExpr::literal(1),
                        }),
                    ))),
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Bound(BindingId(1)),
                        ObjectMutation::Counters(CounterOp::Add {
                            kind: CounterKind::PlusOne,
                            amount: ValueExpr::literal(1),
                        }),
                    ))),
                ],
            ),
        );
        assert_eq!(
            forward_rel.validate(&v),
            Err(DefinitionError::InvalidInstruction)
        );

        // Unreferenced slot binding -> PhantomTarget
        let phantom = Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::multi(MultiTargetSpec::new(vec![
                    TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(0)),
                    TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(1)),
                ])),
                vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Bound(BindingId(0)),
                    ObjectMutation::Counters(CounterOp::Add {
                        kind: CounterKind::PlusOne,
                        amount: ValueExpr::literal(1),
                    }),
                )))],
            ),
        );
        assert_eq!(phantom.validate(&v), Err(DefinitionError::PhantomTarget));
    }

    #[test]
    fn multi_target_two_distinct_creatures_rejects_duplicate_and_applies_per_slot_effects() {
        let v = tr::vocabulary();
        // Slot 0: target creature gets two +1/+1 counters; Slot 1: another target creature is exiled.
        let spell = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::multi(MultiTargetSpec::new(vec![
                        TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(10)),
                        TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(11))
                            .with_relation(TargetSlotRelation::DistinctFromSlot(0)),
                    ])),
                    vec![
                        Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Bound(BindingId(10)),
                            ObjectMutation::Counters(CounterOp::Add {
                                kind: CounterKind::PlusOne,
                                amount: ValueExpr::literal(2),
                            }),
                        ))),
                        Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                            ObjectQuery::Bound(BindingId(11)),
                            ZoneSelection::All,
                            ZoneDest::exile(),
                        ))),
                    ],
                ),
            ),
            &v,
        );
        let game = tr::world(
            v,
            vec![
                tr::card(1, vanilla(2, 2), true),
                tr::card(2, vanilla(3, 3), true),
                tr::card(3, spell, false),
            ],
            vec![CardId(1), CardId(2)],
        );

        let c1 = TargetRef::Object(tr::object(&game, 1));
        let c2 = TargetRef::Object(tr::object(&game, 2));

        // Targeting the same creature in both slots must be rejected by DistinctFromSlot(0).
        assert!(
            cast_with_slots(&game, P0, 3, vec![vec![c1], vec![c1]]).is_err(),
            "DistinctFromSlot(0) must reject duplicate creature across slots"
        );

        // Two distinct creatures succeed and apply distinct effects to each slot.
        let cast = cast_with_slots(&game, P0, 3, vec![vec![c1], vec![c2]])
            .expect("distinct creature multi-target cast must succeed");
        let resolved = tr::pass_pair(cast.state());
        let state = resolved.state();
        assert_eq!(zone_of(state, 1), ObjectZone::Battlefield);
        assert_eq!(
            state
                .execution()
                .counters_of_kind(tr::object(state, 1), CounterKind::PlusOne),
            2.into()
        );
        assert_eq!(zone_of(state, 2), ObjectZone::Exile);
    }

    #[test]
    fn multi_target_same_controller_as_slot_enforces_announcement_and_lki_resolution() {
        let v = tr::vocabulary();
        // Slot 0 & Slot 1 must be distinct creatures with the same controller; deal 2 damage to slot 1.
        let spell = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::multi(MultiTargetSpec::new(vec![
                        TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(0)),
                        TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(1))
                            .with_relation(TargetSlotRelation::DistinctFromSlot(0))
                            .with_relation(TargetSlotRelation::SameControllerAsSlot(0)),
                    ])),
                    vec![
                        Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Bound(BindingId(0)),
                            ObjectMutation::Counters(CounterOp::Add {
                                kind: CounterKind::PlusOne,
                                amount: ValueExpr::literal(1),
                            }),
                        ))),
                        Instruction::DealDamage(Box::new(DealDamageSpec::new(
                            DamageSourceQuery::EntrySource,
                            DamageTargetQuery::BoundTargets(BindingId(1)),
                            DamageAmountSpec::Expr(ValueExpr::literal(2)),
                        ))),
                    ],
                ),
            ),
            &v,
        );
        // Instant that destroys a target creature in response.
        let kill = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                        ObjectQuery::Targets,
                        ZoneSelection::All,
                        ZoneDest::Graveyard {
                            semantics: crate::toolbox::GraveyardSemantics::Destroy {
                                allow_regenerate: true,
                            },
                        },
                    )))],
                ),
            ),
            &v,
        );

        let game = tr::world(
            v,
            vec![
                seed_card(
                    1,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(
                    2,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(
                    3,
                    P1,
                    ObjectDestination::Battlefield { controller: P1 },
                    vanilla(2, 2),
                ),
                seed_card(4, P0, ObjectDestination::Hand, spell),
                seed_card(5, P1, ObjectDestination::Hand, kill),
            ],
            vec![CardId(1), CardId(2), CardId(3)],
        );

        let p0_c1 = TargetRef::Object(tr::object(&game, 1));
        let p0_c2 = TargetRef::Object(tr::object(&game, 2));
        let p1_c3 = TargetRef::Object(tr::object(&game, 3));

        // Different controllers must be rejected at announcement.
        assert!(
            cast_with_slots(&game, P0, 4, vec![vec![p0_c1], vec![p1_c3]]).is_err(),
            "SameControllerAsSlot(0) must reject targets with different controllers"
        );

        // Same controller succeeds; then P1 destroys slot 0 (p0_c1) in response!
        let cast = cast_with_slots(&game, P0, 4, vec![vec![p0_c1], vec![p0_c2]])
            .expect("same-controller pair must be legal");
        let after_p0_pass = tr::submit(cast.state(), P0, GameCommand::Pass);
        let killed = tr::submit(
            after_p0_pass.state(),
            P1,
            GameCommand::Cast {
                spell: tr::object(after_p0_pass.state(), 5),
                target: p0_c1,
            },
        );
        // Resolve kill spell (destroys p0_c1), then resolve multi-target spell:
        // Slot 0 (p0_c1) left play, but via LKI its controller was P0 == p0_c2's controller,
        // so slot 1 (p0_c2) remains legal and takes 2 lethal damage!
        let after_kill = resolve_top(killed.state());
        assert_eq!(zone_of(&after_kill, 1), ObjectZone::Graveyard(P0));
        let after_multi = resolve_top(&after_kill);
        assert_eq!(
            zone_of(&after_multi, 2),
            ObjectZone::Graveyard(P0),
            "slot 1 must remain legal via slot 0 LKI and take lethal damage"
        );
    }

    #[test]
    fn multi_target_per_player_expands_per_opponent_and_merges_binding() {
        let v = tr::vocabulary();
        // "For each opponent, exile target creature that player controls."
        let spell = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::multi(MultiTargetSpec::new(vec![
                        TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(7))
                            .with_per_player(AffectedPlayers::EachOpponent),
                    ])),
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                        ObjectQuery::Bound(BindingId(7)),
                        ZoneSelection::All,
                        ZoneDest::exile(),
                    )))],
                ),
            ),
            &v,
        );

        let game = world_three_player(
            v,
            vec![
                seed_card(
                    1,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(
                    2,
                    P1,
                    ObjectDestination::Battlefield { controller: P1 },
                    vanilla(2, 2),
                ),
                seed_card(
                    3,
                    P2,
                    ObjectDestination::Battlefield { controller: P2 },
                    vanilla(2, 2),
                ),
                seed_card(4, P0, ObjectDestination::Hand, spell),
                seed_card(5, P0, ObjectDestination::LibraryTop, vanilla(1, 1)),
            ],
            vec![CardId(1), CardId(2), CardId(3)],
        );

        let p0_c = TargetRef::Object(tr::object(&game, 1));
        let p1_c = TargetRef::Object(tr::object(&game, 2));
        let p2_c = TargetRef::Object(tr::object(&game, 3));

        // Picking P0's own creature for an opponent clause must fail.
        assert!(cast_with_slots(&game, P0, 4, vec![vec![p0_c], vec![p2_c]]).is_err());

        // Picking P1's creature for clause 0 and P2's creature for clause 1 succeeds and exiles BOTH.
        let cast = cast_with_slots(&game, P0, 4, vec![vec![p1_c], vec![p2_c]])
            .expect("per-opponent expanded slots must succeed");
        let s1 = tr::submit(cast.state(), P0, GameCommand::Pass);
        let s2 = tr::submit(s1.state(), P1, GameCommand::Pass);
        let resolved = tr::submit(s2.state(), P2, GameCommand::Pass);
        assert_eq!(zone_of(resolved.state(), 1), ObjectZone::Battlefield);
        assert_eq!(zone_of(resolved.state(), 2), ObjectZone::Exile);
        assert_eq!(zone_of(resolved.state(), 3), ObjectZone::Exile);
    }

    #[test]
    fn multi_target_cr_608_2b_partial_resolution_vs_full_fizzle() {
        let v = tr::vocabulary();
        let make_spell = || {
            validated(
                Program::instant(
                    ManaCost::free(),
                    ExecutableBody::new(
                        BodyTarget::multi(MultiTargetSpec::new(vec![
                            TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(0)),
                            TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(1))
                                .with_relation(TargetSlotRelation::DistinctFromSlot(0)),
                        ])),
                        vec![
                            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                                ObjectQuery::Bound(BindingId(0)),
                                ObjectMutation::Counters(CounterOp::Add {
                                    kind: CounterKind::PlusOne,
                                    amount: ValueExpr::literal(1),
                                }),
                            ))),
                            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                                ObjectQuery::Bound(BindingId(1)),
                                ObjectMutation::Counters(CounterOp::Add {
                                    kind: CounterKind::PlusOne,
                                    amount: ValueExpr::literal(1),
                                }),
                            ))),
                            Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                ValueExpr::literal(3),
                            ))),
                        ],
                    ),
                ),
                &v,
            )
        };
        let kill = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                        ObjectQuery::Targets,
                        ZoneSelection::All,
                        ZoneDest::Graveyard {
                            semantics: crate::toolbox::GraveyardSemantics::Destroy {
                                allow_regenerate: true,
                            },
                        },
                    )))],
                ),
            ),
            &v,
        );

        // Case A: 1 of 2 targets becomes illegal -> partial resolution!
        let game = tr::world(
            v.clone(),
            vec![
                seed_card(
                    1,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(
                    2,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(3, P0, ObjectDestination::Hand, make_spell()),
                seed_card(4, P1, ObjectDestination::Hand, kill.clone()),
            ],
            vec![CardId(1), CardId(2)],
        );
        let c1 = TargetRef::Object(tr::object(&game, 1));
        let c2 = TargetRef::Object(tr::object(&game, 2));
        let cast = cast_with_slots(&game, P0, 3, vec![vec![c1], vec![c2]]).unwrap();
        let passed = tr::submit(cast.state(), P0, GameCommand::Pass);
        let killed = tr::submit(
            passed.state(),
            P1,
            GameCommand::Cast {
                spell: tr::object(passed.state(), 4),
                target: c1,
            },
        );
        let after_kill = resolve_top(killed.state());
        let after_partial = resolve_top(&after_kill);
        assert_eq!(zone_of(&after_partial, 1), ObjectZone::Graveyard(P0));
        assert_eq!(
            after_partial
                .execution()
                .counters_of_kind(tr::object(&after_partial, 2), CounterKind::PlusOne),
            1.into(),
            "surviving target must still receive its +1/+1 counter on partial resolution"
        );
        assert_eq!(
            after_partial.execution().life_total(P0),
            Some(&23.into()),
            "partial resolution must still execute untargeted life gain (20 -> 23)"
        );

        // Case B: BOTH targets become illegal -> full fizzle (CR 608.2b)!
        let game2 = tr::world(
            v.clone(),
            vec![
                seed_card(
                    1,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(
                    2,
                    P0,
                    ObjectDestination::Battlefield { controller: P0 },
                    vanilla(2, 2),
                ),
                seed_card(3, P0, ObjectDestination::Hand, make_spell()),
                seed_card(4, P1, ObjectDestination::Hand, kill.clone()),
                seed_card(5, P1, ObjectDestination::Hand, kill),
            ],
            vec![CardId(1), CardId(2)],
        );
        let c1 = TargetRef::Object(tr::object(&game2, 1));
        let c2 = TargetRef::Object(tr::object(&game2, 2));
        let cast = cast_with_slots(&game2, P0, 3, vec![vec![c1], vec![c2]]).unwrap();
        let s = tr::submit(cast.state(), P0, GameCommand::Pass);
        let s = tr::submit(
            s.state(),
            P1,
            GameCommand::Cast {
                spell: tr::object(s.state(), 4),
                target: c1,
            },
        );
        let s = tr::submit(
            s.state(),
            P1,
            GameCommand::Cast {
                spell: tr::object(s.state(), 5),
                target: c2,
            },
        );
        let s = resolve_top(s.state()); // kill c2
        let s = resolve_top(&s); // kill c1
        let fizzled = resolve_top(&s); // multi-target spell fizzles!
        assert_eq!(
            fizzled.execution().life_total(P0),
            Some(&20.into()),
            "all targets illegal must fizzle entire spell (life stays 20)"
        );
        assert_eq!(zone_of(&fizzled, 3), ObjectZone::Graveyard(P0));
    }

    #[test]
    fn immediate_cast_from_exile_and_graveyard_without_paying_mana_cost() {
        let v = tr::vocabulary();
        // Expensive sorcery in graveyard that gains 5 life (requires 4 generic normally).
        let sorcery = validated(
            Program::sorcery(
                ManaCost::generic(4.into()),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::literal(5),
                    )))],
                ),
            ),
            &v,
        );
        let caster_spell = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
                        ImmediateCastSpec {
                            query: ObjectQuery::ZoneScan {
                                zone: QueryZone::Graveyard(Box::new(PlayerSelector::Resolving(
                                    ResolvingPlayer::Controller,
                                ))),
                                filter: Box::new(ObjectFilter::instant_or_sorcery()),
                                slice: QuerySlice::All,
                            },
                            caster: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            optional: true,
                            without_paying_mana_cost: true,
                            allow_lands: false,
                            extra_mana_cost: None,
                            cost_reduction: None,
                            copy_card: false,
                            pay_life_equal_to_mv: false,
                            pay_suspend_cost: false,
                            exile_if_would_go_to_graveyard: true,
                            bind_succeeded: None,
                            land_mana_abilities_only: false,
                            bind_cast_as_spell: None,
                            face_down_creature: false,
                            bonus_max_modes: 0,
                            allow_multiple: false,
                            required_mana_value: None,
                        },
                    )))],
                ),
            ),
            &v,
        );

        let game = tr::world(
            v,
            vec![
                seed_card(1, P0, ObjectDestination::Graveyard, sorcery),
                seed_card(2, P0, ObjectDestination::Hand, caster_spell),
            ],
            vec![],
        );

        let cast = tr::submit(
            &game,
            P0,
            GameCommand::CastUntargeted {
                spell: tr::object(&game, 2),
                payment: Some(ManaPayment::default()),
            },
        );
        let paused = tr::pass_pair(cast.state());
        let pending = paused
            .state()
            .pending_decision()
            .expect("optional ImmediateCast must prompt for card selection");
        let RuleFrame::PromptChoice(frame) = pending.frame() else {
            panic!("expected PromptChoice frame for ImmediateCast");
        };
        assert_eq!(frame.chooser, P0);
        let gy_sorcery = tr::object(paused.state(), 1);
        assert_eq!(
            paused.state().execution().immediate_cast_source(frame),
            Some(gy_sorcery)
        );
        let chosen = tr::submit(
            paused.state(),
            P0,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![gy_sorcery])),
            },
        );
        assert_eq!(
            chosen.state().execution().window().entries().len(),
            1,
            "immediately cast sorcery must sit on stack after outer spell resolves"
        );
        assert_eq!(
            chosen.state().execution().immediate_cast_source(frame),
            None
        );
        let resolved = tr::pass_pair(chosen.state());
        assert_eq!(
            resolved.state().execution().life_total(P0),
            Some(&25.into()),
            "immediately cast sorcery must resolve and gain 5 life (20 -> 25)"
        );
        assert_eq!(
            zone_of(resolved.state(), 1),
            ObjectZone::Exile,
            "exile_if_would_go_to_graveyard must exile the resolved spell instead of graveyard"
        );
    }

    #[test]
    fn immediate_cast_optional_decline_leaves_card_in_zone() {
        let v = tr::vocabulary();
        let exiled_spell = validated(
            Program::instant(
                ManaCost::generic(3.into()),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::literal(7),
                    )))],
                ),
            ),
            &v,
        );
        let outer = validated(
            Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
                        ImmediateCastSpec {
                            query: ObjectQuery::ZoneScan {
                                zone: QueryZone::Exile,
                                filter: Box::new(ObjectFilter::instant_or_sorcery()),
                                slice: QuerySlice::All,
                            },
                            caster: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            optional: true,
                            without_paying_mana_cost: true,
                            allow_lands: false,
                            extra_mana_cost: None,
                            cost_reduction: None,
                            copy_card: false,
                            pay_life_equal_to_mv: false,
                            pay_suspend_cost: false,
                            exile_if_would_go_to_graveyard: false,
                            bind_succeeded: None,
                            land_mana_abilities_only: false,
                            bind_cast_as_spell: None,
                            face_down_creature: false,
                            bonus_max_modes: 0,
                            allow_multiple: false,
                            required_mana_value: None,
                        },
                    )))],
                ),
            ),
            &v,
        );

        let game = tr::world(
            v,
            vec![
                seed_card(1, P0, ObjectDestination::Exile, exiled_spell),
                seed_card(2, P0, ObjectDestination::Hand, outer),
            ],
            vec![],
        );

        let cast = tr::submit(
            &game,
            P0,
            GameCommand::CastUntargeted {
                spell: tr::object(&game, 2),
                payment: Some(ManaPayment::default()),
            },
        );
        let paused = tr::pass_pair(cast.state());
        let pending = paused
            .state()
            .pending_decision()
            .expect("optional ImmediateCast must prompt");
        let declined = tr::submit(
            paused.state(),
            P0,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![])),
            },
        );
        assert!(declined.state().execution().window().entries().is_empty());
        assert_eq!(zone_of(declined.state(), 1), ObjectZone::Exile);
        assert_eq!(
            declined.state().execution().life_total(P0),
            Some(&20.into())
        );
    }
}
