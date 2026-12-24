//! Composable, zero-allocation object filters shared by battlefield targeting,
//! graveyard targeting, whole-group zone changes, and resolution-time group modifiers.
use super::{
    AffectedPlayers, ArtifactSubtype, CardType, CreatureTypeSlot, DefinitionError,
    EnchantmentSubtype, Supertype,
};
use crate::{
    characteristics::{Color, KeywordAbility},
    land::LandType,
    object_identity::ObjectId,
    priority::SeatId,
};
use spellwake_contracts::creature_types::{CreatureTypeId, CreatureTypeVocabulary};
use std::collections::BTreeSet;

/// Bitmask over [`CardType`] supporting any subset or union without heap allocation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct CardTypeMask(u32);

impl CardTypeMask {
    /// Empty mask (matches no types when used as a forbidden set, or any type when used as an `any_of` set).
    pub const EMPTY: Self = Self(0);

    /// Remove all bits set in `other` from `self`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
    pub const BATTLE: Self = Self(1 << 0);
    pub const PLANESWALKER: Self = Self(1 << 1);
    pub const LAND: Self = Self(1 << 2);
    pub const ARTIFACT: Self = Self(1 << 3);
    pub const CREATURE: Self = Self(1 << 4);
    pub const ENCHANTMENT: Self = Self(1 << 5);
    pub const KINDRED: Self = Self(1 << 6);
    pub const INSTANT: Self = Self(1 << 7);
    pub const SORCERY: Self = Self(1 << 8);
    pub const STICKERS: Self = Self(1 << 9);
    pub const EMBLEM: Self = Self(1 << 10);
    pub const PLANE: Self = Self(1 << 11);
    pub const PHENOMENON: Self = Self(1 << 12);
    pub const SCHEME: Self = Self(1 << 13);
    pub const CONSPIRACY: Self = Self(1 << 14);
    pub const DUNGEON: Self = Self(1 << 15);
    pub const HELPER_CARD: Self = Self(1 << 16);
    pub const BOSS: Self = Self(1 << 17);
    pub const EVENT: Self = Self(1 << 18);
    /// Every permanent card type (artifact, battle, creature, enchantment, land, planeswalker).
    pub const PERMANENT: Self = Self(
        Self::BATTLE.0
            | Self::PLANESWALKER.0
            | Self::LAND.0
            | Self::ARTIFACT.0
            | Self::CREATURE.0
            | Self::ENCHANTMENT.0,
    );

    /// Convert a single [`CardType`] to its mask bit.
    #[must_use]
    pub const fn from_card_type(kind: CardType) -> Self {
        match kind {
            CardType::Battle => Self::BATTLE,
            CardType::Planeswalker => Self::PLANESWALKER,
            CardType::Land => Self::LAND,
            CardType::Artifact => Self::ARTIFACT,
            CardType::Creature => Self::CREATURE,
            CardType::Enchantment => Self::ENCHANTMENT,
            CardType::Kindred => Self::KINDRED,
            CardType::Instant => Self::INSTANT,
            CardType::Sorcery => Self::SORCERY,
            CardType::Stickers => Self::STICKERS,
            CardType::Emblem => Self::EMBLEM,
            CardType::Plane => Self::PLANE,
            CardType::Phenomenon => Self::PHENOMENON,
            CardType::Scheme => Self::SCHEME,
            CardType::Conspiracy => Self::CONSPIRACY,
            CardType::Dungeon => Self::DUNGEON,
            CardType::HelperCard => Self::HELPER_CARD,
            CardType::Boss => Self::BOSS,
            CardType::Event => Self::EVENT,
        }
    }

    /// Combine two type masks.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// True when both masks share at least one card type bit.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Add one [`CardType`] to this mask.
    #[must_use]
    pub const fn with(self, kind: CardType) -> Self {
        self.union(Self::from_card_type(kind))
    }

    /// Raw bit representation.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether no types are set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether this mask includes `kind`.
    #[must_use]
    pub const fn contains(self, kind: CardType) -> bool {
        (self.0 & Self::from_card_type(kind).0) != 0
    }

    /// True if empty (unconstrained) or if `types` contains at least one bit in this mask.
    #[must_use]
    pub fn matches_any(self, types: &BTreeSet<CardType>) -> bool {
        self.is_empty() || types.iter().any(|kind| self.contains(*kind))
    }

    /// True if `types` contains every bit set in this mask.
    #[must_use]
    pub fn matches_all(self, types: &BTreeSet<CardType>) -> bool {
        if self.is_empty() {
            return true;
        }
        let mut present = 0u32;
        for kind in types {
            present |= Self::from_card_type(*kind).0;
        }
        (present & self.0) == self.0
    }

    /// True if `types` contains none of the bits in this mask.
    #[must_use]
    pub fn matches_none(self, types: &BTreeSet<CardType>) -> bool {
        self.is_empty() || types.iter().all(|kind| !self.contains(*kind))
    }
}

/// Bitmask over [`Supertype`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SupertypeMask(u8);

impl SupertypeMask {
    pub const EMPTY: Self = Self(0);
    pub const BASIC: Self = Self(1 << 0);
    pub const LEGENDARY: Self = Self(1 << 1);
    pub const ONGOING: Self = Self(1 << 2);
    pub const SNOW: Self = Self(1 << 3);
    pub const WORLD: Self = Self(1 << 4);
    pub const ELITE: Self = Self(1 << 5);
    pub const HOST: Self = Self(1 << 6);
    pub const POLY: Self = Self(1 << 7);

    /// Convert a single [`Supertype`] to its mask bit.
    #[must_use]
    pub const fn from_supertype(kind: Supertype) -> Self {
        match kind {
            Supertype::Basic => Self::BASIC,
            Supertype::Legendary => Self::LEGENDARY,
            Supertype::Ongoing => Self::ONGOING,
            Supertype::Snow => Self::SNOW,
            Supertype::World => Self::WORLD,
            Supertype::Elite => Self::ELITE,
            Supertype::Host => Self::HOST,
            Supertype::Poly => Self::POLY,
        }
    }

    /// Combine two supertype masks.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether no supertypes are set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether this mask contains every bit set in `other`.
    #[must_use]
    pub const fn contains_all(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Whether `supertypes` contains every bit in this mask.
    #[must_use]
    pub fn matches_all(self, supertypes: &BTreeSet<Supertype>) -> bool {
        if self.is_empty() {
            return true;
        }
        let mut present = 0u8;
        for kind in supertypes {
            present |= Self::from_supertype(*kind).0;
        }
        (present & self.0) == self.0
    }

    /// Whether `supertypes` contains none of the bits in this mask.
    #[must_use]
    pub fn matches_none(self, supertypes: &BTreeSet<Supertype>) -> bool {
        self.is_empty()
            || supertypes
                .iter()
                .all(|kind| (self.0 & Self::from_supertype(*kind).0) == 0)
    }
}

/// 5-bit mask over [`Color`] supporting arbitrary unions and exclusions without allocation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColorMask(u8);

impl ColorMask {
    pub const EMPTY: Self = Self(0);
    pub const WHITE: Self = Self(1 << 0);
    pub const BLUE: Self = Self(1 << 1);
    pub const BLACK: Self = Self(1 << 2);
    pub const RED: Self = Self(1 << 3);
    pub const GREEN: Self = Self(1 << 4);
    pub const ALL: Self =
        Self(Self::WHITE.0 | Self::BLUE.0 | Self::BLACK.0 | Self::RED.0 | Self::GREEN.0);

    /// Convert a single [`Color`] to its mask bit.
    #[must_use]
    pub const fn from_color(color: Color) -> Self {
        match color {
            Color::White => Self::WHITE,
            Color::Blue => Self::BLUE,
            Color::Black => Self::BLACK,
            Color::Red => Self::RED,
            Color::Green => Self::GREEN,
        }
    }

    /// Combine two color masks.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Add one [`Color`] to this mask.
    #[must_use]
    pub const fn with(self, color: Color) -> Self {
        self.union(Self::from_color(color))
    }

    /// Raw 5-bit mask representation.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether no colors are set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Number of distinct colors set in this mask.
    #[must_use]
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Whether this mask includes `color`.
    #[must_use]
    pub const fn contains(self, color: Color) -> bool {
        (self.0 & Self::from_color(color).0) != 0
    }

    /// True if empty (unconstrained) or if `colors` contains at least one bit in this mask.
    #[must_use]
    pub fn matches_any(self, colors: &BTreeSet<Color>) -> bool {
        self.is_empty() || colors.iter().any(|color| self.contains(*color))
    }

    /// True if `colors` contains none of the bits in this mask.
    #[must_use]
    pub fn matches_none(self, colors: &BTreeSet<Color>) -> bool {
        self.is_empty() || colors.iter().all(|color| !self.contains(*color))
    }
}

/// Color predicate on an object's current evaluated colors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectColorFilter {
    #[default]
    Any,
    Colorless,
    Colored,
    Multicolored,
    Monocolored,
    /// Object must have at least one color in `any_of` (when non-empty) and none in `none_of`.
    Mask {
        any_of: ColorMask,
        none_of: ColorMask,
    },
    /// Object must have (or not have, when `negated`) an exact number of colors.
    ColorCount {
        count: u8,
        negated: bool,
    },
    /// Compare object's colors against the color last chosen by its controller (e.g. Selective Obliteration).
    ControllerChosenColor {
        only_that_color: bool,
        exclude_colorless: bool,
        negated: bool,
    },
}

impl ObjectColorFilter {
    /// Require at least this color.
    #[must_use]
    pub const fn has(color: Color) -> Self {
        Self::Mask {
            any_of: ColorMask::from_color(color),
            none_of: ColorMask::EMPTY,
        }
    }

    /// Forbid this color.
    #[must_use]
    pub const fn lacks(color: Color) -> Self {
        Self::Mask {
            any_of: ColorMask::EMPTY,
            none_of: ColorMask::from_color(color),
        }
    }

    /// Require at least one color in `mask`.
    #[must_use]
    pub const fn any_of(mask: ColorMask) -> Self {
        Self::Mask {
            any_of: mask,
            none_of: ColorMask::EMPTY,
        }
    }

    /// Forbid every color in `mask`.
    #[must_use]
    pub const fn none_of(mask: ColorMask) -> Self {
        Self::Mask {
            any_of: ColorMask::EMPTY,
            none_of: mask,
        }
    }

    /// Evaluate this color predicate against an object's current colors.
    #[must_use]
    pub fn matches(self, colors: &BTreeSet<Color>) -> bool {
        match self {
            Self::Any => true,
            Self::Colorless => colors.is_empty(),
            Self::Colored => !colors.is_empty(),
            Self::Multicolored => colors.len() >= 2,
            Self::Monocolored => colors.len() == 1,
            Self::Mask { any_of, none_of } => {
                any_of.matches_any(colors) && none_of.matches_none(colors)
            }
            Self::ColorCount { count, negated } => {
                let eq = colors.len() == usize::from(count);
                if negated { !eq } else { eq }
            }
            Self::ControllerChosenColor { .. } => true,
        }
    }
}

/// Maximum number of subtypes stored inline in a [`SubtypeList`].
pub const MAX_INLINE_SUBTYPES: usize = 6;

/// Single typed subtype atom across creature, land, artifact, enchantment, planeswalker, spell, and Aura subtypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SingleSubtype {
    Creature(CreatureTypeId),
    Land(LandType),
    Artifact(ArtifactSubtype),
    Enchantment(EnchantmentSubtype),
    Planeswalker(super::PlaneswalkerSubtype),
    Spell(super::SpellSubtype),
    Aura,
}

impl SingleSubtype {
    /// Evaluate this single subtype atom against an object's subtype sets.
    #[must_use]
    // Borrows concrete subtype sets directly to stay allocation-free on hot filter matching.
    #[allow(clippy::too_many_arguments)]
    pub fn matches_sets(
        self,
        creatures: &BTreeSet<CreatureTypeId>,
        lands: &BTreeSet<LandType>,
        artifacts: &BTreeSet<ArtifactSubtype>,
        enchantments: &BTreeSet<EnchantmentSubtype>,
        planeswalkers: &BTreeSet<super::PlaneswalkerSubtype>,
        spells: &BTreeSet<super::SpellSubtype>,
        is_aura: bool,
    ) -> bool {
        match self {
            Self::Creature(kind) => creatures.contains(&kind),
            Self::Land(kind) => lands.contains(&kind),
            Self::Artifact(kind) => artifacts.contains(&kind),
            Self::Enchantment(kind) => enchantments.contains(&kind),
            Self::Planeswalker(kind) => planeswalkers.contains(&kind),
            Self::Spell(kind) => spells.contains(&kind),
            Self::Aura => is_aura,
        }
    }
}

/// Fixed-capacity `Copy` list of up to [`MAX_INLINE_SUBTYPES`] typed subtypes.
/// Unused trailing slots are canonically filled with [`SingleSubtype::Aura`] so
/// structural equality is exact and deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SubtypeList {
    len: u8,
    items: [SingleSubtype; MAX_INLINE_SUBTYPES],
}

impl SubtypeList {
    /// Construct a single-element canonical subtype list in a `const` context.
    #[must_use]
    pub const fn single(item: SingleSubtype) -> Self {
        let mut items = [SingleSubtype::Aura; MAX_INLINE_SUBTYPES];
        items[0] = item;
        Self { len: 1, items }
    }

    /// Construct a canonical list from `slice`, returning `None` if empty or longer than [`MAX_INLINE_SUBTYPES`].
    #[must_use]
    pub fn from_slice(slice: &[SingleSubtype]) -> Option<Self> {
        if slice.is_empty() || slice.len() > MAX_INLINE_SUBTYPES {
            return None;
        }
        let len = u8::try_from(slice.len()).ok()?;
        let mut items = [SingleSubtype::Aura; MAX_INLINE_SUBTYPES];
        items[..slice.len()].copy_from_slice(slice);
        Some(Self { len, items })
    }

    /// Borrow the active prefix of subtypes.
    #[must_use]
    pub fn as_slice(&self) -> &[SingleSubtype] {
        &self.items[..usize::from(self.len)]
    }

    /// Mutably borrow the active prefix of subtypes.
    pub fn as_mut_slice(&mut self) -> &mut [SingleSubtype] {
        &mut self.items[..usize::from(self.len)]
    }

    /// Iterate over the stored subtypes.
    pub fn iter(&self) -> std::slice::Iter<'_, SingleSubtype> {
        self.as_slice().iter()
    }
}

/// Maximum byte length for an inline exact English card name on [`ObjectClause`].
pub const MAX_EXACT_NAME_BYTES: usize = 64;

/// Fixed-capacity `Copy` exact English card name key for [`ObjectClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExactNameKey {
    len: u8,
    bytes: [u8; MAX_EXACT_NAME_BYTES],
}

impl ExactNameKey {
    /// Validate and store an exact English card name label (1..=64 UTF-8 bytes).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let raw = name.as_bytes();
        if raw.is_empty() || raw.len() > MAX_EXACT_NAME_BYTES {
            return None;
        }
        if spellwake_contracts::names::EnglishCardName::new(name.to_owned()).is_err() {
            return None;
        }
        let len = u8::try_from(raw.len()).ok()?;
        let mut bytes = [0u8; MAX_EXACT_NAME_BYTES];
        bytes[..raw.len()].copy_from_slice(raw);
        Some(Self { len, bytes })
    }

    /// Borrow the stored exact card name string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }

    /// Match against `names` using `name_rules` (honoring interchangeable names, ASCII case-insensitively).
    #[must_use]
    pub fn matches_with_rules(
        self,
        names: &spellwake_contracts::names::ObjectNames,
        name_rules: &spellwake_contracts::names::NameRules,
    ) -> bool {
        let target = self.as_str();
        if names
            .iter()
            .any(|held| held.as_str().eq_ignore_ascii_case(target))
        {
            return true;
        }
        name_rules.groups().iter().any(|group| {
            group
                .iter()
                .any(|n| n.as_str().eq_ignore_ascii_case(target))
                && group
                    .iter()
                    .any(|n| names.iter().any(|held| held.as_str() == n.as_str()))
        })
    }

    /// Match directly against `names` when `NameRules` is unavailable (ASCII case-insensitively).
    #[must_use]
    pub fn matches_exact_names(self, names: &spellwake_contracts::names::ObjectNames) -> bool {
        let target = self.as_str();
        names
            .iter()
            .any(|n| n.as_str().eq_ignore_ascii_case(target))
    }
}

impl std::fmt::Debug for ExactNameKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ExactNameKey({:?})", self.as_str())
    }
}

/// Fixed-capacity `Copy` case-insensitive English card-name substring key for [`ObjectClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameSubstringKey {
    len: u8,
    bytes: [u8; MAX_EXACT_NAME_BYTES],
}

impl NameSubstringKey {
    /// Validate and store a non-empty UTF-8 substring (1..=64 bytes) for card-name matching.
    #[must_use]
    pub fn from_substring(substr: &str) -> Option<Self> {
        let trimmed = substr.trim();
        let raw = trimmed.as_bytes();
        if raw.is_empty() || raw.len() > MAX_EXACT_NAME_BYTES {
            return None;
        }
        let len = u8::try_from(raw.len()).ok()?;
        let mut bytes = [0u8; MAX_EXACT_NAME_BYTES];
        bytes[..raw.len()].copy_from_slice(raw);
        Some(Self { len, bytes })
    }

    /// Borrow the stored card-name substring.
    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }

    /// Check whether `haystack` contains the stored substring case-insensitively.
    #[must_use]
    pub fn matches_str(self, haystack: &str) -> bool {
        let needle = self.as_str();
        if needle.is_empty() {
            return false;
        }
        if needle.is_ascii() && haystack.is_ascii() {
            let needle_bytes = needle.as_bytes();
            return haystack
                .as_bytes()
                .windows(needle_bytes.len())
                .any(|window| window.eq_ignore_ascii_case(needle_bytes));
        }
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }

    /// Match directly against `names` when `NameRules` is unavailable (case-insensitively).
    #[must_use]
    pub fn matches_names(self, names: &spellwake_contracts::names::ObjectNames) -> bool {
        names.iter().any(|held| self.matches_str(held.as_str()))
    }

    /// Match against `names` using `name_rules` (honoring interchangeable names, case-insensitively).
    #[must_use]
    pub fn matches_with_rules(
        self,
        names: &spellwake_contracts::names::ObjectNames,
        name_rules: &spellwake_contracts::names::NameRules,
    ) -> bool {
        if self.matches_names(names) {
            return true;
        }
        name_rules.groups().iter().any(|group| {
            group.iter().any(|n| self.matches_str(n.as_str()))
                && group
                    .iter()
                    .any(|n| names.iter().any(|held| held.as_str() == n.as_str()))
        })
    }
}

impl std::fmt::Debug for NameSubstringKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NameSubstringKey({:?})", self.as_str())
    }
}

/// Subtype predicate covering creature, land, artifact, and enchantment subtypes without allocation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubtypeFilter {
    #[default]
    Any,
    /// Object has this creature subtype (including kindred noncreatures when card type is unconstrained).
    Has(CreatureTypeId),
    /// Object lacks this creature subtype.
    Lacks(CreatureTypeId),
    /// Object has at least one of these three creature subtypes.
    AnyOf([CreatureTypeId; 3]),
    /// Object has none of these three creature subtypes.
    NoneOf([CreatureTypeId; 3]),
    /// Object has at least one subtype in this cross-category list (up to 6).
    AnyOfList(SubtypeList),
    /// Object has every subtype in this conjunctive list (for example, Eldrazi Scion).
    AllOfList(SubtypeList),
    /// Object lacks every subtype in this cross-category list (up to 6).
    NoneOfList(SubtypeList),
    /// Object lacks the creature subtype chosen into this resolution slot.
    ExceptChosenSlot(CreatureTypeSlot),
    /// Object has the creature subtype chosen into this resolution slot.
    MatchesChosenSlot(CreatureTypeSlot),
    /// Object lacks every creature subtype named during this resolution.
    OutsideNamedSlots,
    /// Object has this land subtype (for example Gate, Forest, Desert, Cave).
    Land(LandType),
    /// Object lacks this land subtype.
    NotLand(LandType),
    /// Object has at least one land subtype in this `LandType::bit()` bitmask.
    AnyLandMask(u32),
    /// Object lacks every land subtype in this `LandType::bit()` bitmask.
    NotLandMask(u32),
    /// Object has this artifact subtype (for example Equipment, Treasure, Food, Clue).
    Artifact(ArtifactSubtype),
    /// Object has this enchantment subtype (for example Saga, Curse).
    Enchantment(EnchantmentSubtype),
    /// Object has this planeswalker subtype (for example Jace, Chandra, Vraska).
    Planeswalker(super::PlaneswalkerSubtype),
    /// Object has this spell subtype (for example Arcane, Lesson, Adventure, Trap, Omen).
    Spell(super::SpellSubtype),
    /// Object is an Aura enchantment.
    Aura,
    /// Object has the first creature subtype and lacks the second (e.g. "Vampire that isn't a Demon").
    HasAndLacks(CreatureTypeId, CreatureTypeId),
}

impl SubtypeFilter {
    /// Evaluate every non-slot subtype predicate against concrete subtype sets.
    /// Returns `None` only for resolution-slot variants (`ExceptChosenSlot`, `MatchesChosenSlot`, `OutsideNamedSlots`).
    #[must_use]
    // Borrows concrete subtype sets directly to stay allocation-free on hot filter matching.
    #[allow(clippy::too_many_arguments)]
    pub fn matches_sets(
        self,
        creatures: &BTreeSet<CreatureTypeId>,
        lands: &BTreeSet<LandType>,
        artifacts: &BTreeSet<ArtifactSubtype>,
        enchantments: &BTreeSet<EnchantmentSubtype>,
        planeswalkers: &BTreeSet<super::PlaneswalkerSubtype>,
        spells: &BTreeSet<super::SpellSubtype>,
        is_aura: bool,
    ) -> Option<bool> {
        Some(match self {
            Self::Any => true,
            Self::Has(kind) => creatures.contains(&kind),
            Self::Lacks(kind) => !creatures.contains(&kind),
            Self::AnyOf(kinds) => kinds.iter().any(|kind| creatures.contains(kind)),
            Self::NoneOf(kinds) => kinds.iter().all(|kind| !creatures.contains(kind)),
            Self::AnyOfList(list) => list.iter().any(|item| {
                item.matches_sets(
                    creatures,
                    lands,
                    artifacts,
                    enchantments,
                    planeswalkers,
                    spells,
                    is_aura,
                )
            }),
            Self::AllOfList(list) => list.iter().all(|item| {
                item.matches_sets(
                    creatures,
                    lands,
                    artifacts,
                    enchantments,
                    planeswalkers,
                    spells,
                    is_aura,
                )
            }),
            Self::NoneOfList(list) => list.iter().all(|item| {
                !item.matches_sets(
                    creatures,
                    lands,
                    artifacts,
                    enchantments,
                    planeswalkers,
                    spells,
                    is_aura,
                )
            }),
            Self::Land(kind) => lands.contains(&kind),
            Self::NotLand(kind) => !lands.contains(&kind),
            Self::AnyLandMask(mask) => lands.iter().any(|lt| (mask & lt.bit()) != 0),
            Self::NotLandMask(mask) => lands.iter().all(|lt| (mask & lt.bit()) == 0),
            Self::Artifact(kind) => artifacts.contains(&kind),
            Self::Enchantment(kind) => enchantments.contains(&kind),
            Self::Planeswalker(kind) => planeswalkers.contains(&kind),
            Self::Spell(kind) => spells.contains(&kind),
            Self::Aura => is_aura,
            Self::HasAndLacks(req, forb) => creatures.contains(&req) && !creatures.contains(&forb),
            Self::ExceptChosenSlot(_) | Self::MatchesChosenSlot(_) | Self::OutsideNamedSlots => {
                return None;
            }
        })
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        let replace = |kind: &mut CreatureTypeId| {
            if *kind == from {
                *kind = to;
            }
        };
        match self {
            Self::Has(kind) | Self::Lacks(kind) => replace(kind),
            Self::HasAndLacks(req, forb) => {
                replace(req);
                replace(forb);
            }
            Self::AnyOf(kinds) | Self::NoneOf(kinds) => {
                for kind in kinds {
                    replace(kind);
                }
            }
            Self::AnyOfList(list) | Self::AllOfList(list) | Self::NoneOfList(list) => {
                for item in list.as_mut_slice() {
                    if let SingleSubtype::Creature(kind) = item {
                        replace(kind);
                    }
                }
            }
            Self::Any
            | Self::ExceptChosenSlot(_)
            | Self::MatchesChosenSlot(_)
            | Self::OutsideNamedSlots
            | Self::Land(_)
            | Self::NotLand(_)
            | Self::AnyLandMask(_)
            | Self::NotLandMask(_)
            | Self::Artifact(_)
            | Self::Enchantment(_)
            | Self::Planeswalker(_)
            | Self::Spell(_)
            | Self::Aura => {}
        }
    }

    /// Validate that every referenced creature subtype exists in the active vocabulary.
    pub(crate) fn validate_vocabulary(
        self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        let check = |kind: CreatureTypeId| {
            if vocabulary.label(kind).is_none() {
                Err(DefinitionError::ForeignCreatureType)
            } else {
                Ok(())
            }
        };
        match self {
            Self::Has(kind) | Self::Lacks(kind) => check(kind),
            Self::HasAndLacks(req, forb) => {
                check(req)?;
                check(forb)
            }
            Self::AnyOf(kinds) | Self::NoneOf(kinds) => {
                for kind in kinds {
                    check(kind)?;
                }
                Ok(())
            }
            Self::AnyOfList(list) | Self::AllOfList(list) | Self::NoneOfList(list) => {
                for item in list.iter() {
                    if let SingleSubtype::Creature(kind) = item {
                        check(*kind)?;
                    }
                }
                Ok(())
            }
            Self::Any
            | Self::ExceptChosenSlot(_)
            | Self::MatchesChosenSlot(_)
            | Self::OutsideNamedSlots
            | Self::Land(_)
            | Self::NotLand(_)
            | Self::AnyLandMask(_)
            | Self::NotLandMask(_)
            | Self::Artifact(_)
            | Self::Enchantment(_)
            | Self::Planeswalker(_)
            | Self::Aura
            | Self::Spell(_) => Ok(()),
        }
    }
}

/// Controller or owner restriction relative to the resolving/acting player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ControllerFilter {
    #[default]
    Any,
    /// Controlled by the acting/resolving player.
    You,
    /// Controlled by an opponent of the acting/resolving player.
    Opponent,
    /// Controlled by any player other than the acting/resolving player.
    NotYou,
    /// Owned by the acting/resolving player.
    OwnerYou,
    /// Owned by an opponent of the acting/resolving player.
    OwnerOpponent,
    /// Controlled by the related player captured by a trigger (bound at trigger placement).
    RelatedPlayer,
    /// Controlled by the targeted player of the resolving spell or ability.
    TargetPlayer,
    /// Controlled by the targeted opponent of the resolving spell or ability.
    TargetOpponent,
    /// Controlled by the current active player.
    ActivePlayer,
    /// Controlled by the defending player in combat (or opponent of active player if none).
    DefendingPlayer,
    /// Controlled by the controller of the first target permanent in a fixed-target sequence.
    FirstTargetController,
    /// Controlled (or owned) by the player enchanted by the ability source Aura.
    EnchantedPlayer,
    /// Controlled by this exact player.
    Player(SeatId),
    /// Controlled by an opponent of the related player (or of a concrete seat once bound).
    OpponentOf(Option<SeatId>),
    /// Controlled by an opponent of the acting player other than the opponent who controls
    /// the triggering spell's target (or other than the related opponent).
    OtherOpponent,
    /// Controlled by the active player immediately to the left (next in turn order) of the acting player.
    PlayerToLeft,
    /// Controlled by the active player immediately to the right (previous in turn order) of the acting player.
    PlayerToRight,
    /// Controlled by the active player immediately to the left (next in turn order) of the current
    /// `ForEachPlayer` loop player (or `controller` when outside a loop).
    PlayerToLeftOfLoopPlayer,
    /// Controlled by the active player immediately to the right (previous in turn order) of the current
    /// `ForEachPlayer` loop player (or `controller` when outside a loop).
    PlayerToRightOfLoopPlayer,
    /// Controlled by the next active player in the seating direction bound in `BindingId`
    /// (`OptionIndex(0)` = left, `OptionIndex(1)` = right), relative to the current
    /// `ForEachPlayer` loop player (or `controller` when outside a loop).
    NextPlayerInDirection(crate::toolbox::BindingId),
    /// Controlled by a player on the acting/resolving player's team (CR 102.3 / CR 805.2).
    /// In non-team games, equivalent to `You`.
    YourTeam,
    /// Controlled (or owned) by the PvE Challenge Deck / Boss team (`challenge_deck_seat`).
    ChallengeDeck,
    /// Controlled (or owned) by a player on the PvE Hero team (any seat != `challenge_deck_seat`).
    ChallengeHeroes,
    /// Controlled by a player on the targeted player's team (CR 102.3 / CR 805.2, e.g. Team Spirit).
    /// In non-team games, equivalent to `TargetPlayer`.
    TargetPlayersTeam,
}

impl ControllerFilter {
    /// True if this controller filter refers to the resolving-player role `role`.
    #[must_use]
    pub const fn has_resolving_player_role(self, role: super::ResolvingPlayer) -> bool {
        matches!(
            (self, role),
            (
                Self::DefendingPlayer,
                super::ResolvingPlayer::DefendingPlayer
            ) | (Self::ActivePlayer, super::ResolvingPlayer::ActivePlayer)
        )
    }

    /// Bind `ActivePlayer` or `DefendingPlayer` to a concrete player seat.
    pub fn bind_resolving_player(&mut self, role: super::ResolvingPlayer, seat: SeatId) {
        if self.has_resolving_player_role(role) {
            *self = Self::Player(seat);
        }
    }
}

/// Dynamic anchor for Copy-preserving stat comparisons on [`PowerFilter`], [`ToughnessFilter`],
/// and [`ManaValueFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DynamicStatAnchor {
    ChosenX,
    SourcePower,
    SourceToughness,
    SourceManaValue,
    SourceCounters(crate::effects::CounterKind),
    ControllerLife,
    ControllerHandSize,
    ControllerGraveyardCount,
    ControllerControlledCount(CardType),
    ControllerSubtypeCount(CreatureTypeId),
    TriggerSubjectPower,
    TriggerSubjectManaValue,
    /// Power of the resolving spell or ability's targeted object (CR 608.2h).
    TargetPower,
    /// Toughness of the resolving spell or ability's targeted object (CR 608.2h).
    TargetToughness,
    /// Mana value of the resolving spell or ability's targeted object (CR 608.2h).
    TargetManaValue,
    /// Toughness of the triggering object.
    TriggerSubjectToughness,
    /// Power of the most recently sacrificed creature in this resolution or cost.
    LastSacrificedPower,
    /// Toughness of the most recently sacrificed creature in this resolution or cost.
    LastSacrificedToughness,
    /// Mana value of the most recently sacrificed permanent in this resolution or cost.
    LastSacrificedManaValue,
    /// Number of objects moved by the immediately preceding instruction.
    LastMovedCount,
    /// Number of cards in the candidate object's controller's (or owner's) graveyard.
    ObjectControllerGraveyardCount,
    /// Amount of damage dealt by the triggering event (combat or noncombat).
    TriggeringDamage,
    /// Numeric count recorded by the immediately preceding resolution action.
    LastActionCount,
    /// Greatest power among creatures controlled by the resolving controller.
    ControllerGreatestCreaturePower,
    /// Number of cards with `CardType` in the resolving controller's graveyard.
    ControllerGraveyardTypeCount(CardType),
    /// Mana value of the most recently sacrificed permanent plus one (Birthing Pod / Repurposing Bay).
    LastSacrificedManaValuePlusOne,
    /// Greatest power among attacking creatures controlled by the resolving controller.
    ControllerGreatestAttackingPower,
    /// Greatest mana value among Equipment attached to the ability source.
    AttachedEquipmentGreatestManaValue,
    /// Total number of counters among permanents controlled by the resolving controller.
    ControllerTotalCounters,
    /// Number of lands with `LandType` controlled by the resolving controller (e.g. Lay Down Arms).
    ControllerLandSubtypeCount(LandType),
    /// Number of distinct colors of mana spent to cast the resolving spell or permanent (Converge).
    ColorsSpentToCast,
    /// Amount of life gained by the resolving controller this turn.
    ControllerLifeGainedThisTurn,
    /// Amount of life lost by the resolving controller this turn.
    ControllerLifeLostThisTurn,
    /// Number of player counters of `CounterKind` on the resolving controller (e.g. experience).
    ControllerPlayerCounters(crate::effects::CounterKind),
    /// Total counters on the triggering object (at LKI or current battlefield state).
    TriggerSubjectTotalCounters,
    /// Mana value of the card revealed as an additional cost to cast the resolving spell.
    RevealedCostCardManaValue,
    /// Mana value of the most recently moved/discarded/exiled object in this resolution (`last_action_lki`).
    LastMovedManaValue,
    /// One plus the greatest mana value among other permanents controlled by the resolving controller.
    ControllerGreatestOtherManaValuePlusOne,
    /// Number of permanents of `CardType` controlled by the candidate object's controller (or owner).
    ObjectControllerControlledCount(CardType),
    /// Announced X plus one (e.g. Sidisi, Regent of the Mire).
    ChosenXPlusOne,
}

