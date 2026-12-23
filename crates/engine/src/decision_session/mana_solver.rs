//! Engine-owned mana payment planner, restricted-lot solver, snow/hybrid/Phyrexian
//! solver, and X-cost affordability calculation.
use super::{DecisionSession, types::*};
use crate::{
    activated::ActivatedAbility,
    characteristics::{ActivationTerms, ObjectCharacteristics},
    effects::SpellRestrictedSpendFlags,
    face_down::FaceDownKind,
    mana::{
        HybridAlternative, HybridSide, HybridSymbol, ManaAbilityRef, ManaPayment, ManaSpend,
        ManaSpendPolicy, ManaType, RestrictedManaSpend,
    },
    object_identity::ObjectId,
    program::{AdditionalCastCost, Program},
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Target context for restricted-lot compatibility checks.
pub(crate) enum PlanRestrictedTarget<'a> {
    Spell {
        object: ObjectId,
        flags: SpellRestrictedSpendFlags,
    },
    FaceDownSpell {
        object: ObjectId,
        kind: FaceDownKind,
    },
    Activation {
        current: &'a ObjectCharacteristics,
        selected: &'a ActivatedAbility,
        terms: &'a ActivationTerms,
        has_x: bool,
    },
    General,
}

#[must_use]
pub fn additional_cost_is_kicked(program: &Program, index: usize) -> bool {
    program
        .additional_cast_costs
        .get(index)
        .is_some_and(|ability| {
            !matches!(
                ability,
                AdditionalCastCost::Buyback(_)
                    | AdditionalCastCost::BuybackExtra { .. }
                    | AdditionalCastCost::Replicate(_)
                    | AdditionalCastCost::ReplicateExtra { .. }
                    | AdditionalCastCost::Entwine(_)
                    | AdditionalCastCost::EntwineExtra { .. }
            )
        })
}

pub(crate) fn build_spend_vec(spend: BTreeMap<ManaType, u32>) -> Vec<ManaSpend> {
    spend
        .into_iter()
        .filter(|(_, amt)| *amt > 0)
        .map(|(mana_type, amt)| ManaSpend {
            mana_type,
            amount: i64::from(amt).into(),
        })
        .collect()
}

/// Build a `NativePayment` from an already-floating mana pool for a concrete or hybrid `cost`.
#[must_use]
pub fn build_payment_from_pool(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaType, u32>,
) -> Option<NativePayment> {
    let mut concrete = cost.clone();
    concrete.generic = concrete.generic.saturating_add(concrete.snow);
    concrete.snow = 0;
    solve_mana_plan_from_pool(&concrete, pool, &[]).map(|plan| plan.payment)
}

fn allowed_payers(policy: &ManaSpendPolicy, pip: ManaType) -> Vec<ManaType> {
    if policy.is_default() {
        return vec![pip];
    }
    policy.allowed_payers(pip)
}

#[must_use]
pub fn solve_mana_plan(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaType, u32>,
    restricted: &[RestrictedManaSpend],
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    let mut ignored = false;
    plans_from_lots_checked_with_policy(
        cost,
        pool.clone(),
        restricted,
        mana_sources,
        &ManaSpendPolicy::default(),
        &mut ignored,
    )
    .into_iter()
    .next()
}

/// Compute the maximum `X` value affordable for an X-cost (`cost.x_count >= 1`).
#[must_use]
pub fn max_affordable_x(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaType, u32>,
    mana_sources: &[ManaSourceInfo],
) -> u32 {
    max_affordable_x_checked_with_policy(cost, pool, mana_sources, &ManaSpendPolicy::default()).0
}

/// Result tuple returned by [`solve_mana_plan_indexed`]:
/// `(taps, payment, hybrid_choices, requires_color_choice)`.
pub type IndexedManaPlan = (
    Vec<(usize, Option<ManaType>)>,
    ManaPayment,
    Vec<HybridSide>,
    bool,
);

/// Pure index-keyed mana plan solver for callers that hold opaque source identifiers
/// rather than engine `ObjectId`s. Each entry is `(permanent_group_index, production, is_creature, is_snow)`.
#[must_use]
pub fn solve_mana_plan_indexed(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaType, u32>,
    sources: &[(usize, ManaProduction, bool, bool)],
) -> Option<IndexedManaPlan> {
    let eng_sources: Vec<ManaSourceInfo> = sources
        .iter()
        .enumerate()
        .map(
            |(idx, (perm_idx, prod, is_creature, is_snow))| ManaSourceInfo {
                source: ObjectId::for_seed_index(*perm_idx)
                    .unwrap_or_else(|| ObjectId::for_seed_index(0).expect("seed 0")),
                ability: ManaAbilityRef::Printed(crate::mana::ManaAbilityId(idx as u64)),
                color: prod.single_fixed_color(),
                production: prod.clone(),
                is_creature: *is_creature,
                is_snow: *is_snow,
                needs_color_choice: matches!(prod, ManaProduction::ChooseColor { .. }),
            },
        )
        .collect();
    let plan = solve_mana_plan(cost, pool, &[], &eng_sources)?;
    let taps = plan
        .taps
        .into_iter()
        .filter_map(|t| {
            let ManaAbilityRef::Printed(id) = t.ability else {
                return None;
            };
            Some((usize::try_from(id.0).ok()?, t.chosen_color))
        })
        .collect();
    Some((
        taps,
        plan.payment.payment,
        plan.hybrid_choices,
        plan.requires_color_choice,
    ))
}

/// Pure index-keyed maximum affordable X calculation for callers without engine `ObjectId`s.
#[must_use]
pub fn max_affordable_x_indexed(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaType, u32>,
    sources: &[(usize, ManaProduction, bool, bool)],
) -> u32 {
    let eng_sources: Vec<ManaSourceInfo> = sources
        .iter()
        .enumerate()
        .map(
            |(idx, (perm_idx, prod, is_creature, is_snow))| ManaSourceInfo {
                source: ObjectId::for_seed_index(*perm_idx)
                    .unwrap_or_else(|| ObjectId::for_seed_index(0).expect("seed 0")),
                ability: ManaAbilityRef::Printed(crate::mana::ManaAbilityId(idx as u64)),
                color: prod.single_fixed_color(),
                production: prod.clone(),
                is_creature: *is_creature,
                is_snow: *is_snow,
                needs_color_choice: matches!(prod, ManaProduction::ChooseColor { .. }),
            },
        )
        .collect();
    max_affordable_x(cost, pool, &eng_sources)
}

