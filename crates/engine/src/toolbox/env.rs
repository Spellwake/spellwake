//! Typed resolution binding frame (`ExecEnv`) and LKI snapshots.
//!
//! Replaces ad-hoc resolution cursor fields with an orthogonal slot map
//! (`BindingId -> ExecValue`) that chains across instructions, loops,
//! reflexive triggers, and delayed triggers.

use crate::{
    characteristics::KeywordAbility,
    effects::CounterKind,
    land::LandType,
    mana::ManaType,
    object_identity::{CardId, ObjectId, ObjectZone},
    priority::SeatId,
    program::{
        ArtifactSubtype, CardType, ColorMask, EnchantmentSubtype, PlaneswalkerSubtype,
        SpellSubtype, Supertype,
    },
    stack_window::StackEntryId,
    targets::TargetRef,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeId};
use std::collections::{BTreeMap, BTreeSet};

/// Compact slot identifier inside an [`ExecEnv`] frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BindingId(pub u16);

impl BindingId {
    /// Reserved slot synced with `ResolutionResults.loop_player` for `ForEachPlayerQuery`.
    pub const LOOP_PLAYER: Self = Self(u16::MAX);
    /// Reserved slot synced with the current object inside `ForEachObjectQuery` when queried by filters.
    pub const LOOP_OBJECT: Self = Self(u16::MAX - 1);
    /// Reserved slot populated after a resolution `DealDamage` instruction with players dealt >0 damage.
    pub const LAST_DAMAGED_PLAYERS: Self = Self(u16::MAX - 2);
    /// Reserved slot populated after a resolution `DealDamage` instruction with permanents dealt >0 damage.
    pub const LAST_DAMAGED_OBJECTS: Self = Self(u16::MAX - 3);
    /// Reserved slot populated after `ApplyContinuous` with the locked object set resolved from `spec.selector`.
    pub const LAST_CONTINUOUS_AFFECTED: Self = Self(u16::MAX - 4);
    /// Reserved slot populated after `DieRollMode::ChooseOne` with the unchosen ("other") die result.
    pub const UNCHOSEN_DIE_ROLL: Self = Self(u16::MAX - 5);
    /// Reserved slot populated inside zone-replacement followups with the moved/replaced object.
    pub const LAST_MOVED: Self = Self(u16::MAX - 6);
    /// Reserved slot populated with each player who performed a library search during this resolution (CR 701.19).
    pub const SEARCHED_LIBRARY_PLAYERS: Self = Self(u16::MAX - 7);
    /// Reserved slot populated with each permanent that received excess damage (> 0) during this resolution (CR 120.4a).
    pub const EXCESS_DAMAGE_RECIPIENTS: Self = Self(u16::MAX - 8);
    /// Reserved slot populated after a die roll with the number of distinct rolled values.
    pub const DISTINCT_DIE_RESULTS: Self = Self(u16::MAX - 9);
    /// Reserved slot populated after a search move with the count of cards moved from a hand (CR 701.19).
    pub const LAST_SEARCH_MOVED_FROM_HAND: Self = Self(u16::MAX - 10);
    /// Reserved slot populated when `AdvanceCrankAndCrank` prompts for which Contraptions to crank.
    pub const CRANK_TARGETS: Self = Self(u16::MAX - 11);
    /// Reserved slot populated when Contraption assembly or reassembly prompts for a sprocket choice.
    pub const CONTRAPTION_SPROCKET_CHOICE: Self = Self(u16::MAX - 12);
}

/// Last-known-information snapshot captured before an object changes zones (CR 400.7, 608.2h).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSnapshot {
    pub object: ObjectId,
    pub card: Option<CardId>,
    pub owner: SeatId,
    pub controller: SeatId,
    pub zone: ObjectZone,
    pub power: Option<RulesInteger>,
    pub toughness: Option<RulesInteger>,
    pub mana_value: RulesInteger,
    pub card_types: BTreeSet<CardType>,
    pub supertypes: BTreeSet<Supertype>,
    pub colors: ColorMask,
    pub subtypes: BTreeSet<CreatureTypeId>,
    pub land_subtypes: BTreeSet<LandType>,
    pub artifact_subtypes: BTreeSet<ArtifactSubtype>,
    pub enchantment_subtypes: BTreeSet<EnchantmentSubtype>,
    pub planeswalker_subtypes: BTreeSet<PlaneswalkerSubtype>,
    pub spell_subtypes: BTreeSet<SpellSubtype>,
    pub keywords: BTreeSet<KeywordAbility>,
    pub tapped: Option<bool>,
    pub counters: BTreeMap<CounterKind, RulesInteger>,
    pub intensity: u32,
    pub attacking: bool,
    pub blocking: bool,
}

