//! Execution handlers for Pass C orthogonal Comprehensive Rules instructions:
//! RollDie, FlipCoins, Vote, Incubate,
//! Connive / ConniveFinalize, Discover, Clash, RingTemptsYou,
//! VentureIntoDungeon, TakeInitiative, UnlockDoor, Behold, and ManifestDread.
use super::progress_rules::{RuleStepContext, StepOutcome};
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, ZoneReason};
use crate::program::{
    AffectedPlayers, DieRollMode, LibraryPlacement, MoveSubjectRef, ObjectFilter,
    PlayerTriggerAction, ResolvingPlayer, SplitHalf, SubjectDestination,
};

impl EffectWindow {
    pub(super) fn resolve_pass_c_move_subject(
        &self,
        entry: &crate::stack_window::StackEntry,
        subject: MoveSubjectRef,
    ) -> Result<Option<ObjectId>, EffectError> {
        Ok(match subject {
            MoveSubjectRef::TargetObject => self.legal_permanent_targets()?.into_iter().next(),
            MoveSubjectRef::AbilitySource => match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    Some(source.id())
                }
                StackKind::CardSpell(id) => Some(*id),
                _ => None,
            },
            MoveSubjectRef::TriggeringObject => self
                .execution_bindings(entry.id())
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| t.causes.members().first())
                .and_then(|cause| cause.subject_object_id()),
            MoveSubjectRef::AttachedHost => match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    match self.attachment_host_for_ability(source.id()) {
                        Some(TargetRef::Object(host)) => Some(host),
                        _ => None,
                    }
                }
                _ => None,
            },
            MoveSubjectRef::RevealedCard => self
                .resolution_cursor()
                .and_then(|c| c.results.revealed_top_card)
                .or_else(|| {
                    self.window
                        .cards()
                        .library(entry.controller())
                        .first()
                        .copied()
                }),
            MoveSubjectRef::CreatedTokens => self
                .resolution_cursor()
                .and_then(|c| c.last_created_tokens.first().copied()),
            MoveSubjectRef::LastMoved => self.resolution_cursor().and_then(|c| {
                c.results
                    .last_moved_objects
                    .first()
                    .copied()
                    .or(c.results.returned_target_permanent)
            }),
            MoveSubjectRef::RememberedFirst => self.legal_linked_targets()?.map(|(a, _)| a),
            MoveSubjectRef::RememberedSecond => self.legal_linked_targets()?.map(|(_, b)| b),
            MoveSubjectRef::Bound(slot) => self
                .resolution_cursor()
                .and_then(|c| c.env.target_objects(slot).into_iter().next()),
        })
    }

    pub(super) fn splice_replacing_current(
        &mut self,
        entry_id: StackEntryId,
        index: usize,
        ops: &[Instruction],
    ) -> Result<(), EffectError> {
        let inserted = ops.len();
        let base = isize::try_from(index).map_err(|_| EffectError::InconsistentProgram)?;
        let mut spliced = Vec::with_capacity(inserted);
        for op in ops {
            let mut cloned = op.clone();
            cloned.shift_jumps(base, 0);
            spliced.push(cloned);
        }
        let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry_id) else {
            return Err(EffectError::InconsistentProgram);
        };
        payload.snapshot_body_before_splice();
        let delta = isize::try_from(inserted).map_err(|_| EffectError::InconsistentProgram)? - 1;
        for op in &mut payload.body.instructions {
            op.shift_jumps(delta, index + 1);
        }
        payload.body.instructions.splice(index..=index, spliced);
        for mode in &mut payload.modes {
            mode.shift_for_splice(index, inserted);
        }
        Ok(())
    }

    pub(super) fn splice_before_current(
        &mut self,
        entry_id: StackEntryId,
        index: usize,
        ops: &[Instruction],
    ) -> Result<(), EffectError> {
        if ops.is_empty() {
            return Ok(());
        }
        let inserted = ops.len();
        let base = isize::try_from(index).map_err(|_| EffectError::InconsistentProgram)?;
        let mut spliced = Vec::with_capacity(inserted);
        for op in ops {
            let mut cloned = op.clone();
            cloned.shift_jumps(base, 0);
            spliced.push(cloned);
        }
        let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry_id) else {
            return Err(EffectError::InconsistentProgram);
        };
        payload.snapshot_body_before_splice();
        let delta = isize::try_from(inserted).map_err(|_| EffectError::InconsistentProgram)?;
        for op in &mut payload.body.instructions {
            op.shift_jumps(delta, index);
        }
        payload.body.instructions.splice(index..index, spliced);
        for mode in &mut payload.modes {
            mode.shift_for_splice(index, inserted + 1);
        }
        Ok(())
    }

    pub(super) fn suspend_for_random_resolution(
        &mut self,
        chooser: SeatId,
    ) -> Result<(), EffectError> {
        let Some(PendingWork::Resolution(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        self.pending_work = Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
            rebound_or_buyback: false,
            cast: None,
            cursor,
            chooser,
            options: BTreeSet::new(),
        })));
        Ok(())
    }

    fn emit_keyword_action_event(
        &mut self,
        entry_id: StackEntryId,
        index: usize,
        player: SeatId,
        action: PlayerTriggerAction,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        self.emit_from(
            EventCause::Instruction {
                entry: entry_id,
                instruction: index,
            },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::KeywordActionPerformed {
                    player,
                    action,
                }])
            },
        )
    }

    pub(in crate::effects) fn option_frame(
        &self,
        entry_id: StackEntryId,
        index: usize,
        chooser: SeatId,
        labels: Vec<String>,
    ) -> Result<EffectDecision, EffectError> {
        let count = u8::try_from(labels.len()).map_err(|_| EffectError::InconsistentProgram)?;
        Ok(EffectDecision::OptionIndex(OptionIndexFrame {
            option_objects: Vec::new(),
            revision: self.revision,
            origin: OptionOrigin::Resolution {
                entry: entry_id,
                instruction: index,
            },
            chooser,
            count,
            labels,
        }))
    }

    fn object_display_label(&self, id: ObjectId, fallback: &str) -> String {
        self.copiable_program(id)
            .and_then(|p| p.names.iter().next())
            .map(|n| n.as_str().to_owned())
            .unwrap_or_else(|| fallback.to_owned())
    }

    #[inline(never)]
    pub(super) fn progress_pass_c_instruction(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        match instruction {
            Instruction::MutateObject(spec) => match &spec.op {
                crate::toolbox::ObjectMutation::StateMarker(
                    crate::toolbox::ObjectStateMarkerOp::BecomeMonstrous { amount },
                ) => {
                    let source_id = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        _ => None,
                    };
                    if let Some(id) = source_id
                        && self
                            .window
                            .cards()
                            .get(id)
                            .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                        && !self.characteristics.monstrous.contains(&id)
                    {
                        let count = self.resolve_value_expr(entry.controller(), amount)?;
                        let before = self.rules_snapshot(None)?;
                        if count.is_positive() {
                            let added = super::permanent_counters::effect_counter_multiplier(
                                &before.view().evaluated,
                                id,
                            )
                            .times(&count);
                            let delta = crate::characteristics::PowerToughnessCounters {
                                plus_one: added,
                                minus_one: 0.into(),
                            };
                            let _ = self.characteristics.place_counters(id, &delta);
                        }
                        self.characteristics.monstrous.insert(id);
                        self.characteristics.monstrous_x.insert(id, count.clone());
                        self.emit_from(
                            crate::occurrence::EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![crate::occurrence::RulesOccurrence::BecameMonstrous {
                                    object: id,
                                    count: count.clone(),
                                }])
                            },
                        )?;
                    }
                    self.advance_instruction()?;
                    Ok(StepOutcome::Continue)
                }
                crate::toolbox::ObjectMutation::StateMarker(
                    crate::toolbox::ObjectStateMarkerOp::UnlockDoor { door, allow_lock },
                ) => {
                    let resolved = self
                        .eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            &spec.source,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next();
                    self.execute_unlock_door_resolved(
                        ctx,
                        entry,
                        index,
                        resolved,
                        *door,
                        *allow_lock,
                    )
                }
                crate::toolbox::ObjectMutation::Combat(crate::toolbox::ObjectCombatOp::Enlist) => {
                    let source_id = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        _ => None,
                    };
                    if let Some(src_id) = source_id
                        && self
                            .window
                            .cards()
                            .get(src_id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    {
                        let controller = entry.controller();
                        let evaluated = self.evaluated_characteristics()?;
                        let candidates: Vec<ObjectId> = evaluated
                            .objects
                            .values()
                            .filter(|o| {
                                o.object != src_id
                                    && o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(controller)
                                    && o.is_creature()
                                    && o.tapped == Some(false)
                                    && !o.cant_become_tapped_except_attacking
                                    && !o.attacking
                                    && ((!self
                                        .characteristics
                                        .came_under_control_this_turn
                                        .contains(&o.object)
                                        && self.window.cards().get(o.object).and_then(
                                            GameObject::has_continuous_control_since_turn_start,
                                        ) == Some(true))
                                        || o.has_keyword(KeywordAbility::Haste)
                                        || o.has_keyword(KeywordAbility::SuperHaste))
                            })
                            .map(|o| o.object)
                            .collect();
                        if !candidates.is_empty() {
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            let Some(idx) = chosen else {
                                let mut labels = vec!["Decline to enlist".to_owned()];
                                for (i, id) in
                                    candidates.iter().enumerate().take(usize::from(u8::MAX) - 1)
                                {
                                    labels.push(format!(
                                        "Enlist {}",
                                        self.object_display_label(
                                            *id,
                                            &format!("Creature {}", i + 1)
                                        )
                                    ));
                                }
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    controller,
                                    labels,
                                )?));
                            };
                            if idx > 0
                                && let Some(&enlisted_id) = candidates.get(usize::from(idx - 1))
                            {
                                let power = evaluated
                                    .get(enlisted_id)
                                    .and_then(|o| o.power_toughness.as_ref())
                                    .map(|pt| pt.derived.power.clone())
                                    .unwrap_or_else(|| 0.into());
                                self.turn_face_up_if_pending_before_event(
                                    enlisted_id,
                                    crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    ctx.append,
                                )?;
                                let before = self.rules_snapshot(None)?;
                                let (updated, changes) =
                                    self.window.tap_for_effect(entry.id(), &[enlisted_id])?;
                                self.window = updated;
                                self.characteristics.enlisted_this_turn.insert(src_id);
                                let mut tap_occs = occurrence_flow::status_occurrences(
                                    changes,
                                    crate::occurrence::StatusReason::Effect,
                                );
                                let effect = self.characteristics.add_effect(
                                    entry.id(),
                                    src_id,
                                    crate::characteristics::ResolvedParts(vec![
                                        crate::characteristics::ResolvedPart::ModifyPT(
                                            crate::characteristics::PowerToughness {
                                                power,
                                                toughness: 0.into(),
                                            },
                                        ),
                                    ]),
                                    crate::characteristics::ResolvedDuration::UntilEndOfTurn,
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
                                        let appearances = characteristic_appearance_changes(
                                            old,
                                            new,
                                            effect.affected.iter().copied(),
                                        )?;
                                        tap_occs.push(RulesOccurrence::ContinuousEffectCreated {
                                            effect,
                                            appearances,
                                        });
                                        tap_occs.push(RulesOccurrence::CreatureEnlisted {
                                            object: src_id,
                                            controller,
                                        });
                                        tap_occs.push(RulesOccurrence::KeywordActionPerformed {
                                            player: controller,
                                            action: PlayerTriggerAction::Enlisted,
                                        });
                                        Ok(tap_occs)
                                    },
                                )?;
                            }
                        }
                    }
                    self.advance_instruction()?;
                    Ok(StepOutcome::Continue)
                }
                crate::toolbox::ObjectMutation::Connive { count: Some(count) } => {
                    let amount = self.resolve_value_expr(entry.controller(), count)?;
                    let objs = if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                        self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            &spec.source,
                            self.resolution_cursor(),
                        )?
                    } else if let Some(subject) = spec.source.to_move_subject() {
                        self.resolve_pass_c_move_subject(entry, subject)?
                            .into_iter()
                            .collect::<Vec<_>>()
                    } else {
                        self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            &spec.source,
                            self.resolution_cursor(),
                        )?
                    };
                    if objs.is_empty() || !amount.is_positive() {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    if objs.len() > 1 {
                        let ops: Vec<Instruction> = objs
                            .into_iter()
                            .map(|obj_id| {
                                Instruction::MutateObject(Box::new(
                                    crate::toolbox::MutateObjectSpec::connive(
                                        crate::toolbox::ObjectQuery::Fixed(vec![obj_id]),
                                        ValueExpr::Literal(amount.clone()),
                                    ),
                                ))
                            })
                            .collect();
                        self.splice_replacing_current(entry.id(), index, &ops)?;
                        return Ok(StepOutcome::Continue);
                    }
                    let obj_id = objs[0];
                    let evaluated = self.evaluated_characteristics()?;
                    let subj_ctrl = evaluated
                        .get(obj_id)
                        .and_then(|c| c.controller)
                        .unwrap_or_else(|| entry.controller());
                    let mut pre_connive_bodies: Vec<
                        super::event_replacement::EventBodyReplacement,
                    > = Vec::new();
                    if let Some(src_view) = evaluated.get(obj_id) {
                        let excluded = BTreeSet::new();
                        let mut check_rule =
                            |ctrl: SeatId,
                             src_obj: Option<ObjectId>,
                             ab: &crate::characteristics::StaticContinuousAbility| {
                                if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                                    id,
                                    event:
                                        crate::characteristics::ReplaceableEvent::Connive { filter },
                                    condition,
                                    action:
                                        crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                            optional,
                                            body,
                                        },
                                } = ab
                                {
                                    if let Some(cond) = condition
                                        && !self.eval_static_source_condition_at(
                                            &evaluated, cond, src_obj, ctrl, None,
                                        )
                                    {
                                        return;
                                    }
                                    if self.matches_object_filter(
                                        *filter,
                                        src_view,
                                        ctrl,
                                        src_obj,
                                        &excluded,
                                        &evaluated,
                                    ) {
                                        pre_connive_bodies.push(
                                            super::event_replacement::EventBodyReplacement {
                                                source: src_obj,
                                                ability: *id,
                                                controller: ctrl,
                                                affected_player: subj_ctrl,
                                                optional: *optional,
                                                body: (**body).clone(),
                                            },
                                        );
                                    }
                                }
                            };
                        for perm in evaluated
                            .objects
                            .values()
                            .filter(|p| p.zone == ObjectZone::Battlefield)
                        {
                            let Some(ctrl) = perm.controller else {
                                continue;
                            };
                            for ab in perm.active_battlefield_rules() {
                                check_rule(ctrl, Some(perm.object), ab);
                            }
                        }
                        for active in &self.temporary_rules {
                            if active.consumed {
                                continue;
                            }
                            if let crate::program::TemporaryRuleKind::TemporaryStatic {
                                ability,
                                ..
                            } = &active.rule
                            {
                                check_rule(active.controller, active.source_object, ability);
                            }
                        }
                    }
                    for rep in &pre_connive_bodies {
                        self.execute_inline_replacement_body_with_subject(
                            rep,
                            Some(obj_id),
                            None,
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )?;
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_nonland_discarded = 0;
                        cur.chosen_opponent = Some(subj_ctrl);
                    }
                    self.emit_keyword_action_event(
                        entry.id(),
                        index,
                        subj_ctrl,
                        PlayerTriggerAction::Connived,
                        ctx.append,
                    )?;
                    let draw_op = if subj_ctrl == entry.controller() {
                        crate::program::Instruction::DrawCards(Box::new(
                            crate::toolbox::DrawCardsSpec::simple(
                                crate::toolbox::PlayerSelector::Resolving(
                                    crate::program::ResolvingPlayer::Controller,
                                ),
                                ValueExpr::Literal(amount.clone()),
                            ),
                        ))
                    } else {
                        Instruction::DrawCards(Box::new(crate::toolbox::DrawCardsSpec {
                            players: crate::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::ChosenPlayer,
                            ),
                            amount: ValueExpr::Literal(amount.clone()),
                            library_owner: None,
                            bind_drawn: None,
                        }))
                    };
                    let discard_role = if subj_ctrl == entry.controller() {
                        ResolvingPlayer::Controller
                    } else {
                        ResolvingPlayer::ChosenPlayer
                    };
                    let ops = vec![
                        draw_op,
                        Instruction::ZoneOp(Box::new(crate::toolbox::ZoneOpSpec::discard(
                            AffectedPlayers::One(discard_role),
                            ValueExpr::Literal(amount),
                        ))),
                        Instruction::MutateObject(Box::new(
                            crate::toolbox::MutateObjectSpec::connive_finalize(
                                crate::toolbox::ObjectQuery::Fixed(vec![obj_id]),
                            ),
                        )),
                    ];
                    self.splice_replacing_current(entry.id(), index, &ops)?;
                    Ok(StepOutcome::Continue)
                }
                crate::toolbox::ObjectMutation::Connive { count: None } => {
                    let obj_opt = if let Some(subject) = spec.source.to_move_subject() {
                        self.resolve_pass_c_move_subject(entry, subject)?
                    } else {
                        self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            &spec.source,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                    };
                    let nonlands = self
                        .resolution_cursor()
                        .map_or(0, |c| c.results.last_nonland_discarded);
                    if nonlands > 0
                        && let Some(obj_id) = obj_opt
                        && self
                            .window
                            .cards()
                            .get(obj_id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    {
                        self.place_plus_one_counter_amount(
                            vec![obj_id],
                            i64::from(nonlands).into(),
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )?;
                    }
                    self.advance_instruction()?;
                    Ok(StepOutcome::Continue)
                }
                _ => Ok(StepOutcome::Next(Instruction::MutateObject(spec))),
            },
            Instruction::MutatePlayer(spec) => {
                let player = spec
                    .resolving_player()
                    .unwrap_or(crate::program::ResolvingPlayer::Controller);
                match &spec.op {
                    crate::toolbox::PlayerMutation::Vote {
                        options,
                        domain,
                        secret: _,
                    } => {
                        let initialized = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .voters_initialized;
                        if !initialized {
                            let mut base_voters: Vec<SeatId> =
                                self.window.apnap_players()?.collect();
                            if let Some(pos) =
                                base_voters.iter().position(|p| *p == entry.controller())
                            {
                                base_voters.rotate_left(pos);
                            }
                            let evaluated = self.evaluated_characteristics()?;
                            let mut voters = Vec::with_capacity(base_voters.len());
                            for voter in &base_voters {
                                let extra: usize = evaluated
                                    .objects
                                    .values()
                                    .filter(|perm| {
                                        perm.zone == ObjectZone::Battlefield
                                            && perm.controller == Some(*voter)
                                    })
                                    .flat_map(|perm| perm.active_battlefield_rules())
                                    .map(|ab| match ab {
                                        crate::characteristics::StaticContinuousAbility::AdditionalVotes { count, .. } => {
                                            usize::from(*count)
                                        }
                                        _ => 0,
                                    })
                                    .sum();
                                for _ in 0..=extra {
                                    voters.push(*voter);
                                }
                            }
                            let (obj_cands, player_cands, color_cands, slot_len) =
                                match domain.as_deref() {
                                    None => (Vec::new(), Vec::new(), Vec::new(), options.len()),
                                    Some(crate::toolbox::VoteDomain::Named(opts)) => {
                                        (Vec::new(), Vec::new(), Vec::new(), opts.len())
                                    }
                                    Some(crate::toolbox::VoteDomain::Objects {
                                        query,
                                        allow_abstain,
                                        ..
                                    }) => {
                                        let cands = self.eval_object_query_at(
                                            entry.controller(),
                                            Some(entry),
                                            query,
                                            self.resolution_cursor(),
                                        )?;
                                        let len = cands.len() + usize::from(*allow_abstain);
                                        (cands, Vec::new(), Vec::new(), len)
                                    }
                                    Some(crate::toolbox::VoteDomain::Players { .. }) => {
                                        let len = base_voters.len();
                                        (Vec::new(), base_voters.clone(), Vec::new(), len)
                                    }
                                    Some(crate::toolbox::VoteDomain::Colors(mask)) => {
                                        let mut cols = Vec::new();
                                        for c in [
                                            crate::characteristics::Color::White,
                                            crate::characteristics::Color::Blue,
                                            crate::characteristics::Color::Black,
                                            crate::characteristics::Color::Red,
                                            crate::characteristics::Color::Green,
                                        ] {
                                            if mask.contains(c) {
                                                cols.push(c);
                                            }
                                        }
                                        let len = cols.len();
                                        (Vec::new(), Vec::new(), cols, len)
                                    }
                                };
                            if slot_len == 0 {
                                voters.clear();
                            }
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.pending_voters = voters.into();
                                cur.results.vote_counts = vec![0; slot_len];
                                cur.results.vote_cast_order.clear();
                                cur.results.winning_vote_option = None;
                                cur.results.vote_object_candidates = obj_cands;
                                cur.results.vote_player_candidates = player_cands;
                                cur.results.vote_color_candidates = color_cands;
                                cur.results.winning_vote_colors = crate::program::ColorMask::EMPTY;
                                cur.results.voters_initialized = true;
                            }
                        }
                        let next_voter = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .pending_voters
                            .front()
                            .copied();
                        if let Some(voter) = next_voter {
                            let (prompt_labels, index_map): (Vec<String>, Option<Vec<usize>>) =
                                match domain.as_deref() {
                                    None => (options.clone(), None),
                                    Some(crate::toolbox::VoteDomain::Named(opts)) => {
                                        (opts.clone(), None)
                                    }
                                    Some(crate::toolbox::VoteDomain::Objects {
                                        allow_abstain,
                                        ..
                                    }) => {
                                        let cands = self
                                            .resolution_cursor()
                                            .ok_or(EffectError::WrongResolutionFrame)?
                                            .results
                                            .vote_object_candidates
                                            .clone();
                                        let mut labels: Vec<String> = cands
                                            .iter()
                                            .enumerate()
                                            .map(|(i, _)| format!("object_{i}"))
                                            .collect();
                                        if *allow_abstain {
                                            labels.push("none".to_owned());
                                        }
                                        (labels, None)
                                    }
                                    Some(crate::toolbox::VoteDomain::Players { exclude_self }) => {
                                        let players = self
                                            .resolution_cursor()
                                            .ok_or(EffectError::WrongResolutionFrame)?
                                            .results
                                            .vote_player_candidates
                                            .clone();
                                        let mut labels = Vec::new();
                                        let mut map = Vec::new();
                                        for (i, &seat) in players.iter().enumerate() {
                                            if *exclude_self && seat == voter {
                                                continue;
                                            }
                                            labels.push(format!("player_{}", seat.0));
                                            map.push(i);
                                        }
                                        (labels, Some(map))
                                    }
                                    Some(crate::toolbox::VoteDomain::Colors(_)) => {
                                        let cols = self
                                            .resolution_cursor()
                                            .ok_or(EffectError::WrongResolutionFrame)?
                                            .results
                                            .vote_color_candidates
                                            .clone();
                                        let labels =
                                            cols.iter().map(|c| format!("{c:?}")).collect();
                                        (labels, None)
                                    }
                                };
                            if prompt_labels.is_empty() {
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.pending_voters.pop_front();
                                }
                                return Ok(StepOutcome::Continue);
                            }
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            let Some(idx) = chosen else {
                                let prompt_player = self.turn_vote_chooser.unwrap_or(voter);
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    prompt_player,
                                    prompt_labels,
                                )?));
                            };
                            let mapped_idx = match &index_map {
                                Some(map) => map.get(usize::from(idx)).copied(),
                                None => Some(usize::from(idx)),
                            };
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.pending_voters.pop_front();
                                if let Some(slot_i) = mapped_idx
                                    && let Some(slot) = cur.results.vote_counts.get_mut(slot_i)
                                {
                                    *slot = slot.saturating_add(1);
                                    if let Ok(choice_idx) = u8::try_from(slot_i) {
                                        cur.results.vote_cast_order.push((choice_idx, voter));
                                    }
                                }
                            }
                            return Ok(StepOutcome::Continue);
                        }
                        let counts = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .vote_counts
                            .clone();
                        let mut emitted_options = options.clone();
                        match domain.as_deref() {
                            None => {
                                let max_votes = counts.iter().copied().max().unwrap_or(0);
                                let winners: Vec<usize> = counts
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, c)| **c == max_votes && max_votes > 0)
                                    .map(|(i, _)| i)
                                    .collect();
                                let winning = if winners.len() == 1 {
                                    u8::try_from(winners[0]).ok()
                                } else {
                                    None
                                };
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.winning_vote_option = winning;
                                    cur.results.voters_initialized = false;
                                }
                            }
                            Some(crate::toolbox::VoteDomain::Named(opts)) => {
                                emitted_options = opts.clone();
                                let max_votes = counts.iter().copied().max().unwrap_or(0);
                                let winners: Vec<usize> = counts
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, c)| **c == max_votes && max_votes > 0)
                                    .map(|(i, _)| i)
                                    .collect();
                                let winning = if winners.len() == 1 {
                                    u8::try_from(winners[0]).ok()
                                } else {
                                    None
                                };
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.winning_vote_option = winning;
                                    cur.results.voters_initialized = false;
                                }
                            }
                            Some(crate::toolbox::VoteDomain::Objects {
                                bind_most,
                                bind_any,
                                ..
                            }) => {
                                let cands = self
                                    .resolution_cursor()
                                    .ok_or(EffectError::WrongResolutionFrame)?
                                    .results
                                    .vote_object_candidates
                                    .clone();
                                let max_votes = cands
                                    .iter()
                                    .enumerate()
                                    .map(|(i, _)| counts.get(i).copied().unwrap_or(0))
                                    .max()
                                    .unwrap_or(0);
                                let mut most_voted = Vec::new();
                                let mut any_voted = Vec::new();
                                for (i, &obj_id) in cands.iter().enumerate() {
                                    let c = counts.get(i).copied().unwrap_or(0);
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Object(
                                            obj_id,
                                            "vote_count".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            i64::from(c),
                                        )),
                                    );
                                    if c > 0 {
                                        any_voted.push(obj_id);
                                        if c == max_votes {
                                            most_voted.push(obj_id);
                                        }
                                    }
                                }
                                emitted_options = cands
                                    .iter()
                                    .enumerate()
                                    .map(|(i, _)| format!("object_{i}"))
                                    .collect();
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    if let Some(slot) = bind_most {
                                        cur.env.bind(
                                            *slot,
                                            crate::toolbox::ExecValue::Objects(most_voted),
                                        );
                                    }
                                    if let Some(slot) = bind_any {
                                        cur.env.bind(
                                            *slot,
                                            crate::toolbox::ExecValue::Objects(any_voted.clone()),
                                        );
                                    }
                                    cur.results.last_action_count =
                                        Some(RulesInteger::from_usize(any_voted.len()));
                                    cur.results.voters_initialized = false;
                                }
                            }
                            Some(crate::toolbox::VoteDomain::Players { .. }) => {
                                let players = self
                                    .resolution_cursor()
                                    .ok_or(EffectError::WrongResolutionFrame)?
                                    .results
                                    .vote_player_candidates
                                    .clone();
                                let mut by_player = BTreeMap::new();
                                for (i, &seat) in players.iter().enumerate() {
                                    let c = counts.get(i).copied().unwrap_or(0);
                                    by_player.insert(seat, c);
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Player(
                                            seat,
                                            "vote_count".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            i64::from(c),
                                        )),
                                    );
                                }
                                self.characteristics.record_vote_counts(by_player);
                                emitted_options =
                                    players.iter().map(|s| format!("player_{}", s.0)).collect();
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.voters_initialized = false;
                                }
                            }
                            Some(crate::toolbox::VoteDomain::Colors(_)) => {
                                let cols = self
                                    .resolution_cursor()
                                    .ok_or(EffectError::WrongResolutionFrame)?
                                    .results
                                    .vote_color_candidates
                                    .clone();
                                let max_votes = counts.iter().copied().max().unwrap_or(0);
                                let mut winning_mask = crate::program::ColorMask::EMPTY;
                                for (i, &col) in cols.iter().enumerate() {
                                    let c = counts.get(i).copied().unwrap_or(0);
                                    if c == max_votes && max_votes > 0 {
                                        winning_mask = winning_mask
                                            .union(crate::program::ColorMask::from_color(col));
                                    }
                                }
                                emitted_options = cols.iter().map(|c| format!("{c:?}")).collect();
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.winning_vote_colors = winning_mask;
                                    cur.results.voters_initialized = false;
                                }
                            }
                        }
                        let vote_cast_order = self
                            .resolution_cursor()
                            .map(|cur| cur.results.vote_cast_order.clone())
                            .unwrap_or_default();
                        let vote_source = self.entry_source_object(Some(entry));
                        let mut votes_by_voter: BTreeMap<SeatId, Vec<u8>> = BTreeMap::new();
                        for (choice_idx, voter) in vote_cast_order {
                            votes_by_voter.entry(voter).or_default().push(choice_idx);
                        }
                        for (voter, option_indices) in votes_by_voter {
                            let chosen_count = option_indices.len();
                            self.choice_history.push(crate::toolbox::ChoiceRecord {
                                turn: self.current_turn_number,
                                chooser: voter,
                                source: vote_source,
                                category: crate::toolbox::ChoiceCategory::Vote,
                                option_indices,
                                chosen_count,
                            });
                        }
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
                                Ok(vec![RulesOccurrence::VotesCast {
                                    options: emitted_options.clone(),
                                    counts: counts.clone(),
                                }])
                            },
                        )?;
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::EmitKeywordCostOutcome {
                            keyword,
                            paid,
                        },
                    ) => {
                        let source = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.source.object.id());
                        if let Some(source) = source {
                            let actor = self
                                .eval_player_selector_at(
                                    entry.controller(),
                                    Some(entry),
                                    &spec.players,
                                    self.resolution_cursor(),
                                )?
                                .into_iter()
                                .next()
                                .unwrap_or_else(|| entry.controller());
                            let before = self.rules_snapshot(None)?;
                            self.emit_from(
                                crate::occurrence::EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    let occ = match *keyword {
                                        crate::program::KeywordCostKind::Echo => {
                                            crate::occurrence::RulesOccurrence::UpkeepKeywordOutcome {
                                                object: source,
                                                player: actor,
                                                keyword: crate::program::UpkeepKeyword::Echo,
                                                paid: *paid,
                                            }
                                        }
                                        crate::program::KeywordCostKind::CumulativeUpkeep => {
                                            crate::occurrence::RulesOccurrence::UpkeepKeywordOutcome {
                                                object: source,
                                                player: actor,
                                                keyword: crate::program::UpkeepKeyword::CumulativeUpkeep,
                                                paid: *paid,
                                            }
                                        }
                                        crate::program::KeywordCostKind::Craft => {
                                            crate::occurrence::RulesOccurrence::KeywordCostResolved {
                                                object: source,
                                                player: actor,
                                                keyword: *keyword,
                                                paid: *paid,
                                            }
                                        }
                                    };
                                    Ok(vec![occ])
                                },
                            )?;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::BidLife {
                            initial_bid,
                            any_initial,
                            include_target_controller,
                        },
                    ) => {
                        let controller = entry.controller();
                        let state_exists = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .life_bid_state
                            .is_some();
                        if !state_exists {
                            let mut bidders = self.eval_player_selector_at(
                                controller,
                                Some(entry),
                                &spec.players,
                                self.resolution_cursor(),
                            )?;
                            if *include_target_controller
                                && let Ok(tc) = self.resolving_player_identity_at(
                                    ResolvingPlayer::TargetController,
                                    self.resolution_cursor(),
                                )
                                && !bidders.contains(&tc)
                            {
                                bidders.push(tc);
                            }
                            if !bidders.contains(&controller) {
                                bidders.insert(0, controller);
                            }
                            if let Some(pos) = bidders.iter().position(|p| *p == controller) {
                                bidders.rotate_left(pos);
                            }
                            let len = bidders.len();
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.life_bid_state = Some(LifeBidState {
                                    bidders,
                                    high_bidder: controller,
                                    high_bid: u32::from(*initial_bid),
                                    needs_initial_choice: *any_initial,
                                    turn_idx: if len > 1 { 1 } else { 0 },
                                    consecutive_passes: 0,
                                });
                            }
                        }
                        let state = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .life_bid_state
                            .clone()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        if state.needs_initial_choice {
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            if let Some(idx) = chosen {
                                if let Some(cur) = self.resolution_cursor_mut()
                                    && let Some(st) = cur.results.life_bid_state.as_mut()
                                {
                                    st.high_bid = u32::from(idx);
                                    st.needs_initial_choice = false;
                                }
                                return Ok(StepOutcome::Continue);
                            }
                            let labels: Vec<String> =
                                (0u8..=40).map(|n| format!("Bid {n}")).collect();
                            return Ok(StepOutcome::Pending(self.option_frame(
                                entry.id(),
                                index,
                                state.high_bidder,
                                labels,
                            )?));
                        }
                        let num_bidders = state.bidders.len();
                        if num_bidders > 1 && state.consecutive_passes < num_bidders - 1 {
                            let bidder = state.bidders[state.turn_idx];
                            if bidder == state.high_bidder {
                                if let Some(cur) = self.resolution_cursor_mut()
                                    && let Some(st) = cur.results.life_bid_state.as_mut()
                                {
                                    st.turn_idx = (st.turn_idx + 1) % num_bidders;
                                }
                                return Ok(StepOutcome::Continue);
                            }
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            if let Some(idx) = chosen {
                                if let Some(cur) = self.resolution_cursor_mut()
                                    && let Some(st) = cur.results.life_bid_state.as_mut()
                                {
                                    const DELTAS: [u32; 4] = [1, 2, 5, 10];
                                    if idx == 0 {
                                        st.consecutive_passes += 1;
                                    } else if let Some(&d) = DELTAS.get(usize::from(idx - 1)) {
                                        st.high_bid = st.high_bid.saturating_add(d);
                                        st.high_bidder = bidder;
                                        st.consecutive_passes = 0;
                                    }
                                    st.turn_idx = (st.turn_idx + 1) % num_bidders;
                                }
                                return Ok(StepOutcome::Continue);
                            }
                            let b = state.high_bid;
                            let labels = vec![
                                "Pass".to_owned(),
                                format!("Bid {}", b + 1),
                                format!("Bid {}", b + 2),
                                format!("Bid {}", b + 5),
                                format!("Bid {}", b + 10),
                            ];
                            return Ok(StepOutcome::Pending(self.option_frame(
                                entry.id(),
                                index,
                                bidder,
                                labels,
                            )?));
                        }
                        let high_bidder = state.high_bidder;
                        let high_bid = state.high_bid;
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Global("high_bid".to_owned()),
                            crate::toolbox::StateTrackValue::Int(RulesInteger::from(i64::from(
                                high_bid,
                            ))),
                        );
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Global("controller_won_bid".to_owned()),
                            crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                if high_bidder == controller { 1 } else { 0 },
                            )),
                        );
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.chosen_opponent = Some(high_bidder);
                            cur.results.life_bid_state = None;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::PassTheBall,
                    ) => {
                        let controller = entry.controller();
                        let anchor = self
                            .eval_player_selector_at(
                                controller,
                                Some(entry),
                                &spec.players,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                            .unwrap_or(controller);
                        let team: Vec<SeatId> = self
                            .window
                            .apnap_players()?
                            .filter(|&seat| {
                                crate::variants::are_teammates(&self.seat_teams, anchor, seat)
                            })
                            .collect();
                        if team.len() < 2 {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_action_succeeded = false;
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let mut transfers: Vec<(ObjectId, SeatId, SeatId, bool)> = Vec::new();
                        let mut labels: Vec<String> = Vec::new();
                        let mut seen: BTreeSet<ObjectId> = BTreeSet::new();
                        for perm in evaluated
                            .objects
                            .values()
                            .filter(|p| p.zone == ObjectZone::Battlefield)
                        {
                            let Some(giver) = perm.controller else {
                                continue;
                            };
                            if !team.contains(&giver) || !seen.insert(perm.object) {
                                continue;
                            }
                            for &recipient in &team {
                                if recipient != giver {
                                    transfers.push((perm.object, giver, recipient, true));
                                    labels.push(format!(
                                        "Give {:?} (permanent) to seat {}",
                                        perm.object, recipient.0
                                    ));
                                }
                            }
                        }
                        for &holder in &team {
                            for card_view in evaluated
                                .objects
                                .values()
                                .filter(|c| c.zone == ObjectZone::Hand(holder))
                            {
                                let oid = card_view.object;
                                if !seen.insert(oid) {
                                    continue;
                                }
                                for &recipient in &team {
                                    if recipient != holder {
                                        transfers.push((oid, holder, recipient, false));
                                        labels.push(format!(
                                            "Give {:?} (hand) to seat {}",
                                            oid, recipient.0
                                        ));
                                    }
                                }
                            }
                        }
                        if transfers.is_empty() {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_action_succeeded = false;
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        if let Some(idx) = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.chosen_option_index.take())
                        {
                            if let Some(&(obj_id, _giver, recipient, is_bf)) =
                                transfers.get(usize::from(idx))
                            {
                                if is_bf {
                                    self.modify_objects_for_duration(
                                        entry,
                                        index,
                                        BTreeSet::from([obj_id]),
                                        crate::characteristics::ResolvedParts(vec![
                                            crate::characteristics::ResolvedPart::Control(
                                                recipient,
                                            ),
                                        ]),
                                        crate::characteristics::ResolvedDuration::NoStatedDuration,
                                        ctx.append,
                                    )?;
                                } else {
                                    let _ = self.move_zone_op_batch(&[(
                                        obj_id,
                                        crate::object_identity::ObjectDestination::HandOf(
                                            recipient,
                                        ),
                                    )])?;
                                }
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_action_succeeded = true;
                                }
                            } else if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_action_succeeded = false;
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        Ok(StepOutcome::Pending(self.option_frame(
                            entry.id(),
                            index,
                            controller,
                            labels,
                        )?))
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::NoteCharacteristic(action),
                    ) => {
                        let source_id = match entry.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        };
                        if let Some(src) = source_id {
                            match action {
                                crate::toolbox::NoteCharacteristicAction::ActivationMana => {
                                    const PAIRS: [(&str, &str); 6] = [
                                        ("act_mana_W", "noted_mana_W"),
                                        ("act_mana_U", "noted_mana_U"),
                                        ("act_mana_B", "noted_mana_B"),
                                        ("act_mana_R", "noted_mana_R"),
                                        ("act_mana_G", "noted_mana_G"),
                                        ("act_mana_C", "noted_mana_C"),
                                    ];
                                    for (from, to) in PAIRS {
                                        let v = self.state_tracks.int_or_zero(
                                            &crate::toolbox::StateTrackKey::Object(
                                                src,
                                                from.to_owned(),
                                            ),
                                        );
                                        self.state_tracks.set(
                                            crate::toolbox::StateTrackKey::Object(
                                                src,
                                                to.to_owned(),
                                            ),
                                            crate::toolbox::StateTrackValue::Int(v),
                                        );
                                    }
                                }
                                crate::toolbox::NoteCharacteristicAction::UnnotedCreatureTypeFromTrigger => {
                                    let trig_obj = self
                                        .execution_bindings(entry.id())
                                        .and_then(|b| b.trigger.as_ref())
                                        .and_then(|t| {
                                            t.causes.members().iter().find_map(|c| match &c.related {
                                                crate::occurrence::TriggerRelated::SpellCast(
                                                    cast,
                                                ) => Some(cast.spell().object.id()),
                                                _ => None,
                                            })
                                        });
                                    if let Some(obj_id) = trig_obj
                                        && let Ok(eval) = self.evaluated_characteristics()
                                        && let Some(view) = eval.get(obj_id)
                                    {
                                        for &sub in &view.defined.creature_subtypes {
                                            let key = crate::toolbox::TagKey::Label(format!(
                                                "noted_subtype:{sub:?}"
                                            ));
                                            if self.object_tags.get(src, &key).is_none() {
                                                self.object_tags.set(
                                                    src,
                                                    key,
                                                    crate::toolbox::TagValue::Flag(true),
                                                );
                                                self.state_tracks.add_int(
                                                    crate::toolbox::StateTrackKey::Object(
                                                        src,
                                                        "noted_creature_types".to_owned(),
                                                    ),
                                                    &1.into(),
                                                );
                                                break;
                                            }
                                        }
                                    }
                                }
                                crate::toolbox::NoteCharacteristicAction::CountersOnTarget => {
                                    let target_id =
                                        entry.targets().targets().iter().find_map(|t| match t.choice().target {
                                            crate::targets::TargetRef::Object(id) => Some(id),
                                            _ => None,
                                        });
                                    if let Some(tid) = target_id {
                                        let mut counters =
                                            self.characteristics.all_permanent_counters(tid);
                                        if counters.is_empty()
                                            && let Some(departed) = self
                                                .characteristics
                                                .last_departed_counters
                                                .get(&tid)
                                        {
                                            counters = departed.clone();
                                        }
                                        let exiled_key = self
                                            .window
                                            .cards()
                                            .get(tid)
                                            .and_then(crate::object_identity::GameObject::card_id)
                                            .and_then(|cid| self.window.cards().current_identity(cid))
                                            .or_else(|| {
                                                self.resolution_cursor().and_then(|c| {
                                                    c.results.last_moved_objects.first().copied()
                                                })
                                            })
                                            .unwrap_or(tid);
                                        self.characteristics
                                            .noted_counters_by_exiled_card
                                            .insert(exiled_key, counters);
                                    }
                                }
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::ForceActivateAllLandManaAbilities,
                    ) => {
                        let controller = entry.controller();
                        let seats = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            self.resolution_cursor(),
                        )?;
                        let before = self.rules_snapshot(None)?;
                        let before_view = before.view();
                        let mut to_tap: Vec<ObjectId> = Vec::new();
                        let mut mana_to_add: Vec<(SeatId, crate::mana::ManaType)> = Vec::new();
                        for seat in seats {
                            let land_ids: Vec<ObjectId> = before_view
                                .evaluated
                                .objects
                                .values()
                                .filter(|obj| {
                                    obj.zone == ObjectZone::Battlefield
                                        && obj.controller == Some(seat)
                                        && obj.has_type(crate::program::CardType::Land)
                                        && self
                                            .window
                                            .cards()
                                            .get(obj.object)
                                            .and_then(GameObject::tapped)
                                            == Some(false)
                                        && self
                                            .window
                                            .cards()
                                            .phased_out_under(obj.object)
                                            .is_none()
                                })
                                .map(|obj| obj.object)
                                .collect();
                            for id in land_ids {
                                let Some(obj) = before_view.evaluated.get(id) else {
                                    continue;
                                };
                                let produced_type = obj
                                    .intrinsic_mana
                                    .iter()
                                    .next()
                                    .map(|b| b.mana_type())
                                    .or_else(|| obj.granted_fixed_mana.values().next().copied())
                                    .or_else(|| {
                                        (!obj.granted_any_color_mana.is_empty())
                                            .then_some(crate::mana::ManaType::Colourless)
                                    })
                                    .or_else(|| {
                                        obj.abilities.mana.iter().find_map(|mid| {
                                            obj.printed_text
                                                .mana
                                                .iter()
                                                .find(|m| m.id == *mid)
                                                .and_then(|m| match &m.output {
                                                    crate::mana::ManaOutput::Fixed(bundle) => {
                                                        bundle.keys().next().copied()
                                                    }
                                                    crate::mana::ManaOutput::ChooseColor {
                                                        colors,
                                                        ..
                                                    }
                                                    | crate::mana::ManaOutput::ChooseColorHalf {
                                                        colors,
                                                        ..
                                                    } => colors.iter().next().copied(),
                                                    crate::mana::ManaOutput::Counted {
                                                        mana_type,
                                                        ..
                                                    } => Some(mana_type.unwrap_or(
                                                        crate::mana::ManaType::Colourless,
                                                    )),
                                                    crate::mana::ManaOutput::TwoColors {
                                                        ..
                                                    } => Some(crate::mana::ManaType::White),
                                                    _ => None,
                                                })
                                        })
                                    });
                                if let Some(mt) = produced_type {
                                    to_tap.push(id);
                                    mana_to_add.push((seat, mt));
                                }
                            }
                        }
                        if !to_tap.is_empty() {
                            let cause = EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            };
                            for &id in &to_tap {
                                self.turn_face_up_if_pending_before_event(
                                    id,
                                    crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                                    cause.clone(),
                                    ctx.append,
                                )?;
                            }
                            let before = self.rules_snapshot(None)?;
                            let (window, changes) =
                                self.window.tap_for_effect(entry.id(), &to_tap)?;
                            self.window = window;
                            let occurrences = occurrence_flow::status_occurrences(
                                changes,
                                crate::occurrence::StatusReason::Effect,
                            );
                            self.emit_from(cause, &before, None, ctx.append, |_, _, _| {
                                Ok(occurrences)
                            })?;
                            for (seat, mt) in mana_to_add {
                                let prior = self.mana(seat, mt);
                                self.mana
                                    .insert((seat, mt), prior.plus(&RulesInteger::from(1)));
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::AddManaLostThisWay,
                    ) => {
                        const MANA_TAGS: [(crate::mana::ManaType, &str); 6] = [
                            (crate::mana::ManaType::White, "mana_lost_W"),
                            (crate::mana::ManaType::Blue, "mana_lost_U"),
                            (crate::mana::ManaType::Black, "mana_lost_B"),
                            (crate::mana::ManaType::Red, "mana_lost_R"),
                            (crate::mana::ManaType::Green, "mana_lost_G"),
                            (crate::mana::ManaType::Colourless, "mana_lost_C"),
                        ];
                        let controller = entry.controller();
                        let seats = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            self.resolution_cursor(),
                        )?;
                        for seat in seats {
                            for (mt, tag) in MANA_TAGS {
                                let amt = self.state_tracks.int_or_zero(
                                    &crate::toolbox::StateTrackKey::Global(tag.to_owned()),
                                );
                                if amt.is_positive() {
                                    let prior = self.mana(seat, mt);
                                    self.mana.insert((seat, mt), prior.plus(&amt));
                                }
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::SecretChoice {
                            domain,
                            include_target_player,
                        },
                    ) => {
                        let controller = entry.controller();
                        let state_exists = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .secret_choice_state
                            .is_some();
                        if !state_exists {
                            let mut choosers = self.eval_player_selector_at(
                                controller,
                                Some(entry),
                                &spec.players,
                                self.resolution_cursor(),
                            )?;
                            if *include_target_player
                                && let Ok(tp) = self.resolving_player_identity_at(
                                    ResolvingPlayer::TargetPlayer,
                                    self.resolution_cursor(),
                                )
                                && !choosers.contains(&tp)
                            {
                                choosers.push(tp);
                            }
                            let object_candidates = match domain {
                                crate::toolbox::SecretChoiceDomain::Object { query, .. } => self
                                    .eval_object_query_at(
                                        controller,
                                        Some(entry),
                                        query,
                                        self.resolution_cursor(),
                                    )?,
                                _ => Vec::new(),
                            };
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.secret_choice_state = Some(SecretChoiceState {
                                    choosers: choosers.into(),
                                    object_candidates,
                                    recorded_indices: Vec::new(),
                                    recorded_numbers: Vec::new(),
                                    recorded_objects: Vec::new(),
                                });
                            }
                        }
                        let next_chooser = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results
                            .secret_choice_state
                            .as_ref()
                            .and_then(|s| s.choosers.front().copied());
                        if let Some(chooser) = next_chooser {
                            // CR 107.1c: "Secretly choose a number 0 or greater" (e.g., Wheel of
                            // Misfortune) accepts arbitrary non-negative integers via PromptChoice
                            // rather than a bounded OptionIndex label table.
                            if let crate::toolbox::SecretChoiceDomain::Number { min } = domain {
                                let reply = self
                                    .resolution_cursor_mut()
                                    .and_then(|c| c.pending_prompt_reply.take());
                                let Some(crate::toolbox::PromptChoiceReply::Number(chosen_num)) =
                                    reply
                                else {
                                    let frame = crate::toolbox::PromptChoiceFrame {
                                        revision: self.revision,
                                        entry: entry.id(),
                                        instruction: index,
                                        chooser,
                                        category: crate::toolbox::ChoiceCategory::Generic,
                                        domain: crate::toolbox::ResolvedPromptDomain::Number {
                                            min: RulesInteger::from(i64::from(*min)),
                                            max: RulesInteger::from(1_000_000_000i64),
                                        },
                                    };
                                    if let Some(cur) = self.resolution_cursor_mut() {
                                        cur.pending_prompt_frame = Some(frame.clone());
                                    }
                                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(
                                        frame,
                                    )));
                                };
                                if let Some(cur) = self.resolution_cursor_mut()
                                    && let Some(st) = cur.results.secret_choice_state.as_mut()
                                {
                                    st.choosers.pop_front();
                                    st.recorded_numbers.push((chooser, chosen_num));
                                }
                                return Ok(StepOutcome::Continue);
                            }
                            let labels: Vec<String> = match domain {
                                crate::toolbox::SecretChoiceDomain::NamedOptions(opts) => {
                                    opts.clone()
                                }
                                crate::toolbox::SecretChoiceDomain::Number { .. } => {
                                    unreachable!("handled above")
                                }
                                crate::toolbox::SecretChoiceDomain::Object { .. } => {
                                    let cands = self
                                        .resolution_cursor()
                                        .ok_or(EffectError::WrongResolutionFrame)?
                                        .results
                                        .secret_choice_state
                                        .as_ref()
                                        .map(|s| s.object_candidates.clone())
                                        .unwrap_or_default();
                                    cands
                                        .iter()
                                        .enumerate()
                                        .map(|(i, id)| {
                                            self.object_display_label(
                                                *id,
                                                &format!("Object {}", i + 1),
                                            )
                                        })
                                        .collect()
                                }
                            };
                            if labels.is_empty() {
                                if let Some(cur) = self.resolution_cursor_mut()
                                    && let Some(st) = cur.results.secret_choice_state.as_mut()
                                {
                                    st.choosers.pop_front();
                                }
                                return Ok(StepOutcome::Continue);
                            }
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            let Some(idx) = chosen else {
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    chooser,
                                    labels,
                                )?));
                            };
                            if let Some(cur) = self.resolution_cursor_mut()
                                && let Some(st) = cur.results.secret_choice_state.as_mut()
                            {
                                st.choosers.pop_front();
                                st.recorded_indices.push((chooser, idx));
                                if let Some(&oid) = st.object_candidates.get(usize::from(idx))
                                    && !st.recorded_objects.contains(&oid)
                                {
                                    st.recorded_objects.push(oid);
                                }
                            }
                            return Ok(StepOutcome::Continue);
                        }
                        let st = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.results.secret_choice_state.take())
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        match domain {
                            crate::toolbox::SecretChoiceDomain::NamedOptions(opts) => {
                                let all_match =
                                    st.recorded_indices.first().is_some_and(|&(_, first)| {
                                        st.recorded_indices.len() >= 2
                                            && st.recorded_indices.iter().all(|&(_, i)| i == first)
                                    });
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "secret_choices_match".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                        if all_match { 1 } else { 0 },
                                    )),
                                );
                                for (opt_i, opt_label) in opts.iter().enumerate() {
                                    let mut opps = st.recorded_indices.iter().filter(|(s, _)| {
                                        self.characteristics.is_opponent_of(
                                            self.window.participants(),
                                            controller,
                                            *s,
                                        )
                                    });
                                    let all_opps = opps.clone().next().is_some()
                                        && opps.all(|(_, idx)| usize::from(*idx) == opt_i);
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Global(format!(
                                            "secret_all_opponents_chose_{opt_label}"
                                        )),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            if all_opps { 1 } else { 0 },
                                        )),
                                    );
                                }
                                for (seat, idx) in &st.recorded_indices {
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Player(
                                            *seat,
                                            "secret_option_index".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            i64::from(*idx),
                                        )),
                                    );
                                    for (opt_i, opt_label) in opts.iter().enumerate() {
                                        self.state_tracks.set(
                                            crate::toolbox::StateTrackKey::Player(
                                                *seat,
                                                format!("secret_chose_{opt_label}"),
                                            ),
                                            crate::toolbox::StateTrackValue::Int(
                                                RulesInteger::from(if usize::from(*idx) == opt_i {
                                                    1
                                                } else {
                                                    0
                                                }),
                                            ),
                                        );
                                    }
                                }
                            }
                            crate::toolbox::SecretChoiceDomain::Number { .. } => {
                                let nums = st.recorded_numbers;
                                let max_val = nums
                                    .iter()
                                    .map(|(_, n)| n)
                                    .max()
                                    .cloned()
                                    .unwrap_or_else(|| RulesInteger::from(0));
                                let min_val = nums
                                    .iter()
                                    .map(|(_, n)| n)
                                    .min()
                                    .cloned()
                                    .unwrap_or_else(|| RulesInteger::from(0));
                                let min_count = nums.iter().filter(|(_, n)| n == &min_val).count();
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "secret_number_max".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(max_val.clone()),
                                );
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "secret_number_min".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(min_val.clone()),
                                );
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "secret_chose_min_count".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                        i64::try_from(min_count).unwrap_or(i64::MAX),
                                    )),
                                );
                                for &seat in self.window.participants() {
                                    for key in [
                                        "secret_number",
                                        "secret_chose_max",
                                        "secret_chose_min",
                                        "secret_chose_unique_min",
                                    ] {
                                        self.state_tracks.set(
                                            crate::toolbox::StateTrackKey::Player(
                                                seat,
                                                key.to_owned(),
                                            ),
                                            crate::toolbox::StateTrackValue::Int(
                                                RulesInteger::from(0),
                                            ),
                                        );
                                    }
                                }
                                for (seat, num) in nums {
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Player(
                                            seat,
                                            "secret_number".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(num.clone()),
                                    );
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Player(
                                            seat,
                                            "secret_chose_max".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            if num == max_val { 1 } else { 0 },
                                        )),
                                    );
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Player(
                                            seat,
                                            "secret_chose_min".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            if num == min_val { 1 } else { 0 },
                                        )),
                                    );
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Player(
                                            seat,
                                            "secret_chose_unique_min".to_owned(),
                                        ),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            if num == min_val && min_count == 1 {
                                                1
                                            } else {
                                                0
                                            },
                                        )),
                                    );
                                }
                            }
                            crate::toolbox::SecretChoiceDomain::Object { bind_to, .. } => {
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.env.bind(
                                        *bind_to,
                                        crate::toolbox::ExecValue::Objects(
                                            st.recorded_objects.clone(),
                                        ),
                                    );
                                    cur.results.last_moved_objects = st.recorded_objects;
                                }
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Learn,
                    ) => {
                        let seats = self.eval_player_selector_at(
                            entry.controller(),
                            Some(entry),
                            &spec.players,
                            self.resolution_cursor(),
                        )?;
                        let evaluated = self.evaluated_characteristics()?;
                        let mut ops = Vec::new();
                        let learn_slot = crate::toolbox::BindingId(u16::MAX - 2);
                        for seat in seats {
                            let learn_rep = self.find_learn_replacement(&evaluated, seat)?;
                            if let Some(ref rep) = learn_rep
                                && !rep.optional
                            {
                                self.execute_inline_replacement_body(
                                    rep,
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    ctx.append,
                                )?;
                                continue;
                            }
                            let has_lesson = self.window.cards().iter().any(|card| {
                                card.zone() == ObjectZone::OutsideTheGame(seat)
                                    && evaluated.get(card.id()).is_some_and(|view| {
                                        view.current_spell_subtypes
                                            .contains(&crate::program::SpellSubtype::Lesson)
                                    })
                            });
                            let has_hand = self
                                .window
                                .cards()
                                .iter()
                                .any(|card| card.zone() == ObjectZone::Hand(seat));
                            let mut labels = Vec::new();
                            let mut branches = Vec::new();
                            if let Some(rep) = learn_rep {
                                let mut rep_body = rep.body;
                                if let Some(src) = rep.source {
                                    for ins in &mut rep_body.instructions {
                                        match ins {
                                            Instruction::ZoneOp(z) => {
                                                if matches!(
                                                    z.source,
                                                    crate::toolbox::ObjectQuery::Source
                                                ) {
                                                    z.source =
                                                        crate::toolbox::ObjectQuery::Fixed(vec![
                                                            src,
                                                        ]);
                                                }
                                            }
                                            Instruction::MutateObject(m) => {
                                                if matches!(
                                                    m.source,
                                                    crate::toolbox::ObjectQuery::Source
                                                ) {
                                                    m.source =
                                                        crate::toolbox::ObjectQuery::Fixed(vec![
                                                            src,
                                                        ]);
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                labels.push("Apply replacement instead of learning".to_owned());
                                branches.push(rep_body);
                            }
                            if has_lesson {
                                labels.push("Reveal a Lesson from outside the game".to_owned());
                                let lesson_filter = ObjectFilter::any()
                                    .with_spell_subtype(crate::program::SpellSubtype::Lesson);
                                branches.push(ExecutableBody::new(
                                    BodyTarget::None,
                                    vec![
                                        Instruction::PromptChoice(Box::new(
                                            crate::toolbox::PromptChoiceSpec {
                                                chooser: crate::toolbox::PlayerSelector::Fixed(seat),
                                                domain: crate::toolbox::PromptDomain::Objects {
                                                    query: crate::toolbox::ObjectQuery::zone(
                                                        crate::toolbox::QueryZone::OutsideTheGame(
                                                            Box::new(
                                                                crate::toolbox::PlayerSelector::Fixed(
                                                                    seat,
                                                                ),
                                                            ),
                                                        ),
                                                        lesson_filter,
                                                    ),
                                                    min: Box::new(ValueExpr::literal(1)),
                                                    max: Box::new(ValueExpr::literal(1)),
                                                    constraint: None,
                                                    max_total_power: None,
                                                    min_total_power: None,
                                                    hidden: false,
                                                    append_bindings: false,
                                                },
                                                category: crate::toolbox::ChoiceCategory::Generic,
                                                bind_to: learn_slot,
                                                bind_unchosen: None,
                                                tag_partition: None,
                                                auto_resolve_trivial: false,
                                                option_branches: Vec::new(),
                                            },
                                        )),
                                        Instruction::ZoneOp(Box::new(
                                            crate::toolbox::ZoneOpSpec::move_all(
                                                crate::toolbox::ObjectQuery::Bound(learn_slot),
                                                crate::toolbox::ZoneDest::Hand,
                                            ),
                                        )),
                                    ],
                                ));
                            }
                            if has_hand {
                                labels.push("Discard a card to draw a card".to_owned());
                                branches.push(ExecutableBody::new(
                                    BodyTarget::None,
                                    vec![
                                        Instruction::PromptChoice(Box::new(
                                            crate::toolbox::PromptChoiceSpec {
                                                chooser: crate::toolbox::PlayerSelector::Fixed(
                                                    seat,
                                                ),
                                                domain: crate::toolbox::PromptDomain::Objects {
                                                    query: crate::toolbox::ObjectQuery::zone(
                                                        crate::toolbox::QueryZone::Hand(Box::new(
                                                            crate::toolbox::PlayerSelector::Fixed(
                                                                seat,
                                                            ),
                                                        )),
                                                        ObjectFilter::any(),
                                                    ),
                                                    min: Box::new(ValueExpr::literal(1)),
                                                    max: Box::new(ValueExpr::literal(1)),
                                                    constraint: None,
                                                    max_total_power: None,
                                                    min_total_power: None,
                                                    hidden: false,
                                                    append_bindings: false,
                                                },
                                                category: crate::toolbox::ChoiceCategory::Generic,
                                                bind_to: learn_slot,
                                                bind_unchosen: None,
                                                tag_partition: None,
                                                auto_resolve_trivial: false,
                                                option_branches: Vec::new(),
                                            },
                                        )),
                                        Instruction::ZoneOp(Box::new(
                                            crate::toolbox::ZoneOpSpec::move_all(
                                                crate::toolbox::ObjectQuery::Bound(learn_slot),
                                                crate::toolbox::ZoneDest::Graveyard {
                                                    semantics:
                                                        crate::toolbox::GraveyardSemantics::DiscardCost,
                                                },
                                            ),
                                        )),
                                        Instruction::DrawCards(Box::new(
                                            crate::toolbox::DrawCardsSpec::simple(
                                                crate::toolbox::PlayerSelector::Fixed(seat),
                                                ValueExpr::literal(1),
                                            ),
                                        )),
                                    ],
                                ));
                            }
                            if labels.is_empty() {
                                continue;
                            }
                            labels.push("Do nothing".to_owned());
                            branches.push(ExecutableBody::new(BodyTarget::None, Vec::new()));
                            ops.push(Instruction::PromptChoice(Box::new(
                                crate::toolbox::PromptChoiceSpec {
                                    chooser: crate::toolbox::PlayerSelector::Fixed(seat),
                                    domain: crate::toolbox::PromptDomain::Options {
                                        labels,
                                        min: 1,
                                        max: 1,
                                        allow_repeat: false,
                                        secret: false,
                                        exclude_used_on_source: false,
                                        dynamic_count: None,
                                    },
                                    category: crate::toolbox::ChoiceCategory::Generic,
                                    bind_to: learn_slot,
                                    bind_unchosen: None,
                                    tag_partition: None,
                                    auto_resolve_trivial: false,
                                    option_branches: branches,
                                },
                            )));
                        }
                        if ops.is_empty() {
                            self.advance_instruction()?;
                        } else {
                            self.splice_replacing_current(entry.id(), index, &ops)?;
                        }
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::PayWaterbend {
                            mana,
                            x_symbols,
                            optional,
                            helpers,
                            bind_paid,
                        },
                    ) => {
                        let payer = self
                            .eval_player_selector_at(
                                entry.controller(),
                                Some(entry),
                                &spec.players,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                            .unwrap_or_else(|| entry.controller());
                        let mut total_cost = mana.clone();
                        if *x_symbols > 0 {
                            let x = self
                                .resolve_value_expr(entry.controller(), &ValueExpr::chosen_x())
                                .unwrap_or_else(|_| 0.into())
                                .max(0.into());
                            total_cost.generic = total_cost
                                .generic
                                .plus(&x.times(&RulesInteger::from(i64::from(*x_symbols))));
                        }
                        if *optional {
                            let spend_policy = self.general_mana_spend_policy(payer);
                            let avail_by_idx: [RulesInteger; 6] = std::array::from_fn(|i| {
                                self.unrestricted_mana(payer, crate::mana::ManaType::ALL[i])
                                    .max(0.into())
                            });
                            let mut effective_cost = total_cost.clone();
                            let no_generic: [RulesInteger; 6] = std::array::from_fn(|_| 0.into());
                            let mut can_pay_required = if spend_policy.is_default() {
                                true
                            } else {
                                crate::mana::apply_mana_spend_policy_with_no_generic(
                                    &mut effective_cost,
                                    &spend_policy,
                                    &avail_by_idx,
                                    &no_generic,
                                    true,
                                )
                                .is_ok()
                            };
                            let mut used_by_type: BTreeMap<crate::mana::ManaType, RulesInteger> =
                                BTreeMap::new();
                            if can_pay_required {
                                for (&mana_type, req_amt) in &effective_cost.required {
                                    if req_amt.is_positive() {
                                        let avail = self.unrestricted_mana(payer, mana_type);
                                        if avail < *req_amt {
                                            can_pay_required = false;
                                            break;
                                        }
                                        used_by_type.insert(mana_type, req_amt.clone());
                                    }
                                }
                            }
                            let mut available_generic: usize = 0;
                            if can_pay_required {
                                for mana_type in [
                                    crate::mana::ManaType::Colourless,
                                    crate::mana::ManaType::White,
                                    crate::mana::ManaType::Blue,
                                    crate::mana::ManaType::Black,
                                    crate::mana::ManaType::Red,
                                    crate::mana::ManaType::Green,
                                ] {
                                    let already = used_by_type
                                        .get(&mana_type)
                                        .cloned()
                                        .unwrap_or_else(|| 0.into());
                                    let rem = self
                                        .unrestricted_mana(payer, mana_type)
                                        .minus(&already)
                                        .max(0.into());
                                    available_generic = available_generic
                                        .saturating_add(rem.to_usize().unwrap_or(0));
                                }
                            }
                            let evaluated = self.evaluated_characteristics()?;
                            let helper_count = evaluated
                                .objects
                                .values()
                                .filter(|view| {
                                    view.zone == ObjectZone::Battlefield
                                        && view.controller == Some(payer)
                                        && (view
                                            .has_type(crate::characteristics::CardType::Artifact)
                                            || view.is_creature())
                                        && self
                                            .window
                                            .cards()
                                            .get(view.object)
                                            .and_then(GameObject::tapped)
                                            == Some(false)
                                })
                                .count();
                            let flexible_required = effective_cost
                                .generic
                                .minus(&total_cost.generic)
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0);
                            if available_generic < flexible_required {
                                can_pay_required = false;
                            }
                            let available_for_generic =
                                available_generic.saturating_sub(flexible_required);
                            let generic_needed = total_cost
                                .generic
                                .clone()
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0);
                            let min_taps = generic_needed.saturating_sub(available_for_generic);
                            let max_taps = generic_needed.min(helper_count);
                            if !can_pay_required || min_taps > max_taps {
                                if let Some(slot) = bind_paid
                                    && let Some(cur) = self.resolution_cursor_mut()
                                {
                                    cur.env.bind(*slot, crate::toolbox::ExecValue::Bool(false));
                                }
                                self.advance_instruction()?;
                                return Ok(StepOutcome::Continue);
                            }
                            let mut pay_ops = Vec::new();
                            let commit_helpers = if max_taps > 0 {
                                let helper_slot = crate::toolbox::BindingId(u16::MAX - 5);
                                let mut art_clause =
                                    crate::program::ObjectClause::artifact().untapped();
                                art_clause.controller =
                                    crate::program::ControllerFilter::Player(payer);
                                let mut crea_clause =
                                    crate::program::ObjectClause::creature().untapped();
                                crea_clause.controller =
                                    crate::program::ControllerFilter::Player(payer);
                                let helper_filter = ObjectFilter::Either(art_clause, crea_clause);
                                pay_ops.push(Instruction::PromptChoice(Box::new(
                                    crate::toolbox::PromptChoiceSpec {
                                        chooser: crate::toolbox::PlayerSelector::Fixed(payer),
                                        domain: crate::toolbox::PromptDomain::Objects {
                                            query: crate::toolbox::ObjectQuery::zone(
                                                crate::toolbox::QueryZone::Battlefield,
                                                helper_filter,
                                            ),
                                            min: Box::new(ValueExpr::literal(
                                                i64::try_from(min_taps).unwrap_or(0),
                                            )),
                                            max: Box::new(ValueExpr::literal(
                                                i64::try_from(max_taps).unwrap_or(0),
                                            )),
                                            constraint: None,
                                            max_total_power: None,
                                            min_total_power: None,
                                            hidden: false,
                                            append_bindings: false,
                                        },
                                        category: crate::toolbox::ChoiceCategory::Generic,
                                        bind_to: helper_slot,
                                        bind_unchosen: None,
                                        tag_partition: None,
                                        auto_resolve_trivial: false,
                                        option_branches: Vec::new(),
                                    },
                                )));
                                Some(helper_slot)
                            } else {
                                None
                            };
                            pay_ops.push(Instruction::MutatePlayer(Box::new(
                                crate::toolbox::MutatePlayerSpec::new(
                                    crate::toolbox::PlayerSelector::Fixed(payer),
                                    crate::toolbox::PlayerMutation::KeywordAction(
                                        crate::toolbox::PlayerKeywordAction::PayWaterbend {
                                            mana: mana.clone(),
                                            x_symbols: *x_symbols,
                                            optional: false,
                                            helpers: commit_helpers,
                                            bind_paid: *bind_paid,
                                        },
                                    ),
                                ),
                            )));
                            let mut decline_ops = Vec::new();
                            if let Some(slot) = bind_paid {
                                decline_ops.push(Instruction::BindEnv {
                                    binding: *slot,
                                    value: Box::new(crate::toolbox::ExecValue::Bool(false)),
                                });
                            }
                            let prompt_inst = Instruction::PromptChoice(Box::new(
                                crate::toolbox::PromptChoiceSpec {
                                    chooser: crate::toolbox::PlayerSelector::Fixed(payer),
                                    domain: crate::toolbox::PromptDomain::Options {
                                        labels: vec!["Waterbend".to_owned(), "Decline".to_owned()],
                                        min: 1,
                                        max: 1,
                                        allow_repeat: false,
                                        secret: false,
                                        exclude_used_on_source: false,
                                        dynamic_count: None,
                                    },
                                    category: crate::toolbox::ChoiceCategory::Generic,
                                    bind_to: crate::toolbox::BindingId(u16::MAX - 6),
                                    bind_unchosen: None,
                                    tag_partition: None,
                                    auto_resolve_trivial: false,
                                    option_branches: vec![
                                        ExecutableBody::new(BodyTarget::None, pay_ops),
                                        ExecutableBody::new(BodyTarget::None, decline_ops),
                                    ],
                                },
                            ));
                            self.splice_replacing_current(entry.id(), index, &[prompt_inst])?;
                            return Ok(StepOutcome::Continue);
                        }

                        // Commit phase: tap selected helpers, pay remaining mana, emit Waterbended.
                        let mut remaining_cost = total_cost;
                        if let Some(helper_slot) = helpers {
                            let selected: Vec<ObjectId> = match self
                                .resolution_cursor()
                                .and_then(|c| c.env.get(*helper_slot))
                            {
                                Some(crate::toolbox::ExecValue::Objects(ids)) => ids.clone(),
                                _ => Vec::new(),
                            };
                            let evaluated = self.evaluated_characteristics()?;
                            let tapped_helpers: Vec<ObjectId> = selected
                                .into_iter()
                                .filter(|&id| {
                                    self.window.cards().get(id).and_then(GameObject::tapped)
                                        == Some(false)
                                        && evaluated.get(id).is_some_and(|v| {
                                            v.zone == ObjectZone::Battlefield
                                                && v.controller == Some(payer)
                                                && !v.cant_become_tapped_except_attacking
                                                && (v.has_type(
                                                    crate::characteristics::CardType::Artifact,
                                                ) || v.is_creature())
                                        })
                                })
                                .collect();
                            if !tapped_helpers.is_empty() {
                                for &id in &tapped_helpers {
                                    self.turn_face_up_if_pending_before_event(
                                        id,
                                        crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                                        EventCause::Instruction {
                                            entry: entry.id(),
                                            instruction: index,
                                        },
                                        ctx.append,
                                    )?;
                                }
                                let before = self.rules_snapshot(None)?;
                                let (window, changes) =
                                    self.window.tap_for_effect(entry.id(), &tapped_helpers)?;
                                self.window = window;
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before,
                                    None,
                                    ctx.append,
                                    |_, _, _| {
                                        Ok(occurrence_flow::status_occurrences(
                                            changes,
                                            crate::occurrence::StatusReason::ActivatedAbilityCost,
                                        ))
                                    },
                                )?;
                                remaining_cost.generic = remaining_cost
                                    .generic
                                    .minus(&RulesInteger::from_usize(tapped_helpers.len()))
                                    .max(0.into());
                            }
                        }
                        if remaining_cost != crate::mana::ManaCost::free() {
                            let spend_policy = self.general_mana_spend_policy(payer);
                            let spend = self.auto_pay_mana_with_policy(
                                &remaining_cost,
                                &spend_policy,
                                payer,
                                &BTreeMap::new(),
                            )?;
                            let receipt = crate::mana::ManaPaymentRecord {
                                from_lots: Default::default(),
                                source: entry.id(),
                                payer,
                                cost: remaining_cost,
                                spend,
                                restricted_mana: Vec::new(),
                            };
                            self.debit_mana_at_cut(&receipt, false, None, ctx.append)?;
                        }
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
                                Ok(vec![RulesOccurrence::KeywordActionPerformed {
                                    player: payer,
                                    action: crate::program::PlayerTriggerAction::Waterbended,
                                }])
                            },
                        )?;
                        if let Some(slot) = bind_paid
                            && let Some(cur) = self.resolution_cursor_mut()
                        {
                            cur.env.bind(*slot, crate::toolbox::ExecValue::Bool(true));
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::PayLandDrop { count, bind_paid },
                    ) => {
                        let payer = self
                            .eval_player_selector_at(
                                entry.controller(),
                                Some(entry),
                                &spec.players,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                            .unwrap_or_else(|| entry.controller());
                        let paid = if self.window.active_player() == payer {
                            let needed = u16::from(*count);
                            let allowance = self.land_play_allowance(payer)?;
                            let played = self
                                .characteristics
                                .lands_played_this_turn
                                .get(&payer)
                                .copied()
                                .unwrap_or(0);
                            let played_after = played.saturating_add(needed);
                            let ok = RulesInteger::from(i64::from(played_after)) <= allowance;
                            if ok {
                                self.characteristics
                                    .lands_played_this_turn
                                    .insert(payer, played_after);
                            }
                            ok
                        } else {
                            false
                        };
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_succeeded = paid;
                            if let Some(slot) = bind_paid {
                                cur.env.bind(*slot, crate::toolbox::ExecValue::Bool(paid));
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::PayManaWithHalf {
                            fixed,
                            half_generic,
                            half_colored,
                            bind_paid,
                        },
                    ) => {
                        let payer = self
                            .eval_player_selector_at(
                                entry.controller(),
                                Some(entry),
                                &spec.players,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                            .unwrap_or_else(|| entry.controller());
                        // Atomically plan whole + half-mana debits before mutating state.
                        let mut avail_whole: BTreeMap<crate::mana::ManaType, RulesInteger> =
                            ManaType::ALL
                                .into_iter()
                                .map(|mt| (mt, self.unrestricted_mana(payer, mt)))
                                .collect();
                        let mut avail_half: BTreeMap<crate::mana::ManaType, RulesInteger> =
                            ManaType::ALL
                                .into_iter()
                                .map(|mt| {
                                    (
                                        mt,
                                        self.floating_mana
                                            .half_mana
                                            .get(&(payer, mt))
                                            .cloned()
                                            .unwrap_or_else(|| 0.into()),
                                    )
                                })
                                .collect();
                        let mut whole_spend: BTreeMap<crate::mana::ManaType, RulesInteger> =
                            BTreeMap::new();
                        let mut ok = true;

                        // 1. Required whole colored/colorless mana.
                        for (&mt, req) in &fixed.required {
                            if req.is_positive() {
                                let avail =
                                    avail_whole.get(&mt).cloned().unwrap_or_else(|| 0.into());
                                if avail < *req {
                                    ok = false;
                                    break;
                                }
                                avail_whole.insert(mt, avail.minus(req));
                                let entry_amt = whole_spend.entry(mt).or_insert_with(|| 0.into());
                                *entry_amt = entry_amt.plus(req);
                            }
                        }

                        // 2. Half-colored mana requirements.
                        if ok {
                            for &(mt, cnt) in half_colored {
                                let mut need_halves = RulesInteger::from(i64::from(cnt));
                                let existing =
                                    avail_half.get(&mt).cloned().unwrap_or_else(|| 0.into());
                                let take_half = need_halves.clone().min(existing.clone());
                                avail_half.insert(mt, existing.minus(&take_half));
                                need_halves = need_halves.minus(&take_half);
                                if need_halves.is_positive() {
                                    let halves_usize = need_halves.to_usize().unwrap_or(1).max(1);
                                    let whole_needed = RulesInteger::from(
                                        i64::try_from(halves_usize.div_ceil(2)).unwrap_or(1),
                                    );
                                    let avail =
                                        avail_whole.get(&mt).cloned().unwrap_or_else(|| 0.into());
                                    if avail < whole_needed {
                                        ok = false;
                                        break;
                                    }
                                    avail_whole.insert(mt, avail.minus(&whole_needed));
                                    let entry_amt =
                                        whole_spend.entry(mt).or_insert_with(|| 0.into());
                                    *entry_amt = entry_amt.plus(&whole_needed);
                                    if halves_usize % 2 == 1 {
                                        let h = avail_half.entry(mt).or_insert_with(|| 0.into());
                                        *h = h.plus(&1.into());
                                    }
                                }
                            }
                        }

                        // 3. Generic whole mana.
                        if ok && fixed.generic.is_positive() {
                            let mut need_gen = fixed.generic.clone();
                            for mt in ManaType::ALL {
                                if !need_gen.is_positive() {
                                    break;
                                }
                                let avail =
                                    avail_whole.get(&mt).cloned().unwrap_or_else(|| 0.into());
                                if avail.is_positive() {
                                    let take = need_gen.clone().min(avail.clone());
                                    avail_whole.insert(mt, avail.minus(&take));
                                    let entry_amt =
                                        whole_spend.entry(mt).or_insert_with(|| 0.into());
                                    *entry_amt = entry_amt.plus(&take);
                                    need_gen = need_gen.minus(&take);
                                }
                            }
                            if need_gen.is_positive() {
                                ok = false;
                            }
                        }

                        // 4. Generic half mana (`{½}`).
                        if ok && *half_generic > 0 {
                            let mut need_halves = RulesInteger::from(i64::from(*half_generic));
                            for mt in ManaType::ALL {
                                if !need_halves.is_positive() {
                                    break;
                                }
                                let existing =
                                    avail_half.get(&mt).cloned().unwrap_or_else(|| 0.into());
                                if existing.is_positive() {
                                    let take = need_halves.clone().min(existing.clone());
                                    avail_half.insert(mt, existing.minus(&take));
                                    need_halves = need_halves.minus(&take);
                                }
                            }
                            for mt in ManaType::ALL {
                                if !need_halves.is_positive() {
                                    break;
                                }
                                let avail =
                                    avail_whole.get(&mt).cloned().unwrap_or_else(|| 0.into());
                                if avail.is_positive() {
                                    let halves_usize = need_halves.to_usize().unwrap_or(1).max(1);
                                    let max_whole_needed = RulesInteger::from(
                                        i64::try_from(halves_usize.div_ceil(2)).unwrap_or(1),
                                    );
                                    let take_whole = max_whole_needed.min(avail.clone());
                                    avail_whole.insert(mt, avail.minus(&take_whole));
                                    let entry_amt =
                                        whole_spend.entry(mt).or_insert_with(|| 0.into());
                                    *entry_amt = entry_amt.plus(&take_whole);
                                    let produced_halves = take_whole.times(&2.into());
                                    if produced_halves >= need_halves {
                                        let change = produced_halves.minus(&need_halves);
                                        if change.is_positive() {
                                            let h =
                                                avail_half.entry(mt).or_insert_with(|| 0.into());
                                            *h = h.plus(&change);
                                        }
                                        need_halves = 0.into();
                                    } else {
                                        need_halves = need_halves.minus(&produced_halves);
                                    }
                                }
                            }
                            if need_halves.is_positive() {
                                ok = false;
                            }
                        }

                        if ok {
                            let spend: Vec<ManaSpend> = whole_spend
                                .into_iter()
                                .filter(|(_, amt)| amt.is_positive())
                                .map(|(mana_type, amount)| ManaSpend { mana_type, amount })
                                .collect();
                            if !spend.is_empty() {
                                let receipt = ManaPaymentRecord {
                                    from_lots: Default::default(),
                                    source: entry.id(),
                                    payer,
                                    cost: fixed.clone(),
                                    spend,
                                    restricted_mana: Vec::new(),
                                };
                                self.debit_mana_at_cut(&receipt, false, None, ctx.append)?;
                            }
                            for (mt, rem) in avail_half {
                                if rem.is_positive() {
                                    self.floating_mana.half_mana.insert((payer, mt), rem);
                                } else {
                                    self.floating_mana.half_mana.remove(&(payer, mt));
                                }
                            }
                        }
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_succeeded = ok;
                            if let Some(slot) = bind_paid {
                                cur.env.bind(*slot, crate::toolbox::ExecValue::Bool(ok));
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Incubate { count },
                    ) => {
                        let amount = self.resolve_value_expr(entry.controller(), count)?;
                        let creation = crate::dungeon::incubator_token_creation(
                            self.creature_vocabulary(),
                            amount,
                        )
                        .ok_or(EffectError::InconsistentProgram)?;
                        self.begin_token_entries(&[creation], None, false)?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::RollToVisitAttractions,
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let roller =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        if !cursor_snap.results.die_roll_ready {
                            self.suspend_for_random_resolution(roller)?;
                            return Ok(StepOutcome::Continue);
                        }
                        if let Some(outcome) = self.run_pending_die_roll_modifiers(
                            ctx,
                            entry,
                            index,
                            roller,
                            std::num::NonZeroU16::new(6).expect("6 is non-zero"),
                            &cursor_snap,
                        )? {
                            return Ok(outcome);
                        }
                        let rolls = cursor_snap.results.last_die_rolls.clone();
                        if !rolls.is_empty() {
                            let cause = EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            };
                            let before = self.rules_snapshot(None)?;
                            let evaluated = self.evaluated_characteristics()?;
                            let mut occs: Vec<RulesOccurrence> = Vec::new();
                            let visit_results: Vec<u16> = if cursor_snap.results.die_roll_sum_extra
                                > 0
                                && !rolls.is_empty()
                            {
                                let group_len = cursor_snap
                                    .results
                                    .die_roll_sum_extra
                                    .saturating_add(1)
                                    .min(rolls.len());
                                let summed = rolls[..group_len]
                                    .iter()
                                    .copied()
                                    .fold(0u16, u16::saturating_add);
                                let mut out = Vec::with_capacity(1 + rolls.len() - group_len);
                                out.push(summed);
                                out.extend_from_slice(&rolls[group_len..]);
                                out
                            } else {
                                rolls.clone()
                            };
                            for &result in &rolls {
                                occs.push(RulesOccurrence::DieRolled {
                                    player: roller,
                                    sides: 6,
                                    result,
                                });
                            }
                            for &result in &visit_results {
                                occs.push(RulesOccurrence::RolledToVisitAttractions {
                                    player: roller,
                                    result,
                                });
                                if (1..=6).contains(&result) {
                                    let bit = 1u8 << result;
                                    for obj in self.window.cards().iter() {
                                        if obj.zone() == ObjectZone::Battlefield
                                            && obj.controller() == Some(roller)
                                            && evaluated.get(obj.id()).is_some_and(|ev| {
                                                ev.defined.artifact_subtypes.contains(
                                                    &crate::program::ArtifactSubtype::Attraction,
                                                )
                                            })
                                            && self.copiable_program(obj.id()).is_some_and(|prog| {
                                                (prog.attraction_lights & bit) != 0
                                            })
                                        {
                                            occs.push(RulesOccurrence::AttractionVisited {
                                                player: roller,
                                                attraction: obj.id(),
                                            });
                                        }
                                    }
                                }
                            }
                            occs.push(RulesOccurrence::KeywordActionPerformed {
                                player: roller,
                                action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                            });
                            // CR 702.26o (Ferris Wheel): Phase in permanents held phased out until
                            // `roller` rolls `max_roll` or less while rolling to visit Attractions.
                            let mut release_ids: Vec<ObjectId> = Vec::new();
                            self.phased_out_until_attraction_roll.retain(
                                |&(obj_id, seat, max_roll)| {
                                    if seat == roller
                                        && rolls.iter().any(|&r| r <= u16::from(max_roll))
                                    {
                                        release_ids.push(obj_id);
                                        false
                                    } else {
                                        true
                                    }
                                },
                            );
                            if !release_ids.is_empty() {
                                let allow_phase_in = !evaluated.objects.values().any(|perm| {
                                    perm.has_battlefield_rule(|ab| {
                                        matches!(
                                            ab,
                                            crate::characteristics::StaticContinuousAbility::UntapRule {
                                                rule: crate::characteristics::StaticUntapRule::PermanentsCannotPhaseIn,
                                                ..
                                            }
                                        )
                                    })
                                });
                                let cant_phase_in: BTreeSet<ObjectId> = self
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
                                if allow_phase_in {
                                    let eligible: Vec<ObjectId> = release_ids
                                        .into_iter()
                                        .filter(|id| !cant_phase_in.contains(id))
                                        .collect();
                                    if !eligible.is_empty() {
                                        let returned = self.window.phase_in(&eligible)?;
                                        if !returned.is_empty() {
                                            occs.push(RulesOccurrence::Phased {
                                                objects: returned,
                                                out: false,
                                            });
                                        }
                                    }
                                }
                            }
                            self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(occs))?;
                        }
                        let total: i64 = rolls.iter().map(|&v| i64::from(v)).sum();
                        self.characteristics.ext.last_die_roll_result =
                            Some(u16::try_from(total.max(0)).unwrap_or(u16::MAX));
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_die_roll = Some(RulesInteger::from(total));
                            cur.results.reset_die_roll_state();
                            cur.results.last_action_succeeded = !rolls.is_empty();
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::ClaimAttractionPrize,
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let actor =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        let source_id = match entry.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        };
                        if let Some(source_id) = source_id {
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
                                    Ok(vec![RulesOccurrence::AttractionPrizeClaimed {
                                        player: actor,
                                        attraction: source_id,
                                    }])
                                },
                            )?;
                        }
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_succeeded = true;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Clash,
                    ) => {
                        let chooser = player;
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let actor =
                            self.resolving_player_identity_at(chooser, Some(&cursor_snap))?;
                        let existing = cursor_snap.results.clash_state.clone();
                        match existing {
                            None => {
                                let opponents = self.opponents_of(actor)?;
                                let opp = match opponents.as_slice() {
                                    [] => {
                                        if let Some(cur) = self.resolution_cursor_mut() {
                                            cur.results.last_action_succeeded = false;
                                        }
                                        self.advance_instruction()?;
                                        return Ok(StepOutcome::Continue);
                                    }
                                    [only] => *only,
                                    _ => {
                                        let chosen = self
                                            .resolution_cursor_mut()
                                            .and_then(|c| c.chosen_option_index.take());
                                        let Some(idx) = chosen else {
                                            let labels = (0..opponents.len())
                                                .map(|i| format!("Opponent {}", i + 1))
                                                .collect();
                                            return Ok(StepOutcome::Pending(self.option_frame(
                                                entry.id(),
                                                index,
                                                actor,
                                                labels,
                                            )?));
                                        };
                                        *opponents
                                            .get(usize::from(idx))
                                            .ok_or(EffectError::InconsistentProgram)?
                                    }
                                };
                                let chooser_card =
                                    self.window.cards().library(actor).first().copied();
                                let opponent_card =
                                    self.window.cards().library(opp).first().copied();
                                for id in [chooser_card, opponent_card].into_iter().flatten() {
                                    if let Some(object) = self.window.cards().get(id).cloned() {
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
                                                Ok(vec![RulesOccurrence::LibraryCardRevealed {
                                                    object: object.clone(),
                                                }])
                                            },
                                        )?;
                                    }
                                }
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.clash_state = Some(ClashState {
                                        chooser: actor,
                                        opponent: opp,
                                        chooser_card,
                                        opponent_card,
                                        stage: 1,
                                    });
                                }
                                Ok(StepOutcome::Continue)
                            }
                            Some(mut state) if state.stage == 1 => {
                                if let Some(card) = state.chooser_card {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(idx) = chosen else {
                                        let labels = vec![
                                            "Leave on top of library".to_owned(),
                                            "Put on bottom of library".to_owned(),
                                        ];
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            state.chooser,
                                            labels,
                                        )?));
                                    };
                                    if idx == 1 {
                                        let _ = self.move_objects_to_subject_destination(
                                            entry,
                                            index,
                                            state.chooser,
                                            &[card],
                                            SubjectDestination::Library(LibraryPlacement::Bottom),
                                            ctx.append,
                                        )?;
                                    }
                                }
                                state.stage = 2;
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.clash_state = Some(state);
                                }
                                Ok(StepOutcome::Continue)
                            }
                            Some(mut state) if state.stage == 2 => {
                                if let Some(card) = state.opponent_card {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(idx) = chosen else {
                                        let labels = vec![
                                            "Leave on top of library".to_owned(),
                                            "Put on bottom of library".to_owned(),
                                        ];
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            state.opponent,
                                            labels,
                                        )?));
                                    };
                                    if idx == 1 {
                                        let _ = self.move_objects_to_subject_destination(
                                            entry,
                                            index,
                                            state.opponent,
                                            &[card],
                                            SubjectDestination::Library(LibraryPlacement::Bottom),
                                            ctx.append,
                                        )?;
                                    }
                                }
                                state.stage = 3;
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.clash_state = Some(state);
                                }
                                Ok(StepOutcome::Continue)
                            }
                            Some(state) => {
                                let c_mv = state
                                    .chooser_card
                                    .and_then(|id| self.copiable_program(id))
                                    .map(Program::mana_value);
                                let o_mv = state
                                    .opponent_card
                                    .and_then(|id| self.copiable_program(id))
                                    .map(Program::mana_value);
                                let chooser_won = match (&c_mv, &o_mv) {
                                    (Some(c), Some(o)) => c > o,
                                    (Some(_), None) => true,
                                    _ => false,
                                };
                                let opponent_won = match (&c_mv, &o_mv) {
                                    (Some(c), Some(o)) => o > c,
                                    (None, Some(_)) => true,
                                    _ => false,
                                };
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_action_succeeded = chooser_won;
                                    cur.results.clash_state = None;
                                }
                                self.emit_keyword_action_event(
                                    entry.id(),
                                    index,
                                    state.chooser,
                                    PlayerTriggerAction::Clashed,
                                    ctx.append,
                                )?;
                                if chooser_won {
                                    self.emit_keyword_action_event(
                                        entry.id(),
                                        index,
                                        state.chooser,
                                        PlayerTriggerAction::WonClash,
                                        ctx.append,
                                    )?;
                                } else if opponent_won {
                                    self.emit_keyword_action_event(
                                        entry.id(),
                                        index,
                                        state.opponent,
                                        PlayerTriggerAction::WonClash,
                                        ctx.append,
                                    )?;
                                }
                                self.advance_instruction()?;
                                Ok(StepOutcome::Continue)
                            }
                        }
                    }
                    crate::toolbox::PlayerMutation::Designation(
                        crate::toolbox::PlayerDesignationOp::RingTemptsYou,
                    ) => {
                        let controller = entry.controller();
                        let evaluated = self.evaluated_characteristics()?;
                        let creatures: Vec<ObjectId> = evaluated
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(controller)
                                    && o.is_creature()
                            })
                            .map(|o| o.object)
                            .collect();
                        let chosen_bearer = match creatures.as_slice() {
                            [] => None,
                            [only] => Some(*only),
                            _ => {
                                let chosen = self
                                    .resolution_cursor_mut()
                                    .and_then(|c| c.chosen_option_index.take());
                                let Some(idx) = chosen else {
                                    let labels = creatures
                                        .iter()
                                        .enumerate()
                                        .map(|(i, id)| {
                                            self.object_display_label(
                                                *id,
                                                &format!("Creature {}", i + 1),
                                            )
                                        })
                                        .collect();
                                    let mut decision =
                                        self.option_frame(entry.id(), index, controller, labels)?;
                                    if let EffectDecision::OptionIndex(frame) = &mut decision {
                                        frame.option_objects = creatures;
                                    }
                                    return Ok(StepOutcome::Pending(decision));
                                };
                                creatures.get(usize::from(idx)).copied()
                            }
                        };
                        let level = self
                            .characteristics
                            .ring_level
                            .entry(controller)
                            .or_insert(0);
                        *level = level.saturating_add(1).min(4);
                        if let Some(bearer) = chosen_bearer {
                            self.characteristics.ring_bearer.insert(controller, bearer);
                        }
                        let before_ring = self.rules_snapshot(None)?;
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before_ring,
                            None,
                            ctx.append,
                            |_, _, _| {
                                let mut occs = vec![RulesOccurrence::KeywordActionPerformed {
                                    player: controller,
                                    action: PlayerTriggerAction::RingTemptsYou,
                                }];
                                if let Some(bearer) = chosen_bearer {
                                    occs.push(RulesOccurrence::RingBearerChosen {
                                        player: controller,
                                        bearer,
                                    });
                                }
                                Ok(occs)
                            },
                        )?;
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::VentureIntoDungeon { undercity } => {
                        let undercity = *undercity;
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let actor =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        if self.player_cant_venture_again_this_turn(actor)? {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        let active = self
                            .characteristics
                            .dungeons
                            .get(&actor)
                            .and_then(|p| p.active);
                        let (dungeon, next_room) = match active {
                            None => {
                                let dungeon = if undercity {
                                    crate::characteristics::DungeonId::Undercity
                                } else {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(idx) = chosen else {
                                        let labels = crate::dungeon::STANDARD_DUNGEONS
                                            .iter()
                                            .map(|(_, name)| (*name).to_owned())
                                            .collect();
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            actor,
                                            labels,
                                        )?));
                                    };
                                    crate::dungeon::STANDARD_DUNGEONS
                                        .get(usize::from(idx))
                                        .map_or(
                                            crate::characteristics::DungeonId::LostMineOfPhandelver,
                                            |(id, _)| *id,
                                        )
                                };
                                (dungeon, 0u8)
                            }
                            Some((dungeon, current_room)) => {
                                let rooms = crate::dungeon::dungeon_rooms(
                                    dungeon,
                                    self.creature_vocabulary(),
                                );
                                let exits = rooms
                                    .get(usize::from(current_room))
                                    .map_or(&[][..], |r| r.exits);
                                if exits.is_empty() {
                                    let progress =
                                        self.characteristics.dungeons.entry(actor).or_default();
                                    progress.active = None;
                                    progress.completed = progress.completed.saturating_add(1);
                                    progress.completed_mask |= dungeon.completed_bit();
                                    self.emit_keyword_action_event(
                                        entry.id(),
                                        index,
                                        actor,
                                        PlayerTriggerAction::CompletedDungeon,
                                        ctx.append,
                                    )?;
                                    return Ok(StepOutcome::Continue);
                                }
                                let next_room = if exits.len() == 1 {
                                    exits[0]
                                } else {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(idx) = chosen else {
                                        let labels = exits
                                            .iter()
                                            .map(|&r| {
                                                rooms.get(usize::from(r)).map_or_else(
                                                    || format!("Room {r}"),
                                                    |rm| rm.name.to_owned(),
                                                )
                                            })
                                            .collect();
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            actor,
                                            labels,
                                        )?));
                                    };
                                    exits.get(usize::from(idx)).copied().unwrap_or(exits[0])
                                };
                                (dungeon, next_room)
                            }
                        };
                        let rooms =
                            crate::dungeon::dungeon_rooms(dungeon, self.creature_vocabulary());
                        let room = rooms
                            .get(usize::from(next_room))
                            .ok_or(EffectError::InconsistentProgram)?;
                        let is_bottom = room.exits.is_empty();
                        let room_ops = room.body.instructions.clone();
                        self.characteristics.record_venture_this_turn(actor);
                        let progress = self.characteristics.dungeons.entry(actor).or_default();
                        if is_bottom && room_ops.is_empty() {
                            progress.active = None;
                            progress.completed = progress.completed.saturating_add(1);
                            progress.completed_mask |= dungeon.completed_bit();
                        } else {
                            // CR 309.6 / CR 704.5t: Keep the dungeon active while its bottommost
                            // room trigger is on the stack; complete it once that trigger resolves.
                            progress.active = Some((dungeon, next_room));
                        }
                        self.emit_keyword_action_event(
                            entry.id(),
                            index,
                            actor,
                            PlayerTriggerAction::Ventured,
                            ctx.append,
                        )?;
                        if is_bottom && room_ops.is_empty() {
                            self.emit_keyword_action_event(
                                entry.id(),
                                index,
                                actor,
                                PlayerTriggerAction::CompletedDungeon,
                                ctx.append,
                            )?;
                        }
                        if !room_ops.is_empty() {
                            let extra_room_triggers = self
                                .evaluated_characteristics()
                                .map(|eval| {
                                    let mut extra = 0usize;
                                    for permanent in eval.objects.values().filter(|o| {
                                        o.zone == ObjectZone::Battlefield
                                            && o.controller == Some(actor)
                                    }) {
                                        for rule in permanent
                                            .printed_text
                                            .continuous
                                            .as_deref()
                                            .into_iter()
                                            .chain(&permanent.printed_text.additional_battlefield_abilities)
                                        {
                                            if !(permanent.abilities.continuous == Some(rule.id())
                                                || permanent
                                                    .abilities
                                                    .additional_battlefield_abilities
                                                    .contains(&rule.id()))
                                            {
                                                continue;
                                            }
                                            if let crate::characteristics::StaticContinuousAbility::Modifier {
                                                rule: crate::characteristics::StaticModifierRule::AdditionalTrigger(mult),
                                                ..
                                            } = rule
                                                && matches!(
                                                    mult.event,
                                                    crate::characteristics::TriggerMultiplierEvent::DungeonRoom
                                                )
                                            {
                                                extra = extra.saturating_add(usize::from(mult.additional));
                                            }
                                        }
                                    }
                                    for (owner, rule) in &eval.emblem_rules {
                                        if *owner != actor {
                                            continue;
                                        }
                                        if let crate::characteristics::StaticContinuousAbility::Modifier {
                                            rule: crate::characteristics::StaticModifierRule::AdditionalTrigger(mult),
                                            ..
                                        } = rule
                                            && matches!(
                                                mult.event,
                                                crate::characteristics::TriggerMultiplierEvent::DungeonRoom
                                            )
                                        {
                                            extra = extra.saturating_add(usize::from(mult.additional));
                                        }
                                    }
                                    extra
                                })
                                .unwrap_or(0);
                            let repeat_count = 1usize.saturating_add(extra_room_triggers);
                            for idx in 0..repeat_count {
                                // CR 309.4c: Each room ability triggers onto the stack.
                                // Complete the dungeon when the final bottommost room trigger resolves.
                                let complete = (is_bottom && idx == 0).then_some(dungeon);
                                self.triggers.queue_immediate_delayed_copy(
                                    actor,
                                    entry.id(),
                                    crate::occurrence::DelayedCopyAction::DungeonRoom {
                                        ops: room_ops.clone(),
                                        complete_dungeon: complete,
                                    },
                                )?;
                            }
                            self.advance_instruction()?;
                        } else {
                            self.advance_instruction()?;
                        }
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::Designation(
                        crate::toolbox::PlayerDesignationOp::TakeInitiative,
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let actor =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        let before = self.rules_snapshot(None)?;
                        self.characteristics.initiative = Some(actor);
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| Ok(vec![RulesOccurrence::TookInitiative { player: actor }]),
                        )?;
                        // CR 726.2: Taking the initiative triggers an inherent venture-into-Undercity
                        // ability that uses the stack.
                        self.triggers.queue_immediate_delayed_copy(
                            actor,
                            entry.id(),
                            crate::occurrence::DelayedCopyAction::InitiativeVenture,
                        )?;
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::Designation(
                        crate::toolbox::PlayerDesignationOp::CompleteDungeon(dungeon),
                    ) => {
                        let dungeon = *dungeon;
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let actor =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        let progress = self.characteristics.dungeons.entry(actor).or_default();
                        if progress.active.is_some_and(|(d, _)| d == dungeon) {
                            progress.active = None;
                            progress.completed = progress.completed.saturating_add(1);
                            progress.completed_mask |= dungeon.completed_bit();
                            self.emit_keyword_action_event(
                                entry.id(),
                                index,
                                actor,
                                PlayerTriggerAction::CompletedDungeon,
                                ctx.append,
                            )?;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::ChooseOneLastMoved => {
                        let chooser = player;
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let candidates = cursor_snap.results.last_moved_objects.clone();
                        if candidates.len() >= 2 {
                            let chooser_seat =
                                self.resolving_player_identity_at(chooser, Some(&cursor_snap))?;
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            let Some(idx) = chosen else {
                                let labels: Vec<String> = candidates
                                    .iter()
                                    .enumerate()
                                    .map(|(i, id)| {
                                        self.object_display_label(*id, &format!("Card {}", i + 1))
                                    })
                                    .collect();
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    chooser_seat,
                                    labels,
                                )?));
                            };
                            if let Some(&picked) = candidates.get(usize::from(idx))
                                && let Some(cur) = self.resolution_cursor_mut()
                            {
                                cur.results.last_moved_objects = vec![picked];
                                cur.results.last_action_count = Some(RulesInteger::from(1));
                                cur.results.last_action_succeeded = true;
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::Behold { filter, optional } => {
                        let filter = **filter;
                        let optional = *optional;
                        let controller = entry.controller();
                        let evaluated = self.evaluated_characteristics()?;
                        let mut candidates: Vec<(ObjectId, bool)> = Vec::new();
                        let excluded = BTreeSet::new();
                        for o in evaluated.objects.values() {
                            if o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && self.matches_object_filter(
                                    filter, o, controller, None, &excluded, &evaluated,
                                )
                            {
                                candidates.push((o.object, false));
                            } else if o.zone == ObjectZone::Hand(controller)
                                && self.matches_graveyard_card(filter, o)
                            {
                                candidates.push((o.object, true));
                            }
                        }
                        if candidates.is_empty() {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_action_succeeded = false;
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        if !optional && candidates.len() == 1 {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_action_succeeded = true;
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        let chosen = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.chosen_option_index.take());
                        let Some(idx) = chosen else {
                            let mut labels: Vec<String> = candidates
                                .iter()
                                .enumerate()
                                .map(|(i, (id, from_hand))| {
                                    let name =
                                        self.object_display_label(*id, &format!("Card {}", i + 1));
                                    if *from_hand {
                                        format!("Reveal from hand: {name}")
                                    } else {
                                        format!("Choose controlled: {name}")
                                    }
                                })
                                .collect();
                            if optional {
                                labels.push("Decline to behold".to_owned());
                            }
                            return Ok(StepOutcome::Pending(self.option_frame(
                                entry.id(),
                                index,
                                controller,
                                labels,
                            )?));
                        };
                        let beheld = usize::from(idx) < candidates.len();
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_succeeded = beheld;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::LibraryTop(
                        crate::toolbox::LibraryTopAction::ManifestTop(amount),
                    ) => {
                        let controller = entry.controller();
                        let players = self.eval_player_selector_at(
                            controller,
                            Some(entry),
                            &spec.players,
                            self.resolution_cursor(),
                        )?;
                        let count = self
                            .resolve_value_expr(controller, amount)?
                            .max(0.into())
                            .to_usize()
                            .unwrap_or(0);
                        if players.is_empty() || count == 0 {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        if players.len() > 1 {
                            let expanded: Vec<Instruction> = players
                                .into_iter()
                                .map(|seat| {
                                    Instruction::MutatePlayer(Box::new(
                                        crate::toolbox::MutatePlayerSpec::new(
                                            crate::toolbox::PlayerSelector::Fixed(seat),
                                            crate::toolbox::PlayerMutation::LibraryTop(
                                                crate::toolbox::LibraryTopAction::ManifestTop(
                                                    crate::program::ValueExpr::Literal(
                                                        RulesInteger::from_usize(count),
                                                    ),
                                                ),
                                            ),
                                        ),
                                    ))
                                })
                                .collect();
                            self.splice_replacing_current_op(entry.id(), index, &expanded)?;
                            return Ok(StepOutcome::Continue);
                        }
                        let manifest_player = players[0];
                        let top_cards: Vec<ObjectId> = self
                            .window
                            .cards()
                            .library(manifest_player)
                            .iter()
                            .take(count)
                            .copied()
                            .collect();
                        if top_cards.is_empty() {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        self.linked_return_work = Some(LinkedReturnWork {
                            origin: LinkedReturnOrigin::Manifest {
                                player: manifest_player,
                                entry: entry.id(),
                                instruction: index,
                            },
                            objects: top_cards,
                            wake_entry: None,
                            orders: BTreeMap::new(),
                            graveyard_orders: BTreeMap::new(),
                            choices: BTreeMap::new(),
                            auras: BTreeMap::new(),
                            replacements: None,
                        });
                        self.finish_linked_return_if_ready(ctx.append)?;
                        if let Some(frame) = self.pending_resolution_decision() {
                            return Ok(StepOutcome::Pending(frame));
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::LibraryTop(
                        crate::toolbox::LibraryTopAction::ManifestDread,
                    ) => {
                        let controller = entry.controller();
                        let top_two: Vec<ObjectId> = self
                            .window
                            .cards()
                            .library(controller)
                            .iter()
                            .take(2)
                            .copied()
                            .collect();
                        if top_two.is_empty() {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        let (manifest_id, graveyard_id) = if top_two.len() == 1 {
                            (top_two[0], None)
                        } else {
                            let chosen = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take());
                            let Some(idx) = chosen else {
                                let labels = top_two
                                    .iter()
                                    .enumerate()
                                    .map(|(i, id)| {
                                        format!(
                                            "Manifest: {}",
                                            self.object_display_label(
                                                *id,
                                                &format!("Card {}", i + 1)
                                            )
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
                            if idx == 0 {
                                (top_two[0], Some(top_two[1]))
                            } else {
                                (top_two[1], Some(top_two[0]))
                            }
                        };
                        if let Some(gy_id) = graveyard_id {
                            let _ = self.move_objects_to_subject_destination(
                                entry,
                                index,
                                controller,
                                &[gy_id],
                                SubjectDestination::Graveyard,
                                ctx.append,
                            )?;
                        }
                        self.emit_keyword_action_event(
                            entry.id(),
                            index,
                            controller,
                            PlayerTriggerAction::ManifestedDread,
                            ctx.append,
                        )?;
                        self.linked_return_work = Some(LinkedReturnWork {
                            origin: LinkedReturnOrigin::Manifest {
                                player: controller,
                                entry: entry.id(),
                                instruction: index,
                            },
                            objects: vec![manifest_id],
                            wake_entry: None,
                            orders: BTreeMap::new(),
                            graveyard_orders: BTreeMap::new(),
                            choices: BTreeMap::new(),
                            auras: BTreeMap::new(),
                            replacements: None,
                        });
                        self.finish_linked_return_if_ready(ctx.append)?;
                        if let Some(frame) = self.pending_resolution_decision() {
                            return Ok(StepOutcome::Pending(frame));
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::LibraryTop(
                        crate::toolbox::LibraryTopAction::RevealNextToBinding { bind_to },
                    ) => {
                        let controller = entry.controller();
                        let mut existing: Vec<ObjectId> = self
                            .resolution_cursor()
                            .and_then(|c| c.env.get(*bind_to))
                            .and_then(|v| match v {
                                crate::toolbox::ExecValue::Objects(objs) => Some(objs.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let next_card = self
                            .window
                            .cards()
                            .library(controller)
                            .iter()
                            .copied()
                            .find(|id| !existing.contains(id));
                        if let Some(card_id) = next_card {
                            existing.push(card_id);
                            *self
                                .characteristics
                                .cards_revealed_this_turn
                                .entry(controller)
                                .or_insert(0) += 1;
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.env
                                    .bind(*bind_to, crate::toolbox::ExecValue::Objects(existing));
                                cur.results.last_action_succeeded = true;
                            }
                        } else if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_succeeded = false;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Ripple(n),
                    ) => {
                        let n = *n;
                        let controller = entry.controller();
                        let top_n: Vec<ObjectId> = self
                            .window
                            .cards()
                            .library(controller)
                            .iter()
                            .take(usize::from(n))
                            .copied()
                            .collect();
                        let source_names: BTreeSet<String> = match entry.kind() {
                            StackKind::CardSpell(id) => self
                                .copiable_program(*id)
                                .map(|p| p.names.iter().map(|nm| nm.as_str().to_owned()).collect())
                                .unwrap_or_default(),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => self
                                .copiable_program(source.id())
                                .map(|p| p.names.iter().map(|nm| nm.as_str().to_owned()).collect())
                                .unwrap_or_default(),
                            _ => BTreeSet::new(),
                        };
                        let mut matching = Vec::new();
                        let mut rest = Vec::new();
                        for id in top_n {
                            if let Some(object) = self.window.cards().get(id).cloned() {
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
                                        Ok(vec![RulesOccurrence::LibraryCardRevealed {
                                            object: object.clone(),
                                        }])
                                    },
                                )?;
                            }
                            let shares_name = !source_names.is_empty()
                                && self.copiable_program(id).is_some_and(|p| {
                                    p.names.iter().any(|nm| source_names.contains(nm.as_str()))
                                });
                            if shares_name {
                                matching.push(id);
                            } else {
                                rest.push(id);
                            }
                        }
                        if !matching.is_empty() {
                            let moved = self.move_objects_to_subject_destination_ids(
                                entry,
                                index,
                                controller,
                                &matching,
                                SubjectDestination::Exile {
                                    delayed_return: None,
                                },
                                ctx.append,
                            )?;
                            for card_id in moved {
                                self.grant_card_play_permission(super::CardPlayPermission {
                                    zone: super::CardPlayZone::Exile,
                                    object: card_id,
                                    player: controller,
                                    duration: super::CardPlayDuration::ThroughTurn,
                                    any_color: false,
                                    any_type: false,
                                    free: true,
                                    cast_only: true,
                                    one_shot_group: None,
                                    alt_cost: None,
                                    exile_if_would_go_to_graveyard: false,
                                    cost_reduction: None,
                                });
                                self.free_exiled_cards.insert((card_id, controller));
                            }
                        }
                        if !rest.is_empty() {
                            let _ = self.move_objects_to_subject_destination(
                                entry,
                                index,
                                controller,
                                &rest,
                                SubjectDestination::Library(LibraryPlacement::Bottom),
                                ctx.append,
                            )?;
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Demonstrate,
                    ) => {
                        let target_id = self
                            .window
                            .entries()
                            .iter()
                            .rev()
                            .find(|e| {
                                matches!(
                                    e.kind(),
                                    StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                                )
                            })
                            .map(crate::stack_window::StackEntry::id)
                            .unwrap_or_else(|| entry.id());
                        if let Ok(copy_src) = self.capture_copy_source(target_id, 0.into()) {
                            let mut recipients = vec![entry.controller()];
                            if let Ok(opps) = self.opponents_of(entry.controller())
                                && let Some(&first_opp) = opps.first()
                            {
                                recipients.push(first_opp);
                            }
                            for seat in recipients {
                                let effective_copies = self.copy_spell_count(seat, 1)?;
                                for _ in 0..effective_copies {
                                    let before = self.rules_snapshot(None)?;
                                    let occ = self.create_copy(&copy_src, seat, vec![])?;
                                    self.emit_from(
                                        EventCause::Instruction {
                                            entry: entry.id(),
                                            instruction: index,
                                        },
                                        &before,
                                        None,
                                        ctx.append,
                                        |_, _, _| Ok(vec![occ]),
                                    )?;
                                }
                            }
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::RollDie {
                            sides,
                            count,
                            mode,
                            bonus,
                            bands,
                        },
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let roller =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        if !cursor_snap.results.die_roll_ready {
                            let raw_n = self.resolve_value_expr(entry.controller(), count)?;
                            if !raw_n.is_positive() {
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_die_roll = Some(0.into());
                                    cur.results.last_die_rolls.clear();
                                    cur.results.reset_die_roll_state();
                                }
                                self.advance_instruction()?;
                                return Ok(StepOutcome::Continue);
                            }
                            self.suspend_for_random_resolution(roller)?;
                            return Ok(StepOutcome::Continue);
                        }
                        if let Some(outcome) = self.run_pending_die_roll_modifiers(
                            ctx,
                            entry,
                            index,
                            roller,
                            *sides,
                            &cursor_snap,
                        )? {
                            return Ok(outcome);
                        }
                        let rolls = cursor_snap.results.last_die_rolls.clone();
                        let logical =
                            Self::logical_rolls(&rolls, cursor_snap.results.die_roll_sum_extra)?;
                        let choice = if matches!(mode, DieRollMode::ChooseOne) && logical.len() > 1
                        {
                            let labels = logical
                                .iter()
                                .cloned()
                                .map(String::from)
                                .collect::<Vec<_>>();
                            match self.choose_resolving_die(
                                entry.id(),
                                index,
                                roller,
                                "Result:",
                                &labels,
                            )? {
                                std::ops::ControlFlow::Break(frame) => {
                                    return Ok(StepOutcome::Pending(frame));
                                }
                                std::ops::ControlFlow::Continue(i) => i,
                            }
                        } else {
                            0
                        };
                        let (base_result, unchosen_result) =
                            Self::combine_die_results(logical, *mode, choice)?;
                        let distinct_count = self.record_die_batch(
                            roller,
                            *sides,
                            &rolls,
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            ctx.append,
                        )?;
                        let final_result_int = match bonus {
                            Some(expr) => {
                                let v = self.resolve_value_expr(entry.controller(), expr)?;
                                base_result.plus(&v)
                            }
                            None => base_result,
                        };
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Player(
                                roller,
                                "last_roll_result".to_owned(),
                            ),
                            crate::toolbox::StateTrackValue::Int(final_result_int.clone()),
                        );
                        for &raw_die in &rolls {
                            self.state_tracks.set(
                                crate::toolbox::StateTrackKey::Player(
                                    roller,
                                    format!("rolled_die_this_turn:{raw_die}"),
                                ),
                                crate::toolbox::StateTrackValue::Int(1.into()),
                            );
                        }
                        if let Some(final_val) = final_result_int.to_usize() {
                            self.state_tracks.set(
                                crate::toolbox::StateTrackKey::Player(
                                    roller,
                                    format!("rolled_die_this_turn:{final_val}"),
                                ),
                                crate::toolbox::StateTrackValue::Int(1.into()),
                            );
                        }
                        let activated_path =
                            self.payloads
                                .get(&entry.id())
                                .and_then(|payload| match payload {
                                    StackPayload::Instructions(p) => p.activated_ability.clone(),
                                    _ => None,
                                });
                        let ability_roll_key = match entry.kind() {
                            StackKind::ActivatedAbility { source } => {
                                Some((source.id(), activated_path))
                            }
                            StackKind::TriggeredAbility { source } => Some((source.id(), None)),
                            StackKind::CardSpell(obj) => Some((*obj, None)),
                            _ => None,
                        };
                        let matched_earlier_total = ability_roll_key.is_some_and(|key| {
                            let prev = self
                                .characteristics
                                .turn_ability_die_totals
                                .entry(key)
                                .or_default();
                            let seen = prev.contains(&final_result_int);
                            prev.push(final_result_int.clone());
                            seen
                        });
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Global(
                                "last_roll_matched_earlier_this_turn".to_owned(),
                            ),
                            crate::toolbox::StateTrackValue::Int(RulesInteger::from(i64::from(
                                matched_earlier_total,
                            ))),
                        );
                        self.characteristics.ext.last_die_roll_result = final_result_int
                            .to_usize()
                            .and_then(|v| u16::try_from(v).ok());
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results
                                .last_die_roll_history
                                .extend(rolls.iter().map(|&val| (sides.get(), val)));
                            cur.results.reset_die_roll_state();
                            cur.results.last_die_rolls.clear();
                            cur.results.last_die_roll = Some(final_result_int.clone());
                            cur.env.bind(
                                crate::toolbox::BindingId::DISTINCT_DIE_RESULTS,
                                crate::toolbox::ExecValue::Int(RulesInteger::from_usize(
                                    distinct_count,
                                )),
                            );
                            if let Some(other) = unchosen_result {
                                cur.results.last_action_count = Some(final_result_int.clone());
                                cur.env.bind(
                                    crate::toolbox::BindingId::UNCHOSEN_DIE_ROLL,
                                    crate::toolbox::ExecValue::Int(other),
                                );
                            }
                        }
                        if let Some(band) = bands.iter().find(|b| {
                            final_result_int >= RulesInteger::from(i64::from(b.min))
                                && final_result_int <= RulesInteger::from(i64::from(b.max))
                        }) && (!band.body.instructions.is_empty() || band.roll_again.is_some())
                        {
                            let mut spliced = band.body.instructions.clone();
                            if let Some(optional) = band.roll_again {
                                let repeat_roll = Instruction::MutatePlayer(spec.clone());
                                if optional {
                                    spliced.push(Instruction::PromptChoice(Box::new(
                                        crate::toolbox::PromptChoiceSpec {
                                            chooser: spec.players.clone(),
                                            domain: crate::toolbox::PromptDomain::Options {
                                                labels: vec![
                                                    "Roll again".to_owned(),
                                                    "Decline".to_owned(),
                                                ],
                                                min: 1,
                                                max: 1,
                                                allow_repeat: false,
                                                secret: false,
                                                exclude_used_on_source: false,
                                                dynamic_count: None,
                                            },
                                            category: crate::toolbox::ChoiceCategory::Generic,
                                            bind_to: crate::toolbox::BindingId(0),
                                            bind_unchosen: None,
                                            tag_partition: None,
                                            auto_resolve_trivial: false,
                                            option_branches: vec![
                                                ExecutableBody::new(
                                                    BodyTarget::None,
                                                    vec![repeat_roll],
                                                ),
                                                ExecutableBody::new(BodyTarget::None, Vec::new()),
                                            ],
                                        },
                                    )));
                                } else {
                                    for _ in 0..band.roll_again_times.max(1) {
                                        spliced.push(repeat_roll.clone());
                                    }
                                }
                            }
                            self.splice_replacing_current(entry.id(), index, &spliced)?;
                            return Ok(StepOutcome::Continue);
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::RollDieAndStore {
                            sides,
                            count,
                            target,
                        },
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let roller =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        if !cursor_snap.results.die_roll_ready {
                            let raw_n = self.resolve_value_expr(entry.controller(), count)?;
                            if !raw_n.is_positive() {
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_die_roll = Some(0.into());
                                    cur.results.last_die_rolls.clear();
                                    cur.results.reset_die_roll_state();
                                }
                                self.advance_instruction()?;
                                return Ok(StepOutcome::Continue);
                            }
                            self.suspend_for_random_resolution(roller)?;
                            return Ok(StepOutcome::Continue);
                        }
                        if let Some(outcome) = self.run_pending_die_roll_modifiers(
                            ctx,
                            entry,
                            index,
                            roller,
                            *sides,
                            &cursor_snap,
                        )? {
                            return Ok(outcome);
                        }
                        let rolls = cursor_snap.results.last_die_rolls.clone();
                        let targets = self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            target,
                            Some(&cursor_snap),
                        )?;
                        if !rolls.is_empty() {
                            let cause = EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            };
                            let before = self.rules_snapshot(None)?;
                            for &oid in &targets {
                                self.characteristics
                                    .store_die_results(oid, sides.get(), &rolls);
                            }
                            let mut occs: Vec<RulesOccurrence> = rolls
                                .iter()
                                .map(|&result| RulesOccurrence::DieRolled {
                                    player: roller,
                                    sides: sides.get(),
                                    result,
                                })
                                .collect();
                            occs.push(RulesOccurrence::KeywordActionPerformed {
                                player: roller,
                                action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                            });
                            self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(occs))?;
                        }
                        let total_stored: i64 = rolls
                            .iter()
                            .fold(0i64, |acc, &v| acc.saturating_add(i64::from(v)));
                        self.characteristics.ext.last_die_roll_result =
                            Some(u16::try_from(total_stored.max(0)).unwrap_or(u16::MAX));
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.reset_die_roll_state();
                            cur.results.last_die_roll = Some(total_stored.into());
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::RerollStoredResults { target },
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let roller =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        let targets = self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            target,
                            Some(&cursor_snap),
                        )?;
                        let Some(&target_id) = targets.first() else {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        };
                        let stored = self.characteristics.stored_die_results(target_id).to_vec();
                        if stored.is_empty() {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        let chosen_indices: Vec<u8> =
                            match cursor_snap.pending_prompt_reply.as_ref() {
                                Some(crate::toolbox::PromptChoiceReply::Options(indices)) => {
                                    indices.clone()
                                }
                                None => {
                                    let max = u8::try_from(stored.len()).unwrap_or(u8::MAX);
                                    let labels: Vec<String> = stored
                                        .iter()
                                        .take(usize::from(max))
                                        .enumerate()
                                        .map(|(i, &(sides, val))| {
                                            format!("Die #{} (d{} = {})", i + 1, sides, val)
                                        })
                                        .collect();
                                    let frame = crate::toolbox::PromptChoiceFrame {
                                        revision: self.revision,
                                        entry: entry.id(),
                                        instruction: index,
                                        chooser: roller,
                                        category: crate::toolbox::ChoiceCategory::Generic,
                                        domain: crate::toolbox::ResolvedPromptDomain::Options {
                                            labels,
                                            min: 0,
                                            max,
                                            allow_repeat: false,
                                        },
                                    };
                                    if let Some(cur) = self.resolution_cursor_mut() {
                                        cur.pending_prompt_frame = Some(frame.clone());
                                    }
                                    return Ok(StepOutcome::Pending(
                                        crate::effects::EffectDecision::PromptChoice(frame),
                                    ));
                                }
                                _ => return Err(EffectError::WrongResolutionFrame),
                            };
                        if chosen_indices.is_empty() {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.pending_prompt_reply = None;
                                cur.results.die_roll_ready = false;
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        if !cursor_snap.results.die_roll_ready {
                            self.suspend_for_random_resolution(roller)?;
                            return Ok(StepOutcome::Continue);
                        }
                        // CR 706.5 / 706.6: Apply pending die-roll modifiers when all rerolled
                        // stored dice share a single die size (the common uniform-die case such as
                        // Centaur of Attention's d6 pool; heterogeneous multi-size rerolls cannot
                        // share a single-sides modifier prompt).
                        let uniform_sides: Option<std::num::NonZeroU16> = {
                            let mut seen: Option<u16> = None;
                            let mut uniform = true;
                            for &idx_u8 in &chosen_indices {
                                if let Some(&(sides, _)) = stored.get(usize::from(idx_u8)) {
                                    match seen {
                                        None => seen = Some(sides),
                                        Some(prev) if prev == sides => {}
                                        Some(_) => {
                                            uniform = false;
                                            break;
                                        }
                                    }
                                }
                            }
                            if uniform {
                                seen.and_then(std::num::NonZeroU16::new)
                            } else {
                                None
                            }
                        };
                        if let Some(sides_nz) = uniform_sides
                            && let Some(outcome) = self.run_pending_die_roll_modifiers(
                                ctx,
                                entry,
                                index,
                                roller,
                                sides_nz,
                                &cursor_snap,
                            )?
                        {
                            return Ok(outcome);
                        }
                        let rolls = cursor_snap.results.last_die_rolls.clone();
                        let cause = EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        };
                        let before = self.rules_snapshot(None)?;
                        let mut occs = Vec::with_capacity(rolls.len() + 1);
                        for (idx_u8, new_val) in
                            chosen_indices.into_iter().zip(rolls.iter().copied())
                        {
                            let idx = usize::from(idx_u8);
                            if let Some(&(sides, _)) = stored.get(idx) {
                                self.characteristics
                                    .replace_stored_die_result(target_id, idx, new_val);
                                occs.push(RulesOccurrence::DieRolled {
                                    player: roller,
                                    sides,
                                    result: new_val,
                                });
                            }
                        }
                        if !occs.is_empty() {
                            occs.push(RulesOccurrence::KeywordActionPerformed {
                                player: roller,
                                action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                            });
                            self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(occs))?;
                        }
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.pending_prompt_reply = None;
                            cur.results.reset_die_roll_state();
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::BreakDieRollTies {
                            contenders,
                            sides,
                            highest,
                            bind_winner,
                        },
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        if cursor_snap.results.tiebreak_contenders.is_empty() {
                            let seats = self.eval_player_selector_at(
                                entry.controller(),
                                Some(entry),
                                contenders,
                                Some(&cursor_snap),
                            )?;
                            let mut initial: Vec<(SeatId, RulesInteger)> = Vec::new();
                            for seat in seats {
                                let key = crate::toolbox::StateTrackKey::Player(
                                    seat,
                                    "last_roll_result".to_owned(),
                                );
                                if let Some(crate::toolbox::StateTrackValue::Int(val)) =
                                    self.state_tracks.get(&key)
                                {
                                    initial.push((seat, val.clone()));
                                }
                            }
                            let tied: Vec<SeatId> = if let Some(ext) = if *highest {
                                initial.iter().map(|(_, v)| v).max().cloned()
                            } else {
                                initial.iter().map(|(_, v)| v).min().cloned()
                            } {
                                initial
                                    .into_iter()
                                    .filter(|(_, v)| *v == ext)
                                    .map(|(s, _)| s)
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            if tied.len() <= 1 {
                                if let Some(slot) = *bind_winner
                                    && let Some(cur) = self.resolution_cursor_mut()
                                {
                                    cur.env.bind(slot, crate::toolbox::ExecValue::Players(tied));
                                }
                                self.advance_instruction()?;
                                return Ok(StepOutcome::Continue);
                            }
                            let first_roller = tied[0];
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.tiebreak_contenders = tied;
                                cur.results.tiebreak_round_results.clear();
                                cur.results.reset_die_roll_state();
                            }
                            self.suspend_for_random_resolution(first_roller)?;
                            return Ok(StepOutcome::Continue);
                        }
                        let next_idx = cursor_snap.results.tiebreak_round_results.len();
                        let roller = cursor_snap
                            .results
                            .tiebreak_contenders
                            .get(next_idx)
                            .copied()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        if !cursor_snap.results.die_roll_ready {
                            self.suspend_for_random_resolution(roller)?;
                            return Ok(StepOutcome::Continue);
                        }
                        if let Some(outcome) = self.run_pending_die_roll_modifiers(
                            ctx,
                            entry,
                            index,
                            roller,
                            *sides,
                            &cursor_snap,
                        )? {
                            return Ok(outcome);
                        }
                        let rolls = cursor_snap.results.last_die_rolls.clone();
                        let kept = rolls.iter().copied().max().unwrap_or(1);
                        if !rolls.is_empty() {
                            let cause = EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            };
                            let before = self.rules_snapshot(None)?;
                            let mut occs: Vec<RulesOccurrence> = rolls
                                .iter()
                                .map(|&result| RulesOccurrence::DieRolled {
                                    player: roller,
                                    sides: sides.get(),
                                    result,
                                })
                                .collect();
                            occs.push(RulesOccurrence::KeywordActionPerformed {
                                player: roller,
                                action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                            });
                            self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(occs))?;
                        }
                        self.state_tracks.set(
                            crate::toolbox::StateTrackKey::Player(
                                roller,
                                "last_roll_result".to_owned(),
                            ),
                            crate::toolbox::StateTrackValue::Int(RulesInteger::from(i64::from(
                                kept,
                            ))),
                        );
                        let mut next_roller_to_suspend: Option<SeatId> = None;
                        let mut finished_winner: Option<Vec<SeatId>> = None;
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results
                                .last_die_roll_history
                                .extend(rolls.iter().map(|&val| (sides.get(), val)));
                            cur.results.reset_die_roll_state();
                            cur.results.last_die_rolls.clear();
                            cur.results.tiebreak_round_results.push((roller, kept));
                            if cur.results.tiebreak_round_results.len()
                                < cur.results.tiebreak_contenders.len()
                            {
                                next_roller_to_suspend = cur
                                    .results
                                    .tiebreak_contenders
                                    .get(cur.results.tiebreak_round_results.len())
                                    .copied();
                            } else {
                                let round_results =
                                    std::mem::take(&mut cur.results.tiebreak_round_results);
                                let next_tied: Vec<SeatId> = if let Some(ext) = if *highest {
                                    round_results.iter().map(|&(_, v)| v).max()
                                } else {
                                    round_results.iter().map(|&(_, v)| v).min()
                                } {
                                    round_results
                                        .into_iter()
                                        .filter(|&(_, v)| v == ext)
                                        .map(|(s, _)| s)
                                        .collect()
                                } else {
                                    Vec::new()
                                };
                                if next_tied.len() <= 1 {
                                    cur.results.tiebreak_contenders.clear();
                                    finished_winner = Some(next_tied);
                                } else {
                                    next_roller_to_suspend = Some(next_tied[0]);
                                    cur.results.tiebreak_contenders = next_tied;
                                }
                            }
                        }
                        if let Some(winners) = finished_winner {
                            if let Some(slot) = *bind_winner
                                && let Some(cur) = self.resolution_cursor_mut()
                            {
                                cur.env
                                    .bind(slot, crate::toolbox::ExecValue::Players(winners));
                            }
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        if let Some(next_roller) = next_roller_to_suspend {
                            self.suspend_for_random_resolution(next_roller)?;
                        }
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::PutRandomMissingCounter { subject, kinds },
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let objects = self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            subject,
                            Some(&cursor_snap),
                        )?;
                        if !cursor_snap.results.random_counter_ready {
                            let has_eligible = objects.first().is_some_and(|&obj| {
                                kinds
                                    .iter()
                                    .any(|&k| !self.counters_of_kind(obj, k).is_positive())
                            });
                            if !has_eligible {
                                self.advance_instruction()?;
                                return Ok(StepOutcome::Continue);
                            }
                            self.suspend_for_random_resolution(entry.controller())?;
                            return Ok(StepOutcome::Continue);
                        }
                        let chosen_kind = self.resolution_cursor_mut().and_then(|cur| {
                            cur.results.random_counter_ready = false;
                            cur.results.random_counter_kind.take()
                        });
                        if let Some(kind) = chosen_kind
                            && !objects.is_empty()
                        {
                            let put_op = Instruction::MutateObject(Box::new(
                                crate::toolbox::MutateObjectSpec::all(
                                    (**subject).clone(),
                                    crate::toolbox::ObjectMutation::Counters(
                                        crate::toolbox::CounterOp::Add {
                                            kind,
                                            amount: ValueExpr::literal(1),
                                        },
                                    ),
                                ),
                            ));
                            self.splice_replacing_current(entry.id(), index, &[put_op])?;
                            return Ok(StepOutcome::Continue);
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::FlipCoins {
                            mode,
                            win_body,
                            lose_body,
                            lose_destination,
                        },
                    ) => {
                        let cursor_snap = self
                            .resolution_cursor()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .clone();
                        let flipper =
                            self.resolving_player_identity_at(player, Some(&cursor_snap))?;
                        let won =
                            match self.finish_coin_batch(ctx, entry.id(), index, flipper, mode)? {
                                std::ops::ControlFlow::Break(step) => return Ok(step),
                                std::ops::ControlFlow::Continue(won) => won,
                            };
                        if !won && let Some(dest) = *lose_destination {
                            self.set_instruction(dest)?;
                            return Ok(StepOutcome::Continue);
                        }
                        let chosen_body = if won {
                            win_body.as_deref()
                        } else {
                            lose_body.as_deref()
                        };
                        if let Some(body) = chosen_body
                            && !body.instructions.is_empty()
                        {
                            self.splice_replacing_current(entry.id(), index, &body.instructions)?;
                            return Ok(StepOutcome::Continue);
                        }
                        self.advance_instruction()?;
                        Ok(StepOutcome::Continue)
                    }
                    _ => Ok(StepOutcome::Next(Instruction::MutatePlayer(spec))),
                }
            }
            Instruction::StackOp(spec) => match &spec.op {
                crate::toolbox::StackOpKind::Discover { player, value } => {
                    let controller = entry.controller();
                    let Some(discoverer) = self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            player,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                    else {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    };
                    let has_state = self
                        .resolution_cursor()
                        .is_some_and(|c| c.results.discover_state.is_some());
                    if !has_state {
                        let limit = self.resolve_value_expr(controller, value)?;
                        let mut exiled = Vec::new();
                        let mut candidate = None;
                        while let Some(&top) = self.window.cards().library(discoverer).first() {
                            let before = self.rules_snapshot(None)?;
                            let (window, exit) = self.window.resolution_move_with_exit(
                                self.window.revision(),
                                top,
                                ObjectDestination::Exile,
                            )?;
                            let crate::stack_window::StackExit::Object(movement) = exit else {
                                return Err(EffectError::InconsistentProgram);
                            };
                            self.window = window;
                            let object = movement.after.id();
                            let program = self
                                .copiable_program(object)
                                .ok_or(EffectError::InconsistentProgram)?;
                            let eligible =
                                !program.has_type(CardType::Land) && program.mana_value() <= limit;
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |prev, now, controllers| {
                                    Ok(vec![occurrence_flow::zone_occurrence_at(
                                        prev,
                                        now,
                                        &movement,
                                        ZoneReason::CascadeExile,
                                        controllers,
                                    )?])
                                },
                            )?;
                            exiled.push(object);
                            if eligible {
                                candidate = Some(object);
                                break;
                            }
                        }
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.discover_state = Some(DiscoverState {
                                candidate,
                                exiled,
                                awaiting_random_bottom: false,
                                bottom_order: None,
                            });
                        }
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
                                Ok(vec![crate::occurrence::RulesOccurrence::Discovered {
                                    player: discoverer,
                                    value: limit.clone(),
                                }])
                            },
                        )?;
                        return Ok(StepOutcome::Continue);
                    }
                    let candidate = self
                        .resolution_cursor()
                        .and_then(|c| c.results.discover_state.as_ref())
                        .and_then(|d| d.candidate);
                    if let Some(card_id) = candidate {
                        let can_cast = if discoverer == controller {
                            self.exiled_cast_offer(&Instruction::StackOp(Box::new(
                                crate::toolbox::StackOpSpec::cast_found_spell(card_id),
                            )))?
                            .is_some()
                        } else {
                            self.copiable_program(card_id)
                                .is_some_and(|p| !p.has_type(CardType::Land))
                        };
                        if !can_cast {
                            let _ = self.move_objects_to_subject_destination(
                                entry,
                                index,
                                discoverer,
                                &[card_id],
                                SubjectDestination::Hand,
                                ctx.append,
                            )?;
                            if let Some(d) = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.results.discover_state.as_mut())
                            {
                                d.candidate = None;
                            }
                            return Ok(StepOutcome::Continue);
                        }
                        let chosen = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.chosen_option_index.take());
                        let Some(idx) = chosen else {
                            let labels = vec![
                                "Cast without paying its mana cost".to_owned(),
                                "Put into your hand".to_owned(),
                            ];
                            return Ok(StepOutcome::Pending(self.option_frame(
                                entry.id(),
                                index,
                                discoverer,
                                labels,
                            )?));
                        };
                        if let Some(d) = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.results.discover_state.as_mut())
                        {
                            d.candidate = None;
                        }
                        if idx == 0 {
                            let cast_ins = if discoverer == controller {
                                Instruction::StackOp(Box::new(
                                    crate::toolbox::StackOpSpec::cast_found_spell(card_id),
                                ))
                            } else {
                                Instruction::StackOp(Box::new(
                                    crate::toolbox::StackOpSpec::immediate_cast(
                                        crate::toolbox::ImmediateCastSpec {
                                            query: crate::toolbox::ObjectQuery::Fixed(vec![
                                                card_id,
                                            ]),
                                            caster: player.clone(),
                                            optional: false,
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
                                    ),
                                ))
                            };
                            self.splice_before_current(entry.id(), index, &[cast_ins])?;
                        } else {
                            let _ = self.move_objects_to_subject_destination(
                                entry,
                                index,
                                discoverer,
                                &[card_id],
                                SubjectDestination::Hand,
                                ctx.append,
                            )?;
                        }
                        return Ok(StepOutcome::Continue);
                    }
                    let ready_order = self
                        .resolution_cursor_mut()
                        .and_then(|c| c.results.discover_state.as_mut())
                        .and_then(|d| d.bottom_order.take());
                    let remaining: Vec<ObjectId> = if let Some(order) = ready_order {
                        order
                    } else {
                        let rem: Vec<ObjectId> = self
                            .resolution_cursor()
                            .and_then(|c| c.results.discover_state.as_ref())
                            .map(|d| {
                                d.exiled
                                    .iter()
                                    .copied()
                                    .filter(|id| {
                                        self.window
                                            .cards()
                                            .get(*id)
                                            .is_some_and(|o| o.zone() == ObjectZone::Exile)
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if rem.len() > 1 {
                            if let Some(d) = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.results.discover_state.as_mut())
                            {
                                d.awaiting_random_bottom = true;
                            }
                            self.suspend_for_random_resolution(discoverer)?;
                            return Ok(StepOutcome::Continue);
                        }
                        rem
                    };
                    if !remaining.is_empty() {
                        let _ = self.move_objects_to_subject_destination(
                            entry,
                            index,
                            discoverer,
                            &remaining,
                            SubjectDestination::Library(LibraryPlacement::Bottom),
                            ctx.append,
                        )?;
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.discover_state = None;
                    }
                    self.advance_instruction()?;
                    Ok(StepOutcome::Continue)
                }
                _ => Ok(StepOutcome::Next(Instruction::StackOp(spec))),
            },
            other => Ok(StepOutcome::Next(other)),
        }
    }

    pub(super) fn logical_rolls(
        rolls: &[u16],
        sum_extra: usize,
    ) -> Result<Vec<RulesInteger>, EffectError> {
        let mut logical = rolls
            .iter()
            .copied()
            .map(|roll| RulesInteger::from(i64::from(roll)))
            .collect::<Vec<_>>();
        if sum_extra > 0 {
            if sum_extra >= logical.len() {
                return Err(EffectError::InconsistentProgram);
            }
            let total = logical
                .drain(..=sum_extra)
                .fold(RulesInteger::from(0), |a, v| a.plus(&v));
            logical.insert(0, total);
        }
        Ok(logical)
    }
    pub(super) fn combine_die_results(
        mut rolls: Vec<RulesInteger>,
        mode: DieRollMode,
        choice: usize,
    ) -> Result<(RulesInteger, Option<RulesInteger>), EffectError> {
        let mut unchosen = None;
        let value = match mode {
            DieRollMode::Sum => rolls
                .into_iter()
                .fold(RulesInteger::from(0), |a, v| a.plus(&v)),
            DieRollMode::KeepHighest => rolls.into_iter().max().unwrap_or_else(|| 0.into()),
            DieRollMode::IgnoreLowest => {
                rolls.sort_unstable();
                rolls
                    .into_iter()
                    .skip(1)
                    .fold(RulesInteger::from(0), |a, v| a.plus(&v))
            }
            DieRollMode::ChooseOne => {
                if choice >= rolls.len() {
                    return Err(EffectError::IllegalTarget);
                }
                let chosen = rolls.remove(choice);
                unchosen = rolls.into_iter().next();
                chosen
            }
        };
        Ok((value, unchosen))
    }
    /// The option wire indexes a page with a byte. Narrow a range of original
    /// die positions until every die on the current page can be addressed.
    pub(super) fn die_choice_page(
        range: std::ops::Range<usize>,
        label: &str,
        values: &[String],
    ) -> Vec<String> {
        let stride = range.len().div_ceil(usize::from(u8::MAX));
        let end = range.end;
        range
            .step_by(stride)
            .map(|i| {
                if stride > 1 {
                    format!("Dice {}–{}", i + 1, end.min(i + stride))
                } else if label.is_empty() {
                    values[i].clone()
                } else {
                    format!("{label} {}", values[i])
                }
            })
            .collect()
    }
    pub(super) fn narrow_die_choice(
        range: std::ops::Range<usize>,
        index: u8,
    ) -> Result<std::ops::ControlFlow<usize, std::ops::Range<usize>>, EffectError> {
        let stride = range.len().div_ceil(usize::from(u8::MAX));
        let begin = range.start + stride * usize::from(index);
        if begin >= range.end {
            return Err(EffectError::IllegalTarget);
        }
        if stride == 1 {
            Ok(std::ops::ControlFlow::Break(begin))
        } else {
            Ok(std::ops::ControlFlow::Continue(
                begin..range.end.min(begin + stride),
            ))
        }
    }
    fn choose_resolving_die(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        roller: SeatId,
        label: &str,
        values: &[String],
    ) -> Result<std::ops::ControlFlow<EffectDecision, usize>, EffectError> {
        let cursor = self
            .resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let mut range = cursor
            .results
            .die_choice_range
            .take()
            .unwrap_or(0..values.len());
        if let Some(chosen) = cursor.chosen_option_index.take() {
            range = match Self::narrow_die_choice(range, chosen)? {
                std::ops::ControlFlow::Break(index) => {
                    return Ok(std::ops::ControlFlow::Continue(index));
                }
                std::ops::ControlFlow::Continue(next) => next,
            }
        }
        let labels = Self::die_choice_page(range.clone(), label, values);
        cursor.results.die_choice_range = Some(range);
        Ok(std::ops::ControlFlow::Break(self.option_frame(
            entry,
            instruction,
            roller,
            labels,
        )?))
    }
    fn finish_coin_batch(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: StackEntryId,
        instruction: usize,
        player: SeatId,
        mode: &crate::program::CoinFlipMode,
    ) -> Result<std::ops::ControlFlow<StepOutcome, bool>, EffectError> {
        use crate::program::CoinFlipMode;
        use std::ops::ControlFlow;
        let cur = self
            .resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let Some(mut batch) = cur.results.pending_flips.take() else {
            self.suspend_for_random_resolution(player)?;
            return Ok(ControlFlow::Break(StepOutcome::Continue));
        };
        if let Some(index) = cur.chosen_option_index.take() {
            let i = batch
                .pending
                .pop_front()
                .ok_or(EffectError::WrongResolutionFrame)?;
            batch.kept[i] = match index {
                0 => true,
                1 => false,
                _ => return Err(EffectError::IllegalTarget),
            };
        }
        if let Some(&i) = batch.pending.front() {
            let suffix = if batch.kept.len() > 1 {
                format!(" · flip {}", i + 1)
            } else {
                String::new()
            };
            cur.results.pending_flips = Some(batch);
            let frame = self.option_frame(
                entry,
                instruction,
                player,
                vec![format!("Keep win{suffix}"), format!("Keep loss{suffix}")],
            )?;
            return Ok(ControlFlow::Break(StepOutcome::Pending(frame)));
        }
        let last = batch.kept.last().copied();
        if matches!(mode, CoinFlipMode::UntilLose) && last == Some(true) {
            cur.results.pending_flips = Some(batch);
            self.suspend_for_random_resolution(player)?;
            return Ok(ControlFlow::Break(StepOutcome::Continue));
        }
        let wins = batch.kept.iter().filter(|&&won| won).count();
        let losses = batch.kept.len() - wins;
        let accumulate = matches!(mode, CoinFlipMode::AccumulateSingle);
        let add = |previous: Option<RulesInteger>, count| {
            let n = RulesInteger::from_usize(count);
            if accumulate {
                previous.unwrap_or_else(|| 0.into()).plus(&n)
            } else {
                n
            }
        };
        let won = wins > 0;
        cur.results.last_coin_flips_won = Some(add(cur.results.last_coin_flips_won.take(), wins));
        cur.results.last_coin_flips_lost =
            Some(add(cur.results.last_coin_flips_lost.take(), losses));
        cur.results.last_coin_flip_won = Some(won);
        if let Some(outcome) = last {
            cur.results.last_coin_flip_by_player.insert(player, outcome);
            let mut occur = batch
                .kept
                .iter()
                .map(|&won| RulesOccurrence::CoinFlipped { player, won })
                .collect::<Vec<_>>();
            occur.push(RulesOccurrence::KeywordActionPerformed {
                player,
                action: PlayerTriggerAction::FlippedOneOrMoreCoins,
            });
            let before = self.rules_snapshot(None)?;
            self.characteristics.record_coin_flip_results(batch.kept);
            self.emit_from(
                EventCause::Instruction { entry, instruction },
                &before,
                None,
                ctx.append,
                |_, _, _| Ok(occur),
            )?;
        }
        Ok(ControlFlow::Continue(won))
    }
    pub(super) fn die_occurrences(
        roller: SeatId,
        sides: std::num::NonZeroU16,
        rolls: &[u16],
    ) -> Vec<RulesOccurrence> {
        if rolls.is_empty() {
            return Vec::new();
        }
        let mut occs: Vec<RulesOccurrence> = rolls
            .iter()
            .map(|&result| RulesOccurrence::DieRolled {
                player: roller,
                sides: sides.get(),
                result,
            })
            .collect();
        {
            occs.push(RulesOccurrence::KeywordActionPerformed {
                player: roller,
                action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
            });
        }
        occs
    }
    pub(super) fn record_die_batch(
        &mut self,
        roller: SeatId,
        sides: std::num::NonZeroU16,
        rolls: &[u16],
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<usize, EffectError> {
        if !rolls.is_empty() {
            let before = self.rules_snapshot(None)?;
            let occs = Self::die_occurrences(roller, sides, rolls);
            self.emit_from(cause, &before, None, append, |_, _, _| Ok(occs))?;
        }
        Ok(self.record_die_tracks(roller, rolls))
    }
    pub(super) fn record_die_tracks(&mut self, roller: SeatId, rolls: &[u16]) -> usize {
        let even_cnt = rolls.iter().filter(|&&v| v % 2 == 0).count();
        let odd_cnt = rolls.len().saturating_sub(even_cnt);
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Global("last_roll_even_count".to_owned()),
            crate::toolbox::StateTrackValue::Int(RulesInteger::from_usize(even_cnt)),
        );
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Global("last_roll_odd_count".to_owned()),
            crate::toolbox::StateTrackValue::Int(RulesInteger::from_usize(odd_cnt)),
        );
        for v in 1u16..=20 {
            let cnt = rolls.iter().filter(|&&r| r == v).count();
            self.state_tracks.set(
                crate::toolbox::StateTrackKey::Global(format!("last_roll_value_{v}")),
                crate::toolbox::StateTrackValue::Int(RulesInteger::from_usize(cnt)),
            );
        }
        let distinct_count = rolls.iter().copied().collect::<BTreeSet<u16>>().len();
        let mut face_counts: BTreeMap<u16, usize> = BTreeMap::new();
        for &r in rolls {
            *face_counts.entry(r).or_insert(0) += 1;
        }
        let doubles_face_value = face_counts
            .iter()
            .filter(|&(_, &cnt)| cnt >= 2)
            .map(|(&face, _)| face)
            .max()
            .unwrap_or(0);
        let rolled_doubles = i64::from(rolls.len() >= 2 && distinct_count < rolls.len());
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Global("last_roll_doubles".to_owned()),
            crate::toolbox::StateTrackValue::Int(RulesInteger::from(rolled_doubles)),
        );
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Player(roller, "last_roll_doubles".to_owned()),
            crate::toolbox::StateTrackValue::Int(RulesInteger::from(rolled_doubles)),
        );
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Global("last_roll_doubles_value".to_owned()),
            crate::toolbox::StateTrackValue::Int(RulesInteger::from(i64::from(doubles_face_value))),
        );
        for (idx, &r) in rolls.iter().enumerate() {
            self.state_tracks.set(
                crate::toolbox::StateTrackKey::Global(format!("last_roll_index_{}", idx + 1)),
                crate::toolbox::StateTrackValue::Int(RulesInteger::from(i64::from(r))),
            );
        }
        distinct_count
    }

    /// CR 706.5 / 706.6: Process pending die-roll ignore choices, after-roll result modifiers,
    /// and base-stat exchanges shared by RandomEventOp::RollDie and RollToVisitAttractions.
    fn run_pending_die_roll_modifiers(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        roller: SeatId,
        sides: std::num::NonZeroU16,
        cursor_snap: &ResolutionCursor,
    ) -> Result<Option<StepOutcome>, EffectError> {
        if cursor_snap.results.die_roll_ignore_chosen > 0
            && cursor_snap.results.last_die_rolls.len() > 1
        {
            let labels = cursor_snap
                .results
                .last_die_rolls
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>();
            let drop_idx =
                match self.choose_resolving_die(entry.id(), index, roller, "Ignore", &labels)? {
                    std::ops::ControlFlow::Break(frame) => {
                        return Ok(Some(StepOutcome::Pending(frame)));
                    }
                    std::ops::ControlFlow::Continue(i) => i,
                };
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_die_rolls.remove(drop_idx);
                cur.results.die_roll_ignore_chosen =
                    cur.results.die_roll_ignore_chosen.saturating_sub(1);
            }
            return Ok(Some(StepOutcome::Continue));
        }
        // CR 706.5: Offer optional/mandatory value-triggered single-die rerolls
        // (e.g. Clam-I-Am: "If you roll a 3 on a six-sided die, you may reroll that die.")
        // before finalizing results or emitting DieRolled triggers.
        if !cursor_snap.results.last_die_rolls.is_empty() {
            let evaluated = self.evaluated_characteristics()?;
            let rerolls = self.collect_die_roll_result_rerolls(&evaluated, roller, sides.get());
            let mut next_reroll = None;
            'find_reroll: for (ability_id, src_id, reroller_seat, trigger_val, optional) in rerolls
            {
                for (die_idx, &val) in cursor_snap.results.last_die_rolls.iter().enumerate() {
                    if val == u16::from(trigger_val)
                        && !cursor_snap
                            .results
                            .die_roll_reroll_done
                            .contains(&(ability_id, src_id, die_idx))
                    {
                        next_reroll =
                            Some((ability_id, src_id, reroller_seat, die_idx, val, optional));
                        break 'find_reroll;
                    }
                }
            }
            if let Some((ability_id, src_id, reroller_seat, die_idx, cur_val, optional)) =
                next_reroll
            {
                let do_reroll = if optional {
                    let chosen = self
                        .resolution_cursor_mut()
                        .and_then(|c| c.chosen_option_index.take());
                    let Some(choice) = chosen else {
                        let labels = vec![format!("Keep {cur_val}"), format!("Reroll {cur_val}")];
                        return Ok(Some(StepOutcome::Pending(self.option_frame(
                            entry.id(),
                            index,
                            reroller_seat,
                            labels,
                        )?)));
                    };
                    choice == 1
                } else {
                    true
                };
                if do_reroll {
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.die_roll_reroll_index = Some(die_idx);
                        cur.results.die_roll_ready = false;
                    }
                    self.suspend_for_random_resolution(roller)?;
                } else if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results
                        .die_roll_reroll_done
                        .push((ability_id, src_id, die_idx));
                }
                return Ok(Some(StepOutcome::Continue));
            }
        }
        // CR 706.5: Offer optional after-die-roll result modifiers
        // (e.g. Xenosquirrels, Night Shift of the Living Dead) before
        // finalizing results or emitting DieRolled triggers.
        {
            let evaluated = self.evaluated_characteristics()?;
            let modifiers = self.collect_die_roll_result_modifiers(&evaluated, roller);
            let mut next_mod = None;
            'find_mod: for (src_id, mod_cost, delta, once_each_turn, reroll) in modifiers {
                if once_each_turn
                    && self
                        .state_tracks
                        .int_or_zero(&crate::toolbox::StateTrackKey::Object(
                            src_id,
                            "die_roll_mod_turn".to_owned(),
                        ))
                        == RulesInteger::from(self.current_turn_number as i64)
                {
                    continue;
                }
                let can_pay = match &mod_cost {
                    crate::characteristics::DieRollModifyCost::PayLife(amt) => {
                        let req = RulesInteger::from(i64::from(*amt));
                        self.life.get(roller).is_some_and(|l| *l >= req)
                            && !self
                                .life_total_cant_change_players(&evaluated)
                                .contains(&roller)
                            && !self.life_loss_prohibitions().contains(&roller)
                    }
                    crate::characteristics::DieRollModifyCost::RemoveCounterFromSource {
                        kind,
                        count: cnt,
                    } => {
                        self.counters_of_kind(src_id, *kind) >= RulesInteger::from(i64::from(*cnt))
                    }
                    crate::characteristics::DieRollModifyCost::PayMana(mc) => {
                        let spend_policy = self.general_mana_spend_policy(roller);
                        self.auto_pay_mana_with_policy(mc, &spend_policy, roller, &BTreeMap::new())
                            .is_ok()
                    }
                };
                if !can_pay {
                    continue;
                }
                let indices = if reroll {
                    0..usize::from(!cursor_snap.results.last_die_rolls.is_empty())
                } else {
                    0..cursor_snap.results.last_die_rolls.len()
                };
                for die_idx in indices {
                    if !cursor_snap
                        .results
                        .die_roll_mod_done
                        .contains(&(src_id, die_idx))
                    {
                        next_mod = Some((src_id, die_idx, mod_cost, delta, once_each_turn, reroll));
                        break 'find_mod;
                    }
                }
            }
            if let Some((src_id, die_idx, mod_cost, delta, once_each_turn, reroll)) = next_mod {
                let cur_val = cursor_snap.results.last_die_rolls[die_idx];
                let chosen = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.chosen_option_index.take());
                let Some(choice) = chosen else {
                    let labels = if reroll {
                        vec![format!("Keep {cur_val}"), "Pay cost and reroll".to_owned()]
                    } else {
                        let inc_val = cur_val.saturating_add(u16::from(delta));
                        let mut ls =
                            vec![format!("Keep {cur_val}"), format!("Increase to {inc_val}")];
                        if cur_val > 0 {
                            let dec_val = cur_val.saturating_sub(u16::from(delta));
                            ls.push(format!("Decrease to {dec_val}"));
                        }
                        ls
                    };
                    return Ok(Some(StepOutcome::Pending(self.option_frame(
                        entry.id(),
                        index,
                        roller,
                        labels,
                    )?)));
                };
                match choice {
                    0 => {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.die_roll_mod_done.push((src_id, die_idx));
                        }
                    }
                    1 | 2 if !reroll || choice == 1 => {
                        let cause = EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        };
                        match mod_cost {
                                            crate::characteristics::DieRollModifyCost::PayLife(
                                                amt,
                                            ) => {
                                                self.pay_life_at_cut(
                                                    roller,
                                                    RulesInteger::from(i64::from(amt)),
                                                    cause,
                                                    None,
                                                    ctx.append,
                                                )?;
                                            }
                                            crate::characteristics::DieRollModifyCost::RemoveCounterFromSource {
                                                kind,
                                                count: cnt,
                                            } => {
                                                let amt = ValueExpr::literal(
                                                    RulesInteger::from(i64::from(cnt)),
                                                );
                                                self.remove_counters_from_objects(
                                                    entry,
                                                    index,
                                                    &[src_id],
                                                    Some(kind),
                                                    Some(&amt),
                                                    ctx.append,
                                                )?;
                                            }
                                            crate::characteristics::DieRollModifyCost::PayMana(
                                                mc,
                                            ) => {
                                                let spend_policy =
                                                    self.general_mana_spend_policy(roller);
                                                let spend = self.auto_pay_mana_with_policy(
                                                    &mc,
                                                    &spend_policy,
                                                    roller,
                                                    &BTreeMap::new(),
                                                )?;
                                                let receipt = crate::mana::ManaPaymentRecord {
                                                    from_lots: Default::default(),
                                                    source: entry.id(),
                                                    payer: roller,
                                                    cost: mc,
                                                    spend,
                                                    restricted_mana: Vec::new(),
                                                };
                                                self.debit_mana_at_cut(
                                                    &receipt,
                                                    false,
                                                    None,
                                                    ctx.append,
                                                )?;
                                            }
                                        }
                        if once_each_turn {
                            self.state_tracks.set(
                                crate::toolbox::StateTrackKey::Object(
                                    src_id,
                                    "die_roll_mod_turn".to_owned(),
                                ),
                                crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                    self.current_turn_number as i64,
                                )),
                            );
                        }
                        if reroll {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.die_roll_ready = false;
                                cur.results.last_die_rolls.clear();
                                cur.results.die_roll_mod_done.clear();
                            }
                            self.suspend_for_random_resolution(roller)?;
                            return Ok(Some(StepOutcome::Continue));
                        }
                        let updated = if choice == 1 {
                            cur_val.saturating_add(u16::from(delta))
                        } else {
                            cur_val.saturating_sub(u16::from(delta))
                        };
                        if let Some(cur) = self.resolution_cursor_mut() {
                            if let Some(slot) = cur.results.last_die_rolls.get_mut(die_idx) {
                                *slot = updated;
                            }
                            if once_each_turn {
                                cur.results.die_roll_mod_done.push((src_id, die_idx));
                            }
                        }
                    }
                    _ => {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.die_roll_mod_done.push((src_id, die_idx));
                        }
                    }
                }
                return Ok(Some(StepOutcome::Continue));
            }
        }
        // CR 706.6 / 613.4b: Offer optional after-die-roll base-stat exchanges
        // (e.g. Vedalken Squirrel-Whacker) before finalizing results or emitting
        // DieRolled triggers.
        if !cursor_snap.results.last_die_rolls.is_empty() {
            let evaluated = self.evaluated_characteristics()?;
            let exchanges =
                self.collect_die_roll_base_stat_exchanges(&evaluated, roller, sides.get());
            let mut next_exchange = None;
            for src_id in exchanges {
                if cursor_snap
                    .results
                    .die_roll_mod_done
                    .contains(&(src_id, usize::MAX))
                {
                    continue;
                }
                if let Some(src_obj) = evaluated.objects.get(&src_id)
                    && src_obj.zone == ObjectZone::Battlefield
                    && let Some(pt) = src_obj.power_toughness.as_ref()
                {
                    next_exchange =
                        Some((src_id, pt.base.power.clone(), pt.base.toughness.clone()));
                    break;
                }
            }
            if let Some((src_id, base_power, base_toughness)) = next_exchange {
                let chosen = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.chosen_option_index.take());
                let Some(choice) = chosen else {
                    let mut labels = vec!["Keep rolled results".to_owned()];
                    for (die_idx, &die_val) in cursor_snap.results.last_die_rolls.iter().enumerate()
                    {
                        labels.push(format!(
                            "Exchange die #{} ({die_val}) with base power ({})",
                            die_idx + 1,
                            base_power.to_usize().unwrap_or(0)
                        ));
                        labels.push(format!(
                            "Exchange die #{} ({die_val}) with base toughness ({})",
                            die_idx + 1,
                            base_toughness.to_usize().unwrap_or(0)
                        ));
                    }
                    return Ok(Some(StepOutcome::Pending(self.option_frame(
                        entry.id(),
                        index,
                        roller,
                        labels,
                    )?)));
                };
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.die_roll_mod_done.push((src_id, usize::MAX));
                }
                if choice > 0 {
                    let slot = usize::from(choice - 1);
                    let die_idx = slot / 2;
                    let is_power = slot % 2 == 0;
                    if let Some(&old_die) = cursor_snap.results.last_die_rolls.get(die_idx) {
                        let old_base = if is_power {
                            &base_power
                        } else {
                            &base_toughness
                        };
                        let new_die = old_base
                            .to_usize()
                            .map_or(0, |v| u16::try_from(v).unwrap_or(u16::MAX));
                        if let Some(cur) = self.resolution_cursor_mut()
                            && let Some(slot_mut) = cur.results.last_die_rolls.get_mut(die_idx)
                        {
                            *slot_mut = new_die;
                        }
                        let new_stat = RulesInteger::from(i64::from(old_die));
                        let part = if is_power {
                            crate::characteristics::ResolvedPart::SetPower(new_stat)
                        } else {
                            crate::characteristics::ResolvedPart::SetToughness(new_stat)
                        };
                        self.modify_objects_for_duration(
                            entry,
                            index,
                            [src_id].into(),
                            crate::characteristics::ResolvedParts(vec![part]),
                            crate::characteristics::ResolvedDuration::NoStatedDuration,
                            ctx.append,
                        )?;
                    }
                }
                return Ok(Some(StepOutcome::Continue));
            }
        }
        Ok(None)
    }

    fn execute_unlock_door_resolved(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        obj_opt: Option<ObjectId>,
        door: Option<crate::program::SplitHalf>,
        allow_lock: bool,
    ) -> Result<StepOutcome, EffectError> {
        let Some(obj_id) = obj_opt.filter(|id| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
        }) else {
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_action_succeeded = false;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };
        let current = self
            .characteristics
            .unlocked_doors
            .get(&obj_id)
            .copied()
            .unwrap_or_default();
        let action: Option<(SplitHalf, bool)> = if let Some(half) = door {
            let is_open = current.is_unlocked(half);
            if !is_open {
                Some((half, true))
            } else if allow_lock {
                Some((half, false))
            } else {
                None
            }
        } else {
            let mut choices: Vec<(SplitHalf, bool, String)> = Vec::new();
            if !current.left {
                choices.push((SplitHalf::Left, true, "Unlock left door".to_owned()));
            } else if allow_lock {
                choices.push((SplitHalf::Left, false, "Lock left door".to_owned()));
            }
            if !current.right {
                choices.push((SplitHalf::Right, true, "Unlock right door".to_owned()));
            } else if allow_lock {
                choices.push((SplitHalf::Right, false, "Lock right door".to_owned()));
            }
            match choices.as_slice() {
                [] => None,
                [(h, open, _)] => Some((*h, *open)),
                _ => {
                    let chosen = self
                        .resolution_cursor_mut()
                        .and_then(|c| c.chosen_option_index.take());
                    let Some(idx) = chosen else {
                        let labels = choices.iter().map(|(_, _, lbl)| lbl.clone()).collect();
                        return Ok(StepOutcome::Pending(self.option_frame(
                            entry.id(),
                            index,
                            entry.controller(),
                            labels,
                        )?));
                    };
                    choices
                        .get(usize::from(idx))
                        .map(|(h, open, _)| (*h, *open))
                }
            }
        };
        if let Some((half, unlock)) = action {
            let doors = self
                .characteristics
                .unlocked_doors
                .entry(obj_id)
                .or_default();
            let was_open = doors.is_unlocked(half);
            match half {
                SplitHalf::Left => doors.left = unlock,
                SplitHalf::Right => doors.right = unlock,
                SplitHalf::Extra(_) => {}
            }
            let fully_unlocked = doors.fully_unlocked();
            if unlock && !was_open {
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
                        Ok(vec![RulesOccurrence::DoorUnlocked {
                            object: obj_id,
                            player: entry.controller(),
                            half,
                            fully_unlocked,
                        }])
                    },
                )?;
            }
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_action_succeeded = true;
            }
        } else if let Some(cur) = self.resolution_cursor_mut() {
            cur.results.last_action_succeeded = false;
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }
}
