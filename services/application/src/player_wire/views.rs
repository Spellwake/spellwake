//! Seat-safe projected records. Supplied projection facts require a real trusted
//! projector; shape checks never establish native visibility or authorization.
use super::*;
/// Locate the current participant view. Viewer and disclosure are server-selected.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerViewRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub context_id: Uuid,
}
impl PlayerViewRequest {
    /// # Errors
    /// Rejects absent game/context identities, including internally constructed nil IDs.
    pub fn validate(&self) -> Result<(), InvalidPlayerWire> {
        if self.game_id.is_nil() || self.context_id.is_nil() {
            return Err(InvalidPlayerWire);
        }
        Ok(())
    }
}
use crate::amount::Amount;
use std::collections::{BTreeMap, BTreeSet};
fn nullable_rules<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<RulesInteger>, D::Error> {
    Option::<RulesInteger>::deserialize(d)
}
/// Additional effect carried by a floating unit of mana.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerManaSpendEffect {
    CommanderEntryCounters,
    SharedCommanderTypeScry,
    CommanderCastCountScry,
    RetainUntilCleanup,
    RetainUntilEndOfCombat,
    CantBeCountered,
    GrantKeyword,
    GrantRiot,
    EntryPlusOneCounters,
    EntryPlusOneAndHexproofUntilNextTurn,
    CastDraw,
    CastGainLife,
    CastScry,
    CastCopySpell,
    ExileOnResolveLinked,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaLot {
    pub id: u64,
    pub color: ManaColor,
    pub effect: PlayerManaSpendEffect,
    pub amount: RulesCount,
}
/// Public counter names and exact nonnegative counts.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCounter {
    pub name: String,
    pub count: RulesCount,
}
/// Printed/public description, never effective arithmetic or private state text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCharacteristics {
    pub name: String,
    pub type_line: String,
    pub rules_text: String,
    #[serde(deserialize_with = "crate::provider_json::optional_string")]
    pub mana_cost: Option<String>,
    #[serde(deserialize_with = "crate::provider_json::optional_string")]
    pub printed_power: Option<String>,
    #[serde(deserialize_with = "crate::provider_json::optional_string")]
    pub printed_toughness: Option<String>,
    #[serde(deserialize_with = "crate::provider_json::optional_string")]
    pub printed_loyalty: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed_defense: Option<String>,
}
impl PlayerCharacteristics {
    pub(crate) fn valid(&self) -> bool {
        !self.name.is_empty()
            && display_text(&self.name, 256)
            && display_text(&self.type_line, 1024)
            && display_text(&self.rules_text, 8192)
            && self.mana_cost.as_ref().is_none_or(|x| display_text(x, 256))
            && [
                &self.printed_power,
                &self.printed_toughness,
                &self.printed_loyalty,
                &self.printed_defense,
            ]
            .iter()
            .all(|x| x.as_ref().is_none_or(|s| display_text(s, 128)))
    }
}
/// Concealed identity cannot carry a hidden printing, name, oracle text or image.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerObjectIdentity {
    Known {
        #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
        definition_id: Option<Uuid>,
        #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
        printing_id: Option<Uuid>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::identifiers::present_uuid"
        )]
        custom_card_revision_id: Option<Uuid>,
        #[serde(deserialize_with = "crate::provider_json::object")]
        characteristics: Box<PlayerCharacteristics>,
        current_names: spellwake_contracts::names::ObjectNames,
    },
    Concealed {},
}
/// A public creature-type label; syntax alone is not vocabulary membership.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PlayerCreatureTypeLabel(String);
impl TryFrom<String> for PlayerCreatureTypeLabel {
    type Error = InvalidPlayerWire;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        // Both native label domains use exact, nonempty, trim/control-free text.
        let label = spellwake_contracts::names::EnglishCardName::new(value)
            .map_err(|_| InvalidPlayerWire)?;
        Ok(Self(label.into()))
    }
}
impl From<PlayerCreatureTypeLabel> for String {
    fn from(value: PlayerCreatureTypeLabel) -> String {
        value.0
    }
}
impl PlayerCreatureTypeLabel {
    /// Exact original label for the pinned native vocabulary lookup.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
/// Actual fixed-symbol cost of a Power-up activation in this game state.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPowerUpCost {
    pub generic: RulesCount,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub required: Vec<ManaSpend>,
}
/// An issued public ability reference, not a native ability ID or legality claim.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerAbilityInput {
    /// Empty for an ability that can be activated from any zone.
    pub zones: Vec<PlayerZoneKind>,
    pub taps_source: bool,
    pub chosen_x: bool,
    pub loyalty_x: bool,
    pub needs_target: bool,
    pub multiple_targets: bool,
    pub selected_cost: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastManaOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_color: Option<ManaColor>,
    pub produces: Vec<ManaSpend>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPowerContributor {
    pub source: PlayerHandle,
    pub power: Option<spellwake_contracts::RulesInteger>,
    pub alternative: Option<PlayerCounter>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPowerCost {
    pub minimum: RulesCount,
    pub contributors: Vec<PlayerPowerContributor>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerAbilityView {
    /// No selected objects are charged when the optional target is omitted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub object_cost_on_target: bool,
    /// Ordered payment choices from this player's legal activation quote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_cost_steps: Vec<PlayerObjectCostStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_cost: Option<PlayerPowerCost>,
    /// Original Oracle wording for this handle. Synthetic actions have no printed paragraph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<PlayerAbilityInput>,
    /// Live priority probe result. Absent when no activation probe ran, e.g. during payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_activate: Option<bool>,
    /// Verified current payment and targets of a standard activation, for the priority holder only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<PlayerCastOffer>,
    /// Direct mana production when the current source has exactly one fixed output color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_color: Option<ManaColor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast_mana: Vec<PlayerCastManaOption>,
    /// Present on currently available Power-up ability definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_up_cost: Option<PlayerPowerUpCost>,
    /// The once-per-incarnation activation has already been used.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exhausted: bool,
    /// Deterministic per-object ability identity across view refreshes for the same viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stable_key: Option<String>,
    pub handle: PlayerHandle,
    pub kind: PlayerAbilityKind,
    pub label: String,
}
/// Expected source/object/ability-kind relation supplied by the native projector.
#[derive(Clone)]
pub struct PlayerAbilityBinding {
    pub source: PlayerHandle,
    pub handle: PlayerHandle,
    pub kind: PlayerAbilityKind,
}
/// Prospective mana price and ability index shown to the face-down permanent's controller.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerFaceUpOption {
    pub ability: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_count: Option<u8>,
    pub generic: RulesCount,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub required: Vec<ManaSpend>,
}
/// Combat damage attributed to one physical commander against a seat.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCommanderDamage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss_threshold: Option<RulesCount>,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub amount: RulesCount,
}
/// Independent cast and damage records, retained after the commander changes zones.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCommanderView {
    pub command_zone_casts: RulesCount,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub combat_damage: Vec<PlayerCommanderDamage>,
}
/// Supported subtype of an instant or sorcery.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PlayerSpellSubtype {
    Arcane,
    Adventure,
    Lesson,
    Trap,
    Omen,
}
/// Independently public effective values. No free name/oracle/identity field.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPublicProperties {
    pub card_types: Vec<PlayerCardType>,
    pub supertypes: Vec<PlayerSupertype>,
    pub creature_types: Vec<PlayerCreatureTypeLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_creature_type: Option<PlayerCreatureTypeLabel>,
    pub land_types: Vec<PlayerLandType>,
    /// Effective artifact subtypes, independently of card names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifact_types: Vec<String>,
    /// Effective enchantment subtypes, independently of card names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enchantment_types: Vec<String>,
    /// Effective planeswalker subtypes, kept separate from the card name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planeswalker_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spell_types: Vec<PlayerSpellSubtype>,
    pub colors: Vec<ManaColor>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renowned: bool,
    /// True when a continuous effect removed printed abilities (Layer 6 AbilityRemoval::All/NonMana or CR 305.7 basic land overwrite).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub abilities_removed: bool,
    pub keywords: Vec<PlayerKeyword>,
    /// Printed keywords stripped by Layer 6 selective removal (e.g. Archetype of Imagination, Shadowspear, AllKeywords).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_keywords: Vec<PlayerKeyword>,
    #[serde(deserialize_with = "nullable_rules")]
    pub power: Option<RulesInteger>,
    #[serde(deserialize_with = "nullable_rules")]
    pub toughness: Option<RulesInteger>,
    /// Layer 7b base power (before Layer 7c/7d counters, anthems, and pumps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_power: Option<RulesInteger>,
    /// Layer 7b base toughness (before Layer 7c/7d counters, anthems, and pumps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_toughness: Option<RulesInteger>,
}
impl PlayerPublicProperties {
    fn valid(
        &self,
        vocabulary: Option<&spellwake_contracts::creature_types::CreatureTypeVocabulary>,
    ) -> bool {
        self.artifact_types
            .iter()
            .all(|kind| spellwake_engine::program::ArtifactSubtype::from_wire_label(kind).is_some())
            && unique(self.artifact_types.iter())
            && (self.artifact_types.is_empty()
                || self.card_types.contains(&PlayerCardType::Artifact))
            && self.enchantment_types.iter().all(|kind| {
                spellwake_engine::program::EnchantmentSubtype::from_wire_label(kind).is_some()
            })
            && self.chosen_creature_type.as_ref().is_none_or(|label| {
                vocabulary.is_none_or(|v| v.resolve_label(label.as_str()).is_some())
            })
            && unique(self.enchantment_types.iter())
            && (self.enchantment_types.is_empty()
                || self.card_types.contains(&PlayerCardType::Enchantment))
            && self.planeswalker_types.iter().all(|kind| {
                spellwake_engine::program::PlaneswalkerSubtype::from_label(kind).is_some()
            })
            && unique(self.planeswalker_types.iter())
            && (self.planeswalker_types.is_empty()
                || self.card_types.contains(&PlayerCardType::Planeswalker)
                || self.card_types.contains(&PlayerCardType::Emblem))
            && self.supertypes.len() <= 5
            && unique(self.supertypes.iter())
            && self.land_types.len() <= 17
            && unique(self.land_types.iter())
            && self.spell_types.len() <= 5
            && unique(self.spell_types.iter())
            && (self.spell_types.is_empty()
                || self.card_types.contains(&PlayerCardType::Instant)
                || self.card_types.contains(&PlayerCardType::Sorcery))
            && list(&self.creature_types)
            && unique(self.creature_types.iter())
            && self
                .creature_types
                .iter()
                .all(|label| vocabulary.is_some_and(|v| v.resolve_label(label.as_str()).is_some()))
            && self.card_types.len() <= 8
            && unique(self.card_types.iter())
            && self.colors.len() <= 5
            && unique(self.colors.iter())
            && !self.colors.contains(&ManaColor::Colourless)
            && list(&self.keywords)
            && unique(self.keywords.iter())
            && list(&self.removed_keywords)
            && unique(self.removed_keywords.iter())
            && (self.base_power.is_some() == self.base_toughness.is_some())
            && (self.base_power.is_none() || (self.power.is_some() && self.toughness.is_some()))
    }
}
/// Visible object/public seat subject; stack entries have no counters/attachment role.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PlayerTarget", into = "PlayerTarget")]
pub struct VisibleSubject(PlayerTarget);
impl TryFrom<PlayerTarget> for VisibleSubject {
    type Error = InvalidPlayerWire;
    fn try_from(value: PlayerTarget) -> Result<Self, Self::Error> {
        if matches!(value, PlayerTarget::Stack { .. }) || !value.valid() {
            Err(InvalidPlayerWire)
        } else {
            Ok(Self(value))
        }
    }
}
impl From<VisibleSubject> for PlayerTarget {
    fn from(value: VisibleSubject) -> Self {
        value.0
    }
}
impl VisibleSubject {
    /// Public subject role, never a native local identifier.
    pub fn target(&self) -> &PlayerTarget {
        &self.0
    }
}
/// How an exile permission changes the mana that can pay for this spell.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExileManaPermission {
    AnyColor,
    AnyType,
}