fn build_indexed_sources(sources: &[(usize, ManaProduction, bool, bool)]) -> Vec<ManaSourceInfo> {
    sources
        .iter()
        .enumerate()
        .map(
            |(idx, (perm_idx, prod, is_creature, is_snow))| ManaSourceInfo {
                source: ObjectId::for_seed_index(*perm_idx)
                    .unwrap_or_else(|| ObjectId::for_seed_index(0).expect("seed 0")),
                ability: ManaAbilityRef::Printed(crate::mana::ManaAbilityId(idx as u64)),
                color: prod.single_fixed_color(),
                production: prod.clone(),
                is_creature: *is_creature,
                is_snow: *is_snow,
                needs_color_choice: matches!(prod, ManaProduction::ChooseColor { .. }),
            },
        )
        .collect()
}

/// Checked concrete mana solver with policy and overflow reporting (indexed sources).
#[must_use]
pub fn solve_concrete_cost_checked_indexed(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaType, u32>,
    sources: &[(usize, ManaProduction, bool, bool)],
    hybrid_choices: Vec<HybridSide>,
    preferred: &BTreeMap<ManaType, u32>,
    policy: &ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let eng_sources = build_indexed_sources(sources);
    solve_concrete_cost_checked(
        cost,
        base_pool,
        &eng_sources,
        hybrid_choices,
        preferred,
        policy,
        overflow,
    )
}

/// Checked pool+source mana solver with policy and overflow reporting (indexed sources).
#[must_use]
pub fn solve_mana_plan_from_pool_checked_indexed(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaType, u32>,
    sources: &[(usize, ManaProduction, bool, bool)],
    policy: &ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let eng_sources = build_indexed_sources(sources);
    solve_mana_plan_from_pool_checked_with_policy(cost, base_pool, &eng_sources, policy, overflow)
}

/// All candidate mana plans considering restricted mana lots (indexed sources).
#[must_use]
pub fn mana_plans_with_restricted_indexed(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaType, u32>,
    restricted: &[RestrictedManaSpend],
    sources: &[(usize, ManaProduction, bool, bool)],
) -> Vec<ManaPlan> {
    let eng_sources = build_indexed_sources(sources);
    let mut ignored = false;
    plans_from_lots_checked_with_policy(
        cost,
        base_pool.clone(),
        restricted,
        &eng_sources,
        &ManaSpendPolicy::default(),
        &mut ignored,
    )
}

pub(crate) fn max_affordable_x_checked_with_policy(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaType, u32>,
    mana_sources: &[ManaSourceInfo],
    policy: &ManaSpendPolicy,
) -> (u32, bool) {
    if cost.x_count == 0 {
        return (0, false);
    }
    let pool_total: u32 = pool.values().copied().sum();
    let mut best_per_perm: BTreeMap<ObjectId, u32> = BTreeMap::new();
    for src in mana_sources {
        let entry = best_per_perm.entry(src.source).or_insert(0);
        *entry = (*entry).max(src.total_amount());
    }
    let source_total: u32 = best_per_perm.values().copied().sum();
    let max_possible = pool_total.saturating_add(source_total) / cost.x_count;
    let mut lo = 0u32;
    let mut hi = max_possible.min(MAX_OFFERED_X);
    let mut overflow = false;
    if solve_mana_plan_from_pool_checked_with_policy(
        &cost.with_x(0),
        pool,
        mana_sources,
        policy,
        &mut overflow,
    )
    .is_none()
    {
        return (0, overflow);
    }
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if solve_mana_plan_from_pool_checked_with_policy(
            &cost.with_x(mid),
            pool,
            mana_sources,
            policy,
            &mut overflow,
        )
        .is_some()
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (lo, overflow)
}

pub(crate) fn solve_mana_plan_from_pool(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaType, u32>,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    let mut ignored = false;
    solve_mana_plan_from_pool_checked_with_policy(
        cost,
        base_pool,
        mana_sources,
        &ManaSpendPolicy::default(),
        &mut ignored,
    )
}

pub(crate) fn solve_mana_plan_from_pool_checked_with_policy(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaType, u32>,
    mana_sources: &[ManaSourceInfo],
    policy: &ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    if cost.hybrid.is_empty() {
        return solve_concrete_cost_checked(
            cost,
            base_pool,
            mana_sources,
            Vec::new(),
            &BTreeMap::new(),
            policy,
            overflow,
        );
    }

    hybrid_costs(cost)
        .into_iter()
        .find_map(|(concrete, sides, _)| {
            solve_concrete_cost_checked(
                &concrete,
                base_pool,
                mana_sources,
                sides,
                &BTreeMap::new(),
                policy,
                overflow,
            )
        })
}

pub fn hybrid_costs(cost: &ParsedManaCost) -> Vec<(ParsedManaCost, Vec<HybridSide>, usize)> {
    let mut price = cost.concrete_price();
    let symbols = cost
        .hybrid
        .iter()
        .map(|&pip| {
            let (first, alternative) = match pip {
                HybridPip::TwoColors(a, b) => (a, HybridAlternative::Mana(b)),
                HybridPip::TwoGenericOrColor(a) => (a, HybridAlternative::TwoGeneric),
                HybridPip::Phyrexian(a) => (a, HybridAlternative::TwoLife),
                HybridPip::HybridPhyrexian(a, b) => (a, HybridAlternative::ManaOrTwoLife(b)),
            };
            let n = price
                .required
                .entry(first)
                .or_insert_with(|| RulesInteger::from(0));
            *n = n.plus(&1.into());
            HybridSymbol { first, alternative }
        })
        .collect::<Vec<_>>();
    price
        .hybrid_announcements(&symbols)
        .into_iter()
        .filter_map(|(costed, life, sides)| {
            let concrete = ParsedManaCost {
                generic: u32::try_from(costed.generic.to_usize()?).ok()?,
                colored: costed
                    .required
                    .into_iter()
                    .map(|(kind, value)| Some((kind, u32::try_from(value.to_usize()?).ok()?)))
                    .collect::<Option<_>>()?,
                snow: cost.snow,
                ..Default::default()
            };
            Some((concrete, sides, life.to_usize()?))
        })
        .collect()
}

pub(crate) fn hybrid_payment_text(concrete: &ParsedManaCost, life: usize) -> String {
    let mana = concrete.format_mana_text();
    if life == 0 {
        mana
    } else if mana == "{0}" {
        format!("{life} life")
    } else {
        format!("{mana} + {life} life")
    }
}

