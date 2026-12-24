//! Original public intents; syntax never resolves a privileged native identity.
use super::*;
use std::collections::BTreeSet;
/// Public rules limits bound a message, not the native engine's arithmetic.
pub const MAX_PLAYER_ITEMS: usize = 1000;
pub(super) fn valid_prompt_name(name: &str) -> bool {
    !name.trim().is_empty() && display_text(name, 1024)
}
pub(super) fn unique<T: Ord>(items: impl Iterator<Item = T>) -> bool {
    let mut seen = BTreeSet::new();
    items.into_iter().all(|x| seen.insert(x))
}
pub(super) fn list<T>(xs: &[T]) -> bool {
    xs.len() <= MAX_PLAYER_ITEMS
}
pub(super) fn positive(n: &RulesCount) -> bool {
    n.as_rules_integer().is_positive()
}
/// Ordered choice of the first, second, or third (Phyrexian life) side of one printed hybrid mana symbol.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerHybridSide {
    First,
    Second,
    Third,
}

/// Face proposed for a cast from hand, graveyard, or an offered spell permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerCastFace {
    SplitLeft,
    SplitRight,
    SplitBoth,
    SplitExtra { index: u8 },
    Disturb,
    ModalBack,
    Prototype,
    Prepare,
}
/// Exact native mana vocabulary, independent of payment's payer/cost authority.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", try_from = "String")]
pub enum ManaColor {
    White,
    Blue,
    Black,
    Red,
    Green,
    Colourless,
}
impl TryFrom<String> for ManaColor {
    type Error = InvalidPlayerWire;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "white" => Ok(Self::White),
            "blue" => Ok(Self::Blue),
            "black" => Ok(Self::Black),
            "red" => Ok(Self::Red),
            "green" => Ok(Self::Green),
            "colourless" => Ok(Self::Colourless),
            _ => Err(InvalidPlayerWire),
        }
    }
}
/// A preselected mana activation during an announced spell's payment.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastManaActivation {
    pub source: PlayerHandle,
    pub ability: PlayerHandle,
    pub color: Option<ManaColor>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub payment: Option<PlayerPayment>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::provider_json::optional_object"
    )]
    pub bundle: Option<PlayerPayment>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub cost_objects: Vec<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient_seat_id: Option<Uuid>,
}
/// One aggregate spend, not an invented native mana-unit identifier.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManaSpend {
    pub color: ManaColor,
    pub amount: RulesCount,
}
/// A publicly visible spending restriction carried by floating mana.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerManaRestriction {
    PlaneswalkerSpell,
    ColorlessSpell,
    CommanderSpell,
    ColorlessEldraziSpellOrAbility,
    NoncreatureSpell,
    SpellWithFlashbackFromGraveyard,
    ArtifactSpellOrAbility,
    NotNonartifactSpell,
    CreatureSpell,
    CreatureSpellOfType,
    CreatureSpellOfTypeUncounterable,
    CreatureSpellOrAbilityOfType,
    InstantOrSorcerySpell,
    ArtifactSpell,
    ArtifactAbility,
    ArtifactSpellOrAnyAbility,
    ActivatedAbility,
    CastSpell,
    NotSpellFromHand,
    CostContainingX,
    LegendarySpell,
    MulticoloredSpell,
    EnchantmentSpell,
    CreatureSpellOrAbility,
    ColoredSpellWithoutX,
    InstantOrSorceryOrForetell,
    SpellWithMinManaValue,
    CreatureSpellWithMinManaValue,
    HistoricSpell,
    CreatureOrPlaneswalkerSpell,
    CreatureAbility,
    PermanentSpell,
    SpellFromGraveyardOrExile,
    EquipmentOrEquipAbility,
    SpellWithMinManaValueOrX,
    CreatureSpellWithMinManaValueOrX,
    CreatureOrEnchantmentSpell,
    NthSpellInTurn,
    UnCosts,
    SpellWithWatermark,
    SpellSharingWatermarkWithSource,
    Predicate,
}
/// Public wire color rule inside a generalized [`PlayerSpellManaClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerSpellColorRule {
    Colorless,
    Colored,
    ExactColor { color: ManaColor },
    MonocoloredOf { color: ManaColor },
    Multicolored,
    ExactColorCount { count: u8 },
}
/// Public wire cast mode inside a generalized [`PlayerSpellManaClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerSpellCastMode {
    FaceDown,
    Kicked,
    Disturb,
    FromGraveyard,
    FromExile,
    NotFromHand,
    NotOwned,
    SecondSpellThisTurn,
}
/// Public wire keyword predicate inside a generalized [`PlayerSpellManaClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerManaSpellKeyword {
    Devoid,
    Freerunning,
    Foretell,
    Flashback,
    Disturb,
}
/// Public wire conjunctive spell clause inside [`PlayerManaPredicate`].
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSpellManaClause {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_type: Option<PlayerCardType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_card_type: Option<PlayerCardType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supertype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<super::views::PlayerCreatureTypeLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enchantment_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_aura: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planeswalker_subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_rule: Option<PlayerSpellColorRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<PlayerManaSpellKeyword>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast_mode: Option<PlayerSpellCastMode>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_abilities: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mana_value: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mana_value: Option<u8>,
}
impl PlayerSpellManaClause {
    pub(super) fn valid(&self) -> bool {
        let valid_label = |label: &Option<String>| {
            label
                .as_deref()
                .is_none_or(|v| !v.is_empty() && v.chars().count() <= 32 && v.len() <= 32)
        };
        valid_label(&self.supertype)
            && valid_label(&self.artifact_subtype)
            && valid_label(&self.enchantment_subtype)
            && valid_label(&self.spell_subtype)
            && valid_label(&self.planeswalker_subtype)
            && !matches!(
                self.color_rule,
                Some(
                    PlayerSpellColorRule::ExactColor {
                        color: ManaColor::Colourless
                    } | PlayerSpellColorRule::MonocoloredOf {
                        color: ManaColor::Colourless
                    }
                )
            )
    }
}
/// Public wire color filter inside a [`PlayerProtectionClause`].
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerProtectionColorFilter {
    #[default]
    Any,
    Colorless,
    Colored,
    Multicolored,
    Monocolored,
    Mask {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        any_of: Vec<ManaColor>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        none_of: Vec<ManaColor>,
    },
}
impl PlayerProtectionColorFilter {
    fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }

    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Mask { any_of, none_of } => {
                any_of.len() <= 5
                    && none_of.len() <= 5
                    && !any_of.contains(&ManaColor::Colourless)
                    && !none_of.contains(&ManaColor::Colourless)
                    && unique(any_of.iter().copied())
                    && unique(none_of.iter().copied())
            }
            _ => true,
        }
    }
}
/// Public wire single-subtype predicate inside a [`PlayerProtectionClause`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerProtectionSubtype {
    Creature {
        subtype: super::views::PlayerCreatureTypeLabel,
    },
    Land {
        subtype: String,
    },
    Artifact {
        subtype: String,
    },
    Enchantment {
        subtype: String,
    },
    Planeswalker {
        subtype: String,
    },
    Spell {
        subtype: String,
    },
    Aura,
}
impl PlayerProtectionSubtype {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Land { subtype }
            | Self::Artifact { subtype }
            | Self::Enchantment { subtype }
            | Self::Planeswalker { subtype }
            | Self::Spell { subtype } => !subtype.is_empty(),
            Self::Creature { .. } | Self::Aura => true,
        }
    }

    pub(super) fn valid_for_projection(
        &self,
        vocabulary: Option<&spellwake_contracts::creature_types::CreatureTypeVocabulary>,
    ) -> bool {
        self.valid()
            && match self {
                Self::Creature { subtype } => {
                    vocabulary.is_none_or(|v| v.resolve_label(subtype.as_str()).is_some())
                }
                _ => true,
            }
    }
}
/// Public wire predicate flag inside a [`PlayerProtectionClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerProtectionFlag {
    OddManaValue,
    EvenManaValue,
    Tapped,
    Untapped,
    Token,
    Nontoken,
    Commander,
    Noncommander,
    Historic,
    Modified,
    Enchanted,
    Equipped,
    ControllerOpponent,
    ControllerYou,
    ControllerNotYou,
    IsAbility,
    IsSpell,
    IsPermanent,
    CommanderColor,
    ChosenColor,
    ChosenCardType,
    ChosenCreatureType,
    ChosenName,
    ChosenPlayer,
    ForbidSubtype,
}
/// Public wire structured predicate for [`PlayerProtectionQuality::Clause`].
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerProtectionClause {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_types: Vec<PlayerCardType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_types: Vec<PlayerCardType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forbidden_types: Vec<PlayerCardType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_supertypes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forbidden_supertypes: Vec<String>,
    #[serde(default, skip_serializing_if = "PlayerProtectionColorFilter::is_any")]
    pub color: PlayerProtectionColorFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<PlayerProtectionSubtype>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_value_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_value_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<PlayerProtectionFlag>,
}
impl PlayerProtectionClause {
    pub(super) fn valid(&self) -> bool {
        self.any_types.len() <= 10
            && unique(self.any_types.iter().copied())
            && self.required_types.len() <= 10
            && unique(self.required_types.iter().copied())
            && self.forbidden_types.len() <= 10
            && unique(self.forbidden_types.iter().copied())
            && self.required_supertypes.len() <= 5
            && unique(self.required_supertypes.iter())
            && self.required_supertypes.iter().all(|s| !s.is_empty())
            && self.forbidden_supertypes.len() <= 5
            && unique(self.forbidden_supertypes.iter())
            && self.forbidden_supertypes.iter().all(|s| !s.is_empty())
            && self.color.valid()
            && self
                .subtype
                .as_ref()
                .is_none_or(PlayerProtectionSubtype::valid)
            && self.mana_value_min != Some(0)
            && self.flags.len() <= 25
            && unique(self.flags.iter().copied())
    }

