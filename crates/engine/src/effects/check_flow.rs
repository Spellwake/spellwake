//! One suspendable supported state-check process and ordinary cleanup sequence.
mod departure;
mod legend;
mod replacements;
use replacements::CheckMoves;

type FixedClauseDomains = ((usize, usize), Vec<TargetRef>);

fn body_has_fixed_target_clauses(body: &ExecutableBody) -> bool {
    body.instructions
        .iter()
        .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
}

#[cfg(test)]
mod tests;
use super::*;
use crate::{
    checks::{
        CheckBoundary, CheckChoice, CheckChoiceRecord, CheckEventId, CheckMoveCause,
        CheckMoveRecord, CleanupDiscardChoice, GraveyardOrderChoice, LegendChoice, LegendConflict,
        LegendConflictId,
    },
    object_identity::GameObject,
    occurrence::{
        EventCause, MarkedDamageRemoval, PlacementWaveId, PlayerLossReason, RulesOccurrence,
        RulesRecord, StateBasedMoveReason, StateBasedMoveReasons, TriggerError, TriggerPlacement,
        TriggerRemovalReason, ZoneReason,
    },
    stack_window::OrderedTrigger,
    turn::TurnStage,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CheckProcess {
    cleanup_seat: Option<SeatId>,
    boundary: CheckBoundary,
    event: CheckEventId,
    performed: bool,
    phase: CheckPhase,
}
#[derive(Debug, Clone, PartialEq, Eq)]
enum CheckPhase {
    Discard {
        player: SeatId,
        domain: Vec<ObjectId>,
        required: usize,
    },
    DiscardSelection {
        player: SeatId,
        domain: Vec<ObjectId>,
        required: usize,
    },
    CleanupMoves {
        player: SeatId,
        domain: Vec<ObjectId>,
        required: usize,
        selected: Vec<ObjectId>,
        moves: CheckMoves,
    },
    Observe,
    Sector {
        player: SeatId,
        creature: ObjectId,
    },
    Actions(Box<StateActions>),
    Placement(PlacementCursor),
}
/// Frozen cohort references only. WaitingInstance remains the sole body/capture owner.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlacementCursor {
    wave: PlacementWaveId,
    groups: Vec<(SeatId, Vec<TriggerInstanceId>)>,
    player: usize,
    stage: PlacementStage,
}
/// The accepted order contains references; waiting retains the body and causes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PlacementStage {
    Ordering,
    Placing {
        order: Vec<TriggerInstanceId>,
        position: usize,
    },
    Targets {
        order: Vec<TriggerInstanceId>,
        position: usize,
        entry: StackEntryId,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct GraveyardGroup {
    owner: SeatId,
    entrants: Vec<ObjectId>,
    order: Option<Vec<ObjectId>>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct StagedLegend {
    conflict: LegendConflict,
    keep: Option<ObjectId>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct StateMovements {
    dead: BTreeMap<ObjectId, StateBasedMoveReasons>,
    moves: CheckMoves,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct CommanderGroup {
    owner: SeatId,
    domain: Vec<ObjectId>,
    selected: Option<Vec<ObjectId>>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProtectorChange {
    battle: ObjectId,
    controller: SeatId,
    domain: Vec<SeatId>,
    selected: Option<SeatId>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct StateActions {
    protectors: Vec<ProtectorChange>,
    start_speed: BTreeSet<SeatId>,
    commanders: Vec<CommanderGroup>,
    detach: BTreeSet<ObjectId>,
    dead: BTreeMap<ObjectId, StateBasedMoveReasons>,
    cancellations: Vec<(ObjectId, PowerToughnessCounters)>,
    departed_copies: BTreeMap<StackEntryId, crate::stack_window::SpellCopyObject>,
    departed_tokens: BTreeSet<ObjectId>,
    losses: BTreeSet<SeatId>,
    legends: Vec<StagedLegend>,
    movements: Option<StateMovements>,
}
impl StateActions {
    fn is_empty(&self) -> bool {
        self.commanders.is_empty() && self.other_actions_empty()
    }
    fn other_actions_empty(&self) -> bool {
        self.start_speed.is_empty()
            && self.protectors.is_empty()
            && self.detach.is_empty()
            && self.dead.is_empty()
            && self.legends.is_empty()
            && self.cancellations.is_empty()
            && self.departed_copies.is_empty()
            && self.departed_tokens.is_empty()
            && self.losses.is_empty()
    }
}
impl EffectWindow {
    /// Start supported CR 117.5 checks without granting priority while choices remain.
    pub fn begin_checks(&self, expected: u64) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_check_boundary(CheckBoundary::Priority, None)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        let mut next = self.clone();
        next.revision = revision;
        next.pending_work = Some(PendingWork::Checks(CheckProcess {
            cleanup_seat: None,
            boundary: CheckBoundary::Priority,
            event: CheckEventId {
                started_revision: revision,
                pass: 0,
            },
            performed: false,
            phase: CheckPhase::Observe,
        }));
        next.progress_checks(CheckJournal::default(), RulesJournal::default(), None)
    }
    pub(crate) fn begin_cleanup(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        let boundary = CheckBoundary::Cleanup(turn.position());
        self.require_check_boundary(boundary, Some(turn))?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        let (cleanup_seat, discard) = self.cleanup_discard_phase(None)?;
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        let phase = match discard {
            Some(phase) => phase,
            None => {
                next.cleanup_characteristics(turn, &mut append)?;
                CheckPhase::Observe
            }
        };
        next.pending_work = Some(PendingWork::Checks(CheckProcess {
            boundary,
            cleanup_seat,
            event: CheckEventId {
                started_revision: revision,
                pass: u64::from(phase == CheckPhase::Observe),
            },
            performed: false,
            phase,
        }));
        next.progress_checks(CheckJournal::default(), append, Some(turn))
    }
    fn require_check_boundary(
        &self,
        boundary: CheckBoundary,
        turn: Option<&TurnScheduler>,
    ) -> Result<(), EffectError> {
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        match boundary {
            CheckBoundary::Priority
                if matches!(
                    self.window.phase(),
                    WindowPhase::Priority(PriorityPhase::RequiresChecks { .. })
                ) =>
            {
                Ok(())
            }
            CheckBoundary::Cleanup(position)
                if self.window.phase() == WindowPhase::TurnWork
                    && self.window.entries().is_empty()
                    && turn.is_some_and(|t| {
                        t.position() == position && t.stage() == TurnStage::Work(TurnWork::Cleanup)
                    }) =>
            {
                Ok(())
            }
            _ => Err(EffectError::WrongPhase),
        }
    }
    fn cleanup_discard_count_for(
        &self,
        player: SeatId,
        cards_in_hand: usize,
    ) -> Result<usize, EffectError> {
        let Some(max_hand_size) = self.effective_max_hand_size(player)? else {
            return Ok(0);
        };
        Ok(cards_in_hand.saturating_sub(max_hand_size))
    }

    /// Compute `player`'s effective maximum hand size (`None` = no maximum hand size, CR 402.2).
    pub fn effective_max_hand_size(&self, active: SeatId) -> Result<Option<usize>, EffectError> {
        let emblem_ts = self
            .characteristics
            .emblems
            .values()
            .filter(|emblem| match &emblem.definition {
                crate::emblem::EmblemDefinition::UnlimitedHandWithGraveyardReturn => {
                    emblem.controller == active
                }
                crate::emblem::EmblemDefinition::Authored { continuous, .. } => {
                    continuous.iter().any(|ab| match ab {
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                            ..
                        } => emblem.controller == active,
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule:
                                crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                            ..
                        } => true,
                        _ => false,
                    })
                }
                _ => false,
            })
            .map(|emblem| emblem.timestamp)
            .max();
        let evaluated = self.evaluated_characteristics()?;
        let temp_no_limit_ts = self
            .temporary_rules
            .iter()
            .filter(|rule_entry| {
                self.active_temporary_static(rule_entry, &evaluated)
                    .is_some_and(|ability| match ability {
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                            ..
                        } => rule_entry.controller == active,
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule:
                                crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                            ..
                        } => true,
                        _ => false,
                    })
            })
            .map(|rule_entry| rule_entry.timestamp)
            .max();
        // CR 402.2 / CR 613.11: All continuous effects setting a player's maximum hand size
        // (both finite values like Null Profusion and "no maximum hand size" from permanents,
        // emblems, or resolving spells) compete in true timestamp order — latest wins.
        let mut best_setting: Option<(
            crate::characteristics::CharacteristicTimestamp,
            Option<usize>,
        )> = None;
        for ts in [
            emblem_ts,
            temp_no_limit_ts,
            self.characteristics
                .no_max_hand_size_players
                .get(&active)
                .copied(),
        ]
        .into_iter()
        .flatten()
        {
            if best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts) {
                best_setting = Some((ts, None));
            }
        }
        for object in evaluated.objects.values() {
            if object.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(ctrl) = object.controller else {
                continue;
            };
            for ability in object
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&object.printed_text.additional_battlefield_abilities)
            {
                let is_active = object.abilities.continuous == Some(ability.id())
                    || object
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !is_active {
                    continue;
                }
                match ability {
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                        ..
                    } if ctrl == active => {
                        if let Some(ts) = self.characteristics.object_timestamp(object.object)
                            && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                        {
                            best_setting = Some((ts, None));
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                        ..
                    } => {
                        if let Some(ts) = self.characteristics.object_timestamp(object.object)
                            && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                        {
                            best_setting = Some((ts, None));
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::MaxHandSize(limit),
                        ..
                    } if ctrl == active => {
                        if let Some(ts) = self.characteristics.object_timestamp(object.object)
                            && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                        {
                            best_setting = Some((ts, Some(usize::from(*limit))));
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule:
                            crate::characteristics::StaticDrawRule::MaxHandSizeExpr { player, value },
                        ..
                    } => {
                        let applies = self.affected_players_matches(
                            player,
                            ctrl,
                            Some(object.object),
                            active,
                        );
                        if applies
                            && let Some(ts) = self.characteristics.object_timestamp(object.object)
                            && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                        {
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
                                source: object.object,
                                controller: ctrl,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: Some(active),
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            let val = crate::characteristics::eval_world_value_expr(&ctx, value);
                            let limit = val.to_usize().unwrap_or(0);
                            best_setting = Some((ts, Some(limit)));
                        }
                    }
                    _ => {}
                }
            }
        }
        let base_limit = match best_setting {
            Some((_, None)) => return Ok(None),
            Some((_, Some(limit))) => limit,
            None => 7,
        };
        let delta = self.max_hand_size_delta(active)?;
        let adjusted = i64::try_from(base_limit)
            .unwrap_or(i64::MAX)
            .saturating_add(i64::from(delta))
            .max(0);
        let max_hand_size = usize::try_from(adjusted).unwrap_or(0);
        Ok(Some(max_hand_size))
    }
    fn cleanup_seat(&self) -> SeatId {
        match &self.pending_work {
            Some(PendingWork::Checks(process)) => match &process.phase {
                CheckPhase::Discard { player, .. }
                | CheckPhase::DiscardSelection { player, .. }
                | CheckPhase::CleanupMoves { player, .. } => *player,
                _ => process.cleanup_seat.unwrap_or(self.window.active_player()),
            },
            _ => self.window.active_player(),
        }
    }
    fn cleanup_hand_for(&self, player: SeatId) -> Vec<ObjectId> {
        self.window
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(player) && c.card_id().is_some())
            .map(GameObject::id)
            .collect()
    }
    // Each active player discards from their own hand. Keep the chooser
    // stable across replacement choices and expire turn effects only once.
    fn cleanup_discard_phase(
        &self,
        after: Option<SeatId>,
    ) -> Result<(Option<SeatId>, Option<CheckPhase>), EffectError> {
        let mut ready = after.is_none();
        for &player in self.window.participants() {
            if !ready {
                ready = after == Some(player);
                continue;
            }
            if !(self.window.is_active(player) || self.window.is_active_seat(player)) {
                continue;
            }
            let domain = self.cleanup_hand_for(player);
            let required = self.cleanup_discard_count_for(player, domain.len())?;
            if required == 0 {
                continue;
            }
            let phase = if self.has_cleanup_replacement_source()? {
                CheckPhase::DiscardSelection {
                    player,
                    domain,
                    required,
                }
            } else {
                CheckPhase::Discard {
                    player,
                    domain,
                    required,
                }
            };
            return Ok((Some(player), Some(phase)));
        }
        Ok((None, None))
    }
    fn finish_cleanup_discard(
        &mut self,
        turn: &TurnScheduler,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let (seat, phase) = self.cleanup_discard_phase(Some(self.cleanup_seat()))?;
        if let Some(phase) = phase {
            let process = self.check_process_mut()?;
            process.cleanup_seat = seat;
            process.phase = phase;
        } else {
            self.cleanup_characteristics(turn, append)?;
            let process = self.check_process_mut()?;
            process.cleanup_seat = None;
            process.event.pass = process
                .event
                .pass
                .checked_add(1)
                .ok_or(CheckError::IterationExhausted)?;
            process.phase = CheckPhase::Observe;
        }
        Ok(())
    }
    fn check_process(&self) -> Result<&CheckProcess, EffectError> {
        match &self.pending_work {
            Some(PendingWork::Checks(process)) => Ok(process),
            _ => Err(EffectError::WrongPhase),
        }
    }
    fn check_process_mut(&mut self) -> Result<&mut CheckProcess, EffectError> {
        match &mut self.pending_work {
            Some(PendingWork::Checks(process)) => Ok(process),
            _ => Err(EffectError::WrongPhase),
        }
    }
    fn current_check_decision(&self) -> Result<CheckDecision, EffectError> {
        let process = self.check_process()?;
        match &process.phase {
            CheckPhase::Discard {
                player,
                domain,
                required,
            }
            | CheckPhase::DiscardSelection {
                player,
                domain,
                required,
            } => {
                if self.cleanup_hand_for(*player) != *domain
                    || self.cleanup_discard_count_for(*player, domain.len())? != *required
                {
                    return Err(CheckError::WrongFrame.into());
                }
                let frame = CleanupDiscardChoice {
                    player: *player,
                    revision: self.revision,
                    boundary: process.boundary,
                    event: process.event,
                    domain: domain.clone(),
                    required: *required,
                };
                Ok(
                    if matches!(process.phase, CheckPhase::DiscardSelection { .. }) {
                        CheckDecision::CleanupSelect(frame)
                    } else {
                        CheckDecision::CleanupDiscard(frame)
                    },
                )
            }
            CheckPhase::Actions(actions) => {
                self.validate_state_actions(actions, process.event)?;
                for controller in self.window.apnap_players()? {
                    if let Some(change) = actions
                        .protectors
                        .iter()
                        .find(|p| p.controller == controller && p.selected.is_none())
                    {
                        return Ok(CheckDecision::BattleProtector(
                            crate::checks::BattleProtectorChoice {
                                player: controller,
                                revision: self.revision,
                                boundary: process.boundary,
                                event: process.event,
                                battle: change.battle,
                                domain: change.domain.clone(),
                            },
                        ));
                    }
                    if let Some(group) = actions
                        .commanders
                        .iter()
                        .find(|group| group.owner == controller && group.selected.is_none())
                    {
                        return Ok(CheckDecision::ReturnCommanders(
                            crate::checks::CheckObjectDomain {
                                player: group.owner,
                                revision: self.revision,
                                boundary: process.boundary,
                                event: process.event,
                                domain: group.domain.clone(),
                            },
                        ));
                    }
                    if actions
                        .legends
                        .iter()
                        .any(|row| row.conflict.id.controller == controller && row.keep.is_none())
                    {
                        return Ok(CheckDecision::Legend(LegendChoice {
                            player: controller,
                            revision: self.revision,
                            boundary: process.boundary,
                            event: process.event,
                            conflicts: actions
                                .legends
                                .iter()
                                .filter(|s| {
                                    s.keep.is_none() && s.conflict.id.controller == controller
                                })
                                .map(|s| s.conflict.clone())
                                .collect(),
                        }));
                    }
                }
                let movements = actions.movements.as_ref().ok_or(EffectError::WrongPhase)?;
                self.authorize_state_movements(actions, movements, process)?;
                let group = movements
                    .moves
                    .order_group()
                    .ok_or(EffectError::WrongPhase)?;
                Ok(CheckDecision::GraveyardOrder(GraveyardOrderChoice {
                    player: group.owner,
                    revision: self.revision,
                    boundary: process.boundary,
                    event: process.event,
                    domain: group.entrants.clone(),
                }))
            }
            CheckPhase::CleanupMoves {
                player,
                domain,
                required,
                selected,
                moves,
            } => {
                self.authorize_cleanup_moves(*player, domain, *required, selected, moves, process)?;
                let group = moves.order_group().ok_or(EffectError::WrongPhase)?;
                Ok(CheckDecision::GraveyardOrder(GraveyardOrderChoice {
                    player: group.owner,
                    revision: self.revision,
                    boundary: process.boundary,
                    event: process.event,
                    domain: group.entrants.clone(),
                }))
            }
            CheckPhase::Sector { player, creature } => Ok(CheckDecision::AssignSector(
                crate::checks::CheckObjectDomain {
                    player: *player,
                    revision: self.revision,
                    boundary: process.boundary,
                    event: process.event,
                    domain: vec![*creature],
                },
            )),
            CheckPhase::Observe | CheckPhase::Placement(_) => Err(EffectError::WrongPhase),
        }
    }
    pub(super) fn resume_checks(
        &self,
        expected: u64,
        frame: &CheckDecision,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_check_boundary(frame.boundary(), turn)?;
        if frame.revision() != self.revision || &self.current_check_decision()? != frame {
            return Err(CheckError::WrongFrame.into());
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let choice = match (frame, reply) {
            (CheckDecision::AssignSector(f), DecisionReply::OptionIndex(sector @ 0..=2)) => {
                let [creature] = f.domain() else {
                    return Err(CheckError::WrongFrame.into());
                };
                CheckChoice::AssignSector {
                    creature: *creature,
                    sector,
                }
            }
            (CheckDecision::CleanupSelect(f), DecisionReply::Discard(rows)) => {
                if rows.len() != f.required() || !valid_subset(&rows, f.domain()) {
                    return Err(CheckError::InvalidDiscard.into());
                }
                CheckChoice::CleanupSelected { selected: rows }
            }
            (CheckDecision::CleanupDiscard(f), DecisionReply::Discard(rows)) => {
                if rows.len() != f.required() || !valid_subset(&rows, f.domain()) {
                    return Err(CheckError::InvalidDiscard.into());
                }
                CheckChoice::CleanupDiscard { ordered: rows }
            }
            (CheckDecision::BattleProtector(frame), DecisionReply::OpponentChoice(protector)) => {
                if !frame.domain().contains(&protector) {
                    return Err(CheckError::InvalidBattleProtector.into());
                }
                CheckChoice::BattleProtector {
                    battle: frame.battle(),
                    protector,
                }
            }
            (CheckDecision::ReturnCommanders(frame), DecisionReply::ReturnCommanders(selected)) => {
                if !valid_subset(&selected, frame.domain()) {
                    return Err(CheckError::InvalidCommanderSelection.into());
                }
                CheckChoice::ReturnCommanders { selected }
            }
            (CheckDecision::GraveyardOrder(f), DecisionReply::OrderGraveyard(rows)) => {
                if rows.len() != f.domain().len() || !valid_subset(&rows, f.domain()) {
                    return Err(CheckError::InvalidGraveyardOrder.into());
                }
                CheckChoice::GraveyardOrder { ordered: rows }
            }
            (CheckDecision::Legend(f), DecisionReply::KeepLegend { conflict, keep }) => {
                let selected = f
                    .conflicts()
                    .iter()
                    .find(|c| c.id() == conflict)
                    .ok_or(CheckError::InvalidLegendConflict)?;
                if !selected.domain().contains(&keep) {
                    return Err(CheckError::InvalidLegendKeep.into());
                }
                CheckChoice::LegendKeep {
                    conflict,
                    domain: selected.domain().to_vec(),
                    keep,
                }
            }
            _ => return Err(EffectError::WrongDecisionKind),
        };
        let mut next = self.clone();
        next.revision = revision;
        let mut journal = CheckJournal::default();
        let mut append = RulesJournal::default();
        journal.choices.push(CheckChoiceRecord {
            event: frame.event(),
            boundary: frame.boundary(),
            player: actor,
            choice: choice.clone(),
        });
        match choice {
            CheckChoice::AssignSector { creature, sector } => {
                next.object_tags.set(
                    creature,
                    crate::toolbox::TagKey::Partition(
                        crate::characteristics::CharacteristicState::SPACE_SECTOR_PARTITION_ID,
                    ),
                    crate::toolbox::TagValue::Int(i64::from(sector).into()),
                );
                let process = next.check_process_mut()?;
                process.phase = CheckPhase::Observe;
                process.performed = true;
            }
            CheckChoice::CleanupSelected { selected } => {
                let CheckPhase::DiscardSelection {
                    player,
                    domain,
                    required,
                } = &next.check_process()?.phase
                else {
                    return Err(CheckError::WrongFrame.into());
                };
                let (player, domain, required) = (*player, domain.clone(), *required);
                let moves = next.new_check_moves(
                    selected
                        .iter()
                        .map(|before| ZoneMoveIntent {
                            before: *before,
                            reason: ZoneReason::Discard { player },
                        })
                        .collect(),
                    EventCause::CleanupDiscard {
                        event: frame.event(),
                        boundary: frame.boundary(),
                    },
                    crate::program::ZoneActionKind::CleanupDiscard,
                )?;
                next.check_process_mut()?.phase = CheckPhase::CleanupMoves {
                    player,
                    domain,
                    required,
                    selected,
                    moves,
                };
            }
            CheckChoice::CleanupDiscard { ordered } => {
                let before = next.rules_snapshot(turn)?;
                let (window, moves) =
                    next.window
                        .record_cleanup_discards(next.window.revision(), actor, &ordered)?;
                next.window = window;
                next.emit_from(
                    EventCause::CleanupDiscard {
                        event: frame.event(),
                        boundary: frame.boundary(),
                    },
                    &before,
                    turn,
                    &mut append,
                    |previous, current, controllers| {
                        moves
                            .iter()
                            .map(|change| {
                                zone_occurrence_at(
                                    previous,
                                    current,
                                    change,
                                    ZoneReason::Discard { player: actor },
                                    controllers,
                                )
                            })
                            .collect()
                    },
                )?;
                for change in moves {
                    journal.moves.push(CheckMoveRecord {
                        event: frame.event(),
                        boundary: frame.boundary(),
                        cause: CheckMoveCause::CleanupDiscard,
                        before: change.before,
                        after: change.after,
                    });
                }
                next.finish_cleanup_discard(turn.ok_or(EffectError::WrongPhase)?, &mut append)?;
            }
            CheckChoice::BattleProtector { battle, protector } => {
                let CheckPhase::Actions(actions) = &mut next.check_process_mut()?.phase else {
                    return Err(EffectError::WrongPhase);
                };
                let change = actions
                    .protectors
                    .iter_mut()
                    .find(|p| p.battle == battle && p.controller == actor && p.selected.is_none())
                    .ok_or(CheckError::WrongFrame)?;
                change.selected = Some(protector);
            }
            CheckChoice::ReturnCommanders { selected } => {
                let CheckPhase::Actions(actions) = &mut next.check_process_mut()?.phase else {
                    return Err(EffectError::WrongPhase);
                };
                let group = actions
                    .commanders
                    .iter_mut()
                    .find(|g| g.owner == actor && g.selected.is_none())
                    .ok_or(CheckError::WrongFrame)?;
                group.selected = Some(selected);
            }
            CheckChoice::GraveyardOrder { ordered } => {
                let moves = match &mut next.check_process_mut()?.phase {
                    CheckPhase::Actions(actions) => {
                        &mut actions
                            .movements
                            .as_mut()
                            .ok_or(EffectError::WrongPhase)?
                            .moves
                    }
                    CheckPhase::CleanupMoves { moves, .. } => moves,
                    _ => return Err(EffectError::WrongPhase),
                };
                moves
                    .order_group_mut()
                    .ok_or(EffectError::WrongPhase)?
                    .order = Some(ordered);
            }
            CheckChoice::LegendKeep { conflict, keep, .. } => {
                let CheckPhase::Actions(actions) = &mut next.check_process_mut()?.phase else {
                    return Err(EffectError::WrongPhase);
                };
                let selected = actions
                    .legends
                    .iter_mut()
                    .find(|s| s.conflict.id == conflict && s.keep.is_none())
                    .ok_or(CheckError::InvalidLegendConflict)?;
                selected.keep = Some(keep);
            }
        }
        next.progress_checks(journal, append, turn)
    }
    fn cleanup_characteristics(
        &mut self,
        turn: &TurnScheduler,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let marks_removed = self
            .damage
            .iter()
            .filter(|(object, amount)| {
                **amount != 0.into()
                    && self
                        .window
                        .cards()
                        .get(**object)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
            })
            .map(|(object, previous)| MarkedDamageRemoval {
                object: *object,
                previous: previous.clone(),
            })
            .collect::<Vec<_>>();
        let mut active_team = self.active_team_seats();
        if active_team.is_empty() {
            active_team.push(self.window.active_player());
        }
        let number = turn.position().number;
        let staying_power_active = self.has_static_modifier(|rule| {
            matches!(
                rule,
                crate::characteristics::StaticModifierRule::UntilEndOfTurnEffectsDontEnd
            )
        });
        let expiring = !staying_power_active
            && (self.characteristics.effects().any(|effect| {
                effect
                    .duration
                    .expires_at_cleanup_for_team(&active_team, number)
            }) || self.characteristics.temporary_statics.values().any(|temp| {
                temp.duration
                    .expires_at_cleanup_for_team(&active_team, number)
            }));
        if !staying_power_active {
            self.floating_mana.end_turn_effects();
            self.state_tracks
                .clear_player_key_prefix("rolled_die_this_turn:");
            self.state_tracks
                .clear_player_key_prefix("v2:delayed-dmg-player:");
            self.state_tracks
                .clear_object_key_prefix("v2:do_this_once:");
            self.state_tracks.clear_object_key("noted_number_this_turn");
            self.characteristics
                .clear_object_state_track_key("noted_number_this_turn");
            self.damage_state.prevention_disallowed_this_turn = false;
            self.damage_state.unpreventable_sources_this_turn.clear();
            self.damage_state.turn_preventions.clear();
            self.damage_state.expire_reflecting_shields();
            self.flash_through_cleanup.clear();
            self.ignored_statics_this_turn.clear();
            self.granted_flashback.clear();
            self.granted_flashback_costs.clear();
            self.creatures_required_to_attack.clear();
            self.turn_attacking_chooser = None;
            self.turn_blocking_chooser = None;
            self.turn_camouflage_blockers = false;
            self.turn_vote_chooser = None;
            self.damage_exile_until_cleanup.clear();
            self.temporary_rules.retain(|rule| {
                !rule
                    .duration
                    .expires_at_cleanup_for_team(&active_team, number)
            });
            self.sync_stoned_players();
            self.timed_skip_steps.retain(|rule| {
                !rule
                    .duration
                    .expires_at_cleanup_for_team(&active_team, number)
            });
            self.timed_goads.retain(|tg| {
                !tg.duration
                    .expires_at_cleanup_for_team(&active_team, number)
            });
            self.forced_attack_targets.retain(|rule| {
                !rule
                    .duration
                    .expires_at_cleanup_for_team(&active_team, number)
            });
            self.triggers.expire_end_of_turn_watches();
            self.regeneration_shields.clear();
            self.damaged_cant_regenerate_this_turn.clear();
            self.half_prevention_shields.retain(|shield| {
                !shield
                    .duration
                    .expires_at_cleanup_for_team(&active_team, number)
            });
            self.card_play_permissions.retain(|grant| {
                !matches!(
                    grant.duration,
                    super::CardPlayDuration::ThroughTurn
                        | super::CardPlayDuration::DuringNextTurnActive(_)
                )
            });
        }
        let retained_damage_ids: BTreeSet<ObjectId> = if self.damage.is_empty()
            && self.damage_half.is_empty()
            && self.damage_pi.is_empty()
        {
            BTreeSet::new()
        } else {
            self.evaluated_characteristics()
                .map(|eval| {
                    eval.objects
                        .values()
                        .filter(|p| {
                            p.has_battlefield_rule(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::DamageRule {
                                        rule: crate::characteristics::StaticDamageRule::DamageNotRemovedDuringCleanup,
                                        ..
                                    }
                                )
                            })
                        })
                        .map(|p| p.object)
                        .collect()
                })
                .unwrap_or_default()
        };
        if !expiring && marks_removed.is_empty() && self.characteristics.saddled.is_empty() {
            if !staying_power_active {
                self.triggers
                    .expire_delayed_event_triggers_at_cleanup(&active_team, number);
            }
            self.damage.retain(|id, _| retained_damage_ids.contains(id));
            self.damage_by_source
                .retain(|id, _| retained_damage_ids.contains(id));
            self.damage_half
                .retain(|id, _| retained_damage_ids.contains(id));
            self.damage_pi
                .retain(|id, _| retained_damage_ids.contains(id));
            return Ok(());
        }
        let before = self.rules_snapshot(Some(turn))?;
        self.characteristics.saddled.clear();
        let suspended_ids: BTreeSet<crate::characteristics::ContinuousEffectId> = {
            let cards = self.window.cards();
            self.characteristics
                .suspended_turn_effects
                .retain(|&(_, keeper)| {
                    cards.get(keeper).is_some_and(|c| {
                        c.zone() == ObjectZone::Battlefield && c.tapped() == Some(true)
                    })
                });
            self.characteristics
                .suspended_turn_effects
                .iter()
                .map(|&(eid, _)| eid)
                .collect()
        };
        let expired_effects = if staying_power_active {
            Vec::new()
        } else {
            self.characteristics
                .expire_at_cleanup_excluding(&active_team, number, &suspended_ids)
        };
        self.damage.retain(|id, _| retained_damage_ids.contains(id));
        self.damage_by_source
            .retain(|id, _| retained_damage_ids.contains(id));
        self.damage_half
            .retain(|id, _| retained_damage_ids.contains(id));
        self.damage_pi
            .retain(|id, _| retained_damage_ids.contains(id));
        self.emit_from(
            EventCause::CleanupCharacteristics {
                position: turn.position(),
            },
            &before,
            Some(turn),
            append,
            |previous, current, _| {
                let appearances = characteristic_appearance_changes(
                    previous,
                    current,
                    current
                        .cards
                        .iter()
                        .filter(|card| card.zone() == ObjectZone::Battlefield)
                        .map(GameObject::id),
                )?
                .into_iter()
                .filter(|change| change.before != change.after)
                .collect();
                Ok(vec![RulesOccurrence::CleanupCharacteristics {
                    expired_effects,
                    marks_removed,
                    appearances,
                }])
            },
        )?;
        self.triggers
            .expire_delayed_event_triggers_at_cleanup(&active_team, number);
        Ok(())
    }
    fn same_trigger_placement_group(&self, group_chooser: SeatId, controller: SeatId) -> bool {
        group_chooser == controller
            || (self.table_variant.uses_shared_team_turns()
                && !self.seat_teams.is_empty()
                && crate::variants::are_teammates(&self.seat_teams, group_chooser, controller))
    }
    fn start_placement(&mut self) -> Result<(), EffectError> {
        let apnap: Vec<SeatId> = self.window.apnap_players()?.collect();
        let collect_for_seats = |seats: &[SeatId]| -> Vec<TriggerInstanceId> {
            self.triggers
                .waiting()
                .iter()
                .filter(|(_, waiting)| seats.contains(&waiting.controller))
                .map(|(id, _)| *id)
                .chain(
                    self.triggers
                        .speed_waiting()
                        .iter()
                        .filter_map(|(&id, seat)| seats.contains(seat).then_some(id)),
                )
                .chain(
                    self.triggers
                        .monarch_waiting()
                        .iter()
                        .filter_map(|(&id, (seat, _))| seats.contains(seat).then_some(id)),
                )
                .chain(
                    self.triggers
                        .emblem_waiting()
                        .iter()
                        .filter_map(|(&id, waiting)| {
                            seats.contains(&waiting.controller).then_some(id)
                        }),
                )
                .chain(
                    self.triggers
                        .delayed_copy_waiting()
                        .iter()
                        .filter_map(|(&id, (seat, _, _))| seats.contains(seat).then_some(id)),
                )
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        };
        let groups: Vec<(SeatId, Vec<TriggerInstanceId>)> =
            if self.table_variant.uses_shared_team_turns() && !self.seat_teams.is_empty() {
                // CR 805.7: In shared-team-turns games, a team orders all simultaneous triggers
                // controlled by its members together while each trigger retains its own controller.
                let mut seen_teams: Vec<crate::variants::TeamId> = Vec::new();
                let mut team_groups = Vec::new();
                for &player in &apnap {
                    if let Some(&team) = self.seat_teams.get(&player) {
                        if seen_teams.contains(&team) {
                            continue;
                        }
                        seen_teams.push(team);
                        let members: Vec<SeatId> = apnap
                            .iter()
                            .copied()
                            .filter(|s| self.seat_teams.get(s) == Some(&team))
                            .collect();
                        let chooser = members[0];
                        team_groups.push((chooser, collect_for_seats(&members)));
                    } else {
                        team_groups.push((player, collect_for_seats(&[player])));
                    }
                }
                team_groups
            } else {
                apnap
                    .into_iter()
                    .map(|player| (player, collect_for_seats(&[player])))
                    .collect()
            };
        if groups.iter().map(|(_, ids)| ids.len()).sum::<usize>() != self.triggers.waiting_count() {
            return Err(EffectError::InvalidSetup);
        }
        let (triggers, wave) = std::mem::take(&mut self.triggers).start_wave()?;
        *self.triggers = triggers;
        self.check_process_mut()?.phase = CheckPhase::Placement(PlacementCursor {
            wave,
            groups,
            player: 0,
            stage: PlacementStage::Ordering,
        });
        Ok(())
    }
    fn current_trigger_order(&self) -> Result<TriggerOrder, EffectError> {
        let process = self.check_process()?;
        let CheckPhase::Placement(cursor) = &process.phase else {
            return Err(EffectError::WrongPhase);
        };
        if cursor.stage != PlacementStage::Ordering {
            return Err(TriggerError::WrongOrderFrame.into());
        }
        let (chooser, instances) = cursor
            .groups
            .get(cursor.player)
            .ok_or(EffectError::WrongPhase)?;
        if instances.len() < 2
            || instances.windows(2).any(|ids| ids[0] >= ids[1])
            || instances.iter().any(|id| {
                self.triggers
                    .waiting_controller(*id)
                    .is_none_or(|ctrl| !self.same_trigger_placement_group(*chooser, ctrl))
            })
        {
            return Err(TriggerError::WrongOrderFrame.into());
        }
        Ok(TriggerOrder {
            revision: self.revision,
            boundary: process.boundary,
            event: process.event,
            wave: cursor.wave,
            chooser: *chooser,
            instances: instances.clone(),
        })
    }
    pub(super) fn resume_trigger_order(
        &self,
        expected: u64,
        frame: &TriggerOrder,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_check_boundary(frame.boundary(), turn)?;
        if frame.revision() != self.revision || &self.current_trigger_order()? != frame {
            return Err(TriggerError::WrongOrderFrame.into());
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::OrderTriggers(ordered) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        let unique = ordered.iter().copied().collect::<BTreeSet<_>>();
        if ordered.len() != frame.instances().len()
            || unique.len() != ordered.len()
            || unique.iter().any(|id| !frame.instances().contains(id))
        {
            return Err(TriggerError::InvalidTriggerOrder.into());
        }
        let mut next = self.clone();
        next.revision = revision;
        next.stage_trigger_order(ordered)?;
        next.progress_checks(CheckJournal::default(), RulesJournal::default(), turn)
    }
    fn stage_trigger_order(&mut self, order: Vec<TriggerInstanceId>) -> Result<(), EffectError> {
        let CheckPhase::Placement(cursor) = &mut self.check_process_mut()?.phase else {
            return Err(EffectError::WrongPhase);
        };
        let (_, domain) = cursor
            .groups
            .get(cursor.player)
            .ok_or(EffectError::WrongPhase)?;
        if cursor.stage != PlacementStage::Ordering
            || order.is_empty()
            || order.len() != domain.len()
            || order.iter().copied().collect::<BTreeSet<_>>() != domain.iter().copied().collect()
        {
            return Err(TriggerError::InvalidTriggerOrder.into());
        }
        cursor.stage = PlacementStage::Placing { order, position: 0 };
        Ok(())
    }
    fn placement_metadata(
        &self,
        order: &[TriggerInstanceId],
        position: usize,
        entry: StackEntryId,
    ) -> Result<TriggerPlacement, EffectError> {
        let CheckPhase::Placement(cursor) = &self.check_process()?.phase else {
            return Err(EffectError::WrongPhase);
        };
        let (group_chooser, cohort) = cursor
            .groups
            .get(cursor.player)
            .ok_or(EffectError::InconsistentProgram)?;
        let instance = *order
            .get(position)
            .ok_or(EffectError::InconsistentProgram)?;
        let actual = self
            .window
            .entries()
            .last()
            .ok_or(EffectError::InconsistentProgram)?;
        let actual_controller = self
            .triggers
            .waiting_controller(instance)
            .ok_or(EffectError::InconsistentProgram)?;
        let valid_source = if let Some(waiting) = self.triggers.waiting().get(&instance) {
            waiting.controller == actual_controller
                && matches!(actual.kind(), StackKind::TriggeredAbility { source } if source == &waiting.source.object)
        } else if let Some(waiting) = self.triggers.emblem_waiting().get(&instance) {
            waiting.controller == actual_controller
                && matches!(actual.kind(), StackKind::Emblem { emblem } if *emblem == waiting.emblem)
        } else if let Some((seat, original, _)) =
            self.triggers.delayed_copy_waiting().get(&instance)
        {
            *seat == actual_controller
                && matches!(actual.kind(), StackKind::DelayedCopy { original: actual } if actual == original)
        } else {
            false
        };
        if !cohort.contains(&instance)
            || !self.same_trigger_placement_group(*group_chooser, actual_controller)
            || !valid_source
            || actual.id() != entry
            || actual.controller() != actual_controller
        {
            return Err(EffectError::InconsistentProgram);
        }
        Ok(TriggerPlacement {
            instance,
            wave: cursor.wave,
            controller: actual_controller,
            position,
            entry,
        })
    }
    fn waiting_target_body(
        &self,
        id: TriggerInstanceId,
    ) -> Option<(
        &ExecutableBody,
        Option<&crate::occurrence::SupportedAppearance>,
    )> {
        if let Some(waiting) = self.triggers.waiting().get(&id) {
            Some((&waiting.body, Some(&waiting.source)))
        } else {
            self.triggers
                .emblem_waiting()
                .get(&id)
                .map(|waiting| (&waiting.body, None))
        }
    }

    fn bound_trigger_fixed_clause_body(
        &self,
        body: &ExecutableBody,
        instance: TriggerInstanceId,
        source: Option<&crate::occurrence::SupportedAppearance>,
    ) -> Result<ExecutableBody, EffectError> {
        let mut bound = body.clone();
        let Some(src) = source else {
            return Ok(bound);
        };
        let related_player = self.triggers.waiting().get(&instance).and_then(|waiting| {
            let first = waiting.causes.members().first()?.related_player?;
            waiting
                .causes
                .members()
                .iter()
                .all(|member| member.related_player == Some(first))
                .then_some(first)
        });
        for op in &mut bound.instructions {
            if let Instruction::FixedTargetClause(clause) = op {
                *clause.target = clause.target.clone().with_ability_source(src.object.id());
                if let BodyTarget::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    filter,
                } = &mut *clause.target
                    && filter.has_related_player()
                {
                    let player = related_player.ok_or(EffectError::InconsistentProgram)?;
                    *filter = filter.bind_related_player(player);
                }
            }
        }
        Ok(bound)
    }

    fn trigger_fixed_clause_domains(
        &self,
        body: &ExecutableBody,
        controller: SeatId,
        source: Option<&crate::occurrence::SupportedAppearance>,
        excluding_entry: Option<StackEntryId>,
    ) -> Result<Option<FixedClauseDomains>, EffectError> {
        let mut per_clause: Vec<Vec<TargetRef>> = Vec::new();
        let mut min_total = 0usize;
        let mut max_total = 0usize;
        let evaluated = self.evaluated_characteristics()?;
        for op in &body.instructions {
            if let Instruction::FixedTargetClause(clause) = op {
                let (min, max) =
                    clause
                        .permanent_target_bounds()
                        .unwrap_or(if clause.is_up_to_one_target() {
                            (0, 1)
                        } else {
                            (1, 1)
                        });
                let domain = if !per_clause.is_empty()
                    && let BodyTarget::Object {
                        zone: crate::program::TargetZone::Battlefield,
                        filter,
                    } = clause.target.as_ref().clone()
                    && filter.uses_first_target_controller()
                {
                    let mut seats = BTreeSet::new();
                    for &first in &per_clause[0] {
                        match first {
                            TargetRef::Player(seat) => {
                                seats.insert(seat);
                            }
                            TargetRef::Object(id) => {
                                if let Some(seat) = evaluated.get(id).and_then(|p| p.controller) {
                                    seats.insert(seat);
                                }
                            }
                            _ => {}
                        }
                    }
                    let mut union = BTreeSet::new();
                    for seat in seats {
                        let mut bound_clause = (**clause).clone();
                        *bound_clause.target = BodyTarget::filtered_permanent(
                            filter.bind_first_target_controller(seat),
                        );
                        for target in self.trigger_target_domain_excluding(
                            &bound_clause,
                            controller,
                            source,
                            excluding_entry,
                        )? {
                            union.insert(target);
                        }
                    }
                    union.into_iter().collect()
                } else {
                    self.trigger_target_domain_excluding(
                        clause,
                        controller,
                        source,
                        excluding_entry,
                    )?
                };
                if domain.len() < min {
                    return Ok(None);
                }
                let avail_max = max.min(domain.len());
                if avail_max == 0 {
                    continue;
                }
                min_total += min;
                max_total += avail_max;
                per_clause.push(domain);
            }
        }
        if per_clause.is_empty() {
            return Ok(None);
        }
        let distinct_pair = body.instructions.iter().any(|op| {
            matches!(
                op,
                Instruction::DealDamage(spec)
                    if matches!(
                        &spec.recipients,
                        crate::toolbox::DamageTargetQuery::Fight { first, second }
                            if **first == crate::toolbox::ObjectQuery::LinkedTarget { index: 0 }
                                && **second
                                    == crate::toolbox::ObjectQuery::LinkedTarget { index: 1 }
                    )
            )
        });
        if distinct_pair
            && per_clause.len() == 2
            && per_clause[0].len() == 1
            && per_clause[1].len() == 1
            && per_clause[0][0] == per_clause[1][0]
        {
            return Ok(None);
        }
        if body.has_multi_target_constraints() && per_clause.len() == 2 {
            let evaluated = self.evaluated_characteristics()?;
            let mut found_pair = false;
            'pair_check: for &a in &per_clause[0] {
                for &b in &per_clause[1] {
                    if a != b
                        && self
                            .validate_multi_target_constraints(body, &[a, b], &evaluated)
                            .is_ok()
                    {
                        found_pair = true;
                        break 'pair_check;
                    }
                }
            }
            if !found_pair {
                return Ok(None);
            }
        }
        let union: Vec<TargetRef> = per_clause
            .into_iter()
            .flatten()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Ok(Some(((min_total, max_total), union)))
    }
    /// Privileged metadata for one provisional entry whose payload remains waiting.
    /// Returns None outside a suspended placement-target stage; it does not expose
    /// a completed ability or confer authority to a player.
    ///
    /// # Errors
    /// Returns InconsistentProgram if the current stage, waiting capture or real
    /// unbound top entry disagree, or WrongPhase for a malformed checks process.
    pub fn pending_trigger_placement(&self) -> Result<Option<TriggerPlacement>, EffectError> {
        let Some(PendingWork::Checks(process)) = &self.pending_work else {
            return Ok(None);
        };
        let CheckPhase::Placement(cursor) = &process.phase else {
            return Ok(None);
        };
        let PlacementStage::Targets {
            order,
            position,
            entry,
        } = &cursor.stage
        else {
            return Ok(None);
        };
        let placement = self.placement_metadata(order, *position, *entry)?;
        let actual = self
            .window
            .entries()
            .last()
            .ok_or(EffectError::InconsistentProgram)?;
        if self
            .waiting_target_body(placement.instance)
            .is_none_or(|(body, _)| {
                *body.target == BodyTarget::None
                    && body.triggered_modes().is_none()
                    && !body_has_fixed_target_clauses(body)
            })
            || process.boundary != CheckBoundary::Priority
            || !matches!(
                self.window.phase(),
                WindowPhase::Priority(PriorityPhase::RequiresChecks { .. })
            )
            || !actual.targets().targets().is_empty()
            || self.payloads.contains_key(entry)
        {
            return Err(EffectError::InconsistentProgram);
        }
        Ok(Some(placement))
    }
    fn trigger_modes_domain(
        &self,
        spec: &crate::program::TriggeredModes,
        instance: TriggerInstanceId,
        controller: SeatId,
        source: Option<&crate::occurrence::SupportedAppearance>,
        ability_id: Option<crate::program::TriggeredAbilityId>,
        excluding_entry: Option<StackEntryId>,
    ) -> Result<crate::occurrence::TriggerModesChoice, EffectError> {
        let excluded_modes: Option<&BTreeSet<u8>> = match (spec.uniqueness, source, ability_id) {
            (crate::program::ModalUniqueness::OncePerTurn, Some(src), Some(id)) => {
                self.chosen_modal_modes_turn.get(&(src.object.id(), id))
            }
            (crate::program::ModalUniqueness::OncePerGame, Some(src), Some(id)) => {
                self.chosen_modal_modes_ever.get(&(src.object.id(), id))
            }
            _ => None,
        };
        let mut modes = Vec::new();
        for (index, body) in spec.options.iter().enumerate() {
            let mode_idx = u8::try_from(index).map_err(|_| EffectError::InconsistentProgram)?;
            if excluded_modes.is_some_and(|used| used.contains(&mode_idx)) {
                continue;
            }
            if body_has_fixed_target_clauses(body) {
                let bound_body = self.bound_trigger_fixed_clause_body(body, instance, source)?;
                if let Some((bounds, targets)) = self.trigger_fixed_clause_domains(
                    &bound_body,
                    controller,
                    source,
                    excluding_entry,
                )? {
                    modes.push(crate::occurrence::TriggerModeOption {
                        index: mode_idx,
                        multiple: Some(bounds),
                        target_required: true,
                        targets,
                    });
                }
                continue;
            }
            let target_required = *body.target != BodyTarget::None;
            let bounds = self.trigger_effective_target_bounds(body, instance);
            let targets = if target_required {
                self.trigger_target_domain_excluding(body, controller, source, excluding_entry)?
            } else {
                Vec::new()
            };
            let min_targets = bounds.map_or(1, |(minimum, _)| minimum);
            let pair_ok = !target_required
                || min_targets < 2
                || self.has_legal_multi_target_subset(body, &targets, min_targets)?;
            if (!target_required || targets.len() >= min_targets) && pair_ok {
                modes.push(crate::occurrence::TriggerModeOption {
                    index: mode_idx,
                    multiple: bounds
                        .map(|(minimum, maximum)| (minimum, maximum.min(targets.len()))),
                    target_required,
                    targets,
                });
            }
        }
        let mut raw_max = if let Some(expr) = &spec.dynamic_max {
            let val = if let crate::program::ValueExpr::ObjectStat {
                subject: crate::program::ValueObjectRef::TriggerSubject,
                stat,
            } = expr.as_ref()
            {
                let subj_id = self
                    .triggers
                    .waiting()
                    .get(&instance)
                    .and_then(|w| w.causes.members().first())
                    .and_then(|m| m.subject_object_id());
                if let Some(id) = subj_id {
                    if *stat == crate::program::ObjectStatKind::ModesChosen {
                        RulesInteger::from_usize(
                            self.characteristics
                                .spell_chosen_mode_counts
                                .get(&id)
                                .copied()
                                .unwrap_or(0),
                        )
                    } else if let Some(v) = self.current_characteristics(id)?
                        && let Some(stat_val) = self.read_live_object_stat(id, &v, *stat)
                    {
                        stat_val
                    } else {
                        0.into()
                    }
                } else {
                    0.into()
                }
            } else {
                self.resolve_value_expr_with_source(
                    controller,
                    expr,
                    None,
                    source.map(|s| s.object.id()),
                )?
            };
            u8::try_from(val.max(0.into()).to_usize().unwrap_or(0)).unwrap_or(u8::MAX)
        } else {
            spec.maximum
        };
        if let Some((cond, cond_max)) = &spec.conditional_maximum {
            let lhs = self.resolve_value_expr_with_source(
                controller,
                &cond.left,
                None,
                source.map(|s| s.object.id()),
            )?;
            let rhs = self.resolve_value_expr_with_source(
                controller,
                &cond.right,
                None,
                source.map(|s| s.object.id()),
            )?;
            if cond.comparison.evaluate(&lhs, &rhs) {
                raw_max = raw_max.max(*cond_max);
            }
        }
        let far_out = self
            .evaluated_characteristics()
            .ok()
            .and_then(|eval| self.choose_any_number_of_modes_for(&eval, controller));
        let (effective_min, effective_max, effective_allow_repeat) = if let Some(no_repeat) =
            far_out
        {
            let total = u8::try_from(modes.len()).map_err(|_| EffectError::InconsistentProgram)?;
            (1u8.min(total), total, !no_repeat && spec.allow_repeat)
        } else {
            let maximum = if spec.allow_repeat {
                if modes.is_empty() { 0 } else { raw_max }
            } else {
                raw_max
                    .min(u8::try_from(modes.len()).map_err(|_| EffectError::InconsistentProgram)?)
            };
            (spec.minimum, maximum, spec.allow_repeat)
        };
        if let Some(locked) = self.pending_random_trigger_modes.get(&instance) {
            modes.retain(|m| locked.contains(&m.index));
            let count = u8::try_from(modes.len()).map_err(|_| EffectError::InconsistentProgram)?;
            return Ok(crate::occurrence::TriggerModesChoice {
                minimum: count,
                maximum: count,
                distinct_targets: spec.distinct_targets,
                allow_repeat: spec.allow_repeat,
                optional: false,
                modes,
            });
        }
        Ok(crate::occurrence::TriggerModesChoice {
            minimum: effective_min,
            maximum: effective_max,
            distinct_targets: spec.distinct_targets,
            allow_repeat: effective_allow_repeat,
            optional: spec.optional,
            modes,
        })
    }

    fn trigger_chosen_x(&self, instance: TriggerInstanceId) -> Option<RulesInteger> {
        let waiting = self.triggers.waiting().get(&instance)?;
        waiting
            .causes
            .members()
            .iter()
            .find_map(|m| match &m.related {
                crate::occurrence::TriggerRelated::ReflexiveTrigger {
                    chosen_x: Some(x), ..
                } => Some(x.clone()),
                crate::occurrence::TriggerRelated::Discard { before, .. }
                    if before.spell_x.is_some() =>
                {
                    before.spell_x.clone()
                }
                _ => None,
            })
            .or_else(|| self.triggers.turned_face_up_chosen_x(instance).cloned())
            .or_else(|| {
                self.characteristics
                    .cast_summaries
                    .get(&waiting.source.object.id())
                    .and_then(|s| s.chosen_x.clone())
            })
    }

    fn trigger_effective_target_bounds(
        &self,
        body: &ExecutableBody,
        instance: TriggerInstanceId,
    ) -> Option<(usize, usize)> {
        if body.has_x_target_count() || body.has_up_to_x_target_count() {
            let x_val = self
                .triggers
                .waiting()
                .get(&instance)
                .and_then(|waiting| {
                    waiting
                        .causes
                        .members()
                        .iter()
                        .find_map(|m| match &m.related {
                            crate::occurrence::TriggerRelated::ReflexiveTrigger {
                                chosen_x: Some(x),
                                ..
                            } => Some(x.clone()),
                            crate::occurrence::TriggerRelated::Discard { before, .. }
                                if before.spell_x.is_some() =>
                            {
                                before.spell_x.clone()
                            }
                            _ => None,
                        })
                        .or_else(|| self.triggers.turned_face_up_chosen_x(instance).cloned())
                        .or_else(|| {
                            if let Some(Instruction::MutatePlayer(spec)) = body.instructions.first()
                                && let crate::toolbox::PlayerMutation::BindResolutionX(expr) =
                                    &spec.op
                            {
                                if let crate::program::ValueExpr::EventValue(
                                    crate::program::EventValueKind::KickerCount(index),
                                ) = expr
                                {
                                    let src_id = waiting.source.object.id();
                                    return Some(
                                        self.characteristics
                                            .kicker_counts
                                            .get(&src_id)
                                            .and_then(|m| m.get(index))
                                            .cloned()
                                            .unwrap_or_else(|| {
                                                if *index == 0
                                                    && self.characteristics.kicked.contains(&src_id)
                                                {
                                                    1.into()
                                                } else {
                                                    0.into()
                                                }
                                            }),
                                    );
                                }
                                if matches!(
                                    expr,
                                    crate::program::ValueExpr::EventValue(
                                        crate::program::EventValueKind::TriggerEventCount
                                    ) | crate::program::ValueExpr::Count {
                                        zone: crate::program::ValueZone::TriggerSubjects,
                                        ..
                                    }
                                ) && let Ok(val) = self.eval_announcement_value_expr(
                                    expr,
                                    waiting.controller,
                                    Some(waiting.source.object.id()),
                                    None,
                                    0,
                                    &BTreeMap::new(),
                                    Some((&waiting.causes, Some(&waiting.source))),
                                ) {
                                    return Some(val);
                                }
                                if let Ok(evaluated) = self.evaluated_characteristics() {
                                    let trigger_subject = waiting
                                        .causes
                                        .members()
                                        .first()
                                        .and_then(|m| m.subject_object_id());
                                    let related_player = waiting
                                        .causes
                                        .members()
                                        .first()
                                        .and_then(|m| m.related_player);
                                    let defending_player = self.combat.as_ref().and_then(|c| {
                                        c.attacker(waiting.source.object.id()).map(|a| a.defender())
                                    });
                                    let world_ctx = crate::characteristics::WorldEvalCtx {
                                        active_player: self.window.active_player(),
                                        step: self.current_step,
                                        participants: self.window.participants(),
                                        life: Some(&self.life),
                                        combat: self.combat.as_ref(),
                                        cards: self.window.cards(),
                                        programs: &self.programs,
                                        state: &self.characteristics,
                                        objects: &evaluated.objects,
                                        source: waiting.source.object.id(),
                                        controller: waiting.controller,
                                        name_rules: &self.name_rules,
                                        trigger_subject,
                                        related_player,
                                        defending_player,
                                        mana: Some(&self.mana),
                                    };
                                    return Some(crate::characteristics::eval_world_value_expr(
                                        &world_ctx, expr,
                                    ));
                                }
                            }
                            None
                        })
                        .or_else(|| {
                            self.characteristics
                                .cast_summaries
                                .get(&waiting.source.object.id())
                                .and_then(|s| s.chosen_x.clone())
                        })
                })
                .unwrap_or_else(|| 0.into());
            let count = x_val.max(0.into()).to_usize().unwrap_or(0);
            return if body.has_x_target_count() {
                Some((count, count))
            } else {
                Some((0, count))
            };
        }
        body.permanent_target_bounds()
            .or_else(|| body.ordered_any_target_bounds())
            .or_else(|| body.is_up_to_one_target().then_some((0, 1)))
    }

    fn has_legal_multi_target_subset(
        &self,
        body: &ExecutableBody,
        domain: &[TargetRef],
        min_targets: usize,
    ) -> Result<bool, EffectError> {
        if !body.has_multi_target_constraints() || min_targets < 2 {
            return Ok(true);
        }
        if body.targets_must_share_graveyard() {
            let mut by_owner: BTreeMap<SeatId, usize> = BTreeMap::new();
            for target in domain {
                if let TargetRef::Object(id) = target
                    && let Some(ObjectZone::Graveyard(owner)) =
                        self.window.cards().get(*id).map(GameObject::zone)
                {
                    *by_owner.entry(owner).or_default() += 1;
                }
            }
            if !by_owner.values().any(|&count| count >= min_targets) {
                return Ok(false);
            }
        }
        if !body.targets_must_differ_in_controller
            && !body.targets_must_share_card_type
            && !body.targets_must_not_share_creature_type
        {
            return Ok(true);
        }
        let evaluated = self.evaluated_characteristics()?;
        for (i, &a) in domain.iter().enumerate() {
            for &b in &domain[i + 1..] {
                if a != b
                    && self
                        .validate_multi_target_constraints(body, &[a, b], &evaluated)
                        .is_ok()
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn current_trigger_target(&self) -> Result<TriggerTargetChoice, EffectError> {
        let placement = self
            .pending_trigger_placement()?
            .ok_or(TriggerError::WrongTargetFrame)?;
        self.available_trigger_target(&placement)?
            .ok_or(EffectError::InconsistentProgram)
    }

    fn available_trigger_target(
        &self,
        placement: &TriggerPlacement,
    ) -> Result<Option<TriggerTargetChoice>, EffectError> {
        let process = self.check_process()?;
        let (body, source) = self
            .waiting_target_body(placement.instance)
            .ok_or(EffectError::InconsistentProgram)?;
        let ability_id = self
            .triggers
            .waiting()
            .get(&placement.instance)
            .map(|waiting| waiting.definition);
        let modal = body
            .triggered_modes()
            .map(|spec| {
                self.trigger_modes_domain(
                    spec,
                    placement.instance,
                    placement.controller,
                    source,
                    ability_id,
                    Some(placement.entry),
                )
            })
            .transpose()?;
        let has_fixed = modal.is_none() && body_has_fixed_target_clauses(body);
        let mut target_slots = None;
        let (domain, bounds) = if modal.is_some() {
            (Vec::new(), None)
        } else if let BodyTarget::MultiTarget(multi_spec) = &*body.target {
            let evaluated = self.evaluated_characteristics()?;
            let protection =
                self.waiting_protection_source(source, placement.controller, &evaluated);
            let waiting_causes = self
                .triggers
                .waiting()
                .get(&placement.instance)
                .map(|w| (&w.causes, Some(&w.source)));
            let source_ctx = TargetSourceContext {
                id: source.map(|s| s.object.id()),
                names: source.map(|s| &s.current_names),
                related_player: waiting_causes
                    .and_then(|(c, _)| multi_target::extract_related_player_from_causes(c)),
            };
            let trigger_x = self.trigger_chosen_x(placement.instance);
            let empty_kicker_counts = BTreeMap::new();
            let Some(domains) = self.multi_target_slot_domains_with_causes(
                multi_spec,
                placement.controller,
                source_ctx,
                &protection,
                trigger_x.as_ref(),
                0,
                &empty_kicker_counts,
                waiting_causes,
                &evaluated,
                Some(placement.entry),
            )?
            else {
                return Ok(None);
            };
            let union: Vec<TargetRef> = domains
                .iter()
                .flat_map(|d| d.targets.iter().copied())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            target_slots = Some(domains);
            (union, None)
        } else if has_fixed {
            let bound_body =
                self.bound_trigger_fixed_clause_body(body, placement.instance, source)?;
            let Some((bounds, union)) = self.trigger_fixed_clause_domains(
                &bound_body,
                placement.controller,
                source,
                Some(placement.entry),
            )?
            else {
                return Ok(None);
            };
            (union, Some(bounds))
        } else {
            let domain = self.trigger_target_domain_excluding(
                body,
                placement.controller,
                source,
                Some(placement.entry),
            )?;
            let bounds = self.trigger_effective_target_bounds(body, placement.instance);
            let min_targets = bounds.map_or(1, |(min, _)| min);
            if domain.len() < min_targets
                || *body.target == BodyTarget::None
                || (min_targets >= 2
                    && !self.has_legal_multi_target_subset(body, &domain, min_targets)?)
            {
                return Ok(None);
            }
            (domain, bounds)
        };
        if modal
            .as_ref()
            .is_some_and(|modal| modal.maximum < modal.minimum)
        {
            return Ok(None);
        }
        let secondary_targets = if let Some(relation) = body.dependent_targets() {
            let current = self.evaluated_characteristics()?;
            let objects = self.trigger_target_domain(
                &ExecutableBody::new(BodyTarget::SINGLE_CREATURE, Vec::new()),
                placement.controller,
                source,
            )?;
            Some(
                domain
                    .iter()
                    .map(|&target| {
                        let eligible = objects
                            .iter()
                            .copied()
                            .filter(|&object| {
                                self.legal_dependent_target(relation, target, object, &current)
                            })
                            .collect();
                        (target, eligible)
                    })
                    .collect(),
            )
        } else {
            None
        };
        let chooser = if let BodyTarget::MultiTarget(multi_spec) = &*body.target
            && multi_spec.slots.len() == 1
            && multi_spec.slots[0].chooser.is_some()
            && let Some(slot_chooser) = target_slots
                .as_ref()
                .and_then(|slots| slots.first())
                .and_then(|s| s.per_player_seat)
        {
            slot_chooser
        } else {
            placement.controller
        };
        Ok(Some(TriggerTargetChoice {
            modal,
            target_slots,
            secondary_targets,
            bounds,
            ordered_any: body.ordered_any_target_bounds().is_some(),
            divides_three_damage: body.instructions.iter().any(|op| {
                matches!(
                    op,
                    Instruction::DealDamage(spec)
                        if matches!(spec.recipients, crate::toolbox::DamageTargetQuery::DivideThree)
                            || matches!(
                                &spec.recipients,
                                crate::toolbox::DamageTargetQuery::Divided { total, .. }
                                    if matches!(total.as_ref(), crate::program::ValueExpr::Literal(n) if *n == 3.into())
                            )
                )
            }),
            revision: self.revision,
            boundary: process.boundary,
            event: process.event,
            wave: placement.wave,
            chooser,
            instance: placement.instance,
            entry: placement.entry,
            domain,
        }))
    }
    pub(super) fn resume_trigger_target(
        &self,
        expected: u64,
        frame: &TriggerTargetChoice,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_check_boundary(frame.boundary(), turn)?;
        if frame.revision() != self.revision || &self.current_trigger_target()? != frame {
            return Err(TriggerError::WrongTargetFrame.into());
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        if let Some(modal) = frame.modal() {
            let DecisionReply::TriggerModes(modes) = reply else {
                return Err(EffectError::WrongDecisionKind);
            };
            return self.place_selected_trigger_modes(frame, revision, modal, &modes, turn);
        }
        if frame.target_slots().is_some() {
            let (slot_targets, target_division) = match reply {
                DecisionReply::TriggerSlotTargets {
                    slot_targets,
                    target_division,
                } => (slot_targets, target_division),
                DecisionReply::TriggerPermanentTargets(targets)
                    if frame.target_slots().is_some_and(|slots| slots.len() == 1) =>
                {
                    (vec![targets], Vec::new())
                }
                _ => return Err(EffectError::WrongDecisionKind),
            };
            let (body, source) = self
                .waiting_target_body(frame.instance())
                .ok_or(EffectError::InconsistentProgram)?;
            let BodyTarget::MultiTarget(multi_spec) = &*body.target else {
                return Err(EffectError::InconsistentProgram);
            };
            let placement = self
                .pending_trigger_placement()?
                .ok_or(EffectError::InconsistentProgram)?;
            let evaluated = self.evaluated_characteristics()?;
            let protection =
                self.waiting_protection_source(source, placement.controller, &evaluated);
            let waiting_causes = self
                .triggers
                .waiting()
                .get(&placement.instance)
                .map(|w| (&w.causes, Some(&w.source)));
            let source_ctx = TargetSourceContext {
                id: source.map(|s| s.object.id()),
                names: source.map(|s| &s.current_names),
                related_player: waiting_causes
                    .and_then(|(c, _)| multi_target::extract_related_player_from_causes(c)),
            };
            let trigger_x = self.trigger_chosen_x(frame.instance());
            let empty_kicker_counts = BTreeMap::new();
            let captured = self.validate_and_capture_multi_targets_with_causes(
                multi_spec,
                &slot_targets,
                &target_division,
                placement.controller,
                source_ctx,
                &protection,
                trigger_x.as_ref(),
                0,
                &empty_kicker_counts,
                waiting_causes,
                &evaluated,
                Some(frame.entry()),
            )?;
            let mut next = self.clone();
            next.revision = revision;
            if !captured.choices.is_empty() {
                next.window = next.window.bind_trigger_mode_targets(
                    next.window.revision(),
                    frame.entry(),
                    captured.clauses,
                    captured.choices.clone(),
                )?;
            }
            let mut append = RulesJournal::default();
            for target in captured.choices {
                append.records.push(RulesRecord::TriggerTargetSelected {
                    placement: placement.clone(),
                    target,
                });
            }
            let target_entry = placement.entry;
            next.finish_trigger_with_modes(placement, None, None, &mut append)?;
            if let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&target_entry)
            {
                payload.slot_bindings = captured.slot_bindings;
                payload.slot_clauses = captured.slot_clauses;
                payload.slot_target_lki = captured.slot_target_lki;
                payload.target_division.extend(captured.target_division);
                payload
                    .target_controllers
                    .extend(captured.target_controllers);
            }
            let before = next.rules_snapshot(turn)?;
            let selected_at_random = captured.selected_at_random;
            let chooser = frame.chooser();
            next.emit_from(
                crate::occurrence::EventCause::TriggerTargetsBound {
                    entry: target_entry,
                },
                &before,
                turn,
                &mut append,
                |_, _, _| {
                    let mut events = Vec::new();
                    if selected_at_random {
                        events.push(crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                            player: chooser,
                            action: crate::program::PlayerTriggerAction::SelectedTargetsAtRandom,
                        });
                    }
                    Ok(events)
                },
            )?;
            return next.progress_checks(CheckJournal::default(), append, turn);
        }
        let bounds = frame
            .permanent_target_bounds()
            .or_else(|| frame.ordered_any_target_bounds());
        let (minimum, maximum) = bounds.unwrap_or((1, 1));
        let targets = match (reply, bounds) {
            (DecisionReply::TriggerPermanentTargets(targets), Some(_)) => targets,
            (DecisionReply::TriggerTarget(target), None) => vec![target],
            _ => return Err(EffectError::WrongDecisionKind),
        };
        if !(minimum..=maximum).contains(&targets.len()) {
            return Err(EffectError::IllegalTarget);
        }
        let (body, source) = self
            .waiting_target_body(frame.instance())
            .ok_or(EffectError::InconsistentProgram)?;
        if body_has_fixed_target_clauses(body) {
            let bound_body =
                self.bound_trigger_fixed_clause_body(body, frame.instance(), source)?;
            let evaluated = self.evaluated_characteristics()?;
            let protection_source =
                self.waiting_protection_source(source, frame.chooser(), &evaluated);
            let source_ctx = TargetSourceContext {
                id: source.map(|s| s.object.id()),
                names: source.map(|s| &s.current_names),
                related_player: None,
            };
            let mode_choice = crate::mana::CastMode {
                mode: 0,
                target: None,
                targets,
            };
            let (expanded_body, selected, choices, _) = self.compose_modes_with_wrap(
                &[&bound_body],
                &[mode_choice],
                (1, 1),
                false,
                None,
                None,
                None,
                |_, clause, target| {
                    self.mentor_target(clause, target, source, &evaluated)
                        && !self.protected_target_in_window(target, &protection_source, &evaluated)
                        && self.legal_body_target_in_with_source(
                            clause,
                            target,
                            frame.chooser(),
                            source_ctx,
                            &evaluated,
                        )
                },
            )?;
            let placement = self
                .pending_trigger_placement()?
                .ok_or(EffectError::InconsistentProgram)?;
            let mut next = self.clone();
            next.revision = revision;
            let clauses = selected
                .iter()
                .filter_map(|mode| mode.clause.clone())
                .collect();
            next.window = next.window.bind_trigger_mode_targets(
                next.window.revision(),
                frame.entry(),
                clauses,
                choices.clone(),
            )?;
            let mut append = RulesJournal::default();
            for target in choices {
                append.records.push(RulesRecord::TriggerTargetSelected {
                    placement: placement.clone(),
                    target,
                });
            }
            let target_entry = placement.entry;
            next.finish_trigger_with_modes(
                placement,
                None,
                Some((expanded_body, selected)),
                &mut append,
            )?;
            let before = next.rules_snapshot(turn)?;
            next.emit_from(
                crate::occurrence::EventCause::TriggerTargetsBound {
                    entry: target_entry,
                },
                &before,
                turn,
                &mut append,
                |_, _, _| Ok(Vec::new()),
            )?;
            return next.progress_checks(CheckJournal::default(), append, turn);
        }
        let dependent = frame.secondary_targets();
        if let Some(dependent) = dependent {
            let Some((&first, rest)) = targets.split_first() else {
                return Err(EffectError::IllegalTarget);
            };
            if dependent
                .get(&first)
                .is_none_or(|legal| rest.iter().any(|target| !legal.contains(target)))
            {
                return Err(EffectError::IllegalTarget);
            }
        }
        let evaluated = self.evaluated_characteristics()?;
        self.validate_multi_target_constraints(body, &targets, &evaluated)?;
        let source_ctx = TargetSourceContext {
            id: source.map(|s| s.object.id()),
            names: source.map(|s| &s.current_names),
            related_player: None,
        };
        let mut choices = Vec::new();
        for (ordinal, target) in targets.into_iter().enumerate() {
            if dependent.is_none()
                && (!frame.domain().contains(&target)
                    || !self.legal_body_target_in_with_source(
                        body,
                        target,
                        frame.chooser(),
                        source_ctx,
                        &evaluated,
                    ))
            {
                return Err(EffectError::IllegalTarget);
            }
            let id = u32::try_from(ordinal).map_err(|_| EffectError::IllegalTarget)?;
            choices.push(TargetChoice {
                id: TargetId(id),
                clause: TargetClauseId(u32::from(dependent.is_some() && ordinal > 0)),
                target,
            });
        }
        let placement = self
            .pending_trigger_placement()?
            .ok_or(EffectError::InconsistentProgram)?;
        let mut next = self.clone();
        next.revision = revision;
        let clause = TargetClause {
            id: TargetClauseId(0),
            minimum,
            maximum,
        };
        next.window = if dependent.is_some() {
            let clauses = vec![
                TargetClause {
                    id: TargetClauseId(0),
                    minimum: 1,
                    maximum: 1,
                },
                TargetClause {
                    id: TargetClauseId(1),
                    minimum: 0,
                    maximum: body
                        .dependent_targets()
                        .ok_or(EffectError::InconsistentProgram)?
                        .maximum(),
                },
            ];
            next.window.bind_trigger_mode_targets(
                next.window.revision(),
                frame.entry(),
                clauses,
                choices.clone(),
            )?
        } else if bounds.is_some() {
            next.window.bind_trigger_target_set(
                next.window.revision(),
                frame.entry(),
                clause,
                choices.clone(),
            )?
        } else {
            next.window.bind_trigger_target(
                next.window.revision(),
                frame.entry(),
                vec![clause],
                choices.clone(),
            )?
        };
        let mut append = RulesJournal::default();
        for target in choices {
            append.records.push(RulesRecord::TriggerTargetSelected {
                placement: placement.clone(),
                target,
            });
        }
        let target_entry = placement.entry;
        next.finish_trigger_placement(placement, None, &mut append)?;
        let before = next.rules_snapshot(turn)?;
        next.emit_from(
            crate::occurrence::EventCause::TriggerTargetsBound {
                entry: target_entry,
            },
            &before,
            turn,
            &mut append,
            |_, _, _| Ok(Vec::new()),
        )?;
        next.progress_checks(CheckJournal::default(), append, turn)
    }
    fn place_selected_trigger_modes(
        &self,
        frame: &TriggerTargetChoice,
        revision: u64,
        modal: &crate::occurrence::TriggerModesChoice,
        modes: &[crate::mana::CastMode],
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let (body, source) = self
            .waiting_target_body(frame.instance())
            .ok_or(EffectError::InconsistentProgram)?;
        let spec = body
            .triggered_modes()
            .ok_or(EffectError::InconsistentProgram)?;
        let bound_options: Vec<ExecutableBody> = spec
            .options
            .iter()
            .map(|option| {
                if body_has_fixed_target_clauses(option) {
                    self.bound_trigger_fixed_clause_body(option, frame.instance(), source)
                } else {
                    Ok(option.clone())
                }
            })
            .collect::<Result<_, _>>()?;
        let bodies = bound_options.iter().collect::<Vec<_>>();
        if modes
            .iter()
            .any(|mode| !modal.modes.iter().any(|offered| offered.index == mode.mode))
        {
            return Err(EffectError::IllegalTarget);
        }
        let bounds = if modal.optional && modes.is_empty() {
            (0, 0)
        } else {
            (usize::from(modal.minimum), usize::from(modal.maximum))
        };
        let evaluated = self.evaluated_characteristics()?;
        let empty_kicker_counts = BTreeMap::new();
        let protection = self.waiting_protection_source(source, frame.chooser(), &evaluated);
        let multi_ctx = super::modes::ModalMultiTargetContext {
            mode_slots: None,
            actor: frame.chooser(),
            source_ctx: TargetSourceContext {
                id: source.map(|s| s.object.id()),
                names: source.map(|s| &s.current_names),
                related_player: None,
            },
            protection,
            chosen_x: None,
            kicker_count: 0,
            kicker_counts: &empty_kicker_counts,
            target_division: &[],
            evaluated: &evaluated,
            excluding_stack_entry: Some(frame.entry()),
        };
        let (body, selected, choices, mode_multi) = self.compose_modes_with_wrap(
            &bodies,
            modes,
            bounds,
            spec.allow_repeat,
            spec.prefix.as_deref(),
            spec.suffix.as_deref(),
            Some(&multi_ctx),
            |index, clause, target| {
                if bodies
                    .get(usize::from(index))
                    .is_some_and(|option| body_has_fixed_target_clauses(option))
                {
                    self.trigger_target_domain_excluding(
                        clause,
                        frame.chooser(),
                        source,
                        Some(frame.entry()),
                    )
                    .is_ok_and(|domain| domain.contains(&target))
                } else {
                    modal
                        .modes
                        .iter()
                        .find(|offered| offered.index == index)
                        .is_some_and(|offered| offered.targets.contains(&target))
                }
            },
        )?;
        if modal.distinct_targets
            && choices
                .iter()
                .map(|choice| choice.target)
                .collect::<BTreeSet<_>>()
                .len()
                != choices.len()
        {
            return Err(EffectError::IllegalTarget);
        }
        let placement = self
            .pending_trigger_placement()?
            .ok_or(EffectError::InconsistentProgram)?;
        let mut next = self.clone();
        next.revision = revision;
        if spec.uniqueness != crate::program::ModalUniqueness::None
            && let Some(waiting) = self.triggers.waiting().get(&placement.instance)
        {
            let key = (waiting.source.object.id(), waiting.definition);
            let map = match spec.uniqueness {
                crate::program::ModalUniqueness::OncePerTurn => &mut next.chosen_modal_modes_turn,
                crate::program::ModalUniqueness::OncePerGame => &mut next.chosen_modal_modes_ever,
                crate::program::ModalUniqueness::None => unreachable!(),
            };
            let used = map.entry(key).or_default();
            for choice in modes {
                used.insert(choice.mode);
            }
        }
        let has_targets = !choices.is_empty();
        if has_targets {
            let clauses = selected
                .iter()
                .flat_map(super::modes::SelectedMode::clauses)
                .cloned()
                .collect();
            next.window = next.window.bind_trigger_mode_targets(
                next.window.revision(),
                frame.entry(),
                clauses,
                choices.clone(),
            )?;
        }
        let mut append = RulesJournal::default();
        for target in choices {
            append.records.push(RulesRecord::TriggerTargetSelected {
                placement: placement.clone(),
                target,
            });
        }
        let entry = placement.entry;
        next.finish_trigger_with_modes(placement, None, Some((body, selected)), &mut append)?;
        if let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&entry) {
            payload.slot_bindings = mode_multi.slot_bindings;
            payload.slot_clauses = mode_multi.slot_clauses;
            payload.slot_target_lki = mode_multi.slot_target_lki;
            payload.target_division.extend(mode_multi.target_division);
            payload
                .target_controllers
                .extend(mode_multi.target_controllers);
        }
        if has_targets {
            let before = next.rules_snapshot(turn)?;
            next.emit_from(
                EventCause::TriggerTargetsBound { entry },
                &before,
                turn,
                &mut append,
                |_, _, _| Ok(Vec::new()),
            )?;
        }
        next.progress_checks(CheckJournal::default(), append, turn)
    }

    fn finish_trigger_placement(
        &mut self,
        placement: TriggerPlacement,
        removed: Option<TriggerRemovalReason>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.finish_trigger_with_modes(placement, removed, None, append)
    }

    fn finish_trigger_with_modes(
        &mut self,
        placement: TriggerPlacement,
        removed: Option<TriggerRemovalReason>,
        selected: Option<(ExecutableBody, Vec<super::modes::SelectedMode>)>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if let Some((_, _, action)) = self.triggers.take_delayed_copy(placement.instance) {
            if let Some(reason) = removed {
                append
                    .records
                    .push(RulesRecord::TriggerRemoved { placement, reason });
            } else {
                use crate::occurrence::DelayedCopyAction;
                let instructions = match &action {
                    DelayedCopyAction::ReturnExiledWithCounters {
                        objects,
                        owner_controls,
                    } => {
                        vec![Instruction::ZoneOp(Box::new(
                            crate::toolbox::ZoneOpSpec::return_delayed_exile_with_counters(
                                objects.clone(),
                                *owner_controls,
                            ),
                        ))]
                    }
                    DelayedCopyAction::Sacrifice(objects) => {
                        vec![Instruction::ZoneOp(Box::new(
                            crate::toolbox::ZoneOpSpec::sacrifice_delayed_objects(objects.clone()),
                        ))]
                    }

                    DelayedCopyAction::SpellTwice(..) => vec![Instruction::StackOp(Box::new(
                        crate::toolbox::StackOpSpec::copy_on_cast(
                            crate::program::CastCopyKeyword::CopyObservedSpell,
                        ),
                    ))],
                    DelayedCopyAction::AbilityTwice(..) => vec![
                        Instruction::StackOp(Box::new(
                            crate::toolbox::StackOpSpec::copy_captured_ability(),
                        )),
                        Instruction::StackOp(Box::new(
                            crate::toolbox::StackOpSpec::copy_captured_ability(),
                        )),
                    ],
                    DelayedCopyAction::InitiativeVenture => vec![Instruction::MutatePlayer(
                        Box::new(crate::toolbox::MutatePlayerSpec::venture_into_dungeon(
                            crate::program::ResolvingPlayer::Controller,
                            true,
                        )),
                    )],
                    DelayedCopyAction::DungeonRoom {
                        ops,
                        complete_dungeon,
                    } => {
                        let mut body = ops.clone();
                        if let Some(dungeon) = complete_dungeon {
                            body.push(Instruction::MutatePlayer(Box::new(
                                crate::toolbox::MutatePlayerSpec::new(
                                    crate::toolbox::PlayerSelector::Resolving(
                                        crate::program::ResolvingPlayer::Controller,
                                    ),
                                    crate::toolbox::PlayerMutation::Designation(
                                        crate::toolbox::PlayerDesignationOp::CompleteDungeon(
                                            *dungeon,
                                        ),
                                    ),
                                ),
                            )));
                        }
                        body
                    }
                };
                let mut payload = StackPayload::from_body(
                    ExecutableBody::new(BodyTarget::None, instructions),
                    None,
                );
                if let StackPayload::Instructions(p) = &mut payload
                    && matches!(
                        action,
                        DelayedCopyAction::SpellTwice(..) | DelayedCopyAction::AbilityTwice(..)
                    )
                {
                    p.delayed_copy_action = Some(action);
                }
                self.payloads.insert(placement.entry, payload);
                append.records.push(RulesRecord::TriggerPlaced(placement));
            }
        } else if let Some(waiting) = self.triggers.take_emblem(placement.instance) {
            if let Some(reason) = removed {
                append
                    .records
                    .push(RulesRecord::TriggerRemoved { placement, reason });
            } else {
                let (body, chosen_modes) = if let Some((b, modes)) = selected {
                    (b, modes)
                } else {
                    (waiting.body, Vec::new())
                };
                let mut payload = StackPayload::from_body(body, None);
                if let StackPayload::Instructions(p) = &mut payload {
                    p.modes = chosen_modes;
                    p.bindings.trigger = waiting.trigger;
                }
                let placed_entry = placement.entry;
                let placed_controller = placement.controller;
                self.payloads.insert(placed_entry, payload);
                append.records.push(RulesRecord::TriggerPlaced(placement));
                if let Some(modal_choice) =
                    self.record_modal_choice_if_any(placed_entry, placed_controller, None)
                {
                    let before = self.rules_snapshot(None)?;
                    self.emit_from(
                        EventCause::TriggerTargetsBound {
                            entry: placed_entry,
                        },
                        &before,
                        None,
                        append,
                        |_, _, _| Ok(vec![modal_choice]),
                    )?;
                }
            }
        } else if let Some((_, beneficiary)) = self.triggers.take_monarch(placement.instance) {
            let instruction = match beneficiary {
                Some(player) => Instruction::MutatePlayer(Box::new(
                    crate::toolbox::MutatePlayerSpec::become_monarch(
                        crate::toolbox::PlayerSelector::Fixed(player),
                    ),
                )),
                None => crate::program::Instruction::DrawCards(Box::new(
                    crate::toolbox::DrawCardsSpec::simple(
                        crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller,
                        ),
                        crate::program::ValueExpr::Literal(1.into()),
                    ),
                )),
            };
            self.payloads.insert(
                placement.entry,
                StackPayload::from_body(
                    ExecutableBody::new(BodyTarget::None, vec![instruction]),
                    None,
                ),
            );
            append.records.push(RulesRecord::TriggerPlaced(placement));
        } else if self.triggers.take_speed(placement.instance).is_some() {
            self.payloads.insert(
                placement.entry,
                StackPayload::from_body(
                    ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            crate::toolbox::MutatePlayerSpec::increase_speed(),
                        ))],
                    ),
                    None,
                ),
            );
            append.records.push(RulesRecord::TriggerPlaced(placement));
        } else {
            let (triggers, mut waiting) =
                std::mem::take(&mut self.triggers).take_waiting(&[placement.instance])?;
            *self.triggers = triggers;
            if waiting.len() != 1 {
                return Err(EffectError::InconsistentProgram);
            }
            let waiting = waiting.pop().ok_or(EffectError::InconsistentProgram)?;
            self.pending_random_trigger_modes
                .remove(&placement.instance);
            let triggering_cause = self.triggers.take_triggering_cause(placement.instance);
            if let Some(reason) = removed {
                append
                    .records
                    .push(RulesRecord::TriggerRemoved { placement, reason });
            } else {
                let placed_entry = placement.entry;
                let ability_source = waiting.source.object.id();
                let ability_controller = waiting.controller;
                self.install_waiting_payload(placed_entry, waiting, selected)?;
                append.records.push(RulesRecord::TriggerPlaced(placement));
                let modal_choice = self.record_modal_choice_if_any(
                    placed_entry,
                    ability_controller,
                    Some(ability_source),
                );
                if triggering_cause.is_some() || modal_choice.is_some() {
                    let before = self.rules_snapshot(None)?;
                    self.emit_from(
                        EventCause::TriggerTargetsBound {
                            entry: placed_entry,
                        },
                        &before,
                        None,
                        append,
                        |_, _, _| {
                            let mut events = Vec::new();
                            if let Some((cause, causing_permanent)) = triggering_cause {
                                events.push(RulesOccurrence::TriggeredAbilityPlaced {
                                    entry: placed_entry,
                                    ability_source,
                                    ability_controller,
                                    cause,
                                    causing_permanent,
                                });
                            }
                            if let Some(choice) = modal_choice {
                                events.push(choice);
                            }
                            Ok(events)
                        },
                    )?;
                }
            }
        }
        let CheckPhase::Placement(cursor) = &mut self.check_process_mut()?.phase else {
            return Err(EffectError::WrongPhase);
        };
        let stage = std::mem::replace(&mut cursor.stage, PlacementStage::Ordering);
        let (order, position) = match stage {
            PlacementStage::Placing { order, position }
            | PlacementStage::Targets {
                order, position, ..
            } => (order, position),
            PlacementStage::Ordering => return Err(EffectError::InconsistentProgram),
        };
        cursor.stage = PlacementStage::Placing {
            order,
            position: position
                .checked_add(1)
                .ok_or(EffectError::InconsistentProgram)?,
        };
        Ok(())
    }
    fn place_trigger_instance(
        &mut self,
        order: &[TriggerInstanceId],
        position: usize,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let instance = *order
            .get(position)
            .ok_or(EffectError::InconsistentProgram)?;
        if let Some(waiting) = self.triggers.emblem_waiting().get(&instance).cloned() {
            let (window, entry) = self
                .window
                .record_emblem_trigger(waiting.controller, waiting.emblem)?;
            self.window = window;
            let placement = self.placement_metadata(order, position, entry)?;
            append
                .records
                .push(RulesRecord::TriggerPlacementStarted(placement.clone()));
            let has_fixed = body_has_fixed_target_clauses(&waiting.body);
            if waiting.body.triggered_modes().is_none()
                && *waiting.body.target == BodyTarget::None
                && !has_fixed
            {
                return self.finish_trigger_placement(placement, None, append);
            }
            let emblem_has_legal_choice = if waiting.body.triggered_modes().is_some() {
                true
            } else if has_fixed {
                self.trigger_fixed_clause_domains(&waiting.body, waiting.controller, None, None)?
                    .is_some()
            } else {
                let domain = self.trigger_target_domain(&waiting.body, waiting.controller, None)?;
                let min_targets = waiting
                    .body
                    .permanent_target_bounds()
                    .or_else(|| waiting.body.ordered_any_target_bounds())
                    .map_or(1, |(min, _)| min);
                domain.len() >= min_targets
                    && (min_targets < 2
                        || self.has_legal_multi_target_subset(
                            &waiting.body,
                            &domain,
                            min_targets,
                        )?)
            };
            if !emblem_has_legal_choice {
                self.window = self
                    .window
                    .remove_unbound_trigger(self.window.revision(), entry)?;
                return self.finish_trigger_placement(
                    placement,
                    Some(TriggerRemovalReason::NoLegalTargets),
                    append,
                );
            }
            let CheckPhase::Placement(cursor) = &mut self.check_process_mut()?.phase else {
                return Err(EffectError::WrongPhase);
            };
            let PlacementStage::Placing { order, position } =
                std::mem::replace(&mut cursor.stage, PlacementStage::Ordering)
            else {
                return Err(EffectError::InconsistentProgram);
            };
            cursor.stage = PlacementStage::Targets {
                order,
                position,
                entry,
            };
            return Ok(());
        }
        if let Some((controller, original, _)) = self.triggers.delayed_copy_waiting().get(&instance)
        {
            let (window, entry) = self
                .window
                .record_delayed_copy_trigger(*controller, *original)?;
            self.window = window;
            let placement = self.placement_metadata(order, position, entry)?;
            append
                .records
                .push(RulesRecord::TriggerPlacementStarted(placement.clone()));
            return self.finish_trigger_placement(placement, None, append);
        }
        if let Some(&(controller, _)) = self.triggers.monarch_waiting().get(&instance) {
            let (window, entry) = self.window.record_monarch_trigger(controller)?;
            self.window = window;
            let CheckPhase::Placement(cursor) = &self.check_process()?.phase else {
                return Err(EffectError::WrongPhase);
            };
            let placement = TriggerPlacement {
                instance,
                wave: cursor.wave,
                controller,
                position,
                entry,
            };
            append
                .records
                .push(RulesRecord::TriggerPlacementStarted(placement.clone()));
            return self.finish_trigger_placement(placement, None, append);
        }
        if let Some(&controller) = self.triggers.speed_waiting().get(&instance) {
            let (window, entry) = self.window.record_speed_trigger(controller)?;
            self.window = window;
            let CheckPhase::Placement(cursor) = &self.check_process()?.phase else {
                return Err(EffectError::WrongPhase);
            };
            let placement = TriggerPlacement {
                instance,
                wave: cursor.wave,
                controller,
                position,
                entry,
            };
            append
                .records
                .push(RulesRecord::TriggerPlacementStarted(placement.clone()));
            return self.finish_trigger_placement(placement, None, append);
        }
        let waiting = self
            .triggers
            .waiting()
            .get(&instance)
            .ok_or(TriggerError::InvalidTriggerOrder)?;
        let source = OrderedTrigger {
            controller: waiting.controller,
            source: waiting.source.object.clone(),
        };
        let receipt = self
            .window
            .record_ordered_triggers_with_receipt(self.window.revision(), vec![source])?;
        let (window, entries) = receipt.into_parts();
        let [entry] = entries.as_slice() else {
            return Err(EffectError::InconsistentProgram);
        };
        let entry = *entry;
        self.window = window;
        self.window
            .set_triggered_ability_id(entry, waiting.definition);
        self.window
            .record_oracle_text(entry, waiting.oracle_text().cloned());
        let placement = self.placement_metadata(order, position, entry)?;
        append
            .records
            .push(RulesRecord::TriggerPlacementStarted(placement.clone()));
        let waiting = self
            .triggers
            .waiting()
            .get(&instance)
            .ok_or(EffectError::InconsistentProgram)?;
        let has_fixed = body_has_fixed_target_clauses(&waiting.body);
        let has_legal_choice = if let Some(spec) = waiting.body.triggered_modes() {
            let domain = self.trigger_modes_domain(
                spec,
                placement.instance,
                placement.controller,
                Some(&waiting.source),
                Some(waiting.definition),
                Some(placement.entry),
            )?;
            let legal = domain.optional || domain.maximum >= domain.minimum;
            // CR 700.2a / 700.2g: For "choose one at random" triggered abilities whose randomly
            // selected mode(s) need no targets (e.g. Cult of Skaro), resolve the random mode
            // selection automatically at trigger placement time without prompting a player.
            if spec.random && legal && !domain.modes.is_empty() {
                let avail: Vec<u8> = domain.modes.iter().map(|m| m.index).collect();
                let want = usize::from(domain.minimum)
                    .max(1)
                    .min(usize::from(domain.maximum).max(1));
                let salt = placement.instance.sequence()
                    ^ placement.entry.raw().wrapping_mul(0x517C_C1B7_2722_0A95);
                let picked = self.pick_random_mode_indices(
                    want,
                    &avail,
                    spec.allow_repeat,
                    placement.controller,
                    salt,
                );
                let any_targets_needed = picked.iter().any(|idx| {
                    domain
                        .modes
                        .iter()
                        .find(|m| m.index == *idx)
                        .is_none_or(|m| m.target_required)
                });
                if !picked.is_empty() && !any_targets_needed {
                    let cast_modes: Vec<crate::mana::CastMode> = picked
                        .iter()
                        .map(|&mode| crate::mana::CastMode {
                            mode,
                            target: None,
                            targets: Vec::new(),
                        })
                        .collect();
                    let spec_clone = spec.clone();
                    let waiting_source_id = waiting.source.object.id();
                    let waiting_def = waiting.definition;
                    let bodies: Vec<&ExecutableBody> = spec_clone.options.iter().collect();
                    let (composed_body, selected, _, _) = self.compose_modes_with_wrap(
                        &bodies,
                        &cast_modes,
                        (want, want),
                        spec_clone.allow_repeat,
                        spec_clone.prefix.as_deref(),
                        spec_clone.suffix.as_deref(),
                        None,
                        |_, _, _| false,
                    )?;
                    if spec_clone.uniqueness != crate::program::ModalUniqueness::None {
                        let key = (waiting_source_id, waiting_def);
                        let map = match spec_clone.uniqueness {
                            crate::program::ModalUniqueness::OncePerTurn => {
                                &mut self.chosen_modal_modes_turn
                            }
                            crate::program::ModalUniqueness::OncePerGame => {
                                &mut self.chosen_modal_modes_ever
                            }
                            crate::program::ModalUniqueness::None => unreachable!(),
                        };
                        let used = map.entry(key).or_default();
                        for &mode in &picked {
                            used.insert(mode);
                        }
                    }
                    return self.finish_trigger_with_modes(
                        placement,
                        None,
                        Some((composed_body, selected)),
                        append,
                    );
                } else if !picked.is_empty() {
                    // CR 700.2a / 700.2g: Lock the randomly selected targeted mode(s) so the
                    // controller chooses targets only and cannot override the random mode roll.
                    self.pending_random_trigger_modes
                        .insert(placement.instance, picked);
                }
            }
            legal
        } else if has_fixed {
            let bound_body = self.bound_trigger_fixed_clause_body(
                &waiting.body,
                placement.instance,
                Some(&waiting.source),
            )?;
            self.trigger_fixed_clause_domains(
                &bound_body,
                placement.controller,
                Some(&waiting.source),
                Some(placement.entry),
            )?
            .is_some()
        } else if let BodyTarget::MultiTarget(multi_spec) = &*waiting.body.target {
            let evaluated = self.evaluated_characteristics()?;
            let protection = self.waiting_protection_source(
                Some(&waiting.source),
                placement.controller,
                &evaluated,
            );
            let source_ctx = TargetSourceContext {
                id: Some(waiting.source.object.id()),
                names: Some(&waiting.source.current_names),
                related_player: multi_target::extract_related_player_from_causes(&waiting.causes),
            };
            let trigger_x = self.trigger_chosen_x(placement.instance);
            let empty_kicker_counts = BTreeMap::new();
            self.multi_target_slot_domains_with_causes(
                multi_spec,
                placement.controller,
                source_ctx,
                &protection,
                trigger_x.as_ref(),
                0,
                &empty_kicker_counts,
                Some((&waiting.causes, Some(&waiting.source))),
                &evaluated,
                Some(placement.entry),
            )?
            .is_some()
        } else if *waiting.body.target == BodyTarget::None {
            return self.finish_trigger_placement(placement, None, append);
        } else {
            let domain = self.trigger_target_domain_excluding(
                &waiting.body,
                placement.controller,
                Some(&waiting.source),
                Some(placement.entry),
            )?;
            let min_targets = self
                .trigger_effective_target_bounds(&waiting.body, placement.instance)
                .map_or(1, |(min, _)| min);
            domain.len() >= min_targets
                && (min_targets < 2
                    || self.has_legal_multi_target_subset(&waiting.body, &domain, min_targets)?)
        };
        if !has_legal_choice {
            self.window = self
                .window
                .remove_unbound_trigger(self.window.revision(), entry)?;
            return self.finish_trigger_placement(
                placement,
                Some(TriggerRemovalReason::NoLegalTargets),
                append,
            );
        }
        let CheckPhase::Placement(cursor) = &mut self.check_process_mut()?.phase else {
            return Err(EffectError::WrongPhase);
        };
        let PlacementStage::Placing { order, position } =
            std::mem::replace(&mut cursor.stage, PlacementStage::Ordering)
        else {
            return Err(EffectError::InconsistentProgram);
        };
        cursor.stage = PlacementStage::Targets {
            order,
            position,
            entry,
        };
        Ok(())
    }
    fn chapter_ability_pending(&self, object: ObjectId) -> bool {
        let chapter = |causes: &crate::occurrence::TriggerCauseSet| {
            causes.members().iter().any(|member| {
                matches!(
                    member.related,
                    crate::occurrence::TriggerRelated::SagaChapter { .. }
                )
            })
        };
        self.waiting_triggers().any(|waiting| waiting.source.object.id() == object && chapter(&waiting.causes))
            || self.window.entries().iter().any(|entry|
                matches!(entry.kind(), StackKind::TriggeredAbility { source } if source.id() == object)
                && matches!(self.payloads.get(&entry.id()), Some(StackPayload::Instructions(payload))
                    if payload.bindings.trigger.as_ref().is_some_and(|binding| chapter(&binding.causes))))
    }
    pub(crate) fn has_static_modifier(
        &self,
        predicate: impl Fn(&crate::characteristics::StaticModifierRule) -> bool,
    ) -> bool {
        let on_battlefield = self.evaluated_characteristics().ok().is_some_and(|eval| {
            eval.objects.values().any(|p| {
                p.zone == ObjectZone::Battlefield
                    && p.has_battlefield_rule(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule,
                                ..
                            } if predicate(rule)
                        )
                    })
            })
        });
        if on_battlefield {
            return true;
        }
        self.characteristics.temporary_statics.values().any(|temp| {
            matches!(
                &temp.ability,
                crate::characteristics::StaticContinuousAbility::Modifier { rule, .. }
                    if predicate(rule)
            )
        })
    }

    fn player_relation_matches(
        &self,
        relation: crate::program::PlayerRelation,
        source_controller: SeatId,
        target: SeatId,
    ) -> bool {
        match relation {
            crate::program::PlayerRelation::Controller => source_controller == target,
            crate::program::PlayerRelation::Opponent => self
                .opponents_of(source_controller)
                .is_ok_and(|opps| opps.contains(&target)),
            crate::program::PlayerRelation::OtherPlayer => source_controller != target,
            crate::program::PlayerRelation::AnyParticipant => true,
        }
    }

    pub(crate) fn sba_exempt_player(
        &self,
        current: &EvaluatedCharacteristics,
        target_player: SeatId,
    ) -> bool {
        current.objects.values().any(|source| {
            source.zone == ObjectZone::Battlefield
                && source.controller.is_some_and(|src_ctrl| {
                    source.has_battlefield_rule(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::StateBasedActionsDontApply {
                                    player,
                                    ..
                                },
                                ..
                            } if self.player_relation_matches(*player, src_ctrl, target_player)
                        )
                    })
                })
        })
    }

    pub(crate) fn sba_exempt_permanent(
        &self,
        current: &EvaluatedCharacteristics,
        target_object: ObjectId,
    ) -> bool {
        current.objects.iter().any(|(&src_id, source)| {
            source.zone == ObjectZone::Battlefield
                && source.controller.is_some_and(|src_ctrl| {
                    source.has_battlefield_rule(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::StateBasedActionsDontApply {
                                    selector: Some(selector),
                                    ..
                                },
                                ..
                            } if crate::characteristics::selector_matches_permanent(
                                self.window.cards(),
                                current,
                                src_id,
                                src_ctrl,
                                selector,
                                target_object,
                                &self.name_rules,
                            )
                        )
                    })
                })
        })
    }

    pub(crate) fn tokens_persist_for_owner(
        &self,
        current: &EvaluatedCharacteristics,
        token_owner: SeatId,
    ) -> bool {
        let on_battlefield = current.objects.values().any(|source| {
            let Some(src_ctrl) = source.controller else {
                return false;
            };
            source.zone == ObjectZone::Battlefield
                && source.has_battlefield_rule(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::TokensBecomeCards {
                                owner,
                            },
                            ..
                        } if self.player_relation_matches(*owner, src_ctrl, token_owner)
                    )
                })
        });
        if on_battlefield {
            return true;
        }
        if self.characteristics.temporary_statics.values().any(|temp| {
            matches!(
                &temp.ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::TokensBecomeCards { owner },
                    ..
                } if self.player_relation_matches(*owner, temp.controller, token_owner)
            )
        }) {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            self.active_temporary_static(active, current)
                .is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::TokensBecomeCards {
                                owner,
                            },
                            ..
                        } if self.player_relation_matches(*owner, active.controller, token_owner)
                    )
                })
        })
    }

    pub(crate) fn sync_persistent_token_owners(&mut self) {
        let owners: BTreeSet<SeatId> = if let Ok(current) = self.evaluated_characteristics() {
            self.window
                .participants()
                .iter()
                .copied()
                .filter(|&seat| self.tokens_persist_for_owner(&current, seat))
                .collect()
        } else {
            BTreeSet::new()
        };
        self.window.set_persistent_token_owners(owners);
    }

    pub(crate) fn die_roll_result_delta(&self, roller: SeatId) -> i32 {
        let mut total: i32 = 0;
        if let Ok(current) = self.evaluated_characteristics() {
            for source in current
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                let Some(src_ctrl) = source.controller else {
                    continue;
                };
                for ab in source.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::ModifyDieRollResult {
                                player,
                                delta,
                            },
                        ..
                    } = ab
                        && self.player_relation_matches(*player, src_ctrl, roller)
                    {
                        total = total.saturating_add(i32::from(*delta));
                    }
                }
            }
        }
        for temp in self.characteristics.temporary_statics.values() {
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::ModifyDieRollResult { player, delta },
                ..
            } = &temp.ability
                && self.player_relation_matches(*player, temp.controller, roller)
            {
                total = total.saturating_add(i32::from(*delta));
            }
        }
        total
    }

    pub(crate) fn apply_die_roll_delta(value: u16, delta: i32) -> u16 {
        let adjusted = i32::from(value).saturating_add(delta);
        u16::try_from(adjusted.clamp(0, i32::from(u16::MAX))).unwrap_or(u16::MAX)
    }

    pub(crate) fn count_double_doubling_effects(
        &self,
        current: &EvaluatedCharacteristics,
    ) -> usize {
        let bf = current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
            .map(|p| {
                p.active_battlefield_rules()
                    .filter(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::DoubleDoublingEffects,
                                ..
                            }
                        )
                    })
                    .count()
            })
            .sum::<usize>();
        let temp = self
            .characteristics
            .temporary_statics
            .values()
            .filter(|t| {
                matches!(
                    t.ability,
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::DoubleDoublingEffects,
                        ..
                    }
                )
            })
            .count();
        bf.saturating_add(temp)
    }

    pub(crate) fn adjust_doubling_factor(base_factor: usize, double_doublers: usize) -> usize {
        if base_factor == 2 && double_doublers > 0 {
            let shift = u32::try_from(double_doublers.min(10)).unwrap_or(10);
            2usize.saturating_mul(1usize << shift)
        } else {
            base_factor
        }
    }

    pub(crate) fn choose_any_number_of_modes_for(
        &self,
        current: &EvaluatedCharacteristics,
        controller: SeatId,
    ) -> Option<bool> {
        let mut found: Option<bool> = None;
        for source in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(controller))
        {
            for ab in source.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ChooseAnyNumberOfModes {
                            no_repeat_modes,
                        },
                    ..
                } = ab
                {
                    found = Some(found.unwrap_or(false) || *no_repeat_modes);
                }
            }
        }
        for temp in self.characteristics.temporary_statics.values() {
            if temp.controller == controller
                && let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ChooseAnyNumberOfModes {
                            no_repeat_modes,
                        },
                    ..
                } = &temp.ability
            {
                found = Some(found.unwrap_or(false) || *no_repeat_modes);
            }
        }
        found
    }

    fn collect_state_actions(&self, event: CheckEventId) -> Result<StateActions, EffectError> {
        self.collect_evaluated_actions(event, self.evaluated_characteristics()?)
    }

    fn next_sector_assignment(
        &mut self,
        current: &EvaluatedCharacteristics,
    ) -> Result<Option<CheckPhase>, EffectError> {
        let sculptors: BTreeSet<_> = current
            .objects
            .values()
            .filter(|card| {
                card.zone == ObjectZone::Battlefield
                    && card.has_keyword(KeywordAbility::SpaceSculptor)
            })
            .filter_map(|card| card.controller)
            .collect();
        if sculptors.is_empty() {
            let key = crate::toolbox::TagKey::Partition(
                crate::characteristics::CharacteristicState::SPACE_SECTOR_PARTITION_ID,
            );
            for id in self.object_tags.objects_with_tag(&key, None) {
                self.object_tags.remove(id, &key);
            }
            return Ok(None);
        }
        // Opponents assign first. Preserve APNAP order inside each group.
        let mut order: Vec<_> = self.window.apnap_players()?.collect();
        order.sort_by_key(|seat| sculptors.contains(seat));
        for player in order {
            if let Some((&creature, _)) = current.objects.iter().find(|(id, card)| {
                card.zone == ObjectZone::Battlefield
                    && card.controller == Some(player)
                    && card.is_creature()
                    && self.space_sector(**id).is_none()
            }) {
                return Ok(Some(CheckPhase::Sector { player, creature }));
            }
        }
        Ok(None)
    }

    fn collect_evaluated_actions(
        &self,
        event: CheckEventId,
        current: EvaluatedCharacteristics,
    ) -> Result<StateActions, EffectError> {
        let mut dead: BTreeMap<_, _> = current
            .objects
            .iter()
            .filter_map(|(object, characteristics)| {
                if characteristics.zone != ObjectZone::Battlefield || !characteristics.is_creature()
                {
                    return None;
                }
                let pt = characteristics.power_toughness.as_ref()?;
                let derived = &pt.derived;
                let damage = self.damage.get(object).cloned().unwrap_or_else(|| 0.into());
                let half_dmg = self.damage_half.get(object).copied().unwrap_or(false);
                let pi_dmg = self.damage_pi.get(object).copied().unwrap_or(0);
                if derived.toughness < 0.into()
                    || (derived.toughness == 0.into() && !pt.half_toughness)
                {
                    return Some((
                        *object,
                        StateBasedMoveReasons::new(StateBasedMoveReason::ZeroToughness),
                    ));
                }
                if characteristics.has_keyword(KeywordAbility::Indestructible) {
                    return None;
                }
                let has_any_damage = damage.is_positive() || half_dmg || pi_dmg > 0;
                let threshold = current.lethal_damage_threshold(characteristics)?;
                let threshold_halves = threshold
                    .times(&2.into())
                    .plus(&i64::from(pt.half_toughness).into());
                let damage_halves = damage.times(&2.into()).plus(&i64::from(half_dmg).into());
                let requires_single_source = characteristics.has_battlefield_rule(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::DamageRule {
                            rule: crate::characteristics::StaticDamageRule::LethalRequiresSingleSource,
                            ..
                        }
                    )
                });
                let is_lethal = if !has_any_damage {
                    false
                } else if requires_single_source {
                    let max_single = self
                        .damage_by_source
                        .get(object)
                        .and_then(|by_src| by_src.values().max())
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    max_single.times(&2.into()) >= threshold_halves
                } else if pi_dmg == 0 {
                    damage_halves >= threshold_halves
                } else {
                    let diff = threshold_halves.minus(&damage_halves);
                    if !diff.is_positive() {
                        true
                    } else if let Some(diff_u) = diff.to_usize() {
                        // `damage` already includes `3 * pi_dmg` routed through the damage pipeline;
                        // `pi_dmg` tracks the exact irrational excess `(π - 3)` per π-damage unit.
                        (2.0 * f64::from(pi_dmg) * (std::f64::consts::PI - 3.0)) >= (diff_u as f64)
                    } else {
                        false
                    }
                };
                let mut causes = if is_lethal {
                    StateBasedMoveReasons::new(StateBasedMoveReason::LethalDestruction)
                } else if self.deathtouch_damage.contains(object) {
                    return Some((
                        *object,
                        StateBasedMoveReasons::new(StateBasedMoveReason::DeathtouchDestruction),
                    ));
                } else {
                    return None;
                };
                if self.deathtouch_damage.contains(object) {
                    causes.insert(StateBasedMoveReason::DeathtouchDestruction);
                }
                Some((*object, causes))
            })
            .collect();
        let mut protectors = Vec::new();
        for (&object, view) in &current.objects {
            if view.zone == ObjectZone::Battlefield
                && view.has_type(CardType::Battle)
                && !self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .attackers()
                        .any(|a| a.defending_planeswalker() == Some(object))
                })
            {
                let controller = view.controller.ok_or(EffectError::InconsistentProgram)?;
                let domain = if self
                    .copiable_program(object)
                    .is_some_and(|p| p.siege_back.is_some())
                {
                    self.opponents_of(controller)?
                } else {
                    vec![controller]
                };
                if !self
                    .battle_protector(object)
                    .is_some_and(|seat| domain.contains(&seat))
                {
                    if domain.is_empty() {
                        dead.entry(object)
                            .and_modify(|reasons| {
                                reasons.insert(StateBasedMoveReason::NoBattleProtector)
                            })
                            .or_insert_with(|| {
                                StateBasedMoveReasons::new(StateBasedMoveReason::NoBattleProtector)
                            });
                    } else {
                        let selected = match domain.as_slice() {
                            [only] => Some(*only),
                            _ => None,
                        };
                        protectors.push(ProtectorChange {
                            battle: object,
                            controller,
                            selected,
                            domain,
                        });
                    }
                }
            }
            if view.zone == ObjectZone::Battlefield
                && !view.cannot_be_sacrificed
                && let Some(chapter) = view.final_saga_chapter()
                && self
                    .characteristics
                    .lore
                    .get(&object)
                    .is_some_and(|count| *count >= i64::from(chapter).into())
                && !self.chapter_ability_pending(object)
            {
                dead.entry(object)
                    .and_modify(|causes| causes.insert(StateBasedMoveReason::CompletedSaga))
                    .or_insert_with(|| {
                        StateBasedMoveReasons::new(StateBasedMoveReason::CompletedSaga)
                    });
            }
            if view.zone == ObjectZone::Battlefield && view.has_type(CardType::Battle)
                && !self.counters_of_kind(object, CounterKind::Defense).is_positive()
                && (!self.copiable_program(object).is_some_and(|p| p.siege_back.is_some())
                    || !(self.waiting_triggers().any(|waiting| waiting.source.object.id() == object)
                        || self.window.entries().iter().any(|entry| matches!(entry.kind(), StackKind::TriggeredAbility { source } if source.id() == object))))
            {
                dead.entry(object).and_modify(|causes| causes.insert(StateBasedMoveReason::ZeroDefense))
                    .or_insert_with(|| StateBasedMoveReasons::new(StateBasedMoveReason::ZeroDefense));
            }
            if view.zone == ObjectZone::Battlefield
                && view.has_type(CardType::Planeswalker)
                && !self
                    .characteristics
                    .loyalty
                    .get(&object)
                    .is_some_and(RulesInteger::is_positive)
            {
                let exempted = current.objects.values().any(|source| {
                    source.zone == ObjectZone::Battlefield
                        && source.controller.is_some_and(|src_ctrl| {
                            source.has_battlefield_rule(|rule| match rule {
                                crate::characteristics::StaticContinuousAbility::Restriction {
                                    rule:
                                        crate::characteristics::StaticRestriction::DontDieForZeroLoyalty(
                                            filter,
                                        ),
                                    ..
                                } => {
                                    let wctx = crate::characteristics::WorldEvalCtx {
                                        active_player: self.window.active_player(),
                                        step: self.current_step,
                                        participants: self.window.participants(),
                                        life: Some(&self.life),
                                        combat: self.combat.as_ref(),
                                        cards: self.window.cards(),
                                        programs: &self.programs,
                                        state: &self.characteristics,
                                        objects: &current.objects,
                                        source: source.object,
                                        controller: src_ctrl,
                                        name_rules: &self.name_rules,
                                        trigger_subject: None,
                                        related_player: None,
                                        defending_player: None,
                                        mana: Some(&self.mana),
                                    };
                                    crate::characteristics::matches_world_object_filter(
                                        &wctx, **filter, view,
                                    )
                                }
                                _ => false,
                            })
                        })
                });
                if !exempted {
                    dead.entry(object)
                        .and_modify(|causes| causes.insert(StateBasedMoveReason::ZeroLoyalty))
                        .or_insert_with(|| {
                            StateBasedMoveReasons::new(StateBasedMoveReason::ZeroLoyalty)
                        });
                }
            }
        }
        for object in self.characteristics.world_eliminations(&current)? {
            dead.entry(object)
                .and_modify(|causes| causes.insert(StateBasedMoveReason::World))
                .or_insert_with(|| StateBasedMoveReasons::new(StateBasedMoveReason::World));
        }
        let mut detach = BTreeSet::new();
        for (&id, object) in &current.objects {
            if object.zone != ObjectZone::Battlefield {
                continue;
            }
            let host = self.attached_to(id);
            if host.is_none() && !object.has_type(CardType::Enchantment) {
                continue;
            }
            if self.attachment_permitted(object, host, &current) {
                continue;
            }
            if self.characteristics.bestowed_auras.contains_key(&id) {
                detach.insert(id);
            } else if object.has_type(CardType::Enchantment)
                && (matches!(
                    object.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                ) || object
                    .current_enchantment_subtypes
                    .contains(&crate::program::EnchantmentSubtype::Aura))
            {
                dead.entry(id)
                    .and_modify(|causes| causes.insert(StateBasedMoveReason::IllegalAura))
                    .or_insert_with(|| {
                        StateBasedMoveReasons::new(StateBasedMoveReason::IllegalAura)
                    });
            } else if host.is_some() {
                detach.insert(id);
            }
        }
        // CR 704.5y: If a permanent has more than one Role controlled by the same player
        // attached to it, each of those Roles except the one with the most recent timestamp
        // is put into its owner's graveyard.
        let mut roles_by_controller_host: BTreeMap<(SeatId, TargetRef), Vec<ObjectId>> =
            BTreeMap::new();
        for (&id, object) in &current.objects {
            if object.zone == ObjectZone::Battlefield
                && object.has_type(CardType::Enchantment)
                && object
                    .current_enchantment_subtypes
                    .contains(&crate::program::EnchantmentSubtype::Role)
                && let (Some(ctrl), Some(host)) = (object.controller, self.attached_to(id))
            {
                roles_by_controller_host
                    .entry((ctrl, host))
                    .or_default()
                    .push(id);
            }
        }
        for roles in roles_by_controller_host.values() {
            if roles.len() > 1
                && let Some(&newest) = roles.iter().max_by_key(|&&role_id| {
                    (self.characteristics.object_timestamp(role_id), role_id)
                })
            {
                for &role_id in roles {
                    if role_id != newest {
                        dead.entry(role_id)
                            .and_modify(|causes| causes.insert(StateBasedMoveReason::IllegalAura))
                            .or_insert_with(|| {
                                StateBasedMoveReasons::new(StateBasedMoveReason::IllegalAura)
                            });
                    }
                }
            }
        }
        dead.retain(|id, _| {
            !current
                .get(*id)
                .is_some_and(|c| c.cant_leave_battlefield || c.cant_die)
                && !self.sba_exempt_permanent(&current, *id)
        });
        detach.retain(|id| !self.sba_exempt_permanent(&current, *id));
        let mut losses = BTreeSet::new();
        for &player in &self.failed_draws {
            let matches_empty_lib_exempt =
                |rule_ctrl: SeatId, ab: &crate::characteristics::StaticContinuousAbility| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::CantLoseForEmptyLibrary { player: rel },
                            ..
                        } if match rel {
                            crate::program::PlayerRelation::Controller => rule_ctrl == player,
                            crate::program::PlayerRelation::Opponent => self
                                .opponents_of(rule_ctrl)
                                .is_ok_and(|opps| opps.contains(&player)),
                            crate::program::PlayerRelation::OtherPlayer => rule_ctrl != player,
                            crate::program::PlayerRelation::AnyParticipant => true,
                        }
                    )
                };
            let exempt_empty_lib = current.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && perm.controller.is_some_and(|rule_ctrl| {
                        perm.active_battlefield_rules()
                            .any(|ab| matches_empty_lib_exempt(rule_ctrl, ab))
                    })
            }) || current
                .emblem_rules
                .iter()
                .any(|(rule_ctrl, ab)| matches_empty_lib_exempt(*rule_ctrl, ab))
                || self.temporary_rules.iter().any(|active| {
                    self.active_temporary_static(active, &current)
                        .is_some_and(|ab| matches_empty_lib_exempt(active.controller, ab))
                });
            if self.window.participants().contains(&player)
                && !exempt_empty_lib
                && !self.player_cannot_lose(&current, player, false)?
            {
                losses.insert(player);
            }
        }
        for player in self.life.nonpositive_players() {
            if self.window.participants().contains(&player)
                && !self.player_cannot_lose(&current, player, true)?
            {
                losses.insert(player);
            }
        }
        for (player, _) in self.commander_damage_losses() {
            if self.window.participants().contains(&player)
                && !self.player_cannot_lose(&current, player, false)?
            {
                losses.insert(player);
            }
        }
        let poison_threshold: RulesInteger = self.table_variant.poison_loss_threshold().into();
        for &player in self.window.participants() {
            if self
                .poison
                .get(&player)
                .is_some_and(|count| count >= &poison_threshold)
                && !self.player_cannot_lose(&current, player, false)?
            {
                losses.insert(player);
            }
        }
        losses.retain(|player| !self.sba_exempt_player(&current, *player));
        let mut by_owner: BTreeMap<SeatId, Vec<ObjectId>> = BTreeMap::new();
        for record in self.commanders.values() {
            if let Some(object) = record
                .return_eligible
                .and_then(|id| self.window.cards().get(id))
            {
                by_owner
                    .entry(object.owner())
                    .or_default()
                    .push(object.id());
            }
        }
        let commanders = self
            .window
            .apnap_players()?
            .filter_map(|owner| {
                by_owner.remove(&owner).map(|domain| CommanderGroup {
                    owner,
                    domain,
                    selected: None,
                })
            })
            .collect();
        Ok(StateActions {
            protectors,
            start_speed: current
                .objects
                .values()
                .filter(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.has_keyword(KeywordAbility::StartYourEngines)
                })
                .filter_map(|c| c.controller)
                .filter(|p| self.speed(*p) == 0)
                .collect(),
            commanders,
            detach,
            dead,
            cancellations: self
                .characteristics
                .counter_cancellations()
                .into_iter()
                .filter(|(object, _)| {
                    self.window
                        .cards()
                        .get(*object)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                        && !self.sba_exempt_permanent(&current, *object)
                })
                .collect(),
            departed_copies: self
                .window
                .spell_copies()
                .iter()
                .filter(|(_, c)| c.zone != ObjectZone::Stack)
                .map(|(id, c)| (*id, c.clone()))
                .collect(),
            departed_tokens: self
                .window
                .cards()
                .iter()
                .filter(|object| {
                    (object.is_token()
                        && object.zone() != ObjectZone::Battlefield
                        && !self.tokens_persist_for_owner(&current, object.owner()))
                        || (object.is_spell_copy()
                            && object.zone() != ObjectZone::Stack
                            && !self.is_active_prepared_exile_copy(object.id()))
                })
                .map(GameObject::id)
                .collect(),
            losses,
            legends: self.collect_legend_conflicts(&current, event)?,
            movements: None,
        })
    }
    pub(super) fn progress_checks(
        mut self,
        mut journal: CheckJournal,
        mut append: RulesJournal,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        loop {
            self.sync_persistent_token_owners();
            if let Some(frame) = self.pending_scheme_choice_decision()? {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: journal,
                        frame: EffectDecision::EntryChoice(frame),
                        journal: DamageJournal::default(),
                        declarations: vec![],
                        assignments: vec![],
                        draws: DrawJournal::default(),
                    },
                    append,
                ));
            }
            if let Some(frame) = self.linked_return_decision()? {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: journal,
                        frame,
                        journal: DamageJournal::default(),
                        declarations: vec![],
                        assignments: vec![],
                        draws: DrawJournal::default(),
                    },
                    append,
                ));
            }
            let process = self.check_process()?.clone();
            match process.phase {
                CheckPhase::Discard { .. } | CheckPhase::DiscardSelection { .. } => {
                    return self.pending_checks(journal, append);
                }
                CheckPhase::CleanupMoves {
                    player,
                    domain,
                    required,
                    selected,
                    mut moves,
                } => {
                    self.authorize_cleanup_moves(
                        player,
                        &domain,
                        required,
                        &selected,
                        &moves,
                        self.check_process()?,
                    )?;
                    let pending = self.advance_check_moves(&mut moves)?;
                    self.check_process_mut()?.phase = CheckPhase::CleanupMoves {
                        player,
                        domain,
                        required,
                        selected,
                        moves,
                    };
                    if pending {
                        return self.pending_checks(journal, append);
                    }
                    self.commit_cleanup_moves(&mut journal, &mut append, turn)?;
                }
                CheckPhase::Sector { .. } => return self.pending_checks(journal, append),
                CheckPhase::Observe => {
                    if self.window.participants().len() != self.window.original_participants().len()
                    {
                        self.triggers.retain_waiting_for(self.window.participants());
                    }
                    let current = self.evaluated_characteristics()?;
                    if let Some(phase) = self.next_sector_assignment(&current)? {
                        self.check_process_mut()?.phase = phase;
                        return self.pending_checks(journal, append);
                    }
                    let actions = self.collect_evaluated_actions(process.event, current)?;
                    #[cfg(test)]
                    super::characteristic_observations::checks_observed(
                        &self,
                        process.boundary,
                        process.event,
                        actions.is_empty(),
                    );
                    if actions.is_empty() {
                        self.deathtouch_damage.clear();
                        if process.boundary == CheckBoundary::Priority
                            && !self.ending_turn
                            && !self.ending_combat_phase
                        {
                            // CR 603.8: Evaluate state triggers on priority check even when no
                            // prior game event ran (e.g. turn start or seeded battlefield state).
                            let evaluated = self.evaluated_characteristics()?;
                            let has_state_trigger_source = evaluated.objects.values().any(|obj| {
                                obj.zone == ObjectZone::Battlefield
                                    && obj.printed_text.triggered.iter().any(|ab| {
                                        matches!(
                                            &*ab.condition.event,
                                            crate::program::TriggerEvent::StateThreshold(_)
                                        )
                                    })
                            });
                            if has_state_trigger_source {
                                let before = self.rules_snapshot(None)?;
                                self.emit_from(
                                    EventCause::StateBasedActions {
                                        event: process.event,
                                        boundary: process.boundary,
                                    },
                                    &before,
                                    None,
                                    &mut append,
                                    |_, _, _| Ok(Vec::new()),
                                )?;
                            }
                            if self.triggers.waiting_count() != 0 {
                                self.start_placement()?;
                                continue;
                            }
                        }
                        return self.complete_checks(
                            process.boundary,
                            process.performed,
                            journal,
                            append,
                        );
                    }
                    self.check_process_mut()?.phase = CheckPhase::Actions(Box::new(actions));
                }
                CheckPhase::Actions(actions) => {
                    self.validate_state_actions(&actions, process.event)?;
                    if actions.protectors.iter().any(|p| p.selected.is_none())
                        || actions.commanders.iter().any(|g| g.selected.is_none())
                        || actions.legends.iter().any(|s| s.keep.is_none())
                    {
                        return self.pending_checks(journal, append);
                    }
                    let Some(movements) = &actions.movements else {
                        let movements = self.determine_state_movements(&actions)?;
                        let CheckPhase::Actions(current) = &mut self.check_process_mut()?.phase
                        else {
                            return Err(EffectError::WrongPhase);
                        };
                        current.movements = Some(movements);
                        continue;
                    };
                    self.authorize_state_movements(&actions, movements, self.check_process()?)?;
                    let mut moves = movements.moves.clone();
                    let pending = self.advance_check_moves(&mut moves)?;
                    let CheckPhase::Actions(current) = &mut self.check_process_mut()?.phase else {
                        return Err(EffectError::WrongPhase);
                    };
                    current
                        .movements
                        .as_mut()
                        .ok_or(EffectError::WrongPhase)?
                        .moves = moves.clone();
                    if pending {
                        return self.pending_checks(journal, append);
                    }
                    self.verify_check_moves(&moves)?;
                    let plan = self.zone_move_plan(
                        &moves.objects(),
                        &moves.orders()?,
                        moves.replacements(),
                    )?;
                    let selected: Vec<_> = actions
                        .commanders
                        .iter()
                        .filter_map(|g| g.selected.as_ref())
                        .flatten()
                        .copied()
                        .collect();
                    for record in self.commanders.values_mut() {
                        record.return_eligible = None;
                    }
                    if selected.is_empty() && actions.other_actions_empty() {
                        self.check_process_mut()?.phase = CheckPhase::Observe;
                        continue;
                    }
                    // CR704.8: retain the before-all-components world through publication.
                    let before = self.rules_snapshot(turn)?;
                    let mut occurrences = self.apply_regenerations(moves.replacements())?;
                    for change in &actions.protectors {
                        self.characteristics.battle_protectors.insert(
                            change.battle,
                            change.selected.ok_or(CheckError::WrongFrame)?,
                        );
                    }
                    for &player in &actions.start_speed {
                        self.characteristics.speed.insert(player, 1);
                        occurrences.push(RulesOccurrence::SpeedChanged {
                            player,
                            before: 0,
                            after: 1,
                        });
                    }
                    let mut logical_changes = Vec::new();
                    let logical = plan.logical;
                    let application = plan
                        .application
                        .into_iter()
                        .map(|(id, destination)| {
                            Ok((
                                id,
                                destination
                                    .physical(None)
                                    .ok_or(EffectError::InconsistentProgram)?,
                            ))
                        })
                        .collect::<Result<Vec<_>, EffectError>>()?;
                    let expected: BTreeSet<_> = movements
                        .dead
                        .keys()
                        .copied()
                        .filter(|id| {
                            !moves
                                .replacements()
                                .is_some_and(|b| b.saved_from_destruction(*id))
                        })
                        .collect();
                    if logical.len() != expected.len()
                        || application.len() != expected.len()
                        || logical.iter().copied().collect::<BTreeSet<_>>() != expected
                        || application
                            .iter()
                            .map(|(id, _)| *id)
                            .collect::<BTreeSet<_>>()
                            != expected
                    {
                        return Err(EffectError::InconsistentProgram);
                    }
                    if !application.is_empty() {
                        let (window, changes) = self
                            .window
                            .record_check_moves(self.window.revision(), application)?;
                        self.window = window;
                        if changes.len() != logical.len() {
                            return Err(EffectError::InconsistentProgram);
                        }
                        let mut by_before: BTreeMap<_, _> =
                            changes.into_iter().map(|m| (m.before.id(), m)).collect();
                        for id in logical {
                            let change = by_before
                                .remove(&id)
                                .ok_or(EffectError::InconsistentProgram)?;
                            journal.moves.push(CheckMoveRecord {
                                event: process.event,
                                boundary: process.boundary,
                                cause: CheckMoveCause::StateBasedAction,
                                before: change.before.clone(),
                                after: change.after.clone(),
                            });
                            logical_changes.push(change);
                        }
                        if !by_before.is_empty() {
                            return Err(EffectError::InconsistentProgram);
                        }
                    }
                    let mut commander_changes = Vec::new();
                    if !selected.is_empty() {
                        let (window, changes) = self.window.return_commanders(&selected)?;
                        self.window = window;
                        for change in &changes {
                            journal.moves.push(CheckMoveRecord {
                                event: process.event,
                                boundary: process.boundary,
                                cause: CheckMoveCause::StateBasedAction,
                                before: change.before.clone(),
                                after: change.after.clone(),
                            });
                        }
                        commander_changes = changes;
                    }
                    for &source in &actions.detach {
                        let before = self.characteristics.detach(source);
                        occurrences.push(RulesOccurrence::AttachmentChanged {
                            source,
                            before,
                            after: None,
                        });
                    }
                    for (object, after) in &actions.cancellations {
                        let previous = before.view().characteristics.counters(*object);
                        occurrences.push(RulesOccurrence::CountersCancelled {
                            object: *object,
                            removed: PowerToughnessCounters {
                                plus_one: previous.plus_one.minus(&after.plus_one),
                                minus_one: previous.minus_one.minus(&after.minus_one),
                            },
                            before: previous,
                            after: after.clone(),
                        });
                    }
                    self.characteristics
                        .apply_counter_cancellations(actions.cancellations);
                    if !actions.departed_copies.is_empty() {
                        self.window = self
                            .window
                            .cease_check_copies(self.window.revision(), &actions.departed_copies)?;
                        occurrences.extend(
                            actions
                                .departed_copies
                                .values()
                                .cloned()
                                .map(|copy| RulesOccurrence::CopyCeased { copy }),
                        );
                    }
                    if !actions.departed_tokens.is_empty() {
                        let (window, ceased) = self
                            .window
                            .cease_tokens(self.window.revision(), &actions.departed_tokens)?;
                        self.window = window;
                        if !self.characteristics.ext.prepared_exile_copies.is_empty() {
                            self.characteristics
                                .ext
                                .prepared_exile_copies
                                .retain(|_, copy_id| !actions.departed_tokens.contains(copy_id));
                        }
                        occurrences.extend(
                            ceased
                                .into_iter()
                                .map(|object| RulesOccurrence::TokenCeased { object }),
                        );
                    }
                    let check_evaluated = before.view().evaluated.clone();
                    let mut surviving_losses = BTreeSet::new();
                    let mut replaced_any_loss = false;
                    let apnap: Vec<SeatId> = self.window.apnap_players()?.collect();
                    for player in apnap {
                        if actions.losses.contains(&player) {
                            if self.player_cannot_lose(&check_evaluated, player, false)? {
                                continue;
                            }
                            let mut reasons = BTreeSet::new();
                            let poison_threshold: RulesInteger =
                                self.table_variant.poison_loss_threshold().into();
                            if self
                                .poison
                                .get(&player)
                                .is_some_and(|count| count >= &poison_threshold)
                            {
                                reasons.insert(PlayerLossReason::TenPoisonCounters);
                            }
                            reasons.extend(
                                self.commander_damage_losses()
                                    .filter(|(damaged, _)| *damaged == player)
                                    .map(|(_, card)| PlayerLossReason::CommanderCombatDamage(card)),
                            );
                            if self.failed_draws.contains(&player) {
                                reasons.insert(PlayerLossReason::FailedDraw);
                            }
                            if self.life.get(player).is_some_and(|life| *life <= 0.into())
                                && !self.player_cannot_lose(&check_evaluated, player, true)?
                            {
                                reasons.insert(PlayerLossReason::NonpositiveLife);
                            }
                            if reasons.is_empty() {
                                continue;
                            }
                            let loss_cause = EventCause::StateBasedActions {
                                event: process.event,
                                boundary: process.boundary,
                            };
                            if self.try_replace_player_loss(
                                &check_evaluated,
                                player,
                                loss_cause,
                                &mut append,
                            )? {
                                replaced_any_loss = true;
                                continue;
                            }
                            surviving_losses.insert(player);
                            occurrences.push(RulesOccurrence::PlayerLost { player, reasons });
                        }
                    }
                    // A surviving Usurper can take the crown once. Apply this after
                    // normal prevention/replacement and before publishing any loss.
                    if let Some(state) = self.kingdoms.as_mut()
                        && let Some(usurper) = state.pending_usurper.take()
                        && let Some(king) = state.king_seat()
                        && surviving_losses.contains(&king)
                        && !self.failed_draws.contains(&king)
                        && !surviving_losses.contains(&usurper)
                        && self.window.participants().contains(&usurper)
                    {
                        state
                            .record_elimination(king, Some(usurper), &mut surviving_losses)
                            .map_err(|_| EffectError::InconsistentProgram)?;
                        occurrences.retain(|event| !matches!(event, RulesOccurrence::PlayerLost { player, .. } if *player == king));
                        if self.life.get(king).is_some_and(|life| *life <= 0.into()) {
                            self.life.restore_total(king, 1.into());
                        }
                        if self.poison.get(&king).is_some_and(|n| {
                            *n >= self.table_variant.poison_loss_threshold().into()
                        }) {
                            self.poison.remove(&king);
                        }
                        self.clear_lethal_commander_damage(king);
                    }
                    self.state_based_losses.extend(surviving_losses);
                    self.failed_draws.clear();
                    self.deathtouch_damage.clear();
                    self.emit_from(
                        EventCause::StateBasedActions {
                            event: process.event,
                            boundary: process.boundary,
                        },
                        &before,
                        turn,
                        &mut append,
                        |previous, current, controllers| {
                            let mut moves = logical_changes
                                .iter()
                                .map(|change| {
                                    zone_occurrence_at(
                                        previous,
                                        current,
                                        change,
                                        ZoneReason::StateBased(
                                            *movements
                                                .dead
                                                .get(&change.before.id())
                                                .ok_or(EffectError::InconsistentProgram)?,
                                        ),
                                        controllers,
                                    )
                                })
                                .collect::<Result<Vec<_>, _>>()?;
                            for change in &commander_changes {
                                moves.push(zone_occurrence_at(
                                    previous,
                                    current,
                                    change,
                                    ZoneReason::CommanderReturn,
                                    controllers,
                                )?);
                            }
                            moves.append(&mut occurrences);
                            Ok(moves)
                        },
                    )?;
                    self.apply_zone_replacement_extras_from_movements(
                        moves.replacements(),
                        &logical_changes,
                        EventCause::StateBasedActions {
                            event: process.event,
                            boundary: process.boundary,
                        },
                        &mut append,
                    )?;
                    if !self.state_based_losses.is_empty() {
                        if self.checked_losses_conclude_game(&self.state_based_losses) {
                            return self.complete_checks(process.boundary, true, journal, append);
                        }
                        let departed = std::mem::take(&mut self.state_based_losses);
                        self.apply_player_departures(&departed, turn, &mut append)?;
                    }
                    // CR 104.4b / CR 704.3: An uninterruptible mandatory SBA loss-replacement
                    // loop (such as non-owned Lich's Mirror + Sulfuric Vortex at 0 life) repeats
                    // without ever granting priority and ends the game in a draw.
                    if replaced_any_loss && process.event.pass >= 8 {
                        self.triggered_mana_loop_draw = true;
                        return self.complete_checks(process.boundary, true, journal, append);
                    }
                    let current = self.check_process_mut()?;
                    current.performed = true;
                    current.event.pass = current
                        .event
                        .pass
                        .checked_add(1)
                        .ok_or(CheckError::IterationExhausted)?;
                    current.phase = CheckPhase::Observe;
                }
                CheckPhase::Placement(cursor) => {
                    let Some((_, instances)) = cursor.groups.get(cursor.player) else {
                        self.check_process_mut()?.phase = CheckPhase::Observe;
                        continue;
                    };
                    match cursor.stage {
                        PlacementStage::Ordering => {
                            if instances.is_empty() {
                                self.advance_placement_player()?;
                            } else if instances.len() == 1 {
                                self.stage_trigger_order(instances.clone())?;
                            } else {
                                return self.pending_checks(journal, append);
                            }
                        }
                        PlacementStage::Placing { order, position } => {
                            if position == order.len() {
                                self.advance_placement_player()?;
                            } else {
                                self.place_trigger_instance(&order, position, &mut append)?;
                            }
                        }
                        PlacementStage::Targets { .. } => {
                            return self.pending_checks(journal, append);
                        }
                    }
                }
            }
        }
    }
    fn advance_placement_player(&mut self) -> Result<(), EffectError> {
        let CheckPhase::Placement(cursor) = &mut self.check_process_mut()?.phase else {
            return Err(EffectError::WrongPhase);
        };
        cursor.player = cursor
            .player
            .checked_add(1)
            .ok_or(EffectError::InconsistentProgram)?;
        cursor.stage = PlacementStage::Ordering;
        Ok(())
    }
    fn pending_checks(
        self,
        checks: CheckJournal,
        append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let frame = if let Some(frame) = self.check_replacement_frame()? {
            EffectDecision::ZoneReplacement(frame)
        } else if let CheckPhase::Placement(cursor) = &self.check_process()?.phase {
            match cursor.stage {
                PlacementStage::Ordering => EffectDecision::Triggers(self.current_trigger_order()?),
                PlacementStage::Targets { .. } => {
                    EffectDecision::TriggerTarget(self.current_trigger_target()?)
                }
                PlacementStage::Placing { .. } => return Err(EffectError::InconsistentProgram),
            }
        } else {
            EffectDecision::Checks(self.current_check_decision()?)
        };
        Ok(RuleProgress::new(
            self,
            RuleResult::Pending {
                frame,
                checks,
                journal: DamageJournal::default(),
                declarations: vec![],
                assignments: vec![],
                draws: DrawJournal::default(),
            },
            append,
        ))
    }
    fn complete_checks(
        mut self,
        boundary: CheckBoundary,
        performed: bool,
        checks: CheckJournal,
        append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let waiting_triggers = self.triggers.waiting_count() != 0;
        if let Some(state) = self.kingdoms.as_mut() {
            state.pending_usurper = None;
        }
        self.prune_payloads();
        self.pending_work = None;
        if boundary == CheckBoundary::Priority && self.state_based_losses.is_empty() {
            self.window = if self.ending_turn || self.ending_combat_phase {
                self.window.finish_end_turn_checks()?
            } else {
                self.window.finish_checks(self.window.revision())?
            };
        }
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks,
                completion: RuleCompletion::Checks(CheckCompletion {
                    boundary,
                    performed,
                    waiting_triggers,
                }),
                journal: DamageJournal::default(),
                declarations: vec![],
                assignments: vec![],
                permanent_entry: None,
                draws: DrawJournal::default(),
            },
            append,
        ))
    }
}
fn valid_subset(rows: &[ObjectId], domain: &[ObjectId]) -> bool {
    let selected: BTreeSet<_> = rows.iter().copied().collect();
    selected.len() == rows.len() && selected.iter().all(|id| domain.contains(id))
}
