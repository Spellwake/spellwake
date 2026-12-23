//! Compare block declarations against the greatest attainable requirement score (CR 509.1c).
use super::*;

/// Future assignments are private to the engine. A player's own public
/// decision only contains that player's legal blockers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TeamBlockScore {
    later: BlockersDecision,
    paid_helpers: BTreeMap<ObjectId, Vec<ObjectId>>,
    company: BlockerCompany,
    can_skip: bool,
    all_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockerCompany {
    cannot_alone: BTreeSet<ObjectId>,
    only_alone: BTreeSet<ObjectId>,
    teammate_blocking: bool,
}

// Keep a witness only while constructing the offer. Prefix validation and
// maximum-only queries use the same solver without retaining assignments.
#[derive(Clone, Default)]
struct BlockSolution {
    score: usize,
    rows: Vec<BlockDeclaration>,
}

impl BlockerCompany {
    fn maximum(&self, unpaid: &BlockersDecision, fixed: &BTreeSet<ObjectId>) -> usize {
        self.solve(unpaid, fixed, false).score
    }

    fn solve(
        &self,
        unpaid: &BlockersDecision,
        fixed: &BTreeSet<ObjectId>,
        record: bool,
    ) -> BlockSolution {
        // Count distinct blockers across the whole defending team, including
        // a creature that can block several attackers only once.
        if self.cannot_alone.is_empty() && self.only_alone.is_empty() {
            return unpaid.solve_group(false, fixed, record);
        }
        let mut best = BlockSolution::default();
        if !self.teammate_blocking && fixed.is_disjoint(&self.cannot_alone) {
            let mut solo = unpaid.clone();
            solo.single_blocker = true;
            solo.blockers.retain(|id| !self.cannot_alone.contains(id));
            best = solo.solve_group(false, fixed, record);
        }
        if fixed.is_disjoint(&self.only_alone) {
            let mut group = unpaid.clone();
            group.blockers.retain(|id| !self.only_alone.contains(id));
            let multiple = group.solve_group(!self.teammate_blocking, fixed, record);
            if multiple.score > best.score {
                best = multiple;
            }
        }
        best
    }
}

#[test]
fn mandatory_blocks_large_teams_match_every_interchangeable_prefix() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    use std::time::Instant;

    for per_seat in [12usize, 24] {
        let start = Instant::now();
        let mut board = GameObjects::new(0);
        let mut spawn = |controller| {
            let card = CardId(board.revision() + 1);
            board = board
                .seed_card(
                    board.revision(),
                    card,
                    controller,
                    ObjectDestination::Battlefield { controller },
                )
                .unwrap()
                .next;
            board.current_identity(card).unwrap()
        };
        let menace = spawn(SeatId(0));
        let single = spawn(SeatId(1));
        let [free, paid] = [SeatId(2), SeatId(3)]
            .map(|owner| (0..per_seat).map(|_| spawn(owner)).collect::<BTreeSet<_>>());
        let targets = free
            .union(&paid)
            .map(|&id| (id, vec![menace, single]))
            .collect::<BTreeMap<_, _>>();
        let setup = start.elapsed();
        for (first, local, later) in [(SeatId(2), &free, &paid), (SeatId(3), &paid, &free)] {
            let offer = Instant::now();
            let frame = BlockersDecision::new(
                0,
                first,
                vec![menace, single],
                targets.clone(),
                BTreeMap::from([(menace, 2)]),
            )
            .with_max_blockers(Some(3))
            .with_blocker_limits([(single, 1)].into())
            .with_block_requirements(&BTreeMap::new(), &BTreeMap::new(), [menace, single].into())
            .with_free_block_score(
                |id, _| free.contains(&id),
                |_| false,
                |_| false,
                false,
                later,
            );
            let offer = offer.elapsed();
            assert_eq!(frame.eligible_blockers().len(), per_seat);
            assert!(
                frame
                    .eligible_blockers()
                    .iter()
                    .all(|id| local.contains(id))
            );
            assert_eq!(
                frame.staged_plan().len(),
                if first == SeatId(2) { 3 } else { 0 }
            );
            assert!(
                frame
                    .staged_plan()
                    .iter()
                    .all(|row| local.contains(&row.blocker))
            );
            frame.validate(frame.staged_plan()).unwrap();
            let decisions = Instant::now();
            let mut accepted = BTreeSet::new();
            for a in 0..=3 {
                for b in 0..=2 {
                    let rows = local
                        .iter()
                        .rev()
                        .take(a + b)
                        .enumerate()
                        .map(|(i, &blocker)| BlockDeclaration {
                            blocker,
                            attacker: if i < a { menace } else { single },
                        })
                        .collect::<Vec<_>>();
                    if frame.validate(&rows).is_ok() {
                        accepted.insert((a, b));
                    }
                }
            }
            let elapsed = decisions.elapsed();
            // The free seat can meet both obligations alone, so the final
            // tally must be two on menace and one on the single target.
            // A later paid blocker may only complete a started group.
            let expected = if first == SeatId(2) {
                BTreeSet::from([(1, 1), (2, 1)])
            } else {
                BTreeSet::from([(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)])
            };
            assert_eq!(
                accepted, expected,
                "blockers per seat={per_seat} first={first:?}"
            );
            eprintln!(
                "blockers={} first={first:?} prefixes=12 legal={} setup={setup:?} offer={offer:?} decisions={elapsed:?}",
                2 * per_seat,
                accepted.len()
            );
        }
    }
}

