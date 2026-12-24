//! Unstable Augment activated ability from hand and Host combination.
use super::*;
use crate::characteristics::PrintedStat;
use crate::program::{
    AugmentDef, AugmentHeader, BodyTarget, CardType, CardTypeMask, ControllerFilter,
    ExecutableBody, Instruction, ObjectClause, ObjectFilter, ProgramKind, Supertype, SupertypeMask,
    TargetZone, TriggerEvent, TriggeredAbility, TriggeredAbilityId,
};
use crate::toolbox::{MutateObjectSpec, ObjectMutation, ObjectQuery, OrientationOp};

fn augment_host_filter() -> ObjectFilter {
    let mut clause = ObjectClause::any();
    clause.required_types = CardTypeMask::CREATURE;
    clause.required_supertypes = SupertypeMask::HOST;
    clause.controller = ControllerFilter::You;
    ObjectFilter::Clause(clause)
}

fn augment_body() -> ExecutableBody {
    ExecutableBody::new(
        BodyTarget::Object {
            zone: TargetZone::Battlefield,
            filter: augment_host_filter(),
        },
        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Targets,
            ObjectMutation::Orientation(OrientationOp::Augment),
        )))],
    )
}

fn is_etb_trigger(ability: &TriggeredAbility) -> bool {
    matches!(&*ability.condition.event, TriggerEvent::Enters { .. })
}

/// Combine a Host creature's [`Program`] with an Augment card's [`Program`] and [`AugmentDef`].
///
/// Unstable Augment rules:
/// - Characteristics (card types, supertypes, subtypes, colors, keywords, static/replacement/other
///   abilities) are combined from both cards.
/// - Power and toughness deltas from `aug` are added to the host's printed P/T.
/// - The host's ETB trigger header is replaced by `aug.header` (either a new trigger condition
///   or an activated ability cost), retaining the host's effect body.
pub(super) fn combine_augment_with_host(
    host: &Program,
    augment: &Program,
    aug: &AugmentDef,
) -> Result<Program, EffectError> {
    let mut result = host.with_component_abilities(augment)?;
    result.augment = None;
    result
        .printed_keywords
        .remove(&crate::characteristics::KeywordAbility::Augment);

    result.card_types.extend(&augment.card_types);
    result.supertypes.extend(&augment.supertypes);
    result.creature_subtypes.extend(&augment.creature_subtypes);
    result.artifact_subtypes.extend(&augment.artifact_subtypes);
    result
        .enchantment_subtypes
        .extend(&augment.enchantment_subtypes);
    result.land_subtypes.extend(&augment.land_subtypes);

    // Combine colors if the augment card adds any colors not already on the host.
    let mut merged_colors = host.defined_colors();
    let augment_colors = augment.defined_colors();
    if !augment_colors.is_subset(&merged_colors) {
        merged_colors.extend(augment_colors);
        result.effect_defined_colors = Some(merged_colors);
    }

    // Apply power/toughness deltas to the host's printed P/T.
    if let ProgramKind::Permanent(perm) = &mut result.kind
        && let Some(pt) = &mut perm.printed_pt
    {
        if let PrintedStat::Number(p) = &mut pt.power {
            *p = p.plus(&aug.power_delta);
        }
        if let PrintedStat::Number(t) = &mut pt.toughness {
            *t = t.plus(&aug.toughness_delta);
        }
    }

    // Combine card names when both are present (e.g. "Humming-" + "Dirty Rat" -> "Humming-Dirty Rat").
    if let (Some(aug_name), Some(host_name)) =
        (augment.names.iter().next(), host.names.iter().next())
    {
        let aug_str = aug_name.as_str();
        let host_str = host_name.as_str();
        let combined_str = if aug_str.ends_with('-') {
            format!("{aug_str}{host_str}")
        } else {
            format!("{aug_str} {host_str}")
        };
        if let Ok(name) = spellwake_contracts::names::EnglishCardName::new(combined_str) {
            result.names = spellwake_contracts::names::ObjectNames::single(name);
        }
    }

    // Splice `aug.header` onto the host's ETB trigger body.
    // The host's original triggers occupy the prefix `0..host.triggered.len()` of `result.triggered`.
    let host_trig_count = host.triggered.len().min(result.triggered.len());
    let etb_index = result.triggered[..host_trig_count]
        .iter()
        .position(is_etb_trigger)
        .or_else(|| (host_trig_count > 0).then_some(0));

    if let Some(idx) = etb_index {
        let host_etb = result.triggered.remove(idx);
        let host_body = host_etb.body;
        match &aug.header {
            AugmentHeader::Trigger {
                specs,
                grouping,
                intervening_if,
            } => {
                for spec in specs {
                    let mut cond = spec.clone();
                    if let Some(iv) = intervening_if {
                        cond.intervening_if =
                            Some(crate::toolbox::expr::ConditionExpr::Resolution(iv.clone()));
                    }
                    let id = TriggeredAbilityId(super::mutate::next_component_id(
                        result.triggered.iter().map(|a| a.id.0),
                        host_etb.id.0,
                    )?);
                    result.triggered.push(TriggeredAbility {
                        id,
                        condition: cond,
                        grouping: *grouping,
                        body: host_body.clone(),
                    });
                }
            }
            AugmentHeader::Activated {
                mana_cost,
                source_cost,
                hybrid_symbols,
                extra_costs,
            } => {
                let id = crate::activated::ActivatedAbilityId(super::mutate::next_component_id(
                    result.activated.iter().map(|a| a.id.0),
                    1,
                )?);
                if !hybrid_symbols.is_empty() {
                    result
                        .activation_tables
                        .hybrid_symbols
                        .insert(id, hybrid_symbols.clone());
                }
                if !extra_costs.is_empty() {
                    result
                        .activation_tables
                        .extra_costs
                        .insert(id, extra_costs.clone());
                }
                result.activated.push(crate::activated::ActivatedAbility {
                    id,
                    mana_cost: mana_cost.clone(),
                    source_cost: **source_cost,
                    body: host_body,
                });
            }
        }
    }

    Ok(result)
}

