//! Universal composable `PlayerSelector` and `ObjectQuery` algebra.
//!
//! Reuses existing [`ObjectFilter`], [`ResolvingPlayer`], [`AffectedPlayers`],
//! [`EffectSubject`], and [`ValueExpr`] without duplicating filter semantics.

use crate::{
    object_identity::ObjectId,
    program::{
        AffectedPlayers, DefinitionError, EffectSubject, LinkedExileGroup, ObjectFilter,
        ResolvingPlayer, ValueExpr,
    },
    toolbox::{
        env::BindingId,
        tags::{TagKey, TagValue},
    },
};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;

/// Composable player selector resolving to an ordered, deduplicated list of seats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerSelector {
    /// Single player resolved by the standard resolution player reference.
    Resolving(ResolvingPlayer),
    /// Explicit seat identity (used for internal/delayed triggers such as monarch combat steal).
    Fixed(crate::priority::SeatId),
    /// Player group (each player, each opponent, controller, etc.).
    Group(AffectedPlayers),
    /// Players bound in [`crate::toolbox::ExecEnv`] (or controllers of bound objects).
    Bound(BindingId),
    /// Owners of every object returned by the nested [`ObjectQuery`].
    OwnersOf(Box<ObjectQuery>),
    /// Controllers of every object returned by the nested [`ObjectQuery`].
    ControllersOf(Box<ObjectQuery>),
    /// Every active opponent of the resolving controller other than `UniqueRelatedPlayer`
    /// (e.g. "each other opponent" on combat-damage-to-opponent triggers like Hydra Omnivore).
    EachOtherOpponent,
    /// Filter players produced by `base` to those for whom `condition` holds.
    Filtered {
        base: Box<PlayerSelector>,
        condition: Box<crate::toolbox::ConditionExpr>,
    },
    /// Players from `base` tied for the highest (`highest: true`) or lowest (`highest: false`)
    /// value of `stat`.
    StatExtremum {
        base: Box<PlayerSelector>,
        stat: PlayerExtremumStat,
        highest: bool,
    },
    /// Players from `base` who were dealt combat damage this game by an object with `source_name`.
    DealtCombatDamageByNameThisGame {
        base: Box<PlayerSelector>,
        source_name: String,
    },
    /// Ordered deduplicated union of multiple player selectors (e.g. "you and another target player").
    Union(Vec<PlayerSelector>),
    /// Every player currently being attacked by a creature controlled by the resolving controller (CR 508.1).
    AttackedByController,
    /// Filter players produced by `base` to those holding the specified game-wide designation.
    WithDesignation {
        base: Box<PlayerSelector>,
        designation: PlayerDesignation,
    },
    /// Active seating neighbor of each seat produced by `base`: `left == true` selects the
    /// player to their left (next in turn order), `left == false` selects the player to their
    /// right (previous in turn order).
    SeatingNeighbor {
        base: Box<PlayerSelector>,
        left: bool,
    },
    /// Each voter who cast a vote for the given choice index in the most recent `Vote` during
    /// this resolution, in vote order (repeating a seat if they cast multiple votes for it).
    VotersFor(u8),
    /// Controller of the most recent source matching `source_filter` that dealt damage
    /// (combat-only when `combat_only`) to a player in `recipient` this turn (e.g. Suffocation).
    LastDamageSourceController {
        source_filter: Box<ObjectFilter>,
        recipient: Box<PlayerSelector>,
        combat_only: bool,
    },
    /// Controller of each attacker in `attackers` the last time it became blocked by any
    /// blocker in `blockers` this turn (from `turn_block_records`, e.g. Glyph of Reincarnation).
    LastBlockedByAttackerController {
        attackers: Box<ObjectQuery>,
        blockers: Box<ObjectQuery>,
    },
    /// Players from `base` excluding any seats currently bound in `exclude`
    /// (e.g. "choose a different opponent" per iteration).
    WithoutBound {
        base: Box<PlayerSelector>,
        exclude: BindingId,
    },
    /// Players from `base` whom the resolving source permanent did not directly attack during
    /// its controller's last combat phase (CR 508.1, e.g. Territorial Hellkite).
    NotAttackedBySourceLastCombat { base: Box<PlayerSelector> },
}

