//! Copiable Aura and Equipment definitions and their attachment restrictions.
use crate::{
    characteristics::ObjectCharacteristics,
    object_identity::ObjectZone,
    priority::SeatId,
    program::{BodyTarget, CardType, ControllerFilter, ObjectClause, ObjectFilter},
};
use std::collections::BTreeSet;

/// The object or player described by a permanent's enchant ability (CR 702.5).
// Preserves `Copy` semantics for inline `ObjectFilter` without heap allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnchantRestriction {
    Creature,
    NonblackCreature,
    CreatureYouControl,
    CreatureAnOpponentControls,
    Artifact,
    Enchantment,
    Land,
    Permanent,
    Player,
    /// General battlefield permanent filter (for example, "artifact or creature", "nonland permanent", "Forest", "tapped creature").
    Matching(ObjectFilter),
}
impl EnchantRestriction {
    pub(crate) fn target(self) -> BodyTarget {
        match self {
            Self::Player => BodyTarget::SINGLE_PLAYER,
            Self::Matching(filter) => BodyTarget::filtered_permanent(filter),
            _ => BodyTarget::SINGLE_PERMANENT,
        }
    }
    pub(crate) fn permits(self, object: &ObjectCharacteristics, controller: SeatId) -> bool {
        object.zone == ObjectZone::Battlefield
            && match self {
                Self::Creature => object.is_creature(),
                Self::NonblackCreature => {
                    object.is_creature()
                        && !object
                            .current_colors
                            .contains(&crate::characteristics::Color::Black)
                }
                Self::CreatureYouControl => {
                    object.is_creature() && object.controller == Some(controller)
                }
                Self::CreatureAnOpponentControls => {
                    object.is_creature() && object.controller.is_some_and(|seat| seat != controller)
                }
                Self::Artifact => object.has_type(CardType::Artifact),
                Self::Enchantment => object.has_type(CardType::Enchantment),
                Self::Land => object.has_type(CardType::Land),
                Self::Permanent => true,
                Self::Player => false,
                Self::Matching(filter) => {
                    let excluded = BTreeSet::new();
                    let matches_clause = |clause: ObjectClause| {
                        let controller_ok = match clause.controller {
                            ControllerFilter::Any => true,
                            ControllerFilter::You => object.controller == Some(controller),
                            ControllerFilter::Opponent | ControllerFilter::NotYou => {
                                object.controller.is_some_and(|seat| seat != controller)
                            }
                            ControllerFilter::Player(seat) => object.controller == Some(seat),
                            ControllerFilter::OpponentOf(Some(seat)) => {
                                object.controller.is_some_and(|cand| cand != seat)
                            }
                            ControllerFilter::OwnerYou
                            | ControllerFilter::OwnerOpponent
                            | ControllerFilter::RelatedPlayer
                            | ControllerFilter::OpponentOf(None)
                            | ControllerFilter::TargetPlayer
                            | ControllerFilter::TargetOpponent
                            | ControllerFilter::ActivePlayer
                            | ControllerFilter::DefendingPlayer
                            | ControllerFilter::FirstTargetController
                            | ControllerFilter::EnchantedPlayer => false,
                        };
                        let owner_ok = match clause.owner {
                            ControllerFilter::Any => true,
                            ControllerFilter::You | ControllerFilter::OwnerYou => {
                                object.owner == controller
                            }
                            ControllerFilter::Opponent
                            | ControllerFilter::NotYou
                            | ControllerFilter::OwnerOpponent => object.owner != controller,
                            ControllerFilter::Player(seat) => object.owner == seat,
                            ControllerFilter::OpponentOf(Some(seat)) => object.owner != seat,
                            ControllerFilter::RelatedPlayer
                            | ControllerFilter::OpponentOf(None)
                            | ControllerFilter::TargetPlayer
                            | ControllerFilter::TargetOpponent
                            | ControllerFilter::ActivePlayer
                            | ControllerFilter::DefendingPlayer
                            | ControllerFilter::FirstTargetController
                            | ControllerFilter::EnchantedPlayer => false,
                        };
                        let mv = || Some(object.defined.mana_value.clone());
                        controller_ok
                            && owner_ok
                            && clause.matches_static_characteristics(object, &excluded, mv)
                    };
                    filter.any_clause(|&clause| matches_clause(clause))
                }
            }
    }
}

/// Printed Aura or Equipment subtype and, for Auras, the enchant ability.
// Preserves `Copy` semantics by storing `EnchantRestriction` inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Aura(EnchantRestriction),
    Equipment,
    Fortification,
}

/// Sorcery-speed attach ability and its target and source subtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachAbility {
    Reconfigure,
    Equip,
    Fortify,
}
impl AttachAbility {
    pub(crate) fn kind(self) -> AttachmentKind {
        match self {
            Self::Equip | Self::Reconfigure => AttachmentKind::Equipment,
            Self::Fortify => AttachmentKind::Fortification,
        }
    }
    pub(crate) fn target(self) -> BodyTarget {
        match self {
            Self::Equip | Self::Reconfigure => BodyTarget::SINGLE_CREATURE,
            Self::Fortify => BodyTarget::SINGLE_PERMANENT,
        }
    }
    pub(crate) fn host_type(self) -> CardType {
        match self {
            Self::Equip | Self::Reconfigure => CardType::Creature,
            Self::Fortify => CardType::Land,
        }
    }
}