impl TeamBlockScore {
    pub(super) fn can_complete(&self, selected: &[BlockDeclaration], required: usize) -> bool {
        if selected.is_empty() {
            return self.can_skip;
        }
        let (combined, fixed) = self.pinned(selected, |_| true, true);
        self.company.maximum(&combined, &fixed) >= required
    }

    fn pinned(
        &self,
        selected: &[BlockDeclaration],
        remaining: impl Fn(ObjectId) -> bool,
        paid: bool,
    ) -> (BlockersDecision, BTreeSet<ObjectId>) {
        // Lock the exact assignments, including voluntary payments. Only
        // groups explicitly started here may invite later paid helpers.
        let mut combined = self.later.clone();
        combined.blockers.retain(|&b| remaining(b));
        combined.restricted_targets.retain(|&b, _| remaining(b));
        let mut fixed = BTreeSet::new();
        let mut groups = BTreeMap::new();
        for row in selected {
            *groups.entry(row.attacker).or_insert(0usize) += 1;
            if fixed.insert(row.blocker) {
                combined.blockers.push(row.blocker);
                combined.restricted_targets.insert(row.blocker, vec![]);
            }
            combined
                .restricted_targets
                .entry(row.blocker)
                .or_default()
                .push(row.attacker);
        }
        for (attacker, count) in groups {
            if paid
                && let Some(helpers) = self.paid_helpers.get(&attacker)
                && count < combined.block_minimums[&attacker]
            {
                for &helper in helpers {
                    if !remaining(helper) {
                        continue;
                    }
                    let targets = combined.restricted_targets.entry(helper).or_default();
                    if targets.is_empty() {
                        combined.blockers.push(helper);
                    }
                    targets.push(attacker);
                }
            }
        }
        combined.blockers.sort_unstable();
        (combined, fixed)
    }
}

