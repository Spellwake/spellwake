//! Current-rule ordinary assignments produce the shared simultaneous batch.
use super::*;
use crate::{
    combat::{
        AssignmentOrigin, BlockStatus, CombatAssignmentRecord, CombatDamageAssignment, Combatant,
        DamageAssignmentDomain, DamageAssignmentsDecision,
    },
    damage::{DamageInput, DamageKind, DamageOrigin, DamageRecipient},
    occurrence::{EventCause, RulesJournal, RulesOccurrence},
    turn::{TurnStage, TurnWork, WorkCompleted},
};

#[cfg(test)]
mod occurrence_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CombatDamageStage {
    FirstStrike,
    Regular,
    LastStrike,
}

/// Validate the whole actor's sparse allocation before accepting any row.
fn validate_assignments(
    domains: &[DamageAssignmentDomain],
    mut selected: Vec<CombatDamageAssignment>,
) -> Result<Vec<CombatDamageAssignment>, CombatError> {
    let mut pairs = BTreeSet::new();
    let mut totals = BTreeMap::<ObjectId, RulesInteger>::new();
    for row in &selected {
        if !row.amount.is_positive() {
            return Err(CombatError::InvalidDamageAmount);
        }
        let domain = domains
            .iter()
            .find(|domain| domain.source() == row.source)
            .ok_or(CombatError::IllegalDamageSource)?;
        if !domain.recipients().contains(&row.target) {
            return Err(CombatError::IllegalDamageRecipient);
        }
        if !pairs.insert((row.source, row.target)) {
            return Err(CombatError::DuplicateAssignment);
        }
        let total = totals.entry(row.source).or_insert_with(|| 0.into());
        *total = total.plus(&row.amount);
    }
    for domain in domains {
        if totals.get(&domain.source()) != Some(domain.power()) {
            return Err(CombatError::IncorrectDamageTotal);
        }
        if let Some(route) = domain.alternative() {
            let rows = selected.iter().filter(|row| row.source == domain.source());
            let allowed = rows
                .clone()
                .all(|row| route.unblocked.contains(&row.target))
                && route.loyalty.as_ref().is_none_or(|floor| {
                    !floor.is_positive()
                        || rows.clone().any(|row| {
                            !matches!(row.target, DamageRecipient::Player(_))
                                && &row.amount >= floor
                        })
                });
            if allowed {
                continue;
            }
            if !rows.clone().all(|row| route.ordinary.contains(&row.target)) {
                return Err(CombatError::IllegalDamageRecipient);
            }
        }
        if !domain.trample_lethal().is_empty()
            && selected.iter().any(|row| {
                row.source == domain.source()
                    && matches!(
                        row.target,
                        DamageRecipient::Player(_)
                            | DamageRecipient::Planeswalker(_)
                            | DamageRecipient::Battle(_)
                    )
            })
        {
            let reaches_player = selected.iter().any(|row| {
                row.source == domain.source() && matches!(row.target, DamageRecipient::Player(_))
            });
            for (&object, minimum) in domain.trample_lethal() {
                // Only damage to the player must first cover the attacked
                // planeswalker's loyalty. Its blockers protect both recipients.
                let walker = DamageRecipient::Planeswalker(object);
                let target = if domain.recipients().contains(&walker) {
                    if !reaches_player {
                        continue;
                    }
                    walker
                } else {
                    DamageRecipient::Creature(object)
                };
                let assigned = selected
                    .iter()
                    .find(|row| row.source == domain.source() && row.target == target);
                if minimum.is_positive() && assigned.is_none_or(|row| row.amount < *minimum) {
                    return Err(CombatError::InsufficientTrampleAssignment);
                }
            }
        }
        if domain.single_recipient_only()
            && selected
                .iter()
                .filter(|row| row.source == domain.source())
                .count()
                > 1
        {
            return Err(CombatError::IllegalDamageRecipient);
        }
    }
    selected.sort_by_key(|row| (row.source, row.target));
    Ok(selected)
}

impl EffectWindow {
    fn current_damage_combatant(
        &self,
        evaluated: &EvaluatedCharacteristics,
        combatant: Combatant,
    ) -> bool {
        self.window
            .cards()
            .get(combatant.object())
            .is_some_and(|card| {
                card.zone() == ObjectZone::Battlefield
                    && card.controller() == Some(combatant.controller())
                    && card.control_epoch() == Some(combatant.control_epoch())
                    && evaluated.get(card.id()).is_some_and(|view| {
                        view.is_creature() && !view.has_type(crate::program::CardType::Battle)
                    })
            })
    }

    fn combat_damage_stage(
        combat: &crate::combat::CombatState,
        position: crate::turn::TurnPosition,
    ) -> CombatDamageStage {
        if position.last_strike_damage {
            CombatDamageStage::LastStrike
        } else if !position.additional_damage && !combat.first_strike_participants().is_empty() {
            CombatDamageStage::FirstStrike
        } else {
            CombatDamageStage::Regular
        }
    }

