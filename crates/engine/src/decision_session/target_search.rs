//! Engine-owned resumable target plan search (`NativeTargetQuery`).
//! Operates directly on native `TargetRef` and `GameCommand` with zero wire types.
use super::{DecisionSession, types::*};
use crate::{
    game::GameCommand,
    program::MultiTargetSpec,
    targets::{TargetPowerBounds, TargetRef, TargetSearch, TargetSearchSlot, TargetSearchStep},
};
use std::sync::Arc;

pub type NativeTargetPlan = Vec<Vec<TargetRef>>;

const MAX_UNPLAYABLE_TARGET_PAGES: usize = 32;

#[derive(Clone)]
pub struct NativePlanSearch {
    targets: Arc<[Vec<TargetRef>]>,
    cursor: TargetSearch,
    distinct_pair: bool,
    power: Option<Arc<TargetPowerBounds>>,
}

pub struct NativePlanPage {
    pub rows: Vec<NativeTargetPlan>,
    pub complete: bool,
}

impl NativePlanSearch {
    #[must_use]
    pub fn new(slots: Vec<(usize, usize, Vec<TargetRef>)>, ordered: bool) -> Self {
        let domains = slots
            .iter()
            .map(|(minimum, maximum, targets)| TargetSearchSlot {
                minimum: *minimum,
                maximum: *maximum,
                candidates: targets.len(),
            });
        let cursor = if ordered {
            TargetSearch::ordered(domains)
        } else {
            TargetSearch::new(domains)
        };
        Self {
            targets: slots.into_iter().map(|(_, _, items)| items).collect(),
            cursor,
            distinct_pair: false,
            power: None,
        }
    }

    #[must_use]
    pub fn fixed(slots: &[Vec<TargetRef>], distinct_pair: bool) -> Self {
        let mut search = Self::new(
            slots.iter().cloned().map(|items| (1, 1, items)).collect(),
            false,
        );
        search.distinct_pair = distinct_pair && slots.len() == 2;
        search
    }

    pub fn with_power_bounds(
        mut self,
        session: &DecisionSession<'_>,
        spec: &MultiTargetSpec,
        x: Option<u32>,
        sizes: &[(usize, usize)],
    ) -> Option<Self> {
        if spec.constraints.is_empty() {
            return Some(self);
        }
        let evaluated = session.evaluated().ok()?;
        let game = session.state.execution();
        self.power = game
            .announcement_power_bounds(
                &spec.constraints,
                self.targets
                    .iter()
                    .zip(sizes)
                    .map(|(row, &(min, max))| (min, max, row.as_slice())),
                session.actor,
                x.map(|v| spellwake_contracts::RulesInteger::from(i64::from(v)))
                    .as_ref(),
                &evaluated,
            )
            .ok()?
            .map(Arc::new);
        Some(self)
    }

    fn step(&mut self) -> TargetSearchStep {
        self.cursor.step(|slot, picks| {
            (!self.distinct_pair
                || slot == 0
                || self.targets[0][picks[0][0]] != self.targets[1][picks[1][0]])
                && self
                    .power
                    .as_ref()
                    .is_none_or(|b| b.permits_prefix(slot, picks))
        })
    }

    fn row(&self) -> NativeTargetPlan {
        self.cursor
            .picks()
            .iter()
            .zip(self.targets.iter())
            .map(|(indices, targets)| indices.iter().map(|&i| targets[i]).collect())
            .collect()
    }

    fn charge(remaining: &mut usize, row: &NativeTargetPlan) -> bool {
        for group in row {
            *remaining = remaining.saturating_sub(1 + group.len());
        }
        *remaining == 0
    }

    pub fn page(&mut self, edges: usize) -> NativePlanPage {
        let mut rows = Vec::new();
        let mut remaining = MAX_DECISION_ITEMS;
        for _ in 0..edges {
            match self.step() {
                TargetSearchStep::Exhausted => {
                    return NativePlanPage {
                        rows,
                        complete: true,
                    };
                }
                TargetSearchStep::Pending => {}
                TargetSearchStep::Assignment => {
                    let row = self.row();
                    let full = Self::charge(&mut remaining, &row);
                    rows.push(row);
                    if full {
                        break;
                    }
                }
            }
        }
        NativePlanPage {
            rows,
            complete: false,
        }
    }
}

/// Resumable cursor for `NativeTargetQuery`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSearchPosition {
    pub picks: Vec<Vec<usize>>,
    pub slot: usize,
    pub next: usize,
    pub tried_end: bool,
}