impl BlockersDecision {
    /// Find one declaration satisfying the original free score, every
    /// committed group and the costs of the same remaining blockers. None
    /// means no scoring constraint; a group-only flow is sufficient then.
    pub(crate) fn team_obligation_plan<E: From<CombatError>>(
        &self,
        selected: &[BlockDeclaration],
        remaining: impl Fn(ObjectId) -> bool,
        mut conflict: impl FnMut(&[BlockDeclaration]) -> Result<Option<BTreeSet<ObjectId>>, E>,
    ) -> Result<Option<Vec<BlockDeclaration>>, E> {
        let Some(team) = &self.team_score else {
            return Ok(None);
        };
        let solve = |domain: &Self, fixed: &BTreeSet<ObjectId>| {
            let result = team.company.solve(domain, fixed, true);
            (result.score >= self.block_requirement_score).then(|| {
                result
                    .rows
                    .into_iter()
                    .filter(|row| !fixed.contains(&row.blocker))
                    .collect::<Vec<_>>()
            })
        };
        // Voluntary payments must never displace a free completion.
        let (unpaid, fixed) = team.pinned(selected, &remaining, false);
        if let Some(rows) = solve(&unpaid, &fixed) {
            return Ok(Some(rows));
        }
        let (mut domain, _) = team.pinned(selected, remaining, true);
        // When a seat cannot cover its own prices, every payable alternative
        // omits at least one of that seat's links. Split only on those links.
        // Keep a single domain and backtrack the removed links in place.
        let mut branches = Vec::new();
        loop {
            if let Some(rows) = solve(&domain, &fixed) {
                let Some(blockers) = conflict(&rows)? else {
                    return Ok(Some(rows));
                };
                let mut edges = rows
                    .into_iter()
                    .filter(|r| blockers.contains(&r.blocker))
                    .collect::<Vec<_>>();
                edges.reverse();
                branches.push((None::<(BlockDeclaration, usize)>, edges));
            }
            loop {
                let Some((removed, edges)) = branches.last_mut() else {
                    return Err(CombatError::IllegalBlocker.into());
                };
                if let Some((row, index)) = removed.take() {
                    domain
                        .restricted_targets
                        .entry(row.blocker)
                        .or_default()
                        .insert(index, row.attacker);
                }
                if let Some(row) = edges.pop() {
                    let targets = domain.restricted_targets.entry(row.blocker).or_default();
                    let index = targets
                        .iter()
                        .position(|&id| id == row.attacker)
                        .ok_or(CombatError::IllegalBlockTarget)?;
                    targets.remove(index);
                    *removed = Some((row, index));
                    break;
                }
                branches.pop();
            }
        }
    }

    /// CR 509.1c and 805.10d. Compute the requirement score on the team's
    /// entire free domain before projecting the current player's choices.
    pub(crate) fn with_free_block_score(
        mut self,
        free: impl Fn(ObjectId, ObjectId) -> bool,
        cannot_block_alone: impl Fn(ObjectId) -> bool,
        only_alone: impl Fn(ObjectId) -> bool,
        teammate_blocking: bool,
        later: &BTreeSet<ObjectId>,
    ) -> Self {
        if self.block_requirement_score > 0 {
            let company = BlockerCompany {
                cannot_alone: self
                    .blockers
                    .iter()
                    .copied()
                    .filter(|&id| cannot_block_alone(id))
                    .collect(),
                only_alone: self
                    .blockers
                    .iter()
                    .copied()
                    .filter(|&id| only_alone(id))
                    .collect(),
                teammate_blocking,
            };
            let mut unpaid = self.clone();
            let mut paid_helpers: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
            unpaid.blockers.clear();
            unpaid.restricted_targets.clear();
            for &blocker in &self.blockers {
                let mut targets = Vec::new();
                for &attacker in self.legal_attackers(blocker) {
                    if free(blocker, attacker) {
                        targets.push(attacker);
                    } else if later.contains(&blocker)
                        && self.block_minimums.contains_key(&attacker)
                    {
                        paid_helpers.entry(attacker).or_default().push(blocker);
                    }
                }
                if !targets.is_empty() {
                    unpaid.blockers.push(blocker);
                    unpaid.restricted_targets.insert(blocker, targets);
                }
            }
            let solution = company.solve(&unpaid, &BTreeSet::new(), true);
            self.block_requirement_score = solution.score;
            // Never expose another head’s intended declaration. The witness
            // covers this seat only, including helpers that earn no points.
            self.staged_plan = solution
                .rows
                .into_iter()
                .filter(|row| !later.contains(&row.blocker))
                .collect();
            if self.block_requirement_score > 0 && !later.is_empty() {
                let all_required = self.all_scoring_blockers_required();
                unpaid.blockers.retain(|b| later.contains(b));
                unpaid.restricted_targets.retain(|b, _| later.contains(b));
                let can_skip =
                    company.maximum(&unpaid, &BTreeSet::new()) >= self.block_requirement_score;
                self.team_score = Some(Box::new(TeamBlockScore {
                    later: unpaid,
                    paid_helpers,
                    company,
                    can_skip,
                    all_required,
                }));
            }
        }
        if !later.is_empty() {
            // The teammate's share of a minimum is decided later. The final
            // combined validation still checks the full minimum.
            self.block_minimums.retain(|id, minimum| {
                let helpers = later
                    .iter()
                    .filter(|&b| {
                        self.restricted_targets
                            .get(b)
                            .unwrap_or(&self.attackers)
                            .contains(id)
                    })
                    .count();
                *minimum = minimum.saturating_sub(helpers);
                *minimum > 1
            });
            self.blockers.retain(|b| !later.contains(b));
            self.restricted_targets.retain(|b, _| !later.contains(b));
        }
        if !self.has_satisfiable_block_requirements() {
            self.staged_plan.clear();
        }
        // A collective obligation can have several equivalent free blocks.
        // Keep the legacy single-row hint and the complete plan on the
        // very same object, including when the AI submits the plan.
        if let [row] = self.staged_plan.as_slice()
            && self.mandatory_blockers().next().is_none()
            && (teammate_blocking || !cannot_block_alone(row.blocker))
            && free(row.blocker, row.attacker)
        {
            self.free_single_block = Some(*row);
        }
        self
    }