fn source_sort_key(src: &ManaSourceInfo, prefer_snow: bool) -> (bool, bool, bool, usize, u32) {
    (
        src.is_creature,
        if prefer_snow {
            !src.is_snow
        } else {
            src.is_snow
        },
        src.needs_color_choice,
        src.production.flexibility(),
        src.total_amount(),
    )
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ManaProductionKey {
    Fixed(BTreeMap<ManaType, u32>),
    ChooseColor {
        amount: u32,
        colors: BTreeSet<ManaType>,
    },
}

type PermanentManaProfile = (bool, Vec<ManaProductionKey>);

fn production_key(prod: &ManaProduction) -> ManaProductionKey {
    match prod {
        ManaProduction::Fixed(map) => ManaProductionKey::Fixed(map.clone()),
        ManaProduction::ChooseColor { amount, colors } => ManaProductionKey::ChooseColor {
            amount: *amount,
            colors: colors.clone(),
        },
    }
}

fn build_permanent_profiles(
    mana_sources: &[ManaSourceInfo],
) -> BTreeMap<ObjectId, PermanentManaProfile> {
    let mut grouped: BTreeMap<ObjectId, PermanentManaProfile> = BTreeMap::new();
    for src in mana_sources {
        let entry = grouped
            .entry(src.source)
            .or_insert_with(|| (src.is_snow, Vec::new()));
        entry.0 |= src.is_snow;
        entry.1.push(production_key(&src.production));
    }
    for (_, abilities) in grouped.values_mut() {
        abilities.sort();
    }
    grouped
}

fn unused_distinct_permanent_max(
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    used_permanents: &BTreeSet<ObjectId>,
    contrib: impl Fn(&ManaSourceInfo) -> u32,
) -> u32 {
    let mut per_perm: BTreeMap<ObjectId, u32> = BTreeMap::new();
    for &idx in ordered_indices {
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) {
            continue;
        }
        let c = contrib(src);
        if c > 0 {
            let slot = per_perm.entry(src.source).or_insert(0);
            *slot = (*slot).max(c);
        }
    }
    per_perm.values().copied().fold(0u32, u32::saturating_add)
}

fn solve_concrete_cost_checked(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaType, u32>,
    mana_sources: &[ManaSourceInfo],
    hybrid_choices: Vec<HybridSide>,
    preferred: &BTreeMap<ManaType, u32>,
    policy: &ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let mut ordered_indices: Vec<usize> = (0..mana_sources.len()).collect();
    ordered_indices.sort_by_key(|&i| source_sort_key(&mana_sources[i], false));
    let perm_profiles = build_permanent_profiles(mana_sources);

    let mut pool = base_pool.clone();
    let mut spend: BTreeMap<ManaType, u32> = BTreeMap::new();
    let mut used_permanents: BTreeSet<ObjectId> = BTreeSet::new();
    let mut taps: Vec<PlannedTap> = Vec::new();

    if cost.snow > 0 {
        let mut snow_indices: Vec<usize> = (0..mana_sources.len())
            .filter(|&i| mana_sources[i].is_snow && mana_sources[i].total_amount() > 0)
            .collect();
        snow_indices.sort_by_key(|&i| {
            let src = &mana_sources[i];
            let produces_needed = cost.colored.keys().any(|&c| {
                allowed_payers(policy, c)
                    .iter()
                    .any(|&p| src.can_produce(p) > 0)
            });
            (produces_needed, source_sort_key(src, true))
        });
        let mut snow_budget = 64usize;
        return assign_snow_and_solve(
            cost.snow,
            0,
            &snow_indices,
            cost,
            &mut pool,
            &mut spend,
            &mut used_permanents,
            &mut taps,
            mana_sources,
            &ordered_indices,
            &perm_profiles,
            &hybrid_choices,
            preferred,
            policy,
            &mut snow_budget,
            overflow,
        );
    }

    solve_after_snow(
        cost,
        pool,
        spend,
        used_permanents,
        taps,
        mana_sources,
        &ordered_indices,
        &perm_profiles,
        &hybrid_choices,
        preferred,
        policy,
        overflow,
    )
}

#[allow(clippy::too_many_arguments)]
fn solve_after_snow(
    cost: &ParsedManaCost,
    mut pool: BTreeMap<ManaType, u32>,
    mut spend: BTreeMap<ManaType, u32>,
    mut used_permanents: BTreeSet<ObjectId>,
    mut taps: Vec<PlannedTap>,
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    perm_profiles: &BTreeMap<ObjectId, PermanentManaProfile>,
    hybrid_choices: &[HybridSide],
    preferred: &BTreeMap<ManaType, u32>,
    policy: &ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let mut remaining_colored: Vec<ManaType> = Vec::new();
    for (&color, &needed) in &cost.colored {
        let mut rem = needed;
        if policy.is_default()
            && let Some(avail) = pool.get_mut(&color)
        {
            let take = (*avail).min(rem);
            *avail -= take;
            rem -= take;
            if take > 0 {
                *spend.entry(color).or_insert(0) += take;
            }
        }
        for _ in 0..rem {
            remaining_colored.push(color);
        }
    }

    let pool_total: u32 = pool.values().copied().sum();
    let unused_source_total = unused_distinct_permanent_max(
        mana_sources,
        ordered_indices,
        &used_permanents,
        ManaSourceInfo::total_amount,
    );
    if pool_total.saturating_add(unused_source_total)
        < u32::try_from(remaining_colored.len())
            .unwrap_or(u32::MAX)
            .saturating_add(cost.generic)
    {
        return None;
    }

    if !remaining_colored.is_empty() {
        let mut search_budget = 512usize;
        if !assign_colored_pips(
            &remaining_colored,
            mana_sources,
            ordered_indices,
            perm_profiles,
            &mut used_permanents,
            &mut pool,
            &mut spend,
            &mut taps,
            policy,
            &mut search_budget,
            overflow,
        ) {
            return None;
        }
    }

    let mut generic_left = cost.generic;
    for (&color, &limit) in preferred {
        let Some(avail) = pool.get_mut(&color) else {
            continue;
        };
        let already = spend.get(&color).copied().unwrap_or(0);
        let take = generic_left.min(*avail).min(limit.saturating_sub(already));
        if take > 0 {
            *avail -= take;
            generic_left -= take;
            *spend.entry(color).or_default() += take;
        }
    }
    for (&color, avail) in &mut pool {
        if generic_left == 0 {
            break;
        }
        let take = (*avail).min(generic_left);
        *avail -= take;
        generic_left -= take;
        if take > 0 {
            *spend.entry(color).or_insert(0) += take;
        }
    }

    while generic_left > 0 {
        let idx = ordered_indices.iter().copied().find(|&i| {
            let src = &mana_sources[i];
            !used_permanents.contains(&src.source) && src.total_amount() > 0
        })?;
        let src = &mana_sources[idx];
        let chosen = match &src.production {
            ManaProduction::Fixed(_) => None,
            ManaProduction::ChooseColor { colors, .. } => colors.iter().next().copied(),
        };
        used_permanents.insert(src.source);
        taps.push(PlannedTap {
            source: src.source,
            ability: src.ability,
            chosen_color: chosen,
        });
        for (c, amt) in produced_bundle(src, chosen) {
            let take = amt.min(generic_left);
            if take > 0 {
                *spend.entry(c).or_insert(0) += take;
                generic_left -= take;
            }
            let leftover = amt - take;
            if leftover > 0 {
                *pool.entry(c).or_insert(0) += leftover;
            }
        }
    }

    if taps.len() > MAX_CAST_BATCH_TAPS {
        *overflow = true;
        return None;
    }

    let requires_color_choice = taps.iter().any(|t| t.chosen_color.is_some());
    let payment = NativePayment {
        payment: ManaPayment {
            from_lots: BTreeMap::new(),
            spend: build_spend_vec(spend),
        },
        ..NativePayment::default()
    };

    Some(ManaPlan {
        taps,
        payment,
        hybrid_choices: hybrid_choices.to_vec(),
        requires_color_choice,
    })
}