impl DynamicStatAnchor {
    pub(crate) fn rewrite(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        if let Self::ControllerSubtypeCount(kind) = self
            && *kind == from
        {
            *kind = to;
        }
    }

    pub(crate) fn validate_vocabulary(
        self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if let Self::ControllerSubtypeCount(kind) = self
            && vocabulary.label(kind).is_none()
        {
            return Err(DefinitionError::ForeignCreatureType);
        }
        Ok(())
    }
}

/// Relation to the source of an activated or triggered ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum SourceRelation {
    #[default]
    Any,
    /// Matches only the ability's own source permanent.
    SelfObject,
    /// Matches only the permanent currently enchanted, equipped, or fortified by the source.
    AttachedToSelf,
    /// Excludes the permanent currently enchanted, equipped, or fortified by the source.
    OtherThanAttachedHost,
    /// Excludes the ability's own source permanent (checked against the ability source).
    OtherThanAbilitySource,
    /// Unbound trigger/ability source exclusion, materialized via [`ObjectFilter::with_ability_source`].
    OtherThanTriggerSource,
    /// Excludes the triggering event's subject object (for example, "another creature other than that creature").
    OtherThanTriggerSubject,
    /// Excludes both the ability's own source permanent and the permanent currently attached to it.
    OtherThanAbilitySourceAndAttachedHost,
    /// Excludes both the ability's own source permanent and the triggering event's subject object.
    OtherThanAbilitySourceAndTriggerSubject,
    /// Excludes this exact permanent incarnation.
    OtherThanBound(ObjectId),
    /// Must share a current name with the ability's source permanent.
    SharingNameWithAbilitySource,
    /// Excludes the ability's own source permanent and must share a current name with it.
    OtherThanAbilitySourceSharingName,
    /// Must share a name with a secret/face-up Conspiracy agenda slot on the source.
    MatchesNamedAgendaSlot,
    /// Matches only the permanent recorded as chosen by the ability source (`entry_chosen_permanent`).
    ChosenBySource,
    /// Excludes objects that have been phased out by this ability's source permanent (Ferris Wheel).
    NotPhasedOutWithSelf,
    /// Excludes objects that have been phased out by this exact bound source permanent incarnation.
    NotPhasedOutWithBound(ObjectId),
}

/// Power or toughness bound on a creature.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PowerFilter {
    #[default]
    Any,
    /// Power is at least `minimum`.
    AtLeast(i16),
    /// Power is at most `maximum`.
    AtMost(i16),
    /// Power equals `exact`.
    Equal(i16),
    /// Base power (Layer 7b, CR 208.4 / 613.4b) is at least `minimum`.
    BaseAtLeast(i16),
    /// Base power (Layer 7b, CR 208.4 / 613.4b) is at most `maximum`.
    BaseAtMost(i16),
    /// Base power (Layer 7b, CR 208.4 / 613.4b) equals `exact`.
    BaseEqual(i16),
    /// Power is at most the announced X (bound at activation time).
    AtMostX,
    /// Power equals the announced X (bound at cast/activation time).
    EqualX,
    /// Power is at least the announced X (bound at cast/activation time).
    AtLeastX,
    /// Power compared against a Copy-preserving dynamic world anchor.
    CompareAnchor {
        op: super::Comparison,
        anchor: DynamicStatAnchor,
    },
    /// Power is at most the number of creatures controlled by the acting player.
    AtMostControlledCreatureCount,
    /// Power OR toughness is at most `maximum`.
    PowerOrToughnessAtMost(u16),
    /// Total power plus toughness is at most `maximum` (e.g. Cut Down).
    TotalPtAtMost(u16),
}

/// Toughness bound on a creature.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToughnessFilter {
    #[default]
    Any,
    /// Toughness is at least `minimum`.
    AtLeast(i16),
    /// Toughness is at most `maximum`.
    AtMost(u16),
    /// Toughness equals `exact`.
    Equal(i16),
    /// Base toughness (Layer 7b, CR 208.4 / 613.4b) is at least `minimum`.
    BaseAtLeast(i16),
    /// Base toughness (Layer 7b, CR 208.4 / 613.4b) is at most `maximum`.
    BaseAtMost(i16),
    /// Base toughness (Layer 7b, CR 208.4 / 613.4b) equals `exact`.
    BaseEqual(i16),
    /// Toughness is at most the announced X.
    AtMostX,
    /// Toughness equals the announced X.
    EqualX,
    /// Toughness is at least the announced X.
    AtLeastX,
    /// Toughness compared against a Copy-preserving dynamic world anchor.
    CompareAnchor {
        op: super::Comparison,
        anchor: DynamicStatAnchor,
    },
}

/// Mana-value predicate on a permanent or card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManaValueFilter {
    #[default]
    Any,
    AtMost(u32),
    AtLeast(u32),
    Equal(u32),
    /// Mana value is at most the announced X (bound at cast/activation time).
    AtMostX,
    /// Mana value equals the announced X (bound at cast/activation time).
    EqualX,
    /// Mana value is at least the announced X (bound at cast/activation time).
    AtLeastX,
    /// Mana value compared against a Copy-preserving dynamic world anchor.
    CompareAnchor {
        op: super::Comparison,
        anchor: DynamicStatAnchor,
    },
    Even,
    Odd,
    /// Printed mana cost consists solely of a generic mana symbol in `min..=max`
    /// (no colored/colorless/hybrid/X symbols, and must have a mana cost; CR 202.1b).
    ExactGenericOnly {
        min: u8,
        max: u8,
    },
}

/// Combat-state predicate on a battlefield creature.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum CombatFilter {
    #[default]
    Any,
    Attacking,
    Blocking,
    AttackingOrBlocking,
    Blocked,
    Unblocked,
    /// Currently blocking the ability's source creature.
    BlockingSource,
    /// Currently blocked by the ability's source creature.
    BlockedBySource,
    /// Blocking or blocked by the ability's source creature.
    BlockingOrBlockedBySource,
    /// Currently not attacking.
    NotAttacking,
    /// Currently attacking the filter controller (not a planeswalker they control).
    AttackingController,
    /// Currently attacking the filter controller or a planeswalker they control.
    AttackingControllerOrPlaneswalker,
    /// Currently attacking an opponent of the filter controller (not a planeswalker).
    AttackingOpponent,
    /// Currently attacking an opponent of the filter controller or a planeswalker they control.
    AttackingOpponentOrPlaneswalker,
    /// Currently attacking any player (not a planeswalker).
    AttackingPlayer,
    /// Currently blocking the permanent to which the ability source is attached.
    BlockingAttachedHost,
    /// Currently blocked by the permanent to which the ability source is attached.
    BlockedByAttachedHost,
    /// Currently blocking or blocked by the permanent to which the ability source is attached.
    BlockingOrBlockedByAttachedHost,
    /// Currently blocking the triggering creature.
    BlockingTrigger,
    /// Currently blocked by the triggering creature.
    BlockedByTrigger,
    /// Currently blocking or blocked by the triggering creature.
    BlockingOrBlockedByTrigger,
    /// Currently blocking the resolving target creature.
    BlockingTarget,
    /// Currently blocked by the resolving target creature.
    BlockedByTarget,
    /// Currently blocking or blocked by the resolving target creature.
    BlockingOrBlockedByTarget,
    /// Currently attacking the trigger's related player.
    AttackingRelatedPlayer,
    /// Neither attacking nor blocking in the current combat.
    NotAttackingOrBlocking,
    /// Currently attacking a battle.
    AttackingBattle,
    /// Currently attacking the ability source's owner.
    AttackingOwner,
    /// Currently attacking an opponent or a planeswalker/battle controlled by an opponent.
    AttackingOpponentOrPermanent,
}

/// Compact 256-bit bitflags for less-frequent object predicates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectFilterFlags {
    lo: u128,
    hi: u128,
}

impl ObjectFilterFlags {
    pub const EMPTY: Self = Self { lo: 0, hi: 0 };
    pub const NON_AURA: Self = Self::lo_bit(0);
    pub const NON_SAGA: Self = Self::lo_bit(1);
    pub const WITHOUT_COUNTERS: Self = Self::lo_bit(2);
    pub const ENTERED_THIS_TURN: Self = Self::lo_bit(3);
    pub const COMMANDER_ONLY: Self = Self::lo_bit(4);
    pub const WITH_ANY_COUNTER: Self = Self::lo_bit(5);
    pub const WITH_PLUS_ONE_COUNTER: Self = Self::lo_bit(6);
    pub const MODIFIED: Self = Self::lo_bit(7);
    pub const EQUIPPED: Self = Self::lo_bit(8);
    pub const ENCHANTED: Self = Self::lo_bit(9);
    pub const DEALT_DAMAGE_THIS_TURN: Self = Self::lo_bit(10);
    pub const ATTACKED_THIS_TURN: Self = Self::lo_bit(11);
    /// Artifact, legendary, or Saga (CR 700.6).
    pub const HISTORIC: Self = Self::lo_bit(12);
    /// Face-down permanent (morph, manifest, cloak, disguise, etc.).
    pub const FACE_DOWN: Self = Self::lo_bit(13);
    /// Exiled with the ability source (imprint / linked exile / ability donor).
    pub const EXILED_WITH_SELF: Self = Self::lo_bit(14);
    /// Dealt damage by the ability source this turn.
    pub const DEALT_DAMAGE_BY_SELF_THIS_TURN: Self = Self::lo_bit(15);
    /// Put into a graveyard from the battlefield this turn.
    pub const DIED_THIS_TURN: Self = Self::lo_bit(16);
    /// Matches the color chosen as the ability source entered the battlefield.
    pub const MATCHES_SOURCE_ENTRY_COLOR: Self = Self::lo_bit(17);
    /// Non-commander object (excludes commanders).
    pub const NOT_COMMANDER: Self = Self::lo_bit(18);
    /// Matches the creature subtype chosen as the ability source entered the battlefield.
    pub const MATCHES_SOURCE_ENTRY_TYPE: Self = Self::lo_bit(19);
    /// Matches the card type chosen during resolution or on source entry.
    pub const MATCHES_CHOSEN_CARD_TYPE: Self = Self::lo_bit(20);
    /// Matches the card name chosen during resolution or on source entry.
    pub const MATCHES_CHOSEN_NAME: Self = Self::lo_bit(21);
    /// Creature that did not attack this turn.
    pub const DID_NOT_ATTACK_THIS_TURN: Self = Self::lo_bit(22);
    /// Put into a graveyard from anywhere this turn.
    pub const PUT_INTO_GY_THIS_TURN: Self = Self::lo_bit(23);
    /// Put into a graveyard from a library this turn.
    pub const PUT_INTO_GY_FROM_LIBRARY_THIS_TURN: Self = Self::lo_bit(24);
    /// Spell or permanent that was kicked (CR 702.33).
    pub const KICKED: Self = Self::lo_bit(25);
    /// Creature that is renowned (CR 702.112).
    pub const RENOWNED: Self = Self::lo_bit(26);
    /// Mount that is saddled this turn (CR 702.171).
    pub const SADDLED: Self = Self::lo_bit(27);
    /// Creature that is monstrous (CR 701.31).
    pub const MONSTROUS: Self = Self::lo_bit(28);
    /// Creature that is suspected (CR 701.58).
    pub const SUSPECTED: Self = Self::lo_bit(29);
    /// Creature that is goaded (CR 701.38).
    pub const GOADED: Self = Self::lo_bit(30);
    /// Case enchantment that is solved (CR 719.3).
    pub const SOLVED: Self = Self::lo_bit(31);
    /// Permanent that is prepared.
    pub const PREPARED: Self = Self::lo_bit(32);
    /// Permanent that was exerted this turn (CR 701.39).
    pub const EXERTED: Self = Self::lo_bit(33);
    /// Non-historic object (neither artifact, legendary, nor Saga; CR 700.6).
    pub const NON_HISTORIC: Self = Self::lo_bit(34);
    /// Permanent with at least one -1/-1 counter on it.
    pub const WITH_MINUS_ONE_COUNTER: Self = Self::lo_bit(35);
    /// Object that has an Adventure alternative face (CR 715).
    pub const HAS_ADVENTURE: Self = Self::lo_bit(36);
    /// Spell or card with `{X}` in its mana cost (CR 107.3).
    pub const HAS_X_IN_COST: Self = Self::lo_bit(37);
    /// Permanent or card with toxic (CR 702.164).
    pub const HAS_TOXIC: Self = Self::lo_bit(38);
    /// Permanent or card with no abilities (CR 113.1).
    pub const NO_ABILITIES: Self = Self::lo_bit(39);
    /// Permanent not owned by its controller (CR 108.3 / 110.2).
    pub const NOT_OWNED_BY_CONTROLLER: Self = Self::lo_bit(40);
    /// Object with an even mana value (0, 2, 4, ...).
    pub const EVEN_MANA_VALUE: Self = Self::lo_bit(41);
    /// Object with an odd mana value (1, 3, 5, ...).
    pub const ODD_MANA_VALUE: Self = Self::lo_bit(42);
    /// Land or card with at least one basic land type.
    pub const HAS_BASIC_LAND_TYPE: Self = Self::lo_bit(43);
    /// Creature whose current power equals its current toughness.
    pub const SAME_TOTAL_PT: Self = Self::lo_bit(44);
    /// Permanent or card with at least one activated ability.
    pub const HAS_ACTIVATED_ABILITY: Self = Self::lo_bit(45);
    /// Permanent or card with no activated abilities.
    pub const NO_ACTIVATED_ABILITIES: Self = Self::lo_bit(46);
    /// Shares at least one color with the ability source.
    pub const SHARES_COLOR_WITH_SOURCE: Self = Self::lo_bit(47);
    /// Shares at least one creature type with the ability source.
    pub const SHARES_CREATURE_TYPE_WITH_SOURCE: Self = Self::lo_bit(48);
    /// Shares at least one card type with the ability source.
    pub const SHARES_CARD_TYPE_WITH_SOURCE: Self = Self::lo_bit(49);
    /// Shares at least one color with the resolving spell or ability's target object.
    pub const SHARES_COLOR_WITH_TARGET: Self = Self::lo_bit(50);
    /// Shares at least one creature type with the resolving spell or ability's target object.
    pub const SHARES_CREATURE_TYPE_WITH_TARGET: Self = Self::lo_bit(51);
    /// Shares at least one card type with the resolving spell or ability's target object.
    pub const SHARES_CARD_TYPE_WITH_TARGET: Self = Self::lo_bit(52);
    /// Shares a name with the ability source (CR 201.2).
    pub const SAME_NAME_AS_SOURCE: Self = Self::lo_bit(53);
    /// Shares a name with the resolving spell or ability's target object (CR 201.2).
    pub const SAME_NAME_AS_TARGET: Self = Self::lo_bit(54);
    /// Does not share a name with the ability source.
    pub const DIFFERENT_NAME_FROM_SOURCE: Self = Self::lo_bit(55);
    /// Does not share a name with any other permanent controlled by the evaluating player.
    pub const UNIQUE_NAME_AMONG_CONTROLLED: Self = Self::lo_bit(56);
    /// Object is in `last_moved_objects` from the immediately preceding instruction.
    pub const IN_LAST_MOVED: Self = Self::lo_bit(57);
    /// Exiled card with at least one time counter on it (suspended, CR 702.62b).
    pub const SUSPENDED: Self = Self::lo_bit(58);
    /// Face-up object (not turned face down).
    pub const FACE_UP: Self = Self::lo_bit(59);
    /// Aura or Equipment currently attached to the resolving target object.
    pub const ATTACHED_TO_TARGET: Self = Self::lo_bit(60);
    /// Shares at least one color with the most recently sacrificed object (`last_action_lki`).
    pub const SHARES_COLOR_WITH_LAST_SACRIFICED: Self = Self::lo_bit(61);
    /// Creature whose toughness is strictly greater than its power.
    pub const TOUGHNESS_GREATER_THAN_POWER: Self = Self::lo_bit(62);
    /// Creature whose power is strictly greater than its toughness.
    pub const POWER_GREATER_THAN_TOUGHNESS: Self = Self::lo_bit(63);
    /// Creature that blocked this turn.
    pub const BLOCKED_THIS_TURN: Self = Self::lo_bit(64);
    /// Creature currently paired with the ability source via soulbond.
    pub const PAIRED_WITH_SELF: Self = Self::lo_bit(65);
    /// Shares at least one color with the resolving trigger's subject object.
    pub const SHARES_COLOR_WITH_TRIGGER: Self = Self::lo_bit(66);
    /// Shares at least one creature type with the resolving trigger's subject object.
    pub const SHARES_CREATURE_TYPE_WITH_TRIGGER: Self = Self::lo_bit(67);
    /// Shares at least one card type with the resolving trigger's subject object.
    pub const SHARES_CARD_TYPE_WITH_TRIGGER: Self = Self::lo_bit(68);
    /// Shares a name with the resolving trigger's subject object (CR 201.2).
    pub const SAME_NAME_AS_TRIGGER: Self = Self::lo_bit(69);
    /// Shares at least one creature type with the most recently moved object (`last_action_lki` / `last_moved_objects`).
    pub const SHARES_CREATURE_TYPE_WITH_LAST_MOVED: Self = Self::lo_bit(70);
    /// Shares at least one card type with the most recently moved object (`last_action_lki` / `last_moved_objects`).
    pub const SHARES_CARD_TYPE_WITH_LAST_MOVED: Self = Self::lo_bit(71);
    /// Shares a name with the most recently moved object (`last_action_lki` / `last_moved_objects`).
    pub const SAME_NAME_AS_LAST_MOVED: Self = Self::lo_bit(72);
    /// Aura or Equipment currently attached to the ability source.
    pub const ATTACHED_TO_SOURCE: Self = Self::lo_bit(73);
    /// Aura or Equipment currently attached to the resolving trigger's subject object.
    pub const ATTACHED_TO_TRIGGER: Self = Self::lo_bit(74);
    /// Aura or Equipment currently attached to the permanent the ability source is attached to.
    pub const ATTACHED_TO_HOST: Self = Self::lo_bit(75);
    /// Aura or Equipment currently attached to a creature.
    pub const ATTACHED_TO_CREATURE: Self = Self::lo_bit(76);
    /// Aura or Equipment currently attached to a land.
    pub const ATTACHED_TO_LAND: Self = Self::lo_bit(77);
    /// Creature with the greatest power among creatures controlled by the same player (or in the same graveyard).
    pub const GREATEST_POWER: Self = Self::lo_bit(78);
    /// Creature with the least power among creatures controlled by the same player (or in the same graveyard).
    pub const LEAST_POWER: Self = Self::lo_bit(79);
    /// Creature with the greatest toughness among creatures controlled by the same player (or in the same graveyard).
    pub const GREATEST_TOUGHNESS: Self = Self::lo_bit(80);
    /// Permanent with the greatest mana value among matching permanents controlled by the same player (or in the same graveyard).
    pub const GREATEST_MANA_VALUE: Self = Self::lo_bit(81);
    /// Permanent that has no Aura attached to it.
    pub const NOT_ENCHANTED: Self = Self::lo_bit(82);
    /// Permanent that has no Equipment attached to it.
    pub const NOT_EQUIPPED: Self = Self::lo_bit(83);
    /// Permanent that does not have the creature subtype chosen as the ability source entered or during resolution.
    pub const NOT_MATCHES_SOURCE_ENTRY_TYPE: Self = Self::lo_bit(84);
    /// Aura or Equipment currently attached to the evaluating player.
    pub const ATTACHED_TO_CONTROLLER: Self = Self::lo_bit(85);
    /// Shares a name with a card in the evaluating controller's graveyard.
    pub const SAME_NAME_AS_OWN_GRAVEYARD_CARD: Self = Self::lo_bit(86);
    /// Shares a name with a card in the candidate object's controller's (or owner's) graveyard.
    pub const SAME_NAME_AS_OBJECT_CONTROLLER_GRAVEYARD_CARD: Self = Self::lo_bit(87);
    /// Shares a name with a permanent controlled by the evaluating controller.
    pub const SAME_NAME_AS_CONTROLLED_PERMANENT: Self = Self::lo_bit(88);
    /// Shares a name with a legendary permanent controlled by the evaluating controller.
    pub const SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT: Self = Self::lo_bit(89);
    /// Shares a name with any nontoken permanent on the battlefield.
    pub const SAME_NAME_AS_ANY_NONTOKEN_PERMANENT: Self = Self::lo_bit(90);
    /// Shares a name with a card exiled with (linked to) the ability source.
    pub const SAME_NAME_AS_LINKED_EXILE: Self = Self::lo_bit(91);
    /// Shares at least one creature type with a creature controlled by the evaluating controller.
    pub const SHARES_CREATURE_TYPE_WITH_CONTROLLED_CREATURE: Self = Self::lo_bit(92);
    /// Shares at least one creature type with the permanent the ability source is attached to.
    pub const SHARES_CREATURE_TYPE_WITH_HOST: Self = Self::lo_bit(93);
    /// Shares at least one color with a legendary creature controlled by the evaluating controller.
    pub const SHARES_COLOR_WITH_CONTROLLED_LEGENDARY_CREATURE: Self = Self::lo_bit(94);
    /// Does not share any land type with a land controlled by the evaluating controller.
    pub const NO_SHARED_LAND_TYPE_WITH_CONTROLLED_LAND: Self = Self::lo_bit(95);
    /// Shares a name with another card in the same zone.
    pub const SAME_NAME_AS_OTHER_CARD_IN_SAME_ZONE: Self = Self::lo_bit(96);
    /// Card or spell has printed flashback.
    pub const HAS_FLASHBACK: Self = Self::lo_bit(97);
    /// Card or spell has a printed cycling ability.
    pub const HAS_CYCLING: Self = Self::lo_bit(98);
    /// Card or spell has printed mutate.
    pub const HAS_MUTATE: Self = Self::lo_bit(99);
    /// Card or spell has printed foretell.
    pub const HAS_FORETELL: Self = Self::lo_bit(100);
    /// Card or spell has printed suspend.
    pub const HAS_SUSPEND: Self = Self::lo_bit(101);
    /// Card or spell has printed plot.
    pub const HAS_PLOT: Self = Self::lo_bit(102);
    /// Card or spell has printed madness.
    pub const HAS_MADNESS: Self = Self::lo_bit(103);
    /// Card or spell has printed miracle.
    pub const HAS_MIRACLE: Self = Self::lo_bit(104);
    /// Card or spell has printed dash.
    pub const HAS_DASH: Self = Self::lo_bit(105);
    /// Card or spell has printed blitz.
    pub const HAS_BLITZ: Self = Self::lo_bit(106);
    /// Card or spell has printed warp.
    pub const HAS_WARP: Self = Self::lo_bit(107);
    /// Card or spell has printed evoke.
    pub const HAS_EVOKE: Self = Self::lo_bit(108);
    /// Card or spell has printed awaken.
    pub const HAS_AWAKEN: Self = Self::lo_bit(109);
    /// Card or spell has printed freerunning.
    pub const HAS_FREERUNNING: Self = Self::lo_bit(110);
    /// Card or spell has printed prowl.
    pub const HAS_PROWL: Self = Self::lo_bit(111);
    /// Card or spell has printed bestow.
    pub const HAS_BESTOW: Self = Self::lo_bit(112);
    /// Card or spell has printed harmonize.
    pub const HAS_HARMONIZE: Self = Self::lo_bit(113);
    /// Card or spell has printed escape.
    pub const HAS_ESCAPE: Self = Self::lo_bit(114);
    /// Aura card or permanent with an "enchant creature" restriction.
    pub const HAS_ENCHANT_CREATURE: Self = Self::lo_bit(115);
    /// Object that dealt damage to the evaluating controller this turn.
    pub const DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN: Self = Self::lo_bit(116);
    /// Object whose current colors include the color chosen during the current resolution (`chosen_effect_color`).
    pub const MATCHES_CHOSEN_EFFECT_COLOR: Self = Self::lo_bit(117);
    /// Aura or Equipment currently attached to the object bound in `BindingId::LOOP_OBJECT`.
    pub const ATTACHED_TO_LOOP_OBJECT: Self = Self::lo_bit(118);
    /// Object that dealt positive damage to any recipient this turn.
    pub const DEALT_DAMAGE_BY_THIS_TURN: Self = Self::lo_bit(119);
    /// Scope `GREATEST_*` / `LEAST_*` stat comparisons to objects controlled by the candidate's own controller.
    pub const GREATEST_STAT_PER_CONTROLLER: Self = Self::lo_bit(120);
    /// Scope `GREATEST_*` / `LEAST_*` stat comparisons globally across all matching objects in the zone regardless of controller.
    pub const GREATEST_STAT_GLOBAL: Self = Self::lo_bit(121);
    /// Scope `GREATEST_*` / `LEAST_*` stat comparisons across all matching objects in the zone controlled by any opponent of the evaluating controller.
    pub const GREATEST_STAT_OPPONENTS: Self = Self::lo_bit(122);
    /// Card or spell has printed offspring (CR 702.175).
    pub const HAS_OFFSPRING: Self = Self::lo_bit(123);
    /// Shares at least one card type with a card exiled with (linked to) the ability source.
    pub const SHARES_CARD_TYPE_WITH_LINKED_EXILE: Self = Self::lo_bit(124);
    /// Require an exact keyword match (e.g. plain `Hexproof` vs CR 702.11d-e `HexproofFrom(_)`).
    pub const EXACT_KEYWORD_MATCH: Self = Self::lo_bit(125);

    pub const DOUBLE_FACED: Self = Self::hi_bit(0);
    pub const FORETOLD: Self = Self::hi_bit(1);
    pub const PLOTTED: Self = Self::hi_bit(2);
    pub const WAS_TURNED_FACE_UP_THIS_TURN: Self = Self::hi_bit(3);
    pub const ATTACKING_ALONE: Self = Self::hi_bit(4);
    pub const CAST_THIS_TURN: Self = Self::hi_bit(5);
    pub const NOT_CONTROLLED_CONTINUOUSLY: Self = Self::hi_bit(6);
    pub const CONTROLLED_CONTINUOUSLY_SINCE_TURN_START: Self = Self::hi_bit(7);
    pub const WITHOUT_TAP_IN_ACTIVATION_COST: Self = Self::hi_bit(8);
    pub const WITH_TAP_ACTIVATED_ABILITY: Self = Self::hi_bit(9);
    pub const ACTIVATED_THIS_TURN: Self = Self::hi_bit(10);
    pub const ATTACKED_THIS_COMBAT: Self = Self::hi_bit(11);
    pub const DEALT_COMBAT_DAMAGE_THIS_TURN: Self = Self::hi_bit(12);
    pub const MILLED_THIS_TURN: Self = Self::hi_bit(13);
    pub const SURVEILLED_THIS_TURN: Self = Self::hi_bit(14);
    pub const TARGET_OF_SPELL: Self = Self::hi_bit(15);
    pub const ALREADY_CHOSEN: Self = Self::hi_bit(16);
    pub const NOT_ALREADY_CHOSEN: Self = Self::hi_bit(17);
    pub const HAS_MOST_VOTES: Self = Self::hi_bit(18);
    pub const USED_TO_CRAFT: Self = Self::hi_bit(19);
    pub const CONVOKED_SELF: Self = Self::hi_bit(20);
    pub const SADDLED_SELF_THIS_TURN: Self = Self::hi_bit(21);
    pub const FOUGHT_THIS_TURN: Self = Self::hi_bit(22);
    pub const BLOCKED_BY_ONLY_SELF: Self = Self::hi_bit(23);
    pub const BANDED_WITH_SELF: Self = Self::hi_bit(24);
    pub const PUT_COUNTERS_ON_THIS_TURN: Self = Self::hi_bit(25);
    pub const ENTERED_SINCE_LAST_TURN_ENDED: Self = Self::hi_bit(26);
    pub const ATTACKED_LAST_TURN: Self = Self::hi_bit(27);
    pub const TAPPED_LAND_FOR_MANA_THIS_TURN: Self = Self::hi_bit(28);
    pub const VOTED_SAME_CHOICE_AS_YOU: Self = Self::hi_bit(29);
    pub const VOTED_DIFFERENT_CHOICE_FROM_YOU: Self = Self::hi_bit(30);
    pub const COLOR_NOT_IN_COMMANDER_IDENTITY: Self = Self::hi_bit(31);
    pub const MANA_VALUE_OF_CHOSEN_QUALITY: Self = Self::hi_bit(32);
    pub const MANA_VALUE_OTHER_THAN_CHOSEN: Self = Self::hi_bit(33);
    pub const SHARES_ALL_CARD_TYPES: Self = Self::hi_bit(34);
    pub const SHARES_COLOR_WITH_MANA_SPENT: Self = Self::hi_bit(35);
    pub const SHARES_COLOR_WITH_MOST_RECENT_SPELL: Self = Self::hi_bit(36);
    pub const SHARES_COLOR_WITH_MANA_PRODUCED: Self = Self::hi_bit(37);
    pub const EXILED_BY_SOURCE_YOU_CONTROLLED: Self = Self::hi_bit(38);
    pub const WAS_BLOCKED_THIS_TURN: Self = Self::hi_bit(39);
    pub const CAME_UNDER_YOUR_CONTROL_THIS_TURN: Self = Self::hi_bit(40);
    pub const STAT_DIFFERS_FROM_BASE: Self = Self::hi_bit(41);
    pub const IS_RING_BEARER: Self = Self::hi_bit(42);
    pub const WAS_CAST: Self = Self::hi_bit(43);
    pub const NOT_IN_LAST_MOVED: Self = Self::hi_bit(44);
    pub const WAS_NOT_CAST: Self = Self::hi_bit(45);
    pub const NOT_MATCHES_CHOSEN_NAME: Self = Self::hi_bit(46);
    pub const ATTACHED_TO_CONTROLLED_CREATURE: Self = Self::hi_bit(47);
    pub const ENCHANTED_BY_CONTROLLER_AURA: Self = Self::hi_bit(48);
    pub const TRANSFORMED: Self = Self::hi_bit(49);
    pub const STICKERED: Self = Self::hi_bit(50);
    pub const LEAST_TOUGHNESS: Self = Self::hi_bit(51);
    pub const LEAST_MANA_VALUE: Self = Self::hi_bit(52);
    pub const HAS_NONBASIC_LAND_TYPE: Self = Self::hi_bit(53);
    pub const DEALT_DAMAGE_BY_SELF_THIS_GAME: Self = Self::hi_bit(54);
    pub const CREWED_SOURCE_THIS_TURN: Self = Self::hi_bit(55);
    pub const ATTACHED_TO_LAST_MOVED: Self = Self::hi_bit(56);
    pub const ATTACHED_TO_ENCHANTED_PLAYER: Self = Self::hi_bit(57);
    pub const OTHER_THAN_TARGET: Self = Self::hi_bit(58);
    pub const OTHER_THAN_CHOSEN: Self = Self::hi_bit(59);
    pub const AT_RANDOM: Self = Self::hi_bit(60);
    pub const NOT_ENTERED_THIS_TURN: Self = Self::hi_bit(61);
    pub const DEALT_DAMAGE_TO_SOURCE_THIS_TURN: Self = Self::hi_bit(62);
    pub const DEALT_DAMAGE_BY_TARGET_THIS_TURN: Self = Self::hi_bit(63);
    pub const POWER_OF_CHOSEN_PARITY: Self = Self::hi_bit(64);
    pub const DIDNT_ATTACK_EXCEPT_SUMMONING_SICK: Self = Self::hi_bit(65);
    pub const MANA_VALUE_EQUALS_CHOSEN_NUMBER: Self = Self::hi_bit(66);
    pub const IS_THE_COPY: Self = Self::hi_bit(67);
    pub const DEALT_DAMAGE_BY_ATTACHED_HOST_THIS_TURN: Self = Self::hi_bit(68);
    pub const ENTERED_OR_CAST_FROM_GRAVEYARD: Self = Self::hi_bit(69);
    pub const ENTERED_OR_CAST_FROM_EXILE: Self = Self::hi_bit(70);
    pub const ATTACHED_TO_ANY_PERMANENT: Self = Self::hi_bit(71);
    pub const HAS_LEGENDARY_EQUIPMENT_ATTACHED: Self = Self::hi_bit(72);
    pub const CAN_PRODUCE_COLORLESS_MANA: Self = Self::hi_bit(73);
    pub const CYCLED_OR_DISCARDED_THIS_TURN: Self = Self::hi_bit(74);
    pub const SAME_NAME_AS_ANOTHER_CONTROLLED: Self = Self::hi_bit(75);
    pub const DIFFERENT_NAME_FROM_EACH_CONTROLLED: Self = Self::hi_bit(76);
    pub const NO_SHARED_CREATURE_TYPE_WITH_CONTROLLED_OR_GY: Self = Self::hi_bit(77);
    pub const NOT_CHOSEN_THIS_WAY: Self = Self::hi_bit(78);
    pub const CONTROLLER_DEALT_COMBAT_DAMAGE_BY_SOURCE: Self = Self::hi_bit(79);
    pub const CAN_BE_ENCHANTED_BY_SOURCE: Self = Self::hi_bit(80);
    pub const COIN_FLIP_TAILS_THIS_WAY: Self = Self::hi_bit(81);
    pub const CAN_ENCHANT_SOURCE: Self = Self::hi_bit(82);
    pub const NOT_DECLARED_AS_ATTACKER: Self = Self::hi_bit(83);
    pub const ATTACKED_OR_BLOCKED_SINCE_LAST_UPKEEP: Self = Self::hi_bit(84);
    /// Permanent currently haunted by a card in exile (CR 702.55 / Kaya, Ghost Haunter).
    pub const IS_HAUNTED: Self = Self::hi_bit(85);
    /// Card stuck together with the source object to form a single creature (e.g. S.N.O.T.).
    pub const STUCK_TOGETHER_FORMING_SOURCE: Self = Self::hi_bit(86);
    pub const SINGLE_TARGET_SPELL: Self = Self::hi_bit(87);
    pub const ATTACKED_CONTROLLER_THIS_TURN: Self = Self::hi_bit(88);
    pub const ATTACKED_OPPONENT_THIS_TURN: Self = Self::hi_bit(89);
    pub const BLOCKED_BY_SOURCE_THIS_COMBAT: Self = Self::hi_bit(90);
    pub const BLOCKED_BY_TARGET_THIS_TURN: Self = Self::hi_bit(91);
    pub const TARGETS_CONTROLLED_PERMANENT: Self = Self::hi_bit(92);
    pub const TARGETS_SOURCE: Self = Self::hi_bit(93);
    pub const EXCLUDE_TARGET: Self = Self::hi_bit(94);
    pub const CONTROLLED_BY_ACTIVE_PLAYER: Self = Self::hi_bit(95);
    pub const NOT_PUT_INTO_GY_THIS_COMBAT: Self = Self::hi_bit(96);
    pub const ATTACKING_OWNER_OR_OWNED_PERMANENT: Self = Self::hi_bit(97);
    pub const ATTACKING_LOOP_PLAYER: Self = Self::hi_bit(98);
    pub const HAS_ACTIVATED_NON_MANA_ABILITY: Self = Self::hi_bit(99);
    pub const HAS_MANA_ABILITY: Self = Self::hi_bit(100);
    pub const SAME_NAME_AS_ANOTHER_BATTLEFIELD: Self = Self::hi_bit(101);
    pub const POWER_GREATER_THAN_BASE: Self = Self::hi_bit(102);
    pub const DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN: Self = Self::hi_bit(103);
    pub const BLOCKED_OR_BLOCKED_BY_TARGET_THIS_TURN: Self = Self::hi_bit(104);
    pub const WITHOUT_MANA_ABILITY: Self = Self::hi_bit(105);
    pub const DRAWN_THIS_TURN: Self = Self::hi_bit(106);
    pub const CAST_FROM_OUTSIDE_HAND: Self = Self::hi_bit(107);
    pub const ATTACHED_TO_CONTROLLED_PERMANENT: Self = Self::hi_bit(108);
    pub const HAS_AT_LEAST_ONE_TARGET: Self = Self::hi_bit(109);
    pub const TARGETS_COMMANDER: Self = Self::hi_bit(110);
    pub const ALL_FIVE_COLORS: Self = Self::hi_bit(111);
    pub const HAS_NO_NAME: Self = Self::hi_bit(112);
    pub const CONTROLLED_BY_CHOSEN_PLAYER: Self = Self::hi_bit(113);
    pub const COULD_BE_TARGETED_BY_TRIGGERING_SPELL: Self = Self::hi_bit(114);
    pub const CAME_UNDER_CONTROL_THIS_TURN: Self = Self::hi_bit(115);
    pub const POWER_DIFFERENT_FROM_BASE: Self = Self::hi_bit(116);
    pub const TOUGHNESS_DIFFERENT_FROM_BASE: Self = Self::hi_bit(117);
    pub const BLOCKING_ALONE: Self = Self::hi_bit(118);
    pub const HAS_LOYALTY_ABILITY: Self = Self::hi_bit(119);
    pub const HAS_ANOTHER_ACTIVATED_ABILITY: Self = Self::hi_bit(120);
    /// Battle permanent currently protected by an opponent of the evaluating controller.
    pub const PROTECTED_BY_OPPONENT: Self = Self::hi_bit(121);
    /// Spell or card with a Phyrexian mana symbol in its mana cost (CR 107.4f).
    pub const HAS_PHYREXIAN_IN_COST: Self = Self::hi_bit(122);
    /// Card in exile that was exiled via warp (CR 702.185).
    pub const WARPED: Self = Self::hi_bit(123);
    /// Creature that was eligible to attack during a declare attackers step this turn (e.g. Season of the Witch).
    pub const COULD_ATTACK_THIS_TURN: Self = Self::hi_bit(124);
    /// Permanent that could produce any type of mana (W/U/B/R/G/C) that the trigger subject could produce (CR 106.7, e.g. Mana Web).
    pub const COULD_PRODUCE_ANY_MANA_OF_TRIGGER_SUBJECT: Self = Self::hi_bit(125);
    /// Object that dealt combat damage to any player during the current combat phase.
    pub const DEALT_COMBAT_DAMAGE_TO_PLAYER_THIS_COMBAT: Self = Self::hi_bit(126);
    /// Object that dealt any damage (combat or noncombat) to any player during the current combat phase.
    pub const DEALT_DAMAGE_TO_PLAYER_THIS_COMBAT: Self = Self::hi_bit(127);

