//! Maximize attack requirements when several defenders permit only one attacker.
use super::*;
use crate::targets::TargetRef;

impl AttackersDecision {
    /// If every candidate draws an undeclared helper from the same pool,
    /// each attack consumes two different creatures in that pool. An
    /// interchangeable batch needs one capacity, not a branch per token.
    pub(super) fn shared_helper_limit(
        &self,
        attackers: impl IntoIterator<Item = ObjectId>,
    ) -> Option<usize> {
        let mut pool = None;
        for id in attackers {
            let candidates = self.attack_resources.get(&id)?;
            if candidates.is_empty() || candidates.iter().any(|slot| !slot.must_stay_back) {
                return None;
            }
            let current = candidates
                .iter()
                .map(|c| c.object)
                .chain([id])
                .collect::<BTreeSet<_>>();
            if let Some(expected) = &pool {
                if *expected != current {
                    return None;
                }
            } else {
                pool = Some(current);
            }
        }
        pool.map(|ids| ids.len() / 2)
    }

    /// CR 508.1d. Compare a legal declaration to the best declaration that
    /// would not require the player to pay. One attack can satisfy both a
    /// creature requirement and a requirement to attack a particular player.
    pub(crate) fn validate_attack_requirements(
        &self,
        selected: &[AttackDeclaration],
        owner: impl Fn(TargetRef) -> Option<SeatId>,
        restrictions: impl Fn(ObjectId) -> (bool, bool),
    ) -> Result<(), CombatError> {
        let (earned, best) = self.attack_scores(selected, owner, restrictions, usize::MAX);
        if earned < best {
            Err(CombatError::IllegalAttacker)
        } else {
            Ok(())
        }
    }

    /// Verify a partial team declaration can still reach the same maximum.
    /// Earlier choices must stay fixed, including each voluntary payment.
    pub(crate) fn validate_attack_prefix(
        &self,
        selected: &[AttackDeclaration],
        later: impl Fn(ObjectId) -> bool,
        owner: impl Fn(TargetRef) -> Option<SeatId> + Copy,
        restrictions: impl Fn(ObjectId) -> (bool, bool) + Copy,
    ) -> Result<(), CombatError> {
        self.attack_completion(selected, later, owner, restrictions, false)
            .map(|_| ())
    }

    /// Pin already declared attacks. A requested witness prefers an unpaid
    /// continuation before considering voluntary payments by later seats.
    pub(crate) fn attack_completion(
        &self,
        selected: &[AttackDeclaration],
        later: impl Fn(ObjectId) -> bool,
        owner: impl Fn(TargetRef) -> Option<SeatId> + Copy,
        restrictions: impl Fn(ObjectId) -> (bool, bool) + Copy,
        record: bool,
    ) -> Result<Vec<(ObjectId, TargetRef)>, CombatError> {
        let (_, best) = self.attack_scores(&[], owner, restrictions, usize::MAX);
        // A voluntary partial declaration must still have a legal
        // completion even if no attacker earns a requirement reward.
        if best == 0 && selected.is_empty() {
            return Ok(Vec::new());
        }
        // A bonus above the total attainable score pins each selected edge
        // in the same capacity problem. Omitted earlier rows stay absent.
        let bonus = 1
            + self.must_attack_with_at_least_one.len()
            + self
                .scores_with_caps
                .values()
                .map(|options| options.iter().map(|(_, points)| *points).max().unwrap_or(0))
                .sum::<usize>();
        let mut completion = self.clone();
        // The obligation floor only counts free attacks. A later teammate
        // can still volunteer a paid attack to meet that floor, just as the
        // final declaration may. The payment step still enforces the cost.
        completion.free_attacks = self
            .scores_with_caps
            .iter()
            .filter(|(id, _)| later(**id))
            .flat_map(|(&id, options)| options.iter().map(move |&(target, _)| (id, target)))
            .collect();
        for attack in selected {
            let target = attack
                .defending_planeswalker
                .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
            completion.free_attacks.insert((attack.attacker, target));
            let Some((_, score)) = completion
                .scores_with_caps
                .get_mut(&attack.attacker)
                .and_then(|edges| edges.iter_mut().find(|(t, _)| *t == target))
            else {
                return Err(CombatError::IllegalAttacker);
            };
            *score += bonus;
        }
        let needed = best + bonus * selected.len();
        if record {
            let all = std::mem::take(&mut completion.free_attacks);
            completion.free_attacks = all
                .iter()
                .copied()
                .filter(|&(id, target)| !later(id) || self.free_attacks.contains(&(id, target)))
                .collect();
            let (_, free) = completion.solve_attack_scores(&[], owner, restrictions, needed, true);
            if free.score >= needed {
                return Ok(free.rows);
            }
            completion.free_attacks = all;
        }
        let (_, available) =
            completion.solve_attack_scores(&[], owner, restrictions, needed, record);
        if available.score < needed {
            Err(CombatError::IllegalAttacker)
        } else {
            Ok(available.rows)
        }
    }