/// A visible board record can have a concealed identity, e.g. a face-down permanent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerTransformFace {
    pub back_face_up: bool,
    pub opposite: PlayerCharacteristics,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerObject {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ring_bearer: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goaded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_sector: Option<u8>,
    /// Public designation of the chosen card while it remains outside the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revealed_companion: bool,
    /// Number of successful merges in this battlefield incarnation (CR 730).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times_mutated: Option<RulesCount>,
    /// Current battle protector, if this visible object is a battle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protector_seat_id: Option<Uuid>,
    /// Printed Adventure description visible to a viewer who knows the physical card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adventure_face: Option<PlayerCharacteristics>,
    /// Left and right printed spell faces, in reading order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_faces: Option<[PlayerCharacteristics; 2]>,
    /// Opposite physical face only when this viewer knows the card's identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform_face: Option<PlayerTransformFace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commander: Option<PlayerCommanderView>,
    pub handle: PlayerHandle,
    pub zone: PlayerHandle,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub owner_seat_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
    pub controller_seat_id: Option<Uuid>,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub identity: PlayerObjectIdentity,
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub public_properties: Option<PlayerPublicProperties>,
    pub tapped: bool,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub counters: Vec<PlayerCounter>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub abilities: Vec<PlayerAbilityView>,
    pub damage_marked: RulesCount,
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub attached_to: Option<VisibleSubject>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub saddled: bool,
    /// This spell or permanent is an Aura because it was cast bestowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bestowed: bool,
    /// Turn on which this visible exile incarnation became plotted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plotted_on_turn: Option<RulesCount>,
    /// The viewer may play this exact exiled card for the remainder of this turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_play_from_exile: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_cast_free_from_exile: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_exile_types: Vec<PlayerCardType>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_play_from_library: bool,
    /// Whether mana of any color or any type may pay this spell’s mana requirements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_mana: Option<ExileManaPermission>,
    /// Turn on which this exact publicly exiled card was warped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warped_on_turn: Option<RulesCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<PlayerFaceDownKind>,
    /// This card is face down in exile, independently of a foretell action.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exiled_face_down: bool,
    /// Relative order of the visible face-down objects in this zone, oldest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down_order: Option<RulesCount>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub face_up_options: Vec<PlayerFaceUpOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foretold_on_turn: Option<RulesCount>,
}
/// The concealed portion of any zone is anonymous, including mixed visibility.
/// Order-unknown visible portions use sorted opaque handles, not native order.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "visibility",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerZone {
    Hidden {
        handle: PlayerHandle,
        zone_type: PlayerZoneKind,
        #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
        owner_seat_id: Option<Uuid>,
        hidden_count: RulesCount,
    },
    Visible {
        handle: PlayerHandle,
        zone_type: PlayerZoneKind,
        #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
        owner_seat_id: Option<Uuid>,
        objects: Vec<PlayerHandle>,
        order_known: bool,
    },
    Mixed {
        handle: PlayerHandle,
        zone_type: PlayerZoneKind,
        #[serde(deserialize_with = "crate::identifiers::nullable_uuid")]
        owner_seat_id: Option<Uuid>,
        objects: Vec<PlayerHandle>,
        hidden_count: RulesCount,
        order_known: bool,
    },
}
impl PlayerZone {
    /// Scoped public zone handle.
    pub fn handle(&self) -> &PlayerHandle {
        match self {
            Self::Hidden { handle, .. }
            | Self::Visible { handle, .. }
            | Self::Mixed { handle, .. } => handle,
        }
    }
    /// Native zone role, without native ownership IDs.
    pub fn zone_type(&self) -> PlayerZoneKind {
        match self {
            Self::Hidden { zone_type, .. }
            | Self::Visible { zone_type, .. }
            | Self::Mixed { zone_type, .. } => *zone_type,
        }
    }
    /// Player-owned library/hand/graveyard versus shared native zones.
    pub fn owner_seat_id(&self) -> Option<Uuid> {
        match self {
            Self::Hidden { owner_seat_id, .. }
            | Self::Visible { owner_seat_id, .. }
            | Self::Mixed { owner_seat_id, .. } => *owner_seat_id,
        }
    }
    /// Only the public/visible part. Concealed entries never get stable ordered IDs.
    pub fn objects(&self) -> &[PlayerHandle] {
        match self {
            Self::Hidden { .. } => &[],
            Self::Visible { objects, .. } | Self::Mixed { objects, .. } => objects,
        }
    }
    /// Whether native order of the visible portion is explicitly disclosed.
    pub fn order_known(&self) -> bool {
        match self {
            Self::Hidden { .. } => false,
            Self::Visible { order_known, .. } | Self::Mixed { order_known, .. } => *order_known,
        }
    }
    fn count(&self) -> RulesInteger {
        let visible = RulesInteger::from_usize(self.objects().len());
        match self {
            Self::Hidden { hidden_count, .. } | Self::Mixed { hidden_count, .. } => {
                visible.plus(hidden_count.as_rules_integer())
            }
            Self::Visible { .. } => visible,
        }
    }
    fn valid(&self, roster: &[Uuid], ordered: &BTreeSet<PlayerHandle>) -> bool {
        let personal = matches!(
            self.zone_type(),
            PlayerZoneKind::Library
                | PlayerZoneKind::Hand
                | PlayerZoneKind::Graveyard
                | PlayerZoneKind::OutsideTheGame
        );
        let ownership = if personal {
            self.owner_seat_id().is_some_and(|x| roster.contains(&x))
        } else {
            self.owner_seat_id().is_none()
        };
        let ids = self.objects();
        let order = if self.order_known() {
            ordered.contains(self.handle())
        } else {
            ids.windows(2).all(|x| x[0] < x[1])
        };
        ownership
            && list(ids)
            && unique(ids.iter())
            && order
            && match self {
                Self::Mixed { hidden_count, .. } => !ids.is_empty() && positive(hidden_count),
                _ => true,
            }
    }
}
fn zero_speed(value: &u8) -> bool {
    *value == 0
}
/// Public source-independent emblem rules.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerEmblem {
    PreventAllButOne {},
    LoyaltyAnyTurn {},
    ReturnFallenArtifacts {},
    UnlimitedHandWithGraveyardReturn {},
    SacrificeCreatureGainLifeDraw {},
    UpkeepDamage {
        amount: RulesInteger,
    },
    SpellcastDamage {
        amount: RulesInteger,
        noncreature_only: bool,
    },
    ControlledCreatureBonus {
        power: RulesInteger,
        toughness: RulesInteger,
        keywords: Vec<PlayerKeyword>,
    },
    Authored {
        label: String,
    },
}
/// Public status of a permanent currently phased out of play.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPhasedPermanent {
    pub names: Vec<String>,
    pub face_down: bool,
    pub tapped: bool,
    pub phase_in_seat_id: Uuid,
    pub loyalty: Option<RulesCount>,
}
/// Only the seat's owner can see a role until the table reveals it.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerKingdomsRole {
    King,
    Knight,
    Bandit,
    Assassin,
    Usurper,
}