    #[must_use]
    const fn lo_bit(bit: u32) -> Self {
        Self {
            lo: 1u128 << bit,
            hi: 0,
        }
    }

    #[must_use]
    const fn hi_bit(bit: u32) -> Self {
        Self {
            lo: 0,
            hi: 1u128 << bit,
        }
    }

    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self {
            lo: self.lo & !other.lo,
            hi: self.hi & !other.hi,
        }
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            lo: self.lo | other.lo,
            hi: self.hi | other.hi,
        }
    }

    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self {
            lo: self.lo & !other.lo,
            hi: self.hi & !other.hi,
        }
    }

    #[must_use]
    pub const fn contains(self, flag: Self) -> bool {
        (self.lo & flag.lo) == flag.lo && (self.hi & flag.hi) == flag.hi
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.lo == 0 && self.hi == 0
    }
}

/// Orthogonal tag covering non-static and parameterized keywords for filter queries and ability removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeywordTag {
    Riot,
    ReadAhead,
    Harmonize,
    Undaunted,
    Flashback,
    Cascade,
    Affinity,
    DoubleTeam,
    Intensity,
    Dredge,
    Exalted,
    Persist,
    Undying,
    Prowess,
    LivingWeapon,
    Myriad,
    Melee,
    Flanking,
    Annihilator,
    Toxic,
    Poisonous,
    Ward,
    Exploit,
    Encore,
    Unearth,
    Ninjutsu,
    Cycling,
    Suspend,
    Convoke,
    Delve,
    Improvise,
    Rebound,
    Storm,
    Escape,
    Blitz,
    Dash,
    Prowl,
    Freerunning,
    Conspire,
    Demonstrate,
    Casualty,
    Kicker,
    Emerge,
    Warp,
    Extort,
    Evolve,
    Mentor,
    Enlist,
    Outlast,
    Modular,
    Vanishing,
    Tribute,
    Unleash,
    Crew,
    Saddle,
    Equip,
    Morph,
    Disguise,
    Foretell,
    Plot,
    Craft,
    Banding,
    Haunt,
    Cleave,
    Mutate,
    Buyback,
    Madness,
    Bestow,
    Channel,
    Bloodrush,
    Transmute,
    CumulativeUpkeep,
    Echo,
    Compleated,
    Disturb,
    Fading,
    LevelUp,
    Eternalize,
    Embalm,
    Soulbond,
    Dethrone,
    Sunburst,
    Bloodthirst,
    Rampage,
    Storied,
    Teamwork,
    Augment,
    Ingest,
    BestInShow,
}

/// Orthogonal relational comparison between a candidate object and an object bound in [`crate::toolbox::ExecEnv`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectRelation {
    /// Shares at least one color with any bound reference object.
    SharesColor,
    /// Shares at least one card type with any bound reference object.
    SharesCardType,
    /// Shares at least one creature subtype with any bound reference object.
    SharesCreatureType,
    /// Has the exact same name as any bound reference object.
    SameName,
    /// Does not share a name with any bound reference object.
    DifferentName,
    /// Has the same controller as any bound reference object.
    SameController,
    /// Is not the same object ID as any bound reference object.
    NotSameObject,
    /// Is currently attached to any bound reference object.
    AttachedTo,
    /// Candidate's power satisfies `Comparison` against any bound reference object's power.
    PowerCompare(super::Comparison),
    /// Candidate's toughness satisfies `Comparison` against any bound reference object's toughness.
    ToughnessCompare(super::Comparison),
    /// Candidate's mana value satisfies `Comparison` against any bound reference object's mana value.
    ManaValueCompare(super::Comparison),
}

/// Relational predicate comparing a candidate object against objects stored at `binding`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BoundObjectRelation {
    pub binding: crate::toolbox::BindingId,
    pub relation: ObjectRelation,
}

/// Which numeric characteristic of a candidate or reference object is compared in [`DynamicStatBound`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FilterStatKind {
    Power,
    Toughness,
    ManaValue,
    TotalPowerAndToughness,
    /// Number of cards in the candidate object's controller's graveyard.
    ObjectControllerGraveyardSize,
    /// Number of lands the candidate object's controller controls.
    ObjectControllerLandCount,
    /// Number of distinct creatures of `CreatureTypeId` that dealt combat damage to the candidate object's controller this turn (e.g. Admiral Beckett Brass).
    ObjectControllerCombatDamageSourcesOfSubtype(CreatureTypeId),
    /// Constant integer left-hand side (for example, `1 <= CandidateColorManaSymbols(Blue)`).
    Const(u8),
    /// Number of distinct colors of the object (CR 105.2; 0 for colorless, 1..=5 for colored).
    ColorCount,
    /// `1` if the object's copiable definition is a modal spell (CR 700.2), else `0`.
    IsModal,
    /// Loyalty of a planeswalker permanent (current loyalty counters on battlefield, CR 306.5b)
    /// or printed starting loyalty of a spell/card in any other zone (CR 209.2). `None` if the
    /// object has no loyalty.
    Loyalty,
}

/// Compositional, `Copy`-preserving right-hand-side value for [`DynamicStatBound`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DynamicBoundValue {
    /// Constant integer threshold (for example, `ObjectControllerGraveyardSize >= 8`).
    Const(i16),
    /// Controller's devotion to `colors`.
    Devotion(ColorMask),
    /// Number of basic land types among lands controlled by the resolving controller (Domain).
    ControllerDomain,
    /// Number of cards in the candidate object's controller's hand (e.g. Noetic Scales).
    ObjectControllerHandSize,
    /// Number of counters of `kind` on the candidate object itself (e.g. Corrosion).
    CandidateCounters(crate::effects::CounterKind),
    /// Total life lost by opponents of the resolving controller this turn (e.g. Abaddon).
    OpponentsLifeLostThisTurn,
    /// Numeric stat of the permanent to which the ability source is attached (e.g. Ironclaw Curse).
    AttachedHostStat(FilterStatKind),
    /// Permanents controlled by the resolving controller matching either creature subtype.
    ControllerSubtypeUnionCount(CreatureTypeId, Option<CreatureTypeId>),
    /// Numeric stat of the most recently moved/exiled/sacrificed object plus a constant offset.
    LastMovedStatOffset { stat: FilterStatKind, offset: i8 },
    /// Numeric stat of the triggering object (e.g. Wild Pair total P+T).
    TriggerSubjectStat(FilterStatKind),
    /// Number of colored mana symbols matching `colors` in the candidate object's mana cost.
    CandidateColorManaSymbols(ColorMask),
    /// Number of coin flips won during the most recent `Instruction::FlipCoins` in this resolution.
    CoinFlipsWon,
    /// Number of coin flips lost during the most recent `Instruction::FlipCoins` in this resolution.
    CoinFlipsLost,
    /// Highest number noted during the draft by the controller for cards with the source's name (Custodi Peacekeeper).
    SourceDraftNotedMaxNumber,
    /// Number chosen for the source permanent (entry choice when `None`, or bound in `ExecEnv`
    /// when `Some(slot)`). Fails closed (`None`) if unset.
    EntryChosenNumber(Option<crate::toolbox::BindingId>),
    /// Number of cards with `CardType` in the candidate object's controller's graveyard (e.g. Neural Network).
    ObjectControllerGraveyardTypeCount(CardType),
}

/// Combined exact-name or draft/agenda/physical-flip slot on [`ObjectClause`].
/// Stored as a single flat enum so `Option<ExactNameOrDraft>` has the exact same
/// size (66 bytes) as `Option<ExactNameKey>` — adding zero bytes to `ObjectClause`
/// and `ObjectFilter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExactNameOrDraft {
    /// Require the object to have this exact English card name.
    Exact(ExactNameKey),
    /// Object's name was noted during the draft for cards named `key`.
    DraftNotedCardName(ExactNameKey),
    /// Object has a creature type noted during the draft for cards named `key`.
    DraftNotedCreatureType(ExactNameKey),
    /// Object is one or more of the colors chosen during the draft for cards named `key`.
    DraftColors(ExactNameKey),
    /// Object was exiled before the game with cards named `key`.
    DraftExiledWithCardsNamed(ExactNameKey),
    /// Double Agenda: object has one of the two card names chosen for the source conspiracy.
    SourceDoubleAgendaAnyName,
    /// Double Agenda: object has the other card name chosen for the source conspiracy.
    SourceDoubleAgendaOtherName,
    /// Physical dexterity flip: object was touched by the ability source's most recent physical flip.
    TouchedBySourceFlip,
    /// Object's card type is currently unmarked on the source's checklist (`Bucket List`).
    OfTypeShowingOnSource,
    /// Object's mana cost, text box, power, or toughness contains the numeral indicated by the
    /// source's doom counter track (`Baron Von Count`).
    IndicatedNumeralInCharacteristics,
    /// Spell matches the deck-construction choice selected for `slot` (`Convention Maro`).
    MatchesDeckChoiceSlot(u8),
    /// Creature is assigned to any Space Sculptor sector (`Space Beleren`).
    InEachSector,
    /// Creature is assigned to the chosen Space Sculptor sector (`Space Beleren`).
    InChosenSector(Option<crate::toolbox::BindingId>),
    /// Creature is hosted at the source Realm (`Immersturm Battlefield`).
    IsHostedBySource,
    /// Creature is adjacent (left or right) to the source in positioning order (`Defender of the Queue`).
    AdjacentToSource,
}

impl ExactNameOrDraft {
    #[must_use]
    pub const fn as_exact_name(self) -> Option<ExactNameKey> {
        match self {
            Self::Exact(k) => Some(k),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_draft_or_agenda(self) -> Option<DraftOrAgendaFilter> {
        match self {
            Self::Exact(_) => None,
            Self::DraftNotedCardName(k) => Some(DraftOrAgendaFilter::NotedCardName(k)),
            Self::DraftNotedCreatureType(k) => Some(DraftOrAgendaFilter::NotedCreatureType(k)),
            Self::DraftColors(k) => Some(DraftOrAgendaFilter::DraftColors(k)),
            Self::DraftExiledWithCardsNamed(k) => {
                Some(DraftOrAgendaFilter::ExiledWithCardsNamed(k))
            }
            Self::SourceDoubleAgendaAnyName => Some(DraftOrAgendaFilter::SourceDoubleAgendaAnyName),
            Self::SourceDoubleAgendaOtherName => {
                Some(DraftOrAgendaFilter::SourceDoubleAgendaOtherName)
            }
            Self::TouchedBySourceFlip => Some(DraftOrAgendaFilter::TouchedBySourceFlip),
            Self::OfTypeShowingOnSource => Some(DraftOrAgendaFilter::OfTypeShowingOnSource),
            Self::IndicatedNumeralInCharacteristics => {
                Some(DraftOrAgendaFilter::IndicatedNumeralInCharacteristics)
            }
            Self::MatchesDeckChoiceSlot(slot) => {
                Some(DraftOrAgendaFilter::MatchesDeckChoiceSlot(slot))
            }
            Self::InEachSector => Some(DraftOrAgendaFilter::InEachSector),
            Self::InChosenSector(slot) => Some(DraftOrAgendaFilter::InChosenSector(slot)),
            Self::IsHostedBySource => Some(DraftOrAgendaFilter::IsHostedBySource),
            Self::AdjacentToSource => Some(DraftOrAgendaFilter::AdjacentToSource),
        }
    }

    #[must_use]
    pub const fn from_draft_or_agenda(filter: DraftOrAgendaFilter) -> Self {
        match filter {
            DraftOrAgendaFilter::NotedCardName(k) => Self::DraftNotedCardName(k),
            DraftOrAgendaFilter::NotedCreatureType(k) => Self::DraftNotedCreatureType(k),
            DraftOrAgendaFilter::DraftColors(k) => Self::DraftColors(k),
            DraftOrAgendaFilter::ExiledWithCardsNamed(k) => Self::DraftExiledWithCardsNamed(k),
            DraftOrAgendaFilter::SourceDoubleAgendaAnyName => Self::SourceDoubleAgendaAnyName,
            DraftOrAgendaFilter::SourceDoubleAgendaOtherName => Self::SourceDoubleAgendaOtherName,
            DraftOrAgendaFilter::TouchedBySourceFlip => Self::TouchedBySourceFlip,
            DraftOrAgendaFilter::OfTypeShowingOnSource => Self::OfTypeShowingOnSource,
            DraftOrAgendaFilter::IndicatedNumeralInCharacteristics => {
                Self::IndicatedNumeralInCharacteristics
            }
            DraftOrAgendaFilter::MatchesDeckChoiceSlot(slot) => Self::MatchesDeckChoiceSlot(slot),
            DraftOrAgendaFilter::InEachSector => Self::InEachSector,
            DraftOrAgendaFilter::InChosenSector(slot) => Self::InChosenSector(slot),
            DraftOrAgendaFilter::IsHostedBySource => Self::IsHostedBySource,
            DraftOrAgendaFilter::AdjacentToSource => Self::AdjacentToSource,
        }
    }
}

/// Draft-note, Double Agenda, or physical-flip filter predicate on [`ObjectClause`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DraftOrAgendaFilter {
    /// Object's name was noted during the draft for cards named `key`.
    NotedCardName(ExactNameKey),
    /// Object has a creature type noted during the draft for cards named `key`.
    NotedCreatureType(ExactNameKey),
    /// Object is one or more of the colors chosen during the draft for cards named `key`.
    DraftColors(ExactNameKey),
    /// Object was exiled before the game with cards named `key`.
    ExiledWithCardsNamed(ExactNameKey),
    /// Double Agenda: object has one of the two card names chosen for the source conspiracy.
    SourceDoubleAgendaAnyName,
    /// Double Agenda: object has the other card name chosen for the source conspiracy (excluding the triggering spell's name).
    SourceDoubleAgendaOtherName,
    /// Physical dexterity flip: object was touched by the ability source's most recent physical flip.
    TouchedBySourceFlip,
    /// Object's card type is currently unmarked on the source's checklist (`Bucket List`).
    OfTypeShowingOnSource,
    /// Object's mana cost, text box, power, or toughness contains the numeral indicated by the
    /// source's doom counter track (`Baron Von Count`).
    IndicatedNumeralInCharacteristics,
    /// Spell matches the deck-construction choice selected for `slot` (`Convention Maro`).
    MatchesDeckChoiceSlot(u8),
    /// Creature is assigned to any Space Sculptor sector (`Space Beleren`).
    InEachSector,
    /// Creature is assigned to the chosen Space Sculptor sector (`Space Beleren`).
    InChosenSector(Option<crate::toolbox::BindingId>),
    /// Creature is hosted at the source Realm (`Immersturm Battlefield`).
    IsHostedBySource,
    /// Creature is adjacent (left or right) to the source in positioning order (`Defender of the Queue`).
    AdjacentToSource,
}

impl DynamicBoundValue {
    pub(crate) fn rewrite(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        if let Self::ControllerSubtypeUnionCount(first, second) = self {
            if *first == from {
                *first = to;
            }
            if let Some(sec) = second
                && *sec == from
            {
                *sec = to;
            }
        }
    }

    pub(crate) fn validate_vocabulary(
        self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if let Self::ControllerSubtypeUnionCount(first, second) = self {
            if vocabulary.label(first).is_none() {
                return Err(DefinitionError::ForeignCreatureType);
            }
            if let Some(sec) = second
                && vocabulary.label(sec).is_none()
            {
                return Err(DefinitionError::ForeignCreatureType);
            }
        }
        Ok(())
    }
}

/// Compositional dynamic stat bound on an [`ObjectClause`], keeping new dynamic comparisons
/// out of the capped [`DynamicStatAnchor`] enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DynamicStatBound {
    pub stat: FilterStatKind,
    pub op: super::Comparison,
    pub value: DynamicBoundValue,
}

/// Shared characteristic tested by [`ObjectRelationPredicate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SharedObjectProperty {
    Color,
    CardType,
    PermanentType,
    CreatureType,
    LandType,
    Name,
    ManaValue,
    Controller,
    /// Candidate is an Aura whose enchant restriction permits attaching to the reference permanent.
    CanEnchant,
    /// Candidate permanent can be legally enchanted by the reference Aura.
    CanBeEnchantedBy,
    /// Candidate is attacking the same player, planeswalker, or battle as the reference creature.
    AttackedTarget,
    /// Candidate permanent has the reference permanent attached to it.
    AttachedBy,
    /// Candidate permanent was put onto the battlefield by an ability of the reference permanent (CR 607.2).
    PutOntoBattlefieldWith,
    /// Candidate attacking creature became blocked by only the reference creature this combat.
    SoleBlockerThisCombat,
    /// Candidate has the exact same set of colors as the reference object (neither is a color the other isn't).
    ExactColorSet,
    /// Candidate permanent is soulbond-paired with the reference permanent (CR 702.95).
    PairedWith,
    /// Candidate shares a printed artist credit (case-insensitive) with the reference object (`Artful Looter`).
    Artist,
}

/// Reference object(s) against which [`ObjectRelationPredicate`] compares a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelationReference {
    /// The resolving spell or ability's source object.
    Source,
    /// The triggering event's subject object.
    TriggerSubject,
    /// The resolving spell or ability's targeted object.
    Target,
    /// The permanent to which the ability source is attached.
    AttachedHost,
    /// The most recently moved, exiled, discarded, sacrificed, or chosen object(s).
    LastMoved,
    /// Object(s) bound in `ExecEnv` at `BindingId`.
    Bound(crate::toolbox::BindingId),
    /// Any other permanent currently on the battlefield (e.g. Eye of Singularity).
    AnotherBattlefieldPermanent,
    /// Any other permanent controlled by the same controller on the battlefield.
    AnotherSameControllerPermanent,
    /// Top card of the resolving controller's library (e.g. Crown of Convergence).
    ControllerTopLibraryCard,
    /// Top card of any player's library (e.g. Skybreen).
    AnyTopLibraryCard,
    /// Another object (`oid != id`) in the most recently moved/revealed/exiled set.
    AnotherInLastMoved,
    /// Another object (`oid != id`) in the `ExecEnv` object set bound at `BindingId`.
    AnotherInBound(crate::toolbox::BindingId),
    /// Any spell cast by any player during the current turn (e.g. Twinning Glass).
    SpellCastThisTurn,
    /// Any card currently exiled with the ability source (e.g. Cemetery Illuminator).
    ExiledWithSource,
    /// Creatures that were tapped to pay the convoke cost of the resolving spell (e.g. Everything Comes to Dust).
    ConvokedSource,
    /// Cards that were spliced onto the resolving spell's targeted spell (CR 702.47, e.g. Minamo's Meddling).
    SplicedOntoTargetSpell,
    /// Any permanent on the battlefield matching optional card type and controller relation
    /// (e.g. "a creature you control" for Invoke Prejudice).
    BattlefieldMatching {
        card_type: Option<CardType>,
        controller: ControllerFilter,
        exclude_self: bool,
    },
    /// Any card in a graveyard matching optional card type and graveyard owner relation
    /// (e.g. "a card in your graveyard").
    GraveyardMatching {
        card_type: Option<CardType>,
        owner: ControllerFilter,
    },
}

/// Compositional relational predicate on an [`ObjectClause`], generalizing property-sharing
/// checks without allocating new [`ObjectFilterFlags`] bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectRelationPredicate {
    pub property: SharedObjectProperty,
    pub reference: RelationReference,
    /// When true, requires the candidate NOT to share `property` with `reference`.
    pub negated: bool,
    /// When true, requires sharing with every object in `reference`; otherwise any object.
    pub match_all: bool,
}

/// Compositional requirement on the targets of a stack spell or ability (e.g. "targets a
/// permanent or player", "targets you or a permanent you control", "targets a creature you
/// control with power 7 or greater"), avoiding one-off [`ObjectFilterFlags`] bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SpellTargetRequirement {
    /// When `Some`, targeting a player matching this controller relation satisfies the check.
    pub player: Option<ControllerFilter>,
    /// When true, targeting any battlefield permanent matching `object_controller` and
    /// `min_power` satisfies the check.
    pub any_permanent: bool,
    /// When non-empty, targeting a battlefield permanent with any of these card types (and
    /// matching `object_controller` and `min_power`) satisfies the check.
    pub object_types: CardTypeMask,
    /// Required controller relation for a matching target permanent.
    pub object_controller: ControllerFilter,
    /// Optional minimum power for a matching target permanent.
    pub min_power: Option<i16>,
}

/// Compact 16-byte ASCII-case-insensitive 128-bit fingerprint of an exact English card name,
/// used inside nested `ObjectClause` predicates to avoid bloating `ObjectFilter` stack frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExactNameFingerprint(std::num::NonZeroU128);

impl ExactNameFingerprint {
    const FNV_OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const FNV_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

    #[must_use]
    const fn hash_ascii_lower(raw: &[u8]) -> std::num::NonZeroU128 {
        let mut h = Self::FNV_OFFSET_BASIS;
        let mut i = 0;
        while i < raw.len() {
            let b = raw[i].to_ascii_lowercase();
            h ^= b as u128;
            h = h.wrapping_mul(Self::FNV_PRIME);
            i += 1;
        }
        match std::num::NonZeroU128::new(h) {
            Some(nz) => nz,
            None => std::num::NonZeroU128::MIN,
        }
    }

    /// Validate and fingerprint an exact English card name label.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let raw = name.as_bytes();
        if raw.is_empty() || raw.len() > MAX_EXACT_NAME_BYTES {
            return None;
        }
        if spellwake_contracts::names::EnglishCardName::new(name.to_owned()).is_err() {
            return None;
        }
        Some(Self(Self::hash_ascii_lower(raw)))
    }

    /// Match against `names` and `name_rules` (ASCII case-insensitively).
    #[must_use]
    pub fn matches_with_rules(
        self,
        names: &spellwake_contracts::names::ObjectNames,
        name_rules: &spellwake_contracts::names::NameRules,
    ) -> bool {
        if names
            .iter()
            .any(|held| Self::hash_ascii_lower(held.as_str().as_bytes()) == self.0)
        {
            return true;
        }
        name_rules.groups().iter().any(|group| {
            group
                .iter()
                .any(|n| Self::hash_ascii_lower(n.as_str().as_bytes()) == self.0)
                && group
                    .iter()
                    .any(|n| names.iter().any(|held| held.as_str() == n.as_str()))
        })
    }
}

/// Compositional predicate forbidding (when `negated == true`) or requiring the candidate object
/// to currently be targeted by a stack spell or ability matching this specification (e.g. Goblin Artisans).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct StackTargetedByFilter {
    /// When `true`, the candidate must NOT be targeted by any matching stack entry.
    pub negated: bool,
    /// When `true`, only stack abilities match; when `false`, spells or abilities match.
    pub ability_only: bool,
    /// Required card types on the stack entry's source object (empty = any).
    pub source_any_types: CardTypeMask,
    /// Required relation of the stack entry's source object to the evaluating ability source.
    pub source_relation: SourceRelation,
    /// Optional exact English card name fingerprint required on the stack entry's source object.
    pub source_exact_name: Option<ExactNameFingerprint>,
}

/// Direction of an [`AttachedHostFilter`] predicate on an [`ObjectClause`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttachmentDirection {
    /// The candidate permanent is attached to a battlefield permanent matching the filter.
    #[default]
    AttachedToHost,
    /// A battlefield permanent matching the filter is attached to the candidate permanent.
    HasAttached,
}

/// Compositional predicate on the battlefield permanent an Aura, Equipment, or Fortification
/// is attached to (or an attachment attached to the candidate permanent) (CR 301.5 / 303.4 / 701.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct AttachedHostFilter {
    pub direction: AttachmentDirection,
    pub any_types: CardTypeMask,
    pub required_types: CardTypeMask,
    pub forbidden_types: CardTypeMask,
    pub required_supertypes: SupertypeMask,
    pub forbidden_supertypes: SupertypeMask,
    pub subtype: Option<SingleSubtype>,
    pub controller: ControllerFilter,
    pub owner: ControllerFilter,
    pub combat: CombatFilter,
    pub tapped: Option<bool>,
    pub token: Option<bool>,
    pub color: ObjectColorFilter,
}

impl AttachedHostFilter {
    /// Convert this host filter into a standalone [`ObjectClause`] with no nested attachment filter.
    #[must_use]
    pub const fn to_clause(self) -> ObjectClause {
        let mut clause = ObjectClause::any();
        clause.any_types = self.any_types;
        clause.required_types = self.required_types;
        clause.forbidden_types = self.forbidden_types;
        clause.required_supertypes = self.required_supertypes;
        clause.forbidden_supertypes = self.forbidden_supertypes;
        clause.subtypes = match self.subtype {
            None => SubtypeFilter::Any,
            Some(SingleSubtype::Creature(ct)) => SubtypeFilter::Has(ct),
            Some(SingleSubtype::Land(lt)) => SubtypeFilter::Land(lt),
            Some(SingleSubtype::Artifact(at)) => SubtypeFilter::Artifact(at),
            Some(SingleSubtype::Enchantment(et)) => SubtypeFilter::Enchantment(et),
            Some(SingleSubtype::Planeswalker(pw)) => SubtypeFilter::Planeswalker(pw),
            Some(SingleSubtype::Spell(sp)) => SubtypeFilter::Spell(sp),
            Some(SingleSubtype::Aura) => SubtypeFilter::Aura,
        };
        clause.controller = self.controller;
        clause.owner = self.owner;
        clause.combat = self.combat;
        clause.tapped = self.tapped;
        clause.token = self.token;
        clause.color = self.color;
        clause
    }

    /// Extract an [`AttachedHostFilter`] with [`AttachmentDirection::AttachedToHost`] from a plain
    /// [`ObjectClause`], returning `None` if the clause uses predicates outside the host-filter
    /// subset so callers fail closed.
    #[must_use]
    pub fn from_clause(clause: ObjectClause) -> Option<Self> {
        Self::from_clause_with_direction(clause, AttachmentDirection::AttachedToHost)
    }

    /// Extract an [`AttachedHostFilter`] with [`AttachmentDirection::HasAttached`] from a plain
    /// [`ObjectClause`], returning `None` if the clause uses predicates outside the subset.
    #[must_use]
    pub fn from_attachment_clause(clause: ObjectClause) -> Option<Self> {
        Self::from_clause_with_direction(clause, AttachmentDirection::HasAttached)
    }

    fn from_clause_with_direction(
        clause: ObjectClause,
        direction: AttachmentDirection,
    ) -> Option<Self> {
        let subtype = match clause.subtypes {
            SubtypeFilter::Any => None,
            SubtypeFilter::Has(ct) => Some(SingleSubtype::Creature(ct)),
            SubtypeFilter::Land(lt) => Some(SingleSubtype::Land(lt)),
            SubtypeFilter::Artifact(at) => Some(SingleSubtype::Artifact(at)),
            SubtypeFilter::Enchantment(et) => Some(SingleSubtype::Enchantment(et)),
            SubtypeFilter::Planeswalker(pw) => Some(SingleSubtype::Planeswalker(pw)),
            SubtypeFilter::Spell(sp) => Some(SingleSubtype::Spell(sp)),
            SubtypeFilter::Aura => Some(SingleSubtype::Aura),
            SubtypeFilter::AnyOfList(list) | SubtypeFilter::AllOfList(list) => {
                match list.as_slice() {
                    [only] => Some(*only),
                    _ => return None,
                }
            }
            _ => return None,
        };
        let mut normalized = clause;
        normalized.subtypes = match subtype {
            None => SubtypeFilter::Any,
            Some(SingleSubtype::Creature(ct)) => SubtypeFilter::Has(ct),
            Some(SingleSubtype::Land(lt)) => SubtypeFilter::Land(lt),
            Some(SingleSubtype::Artifact(at)) => SubtypeFilter::Artifact(at),
            Some(SingleSubtype::Enchantment(et)) => SubtypeFilter::Enchantment(et),
            Some(SingleSubtype::Planeswalker(pw)) => SubtypeFilter::Planeswalker(pw),
            Some(SingleSubtype::Spell(sp)) => SubtypeFilter::Spell(sp),
            Some(SingleSubtype::Aura) => SubtypeFilter::Aura,
        };
        let candidate = Self {
            direction,
            any_types: clause.any_types,
            required_types: clause.required_types,
            forbidden_types: clause.forbidden_types,
            required_supertypes: clause.required_supertypes,
            forbidden_supertypes: clause.forbidden_supertypes,
            subtype,
            controller: clause.controller,
            owner: clause.owner,
            combat: clause.combat,
            tapped: clause.tapped,
            token: clause.token,
            color: clause.color,
        };
        if candidate.to_clause() == normalized {
            Some(candidate)
        } else {
            None
        }
    }
}

