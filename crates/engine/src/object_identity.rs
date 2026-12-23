//! Shared card/token incarnation bookkeeping (CR 108, 111 and 400.7).
//!
//! Trusted kernel continuations only: callers first resolve legality, replacements and
//! any information retained by a CR 400.7 exception. This module does not implement
//! those rules, hidden-information projections or planar ownership.
mod components;
use crate::draw::{DrawEvent, DrawJournal, LibraryDraw};
use crate::priority::SeatId;
use crate::program::{DefinitionError, Program};
use crate::shuffle::{EntropyError, EntropyTape, LibraryShuffle, SHUFFLE_ALGORITHM, ShuffleRecord};
use components::CombinedPermanent;
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod token_tests;

/// One card supplied to this game, not a catalogue ID, collection grant or rules target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CardId(pub u64);

/// One incarnation of a card or token within one registry/game. The enclosing host binds
/// handles to that game and serializes competing successors. Within the accepted
/// state, a stale incarnation cannot address a returned card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectId(u64);
impl ObjectId {
    // GameObjects starts at one and allocates once per card in seed order.
    pub(crate) fn for_seed_index(index: usize) -> Option<Self> {
        u64::try_from(index).ok()?.checked_add(1).map(Self)
    }
    pub(crate) const SENTINEL: Self = Self(u64::MAX);
    #[must_use]
    pub(crate) const fn raw(self) -> u64 {
        self.0
    }
    #[cfg(test)]
    pub(crate) const fn for_test(id: u64) -> Self {
        Self(id)
    }
}

/// Opaque control-history identity within one registry and object incarnation.
/// Its source is the registry's checked revision, not a game turn number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ControlEpoch(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ControlHistory {
    epoch: ControlEpoch,
    turn_start_epoch: Option<ControlEpoch>,
}
impl ControlHistory {
    fn new(revision: u64) -> Self {
        Self {
            epoch: ControlEpoch(revision),
            turn_start_epoch: None,
        }
    }
}

/// Individual players have distinct libraries, hands and graveyards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectZone {
    Library(SeatId),
    Hand(SeatId),
    Graveyard(SeatId),
    Battlefield,
    Stack,
    Exile,
    Command,
    /// CR 407: Ante zone holding cards anted during an ante game.
    Ante,
    /// Unordered sideboard/wishboard cards owned by `SeatId` outside the game (CR 400.11).
    OutsideTheGame(SeatId),
    /// Un-set (`AWOL`): the absolutely-removed-from-the-freaking-game-forever zone,
    /// completely disjoint from Exile so no Exile-referencing effect can ever return objects from it.
    AbsolutelyRemovedFromTheFreakingGameForever,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum OrderedZone {
    Library(SeatId),
    Graveyard(SeatId),
}
impl OrderedZone {
    fn from_zone(zone: ObjectZone) -> Option<Self> {
        match zone {
            ObjectZone::Library(owner) => Some(Self::Library(owner)),
            ObjectZone::Graveyard(owner) => Some(Self::Graveyard(owner)),
            _ => None,
        }
    }
    fn inconsistency(self) -> ObjectIdentityError {
        match self {
            Self::Library(_) => ObjectIdentityError::InconsistentLibrary,
            Self::Graveyard(_) => ObjectIdentityError::InconsistentOrderedZone,
        }
    }
}

/// Already-established placement. Owned zones always resolve to this card's owner
/// (CR 400.3); a controller must be supplied for a spell or permanent (CR 108.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDestination {
    LibraryTop,
    LibraryBottom,
    /// Zero-based index from the top of the owner's library (1 = second from the top).
    LibraryFromTop(u8),
    Hand,
    /// Put the card into a specific player's hand while preserving its original `owner`
    /// (e.g. drawing from another player's library).
    HandOf(SeatId),
    Graveyard,
    Battlefield {
        controller: SeatId,
    },
    Stack {
        controller: SeatId,
    },
    Exile,
    Command,
    /// CR 407: Move a card to the ante zone.
    Ante,
    /// Place a card outside the game in its owner's sideboard/wishboard (CR 400.11).
    OutsideTheGame,
    /// Un-set (`AWOL`): move a card into the absolutely-removed-from-the-freaking-game-forever zone.
    AbsolutelyRemovedFromTheFreakingGameForever,
}
impl ObjectDestination {
    pub(crate) fn placement(self, owner: SeatId) -> (ObjectZone, Option<SeatId>) {
        match self {
            Self::LibraryTop | Self::LibraryBottom | Self::LibraryFromTop(_) => {
                (ObjectZone::Library(owner), None)
            }
            Self::Hand => (ObjectZone::Hand(owner), None),
            Self::HandOf(holder) => (ObjectZone::Hand(holder), None),
            Self::Graveyard => (ObjectZone::Graveyard(owner), None),
            Self::Battlefield { controller } => (ObjectZone::Battlefield, Some(controller)),
            Self::Stack { controller } => (ObjectZone::Stack, Some(controller)),
            Self::Exile => (ObjectZone::Exile, None),
            Self::Command => (ObjectZone::Command, None),
            Self::Ante => (ObjectZone::Ante, None),
            Self::OutsideTheGame => (ObjectZone::OutsideTheGame(owner), None),
            Self::AbsolutelyRemovedFromTheFreakingGameForever => (
                ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever,
                None,
            ),
        }
    }
}

/// Minimal identity/location snapshot, deliberately not a complete Magic object.
/// Origin survives copying, control changes and zone movement (CR 111.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectOrigin {
    Card(CardId),
    PermanentSpellCopy { definition: Box<Program> },
    SpellCopy { definition: Box<Program> },
    Token { definition: Box<Program> },
}

/// One current incarnation with its immutable origin and ordinary location/status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObject {
    // Physical card created by a rule after setup. This is provenance only:
    // it grants no visibility, printing identity, or deck membership.
    conjured: bool,
    #[cfg(debug_assertions)]
    pub(crate) developer_printing: Option<std::sync::Arc<DeveloperPrinting>>,
    combined: Option<Box<CombinedPermanent>>,
    // On the top component’s destination incarnation, remember its simultaneous
    // arrivals. Receipts reconstructed from exact before/after objects keep this cut.
    other_arrivals: Option<std::sync::Arc<[ObjectId]>>,
    adventure: bool,
    prototype: bool,
    split_half: Option<crate::program::SplitHalf>,
    transformed: bool,
    last_transformed_at: Option<u64>,
    id: ObjectId,
    origin: ObjectOrigin,
    owner: SeatId,
    zone: ObjectZone,
    controller: Option<SeatId>,
    default_controller: Option<SeatId>,
    tapped: Option<bool>,
    control_history: Option<ControlHistory>,
    corpse_return: bool,
    unearthed: bool,
    face_down: Option<crate::face_down::FaceDownKind>,
}
/// Frozen official card and printing IDs for a card created after deck admission.
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeveloperPrinting {
    pub definition: [u8; 16],
    pub printing: [u8; 16],
}

impl GameObject {
    /// True for a rules-created physical card, including after it changes zones.
    #[must_use]
    pub fn was_conjured(&self) -> bool {
        self.conjured
    }

    /// Retain art across changes of zone without attributing it to the starting deck.
    #[cfg(debug_assertions)]
    #[must_use]
    pub fn developer_printing(&self) -> Option<&DeveloperPrinting> {
        self.developer_printing.as_deref()
    }

    /// Command-zone synthetic appearance anchor for an emblem's authored triggered abilities.
    pub(crate) fn synthetic_emblem(controller: SeatId) -> Self {
        Self {
            #[cfg(debug_assertions)]
            developer_printing: None,
            conjured: false,
            combined: None,
            other_arrivals: None,
            adventure: false,
            prototype: false,
            split_half: None,
            transformed: false,
            last_transformed_at: None,
            id: ObjectId::SENTINEL,
            origin: ObjectOrigin::Token {
                definition: Box::new(Program::enchantment(None)),
            },
            owner: controller,
            zone: ObjectZone::Command,
            controller: Some(controller),
            default_controller: Some(controller),
            tapped: None,
            control_history: None,
            corpse_return: false,
            unearthed: false,
            face_down: None,
        }
    }
    /// A transforming permanent retains its exact identity when changing face.
    pub fn transformed(&self) -> bool {
        self.transformed
    }
    /// Transformation sequence number for CR 701.27f checks.
    pub fn last_transformed_at(&self) -> Option<u64> {
        self.last_transformed_at
    }
    /// Whether this object was cast using its prototype characteristics (CR 702.160).
    pub fn prototype(&self) -> bool {
        self.prototype
    }
    /// Public face-down status of this incarnation, including the casting announcement.
    pub fn face_down(&self) -> Option<crate::face_down::FaceDownKind> {
        self.face_down
    }

    pub(crate) fn has_corpse_return(&self) -> bool {
        self.corpse_return
    }
    /// Whether this exact permanent incarnation has an unearth departure replacement.
    pub fn is_unearthed(&self) -> bool {
        self.unearthed
    }
    pub(crate) fn unearth_destination(&self, destination: ObjectDestination) -> ObjectDestination {
        if (self.unearthed || self.corpse_return)
            && !matches!(destination, ObjectDestination::Battlefield { .. })
        {
            ObjectDestination::Exile
        } else {
            destination
        }
    }
    pub fn id(&self) -> ObjectId {
        self.id
    }
    /// Physical-card provenance, absent for a token even when it copies a card.
    pub fn card_id(&self) -> Option<CardId> {
        match self.origin {
            ObjectOrigin::Card(card) => Some(card),
            ObjectOrigin::PermanentSpellCopy { .. }
            | ObjectOrigin::SpellCopy { .. }
            | ObjectOrigin::Token { .. } => None,
        }
    }
    /// Immutable card provenance or the token's owned baseline definition.
    pub fn origin(&self) -> &ObjectOrigin {
        &self.origin
    }
    /// Whether this incarnation has token origin, independently of copy effects.
    pub fn is_token(&self) -> bool {
        matches!(self.origin, ObjectOrigin::Token { .. })
    }
    /// Whether this incarnation is a non-permanent spell copy created on the stack (CR 707.12).
    pub fn is_spell_copy(&self) -> bool {
        matches!(self.origin, ObjectOrigin::SpellCopy { .. })
    }
    /// Whether this incarnation is a permanent spell copy (CR 707.10f / 111.13).
    pub fn is_permanent_spell_copy(&self) -> bool {
        matches!(self.origin, ObjectOrigin::PermanentSpellCopy { .. })
    }
    /// Which printed part is active on the physical card before copy effects.
    pub(crate) fn printing_face(&self) -> usize {
        use crate::program::SplitHalf;
        match self.split_half {
            Some(SplitHalf::Left) => 0,
            Some(SplitHalf::Right) => 1,
            Some(SplitHalf::Extra(i)) => usize::from(i) + 2,
            None => usize::from(self.adventure || self.transformed),
        }
    }
    /// Front/untransformed baseline definition belonging to this origin (before copy effects).
    pub(crate) fn front_program<'a>(
        &'a self,
        programs: &'a BTreeMap<CardId, Program>,
    ) -> Option<&'a Program> {
        if let Some(combined) = &self.combined {
            return Some(&combined.definition);
        }
        match &self.origin {
            ObjectOrigin::Card(card) => programs.get(card),
            ObjectOrigin::PermanentSpellCopy { definition }
            | ObjectOrigin::SpellCopy { definition }
            | ObjectOrigin::Token { definition } => Some(definition),
        }
    }
    /// Baseline before copy effects, from the sole definition belonging to this origin.
    pub(crate) fn base_program<'a>(
        &'a self,
        programs: &'a BTreeMap<CardId, Program>,
    ) -> Option<&'a Program> {
        if let Some(combined) = &self.combined {
            return Some(&combined.definition);
        }
        match &self.origin {
            ObjectOrigin::Card(card) => {
                let front = programs.get(card)?;
                if let Some(half) = self.split_half {
                    front.split.as_ref().and_then(|split| split.try_half(half))
                } else if self.adventure {
                    front.adventure.as_deref()
                } else if self.prototype {
                    front.prototype.as_deref()
                } else if self.transformed {
                    front.back_face().or(Some(front))
                } else {
                    Some(front)
                }
            }
            ObjectOrigin::PermanentSpellCopy { definition }
            | ObjectOrigin::Token { definition } => {
                if let Some(half) = self.split_half
                    && self.zone == ObjectZone::Stack
                {
                    definition
                        .split
                        .as_ref()
                        .and_then(|split| split.try_half(half))
                } else if self.transformed {
                    definition.back_face().or(Some(definition))
                } else {
                    Some(definition)
                }
            }
            ObjectOrigin::SpellCopy { definition } => Some(definition),
        }
    }
    pub fn owner(&self) -> SeatId {
        self.owner
    }
    pub fn zone(&self) -> ObjectZone {
        self.zone
    }
    pub fn controller(&self) -> Option<SeatId> {
        self.controller
    }
    /// Additional arrivals materialized when a combined permanent separated on this move.
    pub(crate) fn other_arrival_ids(&self) -> &[ObjectId] {
        self.other_arrivals.as_deref().unwrap_or(&[])
    }
    /// Selected half of a split spell on the stack (CR 709.3).
    pub(crate) fn split_half(&self) -> Option<crate::program::SplitHalf> {
        self.split_half
    }
    pub(crate) fn is_adventure(&self) -> bool {
        self.adventure
    }
    /// Malformed appearance probe only; no admitted registry transition uses this.
    #[cfg(test)]
    pub(crate) fn qualification_without_controller(&self) -> Self {
        Self {
            controller: None,
            ..self.clone()
        }
    }
    /// Controller before continuous control effects, independently of ownership.
    /// Stack placement retains the original caster for the later CR 110.2b case.
    pub fn default_controller(&self) -> Option<SeatId> {
        self.default_controller
    }
    /// Physical status exists only on the battlefield (CR 110.5).
    pub fn tapped(&self) -> Option<bool> {
        self.tapped
    }
    /// Current battlefield control interval; absent outside the battlefield.
    pub fn control_epoch(&self) -> Option<ControlEpoch> {
        self.control_history.map(|history| history.epoch)
    }
    /// Snapshot of this object prior to conjuring, located outside the game.
    pub(crate) fn as_outside_the_game(&self) -> Self {
        let mut copy = self.clone();
        copy.zone = ObjectZone::OutsideTheGame(self.owner);
        copy.controller = None;
        copy.default_controller = None;
        copy.tapped = None;
        copy.control_history = None;
        copy
    }
    /// Whether this incarnation has stayed under its current controller since
    /// that player's most-recent recorded turn start. This history fact does not
    /// implement attack legality, haste or tap-symbol ability restrictions.
    pub fn has_continuous_control_since_turn_start(&self) -> Option<bool> {
        self.control_history
            .map(|history| history.turn_start_epoch == Some(history.epoch))
    }
}