/// Per-seat information scoped to the authenticated viewer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSeatView {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared_team_life: bool,
    /// One public total per commander and recipient absent from visible objects.
    /// Preserve equal partner amounts without exposing a hidden card or zone.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub other_commander_damage: Vec<PlayerCommanderDamage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kingdoms_role: Option<PlayerKingdomsRole>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kingdoms_revealed: bool,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub phased_out: Vec<PlayerPhasedPermanent>,
    /// Persistent emblems controlled by this player.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub emblems: Vec<PlayerEmblem>,
    /// Whether this player currently holds the monarch designation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub monarch: bool,
    /// Whether this player earned the city's blessing during this game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub city_blessing: bool,
    /// Speed is zero before the player first starts their engines.
    #[serde(default, skip_serializing_if = "zero_speed")]
    pub speed: u8,
    /// Description publicly revealed at this cut, independent of hidden-zone handles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_reveal: Option<PlayerCharacteristics>,
    /// All publicly revealed faces when a search reveals more than one card.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub search_reveals: Vec<PlayerCharacteristics>,
    /// Printed faces disclosed as the cards left play or as the game ended.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub face_down_reveals: Vec<PlayerCharacteristics>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub cascade_reveals: Vec<PlayerCharacteristics>,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    /// Shared team index in team variants (Two-Headed Giant / Three-Headed Giant).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_id: Option<u8>,
    /// Seat in the playing circle for Team vs. Team and Alternating Teams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_position: Option<u8>,
    /// Position in the Emperor circle. The two center seats are 1 and 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emperor_position: Option<u8>,
    pub life: RulesInteger,
    pub poison: RulesCount,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub counters: Vec<PlayerCounter>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub mana_pool: Vec<ManaSpend>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub restricted_mana: Vec<super::actions::PlayerRestrictedManaSpend>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub mana_lots: Vec<PlayerManaLot>,
    pub hand_count: RulesCount,
    pub library_count: RulesCount,
    pub eliminated: bool,
}
/// Current native turn position; opening decisions can precede a turn entirely.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerDayNight {
    Day,
    Night,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerTurn {
    /// Omitted while the game is neither day nor night.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_night: Option<PlayerDayNight>,
    pub number: RulesCount,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    pub active_seat_ids: Vec<Uuid>,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    pub priority_seat_ids: Vec<Uuid>,
    pub phase: PlayerPhase,
    pub step: PlayerStep,
}
impl PlayerTurn {
    fn valid(&self, roster: &[Uuid]) -> bool {
        let phase = match self.step {
            PlayerStep::Untap | PlayerStep::Upkeep | PlayerStep::Draw => PlayerPhase::Beginning,
            PlayerStep::PrecombatMain => PlayerPhase::PrecombatMain,
            PlayerStep::PostcombatMain => PlayerPhase::PostcombatMain,
            PlayerStep::End | PlayerStep::Cleanup => PlayerPhase::Ending,
            _ => PlayerPhase::Combat,
        };
        positive(&self.number)
            && self.active_seat_ids.len() <= 6
            && self.priority_seat_ids.len() <= 6
            && unique(self.active_seat_ids.iter())
            && unique(self.priority_seat_ids.iter())
            && self
                .active_seat_ids
                .iter()
                .chain(&self.priority_seat_ids)
                .all(|x| roster.contains(x))
            && self.phase == phase
    }
}
/// Ordered bottom-to-top public stack, separate from underlying object identities.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerStackEntry {
    /// The newest entry can be at the back of the resolution queue.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub newest: bool,
    /// An announced spell still in its mana window, before commitment.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_payment: bool,
    /// Public spell being copied, only while it remains on the stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_x: Option<RulesCount>,
    /// Printed zero-based modes in resolution order, including repetitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<u8>,
    pub handle: PlayerHandle,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub controller_seat_id: Uuid,
    #[serde(deserialize_with = "nullable_handle")]
    pub source_object: Option<PlayerHandle>,
    pub label: String,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub targets: Vec<PlayerTarget>,
    /// Bound occurrences with no current permitted public reference. This is
    /// not a legality judgment and never rebinds a departed incarnation.
    pub unavailable_targets: RulesCount,
    /// Currently visible exact objects which paid this crew or saddle cost.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visible_contributors: Vec<PlayerHandle>,
}
pub(super) fn counters_valid(values: &[PlayerCounter]) -> bool {
    list(values)
        && unique(values.iter().map(|x| &x.name))
        && values
            .iter()
            .all(|x| !x.name.is_empty() && display_text(&x.name, 128))
}
pub(super) fn target_in(
    t: &PlayerTarget,
    objects: &BTreeSet<PlayerHandle>,
    stack: &BTreeSet<PlayerHandle>,
    roster: &[Uuid],
) -> bool {
    match t {
        PlayerTarget::Object { handle } => objects.contains(handle),
        PlayerTarget::Stack { handle } => stack.contains(handle),
        PlayerTarget::Seat { seat_id } => roster.contains(seat_id),
    }
}
/// Independently supplied projection scope from the accepted native/source adapter.
/// Neither serializable nor proof-bearing: these facts require actual qualification.
pub struct PlayerProjectionFacts<'a> {
    pub basis: &'a PlayerBasis,
    pub viewer: Uuid,
    pub roster: &'a [Uuid],
    pub through_sequence: &'a Amount,
    pub visible_objects: &'a [PlayerHandle],
    pub known_identities: &'a [PlayerHandle],
    pub ordered_zones: &'a [PlayerHandle],
    pub authorized_full_disclosure: bool,
    pub creature_vocabulary:
        Option<&'a spellwake_contracts::creature_types::CreatureTypeVocabulary>,
    pub ability_bindings: &'a [PlayerAbilityBinding],
}
/// A verified mana activation, optionally followed by an exact color decision.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaTap {
    pub source: PlayerHandle,
    pub ability: PlayerHandle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_color: Option<ManaColor>,
}
/// One printed mode of a modal spell, as offered by the legal surface probe.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastModeOffer {
    pub mode: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_repeat: bool,
    pub label: String,
    pub targets: Option<Vec<PlayerTarget>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}
/// One optional kicker / multikicker cast variant verified legal by the server probe.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastKickerOffer {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_choices: Vec<super::actions::PlayerHybridSide>,
    pub index: u16,
    /// A second distinct one-time kicker in this complete quote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_index: Option<u16>,
    pub times: u8,
    pub label: String,
    #[serde(default)]
    pub cost: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<PlayerManaTap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pay_sources: Vec<PlayerHandle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub payment: Option<PlayerPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<PlayerTarget>>,
}
/// One affordable value of `X` for an X-cost spell, with exact server-authored taps & targets.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastXOffer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<Vec<PlayerCastSlotOffer>>,
    /// Lookup key for a target search on this authenticated view only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_query: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_plans: Vec<Vec<Vec<PlayerTarget>>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_slot_targets: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_choices: Vec<super::actions::PlayerHybridSide>,
    pub x: u32,
    #[serde(default)]
    pub cost: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<PlayerManaTap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pay_sources: Vec<PlayerHandle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub payment: Option<PlayerPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<PlayerTarget>>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastDivision {
    #[serde(with = "super::division")]
    pub total: RulesInteger,
    pub maximum: u16,
    /// At least one of these targets must appear in the divided or fixed groups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub require_one_of: Vec<PlayerTarget>,
}
/// One verified target slot of a multi-target spell (e.g. Bite Down, Searing Blaze).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastSlotOffer {
    /// Each set needs one hit across all selected groups. Only on the first slot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub require_each_of: Vec<Vec<PlayerTarget>>,
    /// Lower bound on the first slot of a variable independent group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<u16>,
    /// A single independent slot can describe more than eight distinct picks.
    /// Without this field each slot still describes exactly one position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<u16>,
    /// Consecutive picks with the same index belong to one engine target group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u8>,
    /// Jointly verified assignments on the first slot preserve cross-slot restrictions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tuples: Vec<Vec<PlayerTarget>>,
    /// Row i describes allowed continuations after choosing target i.
    /// Bit j % 32 of word j / 32 selects target j of the next slot.
    /// On each nonterminal slot of a compact ordered chain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub second_target_masks: Vec<Vec<u32>>,
    /// Three jointly constrained slots use row i * second.len() + j
    /// to select the legal final targets after the exact prefix i,j.
    /// Rows of ceil(third.len()/32) words are packed consecutively.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub third_target_masks: Vec<u32>,
    /// Ordered, separate clauses choose without replacement across all domains.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub distinct_slots: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub division: Option<PlayerCastDivision>,
    pub ask: String,
    pub targets: Vec<PlayerTarget>,
}

fn valid_compact_slots(slots: &[PlayerCastSlotOffer], grouped: bool) -> bool {
    let prefix = slots.iter().any(|s| !s.third_target_masks.is_empty());
    if slots.iter().any(|s| s.distinct_slots) {
        return !prefix
            && grouped
            && slots.len() >= 3
            && slots[0].distinct_slots
            && slots
                .iter()
                .flat_map(|s| &s.targets)
                .collect::<BTreeSet<_>>()
                .len()
                >= slots.len()
            && slots.iter().enumerate().all(|(i, slot)| {
                (i == 0 || (!slot.distinct_slots && slot.require_each_of.is_empty()))
                    && slot.group.map(usize::from) == Some(i)
                    && slot.minimum.is_none()
                    && slot.maximum.is_none()
                    && slot.division.is_none()
                    && slot.tuples.is_empty()
                    && slot.second_target_masks.is_empty()
                    && unique(slot.targets.iter())
            });
    }
    if slots.iter().all(|s| s.second_target_masks.is_empty()) {
        return !prefix;
    }
    if !grouped
        || slots.len() < 2
        || slots
            .last()
            .is_some_and(|s| !s.second_target_masks.is_empty())
        || slots.iter().enumerate().any(|(i, s)| {
            s.group.map(usize::from) != Some(i)
                || s.minimum.is_some()
                || s.maximum.is_some()
                || s.division.is_some()
                || !s.tuples.is_empty()
                || !s.require_each_of.is_empty()
                || !list(&s.targets)
                || s.targets.is_empty()
                || !unique(s.targets.iter())
        })
    {
        return false;
    }
    let mut budget = MAX_PLAYER_ITEMS * MAX_PLAYER_ITEMS.div_ceil(32);
    if prefix {
        let [first, second, third] = slots else {
            return false;
        };
        let width = third.targets.len().div_ceil(32);
        let count = second.targets.len();
        let bits = &first.third_target_masks;
        if !second.third_target_masks.is_empty()
            || !third.third_target_masks.is_empty()
            || !second.second_target_masks.is_empty()
            || bits.len() != first.targets.len() * count * width
            || bits.len() + first.targets.len() * count.div_ceil(32) > budget
            || !valid_link(first, second)
        {
            return false;
        }
        let mut covered = vec![0u32; width];
        for (index, row) in bits.chunks_exact(width).enumerate() {
            let j = index % count;
            let enabled = first.second_target_masks[index / count][j / 32] & (1 << (j % 32)) != 0;
            if enabled != row.iter().any(|&word| word != 0) {
                return false;
            }
            for (word, mask) in covered.iter_mut().zip(row) {
                *word |= mask;
            }
        }
        return covered.iter().enumerate().all(|(i, &word)| {
            word == u32::MAX >> 32usize.saturating_sub(third.targets.len() - i * 32)
        });
    }
    slots.windows(2).all(|pair| {
        let size = pair[0].targets.len() * pair[1].targets.len().div_ceil(32);
        if size > budget {
            return false;
        }
        budget -= size;
        valid_link(&pair[0], &pair[1])
    })
}

