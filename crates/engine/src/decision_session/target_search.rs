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
