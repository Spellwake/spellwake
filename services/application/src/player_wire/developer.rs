//! Debug-only wire changes never identify another seat or mint inventory.
use super::*;

/// The player counters published by the table snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeveloperCounter {
    Poison,
    Experience,
    Energy,
}

/// Random selections are resolved before submission and replay as a specific card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum DeveloperChange {
    GiveCard {
        name: String,
        definition_id: Uuid,
        printing_id: Uuid,
    },
    AddMana {
        amounts: [RulesInteger; 6],
    },
    SetLife {
        total: RulesInteger,
    },
    AddCounters {
        counter: DeveloperCounter,
        amount: RulesInteger,
    },
}

impl DeveloperChange {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::GiveCard {
                name,
                definition_id,
                printing_id,
            } => {
                !name.trim().is_empty()
                    && name.len() <= 300
                    && !definition_id.is_nil()
                    && !printing_id.is_nil()
            }
            Self::AddMana { amounts } => {
                amounts.iter().any(RulesInteger::is_positive)
                    && amounts.iter().all(|n| (0.into()..=999.into()).contains(n))
            }
            Self::SetLife { total } => ((-999).into()..=999.into()).contains(total),
            Self::AddCounters { amount, .. } => (1.into()..=999.into()).contains(amount),
        }
    }
}

impl From<&DeveloperChange> for spellwake_engine::effects::developer::DeveloperAction {
    fn from(change: &DeveloperChange) -> Self {
        use spellwake_engine::{effects::CounterKind, object_identity::DeveloperPrinting};
        match change {
            DeveloperChange::GiveCard {
                name,
                definition_id,
                printing_id,
            } => Self::GiveCard {
                name: name.clone(),
                printing: DeveloperPrinting {
                    definition: *definition_id.as_bytes(),
                    printing: *printing_id.as_bytes(),
                },
            },
            DeveloperChange::AddMana { amounts } => Self::AddMana(amounts.clone()),
            DeveloperChange::SetLife { total } => Self::SetLife(total.clone()),
            DeveloperChange::AddCounters { counter, amount } => Self::AddCounters {
                kind: match counter {
                    DeveloperCounter::Poison => CounterKind::Poison,
                    DeveloperCounter::Experience => CounterKind::Experience,
                    DeveloperCounter::Energy => CounterKind::Energy,
                },
                amount: amount.clone(),
            },
        }
    }
}
