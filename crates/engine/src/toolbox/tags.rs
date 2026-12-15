//! Generic object metadata tags/partitions, state tracks, and side-decks.
//!
//! Unifies mechanics that attach metadata or groupings to objects (Space Beleren
//! sectors, Raging River piles, Fact or Fiction splits, Stickers, Attractions,
//! Contraptions, linked exiles), track game/player/object progression (Speed,
//! Day/Night, Monarch, Initiative, Dungeon rooms, Class levels), or draw from
//! supplemental decks (Planar, Attraction, Contraption, Dungeon).

use crate::{
    object_identity::{CardId, ObjectId},
    priority::SeatId,
    program::ValueExpr,
    toolbox::{
        env::BindingId,
        query::{ObjectQuery, PlayerSelector},
    },
};
use spellwake_contracts::RulesInteger;
use std::collections::BTreeMap;

/// Key namespace for generic object metadata tags and partitions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TagKey {
    /// Named partition/sector/pile index (e.g. battlefield sectors, pile splits).
    Partition(u16),
    /// General string-keyed metadata tag (e.g. stickers, attraction numbers, custom markers).
    Label(String),
    /// Association with another game object (e.g. linked exile, imprinted card).
    LinkedSource(ObjectId),
    /// Program-time symbolic key resolved against the resolving ability's source object
    /// into [`TagKey::LinkedSourceLabeled`], isolating linked-ability state per source instance
    /// (CR 607.2 / CR 400.7).
    ResolvingSource(String),
    /// Runtime-resolved association with a specific source object under a relation label.
    LinkedSourceLabeled(ObjectId, String),
    /// Program-time symbolic key resolved against the current resolution instance (e.g. a
    /// stack entry id or inline replacement execution id) into [`TagKey::InstanceLabeled`],
    /// isolating delayed/reflexive trigger object tags across both different cards and
    /// overlapping instances of the same card (CR 603.7c).
    ResolvingInstance(String),
    /// Runtime-resolved tag bound to a specific resolution instance id under a relation label.
    InstanceLabeled(u64, String),
}

impl TagKey {
    /// Resolve a symbolic program-time tag key against the resolving ability's source object
    /// and resolution instance id.
    ///
    /// Returns `None` when the key requires a source or instance id and none is available.
    #[must_use]
    pub fn resolve_for_context(
        &self,
        source_id: Option<ObjectId>,
        instance_id: Option<u64>,
    ) -> Option<Self> {
        match self {
            Self::ResolvingSource(label) => {
                source_id.map(|src| Self::LinkedSourceLabeled(src, label.clone()))
            }
            Self::ResolvingInstance(label) => {
                instance_id.map(|id| Self::InstanceLabeled(id, label.clone()))
            }
            other => Some(other.clone()),
        }
    }

    /// Resolve a symbolic program-time tag key against the resolving ability's source object.
    ///
    /// Returns `None` when the key requires a resolving source object (or instance id) and none is available.
    #[must_use]
    pub fn resolve_for_source(&self, source_id: Option<ObjectId>) -> Option<Self> {
        self.resolve_for_context(source_id, None)
    }

    /// Materialize a [`TagKey::ResolvingInstance`] key for a specific resolution instance id,
    /// leaving all other key variants unchanged.
    pub fn materialize_for_instance(&mut self, instance_id: u64) {
        if let Self::ResolvingInstance(label) = self {
            *self = Self::InstanceLabeled(instance_id, std::mem::take(label));
        }
    }
}

/// Typed value attached to an object under a [`TagKey`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TagValue {
    Unit,
    Int(RulesInteger),
    Seat(SeatId),
    Object(ObjectId),
    Text(String),
    Flag(bool),
}

/// Deterministic store of generic metadata tags and partition memberships on game objects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectTagStore {
    tags: BTreeMap<ObjectId, BTreeMap<TagKey, TagValue>>,
}

impl ObjectTagStore {
    /// Set `key = value` on `object`.
    pub fn set(&mut self, object: ObjectId, key: TagKey, value: TagValue) {
        self.tags.entry(object).or_default().insert(key, value);
    }

    /// Remove `key` from `object`.
    pub fn remove(&mut self, object: ObjectId, key: &TagKey) -> Option<TagValue> {
        let map = self.tags.get_mut(&object)?;
        let removed = map.remove(key);
        if map.is_empty() {
            self.tags.remove(&object);
        }
        removed
    }

    /// Clear all tags attached to `object`.
    pub fn clear_object(&mut self, object: ObjectId) {
        self.tags.remove(&object);
    }