/// Game-wide player designation tested by [`PlayerSelector::WithDesignation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerDesignation {
    /// The player is the monarch (CR 724).
    Monarch,
    /// The player has the initiative (CR 725).
    Initiative,
}

/// Player metric compared by [`PlayerSelector::StatExtremum`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerExtremumStat {
    /// Player's current life total.
    LifeTotal,
    /// Number of cards in the player's hand.
    CardsInHand,
    /// Number of battlefield permanents controlled by the player matching `filter`.
    ControlledObjects(Box<ObjectFilter>),
    /// Most recent die-roll result recorded for the player (e.g. Chaos Dragon).
    LastDieRoll,
    /// Greatest mana value among pre-move snapshots owned by the player in `ExecEnv` slot (e.g. Timesifter).
    BoundSnapshotsMaxManaValue(BindingId),
}

impl PlayerSelector {
    /// Whether this selector depends on an announced target of the resolving entry.
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Resolving(p)
            | Self::Group(
                AffectedPlayers::One(p)
                | AffectedPlayers::OpponentsOf(p)
                | AffectedPlayers::EachPlayerExcept(p),
            ) => matches!(
                p,
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetSpellController
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetOwner
                    | ResolvingPlayer::ExiledTargetController
            ),
            Self::Group(_) | Self::Bound(_) | Self::Fixed(_) | Self::EachOtherOpponent => false,
            Self::OwnersOf(q) | Self::ControllersOf(q) => q.uses_target(),
            Self::Filtered { base, condition } => base.uses_target() || condition.uses_target(),
            Self::StatExtremum { base, stat, .. } => {
                base.uses_target()
                    || matches!(
                        stat,
                        PlayerExtremumStat::ControlledObjects(f)
                            if f.has_target_player() || f.uses_target_permanent()
                    )
            }
            Self::DealtCombatDamageByNameThisGame { base, .. }
            | Self::WithDesignation { base, .. } => base.uses_target(),
            Self::AttackedByController | Self::VotersFor(_) => false,
            Self::Union(sels) => sels.iter().any(Self::uses_target),
            Self::SeatingNeighbor { base, .. } => base.uses_target(),
            Self::LastDamageSourceController {
                source_filter,
                recipient,
                ..
            } => {
                source_filter.has_target_player()
                    || source_filter.uses_target_permanent()
                    || recipient.uses_target()
            }
            Self::LastBlockedByAttackerController {
                attackers,
                blockers,
            } => attackers.uses_target() || blockers.uses_target(),
            Self::WithoutBound { base, .. } | Self::NotAttackedBySourceLastCombat { base } => {
                base.uses_target()
            }
        }
    }

    /// Validate any creature-type vocabulary references inside nested queries.
    ///
    /// # Errors
    /// Returns [`DefinitionError::InvalidInstruction`] if a nested filter references an unknown subtype.
    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Resolving(_)
            | Self::Group(_)
            | Self::Bound(_)
            | Self::Fixed(_)
            | Self::EachOtherOpponent => Ok(()),
            Self::OwnersOf(q) | Self::ControllersOf(q) => q.validate_vocabulary(vocabulary),
            Self::Filtered { base, condition } => {
                base.validate_vocabulary(vocabulary)?;
                condition.validate_vocabulary(vocabulary)
            }
            Self::StatExtremum { base, stat, .. } => {
                base.validate_vocabulary(vocabulary)?;
                if let PlayerExtremumStat::ControlledObjects(f) = stat {
                    f.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
            Self::DealtCombatDamageByNameThisGame { base, .. }
            | Self::WithDesignation { base, .. } => base.validate_vocabulary(vocabulary),
            Self::AttackedByController => Ok(()),
            Self::Union(sels) => {
                for sel in sels {
                    sel.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::SeatingNeighbor { base, .. } => base.validate_vocabulary(vocabulary),
            Self::VotersFor(_) => Ok(()),
            Self::LastDamageSourceController {
                source_filter,
                recipient,
                ..
            } => {
                source_filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                recipient.validate_vocabulary(vocabulary)
            }
            Self::LastBlockedByAttackerController {
                attackers,
                blockers,
            } => {
                attackers.validate_vocabulary(vocabulary)?;
                blockers.validate_vocabulary(vocabulary)
            }
            Self::WithoutBound { base, .. } | Self::NotAttackedBySourceLastCombat { base } => {
                base.validate_vocabulary(vocabulary)
            }
        }
    }
}

/// Zone targeted by an [`ObjectQuery::ZoneScan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryZone {
    Battlefield,
    BattlefieldControlledBy(Box<PlayerSelector>),
    Hand(Box<PlayerSelector>),
    Library(Box<PlayerSelector>),
    Graveyard(Box<PlayerSelector>),
    Exile,
    ExileOwnedBy(Box<PlayerSelector>),
    Stack,
    Command,
    /// Unordered sideboard/wishboard cards owned by matching players outside the game (CR 400.11).
    OutsideTheGame(Box<PlayerSelector>),
    AllZones,
}