    fn attack_scores(
        &self,
        selected: &[AttackDeclaration],
        owner: impl Fn(TargetRef) -> Option<SeatId>,
        restrictions: impl Fn(ObjectId) -> (bool, bool),
        sufficient: usize,
    ) -> (usize, usize) {
        let (earned, best) =
            self.solve_attack_scores(selected, owner, restrictions, sufficient, false);
        (earned, best.score)
    }

    fn solve_attack_scores(
        &self,
        selected: &[AttackDeclaration],
        owner: impl Fn(TargetRef) -> Option<SeatId>,
        restrictions: impl Fn(ObjectId) -> (bool, bool),
        sufficient: usize,
        record: bool,
    ) -> (usize, AttackSolution) {
        let controller = |id| {
            self.team_controllers
                .get(&id)
                .copied()
                .unwrap_or(self.attacking_player())
        };
        let mut bonuses = BTreeMap::new();
        for &required in &self.must_attack_with_at_least_one {
            *bonuses.entry(required).or_insert(0usize) += 1;
        }
        let bonus = |key| bonuses.get(&key).copied().unwrap_or(0);
        let mut earned = 0;
        let mut covered = BTreeSet::new();
        for attack in selected {
            let actor = controller(attack.attacker);
            let target = attack
                .defending_planeswalker
                .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
            if covered.insert((actor, None)) {
                earned += bonus((actor, None));
            }
            if let Some(seat) = owner(target)
                && covered.insert((actor, Some(seat)))
            {
                earned += bonus((actor, Some(seat)));
            }
            if let Some(options) = self.scores_with_caps.get(&attack.attacker)
                && let Some((_, score)) = options.iter().find(|(t, _)| *t == target)
            {
                earned += score;
            }
        }
        let limit = if self.single_attacker {
            1
        } else {
            self.max_attackers.unwrap_or(self.scores_with_caps.len())
        };
        let team = !self.team_controllers.is_empty();
        let parity = |actor| {
            if actor == self.attacking_player() {
                self.forbid_attacker_count_parity
            } else {
                self.team_parity.get(&actor).copied()
            }
        };
        let mut best = AttackSolution::default();
        // Identical free choices (e.g. a large token batch) are one row with
        // a capacity. A creature which can only attack alone never enters
        // the multi-attacker problem, and vice versa for the solitary case.
        let mut by_seat = BTreeMap::<_, BTreeSet<_>>::new();
        if !self.attack_resources.is_empty() {
            for &(id, _) in &self.free_attacks {
                by_seat.entry(controller(id)).or_default().insert(id);
            }
        }
        // A single unit of flow can reserve only one payment. If there
        // are additional slots or destination-specific filters, validate
        // the resulting assignments against the full price as well.
        let mut joint = BTreeSet::new();
        let mut unpaired = BTreeSet::new();
        for (&(id, target), slots) in &self.attack_slots {
            if !self.free_attacks.contains(&(id, target)) {
                continue;
            }
            let Some(first) = slots.first() else { continue };
            let varies = self.attack_resources.get(&id) != Some(&first.candidates);
            if varies || slots.len() > 1 || first.count > 1 {
                joint.insert(controller(id));
            }
            if varies
                || first.count > 1
                || slots
                    .iter()
                    .skip(1)
                    .any(|s| s.candidates.iter().any(|c| c.tap))
            {
                unpaired.insert(controller(id));
            }
        }
        let paired = by_seat
            .into_iter()
            .filter(|(seat, _)| !unpaired.contains(seat))
            .filter_map(|(seat, ids)| self.shared_helper_limit(ids).map(|limit| (seat, limit)))
            .collect::<BTreeMap<_, _>>();
        let helpers = self
            .attack_slots
            .values()
            .flatten()
            .flat_map(|s| &s.candidates)
            .filter(|slot| slot.must_stay_back)
            .map(|slot| slot.object)
            .collect::<BTreeSet<_>>();
        let mut rows = BTreeMap::new();
        let mut targets = BTreeSet::new();
        let capacity = |target| {
            let cap = self
                .defender_target_caps
                .get(&target)
                .copied()
                .unwrap_or(limit);
            if matches!(target,TargetRef::Player(p) if self.capped_defenders.contains(&p)) {
                cap.min(1)
            } else {
                cap
            }
        };
        for (&id, options) in &self.scores_with_caps {
            let actor = controller(id);
            let (needs_partner, only_alone) = restrictions(id);
            let mut row = Vec::new();
            for &(target, score) in options {
                if !self.free_attacks.contains(&(id, target)) || capacity(target) == 0 {
                    continue;
                }
                if !needs_partner && parity(actor) != Some(true) {
                    let specific = owner(target).map_or(0, |s| bonus((actor, Some(s))));
                    let points = score + specific + bonus((actor, None));
                    if points > best.score {
                        best.score = points;
                        if record {
                            best.rows = vec![(id, target)];
                        }
                    }
                }
                if !only_alone && limit >= 2 {
                    targets.insert((actor, target));
                    let slots = self
                        .attack_slots
                        .get(&(id, target))
                        .filter(|_| joint.contains(&actor))
                        .map_or(&[][..], |slots| {
                            // A uniform helper pool already has an exact
                            // paired capacity. Only removals remain.
                            &slots[usize::from(paired.contains_key(&actor))..]
                        });
                    row.push((target, score, slots));
                }
            }
            if !row.is_empty() {
                rows.entry((
                    actor,
                    if paired.contains_key(&actor) {
                        None
                    } else {
                        self.attack_resources.get(&id)
                    },
                    (helpers.contains(&id) && !paired.contains_key(&actor)).then_some(id),
                    row,
                ))
                .or_insert_with(Vec::new)
                .push(id);
            }
        }
        if !rows.is_empty() && best.score < sufficient {
            let mut flow = AttackFlow::default();
            let source = flow.node();
            let sink = flow.node();
            // Each attack crosses its controller's gate once. The first
            // attack from each player earns that player's general reward.
            let mut actors = BTreeMap::new();
            let mut rules = Vec::new();
            let mut destinations = BTreeMap::new();
            let mut shared = BTreeMap::new();
            let mut gates = BTreeMap::new();
            let mut rewards = BTreeMap::<_, Vec<_>>::new();
            for (actor, target) in targets {
                actors.entry(actor).or_insert_with(|| {
                    let node = flow.node();
                    let start = if team && let Some(odd) = parity(actor) {
                        let gate = flow.node();
                        let max = rows
                            .iter()
                            .filter(|((seat, _, _, _), _)| *seat == actor)
                            .map(|(_, ids)| ids.len())
                            .sum::<usize>()
                            .min(limit);
                        rules.push(FlowRule::Count { gate, odd, max });
                        gate
                    } else {
                        source
                    };
                    let start = if let Some(&count) = paired.get(&actor) {
                        let gate = flow.node();
                        flow.edge(start, gate, count, 0);
                        gate
                    } else {
                        start
                    };
                    flow.edge(start, node, 1, bonus((actor, None)));
                    flow.edge(start, node, limit, 0);
                    node
                });
                let specific = owner(target).map_or(0, |s| bonus((actor, Some(s))));
                // Keep a single capacity edge for a destination contested
                // across the team. Uncapped targets with the same owner can
                // share a reward gate, including that seat's planeswalkers.
                let capped = !self.team_controllers.is_empty() && capacity(target) < limit;
                let end = if capped {
                    *shared.entry(target).or_insert_with(|| {
                        let node = flow.node();
                        flow.edge(node, sink, capacity(target), 0);
                        node
                    })
                } else {
                    sink
                };
                let end = if specific > 0 {
                    let key = (actor, owner(target));
                    *gates.entry((key, end)).or_insert_with(|| {
                        let node = flow.node();
                        flow.edge(node, end, limit, 0);
                        rewards.entry(key).or_default().push((node, end, specific));
                        node
                    })
                } else {
                    end
                };
                let node = flow.node();
                flow.edge(node, end, capacity(target), 0);
                destinations.insert((actor, target), node);
            }
            let mut resources = BTreeMap::new();
            let mut helping = BTreeMap::new();
            let mut attacking = BTreeMap::new();
            let mut prices = BTreeMap::<_, Vec<_>>::new();
            let mut tracked = Vec::new();
            for ((actor, payment, identity, row), ids) in rows {
                let count = ids.len();
                let node = flow.node();
                if let Some(id) = identity {
                    attacking.insert(id, node);
                }
                if let Some(candidates) = payment {
                    // Each simultaneous payment must use a different object
                    // within a payment channel. Preserve capacity even when
                    // many creatures share the same filter and destinations.
                    let input = flow.node();
                    for candidate in candidates {
                        let resource = *resources
                            .entry((actor, candidate.tap, candidate.object))
                            .or_insert_with(|| {
                                let resource = flow.node();
                                flow.edge(actors[&actor], resource, 1, 0);
                                resource
                            });
                        let start = if candidate.must_stay_back {
                            *helping.entry(candidate.object).or_insert_with(|| {
                                let helper = flow.node();
                                flow.edge(resource, helper, 1, 0);
                                helper
                            })
                        } else {
                            resource
                        };
                        flow.edge(start, input, 1, 0);
                    }
                    flow.edge(input, node, count, 0);
                } else {
                    flow.edge(actors[&actor], node, count, 0);
                }
                if record {
                    tracked.push(AssignmentRow {
                        node,
                        ids,
                        first_edge: flow.0[node].len(),
                        destinations: row.iter().map(|&(target, _, _)| target).collect(),
                    });
                }
                for (target, points, slots) in row {
                    if joint.contains(&actor) && (!slots.is_empty() || identity.is_some()) {
                        prices.entry(actor).or_default().push(PricedEdge {
                            from: node,
                            edge: flow.0[node].len(),
                            identity,
                            slots,
                        });
                    }
                    flow.edge(node, destinations[&(actor, target)], count, points);
                }
            }
            for (id, helper) in helping {
                if let Some(&attacker) = attacking.get(&id) {
                    rules.push(FlowRule::Exclusive([helper, attacker]));
                }
            }
            for group in rewards.into_values() {
                if let &[(from, to, points)] = group.as_slice() {
                    flow.edge(from, to, 1, points);
                } else {
                    rules.push(FlowRule::Reward(group));
                }
            }
            let problem = GroupProblem {
                tracked,
                prices: prices.into_values().collect(),
                sufficient,
                source,
                sink,
                limit,
                forbidden: if team {
                    None
                } else {
                    self.forbid_attacker_count_parity
                },
                pin: 1
                    + self.must_attack_with_at_least_one.len()
                    + self
                        .scores_with_caps
                        .values()
                        .map(|options| options.iter().map(|(_, score)| *score).max().unwrap_or(0))
                        .sum::<usize>(),
            };
            flow.optimize(&problem, &mut rules, 0, &mut best);
        }
        (earned, best)
    }

