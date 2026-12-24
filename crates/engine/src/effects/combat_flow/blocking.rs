//! Creature evasion is checked against the world at the declare-blockers turn action.
use super::*;
use crate::{
    characteristics::{BlockingKeywordIgnore, BlockingRestriction, Color},
    land::{BasicLandType, LandType},
    program::{CardType, Supertype},
};

/// The group minimum is a restriction on a positive number of blocks.
/// Apply it identically to the offer, team handoff and final declaration.
pub(super) fn group_minimum(attacker: &ObjectCharacteristics, defending_creatures: usize) -> usize {
    let base = if attacker.has_keyword(KeywordAbility::Menace) {
        2
    } else {
        1
    };
    attacker
        .blocking_restrictions
        .iter()
        .fold(base, |minimum, rule| match rule {
            BlockingRestriction::AtLeastBlockers(n) => minimum.max(usize::from(*n)),
            BlockingRestriction::AllDefendingCreaturesMustBlock => minimum.max(defending_creatures),
            _ => minimum,
        })
}

pub(super) fn needs_companion(
    blockers: &BTreeSet<ObjectId>,
    current: &EvaluatedCharacteristics,
) -> bool {
    blockers.len() == 1
        && blockers.iter().any(|&b| {
            current.get(b).is_some_and(|v| {
                v.blocking_restrictions
                    .contains(&BlockingRestriction::CannotBlockAlone)
            })
        })
}

pub(super) fn blocker_limit(attacker: &ObjectCharacteristics) -> Option<usize> {
    attacker
        .blocking_restrictions
        .iter()
        .filter_map(|restriction| match restriction {
            BlockingRestriction::AtMostOneBlocker => Some(1),
            BlockingRestriction::CannotBeBlockedByMoreThan(n) => Some(usize::from(*n)),
            _ => None,
        })
        .min()
}