impl QueryZone {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Hand(p)
            | Self::Library(p)
            | Self::Graveyard(p)
            | Self::ExileOwnedBy(p)
            | Self::BattlefieldControlledBy(p)
            | Self::OutsideTheGame(p) => p.uses_target(),
            Self::Battlefield | Self::Exile | Self::Stack | Self::Command | Self::AllZones => false,
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Hand(p)
            | Self::Library(p)
            | Self::Graveyard(p)
            | Self::ExileOwnedBy(p)
            | Self::BattlefieldControlledBy(p)
            | Self::OutsideTheGame(p) => p.validate_vocabulary(vocabulary),
            Self::Battlefield | Self::Exile | Self::Stack | Self::Command | Self::AllZones => {
                Ok(())
            }
        }
    }
}

/// Slice or prefix extraction applied to an ordered zone scan (such as a library).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuerySlice {
    /// Every matching object in the zone.
    All,
    /// First `N` objects from the top of the ordered zone (filtered after slicing).
    Top(Box<ValueExpr>),
    /// Last `N` objects from the bottom of the ordered zone (filtered after slicing).
    Bottom(Box<ValueExpr>),
    /// All objects from the top of the ordered zone except the bottom `N` objects.
    AllButBottom(Box<ValueExpr>),
    /// Scan from the top until `count` objects match `filter` (or `max_cards` total objects
    /// have been scanned, whichever comes first, when `max_cards` is `Some`).
    /// When `include_non_matches` is true, returns all scanned objects up through the final match;
    /// otherwise returns only the matched objects.
    UntilMatch {
        filter: Box<ObjectFilter>,
        count: Box<ValueExpr>,
        include_non_matches: bool,
        max_cards: Option<Box<ValueExpr>>,
    },
    /// Scan from the top until the cumulative mana value of scanned objects is at least `total`.
    UntilTotalManaValue(Box<ValueExpr>),
}

impl QuerySlice {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::All => false,
            Self::Top(expr)
            | Self::Bottom(expr)
            | Self::AllButBottom(expr)
            | Self::UntilTotalManaValue(expr) => expr.uses_target(),
            Self::UntilMatch {
                filter,
                count,
                max_cards,
                ..
            } => {
                filter_uses_target(filter)
                    || count.uses_target()
                    || max_cards.as_ref().is_some_and(|m| m.uses_target())
            }
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::All => Ok(()),
            Self::Top(expr)
            | Self::Bottom(expr)
            | Self::AllButBottom(expr)
            | Self::UntilTotalManaValue(expr) => expr
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::UntilMatch {
                filter,
                count,
                max_cards,
                ..
            } => {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(max_expr) = max_cards {
                    max_expr
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
        }
    }
}

