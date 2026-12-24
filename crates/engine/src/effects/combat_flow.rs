//! Declaration work under the existing executor/window/registry owner.
use super::*;
use crate::{
    combat::{
        AttackTap, AttackersDecision, BlockersDecision, CombatDecision, CombatDeclarationRecord,
        Combatant, DeclarationOrigin,
    },
    object_identity::GameObject,
    occurrence::{EventCause, RulesJournal, RulesOccurrence, StatusReason},
    turn::{TurnStage, TurnWork, WorkCompleted},
};

mod blocking;

fn obligation_owner(
    frame: &AttackersDecision,
    current: &EvaluatedCharacteristics,
    target: TargetRef,
) -> Option<SeatId> {
    match target {
        TargetRef::Player(seat) => Some(seat),
        TargetRef::Object(pw) if frame.planeswalkers().contains(&pw) => {
            current.get(pw).and_then(|v| v.controller)
        }
        _ => None,
    }
}

fn attack_company(current: &EvaluatedCharacteristics, id: ObjectId) -> (bool, bool) {
    use crate::characteristics::BlockingRestriction::{CanOnlyAttackAlone, CannotAttackAlone};
    current.get(id).map_or((false, false), |v| {
        (
            v.blocking_restrictions.contains(&CannotAttackAlone),
            v.blocking_restrictions.contains(&CanOnlyAttackAlone),
        )
    })
}

#[cfg(test)]
mod occurrence_tests;

/// Allocation positions before one accepted input. Retained actions keep their original identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AttackAllocationCut {
    window: [u64; 2],
    objects: [u64; 2],
    effects: [u64; 4],
    triggers: [u64; 3],
    damage: [u64; 4],
    mana_lot: u64,
}

impl EffectWindow {
    pub(crate) fn restore_attack_revision(&mut self, issued: u64) -> Result<(), EffectError> {
        if !self.is_paying_attack_cost() {
            return Err(CombatError::WrongFrame.into());
        }
        self.revision = self.revision.max(issued);
        Ok(())
    }
    pub(crate) fn attack_allocation_cut(&self) -> AttackAllocationCut {
        AttackAllocationCut {
            window: self.window.attack_allocation_mark(),
            objects: self.window.cards().attack_allocation_mark(),
            effects: self.characteristics.attack_allocation_mark(),
            triggers: self.triggers.attack_allocation_mark(),
            damage: self.damage_state.attack_allocation_mark(),
            mana_lot: self.floating_mana.next_id,
        }
    }
    pub(crate) fn retain_attack_allocation_cut(&mut self, mark: &AttackAllocationCut) {
        self.window.retain_attack_mark(mark.window);
        self.window.retain_attack_object_mark(mark.objects);
        self.characteristics.retain_attack_mark(mark.effects);
        self.triggers.retain_attack_mark(mark.triggers);
        self.damage_state.retain_attack_mark(mark.damage);
        self.floating_mana.next_id = self.floating_mana.next_id.max(mark.mana_lot);
    }

    pub fn combat_rules(&self) -> &CombatRules {
        &self.combat_rules
    }
    pub fn combat(&self) -> Option<&CombatState> {
        self.combat.as_ref()
    }

    pub(super) fn require_combat_work(
        &self,
        turn: &TurnScheduler,
        work: TurnWork,
    ) -> Result<(), EffectError> {
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        if turn.stage() != TurnStage::Work(work)
            || self.window.phase() != WindowPhase::TurnWork
            || !self.window.entries().is_empty()
        {
            return Err(EffectError::WrongPhase);
        }
        Ok(())
    }