/// Parameterized turn-history predicate on an [`ObjectClause`], keeping one-off turn checks
/// out of the fixed 256-bit [`ObjectFilterFlags`] mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectTurnHistory {
    /// Counters were put on this object this turn (`times_counters_put_on_object_this_turn == 1`
    /// when `exact_once`, else `>= 1`; additionally requires `kind` count `>= 1` when `Some`,
    /// and placed by the resolving controller when `by_controller` is true).
    CountersPutThisTurn {
        kind: Option<crate::effects::CounterKind>,
        exact_once: bool,
        by_controller: bool,
    },
    /// Object was tapped this turn (`times_tapped_this_turn == 1` when `exact_once`, else `>= 1`).
    TappedThisTurn { exact_once: bool },
    /// Object was regenerated at least once this turn.
    RegeneratedThisTurn,
    /// Object was dealt damage this turn by a source matching `(card_types, subtype, controlled_by_you, combat_filter)`.
    /// `combat_filter == Some(true)` requires combat damage; `Some(false)` requires noncombat damage; `None` accepts any.
    DealtDamageBy {
        card_types: CardTypeMask,
        subtype: Option<CreatureTypeId>,
        controlled_by_you: bool,
        combat_filter: Option<bool>,
    },
    /// Object blocked or was blocked this turn by a creature matching `(required_supertypes, subtype)`.
    BlockedOrBlockedByThisTurn {
        required_supertypes: SupertypeMask,
        subtype: Option<CreatureTypeId>,
    },
    /// Creature attacked during its current controller's most recent completed turn (e.g. Halls of Mist).
    AttackedDuringControllersLastTurn,
    /// Creature blocked or was blocked by the resolving spell/ability's target creature this turn.
    BlockedOrBlockedByTargetThisTurn,
    /// Creature crewed the ability's source Vehicle this turn (e.g. Golden Argosy).
    CrewedSourceThisTurn,
    /// Creature is currently attacking a player with the most life or tied for most life (e.g. Scourge of the Throne).
    AttackingMostLifePlayer,
    /// Creature is currently attacking an opponent with the most life or tied for most life among opponents.
    AttackingOpponentWithMostLife,
    /// Creature was tapped this turn to pay for the ability source's activated abilities (e.g. Vodalian War Machine).
    TappedForSourceAbilitiesThisTurn,
    /// Creature attacked a battle this turn (e.g. War Historian, War-Trained Slasher, Thrashing Frontliner).
    AttackedBattleThisTurn,
    /// Spell (or permanent cast as a spell) was the `ordinal`-th spell matching `(card_types, subtype)`
    /// cast by its controller this turn (1-based; e.g. Codespell Cleric, Alania, Vengevine).
    NthSpellCastThisTurn {
        ordinal: u8,
        card_types: CardTypeMask,
        subtype: Option<CreatureTypeId>,
    },
    /// Permanent was on the battlefield and untapped at the beginning of the current turn (e.g. Rasputin Dreamweaver).
    StartedTurnUntapped,
    /// Creature enlisted another creature during the current turn/combat (e.g. Aradesh, the Founder).
    EnlistedThisTurn,
    /// Creature was forced to attack (goaded or must-attack) during the current turn/combat (e.g. Firkraag).
    HadToAttackThisTurn,
    /// Creature attacked the current loop player directly this turn (CR 508.5; e.g. Angel of Destiny).
    AttackedLoopPlayer,
    /// Object dealt damage (or combat damage when `combat_only` is true) to any player this turn.
    DealtDamageToPlayerThisTurn { combat_only: bool },
}

/// Sticker kind filter predicate on an [`ObjectClause`] (Unfinity sticker kinds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StickerKindFilter {
    Any,
    Name,
    Art,
    Ability,
    PowerToughness,
}

impl StickerKindFilter {
    /// Returns `true` when a placed sticker of `placed` satisfies this filter (CR 123).
    #[must_use]
    pub const fn matches(self, placed: crate::toolbox::StickerKind) -> bool {
        match self {
            Self::Any => true,
            Self::Name => matches!(placed, crate::toolbox::StickerKind::Name),
            Self::Art => matches!(placed, crate::toolbox::StickerKind::Art),
            Self::Ability => matches!(placed, crate::toolbox::StickerKind::Ability),
            Self::PowerToughness => matches!(placed, crate::toolbox::StickerKind::PowerToughness),
        }
    }
}

/// Graveyard-position predicate (CR 404.2) on an [`ObjectClause`], checking cards above
/// the candidate card in its owner's graveyard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GraveyardPositionFilter {
    /// Required card types on matching cards above this card (`CardTypeMask::EMPTY` matches any card).
    pub card_types: CardTypeMask,
    /// Minimum number of matching cards above this card when `directly_above` is false.
    pub min_count: u8,
    /// When true, tests only the single card immediately above this card in graveyard order.
    pub directly_above: bool,
}

/// Pure, zero-allocation English card-name analysis helpers shared across value expressions,
/// object filters, and conditions.
#[must_use]
pub fn count_words_in_names(names: &spellwake_contracts::names::ObjectNames) -> usize {
    names
        .iter()
        .map(|n| n.as_str().split_whitespace().count())
        .sum()
}

/// Extract normalized lowercase complete words from `names` (whitespace-delimited tokens with
/// leading/trailing non-alphanumeric punctuation trimmed, preserving internal apostrophes/hyphens
/// so `"Urza's Hot Tub"` shares `"urza's"` with `"Urza's Mine"` but not `"urza"` with `"Urza"`).
fn complete_words_in_names(names: &spellwake_contracts::names::ObjectNames) -> Vec<String> {
    let mut words = Vec::new();
    for name in names.iter() {
        for raw in name.as_str().split_whitespace() {
            let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric());
            if !trimmed.is_empty() {
                words.push(trimmed.to_ascii_lowercase());
            }
        }
    }
    words
}

/// True if `a` and `b` share at least one complete word in their names (case-insensitive).
#[must_use]
pub fn names_share_complete_word(
    a: &spellwake_contracts::names::ObjectNames,
    b: &spellwake_contracts::names::ObjectNames,
) -> bool {
    let words_a = complete_words_in_names(a);
    if words_a.is_empty() {
        return false;
    }
    let words_b = complete_words_in_names(b);
    words_a.iter().any(|wa| words_b.contains(wa))
}

/// Count distinct vowels (`A, E, I, O, U, Y`, ASCII case-insensitive) across `names`.
#[must_use]
pub fn count_unique_vowels_in_names(names: &spellwake_contracts::names::ObjectNames) -> usize {
    let mut mask = 0u8;
    for name in names.iter() {
        for b in name.as_str().bytes() {
            match b.to_ascii_lowercase() {
                b'a' => mask |= 1 << 0,
                b'e' => mask |= 1 << 1,
                b'i' => mask |= 1 << 2,
                b'o' => mask |= 1 << 3,
                b'u' => mask |= 1 << 4,
                b'y' => mask |= 1 << 5,
                _ => {}
            }
        }
    }
    usize::try_from(mask.count_ones()).unwrap_or(0)
}

/// Count ASCII alphabetic letters (`A..=Z` / `a..=z`) across `names` (punctuation/spaces excluded).
#[must_use]
pub fn count_ascii_letters_in_names(names: &spellwake_contracts::names::ObjectNames) -> usize {
    names
        .iter()
        .map(|n| n.as_str().bytes().filter(u8::is_ascii_alphabetic).count())
        .sum()
}

/// Decode a `1..=26` chosen-letter integer into lowercase ASCII `'a'..='z'`.
#[must_use]
pub const fn decode_chosen_letter(value: usize) -> Option<u8> {
    if value >= 1 && value <= 26 {
        Some(b'a' + (value as u8 - 1))
    } else {
        None
    }
}

/// Count occurrences of lowercase ASCII `letter_lower` (`b'a'..=b'z'`) across `names` (case-insensitive).
#[must_use]
pub fn count_letter_occurrences_in_names(
    names: &spellwake_contracts::names::ObjectNames,
    letter_lower: u8,
) -> usize {
    names
        .iter()
        .map(|n| {
            n.as_str()
                .bytes()
                .filter(|b| b.to_ascii_lowercase() == letter_lower)
                .count()
        })
        .sum()
}

/// True if any name in `names` starts (first ASCII alphabetic byte) with `letter_lower`.
#[must_use]
pub fn names_start_with_letter(
    names: &spellwake_contracts::names::ObjectNames,
    letter_lower: u8,
) -> bool {
    names.iter().any(|n| {
        n.as_str()
            .bytes()
            .find(u8::is_ascii_alphabetic)
            .is_some_and(|b| b.to_ascii_lowercase() == letter_lower)
    })
}

/// True if any name in `names` contains `letter_lower` (case-insensitive).
#[must_use]
pub fn names_contain_letter(
    names: &spellwake_contracts::names::ObjectNames,
    letter_lower: u8,
) -> bool {
    names.iter().any(|n| {
        n.as_str()
            .bytes()
            .any(|b| b.to_ascii_lowercase() == letter_lower)
    })
}

/// True if the first whitespace-separated word of any name in `names` contains `letter_lower`.
#[must_use]
pub fn first_word_contains_letter(
    names: &spellwake_contracts::names::ObjectNames,
    letter_lower: u8,
) -> bool {
    names.iter().any(|n| {
        n.as_str()
            .split_whitespace()
            .next()
            .is_some_and(|word| word.bytes().any(|b| b.to_ascii_lowercase() == letter_lower))
    })
}

/// True if `names` is alliterative: two or more capitalized words starting with the same letter.
#[must_use]
pub fn names_are_alliterative(names: &spellwake_contracts::names::ObjectNames) -> bool {
    let mut counts = [0u8; 26];
    for name in names.iter() {
        for word in name.as_str().split_whitespace() {
            if let Some(first) = word.bytes().find(u8::is_ascii_alphabetic)
                && first.is_ascii_uppercase()
            {
                let idx = usize::from(first - b'A');
                counts[idx] = counts[idx].saturating_add(1);
                if counts[idx] >= 2 {
                    return true;
                }
            }
        }
    }
    false
}

/// 26-bit mask of ASCII letters (`a..=z`, case-insensitive) present across `names`.
#[must_use]
pub fn alphabet_letter_mask(names: &spellwake_contracts::names::ObjectNames) -> u32 {
    let mut mask = 0u32;
    for name in names.iter() {
        for b in name.as_str().bytes() {
            if b.is_ascii_alphabetic() {
                mask |= 1u32 << (b.to_ascii_lowercase() - b'a');
            }
        }
    }
    mask
}

/// Count alphabetic letters in `names` (ignoring spaces and punctuation; Stone-Cold Basilisk).
#[must_use]
pub fn count_letters_in_names(names: &spellwake_contracts::names::ObjectNames) -> usize {
    names
        .iter()
        .map(|n| n.as_str().chars().filter(|c| c.is_alphabetic()).count())
        .max()
        .unwrap_or(0)
}

/// First lowercase ASCII letter of any name in `names`, if any.
#[must_use]
pub fn first_letter_of_names(names: &spellwake_contracts::names::ObjectNames) -> Option<u8> {
    names.iter().find_map(|n| {
        n.as_str()
            .bytes()
            .find(u8::is_ascii_alphabetic)
            .map(|b| b.to_ascii_lowercase())
    })
}

/// Compact 8-byte ASCII-case-insensitive 64-bit fingerprint of an arbitrary trimmed tag
/// (watermark name, art tag, artist name, event name, format name, clothing category).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AsciiTagFingerprint(std::num::NonZeroU64);

impl AsciiTagFingerprint {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

    #[must_use]
    const fn hash_ascii_lower(raw: &[u8]) -> std::num::NonZeroU64 {
        let mut h = Self::FNV_OFFSET_BASIS;
        let mut i = 0;
        while i < raw.len() {
            let b = raw[i].to_ascii_lowercase();
            h ^= b as u64;
            h = h.wrapping_mul(Self::FNV_PRIME);
            i += 1;
        }
        match std::num::NonZeroU64::new(h) {
            Some(nz) => nz,
            None => std::num::NonZeroU64::MIN,
        }
    }

    /// Construct a fingerprint from a non-empty trimmed tag string.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(Self(Self::hash_ascii_lower(trimmed.as_bytes())))
    }

    /// True if `candidate` (trimmed, ASCII case-insensitive) matches this fingerprint.
    #[must_use]
    pub fn matches(self, candidate: &str) -> bool {
        let trimmed = candidate.trim();
        !trimmed.is_empty() && Self::hash_ascii_lower(trimmed.as_bytes()) == self.0
    }
}

/// 4-bit mask over [`super::CardRarity`] (`Common`, `Uncommon`, `Rare`, `MythicRare`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct RarityMask(u8);

impl RarityMask {
    pub const EMPTY: Self = Self(0);
    pub const COMMON: Self = Self(1 << 0);
    pub const UNCOMMON: Self = Self(1 << 1);
    pub const RARE: Self = Self(1 << 2);
    pub const MYTHIC_RARE: Self = Self(1 << 3);

    #[must_use]
    pub const fn from_rarity(rarity: super::CardRarity) -> Self {
        match rarity {
            super::CardRarity::Common => Self::COMMON,
            super::CardRarity::Uncommon => Self::UNCOMMON,
            super::CardRarity::Rare => Self::RARE,
            super::CardRarity::MythicRare => Self::MYTHIC_RARE,
            super::CardRarity::Special | super::CardRarity::Bonus => Self::EMPTY,
        }
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn contains(self, rarity: super::CardRarity) -> bool {
        (self.0 & Self::from_rarity(rarity).0) != 0
    }
}

/// Bitmask of card text regions searched by [`PrintingFilter::HasChosenWordInText`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WordMatchScope(u8);

impl WordMatchScope {
    pub const NAME: Self = Self(1 << 0);
    pub const TYPE_LINE: Self = Self(1 << 1);
    pub const RULES_TEXT: Self = Self(1 << 2);
    pub const FLAVOR_TEXT: Self = Self(1 << 3);
    pub const TEXT_BOX: Self = Self((1 << 2) | (1 << 3));

    #[must_use]
    pub const fn from_parts(
        name: bool,
        type_line: bool,
        rules_text: bool,
        flavor_text: bool,
    ) -> Self {
        let mut bits = 0u8;
        if name {
            bits |= Self::NAME.0;
        }
        if type_line {
            bits |= Self::TYPE_LINE.0;
        }
        if rules_text {
            bits |= Self::RULES_TEXT.0;
        }
        if flavor_text {
            bits |= Self::FLAVOR_TEXT.0;
        }
        Self(bits)
    }

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

/// Printed/art/text/format filter predicate evaluated on [`ObjectClause`] and [`PermanentSelector`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrintingFilter {
    /// Printed border color or acorn stamp (`silver-bordered`, `black-bordered`, `white-bordered`, `silver-bordered or acorn`).
    Border(super::CardBorderFilter),
    /// Printed border matches the border chosen for the source permanent.
    ChosenBorder,
    /// Card has any watermark.
    HasAnyWatermark,
    /// Card has a specific named watermark (ASCII case-insensitive).
    HasNamedWatermark(AsciiTagFingerprint),
    /// Card has the watermark chosen for the source permanent.
    HasChosenWatermark,
    /// Card has one of the specified printed rarities.
    Rarity(RarityMask),
    /// Card has the rarity chosen for the source permanent.
    ChosenRarity,
    /// Card is premium (foil).
    Premium,
    /// Card is wordy (4 or more lines of rules text).
    IsWordy,
    /// Card has (`true`) or lacks (`false`) reminder text.
    HasReminderText(bool),
    /// Card has (`true`) or lacks (`false`) flavor text.
    HasFlavorText(bool),
    /// Card has exact number of lines of flavor text.
    FlavorTextLinesExact(u8),
    /// Card's flavor text line count equals the chosen number (bound in `slot`, or source `entry_chosen_number` when `None`).
    FlavorTextLinesChosenNumber(Option<crate::toolbox::BindingId>),
    /// Card has a `½` fraction printed on it.
    HasHalfFraction,
    /// Card has a specific art feature/object tag (ASCII case-insensitive).
    HasArtTag(AsciiTagFingerprint),
    /// Card has the art object chosen for the source permanent (`Ignacio of Myra's Marvels`).
    ChosenArtTag,
    /// Card has (`negated: false`) or lacks (`negated: true`) a hat in its art or via hat sticker.
    HasHat { negated: bool },
    /// Card depicts at least `min_legs` legs in its art.
    HasLegsAtLeast(u8),
    /// Card depicts a creature facing left or right in its art.
    FacingInArt(super::ArtFacingDirection),
    /// Card has art by the named artist (ASCII case-insensitive).
    ArtistNamed(AsciiTagFingerprint),
    /// Card has art by the artist chosen for the source permanent or bound in `slot`.
    ArtistChosen(Option<crate::toolbox::BindingId>),
    /// Card shares an artist with at least one other matching object in the same group/zone.
    SharesArtistInGroup,
    /// Card does not share art (`illustration_id`, or `program_id` fallback) with any permanent controlled by the evaluating controller.
    DoesNotShareArtWithControlledPermanent,
    /// Card's collector number parity or numeric value matches the source's chosen entry option/number (`Ineffable Blessing`).
    CollectorNumberMatchesChosenValue,
    /// Card has the most lines of text in its text box among other matching objects (`Lexivore`).
    MostLinesInTextBox,
    /// Card has the lowest numeric collector number among matching objects (`First Come, First Served`).
    LowestCollectorNumber,
    /// Card's rules text mentions any of the specified card types or artifact subtypes (`Kindly Cognician`).
    RulesTextRefersTo {
        any_types: CardTypeMask,
        artifact_subtype: Option<ArtifactSubtype>,
    },
    /// Card has been banned or restricted in a Constructed format (`Spike, Tournament Grinder`).
    BannedOrRestrictedConstructed,
    /// Card is in the winning deck(s) of the named event (`Metagamer`).
    InWinningDeckOfEvent(AsciiTagFingerprint),
    /// Card is currently legal in the named format (`Standard Procedure`).
    CurrentlyLegalInFormat(AsciiTagFingerprint),
    /// Card's specified text regions contain the chosen word (bound in `slot`, or source `entry_chosen_text` when `None`).
    HasChosenWordInText {
        slot: Option<crate::toolbox::BindingId>,
        scope: WordMatchScope,
    },
    /// Card's expansion symbol / set matches the chosen Magic set (`World-Bottling Kit`).
    HasChosenSetExpansionSymbol(Option<crate::toolbox::BindingId>),
    /// Card has the chosen Magic character in its name, flavor text, or art (`Vorthos, Steward of Myth`).
    ChosenCharacterInNameFlavorOrArt,
    /// Spell has the keyword or ability word chosen before the game (`Inspirational Antelope`).
    WithChosenKeywordOrAbilityWord,
}

impl PrintingFilter {
    /// True if this predicate requires runtime/source/group context beyond static program metadata.
    #[must_use]
    pub const fn needs_runtime_context(self) -> bool {
        matches!(
            self,
            Self::ChosenBorder
                | Self::HasChosenWatermark
                | Self::ChosenRarity
                | Self::FlavorTextLinesChosenNumber(_)
                | Self::ChosenArtTag
                | Self::ArtistChosen(_)
                | Self::SharesArtistInGroup
                | Self::DoesNotShareArtWithControlledPermanent
                | Self::CollectorNumberMatchesChosenValue
                | Self::MostLinesInTextBox
                | Self::LowestCollectorNumber
                | Self::HasChosenWordInText { .. }
                | Self::HasChosenSetExpansionSymbol(_)
                | Self::ChosenCharacterInNameFlavorOrArt
                | Self::WithChosenKeywordOrAbilityWord
        )
    }
}

/// Evaluate a static [`PrintingFilter`] predicate against optional printed & extended metadata.
/// Returns `None` for predicates requiring runtime/source/group context.
#[must_use]
pub fn matches_static_printing_metadata(
    filter: PrintingFilter,
    pm: Option<&super::PrintingMetadata>,
    ext: Option<&super::ExtendedPrintingMetadata>,
) -> Option<bool> {
    use super::{BorderColor, CardBorderFilter};
    match filter {
        PrintingFilter::Border(kind) => Some(match kind {
            CardBorderFilter::Black => pm.and_then(|m| m.border_color) == Some(BorderColor::Black),
            CardBorderFilter::White => pm.and_then(|m| m.border_color) == Some(BorderColor::White),
            CardBorderFilter::Silver => {
                pm.and_then(|m| m.border_color) == Some(BorderColor::Silver)
            }
            CardBorderFilter::SilverOrAcorn => {
                pm.and_then(|m| m.border_color) == Some(BorderColor::Silver)
                    || ext.is_some_and(|e| e.is_acorn)
            }
        }),
        PrintingFilter::HasAnyWatermark => Some(
            pm.and_then(|m| m.watermark.as_deref())
                .is_some_and(|w| !w.trim().is_empty()),
        ),
        PrintingFilter::HasNamedWatermark(fp) => Some(
            pm.and_then(|m| m.watermark.as_deref())
                .is_some_and(|w| fp.matches(w)),
        ),
        PrintingFilter::Rarity(mask) => {
            Some(ext.and_then(|e| e.rarity).is_some_and(|r| mask.contains(r)))
        }
        PrintingFilter::Premium => Some(ext.is_some_and(|e| e.is_foil)),
        PrintingFilter::IsWordy => Some(ext.is_some_and(|e| e.rules_text_lines >= 4)),
        PrintingFilter::HasReminderText(expected) => {
            Some(ext.is_some_and(|e| e.has_reminder_text) == expected)
        }
        PrintingFilter::HasFlavorText(expected) => {
            Some(ext.is_some_and(|e| e.has_flavor_text) == expected)
        }
        PrintingFilter::FlavorTextLinesExact(count) => {
            Some(ext.is_some_and(|e| e.flavor_text_lines == count))
        }
        PrintingFilter::HasHalfFraction => Some(ext.is_some_and(|e| e.has_half_fraction)),
        PrintingFilter::HasArtTag(fp) => {
            Some(ext.is_some_and(|e| e.art_tags.iter().any(|t| fp.matches(t))))
        }
        PrintingFilter::HasHat { negated } => {
            let has_hat = ext.is_some_and(|e| {
                e.art_tags
                    .iter()
                    .any(|t| t.trim().eq_ignore_ascii_case("hat"))
            });
            Some(if negated { !has_hat } else { has_hat })
        }
        PrintingFilter::HasLegsAtLeast(min_legs) => Some(
            ext.and_then(|e| e.art_leg_count)
                .is_some_and(|n| n >= min_legs),
        ),
        PrintingFilter::FacingInArt(dir) => Some(ext.and_then(|e| e.art_facing) == Some(dir)),
        PrintingFilter::ArtistNamed(fp) => Some(
            pm.and_then(|m| m.artist.as_deref())
                .is_some_and(|a| fp.matches(a)),
        ),
        PrintingFilter::RulesTextRefersTo {
            any_types,
            artifact_subtype,
        } => {
            let Some(text) = ext.and_then(|e| e.rules_text.as_deref()) else {
                return Some(false);
            };
            let lower = text.to_ascii_lowercase();
            let mut matched = false;
            if any_types.contains(CardType::Artifact) && lower.contains("artifact") {
                matched = true;
            }
            if any_types.contains(CardType::Creature) && lower.contains("creature") {
                matched = true;
            }
            if any_types.contains(CardType::Enchantment) && lower.contains("enchantment") {
                matched = true;
            }
            if any_types.contains(CardType::Land) && lower.contains("land") {
                matched = true;
            }
            if any_types.contains(CardType::Instant) && lower.contains("instant") {
                matched = true;
            }
            if any_types.contains(CardType::Sorcery) && lower.contains("sorcery") {
                matched = true;
            }
            if any_types.contains(CardType::Planeswalker) && lower.contains("planeswalker") {
                matched = true;
            }
            if let Some(sub) = artifact_subtype {
                let word = format!("{sub:?}").to_ascii_lowercase();
                if lower.contains(&word) {
                    matched = true;
                }
            }
            Some(matched)
        }
        PrintingFilter::BannedOrRestrictedConstructed => {
            Some(ext.is_some_and(|e| e.banned_or_restricted_constructed))
        }
        PrintingFilter::InWinningDeckOfEvent(fp) => {
            Some(ext.is_some_and(|e| e.winning_event_tags.iter().any(|t| fp.matches(t))))
        }
        PrintingFilter::CurrentlyLegalInFormat(fp) => {
            Some(ext.is_some_and(|e| e.legal_formats.iter().any(|t| fp.matches(t))))
        }
        PrintingFilter::ChosenBorder
        | PrintingFilter::HasChosenWatermark
        | PrintingFilter::ChosenRarity
        | PrintingFilter::FlavorTextLinesChosenNumber(_)
        | PrintingFilter::ChosenArtTag
        | PrintingFilter::ArtistChosen(_)
        | PrintingFilter::SharesArtistInGroup
        | PrintingFilter::DoesNotShareArtWithControlledPermanent
        | PrintingFilter::CollectorNumberMatchesChosenValue
        | PrintingFilter::MostLinesInTextBox
        | PrintingFilter::LowestCollectorNumber
        | PrintingFilter::HasChosenWordInText { .. }
        | PrintingFilter::HasChosenSetExpansionSymbol(_)
        | PrintingFilter::ChosenCharacterInNameFlavorOrArt
        | PrintingFilter::WithChosenKeywordOrAbilityWord => None,
    }
}

/// Strictly isolated Tabletop Honor System physical/attire/cross-game object filter predicate.
/// Must only be emitted for non-base-format cards (`!card.required_by_base_formats`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TabletopObjectFilter {
    /// Spell cast by a player wearing at least `min_items` items of `clothing_tag` (`Ladies' Knight`).
    CastByPlayerWearing {
        clothing_tag: AsciiTagFingerprint,
        min_items: u8,
    },
    /// Permanent does not share a color with clothing worn by its controller (`Prismatic Wardrobe`).
    DoesNotShareColorWithControllerClothing,
    /// Permanent physically touched by a thrown card (`Knife and Death`).
    TouchedByThrownCard,
    /// Permanent completely covered by dropped cards (`Landfill`).
    CompletelyCoveredByDroppedCards,
    /// Permanent in any game visible from seat (`Ass Whuppin'`).
    InAnyGameVisibleFromSeat,
    /// Permanent physically touched by a rolled die (`Ol' Buzzbark`).
    TouchedByPhysicalDie,
    /// Permanent physically touching (`negated == false`) or not touching (`negated == true`)
    /// the source permanent (`Slaying Mantis`, `Cramped Bunker`).
    TouchedBySource { negated: bool, as_entered: bool },
}

/// Compact 8-bit overflow flags on [`ObjectClause`] (complementing the 256-bit [`ObjectFilterFlags`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExtraObjectFlags(u8);

impl ExtraObjectFlags {
    pub const EMPTY: Self = Self(0);
    /// Permanent was NOT put onto the battlefield with the evaluating source's ability this turn (`Ordinary Pony`).
    pub const NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN: Self = Self(1 << 0);
    /// Permanent is a combined/augmented creature (`Grusilda, Monster Masher`).
    pub const IS_COMBINED: Self = Self(1 << 1);
    /// Creature is on the opposite side of the source permanent's battlefield partition (`Problematic Volcano`).
    pub const ON_OTHER_SIDE_OF_SOURCE: Self = Self(1 << 2);
    /// Stack spell targets a single player (`Ricochet`).
    pub const TARGETS_SINGLE_PLAYER: Self = Self(1 << 3);
    /// Filter also matches emblems and gameplay trackers (`Naturalize 2`).
    pub const OR_EMBLEM_OR_GAMEPLAY_TRACKER: Self = Self(1 << 4);
    /// Stack object filter also matches Attraction visit abilities (`Goblin Blastronauts`).
    pub const OR_ATTRACTION_VISIT: Self = Self(1 << 5);
    /// Stack object caused the roller to roll the triggering die (`Goblin Blastronauts`).
    pub const CAUSED_DIE_ROLL: Self = Self(1 << 6);
    /// Object is an outlaw (CR 700.12: Assassin, Mercenary, Pirate, Rogue, or Warlock).
    /// Stored as a batch flag rather than expanded creature subtypes so Layer 3 text changes
    /// (e.g. Artificial Evolution, CR 612.2) do not rewrite the batching term.
    pub const IS_OUTLAW: Self = Self(1 << 7);

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

/// Orthogonal card-name predicate evaluated on [`ObjectClause`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NameRuleFilter {
    /// Exact word count (`exact == true`) or minimum word count (`exact == false`).
    WordCount { count: u8, exact: bool },
    /// Odd (`odd == true`) or even (`odd == false`) number of words in the object's name.
    WordCountParity { odd: bool },
    /// Two or more capitalized words in the object's name starting with the same letter.
    Alliterative,
    /// Name starts with the chosen ASCII letter (`1..=26` -> `'A'..='Z'`).
    StartsWithChosenLetter(Option<crate::toolbox::BindingId>),
    /// Name starts with either of two chosen ASCII letters (`Leading Performance`).
    StartsWithEitherChosenLetter(
        Option<crate::toolbox::BindingId>,
        Option<crate::toolbox::BindingId>,
    ),
    /// Name starts with a letter in the chosen alphabetical range (`0` = A..=M, `1` = N..=Z; `Main Event Horizon`).
    StartsWithLetterInChosenRange(Option<crate::toolbox::BindingId>),
    /// Name starts with the same letter as the bound/last-moved card (`Stet, Draconic Proofreader`).
    StartsWithSameLetterAsBound(Option<crate::toolbox::BindingId>),
    /// Alphabetic letter count (ignoring spaces & punctuation) compares to the source object's name (`Stone-Cold Basilisk`).
    LetterCountCompareSource(super::Comparison),
    /// Name contains the chosen ASCII letter (case-insensitive).
    ContainsChosenLetter(Option<crate::toolbox::BindingId>),
    /// First word of the name contains the chosen ASCII letter (case-insensitive).
    ChosenLetterInFirstWord(Option<crate::toolbox::BindingId>),
    /// Name shares at least one complete word with a card discarded to pay the resolving
    /// ability's activation cost (e.g. Urza's Hot Tub).
    SharesCompleteWordWithDiscardedCost,
    /// Word count equals (`exact == true`) or is at least (`exact == false`) the chosen number
    /// bound in `slot` (or stored on the source permanent as `entry_chosen_number` when `None`).
    WordCountEqualsChosenNumber {
        slot: Option<crate::toolbox::BindingId>,
        exact: bool,
    },
}

impl NameRuleFilter {
    /// Evaluate context-free name predicates (`WordCount`, `WordCountParity`, `Alliterative`).
    /// Returns `None` for predicates that require runtime binding/source/cost context.
    #[must_use]
    pub fn matches_static(self, names: &spellwake_contracts::names::ObjectNames) -> Option<bool> {
        match self {
            Self::WordCount { count, exact } => {
                let words = count_words_in_names(names);
                let target = usize::from(count);
                Some(if exact {
                    words == target
                } else {
                    words >= target
                })
            }
            Self::WordCountParity { odd } => {
                let words = count_words_in_names(names);
                Some(if odd {
                    !words.is_multiple_of(2)
                } else {
                    words.is_multiple_of(2)
                })
            }
            Self::Alliterative => Some(names_are_alliterative(names)),
            Self::StartsWithChosenLetter(_)
            | Self::StartsWithEitherChosenLetter(_, _)
            | Self::StartsWithLetterInChosenRange(_)
            | Self::StartsWithSameLetterAsBound(_)
            | Self::LetterCountCompareSource(_)
            | Self::ContainsChosenLetter(_)
            | Self::ChosenLetterInFirstWord(_)
            | Self::SharesCompleteWordWithDiscardedCost
            | Self::WordCountEqualsChosenNumber { .. } => None,
        }
    }

    /// Evaluate a chosen-letter predicate against `names` given the decoded lowercase ASCII letter.
    #[must_use]
    pub fn matches_with_letter(
        self,
        names: &spellwake_contracts::names::ObjectNames,
        letter_lower: u8,
    ) -> bool {
        match self {
            Self::StartsWithChosenLetter(_) => names_start_with_letter(names, letter_lower),
            Self::ContainsChosenLetter(_) => names_contain_letter(names, letter_lower),
            Self::ChosenLetterInFirstWord(_) => first_word_contains_letter(names, letter_lower),
            other => other.matches_static(names).unwrap_or(false),
        }
    }