    /// CR 123.3d: Transfer sticker tags (`"STICKERED"` and `"sticker:*"`) from `from` to `to`
    /// when an object moves between public zones.
    pub fn transfer_sticker_tags(&mut self, from: ObjectId, to: ObjectId) {
        if from == to {
            return;
        }
        let Some(from_map) = self.tags.get_mut(&from) else {
            return;
        };
        let keys: Vec<TagKey> = from_map
            .keys()
            .filter(
                |k| matches!(k, TagKey::Label(s) if s == "STICKERED" || s.starts_with("sticker:")),
            )
            .cloned()
            .collect();
        if keys.is_empty() {
            return;
        }
        let mut moved = Vec::with_capacity(keys.len());
        for k in keys {
            if let Some(v) = from_map.remove(&k) {
                moved.push((k, v));
            }
        }
        if from_map.is_empty() {
            self.tags.remove(&from);
        }
        let to_map = self.tags.entry(to).or_default();
        for (k, v) in moved {
            to_map.insert(k, v);
        }
    }

    /// Return all objects that carry any `TagKey::Label` or `TagKey::InstanceLabeled` starting with `prefix`.
    #[must_use]
    pub fn objects_with_label_prefix(&self, prefix: &str) -> Vec<ObjectId> {
        self.tags
            .iter()
            .filter(|(_, entries)| {
                entries.keys().any(|k| {
                    matches!(
                        k,
                        TagKey::Label(s) | TagKey::InstanceLabeled(_, s) if s.starts_with(prefix)
                    )
                })
            })
            .map(|(&id, _)| id)
            .collect()
    }

    /// Read the value of `key` on `object`.
    #[must_use]
    pub fn get(&self, object: ObjectId, key: &TagKey) -> Option<&TagValue> {
        self.tags.get(&object)?.get(key)
    }

    /// Check whether `object` has `key`, optionally matching a specific `value`.
    #[must_use]
    pub fn has(&self, object: ObjectId, key: &TagKey, expected: Option<&TagValue>) -> bool {
        match self.get(object, key) {
            Some(actual) => expected.is_none_or(|want| actual == want),
            None => false,
        }
    }

    /// Return all objects in deterministic order having `key` (and matching `expected` when given).
    #[must_use]
    pub fn objects_with_tag(&self, key: &TagKey, expected: Option<&TagValue>) -> Vec<ObjectId> {
        self.tags
            .iter()
            .filter_map(|(id, map)| {
                let actual = map.get(key)?;
                expected.is_none_or(|want| actual == want).then_some(*id)
            })
            .collect()
    }

    /// Return all objects belonging to `partition_id` with pile/sector index `index`.
    #[must_use]
    pub fn partition_members(&self, partition_id: u16, index: usize) -> Vec<ObjectId> {
        let key = TagKey::Partition(partition_id);
        let value = TagValue::Int(RulesInteger::from_usize(index));
        self.objects_with_tag(&key, Some(&value))
    }
}

/// Resolved scope key inside [`StateTrackStore`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum StateTrackKey {
    /// Game-wide track (e.g. day/night, monarch, initiative).
    Global(String),
    /// Per-player track (e.g. speed, city's blessing, ring level, dungeon room, tickets).
    Player(SeatId, String),
    /// Per-object track (e.g. class level, station charge, room door state).
    Object(ObjectId, String),
}

/// Program-time scope selector resolved to a [`StateTrackKey`] at execution time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateTrackScope {
    Global,
    Player(Box<PlayerSelector>),
    Object(Box<ObjectQuery>),
    /// Isolates the track name to a specific resolution instance (stack entry id or
    /// inline replacement execution id), matching [`TagKey::ResolvingInstance`] so
    /// overlapping delayed/reflexive triggers of the same card never overwrite each
    /// other's state tracks (CR 603.7c).
    ResolvingInstance {
        inner: Box<StateTrackScope>,
        materialized: Option<u64>,
    },
}

impl StateTrackScope {
    /// Return the underlying concrete scope (`Global`, `Player`, or `Object`), unwrapping
    /// any [`StateTrackScope::ResolvingInstance`] wrapper.
    #[must_use]
    pub fn unwrap_inner(&self) -> &Self {
        match self {
            Self::ResolvingInstance { inner, .. } => inner.unwrap_inner(),
            other => other,
        }
    }

    /// Materialize symbolic resolution-instance scoping for `instance_id`.
    pub fn materialize_instance_tags(&mut self, instance_id: u64) {
        match self {
            Self::Global => {}
            Self::Player(p) => p.materialize_instance_tags(instance_id),
            Self::Object(q) => q.materialize_instance_tags(instance_id),
            Self::ResolvingInstance {
                inner,
                materialized,
            } => {
                inner.materialize_instance_tags(instance_id);
                if materialized.is_none() {
                    *materialized = Some(instance_id);
                }
            }
        }
    }
}