/// One page of verified target plans returned by `NativeTargetQuery`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSearchPage {
    pub plans: Vec<NativeTargetPlan>,
    pub cursor: Option<TargetSearchPosition>,
}

/// Engine-owned resumable target query bound to one issued route and mana plan.
#[derive(Clone)]
pub struct NativeTargetQuery {
    pub(crate) search: NativePlanSearch,
    pub(crate) plan: ManaPlan,
    pub(crate) command: GameCommand,
    pub(crate) fixed: bool,
    pub(crate) groups: Vec<u8>,
}

pub(crate) fn grouped_native_picks(choices: &[TargetRef], groups: &[u8]) -> Vec<Vec<TargetRef>> {
    let mut out = Vec::new();
    for (&target, &group) in choices.iter().zip(groups.iter()) {
        let idx = usize::from(group);
        if out.len() <= idx {
            out.resize_with(idx + 1, Vec::new);
        }
        out[idx].push(target);
    }
    out
}

impl NativeTargetQuery {
    pub(crate) fn issue(self, session: &DecisionSession<'_>) -> Option<u32> {
        session.register_target_query(self)
    }

    #[must_use]
    pub fn plan(&self) -> &ManaPlan {
        &self.plan
    }

    pub fn command_for(&self, row: &NativeTargetPlan) -> GameCommand {
        let mut cmd = self.command.clone();
        match &mut cmd {
            GameCommand::ActivatePermanentTargets { targets, .. } => {
                targets.clone_from(&row[0]);
            }
            GameCommand::ActivateSlotTargets { slot_targets, .. } => {
                slot_targets.clone_from(row);
            }
            GameCommand::CastWithResources { payment, .. } => {
                if self.fixed {
                    let flat: Vec<_> = row.iter().flatten().copied().collect();
                    if !payment.modes.is_empty() {
                        let mut picks = flat.into_iter();
                        for m in payment.modes.iter_mut().filter(|m| m.target.is_some()) {
                            m.target = picks.next();
                        }
                    } else if !payment.slot_targets.is_empty() {
                        payment.slot_targets = grouped_native_picks(&flat, &self.groups);
                    } else if !self.groups.is_empty() {
                        payment.permanent_targets = flat;
                    } else {
                        payment.fixed_targets = flat;
                    }
                } else if payment.slot_targets.is_empty() {
                    payment.permanent_targets.clone_from(&row[0]);
                } else {
                    payment.slot_targets.clone_from(row);
                }
            }
            _ => unreachable!("native target query command"),
        }
        cmd
    }

    /// Evaluate the next page of verified target plans from `position` (and optional `prefix`)
    /// directly inside `crates/engine`.
    pub fn page(
        &self,
        session: &DecisionSession<'_>,
        position: Option<&TargetSearchPosition>,
        prefix: Option<&[Vec<TargetRef>]>,
    ) -> Result<Option<TargetSearchPage>, DecisionSessionError> {
        let result = self.page_inner(session, position, prefix);
        session.check_error()?;
        Ok(result)
    }

    fn page_inner(
        &self,
        session: &DecisionSession<'_>,
        position: Option<&TargetSearchPosition>,
        prefix: Option<&[Vec<TargetRef>]>,
    ) -> Option<TargetSearchPage> {
        let mut search = self.search.clone();
        let plans = if let Some(groups) = prefix {
            if groups.len() > search.targets.len()
                || groups
                    .iter()
                    .zip(search.targets.iter())
                    .any(|(group, domain)| group.len() > domain.len())
            {
                return None;
            }
            let picks = groups
                .iter()
                .zip(search.targets.iter())
                .map(|(group, domain)| {
                    group
                        .iter()
                        .map(|t| domain.iter().position(|x| x == t))
                        .collect::<Option<Vec<_>>>()
                })
                .collect::<Option<Vec<_>>>()?;
            let resume = position.map(|p| (p.picks.as_slice(), (p.slot, p.next, p.tried_end)));
            if !search.cursor.focus(&picks, resume) {
                return None;
            }
            session.with_plan_validator(&self.plan, |validate| {
                let mut rows = Vec::new();
                let mut remaining = MAX_DECISION_ITEMS;
                for _ in 0..512 {
                    match search.step() {
                        TargetSearchStep::Exhausted => break,
                        TargetSearchStep::Pending => {}
                        TargetSearchStep::Assignment => {
                            let row = search.row();
                            match validate(&self.command_for(&row)) {
                                Ok(()) => {
                                    let full = NativePlanSearch::charge(&mut remaining, &row);
                                    rows.push(row);
                                    search.cursor.advance_choice();
                                    if full {
                                        break;
                                    }
                                }
                                Err(err) if err.is_resource_limit() => break,
                                Err(_) => {}
                            }
                        }
                    }
                }
                rows
            })?
        } else {
            if let Some(p) = position
                && !search.cursor.seek(&p.picks, (p.slot, p.next, p.tried_end))
            {
                return None;
            }
            let page = search.page(512);
            let commands: Vec<_> = page.rows.iter().map(|row| self.command_for(row)).collect();
            session
                .validate_candidates_with_plan(&self.plan, &commands)
                .into_iter()
                .map(|i| page.rows[i].clone())
                .collect()
        };
        let cursor = search
            .cursor
            .position()
            .map(|(slot, next, tried_end)| TargetSearchPosition {
                picks: search.cursor.picks().to_vec(),
                slot,
                next,
                tried_end,
            });
        Some(TargetSearchPage { plans, cursor })
    }
}

