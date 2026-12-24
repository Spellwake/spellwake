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
    // Preserve the announcement, not a narrowed literal or a stale filtered domain.
    pub(super) chosen_x: Option<RulesInteger>,
    pub(super) min: usize,
    pub(super) max: usize,
    pub(super) bind_to: BindingId,
    pub(super) relations: Vec<TargetSlotRelation>,
    pub(super) seat_scope: Option<SeatId>,
    pub(super) chooser: Option<TargetChooser>,
}

/// No distinct-target domain can hold more than usize::MAX candidates.
fn target_count(value: &RulesInteger) -> usize {
    if value.is_positive() {
        value.to_usize().unwrap_or(usize::MAX)
    } else {
        0
    }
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
    pub(super) target_division: BTreeMap<TargetId, RulesInteger>,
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
            TargetBound::ChosenX => chosen_x.map_or(0, target_count),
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
                target_count(&val)
            }
            TargetBound::AnyNumber | TargetBound::ChosenY | TargetBound::ChosenZ => {
                if is_min {
                    0
                } else {
                    usize::MAX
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
            let effective_kind = if kicker_count > 0 {
                slot.kicker_widened_kind
                    .as_deref()
                    .copied()
                    .unwrap_or(slot.kind)
            } else {
                slot.kind
            };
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
                        chosen_x: chosen_x.cloned(),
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
                    chosen_x: chosen_x.cloned(),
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

    pub(super) fn target_satisfies_relation(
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
        clause: &ExpandedSlotClause,
        target: TargetRef,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        trigger_entry: Option<StackEntryId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if !self.target_within_range_of_influence(actor, target, evaluated) {
            return false;
        }
        let kind = clause.kind;
        if let SingleTargetKind::PlayerFiltered(filter) = kind {
            let TargetRef::Player(seat) = target else {
                return false;
            };
            if !self.window.participants().contains(&seat)
                || !self.legal_target_kind_with_source(
                    &BodyTarget::Player {
                        opponents_only: false,
                    },
                    target,
                    actor,
                    source_ctx,
                    evaluated,
                )
            {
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
        // Use the same legality checks as a single-target spell. The raw
        // kind matcher alone skips shroud, hexproof and graveyard restrictions.
        let mut contract = match kind {
            SingleTargetKind::PermanentOrPlayer {
                permanent,
                opponents_only,
            } => match target {
                TargetRef::Player(_) => BodyTarget::Player { opponents_only },
                TargetRef::Object(_) => BodyTarget::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    filter: permanent,
                },
                TargetRef::Stack(_) => return false,
            },
            _ => kind.as_body_target(),
        };
        if let Some(x) = clause.chosen_x.as_ref()
            && !self.apply_target_x(&mut contract, target, x, evaluated)
        {
            return false;
        }
        self.legal_target_kind_with_source(&contract, target, actor, source_ctx, evaluated)
    }

    /// Specialize only the branch under consideration. Never bind one candidate's
    /// characteristics into the captured target contract.
    pub(super) fn apply_target_x(
        &self,
        contract: &mut BodyTarget,
        target: TargetRef,
        x: &RulesInteger,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let filter = match (contract, target) {
            (BodyTarget::Object { filter, .. }, TargetRef::Object(_))
            | (
                BodyTarget::SpellOrPermanent {
                    permanent: filter, ..
                },
                TargetRef::Object(_),
            ) => filter,
            (BodyTarget::Spell { filter, .. }, TargetRef::Stack(_))
            | (BodyTarget::SpellOrPermanent { spell: filter, .. }, TargetRef::Stack(_)) => {
                &mut filter.object
            }
            _ => return true,
        };
        let mana_value = self.target_mana_value_live(target, evaluated);
        let object = match target {
            TargetRef::Object(id) => Some(id),
            TargetRef::Stack(id) => self
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == id)
                .and_then(|entry| self.window.spell_object(entry)),
            TargetRef::Player(_) => None,
        };
        let stats = object
            .and_then(|id| evaluated.get(id))
            .and_then(|v| v.power_toughness.as_ref());
        let Some(specialized) = filter.for_target_x(
            x,
            mana_value.as_ref(),
            stats.map(|pt| &pt.derived.power),
            stats.map(|pt| &pt.derived.toughness),
        ) else {
            return false;
        };
        *filter = specialized;
        true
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

    /// Prepare only the aggregate constraints which use the announced X
    /// and the current state. Relations and prices still require validation.
    pub fn announcement_power_bounds<'a>(
        &self,
        constraints: &[TargetRelationConstraint],
        domains: impl Iterator<Item = (usize, usize, &'a [TargetRef])>,
        actor: SeatId,
        chosen_x: Option<&RulesInteger>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Option<crate::targets::TargetPowerBounds>, EffectError> {
        use crate::targets::{TargetPowerBounds, TargetPowerSlot};
        let mut minimum: Option<RulesInteger> = None;
        let mut maximum: Option<RulesInteger> = None;
        for constraint in constraints {
            let expr = match constraint {
                TargetRelationConstraint::MaxTotalPower(expr)
                | TargetRelationConstraint::MinTotalPower(expr) => expr,
                _ => continue,
            };
            let value = self.eval_announcement_value_expr(
                expr,
                actor,
                None,
                chosen_x,
                0,
                &BTreeMap::new(),
                None,
            )?;
            if matches!(constraint, TargetRelationConstraint::MaxTotalPower(_)) {
                if maximum.as_ref().is_none_or(|old| value < *old) {
                    maximum = Some(value);
                }
            } else if minimum.as_ref().is_none_or(|old| value > *old) {
                minimum = Some(value);
            }
        }
        if minimum.is_none() && maximum.is_none() {
            return Ok(None);
        }
        let slots = domains
            .map(|(minimum, maximum, domain)| {
                let powers = domain
                    .iter()
                    .map(|&t| Self::target_power_live(t, evaluated).unwrap_or_else(|| 0.into()))
                    .collect::<Vec<_>>();
                let mut ascending = (0..powers.len()).collect::<Vec<_>>();
                ascending.sort_by_key(|&i| &powers[i]);
                TargetPowerSlot {
                    minimum,
                    maximum,
                    powers,
                    ascending,
                }
            })
            .collect();
        Ok(Some(TargetPowerBounds {
            minimum,
            maximum,
            slots,
        }))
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
        clause: &ExpandedSlotClause,
        actor: SeatId,
        source_ctx: TargetSourceContext<'_>,
        protection: &protection::ProtectionSource,
        evaluated: &EvaluatedCharacteristics,
        excluding_stack_entry: Option<StackEntryId>,
    ) -> Vec<TargetRef> {
        let mut out = Vec::new();
        let kind = clause.kind;
        let seat_scope = clause.seat_scope;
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
                clause,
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
            SingleTargetKind::AnyTarget(_) | SingleTargetKind::PermanentOrPlayer { .. } => {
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
        required: Option<&BTreeSet<TargetRef>>,
        actor: SeatId,
        chosen_x: Option<&RulesInteger>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<bool, EffectError> {
        use crate::targets::{TargetSearch, TargetSearchSlot, TargetSearchStep};
        if clauses.len() != candidates_per_clause.len() {
            return Err(EffectError::InconsistentProgram);
        }
        if constraints.is_empty()
            && required.is_none()
            && clauses.iter().all(|clause| clause.relations.is_empty())
        {
            return Ok(clauses
                .iter()
                .zip(candidates_per_clause)
                .all(|(slot, domain)| slot.min <= slot.max.min(domain.len())));
        }
        let mut search = TargetSearch::new(clauses.iter().zip(candidates_per_clause).map(
            |(slot, domain)| TargetSearchSlot {
                minimum: slot.min,
                maximum: slot.max,
                candidates: domain.len(),
            },
        ));
        let bounds = self.announcement_power_bounds(
            constraints,
            clauses
                .iter()
                .zip(candidates_per_clause)
                .map(|(slot, items)| (slot.min, slot.max, items.as_slice())),
            actor,
            chosen_x,
            evaluated,
        )?;
        if bounds
            .as_ref()
            .is_some_and(|b| !b.permits_prefix(0, search.picks()))
        {
            return Ok(false);
        }
        let last_required = required.and_then(|set| {
            candidates_per_clause
                .iter()
                .enumerate()
                .rev()
                .find_map(|(slot, domain)| {
                    domain
                        .iter()
                        .rposition(|t| set.contains(t))
                        .map(|candidate| (slot, candidate))
                })
        });
        if required.is_some() && last_required.is_none() {
            return Ok(false);
        }
        let mut selected = Vec::new();
        let mut earlier = Vec::new();
        let collect = |picks: &[Vec<usize>], selected: &mut Vec<TargetRef>| {
            selected.clear();
            for (indices, domain) in picks.iter().zip(candidates_per_clause) {
                selected.extend(indices.iter().map(|&i| domain[i]));
            }
        };
        loop {
            match search.step(|slot, picks| {
                if bounds
                    .as_ref()
                    .is_some_and(|b| !b.permits_prefix(slot, picks))
                {
                    return false;
                }
                let Some(&index) = picks[slot].last() else {
                    return false;
                };
                let candidate = candidates_per_clause[slot][index];
                for &relation in &clauses[slot].relations {
                    earlier.clear();
                    for (pos, prior) in clauses[..slot].iter().enumerate() {
                        if prior.spec_slot_index == relation.referenced_slot() {
                            earlier.extend(
                                picks[pos]
                                    .iter()
                                    .map(|&i| (None, candidates_per_clause[pos][i])),
                            );
                        }
                    }
                    if !self
                        .target_satisfies_relation(relation, candidate, &earlier, evaluated, None)
                    {
                        return false;
                    }
                }
                collect(picks, &mut selected);
                if last_required.is_some_and(|last| (slot, index) >= last)
                    && required.is_some_and(|set| !selected.iter().any(|t| set.contains(t)))
                {
                    return false;
                }
                self.targets_satisfy_monotonic_constraints(constraints, &selected, evaluated)
            }) {
                TargetSearchStep::Pending => continue,
                TargetSearchStep::Exhausted => return Ok(false),
                TargetSearchStep::Assignment => {
                    collect(search.picks(), &mut selected);
                    if required.is_none_or(|set| selected.iter().any(|t| set.contains(t)))
                        && self.targets_satisfy_constraints(
                            constraints,
                            &selected,
                            actor,
                            chosen_x,
                            evaluated,
                        )?
                    {
                        return Ok(true);
                    }
                }
            }
        }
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
                .max(0.into());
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
                clause,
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
            None,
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
                .as_ref()
                .filter(|(idx, _)| *idx == clause.spec_slot_index)
                .map(|(_, total)| total);
            let max_cap = div
                .map_or(clause.max, |total| clause.max.min(target_count(total)))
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
                division_total: div.cloned(),
            });
        }
        Ok(Some(domains))
    }

    /// Whether changing only the recipients of fixed single-pick slots
    /// leaves the exact payment unchanged on this board evaluation.
    #[must_use]
    pub fn fixed_slots_share_price(
        &self,
        spec: &MultiTargetSpec,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::characteristics::{SpellCostModifier, SpellDiscount, StaticContinuousAbility};
        use crate::program::SpellTargetShape;
        if spec.division_slot.is_some()
            || spec.scale_additional_cost_beyond_first
            || spec.slots.iter().any(|s| {
                s.min != TargetBound::Fixed(1)
                    || s.max != TargetBound::Fixed(1)
                    || s.per_player.is_some()
                    || s.chooser.is_some()
                    || single_target_kind_is_at_random(s.kind)
            })
        {
            return false;
        }
        // A tax or discount can test the actual target shape, including
        // whether two clauses name one distinct object. Keep those casts
        // on the exact price/target probe path.
        let distinct = spec.slots.iter().enumerate().all(|(i, slot)| {
            (0..i).all(|j| {
                slot.relations
                    .contains(&TargetSlotRelation::DistinctFromSlot(j as u8))
            })
        });
        let cost_rule = |rule: &StaticContinuousAbility| {
            let StaticContinuousAbility::CostModifier { modifier, .. } = rule else {
                return false;
            };
            match modifier {
                SpellCostModifier::Increase {
                    matching, amount, ..
                }
                | SpellCostModifier::Discount {
                    matching, amount, ..
                } => {
                    matching.target_shape != SpellTargetShape::Any
                        || (!distinct && matches!(amount, SpellDiscount::PerTarget(_)))
                }
                SpellCostModifier::IncreaseMana { matching, .. }
                | SpellCostModifier::DiscountMana { matching, .. }
                | SpellCostModifier::DiscountHalfGeneric { matching, .. } => {
                    matching.target_shape != SpellTargetShape::Any
                }
                _ => false,
            }
        };
        !(current.objects.values().any(|o| {
            matches!(o.zone, ObjectZone::Battlefield | ObjectZone::Command)
                && o.printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&o.printed_text.additional_battlefield_abilities)
                    .any(cost_rule)
        }) || current.emblem_rules.iter().any(|(_, rule)| cost_rule(rule))
            || self.temporary_rules.iter().any(|rule| {
                self.active_temporary_static(rule, current)
                    .is_some_and(cost_rule)
            }))
    }

    /// Evaluate local relations against a single earlier target on the
    /// caller's evaluated board. This does not check the slot's domain,
    /// aggregate constraints, timing or payment.
    #[must_use]
    pub fn singleton_slot_follows(
        &self,
        relations: &[TargetSlotRelation],
        earlier: TargetRef,
        candidate: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        relations.iter().all(|&relation| {
            self.target_satisfies_relation(relation, candidate, &[(None, earlier)], current, None)
        })
    }

    /// Check an ordered assignment drawn from single-pick domains on the
    /// same evaluated board. Requirements apply to the set of reachable
    /// assignments, so the caller handles them after checking all prefixes.
    ///
    /// # Errors
    /// Propagates evaluation failures in aggregate constraints.
    pub fn singleton_assignment_matches(
        &self,
        actor: SeatId,
        spec: &MultiTargetSpec,
        targets: &[TargetRef],
        chosen_x: Option<&RulesInteger>,
        current: &EvaluatedCharacteristics,
    ) -> Result<bool, EffectError> {
        if targets.len() != spec.slots.len() {
            return Ok(false);
        }
        for (i, slot) in spec.slots.iter().enumerate() {
            for &relation in &slot.relations {
                let Some(&earlier) = targets[..i].get(usize::from(relation.referenced_slot()))
                else {
                    return Ok(false);
                };
                if !self.target_satisfies_relation(
                    relation,
                    targets[i],
                    &[(None, earlier)],
                    current,
                    None,
                ) {
                    return Ok(false);
                }
            }
        }
        self.targets_satisfy_constraints(&spec.constraints, targets, actor, chosen_x, current)
    }

    fn reachable_requirement_masks(
        requirements: BTreeSet<BTreeSet<TargetRef>>,
        reachable: &BTreeSet<TargetRef>,
    ) -> Option<(BTreeMap<TargetRef, u64>, u64)> {
        let mut masks = BTreeMap::new();
        let mut all = 0_u64;
        for rule in requirements {
            if rule.is_disjoint(reachable) {
                continue;
            }
            let bit = 1_u64.checked_shl(all.count_ones())?;
            all |= bit;
            for target in rule {
                *masks.entry(target).or_insert(0_u64) |= bit;
            }
        }
        Some((masks, all))
    }

    /// All legal third picks for ordered singleton domains on this evaluation.
    /// Rows follow the Cartesian product of the first two domains, each row
    /// contains one bit per third candidate, lowest bit first. As with pairs,
    /// the caller supplies complete, individually legal domains in display order.
    /// None requests full proposals for unsupported or oversized assignments.
    ///
    /// # Errors
    /// Propagates aggregate constraint evaluation failures.
    pub fn spell_target_triple_rows(
        &self,
        actor: SeatId,
        spec: &MultiTargetSpec,
        domains: [&[TargetRef]; 3],
        chosen_x: Option<&RulesInteger>,
        current: &EvaluatedCharacteristics,
    ) -> Result<Option<Vec<u32>>, EffectError> {
        use crate::program::ValueExpr;
        let [first, second, third] = domains;
        // Bound predicate evaluations separately from storage. Never collect
        // or clone the successful triples. Each one costs one bit.
        if spec.slots.len() != 3
            || domains.iter().any(|d| d.is_empty())
            || first
                .len()
                .saturating_mul(second.len())
                .saturating_mul(third.len())
                > 1_000_000
            || !self.fixed_slots_share_price(spec, current)
            || spec.constraints.iter().any(|constraint| match constraint {
                TargetRelationConstraint::MaxTotalPower(expr)
                | TargetRelationConstraint::MinTotalPower(expr) => {
                    !matches!(expr.as_ref(), ValueExpr::Literal(_)) && !expr.is_chosen_x()
                }
                _ => false,
            })
        {
            return Ok(None);
        }
        let width = third.len().div_ceil(32);
        let mut rows = vec![0u32; first.len() * second.len() * width];
        let requirements = self.must_target_sets(actor, current);
        let mut seen = domains.map(|d| vec![false; d.len()]);
        for (i, &a) in first.iter().enumerate() {
            for (j, &b) in second.iter().enumerate() {
                let offset = (i * second.len() + j) * width;
                for (k, &c) in third.iter().enumerate() {
                    if self.singleton_assignment_matches(
                        actor,
                        spec,
                        &[a, b, c],
                        chosen_x,
                        current,
                    )? {
                        rows[offset + k / 32] |= 1 << (k % 32);
                        if !requirements.is_empty() {
                            seen[0][i] = true;
                            seen[1][j] = true;
                            seen[2][k] = true;
                        }
                    }
                }
            }
        }
        if !requirements.is_empty() {
            let reachable = domains
                .into_iter()
                .zip(seen)
                .flat_map(|(domain, used)| {
                    domain
                        .iter()
                        .zip(used)
                        .filter_map(|(&t, hit)| hit.then_some(t))
                })
                .collect();
            let Some((masks, all)) = Self::reachable_requirement_masks(requirements, &reachable)
            else {
                return Ok(None);
            };
            let [a, b, c] = domains.map(|domain| {
                domain
                    .iter()
                    .map(|t| masks.get(t).copied().unwrap_or(0))
                    .collect::<Vec<_>>()
            });
            for (p, row) in rows.chunks_exact_mut(width).enumerate() {
                let prefix = a[p / second.len()] | b[p % second.len()];
                if prefix != all {
                    for (k, &mask) in c.iter().enumerate() {
                        if prefix | mask != all {
                            row[k / 32] &= !(1 << (k % 32));
                        }
                    }
                }
            }
        }
        Ok(Some(rows))
    }

    /// Evaluate two fixed, player-chosen slots on one board evaluation. The
    /// caller supplies the full domains from `spell_target_domains` on this
    /// same cut, in the desired presentation order. Return `None` when the
    /// caller must probe full actions instead.
    ///
    /// # Errors
    /// Propagates characteristic and aggregate constraint evaluation errors.
    pub fn spell_target_pair_rows(
        &self,
        actor: SeatId,
        spec: &MultiTargetSpec,
        domains: &[TargetSlotDomain],
        chosen_x: Option<&RulesInteger>,
    ) -> Result<Option<Vec<Vec<bool>>>, EffectError> {
        let [first, second] = domains else {
            return Ok(None);
        };
        let current = self.evaluated_characteristics_shared()?;
        if spec.slots.len() != 2
            || !first.relations.is_empty()
            || second.relations.iter().any(|r| r.referenced_slot() != 0)
            || !self.fixed_slots_share_price(spec, &current)
        {
            return Ok(None);
        }
        let mut rows = Vec::with_capacity(first.targets.len());
        let mut reachable = BTreeSet::new();
        let requirements = self.must_target_sets(actor, &current);
        for &a in &first.targets {
            let mut row = Vec::with_capacity(second.targets.len());
            for &b in &second.targets {
                let legal =
                    self.singleton_assignment_matches(actor, spec, &[a, b], chosen_x, &current)?;
                if legal && !requirements.is_empty() {
                    reachable.extend([a, b]);
                }
                row.push(legal);
            }
            rows.push(row);
        }
        // As in bind_spell_slots, a required set applies only if some
        // complete assignment can hit it, before imposing other requirements.
        let Some((masks, all)) = Self::reachable_requirement_masks(requirements, &reachable) else {
            return Ok(None);
        };
        if all != 0 {
            let mask = |target| masks.get(target).copied().unwrap_or(0);
            for (row, a) in rows.iter_mut().zip(&first.targets) {
                for (legal, b) in row.iter_mut().zip(&second.targets) {
                    *legal &= mask(a) | mask(b) == all;
                }
            }
        }
        Ok(Some(rows))
    }

    /// Bind the same target clauses and resolution metadata for a normal
    /// spell and for a copy of a card cast during another resolution.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_spell_slots(
        &self,
        multi_spec: &MultiTargetSpec,
        payment: &crate::mana::CastingPayment,
        actor: SeatId,
        spell: ObjectId,
        current_spell: &ObjectCharacteristics,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        current: &EvaluatedCharacteristics,
        payload: &mut StackPayload,
    ) -> Result<(Vec<TargetClause>, Vec<TargetChoice>, bool), EffectError> {
        let protection = protection::ProtectionSource::from(current_spell).with_controller(actor);
        let source_ctx = TargetSourceContext {
            id: Some(spell),
            names: Some(&current_spell.current_names),
            related_player: None,
        };
        let captured = self.validate_and_capture_multi_targets(
            multi_spec,
            &payment.slot_targets,
            &payment.target_division,
            actor,
            source_ctx,
            &protection,
            payment.chosen_x.as_ref(),
            kicker_count,
            kicker_counts,
            current,
            None,
        )?;
        // An at-least-one requirement applies to the whole announcement.
        // All groups have already passed their own target and division checks.
        for targets in self.must_target_sets(actor, current) {
            if captured.choices.iter().any(|c| targets.contains(&c.target)) {
                continue;
            }
            // The player chose counts before choosing targets. Preserve those
            // counts on the expanded clauses, including skipped clauses. The
            // submitted vectors can also be grouped by printed slot.
            let mut clauses = captured.slot_clauses.clone();
            let mut domains = Vec::with_capacity(clauses.len());
            let mut candidate_exists = false;
            for clause in &mut clauses {
                let picked = captured
                    .choices
                    .iter()
                    .filter(|choice| choice.clause == clause.clause_id)
                    .map(|choice| choice.target)
                    .collect::<Vec<_>>();
                clause.min = picked.len();
                clause.max = picked.len();
                let mut domain = if picked.is_empty()
                    || single_target_kind_is_at_random(clause.kind)
                    || clause.chooser.is_some()
                        && captured
                            .choices
                            .iter()
                            .filter(|choice| choice.clause == clause.clause_id)
                            .any(|choice| {
                                captured.target_controllers.get(&choice.id) != Some(&actor)
                            }) {
                    picked
                } else {
                    self.collect_single_target_candidates(
                        clause,
                        actor,
                        source_ctx,
                        &protection,
                        current,
                        None,
                    )
                };
                domain.sort_by_key(|t| !targets.contains(t));
                candidate_exists |= domain.first().is_some_and(|t| targets.contains(t));
                domains.push(domain);
            }
            if !candidate_exists {
                continue;
            }
            // Independent clauses can substitute one legal candidate directly.
            // Related clauses need a complete alternative, not just a type match.
            if (multi_spec.constraints.is_empty() && clauses.iter().all(|c| c.relations.is_empty()))
                || self.has_legal_multi_target_assignment(
                    &clauses,
                    &domains,
                    &multi_spec.constraints,
                    Some(&targets),
                    actor,
                    payment.chosen_x.as_ref(),
                    current,
                )?
            {
                return Err(EffectError::IllegalTarget);
            }
        }
        let StackPayload::Instructions(bound) = payload else {
            return Err(EffectError::InconsistentProgram);
        };
        bound.slot_bindings = captured.slot_bindings;
        bound.slot_clauses = captured.slot_clauses;
        bound.slot_target_lki = captured.slot_target_lki;
        bound.target_division.extend(captured.target_division);
        bound.target_controllers.extend(captured.target_controllers);
        Ok((
            captured.clauses,
            captured.choices,
            captured.selected_at_random,
        ))
    }

    /// Validate caller-supplied `slot_targets` (and optional `target_division`) against `spec`
    /// and construct [`CapturedMultiTargets`] ready for `TargetPlan::capture` and stack storage.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn validate_and_capture_multi_targets(
        &self,
        spec: &MultiTargetSpec,
        slot_targets: &[Vec<TargetRef>],
        target_division: &[RulesInteger],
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
        target_division: &[RulesInteger],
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
                        clause,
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
                        clause,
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
            let total = self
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
                if !total.is_divided_between(division_choice_ids.len(), target_division) {
                    return Err(EffectError::InvalidCastResource);
                }
                for (tid, share) in division_choice_ids
                    .into_iter()
                    .zip(target_division.iter().cloned())
                {
                    division_map.insert(tid, share);
                }
            }
            // Record explicit 0 shares for non-division slots (e.g. Fiery Justice's slot 1
            // opponent) so `DamageTargetQuery::Divided` / `CounterOp::Distribute` never falls back
            // to assigning damage/counters to targets outside `spec.division_slot`.
            for choice in &choices {
                division_map.entry(choice.id).or_insert_with(|| 0.into());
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
                        clause,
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
                    clause,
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
    fn announced_x_targets_use_live_unbounded_stats_and_keep_alternatives() {
        use crate::program::{
            Comparison, DynamicStatAnchor, ManaValueFilter, ObjectClause, PowerFilter, TargetZone,
            ToughnessFilter,
        };
        let game = tr::world(
            tr::vocabulary(),
            vec![
                tr::card(1, vanilla(32767, 2), true),
                tr::card(2, vanilla(32768, 65536), true),
            ],
            vec![CardId(1), CardId(2)],
        );
        let window = game.execution();
        let current = window.evaluated_characteristics_shared().unwrap();
        let targets = [
            TargetRef::Object(tr::object(&game, 1)),
            TargetRef::Object(tr::object(&game, 2)),
        ];
        let recipients = |filter: ObjectFilter, x: RulesInteger| {
            let spec = MultiTargetSpec::new(vec![TargetSlotSpec::single(
                SingleTargetKind::Object {
                    zone: TargetZone::Battlefield,
                    filter,
                },
                BindingId(0),
            )]);
            let domain = window
                .multi_target_slot_domains(
                    &spec,
                    P0,
                    TargetSourceContext::default(),
                    &protection::ProtectionSource::default(),
                    Some(&x),
                    0,
                    &BTreeMap::new(),
                    &current,
                    None,
                )
                .unwrap()
                .map_or_else(Vec::new, |mut domains| domains.remove(0).targets);
            for candidate in targets {
                let submitted = window.validate_and_capture_multi_targets(
                    &spec,
                    &[vec![candidate]],
                    &[],
                    P0,
                    TargetSourceContext::default(),
                    &protection::ProtectionSource::default(),
                    Some(&x),
                    0,
                    &BTreeMap::new(),
                    &current,
                    None,
                );
                assert_eq!(submitted.is_ok(), domain.contains(&candidate));
            }
            domain
        };
        let mut first = ObjectClause::creature();
        first.power = PowerFilter::EqualX;
        assert_eq!(
            recipients(ObjectFilter::Clause(first), 32768.into()),
            vec![targets[1]]
        );
        let mut second = ObjectClause::creature();
        second.toughness = ToughnessFilter::EqualX;
        assert_eq!(
            recipients(ObjectFilter::Clause(second), 65536.into()),
            vec![targets[1]]
        );
        second.mana_value = ManaValueFilter::CompareAnchor {
            op: Comparison::Less,
            anchor: DynamicStatAnchor::ChosenX,
        };
        second.toughness = ToughnessFilter::Any;
        assert!(recipients(ObjectFilter::Clause(second), 0.into()).is_empty());
        second.power = PowerFilter::CompareAnchor {
            op: Comparison::Equal,
            anchor: DynamicStatAnchor::ChosenXPlusOne,
        };
        assert_eq!(
            recipients(ObjectFilter::Either(first, second), 32767.into()).len(),
            2
        );
        let huge = RulesInteger::try_from("1000000000000000000000000000000000".to_owned()).unwrap();
        second.mana_value = ManaValueFilter::EqualX;
        second.power = PowerFilter::Any;
        assert!(recipients(ObjectFilter::Clause(second), huge.clone()).is_empty());
        assert!(
            ObjectFilter::Clause(second)
                .for_target_x(&huge, Some(&huge), None, None)
                .is_some()
        );
    }

    #[test]
    fn oversized_target_counts_cannot_turn_into_zero_picks() {
        let game = tr::world(
            tr::vocabulary(),
            vec![tr::card(1, vanilla(1, 1), true)],
            vec![CardId(1)],
        );
        let window = game.execution();
        let current = window.evaluated_characteristics_shared().unwrap();
        let huge = RulesInteger::try_from("1000000000000000000000000000000000".to_owned()).unwrap();
        let domain = |min, max| {
            let spec = MultiTargetSpec::new(vec![TargetSlotSpec::new(
                SingleTargetKind::SINGLE_CREATURE,
                min,
                max,
                BindingId(0),
            )]);
            window
                .multi_target_slot_domains(
                    &spec,
                    P0,
                    TargetSourceContext::default(),
                    &protection::ProtectionSource::default(),
                    Some(&huge),
                    0,
                    &BTreeMap::new(),
                    &current,
                    None,
                )
                .unwrap()
        };
        for bound in [
            TargetBound::ChosenX,
            TargetBound::Dynamic(Box::new(ValueExpr::Literal(huge.clone()))),
            TargetBound::AnyNumber,
        ] {
            if bound != TargetBound::AnyNumber {
                assert!(domain(bound.clone(), bound.clone()).is_none());
            }
            let up_to = domain(TargetBound::Fixed(0), bound).unwrap();
            assert_eq!((up_to[0].minimum, up_to[0].maximum), (0, 1));
        }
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

    fn must_target_board(per_opponent: bool, legal_bearer: bool) -> GameState {
        use crate::characteristics::{KeywordAbility, StaticAbilityId, StaticContinuousAbility};
        let v = Arc::new(
            CreatureTypeVocabulary::new("target-rules".into(), [7; 32], vec!["Flagbearer".into()])
                .unwrap(),
        );
        let subtype = v.resolve_label("Flagbearer").unwrap();
        let bearer = || {
            Program::creature(
                Some(ManaCost::free()),
                1.into(),
                1.into(),
                BTreeSet::from([subtype]),
            )
        };
        let mut source = bearer().with_printed_keywords([KeywordAbility::Shroud]);
        source.continuous = Some(Box::new(StaticContinuousAbility::MustTargetFilter {
            id: StaticAbilityId(1),
            chooser: crate::program::PlayerRelation::Opponent,
            filter: Box::new(ObjectFilter::any().with_subtype(subtype)),
        }));
        let creature =
            |id| TargetSlotSpec::single(SingleTargetKind::SINGLE_CREATURE, BindingId(id));
        let slots = if per_opponent {
            vec![creature(0).with_per_player(AffectedPlayers::EachOpponent)]
        } else {
            vec![
                creature(0),
                creature(1)
                    .with_relation(TargetSlotRelation::DistinctFromSlot(0))
                    .with_relation(TargetSlotRelation::SameControllerAsSlot(0)),
            ]
        };
        let effects = slots
            .iter()
            .map(|slot| {
                Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                    ObjectQuery::Bound(slot.bind_to),
                    ZoneSelection::All,
                    ZoneDest::exile(),
                )))
            })
            .collect();
        let spell = Program::instant(
            ManaCost::free(),
            ExecutableBody::new(BodyTarget::multi(MultiTargetSpec::new(slots)), effects),
        );
        let bf = |id, owner, program| {
            seed_card(
                id,
                owner,
                ObjectDestination::Battlefield { controller: owner },
                program,
            )
        };
        let mut cards = vec![
            bf(1, P0, bearer()),
            bf(2, P1, source),
            bf(3, P1, vanilla(2, 2)),
            bf(4, P2, vanilla(2, 2)),
            bf(5, P1, vanilla(2, 2)),
            seed_card(6, P0, ObjectDestination::Hand, validated(spell, &v)),
            seed_card(7, P0, ObjectDestination::LibraryTop, vanilla(1, 1)),
        ];
        let mut order = (1..=5).map(CardId).collect::<Vec<_>>();
        if legal_bearer {
            cards.push(bf(8, P2, bearer()));
            order.push(CardId(8));
        }
        world_three_player(v, cards, order)
    }

    #[test]
    fn late_only_power_bounds_include_negative_optional_extensions() {
        let mut cards = (1..=33)
            .map(|id| {
                seed_card(
                    id,
                    P1,
                    ObjectDestination::Battlefield { controller: P1 },
                    vanilla(if id == 33 { 8 } else { 1 }, 1),
                )
            })
            .collect::<Vec<_>>();
        cards.push(seed_card(
            34,
            P1,
            ObjectDestination::Battlefield { controller: P1 },
            vanilla(-7, 1),
        ));
        let game = world_three_player(tr::vocabulary(), cards, (1..=34).map(CardId).collect());
        let window = game.execution();
        let current = window.evaluated_characteristics_shared().unwrap();
        let domain = (1..=33)
            .map(|i| TargetRef::Object(tr::object(&game, i)))
            .collect::<Vec<_>>();
        let negative = [TargetRef::Object(tr::object(&game, 34))];
        let min = |n: i64| {
            TargetRelationConstraint::MinTotalPower(Box::new(crate::program::ValueExpr::Literal(
                n.into(),
            )))
        };
        let max = |n: i64| {
            TargetRelationConstraint::MaxTotalPower(Box::new(crate::program::ValueExpr::Literal(
                n.into(),
            )))
        };
        let bounds = window
            .announcement_power_bounds(
                &[max(1)],
                [(1, 1, &domain[..]), (0, 1, &negative[..])].into_iter(),
                P0,
                None,
                &current,
            )
            .unwrap()
            .unwrap();
        assert!(bounds.permits_prefix(0, &[vec![32], vec![]]));
        assert!(bounds.permits_prefix(1, &[vec![32], vec![0]]));
        assert!(!bounds.permits_prefix(2, &[vec![32], vec![]]));
        let clause = ExpandedSlotClause {
            clause_id: TargetClauseId(0),
            spec_slot_index: 0,
            chosen_x: None,
            kind: SingleTargetKind::SINGLE_CREATURE,
            min: 1,
            max: 1,
            bind_to: BindingId(0),
            relations: vec![],
            seat_scope: None,
            chooser: None,
        };
        let slots = (0..8).map(|_| clause.clone()).collect::<Vec<_>>();
        let mut domains = vec![domain; 8];
        {
            for limit in [64, 65] {
                assert_eq!(
                    window
                        .has_legal_multi_target_assignment(
                            &slots,
                            &domains,
                            &[min(limit)],
                            None,
                            P0,
                            None,
                            &current
                        )
                        .unwrap(),
                    limit == 64
                );
            }
            for row in &mut domains {
                row.reverse();
            }
            assert!(
                window
                    .has_legal_multi_target_assignment(
                        &slots,
                        &domains,
                        &[min(64)],
                        None,
                        P0,
                        None,
                        &current
                    )
                    .unwrap()
            );
        }
    }

    #[test]
    fn unrelated_combinations_cannot_exhaust_a_mandatory_target_search() {
        let mut cards = (1..=15)
            .map(|id| {
                let owner = if id == 1 { P2 } else { P1 };
                seed_card(
                    id,
                    owner,
                    ObjectDestination::Battlefield { controller: owner },
                    vanilla(1, 1),
                )
            })
            .collect::<Vec<_>>();
        cards.push(seed_card(
            16,
            P0,
            ObjectDestination::LibraryTop,
            vanilla(1, 1),
        ));
        let game = world_three_player(tr::vocabulary(), cards, (1..=15).map(CardId).collect());
        let window = game.execution();
        let current = window.evaluated_characteristics_shared().unwrap();
        let domain = (1..=15)
            .map(|id| TargetRef::Object(tr::object(&game, id)))
            .collect::<Vec<_>>();
        let clause = ExpandedSlotClause {
            clause_id: TargetClauseId(0),
            spec_slot_index: 0,
            chosen_x: None,
            kind: SingleTargetKind::SINGLE_CREATURE,
            min: 6,
            max: 6,
            bind_to: BindingId(0),
            relations: vec![],
            seat_scope: None,
            chooser: None,
        };
        let possible = |required| {
            window
                .has_legal_multi_target_assignment(
                    std::slice::from_ref(&clause),
                    std::slice::from_ref(&domain),
                    &[TargetRelationConstraint::SameController],
                    Some(&BTreeSet::from([required])),
                    P0,
                    None,
                    &current,
                )
                .unwrap()
        };
        // None of the 3,003 ordinary groups includes the lone opposing creature.
        assert!(!possible(domain[0]));
        assert!(possible(domain[1]));

        // Every six out of fifteen has total power six. Proving a minimum
        // of seven impossible takes more than the former 4096-node search.
        let feasible = |limit: i64, candidates: &[TargetRef], required| {
            window
                .has_legal_multi_target_assignment(
                    std::slice::from_ref(&clause),
                    &[candidates.to_vec()],
                    &[TargetRelationConstraint::MinTotalPower(Box::new(
                        crate::program::ValueExpr::Literal(limit.into()),
                    ))],
                    required,
                    P0,
                    None,
                    &current,
                )
                .unwrap()
        };
        let mut reordered = domain.clone();
        reordered.reverse();
        let obligations = BTreeSet::from([domain[0]]);
        for order in [&domain, &reordered] {
            assert!(!feasible(7, order, None));
            assert!(!feasible(7, order, Some(&obligations)));
            assert!(feasible(6, order, Some(&obligations)));
        }
    }

    #[test]
    fn must_target_search_skips_once_and_considers_nonempty_optional_picks() {
        let game = must_target_board(false, false);
        let window = game.execution();
        let current = window.evaluated_characteristics_shared().unwrap();
        let t = |id| TargetRef::Object(tr::object(&game, id));
        let required = BTreeSet::from([t(4)]);
        let optional = |index: u8| ExpandedSlotClause {
            clause_id: TargetClauseId(u32::from(index)),
            spec_slot_index: index,
            chosen_x: None,
            kind: SingleTargetKind::SINGLE_CREATURE,
            min: 0,
            max: 1,
            bind_to: BindingId(0),
            relations: vec![],
            seat_scope: None,
            chooser: None,
        };
        let possible = |clauses: &[ExpandedSlotClause], domains: &[Vec<TargetRef>]| {
            window
                .has_legal_multi_target_assignment(
                    clauses,
                    domains,
                    &[],
                    Some(&required),
                    P0,
                    None,
                    &current,
                )
                .unwrap()
        };
        assert!(possible(&[optional(0)], &[vec![t(3), t(4)]]));
        // Each empty optional clause has exactly one continuation. Visiting
        // its skip twice exhausts the search before proving the pair illegal.
        let mut clauses = (0..14).map(optional).collect::<Vec<_>>();
        let mut domains = vec![vec![]; clauses.len()];
        clauses[12].min = 1;
        clauses[13].min = 1;
        clauses[13].relations = vec![TargetSlotRelation::SameControllerAsSlot(12)];
        domains[12] = vec![t(3)];
        domains[13] = vec![t(4)];
        assert!(!possible(&clauses, &domains));
        domains[12] = vec![t(4)];
        assert!(possible(&clauses, &domains));
    }

    #[test]
    fn must_target_respects_expanded_opponent_clauses_and_shroud() {
        for legal_bearer in [false, true] {
            let game = must_target_board(true, legal_bearer);
            let t = |id| TargetRef::Object(tr::object(&game, id));
            let before = game.basis().clone();
            for picks in [vec![vec![t(3)], vec![t(4)]], vec![vec![t(3), t(4)]]] {
                assert_eq!(cast_with_slots(&game, P0, 6, picks).is_ok(), !legal_bearer);
            }
            assert!(cast_with_slots(&game, P0, 6, vec![vec![t(2)], vec![t(4)]]).is_err());
            assert!(cast_with_slots(&game, P0, 6, vec![vec![t(1)], vec![t(4)]]).is_err());
            assert_eq!(game.basis(), &before);
            if legal_bearer {
                assert!(cast_with_slots(&game, P0, 6, vec![vec![t(3)], vec![t(8)]]).is_ok());
            }
        }
    }

    #[test]
    fn must_target_requires_a_complete_related_assignment() {
        for legal_bearer in [false, true] {
            let game = must_target_board(false, legal_bearer);
            let t = |id| TargetRef::Object(tr::object(&game, id));
            // P0's only creature cannot form a distinct pair. If P2 also
            // has a Flagbearer, changing both targets satisfies the rule.
            assert_eq!(
                cast_with_slots(&game, P0, 6, vec![vec![t(3)], vec![t(5)]]).is_ok(),
                !legal_bearer
            );
            if legal_bearer {
                assert!(cast_with_slots(&game, P0, 6, vec![vec![t(8)], vec![t(4)]]).is_ok());
            }
        }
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
