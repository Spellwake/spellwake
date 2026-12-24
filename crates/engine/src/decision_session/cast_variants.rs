//! Engine-owned cast variant enumeration, compound target witnesses, and
//! multi-cost composition (`Variants`).
use super::{
    DecisionSession,
    mana_solver::{
        additional_cost_is_kicked, hybrid_costs, hybrid_payment_text,
        solve_mana_plan_from_pool_checked_with_policy,
    },
    prices::{PriceFamily, PriceSearch, available_mana},
    priority::{
        GroupPrice, build_casting_payment, collect_extra_cast_branches, commander_tax_generic,
        describe_verified_slot_targets, fixed_ordered_slots, kicker_changes_targets,
        object_cost_text, object_mana_cost, probe_announced_groups,
        probe_cast_with_resources_observing, probe_cast_with_resources_or_multi,
        probe_cast_with_resources_simple, probe_primary_cast, probe_target_groups,
        program_mana_cost, spell_to_cost_option, target_capacity, target_price, variable_spell,
    },
    truncate_utf8_bytes,
    types::*,
};
use crate::{
    activated::{ExtraActivationCost as Extra, SourceActivationCost},
    characteristics::{Color, EvaluatedCharacteristics, KeywordAbility},
    effects::SpellRestrictedSpendFlags,
    game::GameCommand,
    mana::CastResource,
    object_identity::{ObjectId, ObjectZone},
    program::{
        AdditionalCastCost as Additional, BodyTarget, CardType, CastReduction,
        ConditionalCastCost as Conditional, Instruction, MultiTargetSpec, Program, ProgramKind,
        SelfFlashPermission, TargetSlotRelation,
    },
    targets::{TargetRef, required_target_witness},
};
use spellwake_contracts::RulesInteger;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(crate) fn target_requirements(
    session: &DecisionSession<'_>,
    targets: &[TargetRef],
    rules: BTreeSet<BTreeSet<TargetRef>>,
    eligible: BTreeSet<TargetRef>,
) -> Option<Vec<Vec<TargetRef>>> {
    let mut requirements = Vec::new();
    if !rules.is_empty() {
        let mut sets = rules
            .into_iter()
            .map(|rule| {
                rule.intersection(&eligible)
                    .copied()
                    .collect::<BTreeSet<_>>()
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        sets.sort_by_key(BTreeSet::len);
        let mut minimal = Vec::new();
        for required in &sets {
            if minimal.iter().any(|s| required.is_superset(s)) {
                continue;
            }
            if !target_capacity(session, minimal.len() + 1) {
                return None;
            }
            minimal.push(required.clone());
            let row = targets
                .iter()
                .copied()
                .filter(|t| required.contains(t))
                .collect::<Vec<_>>();
            if row.is_empty() || !target_capacity(session, row.len()) {
                return None;
            }
            requirements.push(row);
        }
    }
    Some(requirements)
}

pub(crate) fn required_picks(
    candidates: &[TargetRef],
    count: usize,
    requirements: &[Vec<TargetRef>],
) -> Option<Vec<TargetRef>> {
    if requirements.is_empty() {
        return Some(Vec::new());
    }
    let group = DivisionGroup {
        candidates: candidates.to_vec(),
        count,
        division: None,
    };
    coverage_witness(&[group], requirements)?.pop()
}

struct DivisionGroup {
    candidates: Vec<TargetRef>,
    count: usize,
    division: Option<(u16, RulesInteger)>,
}

fn coverage_witness(
    groups: &[DivisionGroup],
    requirements: &[Vec<TargetRef>],
) -> Option<Vec<Vec<TargetRef>>> {
    required_target_witness(
        groups.iter().map(|group| {
            let positions = group
                .division
                .as_ref()
                .map_or(group.count, |(max, _)| usize::from(*max));
            (group.candidates.as_slice(), positions)
        }),
        requirements,
    )
}

fn division_witness(
    groups: &[DivisionGroup],
    requirements: &[Vec<TargetRef>],
) -> Option<(Vec<Vec<TargetRef>>, Vec<RulesInteger>)> {
    let mut picks = coverage_witness(groups, requirements)?;
    let mut amounts = Vec::new();
    for (group, targets) in groups.iter().zip(&mut picks) {
        for &candidate in &group.candidates {
            if targets.len() >= group.count {
                break;
            }
            if !targets.contains(&candidate) {
                targets.push(candidate);
            }
        }
        if let Some((_, total)) = &group.division {
            amounts = total.positive_shares(targets.len())?;
        }
    }
    Some((picks, amounts))
}

fn distinct_witness(
    groups: &[DivisionGroup],
    requirements: &[Vec<TargetRef>],
) -> Option<Vec<Vec<TargetRef>>> {
    fn augment(
        index: usize,
        groups: &[DivisionGroup],
        picks: &mut [Vec<TargetRef>],
        seen: &mut [bool],
    ) -> bool {
        if std::mem::replace(&mut seen[index], true) {
            return false;
        }
        for &target in &groups[index].candidates {
            if let Some(other) = picks.iter().position(|p| p.first() == Some(&target))
                && !augment(other, groups, picks, seen)
            {
                continue;
            }
            picks[index] = vec![target];
            return true;
        }
        false
    }
    let mut picks = coverage_witness(groups, requirements)?;
    for index in 0..groups.len() {
        if picks[index].is_empty()
            && !augment(index, groups, &mut picks, &mut vec![false; groups.len()])
        {
            return None;
        }
    }
    Some(picks)
}

fn chain_witness(
    game: &crate::effects::EffectWindow,
    current: &EvaluatedCharacteristics,
    spec: &MultiTargetSpec,
    slots: &mut [CastSlotOffer],
) -> Option<Vec<Vec<TargetRef>>> {
    const MAX: usize = MAX_DECISION_ITEMS;
    let mut budget = MAX * MAX;
    let mut words = MAX * MAX.div_ceil(32);
    for pair in slots.windows(2) {
        let (a, b) = (pair[0].targets.len(), pair[1].targets.len());
        budget = budget.checked_sub(a * b)?;
        words = words.checked_sub(a * b.div_ceil(32))?;
    }
    let mut active = slots
        .iter()
        .map(|s| vec![false; s.targets.len()])
        .collect::<Vec<_>>();
    active[0].fill(true);
    let mut edges = Vec::new();
    for (k, pair) in slots.windows(2).enumerate() {
        let mut rows = Vec::new();
        for (i, &a) in pair[0].targets.iter().enumerate() {
            let mut row = Vec::new();
            for (j, &b) in pair[1].targets.iter().enumerate() {
                let legal = active[k][i]
                    && game.singleton_slot_follows(&spec.slots[k + 1].relations, a, b, current);
                active[k + 1][j] |= legal;
                row.push(legal);
            }
            rows.push(row);
        }
        edges.push(rows);
    }
    for (k, rows) in edges.iter().enumerate().rev() {
        for (i, row) in rows.iter().enumerate() {
            active[k][i] = row
                .iter()
                .zip(&active[k + 1])
                .any(|(link, alive)| *link && *alive);
        }
    }
    let indices = active
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .filter_map(|(i, alive)| alive.then_some(i))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut sample = Vec::new();
    let mut selected = 0usize;
    for (k, slot) in slots.iter_mut().enumerate() {
        slot.targets = indices[k].iter().map(|&i| slot.targets[i]).collect();
        sample.push(vec![*slot.targets.get(selected)?]);
        if let Some(rows) = edges.get(k) {
            let next = &indices[k + 1];
            for &i in &indices[k] {
                let mut bits = vec![0u32; next.len().div_ceil(32)];
                for (j, &original) in next.iter().enumerate() {
                    if rows[i][original] {
                        bits[j / 32] |= 1 << (j % 32);
                    }
                }
                slot.second_target_masks.push(bits);
            }
            selected = next.iter().position(|&j| rows[indices[k][selected]][j])?;
        }
    }
    Some(sample)
}

fn triple_witness(
    session: &DecisionSession<'_>,
    game: &crate::effects::EffectWindow,
    current: &EvaluatedCharacteristics,
    spec: &MultiTargetSpec,
    x: Option<u32>,
    slots: &mut [CastSlotOffer],
) -> Option<Vec<Vec<TargetRef>>> {
    const MAX: usize = MAX_DECISION_ITEMS;
    let [first, second, third] = slots else {
        return None;
    };
    let (a, b, c) = (
        first.targets.len(),
        second.targets.len(),
        third.targets.len(),
    );
    let stride = c.div_ceil(32);
    if a * b * stride + a * b.div_ceil(32) > MAX * MAX.div_ceil(32) {
        return None;
    }
    let chosen = x.map(|v| RulesInteger::from(i64::from(v)));
    let words = game
        .spell_target_triple_rows(
            session.actor,
            spec,
            [&first.targets, &second.targets, &third.targets],
            chosen.as_ref(),
            current,
        )
        .ok()??;
    let valid = || {
        words.iter().enumerate().flat_map(|(index, &word)| {
            let mut bits = word;
            std::iter::from_fn(move || {
                if bits == 0 {
                    return None;
                }
                let k = (index % stride) * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                Some([index / stride / b, index / stride % b, k])
            })
        })
    };
    let witness = valid().next()?;
    let mut maps = [a, b, c].map(|n| vec![usize::MAX; n]);
    for row in valid() {
        for (map, idx) in maps.iter_mut().zip(row) {
            map[idx] = 0;
        }
    }
    let mut sample = Vec::new();
    for ((slot, map), idx) in slots.iter_mut().zip(&mut maps).zip(witness) {
        sample.push(vec![slot.targets[idx]]);
        let mut kept = 0;
        let mut indices = map.iter_mut();
        slot.targets.retain(|_| {
            let Some(index) = indices.next() else {
                return false;
            };
            if *index == usize::MAX {
                return false;
            }
            *index = kept;
            kept += 1;
            true
        });
    }
    let [first, second, third] = slots else {
        return None;
    };
    let b = second.targets.len();
    let width = third.targets.len().div_ceil(32);
    first.second_target_masks = vec![vec![0; b.div_ceil(32)]; first.targets.len()];
    first.third_target_masks = vec![0; first.targets.len() * b * width];
    for [i, j, k] in valid() {
        let (i, j, k) = (maps[0][i], maps[1][j], maps[2][k]);
        first.second_target_masks[i][j / 32] |= 1 << (j % 32);
        first.third_target_masks[(i * b + j) * width + k / 32] |= 1 << (k % 32);
    }
    Some(sample)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compound_groups(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    program: &Program,
    text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    targets: &[TargetRef],
    price: &GroupPrice<'_>,
) -> Option<CastOffer> {
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    let body = def.body.for_target_payment(|cost| price.pays(cost));
    let BodyTarget::MultiTarget(spec) = &*body.target else {
        return None;
    };
    let divided = spec.division_slot.is_some();
    let distinct = !divided
        && spec.slots.iter().enumerate().all(|(i, slot)| {
            (0..i).all(|j| {
                slot.relations
                    .contains(&TargetSlotRelation::DistinctFromSlot(j as u8))
            }) && slot
                .relations
                .iter()
                .all(|r| matches!(r, TargetSlotRelation::DistinctFromSlot(_)))
        });
    let chained = !divided
        && !distinct
        && spec.slots.len() >= 3
        && spec.slots.iter().any(|s| !s.relations.is_empty())
        && spec.slots.iter().enumerate().all(|(i, s)| {
            s.relations
                .iter()
                .all(|r| usize::from(r.referenced_slot()) + 1 == i)
        });
    let joint = !divided
        && spec.slots.len() == 3
        && (!spec.constraints.is_empty()
            || (!distinct && !chained && spec.slots.iter().any(|slot| !slot.relations.is_empty())));
    if !target_capacity(session, spec.slots.len())
        || (!joint && !spec.constraints.is_empty())
        || spec.scale_additional_cost_beyond_first
        || body.has_multi_target_constraints()
        || matches!(
            program.conditional_flash,
            Some(SelfFlashPermission::IfTargets(_))
        )
        || (divided && (!price.additional.is_empty() || !resources.is_empty()))
        || !price.mode_slots.is_empty()
        || resources
            .iter()
            .any(|r| matches!(r, NativeCastResource::Splice { .. }))
        || spec.slots.iter().any(|s| {
            s.per_player.is_some()
                || s.per_player_condition.is_some()
                || s.chooser.is_some()
                || (!joint && !distinct && !chained && !s.relations.is_empty())
                || (!divided && (s.kicker_widened_kind.is_some() || s.kicker_widened_max.is_some()))
        })
    {
        return None;
    }
    let post = if plan.taps.is_empty() {
        None
    } else {
        Some(session.resolve_post_tap_state(&plan.taps)?)
    };
    let game = post.as_deref().unwrap_or(session.state).execution();
    let domains = game
        .spell_target_domains(
            session.actor,
            source,
            &body,
            price.x.map(|x| RulesInteger::from(i64::from(x))).as_ref(),
        )
        .ok()??;
    if domains.len() != spec.slots.len() {
        return None;
    }
    let current = game.evaluated_characteristics_shared().ok()?;
    let variation = target_price(program, &current, false);
    if variation.identity || (!distinct && (variation.life_per_target || variation.mana_per_target))
    {
        return None;
    }
    if !divided && !game.fixed_slots_share_price(spec, &current) {
        return None;
    }
    let rules = game.must_target_sets(session.actor, &current);
    let mut requirements = target_requirements(
        session,
        targets,
        rules,
        domains
            .iter()
            .flat_map(|d| d.targets.iter().copied())
            .collect(),
    )?;
    let mut slots = Vec::new();
    let mut groups = Vec::new();
    for domain in domains {
        let legal: BTreeSet<TargetRef> = domain.targets.into_iter().collect();
        let candidates: Vec<TargetRef> = targets
            .iter()
            .copied()
            .filter(|t| legal.contains(t))
            .collect();
        if candidates.is_empty()
            || !target_capacity(session, candidates.len())
            || ((joint || chained) && legal.len() != candidates.len())
        {
            return None;
        }
        let (count, division, ask) = if let Some(total) = domain.division_total {
            let maximum = u16::try_from(domain.maximum.min(candidates.len())).ok()?;
            if domain.minimum > 1 || maximum == 0 {
                return None;
            }
            if RulesInteger::from(i64::from(maximum)) > total {
                return None;
            }
            (
                1,
                Some(CastDivision {
                    total: total.clone(),
                    maximum,
                    require_one_of: if requirements.len() == 1 {
                        requirements[0].clone()
                    } else {
                        Vec::new()
                    },
                }),
                format!("Divide {}", String::from(total)),
            )
        } else {
            if domain.minimum != domain.maximum || domain.minimum == 0 {
                return None;
            }
            (
                domain.minimum,
                None,
                describe_verified_slot_targets(session, &current, &candidates, slots.len()),
            )
        };
        if count > candidates.len() || !target_capacity(session, slots.len().saturating_add(count))
        {
            return None;
        }
        groups.push(DivisionGroup {
            candidates: candidates.clone(),
            count,
            division: division.as_ref().map(|d| (d.maximum, d.total.clone())),
        });
        slots.extend((0..count).map(|_| CastSlotOffer {
            require_each_of: Vec::new(),
            minimum: None,
            maximum: None,
            group: Some(domain.slot_index),
            tuples: Vec::new(),
            second_target_masks: Vec::new(),
            third_target_masks: Vec::new(),
            distinct_slots: false,
            division: division.clone(),
            ask: ask.clone(),
            targets: candidates.clone(),
        }));
    }
    let (slot_targets, target_division) = if joint || (chained && !requirements.is_empty()) {
        requirements.clear();
        (
            triple_witness(session, game, &current, spec, price.x, &mut slots)?,
            Vec::new(),
        )
    } else if chained {
        (chain_witness(game, &current, spec, &mut slots)?, Vec::new())
    } else if distinct {
        slots.first_mut()?.distinct_slots = true;
        (distinct_witness(&groups, &requirements)?, Vec::new())
    } else {
        division_witness(&groups, &requirements)?
    };
    if !divided || requirements.len() > 1 {
        slots.first_mut()?.require_each_of = requirements;
    }
    let payment_opt = (!plan.payment.payment.spend.is_empty()
        || plan.payment.use_granted_flashback
        || !plan.payment.restricted_mana.is_empty())
    .then(|| plan.payment.clone());
    let mut cast_pay = build_casting_payment(
        session,
        false,
        payment_opt.as_ref(),
        resources,
        price.additional,
        price.intent,
        None,
        false,
        &plan.hybrid_choices,
        price.x,
        price.gift_recipient,
    );
    cast_pay.slot_targets = slot_targets;
    cast_pay.target_division = target_division;
    let sample = GameCommand::CastWithResources {
        spell: source,
        target: None,
        payment: cast_pay,
    };
    session
        .validate_candidates_with_plan(plan, std::slice::from_ref(&sample))
        .first()?;
    Some(CastOffer {
        source,
        zone,
        untargeted: false,
        legal_targets: Vec::new(),
        cost_text: text.to_owned(),
        pay_sources: plan.pay_sources(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        hybrid_choices: plan.hybrid_choices.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: Some(slots),
        use_slot_targets: true,
        target_query: None,
        target_plans: Vec::new(),
        cost_options: None,
        x_resources: Vec::new(),
        resources: resources.to_vec(),
        sample_command: Some(sample),
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_spell_object(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    evaluated: &EvaluatedCharacteristics,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[TargetRef],
    own_hand: &[ObjectId],
    own_graveyard: &[ObjectId],
    own_battlefield: &[ObjectId],
) -> Option<CastOffer> {
    let primary = if native_prog.is_some_and(|p| p.split.is_some() && p.x_mana_symbols != 0) {
        None
    } else {
        probe_primary_cast(
            session,
            source,
            zone,
            native_prog,
            evaluated,
            mana_sources,
            candidate_targets,
            own_hand,
            own_graveyard,
            own_battlefield,
        )
    };
    let Some(prog) = native_prog else {
        return primary;
    };
    let base = object_mana_cost(native_prog)
        .with_extra_generic(commander_tax_generic(session, source, zone));
    let mut variants = Variants {
        session,
        source,
        zone,
        mana_sources,
        targets: candidate_targets,
        first: primary,
        options: Vec::new(),
        search: PriceSearch::default(),
    };
    if let Some(first) = &variants.first {
        if first.modes.is_some() || !first.x_resources.is_empty() {
            return variants.first;
        }
        if first.x_choices.is_some() {
            if let Some(options) = &first.cost_options {
                variants.options.clone_from(options);
            }
            variants.compound(
                prog,
                &base,
                own_hand,
                own_graveyard,
                own_battlefield,
                evaluated,
            );
            variants.register_prices();
            let mut spell = variants.first?;
            if !variants.options.is_empty() {
                spell.cost_options = Some(variants.options);
            }
            return Some(spell);
        }
        if let Some(opts) = &first.cost_options {
            variants.options.clone_from(opts);
        } else {
            variants.options.push(spell_to_cost_option(
                "normal".into(),
                "Cast normally".into(),
                first,
                first.resources.clone(),
            ));
        }
    }
    variants.compound(
        prog,
        &base,
        own_hand,
        own_graveyard,
        own_battlefield,
        evaluated,
    );
    if let Some(first) = &mut variants.first
        && first.kicker_options.is_some()
    {
        if variants.options.len() == 1 && !variants.search.pending() {
            return variants.first;
        }
        first.kicker_options = None;
    }
    if prog.gift.is_some()
        && !base.has_x
        && let Ok(opponents) = session.state.execution().opponents_of(session.actor)
    {
        for (index, &seat) in session
            .state
            .execution()
            .window()
            .original_participants()
            .iter()
            .enumerate()
        {
            if !opponents.contains(&seat) {
                continue;
            }
            let cost_text = object_cost_text(native_prog);
            let Some(spell) = session
                .spell_mana_plans(source, false, &base, mana_sources)
                .into_iter()
                .find_map(|plan| {
                    if fixed_ordered_slots(Some(prog)) {
                        return probe_announced_groups(
                            session,
                            source,
                            zone,
                            Some(prog),
                            &cost_text,
                            &plan,
                            &[],
                            candidate_targets,
                            &mut false,
                            GroupPrice {
                                gift_recipient: Some(seat),
                                ..Default::default()
                            },
                        );
                    }
                    if matches!(&prog.kind, ProgramKind::Spell(def)
                        if def.body.unpaid_target_bounds.is_some())
                    {
                        return variable_spell(
                            session,
                            source,
                            zone,
                            Some(prog),
                            &cost_text,
                            &plan,
                            &[],
                            candidate_targets,
                            GroupPrice {
                                gift_recipient: Some(seat),
                                ..Default::default()
                            },
                        );
                    }
                    probe_cast_with_resources_observing(
                        session,
                        source,
                        zone,
                        &cost_text,
                        &plan,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        candidate_targets,
                        Some(seat),
                        None,
                        &[],
                        &mut false,
                    )
                })
            else {
                continue;
            };
            variants.options.push(spell_to_cost_option(
                format!("gift-{index}"),
                "Promise gift".into(),
                &spell,
                Vec::new(),
            ));
            variants.first.get_or_insert(spell);
        }
    }
    if !base.hybrid.is_empty()
        && !base.has_x
        && matches!(zone, ObjectZone::Hand(_))
        && variants.options.len() == 1
        && variants.options[0].id == "normal"
        && variants.options[0].resources.is_empty()
        && (variants.options[0].slots.is_none() || fixed_ordered_slots(Some(prog)))
        && !variants.options[0].hybrid_choices.is_empty()
    {
        let mut seen_prices = BTreeSet::new();
        let mut payments = Vec::new();
        for (branch, (concrete, sides, life)) in hybrid_costs(&base).into_iter().enumerate() {
            let text = hybrid_payment_text(&concrete, life);
            if seen_prices.contains(&text) || text.len() > 240 {
                continue;
            }
            for mut plan in session.spell_mana_plans(source, false, &concrete, mana_sources) {
                plan.hybrid_choices.clone_from(&sides);
                if let Some(spell) = probe_cast_with_resources_or_multi(
                    session,
                    source,
                    zone,
                    Some(prog),
                    &text,
                    &plan,
                    &[],
                    candidate_targets,
                ) {
                    seen_prices.insert(text);
                    payments.push(spell_to_cost_option(
                        format!("payment-{branch}"),
                        "Pay".into(),
                        &spell,
                        Vec::new(),
                    ));
                    break;
                }
            }
        }
        if !payments.is_empty() {
            variants.options = payments;
        }
    }
    if let Some(adv) = &prog.adventure {
        variants.spell_side("Adventure", &program_mana_cost(adv), None, true);
    }
    if let Some(split) = &prog.split {
        let left = program_mana_cost(&split.left);
        let right = program_mana_cost(&split.right);
        let names = session.split_face_names(source);
        variants.face(
            names.map_or("Left half", |faces| faces[0].as_str()),
            &left,
            CastFace::SplitLeft,
        );
        variants.face(
            names.map_or("Right half", |faces| faces[1].as_str()),
            &right,
            CastFace::SplitRight,
        );
        if split.fuse {
            let mut fused = left.with_extra_cost(&right);
            fused.x_count += right.x_count;
            fused.has_x |= right.has_x;
            variants.face("Fuse both halves", &fused, CastFace::SplitBoth);
        }
        for (idx, extra) in split.extra_faces.iter().enumerate() {
            if let Ok(index) = u8::try_from(idx) {
                variants.face(
                    &format!("Face {}", idx + 3),
                    &program_mana_cost(extra),
                    CastFace::SplitExtra { index },
                );
            }
        }
    }
    if let Some(back) = &prog.modal_back
        && !back.card_types.contains(&CardType::Land)
    {
        variants.face(
            "Cast back face",
            &program_mana_cost(back),
            CastFace::ModalBack,
        );
    }
    if let Some(disturb) = &prog.disturb
        && matches!(zone, ObjectZone::Graveyard(_))
    {
        variants.face(
            "Disturb",
            &ParsedManaCost::from_native(&disturb.cost, &[], 0),
            CastFace::Disturb,
        );
    }
    if let Some(proto) = &prog.prototype {
        variants.face("Prototype", &program_mana_cost(proto), CastFace::Prototype);
    }
    if let Some(condition) = &prog.conditional_cost {
        let mut cond_prices = vec![ParsedManaCost::default()];
        match condition {
            Conditional::MutateHybrid(costs) | Conditional::MayhemHybrid(costs) => {
                cond_prices.extend(costs.iter().map(|c| ParsedManaCost::from_native(c, &[], 0)));
            }
            Conditional::Mutate(mana)
            | Conditional::Mayhem(mana)
            | Conditional::ControlsCommander(mana)
            | Conditional::Prowl(mana)
            | Conditional::Spectacle(mana)
            | Conditional::Evoke(mana)
            | Conditional::Condition { mana, .. }
            | Conditional::Surge { mana, .. }
            | Conditional::Freerunning { mana, .. }
            | Conditional::Bestow { mana, .. }
            | Conditional::Overload { mana, .. }
            | Conditional::Cleave { mana, .. }
            | Conditional::EndStep { mana, .. }
            | Conditional::EndStepExtra { mana, .. } => {
                cond_prices.push(ParsedManaCost::from_native(mana, &[], 0));
            }
            _ => {}
        }
        for price in cond_prices {
            variants.add("Alternative cost", &price, None, false, true, Vec::new());
        }
    }
    variants.resources(
        prog,
        &base,
        own_battlefield,
        own_hand,
        own_graveyard,
        evaluated,
    );
    variants.register_prices();
    let mut first = variants.first?;
    if !variants.options.is_empty()
        && (variants.options.len() > 1
            || variants.search.pending()
            || variants
                .options
                .first()
                .is_some_and(|o| o.id != "normal" || !o.hybrid_choices.is_empty()))
    {
        first.cost_options = Some(variants.options);
    }
    Some(first)
}

pub(crate) fn probe_prepared(
    session: &DecisionSession<'_>,
    source: ObjectId,
    spell: &Program,
    mana_sources: &[ManaSourceInfo],
    targets: &[TargetRef],
) -> Option<CastOffer> {
    let mut variants = Variants {
        session,
        source,
        zone: ObjectZone::Battlefield,
        mana_sources,
        targets,
        first: None,
        options: Vec::new(),
        search: PriceSearch::default(),
    };
    variants.face(
        "Cast prepared spell",
        &program_mana_cost(spell),
        CastFace::Prepare,
    );
    variants.register_prices();
    let mut first = variants.first?;
    first.cost_options = Some(variants.options);
    Some(first)
}

pub(crate) struct Variants<'a, 's> {
    pub(crate) session: &'a DecisionSession<'s>,
    pub(crate) source: ObjectId,
    pub(crate) zone: ObjectZone,
    pub(crate) mana_sources: &'a [ManaSourceInfo],
    pub(crate) targets: &'a [TargetRef],
    pub(crate) first: Option<CastOffer>,
    pub(crate) options: Vec<CastCostOption>,
    pub(crate) search: PriceSearch,
}

impl Variants<'_, '_> {
    pub(crate) fn quote(
        &mut self,
        label: String,
        cost: &ParsedManaCost,
        x: Option<u32>,
        intent: Option<CastIntent>,
        additional: &[AdditionalCostChoice],
        resources: Vec<NativeCastResource>,
    ) -> bool {
        let sources: Vec<ManaSourceInfo> = self
            .mana_sources
            .iter()
            .filter(|s| !resources.iter().any(|r| r.source() == s.source))
            .cloned()
            .collect();
        let plans = if intent.as_ref().is_some_and(|i| i.open_mana_window) {
            vec![ManaPlan::free()]
        } else {
            let kicked = self
                .session
                .printed_program(self.source)
                .is_some_and(|prog| {
                    additional
                        .iter()
                        .any(|entry| additional_cost_is_kicked(prog, usize::from(entry.index)))
                });
            self.session.spell_mana_plans_with_flags(
                self.source,
                SpellRestrictedSpendFlags {
                    kicked,
                    chosen_x: x,
                    ..Default::default()
                },
                cost,
                &sources,
            )
        };
        let prog = self.session.printed_program(self.source);
        let Some(spell) = plans.into_iter().find_map(|plan| {
            variable_spell(
                self.session,
                self.source,
                self.zone,
                prog,
                &cost.format_mana_text(),
                &plan,
                &resources,
                self.targets,
                GroupPrice {
                    intent: intent.as_ref(),
                    additional,
                    x,
                    ..Default::default()
                },
            )
            .or_else(|| {
                probe_cast_with_resources_observing(
                    self.session,
                    self.source,
                    self.zone,
                    &cost.format_mana_text(),
                    &plan,
                    None,
                    false,
                    x,
                    false,
                    &resources,
                    self.targets,
                    None,
                    intent.as_ref(),
                    additional,
                    &mut false,
                )
            })
            .or_else(|| {
                probe_announced_groups(
                    self.session,
                    self.source,
                    self.zone,
                    prog,
                    &cost.format_mana_text(),
                    &plan,
                    &resources,
                    self.targets,
                    &mut false,
                    GroupPrice {
                        intent: intent.as_ref(),
                        additional,
                        x,
                        ..Default::default()
                    },
                )
            })
        }) else {
            return false;
        };
        let mut option = spell_to_cost_option(
            format!("price-{}", self.options.len()),
            truncate_utf8_bytes(&label, 256),
            &spell,
            resources,
        );
        option.x = x;
        if let Some(ref intent) = intent {
            option.intent = Some(intent.clone());
        }
        self.first.get_or_insert(spell);
        self.options.push(option);
        true
    }

    fn compound(
        &mut self,
        prog: &Program,
        base: &ParsedManaCost,
        hand: &[ObjectId],
        grave: &[ObjectId],
        battlefield: &[ObjectId],
        evaluated: &EvaluatedCharacteristics,
    ) {
        use crate::characteristics::{SpellCostModifier, StaticContinuousAbility};
        let game = self.session.state.execution();
        let actor = self.session.actor;
        let id = self.source;
        if !base.has_x && base.generic > 0 && game.spell_has_assist(prog, id, actor, evaluated) {
            let mut minimum = base.clone();
            minimum.generic = 0;
            let mut assist_overflow = false;
            let spell_policy = game.cast_mana_spend_policy(actor, id);
            let pool = self.session.actor_pool();
            let minimum_ok = solve_mana_plan_from_pool_checked_with_policy(
                &minimum,
                &pool,
                self.mana_sources,
                &spell_policy,
                &mut assist_overflow,
            )
            .is_some();
            if assist_overflow {
                self.session.record_capacity_exceeded();
            }
            if minimum_ok {
                let participants = game.window().original_participants();
                for (idx, &seat) in participants.iter().enumerate() {
                    if seat == actor {
                        continue;
                    }
                    let intent = CastIntent {
                        assistant_seat: Some(seat),
                        open_mana_window: true,
                        ..Default::default()
                    };
                    let label = if participants.len() == 2 {
                        "Ask for help".into()
                    } else {
                        format!("Ask player {} for help", idx + 1)
                    };
                    self.quote(label, base, None, Some(intent), &[], Vec::new());
                }
            }
        }

        let xs = if base.has_x {
            self.first
                .as_ref()
                .and_then(|s| s.x_choices.as_ref())
                .into_iter()
                .flatten()
                .map(|p| Some(p.x))
                .collect::<Vec<_>>()
        } else {
            vec![None]
        };

        let mut reductions = Vec::new();
        let mut counters = Vec::new();
        for &perm_id in battlefield {
            let Some(perm) = evaluated.get(perm_id) else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                let StaticContinuousAbility::CostModifier { modifier, .. } = rule else {
                    continue;
                };
                match modifier {
                    SpellCostModifier::OptionalPayLifeColorDiscount { life, color, .. } => {
                        if !reductions.iter().any(|(h, _, _)| *h == perm_id) {
                            reductions.push((perm_id, *life, *color));
                        }
                    }
                    SpellCostModifier::OptionalVariableManaForCounters { .. }
                        if !counters.contains(&perm_id) =>
                    {
                        counters.push(perm_id);
                    }
                    _ => {}
                }
            }
        }

        let mut kicked = Vec::new();
        if let Some(options) = self.first.as_ref().and_then(|s| s.kicker_options.clone()) {
            if counters.is_empty() && reductions.is_empty() && self.options.len() == 1 {
                return;
            }
            for option in options {
                let mut cost = base.clone();
                let mut additional = Vec::new();
                for index in std::iter::once(option.index).chain(option.second_index) {
                    let (Additional::Kicker(mana) | Additional::Multikicker(mana)) =
                        &prog.additional_cast_costs[usize::from(index)]
                    else {
                        return;
                    };
                    let price = ParsedManaCost::from_native(mana, &[], 0);
                    for _ in 0..option.times {
                        cost = cost.with_extra_cost(&price);
                    }
                    additional.push(AdditionalCostChoice {
                        index,
                        times: u32::from(option.times),
                    });
                }
                let label = if option.second_index.is_some() {
                    option.label
                } else if option.times > 1 {
                    format!("Kicker {} ×{}", option.index + 1, option.times)
                } else {
                    format!("Kicker {}", option.index + 1)
                };
                if self.quote(label.clone(), &cost, None, None, &additional, Vec::new()) {
                    kicked.push((cost, CastIntent::default(), label, additional));
                }
            }
        }

        if !reductions.is_empty() && !base.has_x && !kicker_changes_targets(prog) {
            let mut singles = Vec::new();
            for (idx, printed) in prog.additional_cast_costs.iter().enumerate() {
                let Ok(index) = u16::try_from(idx) else { break };
                let (Additional::Kicker(mana) | Additional::Multikicker(mana)) = printed else {
                    continue;
                };
                let price = ParsedManaCost::from_native(mana, &[], 0);
                let previous = kicked
                    .iter()
                    .filter_map(|(_, _, _, costs)| match costs.as_slice() {
                        [cost] if cost.index == index => Some(cost.times),
                        _ => None,
                    })
                    .max()
                    .unwrap_or(0);
                let max = if matches!(printed, Additional::Kicker(_)) {
                    singles.push((index, price.clone()));
                    1
                } else {
                    previous.saturating_add(u32::try_from(reductions.len()).unwrap_or(u32::MAX))
                };
                let mut total = base.clone();
                for times in 1..=max {
                    total = total.with_extra_cost(&price);
                    if times <= previous {
                        continue;
                    }
                    let label = if times == 1 {
                        format!("Kicker {}", index + 1)
                    } else {
                        format!("Kicker {} ×{times}", index + 1)
                    };
                    kicked.push((
                        total.clone(),
                        CastIntent::default(),
                        label,
                        vec![AdditionalCostChoice { index, times }],
                    ));
                }
            }
            if let [(a, left), (b, right)] = singles.as_slice()
                && !kicked.iter().any(|(_, _, _, costs)| costs.len() == 2)
            {
                let costs = [*a, *b]
                    .into_iter()
                    .map(|index| AdditionalCostChoice { index, times: 1 })
                    .collect();
                kicked.push((
                    base.with_extra_cost(left).with_extra_cost(right),
                    CastIntent::default(),
                    "Both kickers".into(),
                    costs,
                ));
            }
        }

        let available = available_mana(&self.session.actor_pool(), self.mana_sources);
        if !counters.is_empty() || !reductions.is_empty() {
            let life = Arc::new(reductions);
            let counters = Arc::new(counters);
            for &x in &xs {
                let ordinary = (
                    base.with_x(x.unwrap_or(0)),
                    CastIntent::default(),
                    String::new(),
                    Vec::new(),
                );
                for (base, _, title, additional) in std::iter::once(&ordinary).chain(&kicked) {
                    self.family(PriceFamily::Modifiers {
                        base: base.clone(),
                        x,
                        title: title.clone(),
                        additional: additional.clone(),
                        life: Arc::clone(&life),
                        counters: Arc::clone(&counters),
                        available,
                    });
                }
            }
        }

        let grouped = fixed_ordered_slots(Some(prog));
        let without_base = self.first.is_none();
        let mut without_base_kickers: Vec<(u16, ParsedManaCost)> = Vec::new();
        for (idx, choice) in prog.additional_cast_costs.iter().enumerate() {
            if let Additional::Multikicker(mana) = choice
                && let Ok(index) = u16::try_from(idx)
            {
                let step = ParsedManaCost::from_native(mana, &[], 0);
                if grouped || kicker_changes_targets(prog) {
                    for &x in &xs {
                        let maximum = available
                            .checked_div(step.total())
                            .unwrap_or(MAX_DECISION_ITEMS as u32);
                        self.family(PriceFamily::Multikicker {
                            base: base.with_x(x.unwrap_or(0)),
                            step: step.clone(),
                            index,
                            x,
                            minimum: 1,
                            maximum,
                        });
                    }
                    continue;
                }
                if without_base
                    && step.total() > 0
                    && available >= base.with_extra_cost(&step).total()
                {
                    for &x in &xs {
                        let base_x = base.with_x(x.unwrap_or(0));
                        let cost_1 = base_x.with_extra_cost(&step);
                        if !self.quote(
                            "Kicked ×1".into(),
                            &cost_1,
                            x,
                            None,
                            &[AdditionalCostChoice { index, times: 1 }],
                            Vec::new(),
                        ) {
                            continue;
                        }
                        let maximum = available
                            .checked_div(step.total())
                            .unwrap_or(MAX_DECISION_ITEMS as u32);
                        if maximum >= 2 {
                            self.family(PriceFamily::Multikicker {
                                base: base_x,
                                step: step.clone(),
                                index,
                                x,
                                minimum: 2,
                                maximum,
                            });
                        }
                    }
                    continue;
                }
            }
            let (label, price, extra) = match choice {
                Additional::Kicker(mana)
                    if grouped || base.has_x || kicker_changes_targets(prog) || without_base =>
                {
                    ("Kicker", mana, &[][..])
                }
                Additional::Buyback(mana) => ("Buyback", mana, &[][..]),
                Additional::KickerExtra { mana, extra } => ("Kicker", mana, extra.as_slice()),
                Additional::BuybackExtra { mana, extra } => ("Buyback", mana, extra.as_slice()),
                _ => continue,
            };
            let Ok(index) = u16::try_from(idx) else {
                continue;
            };
            let additional = [AdditionalCostChoice { index, times: 1 }];
            let combined = base.with_extra_cost(&ParsedManaCost::from_native(price, &[], 0));
            for &x in &xs {
                let cost = combined.with_x(x.unwrap_or(0));
                let reveal = extra.iter().find_map(|c| match c {
                    Extra::RevealHand {
                        count: Some(count),
                        allow_controlled,
                        whole_hand: false,
                        ..
                    } => Some((usize::from(count.get()), *allow_controlled)),
                    _ => None,
                });
                if extra.iter().any(|c| {
                    matches!(
                        c,
                        Extra::SourceAction(SourceActivationCost::ChooseCreatureType)
                    )
                }) {
                    let Some((count, controlled)) = reveal else {
                        continue;
                    };
                    let mut by_type = BTreeMap::<_, Vec<ObjectId>>::new();
                    for &h in hand
                        .iter()
                        .chain(battlefield.iter().filter(|_| controlled))
                        .filter(|&&h| h != self.source)
                    {
                        let Some(view) = evaluated.get(h) else {
                            continue;
                        };
                        if !view.has_type(CardType::Creature) {
                            continue;
                        }
                        for &ty in &view.current_creature_subtypes {
                            by_type.entry(ty).or_default().push(h);
                        }
                    }
                    for (ty, mut pool) in by_type {
                        if pool.len() < count {
                            continue;
                        }
                        let Some(name) = game.creature_vocabulary().label(ty) else {
                            continue;
                        };
                        let intent = CastIntent {
                            creature_type: Some(name.to_owned()),
                            ..Default::default()
                        };
                        let resources = pool
                            .iter()
                            .take(count)
                            .copied()
                            .map(|id| NativeCastResource::Resource(CastResource::ExtraCost(id)))
                            .collect();
                        if self.quote(
                            format!("Behold {count} · {name}"),
                            &cost,
                            x,
                            Some(intent),
                            &additional,
                            resources,
                        ) && let Some(last) = self.options.last_mut()
                        {
                            pool.retain(|h| !last.pay_sources.contains(h));
                            last.candidates = pool;
                        }
                    }
                    continue;
                }
                if !extra.iter().any(Extra::uses_selected_objects) {
                    let title = extra
                        .iter()
                        .find_map(|c| match c {
                            Extra::PayLife(crate::activated::ExtraLifeCost::Fixed(n)) => {
                                Some(format!("{label} · Pay {n} life"))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| {
                            if without_base
                                && matches!(choice, Additional::Kicker(_))
                                && prog.additional_cast_costs.len() > 1
                            {
                                format!("Kicker {}", usize::from(index) + 1)
                            } else {
                                label.into()
                            }
                        });
                    if self.quote(title, &cost, x, None, &additional, Vec::new())
                        && without_base
                        && !grouped
                        && !base.has_x
                        && !kicker_changes_targets(prog)
                        && matches!(choice, Additional::Kicker(_))
                    {
                        without_base_kickers
                            .push((index, ParsedManaCost::from_native(price, &[], 0)));
                    }
                } else {
                    let mut branches = Vec::new();
                    collect_extra_cast_branches(
                        self.session,
                        extra,
                        self.source,
                        hand,
                        grave,
                        battlefield,
                        &mut branches,
                        &mut Vec::new(),
                    );
                    for (verb, pool) in branches {
                        let start = self.options.len();
                        for source in pool {
                            if !self.quote(
                                format!("{label} · {verb}"),
                                &cost,
                                x,
                                None,
                                &additional,
                                vec![NativeCastResource::Resource(CastResource::ExtraCost(
                                    source,
                                ))],
                            ) {
                                continue;
                            }
                            let Some(mut row) = self.options.pop() else {
                                continue;
                            };
                            let same = self.options[start..].iter_mut().find(|other| {
                                let mut normalized = row.clone();
                                normalized.id.clone_from(&other.id);
                                normalized.resources.clone_from(&other.resources);
                                normalized.candidates.clone_from(&other.candidates);
                                **other == normalized
                            });
                            if let Some(group) = same {
                                if !group.candidates.contains(&source) {
                                    group.candidates.push(source);
                                }
                            } else {
                                row.candidates.push(source);
                                self.options.push(row);
                            }
                        }
                        if self.options.len() > start + 1 {
                            for option in &mut self.options[start..] {
                                let name = self.session.object_name(option.candidates[0]);
                                option.label =
                                    truncate_utf8_bytes(&format!("{label} · {verb} {name}"), 256);
                            }
                        }
                    }
                }
            }
        }
        if let [(first, left), (second, right)] = without_base_kickers.as_slice() {
            let combined = base.with_extra_cost(left).with_extra_cost(right);
            self.quote(
                "Both kickers".into(),
                &combined,
                None,
                None,
                &[
                    AdditionalCostChoice {
                        index: *first,
                        times: 1,
                    },
                    AdditionalCostChoice {
                        index: *second,
                        times: 1,
                    },
                ],
                Vec::new(),
            );
        }
    }

    fn face(&mut self, label: &str, price: &ParsedManaCost, face: CastFace) {
        self.spell_side(label, price, Some(face), false);
    }

    fn spell_side(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<CastFace>,
        adventure: bool,
    ) {
        if !price.has_x {
            self.add(label, price, face, adventure, false, Vec::new());
            return;
        }
        let available = available_mana(&self.session.actor_pool(), self.mana_sources);
        self.family(PriceFamily::Side {
            label: label.to_owned(),
            cost: price.clone(),
            face,
            adventure,
            maximum: available / price.x_count.max(1),
        });
    }

    pub(crate) fn add(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<CastFace>,
        adventure: bool,
        alternative: bool,
        resources: Vec<NativeCastResource>,
    ) -> bool {
        self.add_priced(label, price, face, adventure, alternative, resources, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_priced(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<CastFace>,
        adventure: bool,
        alternative: bool,
        resources: Vec<NativeCastResource>,
        x: Option<u32>,
    ) -> bool {
        let tax = commander_tax_generic(self.session, self.source, self.zone);
        let price =
            &price
                .clone()
                .with_extra_generic(if adventure || face.is_some() || alternative {
                    tax
                } else {
                    0
                });
        let sources;
        let mana_sources = if resources.is_empty() {
            self.mana_sources
        } else {
            sources = self
                .mana_sources
                .iter()
                .filter(|mana| !resources.iter().any(|r| r.source() == mana.source))
                .cloned()
                .collect::<Vec<_>>();
            &sources
        };
        let prog = self.session.printed_program(self.source);
        let spell = self
            .session
            .spell_mana_plans_with_flags(
                self.source,
                SpellRestrictedSpendFlags {
                    paid_alternative: alternative || face == Some(CastFace::Disturb),
                    chosen_x: x,
                    ..Default::default()
                },
                price,
                mana_sources,
            )
            .into_iter()
            .find_map(|plan| {
                let text = price.format_mana_text();
                if face.is_none() && !adventure && !alternative && fixed_ordered_slots(prog) {
                    return probe_announced_groups(
                        self.session,
                        self.source,
                        self.zone,
                        prog,
                        &text,
                        &plan,
                        &resources,
                        self.targets,
                        &mut false,
                        GroupPrice {
                            x,
                            ..Default::default()
                        },
                    );
                }
                let spell = probe_cast_with_resources_simple(
                    self.session,
                    self.source,
                    self.zone,
                    &text,
                    &plan,
                    face,
                    adventure,
                    x,
                    alternative,
                    &resources,
                    self.targets,
                );
                spell.or_else(|| {
                    if face != Some(CastFace::SplitBoth) {
                        return None;
                    }
                    let split = prog?.split.as_deref()?;
                    let mut slots = Vec::new();
                    for half in [&split.left, &split.right] {
                        let ProgramKind::Spell(def) = &half.kind else {
                            return None;
                        };
                        let clauses = def
                            .body
                            .instructions
                            .iter()
                            .filter(|i| matches!(i, Instruction::FixedTargetClause(_)))
                            .count();
                        let required =
                            clauses.max(usize::from(!matches!(*def.body.target, BodyTarget::None)));
                        slots.extend((0..required).map(|_| self.targets.to_vec()));
                    }
                    if slots.len() < 2 || !target_capacity(self.session, slots.len()) {
                        return None;
                    }
                    probe_target_groups(
                        self.session,
                        self.source,
                        self.zone,
                        &text,
                        &plan,
                        &resources,
                        false,
                        &mut false,
                        false,
                        slots,
                        None,
                        None,
                        face,
                        adventure,
                        alternative,
                        &[],
                        GroupPrice {
                            x,
                            ..Default::default()
                        },
                    )
                })
            });
        let Some(spell) = spell else {
            return false;
        };
        let id = format!("variant-{}", self.options.len());
        let mut option =
            spell_to_cost_option(id, truncate_utf8_bytes(label, 240), &spell, resources);
        option.x = x;
        if self.options.iter().any(|other| {
            other.intent == option.intent
                && other.x == option.x
                && other.additional == option.additional
                && other.gift_recipient == option.gift_recipient
                && other.face == option.face
                && other.adventure == option.adventure
                && other.use_alternative == option.use_alternative
                && other.hybrid_choices == option.hybrid_choices
                && other.resources == option.resources
                && other.payment == option.payment
        }) {
            return true;
        }
        self.first.get_or_insert(spell);
        self.options.push(option);
        true
    }

    fn resources(
        &mut self,
        prog: &Program,
        base: &ParsedManaCost,
        battlefield: &[ObjectId],
        hand: &[ObjectId],
        graveyard: &[ObjectId],
        evaluated: &EvaluatedCharacteristics,
    ) {
        let game = self.session.state.execution();
        let actor = self.session.actor;
        let native_char = evaluated.get(self.source);
        let keywords = &prog.printed_keywords;
        let has_keyword = |kw: KeywordAbility| {
            keywords.contains(&kw)
                || native_char.is_some_and(|c| {
                    c.has_keyword(kw) || game.spell_has_granted_keyword(evaluated, c, actor, kw)
                })
        };
        let convoke = has_keyword(KeywordAbility::Convoke);
        let improvise = has_keyword(KeywordAbility::Improvise)
            || native_char.is_some_and(|c| {
                !c.has_type(CardType::Artifact) && evaluated.grants_improvise(actor)
            });
        let bargain = has_keyword(KeywordAbility::Bargain);
        if convoke || improvise {
            self.tap_payments(base, battlefield, evaluated, convoke, improvise);
        }
        if matches!(self.zone, ObjectZone::Graveyard(_))
            && let Some(fb) = &prog.flashback
        {
            let cost = ParsedManaCost::from_native(fb, &[], 0);
            for (tap, required) in [
                (true, prog.flashback_tap_white_creatures),
                (false, prog.flashback_sacrifice_creatures),
            ] {
                if required == 0 {
                    continue;
                }
                let eligible = battlefield
                    .iter()
                    .copied()
                    .filter(|&id| {
                        let tapped = game
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|c| c.tapped() == Some(true));
                        evaluated.get(id).is_some_and(|v| {
                            v.has_type(CardType::Creature)
                                && (!tap || (!tapped && v.current_colors.contains(&Color::White)))
                        })
                    })
                    .collect::<Vec<_>>();
                let verb = if tap { "tap" } else { "sacrifice" };
                self.pool(
                    &format!("Flashback — {verb} {required}"),
                    &cost,
                    &eligible,
                    usize::from(required),
                    |id| {
                        NativeCastResource::Resource(if tap {
                            CastResource::TapForFlashback(id)
                        } else {
                            CastResource::FlashbackSacrifice(id)
                        })
                    },
                );
            }
        }
        if prog.graveyard_creature_exile_cost > 0 {
            let eligible = graveyard
                .iter()
                .copied()
                .filter(|&h| {
                    h != self.source
                        && self
                            .session
                            .printed_program(h)
                            .is_some_and(|p| p.card_types.contains(&CardType::Creature))
                })
                .collect::<Vec<_>>();
            self.pool(
                "Exile creatures",
                base,
                &eligible,
                usize::from(prog.graveyard_creature_exile_cost),
                |id| NativeCastResource::Resource(CastResource::ExileGraveyardCreatureForSpell(id)),
            );
        }
        for &perm_id in battlefield {
            let name = self.session.object_name(perm_id);
            if bargain {
                self.add(
                    &format!("Bargain — sacrifice {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![NativeCastResource::Resource(CastResource::Bargain(perm_id))],
                );
            }
            if prog.casualty.is_some() {
                self.add(
                    &format!("Casualty — sacrifice {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![NativeCastResource::Resource(CastResource::Casualty(
                        perm_id,
                    ))],
                );
            }
            if prog.tap_creatures_cast_cost {
                self.add(
                    &format!("Tap {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![NativeCastResource::Resource(
                        CastResource::TapCreatureForSpell(perm_id),
                    )],
                );
            }
            match &prog.conditional_cost {
                Some(Conditional::WebSlinging(mana)) => {
                    self.add(
                        &format!("Web-slinging — return {name}"),
                        &ParsedManaCost::from_native(mana, &[], 0),
                        None,
                        false,
                        true,
                        vec![NativeCastResource::Resource(CastResource::WebSlinging(
                            perm_id,
                        ))],
                    );
                }
                Some(Conditional::Sneak {
                    mana,
                    hybrid_symbols,
                }) => {
                    self.add(
                        &format!("Sneak — return {name}"),
                        &ParsedManaCost::from_native(mana, hybrid_symbols, 0),
                        None,
                        false,
                        true,
                        vec![NativeCastResource::Resource(CastResource::Sneak(perm_id))],
                    );
                }
                Some(Conditional::TapPermanents { mana, count: 1, .. }) => {
                    self.add(
                        &format!("Tap {name}"),
                        &ParsedManaCost::from_native(mana, &[], 0),
                        None,
                        false,
                        true,
                        vec![NativeCastResource::Resource(
                            CastResource::TapForAlternative(perm_id),
                        )],
                    );
                }
                Some(Conditional::Emerge { mana, .. } | Conditional::Offering { mana, .. }) => {
                    let emerge = matches!(prog.conditional_cost, Some(Conditional::Emerge { .. }));
                    let (label, resource) = if emerge {
                        (
                            "Emerge",
                            NativeCastResource::Resource(CastResource::Emerge(perm_id)),
                        )
                    } else {
                        (
                            "Offering",
                            NativeCastResource::Resource(CastResource::Offering(perm_id)),
                        )
                    };
                    let mut price = ParsedManaCost::from_native(mana, &[], 0);
                    if !emerge && let Some(sacrificed) = self.session.printed_program(perm_id) {
                        let discount = program_mana_cost(sacrificed);
                        for (color, count) in discount.colored {
                            if let Some(pip) = price.colored.get_mut(&color) {
                                *pip = pip.saturating_sub(count);
                            }
                        }
                        price.colored.retain(|_, amount| *amount != 0);
                    }
                    let max_rem = price.generic.min(available_mana(
                        &self.session.actor_pool(),
                        self.mana_sources,
                    ));
                    for remaining in 0..=max_rem {
                        price.generic = remaining;
                        if self.add(
                            &format!("{label} — sacrifice {name}"),
                            &price,
                            None,
                            false,
                            true,
                            vec![resource],
                        ) {
                            break;
                        }
                    }
                }
                _ => {}
            }
            for red in &prog.cast_reductions {
                if let CastReduction::RemoveCounters { per_counter, .. } = red
                    && evaluated.get(perm_id).is_some_and(|v| v.has_any_counter)
                    && *per_counter != 0
                {
                    let per_counter = u32::from(*per_counter);
                    self.family(PriceFamily::RemoveCounters {
                        base: base.clone(),
                        source: perm_id,
                        per_counter,
                        maximum: base.generic.div_ceil(per_counter),
                    });
                }
            }
        }
        let source_id = self.source;
        for &hand_id in hand.iter().filter(|&&h| h != source_id) {
            let name = self.session.object_name(hand_id);
            if let Some(Conditional::ExileHandCards { mana, count: 1, .. }) = &prog.conditional_cost
            {
                self.add(
                    &format!("Exile {name}"),
                    &ParsedManaCost::from_native(mana, &[], 0),
                    None,
                    false,
                    true,
                    vec![NativeCastResource::Resource(
                        CastResource::ExileHandForAlternative(hand_id),
                    )],
                );
            }
            if prog.reveal_colorless_creature_cast_cost {
                self.add(
                    &format!("Reveal {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![NativeCastResource::Resource(
                        CastResource::RevealColorlessCreature(hand_id),
                    )],
                );
            }
            if let Some(splice) = self
                .session
                .printed_program(hand_id)
                .and_then(|p| p.splice.as_ref())
            {
                let price =
                    base.with_extra_cost(&ParsedManaCost::from_native(&splice.cost, &[], 0));
                self.add(
                    &format!("Splice {name}"),
                    &price,
                    None,
                    false,
                    false,
                    vec![NativeCastResource::Splice {
                        card: hand_id,
                        target: None,
                    }],
                );
            }
        }
        for &gy_id in graveyard.iter().filter(|&&h| h != source_id) {
            let name = self.session.object_name(gy_id);
            for red in &prog.cast_reductions {
                if let CastReduction::ExileGraveyardCreatures { per_card } = red {
                    let mut cost = base.clone();
                    cost.generic = cost.generic.saturating_sub(u32::from(*per_card));
                    self.add(
                        &format!("Exile {name}"),
                        &cost,
                        None,
                        false,
                        false,
                        vec![NativeCastResource::Resource(
                            CastResource::ExileCreatureForReduction(gy_id),
                        )],
                    );
                }
            }
        }
    }

    fn pool(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        eligible: &[ObjectId],
        count: usize,
        make: impl Fn(ObjectId) -> NativeCastResource,
    ) {
        if count == 0 || count > eligible.len() {
            return;
        }
        let mut sorted = eligible.to_vec();
        sorted.sort_by_key(|&h| self.mana_sources.iter().any(|m| m.source == h));
        let resources = sorted.into_iter().take(count).map(make).collect();
        let before = self.options.len();
        if self.add(label, price, None, false, false, resources)
            && self.options.len() > before
            && let Some(option) = self.options.last_mut()
        {
            option.candidates = eligible
                .iter()
                .copied()
                .filter(|h| !option.pay_sources.contains(h))
                .collect();
        }
    }

    fn tap_payments(
        &mut self,
        base: &ParsedManaCost,
        battlefield: &[ObjectId],
        evaluated: &EvaluatedCharacteristics,
        convoke: bool,
        improvise: bool,
    ) {
        let cards = self.session.state.execution().window().cards();
        if convoke != improvise {
            let kind = if convoke {
                CardType::Creature
            } else {
                CardType::Artifact
            };
            let available: Vec<ObjectId> = battlefield
                .iter()
                .copied()
                .filter(|&id| {
                    cards.get(id).is_some_and(|c| c.tapped() == Some(false))
                        && evaluated.get(id).is_some_and(|v| v.has_type(kind))
                })
                .collect();
            for n in (1..=available.len().min(base.generic as usize)).rev() {
                let mut cost = base.clone();
                cost.generic -= n as u32;
                let mechanic = if convoke { "Convoke" } else { "Improvise" };
                self.pool(
                    &format!("{mechanic} — tap {n}"),
                    &cost,
                    &available,
                    n,
                    |id| {
                        NativeCastResource::Resource(if convoke {
                            CastResource::Convoke {
                                creature: id,
                                color: None,
                            }
                        } else {
                            CastResource::Improvise(id)
                        })
                    },
                );
            }
            if !convoke || base.colored.is_empty() {
                return;
            }
        }

        let mut frontier = vec![(base.clone(), Vec::<NativeCastResource>::new())];
        for &perm_id in battlefield {
            if !cards
                .get(perm_id)
                .is_some_and(|c| c.tapped() == Some(false))
            {
                continue;
            }
            let Some(view) = evaluated.get(perm_id) else {
                continue;
            };
            let creature = convoke && view.has_type(CardType::Creature);
            let artifact = improvise && view.has_type(CardType::Artifact);
            if !creature && !artifact {
                continue;
            }
            let mut next = Vec::new();
            for (price, used) in &frontier {
                let mut reductions = Vec::new();
                if price.generic > 0 {
                    let mut cost = price.clone();
                    cost.generic -= 1;
                    let r = NativeCastResource::Resource(if artifact {
                        CastResource::Improvise(perm_id)
                    } else {
                        CastResource::Convoke {
                            creature: perm_id,
                            color: None,
                        }
                    });
                    reductions.push((cost, r));
                }
                if creature {
                    for &color in &view.current_colors {
                        let mt = color_to_mana_type(color);
                        if !price.colored.contains_key(&mt) {
                            continue;
                        }
                        let mut cost = price.clone();
                        if let Some(amount) = cost.colored.get_mut(&mt) {
                            *amount -= 1;
                            if *amount == 0 {
                                cost.colored.remove(&mt);
                            }
                        }
                        reductions.push((
                            cost,
                            NativeCastResource::Resource(CastResource::Convoke {
                                creature: perm_id,
                                color: Some(color),
                            }),
                        ));
                    }
                }
                for (cost, res) in reductions {
                    let mut chosen = used.clone();
                    chosen.push(res);
                    if frontier
                        .iter()
                        .chain(next.iter())
                        .filter(|(p, _)| p == &cost)
                        .count()
                        >= 4
                    {
                        continue;
                    }
                    let label = chosen
                        .iter()
                        .map(|r| self.session.object_name(r.source()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let mechanic = if convoke { "Convoke" } else { "Improvise" };
                    if convoke == improvise
                        || chosen.iter().any(|r| {
                            matches!(
                                r,
                                NativeCastResource::Resource(CastResource::Convoke {
                                    color: Some(_),
                                    ..
                                })
                            )
                        })
                    {
                        self.add(
                            &format!("{mechanic} — tap {label}"),
                            &cost,
                            None,
                            false,
                            false,
                            chosen.clone(),
                        );
                    }
                    if next.iter().filter(|(p, _)| p == &cost).count() < 4 {
                        next.push((cost, chosen));
                    }
                }
            }
            for (cost, chosen) in next {
                if frontier.iter().filter(|(p, _)| p == &cost).count() < 4 {
                    frontier.push((cost, chosen));
                }
            }
        }
    }
}

pub(crate) fn color_to_mana_type(c: Color) -> crate::mana::ManaType {
    match c {
        Color::White => crate::mana::ManaType::White,
        Color::Blue => crate::mana::ManaType::Blue,
        Color::Black => crate::mana::ManaType::Black,
        Color::Red => crate::mana::ManaType::Red,
        Color::Green => crate::mana::ManaType::Green,
    }
}
