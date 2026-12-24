//! Spell modes are chosen on announcement and performed in printed order (CR 700.2).
use super::*;
use crate::{
    mana::CastMode,
    program::SpellDefinition,
    targets::{BoundTarget, TargetLegality},
};

/// Compiled instruction stream, mode ranges, and bound target choices for a modal selection.
type ResolvedModeSelection = (Vec<Instruction>, Vec<SelectedMode>, Vec<TargetChoice>);

/// Slot boundaries indexed by announcement position, not printed mode.
/// Repeated occurrences of one mode can skip different optional slots.
pub(super) type AnnouncedSlots = BTreeMap<usize, Vec<Vec<TargetRef>>>;

/// Announcement context needed to validate a `BodyTarget::MultiTarget` mode inside
/// `compose_modes_with_wrap`.
pub(super) struct ModalMultiTargetContext<'a> {
    pub(super) mode_slots: Option<&'a AnnouncedSlots>,
    pub(super) actor: SeatId,
    pub(super) source_ctx: TargetSourceContext<'a>,
    pub(super) protection: super::protection::ProtectionSource,
    pub(super) chosen_x: Option<&'a RulesInteger>,
    pub(super) kicker_count: usize,
    pub(super) kicker_counts: &'a BTreeMap<usize, usize>,
    pub(super) target_division: &'a [RulesInteger],
    pub(super) evaluated: &'a EvaluatedCharacteristics,
    pub(super) excluding_stack_entry: Option<StackEntryId>,
}

/// Aggregated multi-target metadata captured across all `BodyTarget::MultiTarget` modes
/// chosen for a single modal spell or ability.
#[derive(Clone, Debug, Default)]
pub(super) struct ComposedModeMultiTargets {
    pub(super) slot_bindings: Vec<(TargetClauseId, crate::toolbox::BindingId)>,
    pub(super) slot_clauses: Vec<super::multi_target::ExpandedSlotClause>,
    pub(super) slot_target_lki: BTreeMap<TargetId, super::multi_target::SlotTargetLki>,
    pub(super) target_division: BTreeMap<TargetId, RulesInteger>,
    pub(super) target_controllers: BTreeMap<TargetId, SeatId>,
    pub(super) selected_at_random: bool,
}

impl StackPayload {
    /// Keep instruction ranges and targeting metadata together for both card casts
    /// and casts of new card copies (CR 707.12).
    pub(super) fn from_modal_body(
        body: ExecutableBody,
        traits: CopiableSpellTraits,
        modes: Vec<SelectedMode>,
        multi: ComposedModeMultiTargets,
    ) -> Self {
        let mut payload = Self::from_body(body, Some(traits));
        if let Self::Instructions(p) = &mut payload {
            p.modes = modes;
            p.slot_bindings = multi.slot_bindings;
            p.slot_clauses = multi.slot_clauses;
            p.slot_target_lki = multi.slot_target_lki;
            p.target_division.extend(multi.target_division);
            p.target_controllers.extend(multi.target_controllers);
        }
        payload
    }
}

/// The half-open instruction range belongs to one occurrence of one printed mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SelectedMode {
    pub printed: u8,
    reported: bool,
    pub(super) start: usize,
    end: usize,
    pub target: Option<(TargetId, BodyTarget)>,
    extra_targets: Vec<(TargetId, BodyTarget)>,
    pub(super) clause: Option<TargetClause>,
    pub(super) extra_clauses: Vec<TargetClause>,
    pub(super) multi_target_clauses: Vec<TargetClauseId>,
    pub(super) multi_target_slots:
        Vec<(crate::toolbox::BindingId, crate::program::SingleTargetKind)>,
    pub(super) multi_target_constraints: Vec<crate::program::TargetRelationConstraint>,
}

impl SelectedMode {
    /// Adjust mode boundaries when an instruction at `at` is replaced by `inserted` instructions.
    pub(super) fn shift_for_splice(&mut self, at: usize, inserted: usize) {
        let adjust = |pos: usize| -> usize {
            if pos > at {
                pos.saturating_add(inserted).saturating_sub(1)
            } else {
                pos
            }
        };
        self.start = adjust(self.start);
        self.end = adjust(self.end);
    }

    /// An instruction segment introduced by splice carries targets but has no chosen mode number.
    pub(super) fn splice(
        start: usize,
        end: usize,
        mut targets: impl Iterator<Item = (TargetId, BodyTarget)>,
    ) -> Self {
        Self {
            printed: 0,
            reported: false,
            start,
            end,
            target: targets.next(),
            extra_targets: targets.collect(),
            clause: None,
            extra_clauses: Vec::new(),
            multi_target_clauses: Vec::new(),
            multi_target_slots: Vec::new(),
            multi_target_constraints: Vec::new(),
        }
    }
    pub(super) fn targets(&self) -> impl Iterator<Item = (TargetId, BodyTarget)> + '_ {
        self.target.iter().chain(&self.extra_targets).cloned()
    }
    pub(super) fn clauses(&self) -> impl Iterator<Item = &TargetClause> + '_ {
        self.clause.iter().chain(&self.extra_clauses)
    }
}

impl EffectWindow {
    /// Legal surviving objects in the original multi-target clause. CR 608.2b.
    pub(super) fn legal_permanent_targets(&self) -> Result<BTreeSet<ObjectId>, EffectError> {
        self.legal_object_targets_at(
            self.resolution_cursor()
                .map(|cursor| (cursor.entry, cursor.instruction)),
        )
    }