    /// Evaluate a chosen-number word-count predicate against `names`. Negative chosen numbers
    /// never match.
    #[must_use]
    pub fn matches_with_chosen_number(
        self,
        names: &spellwake_contracts::names::ObjectNames,
        chosen: i64,
    ) -> bool {
        let Ok(target) = usize::try_from(chosen) else {
            return false;
        };
        match self {
            Self::WordCountEqualsChosenNumber { exact, .. } => {
                let words = count_words_in_names(names);
                if exact {
                    words == target
                } else {
                    words >= target
                }
            }
            other => other.matches_static(names).unwrap_or(false),
        }
    }

    /// True if this predicate requires a runtime chosen letter from `ExecEnv` or source state.
    #[must_use]
    pub const fn needs_chosen_letter(self) -> bool {
        matches!(
            self,
            Self::StartsWithChosenLetter(_)
                | Self::ContainsChosenLetter(_)
                | Self::ChosenLetterInFirstWord(_)
        )
    }

    /// Evaluate a chosen alphabetical-range predicate (`range_idx == 0` -> `'a'..='m'`, `1` -> `'n'..='z'`).
    #[must_use]
    pub fn matches_with_letter_range(
        self,
        names: &spellwake_contracts::names::ObjectNames,
        range_idx: usize,
    ) -> bool {
        let Some(first) = first_letter_of_names(names) else {
            return false;
        };
        match range_idx {
            0 => (b'a'..=b'm').contains(&first),
            1 => (b'n'..=b'z').contains(&first),
            _ => false,
        }
    }

    /// True if this predicate requires runtime resolution context (chosen letter, chosen number,
    /// letter range, bound card letter, source letter count, or cost-discarded names).
    #[must_use]
    pub const fn needs_runtime_context(self) -> bool {
        self.needs_chosen_letter()
            || matches!(
                self,
                Self::SharesCompleteWordWithDiscardedCost
                    | Self::WordCountEqualsChosenNumber { .. }
                    | Self::StartsWithEitherChosenLetter(_, _)
                    | Self::StartsWithLetterInChosenRange(_)
                    | Self::StartsWithSameLetterAsBound(_)
                    | Self::LetterCountCompareSource(_)
            )
    }

    /// Binding slot holding the chosen letter, if bound in `ExecEnv`.
    #[must_use]
    pub const fn letter_binding(self) -> Option<crate::toolbox::BindingId> {
        match self {
            Self::StartsWithChosenLetter(slot)
            | Self::ContainsChosenLetter(slot)
            | Self::ChosenLetterInFirstWord(slot) => slot,
            Self::WordCount { .. }
            | Self::WordCountParity { .. }
            | Self::Alliterative
            | Self::StartsWithEitherChosenLetter(_, _)
            | Self::StartsWithLetterInChosenRange(_)
            | Self::StartsWithSameLetterAsBound(_)
            | Self::LetterCountCompareSource(_)
            | Self::SharesCompleteWordWithDiscardedCost
            | Self::WordCountEqualsChosenNumber { .. } => None,
        }
    }

    /// Binding slot holding the chosen number, if bound in `ExecEnv`.
    #[must_use]
    pub const fn chosen_number_binding(self) -> Option<crate::toolbox::BindingId> {
        match self {
            Self::WordCountEqualsChosenNumber { slot, .. } => slot,
            _ => None,
        }
    }
}

/// Creature size category by total power + toughness (`Scaled Destruction`: small <= 4, medium 5..=8, large >= 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CreatureSizeFilter {
    Small,
    Medium,
    Large,
}

impl CreatureSizeFilter {
    /// True if `power + toughness` falls in this creature size bucket.
    #[must_use]
    pub fn matches_pt(
        self,
        power: &spellwake_contracts::RulesInteger,
        toughness: &spellwake_contracts::RulesInteger,
    ) -> bool {
        let total = power.plus(toughness);
        match self {
            Self::Small => total <= spellwake_contracts::RulesInteger::from(4),
            Self::Medium => {
                total >= spellwake_contracts::RulesInteger::from(5)
                    && total <= spellwake_contracts::RulesInteger::from(8)
            }
            Self::Large => total >= spellwake_contracts::RulesInteger::from(9),
        }
    }
}

/// One conjunctive clause of orthogonal object predicates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectClause {
    pub any_types: CardTypeMask,
    pub required_types: CardTypeMask,
    pub forbidden_types: CardTypeMask,
    pub required_supertypes: SupertypeMask,
    pub forbidden_supertypes: SupertypeMask,
    pub subtypes: SubtypeFilter,
    pub controller: ControllerFilter,
    pub owner: ControllerFilter,
    pub source_relation: SourceRelation,
    pub color: ObjectColorFilter,
    pub combat: CombatFilter,
    pub power: PowerFilter,
    pub toughness: ToughnessFilter,
    pub mana_value: ManaValueFilter,
    pub keyword: Option<KeywordAbility>,
    pub forbidden_keyword: Option<KeywordAbility>,
    pub forbidden_keyword_extra: Option<KeywordAbility>,
    pub forbidden_keyword_extra_2: Option<KeywordAbility>,
    pub forbidden_keyword_extra_3: Option<KeywordAbility>,
    pub tapped: Option<bool>,
    pub token: Option<bool>,
    pub flags: ObjectFilterFlags,
    /// Require at least one counter (or `required_counter_min` when >= 2) of this counter kind.
    pub required_counter_kind: Option<crate::effects::CounterKind>,
    /// Minimum number of counters of `required_counter_kind` required (`0` or `1` means `>= 1`).
    pub required_counter_min: u8,
    /// Forbid any counter of this specific permanent counter kind on the object.
    pub forbidden_counter_kind: Option<crate::effects::CounterKind>,
    /// Require the object to have an exact English card name or satisfy a draft/agenda/flip predicate.
    pub name_or_draft: Option<ExactNameOrDraft>,
    /// Require the object to have a name containing this substring (case-insensitively).
    pub name_contains: Option<NameSubstringKey>,
    /// Require the object to have this parameterized or non-static keyword tag.
    pub required_keyword_tag: Option<KeywordTag>,
    /// Forbid the object from having this parameterized or non-static keyword tag.
    pub forbidden_keyword_tag: Option<KeywordTag>,
    /// Require the object to have at least this many distinct card types.
    pub min_card_types: Option<u8>,
    /// Require the object to have at least this many distinct creature types.
    pub min_creature_types: Option<u8>,
    /// Require the object to be able to produce mana of at least one color in this mask.
    pub can_produce_mana: Option<ColorMask>,
    /// Require the object's exact color set to equal this mask.
    pub exact_colors: Option<ColorMask>,
    /// Require the object to have every color set in this mask.
    pub all_colors_required: ColorMask,
    /// Require the object to be of the color currently bound in `ExecEnv` at this binding slot (e.g. `ForEachColor`).
    pub bound_color_filter: Option<crate::toolbox::BindingId>,
    pub bound_relation: Option<BoundObjectRelation>,
    /// Require the object's controller to control at least one land with this land subtype.
    pub controller_controls_land_type: Option<crate::land::LandType>,
    /// Optional parameterized turn-history check on the candidate object.
    pub turn_history: Option<ObjectTurnHistory>,
    /// Optional graveyard-position check (CR 404.2) on the candidate object.
    pub graveyard_position: Option<GraveyardPositionFilter>,
    /// Optional sticker-kind requirement on the candidate object.
    pub required_sticker_kind: Option<StickerKindFilter>,
    /// Optional compositional dynamic stat bound on the candidate object.
    pub dynamic_stat_bound: Option<DynamicStatBound>,
    /// Optional compositional relational property-sharing predicate on the candidate object.
    pub relation_predicate: Option<ObjectRelationPredicate>,
    /// Optional compositional requirement on what a stack spell or ability targets.
    pub target_requirement: Option<SpellTargetRequirement>,
    /// Optional compositional predicate on stack spells/abilities targeting the candidate object.
    pub targeted_by: Option<StackTargetedByFilter>,
    /// Optional compositional predicate on the battlefield permanent this object is attached to
    /// (or an attachment attached to this object, per `AttachedHostFilter::direction`).
    pub attached_host: Option<AttachedHostFilter>,
    /// Require that the evaluating ability's source object previously placed a counter of this kind
    /// onto the candidate object and has not yet removed one from it (e.g. Cyclopean Tomb).
    pub counter_put_not_removed_by_source: Option<crate::effects::CounterKind>,
    /// Require the object to have an English card name originally printed in this expansion
    /// (CR 206.3: Arabian Nights, Antiquities, Homelands).
    pub originally_printed_in_expansion: Option<super::OriginalExpansion>,
    /// Require the card's printed mana cost to be payable by some or all of the mana spent on
    /// `{X}` for the currently resolving spell or ability (e.g. Illusionary Mask).
    pub mana_cost_payable_by_spent_x: bool,
    /// Optional card-name analysis predicate (word count, parity, alliteration, chosen letter).
    pub name_rule: Option<NameRuleFilter>,
    /// Optional creature size bucket by total power + toughness (small <= 4, medium 5..=8, large >= 9).
    pub creature_size: Option<CreatureSizeFilter>,
    /// Optional printed/art/text/format metadata predicate.
    pub printing: Option<PrintingFilter>,
    /// Optional strictly isolated Tabletop Honor System physical/attire/cross-game predicate.
    pub tabletop: Option<TabletopObjectFilter>,
    /// Overflow object filter flags (combined, volcano partition, single-player target, etc.).
    pub extra_flags: ExtraObjectFlags,
}

impl ObjectClause {
    #[must_use]
    pub const fn any() -> Self {
        Self {
            any_types: CardTypeMask::EMPTY,
            required_types: CardTypeMask::EMPTY,
            forbidden_types: CardTypeMask::EMPTY,
            required_supertypes: SupertypeMask::EMPTY,
            forbidden_supertypes: SupertypeMask::EMPTY,
            subtypes: SubtypeFilter::Any,
            controller: ControllerFilter::Any,
            owner: ControllerFilter::Any,
            source_relation: SourceRelation::Any,
            color: ObjectColorFilter::Any,
            combat: CombatFilter::Any,
            power: PowerFilter::Any,
            toughness: ToughnessFilter::Any,
            mana_value: ManaValueFilter::Any,
            keyword: None,
            forbidden_keyword: None,
            forbidden_keyword_extra: None,
            forbidden_keyword_extra_2: None,
            forbidden_keyword_extra_3: None,
            tapped: None,
            token: None,
            flags: ObjectFilterFlags::EMPTY,
            required_counter_kind: None,
            required_counter_min: 0,
            forbidden_counter_kind: None,
            name_or_draft: None,
            name_contains: None,
            required_keyword_tag: None,
            forbidden_keyword_tag: None,
            min_card_types: None,
            min_creature_types: None,
            can_produce_mana: None,
            exact_colors: None,
            all_colors_required: ColorMask::EMPTY,
            bound_color_filter: None,
            bound_relation: None,
            controller_controls_land_type: None,
            turn_history: None,
            graveyard_position: None,
            required_sticker_kind: None,
            dynamic_stat_bound: None,
            relation_predicate: None,
            target_requirement: None,
            targeted_by: None,
            attached_host: None,
            counter_put_not_removed_by_source: None,
            originally_printed_in_expansion: None,
            mana_cost_payable_by_spent_x: false,
            name_rule: None,
            creature_size: None,
            printing: None,
            tabletop: None,
            extra_flags: ExtraObjectFlags::EMPTY,
        }
    }

    #[must_use]
    pub const fn with_mana_cost_payable_by_spent_x(mut self) -> Self {
        self.mana_cost_payable_by_spent_x = true;
        self
    }

    #[must_use]
    pub const fn with_counter_kind(mut self, kind: crate::effects::CounterKind) -> Self {
        self.required_counter_kind = Some(kind);
        self
    }

    #[must_use]
    pub const fn without_counter_kind(mut self, kind: crate::effects::CounterKind) -> Self {
        self.forbidden_counter_kind = Some(kind);
        self
    }

    #[must_use]
    pub const fn named(mut self, name: ExactNameKey) -> Self {
        self.name_or_draft = Some(ExactNameOrDraft::Exact(name));
        self
    }

    #[must_use]
    pub const fn exact_name(&self) -> Option<ExactNameKey> {
        match self.name_or_draft {
            Some(slot) => slot.as_exact_name(),
            None => None,
        }
    }

    #[must_use]
    pub const fn draft_or_agenda(&self) -> Option<DraftOrAgendaFilter> {
        match self.name_or_draft {
            Some(slot) => slot.as_draft_or_agenda(),
            None => None,
        }
    }

    pub fn set_draft_or_agenda(&mut self, filter: DraftOrAgendaFilter) -> bool {
        if self.name_or_draft.is_some() {
            return false;
        }
        self.name_or_draft = Some(ExactNameOrDraft::from_draft_or_agenda(filter));
        true
    }

    pub fn clear_exact_name(&mut self) {
        if matches!(self.name_or_draft, Some(ExactNameOrDraft::Exact(_))) {
            self.name_or_draft = None;
        }
    }

    pub fn take_exact_name(&mut self) -> Option<ExactNameKey> {
        match self.name_or_draft {
            Some(ExactNameOrDraft::Exact(k)) => {
                self.name_or_draft = None;
                Some(k)
            }
            _ => None,
        }
    }

    #[must_use]
    pub const fn name_contains(mut self, substring: NameSubstringKey) -> Self {
        self.name_contains = Some(substring);
        self
    }

    #[must_use]
    pub const fn any_types(mut self, mask: CardTypeMask) -> Self {
        self.any_types = self.any_types.union(mask);
        self
    }

    #[must_use]
    pub const fn required_types(mut self, mask: CardTypeMask) -> Self {
        self.required_types = self.required_types.union(mask);
        self
    }

    #[must_use]
    pub const fn required_type(self, kind: CardType) -> Self {
        self.required_types(CardTypeMask::from_card_type(kind))
    }

    #[must_use]
    pub const fn self_object(mut self) -> Self {
        self.source_relation = SourceRelation::SelfObject;
        self
    }

    #[must_use]
    pub const fn attached_to_self(mut self) -> Self {
        self.source_relation = SourceRelation::AttachedToSelf;
        self
    }

    #[must_use]
    pub const fn chosen_by_source(mut self) -> Self {
        self.source_relation = SourceRelation::ChosenBySource;
        self
    }

    #[must_use]
    pub const fn matches_named_agenda_slot(mut self) -> Self {
        self.source_relation = SourceRelation::MatchesNamedAgendaSlot;
        self
    }

    #[must_use]
    pub const fn forbid_types(mut self, mask: CardTypeMask) -> Self {
        self.forbidden_types = self.forbidden_types.union(mask);
        self
    }

    #[must_use]
    pub const fn creature() -> Self {
        Self::any().any_types(CardTypeMask::CREATURE)
    }

    #[must_use]
    pub const fn artifact() -> Self {
        Self::any().any_types(CardTypeMask::ARTIFACT)
    }

    #[must_use]
    pub const fn enchantment() -> Self {
        Self::any().any_types(CardTypeMask::ENCHANTMENT)
    }

    #[must_use]
    pub const fn land() -> Self {
        Self::any().any_types(CardTypeMask::LAND)
    }

    #[must_use]
    pub const fn planeswalker() -> Self {
        Self::any().any_types(CardTypeMask::PLANESWALKER)
    }

    #[must_use]
    pub const fn instant() -> Self {
        Self::any().any_types(CardTypeMask::INSTANT)
    }

    #[must_use]
    pub const fn sorcery() -> Self {
        Self::any().any_types(CardTypeMask::SORCERY)
    }

    #[must_use]
    pub const fn permanent() -> Self {
        Self::any().any_types(CardTypeMask::PERMANENT)
    }

    #[must_use]
    pub const fn nonland(self) -> Self {
        self.forbid_types(CardTypeMask::LAND)
    }

    #[must_use]
    pub const fn noncreature(self) -> Self {
        self.forbid_types(CardTypeMask::CREATURE)
    }

    #[must_use]
    pub const fn nonenchantment(self) -> Self {
        self.forbid_types(CardTypeMask::ENCHANTMENT)
    }

    #[must_use]
    pub const fn legendary(mut self) -> Self {
        self.required_supertypes = self.required_supertypes.union(SupertypeMask::LEGENDARY);
        self
    }

    #[must_use]
    pub const fn nonlegendary(mut self) -> Self {
        self.forbidden_supertypes = self.forbidden_supertypes.union(SupertypeMask::LEGENDARY);
        self
    }

    #[must_use]
    pub const fn controlled(mut self) -> Self {
        self.controller = ControllerFilter::You;
        self
    }

    #[must_use]
    pub const fn your_team(mut self) -> Self {
        self.controller = ControllerFilter::YourTeam;
        self
    }

    #[must_use]
    pub const fn of_challenge_deck(mut self) -> Self {
        self.controller = ControllerFilter::ChallengeDeck;
        self
    }

    #[must_use]
    pub const fn of_challenge_heroes(mut self) -> Self {
        self.controller = ControllerFilter::ChallengeHeroes;
        self
    }

    #[must_use]
    pub const fn opposing(mut self) -> Self {
        self.controller = ControllerFilter::Opponent;
        self
    }

    #[must_use]
    pub const fn other_opposing(mut self) -> Self {
        self.controller = ControllerFilter::OtherOpponent;
        self
    }

    #[must_use]
    pub const fn not_controlled(mut self) -> Self {
        self.controller = ControllerFilter::NotYou;
        self
    }

    #[must_use]
    pub const fn owned(mut self) -> Self {
        self.controller = ControllerFilter::OwnerYou;
        self
    }

    #[must_use]
    pub const fn of_related_player(mut self) -> Self {
        self.controller = ControllerFilter::RelatedPlayer;
        self
    }

    #[must_use]
    pub const fn of_target_player(mut self) -> Self {
        self.controller = ControllerFilter::TargetPlayer;
        self
    }

    #[must_use]
    pub const fn of_target_opponent(mut self) -> Self {
        self.controller = ControllerFilter::TargetOpponent;
        self
    }

    #[must_use]
    pub const fn of_enchanted_player(mut self) -> Self {
        self.controller = ControllerFilter::EnchantedPlayer;
        self
    }

    #[must_use]
    pub const fn of_player(mut self, seat: SeatId) -> Self {
        self.controller = ControllerFilter::Player(seat);
        self
    }

    #[must_use]
    pub const fn with_owner(mut self, owner: ControllerFilter) -> Self {
        self.owner = owner;
        self
    }

    #[must_use]
    pub const fn with_subtype(mut self, kind: CreatureTypeId) -> Self {
        self.subtypes = SubtypeFilter::Has(kind);
        self
    }

    #[must_use]
    pub const fn without_subtype(mut self, kind: CreatureTypeId) -> Self {
        self.subtypes = SubtypeFilter::Lacks(kind);
        self
    }

    #[must_use]
    pub const fn among_subtypes(mut self, kinds: [CreatureTypeId; 3]) -> Self {
        self.subtypes = SubtypeFilter::AnyOf(kinds);
        self
    }

    #[must_use]
    pub const fn outside_subtypes(mut self, kinds: [CreatureTypeId; 3]) -> Self {
        self.subtypes = SubtypeFilter::NoneOf(kinds);
        self
    }

    #[must_use]
    pub const fn except_chosen_slot(mut self, slot: CreatureTypeSlot) -> Self {
        self.subtypes = SubtypeFilter::ExceptChosenSlot(slot);
        self
    }

    #[must_use]
    pub const fn of_chosen_slot(mut self, slot: CreatureTypeSlot) -> Self {
        self.subtypes = SubtypeFilter::MatchesChosenSlot(slot);
        self
    }

    #[must_use]
    pub const fn outside_named_slots(mut self) -> Self {
        self.subtypes = SubtypeFilter::OutsideNamedSlots;
        self
    }

    #[must_use]
    pub const fn with_color(mut self, color: ObjectColorFilter) -> Self {
        self.color = color;
        self
    }

    #[must_use]
    pub const fn combat(mut self, combat: CombatFilter) -> Self {
        self.combat = combat;
        self
    }

    #[must_use]
    pub const fn with_power(mut self, power: PowerFilter) -> Self {
        self.power = power;
        self
    }

    #[must_use]
    pub const fn with_toughness(mut self, toughness: ToughnessFilter) -> Self {
        self.toughness = toughness;
        self
    }

    #[must_use]
    pub const fn with_mana_value(mut self, mana_value: ManaValueFilter) -> Self {
        self.mana_value = mana_value;
        self
    }

    #[must_use]
    pub const fn with_keyword(mut self, keyword: KeywordAbility) -> Self {
        self.keyword = Some(keyword);
        self
    }

    #[must_use]
    pub const fn without_keyword(mut self, keyword: KeywordAbility) -> Self {
        if self.forbidden_keyword.is_none() {
            self.forbidden_keyword = Some(keyword);
        } else if self.forbidden_keyword_extra.is_none() {
            self.forbidden_keyword_extra = Some(keyword);
        } else if self.forbidden_keyword_extra_2.is_none() {
            self.forbidden_keyword_extra_2 = Some(keyword);
        } else {
            self.forbidden_keyword_extra_3 = Some(keyword);
        }
        self
    }

    /// All forbidden keyword ability slots on this clause.
    #[must_use]
    pub const fn forbidden_keywords(&self) -> [Option<KeywordAbility>; 4] {
        [
            self.forbidden_keyword,
            self.forbidden_keyword_extra,
            self.forbidden_keyword_extra_2,
            self.forbidden_keyword_extra_3,
        ]
    }

    /// Whether any forbidden keyword ability slot is populated on this clause.
    #[must_use]
    pub const fn has_forbidden_keyword(&self) -> bool {
        self.forbidden_keyword.is_some()
            || self.forbidden_keyword_extra.is_some()
            || self.forbidden_keyword_extra_2.is_some()
            || self.forbidden_keyword_extra_3.is_some()
    }

    /// Insert `keyword` into the next free forbidden keyword slot (idempotent if already present).
    /// Returns `false` if all 4 slots are already occupied by other keywords.
    pub fn add_forbidden_keyword(&mut self, keyword: KeywordAbility) -> bool {
        for slot in [
            &mut self.forbidden_keyword,
            &mut self.forbidden_keyword_extra,
            &mut self.forbidden_keyword_extra_2,
            &mut self.forbidden_keyword_extra_3,
        ] {
            if *slot == Some(keyword) {
                return true;
            }
            if slot.is_none() {
                *slot = Some(keyword);
                return true;
            }
        }
        false
    }

    #[must_use]
    pub const fn with_bound_relation(
        mut self,
        binding: crate::toolbox::BindingId,
        relation: ObjectRelation,
    ) -> Self {
        self.bound_relation = Some(BoundObjectRelation { binding, relation });
        self
    }

    #[must_use]
    pub const fn with_land_subtype(mut self, kind: LandType) -> Self {
        self.subtypes = SubtypeFilter::Land(kind);
        self
    }

    #[must_use]
    pub const fn without_land_subtype(mut self, kind: LandType) -> Self {
        self.subtypes = SubtypeFilter::NotLand(kind);
        self
    }

    #[must_use]
    pub const fn with_artifact_subtype(mut self, kind: ArtifactSubtype) -> Self {
        self.subtypes = SubtypeFilter::Artifact(kind);
        self
    }

    #[must_use]
    pub const fn with_enchantment_subtype(mut self, kind: EnchantmentSubtype) -> Self {
        self.subtypes = SubtypeFilter::Enchantment(kind);
        self
    }

    #[must_use]
    pub const fn with_planeswalker_subtype(mut self, kind: super::PlaneswalkerSubtype) -> Self {
        self.subtypes = SubtypeFilter::Planeswalker(kind);
        self
    }

    #[must_use]
    pub const fn with_spell_subtype(mut self, kind: super::SpellSubtype) -> Self {
        self.subtypes = SubtypeFilter::Spell(kind);
        self
    }

    #[must_use]
    pub const fn aura(mut self) -> Self {
        self.subtypes = SubtypeFilter::Aura;
        self
    }

    #[must_use]
    pub const fn with_flags(mut self, flags: ObjectFilterFlags) -> Self {
        self.flags = self.flags.union(flags);
        self
    }

    #[must_use]
    pub const fn with_turn_history(mut self, history: ObjectTurnHistory) -> Self {
        self.turn_history = Some(history);
        self
    }

    #[must_use]
    pub const fn with_graveyard_position(mut self, pos: GraveyardPositionFilter) -> Self {
        self.graveyard_position = Some(pos);
        self
    }

    #[must_use]
    pub const fn with_dynamic_stat_bound(mut self, bound: DynamicStatBound) -> Self {
        self.dynamic_stat_bound = Some(bound);
        self
    }

    #[must_use]
    pub const fn with_relation_predicate(mut self, pred: ObjectRelationPredicate) -> Self {
        self.relation_predicate = Some(pred);
        self
    }

    #[must_use]
    pub const fn with_target_requirement(mut self, req: SpellTargetRequirement) -> Self {
        self.target_requirement = Some(req);
        self
    }

    #[must_use]
    pub const fn with_targeted_by(mut self, filter: StackTargetedByFilter) -> Self {
        self.targeted_by = Some(filter);
        self
    }

    #[must_use]
    pub const fn tapped(mut self) -> Self {
        self.tapped = Some(true);
        self
    }

    #[must_use]
    pub const fn untapped(mut self) -> Self {
        self.tapped = Some(false);
        self
    }

    #[must_use]
    pub const fn nontoken(mut self) -> Self {
        self.token = Some(false);
        self
    }

    #[must_use]
    pub const fn token_only(mut self) -> Self {
        self.token = Some(true);
        self
    }

    #[must_use]
    pub const fn other_than_ability_source(mut self) -> Self {
        self.source_relation = SourceRelation::OtherThanAbilitySource;
        self
    }

    #[must_use]
    pub const fn other_than_trigger_source(mut self) -> Self {
        self.source_relation = SourceRelation::OtherThanTriggerSource;
        self
    }

    #[must_use]
    pub const fn other_than(mut self, id: ObjectId) -> Self {
        self.source_relation = SourceRelation::OtherThanBound(id);
        self
    }

    #[must_use]
    pub const fn sharing_name_with_source(mut self) -> Self {
        self.source_relation = SourceRelation::SharingNameWithAbilitySource;
        self
    }

    #[must_use]
    pub const fn non_aura(mut self) -> Self {
        self.flags = self.flags.union(ObjectFilterFlags::NON_AURA);
        self
    }

    #[must_use]
    pub const fn non_saga(mut self) -> Self {
        self.flags = self.flags.union(ObjectFilterFlags::NON_SAGA);
        self
    }

    #[must_use]
    pub const fn without_counters(mut self) -> Self {
        self.flags = self.flags.union(ObjectFilterFlags::WITHOUT_COUNTERS);
        self
    }

    #[must_use]
    pub const fn entered_this_turn(mut self) -> Self {
        self.flags = self.flags.union(ObjectFilterFlags::ENTERED_THIS_TURN);
        self
    }

    #[must_use]
    pub const fn commander(mut self) -> Self {
        self.flags = self.flags.union(ObjectFilterFlags::COMMANDER_ONLY);
        self
    }

    /// True if this clause guarantees a creature object.
    #[must_use]
    pub const fn guarantees_creature(self) -> bool {
        self.any_types.0 == CardTypeMask::CREATURE.0
            || (self.required_types.0 & CardTypeMask::CREATURE.0) != 0
            || matches!(
                self.combat,
                CombatFilter::Attacking
                    | CombatFilter::Blocking
                    | CombatFilter::AttackingOrBlocking
                    | CombatFilter::Blocked
                    | CombatFilter::Unblocked
                    | CombatFilter::BlockingSource
                    | CombatFilter::BlockedBySource
                    | CombatFilter::BlockingOrBlockedBySource
                    | CombatFilter::AttackingController
                    | CombatFilter::AttackingControllerOrPlaneswalker
                    | CombatFilter::AttackingOpponent
                    | CombatFilter::AttackingOpponentOrPlaneswalker
                    | CombatFilter::AttackingPlayer
                    | CombatFilter::BlockingAttachedHost
                    | CombatFilter::BlockedByAttachedHost
                    | CombatFilter::BlockingOrBlockedByAttachedHost
                    | CombatFilter::BlockingTrigger
                    | CombatFilter::BlockedByTrigger
                    | CombatFilter::BlockingOrBlockedByTrigger
                    | CombatFilter::BlockingTarget
                    | CombatFilter::BlockedByTarget
                    | CombatFilter::BlockingOrBlockedByTarget
                    | CombatFilter::AttackingRelatedPlayer
                    | CombatFilter::AttackingBattle
                    | CombatFilter::AttackingOwner
                    | CombatFilter::AttackingOpponentOrPermanent
            )
    }

    /// Bind unbound trigger/ability source exclusions to `source`.
    #[must_use]
    pub const fn with_ability_source(mut self, source: ObjectId) -> Self {
        if matches!(self.source_relation, SourceRelation::OtherThanTriggerSource) {
            self.source_relation = SourceRelation::OtherThanBound(source);
        } else if matches!(self.source_relation, SourceRelation::NotPhasedOutWithSelf) {
            self.source_relation = SourceRelation::NotPhasedOutWithBound(source);
        }
        self
    }

    /// Bind `ControllerFilter::RelatedPlayer` and `OpponentOf(None)` to a concrete player seat.
    #[must_use]
    pub const fn bind_related_player(mut self, seat: SeatId) -> Self {
        if matches!(self.controller, ControllerFilter::RelatedPlayer) {
            self.controller = ControllerFilter::Player(seat);
        } else if matches!(self.controller, ControllerFilter::OpponentOf(None)) {
            self.controller = ControllerFilter::OpponentOf(Some(seat));
        }
        if matches!(self.owner, ControllerFilter::RelatedPlayer) {
            self.owner = ControllerFilter::Player(seat);
        } else if matches!(self.owner, ControllerFilter::OpponentOf(None)) {
            self.owner = ControllerFilter::OpponentOf(Some(seat));
        }
        self
    }

