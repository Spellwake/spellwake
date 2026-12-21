//! Local debugging operations on an already cloned game candidate.
use super::*;
use crate::object_identity::{CardId, DeveloperPrinting, ObjectDestination};

/// Adjust only the seat holding priority. No choice or target can be overridden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeveloperAction {
    GiveCard {
        name: String,
        printing: DeveloperPrinting,
    },
    /// Unrestricted mana in ManaType::ALL order.
    AddMana([RulesInteger; 6]),
    SetLife(RulesInteger),
    AddCounters {
        kind: CounterKind,
        amount: RulesInteger,
    },
}

/// Resolve a catalogue title to the front face key used by the conjure registry.
#[must_use]
pub fn card_key(name: &str) -> String {
    name.split_once(" // ")
        .map_or(name, |(front, _)| front)
        .trim()
        .to_ascii_lowercase()
}

impl EffectWindow {
    pub(crate) fn apply_developer(
        &mut self,
        actor: SeatId,
        change: DeveloperAction,
    ) -> Result<(), EffectError> {
        self.window = self.window.record_special_action(actor)?;
        match change {
            DeveloperAction::GiveCard { name, printing } => {
                let key = card_key(&name);
                let program = self
                    .conjure_overrides
                    .get(&key)
                    .or_else(|| self.conjure_catalog.get(&key).map(std::sync::Arc::as_ref))
                    .cloned()
                    .ok_or(EffectError::InconsistentProgram)?;
                let highest = self
                    .programs
                    .keys()
                    .next_back()
                    .map_or(0, |id| id.0)
                    .max(self.window.cards().max_card_id().map_or(0, |id| id.0));
                let id = highest
                    .checked_add(1)
                    .map(CardId)
                    .ok_or(EffectError::InconsistentProgram)?;
                let card = self.window.conjure_card(
                    id,
                    actor,
                    ObjectDestination::Hand,
                    program.nightbound_back.is_some(),
                )?;
                self.window.mark_developer_card(card.id(), printing)?;
                Arc::make_mut(&mut self.programs).insert(id, program);
            }
            DeveloperAction::AddMana(amounts) => {
                for (kind, amount) in ManaType::ALL.into_iter().zip(amounts) {
                    if amount.is_positive() {
                        let total = self.mana(actor, kind).plus(&amount);
                        self.mana.insert((actor, kind), total);
                    }
                }
            }
            DeveloperAction::SetLife(total) => self.life.restore_total(actor, total),
            DeveloperAction::AddCounters { kind, amount } => {
                let after = self.player_counters_of_kind(actor, kind).plus(&amount);
                match kind {
                    CounterKind::Poison => self.set_poison_counters(actor, after),
                    CounterKind::Experience => {
                        self.characteristics.experience.insert(actor, after);
                    }
                    CounterKind::Energy => {
                        self.characteristics
                            .player_counters
                            .entry(kind)
                            .or_default()
                            .insert(actor, after);
                    }
                    _ => return Err(EffectError::InconsistentProgram),
                }
            }
        }
        self.revision = self.next_revision(self.revision)?;
        Ok(())
    }
}
