//! Face-down characteristics applied after copy effects (CR 613.2b, 708.2).
use crate::{
    mana::ManaCost,
    program::{Program, TriggeredAbility, TriggeredAbilityId},
};
use std::{collections::BTreeSet, sync::LazyLock};
/// Public reason and characteristics for a face-down spell or permanent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceDownKind {
    Morph,
    Disguise,
    Manifest,
    Cloak,
    Forest,
    /// CR 702.106a: A Conspiracy card starting the game face down in the command zone.
    HiddenAgenda,
    /// CR 708.2: A 2/2 colorless face-down creature cast by an effect (e.g. Illusionary Mask)
    /// without an intrinsic manifest/cloak mana-cost turn-face-up special action.
    FaceDownCreature,
}

/// Replacement flags that automatically turn a face-down permanent face up
/// immediately before the specified events occur (e.g. Illusionary Mask).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TurnFaceUpBeforeEvents {
    pub on_damage: bool,
    pub on_dealt_damage: bool,
    pub on_tapped: bool,
}

/// Event kind checked against [`TurnFaceUpBeforeEvents`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnFaceUpBeforeEventKind {
    AssignOrDealDamage,
    BeDealtDamage,
    BecomeTapped,
}

impl TurnFaceUpBeforeEvents {
    #[must_use]
    pub const fn matches(self, kind: TurnFaceUpBeforeEventKind) -> bool {
        match kind {
            TurnFaceUpBeforeEventKind::AssignOrDealDamage => self.on_damage,
            TurnFaceUpBeforeEventKind::BeDealtDamage => self.on_dealt_damage,
            TurnFaceUpBeforeEventKind::BecomeTapped => self.on_tapped,
        }
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.on_damage && !self.on_dealt_damage && !self.on_tapped
    }
}
/// A printed special-action permission, evaluated in the prospective face-up state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaceUpAbility {
    Morph(ManaCost),
    Megamorph(ManaCost),
    /// Playtest (`Flavor Disaster`): morph variant that puts a -1/-1 counter on the permanent when
    /// turned face up via its negamorph cost.
    Negamorph(ManaCost),
    Disguise(ManaCost),
    /// CR 702.37 Morph with optional mana and composable non-mana costs.
    MorphWithExtra {
        mana: ManaCost,
        extra_costs: Vec<crate::activated::ExtraActivationCost>,
    },
    /// CR 702.37 / 702.168 Morph or Disguise with variable `{X}` in its turn-face-up cost.
    VariableX {
        kind: FaceDownKind,
        mana: ManaCost,
        x_count: u8,
    },
    /// CR 702.37 / 702.168 Morph or Disguise with a dynamic generic cost reduction.
    Reduced {
        kind: FaceDownKind,
        mana: ManaCost,
        reduction: Box<crate::program::ValueExpr>,
    },
}
impl FaceUpAbility {
    /// Public face-down characteristics granted by this ability.
    pub fn kind(&self) -> FaceDownKind {
        match self {
            Self::Morph(_)
            | Self::Megamorph(_)
            | Self::Negamorph(_)
            | Self::MorphWithExtra { .. } => FaceDownKind::Morph,
            Self::Disguise(_) => FaceDownKind::Disguise,
            Self::VariableX { kind, .. } | Self::Reduced { kind, .. } => *kind,
        }
    }
    /// Printed mana payment for the turn-face-up special action.
    pub fn cost(&self) -> &ManaCost {
        match self {
            Self::Morph(cost)
            | Self::Megamorph(cost)
            | Self::Negamorph(cost)
            | Self::Disguise(cost)
            | Self::MorphWithExtra { mana: cost, .. }
            | Self::VariableX { mana: cost, .. }
            | Self::Reduced { mana: cost, .. } => cost,
        }
    }
    /// Composable non-mana costs paid alongside mana when turning face up.
    #[must_use]
    pub fn extra_costs(&self) -> &[crate::activated::ExtraActivationCost] {
        match self {
            Self::MorphWithExtra { extra_costs, .. } => extra_costs,
            Self::Morph(_)
            | Self::Megamorph(_)
            | Self::Negamorph(_)
            | Self::Disguise(_)
            | Self::VariableX { .. }
            | Self::Reduced { .. } => &[],
        }
    }
    /// Optional dynamic generic cost reduction evaluated when turning this permanent face up.
    #[must_use]
    pub fn cost_reduction(&self) -> Option<&crate::program::ValueExpr> {
        match self {
            Self::Reduced { reduction, .. } => Some(reduction),
            Self::Morph(_)
            | Self::Megamorph(_)
            | Self::Negamorph(_)
            | Self::Disguise(_)
            | Self::MorphWithExtra { .. }
            | Self::VariableX { .. } => None,
        }
    }
}
impl FaceDownKind {
    /// The copiable public characteristics independent of the card beneath them.
    pub fn definition(self) -> &'static Program {
        static MORPH: LazyLock<Program> =
            LazyLock::new(|| Program::creature(None, 2.into(), 2.into(), BTreeSet::new()));
        static DISGUISE: LazyLock<Program> = LazyLock::new(|| {
            let mut p = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
            p.triggered.push(TriggeredAbility::ward(
                TriggeredAbilityId(1),
                ManaCost::generic(2.into()),
            ));
            p
        });
        static FOREST: LazyLock<Program> =
            LazyLock::new(|| Program::land([crate::land::LandType::Forest].into(), vec![]));
        static HIDDEN_AGENDA: LazyLock<Program> = LazyLock::new(|| {
            let mut p = Program::land(BTreeSet::new(), vec![]);
            p.card_types.clear();
            p
        });
        match self {
            Self::Forest => &FOREST,
            Self::Morph | Self::Manifest | Self::FaceDownCreature => &MORPH,
            Self::Disguise | Self::Cloak => &DISGUISE,
            Self::HiddenAgenda => &HIDDEN_AGENDA,
        }
    }
}
