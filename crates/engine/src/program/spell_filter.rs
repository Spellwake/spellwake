//! Composable spell filter unifying spell-cast trigger filters and spell-target filters.
use super::{
    CardType, CardTypeMask, CombatFilter, ControllerFilter, DefinitionError, ManaValueFilter,
    ObjectClause, ObjectColorFilter, ObjectFilter, ObjectFilterFlags, PowerFilter, SourceRelation,
    SubtypeFilter, Supertype, SupertypeMask, ToughnessFilter,
};
use crate::{
    characteristics::{Color, ObjectCharacteristics},
    occurrence::SupportedAppearance,
};
use spellwake_contracts::creature_types::{CreatureTypeId, CreatureTypeVocabulary};
use std::{collections::BTreeSet, num::NonZeroU32};

/// Origin-zone constraint on how a spell was cast.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SpellCastZoneFilter {
    #[default]
    Any,
    /// Cast from the ability controller's library.
    OwnLibrary,
    /// Cast directly from a graveyard.
    Graveyard,
    /// Cast directly from exile.
    Exile,
    /// Cast directly from a player's hand.
    Hand,
    /// Not cast from its owner's hand (including copies never cast).
    NotOwnersHand,
    /// Cast from exile where the card was exiled with the ability source.
    LinkedExile,
    /// Cast from any zone whose bit is set in this mask (`ZONE_HAND`..=`ZONE_COMMAND`).
    ZoneMask(u8),
}

impl SpellCastZoneFilter {
    pub const ZONE_HAND: u8 = 1 << 0;
    pub const ZONE_GRAVEYARD: u8 = 1 << 1;
    pub const ZONE_EXILE: u8 = 1 << 2;
    pub const ZONE_LIBRARY: u8 = 1 << 3;
    pub const ZONE_COMMAND: u8 = 1 << 4;

    /// Returns whether the spell's origin-zone booleans match any zone bit set in `mask`.
    #[must_use]
    pub const fn matches_zone_mask(
        mask: u8,
        from_hand: bool,
        from_graveyard: bool,
        from_exile: bool,
        from_library: bool,
        from_command: bool,
    ) -> bool {
        (mask & Self::ZONE_HAND != 0 && from_hand)
            || (mask & Self::ZONE_GRAVEYARD != 0 && from_graveyard)
            || (mask & Self::ZONE_EXILE != 0 && from_exile)
            || (mask & Self::ZONE_LIBRARY != 0 && from_library)
            || (mask & Self::ZONE_COMMAND != 0 && from_command)
    }

    /// Returns whether an [`crate::object_identity::ObjectZone`] matches any zone bit set in `mask`.
    #[must_use]
    pub const fn matches_object_zone_mask(
        mask: u8,
        zone: crate::object_identity::ObjectZone,
    ) -> bool {
        use crate::object_identity::ObjectZone;
        match zone {
            ObjectZone::Hand(_) => mask & Self::ZONE_HAND != 0,
            ObjectZone::Graveyard(_) => mask & Self::ZONE_GRAVEYARD != 0,
            ObjectZone::Exile => mask & Self::ZONE_EXILE != 0,
            ObjectZone::Library(_) => mask & Self::ZONE_LIBRARY != 0,
            ObjectZone::Command => mask & Self::ZONE_COMMAND != 0,
            ObjectZone::Battlefield
            | ObjectZone::Stack
            | ObjectZone::Ante
            | ObjectZone::OutsideTheGame(_)
            | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => false,
        }
    }
}