    pub(super) fn valid_for_projection(
        &self,
        vocabulary: Option<&spellwake_contracts::creature_types::CreatureTypeVocabulary>,
    ) -> bool {
        self.valid()
            && self
                .subtype
                .as_ref()
                .is_none_or(|sub| sub.valid_for_projection(vocabulary))
    }
}
/// Public wire protection quality inside a granted [`PlayerManaKeyword`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerProtectionQuality {
    Colorless,
    Monocolored,
    CardType {
        card_type: PlayerCardType,
    },
    Everything,
    Player {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        seat_id: Uuid,
    },
    ManaValueAtMost {
        mana_value: u8,
    },
    ManaValueAtLeast {
        mana_value: u8,
    },
    Snow,
    LegendaryCreatures,
    Opponents,
    OpponentCreatures,
    Clause {
        clause: Box<PlayerProtectionClause>,
    },
}
impl PlayerProtectionQuality {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Player { seat_id } => !seat_id.is_nil(),
            Self::Clause { clause } => clause.valid(),
            _ => true,
        }
    }
}
/// Public wire hexproof quality inside a granted [`PlayerManaKeyword`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerHexproofQuality {
    Color {
        color: ManaColor,
    },
    Monocolored,
    Multicolored,
    CardType {
        card_type: PlayerCardType,
    },
    Subtype {
        subtype: super::views::PlayerCreatureTypeLabel,
    },
    ActivatedOrTriggeredAbility,
    EachOfItsColors,
    ChosenColor,
}
impl PlayerHexproofQuality {
    pub(super) fn valid(&self) -> bool {
        !matches!(
            self,
            Self::Color {
                color: ManaColor::Colourless
            }
        )
    }
}
/// Public wire static keyword granted by a [`PlayerManaSpendRider`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerManaKeyword {
    Simple {
        keyword: PlayerKeyword,
    },
    ProtectionFromSubtype {
        subtype: super::views::PlayerCreatureTypeLabel,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        creatures_only: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exclude_subtype: bool,
    },
    ProtectionFrom {
        quality: PlayerProtectionQuality,
    },
    HexproofFrom {
        quality: PlayerHexproofQuality,
    },
    EscapeEqualToManaCost {
        exile: u8,
    },
    ForetellReduced {
        generic_discount: u8,
    },
}
fn is_static_mana_keyword(keyword: PlayerKeyword) -> bool {
    match keyword {
        PlayerKeyword::Haste
        | PlayerKeyword::Partner
        | PlayerKeyword::ChooseABackground
        | PlayerKeyword::DoctorsCompanion
        | PlayerKeyword::Bargain
        | PlayerKeyword::Banding
        | PlayerKeyword::BandsWithOtherLegendaryCreatures
        | PlayerKeyword::BandsWithOtherCreaturesNamedWolvesOfTheHunt
        | PlayerKeyword::Vigilance
        | PlayerKeyword::Flying
        | PlayerKeyword::Reach
        | PlayerKeyword::Decayed
        | PlayerKeyword::Daybound
        | PlayerKeyword::Nightbound
        | PlayerKeyword::Phasing
        | PlayerKeyword::Defender
        | PlayerKeyword::Menace
        | PlayerKeyword::Shadow
        | PlayerKeyword::Horsemanship
        | PlayerKeyword::Fear
        | PlayerKeyword::Intimidate
        | PlayerKeyword::Skulk
        | PlayerKeyword::Plainswalk
        | PlayerKeyword::Islandwalk
        | PlayerKeyword::Swampwalk
        | PlayerKeyword::Mountainwalk
        | PlayerKeyword::Forestwalk
        | PlayerKeyword::Desertwalk
        | PlayerKeyword::NonbasicLandwalk
        | PlayerKeyword::LegendaryLandwalk
        | PlayerKeyword::SnowLandwalk
        | PlayerKeyword::SnowForestwalk
        | PlayerKeyword::SnowSwampwalk
        | PlayerKeyword::ArtifactLandwalk
        | PlayerKeyword::Trample
        | PlayerKeyword::Deathtouch
        | PlayerKeyword::Convoke
        | PlayerKeyword::Improvise
        | PlayerKeyword::ProtectionFromWhite
        | PlayerKeyword::ProtectionFromBlue
        | PlayerKeyword::ProtectionFromBlack
        | PlayerKeyword::ProtectionFromRed
        | PlayerKeyword::ProtectionFromGreen
        | PlayerKeyword::ProtectionFromMulticolored
        | PlayerKeyword::DamageCannotBePrevented
        | PlayerKeyword::Retrace
        | PlayerKeyword::JumpStart
        | PlayerKeyword::Flashback
        | PlayerKeyword::Rebound
        | PlayerKeyword::Delve
        | PlayerKeyword::Lifelink
        | PlayerKeyword::Indestructible
        | PlayerKeyword::FirstStrike
        | PlayerKeyword::DoubleStrike
        | PlayerKeyword::Shroud
        | PlayerKeyword::Hexproof
        | PlayerKeyword::UmbraArmor
        | PlayerKeyword::Flash
        | PlayerKeyword::SplitSecond
        | PlayerKeyword::Changeling
        | PlayerKeyword::Devoid
        | PlayerKeyword::StartYourEngines
        | PlayerKeyword::Wither
        | PlayerKeyword::Infect => true,
        PlayerKeyword::ProtectionFromCreatureSubtype
        | PlayerKeyword::Escape
        | PlayerKeyword::Foretell
        | PlayerKeyword::HexproofFrom
        | PlayerKeyword::Exalted
        | PlayerKeyword::Poisonous
        | PlayerKeyword::Toxic
        | PlayerKeyword::Echo
        | PlayerKeyword::CumulativeUpkeep
        | PlayerKeyword::Fading
        | PlayerKeyword::Vanishing
        | PlayerKeyword::Mentor
        | PlayerKeyword::Evolve
        | PlayerKeyword::Backup
        | PlayerKeyword::Extort
        | PlayerKeyword::Increment
        | PlayerKeyword::Mobilize
        | PlayerKeyword::PowerUp
        | PlayerKeyword::Ingest
        | PlayerKeyword::Annihilator
        | PlayerKeyword::Myriad
        | PlayerKeyword::Modular
        | PlayerKeyword::Soulshift
        | PlayerKeyword::Graft
        | PlayerKeyword::Persist
        | PlayerKeyword::Undying
        | PlayerKeyword::Afterlife
        | PlayerKeyword::Fabricate
        | PlayerKeyword::Afflict
        | PlayerKeyword::Dethrone
        | PlayerKeyword::Melee
        | PlayerKeyword::DoubleTeam
        | PlayerKeyword::Renown
        | PlayerKeyword::Training
        | PlayerKeyword::Prowess
        | PlayerKeyword::BattleCry
        | PlayerKeyword::Bushido
        | PlayerKeyword::Flanking
        | PlayerKeyword::Frenzy
        | PlayerKeyword::Rampage
        | PlayerKeyword::Undaunted
        | PlayerKeyword::Sunburst
        | PlayerKeyword::Bloodthirst
        | PlayerKeyword::AnyProtection
        | PlayerKeyword::AnyLandwalk => false,
    }
}
impl PlayerManaKeyword {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Simple { keyword } => is_static_mana_keyword(*keyword),
            Self::ProtectionFromSubtype { .. }
            | Self::EscapeEqualToManaCost { .. }
            | Self::ForetellReduced { .. } => true,
            Self::ProtectionFrom { quality } => quality.valid(),
            Self::HexproofFrom { quality } => quality.valid(),
        }
    }
}
/// Public wire action triggered when floating mana carrying a [`PlayerManaSpendRider`]
/// is spent on a matching spell.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerManaSpendRiderKind {
    CommanderEntryCounters,
    SharedCommanderTypeScry,
    CommanderCastCountScry,
    CantBeCountered,
    GrantKeyword {
        keyword: PlayerManaKeyword,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        until_end_of_turn: bool,
    },
    GrantRiot,
    EntryPlusOneCounters {
        amount: u8,
    },
    EntryPlusOneAndHexproofUntilNextTurn,
    CastDraw {
        amount: u8,
    },
    CastGainLife {
        amount: u8,
    },
    CastScry {
        amount: u8,
    },
    CastCopySpell,
    ExileOnResolveLinked,
}
/// Public wire spend rider carried inside [`PlayerManaPredicate`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaSpendRider {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spell_clauses: Vec<PlayerSpellManaClause>,
    pub kind: PlayerManaSpendRiderKind,
}
impl PlayerManaSpendRider {
    pub(super) fn valid(&self) -> bool {
        let kind_valid = match &self.kind {
            PlayerManaSpendRiderKind::CommanderEntryCounters
            | PlayerManaSpendRiderKind::SharedCommanderTypeScry
            | PlayerManaSpendRiderKind::CommanderCastCountScry => self.spell_clauses.is_empty(),
            PlayerManaSpendRiderKind::CantBeCountered
            | PlayerManaSpendRiderKind::GrantRiot
            | PlayerManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn
            | PlayerManaSpendRiderKind::CastCopySpell
            | PlayerManaSpendRiderKind::ExileOnResolveLinked => true,
            PlayerManaSpendRiderKind::GrantKeyword { keyword, .. } => keyword.valid(),
            PlayerManaSpendRiderKind::EntryPlusOneCounters { amount }
            | PlayerManaSpendRiderKind::CastDraw { amount }
            | PlayerManaSpendRiderKind::CastGainLife { amount }
            | PlayerManaSpendRiderKind::CastScry { amount } => *amount > 0,
        };
        kind_valid
            && self.spell_clauses.len() <= 32
            && self.spell_clauses.iter().all(PlayerSpellManaClause::valid)
    }

