//! Copiable Aura and Equipment definitions and their attachment restrictions.
use crate::{
    characteristics::ObjectCharacteristics,
    object_identity::ObjectZone,
    priority::SeatId,
    program::{BodyTarget, CardType, ControllerFilter, ObjectClause, ObjectFilter},
};
use std::collections::BTreeSet;

/// Zone targeted by a zone-enchanting Aura (`Enchant your graveyard`, `Enchant your library`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnchantZoneKind {
    Battlefield,
    Graveyard,
    Hand,
    Library,
    Exile,
    Stack,
    Command,
}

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
    /// CR 702.5a / 303.4: Enchant a card matching `ObjectFilter` in a graveyard
    /// (for example, "enchant creature card in a graveyard" on Animate Dead / Dance of the Dead,
    /// or "enchant instant card in a graveyard" on Spellweaver Volute).
    GraveyardCard(ObjectFilter),
    /// Enchant a spell on the stack matching `ObjectFilter`
    /// (for example, "enchant instant or sorcery spell on the stack" on Animate Spell).
    StackSpell(ObjectFilter),
    /// Enchant a card in a player's hand matching `ObjectFilter`
    /// (for example, "enchant card in your hand" on Don't Worry About It).
    HandCard(ObjectFilter),
    /// CR 702.5a / 303.4: Enchant creature put onto the battlefield with this Aura
    /// (Animate Dead, Dance of the Dead, Necromancy).
    CreaturePutOntoBattlefieldBySource,
    /// Enchant a specific player's zone (e.g. `Enchant your graveyard`, `Enchant your library`).
    Zone {
        zone: EnchantZoneKind,
        owner: ControllerFilter,
    },
    /// Enchant any zone (e.g. `Enchant zone` on Zone of Flame).
    AnyZone,
    /// Enchant an exact count of battlefield objects matching `filter` (e.g. `Enchant two creatures`).
    Multiple {
        count: u8,
        filter: ObjectFilter,
    },
}
impl EnchantRestriction {
    pub(crate) fn target(self) -> BodyTarget {
        match self {
            Self::Player | Self::Zone { .. } | Self::AnyZone => BodyTarget::SINGLE_PLAYER,
            Self::Matching(filter) | Self::Multiple { filter, .. } => {
                BodyTarget::filtered_permanent(filter)
            }
            Self::GraveyardCard(filter) => {
                let mut saw_any = false;
                let mut all_own = true;
                let mut all_opp = true;
                let _ = filter.any_clause(|&clause| {
                    saw_any = true;
                    if !matches!(
                        clause.owner,
                        ControllerFilter::You | ControllerFilter::OwnerYou
                    ) {
                        all_own = false;
                    }
                    if !matches!(
                        clause.owner,
                        ControllerFilter::Opponent
                            | ControllerFilter::NotYou
                            | ControllerFilter::OwnerOpponent
                    ) {
                        all_opp = false;
                    }
                    false
                });
                if saw_any && all_own {
                    BodyTarget::filtered_own_graveyard(filter)
                } else if saw_any && all_opp {
                    BodyTarget::filtered_any_graveyard(filter, true)
                } else {
                    BodyTarget::filtered_any_graveyard(filter, false)
                }
            }
            Self::StackSpell(filter) => BodyTarget::filtered_stack_spell(filter),
            Self::HandCard(filter) => {
                let mut saw_any = false;
                let mut all_own = true;
                let _ = filter.any_clause(|&clause| {
                    saw_any = true;
                    if !matches!(
                        clause.owner,
                        ControllerFilter::You | ControllerFilter::OwnerYou
                    ) {
                        all_own = false;
                    }
                    false
                });
                BodyTarget::filtered_hand_card(filter, saw_any && all_own)
            }
            _ => BodyTarget::SINGLE_PERMANENT,
        }
    }
    pub(crate) fn permits(
        self,
        object: &ObjectCharacteristics,
        controller: SeatId,
        seat_teams: Option<&std::collections::BTreeMap<SeatId, crate::variants::TeamId>>,
    ) -> bool {
        let is_opponent = |a: SeatId, b: SeatId| {
            a != b && !seat_teams.is_some_and(|teams| crate::variants::are_teammates(teams, a, b))
        };
        if let Self::GraveyardCard(filter) = self {
            if !matches!(object.zone, ObjectZone::Graveyard(_)) {
                return false;
            }
            let excluded = BTreeSet::new();
            let matches_clause = |clause: ObjectClause| {
                let owner_ok = match clause.owner {
                    ControllerFilter::Any => true,
                    ControllerFilter::You | ControllerFilter::OwnerYou => {
                        object.owner == controller
                    }
                    ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                        is_opponent(controller, object.owner)
                    }
                    ControllerFilter::NotYou => object.owner != controller,
                    ControllerFilter::Player(seat) => object.owner == seat,
                    ControllerFilter::OpponentOf(Some(seat)) => is_opponent(seat, object.owner),
                    ControllerFilter::RelatedPlayer
                    | ControllerFilter::OpponentOf(None)
                    | ControllerFilter::OtherOpponent
                    | ControllerFilter::ChallengeDeck
                    | ControllerFilter::ChallengeHeroes
                    | ControllerFilter::TargetPlayer
                    | ControllerFilter::TargetOpponent
                    | ControllerFilter::ActivePlayer
                    | ControllerFilter::DefendingPlayer
                    | ControllerFilter::FirstTargetController
                    | ControllerFilter::EnchantedPlayer
                    | ControllerFilter::PlayerToLeft
                    | ControllerFilter::PlayerToRight
                    | ControllerFilter::PlayerToLeftOfLoopPlayer
                    | ControllerFilter::PlayerToRightOfLoopPlayer
                    | ControllerFilter::NextPlayerInDirection(_)
                    | ControllerFilter::YourTeam
                    | ControllerFilter::TargetPlayersTeam => false,
                };
                let mv = || Some(object.defined.mana_value.clone());
                owner_ok && clause.matches_static_characteristics(object, &excluded, mv)
            };
            return filter.any_clause(|&clause| matches_clause(clause));
        }
        if let Self::StackSpell(filter) = self {
            if object.zone != ObjectZone::Stack {
                return false;
            }
            let excluded = BTreeSet::new();
            let mv = || Some(object.defined.mana_value.clone());
            return filter.any_clause(|&clause| {
                let controller_ok = match clause.controller {
                    ControllerFilter::Any => true,
                    ControllerFilter::You => object.controller == Some(controller),
                    ControllerFilter::Opponent => object
                        .controller
                        .is_some_and(|seat| is_opponent(controller, seat)),
                    ControllerFilter::NotYou => {
                        object.controller.is_some_and(|seat| seat != controller)
                    }
                    ControllerFilter::Player(seat) => object.controller == Some(seat),
                    ControllerFilter::OpponentOf(Some(seat)) => object
                        .controller
                        .is_some_and(|cand| is_opponent(seat, cand)),
                    _ => false,
                };
                controller_ok && clause.matches_static_characteristics(object, &excluded, mv)
            });
        }
        if let Self::HandCard(filter) = self {
            if !matches!(object.zone, ObjectZone::Hand(_)) {
                return false;
            }
            let excluded = BTreeSet::new();
            let mv = || Some(object.defined.mana_value.clone());
            return filter.any_clause(|&clause| {
                let owner_ok = match clause.owner {
                    ControllerFilter::Any => true,
                    ControllerFilter::You | ControllerFilter::OwnerYou => {
                        object.owner == controller
                    }
                    ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                        is_opponent(controller, object.owner)
                    }
                    ControllerFilter::NotYou => object.owner != controller,
                    ControllerFilter::Player(seat) => object.owner == seat,
                    ControllerFilter::OpponentOf(Some(seat)) => is_opponent(seat, object.owner),
                    _ => false,
                };
                owner_ok && clause.matches_static_characteristics(object, &excluded, mv)
            });
        }
        object.zone == ObjectZone::Battlefield
            && match self {
                Self::Creature | Self::CreaturePutOntoBattlefieldBySource => object.is_creature(),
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
                    object.is_creature()
                        && object
                            .controller
                            .is_some_and(|seat| is_opponent(controller, seat))
                }
                Self::Artifact => object.has_type(CardType::Artifact),
                Self::Enchantment => object.has_type(CardType::Enchantment),
                Self::Land => object.has_type(CardType::Land),
                Self::Permanent => true,
                Self::Player => false,
                Self::Matching(filter) | Self::Multiple { filter, .. } => {
                    let excluded = BTreeSet::new();
                    let matches_clause = |clause: ObjectClause| {
                        let controller_ok = match clause.controller {
                            ControllerFilter::Any => true,
                            ControllerFilter::You => object.controller == Some(controller),
                            ControllerFilter::Opponent => object
                                .controller
                                .is_some_and(|seat| is_opponent(controller, seat)),
                            ControllerFilter::NotYou => {
                                object.controller.is_some_and(|seat| seat != controller)
                            }
                            ControllerFilter::Player(seat) => object.controller == Some(seat),
                            ControllerFilter::OpponentOf(Some(seat)) => object
                                .controller
                                .is_some_and(|cand| is_opponent(seat, cand)),
                            ControllerFilter::OwnerYou
                            | ControllerFilter::OwnerOpponent
                            | ControllerFilter::RelatedPlayer
                            | ControllerFilter::OpponentOf(None)
                            | ControllerFilter::OtherOpponent
                            | ControllerFilter::ChallengeDeck
                            | ControllerFilter::ChallengeHeroes
                            | ControllerFilter::TargetPlayer
                            | ControllerFilter::TargetOpponent
                            | ControllerFilter::ActivePlayer
                            | ControllerFilter::DefendingPlayer
                            | ControllerFilter::FirstTargetController
                            | ControllerFilter::EnchantedPlayer
                            | ControllerFilter::PlayerToLeft
                            | ControllerFilter::PlayerToRight
                            | ControllerFilter::PlayerToLeftOfLoopPlayer
                            | ControllerFilter::PlayerToRightOfLoopPlayer
                            | ControllerFilter::NextPlayerInDirection(_)
                            | ControllerFilter::YourTeam
                            | ControllerFilter::TargetPlayersTeam => false,
                        };
                        let owner_ok = match clause.owner {
                            ControllerFilter::Any => true,
                            ControllerFilter::You | ControllerFilter::OwnerYou => {
                                object.owner == controller
                            }
                            ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                                is_opponent(controller, object.owner)
                            }
                            ControllerFilter::NotYou => object.owner != controller,
                            ControllerFilter::Player(seat) => object.owner == seat,
                            ControllerFilter::OpponentOf(Some(seat)) => {
                                is_opponent(seat, object.owner)
                            }
                            ControllerFilter::RelatedPlayer
                            | ControllerFilter::OpponentOf(None)
                            | ControllerFilter::OtherOpponent
                            | ControllerFilter::ChallengeDeck
                            | ControllerFilter::ChallengeHeroes
                            | ControllerFilter::TargetPlayer
                            | ControllerFilter::TargetOpponent
                            | ControllerFilter::ActivePlayer
                            | ControllerFilter::DefendingPlayer
                            | ControllerFilter::FirstTargetController
                            | ControllerFilter::EnchantedPlayer
                            | ControllerFilter::PlayerToLeft
                            | ControllerFilter::PlayerToRight
                            | ControllerFilter::PlayerToLeftOfLoopPlayer
                            | ControllerFilter::PlayerToRightOfLoopPlayer
                            | ControllerFilter::NextPlayerInDirection(_)
                            | ControllerFilter::YourTeam
                            | ControllerFilter::TargetPlayersTeam => false,
                        };
                        let mv = || Some(object.defined.mana_value.clone());
                        controller_ok
                            && owner_ok
                            && clause.matches_static_characteristics(object, &excluded, mv)
                    };
                    filter.any_clause(|&clause| matches_clause(clause))
                }
                Self::GraveyardCard(_)
                | Self::StackSpell(_)
                | Self::HandCard(_)
                | Self::Zone { .. }
                | Self::AnyZone => false,
            }
    }
}