/// Compact `Copy` predicate over an object targeted by a spell or ability on the stack.
///
/// Stored inline inside [`SpellTargetShape`] without inflating [`SpellFilter`], [`BodyTarget`],
/// or [`TriggerEvent`]. Converts losslessly back to [`ObjectFilter`] during evaluation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpellTargetObjectFilter {
    pub any_types: CardTypeMask,
    pub required_types: CardTypeMask,
    pub forbidden_types: CardTypeMask,
    pub required_supertypes: SupertypeMask,
    pub forbidden_supertypes: SupertypeMask,
    pub subtype: Option<CreatureTypeId>,
    /// Optional disjunctive artifact subtype matched alongside the primary clause (e.g. "creatures or Vehicles").
    pub or_artifact_subtype: Option<super::ArtifactSubtype>,
    pub controller: ControllerFilter,
    pub owner: ControllerFilter,
    pub source_relation: SourceRelation,
    pub color: ObjectColorFilter,
    pub tapped: Option<bool>,
    pub token: Option<bool>,
    pub flags: ObjectFilterFlags,
}

impl SpellTargetObjectFilter {
    fn clause_is_compact(c: &ObjectClause) -> bool {
        c.combat == CombatFilter::Any
            && c.power == PowerFilter::Any
            && c.toughness == ToughnessFilter::Any
            && c.mana_value == ManaValueFilter::Any
            && c.keyword.is_none()
            && !c.has_forbidden_keyword()
            && c.required_counter_kind.is_none()
            && c.forbidden_counter_kind.is_none()
            && c.name_or_draft.is_none()
            && c.name_contains.is_none()
            && c.bound_color_filter.is_none()
            && c.bound_relation.is_none()
            && c.controller_controls_land_type.is_none()
            && c.turn_history.is_none()
            && c.graveyard_position.is_none()
            && c.required_sticker_kind.is_none()
            && c.dynamic_stat_bound.is_none()
            && c.relation_predicate.is_none()
            && c.target_requirement.is_none()
            && c.targeted_by.is_none()
            && c.attached_host.is_none()
            && c.counter_put_not_removed_by_source.is_none()
            && c.originally_printed_in_expansion.is_none()
            && !c.mana_cost_payable_by_spent_x
            && c.name_rule.is_none()
            && c.creature_size.is_none()
            && c.printing.is_none()
            && c.tabletop.is_none()
            && c.extra_flags.is_empty()
    }

