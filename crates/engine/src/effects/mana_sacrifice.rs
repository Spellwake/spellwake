//! Stackless source-sacrifice mana costs and their zone-replacement continuation.
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, StatusReason, ZoneReason};

impl EffectWindow {
    // Internal sacrifice-mana coordinator forwarding activation state from EffectWindow.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_sacrifice_mana(
        &self,
        revision: u64,
        actor: SeatId,
        source: GameObject,
        sacrificed: GameObject,
        ability: crate::mana::ManaAbilityRef,
        parent: ManaParent,
        tap: bool,
        discard_hand: bool,
        pay_life: Option<RulesInteger>,
        was_land: bool,
        output: ManaOutput,
        spend: &[crate::mana::ManaSpend],
        payment: Option<&crate::mana::ManaPayment>,
        restricted: &[crate::mana::RestrictedManaSpend],
    ) -> Result<ManaActivationProgress, EffectError> {
        let before = self.rules_snapshot(None)?;
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        if tap {
            next.turn_face_up_if_pending_before_event(
                source.id(),
                crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                EventCause::MechanismUnit,
                &mut append,
            )?;
        }
        let window = match (&parent, tap) {
            (ManaParent::CombatPayment(_), true) => {
                next.window
                    .record_declaration_taps(next.window.revision(), actor, &[source.id()])?
                    .0
            }
            (ManaParent::CombatPayment(_), false) => {
                next.window
                    .record_declaration_taps(next.window.revision(), actor, &[])?
                    .0
            }
            (ManaParent::Priority, true) => {
                next.window
                    .record_tap_action(next.window.revision(), actor, source.id())?
            }
            (ManaParent::Priority, false) => next
                .window
                .record_mana_action(next.window.revision(), actor)?,
            (ManaParent::Recovery(_, None) | ManaParent::AbilityActivation, true) => next
                .window
                .record_recovery_multi_tap_action(next.window.revision(), actor, &[source.id()])?,
            (ManaParent::Recovery(_, None) | ManaParent::AbilityActivation, false) => {
                next.window
                    .record_recovery_mana_action(next.window.revision())?
            }
            (ManaParent::Casting(entry) | ManaParent::Recovery(_, Some(entry)), true) => next
                .window
                .record_resolution_tap(next.window.revision(), *entry, actor, source.id())?,
            (ManaParent::Casting(entry) | ManaParent::Recovery(_, Some(entry)), false) => next
                .window
                .record_resolution_mana_action(next.window.revision(), *entry)?,
            (ManaParent::Payment(work), true) => next.window.record_resolution_tap(
                next.window.revision(),
                work.cursor.entry,
                actor,
                source.id(),
            )?,
            (ManaParent::Payment(work), false) => next
                .window
                .record_resolution_mana_action(next.window.revision(), work.cursor.entry)?,
            (ManaParent::LibraryTop(work), true) => next.window.record_resolution_tap(
                next.window.revision(),
                work.cursor.entry,
                actor,
                source.id(),
            )?,
            (ManaParent::LibraryTop(work), false) => next
                .window
                .record_resolution_mana_action(next.window.revision(), work.cursor.entry)?,
        };
        next.window = window;
        if !spend.is_empty() || !restricted.is_empty() {
            next.debit_restricted_mana(actor, restricted)?;
            next.spend_mana_lots(
                actor,
                spend,
                restricted,
                payment.map(|allocation| &allocation.from_lots),
            )?;
            next.debit_mana(actor, spend);
        }
        if tap {
            let after = next
                .window
                .cards()
                .get(source.id())
                .ok_or(EffectError::UnknownObject)?
                .clone();
            next.emit_from(
                EventCause::ManaAbilityCost {
                    source: source.id(),
                    ability,
                },
                &before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(occurrence_flow::status_occurrences(
                        vec![crate::object_identity::ObjectStatusChange {
                            before: source.clone(),
                            after,
                        }],
                        StatusReason::ManaAbilityCost,
                    ))
                },
            )?;
        }
        if let Some(cost_life) = pay_life {
            next.pay_life_at_cut(
                actor,
                cost_life,
                EventCause::ManaAbilityCost {
                    source: source.id(),
                    ability,
                },
                None,
                &mut append,
            )?;
        }
        if discard_hand {
            let hand_ids: Vec<ObjectId> = next
                .window
                .cards()
                .iter()
                .filter(|c| c.zone() == ObjectZone::Hand(actor))
                .map(GameObject::id)
                .collect();
            if !hand_ids.is_empty() {
                let moves: Vec<_> = hand_ids
                    .iter()
                    .map(|&id| (id, ObjectDestination::Graveyard))
                    .collect();
                let snap = next.rules_snapshot(None)?;
                let (window, movements) = next.window.record_linked_return_moves(&moves)?;
                next.window = window;
                next.emit_from(
                    EventCause::ManaAbilityCost {
                        source: source.id(),
                        ability,
                    },
                    &snap,
                    None,
                    &mut append,
                    |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                occurrence_flow::zone_occurrence_at(
                                    old,
                                    cur,
                                    m,
                                    ZoneReason::Discard { player: actor },
                                    ctrls,
                                )
                            })
                            .collect()
                    },
                )?;
            }
        }
        let batch = next.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
            cause: EventCause::ManaAbilityCost {
                source: source.id(),
                ability,
            },
            action: crate::program::ZoneActionKind::SacrificeCost,
            intents: vec![zone_replacement::ZoneMoveIntent {
                before: sacrificed.id(),
                reason: ZoneReason::SacrificeCost,
            }],
        })?;
        let source_view = next
            .current_characteristics(source.id())?
            .ok_or(EffectError::InconsistentProgram)?;
        let spend_effect = source_view
            .mana_output(ability)
            .as_deref()
            .and_then(crate::mana::ManaOutput::spend_effect_rule)
            .or_else(|| output.spend_effect_rule());
        let source_appearance = spend_effect
            .and_then(|_| before.view().appearance(source.id()))
            .map(Box::new);
        let was_artifact = source_view.has_type(CardType::Artifact);
        let source_traits = super::mana_provenance::mana_source_traits_for_evaluated(&source_view);
        let lki = Some(Box::new(source_view.clone()));
        let names = source_view.current_names;
        let source_tap = SacrificedManaSource {
            tapped: tap,
            was_land,
            was_artifact,
            source_traits,
            names,
            spend_effect,
            source_appearance,
            lki,
        };
        let source = next
            .window
            .cards()
            .get(source.id())
            .ok_or(EffectError::UnknownObject)?
            .clone();
        next.pending_work = Some(PendingWork::ManaSacrifice(Box::new(ManaSacrificeWork {
            source,
            sacrificed,
            ability,
            actor,
            parent,
            output,
            source_tap,
            batch: Some(batch),
        })));
        let result = next.advance_sacrifice_mana(&mut append)?;
        Ok(ManaActivationProgress::new(next, result, append))
    }

    pub(super) fn advance_sacrifice_mana(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<ManaActivationResult, EffectError> {
        let Some(PendingWork::ManaSacrifice(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongPhase);
        };
        if let Some(batch) = &mut work.batch {
            if let Some(frame) = batch.progress(self.revision)? {
                self.pending_work = Some(PendingWork::ManaSacrifice(work));
                return Ok(ManaActivationResult::PendingRule { frame });
            }
            let cause = EventCause::ManaAbilityCost {
                source: work.source.id(),
                ability: work.ability,
            };
            let fresh = self.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
                cause: cause.clone(),
                action: crate::program::ZoneActionKind::SacrificeCost,
                intents: vec![zone_replacement::ZoneMoveIntent {
                    before: work.sacrificed.id(),
                    reason: ZoneReason::SacrificeCost,
                }],
            })?;
            batch.verify_initial(fresh)?;
            let destination = batch
                .destination(work.sacrificed.id())?
                .physical(None)
                .ok_or(EffectError::InconsistentProgram)?;
            let before = self.rules_snapshot(None)?;
            let current = self
                .window
                .cards()
                .get(work.sacrificed.id())
                .ok_or(EffectError::UnknownObject)?
                .clone();
            let (window, after) =
                self.window
                    .sacrifice_mana_source(work.actor, work.sacrificed.id(), destination)?;
            self.window = window;
            if work.source.id() == current.id() {
                work.source = current.clone();
            }
            let movement = crate::object_identity::ObjectMovement {
                before: current,
                after,
            };
            self.emit_from(cause, &before, None, append, |old, new, controllers| {
                Ok(vec![zone_occurrence_at(
                    old,
                    new,
                    &movement,
                    ZoneReason::SacrificeCost,
                    controllers,
                )?])
            })?;
            work.batch = None;
        }
        if self.linked_return_work.is_some() {
            self.pending_work = Some(PendingWork::ManaSacrifice(work));
            self.finish_linked_return_if_ready(append)?;
            if let Some(frame) = self.linked_return_decision()? {
                return Ok(ManaActivationResult::PendingRule { frame });
            }
            let Some(PendingWork::ManaSacrifice(returned)) = self.pending_work.take() else {
                return Err(EffectError::WrongPhase);
            };
            work = returned;
        }
        let before = self.rules_snapshot(None)?;
        self.emit_from(
            EventCause::ManaAbilityActivated {
                source: work.source.id(),
                ability: work.ability,
            },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::ManaAbility {
                    source: work.source.clone(),
                    ability: work.ability,
                    controller: work.actor,
                }])
            },
        )?;
        let mut inner = work.output;
        let mut restriction = None;
        while let ManaOutput::Modified { modifier, output } = inner {
            match modifier {
                crate::mana::ManaOutputModifier::Restrict(
                    crate::mana::ManaOutputRestriction::Fixed(rule),
                ) => {
                    restriction = Some(rule);
                    inner = *output;
                }
                crate::mana::ManaOutputModifier::SpendEffect(effect) => {
                    if work.source_tap.spend_effect.is_none() {
                        work.source_tap.spend_effect = Some(effect);
                    }
                    inner = *output;
                }
                other => {
                    inner = ManaOutput::Modified {
                        modifier: other,
                        output,
                    };
                    break;
                }
            }
        }
        match inner {
            ManaOutput::ChooseColor { amount, colors } => {
                let frame = ManaColorChoice {
                    revision: self.revision,
                    source: work.source.id(),
                    ability: work.ability,
                    chooser: work.actor,
                    amount,
                    colors,
                };
                self.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                    frame: frame.clone(),
                    parent: work.parent,
                    controller_damage: None,
                    triggered: false,
                    activation_controller: None,
                    restriction,
                    sacrificed_source: Some(work.source_tap),
                })));
                Ok(ManaActivationResult::Pending { frame })
            }
            ManaOutput::Fixed(produced) => {
                let production = self.credit_mana_at_cut(
                    work.source.id(),
                    work.ability,
                    (work.actor, work.actor),
                    produced,
                    restriction,
                    false,
                    Some(work.source_tap),
                    append,
                )?;
                if let Some(frame) = self.schedule_triggered_mana(work.parent.clone()) {
                    return Ok(ManaActivationResult::Pending { frame });
                }
                self.pending_work = match work.parent {
                    ManaParent::Priority
                    | ManaParent::AbilityActivation
                    | ManaParent::Casting(_) => None,
                    ManaParent::CombatPayment(cursor) => Some(PendingWork::Combat(*cursor)),
                    ManaParent::Recovery(frame, _) => {
                        Some(PendingWork::CastRecovery(Box::new(frame)))
                    }
                    ManaParent::Payment(parent) => {
                        Some(PendingWork::ResolutionPayment(Box::new(parent)))
                    }
                    ManaParent::LibraryTop(work) => Some(PendingWork::LibraryTop(work)),
                };
                Ok(ManaActivationResult::Complete { production })
            }
            _ => Err(EffectError::InconsistentProgram),
        }
    }
}