    /// Whether this clause matches enchantment subtype exclusions.
    #[must_use]
    pub fn matches_enchantment_exclusions(
        self,
        attachment_kind: Option<&crate::attachment::AttachmentKind>,
        enchantment_subtypes: &BTreeSet<EnchantmentSubtype>,
    ) -> bool {
        if self.flags.contains(ObjectFilterFlags::NON_AURA)
            && matches!(
                attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(_))
            )
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::NON_SAGA)
            && enchantment_subtypes.contains(&EnchantmentSubtype::Saga)
        {
            return false;
        }
        true
    }

    /// Evaluate the non-relational object predicates (types, supertypes, subtypes, color, keyword,
    /// enchantment subtype exclusions, fixed power bounds, and mana value) against evaluated characteristics.
    #[must_use]
    pub fn matches_static_characteristics(
        self,
        p: &crate::characteristics::ObjectCharacteristics,
        excluded_subtypes: &BTreeSet<CreatureTypeId>,
        mana_value: impl FnOnce() -> Option<spellwake_contracts::RulesInteger>,
    ) -> bool {
        if !self.any_types.matches_any(&p.current_types)
            || !self.required_types.matches_all(&p.current_types)
            || !self.forbidden_types.matches_none(&p.current_types)
        {
            return false;
        }
        if !self.required_supertypes.matches_all(&p.current_supertypes)
            || !self
                .forbidden_supertypes
                .matches_none(&p.current_supertypes)
        {
            return false;
        }
        let is_aura = matches!(
            p.attachment_kind,
            Some(crate::attachment::AttachmentKind::Aura(_))
        );
        let subtype_ok = self
            .subtypes
            .matches_sets(
                &p.current_creature_subtypes,
                &p.current_land_subtypes,
                &p.current_artifact_subtypes,
                &p.current_enchantment_subtypes,
                &p.current_planeswalker_subtypes,
                &p.current_spell_subtypes,
                is_aura,
            )
            .unwrap_or_else(|| match self.subtypes {
                SubtypeFilter::ExceptChosenSlot(_) | SubtypeFilter::OutsideNamedSlots => {
                    p.current_creature_subtypes.is_disjoint(excluded_subtypes)
                }
                SubtypeFilter::MatchesChosenSlot(_) => false,
                _ => false,
            });
        if !subtype_ok {
            return false;
        }
        if !self.color.matches(&p.current_colors) {
            return false;
        }
        if let Some(keyword) = self.keyword
            && !(if self.flags.contains(ObjectFilterFlags::EXACT_KEYWORD_MATCH) {
                p.keywords.contains(&keyword)
            } else {
                keywords_match_ability(&p.keywords, keyword)
            })
        {
            return false;
        }
        if self
            .forbidden_keywords()
            .into_iter()
            .flatten()
            .any(|keyword| keywords_match_ability(&p.keywords, keyword))
        {
            return false;
        }
        if let Some(tag) = self.required_keyword_tag
            && !crate::characteristics::object_has_keyword_tag(p, tag)
        {
            return false;
        }
        if let Some(tag) = self.forbidden_keyword_tag
            && crate::characteristics::object_has_keyword_tag(p, tag)
        {
            return false;
        }
        if !self.matches_enchantment_exclusions(
            p.attachment_kind.as_ref(),
            &p.current_enchantment_subtypes,
        ) {
            return false;
        }
        let is_historic = p.current_types.contains(&CardType::Artifact)
            || p.current_supertypes.contains(&Supertype::Legendary)
            || p.current_enchantment_subtypes
                .contains(&EnchantmentSubtype::Saga);
        if self.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
            return false;
        }
        if let Some(exact) = self.exact_name()
            && !exact.matches_exact_names(&p.current_names)
        {
            return false;
        }
        if let Some(substr) = self.name_contains
            && !substr.matches_names(&p.current_names)
        {
            return false;
        }
        if let Some(expansion) = self.originally_printed_in_expansion
            && !expansion.matches_object_names(&p.current_names)
        {
            return false;
        }
        if let Some(name_rule) = self.name_rule
            && !name_rule.matches_static(&p.current_names).unwrap_or(false)
        {
            return false;
        }
        if let Some(size) = self.creature_size {
            let Some(pt) = p.power_toughness.as_ref() else {
                return false;
            };
            if !size.matches_pt(&pt.derived.power, &pt.derived.toughness) {
                return false;
            }
        }
        if let Some(pf) = self.printing
            && !pf.needs_runtime_context()
            && !matches_static_printing_metadata(
                pf,
                p.printing_metadata.as_deref(),
                p.extended_printing_metadata.as_deref(),
            )
            .unwrap_or(false)
        {
            return false;
        }
        if self.extra_flags.contains(ExtraObjectFlags::IS_COMBINED) && !p.is_combined {
            return false;
        }
        if self.extra_flags.contains(ExtraObjectFlags::IS_OUTLAW) && !p.is_outlaw {
            return false;
        }
        if let Some(kind) = self.required_counter_kind
            && !p.present_counter_kinds.contains(&kind)
        {
            return false;
        }
        if let Some(kind) = self.forbidden_counter_kind
            && p.present_counter_kinds.contains(&kind)
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS) && p.has_any_counter {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER) && !p.has_any_counter {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER)
            && !p.has_plus_one_counter
        {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
            && !p.has_minus_one_counter
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::SADDLED) && !p.saddled {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_ADVENTURE) && !p.defined.has_adventure {
            return false;
        }
        if !p.printed_text.matches_non_static_keyword_flags(self.flags) {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_ENCHANT_CREATURE) {
            let is_enchant_creature = match p
                .attachment_kind
                .as_ref()
                .and_then(crate::attachment::AttachmentKind::aura_restriction)
            {
                Some(
                    crate::attachment::EnchantRestriction::Creature
                    | crate::attachment::EnchantRestriction::NonblackCreature
                    | crate::attachment::EnchantRestriction::CreatureYouControl
                    | crate::attachment::EnchantRestriction::CreatureAnOpponentControls,
                ) => true,
                Some(crate::attachment::EnchantRestriction::Matching(f)) => f.guarantees_creature(),
                _ => false,
            };
            if !is_enchant_creature {
                return false;
            }
        }
        if self.flags.contains(ObjectFilterFlags::WITHOUT_MANA_ABILITY)
            && (!p.mana_abilities().is_empty() || !p.abilities.mana.is_empty())
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::ALL_FIVE_COLORS)
            && ![
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ]
            .iter()
            .all(|c| p.current_colors.contains(c))
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_NO_NAME) && !p.current_names.is_empty() {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_X_IN_COST) && !p.defined.has_x_in_cost {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST)
            && !p.defined.has_phyrexian_in_cost
        {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::HAS_ACTIVATED_NON_MANA_ABILITY)
            && p.abilities.activated.is_empty()
            && p.granted_activated.is_empty()
            && p.inherited_activation_terms.is_empty()
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_MANA_ABILITY)
            && p.mana_abilities().is_empty()
            && p.abilities.mana.is_empty()
        {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::POWER_GREATER_THAN_BASE)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power > pt.base.power)
        {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::POWER_DIFFERENT_FROM_BASE)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power != pt.base.power)
        {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::TOUGHNESS_DIFFERENT_FROM_BASE)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.toughness != pt.base.toughness)
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_LOYALTY_ABILITY)
            && p.printed_text.activation_tables.loyalty_costs.is_empty()
            && p.printed_text
                .activation_tables
                .variable_loyalty_costs
                .is_empty()
        {
            return false;
        }
        if self
            .flags
            .contains(ObjectFilterFlags::HAS_ANOTHER_ACTIVATED_ABILITY)
            && (p.abilities.activated.len()
                + p.granted_activated.len()
                + p.inherited_activation_terms.len())
                < 2
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::HAS_TOXIC)
            && !p
                .toxic_value
                .as_ref()
                .is_some_and(crate::RulesInteger::is_positive)
        {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::NO_ABILITIES) && !p.has_no_abilities() {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::COMMANDER_ONLY) && p.commander_owner.is_none() {
            return false;
        }
        if self.flags.contains(ObjectFilterFlags::NOT_COMMANDER) && p.commander_owner.is_some() {
            return false;
        }
        let power_ok = match self.power {
            PowerFilter::Any => true,
            PowerFilter::AtLeast(min) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power >= i64::from(min).into()),
            PowerFilter::AtMost(max) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power <= i64::from(max).into()),
            PowerFilter::Equal(exact) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power == i64::from(exact).into()),
            PowerFilter::BaseAtLeast(min) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.base.power >= i64::from(min).into()),
            PowerFilter::BaseAtMost(max) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.base.power <= i64::from(max).into()),
            PowerFilter::BaseEqual(exact) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.base.power == i64::from(exact).into()),
            PowerFilter::PowerOrToughnessAtMost(max) => {
                p.power_toughness.as_ref().is_some_and(|pt| {
                    pt.derived.power <= i64::from(max).into()
                        || pt.derived.toughness <= i64::from(max).into()
                })
            }
            PowerFilter::TotalPtAtMost(max) => p.power_toughness.as_ref().is_some_and(|pt| {
                pt.derived.power.plus(&pt.derived.toughness) <= i64::from(max).into()
            }),
            PowerFilter::AtMostX | PowerFilter::EqualX | PowerFilter::AtLeastX => false,
            PowerFilter::AtMostControlledCreatureCount | PowerFilter::CompareAnchor { .. } => true,
        };
        if !power_ok {
            return false;
        }
        let toughness_ok = match self.toughness {
            ToughnessFilter::Any => true,
            ToughnessFilter::AtLeast(min) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.toughness >= i64::from(min).into()),
            ToughnessFilter::AtMost(max) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.toughness <= i64::from(max).into()),
            ToughnessFilter::Equal(exact) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.toughness == i64::from(exact).into()),
            ToughnessFilter::BaseAtLeast(min) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.base.toughness >= i64::from(min).into()),
            ToughnessFilter::BaseAtMost(max) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.base.toughness <= i64::from(max).into()),
            ToughnessFilter::BaseEqual(exact) => p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.base.toughness == i64::from(exact).into()),
            ToughnessFilter::AtMostX | ToughnessFilter::EqualX | ToughnessFilter::AtLeastX => false,
            ToughnessFilter::CompareAnchor { .. } => true,
        };
        if !toughness_ok {
            return false;
        }
        match self.mana_value {
            ManaValueFilter::Any => true,
            ManaValueFilter::AtMost(max) => {
                mana_value().is_some_and(|value| value <= i64::from(max).into())
            }
            ManaValueFilter::AtLeast(min) => {
                mana_value().is_some_and(|value| value >= i64::from(min).into())
            }
            ManaValueFilter::Equal(exact) => {
                mana_value().is_some_and(|value| value == i64::from(exact).into())
            }
            ManaValueFilter::AtMostX | ManaValueFilter::EqualX | ManaValueFilter::AtLeastX => false,
            ManaValueFilter::CompareAnchor { .. } | ManaValueFilter::ExactGenericOnly { .. } => {
                true
            }
            ManaValueFilter::Even => mana_value().is_some_and(|value| {
                value.nonnegative_half_rounded_up() == value.nonnegative_half_rounded_down()
            }),
            ManaValueFilter::Odd => mana_value().is_some_and(|value| {
                value.nonnegative_half_rounded_up() != value.nonnegative_half_rounded_down()
            }),
        }
    }
}

/// Composable object filter supporting one conjunctive clause or a disjunction of up to four clauses.
// ObjectFilter is intentionally Copy and zero-allocation; inline clauses avoid heap traffic on hot paths.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectFilter {
    /// Match objects satisfying every predicate in this clause.
    Clause(ObjectClause),
    /// Match objects satisfying either of two clauses.
    Either(ObjectClause, ObjectClause),
    /// Match objects satisfying any of the first `len` clauses (`1..=4`).
    /// Unused trailing slots hold `ObjectClause::any()` for canonical equality.
    AnyOf { clauses: [ObjectClause; 4], len: u8 },
}

macro_rules! map_const_clauses {
    ($self:expr, $op:ident $(, $arg:expr)*) => {
        match $self {
            Self::Clause(a) => Self::Clause(a.$op($($arg),*)),
            Self::Either(a, b) => Self::Either(a.$op($($arg),*), b.$op($($arg),*)),
            Self::AnyOf { clauses, len } => {
                let len = match len {
                    0..=4 => len,
                    _ => 4,
                };
                let mut out = [ObjectClause::any(); 4];
                let mut i = 0;
                while i < len as usize {
                    out[i] = clauses[i].$op($($arg),*);
                    i += 1;
                }
                Self::AnyOf { clauses: out, len }
            }
        }
    };
}

macro_rules! map_const_fn {
    ($self:expr, $func:ident $(, $arg:expr)*) => {
        match $self {
            Self::Clause(a) => Self::Clause($func(a $(, $arg)*)),
            Self::Either(a, b) => Self::Either($func(a $(, $arg)*), $func(b $(, $arg)*)),
            Self::AnyOf { clauses, len } => {
                let len = match len {
                    0..=4 => len,
                    _ => 4,
                };
                let mut out = [ObjectClause::any(); 4];
                let mut i = 0;
                while i < len as usize {
                    out[i] = $func(clauses[i] $(, $arg)*);
                    i += 1;
                }
                Self::AnyOf { clauses: out, len }
            }
        }
    };
}

macro_rules! any_const_clause {
    ($self:expr, $pred:ident $(, $arg:expr)*) => {
        match $self {
            Self::Clause(a) => $pred(a $(, $arg)*),
            Self::Either(a, b) => $pred(a $(, $arg)*) || $pred(b $(, $arg)*),
            Self::AnyOf { clauses, len } => {
                let len = match len {
                    0..=4 => len,
                    _ => 4,
                };
                let mut i = 0;
                let mut matched = false;
                while i < len as usize {
                    if $pred(clauses[i] $(, $arg)*) {
                        matched = true;
                        break;
                    }
                    i += 1;
                }
                matched
            }
        }
    };
}

macro_rules! all_const_clauses {
    ($self:expr, $pred:ident $(, $arg:expr)*) => {
        match $self {
            Self::Clause(a) => $pred(a $(, $arg)*),
            Self::Either(a, b) => $pred(a $(, $arg)*) && $pred(b $(, $arg)*),
            Self::AnyOf { clauses, len } => {
                let len = match len {
                    0..=4 => len,
                    _ => 4,
                };
                let mut i = 0;
                let mut matched = len > 0;
                while i < len as usize {
                    if !$pred(clauses[i] $(, $arg)*) {
                        matched = false;
                        break;
                    }
                    i += 1;
                }
                matched
            }
        }
    };
}

impl Default for ObjectFilter {
    fn default() -> Self {
        Self::Clause(ObjectClause::any())
    }
}

impl ObjectFilter {
    /// Clear per-clause owner predicates (`ControllerFilter::Any`) when partitioning across players.
    pub(crate) fn clear_owner_filters(&mut self) {
        match self {
            Self::Clause(c) => c.owner = ControllerFilter::Any,
            Self::Either(a, b) => {
                a.owner = ControllerFilter::Any;
                b.owner = ControllerFilter::Any;
            }
            Self::AnyOf { clauses, len } => {
                for c in clauses.iter_mut().take(usize::from(*len).min(4)) {
                    c.owner = ControllerFilter::Any;
                }
            }
        }
    }