/// Universal composable object selector resolving to an ordered, deduplicated list of `ObjectId`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectQuery {
    /// Empty object set (for pure shuffle, tag, or bind operations).
    Empty,
    /// Explicit live object IDs (e.g. delayed return/exile/sacrifice triggers).
    Fixed(Vec<ObjectId>),
    /// Scan a zone, optionally slicing top/bottom/until-match, and filter with [`ObjectFilter`].
    ZoneScan {
        zone: QueryZone,
        filter: Box<ObjectFilter>,
        slice: QuerySlice,
    },
    /// Objects stored in [`crate::toolbox::ExecEnv`] at `binding`.
    Bound(BindingId),
    /// Objects stored in [`crate::toolbox::ExecEnv`] at `binding`, filtered by `filter`.
    BoundFiltered {
        binding: BindingId,
        filter: Box<ObjectFilter>,
    },
    /// Filter any nested [`ObjectQuery`] with an [`ObjectFilter`].
    Filtered {
        source: Box<ObjectQuery>,
        filter: Box<ObjectFilter>,
    },
    /// Take at most `count` leading objects from a nested [`ObjectQuery`].
    Take {
        source: Box<ObjectQuery>,
        count: Box<ValueExpr>,
    },
    /// Every still-legal object target announced for the resolving spell or ability.
    Targets,
    /// Every still-legal permanent target announced for the resolving entry plus any soulbond paired partner.
    TargetsWithPairedPartner,
    /// The resolving spell or ability's source object.
    Source,
    /// The permanent that granted a Layer 6 activated ability (e.g. an Equipment granting an
    /// ability to its equipped creature), falling back to [`Self::Source`] when not granted.
    GrantingSource,
    /// Triggering subject object(s) of the resolving triggered ability.
    TriggerSubject,
    /// Permanent or player-attached host of the resolving source.
    AttachedHost,
    /// Objects moved by the preceding instruction in this resolution.
    LastMoved,
    /// Cards destroyed by the preceding destroy instruction in this resolution.
    DestroyedThisWay,
    /// Tokens created earlier during this resolution.
    CreatedTokens,
    /// Top/revealed card remembered during this resolution.
    Revealed,
    /// Remembered/linked target pair element (`0` = first, `1` = second).
    LinkedTarget { index: u8 },
    /// Cards currently in exile linked to the resolving source (optionally scoped by group).
    LinkedExile { group: Option<LinkedExileGroup> },
    /// Composable [`EffectSubject`] adapter (triggering attacker/group/target, same-name/color sets).
    EffectSubject(Box<EffectSubject>),
    /// Objects bearing a metadata tag or partition membership in [`crate::toolbox::ObjectTagStore`].
    Tagged {
        key: TagKey,
        value: Option<TagValue>,
        zone: Option<QueryZone>,
        filter: Option<Box<ObjectFilter>>,
    },
    /// Ordered set union of sub-queries.
    Union(Vec<ObjectQuery>),
    /// Objects in `left` that are not in `right`.
    Difference(Box<ObjectQuery>, Box<ObjectQuery>),
    /// Objects present in both `left` and `right`.
    Intersect(Box<ObjectQuery>, Box<ObjectQuery>),
}

impl ObjectQuery {
    /// Convenience constructor for scanning all matching objects in a zone.
    #[must_use]
    pub fn zone(zone: QueryZone, filter: ObjectFilter) -> Self {
        Self::ZoneScan {
            zone,
            filter: Box::new(filter),
            slice: QuerySlice::All,
        }
    }

    /// Convenience constructor wrapping an existing query with an [`ObjectFilter`].
    #[must_use]
    pub fn filtered(source: Self, filter: ObjectFilter) -> Self {
        Self::Filtered {
            source: Box::new(source),
            filter: Box::new(filter),
        }
    }