/// Program-time specification of a state track key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateTrackKeySpec {
    pub scope: StateTrackScope,
    pub name: String,
}

impl StateTrackKeySpec {
    /// Construct a resolution-instance-isolated state track key spec (CR 603.7c).
    #[must_use]
    pub fn resolving_instance(scope: StateTrackScope, name: impl Into<String>) -> Self {
        Self {
            scope: StateTrackScope::ResolvingInstance {
                inner: Box::new(scope),
                materialized: None,
            },
            name: name.into(),
        }
    }

    pub fn materialize_instance_tags(&mut self, instance_id: u64) {
        self.scope.materialize_instance_tags(instance_id);
    }
}

/// Typed value held by a state track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateTrackValue {
    Int(RulesInteger),
    Seat(SeatId),
    Bool(bool),
    Label(String),
    Objects(Vec<ObjectId>),
}

/// Mutation applied by `Instruction::UpdateStateTrack`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateTrackOp {
    SetInt(Box<ValueExpr>),
    AddInt(Box<ValueExpr>),
    SetBool(bool),
    ToggleBool,
    SetSeat(Box<PlayerSelector>),
    SetLabel(String),
    SetObjects(Box<ObjectQuery>),
    Clear,
}

impl StateTrackOp {
    pub fn materialize_instance_tags(&mut self, instance_id: u64) {
        match self {
            Self::SetInt(v) | Self::AddInt(v) => v.materialize_instance_tags(instance_id),
            Self::SetSeat(p) => p.materialize_instance_tags(instance_id),
            Self::SetObjects(q) => q.materialize_instance_tags(instance_id),
            Self::SetBool(_) | Self::ToggleBool | Self::SetLabel(_) | Self::Clear => {}
        }
    }
}

/// Deterministic store of generic global, per-player, and per-object state tracks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StateTrackStore {
    tracks: BTreeMap<StateTrackKey, StateTrackValue>,
}

impl StateTrackStore {
    /// Read a track value.
    #[must_use]
    pub fn get(&self, key: &StateTrackKey) -> Option<&StateTrackValue> {
        self.tracks.get(key)
    }

    /// Read a numeric track value, defaulting to zero when unset or non-numeric.
    #[must_use]
    pub fn int_or_zero(&self, key: &StateTrackKey) -> RulesInteger {
        match self.tracks.get(key) {
            Some(StateTrackValue::Int(v)) => v.clone(),
            Some(StateTrackValue::Bool(true)) => RulesInteger::from(1),
            _ => RulesInteger::from(0),
        }
    }

    /// Set a track value.
    pub fn set(&mut self, key: StateTrackKey, value: StateTrackValue) {
        self.tracks.insert(key, value);
    }

    /// Increment (or initialize) a numeric track by `delta` and return the new value.
    pub fn add_int(&mut self, key: StateTrackKey, delta: &RulesInteger) -> RulesInteger {
        let next = self.int_or_zero(&key).plus(delta);
        self.tracks.insert(key, StateTrackValue::Int(next.clone()));
        next
    }

    /// Remove a track entry.
    pub fn clear(&mut self, key: &StateTrackKey) -> Option<StateTrackValue> {
        self.tracks.remove(key)
    }

    /// Remove all per-player track entries whose name starts with `prefix`.
    pub fn clear_player_key_prefix(&mut self, prefix: &str) {
        self.tracks.retain(
            |key, _| !matches!(key, StateTrackKey::Player(_, name) if name.starts_with(prefix)),
        );
    }

    /// Remove all per-object track entries with exact `name`.
    pub fn clear_object_key(&mut self, name: &str) {
        self.tracks
            .retain(|key, _| !matches!(key, StateTrackKey::Object(_, k) if k == name));
    }

    /// Remove all per-object track entries whose key starts with `prefix`.
    pub fn clear_object_key_prefix(&mut self, prefix: &str) {
        self.tracks
            .retain(|key, _| !matches!(key, StateTrackKey::Object(_, k) if k.starts_with(prefix)));
    }
}

/// Category of supplemental side-deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SideDeckKind {
    Planar,
    Attraction,
    Contraption,
    Dungeon,
    Sticker,
    Custom(u16),
}

/// Deterministic supplemental deck owned by a player or shared globally (`None`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideDeck {
    /// Ordered top-to-bottom remaining cards/nodes.
    pub cards: Vec<CardId>,
    /// Currently active face-up card/node (e.g. current plane or active dungeon).
    pub active: Option<CardId>,
    /// Discard / junkyard pile.
    pub discard: Vec<CardId>,
}