    pub(super) fn valid_for_projection(
        &self,
        vocabulary: Option<&spellwake_contracts::creature_types::CreatureTypeVocabulary>,
        roster: &[Uuid],
    ) -> bool {
        let clauses_valid = self.spell_clauses.iter().all(|c| {
            c.creature_type.as_ref().is_none_or(|label| {
                vocabulary.is_none_or(|v| v.resolve_label(label.as_str()).is_some())
            })
        });
        let kind_valid = match &self.kind {
            PlayerManaSpendRiderKind::GrantKeyword {
                keyword: PlayerManaKeyword::ProtectionFromSubtype { subtype, .. },
                ..
            }
            | PlayerManaSpendRiderKind::GrantKeyword {
                keyword:
                    PlayerManaKeyword::HexproofFrom {
                        quality: PlayerHexproofQuality::Subtype { subtype },
                    },
                ..
            } => vocabulary.is_none_or(|v| v.resolve_label(subtype.as_str()).is_some()),
            PlayerManaSpendRiderKind::GrantKeyword {
                keyword:
                    PlayerManaKeyword::ProtectionFrom {
                        quality: PlayerProtectionQuality::Player { seat_id },
                    },
                ..
            } => roster.contains(seat_id),
            PlayerManaSpendRiderKind::GrantKeyword {
                keyword:
                    PlayerManaKeyword::ProtectionFrom {
                        quality: PlayerProtectionQuality::Clause { clause },
                    },
                ..
            } => clause.valid_for_projection(vocabulary),
            _ => true,
        };
        clauses_valid && kind_valid
    }
}
/// Public wire ability kind inside [`PlayerAbilityManaClause`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerAbilitySpendKind {
    Equip,
    PowerUp,
    GainClassLevel,
}
/// Public wire conjunctive ability clause inside [`PlayerManaPredicate`].
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerAbilityManaClause {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_card_type: Option<PlayerCardType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_creature_type: Option<super::views::PlayerCreatureTypeLabel>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_colorless: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<PlayerAbilitySpendKind>,
}
/// Public wire special action permitted by [`PlayerManaPredicate`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerManaSpecialAction {
    Foretell,
    TurnFaceUp,
    TurnCreatureFaceUp,
    UnlockDoor,
    CumulativeUpkeep,
    TemporaryInstantAction,
    PayMorphCost,
    TurnManifestedFaceUp,
}
/// Public wire generalized spending predicate for floating restricted mana.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaPredicate {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_any_spell: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spell_clauses: Vec<PlayerSpellManaClause>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_any_ability: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ability_clauses: Vec<PlayerAbilityManaClause>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub special_actions: Vec<PlayerManaSpecialAction>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub makes_spell_uncounterable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disallow_generic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_cost_containing_colorless: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_cost_containing_x: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_rider: Option<PlayerManaSpendRider>,
}
impl PlayerManaPredicate {
    pub(super) fn valid(&self) -> bool {
        (self.allow_any_spell
            || !self.spell_clauses.is_empty()
            || self.allow_any_ability
            || !self.ability_clauses.is_empty()
            || !self.special_actions.is_empty()
            || self.allow_cost_containing_colorless
            || self.allow_cost_containing_x
            || self.disallow_generic
            || self.spend_rider.is_some())
            && self.spell_clauses.len() <= 32
            && self.ability_clauses.len() <= 32
            && self.special_actions.len() <= 8
            && unique(self.special_actions.iter().copied())
            && self.spell_clauses.iter().all(PlayerSpellManaClause::valid)
            && self
                .spend_rider
                .as_ref()
                .is_none_or(PlayerManaSpendRider::valid)
    }