/// Typed runtime value stored in [`ExecEnv`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecValue {
    Objects(Vec<ObjectId>),
    ObjectSnapshots(Vec<ObjectSnapshot>),
    Players(Vec<SeatId>),
    Int(RulesInteger),
    Bool(bool),
    Colors(ColorMask),
    /// Union `color` into the existing `Colors(ColorMask)` stored at the target binding.
    UnionBoundColor(crate::characteristics::Color),
    CardTypes(BTreeSet<CardType>),
    Subtypes(BTreeSet<CreatureTypeId>),
    CounterKind(CounterKind),
    CardName(String),
    Mana(Vec<ManaType>),
    Piles(Vec<Vec<ObjectId>>),
    OptionIndex(u8),
    Targets(Vec<TargetRef>),
    Text(String),
}

/// Deterministic resolution binding frame mapping [`BindingId`] slots to typed values
/// alongside a companion LKI snapshot ledger so object IDs and pre-move snapshots coexist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecEnv {
    slots: BTreeMap<BindingId, ExecValue>,
    snapshots: BTreeMap<BindingId, Vec<ObjectSnapshot>>,
    /// CR 401.2 / 701.24a: Tracks bindings holding cards merely looked at inside a
    /// player's library (`ZoneDest::LookOnly`). If that library is shuffled mid-resolution
    /// (for example via a Darksteel Colossus replacement effect), those cards are no longer
    /// a known subset of the library and the bindings are cleared.
    look_only_library_bindings: BTreeMap<BindingId, BTreeSet<SeatId>>,
}