    /// Convenience constructor returning objects in `left` not in `right`, preserving order.
    #[must_use]
    pub fn difference(left: Self, right: Self) -> Self {
        Self::Difference(Box::new(left), Box::new(right))
    }

    /// Convert a legacy [`crate::program::MoveSubjectRef`] into an orthogonal [`ObjectQuery`].
    #[must_use]
    pub fn from_move_subject(subj: crate::program::MoveSubjectRef) -> Self {
        use crate::program::MoveSubjectRef;
        match subj {
            MoveSubjectRef::AbilitySource => Self::Source,
            MoveSubjectRef::TargetObject => Self::Targets,
            MoveSubjectRef::AttachedHost => Self::AttachedHost,
            MoveSubjectRef::TriggeringObject => Self::TriggerSubject,
            MoveSubjectRef::LastMoved => Self::LastMoved,
            MoveSubjectRef::CreatedTokens => Self::CreatedTokens,
            MoveSubjectRef::RevealedCard => Self::Revealed,
            MoveSubjectRef::RememberedFirst => Self::LinkedTarget { index: 0 },
            MoveSubjectRef::RememberedSecond => Self::LinkedTarget { index: 1 },
            MoveSubjectRef::Bound(slot) => Self::Bound(slot),
        }
    }

    /// Convert a simple [`ObjectQuery`] back into a [`crate::program::MoveSubjectRef`], if exact.
    #[must_use]
    pub fn to_move_subject(&self) -> Option<crate::program::MoveSubjectRef> {
        use crate::program::MoveSubjectRef;
        match self {
            Self::Source => Some(MoveSubjectRef::AbilitySource),
            Self::Targets => Some(MoveSubjectRef::TargetObject),
            Self::AttachedHost => Some(MoveSubjectRef::AttachedHost),
            Self::TriggerSubject => Some(MoveSubjectRef::TriggeringObject),
            Self::LastMoved => Some(MoveSubjectRef::LastMoved),
            Self::CreatedTokens => Some(MoveSubjectRef::CreatedTokens),
            Self::Revealed => Some(MoveSubjectRef::RevealedCard),
            Self::LinkedTarget { index: 0 } => Some(MoveSubjectRef::RememberedFirst),
            Self::LinkedTarget { index: 1 } => Some(MoveSubjectRef::RememberedSecond),
            _ => None,
        }
    }