    pub(super) fn valid_for_projection(
        &self,
        vocabulary: Option<&spellwake_contracts::creature_types::CreatureTypeVocabulary>,
        roster: &[Uuid],
    ) -> bool {
        self.valid()
            && self.spell_clauses.iter().all(|c| {
                c.creature_type.as_ref().is_none_or(|label| {
                    vocabulary.is_none_or(|v| v.resolve_label(label.as_str()).is_some())
                })
            })
            && self.ability_clauses.iter().all(|c| {
                c.source_creature_type.as_ref().is_none_or(|label| {
                    vocabulary.is_none_or(|v| v.resolve_label(label.as_str()).is_some())
                })
            })
            && self
                .spend_rider
                .as_ref()
                .is_none_or(|rider| rider.valid_for_projection(vocabulary, roster))
    }
}
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaLimit {
    pub restriction: PlayerManaRestriction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_watermark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<super::views::PlayerCreatureTypeLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mana_value: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predicate: Option<PlayerManaPredicate>,
}
impl PlayerManaLimit {
    pub(super) fn valid(&self) -> bool {
        (self.spell_number.is_some() == (self.restriction == PlayerManaRestriction::NthSpellInTurn))
            && self.spell_number != Some(0)
            && self.source_watermark.as_ref().is_none_or(|mark| {
                self.restriction == PlayerManaRestriction::SpellSharingWatermarkWithSource
                    && !mark.is_empty()
                    && mark.len() <= 128
                    && mark.trim() == mark
                    && !mark.chars().any(char::is_control)
            })
            && (self.creature_type.is_none()
                || matches!(
                    self.restriction,
                    PlayerManaRestriction::CreatureSpellOfType
                        | PlayerManaRestriction::CreatureSpellOfTypeUncounterable
                        | PlayerManaRestriction::CreatureSpellOrAbilityOfType
                ))
            && (self.min_mana_value.is_none()
                || matches!(
                    self.restriction,
                    PlayerManaRestriction::SpellWithMinManaValue
                        | PlayerManaRestriction::CreatureSpellWithMinManaValue
                        | PlayerManaRestriction::SpellWithMinManaValueOrX
                        | PlayerManaRestriction::CreatureSpellWithMinManaValueOrX
                ))
            && (self.predicate.is_some() == (self.restriction == PlayerManaRestriction::Predicate))
            && self
                .predicate
                .as_ref()
                .is_none_or(PlayerManaPredicate::valid)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerRestrictedManaSpend {
    pub color: ManaColor,
    pub restriction: PlayerManaRestriction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_watermark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<super::views::PlayerCreatureTypeLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mana_value: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predicate: Option<PlayerManaPredicate>,
    /// A permission can further constrain the same unit. The shape is nonrecursive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_restriction: Option<Box<PlayerManaLimit>>,
    pub amount: RulesCount,
}
impl PlayerRestrictedManaSpend {
    pub(crate) fn primary_limit(&self) -> PlayerManaLimit {
        PlayerManaLimit {
            restriction: self.restriction,
            spell_number: self.spell_number,
            source_watermark: self.source_watermark.clone(),
            creature_type: self.creature_type.clone(),
            min_mana_value: self.min_mana_value,
            predicate: self.predicate.clone(),
        }
    }

    pub(super) fn valid_limits(&self) -> bool {
        self.primary_limit().valid()
            && self
                .additional_restriction
                .as_deref()
                .is_none_or(PlayerManaLimit::valid)
    }

    pub(crate) fn disallows_generic(&self) -> bool {
        self.predicate.as_ref().is_some_and(|p| p.disallow_generic)
            || self
                .additional_restriction
                .as_deref()
                .and_then(|limit| limit.predicate.as_ref())
                .is_some_and(|p| p.disallow_generic)
    }
}
/// Empty allocation represents an explicit zero payment; source checks actual cost.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerPayment {
    /// Additional-effect mana selected for this payment, by the public lot identifier.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub from_lots: std::collections::BTreeMap<u64, RulesCount>,
    /// Optional source of a graveyard-casting permission when more than one applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graveyard_permission: Option<PlayerHandle>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_granted_flashback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_cast_type: Option<PlayerCardType>,
    /// Battlefield permanent whose alternate casting cost is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative_cost_source: Option<PlayerHandle>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub spend: Vec<ManaSpend>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub restricted_mana: Vec<PlayerRestrictedManaSpend>,
}
impl PlayerPayment {
    pub(super) fn valid(&self) -> bool {
        self.from_lots
            .iter()
            .all(|(&id, n)| id > 0 && n.as_rules_integer().is_positive())
            && (self.from_lots.is_empty() || !self.spend.is_empty())
            && self.exile_cast_type != Some(PlayerCardType::Land)
            && self.spend.len() <= 6
            && unique(self.spend.iter().map(|x| x.color))
            && list(&self.restricted_mana)
            && unique(self.restricted_mana.iter().map(|x| {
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
            && self.restricted_mana.iter().all(|item| {
                item.amount.as_rules_integer().is_positive()
                    && item.valid_limits()
                    && self
                        .spend
                        .iter()
                        .find(|entry| entry.color == item.color)
                        .is_some_and(|entry| {
                            entry.amount.as_rules_integer() >= item.amount.as_rules_integer()
                        })
            })
            && self.spend.iter().all(|entry| {
                self.restricted_mana
                    .iter()
                    .filter(|item| item.color == entry.color)
                    .fold(spellwake_contracts::RulesInteger::from(0), |sum, item| {
                        sum.plus(item.amount.as_rules_integer())
                    })
                    <= *entry.amount.as_rules_integer()
            })
    }
}
/// Opaque objects and stack entries stay distinct from public roster seats.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerTarget {
    Object {
        handle: PlayerHandle,
    },
    Stack {
        handle: PlayerHandle,
    },
    Seat {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        seat_id: Uuid,
    },
}
impl PlayerTarget {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Seat { seat_id } => !seat_id.is_nil(),
            _ => true,
        }
    }
}
/// An allocation into an offered damage/prevention/distribution target.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TargetAllocation {
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub target: PlayerTarget,
    pub amount: RulesCount,
}
/// One offered combat source and its explicit target/amount.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CombatAllocation {
    pub source: PlayerHandle,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub target: PlayerTarget,
    pub amount: RulesCount,
}
/// Attacker and its offered defending player/planeswalker/battle target.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttackerAssignment {
    /// Matching labels identify a band in this declaration only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<u32>,
    pub attacker: PlayerHandle,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub defender: PlayerTarget,
}
/// Order is retained for the actual native blocker relationship.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockerAssignment {
    pub blocker: PlayerHandle,
    pub attackers: Vec<PlayerHandle>,
}
/// A color selected for one library card that will enter the battlefield.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSearchEntryColor {
    pub object: PlayerHandle,
    pub color: ManaColor,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSearchEntryReveal {
    pub object: PlayerHandle,
    pub card: Option<PlayerHandle>,
}
/// Concrete response syntax. Frozen descriptors supply meaning and allowed domain.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerChoice {
    CounterRemoval {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        counters: Vec<PlayerCounterQuantity>,
    },
    TriggerModes {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        modes: Vec<PlayerCastMode>,
    },
    MadnessCast {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adventure: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<PlayerCastFace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_x: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        resources: Vec<PlayerCastResource>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        additional: Vec<PlayerAdditionalCost>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        mana_abilities: Vec<PlayerCastManaActivation>,
    },
    ImpulseCast {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adventure: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<PlayerCastFace>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid_choices: Vec<PlayerHybridSide>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        fixed_targets: Vec<PlayerTarget>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        permanent_targets: Vec<PlayerTarget>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
        #[serde(default)]
        chosen_x: Option<RulesCount>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        modes: Vec<PlayerCastMode>,
        #[serde(default)]
        use_alternative: bool,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        resources: Vec<PlayerCastResource>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        additional: Vec<PlayerAdditionalCost>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        mana_abilities: Vec<PlayerCastManaActivation>,
    },
    CascadeCast {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adventure: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<PlayerCastFace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_x: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        resources: Vec<PlayerCastResource>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        additional: Vec<PlayerAdditionalCost>,
    },
    ReboundCast {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adventure: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<PlayerCastFace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_x: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        resources: Vec<PlayerCastResource>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        additional: Vec<PlayerAdditionalCost>,
    },
    SuspendCast {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adventure: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<PlayerCastFace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_x: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        resources: Vec<PlayerCastResource>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        additional: Vec<PlayerAdditionalCost>,
    },
    Option {
        option: PlayerHandle,
    },
    Objects {
        objects: Vec<PlayerHandle>,
    },
    SearchWithEntryColors {
        objects: Vec<PlayerHandle>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        colors: Vec<PlayerSearchEntryColor>,
    },
    SearchWithEntryChoices {
        objects: Vec<PlayerHandle>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        colors: Vec<PlayerSearchEntryColor>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        reveals: Vec<PlayerSearchEntryReveal>,
    },
    SearchHandGraveyard {
        hand: Option<PlayerHandle>,
        graveyard: Option<PlayerHandle>,
    },
    SearchToDestination {
        object: Option<PlayerHandle>,
        battlefield: bool,
    },
    Scry {
        top: Vec<PlayerHandle>,
        bottom: Vec<PlayerHandle>,
    },
    Surveil {
        top: Vec<PlayerHandle>,
        graveyard: Vec<PlayerHandle>,
    },
    Ordering {
        ordered: Vec<PlayerHandle>,
    },
    Number {
        value: RulesInteger,
    },
    PromptChoice {
        #[serde(deserialize_with = "crate::provider_json::object")]
        reply: PlayerPromptReply,
    },
    TargetList {
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
    },
    Target {
        #[serde(deserialize_with = "crate::provider_json::object")]
        target: PlayerTarget,
    },
    Legend {
        conflict: PlayerHandle,
        keep: PlayerHandle,
    },
    PayAttackCost {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selected_objects: Vec<PlayerHandle>,
        life_symbols: RulesCount,
        #[serde(deserialize_with = "crate::provider_json::object")]
        payment: PlayerPayment,
    },
    Pay {
        #[serde(deserialize_with = "crate::provider_json::object")]
        payment: PlayerPayment,
    },
    RedeclareKeepingMana {},
    RedeclareReversingMana {
        activations: Vec<u64>,
    },
    Decline {},
    Prevention {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        allocations: Vec<PreventionAllocation>,
    },
    Distribution {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        allocations: Vec<TargetAllocation>,
    },
    Attackers {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        assignments: Vec<AttackerAssignment>,
    },
    Blockers {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        assignments: Vec<BlockerAssignment>,
    },
    CombatDamage {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        assignments: Vec<CombatAllocation>,
    },
}
/// A named battlefield counter and an offered or chosen quantity.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerCounterQuantity {
    pub kind: PlayerCounterKind,
    pub count: u8,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerCounterKind {
    Defense,
    PlusOne,
    MinusOne,
    Page,
    Quest,
    Verse,
    Suspect,
    Charge,
    Storage,
    Lore,
    Loyalty,
    Time,
    Fade,
    Age,
    Indestructible,
    Corpse,
    Vow,
    Blessing,
    Despair,
    Hatchling,
    Study,
    Eyeball,
    Slime,
    Oil,
    Level,
    Spore,
    Ki,
    Soul,
    Fuse,
    Depletion,
    Bounty,
    Flood,
    Flame,
    Hour,
    Brick,
    Plague,
    Doom,
    Pressure,
    Feather,
    Fate,
    Infection,
    Ice,
    Tide,
    Growth,
    Divinity,
    Fungus,
    Hit,
    Gold,
    Blood,
    Cage,
    Coin,
    Credit,
    Death,
    Delay,
    Devotion,
    Egg,
    Eon,
    Fury,
    Incubation,
    Knowledge,
    Luck,
    Mine,
    Music,
    Muster,
    Net,
    Omen,
    Ore,
    Pain,
    Petal,
    Phylactery,
    Pin,
    Plot,
    Prey,
    Pupa,
    Shell,
    Silver,
    Sleep,
    Soot,
    Stash,
    Strife,
    Task,
    Tower,
    Training,
    Trap,
    Treasure,
    Valor,
    Velocity,
    Vitality,
    Void,
    Vortex,
    Wage,
    Winch,
    Wind,
    Wish,
    Flying,
    FirstStrike,
    DoubleStrike,
    Deathtouch,
    Haste,
    Hexproof,
    Lifelink,
    Menace,
    Reach,
    Shadow,
    Trample,
    Vigilance,
    Stun,
    Shield,
    Finality,
    PtDelta { power: i8, toughness: i8 },
    Custom(String),
}