    pub(crate) fn validate_defender_caps(
        &self,
        selected: &[AttackDeclaration],
    ) -> Result<(), CombatError> {
        if self.max_attackers.is_some_and(|max| selected.len() > max) {
            return Err(CombatError::IllegalAttacker);
        }
        if !self.defender_target_caps.is_empty() {
            let mut per_target: BTreeMap<TargetRef, usize> = BTreeMap::new();
            for attack in selected {
                let target = attack
                    .defending_planeswalker
                    .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
                let count = per_target.entry(target).or_insert(0);
                *count += 1;
                if self
                    .defender_target_caps
                    .get(&target)
                    .is_some_and(|&cap| *count > cap)
                {
                    return Err(CombatError::IllegalDefender);
                }
            }
        }
        let mut occupied = BTreeSet::new();
        for attack in selected {
            if attack.defending_planeswalker.is_none()
                && self.capped_defenders.contains(&attack.defender)
                && !occupied.insert(attack.defender)
            {
                return Err(CombatError::IllegalDefender);
            }
        }
        Ok(())
    }
}

/// A unit of flow assigns one creature to one destination. The first
/// attack at an eligible seat or its planeswalkers earns the seat bonus.
#[derive(Clone, Default)]
struct AttackFlow(Vec<Vec<Edge>>);