    fn combat_damage_domains(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        position: crate::turn::TurnPosition,
    ) -> Result<Vec<DamageAssignmentDomain>, EffectError> {
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        let stage = Self::combat_damage_stage(combat, position);
        let eligible = |source: Combatant| {
            let early = combat.first_strike_participants();
            let late = combat.last_strike_participants();
            // The second step uses the identity at the first step, even when an ability
            // was gained or lost during the intervening priority window.
            let had_first_strike = early.get(&source.object()) == Some(&source);
            let had_last_strike = late.get(&source.object()) == Some(&source);
            let assigns_this_step = match stage {
                CombatDamageStage::FirstStrike => had_first_strike,
                CombatDamageStage::Regular => {
                    let has_multi_regular = evaluated.get(source.object()).is_some_and(|view| {
                        view.has_keyword(KeywordAbility::DoubleStrike)
                            || view.has_keyword(KeywordAbility::TripleStrike)
                    });
                    let has_last_strike = evaluated
                        .get(source.object())
                        .is_some_and(|view| view.has_keyword(KeywordAbility::LastStrike));
                    if early.is_empty() {
                        !has_last_strike || has_multi_regular
                    } else if had_first_strike {
                        has_multi_regular
                    } else {
                        !has_last_strike || has_multi_regular
                    }
                }
                CombatDamageStage::LastStrike => {
                    let has_triple = evaluated.get(source.object()).is_some_and(|view| {
                        view.has_keyword(KeywordAbility::TripleStrike)
                            || (view.has_keyword(KeywordAbility::DoubleStrike)
                                && view.has_keyword(KeywordAbility::LastStrike))
                    });
                    let has_last_strike = evaluated
                        .get(source.object())
                        .is_some_and(|view| view.has_keyword(KeywordAbility::LastStrike));
                    has_triple || (had_last_strike && (!had_first_strike || has_last_strike))
                }
            };
            self.current_damage_combatant(evaluated, source) && assigns_this_step
        };
        let mut domains = Vec::new();
        for attacker in combat.attackers() {
            let source = attacker.combatant();
            let defender_present = attacker.has_live_attacked_recipient()
                && match attacker.defending_planeswalker() {
                    Some(id) => self.window.cards().get(id).is_some_and(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && attacker
                                .attacked_permanent_control()
                                .is_none_or(|(ctrl, epoch)| {
                                    card.controller() == Some(ctrl)
                                        && card.control_epoch() == Some(epoch)
                                })
                            && evaluated.get(id).is_some_and(|view| {
                                if view.has_type(crate::program::CardType::Battle) {
                                    self.characteristics.battle_protectors.get(&id)
                                        == Some(&attacker.defender())
                                } else {
                                    view.has_type(crate::program::CardType::Planeswalker)
                                        && view.controller == Some(attacker.defender())
                                }
                            })
                    }),
                    None => self.window.participants().contains(&attacker.defender()),
                };
            let blocked_by_banding = crate::combat::controls_opposing_assignment(
                combat
                    .blockers()
                    .filter(|blocker| {
                        blocker.attackers().contains(&source.object())
                            && self.current_damage_combatant(evaluated, blocker.combatant())
                    })
                    .filter_map(|blocker| evaluated.get(blocker.combatant().object())),
                &self.name_rules,
            );
            let attacker_view = evaluated
                .get(source.object())
                .ok_or(CombatError::InvalidContext)?;
            let mut override_chooser: Option<SeatId> = None;
            let excluded = BTreeSet::new();
            for rule_perm in evaluated.objects.values() {
                if rule_perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                let Some(rule_ctrl) = rule_perm.controller else {
                    continue;
                };
                for ab in rule_perm.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::AssignAttackerCombatDamage {
                                filter,
                                attacking_controller_only,
                            },
                        ..
                    } = ab
                    {
                        if *attacking_controller_only
                            && (attacker.defending_planeswalker().is_some()
                                || attacker.defender() != rule_ctrl)
                        {
                            continue;
                        }
                        if self.matches_object_filter(
                            **filter,
                            attacker_view,
                            rule_ctrl,
                            Some(rule_perm.object),
                            &excluded,
                            evaluated,
                        ) {
                            override_chooser = Some(rule_ctrl);
                        }
                    }
                }
            }
            let chooser = if let Some(seat) = override_chooser {
                seat
            } else if blocked_by_banding {
                attacker.defender()
            } else {
                source.controller()
            };
            if chooser != actor || !eligible(source) {
                continue;
            }
            if attacker_view
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::AssignNoCombatDamage)
            {
                continue;
            }
            let attacker_pt = attacker_view
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            let power = if attacker_view
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::AssignDamageByManaValue)
            {
                attacker_view.defined.mana_value.clone()
            } else if attacker_view
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::AssignDamageByToughness)
            {
                attacker_pt.derived.toughness.clone()
            } else if attacker_pt.derived.power < 0.into()
                && self.assigns_combat_damage_as_positive_power(evaluated, source.object())
            {
                RulesInteger::from(0).minus(&attacker_pt.derived.power)
            } else {
                attacker_pt.derived.power.clone()
            };
            if !power.is_positive() {
                continue;
            }
            let trample_pw = attacker_view.has_keyword(KeywordAbility::TrampleOverPlaneswalkers);
            let trample_pw_fallback_player = trample_pw
                && !defender_present
                && attacker.defending_planeswalker().is_some()
                && !attacker.attacked_permanent_is_battle()
                && self.window.participants().contains(&attacker.defender());
            let unblocked = || {
                let mut recipients = Vec::new();
                let mut lethal = BTreeMap::new();
                if !defender_present {
                    if trample_pw_fallback_player {
                        // CR 702.19e: An unblocked creature with trample over planeswalkers
                        // whose attacked planeswalker left combat assigns damage to the
                        // player who was defending that planeswalker.
                        recipients.push(DamageRecipient::Player(attacker.defender()));
                    } else {
                        return None;
                    }
                } else if let Some(id) = attacker.defending_planeswalker() {
                    if evaluated
                        .get(id)
                        .is_some_and(|view| view.has_type(crate::program::CardType::Battle))
                    {
                        recipients.push(DamageRecipient::Battle(id));
                    } else {
                        recipients.push(DamageRecipient::Planeswalker(id));
                        if trample_pw {
                            let loyalty =
                                self.counters_of_kind(id, crate::effects::CounterKind::Loyalty);
                            if power > loyalty {
                                lethal.insert(id, loyalty);
                                recipients.push(DamageRecipient::Player(attacker.defender()));
                            }
                        }
                    }
                } else {
                    recipients.push(DamageRecipient::Player(attacker.defender()));
                }
                Some((recipients, lethal))
            };
            let mut alternative = None;
            let mut lethal = BTreeMap::new();
            let mut recipients = Vec::new();
            match attacker.block_status() {
                BlockStatus::NotDeclared if !defender_present => continue,
                BlockStatus::NotDeclared => return Err(CombatError::InvalidContext.into()),
                BlockStatus::Unblocked => {
                    let Some(targets) = unblocked() else { continue };
                    (recipients, lethal) = targets;
                }
                BlockStatus::Blocked => {
                    let current = attacker_view;
                    let trample = current.has_keyword(KeywordAbility::Trample) || trample_pw;
                    for blocker in combat.blockers().filter(|blocker| {
                        blocker.attackers().contains(&source.object())
                            && self.current_damage_combatant(evaluated, blocker.combatant())
                    }) {
                        let id = blocker.combatant().object();
                        recipients.push(DamageRecipient::Creature(id));
                        if trample {
                            let threshold = evaluated
                                .get(id)
                                .and_then(|view| evaluated.lethal_damage_threshold(view))
                                .ok_or(CombatError::InvalidContext)?;
                            let marked = self.damage.get(&id).cloned().unwrap_or_else(|| 0.into());
                            let remaining = threshold.minus(&marked).max(0.into());
                            lethal.insert(
                                id,
                                if current.has_keyword(KeywordAbility::Deathtouch) {
                                    remaining.min(1.into())
                                } else {
                                    remaining
                                },
                            );
                        }
                    }
                    let as_though_unblocked = current.blocking_restrictions.contains(
                        &crate::characteristics::BlockingRestriction::AssignDamageAsThoughUnblocked,
                    );
                    if as_though_unblocked {
                        alternative = unblocked();
                    }
                    if trample && (defender_present || trample_pw_fallback_player) {
                        let required = lethal
                            .values()
                            .fold(RulesInteger::from(0), |sum, amount| sum.plus(amount));
                        if power > required {
                            if !defender_present {
                                // CR 702.19e: Excess trample-over-planeswalkers damage can be
                                // assigned to the defending player when the attacked planeswalker
                                // is no longer on the battlefield.
                                recipients.push(DamageRecipient::Player(attacker.defender()));
                            } else if let Some(id) = attacker.defending_planeswalker() {
                                if evaluated.get(id).is_some_and(|view| {
                                    view.has_type(crate::program::CardType::Battle)
                                }) {
                                    recipients.push(DamageRecipient::Battle(id));
                                } else {
                                    let already_blocker =
                                        recipients.contains(&DamageRecipient::Creature(id));
                                    if !already_blocker {
                                        recipients.push(DamageRecipient::Planeswalker(id));
                                    }
                                    if trample_pw {
                                        let loyalty = self.counters_of_kind(
                                            id,
                                            crate::effects::CounterKind::Loyalty,
                                        );
                                        let required_with_pw = if already_blocker {
                                            let prev = lethal
                                                .get(&id)
                                                .cloned()
                                                .unwrap_or_else(|| 0.into());
                                            let merged = prev.clone().max(loyalty.clone());
                                            required.minus(&prev).plus(&merged)
                                        } else {
                                            required.plus(&loyalty)
                                        };
                                        if power > required_with_pw {
                                            let merged = if already_blocker {
                                                lethal
                                                    .get(&id)
                                                    .cloned()
                                                    .unwrap_or_else(|| 0.into())
                                                    .max(loyalty)
                                            } else {
                                                loyalty
                                            };
                                            lethal.insert(id, merged);
                                            recipients
                                                .push(DamageRecipient::Player(attacker.defender()));
                                        }
                                    }
                                }
                            } else {
                                recipients.push(DamageRecipient::Player(attacker.defender()));
                            }
                        } else {
                            lethal.clear();
                        }
                    } else {
                        lethal.clear();
                    }
                }
            }
            let mut single_recipient_only = false;
            let defender_seat = attacker.defender();
            for rule_perm in evaluated.objects.values() {
                if rule_perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                let Some(rule_ctrl) = rule_perm.controller else {
                    continue;
                };
                for ab in rule_perm.active_battlefield_rules() {
                    let crate::characteristics::StaticContinuousAbility::FlexibleCombatDamage {
                        selector,
                        target_filter,
                        divided_among_defending_and_creatures,
                        single_defending_creature,
                        ..
                    } = ab
                    else {
                        continue;
                    };
                    if !crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        rule_perm.object,
                        rule_ctrl,
                        selector,
                        source.object(),
                        &self.name_rules,
                    ) {
                        continue;
                    }
                    if *divided_among_defending_and_creatures {
                        lethal.clear();
                        if defender_present {
                            let def_recipient = attacker.defending_planeswalker().map_or(
                                DamageRecipient::Player(defender_seat),
                                |id| {
                                    if evaluated.get(id).is_some_and(|view| {
                                        view.has_type(crate::program::CardType::Battle)
                                    }) {
                                        DamageRecipient::Battle(id)
                                    } else {
                                        DamageRecipient::Planeswalker(id)
                                    }
                                },
                            );
                            if !recipients.contains(&def_recipient) {
                                recipients.push(def_recipient);
                            }
                        }
                        for candidate in evaluated.objects.values() {
                            if candidate.zone == ObjectZone::Battlefield
                                && candidate.controller == Some(defender_seat)
                                && candidate.is_creature()
                                && self.object_passes_filter(
                                    candidate.object,
                                    {
                                        let mut flt = **target_filter;
                                        if let crate::program::ObjectFilter::Clause(ref mut c) = flt
                                            && matches!(
                                                c.controller,
                                                crate::program::ControllerFilter::DefendingPlayer
                                                    | crate::program::ControllerFilter::RelatedPlayer
                                            )
                                        {
                                            c.controller = crate::program::ControllerFilter::Any;
                                        }
                                        flt
                                    },
                                    source.controller(),
                                    Some(source.object()),
                                    evaluated,
                                )
                            {
                                let rec = DamageRecipient::Creature(candidate.object);
                                if !recipients.contains(&rec) {
                                    recipients.push(rec);
                                }
                            }
                        }
                    } else if *single_defending_creature
                        && matches!(attacker.block_status(), BlockStatus::Unblocked)
                    {
                        for candidate in evaluated.objects.values() {
                            if candidate.zone == ObjectZone::Battlefield
                                && candidate.controller == Some(defender_seat)
                                && candidate.is_creature()
                                && self.object_passes_filter(
                                    candidate.object,
                                    {
                                        let mut flt = **target_filter;
                                        if let crate::program::ObjectFilter::Clause(ref mut c) = flt
                                            && matches!(
                                                c.controller,
                                                crate::program::ControllerFilter::DefendingPlayer
                                                    | crate::program::ControllerFilter::RelatedPlayer
                                            )
                                        {
                                            c.controller = crate::program::ControllerFilter::Any;
                                        }
                                        flt
                                    },
                                    source.controller(),
                                    Some(source.object()),
                                    evaluated,
                                )
                            {
                                let rec = DamageRecipient::Creature(candidate.object);
                                if !recipients.contains(&rec) {
                                    recipients.push(rec);
                                }
                            }
                        }
                        single_recipient_only = true;
                    }
                }
            }
            if !recipients.is_empty() || alternative.is_some() {
                let mut domain = DamageAssignmentDomain::new(source.object(), power, recipients)
                    .with_trample_lethal(lethal);
                if let Some((targets, minima)) = alternative {
                    let unblocked = DamageAssignmentDomain::new(
                        source.object(),
                        domain.power().clone(),
                        targets,
                    )
                    .with_trample_lethal(minima);
                    domain = domain.with_unblocked(unblocked);
                }
                if single_recipient_only {
                    domain = domain.with_single_recipient_only();
                }
                domains.push(domain);
            }
        }
        for blocker in combat.blockers() {
            let source = blocker.combatant();
            let blocking_banding = crate::combat::controls_opposing_assignment(
                blocker
                    .attackers()
                    .iter()
                    .filter(|id| {
                        combat.attacker(**id).is_some_and(|attacker| {
                            self.current_damage_combatant(evaluated, attacker.combatant())
                        })
                    })
                    .filter_map(|id| evaluated.get(*id)),
                &self.name_rules,
            );
            let chooser = if blocking_banding {
                self.window.active_player()
            } else {
                source.controller()
            };
            if chooser != actor || !eligible(source) {
                continue;
            }
            let mut recipients = blocker
                .attackers()
                .iter()
                .filter_map(|id| combat.attacker(*id))
                .filter(|attacker| self.current_damage_combatant(evaluated, attacker.combatant()))
                .map(|attacker| DamageRecipient::Creature(attacker.combatant().object()))
                .collect::<Vec<_>>();
            if recipients.is_empty() {
                continue;
            }
            let blocker_view = evaluated
                .get(source.object())
                .ok_or(CombatError::InvalidContext)?;
            if blocker_view
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::AssignNoCombatDamage)
            {
                continue;
            }
            let blocker_pt = blocker_view
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            let power = if blocker_view
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::AssignDamageByManaValue)
            {
                blocker_view.defined.mana_value.clone()
            } else if blocker_view
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::AssignDamageByToughness)
            {
                blocker_pt.derived.toughness.clone()
            } else if blocker_pt.derived.power < 0.into()
                && self.assigns_combat_damage_as_positive_power(evaluated, source.object())
            {
                RulesInteger::from(0).minus(&blocker_pt.derived.power)
            } else {
                blocker_pt.derived.power.clone()
            };
            if power.is_positive() {
                if blocker_view.has_keyword(KeywordAbility::Tantrum) {
                    let has_deathtouch = blocker_view.has_keyword(KeywordAbility::Deathtouch);
                    let mut lethal = BTreeMap::new();
                    for attacker_id in blocker.attackers() {
                        let Some(atk_row) = combat.attacker(*attacker_id) else {
                            continue;
                        };
                        if !self.current_damage_combatant(evaluated, atk_row.combatant()) {
                            continue;
                        }
                        if let Some(atk_view) = evaluated.get(*attacker_id)
                            && let Some(threshold) = evaluated.lethal_damage_threshold(atk_view)
                        {
                            let req = if has_deathtouch {
                                RulesInteger::from(1)
                            } else {
                                let marked = self
                                    .damage
                                    .get(attacker_id)
                                    .cloned()
                                    .unwrap_or_else(|| 0.into());
                                threshold.minus(&marked).max(0.into())
                            };
                            lethal.insert(*attacker_id, req);
                        }
                        let atk_ctrl = DamageRecipient::Player(atk_row.combatant().controller());
                        if !recipients.contains(&atk_ctrl) {
                            recipients.push(atk_ctrl);
                        }
                    }
                    domains.push(
                        DamageAssignmentDomain::new(source.object(), power, recipients)
                            .with_trample_lethal(lethal),
                    );
                } else {
                    domains.push(DamageAssignmentDomain::new(
                        source.object(),
                        power,
                        recipients,
                    ));
                }
            }
        }
        domains.sort_by_key(DamageAssignmentDomain::source);
        Ok(domains)
    }

    /// Returns `true` if `view` participates in the first-strike combat damage step (FirstStrike,
    /// DoubleStrike, TripleStrike, or AlphaStrike while blocking/blocked by a creature whose name
    /// comes after it alphabetically).
    fn has_effective_first_strike(
        combat: &crate::combat::CombatState,
        evaluated: &EvaluatedCharacteristics,
        view: &ObjectCharacteristics,
        object_id: ObjectId,
    ) -> bool {
        if view.has_keyword(KeywordAbility::FirstStrike)
            || view.has_keyword(KeywordAbility::DoubleStrike)
            || view.has_keyword(KeywordAbility::TripleStrike)
        {
            return true;
        }
        if !view.has_keyword(KeywordAbility::AlphaStrike) {
            return false;
        }
        let Some(self_name) = view
            .current_names
            .iter()
            .next()
            .map(|n| n.as_str().to_ascii_lowercase())
        else {
            return false;
        };
        let comes_after = |other_id: ObjectId| {
            evaluated.get(other_id).is_some_and(|other| {
                other
                    .current_names
                    .iter()
                    .any(|n| n.as_str().to_ascii_lowercase() > self_name)
            })
        };
        if combat.attacker(object_id).is_some()
            && combat
                .blockers()
                .any(|b| b.attackers().contains(&object_id) && comes_after(b.combatant().object()))
        {
            return true;
        }
        if let Some(b) = combat.blocker(object_id)
            && b.attackers().iter().any(|&aid| comes_after(aid))
        {
            return true;
        }
        false
    }

    pub(super) fn require_damage_work(&self, turn: &TurnScheduler) -> Result<(), EffectError> {
        let position = turn.position();
        let additional = position.additional_damage;
        self.require_combat_work(turn, TurnWork::CombatDamage { additional })?;
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        if additional {
            let valid = if position.last_strike_damage {
                !combat.last_strike_participants().is_empty()
            } else {
                !combat.first_strike_participants().is_empty()
            };
            if !valid {
                return Err(CombatError::InvalidContext.into());
            }
        }
        Ok(())
    }

    pub(crate) fn begin_combat_damage(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_damage_work(turn)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        let actors = self.window.apnap_players()?.collect();
        let mut next = self.clone();
        next.revision = revision;
        let mut pre_append = RulesJournal::default();
        if let Some(combat) = next.combat.as_ref() {
            let evaluated_pre = next.evaluated_characteristics()?;
            let is_first_strike_step = !turn.position().additional_damage;
            let any_first_strike = is_first_strike_step
                && combat
                    .attackers()
                    .map(|row| row.combatant())
                    .chain(combat.blockers().map(|row| row.combatant()))
                    .any(|source| {
                        next.current_damage_combatant(&evaluated_pre, source)
                            && evaluated_pre.get(source.object()).is_some_and(|view| {
                                Self::has_effective_first_strike(
                                    combat,
                                    &evaluated_pre,
                                    view,
                                    source.object(),
                                )
                            })
                    });
            let mut combatants = Vec::new();
            for row in combat.attackers() {
                let c = row.combatant();
                if !next.current_damage_combatant(&evaluated_pre, c) {
                    continue;
                }
                let Some(view) = evaluated_pre.get(c.object()) else {
                    continue;
                };
                if any_first_strike
                    && !Self::has_effective_first_strike(combat, &evaluated_pre, view, c.object())
                {
                    continue;
                }
                if !any_first_strike
                    && !turn.position().last_strike_damage
                    && view.has_keyword(KeywordAbility::LastStrike)
                    && !view.has_keyword(KeywordAbility::DoubleStrike)
                    && !view.has_keyword(KeywordAbility::TripleStrike)
                {
                    continue;
                }
                if turn.position().last_strike_damage {
                    let had_first_strike =
                        combat.first_strike_participants().get(&c.object()) == Some(&c);
                    let had_last_strike =
                        combat.last_strike_participants().get(&c.object()) == Some(&c);
                    let has_triple = view.has_keyword(KeywordAbility::TripleStrike)
                        || (view.has_keyword(KeywordAbility::DoubleStrike)
                            && view.has_keyword(KeywordAbility::LastStrike));
                    let has_last_strike = view.has_keyword(KeywordAbility::LastStrike);
                    if !has_triple && !(had_last_strike && (!had_first_strike || has_last_strike)) {
                        continue;
                    }
                }
                // CR 510.1a: Only creatures with power > 0 assign combat damage.
                let power_pos = view
                    .power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.derived.power.is_positive());
                if !power_pos {
                    continue;
                }
                // CR 510.1c: A blocked attacker with no remaining blockers assigns no damage unless it has trample.
                let has_living_blocker = combat.blockers().any(|b| {
                    b.attackers().contains(&c.object())
                        && evaluated_pre
                            .get(b.combatant().object())
                            .is_some_and(|bv| bv.zone == ObjectZone::Battlefield)
                });
                if row.block_status() == crate::combat::BlockStatus::Blocked
                    && !has_living_blocker
                    && !view.has_keyword(KeywordAbility::Trample)
                {
                    continue;
                }
                combatants.push(c.object());
            }
            for row in combat.blockers() {
                let c = row.combatant();
                if !next.current_damage_combatant(&evaluated_pre, c) {
                    continue;
                }
                let Some(view) = evaluated_pre.get(c.object()) else {
                    continue;
                };
                if any_first_strike
                    && !Self::has_effective_first_strike(combat, &evaluated_pre, view, c.object())
                {
                    continue;
                }
                if !any_first_strike
                    && !turn.position().last_strike_damage
                    && view.has_keyword(KeywordAbility::LastStrike)
                    && !view.has_keyword(KeywordAbility::DoubleStrike)
                    && !view.has_keyword(KeywordAbility::TripleStrike)
                {
                    continue;
                }
                if turn.position().last_strike_damage {
                    let had_first_strike =
                        combat.first_strike_participants().get(&c.object()) == Some(&c);
                    let had_last_strike =
                        combat.last_strike_participants().get(&c.object()) == Some(&c);
                    let has_triple = view.has_keyword(KeywordAbility::TripleStrike)
                        || (view.has_keyword(KeywordAbility::DoubleStrike)
                            && view.has_keyword(KeywordAbility::LastStrike));
                    let has_last_strike = view.has_keyword(KeywordAbility::LastStrike);
                    if !has_triple && !(had_last_strike && (!had_first_strike || has_last_strike)) {
                        continue;
                    }
                }
                let power_pos = view
                    .power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.derived.power.is_positive());
                if !power_pos {
                    continue;
                }
                combatants.push(c.object());
            }
            let cause = EventCause::StepBegan {
                position: turn.position(),
            };
            for id in combatants {
                next.turn_face_up_if_pending_before_event(
                    id,
                    crate::face_down::TurnFaceUpBeforeEventKind::AssignOrDealDamage,
                    cause.clone(),
                    &mut pre_append,
                )?;
            }
        }
        if !turn.position().additional_damage {
            let evaluated = next.evaluated_characteristics()?;
            let first_participants: BTreeMap<ObjectId, crate::combat::Combatant> = {
                let combat = next.combat.as_ref().ok_or(CombatError::InvalidContext)?;
                combat
                    .attackers()
                    .map(|row| row.combatant())
                    .chain(combat.blockers().map(|row| row.combatant()))
                    .filter(|&source| {
                        next.current_damage_combatant(&evaluated, source)
                            && evaluated.get(source.object()).is_some_and(|view| {
                                Self::has_effective_first_strike(
                                    combat,
                                    &evaluated,
                                    view,
                                    source.object(),
                                )
                            })
                    })
                    .map(|source| (source.object(), source))
                    .collect()
            };
            let combat = next.combat.as_mut().ok_or(CombatError::InvalidContext)?;
            combat.begin_first_strike(first_participants);
        }
        if !turn.position().last_strike_damage {
            let evaluated = next.evaluated_characteristics()?;
            let last_participants: BTreeMap<ObjectId, crate::combat::Combatant> = {
                let combat = next.combat.as_ref().ok_or(CombatError::InvalidContext)?;
                combat
                    .attackers()
                    .map(|row| row.combatant())
                    .chain(combat.blockers().map(|row| row.combatant()))
                    .filter(|&source| {
                        next.current_damage_combatant(&evaluated, source)
                            && evaluated.get(source.object()).is_some_and(|view| {
                                view.has_keyword(KeywordAbility::LastStrike)
                                    || view.has_keyword(KeywordAbility::TripleStrike)
                            })
                    })
                    .map(|source| (source.object(), source))
                    .collect()
            };
            let combat = next.combat.as_mut().ok_or(CombatError::InvalidContext)?;
            combat.begin_last_strike(last_participants);
        }
        next.advance_damage_assignment_actors(turn, actors, vec![], vec![], pre_append)
    }

    fn advance_damage_assignment_actors(
        mut self,
        turn: &TurnScheduler,
        mut actors: Vec<SeatId>,
        mut selected: Vec<CombatDamageAssignment>,
        mut records: Vec<CombatAssignmentRecord>,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let position = turn.position();
        self.pending_work = None;
        let evaluated = self.evaluated_characteristics()?;
        while !actors.is_empty() {
            let actor = actors.remove(0);
            let domains = self.combat_damage_domains(&evaluated, actor, position)?;
            if domains.is_empty() {
                continue;
            }
            if domains.iter().any(|domain| domain.recipients().len() > 1) {
                let frame = CombatDecision::DamageAssignments(DamageAssignmentsDecision::new(
                    self.revision,
                    actor,
                    position,
                    domains,
                ));
                self.pending_work = Some(PendingWork::Combat(CombatCursor {
                    attack_payment: None,
                    block_payment: None,
                    frame: frame.clone(),
                    remaining_actors: actors,
                    staged_attacks: vec![],
                    staged_blocks: vec![],
                    attack_before: None,
                    assignments: selected,
                }));
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::Combat(frame),
                        journal: DamageJournal::default(),
                        declarations: vec![],
                        assignments: records,
                        draws: DrawJournal::default(),
                    },
                    append,
                ));
            }
            let assignments: Vec<_> = domains
                .into_iter()
                .map(|domain| CombatDamageAssignment {
                    source: domain.source(),
                    target: domain.recipients()[0],
                    amount: domain.power().clone(),
                })
                .collect();
            selected.extend(assignments.iter().cloned());
            self.emit_combat_assignments(
                turn,
                actor,
                AssignmentOrigin::Forced,
                &assignments,
                &mut append,
            )?;
            records.push(CombatAssignmentRecord {
                player: actor,
                origin: AssignmentOrigin::Forced,
                assignments,
            });
        }
        if selected.is_empty() {
            let completion = self.combat_damage_completion(position);
            return Ok(RuleProgress::new(
                self,
                RuleResult::Complete {
                    checks: CheckJournal::default(),
                    completion: RuleCompletion::TurnWork(completion),
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: records,
                    permanent_entry: None,
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        let inputs = selected
            .into_iter()
            .map(|row| {
                Ok(DamageInput {
                    source: self.combat_damage_source_at(&evaluated, row.source)?,
                    target: row.target,
                    amount: row.amount,
                })
            })
            .collect::<Result<Vec<_>, EffectError>>()?;
        let mut journal = DamageJournal::default();
        self.install_damage_batch(
            DamageOrigin::Combat { position },
            DamageKind::Combat,
            inputs,
            &mut journal,
        )?;
        if self.pending_work.is_none() {
            let completion = self.combat_damage_completion(position);
            return Ok(RuleProgress::new(
                self,
                RuleResult::Complete {
                    checks: CheckJournal::default(),
                    completion: RuleCompletion::TurnWork(completion),
                    journal,
                    declarations: vec![],
                    assignments: records,
                    permanent_entry: None,
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        self.progress_rules(journal, vec![], records, DrawJournal::default(), append)
    }

    pub(super) fn combat_damage_completion(
        &self,
        position: crate::turn::TurnPosition,
    ) -> WorkCompleted {
        let Some(combat) = self.combat.as_ref() else {
            return WorkCompleted::CombatDamage {
                additional_step_required: false,
            };
        };
        match Self::combat_damage_stage(combat, position) {
            CombatDamageStage::FirstStrike => WorkCompleted::CombatDamage {
                additional_step_required: true,
            },
            CombatDamageStage::Regular => {
                if !combat.last_strike_participants().is_empty() {
                    WorkCompleted::CombatDamageLastStrikeRequired
                } else {
                    WorkCompleted::CombatDamage {
                        additional_step_required: false,
                    }
                }
            }
            CombatDamageStage::LastStrike => WorkCompleted::CombatDamage {
                additional_step_required: false,
            },
        }
    }

    fn emit_combat_assignments(
        &mut self,
        turn: &TurnScheduler,
        actor: SeatId,
        origin: AssignmentOrigin,
        assignments: &[CombatDamageAssignment],
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if assignments.is_empty() {
            return Ok(());
        }
        let before = self.rules_snapshot(Some(turn))?;
        let view = before.view();
        let calendar = view.turn.ok_or(CombatError::InvalidContext)?;
        if calendar.stage()
            != TurnStage::Work(TurnWork::CombatDamage {
                additional: calendar.position().additional_damage,
            })
            || view.combat.is_none()
        {
            return Err(CombatError::InvalidContext.into());
        }
        self.emit_from(
            EventCause::CombatDamageAssigned {
                position: calendar.position(),
                actor,
                origin,
            },
            &before,
            Some(turn),
            append,
            |_, _, _| {
                Ok(assignments
                    .iter()
                    .cloned()
                    .map(RulesOccurrence::CombatDamageAssigned)
                    .collect())
            },
        )
    }

    pub(super) fn resume_combat_damage_assignments(
        &self,
        expected: u64,
        frame: &DamageAssignmentsDecision,
        actor: SeatId,
        rows: Vec<CombatDamageAssignment>,
        turn: &TurnScheduler,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.require_damage_work(turn)?;
        let Some(PendingWork::Combat(cursor)) = self.pending_work.as_ref() else {
            return Err(CombatError::WrongFrame.into());
        };
        if cursor.frame != CombatDecision::DamageAssignments(frame.clone()) {
            return Err(CombatError::WrongFrame.into());
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let evaluated = self.evaluated_characteristics()?;
        let reconstructed = DamageAssignmentsDecision::new(
            self.revision,
            actor,
            turn.position(),
            self.combat_damage_domains(&evaluated, actor, turn.position())?,
        );
        if &reconstructed != frame {
            return Err(CombatError::WrongFrame.into());
        }
        let assignments = validate_assignments(frame.domains(), rows)?;
        let mut selected = cursor.assignments.clone();
        selected.extend(assignments.iter().cloned());
        let remaining = cursor.remaining_actors.clone();
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        next.emit_combat_assignments(
            turn,
            actor,
            AssignmentOrigin::PlayerReply,
            &assignments,
            &mut append,
        )?;
        next.advance_damage_assignment_actors(
            turn,
            remaining,
            selected,
            vec![CombatAssignmentRecord {
                player: actor,
                origin: AssignmentOrigin::PlayerReply,
                assignments,
            }],
            append,
        )
    }
}

impl EffectWindow {
    /// Whether `object` assigns combat damage as though its negative power were positive
    /// via `CombatTargetRule::AssignCombatDamageAsPositivePower` (CR 510.1a, e.g. Loot, the Anomaly).
    fn assigns_combat_damage_as_positive_power(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
    ) -> bool {
        evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.controller.is_some_and(|ctrl| {
                    perm.active_battlefield_rules().any(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                selector,
                                rule: crate::characteristics::CombatTargetRule::AssignCombatDamageAsPositivePower,
                                ..
                            } if crate::characteristics::selector_matches_permanent(
                                self.window.cards(),
                                evaluated,
                                perm.object,
                                ctrl,
                                selector,
                                object,
                                &self.name_rules,
                            )
                        )
                    })
                })
        }) || self.temporary_rules.iter().any(|active| {
            matches!(
                self.active_temporary_static(active, evaluated),
                Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::AssignCombatDamageAsPositivePower,
                    ..
                }) if crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    object,
                    &self.name_rules,
                )
            )
        })
    }
}