fn valid_link(first: &PlayerCastSlotOffer, second: &PlayerCastSlotOffer) -> bool {
    let masks = &first.second_target_masks;
    if masks.len() != first.targets.len() {
        return false;
    }
    let width = second.targets.len().div_ceil(32);
    let mut covered = vec![0u32; width];
    for row in masks {
        if row.len() != width || row.iter().all(|&word| word == 0) {
            return false;
        }
        for (word, bits) in covered.iter_mut().zip(row) {
            *word |= bits;
        }
    }
    covered
        .iter()
        .enumerate()
        .all(|(i, &word)| word == u32::MAX >> 32usize.saturating_sub(second.targets.len() - i * 32))
}
/// One verified additional-cost / resource-payment cast variant (e.g. sacrifice, discard, Delve).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastCostOption {
    /// Printed modes in announcement order. A true flag consumes the next target slot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mode_slots: Vec<(u8, bool)>,
    /// Lookup key for a target search on this authenticated view only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_query: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_plans: Vec<Vec<Vec<PlayerTarget>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<super::actions::PlayerCastIntent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional: Vec<super::actions::PlayerAdditionalCost>,
    /// Bound independently for each verified promise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gift_recipient_seat_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<super::actions::PlayerCastFace>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adventure: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_alternative: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_choices: Vec<super::actions::PlayerHybridSide>,
    /// Interchangeable payments. The player chooses the exact handles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<PlayerHandle>,
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub cost: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<PlayerManaTap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pay_sources: Vec<PlayerHandle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub payment: Option<PlayerPayment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<super::actions::PlayerCastResource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<PlayerTarget>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<Vec<PlayerCastSlotOffer>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_slot_targets: bool,
}
/// Server-authored payment and targets for a spell or ordinary activation.
/// Never inferred client-side from card text or mana counting.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastOffer {
    /// Additional validated prices can be queried on this exact participant view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_more_prices: bool,
    /// Complete legal announcements. Each plan contains ordered groups, including
    /// empty groups. A non-slot activation has exactly one group.
    /// Lookup key for a target search on this authenticated view only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_query: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_plans: Vec<Vec<Vec<PlayerTarget>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub x_resources: Vec<super::actions::PlayerCastResource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_choices: Vec<super::actions::PlayerHybridSide>,
    /// Opaque object handle of the source.
    pub source: PlayerHandle,
    /// Exact source abilities in payment order, before the final command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<PlayerManaTap>,
    /// Verified legal targets for a targeted cast, or `None` for an untargeted cast.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<PlayerTarget>>,
    /// Ordered target slots for a multi-target spell (e.g. Bite Down, Searing Blaze).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<Vec<PlayerCastSlotOffer>>,
    /// When true, `slots` submits `slotTargets: [[t0], [t1], ...]`; otherwise `fixedTargets`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_slot_targets: bool,
    /// Printed modes for a modal spell, each carrying its own verified targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<PlayerCastModeOffer>>,
    /// Number of modes that must be chosen (1 when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choose: Option<u8>,
    /// Verified legal kicker / multikicker cast variants, when affordable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kicker_options: Option<Vec<PlayerCastKickerOffer>>,
    /// Verified legal X values for an X-cost spell, ordered ascending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_choices: Option<Vec<PlayerCastXOffer>>,
    /// Verified legal additional-cost / resource-backed cast variants (sacrifice, discard, Delve).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_options: Option<Vec<PlayerCastCostOption>>,
    /// Verified default cast resources when casting directly without choosing a cost option.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<super::actions::PlayerCastResource>,
    /// Printed mana cost string (such as `"{1}{R}"`), empty when free.
    #[serde(default)]
    pub cost: String,
    /// Untapped mana-source handles an automatic payment plan would tap.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pay_sources: Vec<PlayerHandle>,
    /// Exact `PlayerPayment` required when casting after tapping `pay_sources`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub payment: Option<PlayerPayment>,
}
/// Public scheme history and the designated seat. Hidden order stays in the engine.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerArchenemy {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub deck_size: u32,
    pub shared_life: bool,
    pub current: Option<String>,
    pub ongoing: Vec<String>,
    pub departed: Vec<String>,
}

/// Public die information. Only face-up planes appear among visible command cards.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPlanechase {
    #[serde(default)]
    pub rolls_this_turn: u32,
    #[serde(default)]
    pub departed: Vec<String>,
    pub next_roll_cost: u32,
    pub last_roll: Option<String>,
    pub can_roll: bool,
    pub deck_size: u32,
}

/// One declared attacking creature and the seat or planeswalker/battle it attacks.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCombatAttacker {
    pub attacker: PlayerHandle,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub defender: VisibleSubject,
}
/// One declared blocking creature and the ordered attackers it blocks.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCombatBlocker {
    pub blocker: PlayerHandle,
    pub attackers: Vec<PlayerHandle>,
}
/// Authoritative public combat assignments (declared attackers and blockers).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCombat {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attackers: Vec<PlayerCombatAttacker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<PlayerCombatBlocker>,
}
/// Cost order is significant. Only a reveal leaves its object available for a later step.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerObjectCostKind {
    Tap,
    Untap,
    Reveal,
    Sacrifice,
    Discard,
    Return,
    Exile,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerObjectCostStep {
    pub kind: PlayerObjectCostKind,
    pub count: u16,
    pub candidates: Vec<PlayerHandle>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaInput {
    pub color: ManaColor,
    pub minimum: RulesCount,
    pub maximum: RulesCount,
    pub unrestricted: RulesCount,
    pub restricted: Vec<PlayerRestrictedManaSpend>,
}

impl PlayerManaInput {
    pub(crate) fn contains(&self, payment: &PlayerPayment) -> bool {
        let amount = payment
            .spend
            .iter()
            .find(|s| s.color == self.color)
            .map(|s| s.amount.as_rules_integer().clone())
            .unwrap_or_else(|| 0.into());
        let mut generic_capable = self.unrestricted.as_rules_integer().clone();
        let mut colored_only = RulesInteger::from(0);
        if !list(&self.restricted)
            || self.unrestricted.as_rules_integer() > self.maximum.as_rules_integer()
            || !self.maximum.as_rules_integer().is_positive()
        {
            return false;
        }
        for row in &self.restricted {
            if !row.valid_limits()
                || row.color != self.color
                || !row.amount.as_rules_integer().is_positive()
            {
                return false;
            }
            let no_generic = row.disallows_generic();
            let cap = if no_generic {
                self.minimum.as_rules_integer()
            } else {
                self.maximum.as_rules_integer()
            };
            if row.amount.as_rules_integer() > cap {
                return false;
            }
            if no_generic {
                colored_only = colored_only.plus(row.amount.as_rules_integer());
            } else {
                generic_capable = generic_capable.plus(row.amount.as_rules_integer());
            }
        }
        let capacity =
            generic_capable.plus(&colored_only.min(self.minimum.as_rules_integer().clone()));
        self.minimum.as_rules_integer() <= &amount
            && &amount <= self.maximum.as_rules_integer()
            && self.maximum.as_rules_integer() <= &capacity
    }
}

/// A variable output bundle. The input payment and source are fixed by
/// the accompanying action. Small fixed pairs have individual offers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaBundle {
    pub colors: Vec<ManaColor>,
    pub minimum: RulesCount,
    pub maximum: RulesCount,
}

impl PlayerManaBundle {
    pub(crate) fn contains(&self, payment: &PlayerPayment) -> bool {
        let mut sum = RulesInteger::from(0);
        for item in &payment.spend {
            if !self.colors.contains(&item.color) || !item.amount.as_rules_integer().is_positive() {
                return false;
            }
            sum = sum.plus(item.amount.as_rules_integer());
        }
        !self.colors.is_empty()
            && self.colors.len() <= 6
            && unique(self.colors.iter())
            && unique(payment.spend.iter().map(|s| &s.color))
            && self.minimum.as_rules_integer() <= &sum
            && &sum <= self.maximum.as_rules_integer()
    }
}