pub(crate) struct QuotedTargets {
    pub plans: Vec<NativeTargetPlan>,
    pub query: Option<u32>,
    pub witness: GameCommand,
}

pub(crate) fn quote_targets(
    session: &DecisionSession<'_>,
    plan: &ManaPlan,
    mut search: NativePlanSearch,
    fixed_groups: Option<&[u8]>,
    make: impl Fn(&NativeTargetPlan) -> GameCommand,
    saw_payment_error: &mut bool,
) -> Option<QuotedTargets> {
    let initial = search.clone();
    let mut accepted = Vec::new();
    let mut unplayable_pages = 0usize;
    loop {
        let page = search.page(512);
        let commands: Vec<_> = page.rows.iter().map(&make).collect();
        let rows = session.validate_plan_batch(
            plan,
            &commands,
            |_, _, _| false,
            |err| *saw_payment_error |= super::is_mana_payment_error(err),
        );
        session.check_error().ok()?;
        accepted.extend(rows.into_iter().map(|i| page.rows[i].clone()));
        if page.complete || !accepted.is_empty() {
            let witness = make(accepted.first()?);
            let query = if page.complete {
                None
            } else {
                Some(
                    NativeTargetQuery {
                        search: initial,
                        plan: plan.clone(),
                        command: witness.clone(),
                        fixed: fixed_groups.is_some(),
                        groups: fixed_groups.unwrap_or_default().to_vec(),
                    }
                    .issue(session)?,
                )
            };
            return Some(QuotedTargets {
                plans: accepted,
                query,
                witness,
            });
        }
        unplayable_pages += 1;
        if unplayable_pages >= MAX_UNPLAYABLE_TARGET_PAGES {
            session.record_capacity_exceeded();
            return None;
        }
    }
}