impl ExecEnv {
    /// Create an empty binding frame.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            look_only_library_bindings: BTreeMap::new(),
        }
    }

    /// Bind `value` into `id`, overwriting any previous binding in that slot.
    pub fn bind(&mut self, id: BindingId, value: ExecValue) {
        self.slots.insert(id, value);
        self.look_only_library_bindings.remove(&id);
    }

    /// Remove any value and snapshot binding stored at `id`.
    pub fn unbind(&mut self, id: BindingId) {
        self.slots.remove(&id);
        self.snapshots.remove(&id);
        self.look_only_library_bindings.remove(&id);
    }

    /// Record that `id` holds looked-at cards still residing in `owners`' libraries.
    pub fn mark_look_only_library(&mut self, id: BindingId, owners: BTreeSet<SeatId>) {
        if owners.is_empty() {
            self.look_only_library_bindings.remove(&id);
        } else {
            self.look_only_library_bindings.insert(id, owners);
        }
    }

    /// Propagate looked-at library provenance when copying/differencing `src` into `dst`.
    pub fn propagate_look_only_library(&mut self, src: BindingId, dst: BindingId) {
        if let Some(owners) = self.look_only_library_bindings.get(&src).cloned() {
            self.look_only_library_bindings.insert(dst, owners);
        }
    }

    /// CR 401.2 / 701.24a: Invalidate any in-library `LookOnly` bindings for `owner`
    /// after `owner`'s library is shuffled mid-resolution.
    pub fn invalidate_look_only_library(&mut self, owner: SeatId) {
        let affected: Vec<BindingId> = self
            .look_only_library_bindings
            .iter()
            .filter_map(|(&slot, owners)| owners.contains(&owner).then_some(slot))
            .collect();
        for slot in affected {
            self.slots.insert(slot, ExecValue::Objects(Vec::new()));
            self.snapshots.remove(&slot);
            self.look_only_library_bindings.remove(&slot);
        }
    }

    /// Bind pre-move LKI snapshots into the companion ledger for `id` without overwriting `slots`.
    pub fn bind_snapshots(&mut self, id: BindingId, snaps: Vec<ObjectSnapshot>) {
        self.snapshots.insert(id, snaps);
    }

    /// Append object IDs into `id` (deduplicating while preserving encounter order) so repeated
    /// loop iterations accumulate a unified object set rather than overwriting prior iterations.
    pub fn append_objects(&mut self, id: BindingId, ids: Vec<ObjectId>) {
        match self.slots.get_mut(&id) {
            Some(ExecValue::Objects(existing)) => {
                for obj in ids {
                    if !existing.contains(&obj) {
                        existing.push(obj);
                    }
                }
            }
            _ => {
                self.slots.insert(id, ExecValue::Objects(ids));
            }
        }
    }

    /// Append LKI snapshots into the companion ledger for `id` (deduplicating by object ID).
    pub fn append_snapshots(&mut self, id: BindingId, snaps: Vec<ObjectSnapshot>) {
        let entry = self.snapshots.entry(id).or_default();
        for snap in snaps {
            if !entry.iter().any(|existing| existing.object == snap.object) {
                entry.push(snap);
            }
        }
    }

    /// Read the raw [`ExecValue`] stored in `id`.
    #[must_use]
    pub fn get(&self, id: BindingId) -> Option<&ExecValue> {
        self.slots.get(&id)
    }

    /// Return whether `id` is currently bound in either `slots` or the companion snapshot ledger.
    #[must_use]
    pub fn contains(&self, id: BindingId) -> bool {
        self.slots.contains_key(&id) || self.snapshots.contains_key(&id)
    }

    /// Return whether no bindings or companion snapshots are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty() && self.snapshots.is_empty()
    }

    /// Read bound object IDs from `id`, or an empty slice if absent or another variant.
    #[must_use]
    pub fn objects(&self, id: BindingId) -> &[ObjectId] {
        match self.slots.get(&id) {
            Some(ExecValue::Objects(ids)) => ids.as_slice(),
            _ => &[],
        }
    }

    /// Read bound LKI snapshots from `id`, checking the companion ledger first and
    /// falling back to `ExecValue::ObjectSnapshots` in `slots`.
    #[must_use]
    pub fn snapshots(&self, id: BindingId) -> &[ObjectSnapshot] {
        if let Some(snaps) = self.snapshots.get(&id) {
            return snaps.as_slice();
        }
        match self.slots.get(&id) {
            Some(ExecValue::ObjectSnapshots(snaps)) => snaps.as_slice(),
            _ => &[],
        }
    }

    /// Read bound player seats from `id`.
    #[must_use]
    pub fn players(&self, id: BindingId) -> &[SeatId] {
        match self.slots.get(&id) {
            Some(ExecValue::Players(seats)) => seats.as_slice(),
            _ => &[],
        }
    }

    /// Append a unique player seat to the `ExecValue::Players` slot at `id`.
    pub fn push_player(&mut self, id: BindingId, seat: SeatId) {
        match self.slots.get_mut(&id) {
            Some(ExecValue::Players(seats)) => {
                if !seats.contains(&seat) {
                    seats.push(seat);
                }
            }
            _ => {
                self.slots.insert(id, ExecValue::Players(vec![seat]));
            }
        }
    }

    /// Append a unique object id to the `ExecValue::Objects` slot at `id`.
    pub fn push_object(&mut self, id: BindingId, object: ObjectId) {
        match self.slots.get_mut(&id) {
            Some(ExecValue::Objects(objects)) => {
                if !objects.contains(&object) {
                    objects.push(object);
                }
            }
            _ => {
                self.slots.insert(id, ExecValue::Objects(vec![object]));
            }
        }
    }

    /// Read a bound integer from `id`.
    #[must_use]
    pub fn int(&self, id: BindingId) -> Option<&RulesInteger> {
        match self.slots.get(&id) {
            Some(ExecValue::Int(v)) => Some(v),
            _ => None,
        }
    }

    /// Read a bound boolean from `id`.
    #[must_use]
    pub fn bool_flag(&self, id: BindingId) -> Option<bool> {
        match self.slots.get(&id) {
            Some(ExecValue::Bool(b)) => Some(*b),
            _ => None,
        }
    }

    /// Read bound color mask from `id`.
    #[must_use]
    pub fn colors(&self, id: BindingId) -> Option<ColorMask> {
        match self.slots.get(&id) {
            Some(ExecValue::Colors(mask)) => Some(*mask),
            _ => None,
        }
    }

    /// Read bound card types from `id`.
    #[must_use]
    pub fn card_types(&self, id: BindingId) -> Option<&BTreeSet<CardType>> {
        match self.slots.get(&id) {
            Some(ExecValue::CardTypes(types)) => Some(types),
            _ => None,
        }
    }

    /// Read bound creature subtypes from `id`.
    #[must_use]
    pub fn subtypes(&self, id: BindingId) -> Option<&BTreeSet<CreatureTypeId>> {
        match self.slots.get(&id) {
            Some(ExecValue::Subtypes(subs)) => Some(subs),
            _ => None,
        }
    }

    /// Read bound counter kind from `id`.
    #[must_use]
    pub fn counter_kind(&self, id: BindingId) -> Option<CounterKind> {
        match self.slots.get(&id) {
            Some(ExecValue::CounterKind(kind)) => Some(*kind),
            _ => None,
        }
    }

    /// Read bound card name from `id`.
    #[must_use]
    pub fn card_name(&self, id: BindingId) -> Option<&str> {
        match self.slots.get(&id) {
            Some(ExecValue::CardName(name)) => Some(name.as_str()),
            _ => None,
        }
    }

    /// Read bound piles from `id`.
    #[must_use]
    pub fn piles(&self, id: BindingId) -> Option<&[Vec<ObjectId>]> {
        match self.slots.get(&id) {
            Some(ExecValue::Piles(piles)) => Some(piles.as_slice()),
            _ => None,
        }
    }

    /// Read bound option index from `id`.
    #[must_use]
    pub fn option_index(&self, id: BindingId) -> Option<u8> {
        match self.slots.get(&id) {
            Some(ExecValue::OptionIndex(idx)) => Some(*idx),
            _ => None,
        }
    }

    /// Read bound freeform text from `id`.
    #[must_use]
    pub fn text(&self, id: BindingId) -> Option<&str> {
        match self.slots.get(&id) {
            Some(ExecValue::Text(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Read bound raw target references from `id`.
    #[must_use]
    pub fn targets(&self, id: BindingId) -> &[TargetRef] {
        match self.slots.get(&id) {
            Some(ExecValue::Targets(targets)) => targets.as_slice(),
            _ => &[],
        }
    }

    /// Extract bound object IDs from either `ExecValue::Objects` or `ExecValue::Targets`.
    #[must_use]
    pub fn target_objects(&self, id: BindingId) -> Vec<ObjectId> {
        match self.slots.get(&id) {
            Some(ExecValue::Objects(ids)) => ids.clone(),
            Some(ExecValue::Targets(targets)) => targets
                .iter()
                .filter_map(|t| match t {
                    TargetRef::Object(id) => Some(*id),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Extract bound player seats from either `ExecValue::Players` or `ExecValue::Targets`.
    #[must_use]
    pub fn target_players(&self, id: BindingId) -> Vec<SeatId> {
        match self.slots.get(&id) {
            Some(ExecValue::Players(seats)) => seats.clone(),
            Some(ExecValue::Targets(targets)) => targets
                .iter()
                .filter_map(|t| match t {
                    TargetRef::Player(seat) => Some(*seat),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Extract bound stack entry IDs from `ExecValue::Targets`.
    #[must_use]
    pub fn target_stack_entries(&self, id: BindingId) -> Vec<StackEntryId> {
        match self.slots.get(&id) {
            Some(ExecValue::Targets(targets)) => targets
                .iter()
                .filter_map(|t| match t {
                    TargetRef::Stack(entry) => Some(*entry),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Merge all bindings and companion LKI snapshots from `other` into `self`
    /// (overwriting colliding slots).
    pub fn merge_from(&mut self, other: &Self) {
        for (k, v) in &other.slots {
            self.slots.insert(*k, v.clone());
        }
        for (k, snaps) in &other.snapshots {
            self.snapshots.insert(*k, snaps.clone());
        }
    }

    /// Iterate over all bound entries in deterministic [`BindingId`] order.
    pub fn iter(&self) -> impl Iterator<Item = (BindingId, &ExecValue)> {
        self.slots.iter().map(|(k, v)| (*k, v))
    }
}