impl EffectWindow {
    fn can_block_as_though_untapped(
        &self,
        evaluated: &EvaluatedCharacteristics,
        blocker_id: ObjectId,
    ) -> bool {
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::CanBlockAsThoughUntapped,
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        ctrl,
                        selector,
                        blocker_id,
                        &self.name_rules,
                    )
                {
                    return true;
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule: crate::characteristics::CombatTargetRule::CanBlockAsThoughUntapped,
                ..
            }) = self.active_temporary_static(active, evaluated)
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    blocker_id,
                    &self.name_rules,
                )
            {
                return true;
            }
        }
        false
    }

    fn additional_blockers_from_combat_rules(
        &self,
        evaluated: &EvaluatedCharacteristics,
        blocker_id: ObjectId,
    ) -> usize {
        let mut total = 0usize;
        let eval_expr =
            |src_id: Option<ObjectId>, ctrl: SeatId, expr: &crate::program::ValueExpr| {
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: self.window.active_player(),
                    step: self.current_step,
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &evaluated.objects,
                    source: src_id.unwrap_or(ObjectId::SENTINEL),
                    controller: ctrl,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: None,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                let val = crate::characteristics::eval_world_value_expr(&ctx, expr);
                if val.is_positive() {
                    // A grant larger than the machine can index covers all
                    // available attackers. The offer still uses the tighter
                    // of their actual count and any simultaneous cap.
                    val.to_usize().unwrap_or(usize::MAX)
                } else {
                    0
                }
            };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::CanBlockAdditionalExpr(expr),
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        ctrl,
                        selector,
                        blocker_id,
                        &self.name_rules,
                    )
                {
                    total = total.saturating_add(eval_expr(Some(perm.object), ctrl, expr));
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule: crate::characteristics::CombatTargetRule::CanBlockAdditionalExpr(expr),
                ..
            }) = self.active_temporary_static(active, evaluated)
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    blocker_id,
                    &self.name_rules,
                )
            {
                total =
                    total.saturating_add(eval_expr(active.source_object, active.controller, expr));
            }
        }
        total
    }

    fn can_defend(&self, controller: SeatId, defender: SeatId) -> bool {
        controller == defender
            || (self.table_variant.uses_shared_team_turns()
                && crate::variants::are_teammates(&self.seat_teams, controller, defender))
    }

    pub(super) fn blocking_domain(&self, actor: SeatId) -> Result<BlockersDecision, EffectError> {
        let (staged, later_teammates): (Vec<crate::combat::StagedTeamBlock>, Vec<SeatId>) =
            if let Some(PendingWork::Combat(cursor)) = self.pending_work.as_ref() {
                let later = if self.table_variant.uses_shared_team_turns() {
                    cursor
                        .remaining_actors
                        .iter()
                        .copied()
                        .filter(|&other| {
                            crate::variants::are_teammates(&self.seat_teams, actor, other)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                (cursor.staged_blocks.clone(), later)
            } else {
                (Vec::new(), Vec::new())
            };
        self.blocking_domain_with_team_context(actor, &staged, &later_teammates)
    }

    pub(super) fn blocking_domain_with_team_context(
        &self,
        actor: SeatId,
        staged_blocks: &[crate::combat::StagedTeamBlock],
        later_teammates: &[SeatId],
    ) -> Result<BlockersDecision, EffectError> {
        let current = self.evaluated_characteristics_shared()?;
        let mut domain =
            self.blocking_domain_at(actor, staged_blocks, later_teammates, &current)?;
        // Only the final head can use the full witness. Reuse the same
        // payment-aware solver that approved the preceding declaration.
        // Keep any other obligations authoritative, even for fallback play.
        if later_teammates.is_empty() && self.table_variant.uses_shared_team_turns() {
            let staged = staged_blocks
                .iter()
                .filter(|s| crate::variants::are_teammates(&self.seat_teams, actor, s.player))
                .flat_map(|s| s.selected.iter().map(|row| row.blocker))
                .collect();
            domain.needs_companion = needs_companion(&staged, &current);
        }
        if later_teammates.is_empty()
            && (domain.needs_companion || domain.staged_attackers().next().is_some())
        {
            let team: Vec<_> = staged_blocks
                .iter()
                .filter(|s| crate::variants::are_teammates(&self.seat_teams, actor, s.player))
                .cloned()
                .collect();
            let plan = self.staged_team_block_completion(actor, &team, &[actor])?;
            if plan != domain.staged_plan && domain.validate(&plan).is_ok() {
                domain.free_single_block = None;
                domain.staged_plan = plan;
            }
        }
        Ok(domain)
    }

    pub(super) fn blocking_domain_at(
        &self,
        actor: SeatId,
        staged_blocks: &[crate::combat::StagedTeamBlock],
        later_teammates: &[SeatId],
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<BlockersDecision, EffectError> {
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        let max_blockers: Option<usize> = evaluated
            .objects
            .values()
            .filter(|view| view.zone == ObjectZone::Battlefield)
            .filter_map(|view| view.abilities.combat_limits.max_blockers.map(usize::from))
            .min();
        let single_blocker = self
            .team_seats_for(actor)
            .into_iter()
            .any(|seat| combat.one_blocker_for.contains(&seat))
            || max_blockers == Some(1)
            || evaluated.objects.values().any(|view| {
                view.zone == ObjectZone::Battlefield && view.abilities.combat_limits.one_blocker
            });
        let defenders_lands = landwalk_abilities(evaluated, actor);
        let player_cant_block = self.temporary_rules.iter().any(|active| {
            matches!(
                active.rule,
                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                    kind: crate::program::TempPlayerRestrictionKind::CantBlock,
                    ..
                }
            ) && self.temporary_rule_applies_to_player(active, actor)
        });
        let blockers: Vec<_> = if player_cant_block {
            Vec::new()
        } else {
            self.window
                .cards()
                .iter()
                .filter(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && (card.tapped() == Some(false)
                            || self.can_block_as_though_untapped(evaluated, card.id()))
                })
                .filter_map(|card| evaluated.get(card.id()))
                .filter(|current| {
                    current.controller == Some(actor)
                        && current.is_creature()
                        && !current.has_type(CardType::Battle)
                        && !current.has_keyword(KeywordAbility::Decayed)
                        && self.blessing_allows_combat(current, actor)
                        && self.soulbond_allows_combat(current, evaluated)
                })
                .collect()
        };
        let barred_blocks: BTreeSet<_> = evaluated
            .objects
            .values()
            .filter(|p| {
                p.zone == ObjectZone::Battlefield
                    && p.abilities.all_attack_requirements().any(|r| {
                        r == crate::program::AttackRequirement::EnchantedCannotAttackOrBlockController
                    })
            })
            .filter_map(|p| match p.attached_to {
                Some(TargetRef::Object(host)) => Some((host, p.controller?)),
                _ => None,
            })
            .collect();
        let shared_team = self.table_variant.uses_shared_team_turns();
        let only_alone = |id| {
            evaluated.get(id).is_some_and(|view| {
                view.blocking_restrictions
                    .contains(&BlockingRestriction::CanOnlyBlockAlone)
            })
        };
        let staged_solo = shared_team
            && staged_blocks.iter().any(|stage| {
                crate::variants::are_teammates(&self.seat_teams, actor, stage.player)
                    && stage.selected.iter().any(|row| only_alone(row.blocker))
            });
        let existing_team_blockers_total: usize = if shared_team {
            let committed = combat
                .blockers()
                .filter(|b| {
                    crate::variants::are_teammates(
                        &self.seat_teams,
                        actor,
                        b.combatant().controller(),
                    )
                })
                .count();
            let staged_count: usize = staged_blocks
                .iter()
                .filter(|s| crate::variants::are_teammates(&self.seat_teams, actor, s.player))
                .map(|s| {
                    s.selected
                        .iter()
                        .map(|b| b.blocker)
                        .collect::<BTreeSet<_>>()
                        .len()
                })
                .sum();
            committed + staged_count
        } else {
            0
        };
        let later_teammate_blockers: Vec<(
            SeatId,
            Vec<&ObjectCharacteristics>,
            BTreeSet<KeywordAbility>,
        )> = if shared_team && !later_teammates.is_empty() {
            later_teammates
                .iter()
                .copied()
                .filter(|&mate| {
                    !self.temporary_rules.iter().any(|active| {
                        matches!(
                            active.rule,
                            crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                                kind: crate::program::TempPlayerRestrictionKind::CantBlock,
                                ..
                            }
                        ) && self.temporary_rule_applies_to_player(active, mate)
                    })
                })
                .map(|mate| {
                    let mate_blockers: Vec<&ObjectCharacteristics> = self
                        .window
                        .cards()
                        .iter()
                        .filter(|card| {
                            card.zone() == ObjectZone::Battlefield
                                && (card.tapped() == Some(false)
                                    || self.can_block_as_though_untapped(evaluated, card.id()))
                        })
                        .filter_map(|card| evaluated.get(card.id()))
                        .filter(|current| {
                            current.controller == Some(mate)
                                && current.is_creature()
                                && !current.has_type(CardType::Battle)
                                && !current.has_keyword(KeywordAbility::Decayed)
                                && self.blessing_allows_combat(current, mate)
                                && self.soulbond_allows_combat(current, evaluated)
                        })
                        .collect();
                    let mate_lands = landwalk_abilities(evaluated, mate);
                    (mate, mate_blockers, mate_lands)
                })
                .collect()
        } else {
            Vec::new()
        };
        let remaining_limit =
            max_blockers.map(|cap| cap.saturating_sub(existing_team_blockers_total));
        let team_cap_exhausted =
            (single_blocker && existing_team_blockers_total >= 1) || remaining_limit == Some(0);
        let blockers = if team_cap_exhausted {
            Vec::new()
        } else {
            blockers
        };
        let capacities = blockers
            .iter()
            .chain(
                later_teammate_blockers
                    .iter()
                    .flat_map(|(_, objects, _)| objects),
            )
            .map(|b| (b.object, self.max_attackers_blocker_can_block(evaluated, b)))
            .collect::<BTreeMap<_, _>>();
        let eligible = |id| {
            capacities[&id] > 0
                && !staged_solo
                && (existing_team_blockers_total == 0 || !only_alone(id))
        };
        let mut choices: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut attackers = Vec::new();
        let defending_creatures = self.defending_creature_count(actor, evaluated);
        let mut minimums = BTreeMap::new();
        let mut staged_minimums = BTreeSet::new();
        let mut require_at_least_one_block = BTreeSet::new();
        let mut require_min_blockers = BTreeMap::new();
        let mut blocker_limits = BTreeMap::new();
        let zero_cost = crate::combat::AttackCost::default();
        let mut free_pairs = BTreeSet::new();
        // Use the same payment test for the acting player and teammates.
        // Cache zero-price edges for every obligation below.
        let mut payable = |seat, blocker, attacker| -> Result<bool, EffectError> {
            let mut price = self.blocker_declaration_cost(
                &[crate::combat::BlockDeclaration { blocker, attacker }],
                evaluated,
            )?;
            if price == zero_cost {
                free_pairs.insert((blocker, attacker));
            } else if !price.extra_costs.is_empty() {
                match self.prepare_combat_objects(
                    seat,
                    &mut price,
                    [blocker].into(),
                    false,
                    evaluated,
                ) {
                    Err(EffectError::InvalidCastResource) => return Ok(false),
                    other => {
                        other?;
                    }
                }
            }
            Ok(true)
        };
        let mut later = BTreeSet::new();
        for attack in combat
            .attackers()
            .filter(|attack| self.can_defend(actor, attack.defender()))
        {
            let id = attack.combatant().object();
            let attacker = evaluated.get(id).ok_or(CombatError::InvalidContext)?;
            attackers.push(id);
            let existing_on_attacker: usize = if shared_team {
                let committed = combat
                    .blockers()
                    .filter(|b| b.attackers().contains(&id))
                    .count();
                let staged_count = staged_blocks
                    .iter()
                    .filter(|s| crate::variants::are_teammates(&self.seat_teams, actor, s.player))
                    .flat_map(|s| s.selected.iter())
                    .filter(|b| b.attacker == id)
                    .count();
                committed + staged_count
            } else {
                0
            };
            use crate::characteristics::BlockingRestriction;
            let minimum = group_minimum(attacker, defending_creatures);
            let remaining_minimum = minimum.saturating_sub(existing_on_attacker).max(1);
            let residual = blocker_limit(attacker).map(|n| n.saturating_sub(existing_on_attacker));
            let capacity = residual
                .into_iter()
                .chain(remaining_limit)
                .chain(single_blocker.then_some(1))
                .min()
                .unwrap_or(usize::MAX);
            if capacity < remaining_minimum {
                continue;
            }
            if let Some(cap) = residual {
                blocker_limits.insert(id, cap);
            }
            let mut available = Vec::new();
            for blocker in &blockers {
                if eligible(blocker.object)
                    && !attacker
                        .controller
                        .is_some_and(|seat| barred_blocks.contains(&(blocker.object, seat)))
                    && self.can_block(evaluated, attacker, blocker, &defenders_lands)?
                    && payable(actor, blocker.object, id)?
                {
                    available.push(blocker.object);
                }
            }
            let mut later_available = Vec::new();
            if shared_team && !later_teammate_blockers.is_empty() {
                for (mate, mate_blockers, mate_lands) in &later_teammate_blockers {
                    for blocker in mate_blockers {
                        if eligible(blocker.object)
                            && !attacker
                                .controller
                                .is_some_and(|seat| barred_blocks.contains(&(blocker.object, seat)))
                            && self.can_block(evaluated, attacker, blocker, mate_lands)?
                            && payable(*mate, blocker.object, id)?
                        {
                            later_available.push(blocker.object);
                        }
                    }
                }
            }
            let team_available_count = available.len() + later_available.len();
            if team_available_count < remaining_minimum {
                continue;
            }
            // Score the full team's choices. Project only the current
            // seat's share of the minimum after finding the free maximum.
            if remaining_minimum > 1 {
                minimums.insert(id, remaining_minimum);
            }
            let must_be_blocked_by_two = attacker
                .blocking_restrictions
                .contains(&BlockingRestriction::MustBeBlockedByTwoOrMore);
            // A voluntary first block has already committed the team to
            // finishing this group or restarting its declaration.
            if existing_on_attacker > 0
                && existing_on_attacker < minimum
                && later_available.len() < remaining_minimum
            {
                staged_minimums.insert(id);
            }
            if team_available_count > 0
                && ((existing_on_attacker > 0 && existing_on_attacker < minimum)
                    || (existing_on_attacker == 0
                        && attacker
                            .blocking_restrictions
                            .contains(&BlockingRestriction::MustBeBlocked)))
            {
                require_at_least_one_block.insert(id);
            }
            if must_be_blocked_by_two {
                let needed = 2usize.saturating_sub(existing_on_attacker);
                if needed > 0 && team_available_count >= needed && capacity >= needed {
                    require_min_blockers.insert(id, needed);
                }
            }
            later.extend(later_available.iter().copied());
            for blocker in available.into_iter().chain(later_available) {
                choices.entry(blocker).or_default().push(id);
            }
        }
        let mut blockers = blockers;
        for (_, teammates, _) in later_teammate_blockers {
            blockers.extend(teammates.into_iter().filter(|b| later.contains(&b.object)));
        }
        let additional = blockers
            .iter()
            .filter_map(|blocker| {
                let cap = capacities[&blocker.object].min(attackers.len());
                (cap > 1).then(|| (blocker.object, cap - 1))
            })
            .collect();
        let mut must_block = self.must_block_this_turn.clone();
        let mut must_block_pairs: BTreeMap<(ObjectId, ObjectId), usize> = BTreeMap::new();
        let mut require_at_least_one_filtered_block: Vec<(ObjectId, BTreeSet<ObjectId>)> =
            Vec::new();
        for &attacker_id in &attackers {
            if let Some(attacker) = evaluated.get(attacker_id)
                && let Some(attacker_ctrl) = attacker.controller
            {
                let excluded = BTreeSet::new();
                for rule in &attacker.blocking_restrictions {
                    if let BlockingRestriction::MustBeBlockedByMatching { filter, all } = rule {
                        if !*all {
                            let already_satisfied = staged_blocks
                                .iter()
                                .filter(|s| {
                                    shared_team
                                        && crate::variants::are_teammates(
                                            &self.seat_teams,
                                            actor,
                                            s.player,
                                        )
                                })
                                .flat_map(|s| s.selected.iter())
                                .filter(|row| row.attacker == attacker_id)
                                .map(|row| row.blocker)
                                .chain(
                                    combat
                                        .blockers()
                                        .filter(|b| b.attackers().contains(&attacker_id))
                                        .map(|b| b.combatant().object()),
                                )
                                .any(|blocker_id| {
                                    evaluated.get(blocker_id).is_some_and(|view| {
                                        self.matches_object_filter(
                                            *filter,
                                            view,
                                            attacker_ctrl,
                                            Some(attacker_id),
                                            &excluded,
                                            evaluated,
                                        )
                                    })
                                });
                            if already_satisfied {
                                continue;
                            }
                        }
                        let mut matching = BTreeSet::new();
                        for blocker in &blockers {
                            if self.matches_object_filter(
                                *filter,
                                blocker,
                                attacker_ctrl,
                                Some(attacker_id),
                                &excluded,
                                evaluated,
                            ) {
                                if *all {
                                    *must_block_pairs
                                        .entry((blocker.object, attacker_id))
                                        .or_default() += 1;
                                } else {
                                    matching.insert(blocker.object);
                                }
                            }
                        }
                        if !*all && !matching.is_empty() {
                            require_at_least_one_filtered_block.push((attacker_id, matching));
                        }
                    }
                }
            }
        }
        for blocker in &blockers {
            if blocker
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::MustBlockEachCombatIfAble)
            {
                *must_block.entry(blocker.object).or_default() += 1;
            }
            for rule in &blocker.blocking_restrictions {
                match rule {
                    crate::characteristics::BlockingRestriction::MustBlockObject(attacker_id)
                        if attackers.contains(attacker_id) =>
                    {
                        *must_block_pairs
                            .entry((blocker.object, *attacker_id))
                            .or_default() += 1;
                    }
                    crate::characteristics::BlockingRestriction::MustBlockAllAttackers => {
                        if let Some(legal_attackers) = choices.get(&blocker.object) {
                            for &attacker_id in legal_attackers {
                                *must_block_pairs
                                    .entry((blocker.object, attacker_id))
                                    .or_default() += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // CR 509.1c: A player is never forced to pay a cost to satisfy a blocking requirement.
        let free = |blocker, attacker| free_pairs.contains(&(blocker, attacker));
        let mut must_be_blocked = self.must_be_blocked_this_turn.clone();
        must_block_pairs.retain(|&(blocker, attacker), _| free(blocker, attacker));
        must_block.retain(|&blocker, _| {
            choices
                .get(&blocker)
                .is_some_and(|legal| legal.iter().any(|&attacker| free(blocker, attacker)))
        });
        let free_match = |blocker, attacker| {
            choices
                .get(&blocker)
                .is_some_and(|legal| legal.contains(&attacker))
                && free(blocker, attacker)
        };
        let has_free_blocker =
            |&attacker: &ObjectId| blockers.iter().any(|b| free_match(b.object, attacker));
        must_be_blocked.retain(|attacker, _| has_free_blocker(attacker));
        require_at_least_one_block.retain(has_free_blocker);
        require_min_blockers.retain(|&attacker, &mut needed| {
            blockers
                .iter()
                .filter(|b| free_match(b.object, attacker))
                .count()
                >= needed
        });
        let filtered_block_reqs = require_at_least_one_filtered_block
            .into_iter()
            .filter_map(|(attacker, mut matching)| {
                matching.retain(|&blocker| free_match(blocker, attacker));
                (!matching.is_empty()).then_some((attacker, matching))
            })
            .collect();
        Ok(
            BlockersDecision::new(self.revision, actor, attackers, choices, minimums)
                .chosen_by(
                    combat
                        .blocking_chooser
                        .or(self.turn_blocking_chooser)
                        .or_else(|| {
                            let attacking_player_chooses = evaluated.objects.values().any(|perm| {
                                perm.zone == ObjectZone::Battlefield
                                    && perm.has_battlefield_rule(|rule| {
                                        matches!(
                                            rule,
                                            crate::characteristics::StaticContinuousAbility::Modifier {
                                                rule: crate::characteristics::StaticModifierRule::AttackingPlayerChoosesBlockers,
                                                ..
                                            }
                                        )
                                    })
                            });
                            attacking_player_chooses
                                .then(|| self.window.active_participant())
                                .flatten()
                        })
                        .unwrap_or(actor),
                )
                .with_single_blocker(single_blocker)
                .with_staged_minimums(staged_minimums)
                .with_max_blockers(remaining_limit)
                .with_blocker_limits(blocker_limits)
                .with_additional_blockers(additional)
                .with_block_requirements(&must_block, &must_be_blocked, require_at_least_one_block)
                .with_require_min_blockers(require_min_blockers)
                .with_must_block_pairs(must_block_pairs)
                .with_require_at_least_one_filtered_block(filtered_block_reqs)
                .with_free_block_score(
                    |blocker, attacker| !staged_solo && free(blocker, attacker),
                    |id| evaluated.get(id).is_some_and(|view| {
                        view.blocking_restrictions.contains(&BlockingRestriction::CannotBlockAlone)
                    }),
                    only_alone,
                    existing_team_blockers_total > 0,
                    &later,
                ),
        )
    }
}

/// CR 702.14. Use the defending player's current land types and supertypes.
fn landwalk_abilities(
    world: &EvaluatedCharacteristics,
    defender: SeatId,
) -> BTreeSet<KeywordAbility> {
    use KeywordAbility::*;
    let mut evasion = BTreeSet::new();
    for land in world.objects.values().filter(|object| {
        object.zone == ObjectZone::Battlefield
            && object.controller == Some(defender)
            && object.has_type(CardType::Land)
    }) {
        if !land.current_supertypes.contains(&Supertype::Basic) {
            evasion.insert(NonbasicLandwalk);
        }
        if land.current_supertypes.contains(&Supertype::Legendary) {
            evasion.insert(LegendaryLandwalk);
        }
        if land.has_type(CardType::Artifact) {
            evasion.insert(ArtifactLandwalk);
        }
        if land.current_supertypes.contains(&Supertype::Snow) {
            evasion.insert(SnowLandwalk);
            if land.current_land_subtypes.contains(&LandType::Plains) {
                evasion.insert(SnowPlainswalk);
            }
            if land.current_land_subtypes.contains(&LandType::Forest) {
                evasion.insert(SnowForestwalk);
            }
            if land.current_land_subtypes.contains(&LandType::Swamp) {
                evasion.insert(SnowSwampwalk);
            }
        }
        for (subtype, ability) in [
            (LandType::Plains, Plainswalk),
            (LandType::Island, Islandwalk),
            (LandType::Swamp, Swampwalk),
            (LandType::Mountain, Mountainwalk),
            (LandType::Forest, Forestwalk),
            (LandType::Desert, Desertwalk),
        ] {
            if land.current_land_subtypes.contains(&subtype) {
                evasion.insert(ability);
            }
        }
    }
    evasion
}

fn blocking_ignore_matches(rule: BlockingKeywordIgnore, target: BlockingKeywordIgnore) -> bool {
    match (rule, target) {
        (BlockingKeywordIgnore::Landwalk(None), BlockingKeywordIgnore::Landwalk(_)) => true,
        (a, b) => a == b,
    }
}

fn keyword_ignored_for_blocking(
    attacker: &ObjectCharacteristics,
    blocker: &ObjectCharacteristics,
    target: BlockingKeywordIgnore,
) -> bool {
    attacker.blocking_restrictions.iter().any(|r| {
        matches!(
            r,
            BlockingRestriction::BeBlockedIgnoringKeyword(rule)
                if blocking_ignore_matches(*rule, target)
        )
    }) || blocker.blocking_restrictions.iter().any(|r| {
        matches!(
            r,
            BlockingRestriction::CanBlockIgnoringKeyword(rule)
                if blocking_ignore_matches(*rule, target)
        )
    })
}

fn landwalk_ignore_target(keyword: KeywordAbility) -> Option<BlockingKeywordIgnore> {
    match keyword {
        KeywordAbility::Plainswalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Plains)))
        }
        KeywordAbility::Islandwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Island)))
        }
        KeywordAbility::Swampwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Swamp)))
        }
        KeywordAbility::Mountainwalk => Some(BlockingKeywordIgnore::Landwalk(Some(
            BasicLandType::Mountain,
        ))),
        KeywordAbility::Forestwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Forest)))
        }
        KeywordAbility::Desertwalk
        | KeywordAbility::NonbasicLandwalk
        | KeywordAbility::LegendaryLandwalk
        | KeywordAbility::SnowLandwalk
        | KeywordAbility::SnowPlainswalk
        | KeywordAbility::SnowForestwalk
        | KeywordAbility::SnowSwampwalk
        | KeywordAbility::ArtifactLandwalk => Some(BlockingKeywordIgnore::Landwalk(None)),
        _ => None,
    }
}