#[allow(clippy::too_many_arguments)]
fn assign_snow_and_solve(
    snow_left: u32,
    start_idx: usize,
    snow_indices: &[usize],
    cost: &ParsedManaCost,
    pool: &mut BTreeMap<ManaType, u32>,
    spend: &mut BTreeMap<ManaType, u32>,
    used_permanents: &mut BTreeSet<ObjectId>,
    taps: &mut Vec<PlannedTap>,
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    perm_profiles: &BTreeMap<ObjectId, PermanentManaProfile>,
    hybrid_choices: &[HybridSide],
    preferred: &BTreeMap<ManaType, u32>,
    policy: &ManaSpendPolicy,
    snow_budget: &mut usize,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    if snow_left == 0 {
        return solve_after_snow(
            cost,
            pool.clone(),
            spend.clone(),
            used_permanents.clone(),
            taps.clone(),
            mana_sources,
            ordered_indices,
            perm_profiles,
            hybrid_choices,
            preferred,
            policy,
            overflow,
        );
    }

    let remaining_snow_cap = unused_distinct_permanent_max(
        mana_sources,
        &snow_indices[start_idx..],
        used_permanents,
        ManaSourceInfo::total_amount,
    );
    if remaining_snow_cap < snow_left {
        return None;
    }

    if taps.len() >= MAX_CAST_BATCH_TAPS {
        *overflow = true;
        return None;
    }
    if *snow_budget == 0 {
        *overflow = true;
        return None;
    }
    *snow_budget -= 1;

    let mut tried_profiles: BTreeSet<(&PermanentManaProfile, ManaProductionKey, Option<ManaType>)> =
        BTreeSet::new();
    for pos in start_idx..snow_indices.len() {
        let idx = snow_indices[pos];
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) {
            continue;
        }
        let chosen = match &src.production {
            ManaProduction::Fixed(_) => None,
            ManaProduction::ChooseColor { colors, .. } => cost
                .colored
                .keys()
                .flat_map(|&c| allowed_payers(policy, c))
                .find(|p| colors.contains(p))
                .or_else(|| colors.iter().next().copied()),
        };
        if let Some(profile) = perm_profiles.get(&src.source)
            && !tried_profiles.insert((profile, production_key(&src.production), chosen))
        {
            continue;
        }
        let saved_pool = pool.clone();
        let saved_spend = spend.clone();
        let mut next_snow_left = snow_left;

        used_permanents.insert(src.source);
        taps.push(PlannedTap {
            source: src.source,
            ability: src.ability,
            chosen_color: chosen,
        });
        for (c, amt) in produced_bundle(src, chosen) {
            let take = amt.min(next_snow_left);
            if take > 0 {
                *spend.entry(c).or_insert(0) += take;
                next_snow_left -= take;
            }
            let leftover = amt - take;
            if leftover > 0 {
                *pool.entry(c).or_insert(0) += leftover;
            }
        }

        if let Some(plan) = assign_snow_and_solve(
            next_snow_left,
            pos + 1,
            snow_indices,
            cost,
            pool,
            spend,
            used_permanents,
            taps,
            mana_sources,
            ordered_indices,
            perm_profiles,
            hybrid_choices,
            preferred,
            policy,
            snow_budget,
            overflow,
        ) {
            return Some(plan);
        }

        taps.pop();
        used_permanents.remove(&src.source);
        *pool = saved_pool;
        *spend = saved_spend;
    }

    None
}

fn produced_bundle(src: &ManaSourceInfo, chosen: Option<ManaType>) -> BTreeMap<ManaType, u32> {
    match &src.production {
        ManaProduction::Fixed(map) => map.clone(),
        ManaProduction::ChooseColor { amount, colors } => {
            let mut map = BTreeMap::new();
            if let Some(c) = chosen.or_else(|| colors.iter().next().copied())
                && *amount > 0
            {
                map.insert(c, *amount);
            }
            map
        }
    }
}

fn color_idx(color: ManaType) -> usize {
    match color {
        ManaType::White => 0,
        ManaType::Blue => 1,
        ManaType::Black => 2,
        ManaType::Red => 3,
        ManaType::Green => 4,
        ManaType::Colourless => 5,
    }
}