    /// Whether this filter depends on the ability or trigger source permanent.
    #[must_use]
    pub fn references_source(self) -> bool {
        self.any_clause(|c| {
            !matches!(c.source_relation, SourceRelation::Any)
                || c.flags.contains(ObjectFilterFlags::EXILED_WITH_SELF)
                || c.flags
                    .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN)
                || c.flags
                    .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
                || c.flags
                    .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
                || c.flags
                    .contains(ObjectFilterFlags::MATCHES_CHOSEN_CARD_TYPE)
                || c.flags.contains(ObjectFilterFlags::MATCHES_CHOSEN_NAME)
        })
    }

    /// Whether every matching branch of this filter requires the object to be in
    /// `last_moved_objects` (CR 608.2c / "a card discarded/exiled/sacrificed this way").
    #[must_use]
    pub fn requires_in_last_moved(self) -> bool {
        self.all_clauses(|c| c.flags.contains(ObjectFilterFlags::IN_LAST_MOVED))
    }

    #[must_use]
    pub const fn any() -> Self {
        Self::Clause(ObjectClause::any())
    }

    /// Construct a canonical disjunctive filter from 1 to 4 clauses.
    /// Returns `Clause` for 1, `Either` for 2, `AnyOf` for 3..=4, and `None` for 0 or >4.
    #[must_use]
    pub fn any_of(clauses: &[ObjectClause]) -> Option<Self> {
        match clauses {
            [a] => Some(Self::Clause(*a)),
            [a, b] => Some(Self::Either(*a, *b)),
            [a, b, c] => Some(Self::AnyOf {
                clauses: [*a, *b, *c, ObjectClause::any()],
                len: 3,
            }),
            [a, b, c, d] => Some(Self::AnyOf {
                clauses: [*a, *b, *c, *d],
                len: 4,
            }),
            _ => None,
        }
    }

    /// Iterate over every active clause in this filter without allocating.
    pub fn iter_clauses(&self) -> impl Iterator<Item = &ObjectClause> {
        let slots: [Option<&ObjectClause>; 4] = match self {
            Self::Clause(a) => [Some(a), None, None, None],
            Self::Either(a, b) => [Some(a), Some(b), None, None],
            Self::AnyOf { clauses, len } => {
                let n = usize::from(*len).min(4);
                [
                    (n > 0).then_some(&clauses[0]),
                    (n > 1).then_some(&clauses[1]),
                    (n > 2).then_some(&clauses[2]),
                    (n > 3).then_some(&clauses[3]),
                ]
            }
        };
        slots.into_iter().flatten()
    }

    /// Return `true` if any active clause satisfies `pred`.
    #[must_use]
    pub fn any_clause(&self, pred: impl FnMut(&ObjectClause) -> bool) -> bool {
        self.iter_clauses().any(pred)
    }

    /// Return `true` if every active clause satisfies `pred`.
    #[must_use]
    pub fn all_clauses(&self, pred: impl FnMut(&ObjectClause) -> bool) -> bool {
        self.iter_clauses().all(pred)
    }

    /// Transform every active clause in place while preserving the disjunctive shape.
    #[must_use]
    pub fn map_clauses(self, mut f: impl FnMut(ObjectClause) -> ObjectClause) -> Self {
        match self {
            Self::Clause(a) => Self::Clause(f(a)),
            Self::Either(a, b) => Self::Either(f(a), f(b)),
            Self::AnyOf { clauses, len } => {
                let len = len.min(4);
                let mut out = [ObjectClause::any(); 4];
                for (dst, &src) in out.iter_mut().zip(clauses.iter()).take(usize::from(len)) {
                    *dst = f(src);
                }
                Self::AnyOf { clauses: out, len }
            }
        }
    }

    /// Fallibly transform every active clause while preserving the disjunctive shape.
    pub fn try_map_clauses<E>(
        self,
        mut f: impl FnMut(ObjectClause) -> Result<ObjectClause, E>,
    ) -> Result<Self, E> {
        match self {
            Self::Clause(a) => Ok(Self::Clause(f(a)?)),
            Self::Either(a, b) => Ok(Self::Either(f(a)?, f(b)?)),
            Self::AnyOf { clauses, len } => {
                let len = len.min(4);
                let mut out = [ObjectClause::any(); 4];
                for (dst, &src) in out.iter_mut().zip(clauses.iter()).take(usize::from(len)) {
                    *dst = f(src)?;
                }
                Ok(Self::AnyOf { clauses: out, len })
            }
        }
    }

    /// Match only the ability's own source permanent.
    #[must_use]
    pub const fn self_object() -> Self {
        Self::Clause(ObjectClause::any().self_object())
    }

    /// Match only the permanent currently enchanted, equipped, or fortified by the source.
    #[must_use]
    pub const fn attached_to_self(self) -> Self {
        map_const_clauses!(self, attached_to_self)
    }

    /// Match only the permanent recorded as chosen by the ability source.
    #[must_use]
    pub const fn chosen_by_source(self) -> Self {
        map_const_clauses!(self, chosen_by_source)
    }

    /// Require `kind` among the object's card types (conjunctive with `any_types`).
    #[must_use]
    pub const fn with_required_type(self, kind: CardType) -> Self {
        map_const_clauses!(self, required_type, kind)
    }

    /// Combine a filter with `SelfObject` (`self or <filter>`).
    #[must_use]
    pub const fn or_self(self) -> Self {
        match self {
            Self::Clause(a) => Self::Either(ObjectClause::any().self_object(), a),
            Self::Either(a, b) => Self::AnyOf {
                clauses: [ObjectClause::any().self_object(), a, b, ObjectClause::any()],
                len: 3,
            },
            Self::AnyOf { clauses, len } => {
                if len < 4 {
                    let mut out = [ObjectClause::any(); 4];
                    out[0] = ObjectClause::any().self_object();
                    let mut i = 0;
                    while i < len as usize {
                        out[i + 1] = clauses[i];
                        i += 1;
                    }
                    Self::AnyOf {
                        clauses: out,
                        len: len + 1,
                    }
                } else {
                    Self::AnyOf { clauses, len: 4 }
                }
            }
        }
    }

    /// Restrict to the ability's own source permanent while keeping existing predicates (e.g. creature).
    #[must_use]
    pub const fn of_self(self) -> Self {
        map_const_clauses!(self, self_object)
    }

    /// True when any clause of this filter requires `flag`.
    #[must_use]
    pub const fn has_flag(self, flag: ObjectFilterFlags) -> bool {
        const fn clause_has_flag(c: ObjectClause, flag: ObjectFilterFlags) -> bool {
            c.flags.contains(flag)
        }
        any_const_clause!(self, clause_has_flag, flag)
    }

    #[must_use]
    pub const fn from_clause(clause: ObjectClause) -> Self {
        Self::Clause(clause)
    }

    #[must_use]
    pub const fn either(first: ObjectClause, second: ObjectClause) -> Self {
        Self::Either(first, second)
    }

    #[must_use]
    pub const fn creature() -> Self {
        Self::Clause(ObjectClause::creature())
    }

    #[must_use]
    pub const fn artifact() -> Self {
        Self::Clause(ObjectClause::artifact())
    }

    #[must_use]
    pub const fn enchantment() -> Self {
        Self::Clause(ObjectClause::enchantment())
    }

    #[must_use]
    pub const fn land() -> Self {
        Self::Clause(ObjectClause::land())
    }

    #[must_use]
    pub const fn planeswalker() -> Self {
        Self::Clause(ObjectClause::planeswalker())
    }

    #[must_use]
    pub const fn instant() -> Self {
        Self::Clause(ObjectClause::instant())
    }

    #[must_use]
    pub const fn sorcery() -> Self {
        Self::Clause(ObjectClause::sorcery())
    }

    #[must_use]
    pub const fn permanent() -> Self {
        Self::Clause(ObjectClause::permanent())
    }

    #[must_use]
    pub const fn any_types(mask: CardTypeMask) -> Self {
        Self::Clause(ObjectClause::any().any_types(mask))
    }

    #[must_use]
    pub const fn artifact_or_enchantment() -> Self {
        Self::any_types(CardTypeMask::ARTIFACT.union(CardTypeMask::ENCHANTMENT))
    }

    #[must_use]
    pub const fn artifact_or_creature() -> Self {
        Self::any_types(CardTypeMask::ARTIFACT.union(CardTypeMask::CREATURE))
    }

    #[must_use]
    pub const fn artifact_or_land() -> Self {
        Self::any_types(CardTypeMask::ARTIFACT.union(CardTypeMask::LAND))
    }

    #[must_use]
    pub const fn creature_or_planeswalker() -> Self {
        Self::any_types(CardTypeMask::CREATURE.union(CardTypeMask::PLANESWALKER))
    }

    #[must_use]
    pub const fn creature_or_enchantment() -> Self {
        Self::any_types(CardTypeMask::CREATURE.union(CardTypeMask::ENCHANTMENT))
    }

    #[must_use]
    pub const fn creature_or_land() -> Self {
        Self::any_types(CardTypeMask::CREATURE.union(CardTypeMask::LAND))
    }

    #[must_use]
    pub const fn instant_or_sorcery() -> Self {
        Self::any_types(CardTypeMask::INSTANT.union(CardTypeMask::SORCERY))
    }

    #[must_use]
    pub const fn nonland() -> Self {
        Self::Clause(ObjectClause::any().nonland())
    }

    #[must_use]
    pub const fn noncreature() -> Self {
        Self::Clause(ObjectClause::any().noncreature())
    }

    #[must_use]
    pub const fn controlled(self) -> Self {
        map_const_clauses!(self, controlled)
    }

    #[must_use]
    pub const fn your_team(self) -> Self {
        map_const_clauses!(self, your_team)
    }

    #[must_use]
    pub const fn of_challenge_deck(self) -> Self {
        map_const_clauses!(self, of_challenge_deck)
    }

    #[must_use]
    pub const fn of_challenge_heroes(self) -> Self {
        map_const_clauses!(self, of_challenge_heroes)
    }

    #[must_use]
    pub const fn opposing(self) -> Self {
        map_const_clauses!(self, opposing)
    }

    #[must_use]
    pub const fn other_opposing(self) -> Self {
        map_const_clauses!(self, other_opposing)
    }

    #[must_use]
    pub const fn not_controlled(self) -> Self {
        map_const_clauses!(self, not_controlled)
    }

    #[must_use]
    pub const fn owned(self) -> Self {
        map_const_clauses!(self, owned)
    }

    #[must_use]
    pub const fn of_related_player(self) -> Self {
        map_const_clauses!(self, of_related_player)
    }

    #[must_use]
    pub const fn of_target_player(self) -> Self {
        map_const_clauses!(self, of_target_player)
    }

    #[must_use]
    pub const fn of_target_opponent(self) -> Self {
        map_const_clauses!(self, of_target_opponent)
    }

    #[must_use]
    pub const fn of_enchanted_player(self) -> Self {
        map_const_clauses!(self, of_enchanted_player)
    }

    #[must_use]
    pub const fn of_player(self, seat: SeatId) -> Self {
        map_const_clauses!(self, of_player, seat)
    }

    #[must_use]
    pub const fn with_owner(self, owner: ControllerFilter) -> Self {
        map_const_clauses!(self, with_owner, owner)
    }

    #[must_use]
    pub const fn legendary(self) -> Self {
        map_const_clauses!(self, legendary)
    }

    #[must_use]
    pub const fn nonlegendary(self) -> Self {
        map_const_clauses!(self, nonlegendary)
    }

    #[must_use]
    pub const fn nonenchantment(self) -> Self {
        map_const_clauses!(self, nonenchantment)
    }

    #[must_use]
    pub const fn nontoken(self) -> Self {
        map_const_clauses!(self, nontoken)
    }

    /// Match only token permanents.
    #[must_use]
    pub const fn token(self) -> Self {
        map_const_clauses!(self, token_only)
    }

    #[must_use]
    pub const fn tapped(self) -> Self {
        map_const_clauses!(self, tapped)
    }

    #[must_use]
    pub const fn untapped(self) -> Self {
        map_const_clauses!(self, untapped)
    }

    #[must_use]
    pub const fn attacking(self) -> Self {
        map_const_clauses!(self, combat, CombatFilter::Attacking)
    }

    #[must_use]
    pub const fn attacking_or_blocking(self) -> Self {
        map_const_clauses!(self, combat, CombatFilter::AttackingOrBlocking)
    }

    #[must_use]
    pub const fn with_keyword(self, keyword: KeywordAbility) -> Self {
        map_const_clauses!(self, with_keyword, keyword)
    }

    #[must_use]
    pub const fn without_keyword(self, keyword: KeywordAbility) -> Self {
        map_const_clauses!(self, without_keyword, keyword)
    }

    #[must_use]
    pub const fn with_toughness(self, toughness: ToughnessFilter) -> Self {
        map_const_clauses!(self, with_toughness, toughness)
    }

    #[must_use]
    pub const fn with_land_subtype(self, kind: LandType) -> Self {
        map_const_clauses!(self, with_land_subtype, kind)
    }

    #[must_use]
    pub const fn with_artifact_subtype(self, kind: ArtifactSubtype) -> Self {
        map_const_clauses!(self, with_artifact_subtype, kind)
    }

    #[must_use]
    pub const fn with_enchantment_subtype(self, kind: EnchantmentSubtype) -> Self {
        map_const_clauses!(self, with_enchantment_subtype, kind)
    }

    #[must_use]
    pub const fn with_planeswalker_subtype(self, kind: super::PlaneswalkerSubtype) -> Self {
        map_const_clauses!(self, with_planeswalker_subtype, kind)
    }

    #[must_use]
    pub const fn with_spell_subtype(self, kind: super::SpellSubtype) -> Self {
        map_const_clauses!(self, with_spell_subtype, kind)
    }

    #[must_use]
    pub const fn aura(self) -> Self {
        map_const_clauses!(self, aura)
    }

    #[must_use]
    pub const fn combat(self, combat: CombatFilter) -> Self {
        map_const_clauses!(self, combat, combat)
    }

    #[must_use]
    pub const fn with_flags(self, flags: ObjectFilterFlags) -> Self {
        map_const_clauses!(self, with_flags, flags)
    }

    #[must_use]
    pub const fn with_turn_history(self, history: ObjectTurnHistory) -> Self {
        map_const_clauses!(self, with_turn_history, history)
    }

    #[must_use]
    pub const fn with_graveyard_position(self, pos: GraveyardPositionFilter) -> Self {
        map_const_clauses!(self, with_graveyard_position, pos)
    }

    #[must_use]
    pub const fn with_dynamic_stat_bound(self, bound: DynamicStatBound) -> Self {
        map_const_clauses!(self, with_dynamic_stat_bound, bound)
    }

    #[must_use]
    pub const fn with_relation_predicate(self, pred: ObjectRelationPredicate) -> Self {
        map_const_clauses!(self, with_relation_predicate, pred)
    }

    #[must_use]
    pub const fn with_target_requirement(self, req: SpellTargetRequirement) -> Self {
        map_const_clauses!(self, with_target_requirement, req)
    }

    #[must_use]
    pub const fn with_targeted_by(self, filter: StackTargetedByFilter) -> Self {
        map_const_clauses!(self, with_targeted_by, filter)
    }

    #[must_use]
    pub const fn with_subtype(self, kind: CreatureTypeId) -> Self {
        map_const_clauses!(self, with_subtype, kind)
    }

    #[must_use]
    pub const fn without_subtype(self, kind: CreatureTypeId) -> Self {
        map_const_clauses!(self, without_subtype, kind)
    }

    #[must_use]
    pub const fn among_subtypes(self, kinds: [CreatureTypeId; 3]) -> Self {
        map_const_clauses!(self, among_subtypes, kinds)
    }

    #[must_use]
    pub const fn outside_subtypes(self, kinds: [CreatureTypeId; 3]) -> Self {
        map_const_clauses!(self, outside_subtypes, kinds)
    }

    #[must_use]
    pub const fn except_chosen_slot(self, slot: CreatureTypeSlot) -> Self {
        map_const_clauses!(self, except_chosen_slot, slot)
    }

    #[must_use]
    pub const fn of_chosen_slot(self, slot: CreatureTypeSlot) -> Self {
        map_const_clauses!(self, of_chosen_slot, slot)
    }

    #[must_use]
    pub const fn outside_named_slots(self) -> Self {
        map_const_clauses!(self, outside_named_slots)
    }

    #[must_use]
    pub const fn with_color(self, color: ObjectColorFilter) -> Self {
        map_const_clauses!(self, with_color, color)
    }

    #[must_use]
    pub const fn with_power(self, power: PowerFilter) -> Self {
        map_const_clauses!(self, with_power, power)
    }

    #[must_use]
    pub const fn with_mana_value(self, mv: ManaValueFilter) -> Self {
        map_const_clauses!(self, with_mana_value, mv)
    }

    #[must_use]
    pub const fn other_than_ability_source(self) -> Self {
        map_const_clauses!(self, other_than_ability_source)
    }

    #[must_use]
    pub const fn other_than_trigger_source(self) -> Self {
        map_const_clauses!(self, other_than_trigger_source)
    }

    #[must_use]
    pub const fn other_than(self, id: ObjectId) -> Self {
        map_const_clauses!(self, other_than, id)
    }

    #[must_use]
    pub const fn sharing_name_with_source(self) -> Self {
        map_const_clauses!(self, sharing_name_with_source)
    }

    #[must_use]
    pub const fn non_aura(self) -> Self {
        map_const_clauses!(self, non_aura)
    }

    #[must_use]
    pub const fn non_saga(self) -> Self {
        map_const_clauses!(self, non_saga)
    }

    #[must_use]
    pub const fn without_counters(self) -> Self {
        map_const_clauses!(self, without_counters)
    }

    #[must_use]
    pub const fn entered_this_turn(self) -> Self {
        map_const_clauses!(self, entered_this_turn)
    }

    #[must_use]
    pub const fn commander(self) -> Self {
        map_const_clauses!(self, commander)
    }

    /// Inspect up to the first two clauses contained in this filter.
    /// Prefer [`Self::iter_clauses`] when handling N-way `AnyOf` filters.
    #[must_use]
    pub const fn clauses(&self) -> (ObjectClause, Option<ObjectClause>) {
        match *self {
            Self::Clause(a) => (a, None),
            Self::Either(a, b) => (a, Some(b)),
            Self::AnyOf { clauses, len } => {
                (clauses[0], if len >= 2 { Some(clauses[1]) } else { None })
            }
        }
    }

    /// True if every clause guarantees a creature object.
    #[must_use]
    pub const fn guarantees_creature(self) -> bool {
        const fn ok(c: ObjectClause) -> bool {
            c.guarantees_creature()
        }
        all_const_clauses!(self, ok)
    }

    /// True if every clause only matches damageable permanents (creatures and/or planeswalkers).
    #[must_use]
    pub const fn guarantees_damageable(self) -> bool {
        const DAMAGEABLE: u32 =
            CardTypeMask::CREATURE.0 | CardTypeMask::PLANESWALKER.0 | CardTypeMask::BATTLE.0;
        const fn ok(c: ObjectClause) -> bool {
            !c.any_types.is_empty() && (c.any_types.0 & !DAMAGEABLE) == 0
        }
        all_const_clauses!(self, ok)
    }

    /// True if any clause can match an instant or sorcery card.
    #[must_use]
    pub const fn allows_instant_or_sorcery(self) -> bool {
        const fn allows(c: ObjectClause) -> bool {
            c.any_types.contains(CardType::Instant) || c.any_types.contains(CardType::Sorcery)
        }
        any_const_clause!(self, allows)
    }

    /// True if this filter specifically targets opposing permanents with even mana value.
    #[must_use]
    pub const fn is_opposing_even_mana_value(self) -> bool {
        matches!(
            self,
            Self::Clause(ObjectClause {
                controller: ControllerFilter::Opponent,
                mana_value: ManaValueFilter::Even,
                ..
            })
        )
    }

    /// True if this filter is a single clause matching any creature/planeswalker/nonland/etc.
    /// with an unbound ability-source exclusion that is allowed only in activated abilities
    /// (for example "target creature or other planeswalker").
    #[must_use]
    pub const fn is_creature_or_other_planeswalker(self) -> bool {
        matches!(
            self,
            Self::Either(
                ObjectClause { any_types: a, .. },
                ObjectClause {
                    any_types: b,
                    source_relation: SourceRelation::OtherThanTriggerSource | SourceRelation::OtherThanBound(_),
                    ..
                },
            ) if a.0 == CardTypeMask::CREATURE.0 && b.0 == CardTypeMask::PLANESWALKER.0
        )
    }

    /// True if any clause excludes the ability source directly.
    #[must_use]
    pub const fn excludes_ability_source(self) -> bool {
        const fn excludes(c: ObjectClause) -> bool {
            matches!(
                c.source_relation,
                SourceRelation::OtherThanAbilitySource
                    | SourceRelation::OtherThanAbilitySourceSharingName
                    | SourceRelation::OtherThanAbilitySourceAndAttachedHost
                    | SourceRelation::OtherThanAbilitySourceAndTriggerSubject
            )
        }
        any_const_clause!(self, excludes)
    }

    /// True if any clause carries an unbound trigger-source exclusion.
    #[must_use]
    pub const fn has_unbound_trigger_exclusion(self) -> bool {
        const fn has(c: ObjectClause) -> bool {
            matches!(c.source_relation, SourceRelation::OtherThanTriggerSource)
        }
        any_const_clause!(self, has)
    }

    /// True if any clause carries an already-bound permanent exclusion.
    #[must_use]
    pub const fn has_bound_exclusion(self) -> bool {
        const fn has(c: ObjectClause) -> bool {
            matches!(c.source_relation, SourceRelation::OtherThanBound(_))
        }
        any_const_clause!(self, has)
    }

    /// True if any clause requires sharing a name with the ability source.
    #[must_use]
    pub const fn requires_same_name_as_source(self) -> bool {
        const fn shares(c: ObjectClause) -> bool {
            matches!(
                c.source_relation,
                SourceRelation::SharingNameWithAbilitySource
                    | SourceRelation::OtherThanAbilitySourceSharingName
            )
        }
        any_const_clause!(self, shares)
    }

    /// Evaluate each X predicate against this candidate's current characteristics.
    /// The literal filter variants use small integers and cannot encode an announced
    /// value exactly. Keep every unrelated clause predicate for the normal matcher.
    pub(crate) fn for_target_x(
        self,
        x: &crate::RulesInteger,
        mana_value: Option<&crate::RulesInteger>,
        power: Option<&crate::RulesInteger>,
        toughness: Option<&crate::RulesInteger>,
    ) -> Option<Self> {
        use super::Comparison;
        macro_rules! test_stat {
            ($filter:ident, $field:expr, $value:expr) => {{
                let condition = match $field {
                    $filter::AtMostX => Some((Comparison::LessOrEqual, false)),
                    $filter::EqualX => Some((Comparison::Equal, false)),
                    $filter::AtLeastX => Some((Comparison::GreaterOrEqual, false)),
                    $filter::CompareAnchor {
                        op,
                        anchor: DynamicStatAnchor::ChosenX,
                    } => Some((op, false)),
                    $filter::CompareAnchor {
                        op,
                        anchor: DynamicStatAnchor::ChosenXPlusOne,
                    } => Some((op, true)),
                    _ => None,
                };
                if let Some((op, plus_one)) = condition {
                    let value = $value?;
                    let next;
                    let bound = if plus_one {
                        next = x.plus(&1.into());
                        &next
                    } else {
                        x
                    };
                    if !op.evaluate(value, bound) {
                        return None;
                    }
                    $field = $filter::Any;
                }
            }};
        }
        let mut surviving = [ObjectClause::any(); 4];
        let mut count = 0;
        for clause in self.iter_clauses().copied().filter_map(|mut clause| {
            test_stat!(PowerFilter, clause.power, power);
            test_stat!(ToughnessFilter, clause.toughness, toughness);
            test_stat!(ManaValueFilter, clause.mana_value, mana_value);
            Some(clause)
        }) {
            surviving[count] = clause;
            count += 1;
        }
        Self::any_of(&surviving[..count])
    }

    /// True if any clause binds power to the announced X.
    #[must_use]
    pub const fn has_power_at_most_x(self) -> bool {
        const fn has_x(c: ObjectClause) -> bool {
            matches!(
                c.power,
                PowerFilter::AtMostX
                    | PowerFilter::EqualX
                    | PowerFilter::AtLeastX
                    | PowerFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::ChosenX,
                        ..
                    }
            ) || matches!(
                c.toughness,
                ToughnessFilter::AtMostX
                    | ToughnessFilter::EqualX
                    | ToughnessFilter::AtLeastX
                    | ToughnessFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::ChosenX,
                        ..
                    }
            )
        }
        any_const_clause!(self, has_x)
    }

    /// Replace X-bound power/toughness predicates with a concrete bound.
    #[must_use]
    pub const fn bind_power_at_most_x(self, value: u16) -> Self {
        const fn bind(mut clause: ObjectClause, value: u16) -> ObjectClause {
            let signed = if value > i16::MAX as u16 {
                i16::MAX
            } else {
                value as i16
            };
            clause.power = match clause.power {
                PowerFilter::AtMostX => PowerFilter::AtMost(signed),
                PowerFilter::EqualX => PowerFilter::Equal(signed),
                PowerFilter::AtLeastX => PowerFilter::AtLeast(signed),
                PowerFilter::CompareAnchor {
                    op,
                    anchor: DynamicStatAnchor::ChosenX,
                } => match op {
                    super::Comparison::LessOrEqual => PowerFilter::AtMost(signed),
                    super::Comparison::Equal => PowerFilter::Equal(signed),
                    super::Comparison::GreaterOrEqual => PowerFilter::AtLeast(signed),
                    super::Comparison::Less => PowerFilter::AtMost(signed.saturating_sub(1)),
                    super::Comparison::Greater => PowerFilter::AtLeast(signed.saturating_add(1)),
                    super::Comparison::NotEqual | super::Comparison::IsPrime => clause.power,
                },
                other => other,
            };
            clause.toughness = match clause.toughness {
                ToughnessFilter::AtMostX => ToughnessFilter::AtMost(value),
                ToughnessFilter::EqualX => ToughnessFilter::Equal(signed),
                ToughnessFilter::AtLeastX => ToughnessFilter::AtLeast(signed),
                ToughnessFilter::CompareAnchor {
                    op,
                    anchor: DynamicStatAnchor::ChosenX,
                } => match op {
                    super::Comparison::LessOrEqual => ToughnessFilter::AtMost(value),
                    super::Comparison::Equal => ToughnessFilter::Equal(signed),
                    super::Comparison::GreaterOrEqual => ToughnessFilter::AtLeast(signed),
                    super::Comparison::Less => ToughnessFilter::AtMost(value.saturating_sub(1)),
                    super::Comparison::Greater => {
                        ToughnessFilter::AtLeast(signed.saturating_add(1))
                    }
                    super::Comparison::NotEqual | super::Comparison::IsPrime => clause.toughness,
                },
                other => other,
            };
            clause
        }
        map_const_fn!(self, bind, value)
    }

    /// True if any clause binds mana value to the announced X.
    #[must_use]
    pub const fn has_mana_value_at_most_x(self) -> bool {
        const fn has_x(c: ObjectClause) -> bool {
            matches!(
                c.mana_value,
                ManaValueFilter::AtMostX
                    | ManaValueFilter::EqualX
                    | ManaValueFilter::AtLeastX
                    | ManaValueFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::ChosenX,
                        ..
                    }
            )
        }
        any_const_clause!(self, has_x)
    }

    /// Replace X-bound mana value predicates with a concrete bound.
    #[must_use]
    pub const fn bind_mana_value_at_most_x(self, value: u32) -> Self {
        const fn bind(mut clause: ObjectClause, value: u32) -> ObjectClause {
            clause.mana_value = match clause.mana_value {
                ManaValueFilter::AtMostX => ManaValueFilter::AtMost(value),
                ManaValueFilter::EqualX => ManaValueFilter::Equal(value),
                ManaValueFilter::AtLeastX => ManaValueFilter::AtLeast(value),
                ManaValueFilter::CompareAnchor {
                    op,
                    anchor: DynamicStatAnchor::ChosenX,
                } => match op {
                    super::Comparison::LessOrEqual => ManaValueFilter::AtMost(value),
                    super::Comparison::Equal => ManaValueFilter::Equal(value),
                    super::Comparison::GreaterOrEqual => ManaValueFilter::AtLeast(value),
                    super::Comparison::Less => ManaValueFilter::AtMost(value.saturating_sub(1)),
                    super::Comparison::Greater => ManaValueFilter::AtLeast(value.saturating_add(1)),
                    super::Comparison::NotEqual | super::Comparison::IsPrime => clause.mana_value,
                },
                other => other,
            };
            clause
        }
        map_const_fn!(self, bind, value)
    }

    /// True if any clause references an unbound related player.
    #[must_use]
    pub const fn has_related_player(self) -> bool {
        const fn has_rp(c: ObjectClause) -> bool {
            matches!(
                c.controller,
                ControllerFilter::RelatedPlayer
                    | ControllerFilter::OpponentOf(None)
                    | ControllerFilter::OtherOpponent
                    | ControllerFilter::ChallengeDeck
                    | ControllerFilter::ChallengeHeroes
            ) || matches!(
                c.owner,
                ControllerFilter::RelatedPlayer
                    | ControllerFilter::OpponentOf(None)
                    | ControllerFilter::OtherOpponent
                    | ControllerFilter::ChallengeDeck
                    | ControllerFilter::ChallengeHeroes
            ) || c
                .flags
                .contains(ObjectFilterFlags::COULD_BE_TARGETED_BY_TRIGGERING_SPELL)
        }
        any_const_clause!(self, has_rp)
    }

    /// True if any clause filters by the resolving spell or ability's targeted player/opponent.
    #[must_use]
    pub const fn has_target_player(self) -> bool {
        const fn is_tp(c: ObjectClause) -> bool {
            matches!(
                c.controller,
                ControllerFilter::TargetPlayer
                    | ControllerFilter::TargetOpponent
                    | ControllerFilter::TargetPlayersTeam
            ) || matches!(
                c.owner,
                ControllerFilter::TargetPlayer
                    | ControllerFilter::TargetOpponent
                    | ControllerFilter::TargetPlayersTeam
            )
        }
        any_const_clause!(self, is_tp)
    }

    /// True if any clause references `ControllerFilter::DefendingPlayer`.
    #[must_use]
    pub const fn has_defending_player(self) -> bool {
        const fn is_dp(c: ObjectClause) -> bool {
            matches!(c.controller, ControllerFilter::DefendingPlayer)
                || matches!(c.owner, ControllerFilter::DefendingPlayer)
        }
        any_const_clause!(self, is_dp)
    }

    /// True if any clause references `ControllerFilter::ActivePlayer`.
    #[must_use]
    pub const fn has_active_player(self) -> bool {
        const fn is_ap(c: ObjectClause) -> bool {
            matches!(c.controller, ControllerFilter::ActivePlayer)
                || matches!(c.owner, ControllerFilter::ActivePlayer)
        }
        any_const_clause!(self, is_ap)
    }

    /// True if any clause references the `ControllerFilter` corresponding to `role`.
    #[must_use]
    pub const fn has_resolving_player_role(self, role: super::ResolvingPlayer) -> bool {
        match role {
            super::ResolvingPlayer::DefendingPlayer => self.has_defending_player(),
            super::ResolvingPlayer::ActivePlayer => self.has_active_player(),
            _ => false,
        }
    }

    /// True if any clause references `ControllerFilter::FirstTargetController`.
    #[must_use]
    pub const fn uses_first_target_controller(self) -> bool {
        const fn uses_ftc(c: ObjectClause) -> bool {
            matches!(c.controller, ControllerFilter::FirstTargetController)
                || matches!(c.owner, ControllerFilter::FirstTargetController)
        }
        any_const_clause!(self, uses_ftc)
    }

    /// Bind `ControllerFilter::ActivePlayer` to a concrete player seat.
    #[must_use]
    pub const fn bind_active_player(self, seat: SeatId) -> Self {
        const fn bind(mut c: ObjectClause, seat: SeatId) -> ObjectClause {
            if matches!(c.controller, ControllerFilter::ActivePlayer) {
                c.controller = ControllerFilter::Player(seat);
            }
            if matches!(c.owner, ControllerFilter::ActivePlayer) {
                c.owner = ControllerFilter::Player(seat);
            }
            c
        }
        map_const_fn!(self, bind, seat)
    }

    /// Bind `ControllerFilter::DefendingPlayer` to a concrete player seat.
    #[must_use]
    pub const fn bind_defending_player(self, seat: SeatId) -> Self {
        const fn bind(mut c: ObjectClause, seat: SeatId) -> ObjectClause {
            if matches!(c.controller, ControllerFilter::DefendingPlayer) {
                c.controller = ControllerFilter::Player(seat);
            }
            if matches!(c.owner, ControllerFilter::DefendingPlayer) {
                c.owner = ControllerFilter::Player(seat);
            }
            c
        }
        map_const_fn!(self, bind, seat)
    }

    /// Bind `ControllerFilter::FirstTargetController` to a concrete player seat.
    #[must_use]
    pub const fn bind_first_target_controller(self, seat: SeatId) -> Self {
        const fn bind(mut c: ObjectClause, seat: SeatId) -> ObjectClause {
            if matches!(c.controller, ControllerFilter::FirstTargetController) {
                c.controller = ControllerFilter::Player(seat);
            }
            if matches!(c.owner, ControllerFilter::FirstTargetController) {
                c.owner = ControllerFilter::Player(seat);
            }
            c
        }
        map_const_fn!(self, bind, seat)
    }

    /// True if any clause dynamically compares power, toughness, or mana value against the resolving target permanent,
    /// or references the first target permanent's controller.
    #[must_use]
    pub const fn uses_target_permanent(self) -> bool {
        const fn clause_uses(c: ObjectClause) -> bool {
            matches!(c.controller, ControllerFilter::FirstTargetController)
                || matches!(c.owner, ControllerFilter::FirstTargetController)
                || c.flags
                    .contains(ObjectFilterFlags::SHARES_COLOR_WITH_TARGET)
                || c.flags
                    .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TARGET)
                || c.flags
                    .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TARGET)
                || c.flags.contains(ObjectFilterFlags::SAME_NAME_AS_TARGET)
                || c.flags.contains(ObjectFilterFlags::ATTACHED_TO_TARGET)
                || c.flags.contains(ObjectFilterFlags::OTHER_THAN_TARGET)
                || c.flags.contains(ObjectFilterFlags::EXCLUDE_TARGET)
                || c.flags
                    .contains(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN)
                || c.flags
                    .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_TARGET_THIS_TURN)
                || matches!(
                    c.combat,
                    CombatFilter::BlockingTarget
                        | CombatFilter::BlockedByTarget
                        | CombatFilter::BlockingOrBlockedByTarget
                )
                || matches!(
                    c.power,
                    PowerFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::TargetPower
                            | DynamicStatAnchor::TargetToughness
                            | DynamicStatAnchor::TargetManaValue,
                        ..
                    }
                )
                || matches!(
                    c.toughness,
                    ToughnessFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::TargetPower
                            | DynamicStatAnchor::TargetToughness
                            | DynamicStatAnchor::TargetManaValue,
                        ..
                    }
                )
                || matches!(
                    c.mana_value,
                    ManaValueFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::TargetPower
                            | DynamicStatAnchor::TargetToughness
                            | DynamicStatAnchor::TargetManaValue,
                        ..
                    }
                )
        }
        any_const_clause!(self, clause_uses)
    }

    /// True if every target reference in this filter can resolve against a spell on the stack
    /// (color, card type, creature type, name, or mana value; no battlefield-only combat/attachment/P/T).
    #[must_use]
    pub const fn target_compatible_with_spell(self) -> bool {
        const fn clause_ok(c: ObjectClause) -> bool {
            !matches!(c.controller, ControllerFilter::FirstTargetController)
                && !matches!(c.owner, ControllerFilter::FirstTargetController)
                && !c.flags.contains(ObjectFilterFlags::ATTACHED_TO_TARGET)
                && !matches!(
                    c.combat,
                    CombatFilter::BlockingTarget
                        | CombatFilter::BlockedByTarget
                        | CombatFilter::BlockingOrBlockedByTarget
                )
                && !matches!(
                    c.power,
                    PowerFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::TargetPower | DynamicStatAnchor::TargetToughness,
                        ..
                    }
                )
                && !matches!(
                    c.toughness,
                    ToughnessFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::TargetPower | DynamicStatAnchor::TargetToughness,
                        ..
                    }
                )
                && !matches!(
                    c.mana_value,
                    ManaValueFilter::CompareAnchor {
                        anchor: DynamicStatAnchor::TargetPower | DynamicStatAnchor::TargetToughness,
                        ..
                    }
                )
        }
        all_const_clauses!(self, clause_ok)
    }

    /// Resolve `DynamicStatAnchor::TargetPower` clauses into concrete static bounds for group selection.
    #[must_use]
    pub fn bind_target_power(self, target_power: i64) -> Self {
        let bind_power = |pf: PowerFilter| -> PowerFilter {
            let PowerFilter::CompareAnchor {
                op,
                anchor: DynamicStatAnchor::TargetPower,
            } = pf
            else {
                return pf;
            };
            match op {
                super::Comparison::Equal => {
                    PowerFilter::Equal(i16::try_from(target_power).unwrap_or(i16::MAX))
                }
                super::Comparison::Less => {
                    let max = target_power.saturating_sub(1);
                    PowerFilter::AtMost(i16::try_from(max).unwrap_or(if max < 0 {
                        i16::MIN
                    } else {
                        i16::MAX
                    }))
                }
                super::Comparison::LessOrEqual => PowerFilter::AtMost(
                    i16::try_from(target_power).unwrap_or(if target_power < 0 {
                        i16::MIN
                    } else {
                        i16::MAX
                    }),
                ),
                super::Comparison::Greater => PowerFilter::AtLeast(
                    i16::try_from(target_power.saturating_add(1)).unwrap_or(i16::MAX),
                ),
                super::Comparison::GreaterOrEqual => {
                    PowerFilter::AtLeast(i16::try_from(target_power).unwrap_or(i16::MAX))
                }
                super::Comparison::NotEqual | super::Comparison::IsPrime => pf,
            }
        };
        let bind_toughness = |tf: ToughnessFilter| -> ToughnessFilter {
            let ToughnessFilter::CompareAnchor {
                op,
                anchor: DynamicStatAnchor::TargetPower,
            } = tf
            else {
                return tf;
            };
            match op {
                super::Comparison::Equal => {
                    ToughnessFilter::Equal(i16::try_from(target_power).unwrap_or(i16::MAX))
                }
                super::Comparison::Less => {
                    let max = target_power.saturating_sub(1);
                    if max < 0 {
                        ToughnessFilter::Equal(i16::MIN)
                    } else {
                        ToughnessFilter::AtMost(u16::try_from(max).unwrap_or(u16::MAX))
                    }
                }
                super::Comparison::LessOrEqual => {
                    if target_power < 0 {
                        ToughnessFilter::Equal(i16::MIN)
                    } else {
                        ToughnessFilter::AtMost(u16::try_from(target_power).unwrap_or(u16::MAX))
                    }
                }
                super::Comparison::Greater => ToughnessFilter::AtLeast(
                    i16::try_from(target_power.saturating_add(1)).unwrap_or(i16::MAX),
                ),
                super::Comparison::GreaterOrEqual => {
                    ToughnessFilter::AtLeast(i16::try_from(target_power).unwrap_or(i16::MAX))
                }
                super::Comparison::NotEqual | super::Comparison::IsPrime => tf,
            }
        };
        let bind_mv = |mf: ManaValueFilter| -> ManaValueFilter {
            let ManaValueFilter::CompareAnchor {
                op,
                anchor: DynamicStatAnchor::TargetPower,
            } = mf
            else {
                return mf;
            };
            match op {
                super::Comparison::Equal => {
                    ManaValueFilter::Equal(u32::try_from(target_power.max(0)).unwrap_or(u32::MAX))
                }
                super::Comparison::Less => {
                    let max = target_power.saturating_sub(1);
                    if max < 0 {
                        ManaValueFilter::AtLeast(u32::MAX)
                    } else {
                        ManaValueFilter::AtMost(u32::try_from(max).unwrap_or(u32::MAX))
                    }
                }
                super::Comparison::LessOrEqual => {
                    if target_power < 0 {
                        ManaValueFilter::AtLeast(u32::MAX)
                    } else {
                        ManaValueFilter::AtMost(u32::try_from(target_power).unwrap_or(u32::MAX))
                    }
                }
                super::Comparison::Greater => ManaValueFilter::AtLeast(
                    u32::try_from(target_power.saturating_add(1).max(0)).unwrap_or(u32::MAX),
                ),
                super::Comparison::GreaterOrEqual => {
                    ManaValueFilter::AtLeast(u32::try_from(target_power.max(0)).unwrap_or(u32::MAX))
                }
                super::Comparison::NotEqual | super::Comparison::IsPrime => mf,
            }
        };
        self.map_clauses(|mut c| {
            c.power = bind_power(c.power);
            c.toughness = bind_toughness(c.toughness);
            c.mana_value = bind_mv(c.mana_value);
            c
        })
    }

    /// Bind `ControllerFilter::TargetPlayer` / `TargetOpponent` to a concrete player seat.
    #[must_use]
    pub const fn bind_target_player(self, seat: SeatId) -> Self {
        const fn bind(mut c: ObjectClause, seat: SeatId) -> ObjectClause {
            if matches!(
                c.controller,
                ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent
            ) {
                c.controller = ControllerFilter::Player(seat);
            }
            if matches!(
                c.owner,
                ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent
            ) {
                c.owner = ControllerFilter::Player(seat);
            }
            c
        }
        map_const_fn!(self, bind, seat)
    }

    /// True if any clause references a concrete player seat.
    #[must_use]
    pub const fn has_concrete_player(self) -> bool {
        const fn has_cp(c: ObjectClause) -> bool {
            matches!(
                c.controller,
                ControllerFilter::Player(_) | ControllerFilter::OpponentOf(Some(_))
            ) || matches!(
                c.owner,
                ControllerFilter::Player(_) | ControllerFilter::OpponentOf(Some(_))
            )
        }
        any_const_clause!(self, has_cp)
    }

    /// Return the chosen creature-type slot referenced by this filter, if any.
    #[must_use]
    pub const fn chosen_type_slot(self) -> Option<CreatureTypeSlot> {
        const fn slot_of(c: ObjectClause) -> Option<CreatureTypeSlot> {
            match c.subtypes {
                SubtypeFilter::ExceptChosenSlot(slot) | SubtypeFilter::MatchesChosenSlot(slot) => {
                    Some(slot)
                }
                _ => None,
            }
        }
        match self {
            Self::Clause(a) => slot_of(a),
            Self::Either(a, b) => match slot_of(a) {
                Some(slot) => Some(slot),
                None => slot_of(b),
            },
            Self::AnyOf { clauses, len } => {
                let len = match len {
                    0..=4 => len,
                    _ => 4,
                };
                let mut i = 0;
                while i < len as usize {
                    if let Some(slot) = slot_of(clauses[i]) {
                        return Some(slot);
                    }
                    i += 1;
                }
                None
            }
        }
    }

    /// Replace `SubtypeFilter::MatchesChosenSlot` with a concrete creature subtype.
    #[must_use]
    pub fn bind_matching_chosen_slot(self, slot: CreatureTypeSlot, kind: CreatureTypeId) -> Self {
        self.map_clauses(|mut clause| {
            if let SubtypeFilter::MatchesChosenSlot(current) = clause.subtypes
                && current == slot
            {
                clause.subtypes = SubtypeFilter::Has(kind);
            }
            clause
        })
    }

    /// True if this filter excludes all creature types named during resolution.
    #[must_use]
    pub const fn uses_outside_named_slots(self) -> bool {
        const fn uses(c: ObjectClause) -> bool {
            matches!(c.subtypes, SubtypeFilter::OutsideNamedSlots)
        }
        any_const_clause!(self, uses)
    }

    /// Bind unbound trigger/ability source exclusions to `source`.
    #[must_use]
    pub const fn with_ability_source(self, source: ObjectId) -> Self {
        map_const_clauses!(self, with_ability_source, source)
    }

    /// Bind `ControllerFilter::RelatedPlayer` to a concrete player seat.
    #[must_use]
    pub const fn bind_related_player(self, seat: SeatId) -> Self {
        map_const_clauses!(self, bind_related_player, seat)
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        fn rewrite_clause(c: &mut ObjectClause, from: CreatureTypeId, to: CreatureTypeId) {
            c.subtypes.rewrite(from, to);
            if let PowerFilter::CompareAnchor { anchor, .. } = &mut c.power {
                anchor.rewrite(from, to);
            }
            if let ToughnessFilter::CompareAnchor { anchor, .. } = &mut c.toughness {
                anchor.rewrite(from, to);
            }
            if let ManaValueFilter::CompareAnchor { anchor, .. } = &mut c.mana_value {
                anchor.rewrite(from, to);
            }
            if let Some(bound) = &mut c.dynamic_stat_bound {
                if let FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(ct) =
                    &mut bound.stat
                    && *ct == from
                {
                    *ct = to;
                }
                bound.value.rewrite(from, to);
            }
            if let Some(att) = &mut c.attached_host
                && let Some(SingleSubtype::Creature(ct)) = &mut att.subtype
                && *ct == from
            {
                *ct = to;
            }
        }
        match self {
            Self::Clause(a) => rewrite_clause(a, from, to),
            Self::Either(a, b) => {
                rewrite_clause(a, from, to);
                rewrite_clause(b, from, to);
            }
            Self::AnyOf { clauses, len } => {
                let n = usize::from(*len).min(4);
                for clause in &mut clauses[..n] {
                    rewrite_clause(clause, from, to);
                }
            }
        }
    }

    /// Rewrite color words in this filter's color predicates (CR 612.2 / Layer 3).
    /// When `from` is `None`, every color word is replaced with `to` (Swirl the Mists).
    pub(crate) fn rewrite_color_word(&mut self, from: Option<Color>, to: Color) {
        fn rewrite_mask(mask: &mut ColorMask, from: Option<Color>, to: Color) {
            if mask.is_empty() {
                return;
            }
            match from {
                Some(f) => {
                    let f_bit = ColorMask::from_color(f).0;
                    if (mask.0 & f_bit) != 0 {
                        mask.0 = (mask.0 & !f_bit) | ColorMask::from_color(to).0;
                    }
                }
                None => {
                    *mask = ColorMask::from_color(to);
                }
            }
        }
        fn rewrite_color_filter(cf: &mut ObjectColorFilter, from: Option<Color>, to: Color) {
            if let ObjectColorFilter::Mask { any_of, none_of } = cf {
                rewrite_mask(any_of, from, to);
                rewrite_mask(none_of, from, to);
            }
        }
        fn rewrite_clause(c: &mut ObjectClause, from: Option<Color>, to: Color) {
            rewrite_color_filter(&mut c.color, from, to);
            if let Some(exact) = &mut c.exact_colors {
                rewrite_mask(exact, from, to);
            }
            if let Some(att) = &mut c.attached_host {
                rewrite_color_filter(&mut att.color, from, to);
            }
        }
        match self {
            Self::Clause(a) => rewrite_clause(a, from, to),
            Self::Either(a, b) => {
                rewrite_clause(a, from, to);
                rewrite_clause(b, from, to);
            }
            Self::AnyOf { clauses, len } => {
                let n = usize::from(*len).min(4);
                for clause in &mut clauses[..n] {
                    rewrite_clause(clause, from, to);
                }
            }
        }
    }

    /// Validate that every referenced creature subtype belongs to `vocabulary`.
    pub(crate) fn validate_vocabulary(
        self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        fn check_clause(
            c: ObjectClause,
            vocabulary: &CreatureTypeVocabulary,
        ) -> Result<(), DefinitionError> {
            c.subtypes.validate_vocabulary(vocabulary)?;
            if let PowerFilter::CompareAnchor { anchor, .. } = c.power {
                anchor.validate_vocabulary(vocabulary)?;
            }
            if let ToughnessFilter::CompareAnchor { anchor, .. } = c.toughness {
                anchor.validate_vocabulary(vocabulary)?;
            }
            if let ManaValueFilter::CompareAnchor { anchor, .. } = c.mana_value {
                anchor.validate_vocabulary(vocabulary)?;
            }
            if let Some(bound) = c.dynamic_stat_bound {
                if let FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(ct) = bound.stat
                    && vocabulary.label(ct).is_none()
                {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                bound.value.validate_vocabulary(vocabulary)?;
            }
            if let Some(att) = c.attached_host
                && let Some(SingleSubtype::Creature(ct)) = att.subtype
                && vocabulary.label(ct).is_none()
            {
                return Err(DefinitionError::ForeignCreatureType);
            }
            Ok(())
        }
        for &clause in self.iter_clauses() {
            check_clause(clause, vocabulary)?;
        }
        Ok(())
    }

    /// Players whose permanents are scanned by a whole-group zone action.
    #[must_use]
    pub const fn affected_players(self) -> AffectedPlayers {
        let controller = match self {
            Self::Clause(a) => a.controller,
            Self::Either(a, _) => a.controller,
            Self::AnyOf { clauses, len } => {
                if len == 0 {
                    ControllerFilter::Any
                } else {
                    clauses[0].controller
                }
            }
        };
        match controller {
            ControllerFilter::NotYou => AffectedPlayers::EachOtherPlayer,
            ControllerFilter::Opponent => AffectedPlayers::EachOpponent,
            ControllerFilter::You => AffectedPlayers::One(super::ResolvingPlayer::Controller),
            ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent => {
                AffectedPlayers::One(super::ResolvingPlayer::TargetPlayer)
            }
            ControllerFilter::EnchantedPlayer => {
                AffectedPlayers::One(super::ResolvingPlayer::EnchantedPlayer)
            }
            _ => AffectedPlayers::EachPlayer,
        }
    }

    /// Evaluate the non-relational characteristics of `self` against `p`.
    #[must_use]
    pub fn matches_static_characteristics(
        self,
        p: &crate::characteristics::ObjectCharacteristics,
        excluded_subtypes: &BTreeSet<CreatureTypeId>,
        mana_value: impl FnOnce() -> Option<spellwake_contracts::RulesInteger>,
    ) -> bool {
        let mut provider = Some(mana_value);
        let mut cached: Option<Option<spellwake_contracts::RulesInteger>> = None;
        let mut get_mv = || {
            cached
                .get_or_insert_with(|| provider.take().and_then(|f| f()))
                .clone()
        };
        self.any_clause(|&clause| {
            clause.matches_static_characteristics(p, excluded_subtypes, &mut get_mv)
        })
    }

    /// Evaluate card-type predicates alone (used for spell copies with only copiable card types).
    #[must_use]
    pub fn matches_card_types_only(self, types: &BTreeSet<CardType>) -> bool {
        fn clause_ok(c: ObjectClause, types: &BTreeSet<CardType>) -> bool {
            if c.subtypes != SubtypeFilter::Any
                || c.color != ObjectColorFilter::Any
                || !c.required_supertypes.is_empty()
                || !c.forbidden_supertypes.is_empty()
                || c.power != PowerFilter::Any
                || c.toughness != ToughnessFilter::Any
                || c.mana_value != ManaValueFilter::Any
                || c.combat != CombatFilter::Any
                || c.tapped.is_some()
                || c.token.is_some()
                || c.keyword.is_some()
                || c.has_forbidden_keyword()
                || c.flags.contains(ObjectFilterFlags::HISTORIC)
                || c.flags.contains(ObjectFilterFlags::NON_HISTORIC)
                || c.flags.contains(ObjectFilterFlags::HAS_ADVENTURE)
                || c.flags.contains(ObjectFilterFlags::HAS_X_IN_COST)
                || c.flags.contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST)
                || c.required_counter_kind.is_some()
                || c.forbidden_counter_kind.is_some()
                || c.name_or_draft.is_some()
                || c.name_contains.is_some()
                || c.min_creature_types.is_some()
                || c.bound_color_filter.is_some()
                || c.bound_relation.is_some()
                || c.controller_controls_land_type.is_some()
                || c.turn_history.is_some()
                || c.graveyard_position.is_some()
                || c.required_sticker_kind.is_some()
                || c.dynamic_stat_bound.is_some()
                || c.relation_predicate.is_some()
                || c.target_requirement.is_some()
                || c.targeted_by.is_some()
                || c.attached_host.is_some()
                || c.counter_put_not_removed_by_source.is_some()
                || c.originally_printed_in_expansion.is_some()
                || c.mana_cost_payable_by_spent_x
                || c.name_rule.is_some()
                || c.creature_size.is_some()
                || c.printing.is_some()
                || c.tabletop.is_some()
                || !c.extra_flags.is_empty()
            {
                return false;
            }
            c.any_types.matches_any(types)
                && c.required_types.matches_all(types)
                && c.forbidden_types.matches_none(types)
        }
        self.any_clause(|&clause| clause_ok(clause, types))
    }

    /// Evaluate static spell predicates (types, supertypes, subtypes, color, historic) against a cast appearance.
    #[must_use]
    pub fn matches_spell_appearance(self, spell: &crate::occurrence::SupportedAppearance) -> bool {
        fn clause_ok(c: ObjectClause, spell: &crate::occurrence::SupportedAppearance) -> bool {
            if !c.any_types.matches_any(&spell.types)
                || !c.required_types.matches_all(&spell.types)
                || !c.forbidden_types.matches_none(&spell.types)
            {
                return false;
            }
            if !c.required_supertypes.matches_all(&spell.current_supertypes)
                || !c
                    .forbidden_supertypes
                    .matches_none(&spell.current_supertypes)
            {
                return false;
            }
            let is_historic = spell.types.contains(&CardType::Artifact)
                || spell.current_supertypes.contains(&Supertype::Legendary)
                || spell
                    .enchantment_subtypes
                    .contains(&EnchantmentSubtype::Saga);
            if c.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
                && !spell
                    .battlefield_counters
                    .as_ref()
                    .is_some_and(|counters| counters.minus_one.is_positive())
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::KICKED) && spell.kicker_choices.is_empty() {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::RENOWNED) && !spell.renowned {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SADDLED) && !spell.saddled {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::MONSTROUS) && !spell.monstrous {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SUSPECTED) && !spell.suspected {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::GOADED) && !spell.goaded {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SOLVED) && !spell.solved {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::PREPARED) && !spell.prepared {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::EXERTED) && !spell.exerted {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_ADVENTURE) && !spell.has_adventure {
                return false;
            }
            if !spell.printed_text.matches_non_static_keyword_flags(c.flags) {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_X_IN_COST) && !spell.has_x_in_cost {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST)
                && !spell.has_phyrexian_in_cost
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_TOXIC) && !spell.has_toxic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NO_ABILITIES) && !spell.has_no_abilities {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::COMMANDER_ONLY)
                && spell.commander_owner.is_none()
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NOT_COMMANDER) && spell.commander_owner.is_some()
            {
                return false;
            }
            if let Some(exact) = c.exact_name()
                && !exact.matches_exact_names(&spell.current_names)
            {
                return false;
            }
            if let Some(substr) = c.name_contains
                && !substr.matches_names(&spell.current_names)
            {
                return false;
            }
            if let Some(expansion) = c.originally_printed_in_expansion
                && !expansion.matches_object_names(&spell.current_names)
            {
                return false;
            }
            if let Some(name_rule) = c.name_rule
                && !name_rule
                    .matches_static(&spell.current_names)
                    .unwrap_or(false)
            {
                return false;
            }
            if let Some(size) = c.creature_size {
                let Some(pt) = spell.current_power_toughness.as_ref() else {
                    return false;
                };
                if !size.matches_pt(&pt.power, &pt.toughness) {
                    return false;
                }
            }
            if c.required_counter_kind.is_some() || c.forbidden_counter_kind.is_some() {
                return false;
            }
            if !c.color.matches(&spell.colors) {
                return false;
            }
            let mana_value_ok = match c.mana_value {
                ManaValueFilter::Any => true,
                ManaValueFilter::AtMost(max) => spell.mana_value <= i64::from(max).into(),
                ManaValueFilter::AtLeast(min) => spell.mana_value >= i64::from(min).into(),
                ManaValueFilter::Equal(exact) => spell.mana_value == i64::from(exact).into(),
                ManaValueFilter::Even => {
                    spell.mana_value.nonnegative_half_rounded_up()
                        == spell.mana_value.nonnegative_half_rounded_down()
                }
                ManaValueFilter::Odd => {
                    spell.mana_value.nonnegative_half_rounded_up()
                        != spell.mana_value.nonnegative_half_rounded_down()
                }
                ManaValueFilter::AtMostX
                | ManaValueFilter::EqualX
                | ManaValueFilter::AtLeastX
                | ManaValueFilter::CompareAnchor { .. }
                | ManaValueFilter::ExactGenericOnly { .. } => false,
            };
            if !mana_value_ok {
                return false;
            }
            let is_aura = spell
                .enchantment_subtypes
                .contains(&EnchantmentSubtype::Aura);
            c.subtypes
                .matches_sets(
                    &spell.creature_subtypes,
                    &spell.land_subtypes,
                    &spell.artifact_subtypes,
                    &spell.enchantment_subtypes,
                    &spell.planeswalker_subtypes,
                    &spell.spell_subtypes,
                    is_aura,
                )
                .unwrap_or(false)
        }
        self.any_clause(|&clause| clause_ok(clause, spell))
    }

    /// Evaluate `self` against a trigger-time [`crate::occurrence::SupportedAppearance`].
    #[must_use]
    pub fn matches_appearance(
        self,
        source: &crate::occurrence::SupportedAppearance,
        controller: SeatId,
        object: &crate::occurrence::SupportedAppearance,
    ) -> bool {
        self.matches_appearance_with_teams(
            source,
            controller,
            object,
            &std::collections::BTreeMap::new(),
        )
    }

    /// Evaluate `self` against a trigger-time [`crate::occurrence::SupportedAppearance`]
    /// with 2HG team awareness (`seat_teams`).
    #[must_use]
    pub fn matches_appearance_with_teams(
        self,
        source: &crate::occurrence::SupportedAppearance,
        controller: SeatId,
        object: &crate::occurrence::SupportedAppearance,
        seat_teams: &std::collections::BTreeMap<SeatId, crate::variants::TeamId>,
    ) -> bool {
        fn clause_ok(
            c: ObjectClause,
            source: &crate::occurrence::SupportedAppearance,
            controller: SeatId,
            object: &crate::occurrence::SupportedAppearance,
            seat_teams: &std::collections::BTreeMap<SeatId, crate::variants::TeamId>,
        ) -> bool {
            let same = source.object.id() == object.object.id();
            let source_ok = match c.source_relation {
                SourceRelation::Any => true,
                SourceRelation::SelfObject => same,
                SourceRelation::AttachedToSelf => {
                    source.attached_to
                        == Some(crate::targets::TargetRef::Object(object.object.id()))
                }
                SourceRelation::OtherThanAttachedHost => {
                    source.attached_to
                        != Some(crate::targets::TargetRef::Object(object.object.id()))
                }
                SourceRelation::OtherThanAbilitySourceAndAttachedHost => {
                    !same
                        && source.attached_to
                            != Some(crate::targets::TargetRef::Object(object.object.id()))
                }
                SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource => {
                    !same
                }
                SourceRelation::OtherThanBound(id) => object.object.id() != id,
                SourceRelation::SharingNameWithAbilitySource => {
                    !source.current_names.is_empty()
                        && source
                            .current_names
                            .iter()
                            .any(|name| object.current_names.iter().any(|other| other == name))
                }
                SourceRelation::OtherThanAbilitySourceSharingName => {
                    !same
                        && !source.current_names.is_empty()
                        && source
                            .current_names
                            .iter()
                            .any(|name| object.current_names.iter().any(|other| other == name))
                }
                SourceRelation::MatchesNamedAgendaSlot
                | SourceRelation::ChosenBySource
                | SourceRelation::NotPhasedOutWithSelf
                | SourceRelation::NotPhasedOutWithBound(_)
                | SourceRelation::OtherThanTriggerSubject
                | SourceRelation::OtherThanAbilitySourceAndTriggerSubject => false,
            };
            if !source_ok {
                return false;
            }
            let controller_ok = match c.controller {
                ControllerFilter::Any => true,
                ControllerFilter::You => object.object.controller() == Some(controller),
                ControllerFilter::Opponent => object.object.controller().is_some_and(|seat| {
                    !crate::variants::are_teammates(seat_teams, controller, seat)
                }),
                ControllerFilter::NotYou => object
                    .object
                    .controller()
                    .is_some_and(|seat| seat != controller),
                ControllerFilter::YourTeam => object.object.controller().is_some_and(|seat| {
                    crate::variants::are_teammates(seat_teams, controller, seat)
                }),
                ControllerFilter::OwnerYou => object.object.owner() == controller,
                ControllerFilter::OwnerOpponent => {
                    !crate::variants::are_teammates(seat_teams, controller, object.object.owner())
                }
                ControllerFilter::RelatedPlayer
                | ControllerFilter::TargetPlayer
                | ControllerFilter::TargetOpponent
                | ControllerFilter::ActivePlayer
                | ControllerFilter::DefendingPlayer
                | ControllerFilter::FirstTargetController
                | ControllerFilter::PlayerToLeft
                | ControllerFilter::PlayerToRight
                | ControllerFilter::PlayerToLeftOfLoopPlayer
                | ControllerFilter::PlayerToRightOfLoopPlayer
                | ControllerFilter::NextPlayerInDirection(_)
                | ControllerFilter::TargetPlayersTeam => false,
                ControllerFilter::EnchantedPlayer => matches!(
                    source.attached_to,
                    Some(crate::targets::TargetRef::Player(seat))
                        if object.object.controller() == Some(seat)
                ),
                ControllerFilter::Player(seat) => object.object.controller() == Some(seat),
                ControllerFilter::OpponentOf(Some(seat)) => object
                    .object
                    .controller()
                    .is_some_and(|cand| !crate::variants::are_teammates(seat_teams, seat, cand)),
                ControllerFilter::OpponentOf(None)
                | ControllerFilter::OtherOpponent
                | ControllerFilter::ChallengeDeck
                | ControllerFilter::ChallengeHeroes => false,
            };
            if !controller_ok {
                return false;
            }
            let owner_ok = match c.owner {
                ControllerFilter::Any => true,
                ControllerFilter::You | ControllerFilter::OwnerYou => {
                    object.object.owner() == controller
                }
                ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                    !crate::variants::are_teammates(seat_teams, controller, object.object.owner())
                }
                ControllerFilter::NotYou => object.object.owner() != controller,
                ControllerFilter::YourTeam => {
                    crate::variants::are_teammates(seat_teams, controller, object.object.owner())
                }
                ControllerFilter::RelatedPlayer
                | ControllerFilter::TargetPlayer
                | ControllerFilter::TargetOpponent
                | ControllerFilter::ActivePlayer
                | ControllerFilter::DefendingPlayer
                | ControllerFilter::FirstTargetController
                | ControllerFilter::PlayerToLeft
                | ControllerFilter::PlayerToRight
                | ControllerFilter::PlayerToLeftOfLoopPlayer
                | ControllerFilter::PlayerToRightOfLoopPlayer
                | ControllerFilter::NextPlayerInDirection(_)
                | ControllerFilter::TargetPlayersTeam => false,
                ControllerFilter::EnchantedPlayer => matches!(
                    source.attached_to,
                    Some(crate::targets::TargetRef::Player(seat))
                        if object.object.owner() == seat
                ),
                ControllerFilter::Player(seat) => object.object.owner() == seat,
                ControllerFilter::OpponentOf(Some(seat)) => {
                    !crate::variants::are_teammates(seat_teams, seat, object.object.owner())
                }
                ControllerFilter::OpponentOf(None)
                | ControllerFilter::OtherOpponent
                | ControllerFilter::ChallengeDeck
                | ControllerFilter::ChallengeHeroes => false,
            };
            if !owner_ok {
                return false;
            }
            if let Some(expected_token) = c.token
                && object.object.is_token() != expected_token
            {
                return false;
            }
            if let Some(expected_tapped) = c.tapped
                && object.object.tapped() != Some(expected_tapped)
            {
                return false;
            }
            if !c.any_types.matches_any(&object.types)
                || !c.required_types.matches_all(&object.types)
                || !c.forbidden_types.matches_none(&object.types)
            {
                return false;
            }
            if !c
                .required_supertypes
                .matches_all(&object.current_supertypes)
                || !c
                    .forbidden_supertypes
                    .matches_none(&object.current_supertypes)
            {
                return false;
            }
            let is_historic = object.types.contains(&CardType::Artifact)
                || object.current_supertypes.contains(&Supertype::Legendary)
                || object
                    .enchantment_subtypes
                    .contains(&EnchantmentSubtype::Saga);
            if c.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::COMMANDER_ONLY)
                && object.commander_owner.is_none()
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NOT_COMMANDER)
                && object.commander_owner.is_some()
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER)
                && !object
                    .battlefield_counters
                    .as_ref()
                    .is_some_and(|counters| counters.plus_one.is_positive())
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
                && !object
                    .battlefield_counters
                    .as_ref()
                    .is_some_and(|counters| counters.minus_one.is_positive())
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER)
                && !object
                    .battlefield_total_counters
                    .as_ref()
                    .is_some_and(spellwake_contracts::RulesInteger::is_positive)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS)
                && object
                    .battlefield_total_counters
                    .as_ref()
                    .is_some_and(spellwake_contracts::RulesInteger::is_positive)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::KICKED) && object.kicker_choices.is_empty() {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::RENOWNED) && !object.renowned {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SADDLED) && !object.saddled {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::MONSTROUS) && !object.monstrous {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SUSPECTED) && !object.suspected {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::GOADED) && !object.goaded {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SOLVED) && !object.solved {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::PREPARED) && !object.prepared {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::EXERTED) && !object.exerted {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_ADVENTURE) && !object.has_adventure {
                return false;
            }
            if !object
                .printed_text
                .matches_non_static_keyword_flags(c.flags)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_X_IN_COST) && !object.has_x_in_cost {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST)
                && !object.has_phyrexian_in_cost
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_TOXIC) && !object.has_toxic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NO_ABILITIES) && !object.has_no_abilities {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::TRANSFORMED) && !object.object.transformed() {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::FACE_DOWN) && object.object.face_down().is_none()
            {
                return false;
            }
            if let Some(exact) = c.exact_name()
                && !exact.matches_exact_names(&object.current_names)
            {
                return false;
            }
            if let Some(substr) = c.name_contains
                && !substr.matches_names(&object.current_names)
            {
                return false;
            }
            if let Some(expansion) = c.originally_printed_in_expansion
                && !expansion.matches_object_names(&object.current_names)
            {
                return false;
            }
            if let Some(name_rule) = c.name_rule
                && !name_rule
                    .matches_static(&object.current_names)
                    .unwrap_or(false)
            {
                return false;
            }
            if let Some(size) = c.creature_size {
                let Some(pt) = object.current_power_toughness.as_ref() else {
                    return false;
                };
                if !size.matches_pt(&pt.power, &pt.toughness) {
                    return false;
                }
            }
            if let Some(kind) = c.required_counter_kind {
                let present = match kind {
                    crate::effects::CounterKind::PlusOne => object
                        .battlefield_counters
                        .as_ref()
                        .is_some_and(|counters| counters.plus_one.is_positive()),
                    crate::effects::CounterKind::MinusOne => object
                        .battlefield_counters
                        .as_ref()
                        .is_some_and(|counters| counters.minus_one.is_positive()),
                    _ => false,
                };
                if !present {
                    return false;
                }
            }
            if let Some(kind) = c.forbidden_counter_kind {
                let absent = match kind {
                    crate::effects::CounterKind::PlusOne => !object
                        .battlefield_counters
                        .as_ref()
                        .is_some_and(|counters| counters.plus_one.is_positive()),
                    crate::effects::CounterKind::MinusOne => !object
                        .battlefield_counters
                        .as_ref()
                        .is_some_and(|counters| counters.minus_one.is_positive()),
                    _ => false,
                };
                if !absent {
                    return false;
                }
            }
            if !c.color.matches(&object.colors) {
                return false;
            }
            let subtype_ok = c
                .subtypes
                .matches_sets(
                    &object.creature_subtypes,
                    &object.land_subtypes,
                    &object.artifact_subtypes,
                    &object.enchantment_subtypes,
                    &object.planeswalker_subtypes,
                    &object.spell_subtypes,
                    false,
                )
                .unwrap_or(false);
            if !subtype_ok {
                return false;
            }
            if let Some(keyword) = c.keyword
                && !(if c.flags.contains(ObjectFilterFlags::EXACT_KEYWORD_MATCH) {
                    object.keywords.contains(&keyword)
                } else {
                    keywords_match_ability(&object.keywords, keyword)
                })
            {
                return false;
            }
            if c.forbidden_keywords()
                .into_iter()
                .flatten()
                .any(|keyword| keywords_match_ability(&object.keywords, keyword))
            {
                return false;
            }
            let power_ok = match c.power {
                PowerFilter::Any => true,
                PowerFilter::AtLeast(min) | PowerFilter::BaseAtLeast(min) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.power >= i64::from(min).into()),
                PowerFilter::AtMost(max) | PowerFilter::BaseAtMost(max) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.power <= i64::from(max).into()),
                PowerFilter::Equal(exact) | PowerFilter::BaseEqual(exact) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.power == i64::from(exact).into()),
                PowerFilter::PowerOrToughnessAtMost(max) => {
                    object.current_power_toughness.as_ref().is_some_and(|pt| {
                        pt.power <= i64::from(max).into() || pt.toughness <= i64::from(max).into()
                    })
                }
                PowerFilter::TotalPtAtMost(max) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.power.plus(&pt.toughness) <= i64::from(max).into()),
                PowerFilter::AtMostX
                | PowerFilter::EqualX
                | PowerFilter::AtLeastX
                | PowerFilter::CompareAnchor { .. }
                | PowerFilter::AtMostControlledCreatureCount => false,
            };
            if !power_ok {
                return false;
            }
            let toughness_ok = match c.toughness {
                ToughnessFilter::Any => true,
                ToughnessFilter::AtLeast(min) | ToughnessFilter::BaseAtLeast(min) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.toughness >= i64::from(min).into()),
                ToughnessFilter::AtMost(max) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.toughness <= i64::from(max).into()),
                ToughnessFilter::BaseAtMost(max) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.toughness <= i64::from(max).into()),
                ToughnessFilter::Equal(exact) | ToughnessFilter::BaseEqual(exact) => object
                    .current_power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.toughness == i64::from(exact).into()),
                ToughnessFilter::AtMostX
                | ToughnessFilter::EqualX
                | ToughnessFilter::AtLeastX
                | ToughnessFilter::CompareAnchor { .. } => false,
            };
            if !toughness_ok {
                return false;
            }
            match c.mana_value {
                ManaValueFilter::Any => true,
                ManaValueFilter::AtMost(max) => object.mana_value <= i64::from(max).into(),
                ManaValueFilter::AtLeast(min) => object.mana_value >= i64::from(min).into(),
                ManaValueFilter::Equal(exact) => object.mana_value == i64::from(exact).into(),
                ManaValueFilter::Even => {
                    object.mana_value.nonnegative_half_rounded_up()
                        == object.mana_value.nonnegative_half_rounded_down()
                }
                ManaValueFilter::Odd => {
                    object.mana_value.nonnegative_half_rounded_up()
                        != object.mana_value.nonnegative_half_rounded_down()
                }
                ManaValueFilter::AtMostX
                | ManaValueFilter::EqualX
                | ManaValueFilter::AtLeastX
                | ManaValueFilter::CompareAnchor { .. }
                | ManaValueFilter::ExactGenericOnly { .. } => false,
            }
        }
        self.any_clause(|&clause| clause_ok(clause, source, controller, object, seat_teams))
    }
}