/// Immutable native state for current cards/tokens; not a public API or durable commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObjects {
    pub(crate) day_night: crate::day_night::DayNight,
    pub(crate) daybound_cards: std::collections::BTreeSet<CardId>,
    /// Owners whose tokens become cards that are still tokens (`TokensBecomeCards`),
    /// allowing departed tokens to persist and move between non-battlefield zones.
    pub(crate) persistent_token_owners: std::collections::BTreeSet<SeatId>,
    revision: u64,
    next_identity: u64,
    current: BTreeMap<ObjectId, GameObject>,
    /// Exact permanents treated as nonexistent until this player's untap, including indirect attachments.
    phased_out: BTreeMap<ObjectId, SeatId>,
    by_card: BTreeMap<CardId, ObjectId>,
    ordered_zones: BTreeMap<OrderedZone, Vec<ObjectId>>,
}

/// Internal evidence for a later authoritative event; never a seat-safe projection.
/// The prior snapshot is retained for the kernel's last-known-information processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectChange {
    pub next: GameObjects,
    pub before: Option<GameObject>,
    pub after: GameObject,
}
/// An actual same-incarnation controller transition at one rules cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerChange {
    /// Physical snapshot before the effective controller changed.
    pub before: GameObject,
    /// Physical snapshot after the change, including the new control epoch.
    pub after: GameObject,
}
#[derive(Clone, Copy)]
enum ControllerUpdate {
    Baseline,
    Effective,
}

/// Actual physical movement evidence without ownership of another registry.
/// These native snapshots require projection before exposure to a player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMovement {
    pub before: GameObject,
    pub after: GameObject,
}

impl ObjectMovement {
    /// Exact destination incarnations created by this movement. A combined permanent
    /// leaves once, but produces a distinct arrival for each component (CR 730.3).
    pub fn arrivals(&self) -> impl Iterator<Item = ObjectId> + '_ {
        std::iter::once(self.after.id()).chain(
            self.after
                .other_arrivals
                .iter()
                .flat_map(|ids| ids.iter().copied()),
        )
    }
}

/// A legal attempted move may do nothing for a token that already left the
/// battlefield (CR 111.8). That is distinct from a rejected transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoneMoveOutcome {
    Moved {
        movement: ObjectMovement,
    },
    Unchanged {
        object: GameObject,
        reason: UnchangedMoveReason,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Rules reason for a successful attempted move that did not change zones.
pub enum UnchangedMoveReason {
    DepartedToken,
}
impl ZoneMoveOutcome {
    /// Require an actual movement after a caller established that premise.
    ///
    /// # Errors
    /// Returns `UnexpectedUnchangedMove` for an unchanged rules outcome.
    pub fn into_moved(self) -> Result<ObjectMovement, ObjectIdentityError> {
        match self {
            Self::Moved { movement } => Ok(movement),
            Self::Unchanged { .. } => Err(ObjectIdentityError::UnexpectedUnchangedMove),
        }
    }
}
/// Successor plus the actual result, including legal unchanged work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneMoveResult {
    pub next: GameObjects,
    pub outcome: ZoneMoveOutcome,
}
impl ZoneMoveResult {
    /// Adapter for validated card/BF operations that require actual movement.
    ///
    /// # Errors
    /// Returns `UnexpectedUnchangedMove` rather than fabricating before/after
    /// evidence when the attempted operation did not move its object.
    pub fn require_moved(self) -> Result<ObjectChange, ObjectIdentityError> {
        let movement = self.outcome.into_moved()?;
        Ok(ObjectChange {
            next: self.next,
            before: Some(movement.before),
            after: movement.after,
        })
    }
}
/// One registry successor and its actual newly inserted objects in input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectInsertions {
    pub next: GameObjects,
    pub objects: Vec<GameObject>,
}

/// Actual cessation, separate from creation or movement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectRemoval {
    pub next: GameObjects,
    pub object: GameObject,
}

/// Current-operation object status evidence without another registry owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectStatusChange {
    pub before: GameObject,
    pub after: GameObject,
}

/// Rejections and operational exhaustion do not choose a game result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectIdentityError {
    Entropy(EntropyError),
    InvalidLibraryOrder,
    InconsistentLibrary,
    InconsistentOrderedZone,
    NegativeDrawCount,
    StaleRevision,
    RevisionExhausted,
    IdentityExhausted,
    CardAlreadyPresent,
    NotCard,
    UnknownObject,
    SameZone,
    /// Invalid or stale component set for a merged or melded permanent.
    InvalidCombination,
    NoController,
    NotPermanent,
    StatusUnchanged,
    InvalidTokenDefinition(DefinitionError),
    InconsistentTokenBatch,
    TokenCapacity,
    NotDepartedToken,
    UnexpectedUnchangedMove,
}

impl GameObjects {
    #[cfg(debug_assertions)]
    pub(crate) fn mark_developer_card(
        &mut self,
        object: ObjectId,
        printing: DeveloperPrinting,
    ) -> Result<(), ObjectIdentityError> {
        let card = self
            .current
            .get_mut(&object)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        card.developer_printing = Some(std::sync::Arc::new(printing));
        Ok(())
    }

    pub(crate) fn attack_allocation_mark(&self) -> [u64; 2] {
        [self.revision, self.next_identity]
    }
    pub(crate) fn retain_attack_mark(&mut self, mark: [u64; 2]) {
        self.revision = self.revision.max(mark[0]);
        self.next_identity = self.next_identity.max(mark[1]);
    }