    fn all_scoring_blockers_required(&self) -> bool {
        self.block_requirement_score
            == self
                .blockers
                .iter()
                .map(|&id| self.unconstrained_score(id))
                .sum::<usize>()
    }

    /// Blockers that every maximum-scoring declaration must include when all qualify.
    pub fn mandatory_blockers(&self) -> impl Iterator<Item = ObjectId> + '_ {
        let all_required = self.team_score.as_ref().map_or_else(
            || self.all_scoring_blockers_required(),
            |team| team.all_required,
        );
        self.blockers
            .iter()
            .copied()
            .filter(move |&blocker| all_required && self.unconstrained_score(blocker) > 0)
    }

    /// Whether declining all blocks would lose a satisfiable requirement
    /// or leave a teammate's staged group incomplete.
    pub fn has_satisfiable_block_requirements(&self) -> bool {
        self.needs_companion
            || !self.staged_minimums.is_empty()
            || self.block_requirement_score > 0
                && self.team_score.as_ref().is_none_or(|team| !team.can_skip)
    }

    pub(super) fn block_requirement(&self, blocker: ObjectId) -> usize {
        self.block_requirements.get(&blocker).copied().unwrap_or(0)
    }

    pub(super) fn blocked_attacker_requirement(&self, attacker: ObjectId) -> usize {
        self.blocked_attacker_requirements
            .get(&attacker)
            .copied()
            .unwrap_or(0)
    }

    pub(super) fn must_block_pair(&self, blocker: ObjectId, attacker: ObjectId) -> usize {
        self.must_block_pairs
            .get(&(blocker, attacker))
            .copied()
            .unwrap_or(0)
    }

    fn unconstrained_score(&self, blocker: ObjectId) -> usize {
        self.scoring_targets(blocker).0
    }

    fn scoring_targets(&self, blocker: ObjectId) -> (usize, Vec<(usize, ObjectId)>) {
        let mut scores = self
            .legal_attackers(blocker)
            .iter()
            .map(|&attacker| {
                (
                    self.blocked_attacker_requirement(attacker)
                        + self.must_block_pair(blocker, attacker)
                        + usize::from(self.require_at_least_one_block.contains(&attacker))
                        + usize::from(self.require_min_blockers.contains_key(&attacker))
                        + self
                            .require_at_least_one_filtered_block
                            .iter()
                            .filter(|(att, set)| *att == attacker && set.contains(&blocker))
                            .count(),
                    attacker,
                )
            })
            .collect::<Vec<_>>();
        scores.sort_by_key(|&(points, _)| std::cmp::Reverse(points));
        scores.truncate(self.maximum_blocks(blocker));
        (
            self.block_requirement(blocker)
                + scores.iter().map(|(points, _)| points).sum::<usize>(),
            scores,
        )
    }

    pub(super) fn maximum_block_requirement_score(&self) -> usize {
        self.solve_group(false, &BTreeSet::new(), false).score
    }

    fn solve_group(
        &self,
        pair_required: bool,
        fixed: &BTreeSet<ObjectId>,
        record: bool,
    ) -> BlockSolution {
        if self.block_requirements.is_empty()
            && self.blocked_attacker_requirements.is_empty()
            && self.must_block_pairs.is_empty()
            && self.require_at_least_one_block.is_empty()
            && self.require_min_blockers.is_empty()
            && self.require_at_least_one_filtered_block.is_empty()
        {
            return BlockSolution::default();
        }
        let limit = self
            .max_blockers
            .unwrap_or(self.blockers.len())
            .min(if self.single_blocker {
                1
            } else {
                self.blockers.len()
            });
        let mut upper_scores = self
            .blockers
            .iter()
            .map(|&blocker| (self.unconstrained_score(blocker), blocker))
            .collect::<Vec<_>>();
        upper_scores.sort_by_key(|&(points, _)| std::cmp::Reverse(points));
        upper_scores.truncate(limit);
        let upper_bound = upper_scores.iter().map(|(points, _)| points).sum::<usize>();
        if (fixed.is_empty()
            && !pair_required
            && self.staged_minimums.is_empty()
            && self.block_minimums.is_empty()
            && self.blocker_limits.is_empty()
            && self.require_at_least_one_block.is_empty()
            && self.require_min_blockers.is_empty()
            && self.require_at_least_one_filtered_block.is_empty())
            || upper_bound == 0
        {
            let mut rows = Vec::new();
            if record {
                for (score, blocker) in upper_scores {
                    if score == 0 {
                        break;
                    }
                    for (i, (points, attacker)) in
                        self.scoring_targets(blocker).1.into_iter().enumerate()
                    {
                        // A general obligation needs one link, even if that
                        // particular attacker is not worth any extra points.
                        if i > 0 && points == 0 {
                            break;
                        }
                        rows.push(BlockDeclaration { blocker, attacker });
                    }
                }
            }
            return BlockSolution {
                score: upper_bound,
                rows,
            };
        }
        let mut group_minimums = self.block_minimums.clone();
        for &attacker in self
            .require_at_least_one_block
            .iter()
            .chain(self.require_min_blockers.keys())
            .chain(&self.staged_minimums)
        {
            group_minimums.entry(attacker).or_insert(1);
        }
        // Saturated minimum counts can hide a second blocker. Track each
        // capped attacker and reject collisions before merging the state.
        for &attacker in self.blocker_limits.keys() {
            group_minimums.entry(attacker).or_insert(1);
        }
        let constrained: BTreeMap<_, _> = group_minimums
            .keys()
            .enumerate()
            .map(|(index, attacker)| (*attacker, index))
            .collect();
        let capped = self
            .blocker_limits
            .iter()
            .map(|(a, &cap)| (constrained[a], cap))
            .collect::<Vec<_>>();
        let min_req_groups = self
            .require_min_blockers
            .iter()
            .map(|(a, &needed)| (constrained[a], needed))
            .collect::<Vec<_>>();
        let filtered_base = group_minimums.len();
        let mut minimums = group_minimums.values().copied().collect::<Vec<_>>();
        let mut required = group_minimums
            .keys()
            .map(|id| self.require_at_least_one_block.contains(id))
            .collect::<Vec<_>>();
        for _ in &self.require_at_least_one_filtered_block {
            minimums.push(1);
            required.push(true);
        }
        // Keep the exact number of links until the upper bound, even if
        // the minimum has already been fulfilled.
        let mut saturation = minimums.clone();
        for &(group, needed) in &min_req_groups {
            saturation[group] = saturation[group].max(needed);
        }
        for &(group, cap) in &capped {
            saturation[group] = saturation[group].max(cap);
        }
        let required_score = |counts: &[usize]| {
            counts
                .iter()
                .zip(&required)
                .filter(|(count, required)| **count > 0 && **required)
                .count()
                + min_req_groups
                    .iter()
                    .filter(|&&(group, needed)| counts[group] >= needed)
                    .count()
        };
        let complete = |counts: &[usize], used: usize| {
            complete_groups(counts, &minimums)
                && self
                    .staged_minimums
                    .iter()
                    .all(|attacker| counts[constrained[attacker]] > 0)
                && (!pair_required || used >= 2)
        };
        let mut states =
            BTreeMap::from([((vec![0; minimums.len()], 0usize), BlockSolution::default())]);
        for &blocker in &self.blockers {
            let mut assignments =
                BTreeMap::from([((vec![0; minimums.len()], 0), BlockSolution::default())]);
            for &attacker in self.legal_attackers(blocker) {
                let group = constrained.get(&attacker).copied();
                let filtered_groups: Vec<usize> = self
                    .require_at_least_one_filtered_block
                    .iter()
                    .enumerate()
                    .filter_map(|(i, (att, set))| {
                        (*att == attacker && set.contains(&blocker)).then_some(filtered_base + i)
                    })
                    .collect();
                let score = self.blocked_attacker_requirement(attacker)
                    + self.must_block_pair(blocker, attacker);
                if group.is_none()
                    && filtered_groups.is_empty()
                    && score == 0
                    && self.block_requirement(blocker) == 0
                    && !pair_required
                    && !fixed.contains(&blocker)
                {
                    continue;
                }
                let previous_assignments = if fixed.contains(&blocker) {
                    std::mem::take(&mut assignments)
                } else {
                    assignments.clone()
                };
                for ((mut counts, assigned), previous) in previous_assignments {
                    if assigned == self.maximum_blocks(blocker) {
                        continue;
                    }
                    if let Some(group) = group {
                        add_block(&mut counts, &saturation, group);
                    }
                    for &fg in &filtered_groups {
                        add_block(&mut counts, &saturation, fg);
                    }
                    let generic_requirement = if assigned == 0 {
                        self.block_requirement(blocker)
                    } else {
                        0
                    };
                    store_score(
                        &mut assignments,
                        (counts, assigned + 1),
                        previous.score + score + generic_requirement,
                        || {
                            let mut rows = previous.rows;
                            if record {
                                rows.push(BlockDeclaration { blocker, attacker });
                            }
                            rows
                        },
                    );
                }
            }
            let mut next = BTreeMap::new();
            for ((existing, used), previous) in states {
                for ((counts, assigned), score) in &assignments {
                    let total = used + usize::from(*assigned != 0);
                    if total > limit || capped.iter().any(|&(i, cap)| counts[i] + existing[i] > cap)
                    {
                        continue;
                    }
                    let combined: Vec<_> = existing
                        .iter()
                        .zip(counts)
                        .zip(&saturation)
                        .map(|((&left, &right), &bound)| (left + right).min(bound))
                        .collect();
                    let tracked = if limit < self.blockers.len() {
                        total
                    } else if pair_required {
                        total.min(2)
                    } else {
                        0
                    };
                    store_score(
                        &mut next,
                        (combined, tracked),
                        previous.score + score.score,
                        || {
                            let mut rows = previous.rows.clone();
                            rows.extend_from_slice(&score.rows);
                            rows
                        },
                    );
                }
            }
            if fixed.is_empty()
                && let Some((_, solution)) = next.iter().find(|((counts, used), solution)| {
                    solution.score + required_score(counts) == upper_bound
                        && complete(counts, *used)
                })
            {
                return BlockSolution {
                    score: upper_bound,
                    rows: solution.rows.clone(),
                };
            }
            states = next;
        }
        states
            .into_iter()
            .filter_map(|((counts, used), mut solution)| {
                if !complete(&counts, used) {
                    return None;
                }
                solution.score += required_score(&counts);
                Some(solution)
            })
            .max_by_key(|solution| solution.score)
            .unwrap_or_default()
    }
}