fn solve_remaining_pips_from_pool(
    remaining: &[ManaType],
    pool: &BTreeMap<ManaType, u32>,
    policy: &ManaSpendPolicy,
) -> Option<BTreeMap<ManaType, u32>> {
    let mut demand = [0u32; 6];
    let mut total_demand = 0u32;
    for &pip in remaining {
        demand[color_idx(pip)] += 1;
        total_demand += 1;
    }
    let mut avail = [0u32; 6];
    let mut total_avail = 0u32;
    for (i, &c) in ManaType::ALL.iter().enumerate() {
        let amt = pool.get(&c).copied().unwrap_or(0);
        avail[i] = amt;
        total_avail = total_avail.saturating_add(amt);
    }
    if total_avail < total_demand {
        return None;
    }

    const SRC: usize = 0;
    const SINK: usize = 13;
    let mut cap = [[0u32; 14]; 14];
    for i in 0..6 {
        cap[SRC][1 + i] = avail[i];
        cap[7 + i][SINK] = demand[i];
    }
    for (j, &pip) in ManaType::ALL.iter().enumerate() {
        if demand[j] == 0 {
            continue;
        }
        for payer in allowed_payers(policy, pip) {
            let i = color_idx(payer);
            cap[1 + i][7 + j] = avail[i].min(demand[j]);
        }
    }

    let mut flow = 0u32;
    loop {
        let mut parent = [usize::MAX; 14];
        parent[SRC] = SRC;
        let mut queue = VecDeque::new();
        queue.push_back(SRC);
        while let Some(u) = queue.pop_front() {
            if u == SINK {
                break;
            }
            for v in 0..14 {
                if parent[v] == usize::MAX && cap[u][v] > 0 {
                    parent[v] = u;
                    queue.push_back(v);
                }
            }
        }
        if parent[SINK] == usize::MAX {
            break;
        }
        let mut push = u32::MAX;
        let mut v = SINK;
        while v != SRC {
            let u = parent[v];
            push = push.min(cap[u][v]);
            v = u;
        }
        let mut v = SINK;
        while v != SRC {
            let u = parent[v];
            cap[u][v] -= push;
            cap[v][u] += push;
            v = u;
        }
        flow += push;
    }
    if flow != total_demand {
        return None;
    }
    let mut out = BTreeMap::new();
    for (i, &c) in ManaType::ALL.iter().enumerate() {
        let spent = avail[i].saturating_sub(cap[SRC][1 + i]);
        if spent > 0 {
            out.insert(c, spent);
        }
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
fn assign_colored_pips(
    remaining: &[ManaType],
    mana_sources: &[ManaSourceInfo],
    ordered_indices: &[usize],
    perm_profiles: &BTreeMap<ObjectId, PermanentManaProfile>,
    used_permanents: &mut BTreeSet<ObjectId>,
    pool: &mut BTreeMap<ManaType, u32>,
    spend: &mut BTreeMap<ManaType, u32>,
    taps: &mut Vec<PlannedTap>,
    policy: &ManaSpendPolicy,
    budget: &mut usize,
    overflow: &mut bool,
) -> bool {
    if remaining.is_empty() {
        return true;
    }

    if let Some(pool_spend) = solve_remaining_pips_from_pool(remaining, pool, policy) {
        for (color, amt) in pool_spend {
            *pool.get_mut(&color).unwrap() -= amt;
            *spend.entry(color).or_insert(0) += amt;
        }
        return true;
    }

    let mut all_allowed_payers = [false; 6];
    let mut pip_counts = [0u32; 6];
    for &pip in remaining {
        pip_counts[color_idx(pip)] += 1;
        for payer in allowed_payers(policy, pip) {
            all_allowed_payers[color_idx(payer)] = true;
        }
    }
    let useful_pool: u32 = ManaType::ALL
        .iter()
        .enumerate()
        .filter(|&(i, _)| all_allowed_payers[i])
        .map(|(_, c)| pool.get(c).copied().unwrap_or(0))
        .sum();
    let useful_sources_max =
        unused_distinct_permanent_max(mana_sources, ordered_indices, used_permanents, |s| match &s
            .production
        {
            ManaProduction::Fixed(map) => map
                .iter()
                .filter(|&(&c, _)| all_allowed_payers[color_idx(c)])
                .map(|(_, &amt)| amt)
                .sum(),
            ManaProduction::ChooseColor { amount, colors } => {
                if colors.iter().any(|&c| all_allowed_payers[color_idx(c)]) {
                    *amount
                } else {
                    0
                }
            }
        });
    if useful_sources_max == 0
        || useful_pool.saturating_add(useful_sources_max)
            < u32::try_from(remaining.len()).unwrap_or(u32::MAX)
    {
        return false;
    }

    let mut best_pos = 0usize;
    let mut best_key = (usize::MAX, usize::MAX);
    let mut seen_colors: BTreeSet<ManaType> = BTreeSet::new();
    for (pos, &color) in remaining.iter().enumerate() {
        if !seen_colors.insert(color) {
            continue;
        }
        let payers = allowed_payers(policy, color);
        let pool_supply: u32 = payers
            .iter()
            .map(|p| pool.get(p).copied().unwrap_or(0))
            .fold(0u32, u32::saturating_add);
        let source_supply =
            unused_distinct_permanent_max(mana_sources, ordered_indices, used_permanents, |s| {
                match &s.production {
                    ManaProduction::Fixed(map) => map
                        .iter()
                        .filter(|&(&c, _)| payers.contains(&c))
                        .map(|(_, &amt)| amt)
                        .sum(),
                    ManaProduction::ChooseColor { amount, colors } => {
                        if colors.iter().any(|c| payers.contains(c)) {
                            *amount
                        } else {
                            0
                        }
                    }
                }
            });
        if pool_supply.saturating_add(source_supply) < pip_counts[color_idx(color)] {
            return false;
        }
        let pool_options = payers
            .iter()
            .filter(|&&p| pool.get(&p).copied().unwrap_or(0) > 0)
            .count();
        let source_options = ordered_indices
            .iter()
            .filter(|&&i| {
                let s = &mana_sources[i];
                !used_permanents.contains(&s.source)
                    && payers.iter().any(|&payer| s.can_produce(payer) > 0)
            })
            .count();
        let total_options = pool_options + source_options;
        if total_options == 0 {
            return false;
        }
        let key = (total_options, source_options);
        if key < best_key {
            best_key = key;
            best_pos = pos;
        }
    }

    if *budget == 0 {
        *overflow = true;
        return false;
    }
    *budget -= 1;

    let target_color = remaining[best_pos];
    let target_payers = allowed_payers(policy, target_color);
    let mut next_rem = Vec::with_capacity(remaining.len() - 1);
    next_rem.extend_from_slice(&remaining[..best_pos]);
    next_rem.extend_from_slice(&remaining[best_pos + 1..]);

    for &payer in &target_payers {
        if pool.get(&payer).copied().unwrap_or(0) > 0 {
            *pool.get_mut(&payer).unwrap() -= 1;
            *spend.entry(payer).or_insert(0) += 1;
            if assign_colored_pips(
                &next_rem,
                mana_sources,
                ordered_indices,
                perm_profiles,
                used_permanents,
                pool,
                spend,
                taps,
                policy,
                budget,
                overflow,
            ) {
                return true;
            }
            *pool.entry(payer).or_insert(0) += 1;
            let s = spend.get_mut(&payer).unwrap();
            *s -= 1;
            if *s == 0 {
                spend.remove(&payer);
            }
            if policy.is_default() {
                return false;
            }
        }
    }

    let has_matching_source = ordered_indices.iter().any(|&i| {
        let s = &mana_sources[i];
        !used_permanents.contains(&s.source)
            && target_payers.iter().any(|&payer| s.can_produce(payer) > 0)
    });
    if !has_matching_source {
        return false;
    }

    if taps.len() >= MAX_CAST_BATCH_TAPS {
        *overflow = true;
        return false;
    }

    let mut tried_profiles: BTreeSet<(&PermanentManaProfile, ManaProductionKey, ManaType)> =
        BTreeSet::new();
    for &idx in ordered_indices {
        let src = &mana_sources[idx];
        if used_permanents.contains(&src.source) {
            continue;
        }
        let candidate_payers: Vec<ManaType> = target_payers
            .iter()
            .copied()
            .filter(|&p| src.can_produce(p) > 0)
            .collect();
        for chosen_payer in candidate_payers {
            if let Some(profile) = perm_profiles.get(&src.source)
                && !tried_profiles.insert((profile, production_key(&src.production), chosen_payer))
            {
                continue;
            }
            let chosen = match &src.production {
                ManaProduction::Fixed(_) => None,
                ManaProduction::ChooseColor { .. } => Some(chosen_payer),
            };
            let bundle = produced_bundle(src, chosen);
            let saved_pool = pool.clone();
            let saved_spend = spend.clone();

            used_permanents.insert(src.source);
            taps.push(PlannedTap {
                source: src.source,
                ability: src.ability,
                chosen_color: chosen,
            });
            for (c, amt) in bundle {
                if c == chosen_payer {
                    *spend.entry(c).or_insert(0) += 1;
                    if amt > 1 {
                        *pool.entry(c).or_insert(0) += amt - 1;
                    }
                } else if amt > 0 {
                    *pool.entry(c).or_insert(0) += amt;
                }
            }

            if assign_colored_pips(
                &next_rem,
                mana_sources,
                ordered_indices,
                perm_profiles,
                used_permanents,
                pool,
                spend,
                taps,
                policy,
                budget,
                overflow,
            ) {
                return true;
            }

            taps.pop();
            used_permanents.remove(&src.source);
            *pool = saved_pool;
            *spend = saved_spend;
        }
    }

    false
}

fn restriction_disallows_generic(rule: &crate::mana::ManaRestriction) -> bool {
    match rule {
        crate::mana::ManaRestriction::Predicate(p) => p.disallow_generic,
        crate::mana::ManaRestriction::Intersection(a, b) => {
            restriction_disallows_generic(a) || restriction_disallows_generic(b)
        }
        _ => false,
    }
}

pub(crate) fn plans_from_lots_with_policy(
    cost: &ParsedManaCost,
    free: BTreeMap<ManaType, u32>,
    rows: &[RestrictedManaSpend],
    sources: &[ManaSourceInfo],
    policy: &ManaSpendPolicy,
) -> Vec<ManaPlan> {
    let mut ignored = false;
    plans_from_lots_checked_with_policy(cost, free, rows, sources, policy, &mut ignored)
}

pub(crate) fn plans_from_lots_checked_with_policy(
    cost: &ParsedManaCost,
    mut free: BTreeMap<ManaType, u32>,
    rows: &[RestrictedManaSpend],
    sources: &[ManaSourceInfo],
    policy: &ManaSpendPolicy,
    overflow: &mut bool,
) -> Vec<ManaPlan> {
    if !cost.hybrid.is_empty() && !rows.is_empty() {
        let mut plans = Vec::new();
        for (concrete, sides, _) in hybrid_costs(cost) {
            for mut plan in plans_from_lots_checked_with_policy(
                &concrete,
                free.clone(),
                rows,
                sources,
                policy,
                overflow,
            ) {
                plan.hybrid_choices.clone_from(&sides);
                plans.push(plan);
            }
        }
        return plans;
    }
    if rows.is_empty() || cost.total() == 0 {
        return solve_mana_plan_from_pool_checked_with_policy(
            cost, &free, sources, policy, overflow,
        )
        .into_iter()
        .collect();
    }
    for row in rows {
        let available = free.entry(row.mana_type).or_default();
        *available = available.saturating_sub(rules_int_to_u32(&row.amount));
    }
    let mut plans = Vec::new();
    let mut sets: Vec<Vec<usize>> = vec![(0..rows.len()).collect()];
    for i in 0..rows.len().min(32) {
        if rows.len() > 1 {
            sets.push(vec![i]);
        }
    }
    if rows.len() <= 6 {
        for mask in 1usize..(1 << rows.len()) - 1 {
            if mask.count_ones() > 1 {
                sets.push((0..rows.len()).filter(|i| mask & (1 << i) != 0).collect());
            }
        }
    }
    sets.push(vec![]);
    for indices in sets {
        let mut pool = free.clone();
        let mut allowed = Vec::new();
        let mut no_generic_supply = [0u32; 6];
        for &i in &indices {
            let row = &rows[i];
            if restriction_disallows_generic(&row.restriction) {
                let ci = color_idx(row.mana_type);
                no_generic_supply[ci] =
                    no_generic_supply[ci].saturating_add(rules_int_to_u32(&row.amount));
            }
        }
        let mut usable_no_generic = [0u32; 6];
        if no_generic_supply.iter().any(|&v| v > 0) {
            const N: usize = 14;
            const SRC: usize = 0;
            const SINK: usize = 13;
            let demand: [u32; 6] =
                std::array::from_fn(|i| cost.colored.get(&ManaType::ALL[i]).copied().unwrap_or(0));
            let mut cap = [[0i64; N]; N];
            let mut flow = [[0i64; N]; N];
            for i in 0..6 {
                cap[SRC][1 + i] = i64::from(no_generic_supply[i]);
                cap[7 + i][SINK] = i64::from(demand[i]);
                for j in 0..6 {
                    if policy.can_pay_pip(ManaType::ALL[i], ManaType::ALL[j]) {
                        cap[1 + i][7 + j] = i64::from(no_generic_supply[i].min(demand[j]));
                    }
                }
            }
            for i in 0..6 {
                if policy.can_pay_pip(ManaType::ALL[i], ManaType::ALL[i])
                    && no_generic_supply[i] > 0
                    && demand[i] > 0
                {
                    let take = i64::from(no_generic_supply[i].min(demand[i]));
                    flow[SRC][1 + i] = take;
                    flow[1 + i][SRC] = -take;
                    flow[1 + i][7 + i] = take;
                    flow[7 + i][1 + i] = -take;
                    flow[7 + i][SINK] = take;
                    flow[SINK][7 + i] = -take;
                }
            }
            loop {
                let mut parent = [None; N];
                let mut queue = VecDeque::new();
                parent[SRC] = Some(SRC);
                queue.push_back(SRC);
                while let Some(u) = queue.pop_front() {
                    if u == SINK {
                        break;
                    }
                    for v in 0..N {
                        if parent[v].is_none() && cap[u][v] > flow[u][v] {
                            parent[v] = Some(u);
                            queue.push_back(v);
                        }
                    }
                }
                if parent[SINK].is_none() {
                    break;
                }
                let mut aug = i64::MAX;
                let mut v = SINK;
                while v != SRC {
                    let u = parent[v].unwrap();
                    aug = aug.min(cap[u][v] - flow[u][v]);
                    v = u;
                }
                let mut v = SINK;
                while v != SRC {
                    let u = parent[v].unwrap();
                    flow[u][v] += aug;
                    flow[v][u] -= aug;
                    v = u;
                }
            }
            for i in 0..6 {
                usable_no_generic[i] = flow[SRC][1 + i].max(0) as u32;
            }
        }
        for i in indices {
            let row = &rows[i];
            let mut n = rules_int_to_u32(&row.amount);
            if restriction_disallows_generic(&row.restriction) {
                let ci = color_idx(row.mana_type);
                let take = n.min(usable_no_generic[ci]);
                usable_no_generic[ci] -= take;
                n = take;
            }
            let total = pool.entry(row.mana_type).or_default();
            *total = total.saturating_add(n);
            allowed.push((row, n));
        }
        let mut preferred = BTreeMap::<ManaType, u32>::new();
        for (row, n) in &allowed {
            let total = preferred.entry(row.mana_type).or_default();
            *total = total.saturating_add(*n);
        }
        let Some(mut plan) = solve_concrete_cost_checked(
            cost,
            &pool,
            sources,
            Vec::new(),
            &preferred,
            policy,
            overflow,
        ) else {
            continue;
        };
        for spend in &plan.payment.payment.spend {
            let mut left = rules_int_to_u32(&spend.amount);
            for (row, n) in &allowed {
                if row.mana_type != spend.mana_type || left == 0 {
                    continue;
                }
                let used = left.min(*n);
                if used == 0 {
                    continue;
                }
                plan.payment.restricted_mana.push(RestrictedManaSpend {
                    mana_type: row.mana_type,
                    restriction: row.restriction.clone(),
                    amount: i64::from(used).into(),
                });
                left -= used;
            }
        }
        if !plans.contains(&plan) {
            plans.push(plan);
        }
    }
    plans.sort_by_key(|p| p.taps.len());
    plans
}

impl DecisionSession<'_> {
    pub(crate) fn actor_restricted_lots(
        &self,
        game: &crate::effects::EffectWindow,
    ) -> Vec<RestrictedManaSpend> {
        game.restricted_mana()
            .iter()
            .filter(|((seat, _, _), n)| *seat == self.actor && n.is_positive())
            .map(
                |((_, mana_type, restriction), amount)| RestrictedManaSpend {
                    mana_type: *mana_type,
                    restriction: restriction.clone(),
                    amount: amount.clone(),
                },
            )
            .collect()
    }

    pub(crate) fn solve_mana_plan_general(
        &self,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> Option<ManaPlan> {
        let policy = self.state.execution().general_mana_spend_policy(self.actor);
        let mut overflow = false;
        let plan = plans_from_lots_checked_with_policy(
            cost,
            self.actor_pool(),
            &self.actor_restricted_lots(self.state.execution()),
            sources,
            &policy,
            &mut overflow,
        )
        .into_iter()
        .next();
        if overflow {
            self.record_capacity_exceeded();
        }
        plan
    }

    pub(crate) fn action_mana_plans_checked(
        &self,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> (Vec<ManaPlan>, bool) {
        let policy = self.state.execution().general_mana_spend_policy(self.actor);
        self.action_mana_plans_inner(PlanRestrictedTarget::General, &policy, cost, sources)
    }

    pub(crate) fn activation_mana_plans_checked<'a>(
        &self,
        source: ObjectId,
        activation_data: Option<&'a (
            &'a ObjectCharacteristics,
            &'a ActivatedAbility,
            ActivationTerms,
        )>,
        has_x: bool,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> (Vec<ManaPlan>, bool) {
        let game = self.state.execution();
        let policy = game.activation_mana_spend_policy(self.actor, source);
        let target = activation_data
            .map(
                |(current, selected, terms)| PlanRestrictedTarget::Activation {
                    current,
                    selected,
                    terms,
                    has_x,
                },
            )
            .unwrap_or(PlanRestrictedTarget::General);
        self.action_mana_plans_inner(target, &policy, cost, sources)
    }

    pub(crate) fn spell_mana_plans(
        &self,
        object: ObjectId,
        cast_with_flashback: bool,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> Vec<ManaPlan> {
        self.spell_mana_plans_with_flags(
            object,
            SpellRestrictedSpendFlags {
                flashback: cast_with_flashback,
                ..Default::default()
            },
            cost,
            sources,
        )
    }

    pub(crate) fn spell_mana_plans_with_flags(
        &self,
        object: ObjectId,
        flags: SpellRestrictedSpendFlags,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> Vec<ManaPlan> {
        let policy = self
            .state
            .execution()
            .cast_mana_spend_policy(self.actor, object);
        let target = PlanRestrictedTarget::Spell { object, flags };
        let (out, overflow) = self.action_mana_plans_inner(target, &policy, cost, sources);
        if out.is_empty() && overflow {
            self.record_capacity_exceeded();
        }
        out
    }

    pub(crate) fn face_down_spell_mana_plans(
        &self,
        object: ObjectId,
        kind: FaceDownKind,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> (Vec<ManaPlan>, bool) {
        let policy = self
            .state
            .execution()
            .cast_mana_spend_policy(self.actor, object);
        self.action_mana_plans_inner(
            PlanRestrictedTarget::FaceDownSpell { object, kind },
            &policy,
            cost,
            sources,
        )
    }

    fn action_mana_plans_inner(
        &self,
        target: PlanRestrictedTarget<'_>,
        policy: &ManaSpendPolicy,
        cost: &ParsedManaCost,
        sources: &[ManaSourceInfo],
    ) -> (Vec<ManaPlan>, bool) {
        let mut out = Vec::new();
        let mut overflow = false;
        let mut alternatives: BTreeSet<BTreeSet<(ObjectId, ManaAbilityRef)>> = BTreeSet::new();
        let mut known_incompatible: BTreeSet<(ObjectId, ManaAbilityRef)> = BTreeSet::new();
        let actor = self.actor;
        let concrete = cost.concrete_price();
        let compatible_for = |game: &crate::effects::EffectWindow| match target {
            PlanRestrictedTarget::Spell { object, flags } => game
                .spell_compatible_restricted_lots(actor, object, &concrete, flags)
                .ok(),
            PlanRestrictedTarget::FaceDownSpell { object, kind } => game
                .spell_compatible_restricted_lots(
                    actor,
                    object,
                    &concrete,
                    SpellRestrictedSpendFlags {
                        face_down: Some(kind),
                        ..Default::default()
                    },
                )
                .ok(),
            PlanRestrictedTarget::Activation {
                current,
                selected,
                terms,
                has_x,
            } => Some(game.activation_compatible_restricted_lots(
                actor, current, selected, terms, &concrete, has_x,
            )),
            PlanRestrictedTarget::General => None,
        };

        let base_game = self.state.execution();
        let base_unrestricted: [RulesInteger; 6] =
            std::array::from_fn(|i| base_game.unrestricted_mana(actor, ManaType::ALL[i]));
        let compatible_initial = compatible_for(base_game);
        let base_pool = self.actor_pool();
        let base_restricted = self.actor_restricted_lots(base_game);

        let mut queue: VecDeque<BTreeSet<(ObjectId, ManaAbilityRef)>> =
            VecDeque::from([BTreeSet::new()]);
        while let Some(excluded) = queue.pop_front() {
            let remaining: Vec<ManaSourceInfo> = sources
                .iter()
                .filter(|s| {
                    let key = (s.source, s.ability);
                    !excluded.contains(&key) && !known_incompatible.contains(&key)
                })
                .cloned()
                .collect();
            let candidate_plans = if let Some(compat) = &compatible_initial {
                let mut free = base_pool.clone();
                for row in &base_restricted {
                    let entry = free.entry(row.mana_type).or_default();
                    *entry = entry.saturating_sub(rules_int_to_u32(&row.amount));
                }
                for row in compat {
                    let entry = free.entry(row.mana_type).or_default();
                    *entry = entry.saturating_add(rules_int_to_u32(&row.amount));
                }
                plans_from_lots_checked_with_policy(
                    cost,
                    free,
                    compat,
                    &remaining,
                    policy,
                    &mut overflow,
                )
            } else {
                plans_from_lots_checked_with_policy(
                    cost,
                    base_pool.clone(),
                    &base_restricted,
                    &remaining,
                    policy,
                    &mut overflow,
                )
            };

            for plan in candidate_plans {
                if out.contains(&plan) {
                    continue;
                }
                if plan.taps.is_empty() {
                    out.push(plan);
                    continue;
                }
                let mut newly_incompatible = false;
                if let Some(post) = self.resolve_post_tap_state(&plan.taps) {
                    let game = post.execution();
                    if game.restricted_mana() == base_game.restricted_mana() {
                        out.push(plan);
                        continue;
                    }
                    if let Some(compat) = compatible_for(game) {
                        let mut post_pool = Self::pool_of(&post, actor);
                        for ((seat, color, _), n) in game.restricted_mana() {
                            if *seat == actor && n.is_positive() {
                                let entry = post_pool.entry(*color).or_default();
                                *entry = entry.saturating_sub(rules_int_to_u32(n));
                            }
                        }
                        for row in &compat {
                            let entry = post_pool.entry(row.mana_type).or_default();
                            *entry = entry.saturating_add(rules_int_to_u32(&row.amount));
                        }
                        let mut added_plan = false;
                        for mut priced in
                            plans_from_lots_with_policy(cost, post_pool, &compat, &[], policy)
                        {
                            priced.taps.clone_from(&plan.taps);
                            priced.requires_color_choice = plan.requires_color_choice;
                            if !out.contains(&priced) {
                                out.push(priced);
                                added_plan = true;
                            }
                        }
                        if !added_plan {
                            for tap in &plan.taps {
                                let tap_key = (tap.source, tap.ability);
                                if known_incompatible.contains(&tap_key) {
                                    continue;
                                }
                                if let Some(single) =
                                    self.resolve_post_tap_state(std::slice::from_ref(tap))
                                {
                                    let sg = single.execution();
                                    let same_unrestricted = (0..6).all(|i| {
                                        sg.unrestricted_mana(actor, ManaType::ALL[i])
                                            == base_unrestricted[i]
                                    });
                                    if same_unrestricted
                                        && sg.restricted_mana() != base_game.restricted_mana()
                                        && compatible_for(sg) == compatible_initial
                                    {
                                        known_incompatible.insert(tap_key);
                                        newly_incompatible = true;
                                    }
                                }
                            }
                        }
                    } else if matches!(target, PlanRestrictedTarget::General) {
                        let rows = self.actor_restricted_lots(game);
                        for mut priced in plans_from_lots_with_policy(
                            cost,
                            Self::pool_of(&post, actor),
                            &rows,
                            &[],
                            policy,
                        ) {
                            priced.taps.clone_from(&plan.taps);
                            priced.requires_color_choice = plan.requires_color_choice;
                            if !out.contains(&priced) {
                                out.push(priced);
                            }
                        }
                    }
                }
                if newly_incompatible {
                    queue.push_front(excluded.clone());
                    break;
                }
                for tap in &plan.taps {
                    let tap_key = (tap.source, tap.ability);
                    if known_incompatible.contains(&tap_key) {
                        continue;
                    }
                    let mut next = excluded.clone();
                    next.insert(tap_key);
                    if alternatives.contains(&next) {
                        continue;
                    }
                    if alternatives.len() >= 16 {
                        overflow = true;
                        break;
                    }
                    alternatives.insert(next.clone());
                    queue.push_back(next);
                }
            }
        }
        (out, overflow)
    }
}
