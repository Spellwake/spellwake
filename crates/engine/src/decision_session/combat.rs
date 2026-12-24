//! Domain 3: Structured interactive combat declaration and combat damage/trample
//! allocation queries owned directly by `crates/engine`.
use super::{DecisionSession, types::*};
use crate::{
    combat::{
        AttackCost, AttackDeclaration, AttackersDecision, BlockDeclaration, BlockersDecision,
        CombatDamageAssignment, CombatDecision, CombatError, DamageAssignmentsDecision,
    },
    damage::DamageRecipient,
    effects::EffectError,
    game::{DecisionReply, GameCommand, GameError, GameInput, RuleFrame},
    object_identity::ObjectId,
    targets::TargetRef,
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

impl DecisionSession<'_> {
    /// Evaluate the active combat declaration decision (`Attackers` or `Blockers`),
    /// returning structured legal options, banding, Menace deficits, remaining caps,
    /// combat taxes, and explicit reasons alongside `can_submit`.
    ///
    /// When `draft` is `None`, evaluates the empty/initial declaration state so callers
    /// can inspect `requires_declaration`, legal attackers/blockers, and remaining caps
    /// without speculative `advance` probing outside `crates/engine`.
    pub fn query_combat_declaration(
        &self,
        draft: Option<CombatDeclarationDraft<'_>>,
    ) -> Result<Option<CombatDeclarationQuery>, DecisionSessionError> {
        let Some(pending) = self.state.pending_decision() else {
            return Ok(None);
        };
        if pending.chooser() != self.actor {
            return Ok(None);
        }
        match pending.frame() {
            RuleFrame::Combat(CombatDecision::Attackers(frame)) if frame.payment().is_none() => {
                let (assignments, bands): (&[AttackDeclaration], &[Vec<ObjectId>]) = match draft {
                    Some(CombatDeclarationDraft::Attackers { assignments, bands }) => {
                        (assignments, bands)
                    }
                    Some(CombatDeclarationDraft::Blockers { .. }) => return Ok(None),
                    None => (&[], &[]),
                };
                self.evaluate_attackers(pending.id(), frame, assignments, bands)
                    .map(Some)
            }
            RuleFrame::Combat(CombatDecision::Blockers(frame)) if frame.payment().is_none() => {
                let assignments: &[BlockDeclaration] = match draft {
                    Some(CombatDeclarationDraft::Blockers { assignments }) => assignments,
                    Some(CombatDeclarationDraft::Attackers { .. }) => return Ok(None),
                    None => &[],
                };
                self.evaluate_blockers(pending.id(), frame, assignments)
                    .map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Query authoritative combat damage & trample allocation constraints for the active
    /// `DamageAssignments` decision, optionally validating a candidate `draft`.
    pub fn query_combat_damage(
        &self,
        draft: Option<&[CombatDamageAssignment]>,
    ) -> Result<Option<CombatDamageQuery>, DecisionSessionError> {
        let Some(pending) = self.state.pending_decision() else {
            return Ok(None);
        };
        if pending.chooser() != self.actor {
            return Ok(None);
        }
        let RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) = pending.frame() else {
            return Ok(None);
        };
        Ok(Some(evaluate_combat_damage(frame, draft)))
    }

    fn evaluate_attackers(
        &self,
        decision_id: crate::game::DecisionId,
        frame: &AttackersDecision,
        assignments: &[AttackDeclaration],
        bands: &[Vec<ObjectId>],
    ) -> Result<CombatDeclarationQuery, DecisionSessionError> {
        let defenders: Vec<TargetRef> = frame
            .defenders()
            .iter()
            .copied()
            .map(TargetRef::Player)
            .chain(
                frame
                    .planeswalkers()
                    .iter()
                    .chain(frame.battles())
                    .copied()
                    .map(TargetRef::Object),
            )
            .collect();

        let staged = self.state.execution().has_staged_team_combat_declarations();
        let requires_declaration = (frame.has_attack_requirements() || staged)
            && match self.state.advance(GameInput {
                basis: self.state.basis().clone(),
                actor: self.actor,
                command: GameCommand::Reply {
                    decision: decision_id,
                    choice: DecisionReply::DeclareAttackers(Vec::new()),
                },
            }) {
                Ok(_) => false,
                Err(cause) if is_probe_resource_failure(&cause) => {
                    return Err(DecisionSessionError::Native(Box::new(cause)));
                }
                Err(GameError::Effect(EffectError::Combat(CombatError::IllegalAttacker))) => true,
                Err(_) => false,
            };

        let mut legal_attackers = Vec::with_capacity(frame.eligible_attackers().len());
        for &id in frame.eligible_attackers() {
            let mut offered = Vec::new();
            let mut costs = BTreeMap::new();
            for &target in &defenders {
                if frame
                    .forbidden_defenders()
                    .get(&id)
                    .is_some_and(|d| d.contains(&target))
                    || frame
                        .required_attacks()
                        .get(&id)
                        .is_some_and(|d| !d.contains(&target))
                {
                    continue;
                }
                if let Some(cost) = frame.attacker_cost(id, target) {
                    costs.insert(target, cost.clone());
                } else if let Some(cost) = frame.defender_costs().get(&target) {
                    costs.insert(target, cost.clone());
                }
                offered.push(target);
            }
            legal_attackers.push(LegalAttackerOption {
                attacker: id,
                defenders: offered,
                banding: frame.banding_attackers().contains(&id),
                band_qualities: frame.band_qualities(id).collect(),
                bands_with_other: frame.bands_with_other(id).collect(),
                required: requires_declaration && frame.required_attacks().contains_key(&id),
                costs,
            });
        }

        let mut reasons = Vec::new();
        let mut seen_attackers = BTreeSet::new();
        let mut defender_counts: BTreeMap<TargetRef, usize> = BTreeMap::new();
        let mut total_tax = AttackCost::default();
        let eligible_set: BTreeSet<ObjectId> = frame.eligible_attackers().iter().copied().collect();
        let valid_defenders: BTreeSet<TargetRef> = defenders.iter().copied().collect();

        for row in assignments {
            if !seen_attackers.insert(row.attacker) {
                reasons.push(CombatDeclarationReason::DuplicateAttacker(row.attacker));
            }
            if !eligible_set.contains(&row.attacker) {
                reasons.push(CombatDeclarationReason::IllegalAttacker(row.attacker));
            }
            let target = match row.defending_planeswalker {
                Some(pw) => TargetRef::Object(pw),
                None => TargetRef::Player(row.defender),
            };
            if !valid_defenders.contains(&target)
                || frame
                    .forbidden_defenders()
                    .get(&row.attacker)
                    .is_some_and(|d| d.contains(&target))
            {
                reasons.push(CombatDeclarationReason::IllegalDefender {
                    attacker: row.attacker,
                    defender: target,
                });
            }
            *defender_counts.entry(target).or_insert(0) += 1;
            if let Some(cost) = frame.defender_costs().get(&target) {
                total_tax.add(cost);
            }
            if let Some(cost) = frame.attacker_cost(row.attacker, target) {
                total_tax.add(cost);
            }
        }

        let max_attackers = if frame.single_attacker() {
            Some(1)
        } else {
            frame.remaining_attack_limit()
        };
        if let Some(max) = max_attackers
            && seen_attackers.len() > max
        {
            reasons.push(CombatDeclarationReason::AttackerCapExceeded {
                assigned: seen_attackers.len(),
                maximum: max,
            });
        }

        let mut defender_limits = BTreeMap::new();
        for (target, limit) in frame.remaining_defender_limits() {
            let assigned = defender_counts.get(&target).copied().unwrap_or(0);
            if assigned > limit {
                reasons.push(CombatDeclarationReason::DefenderCapExceeded {
                    defender: target,
                    assigned,
                    maximum: limit,
                });
            }
            defender_limits.insert(target, limit.saturating_sub(assigned));
        }
        for &seat in frame.capped_defenders() {
            let target = TargetRef::Player(seat);
            let assigned = defender_counts.get(&target).copied().unwrap_or(0);
            if assigned > 1 {
                reasons.push(CombatDeclarationReason::DefenderCapExceeded {
                    defender: target,
                    assigned,
                    maximum: 1,
                });
            }
            defender_limits
                .entry(target)
                .and_modify(|rem| *rem = (*rem).min(1usize.saturating_sub(assigned)))
                .or_insert(1usize.saturating_sub(assigned));
        }

        if let Some(forbid_odd) = frame.forbidden_attack_parity()
            && !seen_attackers.is_empty()
            && (seen_attackers.len() % 2 == 1) == forbid_odd
        {
            reasons.push(CombatDeclarationReason::ForbiddenAttackParity {
                forbid_odd,
                assigned: seen_attackers.len(),
            });
        }

        // Validate bands individually so the caller gets exact invalid band indices.
        let mut invalid_bands = Vec::new();
        for (idx, band) in bands.iter().enumerate() {
            if frame
                .validate_bands(assignments, std::slice::from_ref(band))
                .is_err()
            {
                invalid_bands.push(idx);
                reasons.push(CombatDeclarationReason::BandInvalid { band_index: idx });
            }
        }
        if invalid_bands.is_empty()
            && !bands.is_empty()
            && frame.validate_bands(assignments, bands).is_err()
        {
            reasons.push(CombatDeclarationReason::BandInvalid { band_index: 0 });
        }
        let banding = Some(BandingValidation {
            valid: invalid_bands.is_empty() && frame.validate_bands(assignments, bands).is_ok(),
            band_count: bands.len(),
            invalid_bands,
        });

        // Final authoritative engine check (covers team staged requirements, complex
        // multi-requirement maximization, and combat object payment feasibility).
        let choice = if bands.is_empty() {
            DecisionReply::DeclareAttackers(assignments.to_vec())
        } else {
            DecisionReply::DeclareBandedAttackers {
                attackers: assignments.to_vec(),
                bands: bands.to_vec(),
            }
        };
        let mut tax_payable = true;
        let can_submit = match self.state.advance(GameInput {
            basis: self.state.basis().clone(),
            actor: self.actor,
            command: GameCommand::Reply {
                decision: decision_id,
                choice,
            },
        }) {
            Ok(_) => true,
            Err(cause) if is_probe_resource_failure(&cause) => {
                return Err(DecisionSessionError::Native(Box::new(cause)));
            }
            Err(GameError::Effect(EffectError::InvalidCastResource)) => {
                tax_payable = false;
                reasons.push(CombatDeclarationReason::UnpayableCombatTax);
                false
            }
            Err(GameError::Effect(EffectError::Combat(err))) => {
                if reasons.is_empty() {
                    match err {
                        CombatError::DuplicateAttacker => {
                            if let Some(first) = assignments.first() {
                                reasons.push(CombatDeclarationReason::DuplicateAttacker(
                                    first.attacker,
                                ));
                            }
                        }
                        CombatError::IllegalDefender => {
                            if let Some(first) = assignments.first() {
                                let target = first
                                    .defending_planeswalker
                                    .map_or(TargetRef::Player(first.defender), TargetRef::Object);
                                reasons.push(CombatDeclarationReason::IllegalDefender {
                                    attacker: first.attacker,
                                    defender: target,
                                });
                            }
                        }
                        _ => reasons.push(CombatDeclarationReason::AttackRequirementUnsatisfied),
                    }
                }
                false
            }
            Err(_) => false,
        };

        let remaining_caps = RemainingCombatCaps {
            max_attackers: max_attackers.map(|m| m.saturating_sub(seen_attackers.len())),
            max_blockers: None,
            defender_limits,
            blocker_limits: BTreeMap::new(),
        };
        let taxes = CombatTaxSummary {
            generic: total_tax.generic,
            white_phyrexian: total_tax.white_phyrexian,
            life: total_tax.life,
            extra_cost_count: total_tax.extra_costs.len(),
            payable: tax_payable,
        };

        Ok(CombatDeclarationQuery {
            kind: CombatDeclarationKind::Attackers,
            chooser: self.actor,
            can_submit,
            requires_declaration,
            reasons,
            menace_deficits: Vec::new(),
            banding,
            remaining_caps,
            taxes,
            legal_attackers,
            legal_blockers: Vec::new(),
        })
    }

    fn evaluate_blockers(
        &self,
        decision_id: crate::game::DecisionId,
        frame: &BlockersDecision,
        assignments: &[BlockDeclaration],
    ) -> Result<CombatDeclarationQuery, DecisionSessionError> {
        let mandatory: BTreeSet<ObjectId> = frame.mandatory_blockers().collect();
        let mut legal_blockers = Vec::with_capacity(frame.eligible_blockers().len());
        for &id in frame.eligible_blockers() {
            let legal_attackers = frame.legal_attackers(id).to_vec();
            let maximum_blocks = frame.maximum_blocks(id).min(legal_attackers.len());
            legal_blockers.push(LegalBlockerOption {
                blocker: id,
                attackers: legal_attackers,
                maximum_blocks,
                required: mandatory.contains(&id),
                free_single_block: frame
                    .free_single_block()
                    .filter(|choice| choice.blocker == id)
                    .map(|choice| choice.attacker),
            });
        }

        let mut reasons = Vec::new();
        let mut seen_pairs = BTreeSet::new();
        let mut per_blocker_count: BTreeMap<ObjectId, usize> = BTreeMap::new();
        let mut per_attacker_count: BTreeMap<ObjectId, usize> = BTreeMap::new();
        let eligible_set: BTreeSet<ObjectId> = frame.eligible_blockers().iter().copied().collect();

        for row in assignments {
            if !seen_pairs.insert((row.blocker, row.attacker)) {
                reasons.push(CombatDeclarationReason::DuplicateBlocker {
                    blocker: row.blocker,
                });
            }
            let count = per_blocker_count.entry(row.blocker).or_insert(0);
            *count += 1;
            if *count > frame.maximum_blocks(row.blocker) {
                reasons.push(CombatDeclarationReason::DuplicateBlocker {
                    blocker: row.blocker,
                });
            }
            if !eligible_set.contains(&row.blocker) {
                reasons.push(CombatDeclarationReason::IllegalBlocker(row.blocker));
            } else if !frame.legal_attackers(row.blocker).contains(&row.attacker) {
                reasons.push(CombatDeclarationReason::IllegalBlockTarget {
                    blocker: row.blocker,
                    attacker: row.attacker,
                });
            }
            *per_attacker_count.entry(row.attacker).or_insert(0) += 1;
        }

        let max_blockers = if frame.single_blocker() {
            Some(1)
        } else {
            frame.remaining_block_limit()
        };
        if let Some(max) = max_blockers
            && per_blocker_count.len() > max
        {
            reasons.push(CombatDeclarationReason::BlockerCapExceeded {
                assigned: per_blocker_count.len(),
                maximum: max,
            });
        }

        // Menace / group minimums + staged minimums.
        let mut menace_deficits = Vec::new();
        for (attacker, required) in frame.group_minimums() {
            let assigned = per_attacker_count.get(&attacker).copied().unwrap_or(0);
            if assigned > 0 && assigned < required {
                menace_deficits.push(MenaceDeficit {
                    attacker,
                    required,
                    assigned,
                    missing: required - assigned,
                });
                reasons.push(CombatDeclarationReason::MenaceDeficit {
                    attacker,
                    required,
                    assigned,
                });
            }
        }
        for attacker in frame.staged_attackers() {
            if !per_attacker_count.contains_key(&attacker) {
                reasons.push(CombatDeclarationReason::StagedMinimumUnsatisfied { attacker });
            }
        }

        // Per-attacker blocker caps (e.g. Stalking Tiger / single-blocker limit).
        let mut blocker_limits = BTreeMap::new();
        for &attacker in frame.attackers() {
            if let Some(cap) = frame.blocker_limit(attacker) {
                let assigned = per_attacker_count.get(&attacker).copied().unwrap_or(0);
                if assigned > cap {
                    reasons.push(CombatDeclarationReason::AttackerBlockerCapExceeded {
                        attacker,
                        assigned,
                        maximum: cap,
                    });
                }
                blocker_limits.insert(attacker, cap.saturating_sub(assigned));
            }
        }

        // Authoritative engine check for team requirements, combat taxes, and object payments.
        let mut tax_payable = true;
        let can_submit = match self.state.advance(GameInput {
            basis: self.state.basis().clone(),
            actor: self.actor,
            command: GameCommand::Reply {
                decision: decision_id,
                choice: DecisionReply::DeclareBlockers(assignments.to_vec()),
            },
        }) {
            Ok(_) => true,
            Err(cause) if is_probe_resource_failure(&cause) => {
                return Err(DecisionSessionError::Native(Box::new(cause)));
            }
            Err(GameError::Effect(EffectError::InvalidCastResource)) => {
                tax_payable = false;
                reasons.push(CombatDeclarationReason::UnpayableCombatTax);
                false
            }
            Err(GameError::Effect(EffectError::Combat(_))) => {
                if reasons.is_empty() {
                    reasons.push(CombatDeclarationReason::BlockRequirementUnsatisfied);
                }
                false
            }
            Err(_) => false,
        };

        let remaining_caps = RemainingCombatCaps {
            max_attackers: None,
            max_blockers: max_blockers.map(|m| m.saturating_sub(per_blocker_count.len())),
            defender_limits: BTreeMap::new(),
            blocker_limits,
        };

        Ok(CombatDeclarationQuery {
            kind: CombatDeclarationKind::Blockers,
            chooser: self.actor,
            can_submit,
            requires_declaration: frame.has_satisfiable_block_requirements(),
            reasons,
            menace_deficits,
            banding: None,
            remaining_caps,
            taxes: CombatTaxSummary {
                payable: tax_payable,
                ..CombatTaxSummary::default()
            },
            legal_attackers: Vec::new(),
            legal_blockers,
        })
    }
}

fn suggest_source_damage(
    domain: &crate::combat::DamageAssignmentDomain,
) -> Vec<CombatDamageAssignment> {
    if !domain.power().is_positive() || domain.recipients().is_empty() {
        return Vec::new();
    }
    if domain.single_recipient_only() || domain.alternative().is_some() {
        let first = if let Some(route) = domain.alternative() {
            route
                .ordinary
                .first()
                .or_else(|| route.unblocked.first())
                .copied()
        } else {
            domain.recipients().first().copied()
        };
        return first
            .map(|target| {
                vec![CombatDamageAssignment {
                    source: domain.source(),
                    target,
                    amount: domain.power().clone(),
                }]
            })
            .unwrap_or_default();
    }
    if domain.trample_lethal().is_empty() {
        return vec![CombatDamageAssignment {
            source: domain.source(),
            target: domain.recipients()[0],
            amount: domain.power().clone(),
        }];
    }
    let mut left = domain.power().clone();
    let mut out = Vec::new();
    let mut defender_target = domain
        .recipients()
        .iter()
        .copied()
        .find(|r| matches!(r, DamageRecipient::Player(_)));
    if defender_target.is_none() {
        defender_target = domain.recipients().iter().copied().find(|r| {
            matches!(
                r,
                DamageRecipient::Planeswalker(_) | DamageRecipient::Battle(_)
            )
        });
    }
    for &recipient in domain.recipients() {
        if !left.is_positive() {
            break;
        }
        let blocker_id = match recipient {
            DamageRecipient::Creature(id) => Some(id),
            DamageRecipient::Planeswalker(id)
                if matches!(defender_target, Some(DamageRecipient::Player(_))) =>
            {
                Some(id)
            }
            _ => None,
        };
        if let Some(id) = blocker_id
            && let Some(floor) = domain.trample_lethal().get(&id)
            && floor.is_positive()
        {
            let given = if floor < &left {
                floor.clone()
            } else {
                left.clone()
            };
            if given.is_positive() {
                out.push(CombatDamageAssignment {
                    source: domain.source(),
                    target: recipient,
                    amount: given.clone(),
                });
                left = left.minus(&given);
            }
        }
    }
    if left.is_positive() {
        let target = defender_target.unwrap_or(domain.recipients()[0]);
        if let Some(existing) = out.iter_mut().find(|row| row.target == target) {
            existing.amount = existing.amount.plus(&left);
        } else {
            out.push(CombatDamageAssignment {
                source: domain.source(),
                target,
                amount: left,
            });
        }
    }
    out
}

fn evaluate_combat_damage(
    frame: &DamageAssignmentsDecision,
    draft: Option<&[CombatDamageAssignment]>,
) -> CombatDamageQuery {
    let sources: Vec<CombatDamageSourceConstraint> = frame
        .domains()
        .iter()
        .map(|d| CombatDamageSourceConstraint {
            source: d.source(),
            power: d.power().clone(),
            recipients: d.recipients().to_vec(),
            single_recipient_only: d.single_recipient_only(),
            alternative: d.alternative().cloned(),
            trample_lethal: d.trample_lethal().clone(),
        })
        .collect();
    let suggested_assignments: Vec<CombatDamageAssignment> = frame
        .domains()
        .iter()
        .flat_map(suggest_source_damage)
        .collect();

    let draft_validation = draft.map(|selected| {
        let mut reasons = Vec::new();
        let mut trample_deficits = Vec::new();
        let mut pairs = BTreeSet::new();
        let mut assigned_totals: BTreeMap<ObjectId, RulesInteger> = BTreeMap::new();

        for row in selected {
            if !row.amount.is_positive() {
                reasons.push(CombatDamageReason::InvalidAmount(row.source));
            }
            let Some(domain) = frame.domains().iter().find(|d| d.source() == row.source) else {
                reasons.push(CombatDamageReason::IllegalSource(row.source));
                continue;
            };
            if !domain.recipients().contains(&row.target) {
                reasons.push(CombatDamageReason::IllegalRecipient {
                    source: row.source,
                    recipient: row.target,
                });
            }
            if !pairs.insert((row.source, row.target)) {
                reasons.push(CombatDamageReason::DuplicateAssignment {
                    source: row.source,
                    recipient: row.target,
                });
            }
            let total = assigned_totals
                .entry(row.source)
                .or_insert_with(|| RulesInteger::from(0));
            *total = total.plus(&row.amount);
        }

        let mut remaining_damage = BTreeMap::new();
        for domain in frame.domains() {
            let assigned = assigned_totals
                .get(&domain.source())
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0));
            let remaining = domain.power().minus(&assigned);
            remaining_damage.insert(domain.source(), remaining);
            if &assigned != domain.power() {
                reasons.push(CombatDamageReason::IncorrectTotal {
                    source: domain.source(),
                    expected: domain.power().clone(),
                    assigned: assigned.clone(),
                });
            }

            let source_rows: Vec<&CombatDamageAssignment> = selected
                .iter()
                .filter(|r| r.source == domain.source())
                .collect();

            if let Some(route) = domain.alternative() {
                let uses_unblocked = source_rows
                    .iter()
                    .all(|r| route.unblocked.contains(&r.target))
                    && route.loyalty.as_ref().is_none_or(|floor| {
                        !floor.is_positive()
                            || source_rows.iter().any(|r| {
                                !matches!(r.target, DamageRecipient::Player(_))
                                    && &r.amount >= floor
                            })
                    });
                if uses_unblocked {
                    continue;
                }
                if !source_rows
                    .iter()
                    .all(|r| route.ordinary.contains(&r.target))
                {
                    reasons.push(CombatDamageReason::MixedUnblockedAndOrdinaryRoute(
                        domain.source(),
                    ));
                }
            }

            if !domain.trample_lethal().is_empty()
                && source_rows.iter().any(|r| {
                    matches!(
                        r.target,
                        DamageRecipient::Player(_)
                            | DamageRecipient::Planeswalker(_)
                            | DamageRecipient::Battle(_)
                    )
                })
            {
                let reaches_player = source_rows
                    .iter()
                    .any(|r| matches!(r.target, DamageRecipient::Player(_)));
                for (&blocker, minimum) in domain.trample_lethal() {
                    let walker = DamageRecipient::Planeswalker(blocker);
                    let target = if domain.recipients().contains(&walker) {
                        if !reaches_player {
                            continue;
                        }
                        walker
                    } else {
                        DamageRecipient::Creature(blocker)
                    };
                    let got = source_rows
                        .iter()
                        .find(|r| r.target == target)
                        .map_or_else(|| RulesInteger::from(0), |r| r.amount.clone());
                    if minimum.is_positive() && got < *minimum {
                        let missing = minimum.minus(&got);
                        trample_deficits.push(TrampleDeficit {
                            source: domain.source(),
                            blocker,
                            required: minimum.clone(),
                            assigned: got.clone(),
                            missing,
                        });
                        reasons.push(CombatDamageReason::InsufficientTrample {
                            source: domain.source(),
                            blocker,
                            required: minimum.clone(),
                            assigned: got,
                        });
                    }
                }
            }

            if domain.single_recipient_only() && source_rows.len() > 1 {
                reasons.push(CombatDamageReason::SingleRecipientOnlyViolation(
                    domain.source(),
                ));
            }
        }

        CombatDamageDraftValidation {
            can_submit: reasons.is_empty(),
            assigned_totals,
            remaining_damage,
            trample_deficits,
            reasons,
        }
    });

    CombatDamageQuery {
        chooser: frame.chooser(),
        sources,
        suggested_assignments,
        draft: draft_validation,
    }
}
