//! `PromptChoice` domain resolution, reply application, choice history, and `ChoiceMade` events.

use crate::{
    characteristics::Color,
    effects::{EffectError, EffectWindow},
    land::LandType,
    mana::ManaType,
    object_identity::ObjectId,
    occurrence::{EventCause, RulesJournal, RulesOccurrence},
    priority::SeatId,
    program::{CardType, ColorMask, PlaneswalkerSubtype},
    stack_window::StackEntry,
    toolbox::{
        ChoiceCategory, ChoiceRecord, ExecValue, PromptChoiceReply, PromptChoiceSpec, PromptDomain,
        ResolvedPromptDomain, SelectionConstraint, SubtypeChoiceKind, TagKey, TagValue,
    },
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

fn color_mask_to_mana_set(mask: ColorMask) -> BTreeSet<ManaType> {
    let effective = if mask.is_empty() {
        ColorMask::ALL
    } else {
        mask
    };
    let mut out = BTreeSet::new();
    if effective.contains(Color::White) {
        out.insert(ManaType::White);
    }
    if effective.contains(Color::Blue) {
        out.insert(ManaType::Blue);
    }
    if effective.contains(Color::Black) {
        out.insert(ManaType::Black);
    }
    if effective.contains(Color::Red) {
        out.insert(ManaType::Red);
    }
    if effective.contains(Color::Green) {
        out.insert(ManaType::Green);
    }
    out
}

fn mana_to_color_mask(mana: ManaType) -> ColorMask {
    match mana {
        ManaType::White => ColorMask::WHITE,
        ManaType::Blue => ColorMask::BLUE,
        ManaType::Black => ColorMask::BLACK,
        ManaType::Red => ColorMask::RED,
        ManaType::Green => ColorMask::GREEN,
        ManaType::Colourless => ColorMask::EMPTY,
    }
}

fn try_match_card_type(
    obj_idx: usize,
    type_sets: &[&BTreeSet<CardType>],
    visited: &mut BTreeSet<CardType>,
    matched: &mut BTreeMap<CardType, usize>,
) -> bool {
    let Some(types) = type_sets.get(obj_idx) else {
        return false;
    };
    for &card_type in *types {
        if !visited.insert(card_type) {
            continue;
        }
        let can_claim = match matched.get(&card_type).copied() {
            None => true,
            Some(prev_idx) => try_match_card_type(prev_idx, type_sets, visited, matched),
        };
        if can_claim {
            matched.insert(card_type, obj_idx);
            return true;
        }
    }
    false
}

pub(super) struct ChoiceEventMeta {
    pub(super) chooser: SeatId,
    pub(super) category: ChoiceCategory,
    pub(super) option_indices: Vec<u8>,
    pub(super) chosen_count: usize,
}

impl EffectWindow {
    pub(in crate::effects) fn satisfies_selection_constraint(
        &self,
        ids: &[ObjectId],
        constraint: SelectionConstraint,
    ) -> Result<bool, EffectError> {
        if ids.is_empty() {
            return Ok(true);
        }
        if ids.len() == 1
            && !matches!(
                constraint,
                SelectionConstraint::MinDistinctCardTypes(_)
                    | SelectionConstraint::MaxTotalManaValue(_)
            )
        {
            return Ok(true);
        }
        let evaluated = self.evaluated_characteristics()?;
        let mut objects = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(obj) = evaluated.get(id) else {
                return Ok(false);
            };
            objects.push(obj);
        }
        Ok(match constraint {
            SelectionConstraint::DistinctNames => {
                for (i, left) in objects.iter().enumerate() {
                    for right in &objects[i + 1..] {
                        if self
                            .name_rules
                            .shares_name(&left.current_names, &right.current_names)
                        {
                            return Ok(false);
                        }
                    }
                }
                true
            }
            SelectionConstraint::DistinctManaValues => {
                let mut seen = BTreeSet::new();
                for obj in &objects {
                    let mv = self
                        .permanent_mana_value(obj.object)
                        .unwrap_or_else(|| obj.defined.mana_value.clone());
                    if !seen.insert(mv) {
                        return Ok(false);
                    }
                }
                true
            }
            SelectionConstraint::DistinctPowers => {
                let mut seen = BTreeSet::new();
                for obj in &objects {
                    let Some(power) = obj
                        .power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone())
                        .or_else(|| {
                            obj.defined
                                .printed_pt
                                .as_ref()
                                .map(|pt| pt.baseline().power)
                        })
                    else {
                        return Ok(false);
                    };
                    if !seen.insert(power) {
                        return Ok(false);
                    }
                }
                true
            }
            SelectionConstraint::SharedCardType => {
                let mut shared = objects[0].current_types.clone();
                for obj in &objects[1..] {
                    shared.retain(|ty| obj.current_types.contains(ty));
                    if shared.is_empty() {
                        return Ok(false);
                    }
                }
                !shared.is_empty()
            }
            SelectionConstraint::DistinctCardTypes => {
                let type_sets: Vec<&BTreeSet<CardType>> =
                    objects.iter().map(|obj| &obj.current_types).collect();
                let mut matched = BTreeMap::new();
                for (obj_idx, types) in type_sets.iter().enumerate() {
                    if types.is_empty() {
                        return Ok(false);
                    }
                    let mut visited = BTreeSet::new();
                    if !try_match_card_type(obj_idx, &type_sets, &mut visited, &mut matched) {
                        return Ok(false);
                    }
                }
                true
            }
            SelectionConstraint::MinDistinctCardTypes(min_types) => {
                let mut all_types = BTreeSet::new();
                for obj in &objects {
                    all_types.extend(obj.current_types.iter().copied());
                }
                all_types.len() >= usize::from(min_types)
            }
            SelectionConstraint::MaxTotalManaValue(max_mv) => {
                let total = objects.iter().fold(RulesInteger::from(0), |acc, obj| {
                    acc.plus(&obj.defined.mana_value)
                });
                total <= RulesInteger::from(i64::from(max_mv))
            }
        })
    }

    pub(super) fn satisfies_max_total_power(
        &self,
        entry: &StackEntry,
        ids: &[ObjectId],
        max_total_power: &crate::program::ValueExpr,
    ) -> Result<bool, EffectError> {
        if ids.is_empty() {
            return Ok(true);
        }
        let limit = self.resolve_value_expr_with_source(
            entry.controller(),
            max_total_power,
            self.resolution_cursor(),
            self.entry_source_object(Some(entry)),
        )?;
        Ok(self
            .selection_total_power(ids)?
            .is_some_and(|total| total <= limit))
    }

    pub(in crate::effects) fn selection_total_power(
        &self,
        ids: &[ObjectId],
    ) -> Result<Option<RulesInteger>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut total = RulesInteger::from(0);
        for &id in ids {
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
                return Ok(None);
            };
            total = total.plus(&power);
        }
        Ok(Some(total))
    }

    pub(super) fn satisfies_min_total_power(
        &self,
        entry: &StackEntry,
        ids: &[ObjectId],
        min_total_power: &crate::program::ValueExpr,
    ) -> Result<bool, EffectError> {
        let limit = self.resolve_value_expr_with_source(
            entry.controller(),
            min_total_power,
            self.resolution_cursor(),
            self.entry_source_object(Some(entry)),
        )?;
        Ok(self
            .selection_total_power(ids)?
            .is_some_and(|total| total >= limit))
    }

    pub(super) fn can_satisfy_min_total_power(
        &self,
        entry: &StackEntry,
        candidates: &[ObjectId],
        max: usize,
        min_total_power: &crate::program::ValueExpr,
    ) -> Result<bool, EffectError> {
        let limit = self.resolve_value_expr_with_source(
            entry.controller(),
            min_total_power,
            self.resolution_cursor(),
            self.entry_source_object(Some(entry)),
        )?;
        self.power_threshold_possible(candidates, max, &limit)
    }

    pub(in crate::effects) fn power_threshold_possible(
        &self,
        candidates: &[ObjectId],
        max: usize,
        limit: &RulesInteger,
    ) -> Result<bool, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut powers: Vec<RulesInteger> = candidates
            .iter()
            .filter_map(|&id| {
                evaluated.get(id).and_then(|obj| {
                    obj.power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone())
                        .or_else(|| {
                            obj.defined
                                .printed_pt
                                .as_ref()
                                .map(|pt| pt.baseline().power)
                        })
                })
            })
            .filter(|p| *p > RulesInteger::from(0))
            .collect();
        powers.sort_by(|a, b| b.cmp(a));
        let mut max_sum = RulesInteger::from(0);
        for p in powers.into_iter().take(max) {
            max_sum = max_sum.plus(&p);
        }
        Ok(&max_sum >= limit)
    }

    pub(super) fn record_choice_and_emit(
        &mut self,
        entry: &StackEntry,
        index: usize,
        meta: ChoiceEventMeta,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let source = self.entry_source_object(Some(entry));
        if meta.category == crate::toolbox::ChoiceCategory::Modal && meta.chosen_count > 0 {
            let count = self
                .characteristics
                .modal_choices_this_turn
                .entry(meta.chooser)
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        self.choice_history.push(ChoiceRecord {
            turn: self.current_turn_number,
            chooser: meta.chooser,
            source,
            category: meta.category,
            option_indices: meta.option_indices.clone(),
            chosen_count: meta.chosen_count,
        });
        let before = self.rules_snapshot(None)?;
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::ChoiceMade {
                    chooser: meta.chooser,
                    source,
                    category: meta.category,
                    option_indices: meta.option_indices.clone(),
                    chosen_count: meta.chosen_count,
                }])
            },
        )
    }

    pub(in crate::effects) fn option_prompt_domain(
        labels: Vec<String>,
        min: u8,
        max: u8,
        allow_repeat: bool,
        dynamic: Option<&crate::program::DynamicModalCount>,
        resolve: impl Fn(&crate::program::ValueExpr) -> Result<RulesInteger, EffectError>,
    ) -> Result<ResolvedPromptDomain, EffectError> {
        use crate::program::DynamicModalCount;
        let count = |expr: &crate::program::ValueExpr| -> Result<u8, EffectError> {
            let n = resolve(expr)?.max(0.into());
            Ok(u8::try_from(n.to_usize().unwrap_or(usize::MAX)).unwrap_or(u8::MAX))
        };
        let (lo, hi) = match dynamic {
            None | Some(DynamicModalCount::EachModeDifferentPlayer) => (min, max),
            Some(DynamicModalCount::ExactExpr(expr)) => {
                let n = count(expr)?;
                (n, n)
            }
            Some(DynamicModalCount::UpToExpr(expr)) => (0, count(expr)?),
            Some(DynamicModalCount::RangeExpr { min, max }) => (count(min)?, count(max)?),
            Some(DynamicModalCount::Random(n)) => (*n, *n),
        };
        let max = if allow_repeat {
            hi
        } else {
            hi.min(u8::try_from(labels.len()).unwrap_or(u8::MAX))
        };
        Ok(ResolvedPromptDomain::Options {
            labels,
            min: lo.min(max),
            max,
            allow_repeat,
        })
    }

    pub(in crate::effects) fn mark_used_options(&mut self, source: ObjectId, indices: &[u8]) {
        for &idx in indices {
            self.object_tags.set(
                source,
                TagKey::Label(format!("used_option:{idx}")),
                TagValue::Flag(true),
            );
        }
    }

    pub(in crate::effects) fn available_option_indices(
        &self,
        source_id: Option<ObjectId>,
        labels: &[String],
        exclude_used_on_source: bool,
    ) -> Vec<u8> {
        labels
            .iter()
            .enumerate()
            .filter_map(|(i, _)| {
                let idx = u8::try_from(i).ok()?;
                if exclude_used_on_source
                    && let Some(src) = source_id
                    && self
                        .object_tags
                        .has(src, &TagKey::Label(format!("used_option:{idx}")), None)
                {
                    return None;
                }
                Some(idx)
            })
            .collect()
    }

    /// CR 608.2d: Filter out impossible option branches (e.g. "discard a card" when hand is empty
    /// or "sacrifice a permanent" when controlling none) whenever at least one other branch can be
    /// performed. Falls back to `avail` if all branches are impossible.
    // Explicit resolution context parameters keep feasibility filtering pure without bundling ad-hoc structs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn feasible_option_indices(
        &self,
        entry: &StackEntry,
        controller: SeatId,
        source_id: Option<ObjectId>,
        spec: &PromptChoiceSpec,
        labels: &[String],
        exclude_used_on_source: bool,
        cursor: Option<&crate::effects::ResolutionCursor>,
    ) -> Result<Vec<u8>, EffectError> {
        let avail = self.available_option_indices(source_id, labels, exclude_used_on_source);
        // CR 701.55b: A player facing a villainous choice may choose an impossible option
        // (e.g., discarding when their hand is empty), explicitly overriding CR 608.2d.
        if spec.category == crate::toolbox::ChoiceCategory::VillainousChoice
            || spec.option_branches.len() != labels.len()
            || avail.len() < 2
        {
            return Ok(avail);
        }
        let mut feasible = Vec::with_capacity(avail.len());
        for &idx in &avail {
            let Some(branch) = spec.option_branches.get(usize::from(idx)) else {
                feasible.push(idx);
                continue;
            };
            let first_action = branch
                .instructions
                .iter()
                .find(|op| !matches!(op, crate::program::Instruction::BindEnv { .. }));
            let is_possible = match first_action {
                Some(crate::program::Instruction::ZoneOp(zop)) => {
                    if let crate::toolbox::ZoneSelection::Prompt { min, .. } = &zop.selection {
                        let min_n = self
                            .resolve_value_expr_with_source(
                                controller,
                                min.as_ref(),
                                cursor,
                                source_id,
                            )?
                            .max(0.into())
                            .to_usize()
                            .unwrap_or(0);
                        if min_n > 0 {
                            let mut candidates = self.eval_object_query_at(
                                controller,
                                Some(entry),
                                &zop.source,
                                cursor,
                            )?;
                            if !candidates.is_empty() {
                                match &zop.destination {
                                    crate::toolbox::ZoneDest::Graveyard {
                                        semantics:
                                            crate::toolbox::GraveyardSemantics::Discard
                                            | crate::toolbox::GraveyardSemantics::DiscardCost,
                                    } => {
                                        let pre_eval = self.evaluated_characteristics()?;
                                        let mut filtered = Vec::with_capacity(candidates.len());
                                        for id in candidates {
                                            if let Some(owner) = self
                                                .window
                                                .cards()
                                                .get(id)
                                                .map(crate::object_identity::GameObject::owner)
                                                && self.opposing_discard_prohibited(
                                                    &pre_eval, owner, controller,
                                                )?
                                            {
                                                continue;
                                            }
                                            filtered.push(id);
                                        }
                                        candidates = filtered;
                                    }
                                    crate::toolbox::ZoneDest::Graveyard {
                                        semantics: crate::toolbox::GraveyardSemantics::Sacrifice,
                                    } => {
                                        let pre_eval = self.evaluated_characteristics()?;
                                        let mut filtered = Vec::with_capacity(candidates.len());
                                        for id in candidates {
                                            if pre_eval.sacrifice_prohibited(id)
                                                || self.triggered_ability_prohibits_zone_action(
                                                    &pre_eval, id, false,
                                                )
                                            {
                                                continue;
                                            }
                                            if let Some(obj_ctrl) =
                                                pre_eval.get(id).and_then(|o| o.controller)
                                                && self.opposing_sacrifice_prohibited(
                                                    &pre_eval, obj_ctrl, controller,
                                                )?
                                            {
                                                continue;
                                            }
                                            filtered.push(id);
                                        }
                                        candidates = filtered;
                                    }
                                    crate::toolbox::ZoneDest::Graveyard {
                                        semantics:
                                            crate::toolbox::GraveyardSemantics::Destroy { .. },
                                    } => {
                                        let pre_eval = self.evaluated_characteristics()?;
                                        candidates.retain(|&id| {
                                            !pre_eval.get(id).is_some_and(|c| {
                                                c.has_keyword(
                                                    crate::characteristics::KeywordAbility::Indestructible,
                                                )
                                                    || c.cant_die
                                                    || c.controller_effects_cant_affect
                                                        .get(&controller)
                                                        .is_some_and(
                                                            |&(cant_destroy, _, _, _)| cant_destroy,
                                                        )
                                            })
                                        });
                                    }
                                    _ => {}
                                }
                            }
                            candidates.len() >= min_n
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
                _ => true,
            };
            if is_possible {
                feasible.push(idx);
            }
        }
        if feasible.is_empty() {
            Ok(avail)
        } else {
            Ok(feasible)
        }
    }

    pub(super) fn resolve_mana_payment_spec(
        &self,
        entry: &StackEntry,
        spec: &PromptChoiceSpec,
    ) -> Result<Option<PromptChoiceSpec>, EffectError> {
        let PromptDomain::ManaPayment {
            fixed,
            extra_generic,
            snow_required,
            paid_destination,
            declined_destination,
            from_object,
            scaled_mana,
        } = &spec.domain
        else {
            return Ok(Some(spec.clone()));
        };
        if from_object.is_none() && scaled_mana.is_none() {
            return Ok(Some(spec.clone()));
        }
        let mut combined = fixed.clone();
        if let Some(query) = from_object {
            let ids = self.eval_object_query_at(
                entry.controller(),
                Some(entry),
                query,
                self.resolution_cursor(),
            )?;
            let Some(obj_cost) = ids
                .first()
                .and_then(|&id| self.copiable_program(id))
                .and_then(|prog| prog.printed_mana_cost().cloned())
            else {
                return Ok(None);
            };
            combined.generic = combined.generic.plus(&obj_cost.generic);
            for (mana_type, amount) in obj_cost.required {
                let cur = combined
                    .required
                    .entry(mana_type)
                    .or_insert_with(|| RulesInteger::from(0));
                *cur = cur.plus(&amount);
            }
        }
        if let Some((unit, count_expr)) = scaled_mana {
            let n = self
                .resolve_value_expr(entry.controller(), count_expr)?
                .max(RulesInteger::from(0));
            if n.is_positive() {
                if unit.generic.is_positive() {
                    combined.generic = combined.generic.plus(&unit.generic.times(&n));
                }
                for (mana_type, amount) in &unit.required {
                    if amount.is_positive() {
                        let cur = combined
                            .required
                            .entry(*mana_type)
                            .or_insert_with(|| RulesInteger::from(0));
                        *cur = cur.plus(&amount.times(&n));
                    }
                }
            }
        }
        let resolved_extra = if let crate::program::ValueExpr::Literal(delta) =
            extra_generic.as_ref()
            && *delta < RulesInteger::from(0)
        {
            combined.generic = combined.generic.plus(delta).max(RulesInteger::from(0));
            Box::new(crate::program::ValueExpr::literal(0))
        } else {
            extra_generic.clone()
        };
        let mut resolved = spec.clone();
        resolved.domain = PromptDomain::ManaPayment {
            fixed: combined,
            extra_generic: resolved_extra,
            snow_required: snow_required.clone(),
            paid_destination: *paid_destination,
            declined_destination: *declined_destination,
            from_object: None,
            scaled_mana: None,
        };
        Ok(Some(resolved))
    }

    pub(in crate::effects) fn distinct_power_count(
        &self,
        ids: &[ObjectId],
    ) -> Result<usize, EffectError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let evaluated = self.evaluated_characteristics()?;
        let mut seen = BTreeSet::new();
        for &id in ids {
            let Some(obj) = evaluated.get(id) else {
                continue;
            };
            let Some(power) = obj
                .power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone())
                .or_else(|| {
                    obj.defined
                        .printed_pt
                        .as_ref()
                        .map(|pt| pt.baseline().power)
                })
            else {
                continue;
            };
            seen.insert(power);
        }
        Ok(seen.len())
    }

    /// Type vocabularies are public rules data. Never infer the allowed
    /// land or planeswalker labels from the players' submitted decks.
    pub(in crate::effects) fn public_type_prompt(
        &self,
        domain: &PromptDomain,
        target_obj: Option<ObjectId>,
        entry: Option<&StackEntry>,
    ) -> Result<ResolvedPromptDomain, EffectError> {
        Ok(match domain {
            PromptDomain::Color { allowed } => ResolvedPromptDomain::Color {
                allowed: color_mask_to_mana_set(*allowed),
            },
            PromptDomain::CardType {
                allowed,
                shared_among_linked_min,
            } => {
                let base_types = if allowed.is_empty() {
                    vec![
                        CardType::Artifact,
                        CardType::Battle,
                        CardType::Creature,
                        CardType::Enchantment,
                        CardType::Instant,
                        CardType::Kindred,
                        CardType::Land,
                        CardType::Planeswalker,
                        CardType::Sorcery,
                    ]
                } else {
                    allowed.clone()
                };
                let types = if let Some(min_cards) = shared_among_linked_min {
                    let mut exiled_ids: Vec<ObjectId> = target_obj
                        .and_then(|src| {
                            self.independent_exile_links
                                .get(&(src, crate::program::LinkedExileGroup::SourceLinked))
                        })
                        .map(|ids| ids.iter().copied().collect())
                        .unwrap_or_default();
                    if exiled_ids.is_empty()
                        && let Some(entry) = entry
                        && let Some(crate::effects::StackPayload::Instructions(payload)) =
                            self.payloads.get(&entry.id())
                    {
                        exiled_ids.extend(payload.exiled_cost_objects.iter().copied());
                    }
                    let evaluated = self.evaluated_characteristics()?;
                    let mut counts: BTreeMap<CardType, usize> = BTreeMap::new();
                    for id in exiled_ids {
                        let card_types: BTreeSet<CardType> = evaluated
                            .get(id)
                            .map(|v| v.current_types.iter().copied().collect())
                            .or_else(|| {
                                self.copiable_program(id)
                                    .map(|p| p.card_types.iter().copied().collect())
                            })
                            .unwrap_or_default();
                        for ct in card_types {
                            *counts.entry(ct).or_default() += 1;
                        }
                    }
                    base_types
                        .into_iter()
                        .filter(|ct| {
                            counts.get(ct).copied().unwrap_or(0) >= usize::from(*min_cards)
                        })
                        .collect()
                } else {
                    base_types
                };
                ResolvedPromptDomain::CardType { allowed: types }
            }
            PromptDomain::Subtype {
                kind, excluding, ..
            } => match kind {
                SubtypeChoiceKind::Creature => ResolvedPromptDomain::CreatureType {
                    allowed: self
                        .creature_vocabulary
                        .members()
                        .iter()
                        .filter_map(|m| self.creature_vocabulary.resolve_label(m))
                        .filter(|id| !excluding.contains(id))
                        .collect(),
                },
                SubtypeChoiceKind::BasicLand => ResolvedPromptDomain::BasicLandType {
                    allowed: vec![
                        LandType::Plains,
                        LandType::Island,
                        LandType::Swamp,
                        LandType::Mountain,
                        LandType::Forest,
                    ],
                },
                SubtypeChoiceKind::NonbasicLand => ResolvedPromptDomain::BasicLandType {
                    allowed: LandType::ALL
                        .into_iter()
                        .filter(|lt| lt.basic().is_none())
                        .collect(),
                },
                SubtypeChoiceKind::Land => ResolvedPromptDomain::BasicLandType {
                    allowed: LandType::ALL.to_vec(),
                },
                SubtypeChoiceKind::Planeswalker => ResolvedPromptDomain::PlaneswalkerType {
                    allowed: PlaneswalkerSubtype::ALL.to_vec(),
                },
            },
            _ => return Err(EffectError::WrongDecisionKind),
        })
    }

    pub(super) fn resolve_prompt_domain(
        &self,
        entry: &StackEntry,
        spec: &PromptChoiceSpec,
    ) -> Result<ResolvedPromptDomain, EffectError> {
        let domain = &spec.domain;
        let controller = entry.controller();
        let cursor = self.resolution_cursor();
        let source_id = self.entry_source_object(Some(entry));
        Ok(match domain {
            PromptDomain::Objects {
                query,
                min,
                max,
                constraint,
                min_total_power,
                hidden,
                ..
            } => {
                let mut candidates =
                    self.eval_object_query_at(controller, Some(entry), query, cursor)?;
                if let Ok(eval) = self.evaluated_characteristics() {
                    candidates.retain(|id| !eval.get(*id).is_some_and(|o| o.cant_be_chosen));
                }
                let raw_min = self
                    .resolve_value_expr_with_source(controller, min, cursor, source_id)?
                    .to_usize()
                    .unwrap_or(0);
                let raw_max = self
                    .resolve_value_expr_with_source(controller, max, cursor, source_id)?
                    .to_usize()
                    .unwrap_or(candidates.len());
                let feasible_cap = if *constraint == Some(SelectionConstraint::DistinctPowers) {
                    self.distinct_power_count(&candidates)?
                } else {
                    candidates.len()
                };
                let clamped_max = raw_max.min(feasible_cap);
                let clamped_min = raw_min.min(clamped_max);
                if let Some(expr) = min_total_power
                    && !self.can_satisfy_min_total_power(entry, &candidates, clamped_max, expr)?
                {
                    ResolvedPromptDomain::Objects {
                        candidates: Vec::new(),
                        min: 0,
                        max: 0,
                        hidden: *hidden,
                    }
                } else {
                    ResolvedPromptDomain::Objects {
                        candidates,
                        min: clamped_min,
                        max: clamped_max,
                        hidden: *hidden,
                    }
                }
            }
            PromptDomain::Players {
                selector, min, max, ..
            } => {
                let candidates =
                    self.eval_player_selector_at(controller, Some(entry), selector, cursor)?;
                let cap = u8::try_from(candidates.len()).unwrap_or(u8::MAX);
                let clamped_max = (*max).min(cap);
                let clamped_min = (*min).min(clamped_max);
                ResolvedPromptDomain::Players {
                    candidates,
                    min: clamped_min,
                    max: clamped_max,
                }
            }
            PromptDomain::Options {
                labels,
                min,
                max,
                allow_repeat,
                secret: _,
                exclude_used_on_source,
                dynamic_count,
            } => {
                let avail = self.feasible_option_indices(
                    entry,
                    controller,
                    source_id,
                    spec,
                    labels,
                    *exclude_used_on_source,
                    cursor,
                )?;
                let offered: Vec<String> = avail
                    .iter()
                    .filter_map(|&idx| {
                        let raw = labels.get(usize::from(idx))?;
                        if raw == "Create tokens"
                            && let Some(branch) = spec.option_branches.get(usize::from(idx))
                            && let Some(refined) =
                                self.describe_create_tokens_branch(&branch.instructions)
                        {
                            return Some(refined);
                        }
                        Some(raw.clone())
                    })
                    .collect();
                Self::option_prompt_domain(
                    offered,
                    *min,
                    *max,
                    *allow_repeat,
                    dynamic_count.as_deref(),
                    |expr| self.resolve_value_expr_with_source(controller, expr, cursor, source_id),
                )?
            }
            PromptDomain::Number { min, max } => {
                let lo = self.resolve_value_expr_with_source(controller, min, cursor, source_id)?;
                let hi = self.resolve_value_expr_with_source(controller, max, cursor, source_id)?;
                let hi = if hi < lo { lo.clone() } else { hi };
                ResolvedPromptDomain::Number { min: lo, max: hi }
            }
            PromptDomain::Color { .. }
            | PromptDomain::CardType { .. }
            | PromptDomain::Subtype { .. } => self.public_type_prompt(
                domain,
                cursor
                    .and_then(|c| c.results.as_enters_target)
                    .or(source_id),
                Some(entry),
            )?,
            PromptDomain::CardName {
                nonland_only,
                filter,
            } => ResolvedPromptDomain::CardName {
                nonland_only: *nonland_only,
                vocabulary: self.name_prompt_vocabulary(source_id, filter.as_deref(), |value| {
                    self.resolve_value_expr_with_source(controller, value, cursor, source_id)
                })?,
            },
            PromptDomain::Artist => ResolvedPromptDomain::Artist,
            PromptDomain::ArtistExcluding(excluded) => {
                ResolvedPromptDomain::ArtistExcluding(excluded.clone())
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
            PromptDomain::PrintedCounterKind => ResolvedPromptDomain::Options {
                labels: crate::effects::CounterKind::PERMANENT
                    .iter()
                    .map(|k| k.oracle_label().into_owned())
                    .collect(),
                min: 1,
                max: 1,
                allow_repeat: false,
            },
            PromptDomain::CounterKindOn { query } => {
                let mut candidates =
                    self.eval_object_query_at(controller, Some(entry), query, cursor)?;
                if let Ok(eval) = self.evaluated_characteristics() {
                    candidates.retain(|id| !eval.get(*id).is_some_and(|o| o.cant_be_chosen));
                }
                let mut kinds = BTreeSet::new();
                for id in candidates {
                    kinds.extend(self.characteristics.present_permanent_counter_kinds(id));
                }
                let labels: Vec<String> = kinds.iter().map(|k| format!("{k:?}")).collect();
                if labels.is_empty() {
                    ResolvedPromptDomain::Options {
                        labels,
                        min: 0,
                        max: 0,
                        allow_repeat: false,
                    }
                } else {
                    ResolvedPromptDomain::Options {
                        labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                    }
                }
            }
            PromptDomain::AttackedDefenders {
                attacker_controller,
            } => {
                let defenders = self.collect_attacked_defenders(
                    controller,
                    Some(entry),
                    attacker_controller,
                    cursor,
                )?;
                let labels: Vec<String> = defenders
                    .iter()
                    .map(|&(seat, pw)| match pw {
                        None => format!("Player {}", seat.0),
                        Some(id) => format!("Planeswalker {id:?}"),
                    })
                    .collect();
                if labels.is_empty() {
                    ResolvedPromptDomain::Options {
                        labels,
                        min: 0,
                        max: 0,
                        allow_repeat: false,
                    }
                } else {
                    ResolvedPromptDomain::Options {
                        labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                    }
                }
            }
            PromptDomain::Partition {
                query,
                pile_count,
                min_per_pile,
            } => {
                let mut candidates =
                    self.eval_object_query_at(controller, Some(entry), query, cursor)?;
                if let Ok(eval) = self.evaluated_characteristics() {
                    candidates.retain(|id| !eval.get(*id).is_some_and(|o| o.cant_be_chosen));
                }
                ResolvedPromptDomain::Partition {
                    candidates,
                    pile_count: *pile_count,
                    min_per_pile: *min_per_pile,
                }
            }
            PromptDomain::YesNo { prompt, .. } => ResolvedPromptDomain::Options {
                labels: vec![format!("Yes — {prompt}"), format!("No — {prompt}")],
                min: 1,
                max: 1,
                allow_repeat: false,
            },
            PromptDomain::Text { prompt } => ResolvedPromptDomain::Text {
                prompt: prompt.clone(),
            },
            PromptDomain::RandomOption { .. }
            | PromptDomain::RandomNumber { .. }
            | PromptDomain::ManaPayment { .. }
            | PromptDomain::SnowManaPayment { .. } => {
                return Err(EffectError::InconsistentProgram);
            }
        })
    }

    pub(in crate::effects) fn trivial_prompt_reply(
        domain: &ResolvedPromptDomain,
    ) -> Option<PromptChoiceReply> {
        match domain {
            ResolvedPromptDomain::Objects {
                candidates, min, ..
            } if candidates.is_empty() && *min == 0 => Some(PromptChoiceReply::Objects(Vec::new())),
            ResolvedPromptDomain::Objects {
                candidates,
                min,
                max,
                ..
            } if *min == candidates.len() && *max == candidates.len() => {
                Some(PromptChoiceReply::Objects(candidates.clone()))
            }
            ResolvedPromptDomain::Players {
                candidates, min, ..
            } if candidates.is_empty() && *min == 0 => Some(PromptChoiceReply::Players(Vec::new())),
            ResolvedPromptDomain::Players {
                candidates,
                min,
                max,
            } if usize::from(*min) == candidates.len() && usize::from(*max) == candidates.len() => {
                Some(PromptChoiceReply::Players(candidates.clone()))
            }
            ResolvedPromptDomain::Options {
                labels,
                min: 0,
                max: 0,
                ..
            } if labels.is_empty() => Some(PromptChoiceReply::Options(Vec::new())),
            ResolvedPromptDomain::Number { min, max } if min == max => {
                Some(PromptChoiceReply::Number(min.clone()))
            }
            ResolvedPromptDomain::Partition {
                candidates,
                pile_count,
                min_per_pile,
            } if candidates.is_empty() && *min_per_pile == 0 => {
                Some(PromptChoiceReply::Partition(vec![
                    Vec::new();
                    usize::from(*pile_count)
                ]))
            }
            ResolvedPromptDomain::Distribute { candidates, total }
                if candidates.is_empty() || *total == 0 =>
            {
                Some(PromptChoiceReply::Distribution(BTreeMap::new()))
            }
            ResolvedPromptDomain::Distribute { candidates, total } if candidates.len() == 1 => {
                let mut dist = BTreeMap::new();
                dist.insert(candidates[0], *total);
                Some(PromptChoiceReply::Distribution(dist))
            }
            _ => None,
        }
    }

    // Applies a validated PromptChoiceReply into ExecEnv, tags, and ChoiceMade history.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_prompt_reply(
        &mut self,
        entry: &StackEntry,
        index: usize,
        chooser: SeatId,
        spec: &PromptChoiceSpec,
        resolved_domain: &ResolvedPromptDomain,
        reply: PromptChoiceReply,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let mut option_indices = Vec::new();
        let mut chosen_count: usize;
        match reply {
            PromptChoiceReply::Objects(chosen) => {
                if let PromptDomain::Objects {
                    constraint,
                    max_total_power,
                    min_total_power,
                    ..
                } = &spec.domain
                {
                    if let Some(constraint) = constraint
                        && !self.satisfies_selection_constraint(&chosen, *constraint)?
                    {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                    if let Some(expr) = max_total_power
                        && !self.satisfies_max_total_power(entry, &chosen, expr)?
                    {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                    if let Some(expr) = min_total_power
                        && !chosen.is_empty()
                        && !self.satisfies_min_total_power(entry, &chosen, expr)?
                    {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                    if let Some(expr) = min_total_power
                        && chosen.is_empty()
                        && let ResolvedPromptDomain::Objects {
                            candidates, max, ..
                        } = resolved_domain
                        && self.can_satisfy_min_total_power(entry, candidates, *max, expr)?
                        && !self.satisfies_min_total_power(entry, &chosen, expr)?
                    {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                }
                chosen_count = chosen.len();
                let eval_lki = self.evaluated_characteristics()?;
                let chosen_lki: Vec<_> = chosen
                    .iter()
                    .filter_map(|id| eval_lki.get(*id).cloned())
                    .collect();
                let chosen_snaps: Vec<crate::toolbox::ObjectSnapshot> = chosen
                    .iter()
                    .filter_map(|&id| self.capture_object_snapshot(id, &eval_lki))
                    .collect();
                let mirror_lki = spec.bind_to == crate::toolbox::BindingId(0);
                let append_bindings = matches!(
                    spec.domain,
                    PromptDomain::Objects {
                        append_bindings: true,
                        ..
                    }
                );
                if let Some(unchosen_slot) = spec.bind_unchosen
                    && let ResolvedPromptDomain::Objects { candidates, .. } = resolved_domain
                {
                    let chosen_set: BTreeSet<ObjectId> = chosen.iter().copied().collect();
                    let unchosen: Vec<ObjectId> = candidates
                        .iter()
                        .copied()
                        .filter(|id| !chosen_set.contains(id))
                        .collect();
                    let unchosen_snaps: Vec<crate::toolbox::ObjectSnapshot> = unchosen
                        .iter()
                        .filter_map(|&id| self.capture_object_snapshot(id, &eval_lki))
                        .collect();
                    if let Some(cur) = self.resolution_cursor_mut() {
                        if append_bindings {
                            cur.env.append_objects(unchosen_slot, unchosen);
                            cur.env.append_snapshots(unchosen_slot, unchosen_snaps);
                        } else {
                            cur.env.bind(unchosen_slot, ExecValue::Objects(unchosen));
                            cur.env.bind_snapshots(unchosen_slot, unchosen_snaps);
                        }
                    }
                }
                if spec.category == crate::toolbox::ChoiceCategory::SourceChosenPermanent
                    && let [chosen_id] = chosen.as_slice()
                    && self.window.cards().get(*chosen_id).is_some_and(|card| {
                        matches!(
                            card.zone(),
                            crate::object_identity::ObjectZone::Battlefield
                                | crate::object_identity::ObjectZone::Exile
                        )
                    })
                    && let crate::stack_window::StackKind::ActivatedAbility { source }
                    | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .record_entry_chosen_permanent(source.id(), *chosen_id);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.prompt_chosen_objects.extend(chosen.iter().copied());
                    if mirror_lki {
                        cur.vowed_creatures.extend(chosen.iter().copied());
                        cur.results.last_action_lki = chosen_lki;
                        cur.results.last_action_snapshots = chosen_snaps.clone();
                        cur.results.last_moved_objects = chosen.clone();
                        cur.results.last_action_succeeded = !chosen.is_empty();
                        cur.results.last_action_count =
                            Some(RulesInteger::from_usize(chosen.len()));
                    }
                    if append_bindings {
                        cur.env.append_objects(spec.bind_to, chosen);
                        cur.env.append_snapshots(spec.bind_to, chosen_snaps);
                    } else {
                        cur.env.bind(spec.bind_to, ExecValue::Objects(chosen));
                        cur.env.bind_snapshots(spec.bind_to, chosen_snaps);
                    }
                }
            }
            PromptChoiceReply::Players(seats) => {
                if spec.category == crate::toolbox::ChoiceCategory::LifeRedistribution
                    && let ResolvedPromptDomain::Players { candidates, .. } = resolved_domain
                    && seats.len() == candidates.len()
                {
                    // CR 119.7 / CR 608.2d: When redistributing life totals, a player who can't
                    // gain, lose, or change life cannot legally be assigned a forbidden total.
                    let evaluated = self.evaluated_characteristics()?;
                    let gain_prohibited = self.life_gain_prohibitions(&evaluated)?;
                    let loss_prohibited = self.life_loss_prohibitions();
                    let cant_change = self.life_total_cant_change_players(&evaluated);
                    for (&recipient, &donor) in candidates.iter().zip(seats.iter()) {
                        if let (Some(old_life), Some(new_life)) =
                            (self.life.get(recipient), self.life.get(donor))
                        {
                            let illegal = (new_life != old_life
                                && cant_change.contains(&recipient))
                                || (new_life > old_life && gain_prohibited.contains(&recipient))
                                || (new_life < old_life && loss_prohibited.contains(&recipient));
                            if illegal {
                                return Err(EffectError::SelectionOutsideDomain);
                            }
                        }
                    }
                }
                let append_to = match &spec.domain {
                    PromptDomain::Players { append_to, .. } => *append_to,
                    _ => None,
                };
                chosen_count = seats.len();
                if let Some(&first) = seats.first()
                    && let crate::stack_window::StackKind::ActivatedAbility { source }
                    | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .entry_player_choices
                        .insert(source.id(), first);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    if let Some(&first) = seats.first() {
                        cur.chosen_opponent = Some(first);
                    }
                    if let Some(append_slot) = append_to {
                        let mut acc = match cur.env.get(append_slot) {
                            Some(ExecValue::Players(prev)) => prev.clone(),
                            _ => Vec::new(),
                        };
                        for &seat in &seats {
                            if !acc.contains(&seat) {
                                acc.push(seat);
                            }
                        }
                        cur.env.bind(append_slot, ExecValue::Players(acc));
                    }
                    cur.env.bind(spec.bind_to, ExecValue::Players(seats));
                }
            }
            PromptChoiceReply::Options(indices) => {
                if let PromptDomain::CounterKindOn { query } = &spec.domain {
                    let candidates = self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        query,
                        self.resolution_cursor(),
                    )?;
                    let mut kinds = BTreeSet::new();
                    for id in candidates {
                        kinds.extend(self.characteristics.present_permanent_counter_kinds(id));
                    }
                    let kinds_vec: Vec<crate::effects::CounterKind> = kinds.into_iter().collect();
                    chosen_count = indices.len();
                    if let Some(&idx) = indices.first()
                        && let Some(&kind) = kinds_vec.get(usize::from(idx))
                    {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(1));
                            cur.results.last_action_succeeded = true;
                            cur.env.bind(spec.bind_to, ExecValue::CounterKind(kind));
                        }
                    } else {
                        chosen_count = 0;
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(0));
                            cur.results.last_action_succeeded = false;
                            cur.env.unbind(spec.bind_to);
                        }
                    }
                } else if matches!(spec.domain, PromptDomain::PrintedCounterKind) {
                    chosen_count = indices.len();
                    if let Some(&idx) = indices.first()
                        && let Some(&kind) =
                            crate::effects::CounterKind::PERMANENT.get(usize::from(idx))
                    {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(1));
                            cur.results.last_action_succeeded = true;
                            cur.env.bind(spec.bind_to, ExecValue::CounterKind(kind));
                        }
                    } else {
                        chosen_count = 0;
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(0));
                            cur.results.last_action_succeeded = false;
                            cur.env.unbind(spec.bind_to);
                        }
                    }
                } else if let PromptDomain::AttackedDefenders {
                    attacker_controller,
                } = &spec.domain
                {
                    let defenders = self.collect_attacked_defenders(
                        entry.controller(),
                        Some(entry),
                        attacker_controller,
                        self.resolution_cursor(),
                    )?;
                    chosen_count = indices.len();
                    if let Some(&idx) = indices.first()
                        && let Some(&def) = defenders.get(usize::from(idx))
                    {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(1));
                            cur.results.last_action_succeeded = true;
                            match def {
                                (seat, None) => {
                                    cur.env.bind(spec.bind_to, ExecValue::Players(vec![seat]));
                                }
                                (_, Some(pw_id)) => {
                                    cur.env.bind(spec.bind_to, ExecValue::Objects(vec![pw_id]));
                                }
                            }
                        }
                    } else {
                        chosen_count = 0;
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(0));
                            cur.results.last_action_succeeded = false;
                            cur.env.unbind(spec.bind_to);
                        }
                    }
                } else if let PromptDomain::Letter { consonants_only } = &spec.domain {
                    let alphabet_pos = indices.first().copied().and_then(|idx| {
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
                        chosen_count = 1;
                        let val = RulesInteger::from(i64::from(pos));
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(1));
                            cur.results.last_action_succeeded = true;
                            cur.results.chosen_number = Some(val.clone());
                            cur.env.bind(spec.bind_to, ExecValue::Int(val));
                        }
                    } else {
                        chosen_count = 0;
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_count = Some(RulesInteger::from(0));
                            cur.results.last_action_succeeded = false;
                            cur.env.unbind(spec.bind_to);
                        }
                    }
                } else if matches!(spec.domain, PromptDomain::YesNo { .. }) {
                    let accepted = indices.first().copied() == Some(0);
                    chosen_count = indices.len();
                    option_indices = indices;
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_action_count =
                            Some(RulesInteger::from_usize(chosen_count));
                        cur.results.last_action_succeeded = accepted;
                        cur.results.chosen_option_index = option_indices.first().copied();
                        cur.env.bind(spec.bind_to, ExecValue::Bool(accepted));
                    }
                } else {
                    let (is_secret, exclude_used, orig_labels) = match &spec.domain {
                        PromptDomain::Options {
                            labels,
                            secret,
                            exclude_used_on_source,
                            ..
                        } => (*secret, *exclude_used_on_source, Some(labels.as_slice())),
                        _ => (false, false, None),
                    };
                    let source_id = self.entry_source_object(Some(entry));
                    let mapped_indices: Vec<u8> = if let Some(labels) = orig_labels
                        && (exclude_used || !spec.option_branches.is_empty())
                    {
                        let avail = self.feasible_option_indices(
                            entry,
                            entry.controller(),
                            source_id,
                            spec,
                            labels,
                            exclude_used,
                            self.resolution_cursor(),
                        )?;
                        indices
                            .iter()
                            .filter_map(|&idx| avail.get(usize::from(idx)).copied())
                            .collect()
                    } else {
                        indices
                    };
                    if exclude_used && let Some(src) = source_id {
                        self.mark_used_options(src, &mapped_indices);
                    }
                    chosen_count = mapped_indices.len();
                    if !is_secret {
                        option_indices = mapped_indices.clone();
                    }
                    if let Some(src) = source_id
                        && let Some(&first) = mapped_indices.first()
                    {
                        self.characteristics
                            .entry_player_option_choices
                            .insert((src, chooser), first);
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        if spec.bind_to != super::super::control_flow::REPEAT_LOOP_SENTINEL_BINDING
                        {
                            cur.results.last_action_count =
                                Some(RulesInteger::from_usize(chosen_count));
                            if let Some(&first) = mapped_indices.first() {
                                cur.results.chosen_option_index = Some(first);
                            }
                        }
                        if let Some(&first) = mapped_indices.first() {
                            cur.env.bind(spec.bind_to, ExecValue::OptionIndex(first));
                        }
                    }
                }
            }
            PromptChoiceReply::Number(val) => {
                chosen_count = 1;
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.chosen_number = Some(val.clone());
                    cur.env.bind(spec.bind_to, ExecValue::Int(val));
                }
            }
            PromptChoiceReply::Color(color) => {
                chosen_count = 1;
                let mask = mana_to_color_mask(color);
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Player(
                        chooser,
                        "last_chosen_color_mask".to_owned(),
                    ),
                    crate::toolbox::StateTrackValue::Int(i64::from(mask.bits()).into()),
                );
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.chosen_effect_color = Some(color);
                    cur.env.bind(spec.bind_to, ExecValue::Colors(mask));
                }
            }
            PromptChoiceReply::CardType(ty) => {
                chosen_count = 1;
                let as_enters_obj = self
                    .resolution_cursor()
                    .and_then(|c| c.results.as_enters_target);
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.chosen_card_type = Some(ty);
                    cur.env
                        .bind(spec.bind_to, ExecValue::CardTypes(BTreeSet::from([ty])));
                }
                if let Some(obj) = as_enters_obj {
                    self.characteristics.entry_chosen_card_types.insert(obj, ty);
                }
            }
            PromptChoiceReply::CreatureType(sub) => {
                if let ResolvedPromptDomain::CreatureType { allowed } = resolved_domain
                    && !allowed.contains(&sub)
                {
                    return Err(EffectError::IllegalCreatureType);
                }
                chosen_count = 1;
                let legacy_slot = match &spec.domain {
                    PromptDomain::Subtype { legacy_slot, .. } => *legacy_slot,
                    _ => None,
                };
                if let Some(slot) = legacy_slot {
                    let before = self.rules_snapshot(None)?;
                    if let Some(cur) = self.resolution_cursor_mut() {
                        let in_loop = cur.results.loop_player.is_some();
                        if cur.values.insert(slot, sub).is_some() && !in_loop {
                            return Err(EffectError::InconsistentProgram);
                        }
                        cur.chosen_creature_types.insert(sub);
                        if in_loop {
                            cur.current_loop_creature_type = Some(sub);
                        }
                        cur.env
                            .bind(spec.bind_to, ExecValue::Subtypes(BTreeSet::from([sub])));
                    }
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        append,
                        |_, _, _| {
                            Ok(vec![RulesOccurrence::CreatureTypeChosen {
                                entry: entry.id(),
                                instruction: index,
                                slot,
                                chooser,
                                value: sub,
                            }])
                        },
                    )?;
                } else if let Some(cur) = self.resolution_cursor_mut() {
                    cur.chosen_creature_types.insert(sub);
                    if cur.results.loop_player.is_some() {
                        cur.current_loop_creature_type = Some(sub);
                    }
                    cur.env
                        .bind(spec.bind_to, ExecValue::Subtypes(BTreeSet::from([sub])));
                }
            }
            PromptChoiceReply::BasicLandType(lt) => {
                chosen_count = 1;
                if let crate::stack_window::StackKind::ActivatedAbility { source }
                | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .entry_land_types
                        .insert(source.id(), lt);
                } else if let crate::stack_window::StackKind::CardSpell(id) = entry.kind() {
                    self.characteristics.entry_land_types.insert(*id, lt);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.chosen_basic_land_type = Some(lt);
                    cur.env
                        .bind(spec.bind_to, ExecValue::CardName(format!("{lt:?}")));
                }
            }
            PromptChoiceReply::PlaneswalkerType(pw) => {
                chosen_count = 1;
                if let crate::stack_window::StackKind::ActivatedAbility { source }
                | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .entry_planeswalker_types
                        .insert(source.id(), pw);
                } else if let crate::stack_window::StackKind::CardSpell(id) = entry.kind() {
                    self.characteristics
                        .entry_planeswalker_types
                        .insert(*id, pw);
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env
                        .bind(spec.bind_to, ExecValue::CardName(pw.label().to_owned()));
                }
            }
            PromptChoiceReply::Artist(artist) => {
                chosen_count = 1;
                let normalized = artist.trim().to_ascii_lowercase();
                if let crate::stack_window::StackKind::ActivatedAbility { source }
                | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .eot_chosen_artists
                        .entry(source.id())
                        .or_default()
                        .insert(normalized);
                    self.characteristics
                        .entry_chosen_artists
                        .insert(source.id(), artist.clone());
                } else if let crate::stack_window::StackKind::CardSpell(src_id) = entry.kind() {
                    self.characteristics
                        .entry_chosen_artists
                        .insert(*src_id, artist.clone());
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env.bind(spec.bind_to, ExecValue::CardName(artist));
                }
            }
            PromptChoiceReply::CardName(name) => {
                chosen_count = 1;
                if let crate::stack_window::StackKind::ActivatedAbility { source }
                | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .named_cards
                        .insert(source.id(), name.clone());
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.chosen_card_name = Some(name.clone());
                    cur.env.bind(spec.bind_to, ExecValue::CardName(name));
                }
            }
            PromptChoiceReply::Partition(piles) => {
                chosen_count = piles.iter().map(Vec::len).sum();
                if let Some(tag_key) = &spec.tag_partition {
                    let resolved_key = tag_key
                        .resolve_for_context(
                            self.entry_source_object(Some(entry)),
                            Some(entry.id().raw()),
                        )
                        .unwrap_or_else(|| tag_key.clone());
                    for (pile_idx, pile) in piles.iter().enumerate() {
                        let val = TagValue::Int(RulesInteger::from_usize(pile_idx));
                        for &id in pile {
                            self.object_tags.set(id, resolved_key.clone(), val.clone());
                        }
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env.bind(spec.bind_to, ExecValue::Piles(piles));
                }
            }
            PromptChoiceReply::Distribution(dist) => {
                let recipients: Vec<ObjectId> = dist
                    .into_iter()
                    .filter_map(|(id, share)| (share > 0).then_some(id))
                    .collect();
                chosen_count = recipients.len();
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env.bind(spec.bind_to, ExecValue::Objects(recipients));
                }
            }
            PromptChoiceReply::Text(text) => {
                chosen_count = 1;
                if let crate::stack_window::StackKind::ActivatedAbility { source }
                | crate::stack_window::StackKind::TriggeredAbility { source } = entry.kind()
                {
                    self.characteristics
                        .ext
                        .entry_chosen_text
                        .insert(source.id(), text.clone());
                } else if let crate::stack_window::StackKind::CardSpell(src_id) = entry.kind() {
                    self.characteristics
                        .ext
                        .entry_chosen_text
                        .insert(*src_id, text.clone());
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_action_count = Some(RulesInteger::from(1));
                    cur.results.last_action_succeeded = true;
                    cur.env.bind(spec.bind_to, ExecValue::Text(text));
                }
            }
            PromptChoiceReply::Targets(targets) => {
                chosen_count = targets.len();
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_action_count = Some(RulesInteger::from_usize(chosen_count));
                    cur.results.last_action_succeeded = chosen_count > 0;
                    cur.env.bind(spec.bind_to, ExecValue::Targets(targets));
                }
            }
        }
        if matches!(
            spec.category,
            ChoiceCategory::PileSplit | ChoiceCategory::Guess
        ) || matches!(spec.domain, PromptDomain::Partition { .. })
        {
            self.characteristics.record_guess_or_pile_entry(entry.id());
        }
        self.record_choice_and_emit(
            entry,
            index,
            ChoiceEventMeta {
                chooser,
                category: spec.category,
                option_indices,
                chosen_count,
            },
            append,
        )
    }

    /// Collect distinct players and planeswalkers currently being attacked by any creature
    /// controlled by a seat in `attacker_controller`, in deterministic combat-map order.
    fn collect_attacked_defenders(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        attacker_controller: &crate::toolbox::PlayerSelector,
        cursor: Option<&crate::effects::ResolutionCursor>,
    ) -> Result<Vec<(SeatId, Option<ObjectId>)>, EffectError> {
        let attacker_seats =
            self.eval_player_selector_at(controller, entry, attacker_controller, cursor)?;
        let eval = self.evaluated_characteristics().ok();
        let mut defenders = Vec::new();
        if let Some(combat) = &self.combat {
            for attacker in combat.attackers() {
                let id = attacker.combatant().object();
                let ctrl = eval
                    .as_ref()
                    .and_then(|e| e.get(id))
                    .and_then(|o| o.controller)
                    .or_else(|| self.window.cards().get(id).and_then(|c| c.controller()));
                if ctrl.is_some_and(|c| attacker_seats.contains(&c)) {
                    let def = (attacker.defender(), attacker.defending_planeswalker());
                    if !defenders.contains(&def) {
                        defenders.push(def);
                    }
                }
            }
        }
        Ok(defenders)
    }

    /// Derive a specific player-facing label for a modal/choice branch whose generic
    /// lowered label is `"Create tokens"` (e.g. Tireless Provisioner's Food vs Treasure choice).
    fn describe_create_tokens_branch(
        &self,
        instructions: &[crate::program::Instruction],
    ) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        for inst in instructions {
            let crate::program::Instruction::CreateTokens { creations } = inst else {
                continue;
            };
            for creation in creations {
                let Ok(prog) = creation.definition.materialize(&self.creature_vocabulary) else {
                    continue;
                };
                let raw_name = prog
                    .names
                    .iter()
                    .next()
                    .map(|n| n.as_str().to_owned())
                    .unwrap_or_default();
                let clean_name = raw_name
                    .strip_suffix(" Token")
                    .or_else(|| raw_name.strip_suffix(" token"))
                    .unwrap_or(&raw_name)
                    .trim();
                if clean_name.is_empty() {
                    continue;
                }
                let pt = prog.permanent().and_then(|perm| {
                    let pt = perm.printed_pt.as_ref()?;
                    match (&pt.power, &pt.toughness) {
                        (
                            crate::characteristics::PrintedStat::Number(p),
                            crate::characteristics::PrintedStat::Number(t),
                        ) => Some(format!(
                            "{}/{} ",
                            String::from(p.clone()),
                            String::from(t.clone())
                        )),
                        _ => None,
                    }
                });
                let desc = match pt {
                    Some(pt) => format!("{pt}{clean_name}"),
                    None => clean_name.to_owned(),
                };
                let qty = match &creation.amount {
                    crate::program::ValueExpr::Literal(n) => n.to_usize(),
                    _ => None,
                };
                let phrase = match qty {
                    Some(1) | None => {
                        let first = desc.chars().next().unwrap_or('t').to_ascii_lowercase();
                        let article = if matches!(first, 'a' | 'e' | 'i' | 'o' | 'u') {
                            "an"
                        } else {
                            "a"
                        };
                        format!("{article} {desc} token")
                    }
                    Some(n) => format!("{n} {desc} tokens"),
                };
                parts.push(phrase);
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(format!("Create {}", parts.join(" and ")))
        }
    }
}