#[derive(Clone)]
struct Edge {
    forward: bool,
    to: usize,
    reverse: usize,
    remaining: usize,
    points: i128,
}

struct PricedEdge<'a> {
    from: usize,
    edge: usize,
    identity: Option<ObjectId>,
    slots: &'a [CombatObjectSlot],
}

#[derive(Default)]
struct AttackSolution {
    score: usize,
    rows: Vec<(ObjectId, TargetRef)>,
}

/// The flow coalesces interchangeable attackers. Recover their identities
/// from the final edge counts after any augmenting-path reassignments.
struct AssignmentRow {
    ids: Vec<ObjectId>,
    node: usize,
    first_edge: usize,
    destinations: Vec<TargetRef>,
}

struct GroupProblem<'a> {
    tracked: Vec<AssignmentRow>,
    prices: Vec<Vec<PricedEdge<'a>>>,
    sufficient: usize,
    source: usize,
    sink: usize,
    limit: usize,
    forbidden: Option<bool>,
    pin: usize,
}

enum Conflict {
    Rule(usize),
    Payment(Vec<(usize, usize, usize)>),
}

enum FlowRule {
    Exclusive([usize; 2]),
    Count { gate: usize, odd: bool, max: usize },
    Reward(Vec<(usize, usize, usize)>),
}

impl AttackFlow {
    fn node(&mut self) -> usize {
        self.0.push(Vec::new());
        self.0.len() - 1
    }

    fn edge(&mut self, from: usize, to: usize, remaining: usize, score: usize) {
        let reverse = self.0[to].len();
        let forward = self.0[from].len();
        let points = score as i128;
        self.0[from].push(Edge {
            forward: true,
            to,
            reverse,
            remaining,
            points,
        });
        self.0[to].push(Edge {
            forward: false,
            to: from,
            reverse: forward,
            remaining: 0,
            points: -points,
        });
    }