    fn single_artifact_subtype(subtypes: &SubtypeFilter) -> Option<super::ArtifactSubtype> {
        match subtypes {
            SubtypeFilter::Artifact(st) => Some(*st),
            SubtypeFilter::AnyOfList(list) | SubtypeFilter::AllOfList(list) => {
                match list.as_slice() {
                    [super::SingleSubtype::Artifact(st)] => Some(*st),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn try_from_two_clauses(a: ObjectClause, b: ObjectClause) -> Option<Self> {
        if !Self::clause_is_compact(&a) || !Self::clause_is_compact(&b) {
            return None;
        }
        if a.controller != b.controller
            || a.owner != b.owner
            || a.source_relation != b.source_relation
            || a.color != b.color
            || a.tapped != b.tapped
            || a.token != b.token
            || a.flags != b.flags
            || a.required_supertypes != b.required_supertypes
            || a.forbidden_supertypes != b.forbidden_supertypes
            || a.forbidden_types != b.forbidden_types
        {
            return None;
        }
        let is_pure_art_clause = |c: &ObjectClause| -> Option<super::ArtifactSubtype> {
            let st = Self::single_artifact_subtype(&c.subtypes)?;
            let types_ok = (c.any_types.is_empty()
                || c.any_types == CardTypeMask::from_card_type(CardType::Artifact))
                && (c.required_types.is_empty()
                    || c.required_types == CardTypeMask::from_card_type(CardType::Artifact));
            types_ok.then_some(st)
        };
        let (primary, art_st) = if let Some(st) = is_pure_art_clause(&b) {
            (a, st)
        } else {
            let st = is_pure_art_clause(&a)?;
            (b, st)
        };
        let subtype = match primary.subtypes {
            SubtypeFilter::Any => None,
            SubtypeFilter::Has(id) => Some(id),
            _ => return None,
        };
        Some(Self {
            any_types: primary.any_types,
            required_types: primary.required_types,
            forbidden_types: primary.forbidden_types,
            required_supertypes: primary.required_supertypes,
            forbidden_supertypes: primary.forbidden_supertypes,
            subtype,
            or_artifact_subtype: Some(art_st),
            controller: primary.controller,
            owner: primary.owner,
            source_relation: primary.source_relation,
            color: primary.color,
            tapped: primary.tapped,
            token: primary.token,
            flags: primary.flags,
        })
    }

    /// Convert a single-clause (or two-clause type/artifact-subtype disjunction) [`ObjectFilter`]
    /// losslessly into a compact target predicate, returning `None` if it uses predicates outside
    /// the compact representation.
    #[must_use]
    pub fn try_from_object_filter(filter: ObjectFilter) -> Option<Self> {
        match filter {
            ObjectFilter::Clause(c) => {
                if !Self::clause_is_compact(&c) {
                    return None;
                }
                let subtype = match c.subtypes {
                    SubtypeFilter::Any => None,
                    SubtypeFilter::Has(id) => Some(id),
                    _ => return None,
                };
                Some(Self {
                    any_types: c.any_types,
                    required_types: c.required_types,
                    forbidden_types: c.forbidden_types,
                    required_supertypes: c.required_supertypes,
                    forbidden_supertypes: c.forbidden_supertypes,
                    subtype,
                    or_artifact_subtype: None,
                    controller: c.controller,
                    owner: c.owner,
                    source_relation: c.source_relation,
                    color: c.color,
                    tapped: c.tapped,
                    token: c.token,
                    flags: c.flags,
                })
            }
            ObjectFilter::Either(a, b) => Self::try_from_two_clauses(a, b),
            ObjectFilter::AnyOf { clauses, len: 2 } => {
                Self::try_from_two_clauses(clauses[0], clauses[1])
            }
            ObjectFilter::AnyOf { .. } => None,
        }
    }

    /// Reconstruct the equivalent [`ObjectFilter`] for full engine evaluation.
    #[must_use]
    pub const fn to_object_filter(self) -> ObjectFilter {
        let mut clause = ObjectClause::any();
        clause.any_types = self.any_types;
        clause.required_types = self.required_types;
        clause.forbidden_types = self.forbidden_types;
        clause.required_supertypes = self.required_supertypes;
        clause.forbidden_supertypes = self.forbidden_supertypes;
        clause.subtypes = match self.subtype {
            Some(id) => SubtypeFilter::Has(id),
            None => SubtypeFilter::Any,
        };
        clause.controller = self.controller;
        clause.owner = self.owner;
        clause.source_relation = self.source_relation;
        clause.color = self.color;
        clause.tapped = self.tapped;
        clause.token = self.token;
        clause.flags = self.flags;
        match self.or_artifact_subtype {
            None => ObjectFilter::Clause(clause),
            Some(art_st) => {
                let mut second = clause;
                second.any_types = CardTypeMask::EMPTY;
                second.required_types = CardTypeMask::EMPTY;
                second.subtypes = SubtypeFilter::Artifact(art_st);
                ObjectFilter::Either(clause, second)
            }
        }
    }
}

/// Target-shape constraint on a spell on the stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SpellTargetShape {
    #[default]
    Any,
    /// Has exactly one chosen target.
    SingleTarget,
    /// Targets at least one player.
    TargetingPlayer,
    /// Targets only a single player (CR 115.7, e.g. Rebound).
    TargetingOnlyPlayer,
    /// Targets a player matching `player` (e.g. "targets you" on Mirror Sheen or "targets an opponent").
    TargetingPlayerRelation {
        player: super::PlayerRelation,
        single_target_only: bool,
    },
    /// Targets the player enchanted by the ability source Aura (e.g. Infectious Curse).
    TargetingEnchantedPlayer,
    /// Targets only the ability source permanent (and at least one target).
    TargetingOnlySource,
    /// Targets at least one object matching [`SpellTargetObjectFilter`].
    TargetingObject(SpellTargetObjectFilter),
    /// Targets only a single object matching [`SpellTargetObjectFilter`] (CR 115.9b, e.g. Precursor Golem).
    TargetingOnlyObject(SpellTargetObjectFilter),
    /// Targets a player matching `player` or an object matching `object` (optionally requiring a single target).
    TargetingPlayerOrObject {
        player: super::PlayerRelation,
        object: SpellTargetObjectFilter,
        single_target_only: bool,
    },
}

/// Specialized stack or cast predicate not expressed by static object characteristics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SpellSpecialFilter {
    #[default]
    None,
    /// Mana value strictly exceeds the controller's experience counters.
    AboveExperience,
    /// Matches the creature subtype chosen as the ability source entered.
    ChosenEntryCreatureType,
    /// Current copy-interpreter capacity (copyable instruction spell payload).
    CopyableInstruction,
    /// Aura or Equipment spell.
    AuraOrEquipment,
    /// Shares a color with the spell most recently cast this turn (Mana Maze).
    SharesColorWithMostRecentSpell,
    /// Caster's first spell cast in the current game (Chancellor of the Annex).
    FirstSpellOfGame,
    /// Another player spent mana to cast this spell via CR 702.132 Assist.
    AssistedByAnotherPlayer,
}

/// Composable predicate over spells on the stack and completed casts,
/// replacing both `SpellFilter` and `SpellFilter`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpellFilter {
    pub object: ObjectFilter,
    pub cast_zone: SpellCastZoneFilter,
    pub target_shape: SpellTargetShape,
    pub ordinal_this_turn: Option<NonZeroU32>,
    pub special: SpellSpecialFilter,
    /// CR 707.12: Matches only physical cards cast as spells ("casts a card"),
    /// excluding cast copies of cards (`StackKind::SpellCopy`).
    pub card_only: bool,
    /// When `include_abilities` is true on a spell-or-ability target (e.g. "target triggered
    /// ability or colorless spell"), restrict ability targets to triggered abilities only.
    pub triggered_only: bool,
}

impl SpellFilter {
    /// Any spell.
    #[must_use]
    pub const fn any() -> Self {
        Self {
            object: ObjectFilter::any(),
            cast_zone: SpellCastZoneFilter::Any,
            target_shape: SpellTargetShape::Any,
            ordinal_this_turn: None,
            special: SpellSpecialFilter::None,
            card_only: false,
            triggered_only: false,
        }
    }

