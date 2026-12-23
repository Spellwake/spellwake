//! Interactive prompt suspension and resumption for `PermanentProgram::as_enters_body` (CR 614.1c).
//!
//! When a resolving permanent spell's `as_enters_body` contains player-facing choices
//! (`PromptChoice`, `OptionalSequence`, or `ZoneOp` with `ZoneSelection::Prompt`), this driver
//! steps through an explicit iterative frame stack and suspends cleanly on each choice with
//! `EffectDecision::PromptChoice` instead of silently picking default values.
use super::*;
use crate::{
    characteristics::{Color, StaticAbilityId},
    occurrence::{EntryCompletion, EventCause},
    program::{AsEntersSpec, Instruction, PublicZoneDestination},
    stack_window::StackEntry,
    toolbox::{
        BindingId, ChoiceCategory, ObjectQuery, PromptChoiceFrame, PromptChoiceReply, PromptDomain,
        ResolvedPromptDomain, ZoneSelection,
    },
};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
enum AsEntersFrame {
    Block {
        instructions: Vec<Instruction>,
        pc: usize,
        optional_end: Option<usize>,
    },
    ForEachObject {
        bind_item: BindingId,
        remaining: VecDeque<ObjectId>,
        prev: Option<Vec<ObjectId>>,
        started: bool,
        body: Vec<Instruction>,
    },
    ForEachPlayer {
        bind_player: BindingId,
        remaining: VecDeque<SeatId>,
        prev: Option<Vec<SeatId>>,
        started: bool,
        body: Vec<Instruction>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AsEntersOrigin {
    PermanentSpell {
        entry: Box<StackEntry>,
    },
    LandPlay {
        actor: SeatId,
        turn: TurnScheduler,
        choice: Option<crate::land::EntryChoice>,
        pay_life_choice: Option<bool>,
        sacrifices: RulesJournal,
    },
    TokenEntry {
        entry: StackEntryId,
        instruction: usize,
        controller: SeatId,
        resume_cursor: Box<ResolutionCursor>,
        remaining: Vec<(ObjectId, SeatId, AsEntersSpec)>,
    },
}

pub(super) struct InlinePrompt<'a> {
    pub(super) rep: &'a event_replacement::EventBodyReplacement,
    pub(super) inline_env: &'a mut event_replacement::InlineReplacementEnv,
    pub(super) entry: StackEntryId,
    pub(super) amount: Option<&'a RulesInteger>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AsEntersBodyWork {
    pub(super) origin: AsEntersOrigin,
    pub(super) object: ObjectId,
    pub(super) destination: PublicZoneDestination,
    pub(super) spec: AsEntersSpec,
    pub(super) rep: event_replacement::EventBodyReplacement,
    frames: Vec<AsEntersFrame>,
    inline_env: event_replacement::InlineReplacementEnv,
    steps: usize,
    pub(super) pending_prompt: Option<PromptChoiceFrame>,
    pub(super) pending_reply: Option<PromptChoiceReply>,
}

impl AsEntersBodyWork {
    pub(super) fn entry_id(&self) -> StackEntryId {
        match &self.origin {
            AsEntersOrigin::PermanentSpell { entry } => entry.id(),
            AsEntersOrigin::LandPlay { .. } => StackEntryId::entry_replacement_creator(),
            AsEntersOrigin::TokenEntry { entry, .. } => *entry,
        }
    }

    fn controller(&self) -> SeatId {
        match &self.origin {
            AsEntersOrigin::PermanentSpell { entry } => entry.controller(),
            AsEntersOrigin::LandPlay { actor, .. } => *actor,
            AsEntersOrigin::TokenEntry { controller, .. } => *controller,
        }
    }

    fn entry_opt(&self) -> Option<&StackEntry> {
        match &self.origin {
            AsEntersOrigin::PermanentSpell { entry } => Some(entry),
            AsEntersOrigin::LandPlay { .. } | AsEntersOrigin::TokenEntry { .. } => None,
        }
    }

    fn event_cause(&self) -> EventCause {
        match &self.origin {
            AsEntersOrigin::PermanentSpell { entry } => EventCause::ResolutionCompleted {
                entry: entry.id(),
                completion: EntryCompletion::Resolved,
            },
            AsEntersOrigin::LandPlay { actor, .. } => EventCause::LandPlay { actor: *actor },
            AsEntersOrigin::TokenEntry {
                entry, instruction, ..
            } => EventCause::Instruction {
                entry: *entry,
                instruction: *instruction,
            },
        }
    }
}

pub(super) fn as_enters_instructions_need_prompt(instructions: &[Instruction]) -> bool {
    instructions.iter().any(|instr| match instr {
        Instruction::PromptChoice(spec) => {
            matches!(
                spec.domain,
                PromptDomain::CardName { .. }
                    | PromptDomain::Number { .. }
                    | PromptDomain::Options { .. }
                    | PromptDomain::Color { .. }
                    | PromptDomain::CardType { .. }
                    | PromptDomain::Subtype { .. }
                    | PromptDomain::Players { .. }
                    | PromptDomain::Objects { .. }
                    | PromptDomain::YesNo { .. }
                    | PromptDomain::Text { .. }
                    | PromptDomain::Letter { .. }
            )
        }
        Instruction::OptionalSequence { .. } => true,
        Instruction::ZoneOp(spec) => matches!(spec.selection, ZoneSelection::Prompt { .. }),
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            as_enters_instructions_need_prompt(&body.instructions)
        }
        _ => false,
    })
}

fn mana_to_color(mana: ManaType) -> Option<Color> {
    match mana {
        ManaType::White => Some(Color::White),
        ManaType::Blue => Some(Color::Blue),
        ManaType::Black => Some(Color::Black),
        ManaType::Red => Some(Color::Red),
        ManaType::Green => Some(Color::Green),
        ManaType::Colourless => None,
    }
}