    /// Reverse an unfinished cast from exile, the graveyard or the top of a library, preserving every other object
    /// and all later mana-ability side effects. This is not a new zone change.
    pub(crate) fn reverse_cast_announcement(
        &self,
        before: &GameObject,
        stack_object: ObjectId,
        graveyard_below: &[ObjectId],
    ) -> Result<Self, ObjectIdentityError> {
        let actual = self
            .current
            .get(&stack_object)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        let card = before.card_id().ok_or(ObjectIdentityError::NotCard)?;
        if !matches!(
            before.zone(),
            ObjectZone::Hand(_)
                | ObjectZone::Graveyard(_)
                | ObjectZone::Library(_)
                | ObjectZone::Exile
                | ObjectZone::Command
        ) || actual.zone() != ObjectZone::Stack
            || actual.card_id() != Some(card)
            || self.current.contains_key(&before.id())
            || self.by_card.get(&card) != Some(&stack_object)
        {
            return Err(ObjectIdentityError::UnknownObject);
        }
        let mut next = self.clone();
        next.revision = self.next_revision(self.revision)?;
        next.current.remove(&stack_object);
        next.current.insert(before.id(), before.clone());
        next.by_card.insert(card, before.id());
        if let ObjectZone::Graveyard(owner) = before.zone() {
            let cards = next
                .ordered_zones
                .entry(OrderedZone::Graveyard(owner))
                .or_default();
            let at = graveyard_below
                .iter()
                .find_map(|id| cards.iter().position(|current| current == id))
                .unwrap_or(cards.len());
            cards.insert(at, before.id());
        }
        if let ObjectZone::Library(owner) = before.zone() {
            let cards = next
                .ordered_zones
                .entry(OrderedZone::Library(owner))
                .or_default();
            let at = if graveyard_below.is_empty() {
                0
            } else {
                graveyard_below
                    .iter()
                    .find_map(|id| cards.iter().position(|current| current == id))
                    .unwrap_or(cards.len())
            };
            cards.insert(at, before.id());
        }
        Ok(next)
    }
    /// CR 614.12: Produce a read-only prospective snapshot with `object` placed on the battlefield
    /// under `controller` (optionally using `definition_override` for a copied permanent) so full
    /// layer evaluation can determine how continuous effects already on the battlefield affect it.
    pub(crate) fn with_prospective_battlefield_entrant(
        &self,
        object: ObjectId,
        controller: SeatId,
        definition_override: Option<&Program>,
    ) -> Option<Self> {
        let prev_zone = self.current.get(&object)?.zone;
        let mut next = self.clone();
        if let Some(ordered) = OrderedZone::from_zone(prev_zone)
            && let Some(list) = next.ordered_zones.get_mut(&ordered)
        {
            list.retain(|&id| id != object);
        }
        let card = next.current.get_mut(&object)?;
        card.zone = ObjectZone::Battlefield;
        card.controller = Some(controller);
        if card.default_controller.is_none() {
            card.default_controller = Some(controller);
        }
        if card.tapped.is_none() {
            card.tapped = Some(false);
        }
        if let Some(def) = definition_override {
            card.adventure = false;
            card.prototype = false;
            card.split_half = None;
            card.transformed = false;
            card.face_down = None;
            if !matches!(card.origin, ObjectOrigin::Card(_)) {
                card.origin = ObjectOrigin::Token {
                    definition: Box::new(def.clone()),
                };
            }
        }
        Some(next)
    }
    pub fn new(revision: u64) -> Self {
        Self {
            revision,
            next_identity: 1,
            day_night: crate::day_night::DayNight::Neither,
            daybound_cards: Default::default(),
            persistent_token_owners: Default::default(),
            current: BTreeMap::new(),
            phased_out: BTreeMap::new(),
            by_card: BTreeMap::new(),
            ordered_zones: BTreeMap::new(),
        }
    }
    pub(crate) fn next_incarnation(&self) -> ObjectId {
        ObjectId(self.next_identity)
    }
    pub(crate) fn control_cut(&self) -> ControlEpoch {
        ControlEpoch(self.revision)
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Next checked incarnation allocation, for privileged native inspection.
    pub fn next_identity_sequence(&self) -> u64 {
        self.next_identity
    }
    /// Highest `CardId` currently tracked by this registry, if any.
    pub(crate) fn max_card_id(&self) -> Option<CardId> {
        self.by_card.keys().next_back().copied()
    }
    /// Select the alternative characteristics in a prospective cast or on the stack.
    pub(crate) fn select_split_half(
        &mut self,
        id: ObjectId,
        half: crate::program::SplitHalf,
    ) -> Result<(), ObjectIdentityError> {
        let object = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if object.card_id().is_none() || object.face_down.is_some() {
            return Err(ObjectIdentityError::NotCard);
        }
        object.split_half = Some(half);
        Ok(())
    }
    pub(crate) fn select_reverse_spell(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let card = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if card.card_id().is_none() || card.face_down.is_some() {
            return Err(ObjectIdentityError::NotCard);
        }
        card.transformed = true;
        Ok(())
    }
    pub(crate) fn select_prototype(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let object = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if object.card_id().is_none() || object.face_down.is_some() {
            return Err(ObjectIdentityError::NotCard);
        }
        object.prototype = true;
        Ok(())
    }
    pub(crate) fn enter_transformed(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let card = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if card.card_id().is_none() || card.zone != ObjectZone::Battlefield {
            return Err(ObjectIdentityError::NotPermanent);
        }
        card.transformed = true;
        Ok(())
    }
    pub(crate) fn set_transformed_in_zone(
        &mut self,
        id: ObjectId,
        transformed: bool,
    ) -> Result<(), ObjectIdentityError> {
        let card = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if card.card_id().is_none() {
            return Err(ObjectIdentityError::NotCard);
        }
        card.transformed = transformed;
        Ok(())
    }
    pub(crate) fn select_adventure(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let object = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if object.card_id().is_none() || object.face_down.is_some() {
            return Err(ObjectIdentityError::NotCard);
        }
        object.adventure = true;
        Ok(())
    }
    pub(crate) fn mark_corpse_return(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let card = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if card.zone() != ObjectZone::Battlefield {
            return Err(ObjectIdentityError::NotPermanent);
        }
        card.corpse_return = true;
        Ok(())
    }
    pub(crate) fn mark_unearthed(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let card = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        if card.zone() != ObjectZone::Battlefield {
            return Err(ObjectIdentityError::NotPermanent);
        }
        card.unearthed = true;
        Ok(())
    }
    pub fn get(&self, id: ObjectId) -> Option<&GameObject> {
        self.current
            .get(&id)
            .filter(|_| !self.phased_out.contains_key(&id))
    }
    /// Current physical objects, including phased-out permanents, for persistence and status projection.
    pub fn physical_objects(&self) -> impl Iterator<Item = &GameObject> {
        self.current.values()
    }

    /// CR 725: Restart the game by removing non-card objects (tokens, emblems, copies) and
    /// returning every non-preserved card to its owner's library while leaving cards in
    /// `preserved_exile` untouched in exile.
    pub(crate) fn restart_game_objects(
        &mut self,
        preserved_exile: &BTreeSet<ObjectId>,
    ) -> Result<(), ObjectIdentityError> {
        let revision = self.next_revision(self.revision)?;
        self.phased_out.clear();
        self.current.retain(|_, object| object.card_id().is_some());
        self.by_card.retain(|_, id| self.current.contains_key(id));
        for zone_ids in self.ordered_zones.values_mut() {
            zone_ids.retain(|id| self.current.contains_key(id));
        }

        let to_library: Vec<(ObjectId, ObjectDestination)> = self
            .current
            .iter()
            .filter_map(|(&id, obj)| {
                if preserved_exile.contains(&id) {
                    return None;
                }
                if obj.zone() == ObjectZone::Library(obj.owner())
                    || obj.zone() == ObjectZone::Command
                {
                    return None;
                }
                Some((id, ObjectDestination::LibraryBottom))
            })
            .collect();

        self.revision = revision;
        if !to_library.is_empty() {
            let (moved, _) = self.apply_zone_moves(self.revision, &to_library)?;
            *self = moved;
        }
        Ok(())
    }

    /// CR 800.4a removes owned objects in place, without a destination or new identity.
    pub(crate) fn remove_departed_owners(
        &mut self,
        players: &BTreeSet<SeatId>,
        planar_custody: Option<(&crate::variants::PlanechaseState, SeatId)>,
    ) -> Result<(), ObjectIdentityError> {
        let revision = self.next_revision(self.revision)?;
        // A shared planar deck stays in the game if its original custodian leaves.
        if let Some((deck, survivor)) = planar_custody {
            for card in deck.active_planes().iter().chain(deck.planar_deck()) {
                if let Some(object) = self.current.get_mut(&card.object_id)
                    && object.zone == ObjectZone::Command
                    && players.contains(&object.owner)
                {
                    object.owner = survivor;
                }
            }
        }
        self.current
            .retain(|_, object| !players.contains(&object.owner()));
        self.phased_out
            .retain(|id, _| self.current.contains_key(id));
        // CR 800.4a: Control-changing effects giving a departed player control end immediately,
        // even for permanents that are currently phased out (CR 702.26n keeps the phased_out slot).
        for (id, object) in &mut self.current {
            if self.phased_out.contains_key(id)
                && object
                    .controller
                    .is_some_and(|seat| players.contains(&seat))
            {
                let reverted = object
                    .default_controller
                    .filter(|seat| !players.contains(seat))
                    .unwrap_or(object.owner);
                object.controller = Some(reverted);
            }
        }
        self.by_card.retain(|_, id| self.current.contains_key(id));
        self.ordered_zones.retain(|zone, _| {
            let owner = match zone {
                OrderedZone::Library(owner) | OrderedZone::Graveyard(owner) => owner,
            };
            !players.contains(owner)
        });
        self.revision = revision;
        Ok(())
    }

    /// Noncard stack objects controlled by a departed player cease to exist.
    pub(crate) fn remove_departed_stack_copies(&mut self, players: &BTreeSet<SeatId>) {
        self.current.retain(|_, object| {
            !(object.zone() == ObjectZone::Stack
                && object.card_id().is_none()
                && object
                    .controller()
                    .is_some_and(|seat| players.contains(&seat)))
        });
    }
    /// Player whose untap step phases this exact permanent back in.
    pub fn phased_out_under(&self, id: ObjectId) -> Option<SeatId> {
        self.phased_out.get(&id).copied()
    }
    pub(crate) fn phase_out(
        &mut self,
        roots: &[ObjectId],
        attachments: &BTreeMap<ObjectId, crate::targets::TargetRef>,
    ) -> Result<Vec<ObjectId>, ObjectIdentityError> {
        let mut phased = BTreeMap::new();
        for &root in roots {
            let Some(mut controller) = self
                .get(root)
                .filter(|object| object.zone() == ObjectZone::Battlefield)
                .and_then(GameObject::controller)
            else {
                continue;
            };
            // An object that would phase out both directly and indirectly phases out indirectly.
            let mut host = root;
            let mut seen = std::collections::BTreeSet::new();
            while seen.insert(host) {
                let Some(crate::targets::TargetRef::Object(parent)) = attachments.get(&host) else {
                    break;
                };
                if roots.contains(parent)
                    && let Some(player) = self.get(*parent).and_then(GameObject::controller)
                {
                    controller = player;
                }
                host = *parent;
            }
            phased.insert(root, controller);
        }
        loop {
            let additions = attachments
                .iter()
                .filter_map(|(attachment, host)| {
                    let crate::targets::TargetRef::Object(host) = host else {
                        return None;
                    };
                    if phased.contains_key(attachment) || self.get(*attachment).is_none() {
                        return None;
                    }
                    Some((*attachment, *phased.get(host)?))
                })
                .collect::<Vec<_>>();
            if additions.is_empty() {
                break;
            }
            phased.extend(additions);
        }
        if !phased.is_empty() {
            self.revision = self.next_revision(self.revision)?;
        }
        let changed = phased.keys().copied().collect();
        self.phased_out.extend(phased);
        Ok(changed)
    }

    /// All currently phased-out permanent object ids.
    pub(crate) fn phased_out_ids(&self) -> Vec<ObjectId> {
        self.phased_out.keys().copied().collect()
    }

    /// CR 702.26g: Reassign phasing-in untap seats for surviving phased-out permanents whose
    /// indirect-phasing host belonged to a departing player.
    pub(crate) fn reassign_phased_out_under(
        &mut self,
        updates: &BTreeMap<ObjectId, SeatId>,
    ) -> Result<(), ObjectIdentityError> {
        let mut changed = false;
        for (&id, &seat) in updates {
            if let Some(slot) = self.phased_out.get_mut(&id)
                && *slot != seat
            {
                *slot = seat;
                changed = true;
            }
        }
        if changed {
            self.revision = self.next_revision(self.revision)?;
        }
        Ok(())
    }

    /// Phase in specific phased-out objects immediately (e.g. when a phasing-out source leaves).
    pub(crate) fn phase_in(
        &mut self,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, ObjectIdentityError> {
        let mut returned = Vec::new();
        for &id in objects {
            if self.phased_out.remove(&id).is_some() {
                returned.push(id);
            }
        }
        if !returned.is_empty() {
            self.revision = self.next_revision(self.revision)?;
        }
        Ok(returned)
    }

    /// Apply both sides of the untap phasing event from the same pre-event state.
    pub(crate) fn phase_at_untap(
        &mut self,
        active_seats: &[SeatId],
        roots: &[ObjectId],
        skipped_turns: &BTreeSet<SeatId>,
        locked: &BTreeSet<ObjectId>,
        attachments: &BTreeMap<ObjectId, crate::targets::TargetRef>,
        allow_phase_in: bool,
    ) -> Result<(Vec<ObjectId>, Vec<ObjectId>), ObjectIdentityError> {
        let returned = if allow_phase_in {
            self.phased_out
                .iter()
                .filter_map(|(&id, &controller)| {
                    (!locked.contains(&id)
                        && (active_seats.contains(&controller)
                            || skipped_turns.contains(&controller)))
                    .then_some(id)
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let departed = self.phase_out(roots, attachments)?;
        if !returned.is_empty() {
            if departed.is_empty() {
                self.revision = self.next_revision(self.revision)?;
            }
            for id in &returned {
                self.phased_out.remove(id);
            }
        }
        Ok((departed, returned))
    }
    /// Canonical native objects; callers must project these before any client exposure.
    pub fn iter(&self) -> impl Iterator<Item = &GameObject> {
        self.current
            .values()
            .filter(|object| !self.phased_out.contains_key(&object.id()))
    }
    /// Privileged top-to-bottom current incarnations, never a public seat view.
    pub fn library(&self, owner: SeatId) -> &[ObjectId] {
        self.ordered_zone(OrderedZone::Library(owner))
    }
    /// Privileged top card of every non-empty library.
    pub fn top_library_cards(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.ordered_zones.iter().filter_map(|(zone, ids)| {
            matches!(zone, OrderedZone::Library(_))
                .then(|| ids.first().copied())
                .flatten()
        })
    }
    /// Privileged top-to-bottom physical cards, never a public seat view or a
    /// complete pile of transient token and noncard objects.
    /// Unordered cards owned by `owner` currently outside the game (CR 400.11).
    pub fn outside_the_game(&self, owner: SeatId) -> Vec<ObjectId> {
        self.current
            .values()
            .filter(|object| object.zone() == ObjectZone::OutsideTheGame(owner))
            .map(GameObject::id)
            .collect()
    }

    pub fn graveyard(&self, owner: SeatId) -> &[ObjectId] {
        self.ordered_zone(OrderedZone::Graveyard(owner))
    }
    fn ordered_zone(&self, zone: OrderedZone) -> &[ObjectId] {
        self.ordered_zones
            .get(&zone)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
    /// Trusted authorized shuffle, with no ambient RNG or public order exposure.
    pub fn shuffle_library(
        &self,
        expected: u64,
        owner: SeatId,
        entropy: &EntropyTape,
    ) -> Result<LibraryShuffle, ObjectIdentityError> {
        self.next_revision(expected)?;
        let before = self.library(owner).to_vec();
        let (after, next_entropy) = entropy
            .shuffled(before.clone())
            .map_err(ObjectIdentityError::Entropy)?;
        let next = self.reorder_library(expected, owner, after.clone())?;
        Ok(LibraryShuffle {
            next,
            record: ShuffleRecord {
                player: owner,
                algorithm: SHUFFLE_ALGORITHM,
                before,
                after,
                entropy_start: entropy.position(),
                entropy_end: next_entropy.position(),
            },
            entropy: next_entropy,
        })
    }
    /// Shuffle the unselected remainder and place the searched card on top,
    /// retaining its library incarnation throughout the search.
    pub(crate) fn shuffle_library_with_top(
        &self,
        expected: u64,
        owner: SeatId,
        selected: Option<ObjectId>,
        entropy: &EntropyTape,
    ) -> Result<LibraryShuffle, ObjectIdentityError> {
        self.next_revision(expected)?;
        let original = self.library(owner);
        if selected.is_some_and(|id| !original.contains(&id)) {
            return Err(ObjectIdentityError::UnknownObject);
        }
        let before = original
            .iter()
            .copied()
            .filter(|id| Some(*id) != selected)
            .collect::<Vec<_>>();
        let (after, next_entropy) = entropy
            .shuffled(before.clone())
            .map_err(ObjectIdentityError::Entropy)?;
        let order = selected.into_iter().chain(after.iter().copied()).collect();
        let next = self.reorder_library(expected, owner, order)?;
        Ok(LibraryShuffle {
            next,
            record: ShuffleRecord {
                player: owner,
                algorithm: SHUFFLE_ALGORITHM,
                before,
                after,
                entropy_start: entropy.position(),
                entropy_end: next_entropy.position(),
            },
            entropy: next_entropy,
        })
    }
    fn insert_ordered_zone(&mut self, id: ObjectId, owner: SeatId, destination: ObjectDestination) {
        match destination {
            ObjectDestination::LibraryTop => self
                .ordered_zones
                .entry(OrderedZone::Library(owner))
                .or_default()
                .insert(0, id),
            ObjectDestination::LibraryBottom => self
                .ordered_zones
                .entry(OrderedZone::Library(owner))
                .or_default()
                .push(id),
            ObjectDestination::LibraryFromTop(offset) => {
                let library = self
                    .ordered_zones
                    .entry(OrderedZone::Library(owner))
                    .or_default();
                let index = usize::from(offset).min(library.len());
                library.insert(index, id);
            }
            ObjectDestination::Graveyard => self
                .ordered_zones
                .entry(OrderedZone::Graveyard(owner))
                .or_default()
                .insert(0, id),
            _ => {}
        }
    }
    /// Trusted exact permutation after rules/choice authorization. Reordering an
    /// existing library is not a zone change and preserves every incarnation.
    pub fn reorder_library(
        &self,
        expected: u64,
        owner: SeatId,
        order: Vec<ObjectId>,
    ) -> Result<Self, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        let current = self.library(owner);
        if current.len() != order.len()
            || order.iter().copied().collect::<BTreeSet<_>>() != current.iter().copied().collect()
        {
            return Err(ObjectIdentityError::InvalidLibraryOrder);
        }
        let mut next = self.clone();
        next.ordered_zones
            .insert(OrderedZone::Library(owner), order);
        next.revision = revision;
        Ok(next)
    }
    /// Ordinary unreplaced draws, one card at a time. All successful movement
    /// uses the same zone/identity path; no SBA occurs between individual draws.
    pub fn draw_cards(
        &self,
        expected: u64,
        player: SeatId,
        amount: RulesInteger,
    ) -> Result<LibraryDraw, ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        if amount < 0.into() {
            return Err(ObjectIdentityError::NegativeDrawCount);
        }
        let mut next = self.clone();
        let mut journal = DrawJournal::default();
        let mut remaining = amount;
        while remaining > 0.into() {
            let Some(movement) = next.draw_card_in_place(player)? else {
                journal.events.push(DrawEvent::EmptyLibrary {
                    player,
                    attempts: remaining,
                });
                break;
            };
            journal.record_draw(player, &movement);
            remaining = remaining.minus(&1.into());
        }
        Ok(LibraryDraw { next, journal })
    }
    /// One actual unreplaced physical draw on a transaction-local registry.
    /// Empty libraries consume neither allocator; callers group failed attempts.
    /// A caller must discard its whole tentative registry if this returns an error.
    pub(crate) fn draw_card_in_place(
        &mut self,
        player: SeatId,
    ) -> Result<Option<ObjectMovement>, ObjectIdentityError> {
        self.draw_card_from_library_in_place(player, player)
    }
    /// One actual unreplaced physical draw from `library_owner`'s library into `drawer`'s hand.
    pub(crate) fn draw_card_from_library_in_place(
        &mut self,
        drawer: SeatId,
        library_owner: SeatId,
    ) -> Result<Option<ObjectMovement>, ObjectIdentityError> {
        let Some(top) = self.library(library_owner).first().copied() else {
            return Ok(None);
        };
        let dest = if drawer == library_owner {
            ObjectDestination::Hand
        } else {
            ObjectDestination::HandOf(drawer)
        };
        self.apply_zone_move_in_place(self.revision(), top, dest)
            .and_then(ZoneMoveOutcome::into_moved)
            .map(Some)
    }
    /// One actual unreplaced physical draw from the bottom of `library_owner`'s library into `drawer`'s hand.
    pub(crate) fn draw_card_from_bottom_of_library_in_place(
        &mut self,
        drawer: SeatId,
        library_owner: SeatId,
    ) -> Result<Option<ObjectMovement>, ObjectIdentityError> {
        let Some(bottom) = self.library(library_owner).last().copied() else {
            return Ok(None);
        };
        let dest = if drawer == library_owner {
            ObjectDestination::Hand
        } else {
            ObjectDestination::HandOf(drawer)
        };
        self.apply_zone_move_in_place(self.revision(), bottom, dest)
            .and_then(ZoneMoveOutcome::into_moved)
            .map(Some)
    }
    pub(crate) fn draw_specific_card_from_library_in_place(
        &mut self,
        drawer: SeatId,
        library_owner: SeatId,
        card: ObjectId,
    ) -> Result<Option<ObjectMovement>, ObjectIdentityError> {
        if !self.library(library_owner).contains(&card) {
            return Ok(None);
        }
        let dest = if drawer == library_owner {
            ObjectDestination::Hand
        } else {
            ObjectDestination::HandOf(drawer)
        };
        self.apply_zone_move_in_place(self.revision(), card, dest)
            .and_then(ZoneMoveOutcome::into_moved)
            .map(Some)
    }
    /// Administrative native lookup only. Rules targets must retain ObjectId,
    /// never follow this stable bookkeeping key through a zone change.
    pub fn current_identity(&self, card: CardId) -> Option<ObjectId> {
        self.by_card.get(&card).copied()
    }
    fn next_revision(&self, expected: u64) -> Result<u64, ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        self.revision
            .checked_add(1)
            .ok_or(ObjectIdentityError::RevisionExhausted)
    }
    fn allocate_identity(&self) -> Result<(ObjectId, u64), ObjectIdentityError> {
        let next = self
            .next_identity
            .checked_add(1)
            .ok_or(ObjectIdentityError::IdentityExhausted)?;
        Ok((ObjectId(self.next_identity), next))
    }
    /// Trusted setup after the enclosing kernel establishes an ordinary card's owner
    /// and placement. No deck legality, participant validation or ownership grant occurs.
    /// Seeds are insertion chronology: each later graveyard seed is above earlier ones.
    pub fn seed_card(
        &self,
        expected: u64,
        card: CardId,
        owner: SeatId,
        destination: ObjectDestination,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        self.insert_card(expected, card, owner, destination, false)
    }
    /// Only rules execution can confer post-setup provenance.
    pub(crate) fn conjure_card(
        &self,
        card: CardId,
        owner: SeatId,
        destination: ObjectDestination,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        self.insert_card(self.revision(), card, owner, destination, true)
    }
    fn insert_card(
        &self,
        expected: u64,
        card: CardId,
        owner: SeatId,
        destination: ObjectDestination,
        conjured: bool,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        if self.by_card.contains_key(&card) {
            return Err(ObjectIdentityError::CardAlreadyPresent);
        }
        let (id, next_identity) = self.allocate_identity()?;
        let (zone, controller) = destination.placement(owner);
        let after = GameObject {
            #[cfg(debug_assertions)]
            developer_printing: None,
            conjured,
            combined: None,
            other_arrivals: None,
            id,
            origin: ObjectOrigin::Card(card),
            owner,
            zone,
            controller,
            default_controller: controller,
            tapped: (zone == ObjectZone::Battlefield).then_some(false),
            corpse_return: false,
            unearthed: false,
            adventure: false,
            prototype: false,
            split_half: None,
            transformed: false,
            last_transformed_at: None,
            face_down: None,
            control_history: (zone == ObjectZone::Battlefield)
                .then(|| ControlHistory::new(revision)),
        };
        let mut next = self.clone();
        next.revision = revision;
        next.next_identity = next_identity;
        next.current.insert(id, after.clone());
        next.by_card.insert(card, id);
        next.insert_ordered_zone(id, owner, destination);
        Ok(ObjectChange {
            next,
            before: None,
            after,
        })
    }
    /// Create a noncard permanent spell on the stack. Its definition was validated by the
    /// card registry before being captured. CR 111.12 makes it a token only on entry.
    pub(crate) fn insert_permanent_spell_copy(
        &mut self,
        owner: SeatId,
        definition: Program,
        split_half: Option<crate::program::SplitHalf>,
        prototype: bool,
    ) -> Result<ObjectId, ObjectIdentityError> {
        if definition.permanent().is_none() {
            return Err(ObjectIdentityError::InvalidTokenDefinition(
                DefinitionError::InvalidInstruction,
            ));
        }
        let revision = self.next_revision(self.revision)?;
        let (id, next) = self.allocate_identity()?;
        self.current.insert(
            id,
            GameObject {
                id,
                #[cfg(debug_assertions)]
                developer_printing: None,
                conjured: false,
                combined: None,
                other_arrivals: None,
                origin: ObjectOrigin::PermanentSpellCopy {
                    definition: Box::new(definition),
                },
                owner,
                zone: ObjectZone::Stack,
                controller: Some(owner),
                default_controller: Some(owner),
                tapped: None,
                control_history: None,
                corpse_return: false,
                unearthed: false,
                adventure: false,
                prototype,
                split_half,
                transformed: false,
                last_transformed_at: None,
                face_down: None,
            },
        );
        self.revision = revision;
        self.next_identity = next;
        Ok(id)
    }
    /// Create a non-permanent spell copy directly on the stack (CR 707.12, Prepare).
    pub(crate) fn insert_spell_copy(
        &mut self,
        owner: SeatId,
        definition: Program,
    ) -> Result<ObjectId, ObjectIdentityError> {
        if definition.permanent().is_some() {
            return Err(ObjectIdentityError::InvalidTokenDefinition(
                DefinitionError::InvalidInstruction,
            ));
        }
        let revision = self.next_revision(self.revision)?;
        let (id, next) = self.allocate_identity()?;
        self.current.insert(
            id,
            GameObject {
                id,
                #[cfg(debug_assertions)]
                developer_printing: None,
                conjured: false,
                combined: None,
                other_arrivals: None,
                origin: ObjectOrigin::SpellCopy {
                    definition: Box::new(definition),
                },
                owner,
                zone: ObjectZone::Stack,
                controller: Some(owner),
                default_controller: Some(owner),
                tapped: None,
                control_history: None,
                corpse_return: false,
                unearthed: false,
                adventure: false,
                prototype: false,
                split_half: None,
                transformed: false,
                last_transformed_at: None,
                face_down: None,
            },
        );
        self.revision = revision;
        self.next_identity = next;
        Ok(id)
    }
    /// Create a non-permanent spell copy in Exile (CR 722.3c Preparation exile copy).
    pub(crate) fn insert_exile_spell_copy(
        &mut self,
        owner: SeatId,
        definition: Program,
    ) -> Result<ObjectId, ObjectIdentityError> {
        if definition.permanent().is_some() {
            return Err(ObjectIdentityError::InvalidTokenDefinition(
                DefinitionError::InvalidInstruction,
            ));
        }
        let revision = self.next_revision(self.revision)?;
        let (id, next) = self.allocate_identity()?;
        self.current.insert(
            id,
            GameObject {
                id,
                #[cfg(debug_assertions)]
                developer_printing: None,
                conjured: false,
                combined: None,
                other_arrivals: None,
                origin: ObjectOrigin::SpellCopy {
                    definition: Box::new(definition),
                },
                owner,
                zone: ObjectZone::Exile,
                controller: None,
                default_controller: None,
                tapped: None,
                control_history: None,
                corpse_return: false,
                unearthed: false,
                adventure: false,
                prototype: false,
                split_half: None,
                transformed: false,
                last_transformed_at: None,
                face_down: None,
            },
        );
        self.revision = revision;
        self.next_identity = next;
        Ok(id)
    }
    pub(crate) fn cease_departed_permanent_copy(
        &mut self,
        id: ObjectId,
    ) -> Result<(), ObjectIdentityError> {
        if !self.get(id).is_some_and(|o| {
            matches!(o.origin, ObjectOrigin::PermanentSpellCopy { .. })
                && o.zone() != ObjectZone::Stack
        }) {
            return Err(ObjectIdentityError::UnknownObject);
        }
        let revision = self.next_revision(self.revision)?;
        if let Some(removed) = self.current.remove(&id)
            && let Some(zone) = OrderedZone::from_zone(removed.zone)
            && let Some(pile) = self.ordered_zones.get_mut(&zone)
        {
            pile.retain(|&oid| oid != id);
        }
        self.revision = revision;
        Ok(())
    }
    /// Trusted singular convenience over the same atomic token insertion core.
    ///
    /// # Errors
    /// Rejects stale/exhausted allocators, reservation failure or an invalid
    /// materialized permanent definition, preserving the original registry.
    pub fn insert_token(
        &self,
        expected: u64,
        creator: SeatId,
        definition: Program,
        vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        let created = self.insert_tokens(expected, vec![(creator, definition)], vocabulary)?;
        let [after]: [GameObject; 1] = created
            .objects
            .try_into()
            .map_err(|_| ObjectIdentityError::InconsistentTokenBatch)?;
        Ok(ObjectChange {
            next: created.next,
            before: None,
            after,
        })
    }

    /// Insert a complete trusted batch and return actual objects in supplied order.
    /// Each birth consumes one registry revision/incarnation, with no card index.
    /// An empty batch consumes neither allocator; stale input still rejects.
    ///
    /// # Errors
    /// Validates all definitions and allocator ranges before insertion. A rejected
    /// member, overflow or failed output reservation leaves this registry unchanged.
    /// Participant/effect legality belongs to the enclosing executor.
    pub fn insert_tokens(
        &self,
        expected: u64,
        tokens: Vec<(SeatId, Program)>,
        vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    ) -> Result<ObjectInsertions, ObjectIdentityError> {
        if tokens
            .iter()
            .any(|(_, definition)| definition.names.len() != 1)
        {
            if expected != self.revision {
                return Err(ObjectIdentityError::StaleRevision);
            }
            return Err(ObjectIdentityError::InvalidTokenDefinition(
                DefinitionError::InvalidInstruction,
            ));
        }
        self.insert_materialized_tokens(expected, tokens, vocabulary)
    }

    /// Effect-generated copies retain a donor's complete name set, including a face-down donor's empty set.
    pub(crate) fn insert_materialized_tokens(
        &self,
        expected: u64,
        tokens: Vec<(SeatId, Program)>,
        vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    ) -> Result<ObjectInsertions, ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        let count =
            u64::try_from(tokens.len()).map_err(|_| ObjectIdentityError::IdentityExhausted)?;
        let final_revision = self
            .revision
            .checked_add(count)
            .ok_or(ObjectIdentityError::RevisionExhausted)?;
        let final_identity = self
            .next_identity
            .checked_add(count)
            .ok_or(ObjectIdentityError::IdentityExhausted)?;
        for (_, definition) in &tokens {
            definition
                .validate(vocabulary)
                .map_err(ObjectIdentityError::InvalidTokenDefinition)?;
            if definition.permanent().is_none() {
                return Err(ObjectIdentityError::InvalidTokenDefinition(
                    DefinitionError::InvalidInstruction,
                ));
            }
        }
        let mut objects = Vec::new();
        objects
            .try_reserve_exact(tokens.len())
            .map_err(|_| ObjectIdentityError::TokenCapacity)?;
        let mut next = self.clone();
        for ((creator, definition), identity) in
            tokens.into_iter().zip(self.next_identity..final_identity)
        {
            next.revision = next
                .revision
                .checked_add(1)
                .ok_or(ObjectIdentityError::RevisionExhausted)?;
            let object = GameObject {
                #[cfg(debug_assertions)]
                developer_printing: None,
                conjured: false,
                combined: None,
                other_arrivals: None,
                id: ObjectId(identity),
                origin: ObjectOrigin::Token {
                    definition: Box::new(definition),
                },
                owner: creator,
                zone: ObjectZone::Battlefield,
                controller: Some(creator),
                default_controller: Some(creator),
                tapped: Some(false),
                corpse_return: false,
                unearthed: false,
                adventure: false,
                prototype: false,
                split_half: None,
                transformed: false,
                last_transformed_at: None,
                face_down: None,
                control_history: Some(ControlHistory::new(next.revision)),
            };
            next.current.insert(object.id, object.clone());
            objects.push(object);
        }
        next.revision = final_revision;
        next.next_identity = final_identity;
        Ok(ObjectInsertions { next, objects })
    }
    /// Apply an otherwise legal, replacement-adjusted move. Every zone change gets
    /// a fresh incarnation. Reexiling and putting a card into the command zone again
    /// also refresh identity (CR 400.8/400.10). Same-zone library/hand/graveyard
    /// rearrangements are outside this operation; they must not renew identity.
    /// CR 400.9 command-zone face changes require later face-state processing.
    pub fn apply_zone_move(
        &self,
        expected: u64,
        object: ObjectId,
        destination: ObjectDestination,
    ) -> Result<ZoneMoveResult, ObjectIdentityError> {
        let mut next = self.clone();
        let outcome = next.apply_zone_move_in_place(expected, object, destination)?;
        Ok(ZoneMoveResult { next, outcome })
    }
    /// Trusted application-order movements, atomic across the entire batch.
    /// Each actual movement consumes one revision and incarnation. Unchanged
    /// token attempts and empty batches consume neither allocator.
    pub(crate) fn apply_zone_moves(
        &self,
        expected: u64,
        moves: &[(ObjectId, ObjectDestination)],
    ) -> Result<(Self, Vec<ZoneMoveOutcome>), ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        let mut next = self.clone();
        let mut movements = Vec::with_capacity(moves.len());
        for &(object, destination) in moves {
            movements.push(next.apply_zone_move_in_place(next.revision, object, destination)?);
        }
        Ok((next, movements))
    }
    /// True when CR 111.8 / CR 707.10a forbids this departed token or spell copy from moving zones.
    pub(crate) fn is_departed_token_or_copy(&self, object: &GameObject) -> bool {
        (object.is_token()
            && object.zone() != ObjectZone::Battlefield
            && !self.persistent_token_owners.contains(&object.owner()))
            || (object.is_spell_copy() && object.zone() != ObjectZone::Stack)
            || (object.is_permanent_spell_copy() && object.zone() != ObjectZone::Stack)
    }
    /// Move a combined permanent with CR 903.9c commander separation: commander components go
    /// to `Command` while non-commander components go to `original_destination`.
    pub(crate) fn apply_zone_move_commander_split(
        &self,
        expected: u64,
        object: ObjectId,
        original_destination: ObjectDestination,
        commanders: &BTreeSet<CardId>,
    ) -> Result<ZoneMoveResult, ObjectIdentityError> {
        let mut next = self.clone();
        let outcome = next.apply_zone_move_with_split(
            expected,
            object,
            original_destination,
            Some(commanders),
        )?;
        Ok(ZoneMoveResult { next, outcome })
    }
    fn apply_zone_move_in_place(
        &mut self,
        expected: u64,
        object: ObjectId,
        destination: ObjectDestination,
    ) -> Result<ZoneMoveOutcome, ObjectIdentityError> {
        self.apply_zone_move_with_split(expected, object, destination, None)
    }
    fn apply_zone_move_with_split(
        &mut self,
        expected: u64,
        object: ObjectId,
        destination: ObjectDestination,
        commander_split: Option<&BTreeSet<CardId>>,
    ) -> Result<ZoneMoveOutcome, ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        if let Some(object) = self.get(object)
            && self.is_departed_token_or_copy(object)
            && !((object.is_spell_copy()
                || matches!(object.origin(), ObjectOrigin::PermanentSpellCopy { .. }))
                && matches!(destination, ObjectDestination::Stack { .. }))
        {
            return Ok(ZoneMoveOutcome::Unchanged {
                object: object.clone(),
                reason: UnchangedMoveReason::DepartedToken,
            });
        }
        let revision = self.next_revision(expected)?;
        let before = self
            .get(object)
            .ok_or(ObjectIdentityError::UnknownObject)?
            .clone();
        let top_destination = if let Some(commanders) = commander_split
            && before.card_id().is_some_and(|c| commanders.contains(&c))
        {
            ObjectDestination::Command
        } else {
            destination
        };
        let (zone, controller) = top_destination.placement(before.owner);
        if zone == before.zone && !matches!(zone, ObjectZone::Exile | ObjectZone::Command) {
            return Err(ObjectIdentityError::SameZone);
        }
        let (id, next_identity) = self.allocate_identity()?;
        let after = GameObject {
            #[cfg(debug_assertions)]
            developer_printing: before.developer_printing.clone(),
            conjured: before.conjured,
            combined: None,
            other_arrivals: None,
            id,
            origin: match (&before.origin, zone) {
                (ObjectOrigin::PermanentSpellCopy { definition }, ObjectZone::Battlefield) => {
                    ObjectOrigin::Token {
                        definition: definition.clone(),
                    }
                }
                _ => before.origin.clone(),
            },
            owner: before.owner,
            zone,
            controller,
            default_controller: if before.zone == ObjectZone::Stack
                && zone == ObjectZone::Battlefield
                && controller == before.controller
            {
                before.default_controller
            } else {
                controller
            },
            tapped: (zone == ObjectZone::Battlefield).then_some(false),
            corpse_return: false,
            unearthed: false,
            adventure: false,
            prototype: zone == ObjectZone::Battlefield
                && before.zone == ObjectZone::Stack
                && before.prototype,
            split_half: None,
            last_transformed_at: None,
            transformed: (before.transformed
                && matches!(
                    (before.zone, zone),
                    (ObjectZone::Stack, ObjectZone::Battlefield)
                        | (ObjectZone::Library(_), ObjectZone::Hand(_))
                        | (ObjectZone::Hand(_), ObjectZone::Stack)
                ))
                || zone == ObjectZone::Battlefield
                    && before.face_down.is_none()
                    && self.day_night == crate::day_night::DayNight::Night
                    && before
                        .card_id()
                        .is_some_and(|id| self.daybound_cards.contains(&id)),
            face_down: if matches!(
                (before.zone, zone),
                (_, ObjectZone::Stack) | (ObjectZone::Stack, ObjectZone::Battlefield)
            ) || zone == ObjectZone::Battlefield
                && matches!(
                    before.face_down,
                    Some(
                        crate::face_down::FaceDownKind::Manifest
                            | crate::face_down::FaceDownKind::Cloak
                            | crate::face_down::FaceDownKind::Forest
                    )
                ) {
                before.face_down
            } else {
                None
            },
            control_history: (zone == ObjectZone::Battlefield)
                .then(|| ControlHistory::new(revision)),
        };
        if let Some(zone) = OrderedZone::from_zone(before.zone) {
            if let Some(pile) = self.ordered_zones.get_mut(&zone)
                && let Some(index) = pile.iter().position(|id| *id == object)
            {
                pile.remove(index);
            } else if before.card_id().is_some() {
                return Err(zone.inconsistency());
            }
        }
        self.revision = revision;
        self.next_identity = next_identity;
        self.current.remove(&object);
        self.current.insert(id, after.clone());
        if let Some(card) = before.card_id() {
            self.by_card.insert(card, id);
            self.insert_ordered_zone(id, before.owner, top_destination);
        } else if (before.is_token() && self.persistent_token_owners.contains(&before.owner))
            || matches!(before.origin, ObjectOrigin::PermanentSpellCopy { .. })
        {
            self.insert_ordered_zone(id, before.owner, top_destination);
        }
        let other_arrivals =
            self.separate_components(&before, &after, destination, commander_split)?;
        let after = if other_arrivals.is_empty() {
            after
        } else {
            let mut arrival = after;
            arrival.other_arrivals = Some(other_arrivals.into());
            self.current.insert(id, arrival.clone());
            arrival
        };
        Ok(ZoneMoveOutcome::Moved {
            movement: ObjectMovement { before, after },
        })
    }
    /// Remove an exact token already outside the battlefield (CR 704.5d).
    /// The caller owns state-action timing and publication; no zone move occurs.
    ///
    /// # Errors
    /// Rejects stale/exhausted revisions, missing objects, physical cards and
    /// battlefield tokens. No rejection changes this registry or its allocator.
    pub fn cease_token(
        &self,
        expected: u64,
        object: ObjectId,
    ) -> Result<ObjectRemoval, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        let object = self.get(object).ok_or(ObjectIdentityError::UnknownObject)?;
        if !((object.is_token() && object.zone() != ObjectZone::Battlefield)
            || (object.is_spell_copy() && object.zone() != ObjectZone::Stack))
        {
            return Err(ObjectIdentityError::NotDepartedToken);
        }
        let mut next = self.clone();
        next.current.remove(&object.id());
        next.revision = revision;
        Ok(ObjectRemoval {
            next,
            object: object.clone(),
        })
    }
    pub(crate) fn set_day_faces(
        &mut self,
        clock: crate::day_night::DayNight,
        changed: &[ObjectId],
    ) -> Result<(), ObjectIdentityError> {
        let revision = self.next_revision(self.revision)?;
        for id in changed {
            let object = self
                .current
                .get_mut(id)
                .ok_or(ObjectIdentityError::UnknownObject)?;
            object.transformed = clock == crate::day_night::DayNight::Night;
            object.last_transformed_at = Some(revision);
        }
        self.day_night = clock;
        self.revision = revision;
        Ok(())
    }
    pub(crate) fn transform(&mut self, id: ObjectId) -> Result<(), ObjectIdentityError> {
        let revision = self.next_revision(self.revision)?;
        let object = self
            .current
            .get_mut(&id)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        object.transformed = !object.transformed;
        object.last_transformed_at = Some(revision);
        self.revision = revision;
        Ok(())
    }
    /// Set face-down orientation without moving the incarnation.
    pub(crate) fn set_orientation(
        &mut self,
        object: ObjectId,
        kind: Option<crate::face_down::FaceDownKind>,
    ) -> Result<(), ObjectIdentityError> {
        let revision = self.next_revision(self.revision)?;
        self.current
            .get_mut(&object)
            .ok_or(ObjectIdentityError::UnknownObject)?
            .face_down = kind;
        self.revision = revision;
        Ok(())
    }
    /// CR 407.3: Permanently change the owner of an object (updating owned-zone location if needed).
    pub(crate) fn set_owner(
        &mut self,
        object: ObjectId,
        new_owner: SeatId,
    ) -> Result<(), ObjectIdentityError> {
        let revision = self.next_revision(self.revision)?;
        let entry = self
            .current
            .get_mut(&object)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        entry.owner = new_owner;
        self.revision = revision;
        Ok(())
    }
    /// CR 407.3: Permanently exchange ownership of two objects.
    pub(crate) fn exchange_ownership(
        &mut self,
        first: ObjectId,
        second: ObjectId,
    ) -> Result<(), ObjectIdentityError> {
        if first == second {
            return Ok(());
        }
        let owner_a = self
            .current
            .get(&first)
            .ok_or(ObjectIdentityError::UnknownObject)?
            .owner;
        let owner_b = self
            .current
            .get(&second)
            .ok_or(ObjectIdentityError::UnknownObject)?
            .owner;
        let revision = self.next_revision(self.revision)?;
        if let Some(a) = self.current.get_mut(&first) {
            a.owner = owner_b;
        }
        if let Some(b) = self.current.get_mut(&second) {
            b.owner = owner_a;
        }
        self.revision = revision;
        Ok(())
    }
    /// Atomically exchange cards in hands, libraries, and/or graveyards between two seats
    /// (e.g. `Mirror Mirror`), preserving each ordered zone's card sequence.
    pub(crate) fn exchange_player_zones(
        &mut self,
        seat_a: SeatId,
        seat_b: SeatId,
        include_hands: bool,
        include_libraries: bool,
        include_graveyards: bool,
    ) -> Result<(), ObjectIdentityError> {
        if seat_a == seat_b || (!include_hands && !include_libraries && !include_graveyards) {
            return Ok(());
        }
        let revision = self.next_revision(self.revision)?;
        if include_hands {
            for obj in self.current.values_mut() {
                if obj.zone == ObjectZone::Hand(seat_a) {
                    obj.zone = ObjectZone::Hand(seat_b);
                } else if obj.zone == ObjectZone::Hand(seat_b) {
                    obj.zone = ObjectZone::Hand(seat_a);
                }
            }
        }
        if include_libraries {
            let lib_a = self
                .ordered_zones
                .remove(&OrderedZone::Library(seat_a))
                .unwrap_or_default();
            let lib_b = self
                .ordered_zones
                .remove(&OrderedZone::Library(seat_b))
                .unwrap_or_default();
            for &id in &lib_a {
                if let Some(obj) = self.current.get_mut(&id) {
                    obj.zone = ObjectZone::Library(seat_b);
                }
            }
            for &id in &lib_b {
                if let Some(obj) = self.current.get_mut(&id) {
                    obj.zone = ObjectZone::Library(seat_a);
                }
            }
            if !lib_b.is_empty() {
                self.ordered_zones
                    .insert(OrderedZone::Library(seat_a), lib_b);
            }
            if !lib_a.is_empty() {
                self.ordered_zones
                    .insert(OrderedZone::Library(seat_b), lib_a);
            }
        }
        if include_graveyards {
            let gy_a = self
                .ordered_zones
                .remove(&OrderedZone::Graveyard(seat_a))
                .unwrap_or_default();
            let gy_b = self
                .ordered_zones
                .remove(&OrderedZone::Graveyard(seat_b))
                .unwrap_or_default();
            for &id in &gy_a {
                if let Some(obj) = self.current.get_mut(&id) {
                    obj.zone = ObjectZone::Graveyard(seat_b);
                }
            }
            for &id in &gy_b {
                if let Some(obj) = self.current.get_mut(&id) {
                    obj.zone = ObjectZone::Graveyard(seat_a);
                }
            }
            if !gy_b.is_empty() {
                self.ordered_zones
                    .insert(OrderedZone::Graveyard(seat_a), gy_b);
            }
            if !gy_a.is_empty() {
                self.ordered_zones
                    .insert(OrderedZone::Graveyard(seat_b), gy_a);
            }
        }
        self.revision = revision;
        Ok(())
    }
    /// Apply a trusted tap status change while preserving the incarnation.
    pub fn set_tapped(
        &self,
        expected: u64,
        object: ObjectId,
        tapped: bool,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        let mut next = self.clone();
        let change = next.set_tapped_in_place(expected, object, tapped)?;
        Ok(ObjectChange {
            next,
            before: Some(change.before),
            after: change.after,
        })
    }
    /// Atomic status changes in supplied order. Each item consumes one revision;
    /// an empty batch validates its basis without consuming a registry revision.
    pub(crate) fn set_tapped_batch(
        &self,
        expected: u64,
        objects: &[ObjectId],
        tapped: bool,
    ) -> Result<(Self, Vec<ObjectStatusChange>), ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        let mut next = self.clone();
        let mut changes = Vec::with_capacity(objects.len());
        for &object in objects {
            changes.push(next.set_tapped_in_place(next.revision, object, tapped)?);
        }
        Ok((next, changes))
    }
    fn set_tapped_in_place(
        &mut self,
        expected: u64,
        object: ObjectId,
        tapped: bool,
    ) -> Result<ObjectStatusChange, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        if self.phased_out.contains_key(&object) {
            return Err(ObjectIdentityError::UnknownObject);
        }
        let card = self
            .current
            .get_mut(&object)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        let prior = card.tapped.ok_or(ObjectIdentityError::NotPermanent)?;
        if prior == tapped {
            return Err(ObjectIdentityError::StatusUnchanged);
        }
        let before = card.clone();
        card.tapped = Some(tapped);
        let after = card.clone();
        self.revision = revision;
        Ok(ObjectStatusChange { before, after })
    }
    /// Trusted actual controller-turn boundary, independent from untapping.
    /// Stamp all currently controlled battlefield permanents without changing
    /// identities, epochs, status or zone order. The enclosing window validates
    /// participant and lifecycle authority; this primitive has no seat registry.
    pub fn record_turn_start(
        &self,
        expected: u64,
        controller: SeatId,
    ) -> Result<Self, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        let mut next = self.clone();
        for card in next.current.values_mut() {
            if card.zone == ObjectZone::Battlefield
                && card.controller == Some(controller)
                && let Some(history) = card.control_history.as_mut()
            {
                history.turn_start_epoch = Some(history.epoch);
            }
        }
        next.revision = revision;
        Ok(next)
    }
    #[cfg(test)]
    pub(crate) fn set_test_revision(&mut self, revision: u64) {
        self.revision = revision;
    }
    #[cfg(test)]
    pub(crate) fn set_test_next_identity(&mut self, next_identity: u64) {
        self.next_identity = next_identity;
    }
    /// Establish a trusted controller baseline and current controller, preserving
    /// incarnation. Ordinary continuous effects use the internal effective-control
    /// continuation instead. This is not an authorized player action.
    ///
    /// # Errors
    /// Rejects stale/exhausted revisions, unknown incarnations and zones without
    /// a controller. Participant validation belongs to the enclosing kernel.
    pub fn apply_controller(
        &self,
        expected: u64,
        object: ObjectId,
        controller: SeatId,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        self.update_controller(expected, object, controller, ControllerUpdate::Baseline)
    }
    pub(crate) fn apply_effective_controller(
        &self,
        expected: u64,
        object: ObjectId,
        controller: SeatId,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        self.update_controller(expected, object, controller, ControllerUpdate::Effective)
    }
    /// One atomic battlefield batch under this sole physical registry owner.
    pub(crate) fn apply_effective_controllers(
        &self,
        expected: u64,
        controllers: &BTreeMap<ObjectId, SeatId>,
    ) -> Result<(Self, Vec<ControllerChange>), ObjectIdentityError> {
        if expected != self.revision {
            return Err(ObjectIdentityError::StaleRevision);
        }
        for &object in controllers.keys() {
            if self
                .get(object)
                .ok_or(ObjectIdentityError::UnknownObject)?
                .zone()
                != ObjectZone::Battlefield
            {
                return Err(ObjectIdentityError::NotPermanent);
            }
        }
        let mut next = self.clone();
        let mut changes = Vec::with_capacity(controllers.len());
        for (&object, &controller) in controllers {
            if next
                .get(object)
                .ok_or(ObjectIdentityError::UnknownObject)?
                .controller()
                == Some(controller)
            {
                continue;
            }
            let change = next.apply_effective_controller(next.revision(), object, controller)?;
            changes.push(ControllerChange {
                before: change.before.ok_or(ObjectIdentityError::UnknownObject)?,
                after: change.after,
            });
            next = change.next;
        }
        Ok((next, changes))
    }
    /// CR 702.26d / 702.26f / 514.2: Reconcile `controller` (and `control_history`) on phased-out
    /// battlefield permanents when Layer 2 control-changing effects expire (without altering the
    /// `phased_out` phasing-in controller used by CR 702.26a).
    pub(crate) fn reconcile_phased_out_controllers(
        &self,
        expected: u64,
        updates: &BTreeMap<ObjectId, SeatId>,
    ) -> Result<Self, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        let mut next = self.clone();
        let mut changed = false;
        for (&object, &controller) in updates {
            if !next.phased_out.contains_key(&object) {
                continue;
            }
            if let Some(card) = next.current.get_mut(&object)
                && card.zone == ObjectZone::Battlefield
                && card.controller != Some(controller)
            {
                card.controller = Some(controller);
                card.control_history = Some(ControlHistory::new(revision));
                changed = true;
            }
        }
        if changed {
            next.revision = revision;
        }
        Ok(next)
    }
    fn update_controller(
        &self,
        expected: u64,
        object: ObjectId,
        controller: SeatId,
        update: ControllerUpdate,
    ) -> Result<ObjectChange, ObjectIdentityError> {
        let revision = self.next_revision(expected)?;
        let before = self.get(object).ok_or(ObjectIdentityError::UnknownObject)?;
        if !matches!(before.zone, ObjectZone::Battlefield | ObjectZone::Stack) {
            return Err(ObjectIdentityError::NoController);
        }
        let after = GameObject {
            controller: Some(controller),
            default_controller: match update {
                ControllerUpdate::Baseline => Some(controller),
                ControllerUpdate::Effective => before.default_controller,
            },
            control_history: if before.zone == ObjectZone::Battlefield
                && before.controller != Some(controller)
            {
                Some(ControlHistory::new(revision))
            } else {
                before.control_history
            },
            ..before.clone()
        };
        let mut next = self.clone();
        next.revision = revision;
        next.current.insert(object, after.clone());
        Ok(ObjectChange {
            next,
            before: Some(before.clone()),
            after,
        })
    }
}