fn add_block(counts: &mut [usize], minimums: &[usize], target: usize) {
    if let Some(count) = counts.get_mut(target) {
        *count = (*count + 1).min(minimums[target]);
    }
}

fn store_score<K: Ord>(
    states: &mut BTreeMap<K, BlockSolution>,
    counts: K,
    score: usize,
    rows: impl FnOnce() -> Vec<BlockDeclaration>,
) {
    use std::collections::btree_map::Entry;
    match states.entry(counts) {
        Entry::Occupied(mut slot) if score > slot.get().score => {
            slot.insert(BlockSolution {
                score,
                rows: rows(),
            });
        }
        Entry::Vacant(slot) => {
            slot.insert(BlockSolution {
                score,
                rows: rows(),
            });
        }
        _ => {}
    }
}

fn complete_groups(counts: &[usize], minimums: &[usize]) -> bool {
    counts
        .iter()
        .zip(minimums)
        .all(|(&count, &minimum)| count == 0 || count >= minimum)
}

#[test]
fn collective_block_witness_uses_the_same_public_identity_for_equivalent_blockers() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    let mut board = GameObjects::new(0);
    let mut spawn = |controller| {
        let card = CardId(board.revision() + 1);
        board = board
            .seed_card(
                board.revision(),
                card,
                controller,
                ObjectDestination::Battlefield { controller },
            )
            .unwrap()
            .next;
        board.current_identity(card).unwrap()
    };
    let attacker = spawn(SeatId(0));
    let [paid, first, second] = [0; 3].map(|_| spawn(SeatId(1)));
    let frame = BlockersDecision::new(
        0,
        SeatId(1),
        vec![attacker],
        [paid, first, second]
            .map(|blocker| (blocker, vec![attacker]))
            .into(),
        BTreeMap::new(),
    )
    .with_block_requirements(&BTreeMap::new(), &BTreeMap::new(), [attacker].into())
    .with_free_block_score(
        |blocker, _| blocker != paid,
        |_| false,
        |_| false,
        false,
        &BTreeSet::new(),
    );
    let hint = frame.free_single_block().expect("one free assignment");
    assert_eq!(frame.staged_plan(), &[hint]);
    assert_ne!(hint.blocker, paid);
    for blocker in [first, second] {
        frame
            .validate(&[BlockDeclaration { blocker, attacker }])
            .unwrap();
    }
}