    /// Whether this query depends on an announced target.
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Targets | Self::TargetsWithPairedPartner => true,
            Self::LinkedTarget { .. } => false,
            Self::Empty
            | Self::Fixed(_)
            | Self::Bound(_)
            | Self::Source
            | Self::GrantingSource
            | Self::TriggerSubject
            | Self::AttachedHost
            | Self::LastMoved
            | Self::DestroyedThisWay
            | Self::CreatedTokens
            | Self::Revealed
            | Self::LinkedExile { .. } => false,
            Self::BoundFiltered { filter, .. } => filter_uses_target(filter),
            Self::Filtered { source, filter } => source.uses_target() || filter_uses_target(filter),
            Self::Take { source, count } => source.uses_target() || count.uses_target(),
            Self::EffectSubject(subject) => match **subject {
                EffectSubject::TargetObject
                | EffectSubject::TargetAndSameNameMatching(_)
                | EffectSubject::MatchingOtherThanTarget(_)
                | EffectSubject::TargetAndSharingColorMatching(_) => true,
                EffectSubject::Matching(filter) => filter_uses_target(&filter),
                _ => false,
            },
            Self::ZoneScan {
                zone,
                filter,
                slice,
            } => zone.uses_target() || filter_uses_target(filter) || slice.uses_target(),
            Self::Tagged { zone, filter, .. } => {
                zone.as_ref().is_some_and(QueryZone::uses_target)
                    || filter.as_deref().is_some_and(filter_uses_target)
            }
            Self::Union(qs) => qs.iter().any(Self::uses_target),
            Self::Difference(a, b) | Self::Intersect(a, b) => a.uses_target() || b.uses_target(),
        }
    }

    /// Validate all nested filters and value expressions against `vocabulary`.
    ///
    /// # Errors
    /// Returns [`DefinitionError::InvalidInstruction`] if any nested filter or expression is invalid.
    /// Whether this query can be evaluated purely from a static world snapshot without resolution bindings or targets.
    #[must_use]
    pub(crate) fn is_world_evaluable(&self) -> bool {
        let player_ok = |sel: &PlayerSelector| {
            matches!(
                sel,
                PlayerSelector::Resolving(
                    ResolvingPlayer::Controller | ResolvingPlayer::SourceOwner
                ) | PlayerSelector::Group(
                    AffectedPlayers::EachPlayer
                        | AffectedPlayers::EachOpponent
                        | AffectedPlayers::EachOtherPlayer
                        | AffectedPlayers::OpponentsOf(
                            ResolvingPlayer::Controller | ResolvingPlayer::SourceOwner
                        )
                        | AffectedPlayers::EachPlayerExcept(
                            ResolvingPlayer::Controller | ResolvingPlayer::SourceOwner
                        )
                )
            )
        };
        match self {
            Self::Empty | Self::Source | Self::AttachedHost | Self::LinkedExile { .. } => true,
            Self::ZoneScan {
                zone,
                filter,
                slice: QuerySlice::All,
            } => {
                let zone_ok = match zone {
                    QueryZone::Battlefield
                    | QueryZone::Exile
                    | QueryZone::Stack
                    | QueryZone::Command => true,
                    QueryZone::BattlefieldControlledBy(ps)
                    | QueryZone::Hand(ps)
                    | QueryZone::Graveyard(ps)
                    | QueryZone::ExileOwnedBy(ps) => player_ok(ps),
                    QueryZone::Library(_) | QueryZone::OutsideTheGame(_) | QueryZone::AllZones => {
                        false
                    }
                };
                zone_ok && !self.uses_target() && filter.chosen_type_slot().is_none()
            }
            Self::Filtered { source, filter } => {
                source.is_world_evaluable()
                    && !self.uses_target()
                    && filter.chosen_type_slot().is_none()
            }
            Self::Union(qs) => qs.iter().all(Self::is_world_evaluable),
            Self::Intersect(a, b) | Self::Difference(a, b) => {
                a.is_world_evaluable() && b.is_world_evaluable()
            }
            _ => false,
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Empty
            | Self::Fixed(_)
            | Self::Bound(_)
            | Self::Targets
            | Self::TargetsWithPairedPartner
            | Self::Source
            | Self::GrantingSource
            | Self::TriggerSubject
            | Self::AttachedHost
            | Self::LastMoved
            | Self::DestroyedThisWay
            | Self::CreatedTokens
            | Self::Revealed
            | Self::LinkedTarget { .. }
            | Self::LinkedExile { .. } => Ok(()),
            Self::BoundFiltered { filter, .. } => filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::Filtered { source, filter } => {
                source.validate_vocabulary(vocabulary)?;
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)
            }
            Self::Take { source, count } => {
                source.validate_vocabulary(vocabulary)?;
                count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)
            }
            Self::EffectSubject(subject) => subject
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::ZoneScan {
                zone,
                filter,
                slice,
            } => {
                zone.validate_vocabulary(vocabulary)?;
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                slice.validate_vocabulary(vocabulary)
            }
            Self::Tagged { zone, filter, .. } => {
                if let Some(z) = zone {
                    z.validate_vocabulary(vocabulary)?;
                }
                if let Some(f) = filter {
                    f.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
            Self::Union(qs) => {
                for q in qs {
                    q.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::Difference(a, b) | Self::Intersect(a, b) => {
                a.validate_vocabulary(vocabulary)?;
                b.validate_vocabulary(vocabulary)
            }
        }
    }
}

pub(crate) fn filter_uses_target(f: &ObjectFilter) -> bool {
    f.has_target_player() || f.uses_target_permanent()
}
