//! Paid special actions that move a hand card to a fresh exile incarnation.
use super::*;
use crate::program::ExileAction;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExileHandAction {
    Plot,
    Foretell,
    Suspend,
}

impl EffectWindow {
    /// Turn on which this exact face-up card became plotted.
    pub fn plotted_on(&self, object: ObjectId) -> Option<u64> {
        self.plotted.get(&object).copied()
    }

    /// Return the turn on which this exact currently exiled card was foretold.
    /// The owner may inspect the card while it remains face down in exile.
    pub fn foretold_on(&self, object: ObjectId) -> Option<u64> {
        self.window
            .cards()
            .get(object)
            .filter(|card| card.zone() == ObjectZone::Exile)?;
        self.characteristics.foretold.get(&object).copied()
    }

    pub(crate) fn exile_from_hand(
        &self,
        action: ExileHandAction,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        payment: Option<&ManaPayment>,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let current = self.evaluated_characteristics()?;
        let card = current.get(source).ok_or(EffectError::UnknownObject)?;
        if card.zone != ObjectZone::Hand(actor) {
            return Err(EffectError::NotOwnHand);
        }
        let mut time = 0;
        let foretell_cost = ManaCost::generic(2.into());
        let mut suspend_x_cost;
        let mut granted_foretell_discount: Option<u8> = None;
        let price = match action {
            ExileHandAction::Plot => {
                validate_main_phase(&self.window, Some(turn), actor)?;
                card.printed_text
                    .plot
                    .as_ref()
                    .ok_or(EffectError::InvalidCastResource)?
            }
            ExileHandAction::Foretell => {
                crate::actions::validate_land_timing(&self.window, Some(turn), actor, true)?;
                let printed_foretell = !card.abilities.cast_abilities_removed
                    && matches!(
                        card.printed_text.exile_action,
                        Some(ExileAction::Foretell(_))
                    );
                if !printed_foretell {
                    let discount = card.keywords.iter().find_map(|kw| match kw {
                        KeywordAbility::ForetellReduced { generic_discount } => {
                            Some(*generic_discount)
                        }
                        _ => None,
                    });
                    let Some(discount) = discount else {
                        return Err(EffectError::InvalidCastResource);
                    };
                    granted_foretell_discount = Some(discount);
                }
                &foretell_cost
            }
            ExileHandAction::Suspend => {
                self.check_split_second(&current)?;
                self.validate_legendary_spell_cast(source, actor, &current)?;
                if !card.has_type(CardType::Instant) && !card.has_keyword(KeywordAbility::Flash) {
                    validate_main_phase(&self.window, Some(turn), actor)?;
                }
                match &card.printed_text.exile_action {
                    Some(ExileAction::Suspend { counters, price }) => {
                        time = *counters;
                        price
                    }
                    Some(ExileAction::SuspendX { price, x_symbols }) => {
                        let base_mv = price.total().to_usize().unwrap_or(0);
                        let x_syms = usize::from(*x_symbols);
                        let x_nonzero = self
                            .window
                            .cards()
                            .get(source)
                            .and_then(|obj| obj.card_id())
                            .and_then(|cid| self.programs.get(&cid))
                            .and_then(|prog| prog.cast_timing.as_ref())
                            .is_some_and(|r| {
                                matches!(r, crate::program::CastTimingRestriction::XNonZero)
                                    || matches!(
                                        r,
                                        crate::program::CastTimingRestriction::All(items)
                                            if items.iter().any(|it| matches!(it, crate::program::CastTimingRestriction::XNonZero))
                                    )
                            });
                        let x_val: usize = if let Some(pay) = payment {
                            let total_paid: usize =
                                pay.spend.iter().filter_map(|s| s.amount.to_usize()).sum();
                            if total_paid < base_mv
                                || !(total_paid - base_mv).is_multiple_of(x_syms)
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                            (total_paid - base_mv) / x_syms
                        } else if x_nonzero {
                            1
                        } else {
                            0
                        };
                        if x_nonzero && x_val == 0 {
                            return Err(EffectError::InvalidCastResource);
                        }
                        time =
                            u16::try_from(x_val).map_err(|_| EffectError::InvalidCastResource)?;
                        suspend_x_cost = price.clone();
                        let extra_gen = i64::try_from(x_val * x_syms)
                            .map_err(|_| EffectError::InvalidCastResource)?;
                        suspend_x_cost.generic = suspend_x_cost.generic.plus(&extra_gen.into());
                        &suspend_x_cost
                    }
                    _ => return Err(EffectError::InvalidCastResource),
                }
            }
        };
        let (spend, restricted_spend) = if matches!(action, ExileHandAction::Foretell) {
            self.prepare_special_action_mana_payment(
                price,
                payment,
                actor,
                crate::mana::ManaSpecialAction::Foretell,
            )?
        } else {
            (
                self.prepare_mana_payment(price, payment, actor)?,
                Vec::new(),
            )
        };
        let previous = self.rules_snapshot(Some(turn))?;
        let (window, moved) = self.window.exile_hand_special_action(actor, source)?;
        let mut next = Self {
            revision,
            window,
            ..self.clone()
        };
        let payment = ManaPayment {
            from_lots: payment.map_or_else(Default::default, |p| p.from_lots.clone()),
            spend,
        };
        next.spend_mana_lots(
            actor,
            &payment.spend,
            &restricted_spend,
            Some(&payment.from_lots),
        )?;
        next.debit_restricted_mana(actor, &restricted_spend)?;
        next.debit_mana(actor, &payment.spend);
        use crate::occurrence::{EventCause, ZoneReason};
        let (cause, reason) = match action {
            ExileHandAction::Plot => {
                next.plotted
                    .insert(moved.after.id(), turn.position().number);
                (
                    EventCause::Plot {
                        actor,
                        source,
                        payment,
                    },
                    ZoneReason::Plot,
                )
            }
            ExileHandAction::Foretell => {
                next.characteristics
                    .foretold
                    .insert(moved.after.id(), turn.position().number);
                if let Some(discount) = granted_foretell_discount {
                    next.characteristics
                        .foretold_granted_discount
                        .insert(moved.after.id(), discount);
                }
                (
                    EventCause::Foretell {
                        actor,
                        source,
                        payment,
                    },
                    ZoneReason::Foretell,
                )
            }
            ExileHandAction::Suspend => {
                next.set_time_counters(moved.after.id(), i64::from(time).into());
                (
                    EventCause::Suspend {
                        actor,
                        source,
                        payment,
                    },
                    ZoneReason::Suspend,
                )
            }
        };
        let mut append = RulesJournal::default();
        next.emit_from(
            cause,
            &previous,
            Some(turn),
            &mut append,
            |old, new, controllers| {
                Ok(vec![zone_occurrence_at(
                    old,
                    new,
                    &moved,
                    reason,
                    controllers,
                )?])
            },
        )?;
        Ok(RulesTransition::new(next, (), append))
    }
}
