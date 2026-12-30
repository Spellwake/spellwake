//! Test actions for exhaustive native decision and wire coverage.
use super::*;
pub(crate) fn fixture_command(snapshot: &PlayerSnapshot) -> Option<PlayerCommand> {
    let Some(decision) = snapshot.decisions.first() else {
        return Some(PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: snapshot.basis.clone(),
            action: PlayerAction::Pass {},
        });
    };
    let response = fixture_choice_for_domain(&decision.domain, decision.kind)?;
    let cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: snapshot.basis.clone(),
        action: PlayerAction::Choose {
            decision: decision.decision.clone(),
            response,
        },
    };
    cmd.validate().ok()?;
    Some(cmd)
}

#[allow(clippy::too_many_lines)]
pub(crate) fn fixture_choice_for_domain(
    domain: &PlayerDomain,
    kind: DecisionKind,
) -> Option<PlayerChoice> {
    match domain {
        PlayerDomain::SplitCast { .. }
        | PlayerDomain::AdventureCast { .. }
        | PlayerDomain::MadnessCast { .. }
        | PlayerDomain::ImpulseCast { .. }
        | PlayerDomain::CascadeCast { .. }
        | PlayerDomain::ReboundCast { .. }
        | PlayerDomain::SuspendedCast { .. }
        | PlayerDomain::AttackCost { .. } => Some(PlayerChoice::Decline {}),

        PlayerDomain::CounterRemoval { .. } => Some(PlayerChoice::CounterRemoval {
            counters: Vec::new(),
        }),

        PlayerDomain::TriggerModes {
            minimum,
            allow_repeat,
            distinct_targets,
            modes,
            ..
        } => {
            let needed = usize::from(*minimum);
            let mut chosen = Vec::with_capacity(needed);
            let mut used_targets: BTreeSet<PlayerTarget> = BTreeSet::new();
            if select_trigger_modes(
                modes,
                0,
                needed,
                *allow_repeat,
                *distinct_targets,
                &mut used_targets,
                &mut chosen,
            ) {
                Some(PlayerChoice::TriggerModes { modes: chosen })
            } else {
                None
            }
        }

        PlayerDomain::LibrarySearch {
            mode,
            required,
            maximum,
            eligible,
            entry_color_offers,
            entry_reveal_offers,
            ..
        } => match mode {
            PlayerSearchMode::HandGraveyard => Some(PlayerChoice::SearchHandGraveyard {
                hand: eligible.first().map(|o| o.handle.clone()),
                graveyard: eligible.get(1).map(|o| o.handle.clone()),
            }),
            PlayerSearchMode::BattlefieldOrHand => Some(PlayerChoice::SearchToDestination {
                object: if *required {
                    Some(eligible.first()?.handle.clone())
                } else {
                    None
                },
                battlefield: false,
            }),
            PlayerSearchMode::Single
            | PlayerSearchMode::LookTop
            | PlayerSearchMode::Explore
            | PlayerSearchMode::DividePile
            | PlayerSearchMode::BattlefieldThenHand
            | PlayerSearchMode::BattlefieldTimestampOrder
            | PlayerSearchMode::HandBatch
            | PlayerSearchMode::ExileBatch => {
                let (needed, max) = crate::player_wire::search_selection_bounds(
                    eligible.len(),
                    *required,
                    *mode,
                    *maximum,
                );
                if needed > max || needed > eligible.len() {
                    return None;
                }
                let objects: Vec<_> = eligible
                    .iter()
                    .take(needed)
                    .map(|o| o.handle.clone())
                    .collect();
                if !objects.is_empty()
                    && (!entry_color_offers.is_empty() || !entry_reveal_offers.is_empty())
                {
                    let colors = objects
                        .iter()
                        .filter_map(|obj| {
                            let offer = entry_color_offers.iter().find(|o| &o.object == obj)?;
                            let color = *offer.colors.first()?;
                            Some(crate::player_wire::PlayerSearchEntryColor {
                                object: obj.clone(),
                                color,
                            })
                        })
                        .collect::<Vec<_>>();
                    let reveals = objects
                        .iter()
                        .filter_map(|obj| {
                            entry_reveal_offers.iter().find(|o| &o.object == obj)?;
                            Some(crate::player_wire::PlayerSearchEntryReveal {
                                object: obj.clone(),
                                card: None,
                            })
                        })
                        .collect::<Vec<_>>();
                    if !colors.is_empty() || !reveals.is_empty() {
                        return Some(PlayerChoice::SearchWithEntryChoices {
                            objects,
                            colors,
                            reveals,
                        });
                    }
                }
                Some(PlayerChoice::Objects { objects })
            }
        },

        PlayerDomain::LibraryTop { inspected } => {
            let top: Vec<PlayerHandle> = inspected.iter().map(|o| o.handle.clone()).collect();
            match kind {
                DecisionKind::Surveil => Some(PlayerChoice::Surveil {
                    top,
                    graveyard: Vec::new(),
                }),
                _ => Some(PlayerChoice::Scry {
                    top,
                    bottom: Vec::new(),
                }),
            }
        }

        PlayerDomain::Options { options, .. } => Some(PlayerChoice::Option {
            option: options.first()?.handle.clone(),
        }),

        PlayerDomain::Objects {
            objects,
            minimum,
            untap_constraints,
            ..
        } => {
            if let Some(uc) = untap_constraints {
                return Some(PlayerChoice::Objects {
                    objects: uc.default_keep_tapped.clone(),
                });
            }
            let min = rules_count_to_usize(minimum);
            if objects.len() < min {
                return None;
            }
            Some(PlayerChoice::Objects {
                objects: objects.iter().take(min).cloned().collect(),
            })
        }

        PlayerDomain::Ordering { objects, .. } => Some(PlayerChoice::Ordering {
            ordered: objects.clone(),
        }),

        PlayerDomain::Number { minimum, .. } => Some(PlayerChoice::Number {
            value: minimum.clone(),
        }),

        PlayerDomain::TargetList {
            targets,
            minimum,
            secondary_targets,
            target_slots,
            ..
        } => {
            if let Some(slots) = target_slots {
                let mut slot_targets = Vec::with_capacity(slots.len());
                let mut divided = 0;
                let mut division = None;
                for slot in slots {
                    let min = usize::from(slot.minimum);
                    if slot.targets.len() < min {
                        return None;
                    }
                    if let Some(total) = slot.division_total.as_ref() {
                        division = Some(total);
                        divided += min;
                    }
                    slot_targets.push(slot.targets.iter().take(min).cloned().collect::<Vec<_>>());
                }
                // Per-player expansions divide one total across all copies of the slot.
                let mut target_division = Vec::new();
                if let Some(total) = division {
                    if divided == 0
                        && total.is_positive()
                        && let Some((slot, picks)) =
                            slots.iter().zip(&mut slot_targets).find(|(row, _)| {
                                row.division_total.is_some()
                                    && row.maximum > 0
                                    && !row.targets.is_empty()
                            })
                    {
                        picks.push(slot.targets[0].clone());
                        divided = 1;
                    }
                    if divided > 0 {
                        target_division = total.positive_shares(divided)?;
                    }
                }
                return Some(PlayerChoice::TargetList {
                    targets: Vec::new(),
                    slot_targets,
                    target_division,
                });
            }
            let min = rules_count_to_usize(minimum);
            if min == 0 {
                return Some(PlayerChoice::TargetList {
                    targets: Vec::new(),
                    slot_targets: Vec::new(),
                    target_division: Vec::new(),
                });
            }
            if !secondary_targets.is_empty() {
                if min >= 2 {
                    let group = secondary_targets
                        .iter()
                        .find(|g| g.targets.len() + 1 >= min)?;
                    let mut picked = Vec::with_capacity(min);
                    picked.push(group.primary.clone());
                    picked.extend(group.targets.iter().take(min - 1).cloned());
                    return Some(PlayerChoice::TargetList {
                        targets: picked,
                        slot_targets: Vec::new(),
                        target_division: Vec::new(),
                    });
                }
                return Some(PlayerChoice::TargetList {
                    targets: vec![targets.first()?.clone()],
                    slot_targets: Vec::new(),
                    target_division: Vec::new(),
                });
            }
            if targets.len() < min {
                return None;
            }
            Some(PlayerChoice::TargetList {
                targets: targets.iter().take(min).cloned().collect(),
                slot_targets: Vec::new(),
                target_division: Vec::new(),
            })
        }

        PlayerDomain::Targets { targets } => Some(PlayerChoice::Target {
            target: targets.first()?.clone(),
        }),

        PlayerDomain::Legend { conflicts } => {
            let first = conflicts.first()?;
            Some(PlayerChoice::Legend {
                conflict: first.conflict.clone(),
                keep: first.objects.first()?.clone(),
            })
        }

        PlayerDomain::Payment {
            payer_seat_id: _,
            minimum_spend,
            maximum_spend,
            total,
            allow_decline,
            up_to,
            mana_spend,
        } => {
            if *allow_decline {
                return Some(PlayerChoice::Decline {});
            }
            let mut alloc: BTreeMap<ManaColor, RulesInteger> = BTreeMap::new();
            let mut current_sum: RulesInteger = 0.into();
            if let Some(policy) = mana_spend {
                // Under a non-default ManaSpendPolicy, route required pips from `maximum_spend`
                // using exact 14-node Edmonds-Karp (`policy.can_pay_pip`) instead of copying
                // `minimum_spend` verbatim (which can exceed `maximum_spend`).
                const ALL: [ManaColor; 6] = [
                    ManaColor::White,
                    ManaColor::Blue,
                    ManaColor::Black,
                    ManaColor::Red,
                    ManaColor::Green,
                    ManaColor::Colourless,
                ];
                let mut supply: [RulesInteger; 6] = std::array::from_fn(|_| 0.into());
                for entry in maximum_spend {
                    let i = ALL.iter().position(|&c| c == entry.color).unwrap();
                    supply[i] = supply[i].plus(entry.amount.as_rules_integer());
                }
                let mut demand: [RulesInteger; 6] = std::array::from_fn(|_| 0.into());
                for entry in minimum_spend {
                    let i = ALL.iter().position(|&c| c == entry.color).unwrap();
                    demand[i] = demand[i].plus(entry.amount.as_rules_integer());
                }
                let total_demand = demand
                    .iter()
                    .fold(RulesInteger::from(0), |acc, d| acc.plus(d));
                if total_demand.is_positive() {
                    const N: usize = 14;
                    const SRC: usize = 0;
                    const SINK: usize = 13;
                    let mut cap: [[RulesInteger; N]; N] =
                        std::array::from_fn(|_| std::array::from_fn(|_| 0.into()));
                    let mut flow: [[RulesInteger; N]; N] =
                        std::array::from_fn(|_| std::array::from_fn(|_| 0.into()));
                    let can_pay = |src: ManaColor, dst: ManaColor| -> bool {
                        if policy
                            .conversions
                            .iter()
                            .any(|r| r.colorless_only && r.from.contains(&src))
                        {
                            return dst == ManaColor::Colourless;
                        }
                        if src == dst {
                            return true;
                        }
                        if let Some(include_colorless) = policy.any_color
                            && (src != ManaColor::Colourless || include_colorless)
                        {
                            return dst != ManaColor::Colourless;
                        }
                        policy.conversions.iter().any(|r| {
                            !r.colorless_only
                                && r.from.contains(&src)
                                && if r.to.is_empty() {
                                    dst != ManaColor::Colourless
                                } else {
                                    r.to.contains(&dst)
                                }
                        })
                    };
                    for i in 0..6 {
                        cap[SRC][1 + i] = supply[i].clone();
                        cap[7 + i][SINK] = demand[i].clone();
                        for j in 0..6 {
                            if can_pay(ALL[i], ALL[j]) {
                                cap[1 + i][7 + j] = supply[i].clone().min(demand[j].clone());
                            }
                        }
                    }
                    let mut pushed = RulesInteger::from(0);
                    while pushed < total_demand {
                        let mut parent = [None; N];
                        let mut queue = std::collections::VecDeque::new();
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
                        let mut aug: Option<RulesInteger> = None;
                        let mut v = SINK;
                        while v != SRC {
                            let u = parent[v].unwrap();
                            let res = cap[u][v].minus(&flow[u][v]);
                            aug = Some(match aug {
                                None => res,
                                Some(cur) if res < cur => res,
                                Some(cur) => cur,
                            });
                            v = u;
                        }
                        let step = aug.unwrap();
                        let mut v = SINK;
                        while v != SRC {
                            let u = parent[v].unwrap();
                            flow[u][v] = flow[u][v].plus(&step);
                            flow[v][u] = flow[v][u].minus(&step);
                            v = u;
                        }
                        pushed = pushed.plus(&step);
                    }
                    if pushed < total_demand {
                        return None;
                    }
                    for (i, &color) in ALL.iter().enumerate() {
                        if flow[SRC][1 + i].is_positive() {
                            current_sum = current_sum.plus(&flow[SRC][1 + i]);
                            alloc.insert(color, flow[SRC][1 + i].clone());
                        }
                    }
                }
            } else {
                for entry in minimum_spend {
                    let amt = entry.amount.as_rules_integer().clone();
                    if amt.is_positive() {
                        current_sum = current_sum.plus(&amt);
                        alloc.insert(entry.color, amt);
                    }
                }
            }
            if !*up_to && current_sum < *total.as_rules_integer() {
                let mut remaining = total.as_rules_integer().minus(&current_sum);
                for max_entry in maximum_spend {
                    if !remaining.is_positive() {
                        break;
                    }
                    let cur = alloc
                        .get(&max_entry.color)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let cap = max_entry.amount.as_rules_integer().minus(&cur);
                    if cap.is_positive() {
                        let take = if cap <= remaining {
                            cap
                        } else {
                            remaining.clone()
                        };
                        alloc.insert(max_entry.color, cur.plus(&take));
                        remaining = remaining.minus(&take);
                    }
                }
                if remaining.is_positive() {
                    return None;
                }
            }
            let mut spend = Vec::with_capacity(alloc.len());
            for (color, amt) in alloc {
                if amt.is_positive() {
                    spend.push(ManaSpend {
                        color,
                        amount: rules_count_from_int(amt)?,
                    });
                }
            }
            Some(PlayerChoice::Pay {
                payment: PlayerPayment {
                    from_lots: BTreeMap::new(),
                    graveyard_permission: None,
                    use_granted_flashback: false,
                    exile_cast_type: None,
                    alternative_cost_source: None,
                    spend,
                    restricted_mana: Vec::new(),
                },
            })
        }

        PlayerDomain::Distribution {
            targets, required, ..
        } => {
            if !required.as_rules_integer().is_positive() {
                return Some(PlayerChoice::Distribution {
                    allocations: Vec::new(),
                });
            }
            Some(PlayerChoice::Distribution {
                allocations: vec![TargetAllocation {
                    target: targets.first()?.clone(),
                    amount: required.clone(),
                }],
            })
        }

        PlayerDomain::Attackers {
            choices,
            required,
            single_attacker,
            max_attackers,
            attack_limits,
            forbid_odd_attack_count,
            requires_attack,
            staged_plan,
            capped_defenders,
            prices,
            ..
        } => {
            if !staged_plan.is_empty() {
                return Some(PlayerChoice::Attackers {
                    assignments: staged_plan.clone(),
                });
            }
            if required.is_empty() && !requires_attack {
                return Some(PlayerChoice::Attackers {
                    assignments: Vec::new(),
                });
            }
            let collective = required.is_empty() && *requires_attack;
            let mut to_assign: Vec<&PlayerHandle> = if collective {
                choices.iter().map(|c| &c.attacker).collect()
            } else {
                required.iter().collect()
            };
            // Assign attackers with fewest legal defenders first so constrained attackers
            // (e.g. only able to attack a capped defender) are not starved by flexible ones.
            to_assign.sort_by_key(|req| {
                choices
                    .iter()
                    .find(|c| &c.attacker == *req)
                    .map_or(usize::MAX, |c| c.defenders.len())
            });
            let mut used_capped: BTreeSet<Uuid> = BTreeSet::new();
            let mut assignments: Vec<AttackerAssignment> = Vec::with_capacity(to_assign.len());
            for req in to_assign {
                if max_attackers.is_some_and(|max| assignments.len() >= usize::from(max))
                    || (!assignments.is_empty()
                        && (*single_attacker
                            || (collective
                                && *forbid_odd_attack_count != Some(assignments.len() % 2 == 1))))
                {
                    break;
                }
                let Some(dom) = choices.iter().find(|c| &c.attacker == req) else {
                    continue;
                };
                // CR 508.1d: a player is never forced to pay a cost to satisfy an attack
                // requirement, and cannot violate a capped-defender restriction.
                let legal_free = |d: &&PlayerTarget| -> bool {
                    if prices.iter().chain(&dom.prices).any(|p| &p.defender == *d)
                        || attack_limits.iter().any(|limit| {
                            &limit.defender == *d
                                && assignments
                                    .iter()
                                    .filter(|a| a.defender == limit.defender)
                                    .count()
                                    >= usize::from(limit.maximum)
                        })
                    {
                        return false;
                    }
                    match d {
                        PlayerTarget::Seat { seat_id } => !used_capped.contains(seat_id),
                        _ => true,
                    }
                };
                let Some(defender) = dom
                    .defenders
                    .iter()
                    .filter(|d| legal_free(d))
                    .find(|d| match d {
                        PlayerTarget::Seat { seat_id } => !capped_defenders.contains(seat_id),
                        _ => true,
                    })
                    .or_else(|| dom.defenders.iter().find(|d| legal_free(d)))
                    .cloned()
                else {
                    continue;
                };
                if let PlayerTarget::Seat { seat_id } = defender
                    && capped_defenders.contains(&seat_id)
                {
                    used_capped.insert(seat_id);
                }
                assignments.push(AttackerAssignment {
                    band: None,
                    attacker: req.clone(),
                    defender,
                });
            }
            Some(PlayerChoice::Attackers { assignments })
        }

        PlayerDomain::Blockers {
            choices,
            required,
            minimum_if_blocked,
            single_blocker,
            max_blockers,
            staged_plan,
            requires_block,
            allow_restart,
            ..
        } => {
            let capacity = usize::from(max_blockers.unwrap_or(u16::MAX)).min(if *single_blocker {
                1
            } else {
                choices.len()
            });
            if !staged_plan.is_empty() {
                return Some(PlayerChoice::Blockers {
                    assignments: staged_plan.clone(),
                });
            }
            if required.is_empty() && !requires_block {
                return Some(PlayerChoice::Blockers {
                    assignments: Vec::new(),
                });
            }
            let required_iter: Vec<&PlayerHandle> = if required.is_empty() {
                if let Some(row) = choices.iter().find_map(|c| {
                    Some(BlockerAssignment {
                        blocker: c.blocker.clone(),
                        attackers: vec![c.free_single_block.clone()?],
                    })
                }) {
                    return Some(PlayerChoice::Blockers {
                        assignments: vec![row],
                    });
                }
                // A partially staged menace group may need multiple
                // blockers. Start a feasible group and recruit below.
                let initial = choices
                    .iter()
                    .find(|c| rules_count_to_usize(&c.maximum) > 0 && !c.attackers.is_empty());
                match initial {
                    Some(blocker) => vec![&blocker.blocker],
                    None if *allow_restart => return Some(PlayerChoice::Decline {}),
                    None => return None,
                }
            } else {
                required.iter().collect()
            };
            let mut assignments: Vec<BlockerAssignment> = Vec::with_capacity(required_iter.len());
            let mut assigned_blockers: BTreeSet<PlayerHandle> = BTreeSet::new();
            for req in required_iter {
                let Some(dom) = choices.iter().find(|c| &c.blocker == req) else {
                    continue;
                };
                let need = rules_count_to_usize(&dom.minimum).max(1);
                if dom.attackers.len() < need {
                    continue;
                }
                // Prefer attackers without `minimum_if_blocked` (e.g. Menace) so we minimize
                // forced multi-block recruitments.
                let mut ordered_attackers: Vec<&PlayerHandle> = dom.attackers.iter().collect();
                ordered_attackers
                    .sort_by_key(|a| minimum_if_blocked.iter().any(|group| &group.attacker == *a));
                let chosen: Vec<PlayerHandle> =
                    ordered_attackers.into_iter().take(need).cloned().collect();
                assigned_blockers.insert(req.clone());
                assignments.push(BlockerAssignment {
                    blocker: req.clone(),
                    attackers: chosen,
                });
            }
            // Fixed-point loop to satisfy every `minimum_if_blocked` constraint triggered by
            // required or recruited blockers (including already-assigned blockers with spare
            // blocking capacity and cascading recruits with `dom.minimum > 1`).
            // Each change adds a previously absent link. The finite offered
            // edge set bounds this loop even for multi-blockers.
            loop {
                let mut changed = false;
                for group in minimum_if_blocked {
                    let mut count = assignments
                        .iter()
                        .filter(|row| row.attackers.contains(&group.attacker))
                        .count();
                    let group_min = rules_count_to_usize(&group.minimum);
                    if count == 0 || count >= group_min {
                        continue;
                    }
                    // First try adding `group.attacker` to already-assigned blockers that have
                    // spare capacity (`row.attackers.len() < dom.maximum`).
                    for row in &mut assignments {
                        if count >= group_min {
                            break;
                        }
                        if row.attackers.contains(&group.attacker) {
                            continue;
                        }
                        if let Some(dom) = choices.iter().find(|c| c.blocker == row.blocker)
                            && dom.attackers.contains(&group.attacker)
                            && row.attackers.len() < rules_count_to_usize(&dom.maximum)
                        {
                            row.attackers.push(group.attacker.clone());
                            count += 1;
                            changed = true;
                        }
                    }
                    // The shared limit counts creatures, not links.
                    if assignments.len() < capacity {
                        for dom in choices {
                            if count >= group_min || assignments.len() >= capacity {
                                break;
                            }
                            if assigned_blockers.contains(&dom.blocker)
                                || !dom.attackers.contains(&group.attacker)
                                || rules_count_to_usize(&dom.maximum) == 0
                            {
                                continue;
                            }
                            let need = rules_count_to_usize(&dom.minimum).max(1);
                            let mut chosen = vec![group.attacker.clone()];
                            let mut extras: Vec<&PlayerHandle> = dom
                                .attackers
                                .iter()
                                .filter(|a| *a != &group.attacker)
                                .collect();
                            extras.sort_by_key(|a| {
                                minimum_if_blocked.iter().any(|g| &g.attacker == *a)
                            });
                            for extra in extras {
                                if chosen.len() >= need {
                                    break;
                                }
                                chosen.push(extra.clone());
                            }
                            assigned_blockers.insert(dom.blocker.clone());
                            assignments.push(BlockerAssignment {
                                blocker: dom.blocker.clone(),
                                attackers: chosen,
                            });
                            count += 1;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            // Drop any under-satisfied `minimum_if_blocked` (e.g. Menace when fewer than 2
            // blockers exist or `single_blocker` forbids recruiting a second blocker).
            for group in minimum_if_blocked {
                let group_min = rules_count_to_usize(&group.minimum);
                let count = assignments
                    .iter()
                    .filter(|row| row.attackers.contains(&group.attacker))
                    .count();
                if count > 0 && count < group_min {
                    for row in &mut assignments {
                        row.attackers.retain(|a| a != &group.attacker);
                    }
                }
            }
            assignments.retain(|row| !row.attackers.is_empty());
            if !assignments.is_empty() || !requires_block {
                Some(PlayerChoice::Blockers { assignments })
            } else {
                allow_restart.then_some(PlayerChoice::Decline {})
            }
        }

        PlayerDomain::CombatDamage { sources } => {
            let mut assignments = Vec::new();
            for src in sources {
                if !src.total.as_rules_integer().is_positive() {
                    continue;
                }
                if src.trample_lethal.is_empty()
                    || src.single_recipient_only
                    || src.alternative.is_some()
                {
                    let target = src
                        .alternative
                        .as_ref()
                        .and_then(|r| r.ordinary.first().or_else(|| r.unblocked.first()))
                        .or_else(|| src.targets.first())?
                        .clone();
                    assignments.push(CombatAllocation {
                        source: src.source.clone(),
                        target,
                        amount: src.total.clone(),
                    });
                    continue;
                }
                let mut remaining = src.total.as_rules_integer().clone();
                for min in &src.trample_lethal {
                    if !remaining.is_positive() {
                        break;
                    }
                    let take = if min.amount.as_rules_integer() <= &remaining {
                        min.amount.as_rules_integer().clone()
                    } else {
                        remaining.clone()
                    };
                    if take.is_positive() {
                        assignments.push(CombatAllocation {
                            source: src.source.clone(),
                            target: PlayerTarget::Object {
                                handle: min.blocker.clone(),
                            },
                            amount: rules_count_from_int(take.clone())?,
                        });
                        remaining = remaining.minus(&take);
                    }
                }
                if remaining.is_positive() {
                    let excess_target = src
                        .targets
                        .iter()
                        .find(|t| matches!(t, PlayerTarget::Seat { .. }))
                        .or_else(|| src.targets.iter().find(|target|
                            matches!(target, PlayerTarget::Object { handle } if Some(handle) == src.defending_object.as_ref())))?
                        .clone();
                    assignments.push(CombatAllocation {
                        source: src.source.clone(),
                        target: excess_target,
                        amount: rules_count_from_int(remaining)?,
                    });
                }
            }
            Some(PlayerChoice::CombatDamage { assignments })
        }

        PlayerDomain::Prevention { attempts, required } => {
            let mut remaining = required.as_rules_integer().clone();
            let mut allocations = Vec::new();
            for att in attempts {
                if !remaining.is_positive() {
                    break;
                }
                let take = if att.maximum.as_rules_integer() <= &remaining {
                    att.maximum.as_rules_integer().clone()
                } else {
                    remaining.clone()
                };
                if take.is_positive() {
                    allocations.push(PreventionAllocation {
                        attempt: att.attempt.clone(),
                        amount: rules_count_from_int(take.clone())?,
                    });
                    remaining = remaining.minus(&take);
                }
            }
            if remaining.is_positive() {
                return None;
            }
            Some(PlayerChoice::Prevention { allocations })
        }

        PlayerDomain::PromptChoice { prompt, .. } => {
            let reply = fixture_prompt_reply(prompt)?;
            Some(PlayerChoice::PromptChoice { reply })
        }
    }
}

pub(super) fn fixture_prompt_reply(prompt: &PlayerPromptDomain) -> Option<PlayerPromptReply> {
    match prompt {
        PlayerPromptDomain::Objects {
            candidates,
            minimum,
            hidden,
            rules,
            ..
        } => {
            use crate::player_wire::PlayerSelectionRule;
            let min = minimum.as_rules_integer().to_usize()?;
            if candidates.len() < min {
                return None;
            }
            // Use only values explicitly disclosed by the engine. Among the same
            // number of picks, the cheapest first maximizes room under a ceiling.
            let mut indices: Vec<_> = (0..candidates.len()).collect();
            if !hidden {
                for rule in rules {
                    if let PlayerSelectionRule::MaxTotalManaValue { values, .. } = rule
                        && values.len() == candidates.len()
                    {
                        indices.sort_by_key(|&i| &values[i]);
                    }
                }
                for rule in rules {
                    if let PlayerSelectionRule::DistinctManaValues { values } = rule
                        && values.len() == candidates.len()
                    {
                        let mut seen = BTreeSet::new();
                        indices.retain(|&i| seen.insert(&values[i]));
                    }
                }
            }
            if indices.len() < min {
                return None;
            }
            indices.truncate(min);
            indices.sort_unstable();
            Some(PlayerPromptReply::Objects {
                objects: indices.into_iter().map(|i| candidates[i].clone()).collect(),
            })
        }
        PlayerPromptDomain::Players { seats, minimum, .. } => {
            let min = usize::from(*minimum);
            if seats.len() < min {
                return None;
            }
            Some(PlayerPromptReply::Players {
                seats: seats.iter().take(min).copied().collect(),
            })
        }
        PlayerPromptDomain::Options {
            options,
            minimum,
            allow_repeat,
            ..
        } => {
            let min = usize::from(*minimum);
            if min == 0 {
                return Some(PlayerPromptReply::Options {
                    options: Vec::new(),
                });
            }
            if options.len() >= min {
                Some(PlayerPromptReply::Options {
                    options: options.iter().take(min).map(|o| o.handle.clone()).collect(),
                })
            } else if *allow_repeat && let Some(first) = options.first() {
                Some(PlayerPromptReply::Options {
                    options: vec![first.handle.clone(); min],
                })
            } else {
                None
            }
        }
        PlayerPromptDomain::Number { minimum, .. } => Some(PlayerPromptReply::Number {
            value: minimum.clone(),
        }),
        PlayerPromptDomain::CardName { suggested_name, .. } => suggested_name
            .as_ref()
            .map(|name| PlayerPromptReply::CardName { name: name.clone() }),
        PlayerPromptDomain::Partition {
            candidates,
            pile_count,
            ..
        } => {
            let count = usize::from(*pile_count);
            if count < 2 {
                return None;
            }
            let mut piles: Vec<Vec<PlayerHandle>> = vec![Vec::new(); count];
            for (idx, handle) in candidates.iter().enumerate() {
                piles[idx % count].push(handle.clone());
            }
            Some(PlayerPromptReply::Partition { piles })
        }
        PlayerPromptDomain::Distribute { candidates, total } => {
            if *total == 0 {
                return Some(PlayerPromptReply::Distribution {
                    allocations: Vec::new(),
                });
            }
            Some(PlayerPromptReply::Distribution {
                allocations: vec![(candidates.first()?.clone(), *total)],
            })
        }
        PlayerPromptDomain::Text { .. } => Some(PlayerPromptReply::Text {
            value: "Pass".to_owned(),
        }),
        PlayerPromptDomain::Artist => Some(PlayerPromptReply::Text {
            value: "Rebecca Guay".to_owned(),
        }),
        PlayerPromptDomain::ArtistExcluding { excluded } => {
            let choice = if excluded.trim().eq_ignore_ascii_case("Rebecca Guay") {
                "John Avon"
            } else {
                "Rebecca Guay"
            };
            Some(PlayerPromptReply::Text {
                value: choice.to_owned(),
            })
        }
        PlayerPromptDomain::Targets {
            candidates,
            minimum,
            ..
        } => {
            let min = rules_count_to_usize(minimum);
            if candidates.len() < min {
                return None;
            }
            Some(PlayerPromptReply::Targets {
                targets: candidates.iter().take(min).cloned().collect(),
            })
        }
    }
}

fn select_trigger_modes(
    modes: &[PlayerImpulseMode],
    start: usize,
    needed: usize,
    allow_repeat: bool,
    distinct_targets: bool,
    used_targets: &mut BTreeSet<PlayerTarget>,
    chosen: &mut Vec<PlayerCastMode>,
) -> bool {
    if chosen.len() == needed {
        return true;
    }
    if start >= modes.len() || (!allow_repeat && modes.len() - start < needed - chosen.len()) {
        return false;
    }
    for idx in start..modes.len() {
        let mode = &modes[idx];
        let next_idx = if allow_repeat { idx } else { idx + 1 };
        let available: Vec<&PlayerTarget> = mode
            .targets
            .iter()
            .filter(|t| !distinct_targets || !used_targets.contains(*t))
            .collect();
        if let Some([m_min, _m_max]) = mode.multiple {
            if available.len() < m_min {
                continue;
            }
            let mut subset = Vec::with_capacity(m_min);
            if select_multiple_mode_targets(
                &available,
                0,
                m_min,
                &mut subset,
                mode.index,
                modes,
                next_idx,
                needed,
                allow_repeat,
                distinct_targets,
                used_targets,
                chosen,
            ) {
                return true;
            }
        } else if mode.target_required {
            for target_ref in available {
                let picked = target_ref.clone();
                used_targets.insert(picked.clone());
                chosen.push(PlayerCastMode {
                    mode: mode.index,
                    target: Some(picked.clone()),
                    targets: Vec::new(),
                });
                if select_trigger_modes(
                    modes,
                    next_idx,
                    needed,
                    allow_repeat,
                    distinct_targets,
                    used_targets,
                    chosen,
                ) {
                    return true;
                }
                chosen.pop();
                used_targets.remove(&picked);
            }
        } else {
            chosen.push(PlayerCastMode {
                mode: mode.index,
                target: None,
                targets: Vec::new(),
            });
            if select_trigger_modes(
                modes,
                next_idx,
                needed,
                allow_repeat,
                distinct_targets,
                used_targets,
                chosen,
            ) {
                return true;
            }
            chosen.pop();
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn select_multiple_mode_targets(
    available: &[&PlayerTarget],
    start: usize,
    m_min: usize,
    subset: &mut Vec<PlayerTarget>,
    mode_index: u8,
    modes: &[PlayerImpulseMode],
    next_mode_idx: usize,
    needed: usize,
    allow_repeat: bool,
    distinct_targets: bool,
    used_targets: &mut BTreeSet<PlayerTarget>,
    chosen: &mut Vec<PlayerCastMode>,
) -> bool {
    if subset.len() == m_min {
        for t in subset.iter() {
            used_targets.insert(t.clone());
        }
        chosen.push(PlayerCastMode {
            mode: mode_index,
            target: None,
            targets: subset.clone(),
        });
        if select_trigger_modes(
            modes,
            next_mode_idx,
            needed,
            allow_repeat,
            distinct_targets,
            used_targets,
            chosen,
        ) {
            return true;
        }
        chosen.pop();
        for t in subset.iter() {
            used_targets.remove(t);
        }
        return false;
    }
    if start >= available.len() || available.len() - start < m_min - subset.len() {
        return false;
    }
    for i in start..available.len() {
        subset.push(available[i].clone());
        if select_multiple_mode_targets(
            available,
            i + 1,
            m_min,
            subset,
            mode_index,
            modes,
            next_mode_idx,
            needed,
            allow_repeat,
            distinct_targets,
            used_targets,
            chosen,
        ) {
            return true;
        }
        subset.pop();
    }
    false
}

fn rules_count_to_usize(val: &RulesCount) -> usize {
    String::from(val.clone()).parse::<usize>().unwrap_or(0)
}

fn rules_count_from_int(val: RulesInteger) -> Option<RulesCount> {
    RulesCount::try_from(String::from(val)).ok()
}
