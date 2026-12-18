//! Owned replacement-order continuation for an announced source cost.
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, ZoneReason};

impl EffectWindow {
    pub(super) fn progress_activation_cost(
        mut self,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let Some(PendingWork::ActivationCost(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongPhase);
        };
        if let Some(frame) = work.batch.progress(self.revision)? {
            self.pending_work = Some(PendingWork::ActivationCost(work));
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame,
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                RulesJournal::default(),
            ));
        }
        let source = work.movement_before.id();
        let cause = EventCause::ActivatedAbilityCost {
            entry: work.activation.entry,
            ability: work.activation.ability,
        };
        let exiling = work.activation.source_cost.exiles_source();
        let discarding = work.activation.source_cost.discards_source();
        let action = if exiling {
            crate::program::ZoneActionKind::ExileCost
        } else if discarding {
            crate::program::ZoneActionKind::DiscardCost
        } else {
            crate::program::ZoneActionKind::SacrificeCost
        };
        let reason = match work.activation.source_cost {
            crate::activated::SourceCost::HandDiscardSelf(
                crate::activated::HandDiscardKeyword::Cycling,
            ) => ZoneReason::CycleDiscard {
                player: work.activation.controller,
            },
            crate::activated::SourceCost::HandDiscardSelf(
                crate::activated::HandDiscardKeyword::Transmute,
            ) => ZoneReason::TransmuteDiscard {
                player: work.activation.controller,
            },
            crate::activated::SourceCost::HandDiscardSelf(_) => ZoneReason::Discard {
                player: work.activation.controller,
            },
            _ if exiling => ZoneReason::ExileCost,
            _ => ZoneReason::SacrificeCost,
        };
        let fresh = self.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
            cause: cause.clone(),
            action,
            intents: vec![zone_replacement::ZoneMoveIntent {
                before: source,
                reason,
            }],
        })?;
        work.batch.verify_initial(fresh)?;
        let destination = work
            .batch
            .destination(source)?
            .physical(None)
            .ok_or(EffectError::InconsistentProgram)?;
        let before = self.rules_snapshot(None)?;
        let (window, after) = self.window.pay_announced_source_to(
            work.activation.entry,
            work.activation.controller,
            source,
            destination,
        )?;
        self.window = window;
        work.activation.resulting_source = after.id();
        if work.activation.source_cost.sacrifices_source()
            && let Some(StackPayload::Instructions(payload)) =
                self.payloads.get_mut(&work.activation.entry)
        {
            payload.sacrificed_cost_objects.push(after.id());
        }
        if exiling
            && after.zone() == ObjectZone::Exile
            && let Some(StackPayload::Instructions(payload)) =
                self.payloads.get_mut(&work.activation.entry)
        {
            payload.exiled_cost_objects.push(after.id());
        }
        let is_cycling = matches!(
            work.activation.source_cost,
            crate::activated::SourceCost::HandDiscardSelf(
                crate::activated::HandDiscardKeyword::Cycling,
            )
        );
        let used_madness = discarding && work.batch.used_madness(source);
        let activation_chosen_x = self
            .window
            .entries()
            .iter()
            .find(|e| e.id() == work.activation.entry)
            .and_then(|e| e.chosen_x().cloned());
        let movement = crate::object_identity::ObjectMovement {
            before: work.movement_before,
            after,
        };
        let mut append = RulesJournal::default();
        self.emit_from(
            cause,
            &before,
            None,
            &mut append,
            |previous, current, controllers| {
                let mut occ = occurrence_flow::madness_replaced(
                    zone_occurrence_at(previous, current, &movement, reason, controllers)?,
                    used_madness,
                );
                if is_cycling
                    && let Some(ref x) = activation_chosen_x
                    && let RulesOccurrence::ZoneChange(ref mut zc) = occ
                {
                    zc.before.spell_x = Some(x.clone());
                }
                Ok(vec![occ])
            },
        )?;
        if self.linked_return_work.is_some() {
            self.deferred_activation = Some(DeferredActivation {
                activation: work.activation,
                receipt: work.receipt,
            });
            let (next, result, more) = self.continue_linked_returns(turn)?.into_parts();
            append.append(more);
            return Ok(RuleProgress::new(next, result, append));
        }
        self.debit_mana_at_cut(&work.receipt, false, None, &mut append)?;
        let complete = self.rules_snapshot(None)?;
        let modal_choice = self
            .window
            .stack_entry_by_id(work.activation.entry)
            .map(|e| e.controller())
            .and_then(|actor| {
                self.record_modal_choice_if_any(
                    work.activation.entry,
                    actor,
                    Some(work.activation.source.id()),
                )
            });
        self.emit_from(
            EventCause::ActivatedAbilityCompleted {
                entry: work.activation.entry,
                ability: work.activation.ability,
            },
            &complete,
            None,
            &mut append,
            |_, _, _| {
                let mut events = vec![RulesOccurrence::ActivatedAbility {
                    entry: work.activation.entry,
                    source: work.activation.source.clone(),
                    ability: work.activation.ability,
                }];
                if let Some(choice) = modal_choice {
                    events.push(choice);
                }
                Ok(events)
            },
        )?;
        self.completed_deferred_receipts = Some((work.receipt, Some(work.activation)));
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                completion: RuleCompletion::ActivationCost,
                journal: DamageJournal::default(),
                declarations: vec![],
                assignments: vec![],
                permanent_entry: None,
                draws: DrawJournal::default(),
            },
            append,
        ))
    }
}