    pub(super) fn resolve_keyword_trigger(
        &mut self,
        keyword: &crate::program::CombatTriggerKeyword,
        entry: StackEntryId,
        instruction: usize,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        use crate::characteristics::PowerToughness;
        use crate::program::CombatTriggerKeyword;
        let trigger = self
            .execution_bindings(entry)
            .and_then(|bindings| bindings.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let source = trigger.source.object.id();
        let (mut affected, power, toughness) = match keyword {
            CombatTriggerKeyword::Afflict(amount) => {
                let [cause] = trigger.causes.members() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let defender = cause
                    .related_player
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                return self.adjust_life_at_cut(
                    entry,
                    instruction,
                    defender,
                    &crate::life::LifeAdjustment::Lose(amount.clone()),
                    append,
                );
            }
            CombatTriggerKeyword::Melee => {
                let amount = RulesInteger::from_usize(
                    self.combat
                        .as_ref()
                        .map_or(0, crate::combat::CombatState::attacked_player_count),
                );
                (BTreeSet::from([source]), amount.clone(), amount)
            }
            CombatTriggerKeyword::Dethrone
            | CombatTriggerKeyword::Training
            | CombatTriggerKeyword::Renown(_) => {
                if !self
                    .window
                    .cards()
                    .get(source)
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                {
                    return Ok(());
                }
                let (amount, placement) = if let CombatTriggerKeyword::Renown(amount) = keyword {
                    if self.characteristics.renowned.contains(&source) {
                        return Ok(());
                    }
                    (
                        amount.clone(),
                        super::resolution_choices::CounterPlacement::Renown,
                    )
                } else if matches!(keyword, CombatTriggerKeyword::Training) {
                    (
                        1.into(),
                        super::resolution_choices::CounterPlacement::Training,
                    )
                } else {
                    (
                        1.into(),
                        super::resolution_choices::CounterPlacement::Ordinary,
                    )
                };
                return self.add_source_counters(
                    source,
                    entry,
                    instruction,
                    amount,
                    placement,
                    append,
                );
            }
            CombatTriggerKeyword::Decayed => {
                let controller = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongPhase)?
                    .controller();
                self.triggers.delay_sacrifice(
                    trigger.source.clone(),
                    controller,
                    crate::turn::Step::EndCombat,
                    vec![source],
                );
                return Ok(());
            }
            CombatTriggerKeyword::DoubleTeam => {
                let controller = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongPhase)?
                    .controller();
                let Some(obj) = self.window.cards().get(source) else {
                    return Ok(());
                };
                let crate::object_identity::ObjectOrigin::Card(card_id) = *obj.origin() else {
                    // Double team only triggers / conjures for non-token creatures.
                    return Ok(());
                };
                if self.characteristics.double_team_lost.contains(&card_id) {
                    return Ok(());
                }
                let Some(mut duplicate_program) = self.programs.get(&card_id).cloned() else {
                    return Ok(());
                };
                let strip_double_team = |prog: &mut crate::program::Program| {
                    prog.triggered.retain(|trig| {
                        !trig.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                crate::program::Instruction::MutateObject(spec)
                                    if matches!(
                                        spec.op,
                                        crate::toolbox::ObjectMutation::ResolveKeywordTrigger(
                                            CombatTriggerKeyword::DoubleTeam
                                        )
                                    )
                            )
                        })
                    });
                };
                strip_double_team(&mut duplicate_program);
                if let Some(orig_prog) =
                    std::sync::Arc::make_mut(&mut self.programs).get_mut(&card_id)
                {
                    strip_double_team(orig_prog);
                }
                let is_daybound = duplicate_program.nightbound_back.is_some();
                let max_prog_id = self.programs.keys().next_back().map_or(0, |c| c.0);
                let max_obj_id = self.window.cards().max_card_id().map_or(0, |c| c.0);
                let new_card_id = max_prog_id
                    .max(max_obj_id)
                    .checked_add(1)
                    .map(crate::object_identity::CardId)
                    .ok_or(EffectError::InconsistentProgram)?;
                let before = self.rules_snapshot(None)?;
                std::sync::Arc::make_mut(&mut self.programs).insert(new_card_id, duplicate_program);
                self.characteristics.double_team_lost.insert(card_id);
                self.characteristics.double_team_lost.insert(new_card_id);
                let created = self.window.conjure_card(
                    new_card_id,
                    controller,
                    crate::object_identity::ObjectDestination::Hand,
                    is_daybound,
                )?;
                let after_snap = self.rules_snapshot(None)?;
                if let Some(after_app) = after_snap.view().appearance(created.id()) {
                    let mut before_app = after_app.clone();
                    before_app.object = after_app.object.as_outside_the_game();
                    before_app.attached_to = None;
                    self.emit_from(
                        EventCause::Instruction { entry, instruction },
                        &before,
                        None,
                        append,
                        |_, _, _| {
                            Ok(vec![crate::occurrence::RulesOccurrence::ZoneChange(
                                Box::new(crate::occurrence::ZoneOccurrence {
                                    additional_arrivals: Vec::new(),
                                    madness: false,
                                    before: before_app.clone(),
                                    after: after_app.clone(),
                                    reason: crate::occurrence::ZoneReason::Conjure,
                                }),
                            )])
                        },
                    )?;
                }
                return Ok(());
            }
            CombatTriggerKeyword::Mobilize(_) => return Err(EffectError::InconsistentProgram), // Created by the token-entry driver.
            CombatTriggerKeyword::Ingest => {
                let [cause] = trigger.causes.members() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let crate::occurrence::TriggerRelated::CombatDamageToPlayer { player, .. } =
                    cause.related
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                return self.exile_top_for_ingest(entry, instruction, player, append);
            }
            CombatTriggerKeyword::Poisonous(amount) => {
                let [cause] = trigger.causes.members() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let crate::occurrence::TriggerRelated::CombatDamageToPlayer { player, .. } =
                    cause.related
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let controller = trigger
                    .source
                    .object
                    .controller()
                    .ok_or(EffectError::InconsistentProgram)?;
                if !self.window.participants().contains(&player) || !amount.is_positive() {
                    return Ok(());
                }
                let before = self.rules_snapshot(None)?;
                if self.player_counter_prevented(
                    &before.view().evaluated,
                    player,
                    CounterKind::Poison,
                )? {
                    return Ok(());
                }
                let Some(effective_amount) = self.apply_put_counters_event_replacement(
                    &before.view().evaluated,
                    None,
                    player,
                    CounterKind::Poison,
                    amount,
                    EventCause::Instruction { entry, instruction },
                    append,
                )?
                else {
                    return Ok(());
                };
                let value = self.apply_poison(
                    player,
                    vec![crate::occurrence::PoisonContribution {
                        origin: crate::occurrence::PoisonOrigin::Poisonous(entry),
                        source: crate::damage::DamageSourceId::Object(source),
                        controller,
                        amount: effective_amount,
                    }],
                );
                return self.emit_from(
                    EventCause::Instruction { entry, instruction },
                    &before,
                    None,
                    append,
                    |_, _, _| Ok(vec![value]),
                );
            }
            CombatTriggerKeyword::Prowess => (BTreeSet::from([source]), 1.into(), 1.into()),
            CombatTriggerKeyword::Bushido(amount) => {
                (BTreeSet::from([source]), amount.clone(), amount.clone())
            }
            CombatTriggerKeyword::Frenzy(amount) => {
                (BTreeSet::from([source]), amount.clone(), 0.into())
            }
            CombatTriggerKeyword::Rampage(amount) => {
                let count = self
                    .combat
                    .iter()
                    .flat_map(|combat| combat.blockers())
                    .filter(|row| row.attackers().contains(&source))
                    .count();
                let bonus = amount.times(&RulesInteger::from_usize(count.saturating_sub(1)));
                (BTreeSet::from([source]), bonus.clone(), bonus)
            }
            CombatTriggerKeyword::ArtRampage(amount) => {
                let [cause] = trigger.causes.members() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let crate::occurrence::TriggerRelated::Combatant(blocker) = cause.related else {
                    return Err(EffectError::InconsistentProgram);
                };
                let figures = self
                    .window
                    .cards()
                    .get(blocker)
                    .and_then(|obj| obj.base_program(&self.programs))
                    .and_then(|prog| prog.printing_metadata.as_deref())
                    .and_then(|meta| meta.art_figure_count)
                    .unwrap_or(0);
                let extra = usize::from(figures.saturating_sub(1));
                let bonus = amount.times(&RulesInteger::from_usize(extra));
                (BTreeSet::from([source]), bonus.clone(), bonus)
            }
            CombatTriggerKeyword::Flanking => {
                let [cause] = trigger.causes.members() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let crate::occurrence::TriggerRelated::Combatant(blocker) = cause.related else {
                    return Err(EffectError::InconsistentProgram);
                };
                (BTreeSet::from([blocker]), (-1).into(), (-1).into())
            }
            CombatTriggerKeyword::BattleCry => {
                let attackers = self
                    .combat
                    .iter()
                    .flat_map(|combat| combat.attackers())
                    .map(|row| row.combatant().object())
                    .filter(|&id| id != source)
                    .collect();
                (attackers, 1.into(), 0.into())
            }
        };
        affected.retain(|id| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
        });
        self.modify_combat_objects(
            entry,
            instruction,
            affected,
            PowerToughness { power, toughness },
            append,
        )
    }

    fn modify_combat_objects(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        affected: BTreeSet<ObjectId>,
        adjustment: crate::characteristics::PowerToughness,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        use crate::characteristics::{ResolvedDuration, ResolvedPart, ResolvedParts};
        if affected.is_empty() || (adjustment.power == 0.into() && adjustment.toughness == 0.into())
        {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let effect = self.characteristics.add_effect_for_objects(
            entry,
            affected,
            ResolvedParts(vec![ResolvedPart::ModifyPT(adjustment)]),
            ResolvedDuration::UntilEndOfTurn,
        )?;
        self.emit_from(
            EventCause::Instruction { entry, instruction },
            &before,
            None,
            append,
            |previous, current, _| {
                let appearances = characteristic_appearance_changes(
                    previous,
                    current,
                    effect.affected.iter().copied(),
                )?;
                Ok(vec![RulesOccurrence::ContinuousEffectCreated {
                    effect,
                    appearances,
                }])
            },
        )
    }
    fn soulbond_allows_combat(
        &self,
        creature: &ObjectCharacteristics,
        world: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::characteristics::BlockingRestriction;
        if !creature
            .blocking_restrictions
            .contains(&BlockingRestriction::RequiresSoulbondPartner)
        {
            return true;
        }
        self.characteristics
            .paired_creatures
            .get(&creature.object)
            .and_then(|partner| world.get(*partner))
            .is_some_and(|partner| {
                partner.zone == ObjectZone::Battlefield
                    && partner.is_creature()
                    && partner.controller == creature.controller
                    && (partner.printed_text.triggered.iter().any(|trigger| {
                        partner.abilities.triggered.contains(&trigger.id)
                            && matches!(
                                &*trigger.condition.event,
                                crate::program::TriggerEvent::Keyword(
                                    crate::program::TriggerKeywordEvent::Soulbond { .. }
                                )
                            )
                    }) || partner.granted_triggers.values().flatten().any(|trigger| {
                        matches!(
                            &*trigger.condition.event,
                            crate::program::TriggerEvent::Keyword(
                                crate::program::TriggerKeywordEvent::Soulbond { .. }
                            )
                        )
                    }))
            })
    }
    fn eligible_attackers(&self, actor: SeatId) -> Result<Vec<ObjectId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        if self.temporary_rules.iter().any(|active| {
            matches!(
                active.rule,
                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                    kind: crate::program::TempPlayerRestrictionKind::CantAttack,
                    ..
                }
            ) && self.temporary_rule_applies_to_player(active, actor)
        }) {
            return Ok(Vec::new());
        }
        Ok(self
            .window
            .cards()
            .iter()
            .filter(|card| {
                card.zone() == ObjectZone::Battlefield
                    && card.tapped() == Some(false)
                    && evaluated.get(card.id()).is_some_and(|current| {
                        current.controller == Some(actor)
                            && current.is_creature()
                            && !current.has_type(CardType::Battle)
                            && (!self.characteristics.current_combat_aggressive_only
                                || current.has_keyword(KeywordAbility::Aggressive))
                            && (!current.has_keyword(KeywordAbility::Defender)
                                || current.blocking_restrictions.contains(
                                    &crate::characteristics::BlockingRestriction::CanAttackAsThoughNoDefender,
                                )
                                || self.can_attack_any_target_as_though_no_defender(
                                    &evaluated,
                                    actor,
                                    card.id(),
                                ))
                            && self.blessing_allows_combat(current, actor)
                            && self.soulbond_allows_combat(current, &evaluated)
                            && !current.blocking_restrictions.contains(
                                &crate::characteristics::BlockingRestriction::CannotAttackOrBlock,
                            )
                            && !current.blocking_restrictions.contains(
                                &crate::characteristics::BlockingRestriction::CannotAttack,
                            )
                            && (card.has_continuous_control_since_turn_start() == Some(true)
                                || current.has_keyword(KeywordAbility::Haste)
                                || current.has_keyword(KeywordAbility::SuperHaste)
                                || self.can_attack_any_target_as_though_haste(
                                    &evaluated,
                                    actor,
                                    card.id(),
                                ))
                    })
            })
            .map(GameObject::id)
            .collect())
    }
    /// Player defending this attackable permanent, including a battle's protector.
    pub fn permanent_defender(&self, view: &ObjectCharacteristics) -> Option<SeatId> {
        if view.zone != ObjectZone::Battlefield {
            return None;
        }
        if view.has_type(CardType::Battle) {
            self.characteristics
                .battle_protectors
                .get(&view.object)
                .copied()
        } else if view.has_type(CardType::Planeswalker) {
            view.controller
        } else {
            None
        }
    }

    fn attackable_opponents(&self, actor: SeatId) -> Result<Vec<SeatId>, CombatError> {
        let mut opponents = self.opponents_of(actor)?;
        if self.emperor.is_some()
            || self.table_variant == crate::variants::TableVariant::AlternatingTeams
        {
            opponents.retain(|&defender| {
                crate::variants::circular_seat_distance(self.window.participants(), actor, defender)
                    == Some(1)
            });
        }
        Ok(opponents)
    }

    pub(crate) fn attack_destinations(
        &self,
        controller: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> Result<BTreeMap<TargetRef, SeatId>, EffectError> {
        let opponents = self.attackable_opponents(controller)?;
        let mut defenders: BTreeMap<_, _> = opponents
            .iter()
            .map(|&player| (TargetRef::Player(player), player))
            .collect();
        for permanent in current.objects.values() {
            if let Some(player) = self
                .permanent_defender(permanent)
                .filter(|player| opponents.contains(player))
            {
                defenders.insert(TargetRef::Object(permanent.object), player);
            }
        }
        Ok(defenders)
    }

    pub(super) fn attack_defender_frame(&self) -> Result<Option<AttackDefenderFrame>, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let attacker_opt = if let Ok(Instruction::MutateObject(spec)) = self.current_instruction()
            && !matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
        {
            self.eval_object_query_at(entry.controller(), Some(entry), &spec.source, Some(cursor))?
                .into_iter()
                .next()
        } else {
            self.legal_permanent_targets()?.into_iter().next()
        };
        let Some(attacker) = attacker_opt else {
            return Ok(None);
        };
        let Some(membership) = self
            .combat
            .as_ref()
            .and_then(|combat| combat.attacker(attacker))
        else {
            return Ok(None);
        };
        let defenders = self.attack_destinations(
            membership.combatant().controller(),
            &self.evaluated_characteristics()?,
        )?;
        Ok(Some(AttackDefenderFrame {
            revision: self.revision,
            entry: entry.id(),
            instruction: cursor.instruction,
            chooser: entry.controller(),
            attacker,
            defenders,
        }))
    }
    pub(super) fn resume_attack_defender(
        &self,
        expected: u64,
        frame: &AttackDefenderFrame,
        actor: SeatId,
        selected: Option<TargetRef>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if actor != frame.chooser {
            return Err(EffectError::WrongChooser);
        }
        if self.pending_entering_attacker_decision().as_ref()
            == Some(&EffectDecision::ReselectAttackDefender(frame.clone()))
        {
            if actor != frame.chooser {
                return Err(EffectError::WrongChooser);
            }
            let Some(target) = selected else {
                return Err(CombatError::IllegalDefender.into());
            };
            let &seat = frame
                .defenders
                .get(&target)
                .ok_or(CombatError::IllegalDefender)?;
            let mut next = self.clone();
            next.revision = revision;
            next.pending_entering_attackers.pop_front();
            next.put_attacking_at(frame.attacker, seat, target)?;
            if next.pending_entering_attackers.is_empty()
                && next.pending_work.is_none()
                && next.window.resolving().is_none()
            {
                return Ok(RuleProgress::new(
                    next,
                    RuleResult::Complete {
                        checks: CheckJournal::default(),
                        completion: RuleCompletion::Resolution,
                        declarations: vec![],
                        assignments: vec![],
                        permanent_entry: None,
                        journal: DamageJournal::default(),
                        draws: DrawJournal::default(),
                    },
                    RulesJournal::default(),
                ));
            }
            return next.progress_rules(
                DamageJournal::default(),
                vec![],
                vec![],
                DrawJournal::default(),
                RulesJournal::default(),
            );
        }
        let is_reselect = matches!(
            self.current_instruction()?,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::Combat(
                        crate::toolbox::ObjectCombatOp::ReselectAttackDefender
                    )
                )
        );
        if !is_reselect || self.attack_defender_frame()?.as_ref() != Some(frame) {
            return Err(EffectError::WrongResolutionFrame);
        }
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        if let Some(to) = selected {
            let &player = frame
                .defenders
                .get(&to)
                .ok_or(CombatError::IllegalDefender)?;
            let before = next.rules_snapshot(None)?;
            let walker = match to {
                TargetRef::Player(_) => None,
                TargetRef::Object(id) => Some(id),
                TargetRef::Stack(_) => return Err(CombatError::IllegalDefender.into()),
            };
            let walker_meta =
                walker.map(|wid| next.attacked_permanent_meta(&before.view().evaluated, wid));
            let combat = next.combat.as_mut().ok_or(CombatError::IllegalAttacker)?;
            let member = combat
                .attacker(frame.attacker)
                .ok_or(CombatError::IllegalAttacker)?;
            let from = member
                .defending_planeswalker()
                .map_or(TargetRef::Player(member.defender()), TargetRef::Object);
            if from != to {
                combat.reselect_defender(frame.attacker, player, walker)?;
                if let Some((perm_ctrl, is_battle)) = walker_meta {
                    combat.set_attacked_permanent_meta(frame.attacker, perm_ctrl, is_battle);
                }
                next.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: frame.entry,
                        instruction: frame.instruction,
                    },
                    &before,
                    None,
                    &mut append,
                    |_, _, _| {
                        Ok(vec![
                            crate::occurrence::RulesOccurrence::AttackDefenderChanged {
                                attacker: frame.attacker,
                                from,
                                to,
                            },
                        ])
                    },
                )?;
            }
        }
        next.advance_instruction()?;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )
    }
    pub(super) fn build_raw_attacker_decision(
        &self,
        player: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<AttackersDecision, EffectError> {
        let defenders = self.attackable_opponents(player)?;
        let eligible = if defenders.is_empty() {
            vec![]
        } else {
            self.eligible_attackers(player)?
        };
        let eligible_permanents = evaluated.objects.values().filter(|view| {
            self.permanent_defender(view)
                .is_some_and(|seat| defenders.contains(&seat))
        });
        let planeswalkers = eligible_permanents
            .clone()
            .filter(|view| view.has_type(CardType::Planeswalker))
            .map(|view| view.object)
            .collect();
        let battles = eligible_permanents
            .filter(|view| view.has_type(CardType::Battle))
            .map(|view| view.object)
            .collect();
        let attacker_chooser = self.turn_attacking_chooser.unwrap_or(player);
        let mut frame =
            AttackersDecision::new(self.revision, attacker_chooser, eligible, defenders)
                .with_attacking_player(player)
                .with_planeswalkers(planeswalkers)
                .with_battles(battles);
        frame.observe_banding(evaluated, &self.name_rules);
        Ok(frame)
    }

    fn build_attacker_decision(
        &self,
        player: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<AttackersDecision, EffectError> {
        let mut frame = self.build_raw_attacker_decision(player, evaluated)?;
        self.apply_attack_requirements(&mut frame, evaluated)?;
        Ok(frame)
    }

    /// One maximum-scoring assignment for the acting player. Previous
    /// declarations are pinned. Future teammates remain private.
    /// Returns a context error outside the declaration, or a combat error
    /// if no completion exists under the current frame.
    pub fn attack_requirement_plan(&self) -> Result<Vec<(ObjectId, TargetRef)>, EffectError> {
        let Some(PendingWork::Combat(cursor)) = self.pending_work.as_ref() else {
            return Err(CombatError::WrongFrame.into());
        };
        let CombatDecision::Attackers(frame) = &cursor.frame else {
            return Err(CombatError::WrongFrame.into());
        };
        if frame.payment().is_some() {
            return Err(CombatError::WrongFrame.into());
        }
        if frame.scores_with_caps.is_empty() {
            let mut rows = Vec::new();
            for (&id, targets) in frame.required_attacks() {
                if let Some(&target) = targets
                    .iter()
                    .find(|&&target| frame.free_attacks.contains(&(id, target)))
                {
                    rows.push((id, target));
                    if frame.single_attacker() {
                        return Ok(rows);
                    }
                }
            }
            if rows.is_empty()
                && frame.single_attacker()
                && let Some((&id, targets)) = frame.required_attacks().iter().next()
                && let Some(&target) = targets.first()
            {
                rows.push((id, target));
            }
            return Ok(rows);
        }
        let selected = cursor
            .staged_attacks
            .iter()
            .flat_map(|s| s.selected.iter().copied())
            .collect::<Vec<_>>();
        let current = self.evaluated_characteristics()?;
        let offered = |id| frame.eligible_attackers().contains(&id);
        let mut rows = frame.attack_completion(
            &selected,
            |id| {
                offered(id)
                    || frame
                        .team_controllers
                        .get(&id)
                        .is_some_and(|seat| cursor.remaining_actors.contains(seat))
            },
            |target| obligation_owner(frame, &current, target),
            |id| attack_company(&current, id),
            true,
        )?;
        rows.retain(|&(id, _)| offered(id));
        Ok(rows)
    }

    pub(crate) fn begin_declare_attackers(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_combat_work(turn, TurnWork::DeclareAttackers)?;
        if self.pending_work.is_some() || self.combat.is_some() {
            return Err(EffectError::WrongPhase);
        }
        let mut next = self.clone();
        next.revision = revision;
        let evaluated = next.evaluated_characteristics()?;
        // Keep one pass action if every attack lacks a payment. A teammate
        // without a legal attacker must never count as a later alternative
        // to the current player's required attack.
        let mut pass_only = None;
        let mut actors = Vec::new();
        for seat in next.active_team_seats() {
            let frame = next.build_attacker_decision(seat, &evaluated)?;
            if !frame.defenders().is_empty() {
                next.characteristics
                    .could_attack_this_turn
                    .extend(frame.eligible_attackers().iter().copied());
            }
            if !frame.eligible_attackers().is_empty() {
                actors.push(seat);
            } else if frame.missing_attack_payment {
                pass_only.get_or_insert(seat);
            }
        }
        if actors.is_empty() {
            actors.extend(pass_only);
        }
        let before_all = Arc::new(next.clone());
        next.advance_attacker_actors(
            actors,
            Vec::new(),
            Some(before_all),
            turn,
            RulesJournal::default(),
        )
    }

    fn advance_attacker_actors(
        mut self,
        remaining: Vec<SeatId>,
        staged_attacks: Vec<crate::combat::StagedTeamAttack>,
        attack_before: Option<Arc<EffectWindow>>,
        turn: &TurnScheduler,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut remaining_iter = remaining.into_iter();
        while let Some(player) = remaining_iter.next() {
            let frame = self.build_attacker_decision(player, &evaluated)?;
            if !frame.defenders().is_empty() {
                self.characteristics
                    .could_attack_this_turn
                    .extend(frame.eligible_attackers().iter().copied());
            }
            if !frame.has_attack_prompt() {
                continue;
            }
            let mut frame = frame;
            let staged = staged_attacks.iter().flat_map(|stage| &stage.selected);
            let mut staged_count = 0usize;
            let mut occupied = BTreeMap::new();
            let mut alone = false;
            for attack in staged {
                staged_count += 1;
                let target = attack
                    .defending_planeswalker
                    .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
                *occupied.entry(target).or_insert(0usize) += 1;
                alone |= evaluated.get(attack.attacker).is_some_and(|v| {
                    v.blocking_restrictions
                        .contains(&crate::characteristics::BlockingRestriction::CanOnlyAttackAlone)
                });
            }
            if staged_count > 0 {
                let full = alone
                    || frame.single_attacker()
                    || frame.max_attackers.is_some_and(|max| staged_count >= max);
                // Combined validation still uses the original team caps. Only
                // remove destinations which a previous teammate filled.
                let destinations: Vec<_> = frame
                    .defenders()
                    .iter()
                    .copied()
                    .map(TargetRef::Player)
                    .chain(
                        frame
                            .planeswalkers()
                            .iter()
                            .chain(frame.battles())
                            .copied()
                            .map(TargetRef::Object),
                    )
                    .collect();
                for id in frame.eligible_attackers().to_vec() {
                    for (&target, &count) in &occupied {
                        if frame
                            .defender_target_caps
                            .get(&target)
                            .is_some_and(|&cap| count >= cap)
                            || matches!(target, TargetRef::Player(seat) if frame.capped_defenders().contains(&seat))
                        {
                            frame.forbid_defender(id, target);
                        }
                    }
                    if full
                        || destinations.iter().all(|target| {
                            frame
                                .forbidden_defenders()
                                .get(&id)
                                .is_some_and(|set| set.contains(target))
                        })
                        || evaluated.get(id).is_some_and(|v| {
                            v.blocking_restrictions.contains(
                                &crate::characteristics::BlockingRestriction::CanOnlyAttackAlone,
                            )
                        })
                    {
                        frame.exclude_attacker(id);
                    }
                }
            }
            // A partner may only come from this declaration or a later
            // teammate. A player forbidden to send an odd number cannot
            // supply a single creature, even when attacks are voluntary.
            if staged_count == 0 && !frame.scores_with_caps.is_empty() {
                use crate::characteristics::BlockingRestriction::{
                    CanOnlyAttackAlone, CannotAttackAlone,
                };
                let mut counts = BTreeMap::new();
                for &id in frame.scores_with_caps.keys() {
                    if let Some(view) = evaluated.get(id)
                        && !view.blocking_restrictions.contains(&CanOnlyAttackAlone)
                        && let Some(controller) = view.controller
                        && (controller == player || remaining_iter.as_slice().contains(&controller))
                    {
                        *counts.entry(controller).or_insert(0usize) += 1;
                    }
                }
                let possible: usize = counts
                    .into_iter()
                    .map(|(controller, n)| {
                        let odd = if controller == player {
                            frame.forbidden_attack_parity()
                        } else {
                            frame.team_parity.get(&controller).copied()
                        };
                        n - usize::from(odd == Some(n % 2 == 1))
                    })
                    .sum();
                let only_one = frame.eligible_attackers().len() == 1
                    && frame.forbidden_attack_parity() == Some(true);
                for id in frame.eligible_attackers().to_vec() {
                    if only_one
                        || (possible < 2
                            && evaluated.get(id).is_some_and(|v| {
                                v.blocking_restrictions.contains(&CannotAttackAlone)
                            }))
                    {
                        frame.exclude_attacker(id);
                    }
                }
            }
            frame.staged_targets = occupied;
            let frame = CombatDecision::Attackers(frame);
            self.pending_work = Some(PendingWork::Combat(CombatCursor {
                attack_payment: None,
                block_payment: None,
                frame: frame.clone(),
                remaining_actors: remaining_iter.collect(),
                staged_attacks,
                staged_blocks: vec![],
                attack_before,
                assignments: vec![],
            }));
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    journal: DamageJournal::default(),
                    assignments: vec![],
                    frame: EffectDecision::Combat(frame),
                    declarations: vec![],
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        if staged_attacks.is_empty() {
            let player = self.window.active_player();
            let before = self.rules_snapshot(Some(turn))?;
            self.combat = Some(CombatState::new(vec![])?);
            self.emit_attackers_declaration(
                &before,
                turn,
                player,
                DeclarationOrigin::ForcedEmpty,
                vec![],
                &mut append,
            )?;
            return Ok(RuleProgress::new(
                self,
                RuleResult::Complete {
                    checks: CheckJournal::default(),
                    journal: DamageJournal::default(),
                    assignments: vec![],
                    permanent_entry: None,
                    completion: RuleCompletion::TurnWork(WorkCompleted::DeclareAttackers),
                    declarations: vec![CombatDeclarationRecord::Attackers {
                        player,
                        origin: DeclarationOrigin::ForcedEmpty,
                        attackers: vec![],
                        taps: vec![],
                    }],
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        self.finish_staged_attacks(staged_attacks, turn, append)
    }

    pub(super) fn combat_declaration_departure_admitted(
        &self,
        issued: Option<&EffectDecision>,
    ) -> bool {
        matches!((&self.pending_work, issued),
            (Some(PendingWork::Combat(cursor)), Some(EffectDecision::Combat(frame)))
            if cursor.attack_payment.is_none()
                && cursor.block_payment.is_none()
                && cursor.frame == *frame
                && matches!(frame, CombatDecision::Attackers(_) | CombatDecision::Blockers(_)))
    }

    /// Reissue the exact pending declaration and its unvisited suffix against the living table.
    pub(super) fn progress_combat_declaration_after_departure(
        mut self,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let Some(PendingWork::Combat(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongPhase);
        };
        match cursor.frame {
            CombatDecision::Attackers(frame) => {
                self.require_combat_work(turn, TurnWork::DeclareAttackers)?;
                let remaining = std::iter::once(frame.attacking_player())
                    .chain(cursor.remaining_actors)
                    .filter(|seat| self.window.participants().contains(seat))
                    .collect();
                let staged = cursor
                    .staged_attacks
                    .into_iter()
                    .filter(|s| self.window.participants().contains(&s.player))
                    .collect();
                self.advance_attacker_actors(
                    remaining,
                    staged,
                    cursor.attack_before,
                    turn,
                    RulesJournal::default(),
                )
            }
            CombatDecision::Blockers(frame) => {
                self.require_combat_work(turn, TurnWork::DeclareBlockers)?;
                let remaining = std::iter::once(frame.defending_player())
                    .chain(cursor.remaining_actors)
                    .filter(|seat| self.window.participants().contains(seat))
                    .collect();
                let staged_blocks = cursor
                    .staged_blocks
                    .into_iter()
                    .filter(|s| self.window.participants().contains(&s.player))
                    .collect();
                self.advance_blocker_actors(
                    remaining,
                    staged_blocks,
                    vec![],
                    turn,
                    RulesJournal::default(),
                )
            }
            CombatDecision::DamageAssignments(_) => Err(EffectError::WrongPhase),
        }
    }
    pub(crate) fn begin_declare_blockers(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_combat_work(turn, TurnWork::DeclareBlockers)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        if !combat.had_attackers() {
            return Err(CombatError::InvalidContext.into());
        }
        let attacked: BTreeSet<_> = combat.attackers().map(|a| a.defender()).collect();
        let remaining = if let Some(active) = self.window.active_participant() {
            let shared_team = self.table_variant.uses_shared_team_turns();
            self.opponents_of(active)?
                .into_iter()
                .filter(|player| {
                    attacked.contains(player)
                        || (shared_team
                            && attacked.iter().any(|&def| {
                                crate::variants::are_teammates(&self.seat_teams, def, *player)
                            }))
                })
                .collect()
        } else {
            vec![]
        };
        let mut next = self.clone();
        next.revision = revision;
        next.combat
            .as_mut()
            .ok_or(CombatError::InvalidContext)?
            .begin_blockers();
        next.advance_blocker_actors(remaining, vec![], vec![], turn, RulesJournal::default())
    }
    /// Process only actual attacked actors. Unattacked opponents have no player
    /// submission; a singleton empty block domain is explicitly kernel-completed.
    fn advance_blocker_actors(
        mut self,
        mut remaining: Vec<SeatId>,
        mut staged_blocks: Vec<crate::combat::StagedTeamBlock>,
        mut records: Vec<CombatDeclarationRecord>,
        turn: &TurnScheduler,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        self.pending_work = None;
        while !remaining.is_empty() {
            let player = remaining.remove(0);
            let later_teammates: Vec<SeatId> = if self.table_variant.uses_shared_team_turns() {
                remaining
                    .iter()
                    .copied()
                    .filter(|&other| {
                        crate::variants::are_teammates(&self.seat_teams, player, other)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let domain =
                self.blocking_domain_with_team_context(player, &staged_blocks, &later_teammates)?;
            if domain.attackers().is_empty() {
                continue;
            }
            if domain.eligible_blockers().is_empty() {
                let team_staged_exists = self.table_variant.uses_shared_team_turns()
                    && staged_blocks.iter().any(|s| {
                        crate::variants::are_teammates(&self.seat_teams, player, s.player)
                    });
                if team_staged_exists {
                    // Preserve cap-exhausted teammates in `staged_blocks` so cancelling
                    // an earlier head's paid block restores them to `later_teammates`
                    // and `remaining_actors`.
                    staged_blocks.push(crate::combat::StagedTeamBlock {
                        locked_cost: Default::default(),
                        player,
                        selected: Vec::new(),
                        participants: Vec::new(),
                    });
                }
                if !later_teammates.is_empty() {
                    // Later teammates on this defending team will handle blocking/finalization.
                    continue;
                }
                if team_staged_exists {
                    // Earlier teammate(s) staged blocks, and this final teammate has no blockers:
                    // validate & commit the team's staged blocks now!
                    let (team_blocks, rest_staged): (Vec<_>, Vec<_>) =
                        staged_blocks.into_iter().partition(|s| {
                            crate::variants::are_teammates(&self.seat_teams, player, s.player)
                        });
                    staged_blocks = rest_staged;
                    self.validate_combined_team_blocks(player, &team_blocks)?;
                    let before_team = Arc::new(self.clone());
                    return self.advance_block_tax_payments(
                        team_blocks,
                        0,
                        vec![],
                        remaining,
                        staged_blocks,
                        records,
                        before_team,
                        turn,
                        append,
                    );
                }
                self.declare_blocks_at_cut(
                    player,
                    DeclarationOrigin::ForcedEmpty,
                    vec![],
                    true,
                    turn,
                    &mut append,
                )?;
                records.push(CombatDeclarationRecord::Blockers {
                    player,
                    origin: DeclarationOrigin::ForcedEmpty,
                    blockers: vec![],
                });
                continue;
            }
            let frame = CombatDecision::Blockers(domain);
            self.pending_work = Some(PendingWork::Combat(CombatCursor {
                attack_payment: None,
                block_payment: None,
                frame: frame.clone(),
                remaining_actors: remaining,
                staged_attacks: vec![],
                staged_blocks,
                attack_before: None,
                assignments: vec![],
            }));
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    journal: DamageJournal::default(),
                    assignments: vec![],
                    frame: EffectDecision::Combat(frame),
                    declarations: records,
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        // If the last defending teammate in a shared-team game departed mid-declaration,
        // finalize any attackers still in `NotDeclared` targeting a living player so combat
        // damage does not fail and `Unblocked` triggers fire properly.
        if self.table_variant.uses_shared_team_turns()
            && self.combat.as_ref().is_some_and(|c| {
                c.attackers().any(|a| {
                    a.block_status() == crate::combat::BlockStatus::NotDeclared
                        && self.window.participants().contains(&a.defender())
                })
            })
        {
            let before = self.rules_snapshot(Some(turn))?;
            let calendar = before.view().turn.ok_or(CombatError::InvalidContext)?;
            let living = self.window.participants().to_vec();
            let combat = self.combat.as_mut().ok_or(CombatError::InvalidContext)?;
            let transitions = combat.finalize_remaining_unblocked(&living);
            if !transitions.is_empty() {
                let active_actor = self.window.active_player();
                self.emit_from(
                    EventCause::BlockersDeclared {
                        position: calendar.position(),
                        actor: active_actor,
                    },
                    &before,
                    Some(turn),
                    &mut append,
                    |_, current, _| {
                        let combat = current.combat.ok_or(CombatError::InvalidContext)?;
                        let membership = combat.blockers().cloned().collect();
                        Ok(vec![RulesOccurrence::BlockersDeclared {
                            origin: DeclarationOrigin::ForcedEmpty,
                            selected: vec![],
                            membership,
                            statuses: transitions,
                        }])
                    },
                )?;
            }
        }
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                journal: DamageJournal::default(),
                assignments: vec![],
                permanent_entry: None,
                completion: RuleCompletion::TurnWork(WorkCompleted::DeclareBlockers),
                declarations: records,
                draws: DrawJournal::default(),
            },
            append,
        ))
    }

    /// Validate the actual post-membership view before publishing the one declaration.
    fn emit_attackers_declaration(
        &mut self,
        before: &super::occurrence_flow::RulesSnapshot,
        turn: &TurnScheduler,
        actor: SeatId,
        origin: DeclarationOrigin,
        selected: Vec<crate::combat::AttackDeclaration>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.emit_from(
            EventCause::AttackersDeclared {
                position: turn.position(),
                actor,
            },
            before,
            Some(turn),
            append,
            |previous, current, _| {
                let calendar = current.turn.ok_or(CombatError::InvalidContext)?;
                let combat = current.combat.ok_or(CombatError::InvalidContext)?;
                let membership: Vec<_> = combat.attackers().cloned().collect();
                if calendar.stage() != TurnStage::Work(TurnWork::DeclareAttackers)
                    || (actor != current.window.active_player()
                        && !current.window.is_active_seat(actor))
                    || previous.combat.is_some()
                    || membership.len() != selected.len()
                    || membership
                        .iter()
                        .zip(&selected)
                        .any(|(member, declaration)| {
                            member.combatant().object() != declaration.attacker
                                || member.defender() != declaration.defender
                                || member.defending_planeswalker()
                                    != declaration.defending_planeswalker
                        })
                {
                    return Err(CombatError::InvalidContext.into());
                }
                Ok(vec![RulesOccurrence::AttackersDeclared {
                    origin,
                    selected,
                    membership,
                }])
            },
        )
    }

    /// The whole defender write has one pre/final status pair per attacked creature.
    fn declare_blocks_at_cut(
        &mut self,
        actor: SeatId,
        origin: DeclarationOrigin,
        participants: Vec<(Combatant, ObjectId)>,
        finalize_unblocked: bool,
        turn: &TurnScheduler,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(Some(turn))?;
        let previous = before.view();
        let calendar = previous.turn.ok_or(CombatError::InvalidContext)?;
        if calendar.stage() != TurnStage::Work(TurnWork::DeclareBlockers) {
            return Err(CombatError::InvalidContext.into());
        }
        let shared_team = self.table_variant.uses_shared_team_turns();
        let team_defenders: Option<BTreeSet<SeatId>> = shared_team.then(|| {
            self.window
                .participants()
                .iter()
                .copied()
                .filter(|&s| crate::variants::are_teammates(&self.seat_teams, actor, s))
                .collect()
        });
        let statuses: Vec<_> = previous
            .combat
            .ok_or(CombatError::InvalidContext)?
            .attackers()
            .filter(|attacker| {
                team_defenders
                    .as_ref()
                    .map_or(attacker.defender() == actor, |team| {
                        team.contains(&attacker.defender())
                    })
            })
            .map(|attacker| (attacker.combatant().object(), attacker.block_status()))
            .collect();
        let combat = self.combat.as_mut().ok_or(CombatError::InvalidContext)?;
        let selected = combat.declare_blocks_with_team(
            actor,
            participants,
            team_defenders.as_ref(),
            finalize_unblocked,
        )?;
        self.emit_from(
            EventCause::BlockersDeclared {
                position: calendar.position(),
                actor,
            },
            &before,
            Some(turn),
            append,
            |_, current, _| {
                let combat = current.combat.ok_or(CombatError::InvalidContext)?;
                let statuses = statuses
                    .into_iter()
                    .map(|(object, old)| {
                        let new = combat
                            .attacker(object)
                            .ok_or(CombatError::InvalidContext)?
                            .block_status();
                        Ok((object, old, new))
                    })
                    .collect::<Result<Vec<_>, CombatError>>()?;
                let membership = combat.blockers().cloned().collect();
                Ok(vec![RulesOccurrence::BlockersDeclared {
                    origin,
                    selected,
                    membership,
                    statuses,
                }])
            },
        )
    }
    pub(crate) fn has_attack_mana_child(&self) -> bool {
        match &self.pending_work {
            Some(PendingWork::ManaColor(work)) => {
                matches!(work.parent, ManaParent::CombatPayment(_))
            }
            Some(PendingWork::ManaSacrifice(work)) => {
                matches!(work.parent, ManaParent::CombatPayment(_))
            }
            Some(PendingWork::Damage(work)) => matches!(
                work.parent,
                DamageParent::Mana(ManaParent::CombatPayment(_))
            ),
            _ => false,
        }
    }

    /// Only a locked attack or block price opens the combat mana window.
    /// Activations and their reversal history must start at the same cut.
    pub(crate) fn is_paying_attack_cost(&self) -> bool {
        matches!(
            &self.pending_work,
            Some(PendingWork::Combat(cursor))
                if cursor.attack_payment.is_some() || cursor.block_payment.is_some()
        )
    }

    fn await_attack_payment(self, frame: CombatDecision, append: RulesJournal) -> RuleProgress {
        RuleProgress::new(
            self,
            RuleResult::Pending {
                frame: EffectDecision::Combat(frame),
                checks: CheckJournal::default(),
                declarations: Vec::new(),
                assignments: Vec::new(),
                draws: DrawJournal::default(),
                journal: DamageJournal::default(),
            },
            append,
        )
    }

    pub(super) fn filter_excludes_declared_combatants(
        filter: crate::program::ObjectFilter,
    ) -> bool {
        let clause_excludes = |clause: &crate::program::ObjectClause| {
            matches!(
                clause.combat,
                crate::program::CombatFilter::NotAttackingOrBlocking
                    | crate::program::CombatFilter::NotAttacking
            )
        };
        match filter {
            crate::program::ObjectFilter::Clause(clause) => clause_excludes(&clause),
            crate::program::ObjectFilter::Either(a, b) => {
                clause_excludes(&a) && clause_excludes(&b)
            }
            crate::program::ObjectFilter::AnyOf { clauses, len } => {
                let count = usize::from(len).min(4);
                count > 0 && clauses[..count].iter().all(clause_excludes)
            }
        }
    }

    /// Legal objects for each non-mana price of the current declaration, in payment order.
    /// Recompute after mana abilities because a previously available object can disappear.
    ///
    /// # Errors
    /// Fails if there is no combat payment or the payment has an unsupported shape.
    pub fn combat_payment_candidates(&self) -> Result<Vec<Vec<ObjectId>>, EffectError> {
        Ok(self.combat_payment_options()?.candidates)
    }

    /// Quote life and object choices from the same reversible payment state.
    ///
    /// # Errors
    /// Fails if no combat payment is pending or the price cannot be evaluated.
    pub fn combat_payment_options(
        &self,
    ) -> Result<crate::combat::CombatPaymentOptions, EffectError> {
        use crate::combat::CombatPaymentOptions;

        let Some(PendingWork::Combat(cursor)) = &self.pending_work else {
            return Err(CombatError::WrongFrame.into());
        };
        let (actor, cost, declared, staged) =
            match (&cursor.frame, &cursor.attack_payment, &cursor.block_payment) {
                (CombatDecision::Attackers(f), Some(work), None) => (
                    work.attacking_player,
                    f.payment(),
                    work.selected.iter().map(|a| a.attacker).collect(),
                    &work.staged_payments,
                ),
                (CombatDecision::Blockers(f), None, Some(work)) => (
                    work.defender,
                    f.payment(),
                    work.selected.iter().map(|b| b.blocker).collect(),
                    &work.staged_payments,
                ),
                _ => return Err(CombatError::WrongFrame.into()),
            };
        let cost = cost.ok_or(CombatError::WrongFrame)?;
        let uses_life = cost.life.is_positive() || cost.white_phyrexian.is_positive();
        if cost.extra_costs.is_empty() && !uses_life {
            return Ok(CombatPaymentOptions {
                candidates: Vec::new(),
                life_budget: None,
            });
        }
        // The public battlefield remains reversible until everyone pays.
        // A teammate's earlier choice can remove a grant or a restriction.
        let probe;
        let at_payment = if staged.is_empty() {
            self
        } else {
            probe = match self.after_staged_combat_payments(staged) {
                Ok(state) => state,
                // A subsequent mana ability invalidated an earlier choice.
                // Keep the decision available for reversal.
                Err(EffectError::InvalidCastResource) => {
                    return Ok(CombatPaymentOptions {
                        candidates: vec![Vec::new(); cost.extra_costs.len()],
                        life_budget: uses_life.then(|| 0.into()),
                    });
                }
                Err(error) => return Err(error),
            };
            &probe
        };
        let evaluated = at_payment.evaluated_characteristics_shared()?;
        let life_budget = uses_life.then(|| {
            let total = at_payment
                .life_total(actor)
                .cloned()
                .unwrap_or_else(|| 0.into());
            if total.is_positive() && at_payment.can_pay_life_at(&evaluated, actor, &total) {
                total
            } else {
                0.into()
            }
        });
        let candidates = cost
            .extra_costs
            .iter()
            .map(|extra| {
                at_payment
                    .combat_cost_objects(actor, extra, &declared, &evaluated)
                    .map(|(_, ids)| ids)
            })
            .collect::<Result<_, _>>()?;
        Ok(CombatPaymentOptions {
            candidates,
            life_budget,
        })
    }

    // Price every edge in a declaration against one immutable evaluation.
    // During an advance the window is unsealed, so asking for the current
    // characteristics in this loop would rerun every layer per edge.
    pub(super) fn combat_cost_objects(
        &self,
        actor: SeatId,
        extra: &crate::activated::ExtraActivationCost,
        declared: &BTreeSet<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<(usize, Vec<ObjectId>), EffectError> {
        use crate::activated::ExtraActivationCost::*;
        let (filter, count) = match extra {
            SacrificePermanent { filter, count, .. } | TapPermanent { filter, count, .. } => {
                (*filter, count.map_or(1, |n| usize::from(n.get())))
            }
            BouncePermanent {
                filter,
                count: Some(n),
                ..
            } => (*filter, usize::from(n.get())),
            _ => return Err(EffectError::InvalidCastResource),
        };
        let excluded = BTreeSet::new();
        let ids = evaluated
            .objects
            .values()
            .filter(|v| {
                v.zone == ObjectZone::Battlefield
                    && !v.phased_out
                    && v.controller == Some(actor)
                    && (matches!(extra, TapPermanent { .. }) || !v.cant_leave_battlefield)
                    && (!matches!(extra, TapPermanent { .. })
                        || !v.cant_become_tapped_except_attacking)
                    && (!matches!(extra, SacrificePermanent { .. })
                        || !evaluated.sacrifice_prohibited(v.object))
                    && (!matches!(extra, TapPermanent { .. })
                        || ((!Self::filter_excludes_declared_combatants(filter)
                            || !declared.contains(&v.object))
                            && self
                                .window
                                .cards()
                                .get(v.object)
                                .and_then(GameObject::tapped)
                                == Some(false)))
                    && self.matches_object_filter(filter, v, actor, None, &excluded, evaluated)
            })
            .map(|v| v.object)
            .collect();
        Ok((count, ids))
    }

    // A single object cannot pay two taps or two zone changes. Test the
    // overlapping filters together rather than greedily spending a witness.
    pub(super) fn prepare_combat_objects(
        &self,
        actor: SeatId,
        cost: &mut crate::combat::AttackCost,
        declared: BTreeSet<ObjectId>,
        taps_on_declaration: bool,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Vec<crate::combat::CombatObjectSlot>, EffectError> {
        use crate::activated::ExtraActivationCost::TapPermanent;
        use crate::combat::{AttackResource, CombatObjectSlot, can_assign_combat_objects};
        // One permanent may tap before leaving the battlefield, regardless
        // of the order the creatures were declared.
        cost.extra_costs
            .sort_by_key(|e| !matches!(e, TapPermanent { .. }));
        let mut slots = Vec::new();
        for extra in &cost.extra_costs {
            let (count, ids) = self.combat_cost_objects(actor, extra, &declared, evaluated)?;
            if ids.len() < count {
                return Err(EffectError::InvalidCastResource);
            }
            let tap = matches!(extra, TapPermanent { .. });
            let excludes = matches!(extra, TapPermanent { filter, .. }
                if Self::filter_excludes_declared_combatants(*filter));
            let candidates = ids
                .into_iter()
                .map(|object| {
                    let must_stay_back = tap
                        && (excludes
                            || (taps_on_declaration
                                && !evaluated.get(object).is_some_and(|v| {
                                    v.has_keyword(KeywordAbility::Vigilance)
                                        || v.blocking_restrictions.contains(
                                            &crate::characteristics::BlockingRestriction::AttackingDoesntTap,
                                        )
                                })));
                    AttackResource {
                        object,
                        tap,
                        must_stay_back,
                    }
                })
                .collect();
            slots.push(CombatObjectSlot { count, candidates });
        }
        // Check that all slots (including non-vigilance declared attackers that tap
        // on declaration before tax payment) can be satisfied by distinct permanents.
        if !slots.is_empty() && !can_assign_combat_objects(slots.iter().map(|s| (1, s)), &declared)
        {
            return Err(EffectError::InvalidCastResource);
        }
        Ok(slots)
    }

    fn pay_combat_extra_costs(
        &mut self,
        payment: &crate::combat::StagedCombatTaxPayment,
        cause: &EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let actor = payment.player;
        let mut remaining = payment.selected_objects.as_slice();
        for extra in &payment.cost.extra_costs {
            // Prior payments may have tapped or moved an object. Refresh
            // the cut here, unlike the immutable declaration probes.
            let evaluated = self.evaluated_characteristics_shared()?;
            let (needed, legal) =
                self.combat_cost_objects(actor, extra, &payment.declared_objects, &evaluated)?;
            let Some((chosen, rest)) = remaining.split_at_checked(needed) else {
                return Err(EffectError::InvalidCastResource);
            };
            remaining = rest;
            let matching: BTreeSet<_> = chosen.iter().copied().collect();
            if matching.len() != needed || !matching.iter().all(|id| legal.contains(id)) {
                return Err(EffectError::InvalidCastResource);
            }
            match extra {
                crate::activated::ExtraActivationCost::SacrificePermanent { .. } => {
                    let moves: Vec<_> = matching
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|mv| {
                                zone_occurrence_at(
                                    old,
                                    cur,
                                    mv,
                                    crate::occurrence::ZoneReason::SacrificeCost,
                                    ctrls,
                                )
                            })
                            .collect()
                    })?;
                }
                crate::activated::ExtraActivationCost::BouncePermanent { .. } => {
                    let moves: Vec<_> = matching
                        .iter()
                        .map(|&id| (id, crate::object_identity::ObjectDestination::Hand))
                        .collect();
                    let before = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    self.emit_from(cause.clone(), &before, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|mv| {
                                zone_occurrence_at(
                                    old,
                                    cur,
                                    mv,
                                    crate::occurrence::ZoneReason::ReturnToOwnersHand,
                                    ctrls,
                                )
                            })
                            .collect()
                    })?;
                }
                crate::activated::ExtraActivationCost::TapPermanent { .. } => {
                    for &id in &matching {
                        self.turn_face_up_if_pending_before_event(
                            id,
                            crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                            cause.clone(),
                            append,
                        )?;
                    }
                    let before = self.rules_snapshot(turn)?;
                    let (window, changes) = self.window.record_combat_cost_taps(
                        self.window.revision(),
                        actor,
                        chosen,
                    )?;
                    self.window = window;
                    self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                        Ok(super::occurrence_flow::status_occurrences(
                            changes,
                            StatusReason::AttackDeclaration,
                        ))
                    })?;
                }
                _ => return Err(EffectError::InvalidCastResource),
            }
        }
        if !remaining.is_empty() {
            return Err(EffectError::InvalidCastResource);
        }
        Ok(())
    }

    fn resume_attack_payment(
        &self,
        revision: u64,
        work: &crate::combat::AttackPaymentWork,
        decision: &CombatDecision,
        actor: SeatId,
        reply: DecisionReply,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        self.require_combat_work(turn, TurnWork::DeclareAttackers)?;
        let CombatDecision::Attackers(frame) = decision else {
            return Err(CombatError::WrongFrame.into());
        };
        let cost = frame.payment().ok_or(CombatError::WrongFrame)?;
        if matches!(
            reply,
            DecisionReply::RedeclareAttackers | DecisionReply::RedeclareKeepingMana
        ) {
            return self.reverse_attack_declaration(
                work,
                actor,
                turn,
                revision,
                reply == DecisionReply::RedeclareKeepingMana,
            );
        }
        let DecisionReply::PayAttackCost {
            life_symbols,
            mana,
            selected_objects,
        } = reply
        else {
            return Err(EffectError::WrongDecisionKind);
        };
        if life_symbols < 0.into() || life_symbols > cost.white_phyrexian {
            return Err(EffectError::InvalidCastResource);
        }
        let mut price = ManaCost::generic(cost.generic.clone());
        let white = cost.white_phyrexian.minus(&life_symbols);
        if white.is_positive() {
            price.required.insert(ManaType::White, white);
        }
        let policy = self.general_mana_spend_policy(actor);
        if !policy.is_default() {
            crate::mana::apply_mana_spend_policy(&mut price, &policy, Some(&mana), |kind| {
                self.unrestricted_mana(actor, kind)
            })?;
        }
        let spend = prepare_payment(&price, Some(&mana), |kind| {
            self.unrestricted_mana(actor, kind)
        })
        .map_err(EffectError::InvalidManaPayment)?;
        let mut staged_payments = work.staged_payments.clone();
        staged_payments.push(crate::combat::StagedCombatTaxPayment {
            turn: turn.clone(),
            player: actor,
            cost: cost.clone(),
            life_symbols,
            mana,
            spend,
            selected_objects,
            declared_objects: work.selected.iter().map(|a| a.attacker).collect(),
        });
        let mut next = self.clone();
        next.revision = revision;
        next.pending_work = None;
        next.advance_attack_tax_payments(
            work.staged_attacks.clone(),
            work.current_index.saturating_add(1),
            staged_payments,
            work.before.clone(),
            work.tap_triggers.clone(),
            turn,
            RulesJournal::default(),
        )
    }

    // Validate the cumulative price before handing off to another payer.
    // The final submission already applies every payment on a fresh clone.
    fn after_staged_combat_payments(
        &self,
        staged: &[crate::combat::StagedCombatTaxPayment],
    ) -> Result<Self, EffectError> {
        let mut probe = self.clone();
        probe.pending_work = None;
        let mut journal = RulesJournal::default();
        for payment in staged {
            probe.apply_staged_combat_tax_payment(payment, &mut journal)?;
        }
        Ok(probe)
    }

    fn apply_staged_combat_tax_payment(
        &mut self,
        payment: &crate::combat::StagedCombatTaxPayment,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let turn = &payment.turn;
        let cause = EventCause::AttackCostPaid {
            position: turn.position(),
            player: payment.player,
        };
        let total_life = payment
            .cost
            .life
            .plus(&payment.life_symbols.times(&2.into()));
        self.pay_life_at_cut(
            payment.player,
            total_life,
            cause.clone(),
            Some(turn),
            append,
        )?;
        let before = self.rules_snapshot(Some(turn))?;
        if !payment.spend.is_empty() {
            self.spend_mana_lots(
                payment.player,
                &payment.spend,
                &[],
                Some(&payment.mana.from_lots),
            )?;
            self.debit_mana(payment.player, &payment.spend);
        }
        self.pay_combat_extra_costs(payment, &cause, Some(turn), append)?;
        self.emit_from(cause, &before, Some(turn), append, |_, _, _| {
            Ok(vec![RulesOccurrence::AttackCostPaid {
                player: payment.player,
                cost: payment.cost.clone(),
                white_symbols_paid_with_life: payment.life_symbols.clone(),
                mana: payment.spend.clone(),
            }])
        })?;
        Ok(())
    }

    fn prepared_attack_cost(
        &self,
        actor: SeatId,
        selected: &[crate::combat::AttackDeclaration],
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<crate::combat::AttackCost, EffectError> {
        let mut cost = crate::combat::AttackCost::default();
        for attack in selected {
            let target = attack
                .defending_planeswalker
                .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
            cost.add(&self.defender_attack_cost(target, evaluated)?);
            cost.add(&self.attacker_declaration_cost(attack.attacker, target, evaluated)?);
        }
        if !cost.extra_costs.is_empty() {
            self.prepare_combat_objects(
                actor,
                &mut cost,
                selected.iter().map(|a| a.attacker).collect(),
                true,
                evaluated,
            )?;
        }
        Ok(cost)
    }

    #[allow(clippy::too_many_arguments)]
    fn advance_attack_tax_payments(
        mut self,
        mut staged_attacks: Vec<crate::combat::StagedTeamAttack>,
        start_index: usize,
        staged_payments: Vec<crate::combat::StagedCombatTaxPayment>,
        before_all: Arc<EffectWindow>,
        tap_triggers: BTreeSet<crate::occurrence::TriggerInstanceId>,
        turn: &TurnScheduler,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        // CR 508.1h and 805.10b. The team declares simultaneously. Lock
        // every amount before the first payer can activate mana abilities.
        let evaluated = self.evaluated_characteristics_shared()?;
        if start_index == 0 {
            for stage in &mut staged_attacks {
                stage.locked_cost =
                    self.prepared_attack_cost(stage.player, &stage.selected, &evaluated)?;
            }
        }
        for idx in start_index..staged_attacks.len() {
            let stage = &staged_attacks[idx];
            if stage.locked_cost == crate::combat::AttackCost::default() {
                continue;
            }
            if !staged_payments.is_empty() {
                self.after_staged_combat_payments(&staged_payments)?;
            }
            let mut offered = self.build_attacker_decision(stage.player, &evaluated)?;
            offered.payment = Some(stage.locked_cost.clone());
            let frame = CombatDecision::Attackers(offered);
            self.pending_work = Some(PendingWork::Combat(CombatCursor {
                attack_payment: Some(Box::new(crate::combat::AttackPaymentWork {
                    attacking_player: stage.player,
                    selected: stage.selected.clone(),
                    bands: stage.bands.clone(),
                    taps: stage.taps.clone(),
                    remaining_actors: vec![],
                    staged_attacks: staged_attacks.clone(),
                    current_index: idx,
                    staged_payments,
                    before: before_all,
                    tap_triggers,
                })),
                block_payment: None,
                frame: frame.clone(),
                remaining_actors: vec![],
                staged_attacks,
                staged_blocks: vec![],
                attack_before: None,
                assignments: Vec::new(),
            }));
            return Ok(self.await_attack_payment(frame, append));
        }
        for payment in &staged_payments {
            self.apply_staged_combat_tax_payment(payment, &mut append)?;
        }
        self.finish_staged_attacks(staged_attacks, turn, append)
    }

    fn prepared_block_cost(
        &self,
        actor: SeatId,
        selected: &[crate::combat::BlockDeclaration],
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<crate::combat::AttackCost, EffectError> {
        let mut cost = self.blocker_declaration_cost(selected, evaluated)?;
        if !cost.extra_costs.is_empty() {
            self.prepare_combat_objects(
                actor,
                &mut cost,
                selected.iter().map(|b| b.blocker).collect(),
                false,
                evaluated,
            )?;
        }
        Ok(cost)
    }

    #[allow(clippy::too_many_arguments)]
    fn advance_block_tax_payments(
        mut self,
        mut team_blocks: Vec<crate::combat::StagedTeamBlock>,
        start_index: usize,
        staged_payments: Vec<crate::combat::StagedCombatTaxPayment>,
        remaining_actors: Vec<SeatId>,
        other_staged_blocks: Vec<crate::combat::StagedTeamBlock>,
        mut records: Vec<CombatDeclarationRecord>,
        before_team: Arc<EffectWindow>,
        turn: &TurnScheduler,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        // CR 509.1 and 805.10d. As for attacks, lock all prices together.
        let evaluated = self.evaluated_characteristics_shared()?;
        if start_index == 0 {
            for stage in &mut team_blocks {
                stage.locked_cost =
                    self.prepared_block_cost(stage.player, &stage.selected, &evaluated)?;
            }
        }
        for idx in start_index..team_blocks.len() {
            let stage = &team_blocks[idx];
            if stage.locked_cost == crate::combat::AttackCost::default() {
                continue;
            }
            if !staged_payments.is_empty() {
                self.after_staged_combat_payments(&staged_payments)?;
            }
            let mut offered =
                self.blocking_domain_at(stage.player, &other_staged_blocks, &[], &evaluated)?;
            offered.payment = Some(stage.locked_cost.clone());
            let frame = CombatDecision::Blockers(offered);
            self.pending_work = Some(PendingWork::Combat(CombatCursor {
                attack_payment: None,
                block_payment: Some(Box::new(crate::combat::BlockPaymentWork {
                    defender: stage.player,
                    selected: stage.selected.clone(),
                    participants: stage.participants.clone(),
                    remaining_actors: remaining_actors.clone(),
                    staged_blocks: other_staged_blocks.clone(),
                    team_blocks: team_blocks.clone(),
                    current_index: idx,
                    staged_payments,
                    before: before_team,
                })),
                frame: frame.clone(),
                remaining_actors,
                staged_attacks: vec![],
                staged_blocks: other_staged_blocks,
                attack_before: None,
                assignments: Vec::new(),
            }));
            return Ok(self.await_attack_payment(frame, append));
        }
        for payment in &staged_payments {
            self.apply_staged_combat_tax_payment(payment, &mut append)?;
        }
        let team_len = team_blocks.len();
        for (idx, stage) in team_blocks.into_iter().enumerate() {
            let is_last = idx + 1 == team_len;
            self.declare_blocks_at_cut(
                stage.player,
                DeclarationOrigin::PlayerReply,
                stage.participants,
                is_last,
                turn,
                &mut append,
            )?;
            records.push(CombatDeclarationRecord::Blockers {
                player: stage.player,
                origin: DeclarationOrigin::PlayerReply,
                blockers: stage.selected,
            });
        }
        self.advance_blocker_actors(remaining_actors, other_staged_blocks, records, turn, append)
    }

    fn defending_creature_count(
        &self,
        defender: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> usize {
        let shared_team = self.table_variant.uses_shared_team_turns();
        evaluated
            .objects
            .values()
            .filter(|c| {
                c.zone == ObjectZone::Battlefield
                    && c.is_creature()
                    && c.controller.is_some_and(|ctrl| {
                        ctrl == defender
                            || (shared_team
                                && crate::variants::are_teammates(&self.seat_teams, defender, ctrl))
                    })
            })
            .count()
    }

    fn validate_combined_team_blocks(
        &self,
        defender: SeatId,
        team_blocks: &[crate::combat::StagedTeamBlock],
    ) -> Result<(), EffectError> {
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        let evaluated = self.evaluated_characteristics()?;
        let shared_team = self.table_variant.uses_shared_team_turns();
        let mut counts_by_attacker: BTreeMap<ObjectId, usize> = BTreeMap::new();
        let mut distinct_blockers: BTreeSet<ObjectId> = BTreeSet::new();
        for stage in team_blocks {
            for row in &stage.selected {
                distinct_blockers.insert(row.blocker);
                *counts_by_attacker.entry(row.attacker).or_insert(0) += 1;
            }
        }
        if shared_team {
            let _ = self.team_block_obligations(team_blocks, &[], &evaluated)?;
        }
        // CR 805.10d: Validate CannotBlockAlone / CanOnlyBlockAlone on the defending team's
        // combined blocking declaration.
        if blocking::needs_companion(&distinct_blockers, &evaluated) {
            return Err(CombatError::IllegalBlocker.into());
        }
        if distinct_blockers.len() > 1 {
            for &blocker in &distinct_blockers {
                if evaluated.get(blocker).is_some_and(|view| {
                    view.blocking_restrictions
                        .contains(&crate::characteristics::BlockingRestriction::CanOnlyBlockAlone)
                }) {
                    return Err(CombatError::IllegalBlocker.into());
                }
            }
        }
        let max_blockers: Option<usize> = evaluated
            .objects
            .values()
            .filter(|view| view.zone == ObjectZone::Battlefield)
            .filter_map(|view| view.abilities.combat_limits.max_blockers.map(usize::from))
            .min();
        let single_blocker = self
            .team_seats_for(defender)
            .into_iter()
            .any(|seat| combat.one_blocker_for.contains(&seat))
            || max_blockers == Some(1)
            || evaluated.objects.values().any(|view| {
                view.zone == ObjectZone::Battlefield && view.abilities.combat_limits.one_blocker
            });
        let effective_limit = if single_blocker {
            Some(1)
        } else {
            max_blockers
        };
        if let Some(limit) = effective_limit
            && distinct_blockers.len() > limit
        {
            return Err(CombatError::IllegalBlocker.into());
        }
        let defending_creatures = self.defending_creature_count(defender, &evaluated);
        for attack in combat.attackers().filter(|attack| {
            attack.defender() == defender
                || (shared_team
                    && crate::variants::are_teammates(
                        &self.seat_teams,
                        attack.defender(),
                        defender,
                    ))
        }) {
            let id = attack.combatant().object();
            let Some(attacker) = evaluated.get(id) else {
                continue;
            };
            let count = counts_by_attacker.get(&id).copied().unwrap_or(0);
            if blocking::blocker_limit(attacker).is_some_and(|cap| count > cap)
                || (count > 0 && count < blocking::group_minimum(attacker, defending_creatures))
            {
                return Err(CombatError::IllegalBlockTarget.into());
            }
        }
        Ok(())
    }

    // A staged voluntary block can consume a creature or helper needed for
    // a different mandatory block. Preserve the first seat's team-wide
    // score when checking a prefix and when accepting the last seat.
    fn team_block_obligations(
        &self,
        stages: &[crate::combat::StagedTeamBlock],
        later: &[SeatId],
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Option<Vec<crate::combat::BlockDeclaration>>, EffectError> {
        let Some((first, rest)) = stages.split_first() else {
            return Ok(None);
        };
        let teammates = rest
            .iter()
            .map(|s| s.player)
            .chain(later.iter().copied())
            .collect::<Vec<_>>();
        if teammates.is_empty() || stages.iter().all(|s| s.selected.is_empty()) {
            return Ok(None);
        }
        let initial;
        let frame = if rest.is_empty()
            && let Some(PendingWork::Combat(cursor)) = self.pending_work.as_ref()
            && let CombatDecision::Blockers(bound) = &cursor.frame
            && bound.defending_player() == first.player
        {
            bound
        } else {
            initial = self.blocking_domain_at(first.player, &[], &teammates, evaluated)?;
            &initial
        };
        let selected = stages
            .iter()
            .flat_map(|s| s.selected.iter().copied())
            .collect::<Vec<_>>();
        let owner = |id| evaluated.get(id).and_then(|view| view.controller);
        frame.team_obligation_plan(
            &selected,
            |id| owner(id).is_some_and(|seat| later.contains(&seat)),
            |rows| {
                for &seat in later {
                    let choices = rows
                        .iter()
                        .copied()
                        .filter(|r| owner(r.blocker) == Some(seat))
                        .collect::<Vec<_>>();
                    if choices.is_empty() {
                        continue;
                    }
                    match self.prepared_block_cost(seat, &choices, evaluated) {
                        Ok(_) => {}
                        Err(EffectError::InvalidCastResource) => {
                            return Ok(Some(choices.iter().map(|r| r.blocker).collect()));
                        }
                        Err(error) => return Err(error),
                    }
                }
                Ok(None)
            },
        )
    }

    /// CR 805.10d + CR 509.1: Ensure an earlier defending teammate's staged blocks admit at least
    /// one legal completion by `later_teammates` (preventing deadlocks such as splitting 1 blocker
    /// onto each of two Menace attackers when the remaining teammate has only 1 blocker).
    fn staged_team_block_completion(
        &self,
        defender: SeatId,
        team_blocks: &[crate::combat::StagedTeamBlock],
        later_teammates: &[SeatId],
    ) -> Result<Vec<crate::combat::BlockDeclaration>, EffectError> {
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        let evaluated = self.evaluated_characteristics()?;
        let shared_team = self.table_variant.uses_shared_team_turns();
        let mut counts_by_attacker: BTreeMap<ObjectId, usize> = BTreeMap::new();
        let mut distinct_blockers: BTreeSet<ObjectId> = BTreeSet::new();
        for stage in team_blocks {
            // No teammate can supply the same player's tap or sacrifice.
            // Verify the whole declaration before advancing the cursor.
            self.prepared_block_cost(stage.player, &stage.selected, &evaluated)?;
            for row in &stage.selected {
                distinct_blockers.insert(row.blocker);
                *counts_by_attacker.entry(row.attacker).or_insert(0) += 1;
            }
        }
        if let Some(plan) = self.team_block_obligations(team_blocks, later_teammates, &evaluated)? {
            return Ok(plan);
        }
        let max_blockers: Option<usize> = evaluated
            .objects
            .values()
            .filter(|view| view.zone == ObjectZone::Battlefield)
            .filter_map(|view| view.abilities.combat_limits.max_blockers.map(usize::from))
            .min();
        let single_blocker = self
            .team_seats_for(defender)
            .into_iter()
            .any(|seat| combat.one_blocker_for.contains(&seat))
            || max_blockers == Some(1)
            || evaluated.objects.values().any(|view| {
                view.zone == ObjectZone::Battlefield && view.abilities.combat_limits.one_blocker
            });
        let effective_limit = if single_blocker {
            Some(1)
        } else {
            max_blockers
        };
        if let Some(limit) = effective_limit
            && distinct_blockers.len() > limit
        {
            return Err(CombatError::IllegalBlocker.into());
        }
        // Compute remaining teammates' eligible blockers, capacities, and exact legal attacker sets.
        // Pass all OTHER remaining teammates (`other_later`) so multi-head combinations (e.g.
        // 3HG where P3/P4/P5 each contribute 1 blocker to an attacker requiring 3 blockers) are
        // evaluated jointly rather than failing each teammate's individual minimum.
        struct LaterBlocker {
            owner: SeatId,
            id: ObjectId,
            cap: usize,
            can_only_block_alone: bool,
            legal_attackers: BTreeSet<ObjectId>,
        }
        let mut later_blockers: Vec<LaterBlocker> = Vec::new();
        let mut later_has_non_solo_blocker = false;

        for (i, &mate) in later_teammates.iter().enumerate() {
            let other_later: Vec<SeatId> = later_teammates
                .iter()
                .enumerate()
                .filter_map(|(j, &seat)| (j != i).then_some(seat))
                .collect();
            let domain = self.blocking_domain_at(mate, team_blocks, &other_later, &evaluated)?;
            for &blocker_id in domain.eligible_blockers() {
                let Some(view) = evaluated.get(blocker_id) else {
                    continue;
                };
                let can_only_block_alone = view
                    .blocking_restrictions
                    .contains(&crate::characteristics::BlockingRestriction::CanOnlyBlockAlone);
                let legal_attackers: BTreeSet<ObjectId> =
                    domain.legal_attackers(blocker_id).iter().copied().collect();
                if legal_attackers.is_empty() {
                    continue;
                }
                let cap = domain.maximum_blocks(blocker_id);
                if cap == 0 {
                    continue;
                }
                if !can_only_block_alone {
                    later_has_non_solo_blocker = true;
                }
                later_blockers.push(LaterBlocker {
                    owner: mate,
                    id: blocker_id,
                    cap,
                    can_only_block_alone,
                    legal_attackers,
                });
            }
        }
        // If only 1 blocker is staged and it has `CannotBlockAlone`, a later teammate must be
        // able to supply at least one non-`CanOnlyBlockAlone` blocker (and team limit must allow >= 2).
        let needs_companion = blocking::needs_companion(&distinct_blockers, &evaluated);
        if needs_companion
            && (!later_has_non_solo_blocker || effective_limit.is_some_and(|l| l < 2))
        {
            return Err(CombatError::IllegalBlocker.into());
        }
        let defending_creatures = self.defending_creature_count(defender, &evaluated);
        let mut deficits: Vec<(ObjectId, usize)> = Vec::new();
        let mut alternatives = Vec::new();
        for attack in combat.attackers().filter(|attack| {
            attack.defender() == defender
                || (shared_team
                    && crate::variants::are_teammates(
                        &self.seat_teams,
                        attack.defender(),
                        defender,
                    ))
        }) {
            let id = attack.combatant().object();
            let count = counts_by_attacker.get(&id).copied().unwrap_or(0);
            let Some(attacker) = evaluated.get(id) else {
                continue;
            };
            if blocking::blocker_limit(attacker).is_some_and(|cap| count > cap) {
                return Err(CombatError::IllegalBlockTarget.into());
            }
            let minimum = blocking::group_minimum(attacker, defending_creatures);
            if count > 0 && count < minimum {
                deficits.push((id, minimum - count));
            } else if needs_companion {
                // One legal new link is enough, unless starting a fresh
                // group brings a larger minimum along with it.
                alternatives.push((id, minimum.saturating_sub(count).max(1)));
            }
        }
        if deficits.is_empty() && !needs_companion {
            return Ok(Vec::new());
        }
        // If any staged blocker can only block alone, no later teammate can add any blocker to
        // satisfy remaining deficits (and multiple staged blockers with it is already illegal).
        if distinct_blockers.iter().any(|&b| {
            evaluated.get(b).is_some_and(|view| {
                view.blocking_restrictions
                    .contains(&crate::characteristics::BlockingRestriction::CanOnlyBlockAlone)
            })
        }) {
            return Err(CombatError::IllegalBlockTarget.into());
        }
        let remaining_blocker_cap =
            effective_limit.map(|limit| limit.saturating_sub(distinct_blockers.len()));
        if remaining_blocker_cap == Some(0) {
            return Err(CombatError::IllegalBlockTarget.into());
        }
        // Any completion includes another blocker. Try a complete
        // assignment per destination, never just its first candidate.
        let cover = |deficits: &[(ObjectId, usize)]| -> Result<Option<Vec<_>>, EffectError> {
            let mut eligible_caps: Vec<usize> = Vec::new();
            let mut eligible_edges: Vec<Vec<usize>> = Vec::new();
            let mut eligible = Vec::new();
            for b in &later_blockers {
                if b.can_only_block_alone {
                    continue;
                }
                let edges: Vec<usize> = deficits
                    .iter()
                    .enumerate()
                    .filter_map(|(a_idx, &(att_id, _))| {
                        b.legal_attackers.contains(&att_id).then_some(a_idx)
                    })
                    .collect();
                if !edges.is_empty() {
                    eligible.push((b.owner, b.id));
                    eligible_caps.push(b.cap.min(edges.len()));
                    eligible_edges.push(edges);
                }
            }
            let demand: Vec<usize> = deficits.iter().map(|&(_, d)| d).collect();
            // A flow witness can require two different creatures to tap the
            // same helper. Only split on actual conflicts, and retry alternative
            // assignments without conflating blockers from different seats.
            let mut pending = vec![eligible_edges];
            let mut seen = BTreeSet::new();
            while let Some(edges) = pending.pop() {
                let Some(witness) =
                    cover_block_deficits(&eligible_caps, &edges, &demand, remaining_blocker_cap)
                else {
                    continue;
                };
                let mut by_seat = BTreeMap::<_, Vec<_>>::new();
                for &(b, a) in &witness {
                    let (owner, blocker) = eligible[b];
                    by_seat
                        .entry(owner)
                        .or_default()
                        .push(crate::combat::BlockDeclaration {
                            blocker,
                            attacker: deficits[a].0,
                        });
                }
                let mut conflict = None;
                for (&owner, choices) in &by_seat {
                    match self.prepared_block_cost(owner, choices, &evaluated) {
                        Ok(_) => {}
                        Err(EffectError::InvalidCastResource) => {
                            conflict = Some(owner);
                            break;
                        }
                        Err(error) => return Err(error),
                    }
                }
                let Some(owner) = conflict else {
                    return Ok(Some(by_seat.into_values().flatten().collect()));
                };
                for (b, a) in witness {
                    if eligible[b].0 == owner {
                        let mut next = edges.clone();
                        next[b].retain(|&edge| edge != a);
                        if seen.insert(next.clone()) {
                            pending.push(next);
                        }
                    }
                }
            }
            Ok(None)
        };
        if !deficits.is_empty() {
            return cover(&deficits)?.ok_or_else(|| CombatError::IllegalBlockTarget.into());
        }
        for alternative in alternatives {
            if let Some(plan) = cover(std::slice::from_ref(&alternative))? {
                return Ok(plan);
            }
        }
        Err(CombatError::IllegalBlockTarget.into())
    }

    fn resume_block_payment(
        &self,
        revision: u64,
        work: &crate::combat::BlockPaymentWork,
        decision: &CombatDecision,
        actor: SeatId,
        reply: DecisionReply,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        self.require_combat_work(turn, TurnWork::DeclareBlockers)?;
        let CombatDecision::Blockers(frame) = decision else {
            return Err(CombatError::WrongFrame.into());
        };
        let cost = frame.payment().ok_or(CombatError::WrongFrame)?;
        if matches!(
            reply,
            DecisionReply::RedeclareAttackers | DecisionReply::RedeclareKeepingMana
        ) {
            return self.reverse_block_declaration(
                work,
                revision,
                reply == DecisionReply::RedeclareKeepingMana,
            );
        }
        let DecisionReply::PayAttackCost {
            life_symbols,
            mana,
            selected_objects,
        } = reply
        else {
            return Err(EffectError::WrongDecisionKind);
        };
        if life_symbols < 0.into() || life_symbols > cost.white_phyrexian {
            return Err(EffectError::InvalidCastResource);
        }
        let mut price = ManaCost::generic(cost.generic.clone());
        let white = cost.white_phyrexian.minus(&life_symbols);
        if white.is_positive() {
            price.required.insert(ManaType::White, white);
        }
        let policy = self.general_mana_spend_policy(actor);
        if !policy.is_default() {
            crate::mana::apply_mana_spend_policy(&mut price, &policy, Some(&mana), |kind| {
                self.unrestricted_mana(actor, kind)
            })?;
        }
        let spend = prepare_payment(&price, Some(&mana), |kind| {
            self.unrestricted_mana(actor, kind)
        })
        .map_err(EffectError::InvalidManaPayment)?;
        let mut staged_payments = work.staged_payments.clone();
        staged_payments.push(crate::combat::StagedCombatTaxPayment {
            turn: turn.clone(),
            player: actor,
            cost: cost.clone(),
            life_symbols,
            mana,
            spend,
            selected_objects,
            declared_objects: work.selected.iter().map(|b| b.blocker).collect(),
        });
        let mut next = self.clone();
        next.revision = revision;
        next.pending_work = None;
        next.advance_block_tax_payments(
            work.team_blocks.clone(),
            work.current_index.saturating_add(1),
            staged_payments,
            work.remaining_actors.clone(),
            work.staged_blocks.clone(),
            vec![],
            work.before.clone(),
            turn,
            RulesJournal::default(),
        )
    }

    fn reverse_block_declaration(
        &self,
        work: &crate::combat::BlockPaymentWork,
        revision: u64,
        keep_mana: bool,
    ) -> Result<RuleProgress, EffectError> {
        let mut next = if keep_mana {
            self.clone()
        } else {
            let mut restored = work.before.as_ref().clone();
            restored.retain_attack_allocation_cut(&self.attack_allocation_cut());
            restored
        };
        next.pending_work = None;
        next.revision = revision;
        // Restart blocking for the defending team from its first teammate so the team can
        // redeclare cleanly with zero leaked staged blocks or tax payments.
        let mut team_order: Vec<SeatId> = work.team_blocks.iter().map(|s| s.player).collect();
        if team_order.is_empty() {
            team_order.push(work.defender);
        }
        let first_defender = team_order.remove(0);
        let later_teammates = team_order.clone();
        let mut remaining_actors = team_order;
        remaining_actors.extend(work.remaining_actors.iter().copied());
        let frame = CombatDecision::Blockers(next.blocking_domain_with_team_context(
            first_defender,
            &work.staged_blocks,
            &later_teammates,
        )?);
        next.pending_work = Some(PendingWork::Combat(CombatCursor {
            attack_payment: None,
            block_payment: None,
            frame: frame.clone(),
            remaining_actors,
            staged_attacks: vec![],
            staged_blocks: work.staged_blocks.clone(),
            attack_before: None,
            assignments: Vec::new(),
        }));
        Ok(next.await_attack_payment(frame, RulesJournal::default()))
    }

    fn reverse_attack_declaration(
        &self,
        work: &crate::combat::AttackPaymentWork,
        actor: SeatId,
        turn: &TurnScheduler,
        revision: u64,
        keep_mana: bool,
    ) -> Result<RuleProgress, EffectError> {
        // The transaction checks hidden information and funding dependencies before selecting this endpoint.
        let kept_mana_abilities = keep_mana;
        let mut next = if kept_mana_abilities {
            let mut state = self.clone();
            for stage in work.staged_attacks.iter().rev() {
                if !stage.taps.is_empty() {
                    state.window = state
                        .window
                        .reverse_declaration_taps(stage.player, &stage.taps)?;
                }
            }
            state
                .triggers
                .discard_undone_attack_taps(&work.tap_triggers);
            state
        } else {
            let mut restored = work.before.as_ref().clone();
            restored.retain_attack_allocation_cut(&self.attack_allocation_cut());
            restored
        };
        next.pending_work = None;
        next.revision = revision;
        // Re-offer the entire active team's declare-attackers sequence so combined CR 805.10b
        // declarations can be cleanly re-staged with zero leaked taps or tax payments.
        let mut remaining: Vec<SeatId> = work
            .staged_attacks
            .iter()
            .map(|s| s.player)
            .filter(|s| next.window.participants().contains(s))
            .collect();
        if remaining.is_empty() {
            remaining.push(work.attacking_player);
        }
        let before_all = Arc::new(next.clone());
        let (next, result, later) = next
            .advance_attacker_actors(
                remaining,
                vec![],
                Some(before_all),
                turn,
                RulesJournal::default(),
            )?
            .into_parts();
        let all_attackers: Vec<ObjectId> = work
            .staged_attacks
            .iter()
            .flat_map(|s| s.selected.iter().map(|row| row.attacker))
            .collect();
        let mut append = RulesJournal {
            records: vec![crate::occurrence::RulesRecord::AttackDeclarationReversed {
                player: actor,
                attackers: all_attackers,
                kept_mana_abilities,
                reversed_mana: BTreeSet::new(),
                retracted_tap_triggers: work.tap_triggers.clone(),
            }],
        };
        append.append(later);
        Ok(RuleProgress::new(next, result, append))
    }

    fn finish_staged_attacks(
        mut self,
        staged_attacks: Vec<crate::combat::StagedTeamAttack>,
        turn: &TurnScheduler,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let current = self.evaluated_characteristics()?;
        let mut all_participants = Vec::new();
        let mut all_selected = Vec::new();
        let mut all_bands = Vec::new();
        let mut declarations = Vec::with_capacity(staged_attacks.len());
        for mut stage in staged_attacks {
            let actor = stage.player;
            stage.selected.retain(|a| {
                current.get(a.attacker).is_some_and(|object| {
                    object.zone == ObjectZone::Battlefield
                        && object.controller == Some(actor)
                        && object.is_creature()
                })
            });
            for a in &stage.selected {
                let combatant = self
                    .window
                    .cards()
                    .get(a.attacker)
                    .and_then(|obj| Combatant::from_object_with_controller(obj, actor))
                    .ok_or(CombatError::IllegalAttacker)?;
                all_participants.push((combatant, a.defender));
            }
            all_selected.extend(stage.selected.iter().cloned());
            all_bands.extend(stage.bands);
            declarations.push(CombatDeclarationRecord::Attackers {
                player: actor,
                origin: DeclarationOrigin::PlayerReply,
                attackers: stage.selected,
                taps: stage.taps,
            });
        }
        all_selected.sort_unstable_by_key(|a| a.attacker);
        let before = self.rules_snapshot(Some(turn))?;
        let mut combat = CombatState::new(all_participants)?;
        combat.set_planeswalker_targets(&all_selected)?;
        for decl in &all_selected {
            if let Some(wid) = decl.defending_planeswalker {
                let (perm_ctrl, is_battle) =
                    self.attacked_permanent_meta(&before.view().evaluated, wid);
                combat.set_attacked_permanent_meta(decl.attacker, perm_ctrl, is_battle);
            }
        }
        combat.set_attacking_bands(all_bands);
        self.combat = Some(combat);
        let lead_active = self.window.active_player();
        self.emit_attackers_declaration(
            &before,
            turn,
            lead_active,
            DeclarationOrigin::PlayerReply,
            all_selected,
            &mut append,
        )?;
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                journal: DamageJournal::default(),
                assignments: Vec::new(),
                permanent_entry: None,
                completion: RuleCompletion::TurnWork(WorkCompleted::DeclareAttackers),
                declarations,
                draws: DrawJournal::default(),
            },
            append,
        ))
    }

    /// Pending entering-attacker destination decision (CR 508.4) when a creature enters tapped
    /// and attacking with more than one legal defending player or planeswalker/battle.
    pub(super) fn pending_entering_attacker_decision(&self) -> Option<EffectDecision> {
        let &(object, chooser) = self.pending_entering_attackers.front()?;
        let evaluated = self.evaluated_characteristics().ok()?;
        let destinations = self.attack_destinations(chooser, &evaluated).ok()?;
        if destinations.len() < 2 {
            return None;
        }
        Some(EffectDecision::ReselectAttackDefender(
            AttackDefenderFrame {
                revision: self.revision,
                entry: StackEntryId::entry_replacement_creator(),
                instruction: 0,
                attacker: object,
                chooser,
                defenders: destinations,
            },
        ))
    }

    pub(crate) fn resume_combat(
        &self,
        expected: u64,
        frame: &CombatDecision,
        actor: SeatId,
        choice: DecisionReply,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        let Some(PendingWork::Combat(cursor)) = self.pending_work.as_ref() else {
            return Err(CombatError::WrongFrame.into());
        };
        if let Some(work) = &cursor.attack_payment {
            if self.pending_resolution_decision() != Some(EffectDecision::Combat(frame.clone())) {
                return Err(CombatError::WrongFrame.into());
            }
            if frame.chooser() != actor {
                return Err(EffectError::WrongChooser);
            }
            return self.resume_attack_payment(revision, work, frame, actor, choice, turn);
        }
        if let Some(work) = &cursor.block_payment {
            if self.pending_resolution_decision() != Some(EffectDecision::Combat(frame.clone())) {
                return Err(CombatError::WrongFrame.into());
            }
            if frame.chooser() != actor {
                return Err(EffectError::WrongChooser);
            }
            return self.resume_block_payment(revision, work, frame, actor, choice, turn);
        }
        let expected_frame = match &cursor.frame {
            CombatDecision::Attackers(f) => CombatDecision::Attackers(f.at_revision(self.revision)),
            CombatDecision::Blockers(f) => CombatDecision::Blockers(f.at_revision(self.revision)),
            other => other.clone(),
        };
        if &expected_frame != frame || frame.revision() != self.revision {
            return Err(CombatError::WrongFrame.into());
        }
        if frame.chooser() != actor {
            return Err(EffectError::WrongChooser);
        }
        let (choice, bands) = match choice {
            DecisionReply::DeclareBandedAttackers { attackers, bands } => {
                (DecisionReply::DeclareAttackers(attackers), bands)
            }
            other => (other, vec![]),
        };
        match (frame, choice) {
            (CombatDecision::Attackers(bound), DecisionReply::RedeclareAttackers)
                if !cursor.staged_attacks.is_empty() =>
            {
                // CR 805.10b: Allow a later teammate to restart the entire active team's attack
                // declaration cleanly if earlier staged choices leave no desired/legal completion.
                self.require_combat_work(turn, TurnWork::DeclareAttackers)?;
                let mut next = cursor
                    .attack_before
                    .as_ref()
                    .map_or_else(|| self.clone(), |b| b.as_ref().clone());
                next.pending_work = None;
                next.revision = revision;
                let mut team_actors: Vec<SeatId> = cursor
                    .staged_attacks
                    .iter()
                    .map(|s| s.player)
                    .chain(std::iter::once(bound.attacking_player()))
                    .chain(cursor.remaining_actors.iter().copied())
                    .filter(|s| next.window.participants().contains(s))
                    .collect();
                team_actors.dedup();
                let before_all = Arc::new(next.clone());
                next.advance_attacker_actors(
                    team_actors,
                    vec![],
                    Some(before_all),
                    turn,
                    RulesJournal::default(),
                )
            }
            (CombatDecision::Blockers(bound), DecisionReply::RedeclareAttackers)
                if self.table_variant.uses_shared_team_turns()
                    && cursor.staged_blocks.iter().any(|s| {
                        crate::variants::are_teammates(
                            &self.seat_teams,
                            bound.defending_player(),
                            s.player,
                        )
                    }) =>
            {
                // CR 805.10d: Allow a later defending teammate to restart their defending team's
                // block declaration cleanly if earlier staged choices cannot be legally completed.
                self.require_combat_work(turn, TurnWork::DeclareBlockers)?;
                let defender = bound.defending_player();
                let (team_staged, other_staged): (Vec<_>, Vec<_>) =
                    cursor.staged_blocks.clone().into_iter().partition(|s| {
                        crate::variants::are_teammates(&self.seat_teams, defender, s.player)
                    });
                let remaining: Vec<SeatId> = team_staged
                    .into_iter()
                    .map(|s| s.player)
                    .chain(std::iter::once(defender))
                    .chain(cursor.remaining_actors.iter().copied())
                    .collect();
                let mut next = self.clone();
                next.pending_work = None;
                next.revision = revision;
                next.advance_blocker_actors(
                    remaining,
                    other_staged,
                    vec![],
                    turn,
                    RulesJournal::default(),
                )
            }
            (CombatDecision::Attackers(bound), DecisionReply::DeclareAttackers(mut selected)) => {
                bound.validate_bands(&selected, &bands)?;
                self.require_combat_work(turn, TurnWork::DeclareAttackers)?;
                let attacking_player = bound.attacking_player();
                if actor != bound.chooser() || self.combat.is_some() {
                    return Err(CombatError::InvalidContext.into());
                }
                let eligible = self.eligible_attackers(attacking_player)?;
                let defenders = self.attackable_opponents(attacking_player)?;
                let mut seen = BTreeSet::new();
                for declaration in &selected {
                    if !seen.insert(declaration.attacker) {
                        return Err(CombatError::DuplicateAttacker.into());
                    }
                    if !bound.eligible_attackers().contains(&declaration.attacker)
                        || !eligible.contains(&declaration.attacker)
                    {
                        return Err(CombatError::IllegalAttacker.into());
                    }
                    if !bound.defenders().contains(&declaration.defender)
                        || !defenders.contains(&declaration.defender)
                    {
                        return Err(CombatError::IllegalDefender.into());
                    }
                    let target = declaration
                        .defending_planeswalker
                        .map_or(TargetRef::Player(declaration.defender), TargetRef::Object);
                    if bound
                        .forbidden_defenders()
                        .get(&declaration.attacker)
                        .is_some_and(|set| set.contains(&target))
                    {
                        return Err(CombatError::IllegalDefender.into());
                    }
                    if let Some(id) = declaration.defending_planeswalker
                        && (!bound.planeswalkers().contains(&id) && !bound.battles().contains(&id)
                            || !self.current_characteristics(id)?.is_some_and(|view| {
                                self.permanent_defender(&view) == Some(declaration.defender)
                            }))
                    {
                        return Err(CombatError::IllegalDefender.into());
                    }
                }
                // A restriction on a player counts only that player's
                // creatures. A teammate cannot repair an illegal number.
                if let Some(forbid_odd) = bound.forbid_attacker_count_parity
                    && !selected.is_empty()
                    && (selected.len() % 2 == 1) == forbid_odd
                {
                    return Err(CombatError::IllegalAttacker.into());
                }
                let has_later_teammates = !cursor.remaining_actors.is_empty();
                let mut combined: Vec<AttackDeclaration> = cursor
                    .staged_attacks
                    .iter()
                    .flat_map(|s| s.selected.iter().cloned())
                    .collect();
                combined.extend(selected.iter().cloned());
                bound.validate_defender_caps(&combined)?;
                // Monotonic combined checks (fail immediately even if later teammates remain):
                if combined.len() > 1 {
                    for declaration in &combined {
                        if self
                            .current_characteristics(declaration.attacker)?
                            .is_some_and(|view| {
                                view.blocking_restrictions.contains(
                                    &crate::characteristics::BlockingRestriction::CanOnlyAttackAlone,
                                )
                            })
                        {
                            return Err(CombatError::IllegalAttacker.into());
                        }
                    }
                }
                if bound.single_attacker() && combined.len() > 1 {
                    return Err(CombatError::IllegalAttacker.into());
                }
                for (required, legal_targets) in bound.required_attacks() {
                    if bound.single_attacker() && !seen.contains(required) {
                        continue;
                    }
                    let attack = selected
                        .iter()
                        .find(|a| a.attacker == *required)
                        .ok_or(CombatError::IllegalAttacker)?;
                    let target = attack
                        .defending_planeswalker
                        .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
                    if !legal_targets.contains(&target) {
                        return Err(CombatError::IllegalDefender.into());
                    }
                }
                if !bound.scores_with_caps.is_empty() {
                    let eval_req = self.evaluated_characteristics()?;
                    let owner = |target| obligation_owner(bound, &eval_req, target);
                    let restrictions = |id| attack_company(&eval_req, id);
                    if has_later_teammates {
                        bound.validate_attack_prefix(
                            &combined,
                            |id| {
                                eval_req
                                    .get(id)
                                    .and_then(|v| v.controller)
                                    .is_some_and(|seat| cursor.remaining_actors.contains(&seat))
                            },
                            owner,
                            restrictions,
                        )?;
                    } else {
                        bound.validate_attack_requirements(&combined, owner, restrictions)?;
                    }
                }
                if has_later_teammates {
                    // An attacking seat cannot borrow a teammate's permanents.
                    // Validate its whole price before handing off the decision.
                    if !selected.is_empty() {
                        self.prepared_attack_cost(
                            attacking_player,
                            &selected,
                            &self.evaluated_characteristics()?,
                        )?;
                    }
                    // CR 805.10b + CR 508.1: Verify staged solo `CannotAttackAlone` can still be
                    // legally completed by a later teammate before committing the staging step.
                    if combined.len() == 1
                        && self
                            .current_characteristics(combined[0].attacker)?
                            .is_some_and(|view| {
                                view.blocking_restrictions.contains(
                                    &crate::characteristics::BlockingRestriction::CannotAttackAlone,
                                )
                            })
                    {
                        let evaluated = self.evaluated_characteristics()?;
                        let later_can_pair = !bound.single_attacker()
                            && cursor.remaining_actors.iter().any(|&mate| {
                                self.build_attacker_decision(mate, &evaluated)
                                    .is_ok_and(|mate_frame| {
                                        mate_frame.eligible_attackers().iter().any(|&att| {
                                            evaluated.get(att).is_some_and(|v| {
                                                !v.blocking_restrictions.contains(
                                                    &crate::characteristics::BlockingRestriction::CanOnlyAttackAlone,
                                                )
                                            })
                                        })
                                    })
                            });
                        if !later_can_pair {
                            return Err(CombatError::IllegalAttacker.into());
                        }
                    }
                    // CR 805.10b: Stage this teammate's attackers without tapping or paying taxes
                    // yet; combined team restrictions (`CannotAttackAlone`, parity, global
                    // `single_attacker` requirements, `must_attack_with_at_least_one`) are
                    // validated once the entire active team has declared.
                    selected.sort_unstable_by_key(|a| a.attacker);
                    let mut next = self.clone();
                    next.revision = revision;
                    next.pending_work = None;
                    let mut staged = cursor.staged_attacks.clone();
                    staged.push(crate::combat::StagedTeamAttack {
                        locked_cost: Default::default(),
                        player: attacking_player,
                        selected,
                        bands,
                        taps: Vec::new(),
                    });
                    return next.advance_attacker_actors(
                        cursor.remaining_actors.clone(),
                        staged,
                        cursor.attack_before.clone(),
                        turn,
                        RulesJournal::default(),
                    );
                }
                // Final active teammate (or single active player): validate ALL combined
                // CR 805.10b restrictions on the team's full attack declaration as a whole.
                if combined.len() == 1
                    && self
                        .current_characteristics(combined[0].attacker)?
                        .is_some_and(|view| {
                            view.blocking_restrictions.contains(
                                &crate::characteristics::BlockingRestriction::CannotAttackAlone,
                            )
                        })
                {
                    return Err(CombatError::IllegalAttacker.into());
                }
                if bound.single_attacker() && combined.is_empty() {
                    let evaluated = self.evaluated_characteristics()?;
                    let any_required = !bound.required_attacks().is_empty()
                        || cursor.staged_attacks.iter().any(|stage| {
                            self.build_attacker_decision(stage.player, &evaluated)
                                .is_ok_and(|f| !f.required_attacks().is_empty())
                        });
                    if any_required {
                        return Err(CombatError::IllegalAttacker.into());
                    }
                }
                selected.sort_unstable_by_key(|a| a.attacker);
                let before_all = cursor
                    .attack_before
                    .clone()
                    .unwrap_or_else(|| Arc::new(self.clone()));
                let mut all_staged = cursor.staged_attacks.clone();
                all_staged.push(crate::combat::StagedTeamAttack {
                    locked_cost: Default::default(),
                    player: attacking_player,
                    selected,
                    bands,
                    taps: Vec::new(),
                });
                let mut next = self.clone();
                next.revision = revision;
                next.pending_work = None;
                let mut append = RulesJournal::default();
                let waiting_before_taps: BTreeSet<_> =
                    next.triggers.waiting().keys().copied().collect();
                for stage in &mut all_staged {
                    if stage.selected.is_empty() {
                        continue;
                    }
                    let before_taps = next.rules_snapshot(Some(turn))?;
                    let evaluated = &before_taps.view().evaluated;
                    let objects: Vec<_> = stage
                        .selected
                        .iter()
                        .filter(|declaration| {
                            !evaluated.get(declaration.attacker).is_some_and(|current| {
                                current.has_keyword(KeywordAbility::Vigilance)
                                    || current.blocking_restrictions.contains(
                                        &crate::characteristics::BlockingRestriction::AttackingDoesntTap,
                                    )
                            })
                        })
                        .map(|declaration| declaration.attacker)
                        .collect();
                    let attack_tap_cause = EventCause::AttackTaps {
                        position: turn.position(),
                        actor: stage.player,
                    };
                    for &id in &objects {
                        next.turn_face_up_if_pending_before_event(
                            id,
                            crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                            attack_tap_cause.clone(),
                            &mut append,
                        )?;
                    }
                    let before_taps = next.rules_snapshot(Some(turn))?;
                    let (window, changes) = next.window.record_declaration_taps(
                        next.window.revision(),
                        stage.player,
                        &objects,
                    )?;
                    next.window = window;
                    if before_taps.view().combat.is_some() || next.combat.is_some() {
                        return Err(CombatError::InvalidContext.into());
                    }
                    if !changes.is_empty() {
                        next.emit_from(
                            EventCause::AttackTaps {
                                position: turn.position(),
                                actor: stage.player,
                            },
                            &before_taps,
                            Some(turn),
                            &mut append,
                            |_, _, _| {
                                Ok(super::occurrence_flow::status_occurrences(
                                    changes.clone(),
                                    StatusReason::AttackDeclaration,
                                ))
                            },
                        )?;
                    }
                    stage.taps = changes
                        .into_iter()
                        .map(|change| AttackTap {
                            before: change.before,
                            after: change.after,
                        })
                        .collect();
                }
                let tap_triggers: BTreeSet<_> = next
                    .triggers
                    .waiting()
                    .keys()
                    .filter(|id| !waiting_before_taps.contains(id))
                    .copied()
                    .collect();
                next.advance_attack_tax_payments(
                    all_staged,
                    0,
                    vec![],
                    before_all,
                    tap_triggers,
                    turn,
                    append,
                )
            }
            (CombatDecision::Blockers(bound), DecisionReply::DeclareBlockers(mut selected)) => {
                self.require_combat_work(turn, TurnWork::DeclareBlockers)?;
                let defender = bound.defending_player();
                if self.blocking_domain(defender)? != *bound {
                    return Err(CombatError::WrongFrame.into());
                }
                bound.validate(&selected)?;
                let has_later_team_defenders = self.table_variant.uses_shared_team_turns()
                    && cursor.remaining_actors.iter().any(|&other| {
                        crate::variants::are_teammates(&self.seat_teams, defender, other)
                    });
                let distinct_blockers: BTreeSet<ObjectId> =
                    selected.iter().map(|b| b.blocker).collect();
                let staged_team_blockers: Vec<ObjectId> =
                    if self.table_variant.uses_shared_team_turns() {
                        cursor
                            .staged_blocks
                            .iter()
                            .filter(|s| {
                                crate::variants::are_teammates(&self.seat_teams, defender, s.player)
                            })
                            .flat_map(|s| s.selected.iter().map(|b| b.blocker))
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect()
                    } else {
                        Vec::new()
                    };
                let total_team_blockers = distinct_blockers.len() + staged_team_blockers.len();
                if total_team_blockers > 1 {
                    for &blocker in distinct_blockers.iter().chain(&staged_team_blockers) {
                        if self.current_characteristics(blocker)?.is_some_and(|view| {
                            view.blocking_restrictions.contains(
                                &crate::characteristics::BlockingRestriction::CanOnlyBlockAlone,
                            )
                        }) {
                            return Err(CombatError::IllegalBlocker.into());
                        }
                    }
                }
                selected.sort_unstable_by_key(|b| b.blocker);
                let participants = selected
                    .iter()
                    .map(|b| {
                        let participant = self
                            .window
                            .cards()
                            .get(b.blocker)
                            .and_then(|obj| Combatant::from_object_with_controller(obj, defender))
                            .ok_or(CombatError::IllegalBlocker)?;
                        Ok((participant, b.attacker))
                    })
                    .collect::<Result<Vec<_>, CombatError>>()?;
                if has_later_team_defenders {
                    // CR 805.10d: Verify the defending team's staged blocks so far admit a legal
                    // completion by the remaining teammates before staging.
                    let later_teammates: Vec<SeatId> = cursor
                        .remaining_actors
                        .iter()
                        .copied()
                        .filter(|&other| {
                            crate::variants::are_teammates(&self.seat_teams, defender, other)
                        })
                        .collect();
                    let mut team_staged: Vec<_> = cursor
                        .staged_blocks
                        .iter()
                        .filter(|s| {
                            crate::variants::are_teammates(&self.seat_teams, defender, s.player)
                        })
                        .cloned()
                        .collect();
                    team_staged.push(crate::combat::StagedTeamBlock {
                        locked_cost: Default::default(),
                        player: defender,
                        selected: selected.clone(),
                        participants: participants.clone(),
                    });
                    let _ = self.staged_team_block_completion(
                        defender,
                        &team_staged,
                        &later_teammates,
                    )?;
                    let mut next = self.clone();
                    next.revision = revision;
                    next.pending_work = None;
                    let mut staged_blocks = cursor.staged_blocks.clone();
                    staged_blocks.push(crate::combat::StagedTeamBlock {
                        locked_cost: Default::default(),
                        player: defender,
                        selected,
                        participants,
                    });
                    return next.advance_blocker_actors(
                        cursor.remaining_actors.clone(),
                        staged_blocks,
                        vec![],
                        turn,
                        RulesJournal::default(),
                    );
                }
                let (mut team_blocks, other_staged): (Vec<_>, Vec<_>) =
                    cursor.staged_blocks.clone().into_iter().partition(|s| {
                        s.player == defender
                            || (self.table_variant.uses_shared_team_turns()
                                && crate::variants::are_teammates(
                                    &self.seat_teams,
                                    defender,
                                    s.player,
                                ))
                    });
                team_blocks.push(crate::combat::StagedTeamBlock {
                    locked_cost: Default::default(),
                    player: defender,
                    selected,
                    participants,
                });
                self.validate_combined_team_blocks(defender, &team_blocks)?;
                let mut next = self.clone();
                next.revision = revision;
                next.pending_work = None;
                let before_team = Arc::new(self.clone());
                next.advance_block_tax_payments(
                    team_blocks,
                    0,
                    vec![],
                    cursor.remaining_actors.clone(),
                    other_staged,
                    vec![],
                    before_team,
                    turn,
                    RulesJournal::default(),
                )
            }
            _ => Err(EffectError::WrongDecisionKind),
        }
    }
    /// Root-only actual phase exit. This is not an action or damage-work bypass.
    pub(crate) fn finish_combat(
        &self,
        expected: u64,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some()
            || self.combat.is_none()
            || self.window.phase() != WindowPhase::StepEnded
        {
            return Err(EffectError::WrongPhase);
        }
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        Ok(RulesTransition::new(
            Self {
                revision,
                combat: None,
                ..self.clone()
            },
            (),
            RulesJournal::default(),
        ))
    }
}

impl EffectWindow {
    /// Whether `attacker` may attack `target` as though it had haste via a static
    /// `CombatTargetRule::CanAttackOpponentsAsThoughHaste` rule (CR 508.1a / 302.6).
    pub(super) fn can_attack_target_as_though_haste(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: ObjectId,
        target: TargetRef,
    ) -> bool {
        if evaluated.get(attacker).is_some_and(|view| {
            view.blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::CanAttackAsThoughHaste)
        }) {
            return true;
        }
        let target_controller = match target {
            TargetRef::Player(player) => player,
            TargetRef::Object(obj) => {
                let Some(view) = evaluated.get(obj) else {
                    return false;
                };
                if !view.has_type(CardType::Planeswalker) {
                    return false;
                }
                let Some(ctrl) = view.controller else {
                    return false;
                };
                ctrl
            }
            TargetRef::Stack(_) => return false,
        };
        let rule_allows = |rule_obj: ObjectId,
                           rule_ctrl: SeatId,
                           sel: &crate::characteristics::PermanentSelector|
         -> bool {
            self.opponents_of(rule_ctrl)
                .is_ok_and(|opps| opps.contains(&target_controller))
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    rule_obj,
                    rule_ctrl,
                    sel,
                    attacker,
                    &self.name_rules,
                )
        };
        evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.controller.is_some_and(|ctrl| {
                    perm.active_battlefield_rules().any(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                selector,
                                rule: crate::characteristics::CombatTargetRule::CanAttackOpponentsAsThoughHaste,
                                ..
                            } if rule_allows(perm.object, ctrl, selector)
                        )
                    })
                })
        }) || self.temporary_rules.iter().any(|active| {
            matches!(
                self.active_temporary_static(active, evaluated),
                Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::CanAttackOpponentsAsThoughHaste,
                    ..
                }) if rule_allows(
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                )
            )
        })
    }

    /// Whether `attacker` with defender may attack `target` as though it didn't have defender
    /// via a static `CombatTargetRule::CanAttackPlayersAsThoughNoDefender` rule (CR 508.1a).
    pub(super) fn can_attack_target_as_though_no_defender(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: ObjectId,
        target: TargetRef,
    ) -> bool {
        let TargetRef::Player(defender) = target else {
            return false;
        };
        let rule_allows = |rule_obj: ObjectId,
                           rule_ctrl: SeatId,
                           sel: &crate::characteristics::PermanentSelector,
                           attacked_controller_last_turn: bool|
         -> bool {
            let defender_ok = !attacked_controller_last_turn
                || self
                    .characteristics
                    .attacked_player_during_own_last_turn
                    .get(&defender)
                    .is_some_and(|attacked| attacked.contains(&rule_ctrl));
            defender_ok
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    rule_obj,
                    rule_ctrl,
                    sel,
                    attacker,
                    &self.name_rules,
                )
        };
        evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.controller.is_some_and(|ctrl| {
                    perm.active_battlefield_rules().any(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                selector,
                                rule: crate::characteristics::CombatTargetRule::CanAttackPlayersAsThoughNoDefender {
                                    attacked_controller_last_turn,
                                },
                                ..
                            } if rule_allows(perm.object, ctrl, selector, *attacked_controller_last_turn)
                        )
                    })
                })
        }) || self.temporary_rules.iter().any(|active| {
            matches!(
                self.active_temporary_static(active, evaluated),
                Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::CanAttackPlayersAsThoughNoDefender {
                        attacked_controller_last_turn,
                    },
                    ..
                }) if rule_allows(
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    *attacked_controller_last_turn,
                )
            )
        })
    }

    fn can_attack_any_target_as_though_haste(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        attacker: ObjectId,
    ) -> bool {
        let Ok(destinations) = self.attack_destinations(actor, evaluated) else {
            return false;
        };
        destinations
            .keys()
            .any(|&target| self.can_attack_target_as_though_haste(evaluated, attacker, target))
    }

    fn can_attack_any_target_as_though_no_defender(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        attacker: ObjectId,
    ) -> bool {
        let Ok(destinations) = self.attack_destinations(actor, evaluated) else {
            return false;
        };
        destinations.keys().any(|&target| {
            self.can_attack_target_as_though_no_defender(evaluated, attacker, target)
        })
    }
}