impl PlayerCounterKind {
    pub(super) fn is_valid(&self) -> bool {
        match self {
            Self::Custom(label) => {
                !label.is_empty()
                    && label.len() <= 24
                    && label.bytes().all(|b| b.is_ascii() && !b.is_ascii_control())
            }
            _ => true,
        }
    }
}

pub(super) fn counter_quantities(counters: &[PlayerCounterQuantity]) -> bool {
    list(counters)
        && unique(counters.iter().map(|entry| &entry.kind))
        && counters
            .iter()
            .all(|entry| entry.count > 0 && entry.kind.is_valid())
}

fn valid_slot_targets(slots: &[Vec<PlayerTarget>], division: &[RulesInteger]) -> bool {
    list(division)
        && division.iter().all(|share| *share >= RulesInteger::from(0))
        && list(slots)
        && slots
            .iter()
            .all(|slot| list(slot) && slot.iter().all(PlayerTarget::valid) && unique(slot.iter()))
}

impl PlayerChoice {
    pub(super) fn cast_face(&self) -> Option<PlayerCastFace> {
        match self {
            Self::ImpulseCast { face, .. }
            | Self::MadnessCast { face, .. }
            | Self::CascadeCast { face, .. }
            | Self::SuspendCast { face, .. }
            | Self::ReboundCast { face, .. } => *face,
            _ => None,
        }
    }
    pub(super) fn casts_adventure(&self) -> bool {
        matches!(
            self,
            Self::ImpulseCast {
                adventure: true,
                ..
            } | Self::MadnessCast {
                adventure: true,
                ..
            } | Self::CascadeCast {
                adventure: true,
                ..
            } | Self::SuspendCast {
                adventure: true,
                ..
            } | Self::ReboundCast {
                adventure: true,
                ..
            }
        )
    }
    pub(super) fn valid(&self) -> bool {
        if self.cast_face().is_some()
            && (self.casts_adventure()
                || matches!(
                    self.cast_face(),
                    Some(
                        PlayerCastFace::Disturb
                            | PlayerCastFace::Prepare
                            | PlayerCastFace::SplitBoth
                    )
                ))
        {
            return false;
        }
        match self {
            Self::PromptChoice { reply } => reply.valid(),
            Self::CounterRemoval { counters } => counter_quantities(counters),
            Self::Prevention { allocations } => {
                list(allocations) && unique(allocations.iter().map(|x| &x.attempt))
            }
            Self::MadnessCast {
                target,
                slot_targets,
                target_division,
                payment,
                resources,
                additional,
                mana_abilities,
                ..
            } => {
                valid_slot_targets(slot_targets, target_division)
                    && valid_cast_payment(target, payment, resources, additional)
                    && list(mana_abilities)
                    && unique(
                        mana_abilities
                            .iter()
                            .map(|a| (&a.source, &a.ability, &a.cost_objects)),
                    )
                    && mana_abilities.iter().all(|a| {
                        a.payment.as_ref().is_none_or(PlayerPayment::valid)
                            && a.bundle.as_ref().is_none_or(PlayerPayment::valid)
                            && a.recipient_seat_id.is_none_or(|seat| !seat.is_nil())
                            && list(&a.cost_objects)
                            && unique(a.cost_objects.iter())
                    })
            }
            Self::ImpulseCast {
                hybrid_choices,
                target,
                payment,
                resources,
                additional,
                mana_abilities,
                modes,
                permanent_targets,
                fixed_targets,
                slot_targets,
                target_division,
                ..
            } => {
                list(hybrid_choices)
                    && list(fixed_targets)
                    && fixed_targets.iter().all(PlayerTarget::valid)
                    && list(permanent_targets)
                    && permanent_targets.iter().all(PlayerTarget::valid)
                    && unique(permanent_targets.iter())
                    && valid_slot_targets(slot_targets, target_division)
                    && valid_cast_payment(target, payment, resources, additional)
                    && list(modes)
                    && modes.iter().all(PlayerCastMode::valid)
                    && list(mana_abilities)
                    && unique(
                        mana_abilities
                            .iter()
                            .map(|a| (&a.source, &a.ability, &a.cost_objects)),
                    )
                    && mana_abilities.iter().all(|a| {
                        a.payment.as_ref().is_none_or(PlayerPayment::valid)
                            && a.bundle.as_ref().is_none_or(PlayerPayment::valid)
                            && a.recipient_seat_id.is_none_or(|seat| !seat.is_nil())
                            && list(&a.cost_objects)
                            && unique(a.cost_objects.iter())
                    })
            }
            Self::CascadeCast {
                target,
                slot_targets,
                target_division,
                payment,
                resources,
                additional,
                ..
            }
            | Self::ReboundCast {
                target,
                slot_targets,
                target_division,
                payment,
                resources,
                additional,
                ..
            }
            | Self::SuspendCast {
                target,
                slot_targets,
                target_division,
                payment,
                resources,
                additional,
                ..
            } => {
                valid_slot_targets(slot_targets, target_division)
                    && valid_cast_payment(target, payment, resources, additional)
            }
            // The offered domain decides if an index can occur more than once.
            Self::TriggerModes { modes } => list(modes) && modes.iter().all(PlayerCastMode::valid),
            Self::TargetList {
                targets,
                slot_targets,
                target_division,
            } => {
                list(targets)
                    && unique(targets.iter())
                    && targets.iter().all(PlayerTarget::valid)
                    && valid_slot_targets(slot_targets, target_division)
            }
            Self::Target { target } => target.valid(),
            Self::Objects { objects } | Self::Ordering { ordered: objects } => {
                list(objects) && unique(objects.iter())
            }
            Self::Scry { top, bottom } => {
                list(top) && list(bottom) && unique(top.iter().chain(bottom.iter()))
            }
            Self::Surveil { top, graveyard } => {
                list(top) && list(graveyard) && unique(top.iter().chain(graveyard.iter()))
            }
            Self::SearchWithEntryColors { objects, colors } => {
                list(objects)
                    && unique(objects.iter())
                    && list(colors)
                    && unique(colors.iter().map(|entry| &entry.object))
            }
            Self::SearchWithEntryChoices {
                objects,
                colors,
                reveals,
            } => {
                list(objects)
                    && unique(objects.iter())
                    && list(colors)
                    && unique(colors.iter().map(|entry| &entry.object))
                    && list(reveals)
                    && unique(reveals.iter().map(|entry| &entry.object))
            }
            Self::SearchHandGraveyard { hand, graveyard } => hand
                .as_ref()
                .is_none_or(|value| Some(value) != graveyard.as_ref()),
            Self::SearchToDestination {
                object,
                battlefield,
            } => object.is_some() || !battlefield,
            Self::PayAttackCost {
                payment,
                selected_objects,
                ..
            } => {
                list(selected_objects)
                    && payment.valid()
                    && payment.restricted_mana.is_empty()
                    && payment.exile_cast_type.is_none()
                    && payment.graveyard_permission.is_none()
                    && payment.alternative_cost_source.is_none()
            }
            Self::Pay { payment } => payment.valid(),
            Self::Distribution { allocations } => {
                list(allocations)
                    && unique(allocations.iter().map(|x| &x.target))
                    && allocations.iter().all(|x| x.target.valid())
            }
            Self::Attackers { assignments } => {
                list(assignments)
                    && unique(assignments.iter().map(|x| &x.attacker))
                    && assignments.iter().all(|x| x.defender.valid())
            }
            Self::Blockers { assignments } => {
                list(assignments)
                    && unique(assignments.iter().map(|x| &x.blocker))
                    && assignments.iter().all(|x| {
                        !x.attackers.is_empty() && list(&x.attackers) && unique(x.attackers.iter())
                    })
            }
            Self::CombatDamage { assignments } => {
                list(assignments)
                    && unique(assignments.iter().map(|x| (&x.source, &x.target)))
                    && assignments.iter().all(|x| x.target.valid())
            }
            Self::RedeclareReversingMana { activations } => list(activations),
            _ => true,
        }
    }
}
/// An announced printed mode and its target, when the mode requires one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerCastMode {
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub targets: Vec<PlayerTarget>,
    pub mode: u8,
    #[serde(default, deserialize_with = "crate::provider_json::optional_object")]
    pub target: Option<PlayerTarget>,
}