    /// Wrap an arbitrary [`ObjectFilter`] as a spell filter.
    #[must_use]
    pub const fn from_object(object: ObjectFilter) -> Self {
        Self {
            object,
            ..Self::any()
        }
    }

    /// Any creature spell.
    #[must_use]
    pub const fn creature() -> Self {
        Self::from_object(ObjectFilter::creature())
    }

    /// Any noncreature spell.
    #[must_use]
    pub const fn noncreature() -> Self {
        Self::from_object(ObjectFilter::noncreature())
    }

    /// Any colorless spell.
    #[must_use]
    pub const fn colorless() -> Self {
        Self::from_object(ObjectFilter::any().with_color(ObjectColorFilter::Colorless))
    }

    /// Any instant or sorcery spell (including kindred instants and sorceries).
    #[must_use]
    pub const fn instant_or_sorcery() -> Self {
        Self::from_object(ObjectFilter::instant_or_sorcery())
    }

    /// Any instant, sorcery, or spell with creature subtype `kind`.
    #[must_use]
    pub const fn instant_sorcery_or_subtype(kind: CreatureTypeId) -> Self {
        Self::from_object(ObjectFilter::either(
            ObjectClause::any().any_types(CardTypeMask::INSTANT.union(CardTypeMask::SORCERY)),
            ObjectClause::any().with_subtype(kind),
        ))
    }

    /// Any spell with `kind` among its card types.
    #[must_use]
    pub const fn of_type(kind: CardType) -> Self {
        Self::from_object(ObjectFilter::any_types(CardTypeMask::from_card_type(kind)))
    }

    /// Any historic spell (artifact, legendary, or Saga).
    #[must_use]
    pub const fn historic() -> Self {
        Self::from_object(ObjectFilter::any().with_flags(ObjectFilterFlags::HISTORIC))
    }