/// Printed Aura or Equipment subtype and, for Auras, the enchant ability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentKind {
    Aura(Box<EnchantRestriction>),
    Equipment,
    Fortification,
}

impl AttachmentKind {
    /// Construct an Aura attachment kind with a boxed [`EnchantRestriction`].
    #[must_use]
    pub fn aura(restriction: EnchantRestriction) -> Self {
        Self::Aura(Box::new(restriction))
    }

    /// Return the inner [`EnchantRestriction`] if this attachment is an Aura.
    #[must_use]
    pub fn aura_restriction(&self) -> Option<&EnchantRestriction> {
        match self {
            Self::Aura(restriction) => Some(restriction),
            Self::Equipment | Self::Fortification => None,
        }
    }
}

/// Sorcery-speed attach ability and its target and source subtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachAbility {
    Reconfigure,
    Equip,
    /// Playtest (`Avacyn's Collar, the Symbol of Her Church`): sorcery-speed attach to a creature
    /// you don't control.
    Shackle,
    Fortify,
}
impl AttachAbility {
    pub(crate) fn kind(self) -> AttachmentKind {
        match self {
            Self::Equip | Self::Reconfigure | Self::Shackle => AttachmentKind::Equipment,
            Self::Fortify => AttachmentKind::Fortification,
        }
    }
    pub(crate) fn target(self) -> BodyTarget {
        match self {
            Self::Equip | Self::Reconfigure | Self::Shackle => BodyTarget::SINGLE_CREATURE,
            Self::Fortify => BodyTarget::SINGLE_PERMANENT,
        }
    }
    pub(crate) fn host_type(self) -> CardType {
        match self {
            Self::Equip | Self::Reconfigure | Self::Shackle => CardType::Creature,
            Self::Fortify => CardType::Land,
        }
    }
}