#[cfg(test)]
mod batch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn pile_fixture() -> GameObjects {
        let mut cards = status_fixture();
        for (card, owner) in [(91, OWNER), (7, OTHER), (43, OWNER)] {
            cards = cards
                .seed_card(
                    cards.revision(),
                    CardId(card),
                    owner,
                    ObjectDestination::Graveyard,
                )
                .unwrap()
                .next;
        }
        cards
    }
    fn pile_cards(cards: &GameObjects, pile: &[ObjectId]) -> Vec<CardId> {
        pile.iter()
            .map(|id| {
                cards
                    .get(*id)
                    .unwrap()
                    .card_id()
                    .expect("physical fixture card")
            })
            .collect()
    }
    #[test]
    fn graveyard_seeds_are_explicit_arrival_chronology_per_owner() {
        let cards = pile_fixture();
        assert_eq!(
            pile_cards(&cards, cards.graveyard(OWNER)),
            vec![CardId(43), CardId(91)]
        );
        assert_eq!(pile_cards(&cards, cards.graveyard(OTHER)), vec![CardId(7)]);
        assert_eq!(
            pile_cards(&cards, cards.library(OWNER)),
            vec![CardId(21), CardId(22)]
        );
        assert!(cards.graveyard(SeatId(99)).is_empty());
        assert_eq!(
            cards.graveyard(OWNER)[0],
            cards.current_identity(CardId(43)).unwrap()
        );
    }
    #[test]
    fn graveyard_departure_removes_exact_incarnation_and_reentry_arrives_on_top() {
        let cards = pile_fixture();
        let old = cards.current_identity(CardId(91)).unwrap();
        let saved_top = cards.graveyard(OWNER)[0];
        let departed = cards
            .apply_zone_move(cards.revision(), old, ObjectDestination::Hand)
            .unwrap()
            .require_moved()
            .unwrap();
        assert_eq!(departed.next.graveyard(OWNER), &[saved_top]);
        assert_eq!(departed.next.graveyard(OTHER), cards.graveyard(OTHER));
        assert_eq!(departed.next.library(OWNER), cards.library(OWNER));
        let entered = departed
            .next
            .apply_zone_move(
                departed.next.revision(),
                departed.after.id(),
                ObjectDestination::Graveyard,
            )
            .unwrap()
            .require_moved()
            .unwrap();
        assert_eq!(
            entered.next.graveyard(OWNER),
            &[entered.after.id(), saved_top]
        );
        assert_ne!(entered.after.id(), old);
        assert_ne!(entered.after.id(), departed.after.id());
        assert!(entered.next.get(old).is_none());
        assert!(entered.next.get(departed.after.id()).is_none());
        assert_eq!(
            entered.next.current_identity(CardId(91)),
            Some(entered.after.id())
        );
        let before = entered.next.clone();
        assert_eq!(
            entered
                .next
                .apply_zone_move(entered.next.revision(), old, ObjectDestination::Exile),
            Err(ObjectIdentityError::UnknownObject)
        );
        assert_eq!(
            entered.next.apply_zone_move(
                entered.next.revision(),
                entered.after.id(),
                ObjectDestination::Graveyard
            ),
            Err(ObjectIdentityError::SameZone)
        );
        assert_eq!(entered.next, before);
    }
    #[test]
    fn zone_batch_returns_application_evidence_and_preserves_old_pile_segments() {
        let cards = pile_fixture();
        let objects = [11, 13, 12].map(|id| cards.current_identity(CardId(id)).unwrap());
        let moves = objects.map(|id| (id, ObjectDestination::Graveyard));
        let before = cards.clone();
        let (next, movements) = cards.apply_zone_moves(cards.revision(), &moves).unwrap();
        let movements = movements
            .into_iter()
            .map(ZoneMoveOutcome::into_moved)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(cards, before);
        assert_eq!(next.revision(), cards.revision() + 3);
        assert_eq!(next.next_identity, cards.next_identity + 3);
        assert_eq!(movements.len(), 3);
        for (index, (movement, original)) in movements.iter().zip(objects).enumerate() {
            assert_eq!(&movement.before, cards.get(original).unwrap());
            assert_eq!(
                movement.after.id(),
                ObjectId(cards.next_identity + index as u64)
            );
            assert_eq!(
                movement.after.card_id().expect("physical fixture card"),
                movement.before.card_id().expect("physical fixture card")
            );
            assert_eq!(
                movement.after.zone(),
                ObjectZone::Graveyard(movement.before.owner())
            );
            assert_eq!(movement.after.controller(), None);
            assert_eq!(movement.after.tapped(), None);
            assert_eq!(movement.after.control_epoch(), None);
            assert_eq!(next.get(movement.after.id()), Some(&movement.after));
            assert!(next.get(original).is_none());
        }
        assert_eq!(
            pile_cards(&next, next.graveyard(OWNER)),
            vec![CardId(11), CardId(43), CardId(91)]
        );
        assert_eq!(
            pile_cards(&next, next.graveyard(OTHER)),
            vec![CardId(12), CardId(13), CardId(7)]
        );
        assert_eq!(&next.graveyard(OWNER)[1..], cards.graveyard(OWNER));
        assert_eq!(&next.graveyard(OTHER)[2..], cards.graveyard(OTHER));
        assert_eq!(next.library(OWNER), cards.library(OWNER));
    }
    #[test]
    fn one_batch_can_move_between_ordered_piles_and_enter_at_the_correct_revision() {
        let cards = pile_fixture();
        let objects = [21, 13, 43, 22].map(|id| cards.current_identity(CardId(id)).unwrap());
        let moves = [
            (objects[0], ObjectDestination::Graveyard),
            (objects[1], ObjectDestination::LibraryTop),
            (objects[2], ObjectDestination::LibraryBottom),
            (
                objects[3],
                ObjectDestination::Battlefield { controller: OTHER },
            ),
        ];
        let (next, movements) = cards.apply_zone_moves(cards.revision(), &moves).unwrap();
        let movements = movements
            .into_iter()
            .map(ZoneMoveOutcome::into_moved)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(pile_cards(&next, next.library(OWNER)), vec![CardId(43)]);
        assert_eq!(pile_cards(&next, next.library(OTHER)), vec![CardId(13)]);
        assert_eq!(
            pile_cards(&next, next.graveyard(OWNER)),
            vec![CardId(21), CardId(91)]
        );
        assert_eq!(next.graveyard(OTHER), cards.graveyard(OTHER));
        assert_eq!(next.revision(), cards.revision() + 4);
        assert_eq!(
            movements[3].after.control_epoch(),
            Some(ControlEpoch(cards.revision() + 4))
        );
        assert_eq!(movements[3].after.controller(), Some(OTHER));
        assert_eq!(movements[3].after.owner(), OWNER);
        for original in objects {
            assert!(next.get(original).is_none());
        }
    }
    #[test]
    fn late_zone_batch_validation_failures_keep_every_index_and_allocator() {
        let cards = pile_fixture();
        let first = cards.current_identity(CardId(11)).unwrap();
        let hand = cards.current_identity(CardId(13)).unwrap();
        for (last, destination, error) in [
            (
                ObjectId(999),
                ObjectDestination::Exile,
                ObjectIdentityError::UnknownObject,
            ),
            (
                first,
                ObjectDestination::Exile,
                ObjectIdentityError::UnknownObject,
            ),
            (hand, ObjectDestination::Hand, ObjectIdentityError::SameZone),
        ] {
            let before = cards.clone();
            assert_eq!(
                cards.apply_zone_moves(
                    cards.revision(),
                    &[(first, ObjectDestination::Graveyard), (last, destination)]
                ),
                Err(error)
            );
            assert_eq!(cards, before);
        }
        assert_eq!(
            cards.apply_zone_moves(
                cards.revision() - 1,
                &[(first, ObjectDestination::Graveyard)]
            ),
            Err(ObjectIdentityError::StaleRevision)
        );
        for (object, zone, error) in [
            (
                cards.library(OWNER)[0],
                OrderedZone::Library(OWNER),
                ObjectIdentityError::InconsistentLibrary,
            ),
            (
                cards.graveyard(OWNER)[0],
                OrderedZone::Graveyard(OWNER),
                ObjectIdentityError::InconsistentOrderedZone,
            ),
        ] {
            let mut inconsistent = cards.clone();
            inconsistent.ordered_zones.get_mut(&zone).unwrap().clear();
            let before = inconsistent.clone();
            assert_eq!(
                inconsistent.apply_zone_moves(
                    inconsistent.revision(),
                    &[
                        (first, ObjectDestination::Graveyard),
                        (object, ObjectDestination::Hand)
                    ]
                ),
                Err(error)
            );
            assert_eq!(inconsistent, before);
        }
    }
    #[test]
    fn zone_batch_late_allocator_exhaustion_discards_prior_arrivals() {
        for identity_fault in [true, false] {
            let mut cards = pile_fixture();
            let first = cards.current_identity(CardId(11)).unwrap();
            let second = cards.current_identity(CardId(12)).unwrap();
            if identity_fault {
                cards.next_identity = u64::MAX - 1;
            } else {
                cards.revision = u64::MAX - 1;
            }
            let before = cards.clone();
            assert_eq!(
                cards.apply_zone_moves(
                    cards.revision(),
                    &[
                        (first, ObjectDestination::Graveyard),
                        (second, ObjectDestination::Graveyard)
                    ]
                ),
                Err(if identity_fault {
                    ObjectIdentityError::IdentityExhausted
                } else {
                    ObjectIdentityError::RevisionExhausted
                })
            );
            assert_eq!(cards, before);
        }
    }
    #[test]
    fn empty_zone_batch_validates_basis_without_consuming_exhausted_allocators() {
        let mut cards = pile_fixture();
        cards.revision = u64::MAX;
        cards.next_identity = u64::MAX;
        let before = cards.clone();
        let (next, movements) = cards.apply_zone_moves(u64::MAX, &[]).unwrap();
        assert_eq!(next, before);
        assert!(movements.is_empty());
        assert_eq!(
            cards.apply_zone_moves(u64::MAX - 1, &[]),
            Err(ObjectIdentityError::StaleRevision)
        );
        assert_eq!(cards, before);
    }
    #[test]
    fn library_reorder_shuffle_draw_and_nonmovement_keep_graveyard_order() {
        let cards = pile_fixture();
        let original = cards.clone();
        let permanent = cards.current_identity(CardId(11)).unwrap();
        let cards = cards
            .set_tapped(cards.revision(), permanent, true)
            .unwrap()
            .next;
        let cards = cards
            .apply_controller(cards.revision(), permanent, OTHER)
            .unwrap()
            .next;
        let cards = cards.record_turn_start(cards.revision(), OTHER).unwrap();
        assert_eq!(cards.ordered_zones, original.ordered_zones);
        let mut reversed = cards.library(OWNER).to_vec();
        reversed.reverse();
        let reordered = cards
            .reorder_library(cards.revision(), OWNER, reversed.clone())
            .unwrap();
        assert_eq!(reordered.library(OWNER), reversed);
        assert_eq!(reordered.graveyard(OWNER), original.graveyard(OWNER));
        assert_eq!(reordered.graveyard(OTHER), original.graveyard(OTHER));
        assert_eq!(reordered.current, cards.current);
        let shuffled = reordered
            .shuffle_library(reordered.revision(), OWNER, &EntropyTape::new(vec![0]))
            .unwrap()
            .next;
        assert_eq!(shuffled.current, reordered.current);
        assert_eq!(shuffled.graveyard(OWNER), original.graveyard(OWNER));
        assert_eq!(shuffled.graveyard(OTHER), original.graveyard(OTHER));
        let top = shuffled.library(OWNER)[0];
        let remaining = shuffled.library(OWNER)[1..].to_vec();
        let drawn = shuffled
            .draw_cards(shuffled.revision(), OWNER, 1.into())
            .unwrap();
        assert_eq!(drawn.next.library(OWNER), remaining);
        assert!(drawn.next.get(top).is_none());
        assert_eq!(drawn.next.revision(), shuffled.revision() + 1);
        assert_eq!(drawn.next.graveyard(OWNER), original.graveyard(OWNER));
        assert_eq!(drawn.next.graveyard(OTHER), original.graveyard(OTHER));
    }
    fn status_fixture() -> GameObjects {
        let mut cards = GameObjects::new(0);
        for (card, owner, destination) in [
            (
                11,
                OWNER,
                ObjectDestination::Battlefield { controller: OWNER },
            ),
            (
                12,
                OTHER,
                ObjectDestination::Battlefield { controller: OWNER },
            ),
            (13, OTHER, ObjectDestination::Hand),
            (21, OWNER, ObjectDestination::LibraryBottom),
            (22, OWNER, ObjectDestination::LibraryBottom),
        ] {
            cards = cards
                .seed_card(cards.revision(), CardId(card), owner, destination)
                .unwrap()
                .next;
        }
        cards.record_turn_start(cards.revision(), OWNER).unwrap()
    }
    #[test]
    fn status_batch_preserves_identity_history_and_library_order() {
        let mut cards = status_fixture();
        cards.next_identity = u64::MAX;
        let first = cards.current_identity(CardId(11)).unwrap();
        let second = cards.current_identity(CardId(12)).unwrap();
        let before = cards.clone();
        let (tapped, changes) = cards
            .set_tapped_batch(cards.revision(), &[second, first], true)
            .unwrap();
        assert_eq!(cards, before);
        assert_eq!(tapped.revision(), before.revision() + 2);
        assert_eq!(tapped.next_identity, u64::MAX);
        assert_eq!(tapped.by_card, before.by_card);
        assert_eq!(tapped.ordered_zones, before.ordered_zones);
        assert_eq!(changes.len(), 2);
        for (change, id) in changes.iter().zip([second, first]) {
            let original = before.get(id).unwrap();
            assert_eq!(change.before, *original);
            assert_eq!(change.after.id(), id);
            assert_eq!(
                change.after.card_id().expect("physical fixture card"),
                original.card_id().expect("physical fixture card")
            );
            assert_eq!(change.after.owner(), original.owner());
            assert_eq!(change.after.controller(), original.controller());
            assert_eq!(change.after.zone(), ObjectZone::Battlefield);
            assert_eq!(change.after.tapped(), Some(true));
            assert_eq!(change.after.control_epoch(), original.control_epoch());
            assert_eq!(
                change.after.has_continuous_control_since_turn_start(),
                Some(true)
            );
            assert_eq!(tapped.get(id), Some(&change.after));
        }
        for original in before
            .iter()
            .filter(|card| ![first, second].contains(&card.id()))
        {
            assert_eq!(tapped.get(original.id()), Some(original));
        }
        let (untapped, _) = tapped
            .set_tapped_batch(tapped.revision(), &[second, first], false)
            .unwrap();
        assert_eq!(untapped.revision(), before.revision() + 4);
        assert_eq!(untapped.current, before.current);
        assert_eq!(untapped.ordered_zones, before.ordered_zones);
    }
    #[test]
    fn late_invalid_status_items_reject_the_entire_batch() {
        let cards = status_fixture();
        let first = cards.current_identity(CardId(11)).unwrap();
        let second = cards.current_identity(CardId(12)).unwrap();
        let hand = cards.current_identity(CardId(13)).unwrap();
        let already_tapped = cards
            .set_tapped(cards.revision(), second, true)
            .unwrap()
            .next;
        for (state, objects, expected) in [
            (
                &cards,
                vec![first, ObjectId(999)],
                ObjectIdentityError::UnknownObject,
            ),
            (&cards, vec![first, hand], ObjectIdentityError::NotPermanent),
            (
                &cards,
                vec![first, first],
                ObjectIdentityError::StatusUnchanged,
            ),
            (
                &already_tapped,
                vec![first, second],
                ObjectIdentityError::StatusUnchanged,
            ),
        ] {
            let before = state.clone();
            assert_eq!(
                state.set_tapped_batch(state.revision(), &objects, true),
                Err(expected)
            );
            assert_eq!(*state, before);
            assert_eq!(state.get(first).unwrap().tapped(), Some(false));
        }
        let before = cards.clone();
        assert_eq!(
            cards.set_tapped_batch(cards.revision() - 1, &[first], true),
            Err(ObjectIdentityError::StaleRevision)
        );
        assert_eq!(cards, before);
    }
    #[test]
    fn status_batch_second_revision_failure_keeps_all_accepted_cards() {
        let mut cards = status_fixture();
        let first = cards.current_identity(CardId(11)).unwrap();
        let second = cards.current_identity(CardId(12)).unwrap();
        cards.revision = u64::MAX - 1;
        let before = cards.clone();
        assert_eq!(
            cards.set_tapped_batch(cards.revision(), &[first, second], true),
            Err(ObjectIdentityError::RevisionExhausted)
        );
        assert_eq!(cards, before);
        let (one, changes) = cards
            .set_tapped_batch(cards.revision(), &[first], true)
            .unwrap();
        assert_eq!(one.revision(), u64::MAX);
        assert_eq!(changes.len(), 1);
        assert_eq!(one.get(first).unwrap().tapped(), Some(true));
        assert_eq!(one.get(second), cards.get(second));
    }
    #[test]
    fn empty_status_batch_checks_basis_without_consuming_revision_capacity() {
        let mut cards = status_fixture();
        cards.revision = u64::MAX;
        let before = cards.clone();
        let (same, changes) = cards.set_tapped_batch(u64::MAX, &[], true).unwrap();
        assert_eq!(same, before);
        assert!(changes.is_empty());
        assert_eq!(
            cards.set_tapped_batch(u64::MAX - 1, &[], true),
            Err(ObjectIdentityError::StaleRevision)
        );
        for result in [
            cards
                .set_tapped_batch(u64::MAX, &[ObjectId(999)], true)
                .map(|_| ()),
            cards.set_tapped(u64::MAX, ObjectId(999), true).map(|_| ()),
        ] {
            assert_eq!(result, Err(ObjectIdentityError::RevisionExhausted));
        }
        assert_eq!(cards, before);
    }
    #[test]
    fn turn_start_failure_preserves_every_history_and_needs_no_identity_allocation() {
        let mut cards = seeded(ObjectDestination::Battlefield { controller: OWNER }).next;
        cards = cards
            .seed_card(
                cards.revision(),
                CardId(12),
                OTHER,
                ObjectDestination::Battlefield { controller: OTHER },
            )
            .unwrap()
            .next;
        let own = cards.current_identity(CardId(11)).unwrap();
        let other = cards.current_identity(CardId(12)).unwrap();
        cards.next_identity = u64::MAX;
        let before = cards.clone();
        assert_eq!(
            cards.record_turn_start(cards.revision() - 1, OWNER),
            Err(ObjectIdentityError::StaleRevision)
        );
        assert_eq!(cards, before);
        let marked = cards.record_turn_start(cards.revision(), OWNER).unwrap();
        assert_eq!(cards, before);
        assert_eq!(marked.next_identity, u64::MAX);
        assert_eq!(
            marked.get(own).unwrap().control_epoch(),
            cards.get(own).unwrap().control_epoch()
        );
        assert_eq!(
            marked
                .get(own)
                .unwrap()
                .has_continuous_control_since_turn_start(),
            Some(true)
        );
        assert_eq!(marked.get(other), cards.get(other));
        let mut exhausted = marked;
        exhausted.revision = u64::MAX;
        let before = exhausted.clone();
        assert_eq!(
            exhausted.record_turn_start(u64::MAX, OTHER),
            Err(ObjectIdentityError::RevisionExhausted)
        );
        assert_eq!(exhausted, before);
    }

    #[test]
    fn control_epochs_use_the_checked_revision_and_failed_changes_keep_history() {
        let mut cards = seeded(ObjectDestination::Battlefield { controller: OWNER }).next;
        let object = cards.current_identity(CardId(11)).unwrap();
        assert_eq!(
            cards.get(object).unwrap().control_epoch(),
            Some(ControlEpoch(cards.revision()))
        );
        cards = cards.record_turn_start(cards.revision(), OWNER).unwrap();
        cards.next_identity = u64::MAX;
        let before = cards.clone();
        assert_eq!(
            cards.apply_zone_move(cards.revision(), object, ObjectDestination::Hand),
            Err(ObjectIdentityError::IdentityExhausted)
        );
        assert_eq!(cards, before);
        cards.revision = u64::MAX - 1;
        let changed = cards
            .apply_controller(cards.revision(), object, OTHER)
            .unwrap();
        assert_eq!(changed.after.control_epoch(), Some(ControlEpoch(u64::MAX)));
        assert_eq!(
            changed.after.has_continuous_control_since_turn_start(),
            Some(false)
        );
        let exhausted = changed.next;
        let before = exhausted.clone();
        for controller in [OWNER, OTHER] {
            assert_eq!(
                exhausted.apply_controller(u64::MAX, object, controller),
                Err(ObjectIdentityError::RevisionExhausted)
            );
            assert_eq!(exhausted, before);
        }
    }

    #[test]
    fn single_draw_cut_moves_only_the_actual_top_card_then_stops_without_allocating() {
        let mut cards = GameObjects::new(0);
        cards = cards
            .seed_card(0, CardId(7), OWNER, ObjectDestination::LibraryBottom)
            .unwrap()
            .next;
        let before = cards.clone();
        let movement = cards.draw_card_in_place(OWNER).unwrap().unwrap();
        assert_eq!(
            movement.before,
            *before.get(before.library(OWNER)[0]).unwrap()
        );
        assert_eq!(
            movement.after.card_id().expect("physical fixture card"),
            CardId(7)
        );
        assert_eq!(movement.after.zone(), ObjectZone::Hand(OWNER));
        assert_ne!(movement.before.id(), movement.after.id());
        assert!(cards.library(OWNER).is_empty());
        assert!(cards.get(movement.before.id()).is_none());
        assert_eq!(cards.get(movement.after.id()), Some(&movement.after));
        assert_eq!(cards.revision(), before.revision() + 1);
        cards.revision = u64::MAX;
        cards.next_identity = u64::MAX;
        let empty = cards.clone();
        assert_eq!(cards.draw_card_in_place(OWNER), Ok(None));
        assert_eq!(cards, empty);
    }
    #[test]
    fn later_draw_failure_rolls_back_every_prior_card_and_order_change() {
        let mut cards = GameObjects::new(0);
        for id in [7, 3] {
            cards = cards
                .seed_card(
                    cards.revision(),
                    CardId(id),
                    SeatId(0),
                    ObjectDestination::LibraryBottom,
                )
                .unwrap()
                .next;
        }
        for identity_fault in [true, false] {
            let mut exhausted = cards.clone();
            if identity_fault {
                exhausted.next_identity = u64::MAX - 1;
            } else {
                exhausted.revision = u64::MAX - 1;
            }
            let before = exhausted.clone();
            assert_eq!(
                exhausted.draw_cards(exhausted.revision(), SeatId(0), 2.into()),
                Err(if identity_fault {
                    ObjectIdentityError::IdentityExhausted
                } else {
                    ObjectIdentityError::RevisionExhausted
                })
            );
            assert_eq!(exhausted, before);
        }
    }
    #[test]
    fn status_revision_failure_preserves_physical_status_and_incarnation() {
        let mut state = GameObjects::new(0)
            .seed_card(
                0,
                CardId(99),
                SeatId(0),
                ObjectDestination::Battlefield {
                    controller: SeatId(0),
                },
            )
            .unwrap()
            .next;
        let object = state.current_identity(CardId(99)).unwrap();
        state.next_identity = u64::MAX;
        let tapped = state.set_tapped(state.revision(), object, true).unwrap();
        assert_eq!(tapped.after.id(), object);
        assert_eq!(tapped.after.tapped(), Some(true));
        assert_eq!(tapped.next.next_identity, u64::MAX);
        assert_eq!(state.get(object).unwrap().tapped(), Some(false));
        state.revision = u64::MAX;
        let before = state.clone();
        assert_eq!(
            state.set_tapped(u64::MAX, object, true),
            Err(ObjectIdentityError::RevisionExhausted)
        );
        assert_eq!(state, before);
        assert_eq!(state.get(object).unwrap().tapped(), Some(false));
    }
    const OWNER: SeatId = SeatId(0);
    const OTHER: SeatId = SeatId(1);
    fn seeded(destination: ObjectDestination) -> ObjectChange {
        GameObjects::new(0)
            .seed_card(0, CardId(11), OWNER, destination)
            .unwrap()
    }
    #[test]
    fn a_stolen_card_returns_as_a_new_object_and_does_not_keep_its_controller() {
        let first = seeded(ObjectDestination::Battlefield { controller: OWNER });
        let original = first.after.id();
        let stolen = first.next.apply_controller(1, original, OTHER).unwrap();
        assert_eq!(stolen.after.id(), original);
        assert_eq!(stolen.after.owner(), OWNER);
        assert_eq!(stolen.after.controller(), Some(OTHER));
        let hand = stolen
            .next
            .apply_zone_move(2, original, ObjectDestination::Hand)
            .unwrap()
            .require_moved()
            .unwrap();
        assert_eq!(hand.before.as_ref().unwrap().controller(), Some(OTHER));
        assert_eq!(hand.after.zone(), ObjectZone::Hand(OWNER));
        assert_eq!(hand.after.controller(), None);
        assert!(hand.next.get(original).is_none());
        let returned = hand
            .next
            .apply_zone_move(
                3,
                hand.after.id(),
                ObjectDestination::Battlefield { controller: OWNER },
            )
            .unwrap()
            .require_moved()
            .unwrap();
        assert_ne!(original, returned.after.id());
        assert_ne!(hand.after.id(), returned.after.id());
        assert_eq!(
            returned.after.card_id().expect("physical fixture card"),
            CardId(11)
        );
        assert_eq!(returned.after.controller(), Some(OWNER));
        assert_eq!(
            returned.next.apply_controller(4, original, OTHER),
            Err(ObjectIdentityError::UnknownObject)
        );
        assert_eq!(
            returned.next.current_identity(CardId(11)),
            Some(returned.after.id())
        );
    }
    #[test]
    fn all_supported_zone_transitions_preserve_owner_and_refresh_identity() {
        // Expected placements are rules-backed literals, independent of the placement helper.
        let places = [
            (
                ObjectDestination::LibraryBottom,
                ObjectZone::Library(OWNER),
                None,
            ),
            (ObjectDestination::Hand, ObjectZone::Hand(OWNER), None),
            (
                ObjectDestination::Graveyard,
                ObjectZone::Graveyard(OWNER),
                None,
            ),
            (
                ObjectDestination::Battlefield { controller: OTHER },
                ObjectZone::Battlefield,
                Some(OTHER),
            ),
            (
                ObjectDestination::Stack { controller: OTHER },
                ObjectZone::Stack,
                Some(OTHER),
            ),
            (ObjectDestination::Exile, ObjectZone::Exile, None),
            (ObjectDestination::Command, ObjectZone::Command, None),
        ];
        for (source, source_zone, source_controller) in places {
            for (destination, zone, controller) in places {
                let start = seeded(source);
                assert_eq!(start.after.zone(), source_zone);
                assert_eq!(start.after.controller(), source_controller);
                let saved = start.next.clone();
                let result = start.next.apply_zone_move(1, start.after.id(), destination);
                if zone == start.after.zone()
                    && !matches!(zone, ObjectZone::Exile | ObjectZone::Command)
                {
                    assert_eq!(result, Err(ObjectIdentityError::SameZone));
                } else {
                    let change = result.unwrap().require_moved().unwrap();
                    assert_eq!(change.after.owner(), OWNER);
                    assert_eq!(change.after.zone(), zone);
                    assert_eq!(change.after.controller(), controller);
                    assert_ne!(change.after.id(), start.after.id());
                    assert!(change.next.get(start.after.id()).is_none());
                    assert_eq!(change.before, Some(start.after.clone()));
                }
                assert_eq!(start.next, saved);
            }
        }
    }
    #[test]
    fn two_cards_with_the_same_owner_have_distinct_current_incarnations() {
        let first = seeded(ObjectDestination::Hand);
        let second = first
            .next
            .seed_card(1, CardId(12), OWNER, ObjectDestination::Hand)
            .unwrap();
        assert_ne!(first.after.id(), second.after.id());
        assert_eq!(second.next.get(first.after.id()), Some(&first.after));
        assert_eq!(
            second
                .next
                .seed_card(2, CardId(11), OWNER, ObjectDestination::Exile),
            Err(ObjectIdentityError::CardAlreadyPresent)
        );
    }
    #[test]
    fn stale_invalid_and_exhausted_transitions_preserve_input() {
        let first = seeded(ObjectDestination::Hand);
        let saved = first.next.clone();
        assert_eq!(
            first
                .next
                .apply_zone_move(0, first.after.id(), ObjectDestination::Exile),
            Err(ObjectIdentityError::StaleRevision)
        );
        assert_eq!(
            first
                .next
                .apply_zone_move(1, ObjectId(999), ObjectDestination::Exile),
            Err(ObjectIdentityError::UnknownObject)
        );
        assert_eq!(
            first.next.apply_controller(1, first.after.id(), OTHER),
            Err(ObjectIdentityError::NoController)
        );
        assert_eq!(first.next, saved);
        let mut exhausted = first.next.clone();
        exhausted.revision = u64::MAX;
        assert_eq!(
            exhausted.apply_zone_move(u64::MAX, first.after.id(), ObjectDestination::Exile),
            Err(ObjectIdentityError::RevisionExhausted)
        );
        assert_eq!(
            exhausted.apply_controller(u64::MAX, first.after.id(), OTHER),
            Err(ObjectIdentityError::RevisionExhausted)
        );
        exhausted = first.next.clone();
        exhausted.next_identity = u64::MAX;
        let copy = exhausted.clone();
        assert_eq!(
            exhausted.apply_zone_move(1, first.after.id(), ObjectDestination::Exile),
            Err(ObjectIdentityError::IdentityExhausted)
        );
        assert_eq!(
            exhausted.seed_card(1, CardId(12), OWNER, ObjectDestination::Hand),
            Err(ObjectIdentityError::IdentityExhausted)
        );
        assert_eq!(exhausted, copy);
    }
    #[test]
    fn controlled_zone_changes_keep_identity_and_uncontrolled_zones_reject_control() {
        for placement in [
            ObjectDestination::Battlefield { controller: OWNER },
            ObjectDestination::Stack { controller: OWNER },
        ] {
            let start = seeded(placement);
            for player in 0..6 {
                let change = start
                    .next
                    .apply_controller(1, start.after.id(), SeatId(player))
                    .unwrap();
                assert_eq!(change.after.id(), start.after.id());
                assert_eq!(change.after.zone(), start.after.zone());
                assert_eq!(change.after.owner(), OWNER);
                assert_eq!(change.after.controller(), Some(SeatId(player)));
            }
        }
        for placement in [
            ObjectDestination::LibraryBottom,
            ObjectDestination::Hand,
            ObjectDestination::Graveyard,
            ObjectDestination::Exile,
            ObjectDestination::Command,
        ] {
            let start = seeded(placement);
            assert_eq!(
                start.next.apply_controller(1, start.after.id(), OTHER),
                Err(ObjectIdentityError::NoController)
            );
        }
    }
}