    /// Any spell of a specific color.
    #[must_use]
    pub const fn of_color(color: Color) -> Self {
        Self::from_object(ObjectFilter::any().with_color(ObjectColorFilter::has(color)))
    }

    /// Any spell with a specific creature subtype.
    #[must_use]
    pub const fn of_subtype(kind: CreatureTypeId) -> Self {
        Self::from_object(ObjectFilter::any().with_subtype(kind))
    }

    /// Any spell with either of two creature subtypes.
    #[must_use]
    pub const fn either_subtype(first: CreatureTypeId, second: CreatureTypeId) -> Self {
        Self::from_object(ObjectFilter::either(
            ObjectClause::any().with_subtype(first),
            ObjectClause::any().with_subtype(second),
        ))
    }

    /// Any Aura or Equipment spell.
    #[must_use]
    pub const fn aura_or_equipment() -> Self {
        Self {
            special: SpellSpecialFilter::AuraOrEquipment,
            ..Self::any()
        }
    }

    /// Restrict to spells with a power predicate (for creature spells).
    #[must_use]
    pub const fn with_power(mut self, power: PowerFilter) -> Self {
        self.object = self.object.with_power(power);
        self
    }

    /// Current copy-interpreter capacity: copyable instruction spell.
    #[must_use]
    pub const fn copyable_instruction() -> Self {
        Self {
            special: SpellSpecialFilter::CopyableInstruction,
            ..Self::any()
        }
    }

    /// Restrict to colorless spells.
    #[must_use]
    pub const fn with_colorless(mut self) -> Self {
        self.object = self.object.with_color(ObjectColorFilter::Colorless);
        self
    }

    /// Restrict to spells controlled by the acting/resolving player.
    #[must_use]
    pub const fn controlled(mut self) -> Self {
        self.object = self.object.controlled();
        self
    }

    /// Restrict to spells cast from the ability controller's library.
    #[must_use]
    pub const fn from_own_library(mut self) -> Self {
        self.cast_zone = SpellCastZoneFilter::OwnLibrary;
        self
    }

    /// Restrict to spells cast directly from a graveyard.
    #[must_use]
    pub const fn from_graveyard(mut self) -> Self {
        self.cast_zone = SpellCastZoneFilter::Graveyard;
        self
    }

    /// Restrict to spells cast directly from exile.
    #[must_use]
    pub const fn from_exile(mut self) -> Self {
        self.cast_zone = SpellCastZoneFilter::Exile;
        self
    }

    /// Restrict to spells cast directly from a player's hand.
    #[must_use]
    pub const fn from_hand(mut self) -> Self {
        self.cast_zone = SpellCastZoneFilter::Hand;
        self
    }

    /// Restrict to spells not cast from their owner's hand (including copies).
    #[must_use]
    pub const fn not_from_owners_hand(mut self) -> Self {
        self.cast_zone = SpellCastZoneFilter::NotOwnersHand;
        self
    }

    /// Restrict to spells cast from linked exile of the ability source.
    #[must_use]
    pub const fn from_linked_exile(mut self) -> Self {
        self.cast_zone = SpellCastZoneFilter::LinkedExile;
        self
    }

    /// Restrict to spells with exactly one target.
    #[must_use]
    pub const fn single_target(mut self) -> Self {
        self.target_shape = SpellTargetShape::SingleTarget;
        self
    }

    /// Restrict to spells targeting at least one player.
    #[must_use]
    pub const fn targeting_player(mut self) -> Self {
        self.target_shape = SpellTargetShape::TargetingPlayer;
        self
    }

    /// Restrict to spells targeting only the ability source permanent.
    #[must_use]
    pub const fn targeting_only_source(mut self) -> Self {
        self.target_shape = SpellTargetShape::TargetingOnlySource;
        self
    }

    /// Restrict to spells targeting at least one object matching `filter`.
    #[must_use]
    pub const fn targeting_object(mut self, filter: SpellTargetObjectFilter) -> Self {
        self.target_shape = SpellTargetShape::TargetingObject(filter);
        self
    }