impl SideDeck {
    /// Reveal/draw the top card, making it active and moving any previous active card to discard.
    pub fn advance_top(&mut self) -> Option<CardId> {
        if self.cards.is_empty() {
            return None;
        }
        let next = self.cards.remove(0);
        if let Some(prev) = self.active.replace(next) {
            self.discard.push(prev);
        }
        Some(next)
    }

    /// Put the current active card on the bottom of the deck and draw the next top card.
    pub fn cycle_to_bottom(&mut self) -> Option<CardId> {
        if let Some(prev) = self.active.take() {
            self.cards.push(prev);
        }
        if self.cards.is_empty() {
            return None;
        }
        let next = self.cards.remove(0);
        self.active = Some(next);
        Some(next)
    }

    /// Peek the top `count` cards without mutating the deck.
    #[must_use]
    pub fn peek_top(&self, count: usize) -> Vec<CardId> {
        self.cards.iter().take(count).copied().collect()
    }
}

/// Deterministic store of supplemental side-decks keyed by `(owner, kind)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideDeckStore {
    decks: BTreeMap<(Option<SeatId>, SideDeckKind), SideDeck>,
}

impl SideDeckStore {
    /// Install or replace a side-deck.
    pub fn insert(&mut self, owner: Option<SeatId>, kind: SideDeckKind, deck: SideDeck) {
        self.decks.insert((owner, kind), deck);
    }

    /// Borrow a side-deck.
    #[must_use]
    pub fn get(&self, owner: Option<SeatId>, kind: SideDeckKind) -> Option<&SideDeck> {
        self.decks.get(&(owner, kind))
    }

    /// Mutably borrow a side-deck, creating an empty one if absent.
    pub fn get_mut_or_default(
        &mut self,
        owner: Option<SeatId>,
        kind: SideDeckKind,
    ) -> &mut SideDeck {
        self.decks.entry((owner, kind)).or_default()
    }
}

/// Operation executed on a [`SideDeck`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideDeckOpKind {
    /// Draw top card as active (discarding prior active).
    AdvanceTop,
    /// Put current active card on bottom and draw top card as active (e.g. planeswalk).
    CycleToBottom,
    /// Move all discarded cards back into the deck (ordered deterministically).
    RecycleDiscardToBottom,
    /// Open the top Attraction (or side-deck permanent) directly onto the battlefield.
    OpenToBattlefield,
    /// CR 701.39: Assemble `count` Contraptions onto sprockets chosen by the assembling player.
    ///
    /// When `assembler` is `Some`, active `ReplaceableEvent::AssembleContraption` replacement
    /// effects (e.g. Steamflogger Boss) are evaluated against each assembling permanent and its
    /// controller's Contraption deck is used. When `assembler` is `None`, the player selected by
    /// `SideDeckOpSpec::owner` (or the resolving controller) assembles directly without permanent
    /// replacement effects.
    ///
    /// When `sprocket` is `None`, prompts the player to choose a sprocket (`1..=3`) for each
    /// Contraption actually available in their Contraption deck. When `Some(s)`, places one
    /// Contraption directly onto sprocket `s` (`1..=3`).
    AssembleContraption {
        count: Box<crate::program::ValueExpr>,
        assembler: Option<Box<crate::toolbox::ObjectQuery>>,
        sprocket: Option<u8>,
    },
    /// Unstable: Reassemble each Contraption matching `target` onto a sprocket chosen by the
    /// controller of `assembler` (or `SideDeckOpSpec::owner` / resolving controller).
    ///
    /// If the player already controls the Contraption, they must choose a different sprocket
    /// (`1..=3` excluding its current sprocket). If another player controls it, the player gains
    /// control of it indefinitely (Layer 2) and may choose any sprocket (`1..=3`).
    ReassembleContraption {
        target: Box<crate::toolbox::ObjectQuery>,
        assembler: Option<Box<crate::toolbox::ObjectQuery>>,
        sprocket: Option<u8>,
    },
    /// Unstable: Advance the selected player's CRANK! counter (`1 -> 2 -> 3 -> 1`, or `0 -> 1`)
    /// and crank any number of Contraptions they control on that sprocket.
    AdvanceCrankAndCrank {
        crank_targets: Option<Box<crate::toolbox::ObjectQuery>>,
    },
}

/// Program specification for `Instruction::SideDeckOp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideDeckOpSpec {
    /// `None` addresses the shared global deck; `Some` addresses the first selected player's deck.
    pub owner: Option<PlayerSelector>,
    pub kind: SideDeckKind,
    pub op: SideDeckOpKind,
    /// Optional binding receiving `ExecValue::Bool(succeeded)`.
    pub bind_succeeded: Option<BindingId>,
}