/// Which permanents a resolution-time modification or suppression instruction affects.
// EffectSubject is intentionally Copy and zero-allocation; Matching holds ObjectFilter inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectSubject {
    /// The exact creature whose attack triggered this ability.
    TriggeringAttacker,
    /// All creatures declared together in the triggering attack event.
    TriggeringAttackGroup,
    /// The exact permanent targeted in the triggering occurrence.
    TriggeringTarget,
    /// Any object subject captured by the triggering occurrence (enters/dies/attacks/blocks/etc.).
    TriggerSubject,
    /// The permanent that generated the resolving activated or triggered ability.
    AbilitySource,
    /// The currently resolving permanent target(s) of this spell or ability.
    TargetObject,
    /// Tokens created earlier during this same resolution.
    CreatedTokens,
    /// Objects moved earlier during this same resolution.
    LastMoved,
    /// First permanent in a two-target linked pair (`legal_linked_targets`).
    LinkedFirst,
    /// Permanent chosen as the resolving source entered the battlefield (CR 607.2d).
    EntryChosenPermanent,
    /// Every battlefield permanent matching this composable filter at resolution.
    Matching(ObjectFilter),
    /// The targeted permanent plus every other battlefield permanent matching this filter with the same name as the target.
    TargetAndSameNameMatching(ObjectFilter),
    /// Every battlefield permanent matching this filter other than the targeted permanent.
    MatchingOtherThanTarget(ObjectFilter),
    /// The targeted permanent plus every other battlefield permanent matching this filter sharing a color with the target.
    TargetAndSharingColorMatching(ObjectFilter),
}

impl EffectSubject {
    /// Return whether this subject's embedded `ObjectFilter` references `role`.
    #[must_use]
    pub fn references_resolving_player(self, role: super::ResolvingPlayer) -> bool {
        match self {
            Self::Matching(filter)
            | Self::TargetAndSameNameMatching(filter)
            | Self::MatchingOtherThanTarget(filter)
            | Self::TargetAndSharingColorMatching(filter) => filter.has_resolving_player_role(role),
            Self::TriggeringAttacker
            | Self::TriggeringAttackGroup
            | Self::TriggeringTarget
            | Self::TriggerSubject
            | Self::AbilitySource
            | Self::TargetObject
            | Self::CreatedTokens
            | Self::LastMoved
            | Self::LinkedFirst
            | Self::EntryChosenPermanent => false,
        }
    }

    /// Return the chosen creature-type slot referenced by this subject, if any.
    #[must_use]
    pub const fn chosen_type_slot(self) -> Option<CreatureTypeSlot> {
        match self {
            Self::Matching(filter)
            | Self::TargetAndSameNameMatching(filter)
            | Self::MatchingOtherThanTarget(filter)
            | Self::TargetAndSharingColorMatching(filter) => filter.chosen_type_slot(),
            _ => None,
        }
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        if let Self::Matching(filter)
        | Self::TargetAndSameNameMatching(filter)
        | Self::MatchingOtherThanTarget(filter)
        | Self::TargetAndSharingColorMatching(filter) = self
        {
            filter.rewrite_creature_type(from, to);
        }
    }

    /// Validate that every referenced creature subtype belongs to `vocabulary`.
    pub(crate) fn validate_vocabulary(
        self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Matching(filter)
            | Self::TargetAndSameNameMatching(filter)
            | Self::MatchingOtherThanTarget(filter)
            | Self::TargetAndSharingColorMatching(filter) => filter.validate_vocabulary(vocabulary),
            _ => Ok(()),
        }
    }
}

#[must_use]
pub(crate) fn keywords_match_ability(
    keywords: &std::collections::BTreeSet<KeywordAbility>,
    kw: KeywordAbility,
) -> bool {
    match kw {
        KeywordAbility::AnyProtection => keywords.iter().any(|k| {
            matches!(
                k,
                KeywordAbility::ProtectionFromWhite
                    | KeywordAbility::ProtectionFromBlue
                    | KeywordAbility::ProtectionFromBlack
                    | KeywordAbility::ProtectionFromRed
                    | KeywordAbility::ProtectionFromGreen
                    | KeywordAbility::ProtectionFromMulticolored
                    | KeywordAbility::ProtectionFromSubtype(_)
                    | KeywordAbility::ProtectionFrom(_)
                    | KeywordAbility::AnyProtection
            )
        }),
        KeywordAbility::AnyLandwalk => keywords
            .iter()
            .any(|k| k.is_landwalk() || matches!(k, KeywordAbility::AnyLandwalk)),
        // CR 702.11d-e: "with hexproof" matches plain hexproof and any hexproof-from-[quality] variant.
        KeywordAbility::Hexproof => keywords.iter().any(|k| {
            matches!(
                k,
                KeywordAbility::Hexproof | KeywordAbility::HexproofFrom(_)
            )
        }),
        _ => keywords.contains(&kw),
    }
}

impl ObjectFilter {
    /// Rewrite any `KeywordAbility::Hexproof` clause predicate to `to` (CR 702.1c / 702.11g),
    /// optionally enabling `EXACT_KEYWORD_MATCH` so plain hexproof does not also match
    /// `HexproofFrom(_)` variants.
    pub fn replace_hexproof_keyword(&mut self, to: KeywordAbility, exact: bool) {
        let patch = |c: &mut ObjectClause| {
            if c.keyword == Some(KeywordAbility::Hexproof) {
                c.keyword = Some(to);
                if exact {
                    c.flags = c.flags.union(ObjectFilterFlags::EXACT_KEYWORD_MATCH);
                } else {
                    c.flags = c.flags.without(ObjectFilterFlags::EXACT_KEYWORD_MATCH);
                }
            }
        };
        match self {
            Self::Clause(a) => patch(a),
            Self::Either(a, b) => {
                patch(a);
                patch(b);
            }
            Self::AnyOf { clauses, len } => {
                for c in clauses.iter_mut().take(usize::from(*len)) {
                    patch(c);
                }
            }
        }
    }
}

#[cfg(test)]
mod wave14_object_filter_tests {
    use super::*;
    use spellwake_contracts::{
        creature_types::CreatureTypeVocabulary,
        names::{EnglishCardName, NameRules, ObjectNames},
    };
    use std::collections::BTreeSet;

    fn sample_vocab() -> CreatureTypeVocabulary {
        CreatureTypeVocabulary::new(
            "wave14-test".into(),
            [0u8; 32],
            vec![
                "Eldrazi".into(),
                "Elf".into(),
                "Frog".into(),
                "Goblin".into(),
                "Human".into(),
                "Mount".into(),
                "Rabbit".into(),
                "Raccoon".into(),
                "Scion".into(),
                "Squirrel".into(),
            ],
        )
        .unwrap()
    }

    #[test]
    fn subtype_list_all_any_none_and_capacity_bounds() {
        let vocab = sample_vocab();
        let eldrazi = vocab.resolve_label("Eldrazi").unwrap();
        let scion = vocab.resolve_label("Scion").unwrap();
        let frog = vocab.resolve_label("Frog").unwrap();
        let rabbit = vocab.resolve_label("Rabbit").unwrap();
        let raccoon = vocab.resolve_label("Raccoon").unwrap();
        let squirrel = vocab.resolve_label("Squirrel").unwrap();
        let mount = vocab.resolve_label("Mount").unwrap();
        let elf = vocab.resolve_label("Elf").unwrap();

        assert!(SubtypeList::from_slice(&[]).is_none());
        let too_many = [SingleSubtype::Creature(elf); MAX_INLINE_SUBTYPES + 1];
        assert!(SubtypeList::from_slice(&too_many).is_none());

        let empty_l = BTreeSet::new();
        let empty_a = BTreeSet::new();
        let empty_e = BTreeSet::new();
        let empty_p = BTreeSet::new();
        let empty_s = BTreeSet::new();

        // Conjunctive Eldrazi Scion
        let all_filter = SubtypeFilter::AllOfList(
            SubtypeList::from_slice(&[
                SingleSubtype::Creature(eldrazi),
                SingleSubtype::Creature(scion),
            ])
            .unwrap(),
        );
        assert_eq!(
            all_filter.matches_sets(
                &BTreeSet::from([eldrazi, scion]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(true)
        );
        assert_eq!(
            all_filter.matches_sets(
                &BTreeSet::from([eldrazi]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(false)
        );

        // 4-subtype Bloomburrow disjunction + cross-category Mount/Vehicle
        let any_four = SubtypeFilter::AnyOfList(
            SubtypeList::from_slice(&[
                SingleSubtype::Creature(frog),
                SingleSubtype::Creature(rabbit),
                SingleSubtype::Creature(raccoon),
                SingleSubtype::Creature(squirrel),
            ])
            .unwrap(),
        );
        assert_eq!(
            any_four.matches_sets(
                &BTreeSet::from([squirrel]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(true)
        );
        assert_eq!(
            any_four.matches_sets(
                &BTreeSet::from([elf]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(false)
        );

        let mixed = SubtypeFilter::AnyOfList(
            SubtypeList::from_slice(&[
                SingleSubtype::Creature(mount),
                SingleSubtype::Artifact(ArtifactSubtype::Vehicle),
            ])
            .unwrap(),
        );
        assert_eq!(
            mixed.matches_sets(
                &BTreeSet::new(),
                &empty_l,
                &BTreeSet::from([ArtifactSubtype::Vehicle]),
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(true)
        );

        // Negated list
        let none_filter = SubtypeFilter::NoneOfList(
            SubtypeList::from_slice(&[
                SingleSubtype::Creature(elf),
                SingleSubtype::Artifact(ArtifactSubtype::Equipment),
            ])
            .unwrap(),
        );
        assert_eq!(
            none_filter.matches_sets(
                &BTreeSet::from([elf]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(false)
        );
        assert_eq!(
            none_filter.matches_sets(
                &BTreeSet::new(),
                &empty_l,
                &BTreeSet::from([ArtifactSubtype::Equipment]),
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(false)
        );
        assert_eq!(
            none_filter.matches_sets(
                &BTreeSet::from([frog]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(true)
        );

        // Rewrite creature subtype inside list
        let mut rewritten = any_four;
        rewritten.rewrite(squirrel, elf);
        assert_eq!(
            rewritten.matches_sets(
                &BTreeSet::from([elf]),
                &empty_l,
                &empty_a,
                &empty_e,
                &empty_p,
                &empty_s,
                false
            ),
            Some(true)
        );
        assert!(rewritten.validate_vocabulary(&vocab).is_ok());
    }

    #[test]
    fn exact_name_key_validates_bounds_and_matches_names() {
        assert!(ExactNameKey::from_name("").is_none());
        assert!(ExactNameKey::from_name(" leading").is_none());
        let too_long = "A".repeat(MAX_EXACT_NAME_BYTES + 1);
        assert!(ExactNameKey::from_name(&too_long).is_none());

        let key = ExactNameKey::from_name("Hare Apparent").unwrap();
        assert_eq!(key.as_str(), "Hare Apparent");
        let matching = ObjectNames::single(EnglishCardName::new("Hare Apparent".into()).unwrap());
        let other = ObjectNames::single(EnglishCardName::new("Grizzly Bears".into()).unwrap());
        let rules = NameRules::literal_names();
        assert!(key.matches_with_rules(&matching, &rules));
        assert!(!key.matches_with_rules(&other, &rules));
        assert!(key.matches_exact_names(&matching));
        assert!(!key.matches_exact_names(&other));
        let lower_key = ExactNameKey::from_name("hare apparent").unwrap();
        assert!(lower_key.matches_with_rules(&matching, &rules));
        assert!(lower_key.matches_exact_names(&matching));
        assert!(!lower_key.matches_with_rules(&other, &rules));
    }

    #[test]
    fn object_filter_any_of_and_new_filter_variants() {
        let c1 = ObjectClause::creature();
        let c2 = ObjectClause::artifact();
        let c3 = ObjectClause::enchantment();
        let c4 = ObjectClause::planeswalker();
        let c5 = ObjectClause::land();

        assert!(ObjectFilter::any_of(&[]).is_none());
        assert_eq!(ObjectFilter::any_of(&[c1]), Some(ObjectFilter::Clause(c1)));
        assert_eq!(
            ObjectFilter::any_of(&[c1, c2]),
            Some(ObjectFilter::Either(c1, c2))
        );
        let three = ObjectFilter::any_of(&[c1, c2, c3]).unwrap();
        assert!(matches!(three, ObjectFilter::AnyOf { len: 3, .. }));
        assert_eq!(three.iter_clauses().count(), 3);
        assert!(three.matches_card_types_only(&BTreeSet::from([CardType::Enchantment])));
        assert!(!three.matches_card_types_only(&BTreeSet::from([CardType::Land])));

        let four = ObjectFilter::any_of(&[c1, c2, c3, c4]).unwrap();
        assert!(matches!(four, ObjectFilter::AnyOf { len: 4, .. }));
        assert_eq!(four.iter_clauses().count(), 4);
        assert!(ObjectFilter::any_of(&[c1, c2, c3, c4, c5]).is_none());

        let with_self = ObjectFilter::either(c1, c2).or_self();
        assert!(matches!(with_self, ObjectFilter::AnyOf { len: 3, .. }));
        assert_eq!(
            with_self.iter_clauses().next().map(|c| c.source_relation),
            Some(SourceRelation::SelfObject)
        );

        let controlled_three = three.controlled();
        assert!(controlled_three.all_clauses(|c| c.controller == ControllerFilter::You));
        assert!(
            controlled_three
                .map_clauses(ObjectClause::nontoken)
                .all_clauses(|c| c.token == Some(false))
        );

        assert!(
            ObjectClause::any()
                .combat(CombatFilter::BlockedByAttachedHost)
                .guarantees_creature()
        );
        assert!(
            ObjectClause::any()
                .combat(CombatFilter::BlockingOrBlockedByAttachedHost)
                .guarantees_creature()
        );

        let enchanted = ObjectFilter::creature().of_enchanted_player();
        assert_eq!(
            enchanted.affected_players(),
            AffectedPlayers::One(super::super::ResolvingPlayer::EnchantedPlayer)
        );
    }

    #[test]
    fn color_count_and_negative_power_bound_match_accurately() {
        let mut two = BTreeSet::new();
        two.insert(Color::White);
        two.insert(Color::Blue);
        let mut one = BTreeSet::new();
        one.insert(Color::Red);

        let exact_two = ObjectColorFilter::ColorCount {
            count: 2,
            negated: false,
        };
        assert!(exact_two.matches(&two));
        assert!(!exact_two.matches(&one));

        let not_two = ObjectColorFilter::ColorCount {
            count: 2,
            negated: true,
        };
        assert!(!not_two.matches(&two));
        assert!(not_two.matches(&one));

        let neg_power = ObjectFilter::creature().with_power(PowerFilter::AtMost(-1));
        assert!(matches!(
            neg_power,
            ObjectFilter::Clause(ObjectClause {
                power: PowerFilter::AtMost(-1),
                ..
            })
        ));
    }

    #[test]
    fn name_substring_key_matches_case_insensitively() {
        let key = NameSubstringKey::from_substring("Ring").expect("valid substring");
        assert!(key.matches_str("Sol Ring"));
        assert!(key.matches_str("The One Ring"));
        assert!(key.matches_str("ringbearer"));
        assert!(key.matches_str("RING OF THREE WISHES"));
        assert!(!key.matches_str("Arcane Signet"));
        assert!(NameSubstringKey::from_substring("   ").is_none());
    }
}