    /// Restrict to the Nth spell cast this turn.
    #[must_use]
    pub const fn ordinal_this_turn(mut self, ordinal: NonZeroU32) -> Self {
        self.ordinal_this_turn = Some(ordinal);
        self
    }

    /// Restrict to spells with mana value strictly above controller's experience counters.
    #[must_use]
    pub const fn above_experience(mut self) -> Self {
        self.special = SpellSpecialFilter::AboveExperience;
        self
    }

    /// Restrict to creature spells sharing the source's entry-chosen creature subtype.
    #[must_use]
    pub const fn of_chosen_entry_type(mut self) -> Self {
        self.special = SpellSpecialFilter::ChosenEntryCreatureType;
        self
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        self.object.rewrite_creature_type(from, to);
        if let SpellTargetShape::TargetingObject(ref mut target_filter)
        | SpellTargetShape::TargetingOnlyObject(ref mut target_filter)
        | SpellTargetShape::TargetingPlayerOrObject {
            object: ref mut target_filter,
            ..
        } = self.target_shape
            && target_filter.subtype == Some(from)
        {
            target_filter.subtype = Some(to);
        }
    }

    /// Validate that every referenced creature subtype exists in `vocabulary`.
    pub(crate) fn validate_vocabulary(
        self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.object.validate_vocabulary(vocabulary)?;
        if let SpellTargetShape::TargetingObject(target_filter)
        | SpellTargetShape::TargetingOnlyObject(target_filter)
        | SpellTargetShape::TargetingPlayerOrObject {
            object: target_filter,
            ..
        } = self.target_shape
            && let Some(id) = target_filter.subtype
            && vocabulary.label(id).is_none()
        {
            return Err(DefinitionError::InvalidCreatureSubtypes);
        }
        Ok(())
    }

    /// Match card types alone (used when only copiable card types are available, e.g. spell copies).
    #[must_use]
    pub(crate) fn matches_card_types(self, types: &BTreeSet<CardType>) -> bool {
        self.cast_zone == SpellCastZoneFilter::Any
            && self.target_shape == SpellTargetShape::Any
            && self.ordinal_this_turn.is_none()
            && self.special == SpellSpecialFilter::None
            && self.object.matches_card_types_only(types)
    }

    /// Match the static appearance of a cast spell (types, supertypes, subtypes, colors, historic).
    #[must_use]
    pub(crate) fn matches_spell_appearance(self, spell: &SupportedAppearance) -> bool {
        self.object.matches_spell_appearance(spell)
    }