impl PlayerCastMode {
    fn valid(&self) -> bool {
        self.target.as_ref().is_none_or(PlayerTarget::valid)
            && (self.target.is_none() || self.targets.is_empty())
            && list(&self.targets)
            && unique(self.targets.iter())
            && self.targets.iter().all(PlayerTarget::valid)
    }
}

/// Explicit choices for a single announcement. Only the invited player can
/// provide assist mana, through their own recovery decision.
#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCastIntent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life_source: Option<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_life_sources: Vec<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_counter_payments: Vec<(PlayerHandle, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter_source: Option<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter_mana: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_seat_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_mana_window: bool,
}
impl PlayerCastIntent {
    pub(crate) fn valid(&self) -> bool {
        self.creature_type
            .as_ref()
            .is_none_or(|s| !s.trim().is_empty() && s.len() <= 128)
            && self.counter_source.is_some() == self.counter_mana.is_some()
            && self.counter_mana != Some(0)
            && list(&self.extra_life_sources)
            && list(&self.extra_counter_payments)
            && (self.extra_life_sources.is_empty() || self.life_source.is_some())
            && (self.extra_counter_payments.is_empty() || self.counter_source.is_some())
            && unique(self.life_source.iter().chain(&self.extra_life_sources))
            && unique(
                self.counter_source
                    .iter()
                    .chain(self.extra_counter_payments.iter().map(|(h, _)| h)),
            )
            && self.extra_counter_payments.iter().all(|(_, n)| *n > 0)
            && self
                .assistant_seat_id
                .is_none_or(|id| !id.is_nil() && self.open_mana_window)
    }
    pub(crate) fn sources(&self) -> impl Iterator<Item = &PlayerHandle> {
        self.life_source
            .iter()
            .chain(&self.extra_life_sources)
            .chain(&self.counter_source)
            .chain(self.extra_counter_payments.iter().map(|(h, _)| h))
    }
}

/// Optional additional cost selected at announcement.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerAdditionalCost {
    pub index: u16,
    pub times: RulesCount,
}

/// Public characteristics used when casting a creature spell face down.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerFaceDownKind {
    Manifest,
    Cloak,
    Forest,
    Morph,
    Disguise,
}