    pub(super) fn legal_object_targets_at(
        &self,
        position: Option<(StackEntryId, usize)>,
    ) -> Result<BTreeSet<ObjectId>, EffectError> {
        let assessment = self
            .window
            .target_assessment()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let mode = position.and_then(|(entry, index)| self.instruction_mode(entry, index));
        assessment
            .results()
            .iter()
            .filter(|row| {
                row.legality == TargetLegality::Legal
                    && mode.is_none_or(|mode| mode.targets().any(|(id, _)| id == row.choice.id))
            })
            .map(|row| match row.choice.target {
                TargetRef::Object(object) => Ok(object),
                _ => Err(EffectError::InconsistentProgram),
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_modes_with_kicker(
        &self,
        definition: &SpellDefinition,
        choices: &[CastMode],
        entwined: bool,
        kicker_count: usize,
        kicker_counts: &BTreeMap<usize, usize>,
        chosen_x: Option<&RulesInteger>,
        target_division: &[RulesInteger],
        current: &EvaluatedCharacteristics,
        source: &ObjectCharacteristics,
        actor: SeatId,
        bonus_max_modes: u8,
        mode_slots: Option<&AnnouncedSlots>,
    ) -> Result<
        (
            ExecutableBody,
            Vec<SelectedMode>,
            Vec<TargetChoice>,
            ComposedModeMultiTargets,
        ),
        EffectError,
    > {
        let spec = definition
            .modes
            .as_ref()
            .ok_or(EffectError::InvalidCastResource)?;
        let bodies = std::iter::once(&definition.body)
            .chain(&spec.additional)
            .collect::<Vec<_>>();
        let bounds = if entwined {
            (bodies.len(), bodies.len())
        } else if kicker_count > 0
            && let Some((kicked_min, kicked_max)) = spec.kicked_count
        {
            let min_modes = usize::from(kicked_min);
            let max_modes = usize::from(kicked_max);
            if spec.allow_repeat {
                (min_modes, max_modes)
            } else {
                (min_modes.min(bodies.len()), max_modes.min(bodies.len()))
            }
        } else if spec.up_to_x {
            let max_x = self
                .window
                .resolving()
                .and_then(|e| e.chosen_x().and_then(RulesInteger::to_usize))
                .unwrap_or_else(|| {
                    if spec.allow_repeat {
                        usize::from(u8::MAX)
                    } else {
                        bodies.len()
                    }
                });
            let capped = if spec.allow_repeat {
                max_x
            } else {
                max_x.min(bodies.len())
            };
            (0, capped)
        } else if let Some(dynamic) = &spec.dynamic_count {
            let eval_modal_bound =
                |expr: &crate::program::ValueExpr| -> Result<usize, EffectError> {
                    let val = if expr.is_chosen_x() {
                        self.window
                            .resolving()
                            .and_then(|e| e.chosen_x().cloned())
                            .unwrap_or_else(|| 0.into())
                    } else {
                        self.resolve_value_expr_with_source(actor, expr, None, Some(source.object))?
                    };
                    Ok(val.max(0.into()).to_usize().unwrap_or(0))
                };
            match dynamic.as_ref() {
                crate::program::DynamicModalCount::ExactExpr(expr) => {
                    let count = eval_modal_bound(expr)?;
                    let capped = if spec.allow_repeat {
                        count
                    } else {
                        count.min(bodies.len())
                    };
                    (capped, capped)
                }
                crate::program::DynamicModalCount::UpToExpr(expr) => {
                    let count = eval_modal_bound(expr)?;
                    let capped = if spec.allow_repeat {
                        count
                    } else {
                        count.min(bodies.len())
                    };
                    (0, capped)
                }
                crate::program::DynamicModalCount::RangeExpr { min, max } => {
                    let min_count = eval_modal_bound(min)?;
                    let max_count = eval_modal_bound(max)?;
                    let capped_max = if spec.allow_repeat {
                        max_count
                    } else {
                        max_count.min(bodies.len())
                    };
                    (min_count.min(capped_max), capped_max)
                }
                crate::program::DynamicModalCount::Random(n) => {
                    let count = usize::from(*n);
                    let capped = if spec.allow_repeat {
                        count
                    } else {
                        count.min(bodies.len())
                    };
                    (capped, capped)
                }
                crate::program::DynamicModalCount::EachModeDifferentPlayer => {
                    let mut max_modes = usize::from(spec.maximum);
                    if let Some((cond, cond_max)) = &spec.conditional_maximum {
                        let lhs = self.resolve_value_expr_at(actor, &cond.left, None)?;
                        let rhs = self.resolve_value_expr_at(actor, &cond.right, None)?;
                        if cond.comparison.evaluate(&lhs, &rhs) {
                            max_modes = max_modes.max(usize::from(*cond_max));
                        }
                    }
                    (usize::from(spec.minimum), max_modes)
                }
            }
        } else if let Some(budget) = spec.pawprint_budget {
            let min_positive_cost = spec
                .mode_pawprint_costs
                .iter()
                .copied()
                .filter(|&c| c > 0)
                .min();
            let max_modes = if spec.allow_repeat {
                let max_by_budget = min_positive_cost.map_or(usize::from(budget), |c| {
                    usize::from(budget) / usize::from(c)
                });
                usize::from(spec.maximum).max(max_by_budget)
            } else {
                usize::from(spec.maximum)
                    .max(bodies.len())
                    .min(bodies.len())
            };
            (usize::from(spec.minimum), max_modes)
        } else {
            let mut max_modes = usize::from(spec.maximum);
            if let Some((cond, cond_max)) = &spec.conditional_maximum {
                let lhs = self.resolve_value_expr_at(actor, &cond.left, None)?;
                let rhs = self.resolve_value_expr_at(actor, &cond.right, None)?;
                if cond.comparison.evaluate(&lhs, &rhs) {
                    max_modes = max_modes.max(usize::from(*cond_max));
                }
            }
            (usize::from(spec.minimum), max_modes)
        };
        let bounds = if bonus_max_modes > 0 {
            let boosted = bounds.1.saturating_add(usize::from(bonus_max_modes));
            let capped = if spec.allow_repeat {
                boosted
            } else {
                boosted.min(bodies.len())
            };
            (bounds.0, capped)
        } else {
            bounds
        };
        let is_random = spec.random
            || matches!(
                spec.dynamic_count.as_deref(),
                Some(crate::program::DynamicModalCount::Random(_))
            );
        let random_choices_owned: Vec<CastMode>;
        let effective_choices: &[CastMode] = if is_random && !entwined && !bodies.is_empty() {
            let want = bounds.0.max(1).min(bounds.1.max(1));
            let avail: Vec<u8> = (0..bodies.len())
                .filter_map(|i| u8::try_from(i).ok())
                .collect();
            let picked_indices = self.pick_random_mode_indices(
                want,
                &avail,
                spec.allow_repeat,
                actor,
                source.object.raw(),
            );
            let prot = super::protection::ProtectionSource::from(source).with_controller(actor);
            let mut built = Vec::with_capacity(picked_indices.len());
            for mode_idx in picked_indices {
                if let Some(existing) = choices.iter().find(|c| c.mode == mode_idx) {
                    built.push(existing.clone());
                } else {
                    let body = bodies[usize::from(mode_idx)];
                    let auto_target = if *body.target == BodyTarget::None {
                        None
                    } else {
                        self.first_legal_mode_target(body, actor, &prot, current)
                    };
                    built.push(CastMode {
                        mode: mode_idx,
                        target: auto_target,
                        targets: Vec::new(),
                    });
                }
            }
            random_choices_owned = built;
            &random_choices_owned
        } else {
            choices
        };
        if !entwined && let Some(budget) = spec.pawprint_budget {
            let mut total_pawprints: usize = 0;
            for choice in effective_choices {
                let cost = spec
                    .mode_pawprint_costs
                    .get(usize::from(choice.mode))
                    .copied()
                    .ok_or(EffectError::InvalidCastResource)?;
                total_pawprints = total_pawprints.saturating_add(usize::from(cost));
            }
            if total_pawprints > usize::from(budget) {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let (effective_bounds, effective_allow_repeat) = if !entwined
            && let Some(no_repeat) = self.choose_any_number_of_modes_for(current, actor)
        {
            (
                (1usize.min(bodies.len()), bodies.len()),
                if no_repeat { false } else { spec.allow_repeat },
            )
        } else {
            (bounds, spec.allow_repeat)
        };
        let multi_ctx = ModalMultiTargetContext {
            mode_slots: if is_random && !entwined {
                None
            } else {
                mode_slots
            },
            actor,
            source_ctx: TargetSourceContext {
                id: Some(source.object),
                names: Some(&source.current_names),
                related_player: None,
            },
            protection: super::protection::ProtectionSource::from(source).with_controller(actor),
            chosen_x,
            kicker_count,
            kicker_counts,
            target_division,
            evaluated: current,
            excluding_stack_entry: None,
        };
        let (body, modes, targets, multi_targets) = self.compose_modes_with_wrap(
            &bodies,
            effective_choices,
            effective_bounds,
            effective_allow_repeat,
            spec.prefix.as_deref(),
            spec.suffix.as_deref(),
            Some(&multi_ctx),
            |_, body, target| {
                !self.protected_target_in_window(
                    target,
                    &super::protection::ProtectionSource::from(source).with_controller(actor),
                    current,
                ) && self.legal_body_target_in(body, target, actor, current)
            },
        )?;
        if spec.distinct_targets
            && targets
                .iter()
                .map(|choice| choice.target)
                .collect::<BTreeSet<_>>()
                .len()
                != targets.len()
        {
            return Err(EffectError::IllegalTarget);
        }
        if matches!(
            spec.dynamic_count.as_deref(),
            Some(crate::program::DynamicModalCount::EachModeDifferentPlayer)
        ) {
            let mut seen_players = BTreeSet::new();
            for choice in &targets {
                if let TargetRef::Player(seat) = choice.target
                    && !seen_players.insert(seat)
                {
                    return Err(EffectError::IllegalTarget);
                }
            }
        }
        // CR 115.9 / 601.2c: Enforce Flagbearer-style must-target rules for every chosen mode.
        for m in &modes {
            if let Some(mode_body) = bodies.get(usize::from(m.printed))
                && !matches!(*mode_body.target, crate::program::BodyTarget::None)
            {
                let chosen_refs: Vec<TargetRef> = targets.iter().map(|c| c.target).collect();
                self.enforce_must_target_rules(
                    actor,
                    &chosen_refs,
                    &mode_body.target,
                    &multi_ctx.protection,
                    current,
                )?;
            }
        }
        Ok((body, modes, targets, multi_targets))
    }

    /// Deterministically pick `count` mode indices uniformly at random from `available`
    /// using the engine's revision-seeded PRNG.
    pub(super) fn pick_random_mode_indices(
        &self,
        count: usize,
        available: &[u8],
        allow_repeat: bool,
        actor: SeatId,
        salt: u64,
    ) -> Vec<u8> {
        if available.is_empty() || count == 0 {
            return Vec::new();
        }
        let mut pool = available.to_vec();
        let target_len = if allow_repeat {
            count
        } else {
            count.min(pool.len())
        };
        let mut out = Vec::with_capacity(target_len);
        let mut seed = self.revision
            ^ u64::from(actor.0).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ salt.wrapping_mul(0x517C_C1B7_2722_0A95);
        for _ in 0..target_len {
            if pool.is_empty() {
                break;
            }
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let idx = usize::try_from(seed % (pool.len() as u64)).unwrap_or(0);
            if allow_repeat {
                out.push(pool[idx]);
            } else {
                out.push(pool.remove(idx));
            }
        }
        out
    }

    fn first_legal_mode_target(
        &self,
        body: &ExecutableBody,
        actor: SeatId,
        protection: &super::protection::ProtectionSource,
        current: &EvaluatedCharacteristics,
    ) -> Option<TargetRef> {
        for &seat in self.window.participants() {
            let cand = TargetRef::Player(seat);
            if !self.protected_target_in_window(cand, protection, current)
                && self.legal_body_target_in(body, cand, actor, current)
            {
                return Some(cand);
            }
        }
        for card in self.window.cards().iter() {
            let cand = TargetRef::Object(card.id());
            if !self.protected_target_in_window(cand, protection, current)
                && self.legal_body_target_in(body, cand, actor, current)
            {
                return Some(cand);
            }
        }
        for stack_entry in self.window.entries() {
            let cand = TargetRef::Stack(stack_entry.id());
            if !self.protected_target_in_window(cand, protection, current)
                && self.legal_body_target_in(body, cand, actor, current)
            {
                return Some(cand);
            }
        }
        None
    }

    /// Resolve mode count bounds and optional deterministic random selection for a
    /// [`crate::program::TriggeredModes`] specification (`random` and `up_to_x`).
    #[allow(clippy::too_many_arguments)]
    #[allow(dead_code)]
    pub(super) fn select_triggered_modes(
        &self,
        spec: &crate::program::TriggeredModes,
        choices: &[CastMode],
        chosen_x: Option<&RulesInteger>,
        available_indices: &[u8],
        actor: SeatId,
        legal: impl Fn(u8, &ExecutableBody, TargetRef) -> bool,
    ) -> Result<(ExecutableBody, Vec<SelectedMode>, Vec<TargetChoice>), EffectError> {
        let bodies: Vec<&ExecutableBody> = spec.options.iter().collect();
        let bounds = if spec.up_to_x {
            let max_x = chosen_x
                .and_then(RulesInteger::to_usize)
                .unwrap_or_else(|| {
                    if spec.allow_repeat {
                        usize::from(u8::MAX)
                    } else {
                        bodies.len()
                    }
                });
            let capped = if spec.allow_repeat {
                max_x
            } else {
                max_x.min(bodies.len())
            };
            (0, capped)
        } else {
            let mut max_modes = usize::from(spec.maximum);
            if let Some((cond, cond_max)) = &spec.conditional_maximum {
                let lhs = self.resolve_value_expr_at(actor, &cond.left, None)?;
                let rhs = self.resolve_value_expr_at(actor, &cond.right, None)?;
                if cond.comparison.evaluate(&lhs, &rhs) {
                    max_modes = max_modes.max(usize::from(*cond_max));
                }
            }
            (usize::from(spec.minimum), max_modes)
        };
        let random_choices_owned: Vec<CastMode>;
        let effective_choices: &[CastMode] = if spec.random && !available_indices.is_empty() {
            let want = bounds.0.max(1).min(bounds.1.max(1));
            let picked =
                self.pick_random_mode_indices(want, available_indices, spec.allow_repeat, actor, 0);
            random_choices_owned = picked
                .into_iter()
                .map(|mode_idx| {
                    choices
                        .iter()
                        .find(|c| c.mode == mode_idx)
                        .cloned()
                        .unwrap_or(CastMode {
                            mode: mode_idx,
                            target: None,
                            targets: Vec::new(),
                        })
                })
                .collect();
            &random_choices_owned
        } else {
            choices
        };
        let (body, modes, targets, _) = self.compose_modes_with_wrap(
            &bodies,
            effective_choices,
            bounds,
            spec.allow_repeat,
            spec.prefix.as_deref(),
            spec.suffix.as_deref(),
            None,
            legal,
        )?;
        Ok((body, modes, targets))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn compose_modes_with_wrap(
        &self,
        bodies: &[&ExecutableBody],
        choices: &[CastMode],
        bounds: (usize, usize),
        allow_repeat: bool,
        prefix: Option<&ExecutableBody>,
        suffix: Option<&ExecutableBody>,
        multi_ctx: Option<&ModalMultiTargetContext<'_>>,
        legal: impl Fn(u8, &ExecutableBody, TargetRef) -> bool,
    ) -> Result<
        (
            ExecutableBody,
            Vec<SelectedMode>,
            Vec<TargetChoice>,
            ComposedModeMultiTargets,
        ),
        EffectError,
    > {
        if !(bounds.0..=bounds.1).contains(&choices.len()) {
            return Err(EffectError::InvalidCastResource);
        }
        let mut choices = choices.iter().cloned().enumerate().collect::<Vec<_>>();
        // Preserve announcement order between repeated instances of the same mode.
        choices.sort_by_key(|(_, choice)| choice.mode);
        if !allow_repeat
            && choices
                .windows(2)
                .any(|pair| pair[0].1.mode == pair[1].1.mode)
        {
            return Err(EffectError::InvalidCastResource);
        }
        let mut modes = Vec::new();
        let mut instructions = Vec::new();
        let mut targets = Vec::new();
        let mut multi_targets = ComposedModeMultiTargets::default();
        let mut next_clause_id: u32 = 0;
        let mut next_spec_slot: u8 = 0;
        let append_shifted = |ops: &[Instruction], out: &mut Vec<Instruction>| {
            let start = out.len();
            for mut op in ops.iter().cloned() {
                if let Ok(shift) = isize::try_from(start) {
                    op.shift_jumps(shift, 0);
                }
                out.push(op);
            }
        };
        if let Some(pre) = prefix {
            append_shifted(&pre.instructions, &mut instructions);
        }
        for (announcement, choice) in choices {
            let body = *bodies
                .get(usize::from(choice.mode))
                .ok_or(EffectError::InvalidCastResource)?;
            if body
                .instructions
                .iter()
                .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
            {
                if choice.target.is_some() {
                    return Err(EffectError::UnexpectedTarget);
                }
                let base_offset = instructions.len();
                let next_target_id =
                    u32::try_from(targets.len()).map_err(|_| EffectError::InconsistentProgram)?;
                let (expanded_ops, expanded_segments, expanded_targets) = self
                    .expand_fixed_clauses_rebased(
                        body,
                        &choice.targets,
                        base_offset,
                        next_target_id,
                        next_clause_id,
                        choice.mode,
                        true,
                        |clause, target| legal(choice.mode, clause, target),
                    )?;
                let added_clauses = u32::try_from(
                    expanded_segments
                        .iter()
                        .filter(|seg| seg.clause.is_some())
                        .count(),
                )
                .map_err(|_| EffectError::InconsistentProgram)?;
                next_clause_id = next_clause_id
                    .checked_add(added_clauses)
                    .ok_or(EffectError::InconsistentProgram)?;
                instructions.extend(expanded_ops);
                if expanded_segments.is_empty() {
                    modes.push(SelectedMode {
                        printed: choice.mode,
                        reported: true,
                        clause: None,
                        extra_clauses: Vec::new(),
                        multi_target_clauses: Vec::new(),
                        multi_target_slots: Vec::new(),
                        multi_target_constraints: Vec::new(),
                        extra_targets: Vec::new(),
                        start: base_offset,
                        end: instructions.len(),
                        target: None,
                    });
                } else {
                    modes.extend(expanded_segments);
                }
                targets.extend(expanded_targets);
                continue;
            }
            if let BodyTarget::MultiTarget(multi_spec) = &*body.target {
                let ctx = multi_ctx.ok_or(EffectError::InconsistentProgram)?;
                if choice.target.is_some() && !choice.targets.is_empty() {
                    return Err(EffectError::UnexpectedTarget);
                }
                let flat_targets: Vec<TargetRef> = if let Some(single) = choice.target {
                    vec![single]
                } else {
                    choice.targets
                };
                let repartitioned;
                let per_slot_targets = if let Some(slots) =
                    ctx.mode_slots.and_then(|slots| slots.get(&announcement))
                {
                    if slots.iter().flatten().ne(flat_targets.iter()) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    slots.as_slice()
                } else {
                    repartitioned = self.partition_flat_multi_targets(
                        multi_spec,
                        &flat_targets,
                        ctx.actor,
                        ctx.source_ctx,
                        &ctx.protection,
                        ctx.chosen_x,
                        ctx.kicker_count,
                        ctx.kicker_counts,
                        ctx.evaluated,
                        ctx.excluding_stack_entry,
                    )?;
                    repartitioned.as_slice()
                };
                let mode_division = if multi_spec.division_slot.is_some() {
                    ctx.target_division
                } else {
                    &[]
                };
                let captured = self.validate_and_capture_multi_targets(
                    multi_spec,
                    per_slot_targets,
                    mode_division,
                    ctx.actor,
                    ctx.source_ctx,
                    &ctx.protection,
                    ctx.chosen_x,
                    ctx.kicker_count,
                    ctx.kicker_counts,
                    ctx.evaluated,
                    ctx.excluding_stack_entry,
                )?;
                let base_target_id =
                    u32::try_from(targets.len()).map_err(|_| EffectError::InconsistentProgram)?;
                let base_clause_id = next_clause_id;
                let base_spec_slot = next_spec_slot;

                let added_clauses = u32::try_from(captured.clauses.len())
                    .map_err(|_| EffectError::InconsistentProgram)?;
                next_clause_id = next_clause_id
                    .checked_add(added_clauses)
                    .ok_or(EffectError::InconsistentProgram)?;
                let added_spec_slots = u8::try_from(multi_spec.slots.len())
                    .map_err(|_| EffectError::InconsistentProgram)?;
                next_spec_slot = next_spec_slot
                    .checked_add(added_spec_slots)
                    .ok_or(EffectError::InconsistentProgram)?;

                let mut rebased_clauses = Vec::with_capacity(captured.clauses.len());
                let mut mode_clause_ids = Vec::with_capacity(captured.clauses.len());
                for mut c in captured.clauses {
                    c.id = TargetClauseId(
                        base_clause_id
                            .checked_add(c.id.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    mode_clause_ids.push(c.id);
                    rebased_clauses.push(c);
                }

                let mut bound = Vec::with_capacity(captured.choices.len());
                for mut ch in captured.choices {
                    ch.id = TargetId(
                        base_target_id
                            .checked_add(ch.id.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    ch.clause = TargetClauseId(
                        base_clause_id
                            .checked_add(ch.clause.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    bound.push((ch.id, body.target.as_ref().clone()));
                    targets.push(ch);
                }

                for (cid, bind_to) in captured.slot_bindings {
                    let rebased_cid = TargetClauseId(
                        base_clause_id
                            .checked_add(cid.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    multi_targets.slot_bindings.push((rebased_cid, bind_to));
                }
                for mut sc in captured.slot_clauses {
                    sc.clause_id = TargetClauseId(
                        base_clause_id
                            .checked_add(sc.clause_id.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    sc.spec_slot_index = base_spec_slot
                        .checked_add(sc.spec_slot_index)
                        .ok_or(EffectError::InconsistentProgram)?;
                    for rel in &mut sc.relations {
                        *rel = rel
                            .checked_shift_slot(base_spec_slot)
                            .ok_or(EffectError::InconsistentProgram)?;
                    }
                    multi_targets.slot_clauses.push(sc);
                }
                for (tid, lki) in captured.slot_target_lki {
                    let rebased_tid = TargetId(
                        base_target_id
                            .checked_add(tid.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    multi_targets.slot_target_lki.insert(rebased_tid, lki);
                }
                for (tid, share) in captured.target_division {
                    let rebased_tid = TargetId(
                        base_target_id
                            .checked_add(tid.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    multi_targets.target_division.insert(rebased_tid, share);
                }
                for (tid, seat) in captured.target_controllers {
                    let rebased_tid = TargetId(
                        base_target_id
                            .checked_add(tid.0)
                            .ok_or(EffectError::InconsistentProgram)?,
                    );
                    multi_targets.target_controllers.insert(rebased_tid, seat);
                }
                if captured.selected_at_random {
                    multi_targets.selected_at_random = true;
                }

                let mut clause_iter = rebased_clauses.into_iter();
                let first_clause = clause_iter.next();
                let extra_clauses: Vec<TargetClause> = clause_iter.collect();
                let mut bound_iter = bound.into_iter();
                let first_target = bound_iter.next();
                let extra_targets: Vec<(TargetId, BodyTarget)> = bound_iter.collect();
                let start = instructions.len();
                append_shifted(&body.instructions, &mut instructions);
                modes.push(SelectedMode {
                    printed: choice.mode,
                    reported: true,
                    clause: first_clause,
                    extra_clauses,
                    multi_target_clauses: mode_clause_ids,
                    multi_target_slots: multi_spec
                        .slots
                        .iter()
                        .map(|s| (s.bind_to, s.kind))
                        .collect(),
                    multi_target_constraints: multi_spec.constraints.clone(),
                    extra_targets,
                    start,
                    end: instructions.len(),
                    target: first_target,
                });
                continue;
            }
            let mut bound = Vec::new();
            let mut clause = None;
            if *body.target == BodyTarget::None {
                if choice.target.is_some() || !choice.targets.is_empty() {
                    return Err(EffectError::UnexpectedTarget);
                }
            } else {
                let (minimum, maximum, selections) =
                    if let Some((minimum, maximum)) = body.permanent_target_bounds() {
                        if choice.target.is_some() {
                            return Err(EffectError::UnexpectedTarget);
                        }
                        (minimum, maximum, choice.targets)
                    } else {
                        if !choice.targets.is_empty() {
                            return Err(EffectError::UnexpectedTarget);
                        }
                        (
                            1,
                            1,
                            vec![choice.target.ok_or(EffectError::TargetRequired)?],
                        )
                    };
                if !(minimum..=maximum).contains(&selections.len())
                    || selections.iter().collect::<BTreeSet<_>>().len() != selections.len()
                {
                    return Err(EffectError::InvalidCastResource);
                }
                if body.has_multi_target_constraints() {
                    let evaluated = self.evaluated_characteristics()?;
                    self.validate_multi_target_constraints(body, &selections, &evaluated)?;
                }
                let clause_id = TargetClauseId(next_clause_id);
                next_clause_id = next_clause_id
                    .checked_add(1)
                    .ok_or(EffectError::InconsistentProgram)?;
                clause = Some(TargetClause {
                    id: clause_id,
                    minimum,
                    maximum,
                });
                for target in selections {
                    if !legal(choice.mode, body, target) {
                        return Err(EffectError::IllegalTarget);
                    }
                    let id = TargetId(
                        u32::try_from(targets.len())
                            .map_err(|_| EffectError::InconsistentProgram)?,
                    );
                    targets.push(TargetChoice {
                        id,
                        clause: clause_id,
                        target,
                    });
                    bound.push((id, body.target.as_ref().clone()));
                }
                // CR 601.2d: Record cast-time target division for modal modes that divide counters
                // or damage across a single non-MultiTarget target clause (e.g. Abzan Charm).
                if let Some(ctx) = multi_ctx {
                    let division_total: Option<RulesInteger> =
                        body.target_division_total().or_else(|| {
                            let expr = body.target_division_expr()?;
                            let val = if expr.is_chosen_x() {
                                ctx.chosen_x.cloned().unwrap_or_else(|| 0.into())
                            } else {
                                let wctx = crate::characteristics::WorldEvalCtx {
                                    active_player: self.window.active_player(),
                                    step: self.current_step,
                                    participants: self.window.participants(),
                                    life: Some(&self.life),
                                    combat: self.combat.as_ref(),
                                    cards: self.window.cards(),
                                    programs: &self.programs,
                                    state: &self.characteristics,
                                    objects: &ctx.evaluated.objects,
                                    source: ctx.source_ctx.id?,
                                    controller: ctx.actor,
                                    name_rules: &self.name_rules,
                                    trigger_subject: None,
                                    related_player: ctx.source_ctx.related_player,
                                    defending_player: None,
                                    mana: Some(&self.mana),
                                };
                                crate::characteristics::eval_world_value_expr(&wctx, expr)
                            };
                            Some(val.max(0.into()))
                        });
                    if let Some(total) = division_total {
                        let shares = ctx.target_division;
                        if shares.is_empty() && bound.len() == 1 && total.is_positive() {
                            multi_targets.target_division.insert(bound[0].0, total);
                        } else {
                            if !total.is_divided_between(bound.len(), shares) {
                                return Err(EffectError::InvalidCastResource);
                            }
                            for ((id, _), share) in bound.iter().zip(shares.iter().cloned()) {
                                multi_targets.target_division.insert(*id, share);
                            }
                        }
                    }
                }
            }
            let mut bound = bound.into_iter();
            let target = bound.next();
            let start = instructions.len();
            append_shifted(&body.instructions, &mut instructions);
            modes.push(SelectedMode {
                printed: choice.mode,
                reported: true,
                clause,
                extra_clauses: Vec::new(),
                multi_target_clauses: Vec::new(),
                multi_target_slots: Vec::new(),
                multi_target_constraints: Vec::new(),
                extra_targets: bound.collect(),
                start,
                end: instructions.len(),
                target,
            });
        }
        if let Some(post) = suffix {
            append_shifted(&post.instructions, &mut instructions);
        }
        Ok((
            ExecutableBody::new(BodyTarget::None, instructions),
            modes,
            targets,
            multi_targets,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_fixed_clauses_rebased(
        &self,
        body: &ExecutableBody,
        choices: &[TargetRef],
        base_offset: usize,
        next_target_id: u32,
        next_clause_id: u32,
        printed_mode: u8,
        report_first: bool,
        legal: impl Fn(&ExecutableBody, TargetRef) -> bool,
    ) -> Result<ResolvedModeSelection, EffectError> {
        let fights = body.instructions.iter().any(|op| {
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
        if fights && matches!(choices, [first, second] if first == second) {
            return Err(EffectError::IllegalTarget);
        }
        let shared_action = fights
            || body.instructions.iter().any(|op| {
                matches!(
                    op,
                    Instruction::DealDamage(spec)
                        if matches!(
                            spec.recipients,
                            crate::toolbox::DamageTargetQuery::CreaturePowerToOther { .. }
                        )
                )
            });
        let clause_bounds = |clause: &ExecutableBody| -> (usize, usize) {
            clause
                .permanent_target_bounds()
                .unwrap_or(if clause.is_up_to_one_target() {
                    (0, 1)
                } else {
                    (1, 1)
                })
        };
        let mut mandatory_after = vec![0usize; body.instructions.len()];
        let mut optional_after = vec![0usize; body.instructions.len()];
        let mut mand = 0usize;
        let mut opt = 0usize;
        for (idx, op) in body.instructions.iter().enumerate().rev() {
            mandatory_after[idx] = mand;
            optional_after[idx] = opt;
            if let Instruction::FixedTargetClause(clause) = op {
                let (min, max) = clause_bounds(clause);
                mand += min;
                opt += max.saturating_sub(min);
            }
        }
        let first_types = body.instructions.iter().find_map(|op| match op {
            Instruction::FixedTargetClause(c) => match &*c.target {
                BodyTarget::Object {
                    filter: crate::program::ObjectFilter::Clause(f),
                    ..
                } => Some(f.any_types),
                _ => None,
            },
            _ => None,
        });
        let choices_original = choices;
        let mut choices = choices.iter();
        let mut instructions = Vec::new();
        let mut segments = Vec::new();
        let mut targets = Vec::new();
        let mut old_to_new = Vec::with_capacity(body.instructions.len() + 1);
        let mut outer_indices = Vec::new();
        let mut first_target_controller: Option<SeatId> = None;
        for (idx, op) in body.instructions.iter().enumerate() {
            old_to_new.push(base_offset + instructions.len());
            if let Instruction::FixedTargetClause(clause) = op {
                let mut bound_clause = (**clause).clone();
                if let BodyTarget::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    filter,
                } = &mut *bound_clause.target
                    && filter.uses_first_target_controller()
                {
                    let seat = first_target_controller.ok_or(EffectError::IllegalTarget)?;
                    *filter = filter.bind_first_target_controller(seat);
                }
                if bound_clause.shares_first_target_type()
                    && let Some(&TargetRef::Object(first)) = choices_original.first()
                    && let Some(TargetRef::Object(candidate)) = choices.as_slice().first()
                    && !targets.is_empty()
                {
                    let evaluated = self.evaluated_characteristics()?;
                    let first_object = evaluated.get(first).ok_or(EffectError::IllegalTarget)?;
                    let mask = first_object
                        .current_types
                        .iter()
                        .filter(|&&kind| {
                            first_types.is_none_or(|allowed| {
                                allowed == crate::program::CardTypeMask::EMPTY
                                    || allowed.contains(kind)
                            })
                        })
                        .fold(crate::program::CardTypeMask::EMPTY, |m, &kind| {
                            m.union(crate::program::CardTypeMask::from_card_type(kind))
                        });
                    if bound_clause.bind_shared_target_types(mask)
                        && (first == *candidate || mask == crate::program::CardTypeMask::EMPTY)
                    {
                        return Err(EffectError::IllegalTarget);
                    }
                }
                let (min, max) = clause_bounds(clause);
                let mut chosen_targets = Vec::with_capacity(max.min(8));
                for _ in 0..min {
                    let target = *choices.next().ok_or(EffectError::TargetRequired)?;
                    if !legal(&bound_clause, target) || chosen_targets.contains(&target) {
                        return Err(EffectError::IllegalTarget);
                    }
                    chosen_targets.push(target);
                }
                while chosen_targets.len() < max {
                    let rem = choices.as_slice();
                    if rem.len() <= mandatory_after[idx] {
                        break;
                    }
                    let candidate = rem[0];
                    if !legal(&bound_clause, candidate) || chosen_targets.contains(&candidate) {
                        if rem.len() <= mandatory_after[idx] + optional_after[idx] {
                            break;
                        }
                        return Err(EffectError::IllegalTarget);
                    }
                    let target = *choices.next().ok_or(EffectError::TargetRequired)?;
                    chosen_targets.push(target);
                }
                if chosen_targets.is_empty() {
                    continue;
                }
                if bound_clause.has_multi_target_constraints() {
                    let evaluated = self.evaluated_characteristics()?;
                    self.validate_multi_target_constraints(
                        &bound_clause,
                        &chosen_targets,
                        &evaluated,
                    )?;
                }
                if first_target_controller.is_none() {
                    first_target_controller = match chosen_targets[0] {
                        TargetRef::Player(seat) => Some(seat),
                        TargetRef::Object(id) => self
                            .evaluated_characteristics()
                            .ok()
                            .and_then(|ev| ev.get(id).and_then(|p| p.controller))
                            .or_else(|| {
                                self.window.cards().get(id).and_then(GameObject::controller)
                            }),
                        _ => None,
                    };
                }
                let clause_ord =
                    u32::try_from(segments.len()).map_err(|_| EffectError::InvalidCastResource)?;
                let clause_id = TargetClauseId(
                    next_clause_id
                        .checked_add(clause_ord)
                        .ok_or(EffectError::InvalidCastResource)?,
                );
                let mut bound_ids = Vec::with_capacity(chosen_targets.len());
                for target in chosen_targets {
                    let local_ord = u32::try_from(targets.len())
                        .map_err(|_| EffectError::InvalidCastResource)?;
                    let id = TargetId(
                        next_target_id
                            .checked_add(local_ord)
                            .ok_or(EffectError::InvalidCastResource)?,
                    );
                    targets.push(TargetChoice {
                        id,
                        clause: clause_id,
                        target,
                    });
                    bound_ids.push((id, bound_clause.target.as_ref().clone()));
                }
                let mut bound_iter = bound_ids.into_iter();
                let first_bound = bound_iter.next();
                let extra_targets: Vec<_> = bound_iter.collect();
                let start = base_offset + instructions.len();
                if shared_action {
                    instructions.push(Instruction::Jump {
                        destination: start + 1,
                    });
                } else {
                    let shift =
                        isize::try_from(start).map_err(|_| EffectError::InconsistentProgram)?;
                    for mut cloned in bound_clause.instructions.iter().cloned() {
                        cloned.shift_jumps(shift, 0);
                        instructions.push(cloned);
                    }
                }
                segments.push(SelectedMode {
                    printed: printed_mode,
                    reported: report_first && segments.is_empty(),
                    clause: Some(TargetClause {
                        id: clause_id,
                        minimum: min,
                        maximum: max,
                    }),
                    extra_clauses: Vec::new(),
                    multi_target_clauses: Vec::new(),
                    multi_target_slots: Vec::new(),
                    multi_target_constraints: Vec::new(),
                    extra_targets,
                    start,
                    end: base_offset + instructions.len(),
                    target: first_bound,
                });
            } else {
                outer_indices.push(instructions.len());
                instructions.push(op.clone());
            }
        }
        old_to_new.push(base_offset + instructions.len());
        let remap = |dest: &mut usize| {
            if let Some(&mapped) = old_to_new.get(*dest) {
                *dest = mapped;
            }
        };
        for idx in outer_indices {
            match &mut instructions[idx] {
                Instruction::MutatePlayer(spec) => match &mut spec.op {
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::FlipCoins {
                            lose_destination: Some(destination),
                            ..
                        },
                    ) => remap(destination),
                    crate::toolbox::PlayerMutation::OfferSourceCounters {
                        placed_destination,
                        declined_destination,
                        ..
                    } => {
                        remap(placed_destination);
                        remap(declined_destination);
                    }
                    _ => {}
                },
                Instruction::BranchCondition { destination, .. }
                | Instruction::Jump { destination } => remap(destination),
                Instruction::PromptChoice(spec) => {
                    if let Some((_, paid_destination, declined_destination)) =
                        spec.as_mana_payment_mut()
                    {
                        remap(paid_destination);
                        remap(declined_destination);
                    }
                }
                _ => {}
            }
        }
        if choices.next().is_some() {
            return Err(EffectError::UnexpectedTarget);
        }
        Ok((instructions, segments, targets))
    }

    pub(super) fn expand_fixed_clauses(
        &self,
        body: &ExecutableBody,
        choices: &[TargetRef],
        actor: SeatId,
        current: &EvaluatedCharacteristics,
        source: &ObjectCharacteristics,
    ) -> Result<(ExecutableBody, Vec<SelectedMode>, Vec<TargetChoice>), EffectError> {
        let mut bound_body = body.clone();
        for op in &mut bound_body.instructions {
            if let Instruction::FixedTargetClause(clause) = op {
                *clause.target = clause.target.clone().with_ability_source(source.object);
            }
        }
        let (instructions, segments, targets) = self.expand_fixed_clauses_rebased(
            &bound_body,
            choices,
            0,
            0,
            0,
            0,
            false,
            |clause, target| {
                let source_ctx = TargetSourceContext {
                    id: Some(source.object),
                    names: Some(&source.current_names),
                    related_player: None,
                };
                !self.protected_target_in_window(
                    target,
                    &super::protection::ProtectionSource::from(source).with_controller(actor),
                    current,
                ) && self
                    .legal_body_target_in_with_source(clause, target, actor, source_ctx, current)
            },
        )?;
        Ok((
            ExecutableBody::new(BodyTarget::None, instructions),
            segments,
            targets,
        ))
    }

    pub(super) fn legal_linked_target_refs(
        &self,
    ) -> Result<Option<(ObjectId, TargetRef)>, EffectError> {
        let assessment = self
            .window
            .target_assessment()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let (first_id, second_id) = self
            .resolution_cursor()
            .and_then(|cursor| {
                let modes = self.stack_modes(cursor.entry);
                let mut prior = modes
                    .iter()
                    .filter(|mode| mode.end <= cursor.instruction)
                    .filter_map(|mode| mode.target.as_ref().map(|(tid, _)| *tid))
                    .rev();
                let second = prior.next()?;
                let first = prior.next()?;
                Some((first, second))
            })
            .unwrap_or((TargetId(0), TargetId(1)));
        let first = assessment
            .get(first_id)
            .filter(|row| row.legality == TargetLegality::Legal)
            .and_then(|row| match row.choice.target {
                TargetRef::Object(object) => Some(object),
                _ => None,
            });
        let second = assessment
            .get(second_id)
            .filter(|row| row.legality == TargetLegality::Legal)
            .map(|row| row.choice.target);
        Ok(first.zip(second))
    }

    pub(super) fn legal_linked_targets(&self) -> Result<Option<(ObjectId, ObjectId)>, EffectError> {
        let Some((first, TargetRef::Object(second))) = self.legal_linked_target_refs()? else {
            return Ok(None);
        };
        Ok(Some((first, second)))
    }

    pub(super) fn stack_modes(&self, entry: StackEntryId) -> &[SelectedMode] {
        match self.payloads.get(&entry) {
            Some(StackPayload::Instructions(payload)) => &payload.modes,
            _ => &[],
        }
    }

    /// Compute the repeated extra costs required by `SpellModes::escalate_extra_costs`
    /// for `chosen_mode_count` chosen modes (one copy of each extra cost per mode beyond the first).
    #[must_use]
    pub fn escalate_extra_costs_for_modes(
        spec: &crate::program::SpellModes,
        chosen_mode_count: usize,
    ) -> Vec<crate::activated::ExtraActivationCost> {
        let extra_modes = chosen_mode_count.saturating_sub(1);
        if extra_modes == 0 || spec.escalate_extra_costs.is_empty() {
            return Vec::new();
        }
        let mut out =
            Vec::with_capacity(spec.escalate_extra_costs.len().saturating_mul(extra_modes));
        for _ in 0..extra_modes {
            out.extend(spec.escalate_extra_costs.iter().cloned());
        }
        out
    }

    /// Printed indices in resolution order, including repeated chosen modes.
    pub fn chosen_spell_modes(&self, entry: StackEntryId) -> impl Iterator<Item = u8> + '_ {
        self.stack_modes(entry)
            .iter()
            .filter(|mode| mode.reported)
            .map(|mode| mode.printed)
    }

    /// If `entry` selected one or more true modes (CR 700.2), record a `ChoiceCategory::Modal`
    /// entry in `choice_history` and return the corresponding `RulesOccurrence::ChoiceMade` so
    /// dilemma / modal-choice triggers and per-turn counters observe it.
    pub(super) fn record_modal_choice_if_any(
        &mut self,
        entry: StackEntryId,
        chooser: SeatId,
        source: Option<ObjectId>,
    ) -> Option<crate::occurrence::RulesOccurrence> {
        let option_indices: Vec<u8> = self.chosen_spell_modes(entry).collect();
        if option_indices.is_empty() {
            return None;
        }
        let chosen_count = option_indices.len();
        let count = self
            .characteristics
            .modal_choices_this_turn
            .entry(chooser)
            .or_insert(0);
        *count = count.saturating_add(1);
        self.choice_history.push(crate::toolbox::ChoiceRecord {
            turn: self.current_turn_number,
            chooser,
            source,
            category: crate::toolbox::ChoiceCategory::Modal,
            option_indices: option_indices.clone(),
            chosen_count,
        });
        Some(crate::occurrence::RulesOccurrence::ChoiceMade {
            chooser,
            source,
            category: crate::toolbox::ChoiceCategory::Modal,
            option_indices,
            chosen_count,
        })
    }

    pub(super) fn mode_target_contract(
        &self,
        entry: StackEntryId,
        target: TargetId,
    ) -> Option<BodyTarget> {
        self.stack_modes(entry)
            .iter()
            .flat_map(SelectedMode::targets)
            .find_map(|(id, kind)| (id == target).then_some(kind))
    }

    pub(super) fn instruction_mode(
        &self,
        entry: StackEntryId,
        instruction: usize,
    ) -> Option<&SelectedMode> {
        self.stack_modes(entry)
            .iter()
            .find(|mode| (mode.start..mode.end).contains(&instruction))
    }

    pub(super) fn instruction_target<'a>(
        &self,
        entry: &'a crate::stack_window::StackEntry,
    ) -> Result<&'a BoundTarget, EffectError> {
        self.instruction_target_at(entry, self.instruction_index())
    }

    pub(super) fn instruction_target_at<'a>(
        &self,
        entry: &'a crate::stack_window::StackEntry,
        instruction: Option<usize>,
    ) -> Result<&'a BoundTarget, EffectError> {
        let targets = entry.targets().targets();
        if let Some(mode) = instruction.and_then(|index| self.instruction_mode(entry.id(), index)) {
            let (id, _) = mode
                .target
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?;
            return targets
                .iter()
                .find(|bound| bound.choice().id == *id)
                .ok_or(EffectError::InconsistentProgram);
        }
        let [bound] = targets else {
            return Err(EffectError::InconsistentProgram);
        };
        Ok(bound)
    }

    pub(super) fn mode_target_illegal(&self, entry: StackEntryId, index: usize) -> bool {
        self.instruction_mode(entry, index)
            .filter(|mode| mode.target.is_some())
            .is_some_and(|mode| {
                mode.targets().all(|(id, _)| {
                    self.window
                        .target_assessment()
                        .and_then(|assessment| assessment.get(id))
                        .is_some_and(|result| result.legality != TargetLegality::Legal)
                })
            })
    }
}