    // Solve the relaxation first. Count each unresolved reward once in
    // the upper bound. An optimum already using each reward and meeting
    // each seat's count restriction needs no branching. Otherwise split
    // only the violated rule, never the product of all attacker choices.
    fn optimize(
        &self,
        problem: &GroupProblem<'_>,
        rules: &mut Vec<FlowRule>,
        pinned: usize,
        best: &mut AttackSolution,
    ) {
        let mut relaxed = self.clone();
        let mut unassigned = 0;
        for rule in rules.iter() {
            match rule {
                FlowRule::Count { gate, max, .. } => relaxed.edge(problem.source, *gate, *max, 0),
                FlowRule::Reward(options) => unassigned += options[0].2,
                FlowRule::Exclusive(_) => {}
            }
        }
        let Some((solution, conflict)) = relaxed.best_group(problem, rules) else {
            return;
        };
        let Some(points) = solution.score.checked_sub(pinned) else {
            return;
        };
        let upper = points + unassigned;
        if upper <= best.score {
            return;
        }
        let index = match conflict {
            None => {
                *best = AttackSolution {
                    score: upper,
                    rows: solution.rows,
                };
                return;
            }
            Some(Conflict::Payment(edges)) => {
                // Matching is monotone. Every feasible alternative must
                // reduce at least one of the conflicting edge counts.
                for (from, edge, used) in edges {
                    let mut next = self.clone();
                    next.0[from][edge].remaining = used - 1;
                    next.optimize(problem, rules, pinned, best);
                    if best.score >= upper.min(problem.sufficient) {
                        break;
                    }
                }
                return;
            }
            Some(Conflict::Rule(index)) => index,
        };
        let rule = rules.swap_remove(index);
        match &rule {
            // The same creature cannot tap as a helper and declare an
            // attack. Try the best completion for either role.
            FlowRule::Exclusive(nodes) => {
                for &node in nodes {
                    let mut next = self.clone();
                    for edge in next.0[node].iter_mut().filter(|e| e.forward) {
                        edge.remaining = 0;
                    }
                    next.optimize(problem, rules, pinned, best);
                    if best.score >= upper.min(problem.sufficient) {
                        break;
                    }
                }
            }
            FlowRule::Count { gate, odd, max } => {
                for count in (0..=*max).rev().filter(|&n| n == 0 || (n % 2 == 1) != *odd) {
                    let mut next = self.clone();
                    next.edge(problem.source, *gate, count, problem.pin);
                    next.optimize(problem, rules, pinned + count * problem.pin, best);
                    if best.score >= upper.min(problem.sufficient) {
                        break;
                    }
                }
            }
            FlowRule::Reward(options) => {
                for &(from, to, points) in options {
                    let mut next = self.clone();
                    next.edge(from, to, 1, points);
                    next.optimize(problem, rules, pinned, best);
                    if best.score >= upper.min(problem.sufficient) {
                        break;
                    }
                }
            }
        }
        rules.push(rule);
    }

    fn violation(&self, rule: &FlowRule) -> bool {
        // Reverse capacities on a gate's output measure its current flow.
        let used = |node: usize| {
            self.0[node]
                .iter()
                .filter(|edge| edge.forward)
                .map(|edge| self.0[edge.to][edge.reverse].remaining)
                .sum::<usize>()
        };
        match rule {
            FlowRule::Count { gate, odd, .. } => {
                let count = used(*gate);
                count > 0 && (count % 2 == 1) == *odd
            }
            FlowRule::Exclusive([helper, attacker]) => used(*helper) != 0 && used(*attacker) != 0,
            FlowRule::Reward(options) => options.iter().all(|&(node, _, _)| used(node) == 0),
        }
    }

    fn conflict(&self, rules: &[FlowRule], problem: &GroupProblem<'_>) -> Option<Conflict> {
        if let Some(index) = rules.iter().position(|rule| self.violation(rule)) {
            return Some(Conflict::Rule(index));
        }
        for prices in &problem.prices {
            let active: Vec<_> = prices
                .iter()
                .filter_map(|price| {
                    let edge = &self.0[price.from][price.edge];
                    let count = self.0[edge.to][edge.reverse].remaining;
                    (count > 0).then_some((price, count))
                })
                .collect();
            let declared = active.iter().filter_map(|(p, _)| p.identity).collect();
            let slots = active
                .iter()
                .flat_map(|&(p, n)| p.slots.iter().map(move |s| (n, s)));
            if !can_assign_combat_objects(slots, &declared) {
                return Some(Conflict::Payment(
                    active
                        .into_iter()
                        .map(|(p, n)| (p.from, p.edge, n))
                        .collect(),
                ));
            }
        }
        None
    }

    fn assignments(&self, problem: &GroupProblem<'_>) -> Vec<(ObjectId, TargetRef)> {
        let mut result = Vec::new();
        for row in &problem.tracked {
            let mut ids = row.ids.iter().copied();
            for (i, &target) in row.destinations.iter().enumerate() {
                let edge = &self.0[row.node][row.first_edge + i];
                let used = self.0[edge.to][edge.reverse].remaining;
                result.extend(ids.by_ref().take(used).map(|id| (id, target)));
            }
        }
        result
    }