impl EffectWindow {
    /// Activate an Augment card's `Augment <cost>` ability from hand, targeting a Host creature
    /// controlled by `actor` on the battlefield.
    pub fn activate_augment(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        host: ObjectId,
        payment: Option<&ManaPayment>,
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesTransition<Self, ManaPaymentRecord>, EffectError> {
        let revision = self.next_revision(expected)?;
        let card = self
            .window
            .cards()
            .get(source)
            .ok_or(EffectError::UnknownObject)?;
        if card.zone() != ObjectZone::Hand(actor) || card.owner() != actor {
            return Err(EffectError::InvalidCastResource);
        }
        let program = self
            .copiable_program(source)
            .ok_or(EffectError::InconsistentProgram)?;
        let aug = program
            .augment
            .as_ref()
            .ok_or(EffectError::UnknownActivatedAbility)?;

        if !aug.instant_speed {
            crate::actions::validate_main_phase(&self.window, turn, actor)?;
        }

        let evaluated = self.evaluated_characteristics()?;
        let host_obj = self
            .window
            .cards()
            .get(host)
            .ok_or(EffectError::IllegalTarget)?;
        if host_obj.zone() != ObjectZone::Battlefield || host_obj.is_augmented() {
            return Err(EffectError::IllegalTarget);
        }
        let host_view = evaluated.get(host).ok_or(EffectError::IllegalTarget)?;
        if host_view.controller != Some(actor)
            || !host_view.has_type(CardType::Creature)
            || !host_view.current_supertypes.contains(&Supertype::Host)
        {
            return Err(EffectError::IllegalTarget);
        }

        let source_view = evaluated.get(source);
        let body = augment_body();
        if !self.legal_target_kind_in(&body.target, TargetRef::Object(host), actor, &evaluated) {
            return Err(EffectError::IllegalTarget);
        }

        let spend_policy = self.activation_mana_spend_policy(actor, source);
        let spend =
            self.prepare_mana_payment_with_policy(&aug.cost, &spend_policy, payment, actor)?;
        let from_lots = payment.map_or_else(Default::default, |p| p.from_lots.clone());
        let window = self.window.record_targeted_activation(
            self.window.revision(),
            actor,
            card.clone(),
            vec![TargetClause {
                id: TargetClauseId(0),
                minimum: 1,
                maximum: 1,
            }],
            vec![TargetChoice {
                id: TargetId(0),
                clause: TargetClauseId(0),
                target: TargetRef::Object(host),
            }],
        )?;
        let entry = window
            .entries()
            .last()
            .ok_or(EffectError::InconsistentProgram)?
            .id();
        let mut next = Self {
            revision,
            window,
            ..self.clone()
        };
        next.spend_mana_lots(actor, &spend, &[], Some(&from_lots))?;
        next.debit_mana(actor, &spend);
        let mut payload = StackPayload::from_body(body, None);
        if let StackPayload::Instructions(value) = &mut payload
            && let Some(view) = source_view
        {
            value.source_lki = Some(Box::new(view.clone()));
        }
        next.payloads.insert(entry, payload);
        let receipt = ManaPaymentRecord {
            from_lots,
            source: entry,
            payer: actor,
            cost: aug.cost.clone(),
            spend,
            restricted_mana: Vec::new(),
        };
        Ok(RulesTransition::new(next, receipt, RulesJournal::default()))
    }

    /// Execute `OrientationOp::Augment` on resolution of an Augment activated ability:
    /// combine the augment card in hand (`source`) with the targeted host permanent (`host`).
    pub(super) fn augment_host_permanent(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        host: ObjectId,
    ) -> Result<bool, EffectError> {
        let source = match entry.kind() {
            StackKind::ActivatedAbility { source } => source.id(),
            _ => return Ok(false),
        };
        let controller = entry.controller();
        let Some(aug_obj) = self.window.cards().get(source) else {
            return Ok(false);
        };
        if aug_obj.zone() != ObjectZone::Hand(controller) || aug_obj.owner() != controller {
            return Ok(false);
        }
        let Some(host_obj) = self.window.cards().get(host) else {
            return Ok(false);
        };
        if host_obj.zone() != ObjectZone::Battlefield || host_obj.is_augmented() {
            return Ok(false);
        }
        let evaluated = self.evaluated_characteristics()?;
        let Some(host_view) = evaluated.get(host) else {
            return Ok(false);
        };
        if host_view.controller != Some(controller)
            || !host_view.has_type(CardType::Creature)
            || !host_view.current_supertypes.contains(&Supertype::Host)
        {
            return Ok(false);
        }
        let augment_prog = self
            .copiable_program(source)
            .ok_or(EffectError::InconsistentProgram)?
            .clone();
        let aug_def = augment_prog
            .augment
            .as_ref()
            .ok_or(EffectError::InconsistentProgram)?
            .clone();
        let host_base = host_obj
            .base_program(&self.programs)
            .ok_or(EffectError::InconsistentProgram)?
            .clone();
        let combined = combine_augment_with_host(&host_base, &augment_prog, &aug_def)?;
        self.characteristics
            .update_copy_components(host, None, |old| {
                combine_augment_with_host(old, &augment_prog, &aug_def)
            })?;
        self.window.merge_augmented_card(source, host, combined)?;
        Ok(true)
    }
}
