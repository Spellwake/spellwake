//! Keep the exact engine-accepted face, objects and mana plan together.
use super::*;
use spellwake_engine::program::ConditionalCastCost as Conditional;
pub(crate) mod prices;
use prices::Family;

pub(super) fn target_requirements(
    scope: &NativeScope<'_>,
    targets: &[PlayerTarget],
    rules: BTreeSet<BTreeSet<spellwake_engine::targets::TargetRef>>,
    eligible: BTreeSet<spellwake_engine::targets::TargetRef>,
) -> Option<Vec<Vec<PlayerTarget>>> {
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
            if !target_capacity(scope, minimal.len() + 1) {
                return None;
            }
            minimal.push(required.clone());
            let row = targets
                .iter()
                .filter(|t| scope.target(t).is_ok_and(|id| required.contains(&id)))
                .cloned()
                .collect::<Vec<_>>();
            if row.is_empty() || !target_capacity(scope, row.len()) {
                return None;
            }
            requirements.push(row);
        }
    }
    Some(requirements)
}

pub(super) fn required_picks(
    candidates: &[PlayerTarget],
    count: usize,
    requirements: &[Vec<PlayerTarget>],
) -> Option<Vec<PlayerTarget>> {
    if requirements.is_empty() {
        return Some(vec![]);
    }
    let group = DivisionGroup {
        candidates: candidates.to_vec(),
        count,
        division: None,
    };
    coverage_witness(&[group], requirements)?.pop()
}

struct DivisionGroup {
    candidates: Vec<PlayerTarget>,
    count: usize,
    division: Option<(u16, spellwake_contracts::RulesInteger)>,
}