    /// Successive maximum-gain paths, including reverse edges to reassign
    /// earlier attackers. Optimality at each size excludes positive cycles.
    /// Keep the best permitted size, including odd/even restrictions.
    fn best_group(
        &mut self,
        problem: &GroupProblem<'_>,
        rules: &[FlowRule],
    ) -> Option<(AttackSolution, Option<Conflict>)> {
        let GroupProblem {
            source,
            sink,
            limit,
            forbidden,
            ..
        } = *problem;
        let n = self.0.len();
        let (mut total, mut size) = (0i128, 0usize);
        let mut best: Option<(AttackSolution, Option<Conflict>)> = None;
        while size < limit {
            let mut values = vec![i128::MIN; n];
            let mut previous = vec![None; n];
            values[source] = 0;
            for _ in 1..n {
                let mut changed = false;
                for (u, edges) in self.0.iter().enumerate() {
                    if u == sink || values[u] == i128::MIN {
                        continue;
                    }
                    for (i, e) in edges.iter().enumerate() {
                        if e.remaining == 0 || e.to == source {
                            continue;
                        }
                        let next = values[u] + e.points;
                        if next > values[e.to] {
                            values[e.to] = next;
                            previous[e.to] = Some((u, i));
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            if previous[sink].is_none() {
                break;
            }
            // A recorded witness must match the exact permitted size.
            // Under parity constraints, stop at each intermediate unit.
            let mut amount = if rules.is_empty()
                && problem.prices.is_empty()
                && (problem.tracked.is_empty() || (forbidden.is_none() && values[sink] > 0))
            {
                limit - size
            } else {
                1
            };
            let mut at = sink;
            while let Some((from, index)) = previous[at] {
                amount = amount.min(self.0[from][index].remaining);
                at = from;
            }
            at = sink;
            while let Some((from, index)) = previous[at] {
                let reverse = self.0[from][index].reverse;
                self.0[from][index].remaining -= amount;
                self.0[at][reverse].remaining += amount;
                at = from;
            }
            for sent in 1..=amount {
                size += 1;
                total += values[sink];
                if !problem.tracked.is_empty() && sent < amount {
                    // Batched witness paths have positive gain and no
                    // parity conflicts. Only the last can be optimal.
                    continue;
                }
                if size >= 2
                    && forbidden != Some(size % 2 == 1)
                    && best.as_ref().is_none_or(|(score, conflict)| {
                        (total as usize) > score.score
                            || (total as usize == score.score && conflict.is_some())
                    })
                {
                    let conflict = self.conflict(rules, problem);
                    let rows = if conflict.is_none() {
                        self.assignments(problem)
                    } else {
                        vec![]
                    };
                    best = Some((
                        AttackSolution {
                            score: total as usize,
                            rows,
                        },
                        conflict,
                    ));
                }
            }
        }
        best
    }
}

#[test]
fn combat_group_maximum_requires_every_payment_slot_for_the_chosen_defender() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    let active = SeatId(0);
    let mate = SeatId(1);
    let a = TargetRef::Player(SeatId(2));
    let b = TargetRef::Player(SeatId(3));
    let mut board = GameObjects::new(0);
    for id in 1..=7 {
        board = board
            .seed_card(
                board.revision(),
                CardId(id),
                mate,
                ObjectDestination::Battlefield { controller: mate },
            )
            .unwrap()
            .next;
    }
    let [one, two, h1, h2, x, y, z] =
        [1, 2, 3, 4, 5, 6, 7].map(|n| board.current_identity(CardId(n)).unwrap());
    let slot = |tap, ids: &[ObjectId]| CombatObjectSlot {
        count: 1,
        candidates: ids
            .iter()
            .map(|&object| AttackResource {
                object,
                tap,
                must_stay_back: tap,
            })
            .collect(),
    };
    let mut frame = AttackersDecision::new(1, active, vec![], vec![SeatId(2), SeatId(3)]);
    for id in [one, two] {
        frame.team_controllers.insert(id, mate);
        frame.scores_with_caps.insert(id, vec![(a, 3), (b, 1)]);
        let tap = slot(true, &[h1, h2]);
        frame.attack_resources.insert(id, tap.candidates.clone());
        frame
            .attack_slots
            .insert((id, a), vec![tap.clone(), slot(false, &[x])]);
        frame
            .attack_slots
            .insert((id, b), vec![tap, slot(false, &[y])]);
        frame.free_attacks.extend([(id, a), (id, b)]);
    }
    let score = |frame: &AttackersDecision| {
        frame
            .attack_scores(&[], |_| None, |_| (false, false), usize::MAX)
            .1
    };
    // Both have helpers but only one sacrifice can pay the high-value edge.
    assert_eq!(score(&frame), 4);
    frame.attack_slots.get_mut(&(two, a)).unwrap()[1] = slot(false, &[x, y]);
    assert_eq!(score(&frame), 6);
    let price = &mut frame.attack_slots.get_mut(&(two, a)).unwrap()[1];
    price.count = 2;
    assert_eq!(score(&frame), 4);
    let price = &mut frame.attack_slots.get_mut(&(two, a)).unwrap()[1];
    price.candidates = slot(false, &[x, y, z]).candidates;
    assert_eq!(score(&frame), 6);
    // One land can also be a tap helper, but cannot pay two removals.
    let tap = slot(true, &[x]);
    let leave = slot(false, &[x]);
    assert!(can_assign_combat_objects(
        [(1, &tap), (1, &leave)].into_iter(),
        &BTreeSet::new()
    ));
    assert!(!can_assign_combat_objects(
        [(1, &tap), (1, &leave)].into_iter(),
        &[x].into()
    ));
}

#[test]
fn combat_group_maximum_large_team_prefixes_match_independent_counts() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    use std::time::Instant;

    let free = SeatId(0);
    let paid = SeatId(1);
    let seats = [SeatId(2), SeatId(3)];
    let targets = seats.map(TargetRef::Player);
    // Every paid attacker needs a different creature to stay home and a
    // land of the defending seat's type. The two land pools are disjoint.
    let lands = [3usize, 4];
    let weights = [[2usize, 1], [3, 2]];
    let cap = [5usize, 5];
    let limit = 8;
    for team_size in [12usize, 24] {
        let setup = Instant::now();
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
        let ids =
            [free, paid].map(|actor| (0..team_size).map(|_| spawn(actor)).collect::<Vec<_>>());
        let sacrifices = lands.map(|count| CombatObjectSlot {
            count: 1,
            candidates: (0..count)
                .map(|_| AttackResource {
                    object: spawn(paid),
                    tap: false,
                    must_stay_back: false,
                })
                .collect(),
        });
        let board_elapsed = setup.elapsed();
        // Token identities within a seat are interchangeable. Enumerating
        // four independent destination counts is exact for this fixture.
        let pairs: Vec<_> = (0..=limit)
            .flat_map(|a| (0..=limit - a).map(move |b| [a, b]))
            .collect();
        let mut legal = Vec::new();
        let mut floor = 0;
        for &[a, b] in &pairs {
            for &[x, y] in &pairs {
                if a + x > cap[0]
                    || b + y > cap[1]
                    || a + b + x + y > limit
                    || (a + b) % 2 != 0
                    || (x + y) % 2 != 0
                    || 2 * (x + y) > team_size
                    || x > lands[0]
                    || y > lands[1]
                {
                    continue;
                }
                let score = 2 * a + b + 3 * x + 2 * y;
                if x + y == 0 {
                    floor = floor.max(score);
                }
                legal.push(([[a, b], [x, y]], score));
            }
        }
        assert_eq!(floor, 13);
        for (first, later) in [(free, paid), (paid, free)] {
            let setup = Instant::now();
            let first_index = usize::from(first == paid);
            let mut frame =
                AttackersDecision::new(1, first, ids[first_index].clone(), seats.to_vec());
            frame.max_attackers = Some(limit);
            frame.defender_target_caps = targets.into_iter().zip(cap).collect();
            frame.forbid_attacker_count_parity = Some(true);
            frame.team_parity.insert(later, true);
            for (i, actor) in [free, paid].into_iter().enumerate() {
                for &attacker in &ids[i] {
                    if actor == later {
                        frame.team_controllers.insert(attacker, actor);
                    }
                    frame
                        .scores_with_caps
                        .insert(attacker, targets.into_iter().zip(weights[i]).collect());
                    if actor == free {
                        frame.free_attacks.extend(targets.map(|t| (attacker, t)));
                        continue;
                    }
                    let tap = CombatObjectSlot {
                        count: 1,
                        candidates: ids[i]
                            .iter()
                            .copied()
                            .filter(|&id| id != attacker)
                            .map(|object| AttackResource {
                                object,
                                tap: true,
                                must_stay_back: true,
                            })
                            .collect(),
                    };
                    frame
                        .attack_resources
                        .insert(attacker, tap.candidates.clone());
                    for (t, sacrifice) in targets.into_iter().zip(&sacrifices) {
                        frame
                            .attack_slots
                            .insert((attacker, t), vec![tap.clone(), sacrifice.clone()]);
                    }
                }
            }
            let setup_elapsed = board_elapsed + setup.elapsed();
            let expected: BTreeSet<_> = legal
                .iter()
                .filter(|(_, score)| *score >= floor)
                .map(|(counts, _)| counts[first_index])
                .collect();
            let decision = Instant::now();
            let mut actual = BTreeSet::new();
            for &[a, b] in &pairs {
                let prefix = ids[first_index]
                    .iter()
                    .rev()
                    .take(a + b)
                    .enumerate()
                    .map(|(n, &attacker)| AttackDeclaration {
                        attacker,
                        defender: seats[usize::from(n >= a)],
                        defending_planeswalker: None,
                    })
                    .collect::<Vec<_>>();
                if frame
                    .validate_attack_prefix(
                        &prefix,
                        |id| frame.team_controllers.contains_key(&id),
                        |_| None,
                        |_| (false, false),
                    )
                    .is_ok()
                {
                    let witness = frame
                        .attack_completion(
                            &prefix,
                            |id| frame.team_controllers.contains_key(&id),
                            |_| None,
                            |_| (false, false),
                            true,
                        )
                        .unwrap();
                    let mut counts = [[0usize; 2]; 2];
                    for &(id, t) in &witness {
                        let i = usize::from(ids[1].contains(&id));
                        let j = usize::from(targets[1] == t);
                        assert!(ids[i].contains(&id));
                        assert_eq!(targets[j], t);
                        counts[i][j] += 1;
                    }
                    assert_eq!(counts[first_index], [a, b]);
                    assert!(prefix.iter().all(|row| {
                        witness.contains(&(row.attacker, TargetRef::Player(row.defender)))
                    }));
                    assert!(
                        legal
                            .iter()
                            .any(|(candidate, score)| candidate == &counts && *score >= floor)
                    );
                    actual.insert([a, b]);
                }
            }
            let elapsed = decision.elapsed();
            assert_eq!(actual, expected, "first={first:?} per seat={team_size}");
            eprintln!(
                "attackers={} first={first:?} prefixes={} legal={} setup={setup_elapsed:?} decisions={elapsed:?}",
                2 * team_size,
                pairs.len(),
                actual.len()
            );
        }
    }
}

#[test]
fn combat_group_maximum_matches_exhaustive_declarations() {
    use crate::object_identity::{CardId, GameObjects, ObjectDestination};
    let active = SeatId(0);
    let a = SeatId(1);
    let b = SeatId(2);
    let mut board = GameObjects::new(0);
    for id in 1..=4 {
        board = board
            .seed_card(
                board.revision(),
                CardId(id),
                active,
                ObjectDestination::Battlefield { controller: active },
            )
            .unwrap()
            .next;
    }
    let ids = [1, 2, 3].map(|n| board.current_identity(CardId(n)).unwrap());
    let values = [[3usize, 2], [2, 0], [1, 1]];
    // Each creature can stay home or attack either seat. The first seat
    // admits only one attacker. The second earns a once-per-seat bonus.
    // Repeat with a teammate. The two destinations are now a capped
    // player and that player's planeswalker. Each attacking player can
    // satisfy each of their two requirements at most once.
    let walker = board.current_identity(CardId(4)).unwrap();
    let mate = SeatId(3);
    for team in [false, true] {
        for free in 0..64usize {
            let mut frame = AttackersDecision::new(1, active, ids.to_vec(), vec![a, b]);
            frame.capped_defenders.insert(a);
            frame.must_attack_with_at_least_one = vec![(active, None), (active, Some(b))];
            if team {
                frame.team_controllers.insert(ids[2], mate);
                frame.must_attack_with_at_least_one = vec![
                    (active, None),
                    (active, Some(a)),
                    (mate, None),
                    (mate, Some(a)),
                ];
            }
            for (i, id) in ids.iter().enumerate() {
                for (j, seat) in [a, b].into_iter().enumerate() {
                    let target = if team && j == 1 {
                        TargetRef::Object(walker)
                    } else {
                        TargetRef::Player(seat)
                    };
                    frame
                        .scores_with_caps
                        .entry(*id)
                        .or_default()
                        .push((target, values[i][j]));
                    if free & (1 << (i * 2 + j)) != 0 {
                        frame.free_attacks.insert((*id, target));
                    }
                }
            }
            for (alone, partner, cap, parity) in [
                (false, false, None, None),
                (true, true, None, None),
                (false, true, Some(2), None),
                (false, false, None, Some(true)),
                (false, false, None, Some(false)),
            ] {
                frame.max_attackers = cap;
                frame.forbid_attacker_count_parity = parity;
                let mut best = 0;
                let mut legal = Vec::new();
                for code in 0..27usize {
                    let mut attacks = Vec::new();
                    let mut score = 0;
                    let mut paid = false;
                    let mut used = [0usize; 2];
                    for (i, attacker) in ids.into_iter().enumerate() {
                        let digit = code / [1, 3, 9][i] % 3;
                        if digit == 0 {
                            continue;
                        }
                        let j = digit - 1;
                        used[j] += 1;
                        paid |= free & (1 << (i * 2 + j)) == 0;
                        score += values[i][j];
                        attacks.push(AttackDeclaration {
                            attacker,
                            defender: if team { a } else { [a, b][j] },
                            defending_planeswalker: (team && j == 1).then_some(walker),
                        });
                    }
                    let n = attacks.len();
                    if used[0] > 1
                        || cap.is_some_and(|c| n > c)
                        || {
                            let controlled = if team {
                                n - usize::from(code / 9 != 0)
                            } else {
                                n
                            };
                            controlled > 0 && parity == Some(controlled % 2 == 1)
                        }
                        || (alone && n > 1 && code % 3 != 0)
                        || (partner && n == 1 && code / 3 % 3 != 0)
                    {
                        continue;
                    }
                    score += if team {
                        2 * usize::from(code % 9 != 0) + 2 * usize::from(code / 9 != 0)
                    } else {
                        usize::from(n > 0) + usize::from(used[1] > 0)
                    };
                    if !paid {
                        best = best.max(score);
                    }
                    legal.push((attacks, score, code));
                }
                let witness = frame
                    .attack_completion(
                        &[],
                        |_| true,
                        |t| match t {
                            TargetRef::Player(s) => Some(s),
                            TargetRef::Object(id) if team && id == walker => Some(a),
                            _ => None,
                        },
                        |id| (partner && id == ids[1], alone && id == ids[0]),
                        true,
                    )
                    .unwrap();
                assert!(witness.iter().all(|row| frame.free_attacks.contains(row)));
                assert!(
                    legal.iter().any(|(attacks, score, _)| *score == best
                        && attacks.len() == witness.len()
                        && attacks.iter().all(|row| {
                            let target = row
                                .defending_planeswalker
                                .map_or(TargetRef::Player(row.defender), TargetRef::Object);
                            witness.contains(&(row.attacker, target))
                        })),
                    "team={team} free={free} cap={cap:?} parity={parity:?} witness={witness:?} score={best}"
                );
                for (attacks, score, code) in legal {
                    let accepted = frame
                        .validate_attack_requirements(
                            &attacks,
                            |t| {
                                if team && t == TargetRef::Object(walker) {
                                    Some(a)
                                } else if let TargetRef::Player(p) = t {
                                    Some(p)
                                } else {
                                    None
                                }
                            },
                            |id| (partner && id == ids[1], alone && id == ids[0]),
                        )
                        .is_ok();
                    assert_eq!(
                        accepted,
                        score >= best,
                        "team={team} free={free} code={code} expected score {best}"
                    );
                }
            }
        }
    }
}