#[test]
fn team_completion_cannot_spend_the_blocker_needed_for_another_obligation() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    let mut board = GameObjects::new(0);
    let mut spawn = |controller| {
        let card = CardId(board.revision() + 1);
        board = board
            .seed_card(
                board.revision(),
                card,
                controller,
                ObjectDestination::Battlefield { controller },
            )
            .unwrap()
            .next;
        board.current_identity(card).unwrap()
    };
    let [menace, required] = [0; 2].map(|_| spawn(SeatId(0)));
    let first = spawn(SeatId(1));
    let [free, paid, alternative] = [0; 3].map(|_| spawn(SeatId(2)));
    for spare in [false, true] {
        let later = if spare {
            vec![free, paid, alternative]
        } else {
            vec![free, paid]
        };
        let choices = std::iter::once(first)
            .chain(later.iter().copied())
            .map(|blocker| (blocker, vec![menace, required]))
            .collect();
        let frame = BlockersDecision::new(
            0,
            SeatId(1),
            vec![menace, required],
            choices,
            [(menace, 2)].into(),
        )
        .with_block_requirements(&BTreeMap::new(), &BTreeMap::new(), [required].into())
        .with_free_block_score(
            |blocker, _| blocker == first || blocker == free,
            |_| false,
            |_| false,
            false,
            &later.iter().copied().collect(),
        );
        let selected = [BlockDeclaration {
            blocker: first,
            attacker: menace,
        }];
        frame.validate(&selected).unwrap();
        // The first paid helper requires tapping the only free blocker.
        // A different taxed helper can pay with a separate permanent.
        let attempt = frame.team_obligation_plan(
            &selected,
            |b| later.contains(&b),
            |rows| {
                Ok::<_, CombatError>(
                    (rows.iter().any(|r| r.blocker == free)
                        && rows.iter().any(|r| r.blocker == paid))
                    .then(|| [free, paid].into()),
                )
            },
        );
        if spare {
            let result = attempt.unwrap().unwrap();
            assert_eq!(result.len(), 2);
            assert!(result.contains(&BlockDeclaration {
                blocker: free,
                attacker: required
            }));
            assert!(result.contains(&BlockDeclaration {
                blocker: alternative,
                attacker: menace
            }));
        } else {
            assert!(attempt.is_err());
        }
        let wrong = [
            selected[0],
            BlockDeclaration {
                blocker: free,
                attacker: menace,
            },
        ];
        assert!(
            frame
                .team_obligation_plan(&wrong, |_| false, |_| Ok::<_, CombatError>(None))
                .is_err()
        );
    }
}