/// Object payments expressed using the requesting seat’s own current handles.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerCastResource {
    Offering {
        source: PlayerHandle,
    },
    Casualty {
        source: PlayerHandle,
    },
    RemoveCounterForReduction {
        source: PlayerHandle,
        count: u32,
    },
    /// A revealed card with splice and the independent target for its text.
    Splice {
        source: PlayerHandle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<PlayerTarget>,
    },
    WebSlinging {
        source: PlayerHandle,
    },
    Emerge {
        source: PlayerHandle,
    },
    Sneak {
        source: PlayerHandle,
    },
    Bargain {
        source: PlayerHandle,
    },
    Convoke {
        source: PlayerHandle,
        #[serde(deserialize_with = "Option::deserialize")]
        color: Option<ManaColor>,
    },
    Improvise {
        source: PlayerHandle,
    },
    Retrace {
        source: PlayerHandle,
    },
    JumpStart {
        source: PlayerHandle,
    },
    Escape {
        source: PlayerHandle,
    },
    DiscardForSpell {
        source: PlayerHandle,
    },
    SacrificeForSpell {
        source: PlayerHandle,
    },
    ExileGraveyardCreatureForSpell {
        source: PlayerHandle,
    },
    ExileGraveyardCardForSpell {
        source: PlayerHandle,
    },
    RevealColorlessCreature {
        source: PlayerHandle,
    },
    ExileHandForAlternative {
        source: PlayerHandle,
    },
    TapForAlternative {
        source: PlayerHandle,
    },
    TapForFlashback {
        source: PlayerHandle,
    },
    TapCreatureForSpell {
        source: PlayerHandle,
    },
    FlashbackSacrifice {
        source: PlayerHandle,
    },
    ExileCreatureForReduction {
        source: PlayerHandle,
    },
    Delve {
        source: PlayerHandle,
    },
    ExtraCost {
        source: PlayerHandle,
    },
}
impl PlayerCastResource {
    pub(crate) fn source(&self) -> &PlayerHandle {
        match self {
            Self::Offering { source }
            | Self::Casualty { source }
            | Self::RemoveCounterForReduction { source, .. }
            | Self::Splice { source, .. }
            | Self::Convoke { source, .. }
            | Self::WebSlinging { source }
            | Self::Emerge { source }
            | Self::Sneak { source }
            | Self::Bargain { source }
            | Self::Retrace { source }
            | Self::JumpStart { source }
            | Self::Improvise { source }
            | Self::Escape { source }
            | Self::RevealColorlessCreature { source }
            | Self::TapForFlashback { source }
            | Self::TapCreatureForSpell { source }
            | Self::ExileHandForAlternative { source }
            | Self::TapForAlternative { source }
            | Self::SacrificeForSpell { source }
            | Self::DiscardForSpell { source }
            | Self::FlashbackSacrifice { source }
            | Self::ExileGraveyardCreatureForSpell { source }
            | Self::ExileGraveyardCardForSpell { source }
            | Self::ExileCreatureForReduction { source }
            | Self::Delve { source }
            | Self::ExtraCost { source } => source,
        }
    }
}
/// Exact action variants preserve current native casting/activation distinctions.
/// Concede remains an approved intent without a supported native constructor.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerAction {
    CastFaceDown {
        source: PlayerHandle,
        appearance: PlayerFaceDownKind,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    TurnFaceUp {
        source: PlayerHandle,
        ability: u16,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selected_objects: Vec<PlayerHandle>,
    },
    CastWithResources {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adventure: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<PlayerCastFace>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid_choices: Vec<PlayerHybridSide>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        fixed_targets: Vec<PlayerTarget>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        permanent_targets: Vec<PlayerTarget>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[serde(with = "super::division::shares")]
        target_division: Vec<RulesInteger>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_x: Option<RulesCount>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        modes: Vec<PlayerCastMode>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        use_alternative: bool,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        additional: Vec<PlayerAdditionalCost>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gift_recipient_seat_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intent: Option<PlayerCastIntent>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sticker_kicker: bool,
        source: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        resources: Vec<PlayerCastResource>,
    },
    Plot {
        source: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    Foretell {
        source: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    Suspend {
        source: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    CastUntargeted {
        source: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    CastTargeted {
        source: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        target: PlayerTarget,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateWithCreatures {
        source: PlayerHandle,
        ability: PlayerHandle,
        creatures: Vec<PlayerHandle>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        use_counter: bool,
    },
    ActivateWithCostObjects {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        target: Option<PlayerTarget>,
        objects: Vec<PlayerHandle>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateUntargetedAbility {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    Cycle {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen_x: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    Ninjutsu {
        source: PlayerHandle,
        ability: PlayerHandle,
        attacker: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    Transmute {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateEmblem {
        emblem_index: u32,
        creature: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivatePermanentTargets {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slot_targets: Vec<Vec<PlayerTarget>>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateUntargetedX {
        source: PlayerHandle,
        ability: PlayerHandle,
        chosen_x: RulesCount,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateLoyaltyX {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        target: PlayerTarget,
        chosen_x: RulesCount,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateAbility {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        target: PlayerTarget,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateModalAbility {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        modes: Vec<PlayerCastMode>,
        #[serde(deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    ActivateMana {
        source: PlayerHandle,
        ability: PlayerHandle,
    },
    ActivateManaWithCostObjects {
        source: PlayerHandle,
        ability: PlayerHandle,
        objects: Vec<PlayerHandle>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::provider_json::optional_object"
        )]
        payment: Option<PlayerPayment>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::provider_json::optional_object"
        )]
        bundle: Option<PlayerPayment>,
    },
    ActivateManaForPlayer {
        source: PlayerHandle,
        ability: PlayerHandle,
        recipient_seat_id: Uuid,
    },
    ActivateManaWithPayment {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        payment: PlayerPayment,
    },
    ActivateHybridMana {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        payment: PlayerPayment,
        #[serde(deserialize_with = "crate::provider_json::object")]
        bundle: PlayerPayment,
    },
    ActivateManaWithBundle {
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        bundle: PlayerPayment,
    },
    PlayLand {
        source: PlayerHandle,
    },
    PlayLandWithEntryColor {
        source: PlayerHandle,
        color: ManaColor,
    },
    PlayLandWithEntryReveal {
        source: PlayerHandle,
        reveal: Option<PlayerHandle>,
    },
    RollPlanarDie {},
    DiscardSpecialAction {
        source: PlayerHandle,
    },
    /// CR 116.2e: Pay a static ability's ignore cost (e.g. Leonin Arbiter `{2}`) as a special action.
    PayToIgnoreStatic {
        source: PlayerHandle,
        ability: u64,
        #[serde(default, deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    /// CR 103.2b / 702.139a: Reveal a companion card from outside the game.
    RevealCompanion {
        card: PlayerHandle,
    },
    /// CR 116.2g / 702.139a: Pay `{3}` at sorcery speed to put a revealed companion into hand.
    CompanionPutIntoHand {
        card: PlayerHandle,
        #[serde(default, deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    /// Unstable: Activate Augment from hand onto a Host creature you control.
    Augment {
        source: PlayerHandle,
        host: PlayerHandle,
        #[serde(default, deserialize_with = "crate::provider_json::optional_object")]
        payment: Option<PlayerPayment>,
    },
    Pass {},
    Choose {
        decision: PlayerHandle,
        #[serde(deserialize_with = "crate::provider_json::object")]
        response: PlayerChoice,
    },
    #[cfg(debug_assertions)]
    Developer {
        #[serde(deserialize_with = "crate::provider_json::object")]
        change: DeveloperChange,
    },
    Concede {},
}
fn valid_cast_payment(
    target: &Option<PlayerTarget>,
    payment: &Option<PlayerPayment>,
    resources: &[PlayerCastResource],
    additional: &[PlayerAdditionalCost],
) -> bool {
    if !list(additional)
        || !unique(additional.iter().map(|s| s.index))
        || !additional.iter().all(|s| positive(&s.times))
    {
        return false;
    }
    list(resources)
        && unique(
            resources
                .iter()
                .map(|r| (matches!(r, PlayerCastResource::Splice { .. }), r.source())),
        )
        && resources
            .iter()
            .all(|r| !matches!(r, PlayerCastResource::Splice {target:Some(t), ..} if !t.valid()))
        && resources.iter().all(|r| {
            !matches!(
                r,
                PlayerCastResource::Convoke {
                    color: Some(ManaColor::Colourless),
                    ..
                } | PlayerCastResource::RemoveCounterForReduction { count: 0, .. }
            )
        })
        && target.as_ref().is_none_or(PlayerTarget::valid)
        && payment.as_ref().is_none_or(PlayerPayment::valid)
}
impl PlayerAction {
    pub(crate) fn valid(&self) -> bool {
        match self {
            #[cfg(debug_assertions)]
            Self::Developer { change } => change.valid(),
            Self::ActivateWithCreatures {
                creatures,
                use_counter,
                ..
            } => {
                (!use_counter || creatures.len() == 1)
                    && list(creatures)
                    && unique(creatures.iter())
            }
            Self::ActivateManaForPlayer {
                recipient_seat_id, ..
            } => !recipient_seat_id.is_nil(),
            Self::ActivateManaWithCostObjects {
                objects,
                payment,
                bundle,
                ..
            } => {
                !objects.is_empty()
                    && list(objects)
                    && unique(objects.iter())
                    && payment.as_ref().is_none_or(PlayerPayment::valid)
                    && bundle.as_ref().is_none_or(PlayerPayment::valid)
            }
            Self::ActivateWithCostObjects {
                objects,
                target,
                payment,
                ..
            } => {
                list(objects)
                    && unique(objects.iter())
                    && target.as_ref().is_none_or(PlayerTarget::valid)
                    && payment.as_ref().is_none_or(PlayerPayment::valid)
            }
            Self::ActivateManaWithPayment { payment, .. } => payment.valid(),
            Self::ActivateHybridMana {
                payment, bundle, ..
            } => payment.valid() && bundle.valid(),
            Self::ActivateManaWithBundle { bundle, .. } => bundle.valid(),
            Self::PlayLandWithEntryColor { color, .. } => *color != ManaColor::Colourless,
            Self::CastWithResources {
                adventure: true,
                face: Some(_),
                ..
            } => false,
            Self::CastWithResources {
                hybrid_choices,
                fixed_targets,
                permanent_targets,
                slot_targets,
                target_division,
                modes,
                gift_recipient_seat_id,
                intent,
                target,
                payment,
                resources,
                additional,
                ..
            } => {
                list(hybrid_choices)
                    && list(fixed_targets)
                    && fixed_targets.iter().all(PlayerTarget::valid)
                    && list(permanent_targets)
                    && permanent_targets.iter().all(PlayerTarget::valid)
                    && valid_slot_targets(slot_targets, target_division)
                    && intent.as_ref().is_none_or(PlayerCastIntent::valid)
                    && gift_recipient_seat_id.is_none_or(|id| !id.is_nil())
                    && valid_cast_payment(target, payment, resources, additional)
                    && list(modes)
                    && modes.iter().all(PlayerCastMode::valid)
            }
            Self::CastFaceDown {
                appearance,
                payment,
                ..
            } => {
                matches!(
                    appearance,
                    PlayerFaceDownKind::Morph | PlayerFaceDownKind::Disguise
                ) && payment.as_ref().is_none_or(PlayerPayment::valid)
            }
            Self::Foretell { payment, .. }
            | Self::Suspend { payment, .. }
            | Self::Plot { payment, .. }
            | Self::CastUntargeted { payment, .. }
            | Self::Ninjutsu { payment, .. }
            | Self::Cycle { payment, .. }
            | Self::ActivateUntargetedX { payment, .. }
            | Self::ActivateUntargetedAbility { payment, .. }
            | Self::Transmute { payment, .. }
            | Self::PayToIgnoreStatic { payment, .. }
            | Self::CompanionPutIntoHand { payment, .. }
            | Self::Augment { payment, .. } => payment.as_ref().is_none_or(PlayerPayment::valid),
            Self::TurnFaceUp {
                payment,
                selected_objects,
                ..
            } => payment.as_ref().is_none_or(PlayerPayment::valid) && list(selected_objects),
            Self::ActivateEmblem { payment, .. } => {
                payment.as_ref().is_none_or(PlayerPayment::valid)
            }
            Self::ActivatePermanentTargets {
                targets,
                slot_targets,
                payment,
                ..
            } => {
                list(targets)
                    && targets.iter().all(PlayerTarget::valid)
                    && list(slot_targets)
                    && slot_targets.iter().all(|slot| {
                        list(slot) && slot.iter().all(PlayerTarget::valid) && unique(slot.iter())
                    })
                    && payment.as_ref().is_none_or(PlayerPayment::valid)
            }
            Self::ActivateModalAbility { modes, payment, .. } => {
                !modes.is_empty()
                    && list(modes)
                    && modes.iter().all(PlayerCastMode::valid)
                    && payment.as_ref().is_none_or(PlayerPayment::valid)
            }
            Self::CastTargeted {
                payment, target, ..
            }
            | Self::ActivateAbility {
                payment, target, ..
            }
            | Self::ActivateLoyaltyX {
                payment, target, ..
            } => target.valid() && payment.as_ref().is_none_or(PlayerPayment::valid),
            Self::Choose { response, .. } => response.valid(),
            _ => true,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WireCommand {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::object")]
    basis: PlayerBasis,
    #[serde(deserialize_with = "crate::provider_json::object")]
    action: PlayerAction,
}
/// Original user intent only. Verified session/controller derives actor and seat.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "WireCommand")]
pub struct PlayerCommand {
    pub request_id: Uuid,
    pub basis: PlayerBasis,
    pub action: PlayerAction,
}
impl TryFrom<WireCommand> for PlayerCommand {
    type Error = InvalidPlayerWire;
    fn try_from(w: WireCommand) -> Result<Self, Self::Error> {
        if !w.action.valid() {
            return Err(InvalidPlayerWire);
        }
        Ok(Self {
            request_id: w.request_id,
            basis: w.basis,
            action: w.action,
        })
    }
}
impl PlayerCommand {
    /// Validate manually constructed intent and its expected basis before dispatch.
    /// # Errors
    /// Rejects nil IDs and invalid aggregate/duplicate/over-budget intent structure.
    pub fn validate(&self) -> Result<(), InvalidPlayerWire> {
        if self.request_id.is_nil()
            || self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
            || !self.action.valid()
        {
            Err(InvalidPlayerWire)
        } else {
            Ok(())
        }
    }
}

/// Single generic reply payload for universal toolbox `PromptChoice`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerPromptReply {
    Objects {
        objects: Vec<PlayerHandle>,
    },
    Players {
        #[serde(deserialize_with = "crate::identifiers::uuid_list")]
        seats: Vec<Uuid>,
    },
    Options {
        options: Vec<PlayerHandle>,
    },
    Number {
        value: RulesInteger,
    },
    CardName {
        name: String,
    },
    Partition {
        piles: Vec<Vec<PlayerHandle>>,
    },
    Distribution {
        allocations: Vec<(PlayerHandle, u16)>,
    },
    Text {
        value: String,
    },
    Targets {
        targets: Vec<PlayerTarget>,
    },
}
impl PlayerPromptReply {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Objects { objects } => list(objects) && unique(objects.iter()),
            Self::Players { seats } => {
                seats.len() <= 6 && unique(seats.iter()) && seats.iter().all(|s| !s.is_nil())
            }
            Self::Options { options } => list(options),
            Self::Number { .. } => true,
            Self::CardName { name } => valid_prompt_name(name),
            Self::Partition { piles } => {
                (2..=16).contains(&piles.len()) && piles.iter().all(|p| list(p) && unique(p.iter()))
            }
            Self::Distribution { allocations } => {
                list(allocations) && unique(allocations.iter().map(|(h, _)| h))
            }
            Self::Text { value } => {
                !value.trim().is_empty() && value.len() <= 1024 && !value.contains('\0')
            }
            Self::Targets { targets } => {
                targets.len() <= 256
                    && targets.iter().all(PlayerTarget::valid)
                    && unique(targets.iter())
            }
        }
    }
}
