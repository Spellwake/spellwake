//! One resumable traversal for fixed and variable groups. Domain indices are
//! local to the issued view. Only the engine can accept an assignment.
use super::*;
use spellwake_engine::targets::{TargetSearch, TargetSearchSlot, TargetSearchStep};

#[derive(Clone)]
pub(super) struct PlanSearch {
    targets: std::sync::Arc<[Vec<PlayerTarget>]>,
    cursor: TargetSearch,
    distinct_pair: bool,
    power: Option<std::sync::Arc<spellwake_engine::targets::TargetPowerBounds>>,
}

pub(super) struct Page {
    pub(super) rows: Vec<TargetPlan>,
    pub(super) complete: bool,
}

impl PlanSearch {
    pub(super) fn new(slots: Vec<(usize, usize, Vec<PlayerTarget>)>, ordered: bool) -> Self {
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

    pub(super) fn fixed(slots: &[Vec<PlayerTarget>], distinct_pair: bool) -> Self {
        let mut search = Self::new(
            slots.iter().cloned().map(|items| (1, 1, items)).collect(),
            false,
        );
        search.distinct_pair = distinct_pair && slots.len() == 2;
        search
    }

    pub(super) fn with_power_bounds(
        mut self,
        scope: &NativeScope<'_>,
        game: &spellwake_engine::effects::EffectWindow,
        spec: &spellwake_engine::program::MultiTargetSpec,
        x: Option<u32>,
        sizes: &[(usize, usize)],
    ) -> Option<Self> {
        if spec.constraints.is_empty() {
            return Some(self);
        }
        let domains = self
            .targets
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|t| scope.target(t).ok())
                    .collect::<Option<Vec<_>>>()
            })
            .collect::<Option<Vec<_>>>()?;
        let evaluated = game.evaluated_characteristics_shared().ok()?;
        self.power = game
            .announcement_power_bounds(
                &spec.constraints,
                domains
                    .iter()
                    .zip(sizes)
                    .map(|(row, &(min, max))| (min, max, row.as_slice())),
                scope.binding.actor,
                x.map(|v| spellwake_contracts::RulesInteger::from(i64::from(v)))
                    .as_ref(),
                &evaluated,
            )
            .ok()?
            .map(std::sync::Arc::new);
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

    fn row(&self) -> TargetPlan {
        self.cursor
            .picks()
            .iter()
            .zip(self.targets.iter())
            .map(|(indices, targets)| indices.iter().map(|&i| targets[i].clone()).collect())
            .collect()
    }

    // Besides limiting traversal edges, bound the repeated group vectors
    // and target references in a page. A single full witness is indivisible.
    // Exhausting this budget yields a cursor and never discards an assignment.
    fn charge(remaining: &mut usize, row: &TargetPlan) -> bool {
        for group in row {
            *remaining = remaining.saturating_sub(1 + group.len());
        }
        *remaining == 0
    }

    pub(super) fn page(&mut self, edges: usize) -> Page {
        let mut rows = Vec::new();
        let mut remaining = crate::player_wire::MAX_PLAYER_ITEMS;
        for _ in 0..edges {
            match self.step() {
                TargetSearchStep::Exhausted => {
                    return Page {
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
        Page {
            rows,
            complete: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seats(n: u128) -> Vec<PlayerTarget> {
        (1..=n)
            .map(|i| PlayerTarget::Seat {
                seat_id: uuid::Uuid::from_u128(i),
            })
            .collect()
    }

    #[test]
    fn pages_reach_sparse_late_orders_and_prove_no_completion() {
        let mut slots = vec![seats(33); 3];
        for _ in 0..2 {
            let expected = vec![
                vec![slots[0][32].clone()],
                vec![slots[1][31].clone()],
                vec![slots[2][30].clone()],
            ];
            let mut search = PlanSearch::fixed(&slots, false);
            let mut found = 0;
            let mut seen = 0;
            loop {
                let page = search.page(191);
                assert!(page.rows.len() <= 191);
                for row in page.rows {
                    found += usize::from(row == expected);
                    seen += 1;
                }
                if page.complete {
                    break;
                }
            }
            assert_eq!(seen, 33usize.pow(3));
            assert_eq!(found, 1);
            for domain in &mut slots {
                domain.reverse();
            }
        }
        let mut none = PlanSearch::fixed(&[seats(1), seats(1)], true);
        assert!(none.page(1).rows.is_empty());
        let end = none.page(20);
        assert!(end.complete && end.rows.is_empty());
    }

    #[test]
    fn a_wide_page_budget_never_skips_the_row_at_a_boundary() {
        let mut slots = vec![seats(1); 99];
        slots.push(seats(21));
        let mut search = PlanSearch::fixed(&slots, false);
        let mut seen = Vec::new();
        let mut pages = 0;
        loop {
            let page = search.page(512);
            pages += 1;
            assert!(page.rows.len() <= 5);
            for row in page.rows {
                seen.push(row[99][0].clone());
            }
            if page.complete {
                break;
            }
            let mut resumed = PlanSearch::fixed(&slots, false);
            assert!(
                resumed
                    .cursor
                    .seek(search.cursor.picks(), search.cursor.position().unwrap())
            );
            search = resumed;
        }
        assert!(pages >= 5);
        assert!(seen == seats(21));
    }

    #[test]
    fn wide_products_use_only_one_page_and_resume_from_a_cloned_frontier() {
        let mut search = PlanSearch::fixed(&vec![seats(1000); 8], false);
        let first = search.page(256);
        assert!(!first.complete && !first.rows.is_empty());
        let mut retry = search.clone();
        let next = search.page(256);
        assert!(!next.complete && !next.rows.is_empty());
        assert!(next.rows == retry.page(256).rows);
        assert!(first.rows.last() != next.rows.first());
    }
}
// A query binds to one already-issued route, including its taps, resources,
// modes and price. A continuation cannot replace any of these facts.
#[derive(Clone)]
pub(crate) struct TargetQuery {
    pub(super) search: PlanSearch,
    pub(super) plan: ManaPlan,
    pub(super) action: PlayerAction,
    pub(super) fixed: bool,
    pub(super) groups: Vec<u8>,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Position {
    picks: Vec<Vec<usize>>,
    slot: usize,
    next: usize,
    tried_end: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TargetPage {
    pub(crate) plans: Vec<Vec<Vec<PlayerTarget>>>,
    pub(crate) cursor: Option<Position>,
}

impl TargetQuery {
    pub(super) fn issue(self, scope: &NativeScope<'_>) -> Option<u32> {
        let mut queries = scope.target_queries.lock().ok()?;
        let key = u32::try_from(queries.len()).ok()?;
        queries.push(std::sync::Arc::new(self));
        Some(key)
    }

    pub(super) fn action_for(&self, row: &TargetPlan) -> PlayerAction {
        let mut action = self.action.clone();
        match &mut action {
            PlayerAction::ActivatePermanentTargets {
                targets,
                slot_targets,
                ..
            } => {
                if slot_targets.is_empty() {
                    targets.clone_from(&row[0]);
                } else {
                    slot_targets.clone_from(row);
                }
            }
            PlayerAction::CastWithResources {
                permanent_targets,
                slot_targets,
                fixed_targets,
                modes,
                ..
            } => {
                if self.fixed {
                    let flat: Vec<_> = row.iter().flatten().cloned().collect();
                    if !modes.is_empty() {
                        let mut picks = flat.into_iter();
                        for m in modes.iter_mut().filter(|m| m.target.is_some()) {
                            m.target = picks.next();
                        }
                    } else if !slot_targets.is_empty() {
                        *slot_targets = grouped_picks(&flat, &self.groups);
                    } else if !self.groups.is_empty() {
                        *permanent_targets = flat;
                    } else {
                        *fixed_targets = flat;
                    }
                } else if slot_targets.is_empty() {
                    permanent_targets.clone_from(&row[0]);
                } else {
                    slot_targets.clone_from(row);
                }
            }
            _ => unreachable!("target query action"),
        }
        action
    }

    pub(crate) fn page(
        &self,
        scope: &NativeScope<'_>,
        position: Option<&Position>,
        prefix: Option<&[Vec<PlayerTarget>]>,
    ) -> Result<Option<TargetPage>, NativeBridgeError> {
        let staged = scope.staged_probe();
        let result = self.page_on_scope(&staged, position, prefix);
        staged.checked_probe()?;
        Ok(result)
    }

    fn page_on_scope(
        &self,
        scope: &NativeScope<'_>,
        position: Option<&Position>,
        prefix: Option<&[Vec<PlayerTarget>]>,
    ) -> Option<TargetPage> {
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
            with_plan_probe(scope, &self.plan, |probe| {
                let mut rows = Vec::new();
                let mut remaining = crate::player_wire::MAX_PLAYER_ITEMS;
                for _ in 0..512 {
                    match search.step() {
                        TargetSearchStep::Exhausted => break,
                        TargetSearchStep::Pending => (),
                        TargetSearchStep::Assignment => {
                            let row = search.row();
                            match probe(&self.action_for(&row)) {
                                Ok(()) => {
                                    let full = PlanSearch::charge(&mut remaining, &row);
                                    rows.push(row);
                                    search.cursor.advance_choice();
                                    if full {
                                        break;
                                    }
                                }
                                Err(error) if error.probe_unavailable() => break,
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
            let actions: Vec<_> = page.rows.iter().map(|row| self.action_for(row)).collect();
            probe_candidates_with_plan(scope, &self.plan, &actions)
                .into_iter()
                .map(|i| page.rows[i].clone())
                .collect()
        };
        let cursor = search
            .cursor
            .position()
            .map(|(slot, next, tried_end)| Position {
                picks: search.cursor.picks().to_vec(),
                slot,
                next,
                tried_end,
            });
        Some(TargetPage { plans, cursor })
    }
}
// Search pages are a work unit, never a negative legality result.
// Retain only accepted proposals. Later pages use the same frozen price,
// and a target-independent failure is not inferred from another proposal.
pub(super) struct Quoted {
    pub(super) plans: Vec<TargetPlan>,
    pub(super) query: Option<u32>,
    pub(super) witness: PlayerAction,
}

pub(super) fn quote(
    scope: &NativeScope<'_>,
    plan: &ManaPlan,
    mut search: PlanSearch,
    fixed_groups: Option<&[u8]>,
    make: impl Fn(&TargetPlan) -> PlayerAction,
    saw_payment_error: &mut bool,
) -> Option<Quoted> {
    let initial = search.clone();
    let mut accepted = Vec::new();
    loop {
        let page = search.page(512);
        let actions = page.rows.iter().map(&make).collect::<Vec<_>>();
        let rows = probe_plan(
            scope,
            plan,
            &actions,
            |_, _, _| false,
            |e| *saw_payment_error |= is_mana_payment_error(e),
        );
        scope.checked_probe().ok()?;
        accepted.extend(rows.into_iter().map(|i| page.rows[i].clone()));
        if page.complete || !accepted.is_empty() {
            let witness = make(accepted.first()?);
            let query = if page.complete {
                None
            } else {
                Some(
                    TargetQuery {
                        search: initial,
                        plan: plan.clone(),
                        action: witness.clone(),
                        fixed: fixed_groups.is_some(),
                        groups: fixed_groups.unwrap_or_default().to_vec(),
                    }
                    .issue(scope)?,
                )
            };
            return Some(Quoted {
                plans: accepted,
                witness,
                query,
            });
        }
    }
}