#[test]
fn must_be_blocked_by_two_or_more_requirement_permits_voluntary_single_block_and_forces_2hg_pair() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    let mut board = GameObjects::new(0);
    let mut spawn = |controller| {
        let card = CardId(board.revision() + 1);
        board = board
            .seed_card(
                board.revision(),
                card,
                controller,
                ObjectDestination::Battlefield { controller },
            )
            .unwrap()
            .next;
        board.current_identity(card).unwrap()
    };
    let attacker = spawn(SeatId(0));
    let b1 = spawn(SeatId(1));
    let b2 = spawn(SeatId(1));

    // Solo defender: 1 free blocker (b1) + 1 paid blocker (b2).
    // CR 509.1c: MustBeBlockedByTwoOrMore is a requirement (not a Menace restriction),
    // so the defender cannot satisfy it for free (score 0), may decline ([]), AND may
    // voluntarily block with only the single free blocker b1.
    let solo = BlockersDecision::new(
        0,
        SeatId(1),
        vec![attacker],
        [(b1, vec![attacker]), (b2, vec![attacker])].into(),
        BTreeMap::new(),
    )
    .with_require_min_blockers([(attacker, 2)].into())
    .with_free_block_score(
        |blocker, _| blocker == b1,
        |_| false,
        |_| false,
        false,
        &BTreeSet::new(),
    );
    assert!(!solo.has_satisfiable_block_requirements());
    solo.validate(&[]).unwrap();
    solo.validate(&[BlockDeclaration {
        blocker: b1,
        attacker,
    }])
    .unwrap();

    // 2HG defending team: P2 has 1 free blocker (p2_b), P3 has 1 free blocker (p3_b).
    // P2 must block (cannot skip because P3 alone only has 1 blocker); once P2 stages
    // 1 blocker, P3 receives needed = 1 and must complete the 2-blocker requirement.
    let p2_b = spawn(SeatId(2));
    let p3_b = spawn(SeatId(3));
    let p2_frame = BlockersDecision::new(
        0,
        SeatId(2),
        vec![attacker],
        [(p2_b, vec![attacker]), (p3_b, vec![attacker])].into(),
        BTreeMap::new(),
    )
    .with_require_min_blockers([(attacker, 2)].into())
    .with_free_block_score(
        |_, _| true,
        |_| false,
        |_| false,
        false,
        &BTreeSet::from([p3_b]),
    );
    assert!(p2_frame.has_satisfiable_block_requirements());
    assert!(p2_frame.validate(&[]).is_err());
    p2_frame
        .validate(&[BlockDeclaration {
            blocker: p2_b,
            attacker,
        }])
        .unwrap();

    let p3_frame = BlockersDecision::new(
        0,
        SeatId(3),
        vec![attacker],
        [(p3_b, vec![attacker])].into(),
        BTreeMap::new(),
    )
    .with_require_min_blockers([(attacker, 1)].into())
    .with_free_block_score(|_, _| true, |_| false, |_| false, true, &BTreeSet::new());
    assert!(p3_frame.has_satisfiable_block_requirements());
    assert!(p3_frame.validate(&[]).is_err());
    p3_frame
        .validate(&[BlockDeclaration {
            blocker: p3_b,
            attacker,
        }])
        .unwrap();
}
