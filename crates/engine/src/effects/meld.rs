//! Meld execution helpers (CR 701.37 & CR 712.4).

use super::*;
use crate::{
    object_identity::{ObjectDestination, ObjectMovement},
    occurrence::{EventCause, RulesJournal, ZoneReason},
    stack_window::StackEntry,
};

impl EffectWindow {
    /// Exile a valid meld pair and put them onto the battlefield melded as a
    /// single permanent under their owner's control (CR 701.37a-c, CR 712.4).
    pub(super) fn meld_objects(
        &mut self,
        entry: &StackEntry,
        index: usize,
        selected: &[ObjectId],
        enters_tapped: bool,
        enters_attacking: bool,
        append: &mut RulesJournal,
    ) -> Result<Option<ObjectId>, EffectError> {
        if selected.len() < 2 {
            return Ok(None);
        }
        let first_id = selected[0];
        let second_id = selected[1];
        if first_id == second_id {
            return Ok(None);
        }

        let (owner, melded_program) = {
            let cards = self.window.cards();
            let (Some(first_obj), Some(second_obj)) = (cards.get(first_id), cards.get(second_id))
            else {
                return Ok(None);
            };
            if first_obj.zone() != ObjectZone::Battlefield
                || second_obj.zone() != ObjectZone::Battlefield
            {
                return Ok(None);
            }
            if first_obj.owner() != second_obj.owner() {
                return Ok(None);
            }
            let (Some(first_card), Some(second_card)) = (first_obj.card_id(), second_obj.card_id())
            else {
                // Tokens cannot meld (CR 701.37b).
                return Ok(None);
            };
            let (Some(first_prog), Some(second_prog)) = (
                self.programs.get(&first_card),
                self.programs.get(&second_card),
            ) else {
                return Ok(None);
            };
            let pair_matches = first_prog
                .meld_partner
                .as_ref()
                .is_some_and(|partner| second_prog.names.iter().any(|n| n == partner))
                || second_prog
                    .meld_partner
                    .as_ref()
                    .is_some_and(|partner| first_prog.names.iter().any(|n| n == partner));
            if !pair_matches {
                return Ok(None);
            }
            let Some(back) = first_prog
                .meld_back_face()
                .or_else(|| second_prog.meld_back_face())
            else {
                return Ok(None);
            };
            (first_obj.owner(), back.clone())
        };

        // CR 701.37a: Exile both cards first.
        let before_exile = self.rules_snapshot(None)?;
        let (window, exile_moves) = self.window.record_linked_return_moves(&[
            (first_id, ObjectDestination::Exile),
            (second_id, ObjectDestination::Exile),
        ])?;
        self.window = window;
        self.emit_zone_op_moves(
            entry,
            index,
            &before_exile,
            &exile_moves,
            ZoneReason::ExiledByEffect,
            append,
        )?;

        // CR 701.37c: Both cards must actually be in Exile to meld.
        if exile_moves.len() != 2
            || exile_moves[0].after.zone() != ObjectZone::Exile
            || exile_moves[1].after.zone() != ObjectZone::Exile
        {
            return Ok(None);
        }

        let exiled_first = exile_moves[0].after.clone();
        let exiled_second_id = exile_moves[1].after.id();
        let starting_loyalty = melded_program.printed_loyalty.clone();

        // CR 701.37a: Put them onto the battlefield melded under their owner's control.
        let before_enter = self.rules_snapshot(None)?;
        let melded = self.window.meld_exiled_pair(
            exiled_first.id(),
            exiled_second_id,
            owner,
            owner,
            melded_program,
        )?;
        let melded_id = melded.id();
        self.characteristics
            .register_battlefield_entries(&[melded_id])?;

        if enters_tapped {
            self.window.enter_tapped(melded_id)?;
        }

        // CR 306.5b: A melded planeswalker (e.g. Urza, Planeswalker) enters with loyalty counters.
        if let Some(loyalty) = starting_loyalty
            && loyalty > 0.into()
        {
            self.place_divided_counters(
                CounterKind::Loyalty,
                vec![(melded_id, loyalty)],
                EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                },
                append,
            )?;
        }

        // CR 508.4: Put onto the battlefield attacking (e.g. Mishra, Lost to Phyrexia).
        if enters_attacking && self.combat.is_some() {
            let defender_seat = self
                .combat
                .as_ref()
                .and_then(|c| c.attackers().next().map(|a| a.defender()))
                .or_else(|| {
                    self.window
                        .participants()
                        .iter()
                        .copied()
                        .find(|&seat| seat != owner)
                });
            if let Some(defender) = defender_seat {
                let eval = self.evaluated_characteristics()?;
                if let Some(obj) = self.window.cards().get(melded_id)
                    && eval.get(melded_id).is_some_and(|e| e.is_creature())
                    && let Some(combatant) = crate::combat::Combatant::from_object(obj)
                    && let Some(combat) = &mut self.combat
                {
                    combat.enter_attacking_target(combatant, defender, None);
                }
            }
        }

        let enter_movement = ObjectMovement {
            before: exiled_first,
            after: self
                .window
                .cards()
                .get(melded_id)
                .cloned()
                .unwrap_or(melded),
        };
        self.emit_zone_op_moves(
            entry,
            index,
            &before_enter,
            &[enter_movement],
            ZoneReason::ReturnFromGraveyardToBattlefield,
            append,
        )?;

        Ok(Some(melded_id))
    }
}