fn require_each_of_feasible(
    rows: &[Vec<TargetRef>],
    picked: &[TargetRef],
    remaining_domains: &[(&[TargetRef], usize)],
) -> bool {
    if rows.is_empty() {
        return true;
    }
    let row_count = rows.len();
    let full: u128 = if row_count >= 128 {
        return true;
    } else {
        (1u128 << row_count) - 1
    };
    let mut masks = std::collections::BTreeMap::<TargetRef, u128>::new();
    for (i, row) in rows.iter().enumerate() {
        let bit = 1u128 << i;
        for &t in row {
            *masks.entry(t).or_insert(0) |= bit;
        }
    }
    let mut selected = 0u128;
    for &t in picked {
        if let Some(&m) = masks.get(&t) {
            selected |= m;
        }
    }
    if selected == full {
        return true;
    }
    let mut groups: Vec<(Vec<u128>, usize)> = Vec::new();
    for &(targets, count) in remaining_domains {
        if count == 0 {
            continue;
        }
        let mut choices: Vec<u128> = targets
            .iter()
            .filter_map(|t| masks.get(t).copied())
            .map(|m| m & !selected)
            .filter(|&m| m != 0)
            .collect();
        choices.sort_unstable();
        choices.dedup();
        if choices.is_empty() {
            continue;
        }
        if let Some(existing) = groups.iter_mut().find(|(c, _)| *c == choices) {
            existing.1 += count;
        } else {
            groups.push((choices, count));
        }
    }
    let mut open_bits: Vec<(usize, u128)> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let bit = 1u128 << i;
            ((selected & bit) == 0).then_some((row.len(), bit))
        })
        .collect();
    open_bits.sort_by_key(|&(len, _)| len);
    let capacity: usize = groups.iter().map(|(_, c)| *c).sum();
    let widest: u32 = groups
        .iter()
        .flat_map(|(cs, _)| cs.iter())
        .map(|m| m.count_ones())
        .max()
        .unwrap_or(0);
    let mut left: Vec<usize> = groups.iter().map(|(_, c)| *c).collect();
    struct CoverCtx<'a> {
        full: u128,
        capacity: usize,
        widest: u32,
        open_bits: &'a [(usize, u128)],
        groups: &'a [(Vec<u128>, usize)],
    }
    impl CoverCtx<'_> {
        fn dfs(&self, covered: u128, depth: usize, left: &mut [usize]) -> bool {
            if covered == self.full {
                return true;
            }
            let remaining_bits = (self.full ^ covered).count_ones();
            if remaining_bits > ((self.capacity - depth) as u32).saturating_mul(self.widest) {
                return false;
            }
            let Some(&(_, bit)) = self.open_bits.iter().find(|&&(_, b)| (covered & b) == 0) else {
                return true;
            };
            for (idx, (choices, _)) in self.groups.iter().enumerate() {
                if left[idx] == 0 {
                    continue;
                }
                for &choice in choices {
                    if (choice & bit) == 0 {
                        continue;
                    }
                    left[idx] -= 1;
                    if self.dfs(covered | choice, depth + 1, left) {
                        left[idx] += 1;
                        return true;
                    }
                    left[idx] += 1;
                }
            }
            false
        }
    }
    let ctx = CoverCtx {
        full,
        capacity,
        widest,
        open_bits: &open_bits,
        groups: &groups,
    };
    ctx.dfs(selected, 0, &mut left)
}