impl EffectWindow {
    pub(super) fn begin_as_enters_body_work(
        self,
        entry: &StackEntry,
        object: ObjectId,
        destination: PublicZoneDestination,
        spec: AsEntersSpec,
        append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let rep = event_replacement::EventBodyReplacement {
            source: Some(object),
            ability: StaticAbilityId(0),
            controller: entry.controller(),
            affected_player: entry.controller(),
            optional: false,
            body: (*spec.body).clone(),
        };
        let work = AsEntersBodyWork {
            origin: AsEntersOrigin::PermanentSpell {
                entry: Box::new(entry.clone()),
            },
            object,
            destination,
            frames: vec![AsEntersFrame::Block {
                instructions: spec.body.instructions.clone(),
                pc: 0,
                optional_end: None,
            }],
            spec,
            rep,
            inline_env: event_replacement::InlineReplacementEnv {
                chosen_x: entry.chosen_x().cloned(),
                ..event_replacement::InlineReplacementEnv::default()
            },
            steps: 0,
            pending_prompt: None,
            pending_reply: None,
        };
        self.progress_as_enters_body_work(work, append)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_land_play_as_enters_body_work(
        self,
        actor: SeatId,
        land: ObjectId,
        turn: TurnScheduler,
        choice: Option<crate::land::EntryChoice>,
        pay_life_choice: Option<bool>,
        destination: PublicZoneDestination,
        spec: AsEntersSpec,
        sacrifices: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let rep = event_replacement::EventBodyReplacement {
            source: Some(land),
            ability: StaticAbilityId(0),
            controller: actor,
            affected_player: actor,
            optional: false,
            body: (*spec.body).clone(),
        };
        let work = AsEntersBodyWork {
            origin: AsEntersOrigin::LandPlay {
                actor,
                turn,
                choice,
                pay_life_choice,
                sacrifices,
            },
            object: land,
            destination,
            frames: vec![AsEntersFrame::Block {
                instructions: spec.body.instructions.clone(),
                pc: 0,
                optional_end: None,
            }],
            spec,
            rep,
            inline_env: event_replacement::InlineReplacementEnv::default(),
            steps: 0,
            pending_prompt: None,
            pending_reply: None,
        };
        self.progress_as_enters_body_work(work, RulesJournal::default())
    }

    pub(super) fn build_token_as_enters_body_work(
        entry: StackEntryId,
        instruction: usize,
        object: ObjectId,
        controller: SeatId,
        spec: AsEntersSpec,
        resume_cursor: Box<ResolutionCursor>,
        remaining: Vec<(ObjectId, SeatId, AsEntersSpec)>,
    ) -> AsEntersBodyWork {
        let rep = event_replacement::EventBodyReplacement {
            source: Some(object),
            ability: StaticAbilityId(0),
            controller,
            affected_player: controller,
            optional: false,
            body: (*spec.body).clone(),
        };
        AsEntersBodyWork {
            origin: AsEntersOrigin::TokenEntry {
                entry,
                instruction,
                controller,
                resume_cursor,
                remaining,
            },
            object,
            destination: PublicZoneDestination::Battlefield,
            frames: vec![AsEntersFrame::Block {
                instructions: spec.body.instructions.clone(),
                pc: 0,
                optional_end: None,
            }],
            spec,
            rep,
            inline_env: event_replacement::InlineReplacementEnv::default(),
            steps: 0,
            pending_prompt: None,
            pending_reply: None,
        }
    }

    fn finish_as_enters_origin(
        self,
        origin: AsEntersOrigin,
        object: ObjectId,
        destination: PublicZoneDestination,
        append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        match origin {
            AsEntersOrigin::PermanentSpell { entry } => {
                self.finish_permanent_entry_after_as_enters(&entry, object, destination, append)
            }
            AsEntersOrigin::LandPlay {
                actor,
                turn,
                choice,
                pay_life_choice,
                mut sacrifices,
            } => {
                sacrifices.append(append);
                let (mut state, record, settled_append) = self
                    .play_land_settled_inner(
                        self.revision,
                        actor,
                        object,
                        &turn,
                        choice,
                        pay_life_choice,
                        destination,
                        true,
                    )?
                    .into_parts();
                sacrifices.append(settled_append);
                state.completed_land_play = Some(record);
                Ok(RuleProgress::new(
                    state,
                    RuleResult::Complete {
                        checks: CheckJournal::default(),
                        completion: RuleCompletion::LandPlay,
                        journal: DamageJournal::default(),
                        declarations: vec![],
                        assignments: vec![],
                        permanent_entry: None,
                        draws: DrawJournal::default(),
                    },
                    sacrifices,
                ))
            }
            AsEntersOrigin::TokenEntry {
                entry,
                instruction,
                resume_cursor,
                mut remaining,
                ..
            } => {
                if !remaining.is_empty() {
                    let (next_obj, next_ctrl, next_spec) = remaining.remove(0);
                    let next_work = Self::build_token_as_enters_body_work(
                        entry,
                        instruction,
                        next_obj,
                        next_ctrl,
                        next_spec,
                        resume_cursor,
                        remaining,
                    );
                    return self.progress_as_enters_body_work(next_work, append);
                }
                let mut next = self;
                next.pending_work = Some(PendingWork::Resolution(*resume_cursor));
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )
            }
        }
    }