impl EffectWindow {
    /// Maximum number of attacking creatures `blocker` may simultaneously block under CR 509.1a.
    pub(in crate::effects) fn max_attackers_blocker_can_block(
        &self,
        evaluated: &EvaluatedCharacteristics,
        blocker: &ObjectCharacteristics,
    ) -> usize {
        let max_blocks = blocker
            .blocking_restrictions
            .iter()
            .filter_map(|rule| match rule {
                BlockingRestriction::CannotBlockMoreThan(n) => Some(usize::from(*n)),
                _ => None,
            })
            .min();
        if let Some(0) = max_blocks {
            return 0;
        }
        if blocker
            .blocking_restrictions
            .contains(&BlockingRestriction::CanBlockAnyNumber)
        {
            return max_blocks.unwrap_or(usize::MAX);
        }
        let granted = blocker
            .blocking_restrictions
            .iter()
            .filter(|rule| **rule == BlockingRestriction::AdditionalBlock)
            .count();
        let monarch = blocker.controller.is_some()
            && blocker.controller == self.characteristics.monarch
            && blocker
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&blocker.printed_text.additional_battlefield_abilities)
                .any(|ability| {
                    matches!(
                        ability,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            id,
                            rule: crate::characteristics::StaticModifierRule::AdditionalBlockWhileMonarch
                        } if blocker.abilities.continuous == Some(*id)
                            || blocker.abilities.additional_battlefield_abilities.contains(id)
                    )
                });
        let dynamic_extra = self.additional_blockers_from_combat_rules(evaluated, blocker.object);
        let raw = 1usize
            .saturating_add(granted)
            .saturating_add(usize::from(monarch))
            .saturating_add(dynamic_extra);
        max_blocks.map_or(raw, |m| raw.min(m))
    }

    /// Evaluate whether two creatures in `subjects` can legally exchange blocking relationships
    /// (`as_attackers == false`: Sorrow's Path; `as_attackers == true`: General Jarkeld).
    pub(in crate::effects) fn can_exchange_blockers(
        &self,
        subjects: &[ObjectId],
        as_attackers: bool,
    ) -> Result<bool, EffectError> {
        let [id_a, id_b] = subjects else {
            return Ok(false);
        };
        if id_a == id_b {
            return Ok(false);
        }
        let Some(combat) = &self.combat else {
            return Ok(false);
        };
        let evaluated = self.evaluated_characteristics()?;
        let (Some(view_a), Some(view_b)) = (evaluated.get(*id_a), evaluated.get(*id_b)) else {
            return Ok(false);
        };
        if !as_attackers {
            let (Some(blk_a), Some(blk_b)) = (combat.blocker(*id_a), combat.blocker(*id_b)) else {
                return Ok(false);
            };
            let atk_a = blk_a.attackers();
            let atk_b = blk_b.attackers();
            if self.max_attackers_blocker_can_block(&evaluated, view_a) < atk_b.len()
                || self.max_attackers_blocker_can_block(&evaluated, view_b) < atk_a.len()
            {
                return Ok(false);
            }
            for (blocker_view, target_attackers) in [(view_a, atk_b), (view_b, atk_a)] {
                let Some(def) = blocker_view.controller else {
                    return Ok(false);
                };
                let def_lands = landwalk_abilities(&evaluated, def);
                for &atk_id in target_attackers {
                    let Some(atk_combat) = combat.attacker(atk_id) else {
                        return Ok(false);
                    };
                    if !self.can_defend(def, atk_combat.defender()) {
                        return Ok(false);
                    }
                    let Some(atk_view) = evaluated.get(atk_id) else {
                        return Ok(false);
                    };
                    if !self.can_block(&evaluated, atk_view, blocker_view, &def_lands)? {
                        return Ok(false);
                    }
                }
            }
            return Ok(true);
        }

        let (Some(atk_a), Some(atk_b)) = (combat.attacker(*id_a), combat.attacker(*id_b)) else {
            return Ok(false);
        };
        let blockers_of = |atk_id: ObjectId| -> Vec<ObjectId> {
            combat
                .blockers()
                .filter(|b| b.attackers().contains(&atk_id))
                .map(|b| b.combatant().object())
                .collect()
        };
        let blk_a = blockers_of(*id_a);
        let blk_b = blockers_of(*id_b);
        for (atk_combat, atk_view, new_blockers) in
            [(atk_a, view_a, &blk_b), (atk_b, view_b, &blk_a)]
        {
            if !new_blockers.is_empty() {
                let minimum = group_minimum(
                    atk_view,
                    self.defending_creature_count(atk_combat.defender(), &evaluated),
                );
                if new_blockers.len() < minimum
                    || blocker_limit(atk_view).is_some_and(|cap| new_blockers.len() > cap)
                {
                    return Ok(false);
                }
            }
            for &blk_id in new_blockers {
                let Some(blk_view) = evaluated.get(blk_id) else {
                    return Ok(false);
                };
                let Some(def) = blk_view.controller else {
                    return Ok(false);
                };
                if !self.can_defend(def, atk_combat.defender()) {
                    return Ok(false);
                }
                let def_lands = landwalk_abilities(&evaluated, def);
                if !self.can_block(&evaluated, atk_view, blk_view, &def_lands)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn can_block(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: &ObjectCharacteristics,
        blocker: &ObjectCharacteristics,
        defenders_lands: &BTreeSet<KeywordAbility>,
    ) -> Result<bool, CombatError> {
        use KeywordAbility::*;
        let virtual_keywords = self.block_as_though_keywords(evaluated, attacker, blocker);
        let blocker_has =
            |kw: KeywordAbility| blocker.has_keyword(kw) || virtual_keywords.contains(&kw);
        if blocker
            .blocking_restrictions
            .iter()
            .any(|restriction| match restriction {
                BlockingRestriction::CannotBlock | BlockingRestriction::CannotAttackOrBlock => true,
                BlockingRestriction::CannotBlockObject(id) => attacker.object == *id,
                BlockingRestriction::CanBlockOnlyFlying => !attacker.has_keyword(Flying),
                BlockingRestriction::CannotBlockSubtype(kind) => {
                    attacker.current_creature_subtypes.contains(kind)
                }
                BlockingRestriction::CannotBlockMatching(filter, anchor) => {
                    let excluded = BTreeSet::new();
                    anchor.or(blocker.controller).is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            attacker,
                            ctrl,
                            Some(blocker.object),
                            &excluded,
                            evaluated,
                        )
                    })
                }
                BlockingRestriction::CanBlockOnlyMatching(filter) => {
                    let excluded = BTreeSet::new();
                    !blocker.controller.is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            attacker,
                            ctrl,
                            Some(blocker.object),
                            &excluded,
                            evaluated,
                        )
                    })
                }
                _ => false,
            })
        {
            return Ok(false);
        }
        if attacker.granted_unblockable {
            return Ok(false);
        }
        for restriction in &attacker.blocking_restrictions {
            match restriction {
                BlockingRestriction::CannotBeBlockedByObject(id) if blocker.object == *id => {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByToughnessAtLeast(minimum)
                    if blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?
                        .derived
                        .toughness
                        >= i64::from(*minimum).into() =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByPowerAtMost(maximum)
                    if blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?
                        .derived
                        .power
                        <= i64::from(*maximum).into() =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByPowerAtLeast(minimum)
                    if blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?
                        .derived
                        .power
                        >= i64::from(*minimum).into() =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByColor(color)
                    if blocker.current_colors.contains(color) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByColor(color)
                    if !blocker.current_colors.contains(color) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByColorOrArtifact(color)
                    if !blocker.current_colors.contains(color)
                        && !blocker.has_type(CardType::Artifact) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByTokens if blocker.is_token => {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByArtifact
                    if !blocker.has_type(CardType::Artifact) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByNonArtifact
                    if !blocker.has_type(CardType::Artifact) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByFlyingOrReach
                    if !blocker_has(Flying) && !blocker_has(Reach) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByFlyingOrObjects(allowed) => {
                    if !blocker_has(Flying) && !allowed.contains(&blocker.object) {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlockedBySubtype(kind)
                    if blocker.current_creature_subtypes.contains(kind) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByFlying if blocker.has_keyword(Flying) => {
                    return Ok(false);
                }
                BlockingRestriction::BlockerPowerAtLeastPowerOf(source) => {
                    if let Some(source_pt) = evaluated
                        .get(*source)
                        .and_then(|p| p.power_toughness.as_ref())
                        && blocker
                            .power_toughness
                            .as_ref()
                            .ok_or(CombatError::InvalidContext)?
                            .derived
                            .power
                            < source_pt.derived.power
                    {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlocked => return Ok(false),
                BlockingRestriction::OnlyBlockedBySubtype(kind)
                    if !blocker.current_creature_subtypes.contains(kind) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedIfPowerOrToughnessAtMostOne => {
                    let pt = attacker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?;
                    if pt.derived.power <= 1.into() || pt.derived.toughness <= 1.into() {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlockedByMatching(filter) => {
                    let excluded = BTreeSet::new();
                    if attacker.controller.is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            blocker,
                            ctrl,
                            Some(attacker.object),
                            &excluded,
                            evaluated,
                        )
                    }) {
                        return Ok(false);
                    }
                }
                BlockingRestriction::OnlyBlockedByMatching(filter) => {
                    let excluded = BTreeSet::new();
                    if !attacker.controller.is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            blocker,
                            ctrl,
                            Some(attacker.object),
                            &excluded,
                            evaluated,
                        )
                    }) {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlockedByGreaterPower => {
                    let blocker_pt = blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?;
                    let attacker_pt = attacker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?;
                    if blocker_pt.derived.power > attacker_pt.derived.power {
                        return Ok(false);
                    }
                }
                BlockingRestriction::BlockedOnlyBySameSector => {
                    let key = crate::toolbox::TagKey::Partition(
                        crate::characteristics::CharacteristicState::SPACE_SECTOR_PARTITION_ID,
                    );
                    let att_sector = self.object_tags.get(attacker.object, &key);
                    let blk_sector = self.object_tags.get(blocker.object, &key);
                    if att_sector.is_some() && att_sector != blk_sector {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        if attacker.protected_from_source(
            &blocker.current_colors,
            &blocker.current_types,
            &blocker.current_creature_subtypes,
            &blocker.current_supertypes,
            Some(&blocker.defined.mana_value),
            blocker.is_creature(),
            blocker.controller,
        ) {
            return Ok(false);
        }
        if attacker.keywords.iter().any(|kw| match kw {
            KeywordAbility::ProtectionFrom(
                crate::characteristics::ProtectionFromQuality::Clause(clause),
            ) => {
                let prot_source = crate::effects::protection::ProtectionSource::from(blocker);
                Self::protection_clause_matches(
                    clause,
                    &prot_source,
                    attacker.controller,
                    Some(attacker),
                    evaluated,
                    Some(self),
                )
            }
            KeywordAbility::ProtectionFrom(
                crate::characteristics::ProtectionFromQuality::WithCounter(_),
            ) => blocker.has_any_counter,
            KeywordAbility::ProtectionFrom(
                crate::characteristics::ProtectionFromQuality::Dynamic(dq),
            ) => {
                let prot_source = crate::effects::protection::ProtectionSource::from(blocker);
                Self::dynamic_protection_matches(
                    *dq,
                    &prot_source,
                    attacker.controller,
                    Some(attacker),
                    evaluated,
                    Some(self),
                )
            }
            _ => false,
        }) {
            return Ok(false);
        }
        if attacker.keywords.intersection(defenders_lands).any(|&kw| {
            landwalk_ignore_target(kw)
                .is_none_or(|target| !keyword_ignored_for_blocking(attacker, blocker, target))
        }) {
            return Ok(false);
        }
        let flying_blocked = attacker.has_keyword(Flying)
            && !keyword_ignored_for_blocking(attacker, blocker, BlockingKeywordIgnore::Flying)
            && !(blocker_has(Flying) || blocker_has(Reach));
        let shadow_blocked =
            if keyword_ignored_for_blocking(attacker, blocker, BlockingKeywordIgnore::Shadow) {
                !attacker.has_keyword(Shadow) && blocker.has_keyword(Shadow)
            } else if attacker.has_keyword(Shadow) {
                !blocker_has(Shadow)
            } else {
                blocker.has_keyword(Shadow)
            };
        let horsemanship_blocked = attacker.has_keyword(Horsemanship)
            && !keyword_ignored_for_blocking(
                attacker,
                blocker,
                BlockingKeywordIgnore::Horsemanship,
            )
            && !blocker_has(Horsemanship);
        if flying_blocked || shadow_blocked || horsemanship_blocked {
            return Ok(false);
        }
        if !blocker.has_type(CardType::Artifact)
            && (attacker.has_keyword(Fear)
                && !keyword_ignored_for_blocking(attacker, blocker, BlockingKeywordIgnore::Fear)
                && !blocker.current_colors.contains(&Color::Black)
                || attacker.has_keyword(Intimidate)
                    && !keyword_ignored_for_blocking(
                        attacker,
                        blocker,
                        BlockingKeywordIgnore::Intimidate,
                    )
                    && attacker.current_colors.is_disjoint(&blocker.current_colors))
        {
            return Ok(false);
        }
        if attacker.has_keyword(Skulk) {
            let blocker_pt = blocker
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            let attacker_pt = attacker
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            if blocker_pt.derived.power > attacker_pt.derived.power {
                return Ok(false);
            }
        }
        if attacker.has_keyword(Daunt) {
            let blocker_pt = blocker
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            if blocker_pt.derived.power <= 2.into() {
                return Ok(false);
            }
        }
        if attacker.has_keyword(Nimble) {
            let blocker_pt = blocker
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            if blocker_pt.derived.power >= 3.into() {
                return Ok(false);
            }
        }
        if attacker.has_keyword(ArtMenace) {
            let figures = self
                .window
                .cards()
                .get(blocker.object)
                .and_then(|obj| obj.base_program(&self.programs))
                .and_then(|prog| prog.printing_metadata.as_deref())
                .and_then(|meta| meta.art_figure_count)
                .unwrap_or(0);
            if figures < 2 {
                return Ok(false);
            }
        }
        if attacker.has_keyword(Blurry) {
            let allowed = blocker.controller.is_some_and(|def_seat| {
                self.characteristics
                    .blurry_cast_glasses_seats
                    .get(&attacker.object)
                    .map_or_else(
                        || {
                            self.characteristics
                                .wearing_glasses_seats
                                .contains(&def_seat)
                        },
                        |snap| snap.contains(&def_seat),
                    )
            });
            if !allowed {
                return Ok(false);
            }
        }
        if attacker.has_keyword(Denimwalk)
            && blocker.controller.is_some_and(|def_seat| {
                self.characteristics.wearing_denim_seats.contains(&def_seat)
            })
        {
            return Ok(false);
        }
        if attacker.has_keyword(Planeswalkerwalk)
            && blocker.controller.is_some_and(|def_seat| {
                evaluated.objects.values().any(|obj| {
                    obj.zone == ObjectZone::Battlefield
                        && obj.controller == Some(def_seat)
                        && obj.has_type(CardType::Planeswalker)
                })
            })
        {
            return Ok(false);
        }
        Ok(true)
    }
}

impl EffectWindow {
    /// Collect keywords `blocker` is treated as having when blocking `attacker` via
    /// `CombatTargetRule::CanBlockAsThoughKeyword` (CR 509.1a, e.g. Dragon Hunter).
    fn block_as_though_keywords(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: &ObjectCharacteristics,
        blocker: &ObjectCharacteristics,
    ) -> BTreeSet<KeywordAbility> {
        let mut keywords = BTreeSet::new();
        let excluded = BTreeSet::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule:
                        crate::characteristics::CombatTargetRule::CanBlockAsThoughKeyword {
                            filter,
                            keyword,
                        },
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        perm_ctrl,
                        selector,
                        blocker.object,
                        &self.name_rules,
                    )
                    && self.matches_object_filter(
                        **filter,
                        attacker,
                        perm_ctrl,
                        Some(perm.object),
                        &excluded,
                        evaluated,
                    )
                {
                    keywords.insert(*keyword);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule:
                    crate::characteristics::CombatTargetRule::CanBlockAsThoughKeyword {
                        filter,
                        keyword,
                    },
                ..
            }) = self.active_temporary_static(active, evaluated)
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    blocker.object,
                    &self.name_rules,
                )
                && self.matches_object_filter(
                    **filter,
                    attacker,
                    active.controller,
                    active.source_object,
                    &excluded,
                    evaluated,
                )
            {
                keywords.insert(*keyword);
            }
        }
        keywords
    }

    /// Resolve Camouflage's blocker-pile random assignment for `defender`:
    /// validates pile count equals attacking creatures defending against `defender`,
    /// validates each creature appears in at most `1 + additional_blocks` piles,
    /// deterministically assigns each pile to a distinct attacker using `seed`,
    /// and returns `(blocker, attacker)` pairs for every creature that can legally
    /// block its assigned attacker.
    ///
    /// # Errors
    /// Returns an error if Camouflage is not active this turn, combat is absent,
    /// pile count does not match attacker count, or a creature is placed in too many piles.
    pub fn resolve_camouflage_blocker_piles(
        &self,
        defender: SeatId,
        piles: &[Vec<ObjectId>],
        seed: u64,
    ) -> Result<Vec<(ObjectId, ObjectId)>, EffectError> {
        if !self.turn_camouflage_blockers {
            return Err(EffectError::InconsistentProgram);
        }
        let combat = self
            .combat
            .as_ref()
            .ok_or(EffectError::InconsistentProgram)?;
        let attackers: Vec<ObjectId> = combat
            .attackers()
            .filter(|att| att.defender() == defender)
            .map(|att| att.combatant().object())
            .collect();
        if piles.len() != attackers.len() {
            return Err(EffectError::InconsistentProgram);
        }
        if attackers.is_empty() {
            return Ok(Vec::new());
        }
        let evaluated = self.evaluated_characteristics()?;
        let mut appearances: BTreeMap<ObjectId, usize> = BTreeMap::new();
        for pile in piles {
            let mut seen_in_pile = BTreeSet::new();
            for &blocker_id in pile {
                if !seen_in_pile.insert(blocker_id) {
                    return Err(EffectError::InconsistentProgram);
                }
                let blocker = evaluated
                    .get(blocker_id)
                    .ok_or(EffectError::UnknownObject)?;
                if blocker.zone != ObjectZone::Battlefield
                    || blocker.controller != Some(defender)
                    || !blocker.is_creature()
                {
                    return Err(EffectError::InconsistentProgram);
                }
                let count = appearances.entry(blocker_id).or_insert(0);
                *count += 1;
                let max_blocks = self.max_attackers_blocker_can_block(&evaluated, blocker);
                if *count > max_blocks {
                    return Err(EffectError::InconsistentProgram);
                }
            }
        }
        // Deterministic Fisher-Yates shuffle of pile indices to assign each pile to a distinct attacker.
        let mut perm: Vec<usize> = (0..attackers.len()).collect();
        let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        for i in (1..perm.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let j = (state as usize) % (i + 1);
            perm.swap(i, j);
        }
        let defenders_lands = landwalk_abilities(&evaluated, defender);
        let mut assignments = Vec::new();
        for (att_idx, &attacker_id) in attackers.iter().enumerate() {
            let pile = &piles[perm[att_idx]];
            let Some(attacker) = evaluated.get(attacker_id) else {
                continue;
            };
            for &blocker_id in pile {
                let Some(blocker) = evaluated.get(blocker_id) else {
                    continue;
                };
                if blocker.tapped == Some(true)
                    && !self.can_block_as_though_untapped(&evaluated, blocker_id)
                {
                    continue;
                }
                if self.can_block(&evaluated, attacker, blocker, &defenders_lands)? {
                    assignments.push((blocker_id, attacker_id));
                }
            }
        }
        Ok(assignments)
    }
}