impl DecisionSession<'_> {
    /// Engine-owned interactive target-slot step legality & continuation query
    /// (replaces client-side set-cover DFS, bipartite distinct-slot matching, and
    /// bitmask continuation decoding).
    #[must_use]
    pub fn query_target_slot_step(
        &self,
        slots: &[CastSlotOffer],
        picked: &[TargetRef],
    ) -> TargetSlotStepQuery {
        let Some(first) = slots.first() else {
            return TargetSlotStepQuery {
                complete: true,
                can_submit: true,
                legal_next_targets: Vec::new(),
                remaining_min: 0,
                remaining_max: 0,
            };
        };

        // Single repeated independent group (e.g. "choose up to N targets").
        let is_independent_group = first.group.is_some()
            && slots.iter().all(|s| {
                s.group == first.group
                    && s.tuples.is_empty()
                    && s.division.is_none()
                    && s.second_target_masks.is_empty()
                    && s.targets == first.targets
            });
        if is_independent_group {
            let maximum = usize::from(first.maximum.unwrap_or(slots.len() as u16));
            let minimum = usize::from(first.minimum.unwrap_or(maximum as u16));
            let mut seen = std::collections::BTreeSet::new();
            let valid_prefix = picked.len() <= maximum
                && picked
                    .iter()
                    .all(|t| first.targets.contains(t) && seen.insert(*t));
            if !valid_prefix {
                return TargetSlotStepQuery {
                    complete: false,
                    can_submit: false,
                    legal_next_targets: Vec::new(),
                    remaining_min: minimum.saturating_sub(picked.len()),
                    remaining_max: maximum.saturating_sub(picked.len()),
                };
            }
            let remaining: Vec<TargetRef> = first
                .targets
                .iter()
                .copied()
                .filter(|t| !seen.contains(t))
                .collect();
            let rows = &first.require_each_of;
            let fulfilled = picked.is_empty() || require_each_of_feasible(rows, picked, &[]);
            let can_submit = picked.len() >= minimum && fulfilled;
            let complete = can_submit && picked.len() == maximum;
            let legal_next_targets = if picked.len() < maximum {
                let slots_after = maximum - picked.len() - 1;
                remaining
                    .iter()
                    .copied()
                    .filter(|&cand| {
                        let mut next_picked = picked.to_vec();
                        next_picked.push(cand);
                        let rest: Vec<TargetRef> =
                            remaining.iter().copied().filter(|&t| t != cand).collect();
                        require_each_of_feasible(rows, &next_picked, &[(&rest, slots_after)])
                    })
                    .collect()
            } else {
                Vec::new()
            };
            return TargetSlotStepQuery {
                complete,
                can_submit,
                legal_next_targets,
                remaining_min: minimum.saturating_sub(picked.len()),
                remaining_max: maximum.saturating_sub(picked.len()),
            };
        }

        // Positional multi-slot targeting (linked bitmasks, tuples, distinct_slots, require_each_of).
        let active_slots: Vec<&CastSlotOffer> =
            slots.iter().filter(|s| s.division.is_none()).collect();
        let index = picked.len();
        if index >= active_slots.len() {
            let rows = &first.require_each_of;
            let ok = index == active_slots.len() && require_each_of_feasible(rows, picked, &[]);
            return TargetSlotStepQuery {
                complete: ok,
                can_submit: ok,
                legal_next_targets: Vec::new(),
                remaining_min: 0,
                remaining_max: 0,
            };
        }

        let slot = active_slots[index];
        let mut candidates: Vec<TargetRef> = if index > 0 && !first.second_target_masks.is_empty() {
            if index == 2 && !first.third_target_masks.is_empty() {
                let i = active_slots[0].targets.iter().position(|t| *t == picked[0]);
                let j = active_slots[1].targets.iter().position(|t| *t == picked[1]);
                match (i, j) {
                    (Some(i), Some(j)) => {
                        let width = slot.targets.len().div_ceil(32);
                        let offset = (i * active_slots[1].targets.len() + j) * width;
                        slot.targets
                            .iter()
                            .enumerate()
                            .filter(|(k, _)| {
                                first
                                    .third_target_masks
                                    .get(offset + (k / 32))
                                    .is_some_and(|w| (w & (1u32 << (k % 32))) != 0)
                            })
                            .map(|(_, &t)| t)
                            .collect()
                    }
                    _ => Vec::new(),
                }
            } else {
                let prev = active_slots[index - 1]
                    .targets
                    .iter()
                    .position(|t| *t == picked[index - 1]);
                match prev.and_then(|p| active_slots[index - 1].second_target_masks.get(p)) {
                    Some(row) => slot
                        .targets
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| {
                            row.get(j / 32)
                                .is_some_and(|w| (w & (1u32 << (j % 32))) != 0)
                        })
                        .map(|(_, &t)| t)
                        .collect(),
                    None => Vec::new(),
                }
            }
        } else if !first.tuples.is_empty() {
            slot.targets
                .iter()
                .copied()
                .filter(|&cand| {
                    first.tuples.iter().any(|row| {
                        row.len() == active_slots.len()
                            && row.iter().enumerate().all(|(j, &t)| {
                                if j < index {
                                    picked[j] == t
                                } else if j == index {
                                    cand == t
                                } else {
                                    true
                                }
                            })
                    })
                })
                .collect()
        } else {
            slot.targets.clone()
        };

        // Apply distinct-slot bipartite continuation & require_each_of feasibility in engine.
        let later = &active_slots[index + 1..];
        let rows = &first.require_each_of;
        candidates.retain(|&cand| {
            if first.distinct_slots {
                if picked.contains(&cand) {
                    return false;
                }
                let used: std::collections::BTreeSet<TargetRef> = picked
                    .iter()
                    .copied()
                    .chain(std::iter::once(cand))
                    .collect();
                let pools: Vec<Vec<TargetRef>> = later
                    .iter()
                    .map(|s| {
                        s.targets
                            .iter()
                            .copied()
                            .filter(|t| !used.contains(t))
                            .collect()
                    })
                    .collect();
                let demands: Vec<crate::activated::ObjectDemand<'_, TargetRef>> = pools
                    .iter()
                    .map(|pool| crate::activated::ObjectDemand {
                        candidates: pool.as_slice(),
                        count: 1,
                        reveal: false,
                    })
                    .collect();
                if !demands.is_empty() && crate::activated::object_payment(&demands).is_none() {
                    return false;
                }
            } else if let Some(group) = slot.group
                && active_slots[..index]
                    .iter()
                    .zip(picked.iter())
                    .any(|(s, p)| s.group == Some(group) && *p == cand)
            {
                return false;
            }
            if !rows.is_empty() {
                let mut next_picked = picked.to_vec();
                next_picked.push(cand);
                let rem: Vec<(&[TargetRef], usize)> = later
                    .iter()
                    .map(|s| (s.targets.as_slice(), 1usize))
                    .collect();
                if !require_each_of_feasible(rows, &next_picked, &rem) {
                    return false;
                }
            }
            true
        });

        TargetSlotStepQuery {
            complete: false,
            can_submit: false,
            legal_next_targets: candidates,
            remaining_min: active_slots.len() - index,
            remaining_max: active_slots.len() - index,
        }
    }
}