/// The engine computes the minimum required picks. In particular, a divided
/// group may need more than its nominal minimum to satisfy all obligations.
fn coverage_witness(
    groups: &[DivisionGroup],
    requirements: &[Vec<PlayerTarget>],
) -> Option<Vec<Vec<PlayerTarget>>> {
    spellwake_engine::targets::required_target_witness(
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
    requirements: &[Vec<PlayerTarget>],
) -> Option<(
    Vec<Vec<PlayerTarget>>,
    Vec<spellwake_contracts::RulesInteger>,
)> {
    let mut picks = coverage_witness(groups, requirements)?;
    let mut amounts = vec![];
    for (group, targets) in groups.iter().zip(&mut picks) {
        for candidate in &group.candidates {
            if targets.len() >= group.count {
                break;
            }
            if !targets.contains(candidate) {
                targets.push(candidate.clone());
            }
        }
        if let Some((_, total)) = &group.division {
            amounts = total.positive_shares(targets.len())?;
        }
    }
    Some((picks, amounts))
}

/// Each pick from coverage_witness adds a previously uncovered requirement,
/// so these picks are already distinct. Extend that partial matching with
/// augmenting paths. A path may move a required target to another slot,
/// but never removes that target from the announcement. Each slot is
/// visited at most once per augmentation, including overlapping domains.
fn distinct_witness(
    groups: &[DivisionGroup],
    requirements: &[Vec<PlayerTarget>],
) -> Option<Vec<Vec<PlayerTarget>>> {
    fn augment(
        index: usize,
        groups: &[DivisionGroup],
        picks: &mut [Vec<PlayerTarget>],
        seen: &mut [bool],
    ) -> bool {
        if std::mem::replace(&mut seen[index], true) {
            return false;
        }
        for target in &groups[index].candidates {
            if let Some(other) = picks.iter().position(|p| p.first() == Some(target))
                && !augment(other, groups, picks, seen)
            {
                continue;
            }
            picks[index] = vec![target.clone()];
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

/// An adjacent chain is a layered graph. Forward and reverse reachability
/// retain exactly the nodes on a complete path. The entire chain gets the
/// same edge and wire budgets as one pair of maximum-sized domains.
fn chain_witness(
    scope: &NativeScope<'_>,
    game: &spellwake_engine::effects::EffectWindow,
    current: &EvaluatedCharacteristics,
    spec: &spellwake_engine::program::MultiTargetSpec,
    slots: &mut [crate::player_wire::PlayerCastSlotOffer],
) -> Option<Vec<Vec<PlayerTarget>>> {
    use crate::player_wire::MAX_PLAYER_ITEMS as MAX;
    let mut budget = MAX * MAX;
    let mut words = MAX * MAX.div_ceil(32);
    for pair in slots.windows(2) {
        let (a, b) = (pair[0].targets.len(), pair[1].targets.len());
        budget = budget.checked_sub(a * b)?;
        words = words.checked_sub(a * b.div_ceil(32))?;
    }
    let native = slots
        .iter()
        .map(|s| {
            s.targets
                .iter()
                .map(|t| scope.target(t).ok())
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()?;
    let mut active = native
        .iter()
        .map(|s| vec![false; s.len()])
        .collect::<Vec<_>>();
    active[0].fill(true);
    let mut edges = Vec::new();
    for (k, pair) in native.windows(2).enumerate() {
        let mut rows = Vec::new();
        for (i, &a) in pair[0].iter().enumerate() {
            let mut row = Vec::new();
            for (j, &b) in pair[1].iter().enumerate() {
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
    let mut selected = 0;
    for (k, slot) in slots.iter_mut().enumerate() {
        slot.targets = indices[k]
            .iter()
            .map(|&i| slot.targets[i].clone())
            .collect();
        sample.push(vec![slot.targets.get(selected)?.clone()]);
        if let Some(rows) = edges.get(k) {
            let next = &indices[k + 1];
            for &i in &indices[k] {
                let mut bits = vec![0; next.len().div_ceil(32)];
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

/// When a final pick depends on both earlier picks, consecutive links
/// lose information. Evaluate the bounded product on one board and keep
/// a row for each prefix. No full cast or object reconstruction per edge.
fn triple_witness(
    scope: &NativeScope<'_>,
    game: &spellwake_engine::effects::EffectWindow,
    current: &EvaluatedCharacteristics,
    spec: &spellwake_engine::program::MultiTargetSpec,
    x: Option<u32>,
    slots: &mut [crate::player_wire::PlayerCastSlotOffer],
) -> Option<Vec<Vec<PlayerTarget>>> {
    use crate::player_wire::MAX_PLAYER_ITEMS as MAX;
    let [first, second, third] = slots else {
        return None;
    };
    let (a, b, c) = (
        first.targets.len(),
        second.targets.len(),
        third.targets.len(),
    );
    // Account for both continuation tables in actual wire words.
    let stride = c.div_ceil(32);
    if a * b * stride + a * b.div_ceil(32) > MAX * MAX.div_ceil(32) {
        return None;
    }
    let chosen = x.map(|v| spellwake_contracts::RulesInteger::from(i64::from(v)));
    let native = slots
        .iter()
        .map(|slot| {
            slot.targets
                .iter()
                .map(|target| scope.target(target).ok())
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()?;
    let words = game
        .spell_target_triple_rows(
            scope.binding.actor,
            spec,
            [&native[0], &native[1], &native[2]],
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
        sample.push(vec![slot.targets[idx].clone()]);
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

/// Independent groups can share targets across clauses. Alternatively,
/// distinct ordered slots can overlap. Verify a complete announcement
/// against the same post-tap state instead of sampling the product.
#[allow(clippy::too_many_arguments)]
pub(super) fn compound_groups(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    program: &Program,
    text: &str,
    plan: &ManaPlan,
    resources: &[PlayerCastResource],
    targets: &[PlayerTarget],
    price: &GroupPrice<'_>,
) -> Option<CastableSpell> {
    use spellwake_engine::program::{BodyTarget, ProgramKind, SelfFlashPermission};
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    let body = def.body.for_target_payment(|cost| price.pays(cost));
    let BodyTarget::MultiTarget(spec) = &body.target else {
        return None;
    };
    let divided = spec.division_slot.is_some();
    let distinct = !divided
        && spec.slots.iter().enumerate().all(|(i, slot)| {
            (0..i).all(|j| {
                slot.relations.contains(
                    &spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(j as u8),
                )
            }) && slot.relations.iter().all(|r| {
                matches!(
                    r,
                    spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(_)
                )
            })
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
    if !target_capacity(scope, spec.slots.len())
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
            .any(|r| matches!(r, PlayerCastResource::Splice { .. }))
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
        Some(resolve_post_tap_state(scope, &plan.taps)?)
    };
    let game = post.as_deref().unwrap_or(scope.source).execution();
    let domains = game
        .spell_target_domains(
            scope.binding.actor,
            scope.object(&object.handle).ok()?,
            &body,
            price
                .x
                .map(|x| spellwake_contracts::RulesInteger::from(i64::from(x)))
                .as_ref(),
        )
        .ok()??;
    if domains.len() != spec.slots.len() {
        return None;
    }
    // Intersect before exposing any target. Duplicate rules and supersets
    // of a stricter rule do not need another choice.
    let current = game.evaluated_characteristics_shared().ok()?;
    let variation = target_price(program, &current, false);
    if variation.identity || (!distinct && (variation.life_per_target || variation.mana_per_target))
    {
        return None;
    }
    if !divided && !game.fixed_slots_share_price(spec, &current) {
        return None;
    }
    let rules = game.must_target_sets(scope.binding.actor, &current);
    let mut requirements = target_requirements(
        scope,
        targets,
        rules,
        domains
            .iter()
            .flat_map(|d| d.targets.iter().copied())
            .collect(),
    )?;
    let mut slots = vec![];
    let mut groups = vec![];
    for domain in domains {
        let legal = domain.targets.into_iter().collect::<BTreeSet<_>>();
        let candidates = targets
            .iter()
            .filter(|t| scope.target(t).is_ok_and(|id| legal.contains(&id)))
            .cloned()
            .collect::<Vec<_>>();
        if candidates.is_empty()
            || !target_capacity(scope, candidates.len())
            || ((joint || chained) && legal.len() != candidates.len())
        {
            return None;
        }
        let (count, division, ask) = if let Some(total) = domain.division_total {
            let maximum = u16::try_from(domain.maximum.min(candidates.len())).ok()?;
            if domain.minimum > 1 || maximum == 0 {
                return None;
            }
            if spellwake_contracts::RulesInteger::from(i64::from(maximum)) > total {
                return None;
            }
            (
                1,
                Some(crate::player_wire::PlayerCastDivision {
                    total: total.clone(),
                    maximum,
                    require_one_of: if requirements.len() == 1 {
                        requirements[0].clone()
                    } else {
                        vec![]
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
                describe_verified_slot_targets(snapshot, &candidates, slots.len()),
            )
        };
        if count > candidates.len() || !target_capacity(scope, slots.len().saturating_add(count)) {
            return None;
        }
        groups.push(DivisionGroup {
            candidates: candidates.clone(),
            count,
            division: division.as_ref().map(|d| (d.maximum, d.total.clone())),
        });
        slots.extend((0..count).map(|_| crate::player_wire::PlayerCastSlotOffer {
            require_each_of: vec![],
            minimum: None,
            maximum: None,
            group: Some(domain.slot_index),
            tuples: vec![],
            second_target_masks: vec![],
            third_target_masks: vec![],
            distinct_slots: false,
            division: division.clone(),
            ask: ask.clone(),
            targets: candidates.clone(),
        }));
    }
    let (slot_targets, target_division) = if joint || (chained && !requirements.is_empty()) {
        requirements.clear();
        (
            triple_witness(scope, game, &current, spec, price.x, &mut slots)?,
            vec![],
        )
    } else if chained {
        (
            chain_witness(scope, game, &current, spec, &mut slots)?,
            vec![],
        )
    } else if distinct {
        slots.first_mut()?.distinct_slots = true;
        (distinct_witness(&groups, &requirements)?, vec![])
    } else {
        division_witness(&groups, &requirements)?
    };
    if !divided || requirements.len() > 1 {
        slots.first_mut()?.require_each_of = requirements;
    }
    let payment = (!plan.payment.spend.is_empty() || plan.payment.use_granted_flashback)
        .then(|| plan.payment.clone());
    let sample = PlayerAction::CastWithResources {
        adventure: false,
        face: None,
        hybrid_choices: plan.hybrid_choices.clone(),
        fixed_targets: vec![],
        permanent_targets: vec![],
        slot_targets,
        target_division,
        chosen_x: price
            .x
            .and_then(|x| RulesCount::try_from(x.to_string()).ok()),
        modes: vec![],
        use_alternative: false,
        additional: price.additional.to_vec(),
        gift_recipient_seat_id: price.gift_recipient_seat_id,
        intent: price.intent.cloned(),
        sticker_kicker: false,
        source: object.handle.clone(),
        target: None,
        payment: payment.clone(),
        resources: resources.to_vec(),
    };
    probe_candidates_with_plan(scope, plan, std::slice::from_ref(&sample)).first()?;
    Some(CastableSpell {
        source: object.handle.clone(),
        zone,
        untargeted: false,
        legal_targets: vec![],
        cost_text: text.to_owned(),
        pay_sources: plan.pay_source_handles(),
        taps: plan.taps.clone(),
        payment,
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: Some(slots),
        use_slot_targets: true,
        target_query: None,
        target_plans: vec![],
        cost_options: None,
        x_resources: vec![],
        resources: resources.to_vec(),
        sample_action: Some(sample),
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn probe_spell_object(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    evaluated: Option<&EvaluatedCharacteristics>,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[PlayerTarget],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
) -> Option<CastableSpell> {
    // A split card's off-stack mana cost combines all faces. X belongs to
    // the selected face and cannot be quoted against that combined price.
    let primary = if native_prog.is_some_and(|p| p.split.is_some() && p.x_mana_symbols != 0) {
        None
    } else {
        probe_primary_cast(
            scope,
            snapshot,
            object,
            zone,
            native_prog,
            evaluated,
            mana_sources,
            candidate_targets,
            own_hand_handles,
            own_graveyard_handles,
            own_battlefield_objects,
        )
    };
    let Some(prog) = native_prog else {
        return primary;
    };
    let base = object_mana_cost(object, native_prog)
        .with_extra_generic(commander_tax_generic(object, zone));
    let mut variants = Variants {
        scope,
        snapshot,
        object,
        zone,
        mana_sources,
        targets: candidate_targets,
        first: primary,
        options: Vec::new(),
        search: prices::Search::default(),
    };
    if let Some(first) = &variants.first {
        if first.modes.is_some() || !first.x_resources.is_empty() {
            return variants.first;
        }
        if first.x_choices.is_some() {
            if let Some(options) = &first.cost_options {
                variants.options.clone_from(options);
            }
            if let Some(evaluated) = evaluated {
                variants.compound(
                    prog,
                    &base,
                    own_hand_handles,
                    own_graveyard_handles,
                    own_battlefield_objects,
                    evaluated,
                );
            }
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
    if let Some(evaluated) = evaluated {
        variants.compound(
            prog,
            &base,
            own_hand_handles,
            own_graveyard_handles,
            own_battlefield_objects,
            evaluated,
        );
    }
    // Keep the compact kicker picker when no other payment can be combined.
    // Otherwise every route (including zero counters) has its own full price.
    if let Some(first) = &mut variants.first
        && first.kicker_options.is_some()
    {
        if variants.options.len() == 1 && !variants.search.pending() {
            return variants.first;
        }
        first.kicker_options = None;
    }
    // A promise can change which targets are legal. Probe the complete cast
    // independently for each opponent, including when no ordinary cast exists.
    if prog.gift.is_some()
        && !base.has_x
        && let Ok(opponents) = scope.source.execution().opponents_of(scope.binding.actor)
    {
        for (index, seat) in scope.binding.seats.iter().enumerate() {
            if !opponents.contains(&seat.native_seat) {
                continue;
            }
            let Some(spell) =
                spell_mana_plans(scope, &object.handle, false, &base, snapshot, mana_sources)
                    .into_iter()
                    .find_map(|plan| {
                        if fixed_ordered_slots(Some(prog)) {
                            return probe_announced_groups(
                                scope,
                                snapshot,
                                object,
                                zone,
                                Some(prog),
                                &object_cost_text(object),
                                &plan,
                                &[],
                                candidate_targets,
                                &mut false,
                                GroupPrice {
                                    gift_recipient_seat_id: Some(seat.seat_id),
                                    ..Default::default()
                                },
                            );
                        }
                        if matches!(&prog.kind, spellwake_engine::program::ProgramKind::Spell(def)
                        if def.body.unpaid_target_bounds.is_some())
                        {
                            return variable_spell(
                                scope,
                                snapshot,
                                object,
                                zone,
                                Some(prog),
                                &object_cost_text(object),
                                &plan,
                                &[],
                                candidate_targets,
                                GroupPrice {
                                    gift_recipient_seat_id: Some(seat.seat_id),
                                    ..Default::default()
                                },
                            );
                        }
                        probe_cast_with_resources_observing(
                            scope,
                            object,
                            zone,
                            &object_cost_text(object),
                            &plan,
                            None,
                            false,
                            None,
                            false,
                            &[],
                            candidate_targets,
                            Some(seat.seat_id),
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
                vec![],
            ));
            variants.first.get_or_insert(spell);
        }
    }
    // The mana solver's preferred payment is only one possible choice. Keep
    // the exact side assignment with each complete, independently legal cast.
    if !base.hybrid.is_empty()
        && !base.has_x
        && zone == PlayerZoneKind::Hand
        && variants.options.len() == 1
        && variants.options[0].id == "normal"
        && variants.options[0].resources.is_empty()
        && (variants.options[0].slots.is_none() || fixed_ordered_slots(Some(prog)))
        && !variants.options[0].hybrid_choices.is_empty()
    {
        let mut prices = BTreeSet::new();
        let mut payments = Vec::new();
        for (branch, (concrete, sides, life)) in hybrid_costs(&base).into_iter().enumerate() {
            let text = hybrid_payment_text(&concrete, life);
            if prices.contains(&text) || text.len() > 240 {
                continue;
            }
            for mut plan in spell_mana_plans(
                scope,
                &object.handle,
                false,
                &concrete,
                snapshot,
                mana_sources,
            ) {
                plan.hybrid_choices.clone_from(&sides);
                if let Some(spell) = probe_cast_with_resources_or_multi(
                    scope,
                    snapshot,
                    object,
                    zone,
                    Some(prog),
                    &text,
                    &plan,
                    &[],
                    candidate_targets,
                ) {
                    prices.insert(text);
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
        let names = object.split_faces.as_ref();
        variants.face(
            names.map_or("Left half", |faces| faces[0].name.as_str()),
            &left,
            PlayerCastFace::SplitLeft,
        );
        variants.face(
            names.map_or("Right half", |faces| faces[1].name.as_str()),
            &right,
            PlayerCastFace::SplitRight,
        );
        if split.fuse {
            let mut fused = left.with_extra_cost(&right);
            fused.x_count += right.x_count;
            fused.has_x |= right.has_x;
            variants.face("Fuse both halves", &fused, PlayerCastFace::SplitBoth);
        }
        for (idx, extra) in split.extra_faces.iter().enumerate() {
            if let Ok(index) = u8::try_from(idx) {
                variants.face(
                    &format!("Face {}", idx + 3),
                    &program_mana_cost(extra),
                    PlayerCastFace::SplitExtra { index },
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
            PlayerCastFace::ModalBack,
        );
    }
    if let Some(disturb) = &prog.disturb
        && zone == PlayerZoneKind::Graveyard
    {
        variants.face(
            "Disturb",
            &ParsedManaCost::from_native(&disturb.cost, &[], 0),
            PlayerCastFace::Disturb,
        );
    }
    if let Some(proto) = &prog.prototype {
        variants.face(
            "Prototype",
            &program_mana_cost(proto),
            PlayerCastFace::Prototype,
        );
    }
    if let Some(condition) = &prog.conditional_cost {
        let mut prices = vec![ParsedManaCost::default()];
        match condition {
            Conditional::MutateHybrid(costs) | Conditional::MayhemHybrid(costs) => {
                prices.extend(costs.iter().map(|c| ParsedManaCost::from_native(c, &[], 0)))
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
                prices.push(ParsedManaCost::from_native(mana, &[], 0))
            }
            _ => {}
        }
        for price in prices {
            variants.add("Alternative cost", &price, None, false, true, vec![]);
        }
    }
    variants.resources(
        prog,
        &base,
        own_battlefield_objects,
        own_hand_handles,
        own_graveyard_handles,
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

use crate::player_wire::{PlayerAdditionalCost, PlayerCastIntent};
use spellwake_engine::activated::{ExtraActivationCost as Extra, SourceActivationCost};
use spellwake_engine::program::AdditionalCastCost as Additional;

impl Variants<'_, '_> {
    /// Keep object choices, X, and all price components on the same engine witness.
    fn quote(
        &mut self,
        label: String,
        cost: &ParsedManaCost,
        x: Option<u32>,
        intent: Option<PlayerCastIntent>,
        additional: &[PlayerAdditionalCost],
        resources: Vec<PlayerCastResource>,
    ) -> bool {
        let sources: Vec<_> = self
            .mana_sources
            .iter()
            .filter(|s| !resources.iter().any(|r| r.source() == &s.source))
            .cloned()
            .collect();
        let plans = if intent.as_ref().is_some_and(|i| i.open_mana_window) {
            vec![ManaPlan::free()]
        } else {
            let kicked = native_program(self.scope, &self.object.handle).is_some_and(|prog| {
                additional
                    .iter()
                    .any(|entry| super::additional_cost_is_kicked(prog, usize::from(entry.index)))
            });
            spell_mana_plans_with_flags(
                self.scope,
                &self.object.handle,
                spellwake_engine::effects::SpellRestrictedSpendFlags {
                    kicked,
                    ..Default::default()
                },
                cost,
                self.snapshot,
                &sources,
            )
        };
        let Some(spell) = plans.into_iter().find_map(|plan| {
            variable_spell(
                self.scope,
                self.snapshot,
                self.object,
                self.zone,
                native_program(self.scope, &self.object.handle),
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
                    self.scope,
                    self.object,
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
                    self.scope,
                    self.snapshot,
                    self.object,
                    self.zone,
                    native_program(self.scope, &self.object.handle),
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
            super::truncate_utf8_bytes(&label, 256),
            &spell,
            resources,
        );
        option.x = x;
        self.first.get_or_insert(spell);
        self.options.push(option);
        true
    }

    fn compound(
        &mut self,
        prog: &Program,
        base: &ParsedManaCost,
        hand: &[PlayerHandle],
        grave: &[PlayerHandle],
        battlefield: &[&PlayerObject],
        evaluated: &EvaluatedCharacteristics,
    ) {
        use spellwake_engine::characteristics::{SpellCostModifier, StaticContinuousAbility};
        let game = self.scope.source.execution();
        let Ok(id) = self.scope.object(&self.object.handle) else {
            return;
        };
        if !base.has_x
            && base.generic > 0
            && game.spell_has_assist(prog, id, self.scope.binding.actor, evaluated)
        {
            let mut minimum = base.clone();
            minimum.generic = 0;
            let mut assist_overflow = false;
            let spell_policy = game.cast_mana_spend_policy(self.scope.binding.actor, id);
            let minimum_ok = solve_mana_plan_checked_with_policy(
                &minimum,
                self.snapshot,
                self.mana_sources,
                &spell_policy,
                &mut assist_overflow,
            )
            .is_some();
            if assist_overflow && let Some(error) = &self.scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            if minimum_ok {
                for (idx, seat) in self.scope.binding.seats.iter().enumerate() {
                    if seat.native_seat == self.scope.binding.actor {
                        continue;
                    }
                    let intent = PlayerCastIntent {
                        assistant_seat_id: Some(seat.seat_id),
                        open_mana_window: true,
                        ..Default::default()
                    };
                    let label = if self.scope.binding.seats.len() == 2 {
                        "Ask for help".into()
                    } else {
                        format!("Ask player {} for help", idx + 1)
                    };
                    self.quote(label, base, None, Some(intent), &[], vec![]);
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

        // Reductions can make previously unaffordable counter payments legal.
        // Compose the choices first, then verify each complete announcement.
        let mut reductions = vec![];
        let mut counters = vec![];
        for object in battlefield {
            let Some(perm) = native_characteristics(self.scope, Some(evaluated), &object.handle)
            else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                let StaticContinuousAbility::CostModifier { modifier, .. } = rule else {
                    continue;
                };
                match modifier {
                    SpellCostModifier::OptionalPayLifeColorDiscount { life, color, .. } => {
                        if !reductions.iter().any(|(h, _, _)| h == &object.handle) {
                            reductions.push((
                                object.handle.clone(),
                                *life,
                                wire_mana_color(*color),
                            ));
                        }
                    }
                    SpellCostModifier::OptionalVariableManaForCounters { .. }
                        if !counters.contains(&object.handle) =>
                    {
                        counters.push(object.handle.clone());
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
                    additional.push(PlayerAdditionalCost {
                        index,
                        times: RulesCount::try_from(option.times.to_string())
                            .expect("valid kicker count"),
                    });
                }
                let label = if option.second_index.is_some() {
                    option.label
                } else if option.times > 1 {
                    format!("Kicker {} ×{}", option.index + 1, option.times)
                } else {
                    format!("Kicker {}", option.index + 1)
                };
                if self.quote(label.clone(), &cost, None, None, &additional, vec![]) {
                    kicked.push((cost, PlayerCastIntent::default(), label, additional));
                }
            }
        }
        // A life reduction can fund a kicker that wasn't affordable in the
        // standalone menu. Seed those branches from the printed costs before
        // asking the engine to validate each complete discounted price.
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
                        [cost] if cost.index == index => {
                            String::from(cost.times.clone()).parse::<u32>().ok()
                        }
                        _ => None,
                    })
                    .max()
                    .unwrap_or(0);
                let max = if matches!(printed, Additional::Kicker(_)) {
                    singles.push((index, price.clone()));
                    1
                } else {
                    // Each discount removes at most one pip.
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
                        PlayerCastIntent::default(),
                        label,
                        vec![PlayerAdditionalCost {
                            index,
                            times: RulesCount::try_from(times.to_string())
                                .expect("positive kicker count"),
                        }],
                    ));
                }
            }
            if let [(a, left), (b, right)] = singles.as_slice()
                && !kicked.iter().any(|(_, _, _, costs)| costs.len() == 2)
            {
                let costs = [*a, *b]
                    .into_iter()
                    .map(|index| PlayerAdditionalCost {
                        index,
                        times: RulesCount::try_from("1".to_owned()).expect("one kicker"),
                    })
                    .collect();
                kicked.push((
                    base.with_extra_cost(left).with_extra_cost(right),
                    PlayerCastIntent::default(),
                    "Both kickers".into(),
                    costs,
                ));
            }
        }
        let available = prices::available_mana(self.snapshot, self.mana_sources);
        if !counters.is_empty() || !reductions.is_empty() {
            let life = std::sync::Arc::new(reductions);
            let counters = std::sync::Arc::new(counters);
            for &x in &xs {
                let ordinary = (
                    base.with_x(x.unwrap_or(0)),
                    PlayerCastIntent::default(),
                    String::new(),
                    vec![],
                );
                for (base, _, title, additional) in std::iter::once(&ordinary).chain(&kicked) {
                    self.family(Family::Modifiers {
                        base: base.clone(),
                        x,
                        title: title.clone(),
                        additional: additional.clone(),
                        life: life.clone(),
                        counters: counters.clone(),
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
                            .unwrap_or(crate::player_wire::MAX_PLAYER_ITEMS as u32);
                        self.family(Family::Multikicker {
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
                    && let Ok(one) = RulesCount::try_from("1".to_owned())
                {
                    for &x in &xs {
                        let base_x = base.with_x(x.unwrap_or(0));
                        let cost_1 = base_x.with_extra_cost(&step);
                        if !self.quote(
                            "Kicked ×1".into(),
                            &cost_1,
                            x,
                            None,
                            &[PlayerAdditionalCost {
                                index,
                                times: one.clone(),
                            }],
                            vec![],
                        ) {
                            continue;
                        }
                        let maximum = available
                            .checked_div(step.total())
                            .unwrap_or(crate::player_wire::MAX_PLAYER_ITEMS as u32);
                        if maximum >= 2 {
                            self.family(Family::Multikicker {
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
            let Ok(times) = RulesCount::try_from("1".to_owned()) else {
                continue;
            };
            let additional = [PlayerAdditionalCost { index, times }];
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
                    let mut by_type = BTreeMap::<_, Vec<PlayerHandle>>::new();
                    for h in hand
                        .iter()
                        .chain(battlefield.iter().filter(|_| controlled).map(|o| &o.handle))
                        .filter(|h| *h != &self.object.handle)
                    {
                        let Some(view) = native_characteristics(self.scope, Some(evaluated), h)
                        else {
                            continue;
                        };
                        if !view.has_type(CardType::Creature) {
                            continue;
                        }
                        for &ty in &view.current_creature_subtypes {
                            by_type.entry(ty).or_default().push(h.clone());
                        }
                    }
                    for (ty, mut pool) in by_type {
                        if pool.len() < count {
                            continue;
                        }
                        let Some(name) = game.creature_vocabulary().label(ty) else {
                            continue;
                        };
                        let intent = PlayerCastIntent {
                            creature_type: Some(name.to_owned()),
                            ..Default::default()
                        };
                        let resources = pool
                            .iter()
                            .take(count)
                            .cloned()
                            .map(|source| PlayerCastResource::ExtraCost { source })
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
                            Extra::PayLife(spellwake_engine::activated::ExtraLifeCost::Fixed(
                                n,
                            )) => Some(format!("{label} · Pay {n} life")),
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
                    if self.quote(title, &cost, x, None, &additional, vec![])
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
                    let mut branches = vec![];
                    collect_extra_cast_branches(
                        extra,
                        &self.object.handle,
                        hand,
                        grave,
                        battlefield,
                        &mut branches,
                        &mut vec![],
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
                                vec![PlayerCastResource::ExtraCost {
                                    source: source.clone(),
                                }],
                            ) {
                                continue;
                            }
                            // Share a picker only when the entire remaining quote
                            // is identical, including taps and legal targets.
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
                                let name =
                                    object_display_name(self.snapshot, &option.candidates[0]);
                                option.label = super::truncate_utf8_bytes(
                                    &format!("{label} · {verb} {name}"),
                                    256,
                                );
                            }
                        }
                    }
                }
            }
        }
        if let [(first, left), (second, right)] = without_base_kickers.as_slice()
            && let Ok(one) = RulesCount::try_from("1".to_owned())
        {
            let combined = base.with_extra_cost(left).with_extra_cost(right);
            self.quote(
                "Both kickers".into(),
                &combined,
                None,
                None,
                &[
                    PlayerAdditionalCost {
                        index: *first,
                        times: one.clone(),
                    },
                    PlayerAdditionalCost {
                        index: *second,
                        times: one,
                    },
                ],
                vec![],
            );
        }
    }
}

pub(super) fn probe_prepared(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    spell: &Program,
    mana_sources: &[ManaSourceInfo],
    targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let mut variants = Variants {
        scope,
        snapshot,
        object,
        zone: PlayerZoneKind::Battlefield,
        mana_sources,
        targets,
        first: None,
        options: Vec::new(),
        search: prices::Search::default(),
    };
    variants.face(
        "Cast prepared spell",
        &program_mana_cost(spell),
        PlayerCastFace::Prepare,
    );
    variants.register_prices();
    let mut first = variants.first?;
    first.cost_options = Some(variants.options);
    Some(first)
}

struct Variants<'a, 's> {
    scope: &'a NativeScope<'s>,
    snapshot: &'a PlayerSnapshot,
    object: &'a PlayerObject,
    zone: PlayerZoneKind,
    mana_sources: &'a [ManaSourceInfo],
    targets: &'a [PlayerTarget],
    first: Option<CastableSpell>,
    options: Vec<crate::player_wire::PlayerCastCostOption>,
    search: prices::Search,
}

impl Variants<'_, '_> {
    fn face(&mut self, label: &str, price: &ParsedManaCost, face: PlayerCastFace) {
        self.spell_side(label, price, Some(face), false);
    }

    fn spell_side(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<PlayerCastFace>,
        adventure: bool,
    ) {
        if !price.has_x {
            self.add(label, price, face, adventure, false, vec![]);
            return;
        }
        let available = prices::available_mana(self.snapshot, self.mana_sources);
        self.family(Family::Side {
            label: label.to_owned(),
            cost: price.clone(),
            face,
            adventure,
            maximum: available / price.x_count.max(1),
        });
    }

    fn add(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<PlayerCastFace>,
        adventure: bool,
        alternative: bool,
        resources: Vec<PlayerCastResource>,
    ) -> bool {
        self.add_priced(label, price, face, adventure, alternative, resources, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_priced(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<PlayerCastFace>,
        adventure: bool,
        alternative: bool,
        resources: Vec<PlayerCastResource>,
        x: Option<u32>,
    ) -> bool {
        let tax = commander_tax_generic(self.object, self.zone);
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
                .filter(|mana| !resources.iter().any(|r| r.source() == &mana.source))
                .cloned()
                .collect::<Vec<_>>();
            &sources
        };
        let spell = spell_mana_plans_with_flags(
            self.scope,
            &self.object.handle,
            spellwake_engine::effects::SpellRestrictedSpendFlags {
                paid_alternative: alternative || face == Some(PlayerCastFace::Disturb),
                ..Default::default()
            },
            price,
            self.snapshot,
            mana_sources,
        )
        .into_iter()
        .find_map(|plan| {
            let text = price.format_mana_text();
            let program = native_program(self.scope, &self.object.handle);
            if face.is_none() && !adventure && !alternative && fixed_ordered_slots(program) {
                return probe_announced_groups(
                    self.scope,
                    self.snapshot,
                    self.object,
                    self.zone,
                    program,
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
                self.scope,
                self.object,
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
                if face != Some(PlayerCastFace::SplitBoth) {
                    return None;
                }
                let split = native_program(self.scope, &self.object.handle)?
                    .split
                    .as_deref()?;
                let mut slots = Vec::new();
                for half in [&split.left, &split.right] {
                    let spellwake_engine::program::ProgramKind::Spell(def) = &half.kind else {
                        return None;
                    };
                    let clauses = def
                        .body
                        .instructions
                        .iter()
                        .filter(|i| {
                            matches!(
                                i,
                                spellwake_engine::program::Instruction::FixedTargetClause(_)
                            )
                        })
                        .count();
                    let required = clauses.max(usize::from(!matches!(
                        def.body.target,
                        spellwake_engine::program::BodyTarget::None
                    )));
                    slots.extend((0..required).map(|_| self.targets.to_vec()));
                }
                if slots.len() < 2 || !target_capacity(self.scope, slots.len()) {
                    return None;
                }
                probe_target_groups(
                    self.scope,
                    self.snapshot,
                    self.object,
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
        let mut option = spell_to_cost_option(
            id,
            super::truncate_utf8_bytes(label, 240),
            &spell,
            resources,
        );
        option.x = x;
        if self.options.iter().any(|other| {
            other.intent == option.intent
                && other.x == option.x
                && other.additional == option.additional
                && other.gift_recipient_seat_id == option.gift_recipient_seat_id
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
        battlefield: &[&PlayerObject],
        hand: &[PlayerHandle],
        graveyard: &[PlayerHandle],
    ) {
        use PlayerCastResource as Resource;
        use spellwake_engine::characteristics::KeywordAbility;
        use spellwake_engine::program::CastReduction;
        let game = self.scope.source.execution();
        let actor = self.scope.binding.actor;
        let evaluated = game.evaluated_characteristics_shared().ok();
        let native_char =
            native_characteristics(self.scope, evaluated.as_deref(), &self.object.handle);
        let keywords = &prog.printed_keywords;
        let has_keyword = |kw: KeywordAbility| {
            keywords.contains(&kw)
                || native_char.is_some_and(|c| {
                    c.has_keyword(kw)
                        || evaluated
                            .as_deref()
                            .is_some_and(|ev| game.spell_has_granted_keyword(ev, c, actor, kw))
                })
        };
        let convoke = has_keyword(KeywordAbility::Convoke);
        let improvise = has_keyword(KeywordAbility::Improvise)
            || native_char.is_some_and(|c| {
                !c.has_type(CardType::Artifact)
                    && evaluated
                        .as_deref()
                        .is_some_and(|ev| ev.grants_improvise(actor))
            });
        let bargain = has_keyword(KeywordAbility::Bargain);
        if convoke || improvise {
            self.tap_payments(base, battlefield, convoke, improvise);
        }
        if self.zone == PlayerZoneKind::Graveyard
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
                    .filter(|o| {
                        o.public_properties.as_ref().is_some_and(|props| {
                            props.card_types.contains(&PlayerCardType::Creature)
                                && (!tap || (!o.tapped && props.colors.contains(&ManaColor::White)))
                        })
                    })
                    .map(|o| o.handle.clone())
                    .collect::<Vec<_>>();
                let verb = if tap { "tap" } else { "sacrifice" };
                self.pool(
                    &format!("Flashback — {verb} {required}"),
                    &cost,
                    &eligible,
                    usize::from(required),
                    |source| {
                        if tap {
                            Resource::TapForFlashback { source }
                        } else {
                            Resource::FlashbackSacrifice { source }
                        }
                    },
                );
            }
        }
        if prog.graveyard_creature_exile_cost > 0 {
            let eligible = graveyard
                .iter()
                .filter(|h| {
                    *h != &self.object.handle
                        && native_program(self.scope, h)
                            .is_some_and(|p| p.card_types.contains(&CardType::Creature))
                })
                .cloned()
                .collect::<Vec<_>>();
            self.pool(
                "Exile creatures",
                base,
                &eligible,
                usize::from(prog.graveyard_creature_exile_cost),
                |source| Resource::ExileGraveyardCreatureForSpell { source },
            );
        }
        for perm in battlefield {
            let source = &perm.handle;
            let name = object_display_name(self.snapshot, source);
            if bargain {
                self.add(
                    &format!("Bargain — sacrifice {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::Bargain {
                        source: source.clone(),
                    }],
                );
            }
            if prog.casualty.is_some() {
                self.add(
                    &format!("Casualty — sacrifice {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::Casualty {
                        source: source.clone(),
                    }],
                );
            }
            if prog.tap_creatures_cast_cost {
                self.add(
                    &format!("Tap {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::TapCreatureForSpell {
                        source: source.clone(),
                    }],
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
                        vec![Resource::WebSlinging {
                            source: source.clone(),
                        }],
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
                        vec![Resource::Sneak {
                            source: source.clone(),
                        }],
                    );
                }
                Some(Conditional::TapPermanents { mana, count: 1, .. }) => {
                    self.add(
                        &format!("Tap {name}"),
                        &ParsedManaCost::from_native(mana, &[], 0),
                        None,
                        false,
                        true,
                        vec![Resource::TapForAlternative {
                            source: source.clone(),
                        }],
                    );
                }
                Some(Conditional::Emerge { mana, .. } | Conditional::Offering { mana, .. }) => {
                    let emerge = matches!(prog.conditional_cost, Some(Conditional::Emerge { .. }));
                    let (label, resource) = if emerge {
                        (
                            "Emerge",
                            Resource::Emerge {
                                source: source.clone(),
                            },
                        )
                    } else {
                        (
                            "Offering",
                            Resource::Offering {
                                source: source.clone(),
                            },
                        )
                    };
                    let mut price = ParsedManaCost::from_native(mana, &[], 0);
                    if !emerge && let Some(sacrificed) = native_program(self.scope, source) {
                        let discount = program_mana_cost(sacrificed);
                        for (color, count) in discount.colored {
                            if let Some(pip) = price.colored.get_mut(&color) {
                                *pip = pip.saturating_sub(count);
                            }
                        }
                        price.colored.retain(|_, amount| *amount != 0);
                    }
                    for remaining in 0..=price
                        .generic
                        .min(prices::available_mana(self.snapshot, self.mana_sources))
                    {
                        price.generic = remaining;
                        if self.add(
                            &format!("{label} — sacrifice {name}"),
                            &price,
                            None,
                            false,
                            true,
                            vec![resource.clone()],
                        ) {
                            break;
                        }
                    }
                }
                _ => {}
            }
            for red in &prog.cast_reductions {
                if let CastReduction::RemoveCounters { per_counter, .. } = red
                    && !perm.counters.is_empty()
                    && *per_counter != 0
                {
                    let per_counter = u32::from(*per_counter);
                    self.family(Family::RemoveCounters {
                        base: base.clone(),
                        source: source.clone(),
                        per_counter,
                        maximum: base.generic.div_ceil(per_counter),
                    });
                }
            }
        }
        for source in hand.iter().filter(|h| *h != &self.object.handle) {
            let name = object_display_name(self.snapshot, source);
            if let Some(Conditional::ExileHandCards { mana, count: 1, .. }) = &prog.conditional_cost
            {
                self.add(
                    &format!("Exile {name}"),
                    &ParsedManaCost::from_native(mana, &[], 0),
                    None,
                    false,
                    true,
                    vec![Resource::ExileHandForAlternative {
                        source: source.clone(),
                    }],
                );
            }
            if prog.reveal_colorless_creature_cast_cost {
                self.add(
                    &format!("Reveal {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::RevealColorlessCreature {
                        source: source.clone(),
                    }],
                );
            }
            if let Some(splice) = native_program(self.scope, source).and_then(|p| p.splice.as_ref())
            {
                let price =
                    base.with_extra_cost(&ParsedManaCost::from_native(&splice.cost, &[], 0));
                self.add(
                    &format!("Splice {name}"),
                    &price,
                    None,
                    false,
                    false,
                    vec![Resource::Splice {
                        source: source.clone(),
                        target: None,
                    }],
                );
            }
        }
        for source in graveyard.iter().filter(|h| *h != &self.object.handle) {
            let name = object_display_name(self.snapshot, source);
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
                        vec![Resource::ExileCreatureForReduction {
                            source: source.clone(),
                        }],
                    );
                }
            }
        }
    }

    fn pool(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        eligible: &[PlayerHandle],
        count: usize,
        make: impl Fn(PlayerHandle) -> PlayerCastResource,
    ) {
        if count == 0 || count > eligible.len() {
            return;
        }
        // Reserve non-mana objects first to leave as many available mana sources as possible.
        let mut sorted = eligible.to_vec();
        sorted.sort_by_key(|h| self.mana_sources.iter().any(|m| &m.source == h));
        let resources = sorted.into_iter().take(count).map(make).collect();
        let before = self.options.len();
        if self.add(label, price, None, false, false, resources)
            && self.options.len() > before
            && let Some(option) = self.options.last_mut()
        {
            option.candidates = eligible
                .iter()
                .filter(|h| !option.pay_sources.contains(h))
                .cloned()
                .collect();
        }
    }

    fn tap_payments(
        &mut self,
        base: &ParsedManaCost,
        battlefield: &[&PlayerObject],
        convoke: bool,
        improvise: bool,
    ) {
        // Keep alternative ways to pay the same symbol. A creature that can
        // also make mana must never be spent twice in a single plan.
        if convoke != improvise {
            let kind = if convoke {
                PlayerCardType::Creature
            } else {
                PlayerCardType::Artifact
            };
            let available = battlefield
                .iter()
                .filter(|o| {
                    !o.tapped
                        && o.public_properties
                            .as_ref()
                            .is_some_and(|p| p.card_types.contains(&kind))
                })
                .map(|o| o.handle.clone())
                .collect::<Vec<_>>();
            for n in (1..=available.len().min(base.generic as usize)).rev() {
                let mut cost = base.clone();
                cost.generic -= n as u32;
                let mechanic = if convoke { "Convoke" } else { "Improvise" };
                self.pool(
                    &format!("{mechanic} — tap {n}"),
                    &cost,
                    &available,
                    n,
                    |source| {
                        if convoke {
                            PlayerCastResource::Convoke {
                                source,
                                color: None,
                            }
                        } else {
                            PlayerCastResource::Improvise { source }
                        }
                    },
                );
            }
            if !convoke || base.colored.is_empty() {
                return;
            }
        }
        let mut frontier = vec![(base.clone(), Vec::<PlayerCastResource>::new())];
        for permanent in battlefield.iter().filter(|o| !o.tapped) {
            let Some(props) = &permanent.public_properties else {
                continue;
            };
            let creature = convoke && props.card_types.contains(&PlayerCardType::Creature);
            let artifact = improvise && props.card_types.contains(&PlayerCardType::Artifact);
            if !creature && !artifact {
                continue;
            }
            let source = &permanent.handle;
            let mut next = Vec::new();
            for (price, used) in &frontier {
                let mut reductions = Vec::new();
                if price.generic > 0 {
                    let mut cost = price.clone();
                    cost.generic -= 1;
                    let r = if artifact {
                        PlayerCastResource::Improvise {
                            source: source.clone(),
                        }
                    } else {
                        PlayerCastResource::Convoke {
                            source: source.clone(),
                            color: None,
                        }
                    };
                    reductions.push((cost, r));
                }
                if creature {
                    for color in &props.colors {
                        if !price.colored.contains_key(color) || *color == ManaColor::Colourless {
                            continue;
                        }
                        let mut cost = price.clone();
                        if let Some(amount) = cost.colored.get_mut(color) {
                            *amount -= 1;
                            if *amount == 0 {
                                cost.colored.remove(color);
                            }
                        }
                        reductions.push((
                            cost,
                            PlayerCastResource::Convoke {
                                source: source.clone(),
                                color: Some(*color),
                            },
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
                        .map(|r| object_display_name(self.snapshot, r.source()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let mechanic = if convoke { "Convoke" } else { "Improvise" };
                    if convoke == improvise
                        || chosen.iter().any(|r| {
                            matches!(r, PlayerCastResource::Convoke { color: Some(_), .. })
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