    /// Match a spell's evaluated characteristics for static cost discounts and flash permissions.
    #[must_use]
    pub(crate) fn matches_characteristics(
        self,
        spell: &ObjectCharacteristics,
        aura_or_equipment: bool,
        source_entry_type: Option<CreatureTypeId>,
    ) -> bool {
        if self.special == SpellSpecialFilter::AuraOrEquipment {
            return aura_or_equipment;
        }
        if self.special == SpellSpecialFilter::ChosenEntryCreatureType {
            return spell.is_creature()
                && source_entry_type
                    .is_some_and(|kind| spell.current_creature_subtypes.contains(&kind));
        }
        let match_clause = |c: ObjectClause| {
            if !c.any_types.matches_any(&spell.current_types)
                || !c.required_types.matches_all(&spell.current_types)
                || !c.forbidden_types.matches_none(&spell.current_types)
                || !c.required_supertypes.matches_all(&spell.current_supertypes)
                || !c
                    .forbidden_supertypes
                    .matches_none(&spell.current_supertypes)
            {
                return false;
            }
            let mv_matches = match c.mana_value {
                ManaValueFilter::Any => true,
                ManaValueFilter::AtMost(max) => spell.defined.mana_value <= i64::from(max).into(),
                ManaValueFilter::AtLeast(min) => spell.defined.mana_value >= i64::from(min).into(),
                ManaValueFilter::Equal(exact) => {
                    spell.defined.mana_value == i64::from(exact).into()
                }
                ManaValueFilter::Even => {
                    spell.defined.mana_value.nonnegative_half_rounded_up()
                        == spell.defined.mana_value.nonnegative_half_rounded_down()
                }
                ManaValueFilter::Odd => {
                    spell.defined.mana_value.nonnegative_half_rounded_up()
                        != spell.defined.mana_value.nonnegative_half_rounded_down()
                }
                ManaValueFilter::AtMostX | ManaValueFilter::EqualX | ManaValueFilter::AtLeastX => {
                    false
                }
                ManaValueFilter::CompareAnchor { .. }
                | ManaValueFilter::ExactGenericOnly { .. } => true,
            };
            if !mv_matches {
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
                let Some(pt) = spell.power_toughness.as_ref() else {
                    return false;
                };
                if !size.matches_pt(&pt.derived.power, &pt.derived.toughness) {
                    return false;
                }
            }
            if let Some(pf) = c.printing
                && !pf.needs_runtime_context()
                && !super::matches_static_printing_metadata(
                    pf,
                    spell.printing_metadata.as_deref(),
                    spell.extended_printing_metadata.as_deref(),
                )
                .unwrap_or(false)
            {
                return false;
            }
            if c.required_counter_kind.is_some() || c.forbidden_counter_kind.is_some() {
                return false;
            }
            let is_aura = matches!(
                spell.attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(_))
            );
            if !c
                .subtypes
                .matches_sets(
                    &spell.current_creature_subtypes,
                    &spell.current_land_subtypes,
                    &spell.current_artifact_subtypes,
                    &spell.current_enchantment_subtypes,
                    &spell.current_planeswalker_subtypes,
                    &spell.current_spell_subtypes,
                    is_aura,
                )
                .unwrap_or(false)
            {
                return false;
            }
            if !c.color.matches(&spell.current_colors) {
                return false;
            }
            if let PowerFilter::AtLeast(min) = c.power
                && !spell
                    .power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.derived.power >= i64::from(min).into())
            {
                return false;
            }
            let is_historic = spell.has_type(CardType::Artifact)
                || spell.current_supertypes.contains(&Supertype::Legendary)
                || spell
                    .current_enchantment_subtypes
                    .contains(&super::EnchantmentSubtype::Saga);
            if c.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
                && !spell.has_minus_one_counter
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SADDLED) && !spell.saddled {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_ADVENTURE) && !spell.defined.has_adventure {
                return false;
            }
            if !spell.printed_text.matches_non_static_keyword_flags(c.flags) {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_ENCHANT_CREATURE)
                && !matches!(
                    spell
                        .attachment_kind
                        .as_ref()
                        .and_then(crate::attachment::AttachmentKind::aura_restriction),
                    Some(
                        crate::attachment::EnchantRestriction::Creature
                            | crate::attachment::EnchantRestriction::NonblackCreature
                            | crate::attachment::EnchantRestriction::CreatureYouControl
                            | crate::attachment::EnchantRestriction::CreatureAnOpponentControls
                    )
                )
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_X_IN_COST) && !spell.defined.has_x_in_cost {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST)
                && !spell.defined.has_phyrexian_in_cost
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::HAS_TOXIC)
                && !spell
                    .toxic_value
                    .as_ref()
                    .is_some_and(crate::RulesInteger::is_positive)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NO_ABILITIES) && !spell.has_no_abilities() {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::KICKED)
                || c.flags.contains(ObjectFilterFlags::RENOWNED)
                || c.flags.contains(ObjectFilterFlags::MONSTROUS)
                || c.flags.contains(ObjectFilterFlags::SUSPECTED)
                || c.flags.contains(ObjectFilterFlags::GOADED)
                || c.flags.contains(ObjectFilterFlags::SOLVED)
                || c.flags.contains(ObjectFilterFlags::PREPARED)
                || c.flags.contains(ObjectFilterFlags::EXERTED)
            {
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
            if c.flags
                .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
                && !source_entry_type
                    .is_some_and(|kind| spell.current_creature_subtypes.contains(&kind))
            {
                return false;
            }
            true
        };
        self.object.any_clause(|&c| match_clause(c))
    }
}