/// Exact feasibility check for completing staged shared-team blocking deficits:
/// - `caps[b]` is the max number of deficit attackers blocker `b` may legally block.
/// - `edges[b]` lists the distinct deficit attacker indices blocker `b` may legally block.
/// - `demand[a]` is the remaining minimum-blocker deficit for attacker `a` (> 0).
/// - `max_distinct_blockers` is the optional remaining team-wide distinct-blocker budget.
fn cover_block_deficits(
    caps: &[usize],
    edges: &[Vec<usize>],
    demand: &[usize],
    max_distinct_blockers: Option<usize>,
) -> Option<Vec<(usize, usize)>> {
    let total_demand: usize = demand.iter().copied().sum();
    if total_demand == 0 {
        return Some(Vec::new());
    }
    let num_blockers = caps.len();
    let num_attackers = demand.len();
    if max_distinct_blockers == Some(0) || num_blockers == 0 {
        return None;
    }
    let mut capable: Vec<Vec<usize>> = vec![Vec::new(); num_attackers];
    for (b, att_list) in edges.iter().enumerate() {
        if caps[b] == 0 {
            continue;
        }
        for &a in att_list {
            capable[a].push(b);
        }
    }
    for a in 0..num_attackers {
        if capable[a].len() < demand[a] {
            return None;
        }
    }
    // Step 1: Exact polynomial-time bipartite max-flow (Edmonds-Karp) without the blocker-count cap:
    // Source -> b (cap = caps[b]) -> a (cap = 1) -> Sink (cap = demand[a]).
    let src = 0usize;
    let blocker_base = 1usize;
    let attacker_base = blocker_base + num_blockers;
    let sink = attacker_base + num_attackers;
    let n = sink + 1;
    struct FlowEdge {
        to: usize,
        rev: usize,
        cap: usize,
    }
    let mut adj: Vec<Vec<FlowEdge>> = (0..n).map(|_| Vec::new()).collect();
    let add_edge = |adj: &mut Vec<Vec<FlowEdge>>, u: usize, v: usize, cap: usize| {
        let rev_u = adj[v].len();
        let rev_v = adj[u].len();
        adj[u].push(FlowEdge {
            to: v,
            rev: rev_u,
            cap,
        });
        adj[v].push(FlowEdge {
            to: u,
            rev: rev_v,
            cap: 0,
        });
    };
    for (b, &c) in caps.iter().enumerate() {
        if c > 0 {
            add_edge(&mut adj, src, blocker_base + b, c);
            for &a in &edges[b] {
                add_edge(&mut adj, blocker_base + b, attacker_base + a, 1);
            }
        }
    }
    for (a, &d) in demand.iter().enumerate() {
        add_edge(&mut adj, attacker_base + a, sink, d);
    }
    let mut flow = 0usize;
    while flow < total_demand {
        let mut parent: Vec<Option<(usize, usize)>> = vec![None; n];
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(src);
        while let Some(u) = queue.pop_front() {
            if u == sink {
                break;
            }
            for (ei, e) in adj[u].iter().enumerate() {
                if e.cap > 0 && e.to != src && parent[e.to].is_none() {
                    parent[e.to] = Some((u, ei));
                    queue.push_back(e.to);
                }
            }
        }
        if parent[sink].is_none() {
            break;
        }
        let mut cur = sink;
        while let Some((u, ei)) = parent[cur] {
            let rev = adj[u][ei].rev;
            adj[u][ei].cap -= 1;
            adj[cur][rev].cap += 1;
            cur = u;
        }
        flow += 1;
    }
    if flow < total_demand {
        return None;
    }
    let limit = max_distinct_blockers.unwrap_or(num_blockers);
    let mut witness = Vec::with_capacity(total_demand);
    let mut used = 0;
    for b in 0..num_blockers {
        let before = witness.len();
        for edge in &adj[blocker_base + b] {
            if edge.to >= attacker_base && edge.cap == 0 {
                witness.push((b, edge.to - attacker_base));
            }
        }
        used += usize::from(witness.len() > before);
    }
    if used <= limit {
        return Some(witness);
    }
    witness.clear();
    // Step 2: Exact capped subset-assignment search when distinct blockers are bounded (`limit < num_blockers`).
    // Order attackers by ascending capable-blocker count (MRV heuristic) and deduplicate symmetric
    // blockers (same remaining capacity, used state, and legal deficit edges) at each branch point.
    let mut order: Vec<usize> = (0..num_attackers).collect();
    order.sort_by_key(|&a| (capable[a].len(), std::cmp::Reverse(demand[a])));
    let mut rem_cap: Vec<usize> = caps.to_vec();
    let mut used_flags: Vec<bool> = vec![false; num_blockers];

    #[allow(clippy::too_many_arguments)]
    fn search(
        pos: usize,
        need: usize,
        start_idx: usize,
        used_count: usize,
        limit: usize,
        order: &[usize],
        demand: &[usize],
        capable: &[Vec<usize>],
        edges: &[Vec<usize>],
        rem_cap: &mut [usize],
        used_flags: &mut [bool],
        witness: &mut Vec<(usize, usize)>,
    ) -> bool {
        if pos == order.len() {
            return true;
        }
        let att = order[pos];
        if need == 0 {
            let mut rem_demand = 0usize;
            for &next_att in &order[pos + 1..] {
                let d = demand[next_att];
                rem_demand += d;
                let avail = capable[next_att]
                    .iter()
                    .filter(|&&b| rem_cap[b] > 0 && (used_flags[b] || used_count < limit))
                    .count();
                if avail < d {
                    return false;
                }
            }
            if rem_demand > 0 {
                let mut used_rem = 0usize;
                let mut unused_caps: Vec<usize> = Vec::new();
                for (b, &rc) in rem_cap.iter().enumerate() {
                    if rc == 0 {
                        continue;
                    }
                    if used_flags[b] {
                        used_rem += rc;
                    } else {
                        unused_caps.push(rc);
                    }
                }
                let slack = limit.saturating_sub(used_count);
                unused_caps.sort_unstable_by(|a, b| b.cmp(a));
                let best_unused: usize = unused_caps.into_iter().take(slack).sum();
                if used_rem.saturating_add(best_unused) < rem_demand {
                    return false;
                }
            }
            let next_pos = pos + 1;
            if next_pos == order.len() {
                return true;
            }
            return search(
                next_pos,
                demand[order[next_pos]],
                0,
                used_count,
                limit,
                order,
                demand,
                capable,
                edges,
                rem_cap,
                used_flags,
                witness,
            );
        }
        let list = &capable[att];
        if list.len().saturating_sub(start_idx) < need {
            return false;
        }
        let mut tried_sigs: Vec<(usize, bool, &[usize])> = Vec::new();
        for (i, &b) in list.iter().enumerate().skip(start_idx) {
            if rem_cap[b] == 0 {
                continue;
            }
            let was_used = used_flags[b];
            let next_used = used_count + usize::from(!was_used);
            if next_used > limit {
                continue;
            }
            let sig = (rem_cap[b], was_used, edges[b].as_slice());
            if tried_sigs.contains(&sig) {
                continue;
            }
            tried_sigs.push(sig);
            used_flags[b] = true;
            rem_cap[b] -= 1;
            let found = search(
                pos,
                need - 1,
                i + 1,
                next_used,
                limit,
                order,
                demand,
                capable,
                edges,
                rem_cap,
                used_flags,
                witness,
            );
            rem_cap[b] += 1;
            used_flags[b] = was_used;
            if found {
                witness.push((b, att));
                return true;
            }
        }
        false
    }

    search(
        0,
        demand[order[0]],
        0,
        0,
        limit,
        &order,
        demand,
        &capable,
        edges,
        &mut rem_cap,
        &mut used_flags,
        &mut witness,
    )
    .then_some(witness)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
        turn::{Step, TurnStart},
    };

    const A: SeatId = SeatId(17);
    const B: SeatId = SeatId(4);

    fn pending_game(blockers: bool) -> GameState {
        let cards: Vec<SeedCard> = [(1, A, false), (2, B, false), (3, A, true)]
            .into_iter()
            .map(|(id, owner, library)| SeedCard {
                card: CardId(id),
                owner,
                destination: if library {
                    ObjectDestination::LibraryBottom
                } else {
                    ObjectDestination::Battlefield { controller: owner }
                },
                program: Program::creature(
                    None,
                    2.into(),
                    4.into(),
                    std::collections::BTreeSet::new(),
                ),
            })
            .collect();
        let mut game = GameState::initialize_scheduled(
            GameId(508),
            GameContext::new(
                "combat-private".into(),
                "qualification-synthetic".into(),
                "authored".into(),
                "ordinary".into(),
                "explicit-ffa".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            {
                // Fixture premise: seeded BF timestamps follow this authored card sequence.
                let initial_battlefield_order = cards
                    .iter()
                    .filter(|card| {
                        matches!(
                            card.destination,
                            crate::object_identity::ObjectDestination::Battlefield { .. }
                        )
                    })
                    .map(|card| card.card)
                    .collect();
                GameSeed::with_uniform_life(
                    vec![A, B],
                    A,
                    cards,
                    initial_battlefield_order,
                    vec![],
                    20.into(),
                    CombatRules::UnrestrictedFreeForAll,
                    crate::test_support::creature_types::synthetic_vocabulary(),
                    std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
                )
            },
            TurnStart {
                number: 1,
                step: Step::Untap,
            },
        )
        .unwrap()
        .into_state();
        loop {
            if let Some(decision) = game.pending_decision() {
                if !blockers
                    || matches!(
                        decision.frame(),
                        RuleFrame::Combat(CombatDecision::Blockers(_))
                    )
                {
                    return game;
                }
                let attacker = game
                    .execution()
                    .window()
                    .cards()
                    .current_identity(CardId(1))
                    .unwrap();
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: A,
                        command: GameCommand::Reply {
                            decision: decision.id(),
                            choice: DecisionReply::DeclareAttackers(vec![
                                crate::combat::AttackDeclaration {
                                    attacker,
                                    defender: B,
                                    defending_planeswalker: None,
                                },
                            ]),
                        },
                    })
                    .unwrap()
                    .into_state();
            } else {
                let WindowPhase::Priority(crate::priority::PriorityPhase::Ready { holder }) =
                    game.execution().window().phase()
                else {
                    panic!("actual root must reach a decision or priority");
                };
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: holder,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
        }
    }
    fn frame(game: &GameState) -> CombatDecision {
        let RuleFrame::Combat(frame) = game.pending_decision().unwrap().frame() else {
            panic!("combat frame");
        };
        frame.clone()
    }
    fn empty_choice(frame: &CombatDecision) -> DecisionReply {
        match frame {
            CombatDecision::Attackers(_) => DecisionReply::DeclareAttackers(vec![]),
            CombatDecision::Blockers(_) => DecisionReply::DeclareBlockers(vec![]),
            CombatDecision::DamageAssignments(_) => panic!("declaration fixture expected"),
        }
    }
    fn changed_frame(frame: &CombatDecision, revision: u64) -> CombatDecision {
        match frame {
            CombatDecision::Attackers(f) => CombatDecision::Attackers(AttackersDecision::new(
                revision,
                f.chooser(),
                vec![],
                f.defenders().to_vec(),
            )),
            CombatDecision::DamageAssignments(_) => panic!("declaration fixture expected"),
            CombatDecision::Blockers(f) => CombatDecision::Blockers(BlockersDecision::new(
                revision,
                f.chooser(),
                f.attackers().to_vec(),
                BTreeMap::new(),
                BTreeMap::new(),
            )),
        }
    }

    #[test]
    fn same_revision_altered_domains_and_stale_frames_preserve_pending_work() {
        for blockers in [false, true] {
            let game = pending_game(blockers);
            let state = game.execution();
            let frame = frame(&game);
            let saved = state.clone();
            for revision in [frame.revision(), frame.revision() - 1] {
                let wrong = changed_frame(&frame, revision);
                assert_eq!(
                    state.resume_combat(
                        state.revision(),
                        &wrong,
                        frame.chooser(),
                        empty_choice(&frame),
                        game.turn().unwrap()
                    ),
                    Err(EffectError::Combat(CombatError::WrongFrame))
                );
                assert_eq!(state, &saved);
            }
            assert!(
                state
                    .resume_combat(
                        state.revision(),
                        &frame,
                        frame.chooser(),
                        empty_choice(&frame),
                        game.turn().unwrap()
                    )
                    .is_ok()
            );
            assert_eq!(state, &saved);
        }
    }

    #[test]
    fn exact_cursor_frame_also_requires_the_current_executor_revision() {
        for blockers in [false, true] {
            let game = pending_game(blockers);
            let frame = frame(&game);
            let mut state = game.execution().clone();
            state.revision += 1;
            let saved = state.clone();
            assert_eq!(
                state.resume_combat(
                    state.revision(),
                    &frame,
                    frame.chooser(),
                    empty_choice(&frame),
                    game.turn().unwrap()
                ),
                Err(EffectError::Combat(CombatError::WrongFrame))
            );
            assert_eq!(state, saved);
        }
    }

    #[test]
    fn a_frame_without_its_owned_cursor_cannot_resume() {
        for blockers in [false, true] {
            let game = pending_game(blockers);
            let frame = frame(&game);
            let mut state = game.execution().clone();
            state.pending_work = None;
            let saved = state.clone();
            assert_eq!(
                state.resume_combat(
                    state.revision(),
                    &frame,
                    frame.chooser(),
                    empty_choice(&frame),
                    game.turn().unwrap()
                ),
                Err(EffectError::Combat(CombatError::WrongFrame))
            );
            assert_eq!(state, saved);
        }
    }

    #[test]
    fn correct_frames_still_require_the_actual_chooser_and_scheduled_work() {
        for blockers in [false, true] {
            let game = pending_game(blockers);
            let state = game.execution();
            let frame = frame(&game);
            let saved = state.clone();
            let other = if frame.chooser() == A { B } else { A };
            assert_eq!(
                state.resume_combat(
                    state.revision(),
                    &frame,
                    other,
                    empty_choice(&frame),
                    game.turn().unwrap()
                ),
                Err(EffectError::WrongChooser)
            );
            let wrong_turn = TurnScheduler::new(
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
                false,
            )
            .unwrap();
            assert_eq!(
                state.resume_combat(
                    state.revision(),
                    &frame,
                    frame.chooser(),
                    empty_choice(&frame),
                    &wrong_turn
                ),
                Err(EffectError::WrongPhase)
            );
            assert_eq!(state, &saved);
        }
    }

    #[test]
    fn combat_pending_rejects_idle_and_resolution_operations_without_losing_cursor() {
        for blockers in [false, true] {
            let game = pending_game(blockers);
            let state = game.execution();
            let saved = state.clone();
            assert_eq!(
                state.ensure_resolution_or_idle(),
                Err(EffectError::WrongPhase)
            );
            assert_eq!(
                state.pass(state.revision(), A),
                Err(EffectError::WrongPhase)
            );
            assert_eq!(
                state.settle_checks(state.revision()),
                Err(EffectError::WrongPhase)
            );
            assert_eq!(
                state.begin_resolution(state.revision()),
                Err(EffectError::WrongPhase)
            );
            assert_eq!(
                state.begin_mana_activation(
                    state.revision(),
                    A,
                    state.window().cards().current_identity(CardId(1)).unwrap(),
                    crate::mana::ManaAbilityRef::Printed(ManaAbilityId(1))
                ),
                Err(EffectError::WrongPhase)
            );
            assert_eq!(state, &saved);
            let frame = frame(&game);
            assert!(
                state
                    .resume_combat(
                        state.revision(),
                        &frame,
                        frame.chooser(),
                        empty_choice(&frame),
                        game.turn().unwrap()
                    )
                    .is_ok()
            );
            assert_eq!(state, &saved);
        }
    }

    #[test]
    fn combat_declaration_tax_enforces_attack_and_block_payments() {
        use crate::characteristics::{
            CombatDeclarationTax, ControllerSelector, PermanentSelector, StaticAbilityId,
            StaticContinuousAbility, StaticPart, StaticParts,
        };
        use crate::program::ValueExpr;

        let mut attacker_prog = Program::creature(None, 3.into(), 3.into(), BTreeSet::new());
        attacker_prog.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
            id: StaticAbilityId(1),
            selector: PermanentSelector {
                controller: ControllerSelector::SourceItself,
                ..PermanentSelector::default()
            },
            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                CombatDeclarationTax {
                    applies_to_attack: true,
                    applies_to_block: false,
                    opposing_filter: None,
                    taxes_blockers_of_self: false,
                    defender_scope: crate::characteristics::CombatTaxDefenderScope::Any,
                    generic_mana: Some(ValueExpr::Literal(2.into())),
                    life: None,
                    extra_cost: None,
                    tax_controller: None,
                    tax_source: None,
                },
            ))]),
        }));
        let mut blocker_prog = Program::creature(None, 2.into(), 4.into(), BTreeSet::new());
        blocker_prog.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
            id: StaticAbilityId(2),
            selector: PermanentSelector {
                controller: ControllerSelector::SourceItself,
                ..PermanentSelector::default()
            },
            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                CombatDeclarationTax {
                    applies_to_attack: false,
                    applies_to_block: true,
                    opposing_filter: None,
                    taxes_blockers_of_self: false,
                    defender_scope: crate::characteristics::CombatTaxDefenderScope::Any,
                    generic_mana: None,
                    life: Some(ValueExpr::Literal(1.into())),
                    extra_cost: None,
                    tax_controller: None,
                    tax_source: None,
                },
            ))]),
        }));
        let lib_prog = Program::creature(None, 1.into(), 1.into(), BTreeSet::new());

        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: attacker_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: B,
                destination: ObjectDestination::Battlefield { controller: B },
                program: blocker_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: A,
                destination: ObjectDestination::LibraryBottom,
                program: lib_prog,
            },
        ];
        let initial_battlefield_order = vec![CardId(1), CardId(2)];
        let game = GameState::initialize_scheduled(
            GameId(509),
            GameContext::new(
                "combat-tax-private".into(),
                "qualification-synthetic".into(),
                "authored".into(),
                "ordinary".into(),
                "explicit-ffa".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            GameSeed::with_uniform_life(
                vec![A, B],
                A,
                cards,
                initial_battlefield_order,
                vec![],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            ),
            TurnStart {
                number: 1,
                step: Step::Untap,
            },
        )
        .unwrap()
        .into_state();

        let mut game = game;
        while game.pending_decision().is_none() {
            let WindowPhase::Priority(crate::priority::PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                panic!("expected priority or decision");
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
        }
        let mut exec_start = game.execution().clone();
        let attacker_id = exec_start
            .window()
            .cards()
            .current_identity(CardId(1))
            .unwrap();
        let blocker_id = exec_start
            .window()
            .cards()
            .current_identity(CardId(2))
            .unwrap();
        let mut mana_map = BTreeMap::new();
        mana_map.insert(crate::mana::ManaType::Colourless, 2.into());
        exec_start.credit_mana(
            attacker_id,
            crate::mana::ManaAbilityRef::Printed(ManaAbilityId(1)),
            (A, A),
            mana_map,
            None,
        );
        let atk_frame = frame(&game);
        let progress = exec_start
            .resume_combat(
                exec_start.revision(),
                &atk_frame,
                A,
                DecisionReply::DeclareAttackers(vec![crate::combat::AttackDeclaration {
                    attacker: attacker_id,
                    defender: B,
                    defending_planeswalker: None,
                }]),
                game.turn().unwrap(),
            )
            .unwrap();
        let (exec, result, _) = progress.into_parts();
        let RuleResult::Pending {
            frame: EffectDecision::Combat(pay_atk_frame),
            ..
        } = result
        else {
            panic!("expected pending attack payment");
        };
        let CombatDecision::Attackers(ref atk_dec) = pay_atk_frame else {
            panic!("expected attackers payment frame");
        };
        assert_eq!(
            atk_dec.payment(),
            Some(&crate::combat::AttackCost {
                generic: 2.into(),
                white_phyrexian: 0.into(),
                life: 0.into(),
                extra_costs: Vec::new(),
            })
        );

        let paid_mana = crate::mana::ManaPayment {
            from_lots: BTreeMap::new(),
            spend: vec![crate::mana::ManaSpend {
                mana_type: crate::mana::ManaType::Colourless,
                amount: 2.into(),
            }],
        };
        let paid_progress = exec
            .resume_combat(
                exec.revision(),
                &pay_atk_frame,
                A,
                DecisionReply::PayAttackCost {
                    selected_objects: vec![],
                    life_symbols: 0.into(),
                    mana: paid_mana,
                },
                game.turn().unwrap(),
            )
            .unwrap();
        let (exec_after_atk, _, _) = paid_progress.into_parts();
        assert_eq!(
            exec_after_atk.unrestricted_mana(A, crate::mana::ManaType::Colourless),
            0.into()
        );
        assert!(exec_after_atk.combat().is_some());

        let blockers_turn = TurnScheduler::new(
            TurnStart {
                number: 2,
                step: Step::DeclareBlockers,
            },
            false,
        )
        .unwrap();
        let begin_blk = exec_after_atk
            .begin_declare_blockers(exec_after_atk.revision(), &blockers_turn)
            .unwrap();
        let (exec_blk, blk_res, _) = begin_blk.into_parts();
        let RuleResult::Pending {
            frame: EffectDecision::Combat(blk_frame),
            ..
        } = blk_res
        else {
            panic!("expected pending blockers frame");
        };
        let decl_blk = exec_blk
            .resume_combat(
                exec_blk.revision(),
                &blk_frame,
                B,
                DecisionReply::DeclareBlockers(vec![crate::combat::BlockDeclaration {
                    blocker: blocker_id,
                    attacker: attacker_id,
                }]),
                &blockers_turn,
            )
            .unwrap();
        let (exec_pay_blk, pay_blk_res, _) = decl_blk.into_parts();
        let RuleResult::Pending {
            frame: EffectDecision::Combat(pay_blk_frame),
            ..
        } = pay_blk_res
        else {
            panic!("expected pending block payment");
        };
        let CombatDecision::Blockers(ref blk_dec) = pay_blk_frame else {
            panic!("expected blockers payment frame");
        };
        assert_eq!(
            blk_dec.payment(),
            Some(&crate::combat::AttackCost {
                generic: 0.into(),
                white_phyrexian: 0.into(),
                life: 1.into(),
                extra_costs: Vec::new(),
            })
        );

        // Redeclare reverses the block cleanly back to unpaid DeclareBlockers.
        let rev = exec_pay_blk
            .resume_combat(
                exec_pay_blk.revision(),
                &pay_blk_frame,
                B,
                DecisionReply::RedeclareAttackers,
                &blockers_turn,
            )
            .unwrap();
        let (_, rev_res, _) = rev.into_parts();
        assert!(matches!(
            rev_res,
            RuleResult::Pending {
                frame: EffectDecision::Combat(CombatDecision::Blockers(ref d)),
                ..
            } if d.payment().is_none()
        ));

        // Paying 1 life completes the block and deducts 1 life from B.
        let life_before = exec_pay_blk.life_total(B).unwrap();
        let paid_blk = exec_pay_blk
            .resume_combat(
                exec_pay_blk.revision(),
                &pay_blk_frame,
                B,
                DecisionReply::PayAttackCost {
                    selected_objects: vec![],
                    life_symbols: 0.into(),
                    mana: crate::mana::ManaPayment::default(),
                },
                &blockers_turn,
            )
            .unwrap();
        let (exec_final, _, _) = paid_blk.into_parts();
        assert_eq!(
            exec_final.life_total(B).unwrap(),
            &life_before.minus(&1.into())
        );
    }
}