    pub(super) fn progress_as_enters_body_work(
        mut self,
        mut work: AsEntersBodyWork,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let cause = work.event_cause();
        let key = (work.rep.source, work.rep.ability);
        if !self.active_event_replacements.insert(key) {
            return self.finish_as_enters_origin(
                work.origin,
                work.object,
                work.destination,
                append,
            );
        }
        let step_result = self.step_as_enters_body_loop(&mut work, cause.clone(), &mut append);
        self.active_event_replacements.remove(&key);
        match step_result? {
            Some(prompt_frame) => {
                work.pending_prompt = Some(prompt_frame.clone());
                self.pending_work = Some(PendingWork::AsEntersBody(Box::new(work)));
                Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::PromptChoice(prompt_frame),
                        journal: DamageJournal::default(),
                        declarations: vec![],
                        assignments: vec![],
                        draws: DrawJournal::default(),
                    },
                    append,
                ))
            }
            None => {
                let mut destination = work.destination;
                if let Some(redirect) = work.inline_env.entry_redirect {
                    destination = redirect;
                } else if let Some(cond) = work.spec.require_condition.as_deref() {
                    let inline_succeeded = work.inline_env.last_action_count.is_some_and(|n| n > 0);
                    let satisfied = if let crate::toolbox::ConditionExpr::Resolution(rc) = cond
                        && matches!(
                            rc.left,
                            crate::program::ValueExpr::EventValue(
                                crate::program::EventValueKind::LastActionSucceeded
                            )
                        ) {
                        let lhs = RulesInteger::from(i64::from(inline_succeeded));
                        let rhs = self.resolve_value_expr(work.controller(), &rc.right)?;
                        rc.comparison.evaluate(&lhs, &rhs)
                    } else {
                        self.eval_condition_expr_at(
                            work.controller(),
                            work.entry_opt(),
                            cond,
                            self.resolution_cursor(),
                        )?
                    };
                    if !satisfied {
                        destination = self.zone_dest_to_public_destination(
                            work.object,
                            work.spec.fallback_dest.as_ref(),
                        );
                    }
                }
                self.pending_work = None;
                self.finish_as_enters_origin(work.origin, work.object, destination, append)
            }
        }
    }

    fn step_as_enters_body_loop(
        &mut self,
        work: &mut AsEntersBodyWork,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<PromptChoiceFrame>, EffectError> {
        while let Some(top) = work.frames.last_mut() {
            if self.won_by_effect.is_some() {
                work.frames.clear();
                break;
            }
            match top {
                AsEntersFrame::ForEachObject {
                    bind_item,
                    remaining,
                    prev,
                    started,
                    body,
                } => {
                    if *started {
                        if let Some(prev_val) = prev.take() {
                            work.inline_env.bindings.insert(*bind_item, prev_val);
                        } else {
                            work.inline_env.bindings.remove(bind_item);
                        }
                    }
                    if let Some(item) = remaining.pop_front() {
                        *started = true;
                        *prev = work.inline_env.bindings.insert(*bind_item, vec![item]);
                        let next_body = body.clone();
                        work.frames.push(AsEntersFrame::Block {
                            instructions: next_body,
                            pc: 0,
                            optional_end: None,
                        });
                    } else {
                        work.frames.pop();
                    }
                    continue;
                }
                AsEntersFrame::ForEachPlayer {
                    bind_player,
                    remaining,
                    prev,
                    started,
                    body,
                } => {
                    if *started {
                        if let Some(prev_val) = prev.take() {
                            work.inline_env
                                .player_bindings
                                .insert(*bind_player, prev_val);
                        } else {
                            work.inline_env.player_bindings.remove(bind_player);
                        }
                    }
                    if let Some(seat) = remaining.pop_front() {
                        *started = true;
                        *prev = work
                            .inline_env
                            .player_bindings
                            .insert(*bind_player, vec![seat]);
                        let next_body = body.clone();
                        work.frames.push(AsEntersFrame::Block {
                            instructions: next_body,
                            pc: 0,
                            optional_end: None,
                        });
                    } else {
                        work.frames.pop();
                    }
                    continue;
                }
                AsEntersFrame::Block {
                    instructions,
                    pc,
                    optional_end,
                } => {
                    if *pc >= instructions.len() {
                        work.frames.pop();
                        continue;
                    }
                    if optional_end.is_some_and(|end| *pc >= end) {
                        *optional_end = None;
                    }
                    let cur_pc = *pc;
                    let cur_optional_end = *optional_end;
                    let instruction = instructions[cur_pc].clone();
                    if work.steps >= Self::INLINE_REPLACEMENT_STEP_LIMIT {
                        return Err(EffectError::ReplacementWorkExceeded);
                    }
                    match instruction {
                        Instruction::Jump { destination } => {
                            work.steps += 1;
                            *pc = destination;
                            continue;
                        }
                        Instruction::BranchCondition {
                            condition,
                            destination,
                        } => {
                            work.steps += 1;
                            if !self.eval_inline_condition(
                                condition.as_ref(),
                                &work.rep,
                                None,
                                &work.inline_env,
                            )? {
                                *pc = destination;
                            } else {
                                *pc = cur_pc + 1;
                            }
                            continue;
                        }
                        Instruction::OptionalSequence {
                            chooser,
                            instructions: count,
                        } => {
                            if let Some(reply) = work.pending_reply.take() {
                                work.steps += 1;
                                let accepted = matches!(
                                    reply,
                                    PromptChoiceReply::Options(ref idxs)
                                        if idxs.first().copied() == Some(0)
                                );
                                if accepted {
                                    *optional_end =
                                        Some(cur_pc.saturating_add(1).saturating_add(count));
                                    *pc = cur_pc + 1;
                                } else {
                                    *optional_end = None;
                                    *pc = cur_pc.saturating_add(1).saturating_add(count);
                                }
                                continue;
                            }
                            let resolved_chooser = self
                                .resolve_inline_players_env(
                                    &crate::toolbox::PlayerSelector::Resolving(chooser),
                                    &work.rep,
                                    &work.inline_env,
                                )?
                                .first()
                                .copied()
                                .unwrap_or(work.rep.controller);
                            let frame = PromptChoiceFrame {
                                revision: self.revision,
                                entry: work.entry_id(),
                                instruction: cur_pc,
                                chooser: resolved_chooser,
                                category: ChoiceCategory::Generic,
                                domain: ResolvedPromptDomain::Options {
                                    labels: vec!["Yes".to_owned(), "No".to_owned()],
                                    min: 1,
                                    max: 1,
                                    allow_repeat: false,
                                },
                            };
                            return Ok(Some(frame));
                        }
                        Instruction::ForEach {
                            query,
                            bind_item,
                            body,
                        } => {
                            work.steps += 1;
                            *pc = cur_pc + 1;
                            let items = self.eval_inline_object_query(
                                &query,
                                &work.rep,
                                None,
                                &work.inline_env,
                            )?;
                            if !items.is_empty() {
                                work.frames.push(AsEntersFrame::ForEachObject {
                                    bind_item,
                                    remaining: items.into_iter().collect(),
                                    prev: None,
                                    started: false,
                                    body: body.instructions,
                                });
                            }
                            continue;
                        }
                        Instruction::ForEachPlayerQuery {
                            selector,
                            bind_player,
                            body,
                        } => {
                            work.steps += 1;
                            *pc = cur_pc + 1;
                            let seats = self.resolve_inline_players_env(
                                &selector,
                                &work.rep,
                                &work.inline_env,
                            )?;
                            if !seats.is_empty() {
                                work.frames.push(AsEntersFrame::ForEachPlayer {
                                    bind_player,
                                    remaining: seats.into_iter().collect(),
                                    prev: None,
                                    started: false,
                                    body: body.instructions,
                                });
                            }
                            continue;
                        }
                        Instruction::PromptChoice(spec) => {
                            let chooser = self
                                .resolve_inline_players_env(
                                    &spec.chooser,
                                    &work.rep,
                                    &work.inline_env,
                                )?
                                .first()
                                .copied()
                                .unwrap_or(work.rep.controller);
                            let mut pushed_branches: Vec<Vec<Instruction>> = Vec::new();
                            let mut skip_optional_to: Option<usize> = None;
                            if let Some(reply) = work.pending_reply.take() {
                                work.steps += 1;
                                self.apply_inline_prompt_reply(
                                    &spec,
                                    chooser,
                                    reply,
                                    InlinePrompt {
                                        entry: work.entry_id(),
                                        rep: &work.rep,
                                        inline_env: &mut work.inline_env,
                                        amount: None,
                                    },
                                    &mut pushed_branches,
                                )?;
                            } else if let Some(frame) = self.build_inline_prompt_frame(
                                &spec,
                                chooser,
                                cur_pc,
                                cur_optional_end,
                                InlinePrompt {
                                    entry: work.entry_id(),
                                    rep: &work.rep,
                                    inline_env: &mut work.inline_env,
                                    amount: None,
                                },
                                &mut skip_optional_to,
                            )? {
                                let Some(reply) = self.automatic_inline_reply(&spec, &frame)?
                                else {
                                    return Ok(Some(frame));
                                };
                                work.steps += 1;
                                self.apply_inline_prompt_reply(
                                    &spec,
                                    chooser,
                                    reply,
                                    InlinePrompt {
                                        entry: work.entry_id(),
                                        rep: &work.rep,
                                        inline_env: &mut work.inline_env,
                                        amount: None,
                                    },
                                    &mut pushed_branches,
                                )?;
                            } else {
                                work.steps += 1;
                            }
                            if let Some(end_pc) = skip_optional_to {
                                if let Some(AsEntersFrame::Block {
                                    pc: cur_pc_ref,
                                    optional_end: opt_ref,
                                    ..
                                }) = work.frames.last_mut()
                                {
                                    *cur_pc_ref = end_pc;
                                    *opt_ref = None;
                                }
                                continue;
                            }
                            if let Some(AsEntersFrame::Block { pc: cur_pc_ref, .. }) =
                                work.frames.last_mut()
                            {
                                *cur_pc_ref = cur_pc + 1;
                            }
                            for branch_ops in pushed_branches.into_iter().rev() {
                                if !branch_ops.is_empty() {
                                    work.frames.push(AsEntersFrame::Block {
                                        instructions: branch_ops,
                                        pc: 0,
                                        optional_end: None,
                                    });
                                }
                            }
                            continue;
                        }
                        Instruction::ZoneOp(mut spec)
                            if matches!(spec.selection, ZoneSelection::Prompt { .. }) =>
                        {
                            let candidates = self.eval_inline_object_query(
                                &spec.source,
                                &work.rep,
                                None,
                                &work.inline_env,
                            )?;
                            let ZoneSelection::Prompt {
                                chooser: sel_chooser,
                                min,
                                max,
                                constraint,
                                category,
                                hidden,
                            } = &spec.selection
                            else {
                                unreachable!();
                            };
                            let has_constraint = constraint.is_some();
                            let min_n = self
                                .resolve_inline_value_expr_env(
                                    &work.rep,
                                    min,
                                    None,
                                    &work.inline_env,
                                )?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0);
                            let max_n = self
                                .resolve_inline_value_expr_env(
                                    &work.rep,
                                    max,
                                    None,
                                    &work.inline_env,
                                )?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(candidates.len())
                                .min(candidates.len());
                            if let Some(reply) = work.pending_reply.take() {
                                let chosen = match reply {
                                    PromptChoiceReply::Objects(objs) => objs,
                                    _ => return Err(EffectError::WrongDecisionKind),
                                };
                                if let Some(rule) = constraint
                                    && !self.satisfies_selection_constraint(&chosen, *rule)?
                                {
                                    return Err(EffectError::IllegalTarget);
                                }
                                let unchosen: Vec<ObjectId> = candidates
                                    .iter()
                                    .copied()
                                    .filter(|id| !chosen.contains(id))
                                    .collect();
                                if let Some(u_bind) = spec.bind_unchosen.take() {
                                    work.inline_env.bindings.insert(u_bind, unchosen);
                                }
                                spec.source = ObjectQuery::Fixed(chosen);
                                spec.selection = ZoneSelection::All;
                                let mut single_steps = work.steps;
                                self.run_inline_replacement_instructions(
                                    &[Instruction::ZoneOp(spec)],
                                    &work.rep,
                                    None,
                                    cause.clone(),
                                    append,
                                    &mut work.inline_env,
                                    &mut single_steps,
                                )?;
                                work.steps = single_steps;
                                if let Some(end_pc) = cur_optional_end
                                    && work.inline_env.last_action_count == Some(0)
                                {
                                    *pc = end_pc;
                                    *optional_end = None;
                                    continue;
                                }
                                *pc = cur_pc + 1;
                                continue;
                            }
                            if let Some(end_pc) = cur_optional_end
                                && (candidates.len() < min_n
                                    || (min_n == 0 && candidates.is_empty()))
                            {
                                work.steps += 1;
                                work.inline_env.last_moved.clear();
                                work.inline_env.last_action_count = Some(0);
                                *pc = end_pc;
                                *optional_end = None;
                                continue;
                            }
                            if candidates.len() < min_n
                                && (spec.require_exact_min || work.spec.require_condition.is_some())
                            {
                                work.steps += 1;
                                work.inline_env.last_moved.clear();
                                work.inline_env.last_action_count = Some(0);
                                if let Some(end_pc) = cur_optional_end {
                                    *pc = end_pc;
                                    *optional_end = None;
                                } else {
                                    *pc = cur_pc + 1;
                                }
                                continue;
                            }
                            let forced_exact = !has_constraint
                                && min_n == max_n
                                && min_n == candidates.len()
                                && !candidates.is_empty()
                                && !(matches!(
                                    spec.destination,
                                    crate::toolbox::ZoneDest::Library {
                                        position: crate::toolbox::LibraryOrderPos::Top
                                            | crate::toolbox::LibraryOrderPos::Bottom
                                    }
                                ) && candidates.len() > 1);
                            if candidates.len() < min_n
                                || max_n == 0
                                || candidates.is_empty()
                                || forced_exact
                            {
                                if forced_exact {
                                    if let Some(u_bind) = spec.bind_unchosen.take() {
                                        work.inline_env.bindings.insert(u_bind, Vec::new());
                                    }
                                    spec.source = ObjectQuery::Fixed(candidates);
                                    spec.selection = ZoneSelection::All;
                                }
                                let mut single_steps = work.steps;
                                self.run_inline_replacement_instructions(
                                    &[Instruction::ZoneOp(spec)],
                                    &work.rep,
                                    None,
                                    cause.clone(),
                                    append,
                                    &mut work.inline_env,
                                    &mut single_steps,
                                )?;
                                work.steps = single_steps;
                                if let Some(end_pc) = cur_optional_end
                                    && work.inline_env.last_action_count == Some(0)
                                {
                                    *pc = end_pc;
                                    *optional_end = None;
                                    continue;
                                }
                                *pc = cur_pc + 1;
                                continue;
                            }
                            let chooser = self
                                .resolve_inline_players_env(
                                    sel_chooser,
                                    &work.rep,
                                    &work.inline_env,
                                )?
                                .first()
                                .copied()
                                .unwrap_or(work.rep.controller);
                            let frame = PromptChoiceFrame {
                                revision: self.revision,
                                entry: work.entry_id(),
                                instruction: cur_pc,
                                chooser,
                                category: *category,
                                domain: ResolvedPromptDomain::Objects {
                                    candidates,
                                    min: min_n.min(max_n),
                                    max: max_n,
                                    hidden: *hidden,
                                },
                            };
                            return Ok(Some(frame));
                        }
                        other => {
                            let abortable_in_optional = matches!(
                                other,
                                Instruction::ZoneOp(_) | Instruction::SearchLibrary { .. }
                            );
                            let mut single_steps = work.steps;
                            self.run_inline_replacement_instructions(
                                &[other],
                                &work.rep,
                                None,
                                cause.clone(),
                                append,
                                &mut work.inline_env,
                                &mut single_steps,
                            )?;
                            work.steps = single_steps;
                            if abortable_in_optional
                                && let Some(end_pc) = cur_optional_end
                                && work.inline_env.last_action_count == Some(0)
                            {
                                *pc = end_pc;
                                *optional_end = None;
                                continue;
                            }
                            *pc = cur_pc + 1;
                        }
                    }
                }
            }
        }
        Ok(None)
    }

    pub(super) fn inline_prompt_limits(
        &self,
        domain: &PromptDomain,
        rep: &event_replacement::EventBodyReplacement,
        amount: Option<&RulesInteger>,
        env: &event_replacement::InlineReplacementEnv,
    ) -> Result<Option<PromptObjectLimits>, EffectError> {
        let PromptDomain::Objects {
            constraint,
            min_total_power,
            max_total_power,
            ..
        } = domain
        else {
            return Ok(None);
        };
        let resolve = |expr: &crate::program::ValueExpr| {
            self.resolve_inline_value_expr_env(rep, expr, amount, env)
        };
        Ok(Some(PromptObjectLimits {
            constraint: *constraint,
            minimum_power: min_total_power.as_deref().map(resolve).transpose()?,
            maximum_power: max_total_power.as_deref().map(resolve).transpose()?,
        }))
    }

    pub(super) fn entry_prompt_limits(
        &self,
        work: &AsEntersBodyWork,
    ) -> Result<Option<PromptObjectLimits>, EffectError> {
        let Some(AsEntersFrame::Block {
            pc, instructions, ..
        }) = work.frames.last()
        else {
            return Ok(None);
        };
        match instructions.get(*pc) {
            Some(Instruction::PromptChoice(spec)) => {
                self.inline_prompt_limits(&spec.domain, &work.rep, None, &work.inline_env)
            }
            Some(Instruction::ZoneOp(spec)) => Ok(PromptObjectLimits::for_zone(&spec.selection)),
            _ => Ok(None),
        }
    }

    pub(super) fn build_inline_prompt_frame(
        &mut self,
        spec: &crate::toolbox::PromptChoiceSpec,
        chooser: SeatId,
        cur_pc: usize,
        optional_end: Option<usize>,
        work: InlinePrompt<'_>,
        skip_optional_to: &mut Option<usize>,
    ) -> Result<Option<PromptChoiceFrame>, EffectError> {
        let domain = match &spec.domain {
            PromptDomain::Objects {
                query,
                min,
                max,
                append_bindings,
                hidden,
                ..
            } => {
                let mut candidates =
                    self.eval_inline_object_query(query, work.rep, work.amount, work.inline_env)?;
                let evaluated = self.evaluated_characteristics()?;
                candidates.retain(|id| !evaluated.get(*id).is_some_and(|obj| obj.cant_be_chosen));
                let limits = self
                    .inline_prompt_limits(&spec.domain, work.rep, work.amount, work.inline_env)?
                    .ok_or(EffectError::WrongDecisionKind)?;
                let cap = if limits.constraint
                    == Some(crate::toolbox::SelectionConstraint::DistinctPowers)
                {
                    self.distinct_power_count(&candidates)?
                } else {
                    candidates.len()
                };
                let min_n = self
                    .resolve_inline_value_expr_env(work.rep, min, work.amount, work.inline_env)?
                    .max(0.into())
                    .to_usize()
                    .unwrap_or(0);
                let max_n = self
                    .resolve_inline_value_expr_env(work.rep, max, work.amount, work.inline_env)?
                    .max(0.into())
                    .to_usize()
                    .unwrap_or(candidates.len())
                    .min(cap);
                if let Some(limit) = limits.minimum_power.as_ref()
                    && !self.power_threshold_possible(&candidates, max_n, limit)?
                {
                    candidates.clear();
                }
                if let Some(end_pc) = optional_end
                    && (candidates.len() < min_n || (min_n == 0 && candidates.is_empty()))
                {
                    work.inline_env.last_moved.clear();
                    work.inline_env.last_action_count = Some(0);
                    *skip_optional_to = Some(end_pc);
                    return Ok(None);
                }
                if candidates.is_empty() || max_n == 0 {
                    if !*append_bindings {
                        work.inline_env.bindings.insert(spec.bind_to, Vec::new());
                        if let Some(u_bind) = spec.bind_unchosen {
                            work.inline_env.bindings.insert(u_bind, candidates);
                        }
                    }
                    return Ok(None);
                }
                ResolvedPromptDomain::Objects {
                    candidates,
                    min: min_n.min(max_n),
                    max: max_n,
                    hidden: *hidden,
                }
            }
            PromptDomain::Players {
                selector, min, max, ..
            } => {
                let candidates =
                    self.resolve_inline_players_env(selector, work.rep, work.inline_env)?;
                if candidates.is_empty() {
                    work.inline_env
                        .player_bindings
                        .insert(spec.bind_to, Vec::new());
                    return Ok(None);
                }
                let max_n = (*max).min(u8::try_from(candidates.len()).unwrap_or(u8::MAX));
                let min_n = (*min).min(max_n);
                ResolvedPromptDomain::Players {
                    candidates,
                    min: min_n,
                    max: max_n,
                }
            }
            PromptDomain::Options {
                labels,
                min,
                max,
                allow_repeat,
                exclude_used_on_source,
                dynamic_count,
                ..
            } => {
                let indices =
                    self.available_option_indices(work.rep.source, labels, *exclude_used_on_source);
                if indices.is_empty() {
                    work.inline_env.last_action_count = Some(0);
                    return Ok(None);
                }
                let offered = indices
                    .into_iter()
                    .map(|idx| labels[usize::from(idx)].clone())
                    .collect();
                Self::option_prompt_domain(
                    offered,
                    *min,
                    *max,
                    *allow_repeat,
                    dynamic_count.as_deref(),
                    |expr| {
                        self.resolve_inline_value_expr_env(
                            work.rep,
                            expr,
                            work.amount,
                            work.inline_env,
                        )
                    },
                )?
            }
            PromptDomain::Number { min, max } => {
                let min_v = self.resolve_inline_value_expr_env(
                    work.rep,
                    min,
                    work.amount,
                    work.inline_env,
                )?;
                let max_v = self.resolve_inline_value_expr_env(
                    work.rep,
                    max,
                    work.amount,
                    work.inline_env,
                )?;
                let lo = min_v.clone().min(max_v.clone());
                let hi = min_v.max(max_v);
                ResolvedPromptDomain::Number { min: lo, max: hi }
            }
            PromptDomain::Letter { consonants_only } => {
                let labels = if *consonants_only {
                    crate::toolbox::choice::CONSONANT_LABELS
                        .iter()
                        .map(|&s| s.to_owned())
                        .collect()
                } else {
                    crate::toolbox::choice::ALL_LETTER_LABELS
                        .iter()
                        .map(|&s| s.to_owned())
                        .collect()
                };
                ResolvedPromptDomain::Options {
                    labels,
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                }
            }
            PromptDomain::Color { .. }
            | PromptDomain::CardType { .. }
            | PromptDomain::Subtype { .. } => {
                self.public_type_prompt(&spec.domain, work.rep.source, None)?
            }
            PromptDomain::CardName {
                nonland_only,
                filter,
            } => ResolvedPromptDomain::CardName {
                nonland_only: *nonland_only,
                vocabulary: self.name_prompt_vocabulary(
                    work.rep.source,
                    filter.as_deref(),
                    |value| {
                        self.resolve_inline_value_expr_env(
                            work.rep,
                            value,
                            work.amount,
                            work.inline_env,
                        )
                    },
                )?,
            },
            PromptDomain::YesNo { .. } => ResolvedPromptDomain::Options {
                labels: vec!["Yes".to_owned(), "No".to_owned()],
                min: 1,
                max: 1,
                allow_repeat: false,
            },
            PromptDomain::Text { prompt } => ResolvedPromptDomain::Text {
                prompt: prompt.clone(),
            },
            _ => return Ok(None),
        };
        if matches!(&domain, ResolvedPromptDomain::CardName { nonland_only, vocabulary: Some(names) }
            if names.prompt_names(*nonland_only).is_empty())
        {
            return Ok(None);
        }
        Ok(Some(PromptChoiceFrame {
            revision: self.revision,
            entry: work.entry,
            instruction: cur_pc,
            chooser,
            category: spec.category,
            domain,
        }))
    }

    // Native actions own one deterministic tape. Tentative replays start at
    // the same cut, and only a committed action advances the tape.
    pub(super) fn inline_random_index(&mut self, bound: usize) -> Result<usize, EffectError> {
        if bound == 1 {
            return Ok(0);
        }
        let error = |e| {
            EffectError::Window(StackWindowError::Objects(
                crate::object_identity::ObjectIdentityError::Entropy(e),
            ))
        };
        let tape = self
            .cost_entropy
            .as_ref()
            .ok_or_else(|| error(crate::shuffle::EntropyError::Exhausted))?;
        let (idx, next) = tape.uniform_index(bound).map_err(error)?;
        self.cost_entropy = Some(next);
        Ok(idx)
    }

    pub(super) fn random_inline_selection<T>(
        &mut self,
        mut items: Vec<T>,
        count: usize,
    ) -> Result<(Vec<T>, Vec<T>), EffectError> {
        let mut chosen = Vec::with_capacity(count.min(items.len()));
        for _ in 0..count.min(items.len()) {
            let index = self.inline_random_index(items.len())?;
            chosen.push(items.remove(index));
        }
        Ok((chosen, items))
    }

    pub(super) fn automatic_inline_reply(
        &mut self,
        spec: &crate::toolbox::PromptChoiceSpec,
        frame: &PromptChoiceFrame,
    ) -> Result<Option<PromptChoiceReply>, EffectError> {
        match (&spec.domain, &frame.domain) {
            (
                PromptDomain::Players { random: true, .. },
                ResolvedPromptDomain::Players {
                    candidates, max, ..
                },
            ) => {
                let (chosen, _) =
                    self.random_inline_selection(candidates.clone(), usize::from(*max))?;
                Ok(Some(PromptChoiceReply::Players(chosen)))
            }
            (
                PromptDomain::Options {
                    dynamic_count: Some(count),
                    ..
                },
                ResolvedPromptDomain::Options {
                    labels,
                    max,
                    allow_repeat,
                    ..
                },
            ) if matches!(count.as_ref(), crate::program::DynamicModalCount::Random(_)) => {
                let mut indices = (0..labels.len())
                    .map(|n| u8::try_from(n).map_err(|_| EffectError::InconsistentProgram))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut picked = Vec::with_capacity(usize::from(*max));
                for _ in 0..*max {
                    let index = self.inline_random_index(indices.len())?;
                    picked.push(if *allow_repeat {
                        indices[index]
                    } else {
                        indices.remove(index)
                    });
                }
                Ok(Some(PromptChoiceReply::Options(picked)))
            }
            _ if spec.auto_resolve_trivial => Ok(Self::trivial_prompt_reply(&frame.domain)),
            _ => Ok(None),
        }
    }

    pub(super) fn apply_inline_prompt_reply(
        &mut self,
        spec: &crate::toolbox::PromptChoiceSpec,
        chooser: SeatId,
        reply: PromptChoiceReply,
        work: InlinePrompt<'_>,
        pushed_branches: &mut Vec<Vec<Instruction>>,
    ) -> Result<(), EffectError> {
        let src = work.rep.source;
        match (&spec.domain, reply) {
            (
                PromptDomain::Objects {
                    query,
                    append_bindings,
                    constraint,
                    ..
                },
                PromptChoiceReply::Objects(chosen),
            ) => {
                if let Some(constraint) = constraint
                    && !self.satisfies_selection_constraint(&chosen, *constraint)?
                {
                    return Err(EffectError::IllegalTarget);
                }
                let limits = self
                    .inline_prompt_limits(&spec.domain, work.rep, work.amount, work.inline_env)?
                    .ok_or(EffectError::WrongDecisionKind)?;
                if limits.minimum_power.is_some() || limits.maximum_power.is_some() {
                    let total = self
                        .selection_total_power(&chosen)?
                        .ok_or(EffectError::SelectionOutsideDomain)?;
                    if limits
                        .minimum_power
                        .as_ref()
                        .is_some_and(|min| &total < min)
                        || !chosen.is_empty()
                            && limits
                                .maximum_power
                                .as_ref()
                                .is_some_and(|max| &total > max)
                    {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                }
                let candidates =
                    self.eval_inline_object_query(query, work.rep, work.amount, work.inline_env)?;
                let unchosen: Vec<ObjectId> = candidates
                    .into_iter()
                    .filter(|id| !chosen.contains(id))
                    .collect();
                if *append_bindings {
                    work.inline_env
                        .bindings
                        .entry(spec.bind_to)
                        .or_default()
                        .extend(chosen);
                    if let Some(u_bind) = spec.bind_unchosen {
                        work.inline_env
                            .bindings
                            .entry(u_bind)
                            .or_default()
                            .extend(unchosen);
                    }
                } else {
                    work.inline_env.bindings.insert(spec.bind_to, chosen);
                    if let Some(u_bind) = spec.bind_unchosen {
                        work.inline_env.bindings.insert(u_bind, unchosen);
                    }
                }
            }
            (PromptDomain::Players { append_to, .. }, PromptChoiceReply::Players(chosen)) => {
                if let Some(key) = append_to {
                    work.inline_env
                        .player_bindings
                        .entry(*key)
                        .or_default()
                        .extend(chosen.iter().copied());
                }
                if let Some(src_id) = src
                    && let Some(&seat) = chosen.first()
                {
                    self.characteristics
                        .entry_player_choices
                        .insert(src_id, seat);
                }
                work.inline_env.player_bindings.insert(spec.bind_to, chosen);
            }
            (
                PromptDomain::Options {
                    labels,
                    exclude_used_on_source,
                    ..
                },
                PromptChoiceReply::Options(idxs),
            ) => {
                let indices = self.available_option_indices(src, labels, *exclude_used_on_source);
                let selected = idxs
                    .into_iter()
                    .map(|idx| {
                        indices
                            .get(usize::from(idx))
                            .copied()
                            .ok_or(EffectError::SelectionOutsideDomain)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                work.inline_env.last_action_count = Some(selected.len());
                if *exclude_used_on_source && let Some(source) = src {
                    self.mark_used_options(source, &selected);
                }
                // Secret answers are usable by the program, never emitted as public option history.
                if let Some(&first_idx) = selected.first() {
                    work.inline_env
                        .int_bindings
                        .insert(spec.bind_to, i64::from(first_idx).into());
                    if let Some(src_id) = src {
                        self.characteristics
                            .entry_player_option_choices
                            .insert((src_id, chooser), first_idx);
                        self.characteristics
                            .entry_option_choices
                            .insert(src_id, first_idx);
                    }
                }
                for idx in selected {
                    if let Some(branch) = spec.option_branches.get(usize::from(idx)) {
                        pushed_branches.push(branch.instructions.clone());
                    }
                }
            }
            (PromptDomain::YesNo { .. }, PromptChoiceReply::Options(idxs)) => {
                work.inline_env
                    .bool_bindings
                    .insert(spec.bind_to, idxs.first().copied() == Some(0));
            }
            (PromptDomain::Letter { consonants_only }, PromptChoiceReply::Options(idxs)) => {
                let alphabet_pos = idxs.first().copied().and_then(|idx| {
                    let i = usize::from(idx);
                    if *consonants_only {
                        crate::toolbox::choice::CONSONANT_ALPHABET_INDICES
                            .get(i)
                            .copied()
                    } else if i < 26 {
                        Some(idx + 1)
                    } else {
                        None
                    }
                });
                if let Some(pos) = alphabet_pos {
                    let val = RulesInteger::from(i64::from(pos));
                    if let Some(src_id) = src {
                        self.characteristics
                            .object_state_track_ints
                            .insert((src_id, "chosen_letter".to_owned()), val.clone());
                    }
                    work.inline_env.int_bindings.insert(spec.bind_to, val);
                }
            }
            (PromptDomain::Number { .. }, PromptChoiceReply::Number(val)) => {
                if let Some(src_id) = src
                    && let Some(n) = val.to_usize().and_then(|v| u32::try_from(v).ok())
                {
                    self.characteristics.entry_chosen_numbers.insert(src_id, n);
                }
                work.inline_env.int_bindings.insert(spec.bind_to, val);
            }
            (PromptDomain::Color { .. }, PromptChoiceReply::Color(mt)) => {
                if let Some(src_id) = src {
                    self.entry_color_choices.insert(src_id, mt);
                    if let Some(color) = mana_to_color(mt) {
                        self.characteristics
                            .entry_color_choices
                            .insert(src_id, color);
                    }
                }
            }
            (PromptDomain::CardType { .. }, PromptChoiceReply::CardType(ty)) => {
                if let Some(src_id) = src {
                    self.characteristics
                        .entry_chosen_card_types
                        .insert(src_id, ty);
                }
            }
            (PromptDomain::Subtype { .. }, PromptChoiceReply::CreatureType(ct)) => {
                if let Some(src_id) = src {
                    self.entry_creature_type_choices.insert(src_id, ct);
                }
            }
            (PromptDomain::Subtype { .. }, PromptChoiceReply::BasicLandType(lt)) => {
                if let Some(src_id) = src {
                    self.characteristics.entry_land_types.insert(src_id, lt);
                    self.characteristics.entry_option_choices.insert(src_id, 0);
                }
            }
            (PromptDomain::Subtype { .. }, PromptChoiceReply::PlaneswalkerType(pw)) => {
                if let Some(src_id) = src {
                    self.characteristics
                        .entry_planeswalker_types
                        .insert(src_id, pw);
                    self.characteristics.entry_option_choices.insert(src_id, 0);
                }
            }
            (PromptDomain::CardName { .. }, PromptChoiceReply::CardName(name)) => {
                if let Some(src_id) = src {
                    self.characteristics
                        .named_cards
                        .insert(src_id, name.clone());
                }
                work.inline_env.text_bindings.insert(spec.bind_to, name);
            }
            (PromptDomain::Text { .. }, PromptChoiceReply::Text(text)) => {
                if let Some(src_id) = src {
                    self.characteristics
                        .entry_chosen_texts
                        .insert(src_id, text.clone());
                    self.characteristics
                        .ext
                        .entry_chosen_text
                        .insert(src_id, text.clone());
                }
                work.inline_env.text_bindings.insert(spec.bind_to, text);
            }
            _ => return Err(EffectError::WrongDecisionKind),
        }
        Ok(())
    }
}