/// An engine-validated non-spell action and its mana plan.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerActionOffer {
    /// Resolve the output again against the selected input before drafting a bundle.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quote_mana_output: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_inputs: Vec<PlayerManaInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_bundle: Option<PlayerManaBundle>,
    pub action: super::actions::PlayerAction,
    /// Interchangeable cost objects. The verified example fixes the required count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_candidates: Vec<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_cost_steps: Vec<PlayerObjectCostStep>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sacrifice_to_turn_up: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taps: Vec<PlayerManaTap>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSnapshot {
    /// Verified actions that do not use a regular spell or activation draft.
    /// Include an empty list so clients can distinguish no offers from older projections.
    #[serde(default)]
    pub action_offers: Vec<PlayerActionOffer>,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub basis: PlayerBasis,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub viewer_seat_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub players: Vec<PlayerSeatView>,
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub turn: Option<PlayerTurn>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub visible_objects: Vec<PlayerObject>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub zones: Vec<PlayerZone>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub stack: Vec<PlayerStackEntry>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub decisions: Vec<PlayerDecision>,
    /// Authoritative combat attackers and blockers during combat steps.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub combat: Option<PlayerCombat>,
    /// Server-authored legal cast offers for the viewer while holding priority.
    /// `Some(offers)` means the server authoritatively probed legal casts for this
    /// priority window (possibly empty); `None` means no priority cast probe applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast_offers: Option<Vec<PlayerCastOffer>>,
    /// Land plays from the same priority probe. An empty list rules out all land plays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land_play_offers: Option<Vec<PlayerHandle>>,
    /// Non-mana plays, activations, library inspection and special actions for this viewer at this revision.
    /// Omitted when the live priority probe did not run. Absence never permits a pass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_priority_action: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planechase: Option<PlayerPlanechase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archenemy: Option<PlayerArchenemy>,
    /// Authoritative viewer-safe movement transitions covering `(fromEventSequence, throughEventSequence]`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub movements: Option<PlayerMovementBatch>,
    pub through_event_sequence: Amount,
}
impl PlayerSnapshot {
    /// Validate complete supplied projection facts and all public reference/count paths.
    /// A qualified real projector must still establish the facts and actual information flow.
    /// # Errors
    /// Rejects foreign basis/viewer/frontier, identity/order leaks, missing zones,
    /// inconsistent counts, invalid descriptors and references outside the permitted view.
    pub fn validate(&self, facts: &PlayerProjectionFacts<'_>) -> Result<(), InvalidPlayerWire> {
        let valid = self.valid(facts);
        if valid {
            Ok(())
        } else {
            Err(InvalidPlayerWire)
        }
    }
    fn valid(&self, f: &PlayerProjectionFacts<'_>) -> bool {
        if self.basis != *f.basis
            || self.viewer_seat_id != f.viewer
            || self.through_event_sequence != *f.through_sequence
            || f.viewer.is_nil()
            || f.basis.game_id.is_nil()
            || f.basis.context_id.is_nil()
            || !(1..=6).contains(&f.roster.len())
            || !unique(f.roster.iter())
            || !f.roster.contains(&f.viewer)
            || f.roster.iter().any(Uuid::is_nil)
            || self
                .players
                .iter()
                .map(|x| x.seat_id)
                .ne(f.roster.iter().copied())
        {
            return false;
        }
        if self.archenemy.as_ref().is_some_and(|a| {
            a.seat_id.is_nil()
                || a.current.as_deref().is_some_and(str::is_empty)
                || !list(&a.ongoing)
                || a.ongoing.iter().any(String::is_empty)
                || !list(&a.departed)
                || a.departed.iter().any(String::is_empty)
        }) || self.planechase.as_ref().is_some_and(|p| {
            p.last_roll
                .as_deref()
                .is_some_and(|r| !matches!(r, "blank" | "chaos" | "planeswalk"))
                || p.departed.iter().any(String::is_empty)
        }) {
            return false;
        }
        if !list(&self.visible_objects)
            || !list(&self.stack)
            || !list(&self.decisions)
            || self.zones.len() < 3 * f.roster.len() + 4
            || self.zones.len() > 4 * f.roster.len() + 6
            || !unique(f.visible_objects.iter())
            || !unique(f.known_identities.iter())
            || !unique(f.ordered_zones.iter())
        {
            return false;
        }
        if !list(f.ability_bindings)
            || !unique(f.ability_bindings.iter().map(|x| (&x.source, &x.handle)))
        {
            return false;
        }
        let expected_abilities: BTreeSet<_> = f
            .ability_bindings
            .iter()
            .map(|x| (x.source.clone(), x.handle.clone(), x.kind))
            .collect();
        let actual_abilities: BTreeSet<_> = self
            .visible_objects
            .iter()
            .flat_map(|o| {
                o.abilities
                    .iter()
                    .map(|a| (o.handle.clone(), a.handle.clone(), a.kind))
            })
            .collect();
        if expected_abilities != actual_abilities {
            return false;
        }
        let objects: BTreeSet<_> = self
            .visible_objects
            .iter()
            .map(|x| x.handle.clone())
            .collect();
        let allowed: BTreeSet<_> = f.visible_objects.iter().cloned().collect();
        let known: BTreeSet<_> = f.known_identities.iter().cloned().collect();
        let ordered: BTreeSet<_> = f.ordered_zones.iter().cloned().collect();
        let stack: BTreeSet<_> = self.stack.iter().map(|x| x.handle.clone()).collect();
        let zones: BTreeMap<_, _> = self.zones.iter().map(|x| (x.handle().clone(), x)).collect();
        if objects != allowed
            || !known.is_subset(&objects)
            || objects.len() != self.visible_objects.len()
            || stack.len() != self.stack.len()
            || zones.len() != self.zones.len()
            || !ordered.iter().all(|x| zones.contains_key(x))
            || !self
                .visible_objects
                .windows(2)
                .all(|x| x[0].handle < x[1].handle)
            || !unique(
                self.zones
                    .iter()
                    .map(|z| (z.zone_type(), z.owner_seat_id())),
            )
        {
            return false;
        }
        for seat in f.roster {
            for kind in [
                PlayerZoneKind::Library,
                PlayerZoneKind::Hand,
                PlayerZoneKind::Graveyard,
            ] {
                if !self
                    .zones
                    .iter()
                    .any(|z| z.zone_type() == kind && z.owner_seat_id() == Some(*seat))
                {
                    return false;
                }
            }
        }
        for kind in [
            PlayerZoneKind::Battlefield,
            PlayerZoneKind::Stack,
            PlayerZoneKind::Exile,
            PlayerZoneKind::Command,
        ] {
            if !self
                .zones
                .iter()
                .any(|z| z.zone_type() == kind && z.owner_seat_id().is_none())
            {
                return false;
            }
        }
        let mut assigned = BTreeSet::new();
        for z in &self.zones {
            if !z.valid(f.roster, &ordered)
                || f.authorized_full_disclosure && !matches!(z, PlayerZone::Visible { .. })
            {
                return false;
            }
            for h in z.objects() {
                if !objects.contains(h) || !assigned.insert(h.clone()) {
                    return false;
                }
            }
        }
        if assigned != objects {
            return false;
        }
        for o in &self.visible_objects {
            let Some(z) = zones.get(&o.zone) else {
                return false;
            };
            if !z.objects().contains(&o.handle)
                || z.owner_seat_id().is_some_and(|x| x != o.owner_seat_id)
                || !f.roster.contains(&o.owner_seat_id)
                || !o.controller_seat_id.is_none_or(|x| f.roster.contains(&x))
                || (o.bestowed
                    && !matches!(
                        z.zone_type(),
                        PlayerZoneKind::Battlefield | PlayerZoneKind::Stack
                    ))
                || o.times_mutated.as_ref().is_some_and(|count| {
                    !positive(count) || z.zone_type() != PlayerZoneKind::Battlefield
                })
                || o.commander.as_ref().is_some_and(|record| {
                    !unique(record.combat_damage.iter().map(|hit| hit.seat_id))
                        || record.combat_damage.iter().any(|hit| {
                            !positive(&hit.amount)
                                || !f.roster.contains(&hit.seat_id)
                                || hit
                                    .loss_threshold
                                    .as_ref()
                                    .is_some_and(|limit| !positive(limit))
                        })
                })
                || (!o.free_exile_types.is_empty()
                    && (!o.may_cast_free_from_exile
                        || !unique(o.free_exile_types.iter())
                        || o.free_exile_types.contains(&PlayerCardType::Land)))
                || ((o.may_play_from_exile || o.may_cast_free_from_exile || o.exile_mana.is_some())
                    && z.zone_type() != PlayerZoneKind::Exile)
                || (o.may_play_from_library
                    && (z.zone_type() != PlayerZoneKind::Library
                        || z.objects().first() != Some(&o.handle)))
                || (o.warped_on_turn.is_some() && z.zone_type() != PlayerZoneKind::Exile)
                || (o.exiled_face_down && z.zone_type() != PlayerZoneKind::Exile)
                || !counters_valid(&o.counters)
                || o.face_down_order.is_some()
                    != (o.face_down.is_some() || o.foretold_on_turn.is_some() || o.exiled_face_down)
                || o.face_down_order
                    .as_ref()
                    .is_some_and(|number| !positive(number))
                || !list(&o.face_up_options)
                || !unique(o.face_up_options.iter().map(|offer| offer.ability))
                || (!o.face_up_options.is_empty()
                    && (o.face_down.is_none()
                        || o.controller_seat_id != Some(self.viewer_seat_id)
                        || !known.contains(&o.handle)
                        || z.zone_type() != PlayerZoneKind::Battlefield))
                || o.face_up_options.iter().any(|offer| {
                    offer.x_count == Some(0)
                        || offer.required.len() > 6
                        || !unique(offer.required.iter().map(|mana| mana.color))
                        || offer.required.iter().any(|mana| !positive(&mana.amount))
                })
                || !list(&o.abilities)
                || o.abilities
                    .iter()
                    .filter_map(|ability| ability.power_up_cost.as_ref())
                    .any(|price| {
                        price.required.len() > 6
                            || !unique(price.required.iter().map(|m| m.color))
                            || price.required.iter().any(|m| !positive(&m.amount))
                    })
                || !unique(o.abilities.iter().map(|x| &x.handle))
                || !unique(o.abilities.iter().filter_map(|x| x.stable_key.as_deref()))
                || o.abilities.iter().any(|a| {
                    a.label.is_empty()
                        || !display_text(&a.label, 1024)
                        || a.stable_key.as_ref().is_some_and(|key| {
                            key.strip_prefix("ab.").is_none_or(|hex| {
                                hex.len() != 16
                                    || !hex
                                        .bytes()
                                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                            })
                        })
                        || a.oracle_text
                            .as_ref()
                            .is_some_and(|v| v.is_empty() || !display_text(v, 8192))
                        || !list(&a.cast_mana)
                        || a.cast_mana
                            .iter()
                            .any(|entry| entry.produces.is_empty() || entry.produces.len() > 6)
                        || a.input
                            .as_ref()
                            .is_some_and(|v| v.zones.len() > 2 || !unique(v.zones.iter()))
                })
                || !o
                    .public_properties
                    .as_ref()
                    .is_none_or(|p| p.valid(f.creature_vocabulary))
                || !o
                    .attached_to
                    .as_ref()
                    .is_none_or(|x| target_in(x.target(), &objects, &stack, f.roster))
            {
                return false;
            }
            if o.space_sector.is_some_and(|sector| sector > 2)
                || ((o.ring_bearer || o.goaded || o.space_sector.is_some())
                    && z.zone_type() != PlayerZoneKind::Battlefield)
            {
                return false;
            }
            if o.protector_seat_id.is_some_and(|seat| {
                !f.roster.contains(&seat)
                    || z.zone_type() != PlayerZoneKind::Battlefield
                    || !o
                        .public_properties
                        .as_ref()
                        .is_some_and(|p| p.card_types.contains(&PlayerCardType::Battle))
            }) {
                return false;
            }
            if o.split_faces.as_ref().is_some_and(|faces| {
                !known.contains(&o.handle) || faces.iter().any(|face| !face.valid())
            }) {
                return false;
            }
            if o.adventure_face
                .as_ref()
                .is_some_and(|face| !known.contains(&o.handle) || !face.valid())
            {
                return false;
            }
            if o.transform_face.as_ref().is_some_and(|f| {
                !known.contains(&o.handle)
                    || !f.opposite.valid()
                    || (f.back_face_up
                        && !matches!(
                            z.zone_type(),
                            PlayerZoneKind::Battlefield | PlayerZoneKind::Stack
                        ))
            }) {
                return false;
            }
            match &o.identity {
                PlayerObjectIdentity::Known {
                    definition_id,
                    custom_card_revision_id,
                    characteristics,
                    current_names,
                    ..
                } => {
                    if !known.contains(&o.handle)
                        || !characteristics.valid()
                        || current_names.len() > MAX_PLAYER_ITEMS
                        || custom_card_revision_id.is_some_and(|id| id.is_nil())
                        || (definition_id.is_some() && custom_card_revision_id.is_some())
                    {
                        return false;
                    }
                }
                PlayerObjectIdentity::Concealed {} => {
                    if known.contains(&o.handle) || f.authorized_full_disclosure {
                        return false;
                    }
                }
            }
        }
        if self.players.iter().filter(|player| player.monarch).count() > 1 {
            return false;
        }
        if self.players.iter().any(|player| {
            if player.kingdoms_revealed {
                player.kingdoms_role.is_none()
            } else {
                player.kingdoms_role.is_some() && player.seat_id != f.viewer
            }
        }) {
            return false;
        }
        for p in &self.players {
            if !list(&p.other_commander_damage)
                || p.other_commander_damage.iter().any(|hit| {
                    !f.roster.contains(&hit.seat_id)
                        || !positive(&hit.amount)
                        || hit
                            .loss_threshold
                            .as_ref()
                            .is_some_and(|limit| !positive(limit))
                })
            {
                return false;
            }
            if !list(&p.phased_out)
                || p.phased_out.iter().any(|permanent| {
                    permanent.phase_in_seat_id.is_nil()
                        || !list(&permanent.names)
                        || permanent.face_down && !permanent.names.is_empty()
                        || permanent
                            .names
                            .iter()
                            .any(|name| name.is_empty() || !display_text(name, 256))
                })
                || !list(&p.emblems)
                || p.emblems.iter().any(|emblem| match emblem {
                    PlayerEmblem::ReturnFallenArtifacts {}
                    | PlayerEmblem::UnlimitedHandWithGraveyardReturn {}
                    | PlayerEmblem::SacrificeCreatureGainLifeDraw { .. }
                    | PlayerEmblem::LoyaltyAnyTurn { .. }
                    | PlayerEmblem::PreventAllButOne { .. } => false,
                    PlayerEmblem::ControlledCreatureBonus { keywords, .. } => {
                        !list(keywords) || !unique(keywords.iter())
                    }
                    PlayerEmblem::SpellcastDamage { amount, .. }
                    | PlayerEmblem::UpkeepDamage { amount } => !amount.is_positive(),
                    PlayerEmblem::Authored { label } => {
                        label.is_empty() || !display_text(label, 512)
                    }
                })
                || p.speed > 4
                || !counters_valid(&p.counters)
                || p.cascade_reveals.iter().any(|face| !face.valid())
                || !list(&p.face_down_reveals)
                || p.face_down_reveals.iter().any(|face| !face.valid())
                || p.search_reveal.as_ref().is_some_and(|card| !card.valid())
                || !list(&p.search_reveals)
                || p.search_reveals.iter().any(|card| !card.valid())
                || p.mana_pool.len() > 6
                || !unique(p.mana_pool.iter().map(|x| x.color))
                || !list(&p.mana_lots)
                || !unique(p.mana_lots.iter().map(|lot| lot.id))
                || p.mana_lots.iter().any(|lot| {
                    lot.id == 0
                        || !lot.amount.as_rules_integer().is_positive()
                        || !p.mana_pool.iter().any(|pool| pool.color == lot.color)
                })
                || p.mana_pool.iter().any(|pool| {
                    p.mana_lots
                        .iter()
                        .filter(|lot| lot.color == pool.color)
                        .fold(RulesInteger::from(0), |sum, lot| {
                            sum.plus(lot.amount.as_rules_integer())
                        })
                        > *pool.amount.as_rules_integer()
                })
                || !list(&p.restricted_mana)
                || !unique(p.restricted_mana.iter().map(|x| {
                    (
                        x.color,
                        x.restriction,
                        x.spell_number,
                        &x.source_watermark,
                        &x.creature_type,
                        x.min_mana_value,
                        &x.predicate,
                        &x.additional_restriction,
                    )
                }))
                || p.restricted_mana.iter().any(|item| {
                    !item.amount.as_rules_integer().is_positive()
                        || !item.valid_limits()
                        || item
                            .predicate
                            .iter()
                            .chain(
                                item.additional_restriction
                                    .iter()
                                    .flat_map(|limit| &limit.predicate),
                            )
                            .any(|pred| !pred.valid_for_projection(f.creature_vocabulary, f.roster))
                        || item
                            .creature_type
                            .iter()
                            .chain(
                                item.additional_restriction
                                    .iter()
                                    .flat_map(|limit| &limit.creature_type),
                            )
                            .any(|label| {
                                f.creature_vocabulary
                                    .is_some_and(|v| v.resolve_label(label.as_str()).is_none())
                            })
                        || p.mana_pool
                            .iter()
                            .find(|pool| pool.color == item.color)
                            .is_none_or(|pool| {
                                pool.amount.as_rules_integer() < item.amount.as_rules_integer()
                            })
                })
                || p.mana_pool.iter().any(|pool| {
                    p.restricted_mana
                        .iter()
                        .filter(|item| item.color == pool.color)
                        .fold(spellwake_contracts::RulesInteger::from(0), |sum, item| {
                            sum.plus(item.amount.as_rules_integer())
                        })
                        > *pool.amount.as_rules_integer()
                })
            {
                return false;
            }
            for (kind, count) in [
                (PlayerZoneKind::Hand, &p.hand_count),
                (PlayerZoneKind::Library, &p.library_count),
            ] {
                if !self.zones.iter().any(|z| {
                    z.zone_type() == kind
                        && z.owner_seat_id() == Some(p.seat_id)
                        && z.count() == *count.as_rules_integer()
                }) {
                    return false;
                }
            }
        }
        if !self.turn.as_ref().is_none_or(|x| x.valid(f.roster)) {
            return false;
        }
        for s in &self.stack {
            if !f.roster.contains(&s.controller_seat_id)
                || s.label.is_empty()
                || !display_text(&s.label, 1024)
                || s.oracle_text
                    .as_ref()
                    .is_some_and(|v| v.is_empty() || !display_text(v, 8192))
                || s.modes.len() > 255
                || !list(&s.visible_contributors)
                || !s
                    .visible_contributors
                    .iter()
                    .all(|handle| objects.contains(handle))
                || !unique(s.visible_contributors.iter())
                || s.copy_of
                    .as_ref()
                    .is_some_and(|x| x == &s.handle || !stack.contains(x))
                || !s.source_object.as_ref().is_none_or(|x| objects.contains(x))
                || !list(&s.targets)
                || !s
                    .targets
                    .iter()
                    .all(|x| target_in(x, &objects, &stack, f.roster))
            {
                return false;
            }
        }
        if !unique(self.decisions.iter().map(|x| &x.decision)) {
            return false;
        }
        for d in &self.decisions {
            if d.validate(
                &self.basis,
                f.viewer,
                f.roster,
                f.authorized_full_disclosure,
            )
            .is_err()
                || !d.references_in(&objects, &stack, f.roster)
            {
                return false;
            }
        }
        if let Some(combat) = &self.combat
            && (!list(&combat.attackers)
                || !unique(combat.attackers.iter().map(|entry| &entry.attacker))
                || combat.attackers.iter().any(|entry| {
                    !objects.contains(&entry.attacker)
                        || !target_in(entry.defender.target(), &objects, &stack, f.roster)
                })
                || !list(&combat.blockers)
                || !unique(combat.blockers.iter().map(|entry| &entry.blocker))
                || combat.blockers.iter().any(|entry| {
                    !objects.contains(&entry.blocker)
                        || !list(&entry.attackers)
                        || !unique(entry.attackers.iter())
                        || entry.attackers.iter().any(|a| !objects.contains(a))
                }))
        {
            return false;
        }
        if let Some(lands) = &self.land_play_offers
            && (!list(lands)
                || !unique(lands.iter())
                || !lands.iter().all(|source| objects.contains(source)))
        {
            return false;
        }
        let valid_tap_list = |taps: &[PlayerManaTap], pay_sources: &[PlayerHandle]| {
            taps.is_empty()
                || (list(taps)
                    && taps.iter().map(|t| &t.source).eq(pay_sources.iter())
                    && taps.iter().all(|tap| {
                        self.visible_objects.iter().any(|obj| {
                            obj.handle == tap.source
                                && obj.abilities.iter().any(|a| {
                                    a.handle == tap.ability && a.kind == PlayerAbilityKind::Mana
                                })
                        })
                    }))
        };
        let invalid_plans = |plans: &Vec<Vec<Vec<PlayerTarget>>>, grouped: bool| {
            !list(plans)
                || plans.iter().any(|plan| {
                    plan.is_empty()
                        || !list(plan)
                        || plan.len() != plans[0].len()
                        || (!grouped && plan.len() != 1)
                        || plan.iter().any(|group| {
                            !list(group)
                                || !unique(group.iter())
                                || group
                                    .iter()
                                    .any(|t| !target_in(t, &objects, &stack, f.roster))
                        })
                })
        };
        let valid_slots = |slots: &Vec<PlayerCastSlotOffer>, grouped: bool| {
            !slots.is_empty()
                && list(slots)
                && valid_compact_slots(slots, grouped)
                && slots.iter().enumerate().all(|(i, slot)| {
                    let bounds_valid = match slot.maximum {
                        Some(maximum) => {
                            slots.len() == 1
                                && !grouped
                                && slot.group == Some(0)
                                && slot.tuples.is_empty()
                                && slot.division.is_none()
                                && maximum > 8
                                && usize::from(maximum) <= slot.targets.len()
                                && slot.minimum.is_some_and(|minimum| minimum <= maximum)
                                && unique(slot.targets.iter())
                                && slot
                                    .targets
                                    .iter()
                                    .all(|t| matches!(t, PlayerTarget::Object { .. }))
                        }
                        None => slot.minimum.is_none_or(|minimum| minimum <= 8),
                    };
                    bounds_valid
                        && !slot.ask.is_empty()
                        && display_text(&slot.ask, 128)
                        && !slot.targets.is_empty()
                        && list(&slot.targets)
                        && slot
                            .targets
                            .iter()
                            .all(|t| target_in(t, &objects, &stack, f.roster))
                        && (i == 0 || (slot.tuples.is_empty() && slot.require_each_of.is_empty()))
                        && list(&slot.require_each_of)
                        && slot.require_each_of.iter().all(|row| {
                            !row.is_empty()
                                && list(row)
                                && unique(row.iter())
                                && row
                                    .iter()
                                    .all(|t| slots.iter().any(|other| other.targets.contains(t)))
                        })
                        && slot.division.as_ref().is_none_or(|d| {
                            (slots.len() == 1
                                || (grouped
                                    && slots.iter().enumerate().all(|(j, other)| {
                                        other.group.is_some()
                                            && other.tuples.is_empty()
                                            && (i == j
                                                || (other.division.is_none()
                                                    && other.group != slot.group))
                                    })))
                                && slot.tuples.is_empty()
                                && d.maximum > 0
                                && RulesInteger::from(i64::from(d.maximum)) <= d.total
                                && (d.require_one_of.is_empty()
                                    || slots[0].require_each_of.is_empty())
                                && list(&d.require_one_of)
                                && unique(d.require_one_of.iter())
                                && d.require_one_of
                                    .iter()
                                    .all(|t| slots.iter().any(|other| other.targets.contains(t)))
                        })
                        && list(&slot.tuples)
                        && slot.tuples.iter().all(|row| {
                            row.len() == slots.len()
                                && row.iter().zip(slots).all(|(t, s)| s.targets.contains(t))
                        })
                })
        };
        if !list(&self.action_offers)
            || !self.action_offers.iter().all(|offer| {
                use super::actions::PlayerAction;
                if offer.quote_mana_output
                    && match &offer.action {
                        PlayerAction::ActivateManaWithPayment { .. }
                        | PlayerAction::ActivateHybridMana { .. } => offer.mana_inputs.is_empty(),
                        PlayerAction::ActivateManaWithCostObjects { .. } => {
                            offer.mana_inputs.is_empty() && offer.object_candidates.is_empty()
                        }
                        _ => true,
                    }
                {
                    return false;
                }
                if !offer.mana_inputs.is_empty() {
                    let (PlayerAction::ActivateManaWithPayment { payment, .. }
                    | PlayerAction::ActivateManaWithCostObjects {
                        payment: Some(payment),
                        ..
                    }
                    | PlayerAction::ActivateHybridMana { payment, .. }) = &offer.action
                    else {
                        return false;
                    };
                    if offer.mana_inputs.len() > 6
                        || !unique(offer.mana_inputs.iter().map(|m| &m.color))
                        || !offer.mana_inputs.iter().all(|m| m.contains(payment))
                        || payment
                            .spend
                            .iter()
                            .any(|s| !offer.mana_inputs.iter().any(|m| m.color == s.color))
                    {
                        return false;
                    }
                }
                if let Some(domain) = &offer.mana_bundle {
                    let (PlayerAction::ActivateManaWithBundle { bundle, .. }
                    | PlayerAction::ActivateHybridMana { bundle, .. }
                    | PlayerAction::ActivateManaWithCostObjects {
                        bundle: Some(bundle),
                        ..
                    }) = &offer.action
                    else {
                        return false;
                    };
                    if !domain.contains(bundle) {
                        return false;
                    }
                }
                let sources: Vec<_> = offer.taps.iter().map(|t| t.source.clone()).collect();
                if !offer.object_cost_steps.is_empty() {
                    let PlayerAction::TurnFaceUp {
                        selected_objects, ..
                    } = &offer.action
                    else {
                        return false;
                    };
                    if !offer.object_candidates.is_empty() || !list(&offer.object_cost_steps) {
                        return false;
                    }
                    let mut remaining = selected_objects.as_slice();
                    let mut spent = std::collections::BTreeSet::new();
                    for step in &offer.object_cost_steps {
                        let count = usize::from(step.count);
                        if count == 0
                            || count > remaining.len()
                            || !list(&step.candidates)
                            || !unique(step.candidates.iter())
                            || !step.candidates.iter().all(|h| objects.contains(h))
                        {
                            return false;
                        }
                        let (picks, rest) = remaining.split_at(count);
                        if !unique(picks.iter())
                            || picks
                                .iter()
                                .any(|h| spent.contains(h) || !step.candidates.contains(h))
                        {
                            return false;
                        }
                        if step.kind != PlayerObjectCostKind::Reveal {
                            spent.extend(picks.iter().cloned());
                        }
                        remaining = rest;
                    }
                    if !remaining.is_empty() {
                        return false;
                    }
                }
                if offer.sacrifice_to_turn_up
                    && (offer.object_candidates.is_empty()
                        || !matches!(offer.action, PlayerAction::TurnFaceUp { .. }))
                {
                    return false;
                }
                if !offer.object_candidates.is_empty() {
                    let sample = match &offer.action {
                        PlayerAction::TurnFaceUp {
                            selected_objects, ..
                        } => selected_objects,
                        PlayerAction::ActivateManaWithCostObjects { objects, .. } => objects,
                        _ => return false,
                    };
                    if sample.is_empty()
                        || !unique(sample.iter())
                        || !list(&offer.object_candidates)
                        || !unique(offer.object_candidates.iter())
                        || !offer.object_candidates.iter().all(|h| objects.contains(h))
                        || !sample.iter().all(|h| offer.object_candidates.contains(h))
                    {
                        return false;
                    }
                }
                offer.action.valid()
                    && unique(sources.iter())
                    && valid_tap_list(&offer.taps, &sources)
                    && match &offer.action {
                        PlayerAction::ActivateEmblem {
                            emblem_index,
                            creature,
                            payment,
                        } => {
                            objects.contains(creature)
                                && payment.is_some()
                                && self
                                    .players
                                    .iter()
                                    .find(|p| p.seat_id == self.viewer_seat_id)
                                    .and_then(|p| p.emblems.get(*emblem_index as usize))
                                    .is_some_and(|e| {
                                        matches!(e, PlayerEmblem::SacrificeCreatureGainLifeDraw {})
                                    })
                        }
                        PlayerAction::RevealCompanion { card }
                        | PlayerAction::CompanionPutIntoHand { card, .. } => objects.contains(card),
                        PlayerAction::PayToIgnoreStatic { source, .. }
                        | PlayerAction::DiscardSpecialAction { source }
                        | PlayerAction::CastFaceDown { source, .. }
                        | PlayerAction::Foretell { source, .. }
                        | PlayerAction::Suspend { source, .. }
                        | PlayerAction::Plot { source, .. } => objects.contains(source),
                        PlayerAction::TurnFaceUp {
                            source,
                            selected_objects,
                            ..
                        } => {
                            objects.contains(source)
                                && selected_objects
                                    .iter()
                                    .all(|handle| objects.contains(handle))
                        }
                        PlayerAction::Augment { source, host, .. } => {
                            objects.contains(source) && objects.contains(host)
                        }
                        PlayerAction::ActivateManaForPlayer {
                            source, ability, ..
                        }
                        | PlayerAction::ActivateManaWithCostObjects {
                            source, ability, ..
                        }
                        | PlayerAction::ActivateManaWithPayment {
                            source, ability, ..
                        }
                        | PlayerAction::ActivateHybridMana {
                            source, ability, ..
                        }
                        | PlayerAction::ActivateManaWithBundle {
                            source, ability, ..
                        } => {
                            offer.taps.is_empty()
                                && self.visible_objects.iter().any(|o| {
                                    &o.handle == source
                                        && o.abilities.iter().any(|a| {
                                            &a.handle == ability
                                                && a.kind == PlayerAbilityKind::Mana
                                        })
                                })
                                && match &offer.action {
                                    PlayerAction::ActivateManaForPlayer {
                                        recipient_seat_id,
                                        ..
                                    } => f.roster.contains(recipient_seat_id),
                                    PlayerAction::ActivateManaWithCostObjects {
                                        objects: paid,
                                        ..
                                    } => paid.iter().all(|h| objects.contains(h)),
                                    _ => true,
                                }
                        }
                        PlayerAction::ActivateModalAbility {
                            source,
                            ability,
                            modes,
                            ..
                        } => {
                            self.visible_objects.iter().any(|o| {
                                &o.handle == source
                                    && o.abilities.iter().any(|a| &a.handle == ability)
                            }) && modes.iter().all(|m| {
                                m.target
                                    .iter()
                                    .chain(&m.targets)
                                    .all(|t| target_in(t, &objects, &stack, f.roster))
                            })
                        }
                        _ => false,
                    }
            })
        {
            return false;
        }
        let valid_taps = |offer: &PlayerCastOffer| valid_tap_list(&offer.taps, &offer.pay_sources);
        for obj in &self.visible_objects {
            for ability in &obj.abilities {
                if ability.can_activate == Some(false)
                    && (ability.activation.is_some() || ability.mana_color.is_some())
                    || ability.can_activate == Some(true)
                        && (ability.exhausted
                            || matches!(
                                ability.kind,
                                PlayerAbilityKind::Triggered | PlayerAbilityKind::Continuous
                            ))
                {
                    return false;
                }
                if ability.mana_color.is_some() && ability.kind != PlayerAbilityKind::Mana {
                    return false;
                }
                if ability.object_cost_on_target
                    && ability
                        .activation
                        .as_ref()
                        .is_none_or(|offer| offer.slots.is_none())
                {
                    return false;
                }
                if !ability.object_cost_steps.is_empty()
                    && (ability.can_activate != Some(true)
                        || !matches!(
                            ability.kind,
                            PlayerAbilityKind::Activated | PlayerAbilityKind::ActivatedUntargeted
                        )
                        || ability.activation.is_none()
                        || !list(&ability.object_cost_steps)
                        || ability
                            .object_cost_steps
                            .iter()
                            .map(|s| usize::from(s.count))
                            .sum::<usize>()
                            > MAX_PLAYER_ITEMS
                        || ability.object_cost_steps.iter().any(|s| {
                            s.count == 0
                                || usize::from(s.count) > s.candidates.len()
                                || !list(&s.candidates)
                                || !unique(s.candidates.iter())
                                || s.candidates.iter().any(|h| !objects.contains(h))
                        }))
                {
                    return false;
                }
                if let Some(cost) = &ability.power_cost
                    && (ability.can_activate != Some(true)
                        || !matches!(
                            ability.kind,
                            PlayerAbilityKind::Crew
                                | PlayerAbilityKind::Saddle
                                | PlayerAbilityKind::Station
                        )
                        || !list(&cost.contributors)
                        || !unique(cost.contributors.iter().map(|row| &row.source))
                        || cost.contributors.iter().any(|row| {
                            !objects.contains(&row.source)
                                || (row.power.is_none() && row.alternative.is_none())
                                || row.alternative.as_ref().is_some_and(|counter| {
                                    !counters_valid(std::slice::from_ref(counter))
                                })
                        }))
                {
                    return false;
                }
                if let Some(offer) = &ability.activation
                    && (offer.source != obj.handle
                        || offer.slots.as_ref().is_some_and(|slots| {
                            offer.targets.is_some()
                                || !offer.target_plans.is_empty()
                                || offer.use_slot_targets
                                || offer.x_choices.is_some()
                                || !valid_slots(slots, false)
                                || slots.iter().enumerate().any(|(i, slot)| {
                                    slot.group != Some(0)
                                        || slot.division.is_some()
                                        || !slot.tuples.is_empty()
                                        || slot.targets != slots[0].targets
                                        || !unique(slot.targets.iter())
                                        || (i != 0 && slot.minimum.is_some())
                                })
                                || (!ability.object_cost_steps.is_empty()
                                    && (slots.len() != 1
                                        || slots[0].minimum != Some(0)
                                        || slots[0].maximum.is_some()
                                        || !slots[0].require_each_of.is_empty()))
                                || (ability.object_cost_steps.is_empty()
                                    && (slots[0].minimum.unwrap_or_default() as usize
                                        > slots[0].maximum.map_or(slots.len(), usize::from)
                                        || slots[0].maximum.map_or(slots.len(), usize::from)
                                            > slots[0].targets.len()))
                        })
                        || !offer.x_resources.is_empty()
                        || offer.x_choices.as_ref().is_some_and(|xs| {
                            xs.iter().any(|x| {
                                x.slots.is_some()
                                    || invalid_plans(&x.target_plans, x.use_slot_targets)
                            })
                        })
                        || invalid_plans(&offer.target_plans, offer.use_slot_targets)
                        || !offer.cost.is_empty()
                        || !unique(offer.pay_sources.iter())
                        || offer.pay_sources.len() != offer.taps.len()
                        || !valid_taps(offer)
                        || !offer.payment.as_ref().is_none_or(PlayerPayment::valid)
                        || !offer.targets.as_ref().is_none_or(|targets| {
                            !targets.is_empty()
                                && list(targets)
                                && targets
                                    .iter()
                                    .all(|t| target_in(t, &objects, &stack, f.roster))
                        }))
                {
                    return false;
                }
            }
        }
        if let Some(cast_offers) = &self.cast_offers {
            if !list(cast_offers) || !unique(cast_offers.iter().map(|offer| &offer.source)) {
                return false;
            }
            for offer in cast_offers {
                if !objects.contains(&offer.source)
                    || offer.x_choices.as_ref().is_some_and(|xs|xs.iter().any(|x|invalid_plans(&x.target_plans,x.use_slot_targets)))
                    || invalid_plans(&offer.target_plans,offer.use_slot_targets)
                    || !list(&offer.x_resources)
                    || (!offer.x_resources.is_empty() && (
                        !offer.resources.is_empty() || offer.cost_options.is_some() ||
                        offer.x_choices.as_ref().is_none_or(|xs| xs.is_empty() || xs.iter().any(|x| x.x as usize > offer.x_resources.len())) ||
                        !unique(offer.x_resources.iter().map(|r|r.source())) ||
                        offer.x_resources.iter().any(|r| !objects.contains(r.source()) || !matches!(r,super::actions::PlayerCastResource::ExileGraveyardCardForSpell{..}))))
                    || offer.cost_options.as_ref().is_some_and(|options| {
                        options.iter().any(|option| {
                            invalid_plans(&option.target_plans,option.use_slot_targets) || option.intent.as_ref().is_some_and(|intent|!intent.valid() || intent.sources().any(|h|!objects.contains(h)) ||
                                intent.assistant_seat_id.is_some_and(|seat|seat == self.viewer_seat_id || !f.roster.contains(&seat)))
                            || !list(&option.additional)
                            || !unique(option.additional.iter().map(|s| s.index))
                            || !option.additional.iter().all(|s| positive(&s.times))
                            || option.x.is_some_and(|x|offer.x_choices.as_ref().map_or(option.face.is_none() && !option.adventure, |xs|!xs.iter().any(|row|row.x==x)))
                            || option.gift_recipient_seat_id.is_some_and(|seat| {
                                seat == self.viewer_seat_id || !f.roster.contains(&seat)
                            })
                        })
                    })
                    || !valid_taps(offer)
                    || !display_text(&offer.cost, 256)
                    || !list(&offer.pay_sources)
                    || !unique(offer.pay_sources.iter())
                    || !offer
                        .pay_sources
                        .iter()
                        .all(|handle| objects.contains(handle))
                    || !offer.payment.as_ref().is_none_or(PlayerPayment::valid)
                    || !offer.targets.as_ref().is_none_or(|targets| {
                        list(targets)
                            && targets
                                .iter()
                                .all(|t| target_in(t, &objects, &stack, f.roster))
                    })
                    || !offer.modes.as_ref().is_none_or(|modes| {
                        !modes.is_empty()
                            && modes.len() <= 16
                            && modes.iter().all(|m| {
                                m.mode < 32
                                    && display_text(&m.label, 512)
                                    && m.ask.as_deref().is_none_or(|s| display_text(s, 128))
                                    && m.unavailable_reason
                                        .as_deref()
                                        .is_none_or(|s| display_text(s, 128))
                                    && m.targets.as_ref().is_none_or(|targets| {
                                        list(targets)
                                            && targets
                                                .iter()
                                                .all(|t| target_in(t, &objects, &stack, f.roster))
                                    })
                            })
                    })
                    || !offer.choose.is_none_or(|c| (1..=8).contains(&c))
                    || !offer.kicker_options.as_ref().is_none_or(|opts| {
                        !opts.is_empty()
                            && list(opts)
                            && unique(opts.iter().map(|k| (k.index, k.second_index, k.times)))
                            && opts.iter().all(|k| {
                                k.times >= 1
                                    && k.second_index
                                        .is_none_or(|second| k.index < second && k.times == 1)
                                    && display_text(&k.label, 128)
                                    && display_text(&k.cost, 256)
                                    && list(&k.pay_sources)
                                    && unique(k.pay_sources.iter())
                                    && k.pay_sources.iter().all(|h| objects.contains(h))
                                    && valid_tap_list(&k.taps, &k.pay_sources)
                                    && k.payment.as_ref().is_none_or(PlayerPayment::valid)
                                    && k.targets.as_ref().is_none_or(|targets| {
                                        list(targets)
                                            && targets
                                                .iter()
                                                .all(|t| target_in(t, &objects, &stack, f.roster))
                                    })
                            })
                    })
                    || !offer.x_choices.as_ref().is_none_or(|xs| {
                        !xs.is_empty()
                            && list(xs)
                            && xs.iter().all(|choice| {
                                display_text(&choice.cost, 256)
                                    && choice.slots.as_ref().is_none_or(|slots| {
                                        choice.targets.is_none() && choice.target_plans.is_empty()
                                            && valid_slots(slots, choice.use_slot_targets)
                                    })
                                    && list(&choice.pay_sources)
                                    && unique(choice.pay_sources.iter())
                                    && choice.pay_sources.iter().all(|h| objects.contains(h))
                                    && valid_tap_list(&choice.taps, &choice.pay_sources)
                                    && choice.payment.as_ref().is_none_or(PlayerPayment::valid)
                                    && choice.targets.as_ref().is_none_or(|targets| {
                                        list(targets)
                                            && targets
                                                .iter()
                                                .all(|t| target_in(t, &objects, &stack, f.roster))
                                    })
                            })
                    })
                    || !offer.slots.as_ref().is_none_or(|slots| valid_slots(slots, offer.use_slot_targets)
                        && (slots.iter().all(|slot| slot.maximum.is_none() && slot.second_target_masks.is_empty() && !slot.distinct_slots)
                            || (offer.target_plans.is_empty() && offer.targets.is_none() && offer.modes.is_none())))
                    || !list(&offer.resources)
                    || !offer.resources.iter().all(|r| objects.contains(r.source()))
                    || !offer.cost_options.as_ref().is_none_or(|opts| {
                        !opts.is_empty()
                            && list(opts)
                            && unique(opts.iter().map(|opt| opt.id.as_str()))
                            && opts.iter().all(|opt| {
                                !opt.id.is_empty()
                                    && display_text(&opt.id, 128)
                                    && opt.mode_slots.len() <= 8
                                    && opt.mode_slots.iter().all(|(m, _)| *m < 8)
                                    && (opt.mode_slots.is_empty() || (
                                        opt.mode_slots.iter().filter(|(_, targeted)| *targeted).count()
                                            == opt.slots.as_ref().map_or(0, Vec::len)
                                        && opt.targets.is_none()
                                        && !opt.use_slot_targets
                                        && opt.mode_slots.windows(2).all(|w| w[0].0 <= w[1].0)))
                                    && !opt.label.is_empty()
                                    && display_text(&opt.label, 256)
                                    && display_text(&opt.cost, 256)
                                    && list(&opt.pay_sources)
                                    && unique(opt.pay_sources.iter())
                                    && opt.pay_sources.iter().all(|h| objects.contains(h))
                                    && valid_tap_list(&opt.taps, &opt.pay_sources)
                                    && opt.payment.as_ref().is_none_or(PlayerPayment::valid)
                                    && list(&opt.candidates)
                                    && unique(opt.candidates.iter())
                                    && opt.candidates.iter().all(|h| objects.contains(h))
                                    && list(&opt.resources)
                                    && opt.resources.iter().all(|r| objects.contains(r.source()))
                                    && opt.targets.as_ref().is_none_or(|targets| {
                                        list(targets)
                                            && targets
                                                .iter()
                                                .all(|t| target_in(t, &objects, &stack, f.roster))
                                    })
                                    && opt.slots.as_ref().is_none_or(|slots| valid_slots(slots, opt.use_slot_targets)
                                        && (slots.iter().all(|slot| slot.maximum.is_none() && slot.second_target_masks.is_empty() && !slot.distinct_slots)
                                            || (opt.target_plans.is_empty() && opt.targets.is_none() && opt.mode_slots.is_empty())))
                            })
                    })
                {
                    return false;
                }
            }
        }
        if let Some(movements) = &self.movements
            && !movements.valid(&self.through_event_sequence, &objects, &stack, f.roster)
        {
            return false;
        }
        true
    }
}
