//! Orthogonal static ability rules unifying cost modifiers, casting permissions,
//! damage/draw/untap rules, restrictions, battlefield modifiers, and Conspiracy command-zone agendas.
use super::{
    BlockingRestriction, CharacteristicDefinitionError, CreatureTypeTextChange,
    DefiningCreatureTypes, DefiningPart, DefiningParts, PermanentSelector, SelectorSubtype,
    StaticAbilityId, StaticPart, StaticParts, StaticSubtypeOperand, StaticTypeChange,
    SubtypeOperation, TypeOperation, validate_battlefield_types, validate_buckets,
    validate_subtypes,
};
use crate::{
    land::NonlandCardNames,
    mana::ManaType,
    program::{CardType, SpellFilter},
};
use spellwake_contracts::creature_types::{CreatureTypeId, CreatureTypeVocabulary};
use std::{collections::BTreeSet, num::NonZeroU8, sync::Arc};

/// Magnitude of a generic spell cost reduction granted by a permanent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellDiscount {
    SourcePlusOneCounters,
    PerExperienceCounter(NonZeroU8),
    /// CR 601.2f: generic mana reduction or increase scaled by the number of distinct targets
    /// chosen for the spell being cast (e.g. Hinata, Dawn-Crowned).
    PerTarget(NonZeroU8),
    Fixed(NonZeroU8),
    ControlledCreaturesWithPlusOneCounters,
    Dynamic(Box<crate::program::ValueExpr>),
}

/// Which kinds of cards a permission lets its controller play from their library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryTopPermission {
    All,
    Land,
    Creature,
    Artifact,
    Nonland,
    InstantOrSorcery,
    ArtifactOrColorlessSpell,
    CreatureOfSourceEntryType,
}

/// Conspiracy command-zone agenda metadata (14 face-up, 14 Hidden Agenda, 1 Double Agenda).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgendaSpec {
    pub hidden: bool,
    pub named_slots: u8,
}

/// Pre-game / deckbuilding / opening-hand rule carried by Conspiracy cards in the command zone
/// (CR 313, Conspiracy rules).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PregameRule {
    /// Power Play: You are the starting player (random tie-break if multiple players have this).
    YouAreStartingPlayer,
    /// Advantageous Proclamation: Modify starting minimum deck size by `delta`.
    MinimumDeckSizeDelta {
        player: crate::program::PlayerRelation,
        delta: i16,
    },
    /// Backup Plan: Draw an additional opening hand of `cards` cards; shuffle unkept hands before mulligans.
    AdditionalOpeningHand {
        cards: u8,
        shuffle_unkept_before_mulligans: bool,
    },
    /// Emissary's Ploy: Before drawing your opening hand, choose one of `choices`.
    BeforeOpeningHandNumberChoice { choices: Vec<u8> },
    /// Sovereign's Realm: Starting deck card restriction and optional starting hand size override.
    StartingDeckRestriction {
        forbidden_cards: Option<Box<crate::program::ObjectFilter>>,
        starting_hand_size: Option<u8>,
    },
    /// Start the game with this card in a designated zone (`Rift`, `Buried Ogre`).
    StartInZone {
        zone: crate::program::SourceZoneKind,
        life_loss: u8,
        fewer_cards: u8,
    },
    /// Opening-hand reveal pregame action (`Impatient Iguana`).
    OpeningHandRevealAction {
        body: Box<crate::program::ExecutableBody>,
    },
    /// Mulligan reveal pregame action (`No-Regrets Egret`).
    MulliganRevealAction {
        body: Box<crate::program::ExecutableBody>,
    },
    /// Legacy pregame keyword/ability-word choice (`Inspirational Antelope`).
    BeforeGameChooseKeywordOrAbilityWord,
    /// Conspiracy Secret Mission (`Marchesa's Surprise Party`).
    SecretMission {
        options: Vec<Box<str>>,
        reward: Box<crate::program::ExecutableBody>,
    },
    /// Deck-construction choice (`Convention Maro`).
    DeckConstructionChoice { label: Box<str> },
}

/// Typed Commander Bounty variant rule (`Wanted!` back face).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BountyVariantRuleKind {
    PregameDeckSetup { min_unique: u8 },
    RevealOnStartingPlayersNthTurn(u8),
    ClaimDuringYourTurn,
    OfferNextOrRestockEachTurn,
    EscalateIfUnclaimedLastTurn,
}

/// One reward level row on a Commander Bounty `Wanted!` card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BountyRewardLevelSpec {
    pub level: u8,
    pub is_max: bool,
    pub body: Box<crate::program::ExecutableBody>,
}

/// Typed supplemental/variant static rule for dungeons, speed caps, day/night reference cards,
/// co-op Boss extra plays, and Commander Bounty `Wanted!` rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupplementalVariantRule {
    /// CR 309: Entry restriction requiring a specific venture action to enter this dungeon (`Undercity`).
    EnterDungeonOnlyVia(super::DungeonId),
    /// CR 702.179: Maximum speed cap (`Max speed is N`).
    MaxSpeedCap(u8),
    /// CR 730.2: Turn-based day/night state transition effect (`As it becomes day/night, ...`).
    OnDayNightTransition {
        becomes_night: bool,
        body: Box<crate::program::ExecutableBody>,
    },
    /// CR 730.2b: Permanents with daybound enter the battlefield nightbound.
    PermanentsEnterNightbound,
    /// CR 730.2a: Turn-based day/night shift threshold rule.
    DayNightShiftRule {
        min_spells: Option<u8>,
        max_spells: Option<u8>,
        becomes_night: bool,
    },
    /// Co-op PvE / variant rule: `player` plays `extra` additional card(s) each turn.
    AdditionalCardPlay {
        player: crate::toolbox::PlayerSelector,
        extra: u8,
    },
    /// Commander Bounty variant (`Wanted!`): deck setup and turn-based bounty offering/escalation rules.
    BountyVariantRule(BountyVariantRuleKind),
    /// Commander Bounty variant (`Wanted!`): escalating reward levels 1..=N.
    BountyRewardLevels(Vec<BountyRewardLevelSpec>),
}

/// Summary of a starting-deck card checked against a [`CompanionConstraint`] (CR 702.139a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionDeckCard {
    pub name: String,
    pub mana_value: u16,
    pub card_types: BTreeSet<CardType>,
    pub creature_types: BTreeSet<CreatureTypeId>,
    pub has_activated_ability: bool,
    pub max_duplicate_mana_symbol: u8,
    pub has_non_common_expansion_symbol: bool,
}

/// Isolated deckbuilding constraint for Companion cards (CR 702.139a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompanionConstraint {
    /// Each nonland card in your starting deck has a different name (Lutri).
    NonlandDistinctNames,
    /// Your starting deck contains exactly `n` copies of each nonland card.
    NonlandExactCopyCount(u8),
    /// Your starting deck contains only cards with even/odd mana values (optionally plus lands).
    ManaValueParity { odd: bool, allow_lands: bool },
    /// Each creature card in your starting deck has at least one of the listed creature types (Kaheera).
    CreaturesOnlySubtypes(Vec<CreatureTypeId>),
    /// Each permanent card in your starting deck has mana value `<= max` (Lurrus).
    PermanentsMaxManaValue(u8),
    /// Your starting deck contains only cards with mana value `>= min` (optionally plus lands: Keruga).
    MinManaValue { min: u8, allow_lands: bool },
    /// Each permanent card in your starting deck has an activated ability (Zirda).
    PermanentsHaveActivatedAbility,
    /// Each nonland card in your starting deck shares a card type (Umori).
    NonlandSharesCardType,
    /// Your starting deck contains at least `extra` cards more than the minimum deck size (Yorion).
    MinDeckSizeExtra(u16),
    /// No card in your starting deck has more than `max` of the same mana symbol in its mana cost (Jegantha).
    MaxDuplicateManaSymbols(u8),
    /// Your starting deck contains no cards with a silver, gold, orange, or purple expansion symbol (Lutri, Pauper Otter).
    NoNonCommonExpansionSymbols,
}

impl CompanionConstraint {
    /// Returns whether `deck` satisfies this companion starting-deck constraint.
    #[must_use]
    pub fn satisfies_starting_deck(
        &self,
        deck: &[CompanionDeckCard],
        min_deck_size: usize,
    ) -> bool {
        let is_land = |c: &CompanionDeckCard| c.card_types.contains(&CardType::Land);
        let is_permanent = |c: &CompanionDeckCard| {
            c.card_types.iter().any(|t| {
                matches!(
                    t,
                    CardType::Artifact
                        | CardType::Battle
                        | CardType::Creature
                        | CardType::Enchantment
                        | CardType::Land
                        | CardType::Planeswalker
                )
            })
        };
        match self {
            Self::NonlandDistinctNames => {
                let mut seen = BTreeSet::new();
                deck.iter()
                    .filter(|c| !is_land(c))
                    .all(|c| seen.insert(c.name.as_str()))
            }
            Self::NonlandExactCopyCount(n) => {
                let expected = usize::from(*n);
                let mut counts: std::collections::BTreeMap<&str, usize> =
                    std::collections::BTreeMap::new();
                for c in deck.iter().filter(|c| !is_land(c)) {
                    *counts.entry(c.name.as_str()).or_insert(0) += 1;
                }
                counts.values().all(|&count| count == expected)
            }
            Self::ManaValueParity { odd, allow_lands } => deck
                .iter()
                .all(|c| (*allow_lands && is_land(c)) || ((c.mana_value % 2 == 1) == *odd)),
            Self::CreaturesOnlySubtypes(allowed) => deck.iter().all(|c| {
                !c.card_types.contains(&CardType::Creature)
                    || c.creature_types.iter().any(|st| allowed.contains(st))
            }),
            Self::PermanentsMaxManaValue(max) => deck
                .iter()
                .filter(|c| is_permanent(c))
                .all(|c| c.mana_value <= u16::from(*max)),
            Self::MinManaValue { min, allow_lands } => deck
                .iter()
                .all(|c| (*allow_lands && is_land(c)) || c.mana_value >= u16::from(*min)),
            Self::PermanentsHaveActivatedAbility => deck
                .iter()
                .filter(|c| is_permanent(c))
                .all(|c| c.has_activated_ability),
            Self::NonlandSharesCardType => {
                let mut common: Option<BTreeSet<CardType>> = None;
                for c in deck.iter().filter(|c| !is_land(c)) {
                    common = Some(match common {
                        None => c.card_types.clone(),
                        Some(acc) => acc.intersection(&c.card_types).copied().collect(),
                    });
                }
                common.is_none_or(|acc| !acc.is_empty())
            }
            Self::MinDeckSizeExtra(extra) => {
                deck.len() >= min_deck_size.saturating_add(usize::from(*extra))
            }
            Self::MaxDuplicateManaSymbols(max) => {
                deck.iter().all(|c| c.max_duplicate_mana_symbol <= *max)
            }
            Self::NoNonCommonExpansionSymbols => {
                deck.iter().all(|c| !c.has_non_common_expansion_symbol)
            }
        }
    }
}

/// Summary of a deck card checked against a [`CommanderDeckRule`] (Rulebreaker / commander deckbuilding rules).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommanderDeckCard {
    pub mana_value: u16,
    pub is_basic: bool,
    pub card_types: BTreeSet<CardType>,
    pub creature_types: BTreeSet<CreatureTypeId>,
    pub artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    pub enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
}

/// Typed card predicate for [`CommanderDeckRule::AllowCards`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommanderDeckCardFilter {
    /// Matches a card satisfying all specified type, subtype, and mana-value constraints.
    Match {
        required_card_types: Vec<CardType>,
        any_card_types: Vec<CardType>,
        any_creature_types: Vec<CreatureTypeId>,
        any_artifact_subtypes: Vec<crate::program::ArtifactSubtype>,
        any_enchantment_subtypes: Vec<crate::program::EnchantmentSubtype>,
        min_mana_value: Option<u16>,
        max_mana_value: Option<u16>,
    },
    /// Matches a card satisfying at least one branch.
    AnyOf(Vec<Self>),
    /// Matches no non-land cards (used when only land color-identity relaxation applies).
    None,
}

impl CommanderDeckCardFilter {
    /// Returns whether `card` matches this deckbuilding filter.
    #[must_use]
    pub fn matches(&self, card: &CommanderDeckCard) -> bool {
        match self {
            Self::Match {
                required_card_types,
                any_card_types,
                any_creature_types,
                any_artifact_subtypes,
                any_enchantment_subtypes,
                min_mana_value,
                max_mana_value,
            } => {
                let has_subtype_constraint = !any_creature_types.is_empty()
                    || !any_artifact_subtypes.is_empty()
                    || !any_enchantment_subtypes.is_empty();
                let subtype_ok = !has_subtype_constraint
                    || any_creature_types
                        .iter()
                        .any(|t| card.creature_types.contains(t))
                    || any_artifact_subtypes
                        .iter()
                        .any(|t| card.artifact_subtypes.contains(t))
                    || any_enchantment_subtypes
                        .iter()
                        .any(|t| card.enchantment_subtypes.contains(t));
                required_card_types
                    .iter()
                    .all(|t| card.card_types.contains(t))
                    && (any_card_types.is_empty()
                        || any_card_types.iter().any(|t| card.card_types.contains(t)))
                    && subtype_ok
                    && min_mana_value.is_none_or(|min| card.mana_value >= min)
                    && max_mana_value.is_none_or(|max| card.mana_value <= max)
            }
            Self::AnyOf(branches) => branches.iter().any(|branch| branch.matches(card)),
            Self::None => false,
        }
    }

    /// Validates that this filter is non-vacuous and only references creature types in `vocabulary`.
    ///
    /// # Errors
    /// Returns [`CharacteristicDefinitionError::EmptyParts`] if a filter or branch is empty, or
    /// [`CharacteristicDefinitionError::ForeignCreatureType`] if a creature subtype is unknown.
    pub fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), CharacteristicDefinitionError> {
        match self {
            Self::Match {
                required_card_types,
                any_card_types,
                any_creature_types,
                any_artifact_subtypes,
                any_enchantment_subtypes,
                min_mana_value,
                max_mana_value,
            } => {
                if required_card_types.is_empty()
                    && any_card_types.is_empty()
                    && any_creature_types.is_empty()
                    && any_artifact_subtypes.is_empty()
                    && any_enchantment_subtypes.is_empty()
                    && min_mana_value.is_none()
                    && max_mana_value.is_none()
                {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                if !any_creature_types.is_empty() {
                    let set: BTreeSet<CreatureTypeId> =
                        any_creature_types.iter().copied().collect();
                    validate_subtypes(&set, vocabulary)?;
                }
                Ok(())
            }
            Self::AnyOf(branches) => {
                if branches.is_empty() {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                for branch in branches {
                    branch.validate(vocabulary)?;
                }
                Ok(())
            }
            Self::None => Ok(()),
        }
    }
}

/// Color-identity relaxation granted by [`CommanderDeckRule::AllowCards`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommanderColorIdentityAllowance {
    /// Matching cards still must fit within the commander's base color identity.
    CommanderOnly,
    /// Matching cards may also include up to `count` chosen color(s) outside the commander's color identity.
    ExtraChosenColors(u8),
    /// Matching cards may have any color identity.
    Any,
}

/// Land color-identity relaxation granted by [`CommanderDeckRule::AllowCards`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommanderLandAllowance {
    None,
    BasicLandsOnly,
    AnyLands,
}

/// Commander deckbuilding rule (e.g. `Rulebreaker — A deck with this commander ...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommanderDeckRule {
    /// A deck with this commander has no maximum deck size (still requires at least 100 cards including commander(s)).
    NoMaxDeckSize,
    /// Relaxes color-identity restrictions for matching cards and/or lands.
    AllowCards {
        filter: CommanderDeckCardFilter,
        color_identity: CommanderColorIdentityAllowance,
        land_allowance: CommanderLandAllowance,
    },
}

impl CommanderDeckRule {
    /// Returns whether this rule removes the maximum deck size cap.
    #[must_use]
    pub const fn allows_no_max_deck_size(&self) -> bool {
        matches!(self, Self::NoMaxDeckSize)
    }

    /// Returns how many extra off-identity chosen colors this rule grants for matching cards.
    #[must_use]
    pub const fn extra_chosen_colors(&self) -> u8 {
        match self {
            Self::AllowCards {
                color_identity: CommanderColorIdentityAllowance::ExtraChosenColors(count),
                ..
            } => *count,
            Self::NoMaxDeckSize | Self::AllowCards { .. } => 0,
        }
    }

    /// Returns whether this rule admits `card` with `card_identity` into a deck whose base
    /// commander identity is `commander_identity` and whose rule-specific extra chosen colors are
    /// `extra_chosen`.
    #[must_use]
    pub fn allows_card_color_identity(
        &self,
        card: &CommanderDeckCard,
        card_identity: &BTreeSet<super::Color>,
        commander_identity: &BTreeSet<super::Color>,
        extra_chosen: &BTreeSet<super::Color>,
    ) -> bool {
        if card_identity.is_subset(commander_identity) {
            return true;
        }
        match self {
            Self::NoMaxDeckSize => false,
            Self::AllowCards {
                filter,
                color_identity,
                land_allowance,
            } => {
                if card.card_types.contains(&CardType::Land) {
                    match land_allowance {
                        CommanderLandAllowance::AnyLands => return true,
                        CommanderLandAllowance::BasicLandsOnly if card.is_basic => return true,
                        CommanderLandAllowance::BasicLandsOnly | CommanderLandAllowance::None => {}
                    }
                }
                if !filter.matches(card) {
                    return false;
                }
                match color_identity {
                    CommanderColorIdentityAllowance::Any => true,
                    CommanderColorIdentityAllowance::ExtraChosenColors(count) => {
                        extra_chosen.len() <= usize::from(*count)
                            && extra_chosen.iter().all(|c| !commander_identity.contains(c))
                            && card_identity
                                .iter()
                                .all(|c| commander_identity.contains(c) || extra_chosen.contains(c))
                    }
                    CommanderColorIdentityAllowance::CommanderOnly => false,
                }
            }
        }
    }
}

/// Keyword casting or additional-cost family targeted by [`SpellCostModifier::KeywordCastCost`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastKeywordCostKind {
    Dash,
    Blitz,
    Warp,
    Flashback,
    Buyback,
    Bestow,
    Evoke,
    Mutate,
    Escape,
    Foretell,
    Madness,
    Kicker,
    Spectacle,
    Prowl,
    Surge,
    Plot,
    Morph,
}

/// Static spell cost modifier or alternative-cost rule.
// Keep SpellFilter inline for value semantics on static rule definitions without extra boxing churn.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellCostModifier {
    /// Reduce generic cost of qualifying spells (controller's, opponents', or all players' spells).
    Discount {
        any_player: bool,
        opponents_only: bool,
        matching: SpellFilter,
        amount: SpellDiscount,
    },
    /// Increase spell costs by `amount` except for spells with card type `exempt`.
    IncreaseExceptType { exempt: CardType, amount: NonZeroU8 },
    /// CR 601.2f step 4: Each spell that would cost less than `u8` mana to cast costs at least that much mana (Trinisphere).
    MinimumSpellCost(u8),
    /// Increase generic cost of qualifying spells (for all players, controller, opponents, or enchanted player).
    Increase {
        controller: super::ControllerSelector,
        matching: SpellFilter,
        amount: SpellDiscount,
    },
    /// Increase cost of qualifying spells by an arbitrary mana cost (colored and/or generic).
    IncreaseMana {
        any_player: bool,
        opponents_only: bool,
        matching: SpellFilter,
        mana: crate::mana::ManaCost,
    },
    /// Reduce cost of qualifying spells by a mana cost (colored and/or generic).
    /// When `colored_only` is true, colored symbols reduce only matching colored pips (CR 118.7b exception: Ragemonger, Edgewalker, Bard Class).
    DiscountMana {
        any_player: bool,
        opponents_only: bool,
        matching: SpellFilter,
        mana: crate::mana::ManaCost,
        colored_only: bool,
        scale: Option<Box<crate::program::ValueExpr>>,
    },
    /// Reduce cost of qualifying spells by exact half-generic increments (`halves` half-mana, e.g. Cheap Ass `{½}`).
    DiscountHalfGeneric {
        any_player: bool,
        matching: SpellFilter,
        halves: u8,
    },
    /// Reduce cost of other spells of `subtype` from battlefield or command zone (eminence).
    SubtypeDiscountFromCommandOrBattlefield {
        subtype: CreatureTypeId,
        amount: NonZeroU8,
    },
    /// Spells of the source's chosen creature type cost one less of each color.
    ChosenTypeOneLessOfEachColor,
    /// Controller may pay zero instead of mana cost for creature spells of `subtype`.
    FreeSubtypeCreatureSpells(CreatureTypeId),
    /// Once per turn, controller may cast a colorless spell from hand without paying its mana cost.
    FreeColorlessHandSpellOnce,
    /// Once on controller's turn, controller may pay life instead of mana for an enchantment spell.
    PayLifeForEnchantmentOwnTurnOnce,
    /// Nonartifact spells controller casts have improvise.
    NonartifactSpellsHaveImprovise,
    /// Spells with mana value at least `minimum` cost `reduction` less and cannot be countered.
    HighManaValueProtected {
        minimum: NonZeroU8,
        reduction: NonZeroU8,
    },
    /// First spell each turn matching `filter` gets free cast, pay-life-MV alternative, or generic discount.
    FirstSpellRule {
        filter: SpellFilter,
        own_turn_only: bool,
        each_player: bool,
        free: bool,
        pay_life_mv: bool,
        discount: u8,
        scaled_mana_discount: Option<(crate::mana::ManaCost, Box<crate::program::ValueExpr>)>,
    },
    /// Alternative mana cost (or pay life / generic mana equal to mana value) for spells matching `filter` (e.g. Omniscience, Jodah, Fist of Suns, Bolas's Citadel, Aluren, Kentaro).
    AlternativeForMatching {
        filter: SpellFilter,
        mana: crate::mana::ManaCost,
        once_each_turn: bool,
        own_turn_only: bool,
        pay_life_mv: bool,
        pay_generic_mv: bool,
        each_player: bool,
        extra_cost: Option<Box<crate::activated::ExtraActivationCost>>,
        grant_flash: bool,
    },
    /// Alternative mana cost for spells matching `filter`, with an optional on-entry rider for
    /// permanent spells cast this way (e.g. Omnificence: haste + end-step sacrifice).
    AlternativeForMatchingWithRider {
        filter: SpellFilter,
        mana: crate::mana::ManaCost,
        grant_haste_and_sac_eot: bool,
    },
    /// Modify the generic mana cost of spells or special actions using `keyword`.
    KeywordCastCost {
        keyword: CastKeywordCostKind,
        controller: crate::program::PlayerRelation,
        delta: u8,
        less: bool,
        any_players_turn: bool,
        /// When true, applies only to the first such special action the player takes each turn.
        first_each_turn: bool,
        /// Optional replacement base mana cost (e.g. `{0}` for the first foretell each turn).
        set_cost: Option<Box<crate::mana::ManaCost>>,
    },
    /// Dynamically modify the generic mana cost of spells cast using `keyword` by `per_unit * scale`
    /// (e.g. "Dash costs you pay cost {1} less for each nontoken creature you control that entered this turn").
    KeywordCastCostDynamic {
        keyword: CastKeywordCostKind,
        controller: crate::program::PlayerRelation,
        per_unit: u8,
        less: bool,
        scale: Box<crate::program::ValueExpr>,
    },
    /// Controller may pay `life` life instead of one `color` mana while casting spells matching `filter`.
    /// When `only_reduce_color` is `Some(c)` (e.g., after a Layer 3 color-word text change such as
    /// Swirl the Mists rewrites `"reduces only the amount of white mana you pay"` to `"blue"` while
    /// keeping the `{W}` mana symbol intact per CR 612.2), the reduction only reduces mana of color `c`
    /// (reducing 0 mana when `c` does not match `color`, CR 118.7c).
    OptionalPayLifeColorDiscount {
        filter: Box<crate::program::ObjectFilter>,
        life: u8,
        color: ManaType,
        only_reduce_color: Option<super::Color>,
    },
    /// Spells or activated/mana abilities matching `filter` require an additional non-mana cost.
    AdditionalExtraCost {
        filter: Box<crate::program::ObjectFilter>,
        cost: Box<crate::activated::ExtraActivationCost>,
        is_activation: bool,
        mana_abilities_only: bool,
        self_only: bool,
        scale: AdditionalCostScale,
    },
    /// Controller may pay any amount of generic mana as an additional cost to cast spells
    /// matching `filter`; that permanent enters with that many additional `counter_kind`
    /// counters on it (e.g. Chorus of the Conclave, CR 601.2b / 601.2f / 614.1c).
    OptionalVariableManaForCounters {
        filter: Box<crate::program::ObjectFilter>,
        counter_kind: crate::effects::CounterKind,
    },
}

/// Scaling mode for [`SpellCostModifier::AdditionalExtraCost`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdditionalCostScale {
    /// Applied once per cast or activation.
    Fixed,
    /// Applied once for each target chosen (e.g. Phyrexian Purge).
    PerTarget,
    /// Applied once for each mana symbol of the given type in the cost (e.g. Drought).
    PerManaSymbol(ManaType),
}

/// Static casting, library-top, graveyard-cast, and land-play permission rule.
// Keep SpellFilter inline for value semantics on static permission rules.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CastPermissionRule {
    /// Cast qualifying spells as though they had flash.
    Flash {
        any_player: bool,
        matching: SpellFilter,
    },
    /// Continuously reveal top library card publicly or privately to controller.
    SeeLibraryTop { public: bool },
    /// Every player plays with the top card of their library revealed (Field of Dreams, Lantern of Insight).
    AllPlayersRevealLibraryTop,
    /// Each player plays with the top card of their library revealed to all other players
    /// (but not to themselves; Psychic Network).
    PlayWithTopOnForeheadRevealedToOthers,
    /// Players matching `scope` play with their hands revealed (Telepathy, Revelation, Enduring Renewal).
    RevealHands {
        scope: crate::program::PlayerRelation,
    },
    /// Play qualifying cards from the top of controller's library.
    PlayLibraryTop(LibraryTopPermission),
    /// Play qualifying cards matching an orthogonal object filter from the top of controller's library.
    PlayLibraryTopMatching {
        lands_allowed: bool,
        filter: Box<crate::program::ObjectFilter>,
    },
    /// Once per turn, cast a creature spell from controller's graveyard.
    GraveyardCreatureCast,
    /// Play land cards from controller's graveyard (Crucible of Worlds).
    GraveyardLandPlay,
    /// Creature cards of `subtype` in controller's graveyard have encore.
    GraveyardSubtypeEncore(CreatureTypeId),
    /// Spells of `subtype` cast by controller have replicate.
    SubtypeSpellsHaveReplicate(CreatureTypeId),
    /// Colorless spells cast from hand with mana value >= `minimum_mana_value` have `count` cascade instances.
    ColorlessHandSpellsHaveCascade {
        minimum_mana_value: u16,
        count: NonZeroU8,
    },
    /// Additional land plays available to controller each turn.
    AdditionalLandPlays(NonZeroU8),
    /// Additional land plays available to each player on their turn (Rites of Flourishing, Ghirapur Orrery).
    AllPlayersAdditionalLandPlays(NonZeroU8),
    /// Each player who last chose `option` (case-insensitive) on this source may play `extra`
    /// additional lands during each of their turns (e.g. Two Streams Facility).
    PlayersWithNamedChoiceAdditionalLandPlays { option: String, extra: NonZeroU8 },
    /// Any time you could cast a sorcery, you may exile a card from your hand matching `filter`
    /// with X time counters on it (where X is its mana value); if it doesn't have suspend, it
    /// gains suspend (e.g. Talon Gates).
    SuspendFromHandAtManaValue {
        filter: Box<crate::program::ObjectFilter>,
    },
    /// Matching players may play any number of lands on each of their turns (Fastbond).
    UnlimitedLandPlays {
        player: crate::program::PlayerRelation,
    },
    /// Controlled spells with any listed card type cannot be countered.
    ControllerSpellsCannotBeCountered(BTreeSet<CardType>),
    /// Controlled spells matching `SpellFilter` cannot be countered.
    ControllerSpellsCannotBeCounteredFiltered(Box<SpellFilter>),
    /// Spells matching `SpellFilter` cast by any player cannot be countered (Leyline of Lifeforce, Gaea's Herald).
    AllSpellsCannotBeCounteredFiltered(Box<SpellFilter>),
    /// Spells and abilities cannot be countered while this permanent is on the battlefield (Spider-Punk).
    AllSpellsAndAbilitiesCannotBeCountered,
    /// Controller may look at face-down cards exiled with this source permanent (Bane Alley Broker, Grimoire Thief).
    LookAtSourceExiledCards,
    /// Controller may activate tap-for-mana abilities of battlefield permanents matching `filter`
    /// even if controlled by another player, with optional spend `restriction` (Piracy).
    TapFilterForMana {
        filter: Box<crate::program::ObjectFilter>,
        restriction: Option<Box<crate::mana::ManaRestriction>>,
    },
    /// Cast qualifying spells (and optionally play lands) matching `filter` from controller's graveyard.
    GraveyardMatching {
        lands_allowed: bool,
        filter: Box<crate::program::ObjectFilter>,
        once_each_turn: bool,
    },
    /// Self-permission to cast this card from its owner's graveyard when `condition` holds,
    /// optionally exiling the spell if it would be put into a graveyard after being cast this way.
    GraveyardSelfConditional {
        condition: Box<crate::program::ResolutionCondition>,
        exile_if_graveyard: bool,
    },
    /// Self-permission to cast this card from exile when `condition` holds.
    ExileSelfConditional {
        condition: Box<crate::program::ResolutionCondition>,
    },
    /// Cast qualifying cards matching `filter` from exile (optionally linked to this source).
    ExileMatching {
        filter: Box<crate::program::ObjectFilter>,
        linked_to_source: bool,
        free: bool,
        any_color: bool,
    },
    /// Grant `keyword` (Convoke, Improvise, Delve, Rebound, Cascade, Flash, etc.) to matching spells cast by controller (or any player when `any_player` is true).
    GrantSpellKeyword {
        any_player: bool,
        matching: SpellFilter,
        keyword: super::KeywordAbility,
    },
    /// Grant `count` instances of cascade to matching spells cast by controller (or any player when `any_player` is true),
    /// optionally gated on spending mana with `mana_source_trait` and/or being the first such spell each turn (CR 702.85, Rain of Riches).
    GrantSpellCascade {
        any_player: bool,
        matching: SpellFilter,
        count: NonZeroU8,
        mana_source_trait: Option<crate::program::ManaSourceTrait>,
        first_with_trait_each_turn: bool,
    },
    /// Play qualifying cards from the top of controller's library with optional per-turn and turn-ownership caps.
    PlayLibraryTopFiltered {
        lands_allowed: bool,
        filter: Box<crate::program::ObjectFilter>,
        once_each_turn: bool,
        own_turn_only: bool,
    },
    /// Play qualifying cards from controller's graveyard only during controller's turn.
    GraveyardMatchingOwnTurn {
        lands_allowed: bool,
        filter: Box<crate::program::ObjectFilter>,
        once_each_turn: bool,
    },
    /// Play/cast qualifying cards matching `filter` from exile with land-play, per-turn, and own-turn options.
    ExileMatchingExt {
        filter: Box<crate::program::ObjectFilter>,
        linked_to_source: bool,
        free: bool,
        any_color: bool,
        lands_allowed: bool,
        once_each_turn: bool,
        own_turn_only: bool,
    },
    /// View only matching face-down permanents, evaluated with their current characteristics.
    LookAtFaceDown {
        players: crate::program::PlayerRelation,
        selector: Box<PermanentSelector>,
    },
    /// Grant a parameterized or non-static keyword ability to matching spells/cards.
    GrantSpellAbility {
        any_player: bool,
        matching: SpellFilter,
        grant: Box<GrantedSpellKeyword>,
    },
    /// Generalized multi-zone cast/play permission specification.
    ZoneCastExt(Box<ZoneCastPermissionSpec>),
    /// Controller may activate loyalty abilities of matching planeswalkers (or all controlled when `selector` is None) at instant speed on any turn.
    LoyaltyAsInstant {
        selector: Option<Box<PermanentSelector>>,
    },
    /// Players matching `player` may cast cards matching `filter` as though they were the named card (Form of the Mulldrifter, The Colossal Dreadmaw).
    CastAsThoughNamedCard {
        player: crate::program::PlayerRelation,
        filter: Box<crate::program::ObjectFilter>,
        card_name: String,
    },
    /// While this card is in an opponent's hand, its owner may cast it and activate its abilities (X).
    OwnerMayCastFromOpponentHand,
}

/// Parameterized or non-static keyword ability granted to spells or cards by static or temporary rules.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantedSpellKeyword {
    Flashback(Option<crate::mana::ManaCost>),
    Harmonize(Option<crate::mana::ManaCost>),
    Escape {
        cost: crate::mana::ManaCost,
        exile: u8,
    },
    Encore(Option<crate::mana::ManaCost>),
    Undaunted,
    Storm,
    Cascade(std::num::NonZeroU8),
    Replicate(Option<crate::mana::ManaCost>),
    Affinity(crate::program::ObjectFilter),
    Riot,
    ReadAhead,
    Blitz(Option<crate::mana::ManaCost>),
    Dash(Option<crate::mana::ManaCost>),
    Prowl(crate::mana::ManaCost),
    Freerunning(crate::mana::ManaCost),
    Ninjutsu(crate::mana::ManaCost),
    Cycling(crate::mana::ManaCost),
    Dredge(u8),
    Suspend {
        time: u8,
        cost: crate::mana::ManaCost,
    },
    Conspire,
    Demonstrate,
    Assist,
    Casualty(u8),
    Warp(crate::mana::ManaCost),
    Evoke(crate::mana::ManaCost),
    Emerge(crate::mana::ManaCost),
    EmergeEqualToManaCost,
    Embalm(Option<crate::mana::ManaCost>),
    Unearth(Option<crate::mana::ManaCost>),
    Offspring(crate::mana::ManaCost),
    /// Unfinity Sticker Kicker: optional additional mana cost when casting; if paid, you get `{TK}`
    /// and may put a sticker on the spell (e.g. Wicker Picker).
    StickerKicker(crate::mana::ManaCost),
    WebSlinging(crate::mana::ManaCost),
    Ripple(u8),
    Miracle(Option<crate::mana::ManaCost>),
    ScavengeEqualToManaCost,
    MadnessEqualToManaCost,
    Mayhem(Option<crate::mana::ManaCost>),
}

/// Zone covered by [`ZoneCastPermissionSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CastPermissionZone {
    Hand,
    Graveyard,
    Exile,
    LibraryTop,
    Command,
    OutsideTheGame,
}

/// Alternative cost modifier for play/cast permissions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CastPermissionAltCost {
    #[default]
    None,
    Free,
    PayLifeEqualToManaValue,
    Mana(crate::mana::ManaCost),
    /// Cast from this zone using Sneak (pay mana + return an unblocked attacker during declare blockers).
    Sneak(crate::mana::ManaCost),
    /// Cast from this zone by waterbending {X} rather than paying its mana cost, where X is its mana value.
    WaterbendManaValue,
}

/// Generalized cast/play permission specification for [`CastPermissionRule::ZoneCastExt`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneCastPermissionSpec {
    pub zones: Vec<CastPermissionZone>,
    pub filter: Box<crate::program::ObjectFilter>,
    pub lands_allowed: bool,
    pub once_each_turn: bool,
    pub own_turn_only: bool,
    pub without_paying_mana_cost: bool,
    pub pay_life_equal_to_mv: bool,
    pub spend_mana_as_any_color: bool,
    pub linked_to_source: bool,
    pub exiled_this_turn: bool,
    pub additional_cost: Option<Box<crate::activated::ExtraActivationCost>>,
    pub max_mv: Option<Box<crate::program::ValueExpr>>,
    pub enters_tapped: bool,
    pub entry_counter: Option<(crate::effects::CounterKind, u8)>,
    pub grant_haste_eot: bool,
    pub put_into_gy_this_turn_non_bf: bool,
    pub milled_this_turn: bool,
    pub from_library_this_turn: bool,
    pub any_player: bool,
    pub snow_mana_as_any_color: bool,
    pub on_cast_trigger: Option<Box<crate::program::ExecutableBody>>,
    pub alt_cost: CastPermissionAltCost,
    pub enters_with_counter: Option<crate::effects::CounterKind>,
    pub exile_on_gy: bool,
    /// When true, a permanent entering from a spell cast with this permission gains
    /// "If this permanent would leave the battlefield, exile it instead" (e.g. The Eighth Doctor).
    pub exile_on_leave_battlefield: bool,
    pub any_type: bool,
    /// When true on a temporary rule, target zone belongs to the bound player (e.g. Xanathar).
    pub bound_zone_owner: bool,
    /// When true, allows playing/casting from the top of any player's library (e.g. Windriddle Palaces).
    pub any_zone_owner: bool,
    /// When true, allows plotting qualifying cards from the listed zone(s) (CR 702.170, e.g. Fblthp).
    pub plot_from_zone: bool,
    /// When true, qualifying cards in the listed zone(s) have plot with plot cost equal to their mana cost.
    pub grant_plot_equal_to_mana_cost: bool,
    /// When true, allows one play or cast of each permanent type per turn from the listed zone(s) (e.g. Muldrotha).
    pub per_permanent_type_each_turn: bool,
    /// When set, restricts exile play/cast permission to cards exiled by a source object with this card name
    /// (e.g. "You may play cards exiled with Tibalt, Cosmic Impostor").
    pub exiled_with_source_named: Option<String>,
    /// Triggered abilities granted to permanents played or cast via this permission
    /// (e.g. Serra Paragon: "If you do, it gains 'When this permanent is put into a graveyard
    /// from the battlefield, exile it and you gain 2 life.'").
    pub granted_triggers: Vec<crate::program::TriggeredAbility>,
}

impl ZoneCastPermissionSpec {
    /// Whether every modifier/rider on this spec is enforced by the `OutsideTheGame` cast/play
    /// path (`casting.rs` and `library_access.rs`). Fail-closed for any unsupported modifier.
    #[must_use]
    pub fn supports_outside_the_game_modifiers(&self) -> bool {
        !self.without_paying_mana_cost
            && !self.pay_life_equal_to_mv
            && !self.spend_mana_as_any_color
            && !self.linked_to_source
            && !self.exiled_this_turn
            && self.additional_cost.is_none()
            && self.max_mv.is_none()
            && !self.enters_tapped
            && self.entry_counter.is_none()
            && !self.grant_haste_eot
            && !self.put_into_gy_this_turn_non_bf
            && !self.milled_this_turn
            && !self.from_library_this_turn
            && !self.snow_mana_as_any_color
            && self.on_cast_trigger.is_none()
            && matches!(self.alt_cost, CastPermissionAltCost::None)
            && self.enters_with_counter.is_none()
            && !self.exile_on_gy
            && !self.exile_on_leave_battlefield
            && !self.any_type
            && !self.bound_zone_owner
            && !self.any_zone_owner
            && !self.plot_from_zone
            && !self.grant_plot_equal_to_mana_cost
            && !self.per_permanent_type_each_turn
            && self.exiled_with_source_named.is_none()
            && self.granted_triggers.is_empty()
    }
}

/// Which damage recipients a generalized [`StaticDamageRule::ModifyDamage`] matches.
// Kept inline so `StaticDamageRecipient` remains `Copy` alongside zero-allocation `ObjectFilter`.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticDamageRecipient {
    Any,
    Opponents,
    /// Any player other than the controller (includes teammates in team formats).
    OtherPlayers,
    OpponentOrOpponentPermanent,
    Controller,
    ControllerOrControlledPermanent,
    ControllerOrControlledCreatures,
    ControlledCreatures,
    Creatures,
    OpponentCreatures,
    Players,
    SelfObject,
    AttachedHost,
    /// Single targeted permanent captured when this temporary rule was created.
    TargetObject,
    /// Single targeted permanent or player captured when this temporary rule was created.
    TargetAny,
    /// Permanent or player bound to a multi-target / prompt `BindingId` captured at creation.
    BoundTarget(crate::toolbox::BindingId),
    MatchingPermanent(crate::program::ObjectFilter),
    /// Matches either a permanent matching `permanent` or a player matching `players`.
    MatchingPermanentOrPlayer {
        permanent: crate::program::ObjectFilter,
        players: crate::program::PlayerRelation,
    },
    /// Matches the player chosen as the source entered the battlefield or a permanent they control (Sawhorn Nemesis).
    ChosenPlayerOrPermanent,
    /// Matches the bound/related player or a permanent they control (Lightning, Army of One).
    TargetPlayerOrPermanent,
    /// Matches the other chosen player in a two-player entry choice or a permanent they control (Bitter Feud).
    OtherChosenPlayerOrPermanent,
    /// Matches either the source permanent itself or a player matching `PlayerRelation` (e.g. Collector Protector).
    PlayerOrSelf(crate::program::PlayerRelation),
    /// Matches any player who didn't win the most recent Magic subgame (`The Countdown Is at One`).
    SubgameNonWinners,
}

impl StaticDamageRecipient {
    /// Whether this recipient filter references `role` via an embedded `ObjectFilter`.
    #[must_use]
    pub fn references_resolving_player(&self, role: crate::program::ResolvingPlayer) -> bool {
        match self {
            Self::MatchingPermanent(filter)
            | Self::MatchingPermanentOrPlayer {
                permanent: filter, ..
            } => filter.has_resolving_player_role(role),
            Self::Any
            | Self::Opponents
            | Self::OtherPlayers
            | Self::OpponentOrOpponentPermanent
            | Self::Controller
            | Self::ControllerOrControlledPermanent
            | Self::ControllerOrControlledCreatures
            | Self::ControlledCreatures
            | Self::Creatures
            | Self::OpponentCreatures
            | Self::Players
            | Self::SelfObject
            | Self::AttachedHost
            | Self::TargetObject
            | Self::TargetAny
            | Self::BoundTarget(_)
            | Self::ChosenPlayerOrPermanent
            | Self::TargetPlayerOrPermanent
            | Self::OtherChosenPlayerOrPermanent
            | Self::PlayerOrSelf(_)
            | Self::SubgameNonWinners => false,
        }
    }
}

/// Whether a generalized [`StaticDamageRule::ModifyDamage`] matches combat, noncombat, or any damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticDamageKind {
    Any,
    CombatOnly,
    NoncombatOnly,
    /// Matches damage dealt to a permanent by a different permanent that shares at least one color
    /// with it (e.g. Well-Laid Plans).
    OtherPermanentSharingColor,
}

/// Amount of damage prevented by [`StaticDamageOp::PreventAndFollowup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamagePreventMode {
    All,
    UpTo(u8),
    Half {
        round_up: bool,
    },
    UpToSourceCounters(crate::effects::CounterKind),
    /// Prevent zero damage while passing the full damage amount to `followup` (e.g. Eye for an Eye).
    NoneReflect,
}

/// Immediate followup applied after damage is prevented by [`StaticDamageOp::PreventAndFollowup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DamagePreventFollowup {
    PutCountersOnRecipient {
        kind: crate::effects::CounterKind,
        per_prevented: bool,
        /// CR 615.12: When true ("that many"), scales by attempted damage even if unpreventable;
        /// when false ("for each damage prevented this way"), scales strictly by actual prevented.
        use_attempted: bool,
    },
    RemoveCountersFromSource {
        kind: crate::effects::CounterKind,
        per_prevented: bool,
        /// CR 615.12: When true ("that many"), scales by attempted damage even if unpreventable;
        /// when false ("for each damage prevented this way"), scales strictly by actual prevented.
        use_attempted: bool,
    },
    InlineBody(Box<crate::program::ExecutableBody>),
    /// Deal damage equal to the prevented amount to the source permanent's controller.
    DealPreventedToSourceController,
}

impl DamagePreventFollowup {
    /// CR 615.12: Whether this prevention followup still executes when damage can't be prevented.
    #[must_use]
    pub fn applies_when_unpreventable(&self) -> bool {
        matches!(
            self,
            Self::InlineBody(_)
                | Self::PutCountersOnRecipient {
                    per_prevented: false,
                    ..
                }
                | Self::PutCountersOnRecipient {
                    use_attempted: true,
                    ..
                }
                | Self::RemoveCountersFromSource {
                    per_prevented: false,
                    ..
                }
                | Self::RemoveCountersFromSource {
                    use_attempted: true,
                    ..
                }
        )
    }
}

/// Replacement operation applied by [`StaticDamageRule::ModifyDamage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticDamageOp {
    Add(u8),
    /// Dynamic additive damage modifier evaluated from world state (CR 614.1, e.g. Fated Firepower).
    AddExpr(Box<crate::program::ValueExpr>),
    /// Add the result of a fresh N-sided die roll (`1..=sides`) to the damage amount
    /// (CR 614.1 / Un-set, e.g. `Goblin Bowling Team`).
    AddDieRoll {
        sides: std::num::NonZeroU8,
    },
    Subtract(u8),
    CapAt(u8),
    /// Replace any positive damage amount with a fixed amount (CR 614.1a, e.g. Equal Treatment).
    SetTo(u8),
    /// Dynamic damage floor evaluated from world state: if positive damage is less than the floor,
    /// replace it with the floor (CR 614.1a, e.g. Ojer Axonil).
    FloorToExpr(Box<crate::program::ValueExpr>),
    Multiply(u8),
    PreventAll,
    PreventUpTo(u8),
    /// Dynamic world-evaluable damage prevention cap (e.g. Battletide Alchemist).
    PreventUpToExpr(Box<crate::program::ValueExpr>),
    /// Prevent damage according to `mode` and apply an inline followup (Vigor, Phantom, Swans, Reverse Damage).
    PreventAndFollowup {
        mode: DamagePreventMode,
        followup: DamagePreventFollowup,
    },
    /// Prevent all damage from an attempt if its remaining amount is at most `max`.
    PreventAtMost(u8),
    /// Prevent all but the specified amount of damage from an attempt (CR 615.1, e.g. Temple Altisaur, Forcefield).
    PreventAllBut(u8),
    /// Prevent half of an attempt's remaining damage (rounded up when `round_up` is true).
    PreventHalf {
        round_up: bool,
    },
    ReplaceWithMinusOneCounters,
    /// Non-prevention damage replacement (CR 614.1a / 120.3): before marking new positive damage
    /// on a creature, heal (remove) all previously marked damage on it (e.g. Wolverine, Fierce Fighter).
    HealPreviousDamage,
    /// Non-prevention damage replacement (CR 614.1 / 615.1): replaces the damage event with an inline body
    /// (bypassing "damage can't be prevented").
    ReplaceWithBody(Box<crate::program::ExecutableBody>),
    /// Replacement effect capping damage dealt to a planeswalker so at least one loyalty counter remains
    /// (CR 614.1, e.g. Deification).
    LeaveOneLoyalty,
}

/// Destination recipient for generalized damage redirection (CR 614.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageRedirectTarget {
    AbilitySource,
    /// Owner of the source permanent or ability.
    AbilitySourceOwner,
    AttachedHost,
    Controller,
    TargetObject,
    /// Single targeted permanent or player captured when this temporary rule was created.
    TargetAny,
    /// Second targeted permanent or player in a multi-target spell or ability.
    SecondTargetObject,
    /// Permanent or player bound to a multi-target / prompt `BindingId` captured at creation.
    BoundTarget(crate::toolbox::BindingId),
    DamageSourceController,
}

/// Static damage prevention, doubling, replacement, or lethality rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticDamageRule {
    /// Prevent noncombat damage to controller and other controlled permanents.
    PreventNoncombat,
    /// Prevent all combat damage dealt by or to source.
    PreventSourceCombat,
    /// Prevent all combat damage that would be dealt to source (incoming only).
    PreventIncomingCombatToSource,
    /// Prevent combat damage to attacking artifact creatures controlled by source's controller.
    PreventCombatToAttackingArtifacts,
    /// Prevent damage dealt by (and if `combat_only`, dealt to) enchanted creature.
    PreventEnchantedCreature { combat_only: bool },
    /// Prevent combat damage to source and exile that many cards from controller's library.
    PreventIncomingCombatAndExile,
    /// Prevent incoming damage to source by removing one +1/+1 counter (Phantom cycle).
    PreventIncomingRemovePlusOne,
    /// Prevent incoming damage to source only while it has at least one +1/+1 counter, removing one (Oathsworn Knight).
    PreventIncomingRemovePlusOneIfCounter,
    /// Prevent incoming damage to source by removing that many +1/+1 counters.
    PreventIncomingRemoveNPlusOne,
    /// Redirect damage that would be dealt to controller (and optionally other controlled permanents) to source.
    RedirectPlayerDamageToSource { include_other_permanents: bool },
    /// Redirect damage that would be dealt to controller to the permanent this Aura/Equipment is attached to.
    RedirectPlayerDamageToEnchanted,
    /// Damage that would reduce controller's life total below `floor` reduces it to `floor` instead.
    MinimumLifeTotal { floor: u8, require_creature: bool },
    /// Prevent half of incoming damage rounded up.
    PreventHalfIncoming,
    /// Double damage dealt to opponents.
    DoubleToOpponents,
    /// Double combat damage dealt by equipped creature.
    DoubleEquippedCombat,
    /// Double damage dealt to enchanted player.
    DoubleToEnchantedPlayer,
    /// Replace combat damage dealt by controlled `CreatureTypeId` to a player with mill.
    ReplaceSubtypeCombatWithMill(CreatureTypeId),
    /// Positive marked damage is lethal against power instead of toughness for controlled creatures.
    LethalUsesPower,
    /// Damage can't be prevented while this permanent is on the battlefield.
    DamageCannotBePrevented,
    /// Combat damage (all, or dealt by controlled creatures) can't be prevented.
    CombatDamageCannotBePrevented { controlled_creatures_only: bool },
    /// Generalized static damage replacement or modification rule (CR 614.1, 616.1).
    ModifyDamage {
        source: Option<crate::program::ObjectFilter>,
        source_controller: crate::program::PlayerRelation,
        recipient: StaticDamageRecipient,
        kind: StaticDamageKind,
        op: StaticDamageOp,
    },
    /// Generalized static damage modification gated by a rule-local world condition (works in TemporaryStatic & emblems).
    ConditionalModifyDamage {
        condition: Box<crate::toolbox::ConditionExpr>,
        source: Option<crate::program::ObjectFilter>,
        source_controller: crate::program::PlayerRelation,
        recipient: StaticDamageRecipient,
        kind: StaticDamageKind,
        op: StaticDamageOp,
    },
    /// Generalized static damage redirection rule (CR 614.9).
    RedirectDamage {
        source: Option<crate::program::ObjectFilter>,
        from: StaticDamageRecipient,
        to: DamageRedirectTarget,
        combat_only: bool,
        optional: bool,
    },
    /// Damage isn't removed from this permanent during cleanup steps (Ancient Adamantoise).
    DamageNotRemovedDuringCleanup,
    /// Lethal damage destruction requires a single source to have dealt lethal damage (Ogre Enforcer).
    LethalRequiresSingleSource,
    /// Creatures dealt damage by this source this turn can't be regenerated this turn (Bone Shaman).
    DamagedCreaturesCannotBeRegenerated,
    /// Damage this source would deal to permanents matching `filter` can't be prevented or redirected (Lava Burst).
    DamageToFilterCantBePreventedOrRedirected(Box<crate::program::ObjectFilter>),
}

impl StaticDamageOp {
    /// Whether any dynamic expression inside this damage op references `role`.
    #[must_use]
    pub fn references_resolving_player(&self, role: crate::program::ResolvingPlayer) -> bool {
        match self {
            Self::AddExpr(expr) | Self::FloorToExpr(expr) | Self::PreventUpToExpr(expr) => {
                expr.references_resolving_player(role)
            }
            _ => false,
        }
    }
}

impl StaticDamageRule {
    /// Whether any nested condition, filter, recipient, or value expression references `role`.
    #[must_use]
    pub fn references_resolving_player(&self, role: crate::program::ResolvingPlayer) -> bool {
        match self {
            Self::ModifyDamage {
                source,
                recipient,
                op,
                ..
            } => {
                source.is_some_and(|f| f.has_resolving_player_role(role))
                    || recipient.references_resolving_player(role)
                    || op.references_resolving_player(role)
            }
            Self::ConditionalModifyDamage {
                condition,
                source,
                recipient,
                op,
                ..
            } => {
                condition.references_resolving_player(role)
                    || source.is_some_and(|f| f.has_resolving_player_role(role))
                    || recipient.references_resolving_player(role)
                    || op.references_resolving_player(role)
            }
            Self::RedirectDamage { source, from, .. } => {
                source.is_some_and(|f| f.has_resolving_player_role(role))
                    || from.references_resolving_player(role)
            }
            Self::DamageToFilterCantBePreventedOrRedirected(filter) => {
                filter.has_resolving_player_role(role)
            }
            _ => false,
        }
    }
}

/// Event kind intercepted by [`StaticContinuousAbility::EventReplacement`] (CR 614.1).
// Kept inline so `ReplaceableEvent` remains `Copy` alongside zero-allocation `ObjectFilter`.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceableEvent {
    Draw {
        player: crate::program::AffectedPlayers,
    },
    LifeGain {
        player: crate::program::AffectedPlayers,
    },
    LifeLoss {
        player: crate::program::AffectedPlayers,
    },
    Mill {
        player: crate::program::AffectedPlayers,
    },
    Explore {
        filter: crate::program::ObjectFilter,
    },
    /// Permanent matching `filter` would assemble a Contraption (CR 701.39 / Steamflogger Boss).
    AssembleContraption {
        filter: crate::program::ObjectFilter,
    },
    Scry {
        player: crate::program::AffectedPlayers,
    },
    Surveil {
        player: crate::program::AffectedPlayers,
    },
    ExtraTurn {
        player: crate::program::AffectedPlayers,
    },
    /// Player would lose the game (CR 104.3 / 614.1, e.g. Exquisite Archangel, Stunning Reversal).
    LoseGame {
        player: crate::program::AffectedPlayers,
    },
    /// Filtered draw replacement (e.g. except first in draw step, only first each turn, opponent's turn).
    DrawFiltered {
        player: crate::program::AffectedPlayers,
        except_first_in_draw_step: bool,
        only_first_each_turn: bool,
        only_on_opponent_turn: bool,
    },
    /// Token creation replacement optionally filtered by token characteristics.
    CreateTokens {
        player: crate::program::AffectedPlayers,
        filter: Option<crate::program::ObjectFilter>,
    },
    /// Counter placement replacement on matching permanents and/or players.
    PutCounters {
        selector: Option<crate::program::ObjectFilter>,
        players: Option<crate::program::AffectedPlayers>,
        kind: Option<crate::effects::CounterKind>,
        modular_only: bool,
    },
    /// Card discard replacement for matching players.
    Discard {
        player: crate::program::AffectedPlayers,
    },
    /// Permanent untap replacement for permanents matching `filter`.
    /// When `during_controllers_untap_step` is true, applies only during the permanent's
    /// controller's untap step (CR 502.3 / 614.1a, e.g. Freyalise's Winds).
    Untap {
        filter: crate::program::ObjectFilter,
        during_controllers_untap_step: bool,
    },
    /// Permanent destruction replacement for permanents matching `filter` (CR 701.7 / 614.1).
    Destroy {
        filter: crate::program::ObjectFilter,
    },
    /// Replacement for a permanent matching `filter` leaving the battlefield to any other zone (CR 614.1).
    LeavesBattlefield {
        filter: crate::program::ObjectFilter,
    },
    /// Proliferate replacement for matching players (CR 701.27 / 614.1).
    Proliferate {
        player: crate::program::AffectedPlayers,
    },
    /// Step-beginning replacement for matching players (CR 614.1, e.g. Fasting).
    BeginStep {
        player: crate::program::AffectedPlayers,
        step: crate::turn::Step,
    },
    /// Die-roll replacement for matching players (CR 706.6 / 901.9, e.g. Wyll, Barbarian Class, Pixie Guide, Ichor Elixir, Vedalken Squirrel-Whacker).
    RollDice {
        player: crate::program::AffectedPlayers,
        planar: bool,
        /// Optional required die side count (e.g. `Some(6)` for six-sided dice only; `None` matches any die).
        sides: Option<u8>,
    },
    /// Coin-flip replacement for matching players (CR 705.1 / 614.1a, e.g. Krark's Thumb, Edgar, King of Figaro).
    FlipCoin {
        player: crate::program::AffectedPlayers,
    },
    /// Battlefield-entry replacement for permanents matching `filter` (CR 614.1c, e.g. Gather Specimens, Mystic Reflection).
    EnterBattlefield {
        filter: crate::program::ObjectFilter,
        opponents_only: bool,
    },
    /// Destruction replacement for a permanent matching `filter` (or the captured target when `target_only`, e.g. Pyramids).
    DestroyPermanent {
        target_only: bool,
        filter: crate::program::ObjectFilter,
    },
    /// Spell-countering replacement when a spell or ability controlled by `source_controller` would counter a spell (CR 614.1a / 701.5, e.g. Guile).
    CounterSpell {
        source_controller: crate::program::AffectedPlayers,
    },
    /// Spell-copying replacement when a player matching `player` would copy a spell one or more times (CR 614.1 / 707.10, e.g. Twinning Staff).
    CopySpell {
        player: crate::program::AffectedPlayers,
    },
    /// Connive replacement when a permanent matching `filter` would connive (CR 614.1a / 701.47, e.g. Leader, Super-Genius).
    Connive {
        filter: crate::program::ObjectFilter,
    },
    /// Learn replacement for matching players (CR 701.46 / 614.1a, e.g. Retriever Phoenix).
    Learn {
        player: crate::program::AffectedPlayers,
    },
    /// Life-total-reduced-to-0-or-less replacement for matching players (CR 614.1a / 119.8, e.g. Enduring Angel).
    LifeToZeroOrLess {
        player: crate::program::AffectedPlayers,
    },
    /// Turn-beginning replacement for matching players (CR 614.1a / 614.10, e.g. Time Vault).
    BeginTurn {
        player: crate::program::AffectedPlayers,
    },
    /// Life-payment replacement for matching players (CR 119.4 / 614.1a, e.g. Ashiok, Wicked Manipulator).
    PayLife {
        player: crate::program::AffectedPlayers,
    },
    /// Library search replacement for matching players (CR 701.19 / 614.1a, e.g. Aven Mindcensor).
    SearchLibrary {
        player: crate::program::AffectedPlayers,
    },
    /// Villainous choice replacement for matching players (CR 701.55 / 614.1a, e.g. The Valeyard).
    VillainousChoice {
        player: crate::program::AffectedPlayers,
    },
    /// Zone-change observation/replacement for cards moving to `to` matching `filter`
    /// (CR 614.1a, e.g. Bell Borca, Spectral Sergeant).
    ZoneChange {
        to: crate::program::PublicZoneDestination,
        filter: crate::program::ObjectFilter,
    },
    /// Cycling draw replacement when a cycling ability of a card matching `filter` would cause
    /// a player matching `player` to draw a card (CR 614.1a / 702.29, e.g. Unpredictable Cyclone).
    CyclingDraw {
        player: crate::program::AffectedPlayers,
        filter: crate::program::ObjectFilter,
    },
    /// Planeswalk replacement for matching players (CR 901.9 / 614.1a, e.g. Susan Foreman).
    Planeswalk {
        player: crate::program::AffectedPlayers,
    },
    /// Replacement when a card would be put into a matching player's hand (`The Grand Calcutron`).
    EnterHand {
        player: crate::program::AffectedPlayers,
    },
}

impl ReplaceableEvent {
    /// Exhaustively report whether this replaceable event references `role` in any player selector
    /// or `ObjectFilter`.
    #[must_use]
    pub fn references_resolving_player(&self, role: crate::program::ResolvingPlayer) -> bool {
        let ap_uses = |ap: crate::program::AffectedPlayers| {
            matches!(
                ap,
                crate::program::AffectedPlayers::One(r)
                    | crate::program::AffectedPlayers::OpponentsOf(r)
                    | crate::program::AffectedPlayers::EachPlayerExcept(r)
                    if r == role
            )
        };
        match self {
            Self::Draw { player }
            | Self::LifeGain { player }
            | Self::LifeLoss { player }
            | Self::Mill { player }
            | Self::Scry { player }
            | Self::Surveil { player }
            | Self::ExtraTurn { player }
            | Self::LoseGame { player }
            | Self::DrawFiltered { player, .. }
            | Self::Discard { player }
            | Self::Proliferate { player }
            | Self::BeginStep { player, .. }
            | Self::RollDice { player, .. }
            | Self::FlipCoin { player }
            | Self::CounterSpell {
                source_controller: player,
            }
            | Self::CopySpell { player }
            | Self::Learn { player }
            | Self::LifeToZeroOrLess { player }
            | Self::BeginTurn { player }
            | Self::PayLife { player }
            | Self::SearchLibrary { player }
            | Self::VillainousChoice { player }
            | Self::Planeswalk { player }
            | Self::EnterHand { player } => ap_uses(*player),
            Self::Explore { filter }
            | Self::AssembleContraption { filter }
            | Self::Untap { filter, .. }
            | Self::Destroy { filter }
            | Self::LeavesBattlefield { filter }
            | Self::EnterBattlefield { filter, .. }
            | Self::DestroyPermanent { filter, .. }
            | Self::Connive { filter }
            | Self::ZoneChange { filter, .. } => filter.has_resolving_player_role(role),
            Self::CreateTokens { player, filter } => {
                ap_uses(*player) || filter.is_some_and(|f| f.has_resolving_player_role(role))
            }
            Self::PutCounters {
                selector, players, ..
            } => {
                players.is_some_and(ap_uses)
                    || selector.is_some_and(|f| f.has_resolving_player_role(role))
            }
            Self::CyclingDraw { player, filter } => {
                ap_uses(*player) || filter.has_resolving_player_role(role)
            }
        }
    }
}

impl StaticContinuousAbility {
    /// Exhaustively report whether this static ability references `role` in any embedded
    /// player selector, `ObjectFilter`, `ValueExpr`, or `ConditionExpr` (used for CR 805.9
    /// active-player and CR 805.4d defending-player choices on `TemporaryRuleKind::TemporaryStatic`).
    #[must_use]
    pub fn references_resolving_player(&self, role: crate::program::ResolvingPlayer) -> bool {
        let ap_uses = |ap: crate::program::AffectedPlayers| {
            matches!(
                ap,
                crate::program::AffectedPlayers::One(r)
                    | crate::program::AffectedPlayers::OpponentsOf(r)
                    | crate::program::AffectedPlayers::EachPlayerExcept(r)
                    if r == role
            )
        };
        let cost_amount_uses = |amt: &SpellDiscount| match amt {
            SpellDiscount::Dynamic(expr) => expr.references_resolving_player(role),
            SpellDiscount::SourcePlusOneCounters
            | SpellDiscount::PerExperienceCounter(_)
            | SpellDiscount::PerTarget(_)
            | SpellDiscount::Fixed(_)
            | SpellDiscount::ControlledCreaturesWithPlusOneCounters => false,
        };
        let res_cond_uses = |c: &crate::program::ResolutionCondition| {
            c.left.references_resolving_player(role) || c.right.references_resolving_player(role)
        };
        let activated_scope_uses = |scope: &ActivatedCostScope| {
            fn go(scope: &ActivatedCostScope, role: crate::program::ResolvingPlayer) -> bool {
                match scope {
                    ActivatedCostScope::PermanentFilter(f)
                    | ActivatedCostScope::Targeting(f)
                    | ActivatedCostScope::EquipTargeting(f)
                    | ActivatedCostScope::GraveyardCardFilter(f) => {
                        f.has_resolving_player_role(role)
                    }
                    ActivatedCostScope::PermanentAndTargeting { source, target } => {
                        source.has_resolving_player_role(role)
                            || target.has_resolving_player_role(role)
                    }
                    ActivatedCostScope::CategoryOnPermanent { category, source } => {
                        go(category, role) || source.has_resolving_player_role(role)
                    }
                    _ => false,
                }
            }
            go(scope, role)
        };
        match self {
            Self::CostModifier { modifier, .. } => match modifier {
                SpellCostModifier::Discount {
                    matching, amount, ..
                }
                | SpellCostModifier::Increase {
                    matching, amount, ..
                } => matching.object.has_resolving_player_role(role) || cost_amount_uses(amount),
                SpellCostModifier::IncreaseMana { matching, .. }
                | SpellCostModifier::DiscountHalfGeneric { matching, .. } => {
                    matching.object.has_resolving_player_role(role)
                }
                SpellCostModifier::DiscountMana {
                    matching, scale, ..
                } => {
                    matching.object.has_resolving_player_role(role)
                        || scale
                            .as_deref()
                            .is_some_and(|e| e.references_resolving_player(role))
                }
                SpellCostModifier::FirstSpellRule {
                    filter,
                    scaled_mana_discount,
                    ..
                } => {
                    filter.object.has_resolving_player_role(role)
                        || scaled_mana_discount
                            .as_ref()
                            .is_some_and(|(_, e)| e.references_resolving_player(role))
                }
                SpellCostModifier::AlternativeForMatching { filter, .. }
                | SpellCostModifier::AlternativeForMatchingWithRider { filter, .. } => {
                    filter.object.has_resolving_player_role(role)
                }
                SpellCostModifier::KeywordCastCostDynamic { scale, .. } => {
                    scale.references_resolving_player(role)
                }
                SpellCostModifier::OptionalPayLifeColorDiscount { filter, .. }
                | SpellCostModifier::AdditionalExtraCost { filter, .. }
                | SpellCostModifier::OptionalVariableManaForCounters { filter, .. } => {
                    filter.has_resolving_player_role(role)
                }
                SpellCostModifier::IncreaseExceptType { .. }
                | SpellCostModifier::MinimumSpellCost(_)
                | SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { .. }
                | SpellCostModifier::ChosenTypeOneLessOfEachColor
                | SpellCostModifier::FreeSubtypeCreatureSpells(_)
                | SpellCostModifier::FreeColorlessHandSpellOnce
                | SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce
                | SpellCostModifier::NonartifactSpellsHaveImprovise
                | SpellCostModifier::HighManaValueProtected { .. }
                | SpellCostModifier::KeywordCastCost { .. } => false,
            },
            Self::CastPermission { permission, .. } => match permission {
                CastPermissionRule::Flash { matching, .. }
                | CastPermissionRule::GrantSpellKeyword { matching, .. }
                | CastPermissionRule::GrantSpellCascade { matching, .. } => {
                    matching.object.has_resolving_player_role(role)
                }
                CastPermissionRule::GrantSpellAbility {
                    matching, grant, ..
                } => {
                    matching.object.has_resolving_player_role(role)
                        || matches!(
                            grant.as_ref(),
                            GrantedSpellKeyword::Affinity(filter)
                                if filter.has_resolving_player_role(role)
                        )
                }
                CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(sf)
                | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(sf) => {
                    sf.object.has_resolving_player_role(role)
                }
                CastPermissionRule::PlayLibraryTopMatching { filter, .. }
                | CastPermissionRule::SuspendFromHandAtManaValue { filter }
                | CastPermissionRule::TapFilterForMana { filter, .. }
                | CastPermissionRule::GraveyardMatching { filter, .. }
                | CastPermissionRule::ExileMatching { filter, .. }
                | CastPermissionRule::PlayLibraryTopFiltered { filter, .. }
                | CastPermissionRule::GraveyardMatchingOwnTurn { filter, .. }
                | CastPermissionRule::ExileMatchingExt { filter, .. }
                | CastPermissionRule::CastAsThoughNamedCard { filter, .. } => {
                    filter.has_resolving_player_role(role)
                }
                CastPermissionRule::ZoneCastExt(spec) => {
                    spec.filter.has_resolving_player_role(role)
                        || spec
                            .max_mv
                            .as_deref()
                            .is_some_and(|e| e.references_resolving_player(role))
                }
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition } => {
                    res_cond_uses(condition)
                }
                CastPermissionRule::SeeLibraryTop { .. }
                | CastPermissionRule::AllPlayersRevealLibraryTop
                | CastPermissionRule::PlayWithTopOnForeheadRevealedToOthers
                | CastPermissionRule::RevealHands { .. }
                | CastPermissionRule::PlayLibraryTop(_)
                | CastPermissionRule::GraveyardCreatureCast
                | CastPermissionRule::GraveyardLandPlay
                | CastPermissionRule::GraveyardSubtypeEncore(_)
                | CastPermissionRule::SubtypeSpellsHaveReplicate(_)
                | CastPermissionRule::ColorlessHandSpellsHaveCascade { .. }
                | CastPermissionRule::AdditionalLandPlays(_)
                | CastPermissionRule::AllPlayersAdditionalLandPlays(_)
                | CastPermissionRule::PlayersWithNamedChoiceAdditionalLandPlays { .. }
                | CastPermissionRule::UnlimitedLandPlays { .. }
                | CastPermissionRule::ControllerSpellsCannotBeCountered(_)
                | CastPermissionRule::AllSpellsAndAbilitiesCannotBeCountered
                | CastPermissionRule::LookAtSourceExiledCards
                | CastPermissionRule::LookAtFaceDown { .. }
                | CastPermissionRule::LoyaltyAsInstant { .. }
                | CastPermissionRule::OwnerMayCastFromOpponentHand => false,
            },
            Self::DamageRule { rule, .. } => rule.references_resolving_player(role),
            Self::DrawRule { rule, .. } => match rule {
                StaticDrawRule::MaxHandSizeExpr { player, value } => {
                    ap_uses(*player) || value.references_resolving_player(role)
                }
                StaticDrawRule::RevealFirstCardDrawn { filter, .. } => {
                    filter.has_resolving_player_role(role)
                }
                StaticDrawRule::ExileDrawn { player, .. }
                | StaticDrawRule::DrawFromExiledPile { player }
                | StaticDrawRule::RevealOptionalOpponentPayLife { player, .. }
                | StaticDrawRule::OptionalSkipDraw { player } => ap_uses(*player),
                _ => false,
            },
            Self::UntapRule { rule, .. } => match rule {
                StaticUntapRule::UntapCap { filter, .. } => filter.has_resolving_player_role(role),
                _ => false,
            },
            Self::Restriction { rule, .. } => match rule {
                StaticRestriction::OthersEnterTappedAndAttacking { condition, .. } => condition
                    .as_deref()
                    .is_some_and(|c| c.references_resolving_player(role)),
                StaticRestriction::PreventMatchingActivations {
                    player_condition, ..
                }
                | StaticRestriction::PreventMatchingNonManaActivations {
                    player_condition, ..
                } => player_condition.as_deref().is_some_and(res_cond_uses),
                StaticRestriction::ProhibitCasting {
                    filter,
                    player_condition,
                    ..
                } => {
                    filter.object.has_resolving_player_role(role)
                        || player_condition.as_deref().is_some_and(res_cond_uses)
                }
                StaticRestriction::CantPlayLands {
                    player_condition,
                    filter,
                    ..
                } => {
                    player_condition.as_deref().is_some_and(res_cond_uses)
                        || filter
                            .as_deref()
                            .is_some_and(|f| f.has_resolving_player_role(role))
                }
                StaticRestriction::CantBeTargetedByExtended {
                    source_filter,
                    abilities_from_filter,
                    ..
                } => {
                    source_filter
                        .as_deref()
                        .is_some_and(|f| f.has_resolving_player_role(role))
                        || abilities_from_filter
                            .as_deref()
                            .is_some_and(|f| f.has_resolving_player_role(role))
                }
                _ => false,
            },
            Self::Modifier { rule, .. } => {
                let sel_uses = |sel: &PermanentSelector| {
                    sel.source_condition
                        .as_ref()
                        .is_some_and(|c| c.references_resolving_player(role))
                };
                match rule {
                    StaticModifierRule::OthersEnterWithCountersExpr {
                        selector, amount, ..
                    } => sel_uses(selector) || amount.references_resolving_player(role),
                    StaticModifierRule::OthersEnterWithCounters { selector, .. }
                    | StaticModifierRule::OthersEnterWithCopyOfEachCounterKindOnSelf { selector }
                    | StaticModifierRule::ModifyCounters { selector, .. }
                    | StaticModifierRule::IgnoreLegendForSelector(selector)
                    | StaticModifierRule::CrewAndSaddlePowerBonus { selector, .. }
                    | StaticModifierRule::OtherPermanentsEntryTap { selector, .. }
                    | StaticModifierRule::ObjectsAreTokens(selector)
                    | StaticModifierRule::HasAllCardNames(selector)
                    | StaticModifierRule::HasTextBoxOfExiledWithSelf(selector)
                    | StaticModifierRule::GraveyardCreaturesCanAttackAndBlock(selector)
                    | StaticModifierRule::TopOfLibraryAlsoOnBattlefield(selector)
                    | StaticModifierRule::CanAttackDuringOpponentsTurns(selector)
                    | StaticModifierRule::CountsAsMultipleObjects { selector, .. }
                    | StaticModifierRule::ObjectsAreMonoAndContinuous(selector)
                    | StaticModifierRule::MakeAllChoicesFor(selector)
                    | StaticModifierRule::TargetsChosenRandomly(selector)
                    | StaticModifierRule::ToughnessBecomesLoyalty(selector)
                    | StaticModifierRule::ShareAttachmentsWith(selector)
                    | StaticModifierRule::ShareCountersAndStickersWith(selector) => {
                        sel_uses(selector)
                    }
                    StaticModifierRule::TwiceLoyaltyPerTurn {
                        boast_selector: selector,
                        ..
                    }
                    | StaticModifierRule::StateBasedActionsDontApply { selector, .. } => {
                        selector.as_deref().is_some_and(sel_uses)
                    }
                    StaticModifierRule::CanBlockOrBeBlockedOnlyBy {
                        selector, filter, ..
                    } => sel_uses(selector) || filter.has_resolving_player_role(role),
                    StaticModifierRule::ConditionalModifyLifeGain { condition, .. } => {
                        res_cond_uses(condition)
                    }
                    StaticModifierRule::HalveTokens { filter, .. } => filter
                        .as_deref()
                        .is_some_and(|f| f.has_resolving_player_role(role)),
                    StaticModifierRule::AssignAttackerCombatDamage { filter, .. }
                    | StaticModifierRule::AsFilterEntersBecome { filter, .. }
                    | StaticModifierRule::ModifyTokensFiltered { filter, .. }
                    | StaticModifierRule::BonusTokenFiltered { filter, .. }
                    | StaticModifierRule::AttachmentRestriction(filter)
                    | StaticModifierRule::TapToRerollDie(filter)
                    | StaticModifierRule::TapToModifyDieRoll { filter, .. } => {
                        filter.has_resolving_player_role(role)
                    }
                    StaticModifierRule::StealCreatedTokens { token_filter, .. } => token_filter
                        .as_deref()
                        .is_some_and(|f| f.has_resolving_player_role(role)),
                    StaticModifierRule::ActivatedAbilityCost { scope, scale, .. } => {
                        activated_scope_uses(scope)
                            || scale
                                .as_deref()
                                .is_some_and(|e| e.references_resolving_player(role))
                    }
                    StaticModifierRule::SpendManaAsAnyColor {
                        filter,
                        ability_source,
                        ..
                    } => {
                        filter
                            .as_deref()
                            .is_some_and(|sf| sf.object.has_resolving_player_role(role))
                            || ability_source
                                .as_deref()
                                .is_some_and(|f| f.has_resolving_player_role(role))
                    }
                    StaticModifierRule::AdditionalTrigger(trigger) => {
                        fn event_uses(
                            ev: &TriggerMultiplierEvent,
                            role: crate::program::ResolvingPlayer,
                        ) -> bool {
                            match ev {
                                TriggerMultiplierEvent::Enters(f)
                                | TriggerMultiplierEvent::Dies(f)
                                | TriggerMultiplierEvent::LeavesBattlefield(f)
                                | TriggerMultiplierEvent::Attacks(f)
                                | TriggerMultiplierEvent::TurnedFaceUp(f)
                                | TriggerMultiplierEvent::DealtDamage(f) => {
                                    f.has_resolving_player_role(role)
                                }
                                TriggerMultiplierEvent::SpellCastOrCopy(sf) => {
                                    sf.object.has_resolving_player_role(role)
                                }
                                TriggerMultiplierEvent::DealsDamage {
                                    source_controller, ..
                                } => source_controller.has_resolving_player_role(role),
                                TriggerMultiplierEvent::AnyOf(items) => {
                                    items.iter().any(|item| event_uses(item, role))
                                }
                                TriggerMultiplierEvent::Any
                                | TriggerMultiplierEvent::DungeonRoom
                                | TriggerMultiplierEvent::PlayerDraw
                                | TriggerMultiplierEvent::PlayerGainsLife(_) => false,
                            }
                        }
                        event_uses(&trigger.event, role)
                    }
                    StaticModifierRule::DoubleCreatedTokens
                    | StaticModifierRule::DoublePlacedCounters
                    | StaticModifierRule::DoubleActorPlacedCounters
                    | StaticModifierRule::DevotionBonus(_)
                    | StaticModifierRule::NotLegendaryIfToken
                    | StaticModifierRule::DamageAsThoughWither
                    | StaticModifierRule::AttackingPlayerChoosesBlockers
                    | StaticModifierRule::DiscardFromHandAnyTimeAsInstant
                    | StaticModifierRule::PayLifeInsteadOfManaSymbol { .. }
                    | StaticModifierRule::DamageToControllerAsInfect
                    | StaticModifierRule::UnspentManaLossCausesLifeLoss
                    | StaticModifierRule::ActivateExhaustAsThoughNotActivated
                    | StaticModifierRule::GainLifeFromRadiation
                    | StaticModifierRule::AdditionalSelfPlusOneCounter
                    | StaticModifierRule::OtherCreaturesEnterWithSourceCounters
                    | StaticModifierRule::ModifyTokens { .. }
                    | StaticModifierRule::ModifyTokenSubtype { .. }
                    | StaticModifierRule::BonusTokenOnCreate { .. }
                    | StaticModifierRule::HalveOpponentCounters
                    | StaticModifierRule::AllPlayersAddMana
                    | StaticModifierRule::IgnoreSorceryActivationRestriction { .. }
                    | StaticModifierRule::ExileSelfIfWouldLeaveBattlefield
                    | StaticModifierRule::PlayerIsSubtype { .. }
                    | StaticModifierRule::ModifyLifeGain { .. }
                    | StaticModifierRule::MaximumLifeTotal { .. }
                    | StaticModifierRule::BecomesDayIfNeither
                    | StaticModifierRule::ExtraEntryLoyalty
                    | StaticModifierRule::AdditionalCreatureDeathTrigger
                    | StaticModifierRule::EnterControlledCreaturesAsEnchantedCopy
                    | StaticModifierRule::EnterControlledCreaturesAsSourceCopy
                    | StaticModifierRule::IgnoreLegendRule
                    | StaticModifierRule::RetainMana { .. }
                    | StaticModifierRule::ConvertUnspentMana(_)
                    | StaticModifierRule::ModifyMaxHandSize { .. }
                    | StaticModifierRule::ThresholdDesignation(_)
                    | StaticModifierRule::AdditionalBlockWhileMonarch
                    | StaticModifierRule::PlanarDieBlankIsChaos
                    | StaticModifierRule::PlanarDiePlaneswalkIsChaos
                    | StaticModifierRule::UntilEndOfTurnEffectsDontEnd
                    | StaticModifierRule::StackIsFifo
                    | StaticModifierRule::ReverseTurnPhases
                    | StaticModifierRule::ReverseTurnOrder
                    | StaticModifierRule::TokensBecomeCards { .. }
                    | StaticModifierRule::ModifyDieRollResult { .. }
                    | StaticModifierRule::DoubleDoublingEffects
                    | StaticModifierRule::YouAreStartingPlayer
                    | StaticModifierRule::ChooseAnyNumberOfModes { .. }
                    | StaticModifierRule::MayChooseSelfWhileSearchingLibrary
                    | StaticModifierRule::ChecklistNodes { .. }
                    | StaticModifierRule::CombatDamageUsesTheStack
                    | StaticModifierRule::SequentialPhases
                    | StaticModifierRule::PartyIsAlwaysFull
                    | StaticModifierRule::AllGraveyardsAreAlsoYours
                    | StaticModifierRule::TopOfLibraryIsFoodToken
                    | StaticModifierRule::CountersAreAlsoPredefinedTokens { .. }
                    | StaticModifierRule::YouChooseAllTargets
                    | StaticModifierRule::SwapCoinFlipWithD20
                    | StaticModifierRule::SwapD20WithCoinFlip
                    | StaticModifierRule::UninstallDieResultToReplaceRoll
                    | StaticModifierRule::CastFromGraveyardLifeLossManaOnly
                    | StaticModifierRule::AdditionalCardPlay { .. }
                    | StaticModifierRule::DayNightMarkerRule
                    | StaticModifierRule::ChecklistCardTypes(_)
                    | StaticModifierRule::ChecklistObjective { .. }
                    | StaticModifierRule::GrantAdventureToHandCards { .. }
                    | StaticModifierRule::RansomCost { .. }
                    | StaticModifierRule::MayChooseNotToUntapWithEffect { .. }
                    | StaticModifierRule::MayEnterStuckTo { .. }
                    | StaticModifierRule::MayActivateAbilitiesFromHand { .. }
                    | StaticModifierRule::CantCastSource { .. }
                    | StaticModifierRule::ConsumesAndConfusesEnchantedCreature
                    | StaticModifierRule::ChangeAllChosenNumberInstancesInText
                    | StaticModifierRule::EntersAsCopyOfXDifferentCreatures
                    | StaticModifierRule::WhileSearchingLibraryAction { .. }
                    | StaticModifierRule::SupplementalVariantRule { .. }
                    | StaticModifierRule::TabletopHonorStaticRule { .. } => false,
                }
            }
            Self::ZoneEntryProhibition { filter, .. }
            | Self::MustTargetFilter { filter, .. }
            | Self::CostSacrificeRestriction { filter, .. } => {
                filter.has_resolving_player_role(role)
            }
            Self::FlexibleCombatDamage { target_filter, .. } => {
                target_filter.has_resolving_player_role(role)
            }
            Self::CastTargetRestriction {
                forbidden_filter, ..
            } => forbidden_filter.has_resolving_player_role(role),
            Self::AlternativePowerCost { from_filter, .. } => {
                from_filter.has_resolving_player_role(role)
            }
            Self::EventReplacement {
                event,
                condition,
                action,
                ..
            } => {
                event.references_resolving_player(role)
                    || condition
                        .as_deref()
                        .is_some_and(|c| c.references_resolving_player(role))
                    || match action {
                        StaticReplacementAction::ModifyAmount { add, .. } => {
                            add.references_resolving_player(role)
                        }
                        StaticReplacementAction::ReplaceTokensWithCopyOf { donor, .. } => {
                            donor.references_resolving_player(role)
                        }
                        StaticReplacementAction::EnterThenSacrificeExcess { filter } => {
                            filter.has_resolving_player_role(role)
                        }
                        StaticReplacementAction::RerollDieResult { reroller, .. } => {
                            ap_uses(*reroller)
                        }
                        _ => false,
                    }
            }
            Self::IgnorableStatic { inner, .. } => {
                inner.iter().any(|ab| ab.references_resolving_player(role))
            }
            Self::CombatTargetRule { rule, .. } => match rule {
                CombatTargetRule::CanBlockAdditionalExpr(expr) => {
                    expr.references_resolving_player(role)
                }
                CombatTargetRule::ControllerCantBeAttackedExceptBy { filter }
                | CombatTargetRule::CanBlockAsThoughKeyword { filter, .. } => {
                    filter.has_resolving_player_role(role)
                }
                CombatTargetRule::CannotBeAttacked
                | CombatTargetRule::MustAttackPlayer(_)
                | CombatTargetRule::ControllerCantBeAttacked
                | CombatTargetRule::CanBlockAsThoughUntapped
                | CombatTargetRule::CanAttackOpponentsAsThoughHaste
                | CombatTargetRule::CanAttackPlayersAsThoughNoDefender { .. }
                | CombatTargetRule::AssignCombatDamageAsPositivePower => false,
            },
            Self::Battlefield { .. }
            | Self::CharacteristicDefining { .. }
            | Self::CommandZoneActive { .. }
            | Self::PregameRule { .. }
            | Self::SupplementalRule { .. }
            | Self::Companion { .. }
            | Self::CommanderDeckRule { .. }
            | Self::DeckMaxCopies { .. }
            | Self::GraveyardCountAsNamed { .. }
            | Self::ManaReplacement { .. }
            | Self::PlayerKeywordGrant { .. }
            | Self::ControlChangeProhibition { .. }
            | Self::IgnoreOpponentsPlayerHexproof { .. }
            | Self::ManaSpendConversion { .. }
            | Self::AsBecomesAttachedChoice { .. }
            | Self::AdditionalVotes { .. }
            | Self::OpponentEffectProhibition { .. }
            | Self::CountersRemainOnZoneChange { .. }
            | Self::PayLifeAsManaAbility { .. }
            | Self::AsYouCascade { .. }
            | Self::DynamicCardCopy { .. } => false,
        }
    }
}

/// How a [`ManaProductionReplacement`] transforms produced mana (CR 614.1, 106.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaReplacementEffect {
    /// Multiply each mana produced by `factor` (e.g. Nyxbloom Ancient = 3, Mana Reflection = 2).
    Multiply(u8),
    /// Replace produced mana type (and optionally total amount) with `mana_type`.
    /// When `colored_only` is true, colorless mana is left unchanged (e.g. False Dawn).
    OverrideType {
        mana_type: crate::mana::ManaType,
        override_amount: bool,
        colored_only: bool,
    },
    /// Replace produced mana with mana of a color of the producing player's choice (Pulse of Llanowar, Harvest Mage).
    OverrideAnyColor { override_amount: bool },
    /// Map matching basic land subtypes to replacement mana types (Reality Twist, Naked Singularity).
    BasicLandMap(Vec<(crate::land::BasicLandType, crate::mana::ManaType)>),
    /// Replace colored mana produced with mana of the source's chosen color (Hall of Gemstone).
    OverrideChosenColor { colored_only: bool },
    /// Replace mana of `from` type with `to` type (Quarum Trench Gnomes).
    ReplaceSpecificType {
        from: crate::mana::ManaType,
        to: crate::mana::ManaType,
    },
}

/// Static or temporary replacement modifying mana produced by tapping permanents or abilities (CR 614.1, 106.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaProductionReplacement {
    /// Permanent tapped for mana that this rule matches, or `None` for any spell/ability mana production.
    pub source_filter: Option<PermanentSelector>,
    /// Player whose mana production is matched.
    pub player: crate::program::PlayerRelation,
    /// Minimum total mana produced required for the replacement to apply (e.g. `Some(2)` for Damping Sphere).
    pub min_mana: Option<u8>,
    /// Whether only tapping a permanent for mana triggers this replacement (true for lands/permanents tapped for mana).
    pub tap_only: bool,
    /// When true on a temporary mana replacement, applies only to the spell/ability's bound target permanent (Quarum Trench Gnomes).
    pub target_object: bool,
    /// Transformation applied to the produced mana.
    pub effect: ManaReplacementEffect,
}

/// Replacement transformation applied by [`StaticContinuousAbility::EventReplacement`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticReplacementAction {
    /// Modify the numeric count of the event: `(raw + add) * multiply`.
    ModifyAmount {
        add: Box<crate::program::ValueExpr>,
        multiply: u8,
    },
    /// Skip / prevent the event entirely (e.g. skip extra turn, prevent life loss).
    Skip,
    /// Replace the event with an executable body (optionally prompting the affected player).
    ReplaceWithBody {
        optional: bool,
        body: Box<crate::program::ExecutableBody>,
    },
    /// Replace created tokens with alternative token definitions (optionally prompting the affected player).
    ReplaceTokensWith {
        definitions: Vec<crate::token::TokenDefinition>,
        optional: bool,
    },
    /// Replace created tokens with copies of a permanent resolved by `donor`
    /// (e.g. Mirrormind Crown, Moonlit Meditation, Esix, Fractal Bloom).
    ReplaceTokensWithCopyOf {
        donor: Box<crate::toolbox::ObjectQuery>,
        optional: bool,
    },
    /// Roll one additional die and ignore the lowest result (CR 706.6, Wyll, Barbarian Class, Pixie Guide).
    RollExtraDieIgnoreLowest,
    /// Roll one additional die and ignore the highest result (Squid Fire Knight, Bamboozling Beeble).
    RollExtraDieIgnoreHighest,
    /// Roll one additional die and choose one result to ignore (CR 706.5 / 901.9, e.g. Ichor Elixir, Krark's Other Thumb).
    RollExtraDieIgnoreChosen,
    /// Instead of planeswalking directly, look at the top `look` cards of the planar deck,
    /// put `bottom` of them on the bottom and the rest on top, then planeswalk
    /// (CR 901.9 / 614.1a, e.g. Susan Foreman).
    PlaneswalkLookReorder { look: u8, bottom: u8 },
    /// After rolling one or more matching dice, optionally exchange one rolled result with
    /// this permanent's base power or base toughness (CR 706.6 / 613.4b, e.g. Vedalken Squirrel-Whacker).
    ExchangeDieResultWithSourceBaseStat,
    /// Permanent enters the battlefield under this rule's controller's control instead (Gather Specimens).
    EnterUnderRuleController,
    /// Permanent enters the battlefield, then if its controller controlled at least as many
    /// permanents matching `filter` as this rule's controller before the entry, its controller
    /// sacrifices a permanent matching `filter` (CR 614.1a, e.g. Land Equilibrium).
    EnterThenSacrificeExcess {
        filter: Box<crate::program::ObjectFilter>,
    },
    /// Instead of being destroyed, remove all damage marked on the permanent (Pyramids).
    RemoveAllMarkedDamage,
    /// After rolling a die, optionally pay `cost` to increase/decrease the result by `delta`
    /// or reroll the rolled dice when `reroll` is true (CR 706.5 / 706.6: Xenosquirrels,
    /// Night Shift of the Living Dead, Monitor Monitor).
    ModifyDieRollResult {
        cost: DieRollModifyCost,
        delta: u8,
        once_each_turn: bool,
        reroll: bool,
    },
    /// If a matching player rolls `result` on a `sides`-sided die, `reroller` may (or must)
    /// reroll that die (CR 706.5 / Unstable: Clam-I-Am).
    RerollDieResult {
        reroller: crate::program::AffectedPlayers,
        result: u8,
        sides: u8,
        optional: bool,
    },
    /// Instead of rolling a die of the matched `sides`, roll `count` dice and use the total
    /// of those results (CR 706.6 / Unstable: The Big Idea).
    RollMultipleDiceTakeTotal { count: u8 },
    /// Instead of countering the spell, exile it and let the replacement controller play that card without paying its mana cost (Guile).
    ExileAndPlayWithoutPaying,
    /// Flip two coins instead of one and ignore one of the results (CR 705.1, Krark's Thumb).
    FlipTwoCoinsIgnoreOne,
    /// Coins flipped come up heads and the flipper wins those flips (CR 705.1 / 614.1a, Edgar, King of Figaro).
    ForceCoinFlipWin { first_each_turn: bool },
    /// Cap counters placed in a single event to `max`, and prevent the affected player from
    /// getting additional counters of that kind for the rest of the turn
    /// (CR 614.1a / 122.1a, e.g. Melira, the Living Cure).
    CapPerTurn { max: u8 },
    /// Exile that many cards from the top of the affected player's library instead of paying
    /// life, provided their library has at least that many cards (CR 119.4 / 614.1a, e.g. Ashiok,
    /// Wicked Manipulator).
    ExileTopInstead,
    /// Restrict a library search to only the top `count` cards of that library
    /// (CR 701.19 / 614.1a, e.g. Aven Mindcensor).
    SearchTopN(u8),
    /// Control the affected player while they are searching their library (CR 718.5).
    ControlSearch,
    /// While the affected player is searching their library, exile each card they find instead;
    /// optionally allow the replacement's controller to play those cards for as long as they
    /// remain exiled and spend mana as though it were mana of any color to cast them
    /// (CR 701.19, 614.1a, Opposition Agent).
    ExileSearchedCards {
        play_while_exiled: bool,
        spend_as_any_color: bool,
    },
    /// Note a card's numeric stat on the rule's source permanent for the current turn as the card
    /// enters the watched zone (CR 614.1a, e.g. Bell Borca, Spectral Sergeant).
    NoteStatOnZoneChange {
        stat: crate::program::ObjectStatKind,
    },
    /// Replace life gain with losing that much life instead (CR 614.1a / 119.3, e.g. Rain of Gore).
    /// When `spell_or_ability_controller_only` is true, applies only when a spell or ability would
    /// cause its own controller to gain life (excluding combat lifelink and life gained from another
    /// player's spell or ability).
    InvertToLifeLoss {
        spell_or_ability_controller_only: bool,
    },
    /// Instead of untapping, remove all counters of `kind` from the permanent
    /// (CR 614.1a / 502.3, e.g. Freyalise's Winds).
    RemoveAllCountersInstead(crate::effects::CounterKind),
    /// Instead of untapping, put `count` counters of `kind` on the permanent
    /// (CR 614.1a / 502.3, e.g. Edge of Malacol).
    PutCountersInstead {
        kind: crate::effects::CounterKind,
        count: NonZeroU8,
    },
}

/// Optional cost paid to modify a die roll result under [`StaticReplacementAction::ModifyDieRollResult`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DieRollModifyCost {
    /// Pay `amount` life (Night Shift of the Living Dead).
    PayLife(u8),
    /// Remove `count` counters of `kind` from the source permanent (Xenosquirrels).
    RemoveCounterFromSource {
        kind: crate::effects::CounterKind,
        count: u8,
    },
    /// Pay a mana cost from the roller's mana pool (Monitor Monitor).
    PayMana(crate::mana::ManaCost),
}

/// Static draw replacement, draw limit, or hand-size rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticDrawRule {
    OpponentsAtMostOne,
    PlayersAtMostOne,
    EmptyDrawWins,
    /// Instead of drawing from an empty library, put `amount` counters of `kind` on source.
    EmptyDrawPutCounters {
        kind: crate::effects::CounterKind,
        amount: u8,
    },
    /// Modify the number of cards controller draws (Teferi's Ageless Insight, Thought Reflection, Phial of Galadriel).
    ModifyDraw {
        add: u8,
        multiply: u8,
        skip_first_draw_step: bool,
        require_empty_hand: bool,
    },
    SplitOpponentsMultipleDraw,
    ReplaceWithLandKind,
    SkipControllerDrawStep,
    /// Controller draws a card during each opponent's draw step (Teferi, Who Slows the Sunset Emblem).
    DrawDuringOpponentsDrawStep,
    /// Controller draws a card during each other player's draw step (includes teammates in non-shared-turn team formats).
    DrawDuringOtherPlayersDrawStep,
    /// Controller draws cards from the bottom of their library instead of the top (River Song).
    DrawFromBottom,
    /// Controller may draw cards from anywhere in their library (Heart of a Duelist).
    DrawFromAnywhereInLibrary,
    /// Affected player(s) reveal each card they draw (Booby Trap, Telepathy-style draw reveal).
    RevealEachCardDrawn {
        player: Option<crate::program::PlayerRelation>,
        chosen_player: bool,
    },
    PlayersCannotDraw,
    OpponentsCannotDraw,
    NoMaximumHandSize,
    AllPlayersNoMaximumHandSize,
    /// Controller's maximum hand size is reduced/set to this value (Null Profusion, Recycle).
    MaxHandSize(u8),
    /// Affected player(s)' maximum hand size is set to a dynamic expression (Cursed Rack, Midnight Oil, Winter).
    MaxHandSizeExpr {
        player: crate::program::AffectedPlayers,
        value: Box<crate::program::ValueExpr>,
    },
    /// Controller may reveal the first card they draw each turn as they draw it; if the revealed
    /// card matches `filter`, a triggered ability with `body` triggers with the revealed card
    /// bound as the triggering object (e.g. God-Eternal Kefnet, Inquisitor Eisenhorn).
    RevealFirstCardDrawn {
        filter: Box<crate::program::ObjectFilter>,
        body: Box<crate::program::ExecutableBody>,
    },
    /// Instead of drawing a card, the affected player exiles the top card of their own library
    /// (or an opponent's library when `from_opponent_library` is true), face down when `face_down`
    /// is true, linked to the source permanent (CR 614.1a / 614.11: Uba Mask, Shared Fate).
    ExileDrawn {
        player: crate::program::AffectedPlayers,
        from_opponent_library: bool,
        face_down: bool,
    },
    /// Instead of drawing a card, the affected player may put the top card of the face-down pile
    /// exiled with the source permanent into their hand (CR 614.1a: Parallel Thoughts).
    DrawFromExiledPile {
        player: crate::program::AffectedPlayers,
    },
    /// Instead of drawing a card, the affected player reveals the top card of their library;
    /// any other player may pay `life_cost` life to put that card into its owner's graveyard
    /// instead of the player drawing it (CR 614.1a: Zur's Weirding).
    RevealOptionalOpponentPayLife {
        player: crate::program::AffectedPlayers,
        life_cost: u8,
    },
    /// Instead of drawing a card, the affected player may skip that draw (CR 614.1a / 614.11: Obstinate Familiar).
    OptionalSkipDraw {
        player: crate::program::AffectedPlayers,
    },
}

/// Static untap-step modification rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticUntapRule {
    UntapDuringOtherPlayersUntap,
    /// Untap all permanents matching `selector` during each other player's untap step (Seedborn Muse).
    UntapMatchingDuringOtherPlayersUntap(Box<PermanentSelector>),
    /// Untap all permanents matching `selector` during each player's untap step (Horizon Boughs, Awakening).
    UntapMatchingDuringEachPlayersUntap(Box<PermanentSelector>),
    EnchantedCreatureUntapsOnlyForMonarch,
    EnchantedCreatureSkipsUntap,
    EnchantedPermanentSkipsUntap,
    SourceSkipsUntap,
    /// CR 502.3: Controller may choose not to untap this permanent during their untap step.
    MayChooseNotToUntapSource,
    /// Players matching `player` can't untap more than `max` permanents matching `filter` during their untap steps (Static Orb, Winter Orb, Smoke, Imi Statue, Damping Field, Dovin Baan).
    UntapCap {
        player: crate::program::PlayerRelation,
        max: u8,
        filter: Box<crate::program::ObjectFilter>,
    },
    /// Permanents can't phase in (Disciple of Caelus Nin).
    PermanentsCannotPhaseIn,
    /// During their untap step, affected players choose one card type from `types` and can untap only permanents of that type (Storage Matrix).
    OnlyUntapChosenType {
        player: crate::program::PlayerRelation,
        types: BTreeSet<CardType>,
    },
}

/// Scope of cost payments prohibited by [`StaticRestriction::ProhibitLifeAndCreatureCosts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProhibitedCostScope {
    /// Players can't pay life or sacrifice creatures to cast spells or activate abilities (Angel of Jubilation).
    LifeAndCreatures,
    /// Players can't pay life or sacrifice nonland permanents to cast spells or activate abilities (Yasharn).
    LifeAndNonlandPermanents,
    /// Players can't pay life to cast spells or activate abilities (Karn's Sylex when `except_mana` is true).
    LifeOnly { except_mana: bool },
}

/// Static prohibition, cast limit, targeting restriction, or transform restriction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticRestriction {
    PreventLoyaltyActivations,
    /// Activated abilities matching the given category filter cannot be activated (e.g. Kang the Conqueror).
    PreventCategoryActivations(crate::program::ActivatedAbilityKindFilter),
    /// CR 904.8: Schemes can't be set in motion.
    SchemesCantBeSetInMotion,
    PreventArtifactActivations,
    /// Matching permanents cannot transform (or cannot be turned face up when `face_up_only` is true).
    PreventControlledTransform {
        selector: Box<PermanentSelector>,
        face_up_only: bool,
        during_controller_turn_only: bool,
    },
    ProhibitLifeAndCreatureCosts(ProhibitedCostScope),
    ProhibitOpponentsCausingSacrifice,
    OpponentsCannotGainLife,
    PlayersCannotGainLife,
    /// Enchanted player cannot gain life (e.g. Grievous Wound).
    EnchantedPlayerCannotGainLife,
    /// Players matching this relation cannot play lands or cast spells from their hand (e.g. Experimental Frenzy).
    CantPlayFromHand(crate::program::PlayerRelation),
    /// Defending player (when the source permanent is attacking them) cannot cast spells (e.g. Wardscale Dragon).
    DefendingPlayerCantCastSpells,
    OthersEnterTapped(Box<PermanentSelector>),
    /// Matching permanents enter tapped and attacking (CR 508.4, CR 614.1c).
    OthersEnterTappedAndAttacking {
        selector: Box<PermanentSelector>,
        condition: Option<Box<crate::toolbox::ConditionExpr>>,
    },
    /// Activated abilities (including mana abilities) of matching permanents, or of `players`
    /// across all zones when `players` is `Some`, cannot be activated (optionally limited to
    /// abilities with `{T}` in their cost and/or gated by a per-player condition, e.g.
    /// City of Solitude).
    PreventMatchingActivations {
        selector: Box<PermanentSelector>,
        tap_cost_only: bool,
        players: Option<crate::program::PlayerRelation>,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
    },
    /// Mana abilities of matching permanents cannot be activated (does not block non-mana abilities).
    PreventMatchingManaActivations {
        selector: Box<PermanentSelector>,
    },
    RestrictOpponentsDuringOwnTurn,
    EnchantedPlayerCastLimit,
    ProhibitCastingChosenName(Arc<NonlandCardNames>),
    RestrictGraveyardAndLibrary,
    CombatRequiresCityBlessing,
    ControllerHasHexproof,
    /// Controller cannot be the target of spells or abilities from any player (CR 702.18, Ivory Mask).
    ControllerHasShroud,
    /// Controller cannot lose the game and opponents cannot win the game (Platinum Angel).
    ControllerCantLoseOpponentsCantWin,
    ControllerCantLoseGame,
    /// Controller does not lose the game for having 0 or less life (Phyrexian Unlife, Lich's Mastery).
    ControllerCantLoseForZeroLife,
    /// Controller cannot win the game and opponents cannot lose the game (Abyssal Persecutor).
    ControllerCantWinOpponentsCantLose,
    /// Players matching this relation cannot play lands (optionally restricted to lands matching
    /// `filter` and/or gated by a per-player condition).
    CantPlayLands {
        player: crate::program::PlayerRelation,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
        filter: Option<Box<crate::program::ObjectFilter>>,
    },
    /// Players matching this relation cannot venture into the dungeon more than once each turn
    /// (CR 101.2 / CR 701.46, e.g. Keen-Eared Sentry).
    CantVentureMoreThanOncePerTurn(crate::program::PlayerRelation),
    /// Counters (optionally restricted to `counter_kind`) cannot be placed on (or removed from, when
    /// `prevent_removal` is true, or exceed `max_counters` on) matching permanents and/or players.
    PreventCounters {
        selector: Option<Box<PermanentSelector>>,
        players: Option<crate::program::PlayerRelation>,
        counter_kind: Option<crate::effects::CounterKind>,
        prevent_removal: bool,
        max_counters: Option<u16>,
    },
    /// Each player can't cast more than one spell each turn (CR 101.2 / Rule of Law).
    OneSpellPerTurn,
    /// Matching permanents entering the battlefield don't cause abilities of matching permanents to trigger (Torpor Orb, Doorkeeper Thrull, Elesh Norn),
    /// or when `ward_only` is true, ward abilities of permanents matching `entering` don't trigger (CR 702.21, Nowhere to Run).
    SuppressEntersTriggers {
        entering: Box<PermanentSelector>,
        source: Option<Box<PermanentSelector>>,
        ward_only: bool,
    },
    /// Matching permanents dying don't cause abilities of matching permanents to trigger (e.g. Hushbringer).
    SuppressDiesTriggers {
        dying: Box<PermanentSelector>,
        source: Option<Box<PermanentSelector>>,
    },
    /// Players matching `player` cannot cast spells matching `filter` (optionally gated by a per-player condition).
    ProhibitCasting {
        player: crate::program::PlayerRelation,
        filter: Box<SpellFilter>,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
    },
    /// Matching permanents enter the battlefield untapped.
    EnterUntapped(Box<PermanentSelector>),
    /// Matching permanents cannot enter the battlefield from non-cast sources.
    ProhibitEntering(Box<PermanentSelector>),
    /// Controller may cast this spell as though it had flash; if cast any time a sorcery couldn't be cast, sacrifice it at the beginning of the next cleanup step.
    FlashSacrificeAtCleanup,
    /// Permanents matching `selector` can be targeted by the source controller (or any player when `all_players` is true, e.g. Nowhere to Run)
    /// as though they didn't have hexproof (and shroud when `include_shroud` is true).
    IgnoreOpponentsHexproof {
        selector: Box<PermanentSelector>,
        include_shroud: bool,
        all_players: bool,
    },
    /// Controller may activate abilities of matching creatures as though those creatures had haste (Thousand-Year Elixir, Tyvar).
    ActivateAbilitiesAsThoughHaste(Box<PermanentSelector>),
    /// Activated abilities of matching permanents (or of `players` across all zones when `players`
    /// is `Some`) can't be activated unless they're mana abilities (or loyalty abilities when
    /// `allow_loyalty` is true; Faith's Fetters, Damping Matrix, Overwhelming Splendor).
    PreventMatchingNonManaActivations {
        selector: Box<PermanentSelector>,
        players: Option<crate::program::PlayerRelation>,
        enchanted_player: bool,
        allow_loyalty: bool,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
    },
    /// Cards in graveyards can't be the targets of spells or abilities (Ground Seal, Silent Gravestone).
    PreventGraveyardTargeting,
    /// Matching permanents can't be sacrificed (Hithlain Rope, Alexios, Assault Suit).
    CannotBeSacrificed(Box<PermanentSelector>),
    /// Matching permanents can't be beamed up (e.g. Marooned).
    CantBeBeamedUp(Box<PermanentSelector>),
    /// Matching permanents cannot be returned to pay a granted beam me up cost
    /// ("<Self> can't be beamed up to cast a spell this way"), while still allowing
    /// a spell's own printed `Beam me up {COST}` ability.
    CantBeBeamedUpForGranted(Box<PermanentSelector>),
    /// Triggered abilities controlled by this permanent's controller can't cause them to
    /// sacrifice (or exile when `include_exile` is true) matching permanents (CR 101.2,
    /// e.g. The Master, Multiplied).
    TriggeredAbilitiesCantCauseSacrificeOrExile {
        selector: Box<PermanentSelector>,
        include_exile: bool,
    },
    /// Spells and abilities controlled by this permanent's controller can't destroy, exile, target, or cause sacrifice of matching permanents (A Good Thing).
    ControllerEffectsCantAffect {
        selector: Box<PermanentSelector>,
        cant_destroy: bool,
        cant_exile: bool,
        cant_target: bool,
        cant_sacrifice: bool,
    },
    /// Affected players don't lose the game for drawing from an empty library (Mine, Mine, Mine!).
    CantLoseForEmptyLibrary {
        player: crate::program::PlayerRelation,
    },
    /// Matching permanents can't become untapped by untap steps or effects (Blossombind, Frozen in Ice).
    CannotBeUntapped(Box<PermanentSelector>),
    /// Matching permanents can't be the targets of Aura spells and/or spells or abilities of the specified colors (Bartel Runeaxe, Raiding Party, Autumn's Veil).
    CantBeTargetedBy {
        selector: Box<PermanentSelector>,
        auras_only: bool,
        colors: crate::program::ColorMask,
        spells_only: bool,
    },
    /// Extended targeting/enchantment restriction on matching permanents (Gaea's Revenge, Spectral Shield, Fiendslayer Paladin, Anti-Magic Aura).
    CantBeTargetedByExtended {
        selector: Box<PermanentSelector>,
        any_spell: bool,
        any_activated_ability: bool,
        players: Option<crate::program::PlayerRelation>,
        non_colors: crate::program::ColorMask,
        /// Opponents' spells and abilities from sources lacking any color in this mask can't target
        /// matching permanents (e.g. Thrun, Breaker of Silence: nongreen spells/sources opponents control).
        opponent_non_colors: crate::program::ColorMask,
        opponent_spells_of_colors: crate::program::ColorMask,
        other_auras: bool,
        source_filter: Option<Box<crate::program::ObjectFilter>>,
        abilities_from_filter: Option<Box<crate::program::ObjectFilter>>,
        only_targets_subtype: Option<CreatureTypeId>,
        cant_be_enchanted: bool,
        cant_be_equipped: bool,
    },
    /// Source controller can't cast more than one spell each turn (Moderation).
    ControllerOneSpellPerTurn,
    /// Opponents of source controller can't cast more than one spell each turn (e.g. I Bask in Your Silent Awe).
    OpponentsOneSpellPerTurn,
    /// Opponents of source controller can't cast spells during combat (Marisi).
    OpponentsCantCastDuringCombat,
    /// Opponents of source controller can cast spells only any time they could cast a sorcery (Teferi).
    OpponentsSorceryOnly,
    /// Source controller's life total can't change (or damage doesn't cause them to lose life when `damage_only` is true).
    ControllerLifeTotalCantChange {
        damage_only: bool,
    },
    /// Players matching this relation can't search libraries (Stranglehold, Ashiok, Shadow of Doubt).
    PlayersCantSearchLibraries(crate::program::PlayerRelation),
    /// Players matching this relation can't cycle cards (Stabilizer).
    PlayersCantCycle(crate::program::PlayerRelation),
    /// Mana can't be spent to cast this spell (Hogaak, Arisen Necropolis; CR 601.2h).
    CantSpendManaToCastSelf,
    /// Matching planeswalkers aren't put into their owners' graveyards for having 0 loyalty (CR 704.5i; Sanctum Lurker).
    DontDieForZeroLoyalty(Box<crate::program::ObjectFilter>),
    /// Players matching `player` skip their `step` each turn (e.g. Stasis, Sands of Time, Maralen).
    SkipStep {
        player: crate::program::PlayerRelation,
        step: crate::turn::Step,
    },
}

/// Static battlefield replacement, doubling, mana retention, or structural modifier.
/// Permanent game-long threshold player designation (CR 702.131 Ascend / Storied).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThresholdDesignation {
    /// City's blessing (Ascend — 10+ permanents).
    CitysBlessing,
    /// Enduring story (Storied — 3+ artifacts, legendaries, and/or Sagas).
    EnduringStory,
}

/// How a matching creature contributes to crew, saddle, or station power totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAbilityContribution {
    /// Contribute power as though it were `u8` greater.
    Bonus(u8),
    /// Contribute toughness rather than power (Giant Ox, Interface Ace, Tapestry Warden).
    UseToughness,
    /// Contribute power as though it were multiplied by this factor (2 = doubled, 3 = tripled).
    Multiply(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticModifierRule {
    DoubleCreatedTokens,
    DoublePlacedCounters,
    /// Double all counters placed by the controller on any permanent or player
    /// (e.g., Innkeeper's Talent Level 3, Vorinclex, Monstrous Raider).
    DoubleActorPlacedCounters,
    /// Controller's devotion to each color and combination of colors is increased by this amount (Altar of the Pantheon).
    DevotionBonus(u8),
    /// This permanent isn't legendary if it's a token (Aeve, Progenitor Ooze).
    NotLegendaryIfToken,
    /// All damage is dealt as though its source had wither (Everlasting Torment).
    DamageAsThoughWither,
    /// The attacking player chooses how each creature blocks each combat (Invasion Plans, CR 509.1).
    AttackingPlayerChoosesBlockers,
    /// Rather than the attacking player, the controller of this static ability assigns the combat
    /// damage of each matching attacking creature (Defensive Formation, CR 510.1a/c).
    AssignAttackerCombatDamage {
        filter: Box<crate::program::ObjectFilter>,
        attacking_controller_only: bool,
    },
    /// CR 614.1c: As a permanent matching `filter` enters the battlefield, it gains permanent
    /// continuous type/subtype/base-P/T changes (e.g. Displaced Dinosaurs).
    AsFilterEntersBecome {
        filter: Box<crate::program::ObjectFilter>,
        add_types: Vec<CardType>,
        subtypes: Vec<CreatureTypeId>,
        keep_existing_types: bool,
        base_pt: Option<(i32, i32)>,
    },
    /// Card in hand may be discarded as a special action any time its owner has priority (Circling Vultures, CR 116.2).
    DiscardFromHandAnyTimeAsInstant,
    /// For each matching mana symbol in a cost paid by the controller, they may pay `life` life instead (K'rrik, Son of Yawgmoth, CR 118.9 / Phyrexian-style substitution).
    PayLifeInsteadOfManaSymbol {
        mana: crate::mana::ManaType,
        life: u16,
    },
    /// All damage is dealt to controller as though its source had infect (Phyrexian Unlife, gated by static condition).
    DamageToControllerAsInfect,
    /// A player losing unspent mana causes that player to lose that much life (Yurlok of Scorch Thrash).
    UnspentManaLossCausesLifeLoss,
    /// Controller may activate exhaust abilities as though they haven't been activated (Elvish Refueler).
    ActivateExhaustAsThoughNotActivated,
    /// Controller gains life rather than losing life from radiation (CR 725.1, e.g. Strong, the Brutish Thespian).
    GainLifeFromRadiation,
    AdditionalSelfPlusOneCounter,
    OtherCreaturesEnterWithSourceCounters,
    /// Matching permanents enter with `count` additional `kind` counters (Good-Fortune Unicorn, Grumgully).
    OthersEnterWithCounters {
        selector: Box<PermanentSelector>,
        kind: crate::effects::CounterKind,
        count: u8,
    },
    /// Matching permanents enter with a dynamic world-evaluable number of additional `kind` counters.
    OthersEnterWithCountersExpr {
        selector: Box<PermanentSelector>,
        kind: crate::effects::CounterKind,
        amount: Box<crate::program::ValueExpr>,
    },
    /// For each kind of counter on the source permanent, matching permanents enter with a counter of that kind (e.g. Blue, Loyal Raptor).
    OthersEnterWithCopyOfEachCounterKindOnSelf {
        selector: Box<PermanentSelector>,
    },
    /// Modify counters placed on matching permanents (Hardened Scales, Benevolent Hydra, Branching Evolution, Doubling Season).
    ModifyCounters {
        selector: Box<PermanentSelector>,
        counter_kind: Option<crate::effects::CounterKind>,
        add: u8,
        multiply: u8,
        /// CR 609.1 / 614.16: `true` for `"If an effect would put..."` rules (e.g., Doubling Season),
        /// which do not apply to costs or turn-based actions unless another effect already modified them.
        effect_only: bool,
    },
    /// Modify the number of tokens created by players matching `controller` (Anointed Procession, Ojer Taq, Primal Vigor).
    ModifyTokens {
        controller: crate::program::PlayerRelation,
        add: u8,
        multiply: u8,
    },
    /// Modify the number of tokens with `subtype` created by players matching `controller` (Xorn, Peregrin Took).
    ModifyTokenSubtype {
        subtype: crate::program::ArtifactSubtype,
        controller: crate::program::PlayerRelation,
        add: u8,
        multiply: u8,
    },
    /// Whenever matching players would create one or more tokens, also create `count` bonus tokens (or `count` per created token when `per_created` is true; Peregrin Took, Chatterfang).
    BonusTokenOnCreate {
        controller: crate::program::PlayerRelation,
        token: Box<crate::token::TokenDefinition>,
        count: u8,
        per_created: bool,
    },
    /// Halve (rounded down) counters placed on opponents or permanents opponents control (Vorinclex).
    HalveOpponentCounters,
    /// Halve the number of tokens created by players matching `controller` (optionally restricted by `filter`, e.g. Halving Season).
    HalveTokens {
        controller: crate::program::PlayerRelation,
        filter: Option<Box<crate::program::ObjectFilter>>,
        round_up: bool,
    },
    /// If any player would add mana, all players add that mana instead (e.g. Mana Abundance).
    AllPlayersAddMana,
    /// Players matching `player` may ignore "Activate only as a sorcery" while activating abilities (Terry Pin, Turboturtle).
    IgnoreSorceryActivationRestriction {
        player: crate::program::PlayerRelation,
    },
    /// Replacement effect: if this permanent would leave the battlefield, exile it instead of
    /// putting it anywhere else (`Personal Decoy`).
    ExileSelfIfWouldLeaveBattlefield,
    /// Players matching `player` have the given creature subtype (e.g. Enroll in the Coalition: "You are a Flagbearer.").
    PlayerIsSubtype {
        player: crate::program::PlayerRelation,
        subtype: CreatureTypeId,
    },
    /// Modify or invert life gained by players matching `player` (Boon Reflection, Angel of Vitality, Tainted Remedy).
    ModifyLifeGain {
        player: crate::program::PlayerRelation,
        add: u8,
        multiply: u8,
        lose_instead: bool,
    },
    /// Conditionally modify life gained by players matching `player` (Phial of Galadriel).
    ConditionalModifyLifeGain {
        condition: Box<crate::program::ResolutionCondition>,
        player: crate::program::PlayerRelation,
        add: u8,
        multiply: u8,
    },
    /// Cap the maximum life total for players matching `player` (e.g. You Compleat Me).
    MaximumLifeTotal {
        player: crate::program::PlayerRelation,
        max: i32,
    },
    /// If it is neither day nor night as this permanent enters / is on battlefield, it becomes day.
    BecomesDayIfNeither,
    ExtraEntryLoyalty,
    /// Controller may activate loyalty abilities twice per turn (all controlled planeswalkers when
    /// `self_only` is false, or only this permanent when `self_only` is true, e.g. Urza, Planeswalker),
    /// or when `boast_selector` is `Some`, matching creatures may boast twice during each of the
    /// source controller's turns rather than once (CR 702.142, e.g. Birgi, God of Storytelling).
    TwiceLoyaltyPerTurn {
        self_only: bool,
        boast_selector: Option<Box<PermanentSelector>>,
    },
    AdditionalCreatureDeathTrigger,
    /// Generalized CR 603.2d trigger multiplier (Panharmonicon, Teysa, Isshin, Yarok, Roaming Throne, etc.).
    AdditionalTrigger(Box<TriggerMultiplierRule>),
    EnterControlledCreaturesAsEnchantedCopy,
    EnterControlledCreaturesAsSourceCopy,
    /// The "legend rule" doesn't apply to permanents matching `selector` (Mirror Box, Cadric, The Master Multiplied, etc.).
    IgnoreLegendForSelector(Box<PermanentSelector>),
    /// The "legend rule" doesn't apply to permanents any player controls (Mirror Gallery).
    IgnoreLegendRule,
    RetainMana {
        colors: crate::program::ColorMask,
        include_colorless: bool,
        players: crate::program::PlayerRelation,
    },
    /// Unspent mana becomes `ManaType` instead of emptying as steps and phases end (Kruphix, Horizon Stone).
    ConvertUnspentMana(ManaType),
    /// Modify the number of tokens matching `filter` created by players matching `controller` (Ojer Taq, Kaya).
    ModifyTokensFiltered {
        filter: Box<crate::program::ObjectFilter>,
        controller: crate::program::PlayerRelation,
        add: u8,
        multiply: u8,
    },
    /// Whenever matching players create tokens matching `filter`, also create bonus tokens (Chatterfang, Queen Allenal).
    BonusTokenFiltered {
        filter: Box<crate::program::ObjectFilter>,
        controller: crate::program::PlayerRelation,
        token: Box<crate::token::TokenDefinition>,
        count: u8,
        per_created: bool,
    },
    /// Tokens that would be created under `affected`'s control are created under source controller's control instead (Crafty Cutpurse).
    StealCreatedTokens {
        affected: crate::program::PlayerRelation,
        token_filter: Option<Box<crate::program::ObjectFilter>>,
    },
    /// Matching creatures crew Vehicles, saddle Mounts, and/or station Spacecraft with modified contribution.
    CrewAndSaddlePowerBonus {
        selector: Box<PermanentSelector>,
        abilities: u8,
        contribution: PowerAbilityContribution,
    },
    /// Modify maximum hand size of players matching `player` by signed `delta` (Locust Miser, Cursed Rack).
    ModifyMaxHandSize {
        player: crate::program::PlayerRelation,
        delta: i8,
    },
    /// Modify generic activation costs of matching activated abilities.
    ActivatedAbilityCost {
        scope: ActivatedCostScope,
        controller: crate::program::PlayerRelation,
        delta: u8,
        less: bool,
        scale: Option<Box<crate::program::ValueExpr>>,
        minimum_total_mana: u8,
        /// When true, mana abilities are excluded from this cost modifier ("unless they're mana abilities").
        except_mana: bool,
        /// When true, applies only to the first matching activated ability activated each turn.
        first_each_turn: bool,
        /// When true, sets the activation's mana cost to `{0}` (alternative cost of `{0}`, e.g. Bruenor Battlehammer).
        zero_cost: bool,
        /// Signed additional loyalty delta applied to matching planeswalker loyalty abilities (CR 606.4, e.g. Carth the Lion: `+1`).
        loyalty_delta: i8,
    },
    ThresholdDesignation(ThresholdDesignation),
    AdditionalBlockWhileMonarch,
    /// Players matching `player` may spend mana as though it were mana of any color (or any type when `any_type` is true),
    /// optionally restricted to spells matching `filter` or activated abilities of permanents matching `ability_source`
    /// (Chromatic Orrery, Vizier of the Menagerie, Manascape Refractor, Agatha's Soul Cauldron).
    SpendManaAsAnyColor {
        player: crate::program::PlayerRelation,
        filter: Option<Box<SpellFilter>>,
        ability_source: Option<Box<crate::program::ObjectFilter>>,
        any_type: bool,
    },
    /// Other matching permanents enter with the given `EntryTap` replacement.
    OtherPermanentsEntryTap {
        selector: Box<PermanentSelector>,
        entry_tap: crate::land::EntryTap,
    },
    /// This Equipment/Fortification can be attached only to permanents matching `filter` (Gate Smasher, O-Naginata, Konda's Banner).
    AttachmentRestriction(Box<crate::program::ObjectFilter>),
    /// Each blank roll of the planar die is treated as a `{CHAOS}` roll (Planechase: Chaotic Aether).
    PlanarDieBlankIsChaos,
    /// Each planeswalk roll of the planar die is treated as a `{CHAOS}` roll instead (Planechase: Fixed Point in Time).
    PlanarDiePlaneswalkIsChaos,
    /// CR 704 override: State-based actions don't apply to players matching `player`
    /// and/or permanents matching `selector` (Rules Lawyer).
    StateBasedActionsDontApply {
        player: crate::program::PlayerRelation,
        selector: Option<Box<PermanentSelector>>,
    },
    /// "Until end of turn" and "this turn" effects don't expire during cleanup (Staying Power).
    UntilEndOfTurnEffectsDontEnd,
    /// The stack resolves FIFO (oldest entry first) instead of LIFO (Queue of Beetles).
    StackIsFifo,
    /// Turn phases proceed in reverse order: Ending -> PostcombatMain -> Combat -> PrecombatMain -> Beginning (Topsy Turvy).
    ReverseTurnPhases,
    /// Turn order proceeds in reverse seat order (Topsy Turvy).
    ReverseTurnOrder,
    /// Tokens owned by players matching `owner` become cards that are still tokens and
    /// do not cease to exist when leaving the battlefield (Claire D'Loon, Joy Sculptor).
    TokensBecomeCards {
        owner: crate::program::PlayerRelation,
    },
    /// Battlefield permanents matching `PermanentSelector` are treated as tokens (Intangible Vibes).
    ObjectsAreTokens(Box<PermanentSelector>),
    /// Modify the result of each die rolled by players matching `player` by signed `delta` (Squirrel-Powered Scheme).
    ModifyDieRollResult {
        player: crate::program::PlayerRelation,
        delta: i16,
    },
    /// Double any effect that doubles (turning 2x into 4x per instance; Maro's Gone Nuts).
    DoubleDoublingEffects,
    /// Conspiracy (`Power Play`): controller is the starting player (if multiple players
    /// have this rule, one of them is chosen at random).
    YouAreStartingPlayer,
    /// Rather than choosing the indicated number of modes for spells and abilities you control,
    /// you may choose one or more modes (Far Out).
    ChooseAnyNumberOfModes {
        no_repeat_modes: bool,
    },
    /// Matching objects have all card names (Omnipresent Impostor).
    HasAllCardNames(Box<PermanentSelector>),
    /// While searching the owner's library for one or more cards, the searcher may choose
    /// this card as one of those cards regardless of the search matcher (Omnipresent Impostor).
    MayChooseSelfWhileSearchingLibrary,
    /// Playtest (`Gold Mine`): permanent has `count` printed checklist nodes that can be marked
    /// as activation costs (`ExtraActivationCost::MarkUnmarkedNodeOfSelf`).
    ChecklistNodes {
        count: u8,
    },
    /// Unstable (`Do-It-Yourself Seraph`): matching permanents have the text box of each card
    /// exiled with them in addition to their own.
    HasTextBoxOfExiledWithSelf(Box<PermanentSelector>),
    /// Unstable (`Over My Dead Bodies`): matching graveyard creature cards can attack and block
    /// as though they were on the battlefield.
    GraveyardCreaturesCanAttackAndBlock(Box<PermanentSelector>),
    /// Unstable (`Over My Dead Bodies`): matching objects can block or be blocked only by objects
    /// matching `filter`.
    CanBlockOrBeBlockedOnlyBy {
        selector: Box<PermanentSelector>,
        filter: Box<crate::program::ObjectFilter>,
    },
    /// Unstable (`Yet Another Aether Vortex`): matching cards on top of a library are on the
    /// battlefield under their owner's control in addition to being in that library.
    TopOfLibraryAlsoOnBattlefield(Box<PermanentSelector>),
    /// Playtest (`Stack of Paperwork`): combat damage uses the stack.
    CombatDamageUsesTheStack,
    /// Playtest (`Runed Terror`): players take turn phases sequentially instead of full turns.
    SequentialPhases,
    /// Unstable (`Party Crasher`): matching creatures can attack once each combat during opponents' turns.
    CanAttackDuringOpponentsTurns(Box<PermanentSelector>),
    /// Unfinity (`Five Kids in a Trenchcoat`): matching permanents count as `count` objects for
    /// spells and effects that count matching permanents.
    CountsAsMultipleObjects {
        selector: Box<PermanentSelector>,
        count: u8,
    },
    /// Silver-border (`Pinkie Pie`): controller's party is always full.
    PartyIsAlwaysFull,
    /// Unstable (`Graveyard Busybody`): all graveyards are also controller's graveyards.
    AllGraveyardsAreAlsoYours,
    /// Promo (`All-You-Can-Eat Buffet`): top card of controller's library is also a Food token.
    TopOfLibraryIsFoodToken,
    /// Unfinity (`Icing Manipulator`): counters of `counter_kind` on controlled creatures are also
    /// predefined tokens (e.g. Food tokens).
    CountersAreAlsoPredefinedTokens {
        counter_kind: crate::effects::CounterKind,
        token_name: Box<str>,
    },
    /// Playtest (`Orb of Origin`): matching noncreature artifacts are mono and continuous.
    ObjectsAreMonoAndContinuous(Box<PermanentSelector>),
    /// Unhinged (`Gleemax`): controller chooses all targets for all spells and abilities.
    YouChooseAllTargets,
    /// Playtest (`Spuzzem Strategist`): controller makes all choices for matching permanents.
    MakeAllChoicesFor(Box<PermanentSelector>),
    /// Targets for matching spells/abilities are chosen at random.
    TargetsChosenRandomly(Box<PermanentSelector>),
    /// Playtest (`Pokey, the Scallywagg`): may roll a d20 instead of flipping a coin.
    SwapCoinFlipWithD20,
    /// Playtest (`Pokey, the Scallywagg`): may flip a coin instead of rolling a d20.
    SwapD20WithCoinFlip,
    /// Un-set (`Wall of Fortune`): tap an untapped matching permanent to reroll a die.
    TapToRerollDie(Box<crate::program::ObjectFilter>),
    /// Unstable (`Snickering Squirrel`): tap a matching permanent to modify a die roll by `delta`.
    TapToModifyDieRoll {
        filter: Box<crate::program::ObjectFilter>,
        delta: i8,
    },
    /// Unstable (`Socketed Sprocketer`): uninstall a die result from this permanent to replace a roll.
    UninstallDieResultToReplaceRoll,
    /// Playtest (`Yawgmoth's Day Planner`): spells cast from graveyard via this permission may only
    /// spend mana produced by abilities that caused life loss.
    CastFromGraveyardLifeLossManaOnly,
    /// Boss (`Krang, Dimension X Overlord`): play `count` additional card(s) each turn.
    AdditionalCardPlay {
        count: u8,
    },
    /// Day // Night helper marker rules.
    DayNightMarkerRule,
    /// Un-set (`Bucket List`): printed checklist of card types to cover with counters.
    ChecklistCardTypes(Vec<CardType>),
    /// Playtest (`Map to Lorthos's Temple`): printed checklist objective entry.
    ChecklistObjective {
        description: Box<str>,
    },
    /// Playtest (`Starting Town NPC`): creature cards in hand have a granted Adventure.
    GrantAdventureToHandCards {
        adventure_name: Box<str>,
    },
    /// Playtest (`Squidnapper`): ransom payment cost to end a control-changing effect.
    RansomCost {
        description: Box<str>,
    },
    /// Playtest (`Planeswalkerificate`): enchanted creature's toughness becomes its loyalty.
    ToughnessBecomesLoyalty(Box<PermanentSelector>),
    /// Unfinity (`Solaflora, Intergalactic Icon`): share attachments with matching permanents.
    ShareAttachmentsWith(Box<PermanentSelector>),
    /// Unfinity (`Solaflora, Intergalactic Icon`): share counters and stickers with matching permanents.
    ShareCountersAndStickersWith(Box<PermanentSelector>),
    /// Unfinity (`Grand Marshal Macie`): may choose not to untap during untap step, executing `body`.
    MayChooseNotToUntapWithEffect {
        body: Box<crate::program::ExecutableBody>,
    },
    /// Unhinged (`S.N.O.T.`): may enter stuck to another permanent with the same name.
    MayEnterStuckTo {
        card_name: Box<str>,
    },
    /// Allow activating this card's abilities while it is in a hand (e.g. `X`: owner may activate
    /// abilities while in an opponent's hand).
    MayActivateAbilitiesFromHand {
        owner_only: bool,
    },
    /// Prevent casting this card (e.g. `X`: the opponent holding it in hand can't cast it).
    CantCastSource {
        holder_only: bool,
    },
    /// Unhinged (`Curse of the Fire Penguin`): consumes and confuses enchanted creature.
    ConsumesAndConfusesEnchantedCreature,
    /// Unhinged (`Look at Me, I'm R&D`): change all instances of first chosen number to second.
    ChangeAllChosenNumberInstancesInText,
    /// Unfinity (`It Came from Planet Glurg`): may enter as a copy of X different creatures.
    EntersAsCopyOfXDifferentCreatures,
    /// Unglued (`Infernal Spawn of Infernal Spawn of Evil`): special action while searching library.
    WhileSearchingLibraryAction {
        body: Box<crate::program::ExecutableBody>,
    },
    /// Deterministic supplemental/variant static rule (Bounty, Augment-as-instant, etc.).
    SupplementalVariantRule {
        description: Box<str>,
    },
    /// Opt-in Tabletop Honor System static rule (strictly non-base-format cards, e.g. `R&D's Secret Lair`,
    /// `Cardboard Carapace`, `Bronze Calendar`, `Cheatyface`, `Rings a Bell`, `Sorry`, `Richard Garfield, Ph.D.`).
    TabletopHonorStaticRule {
        description: Box<str>,
    },
}

/// Scope of activated abilities affected by [`StaticModifierRule::ActivatedAbilityCost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivatedCostScope {
    /// Any activated ability.
    Any,
    /// Activated abilities of permanents matching `ObjectFilter`.
    PermanentFilter(Box<crate::program::ObjectFilter>),
    /// Equip abilities (CR 702.6).
    Equip,
    /// Boast abilities (CR 702.142).
    Boast,
    /// Cycling abilities (CR 702.29).
    Cycling,
    /// Ninjutsu abilities (CR 702.49).
    Ninjutsu,
    /// Unearth abilities (CR 702.84).
    Unearth,
    /// Encore abilities (CR 702.141).
    Encore,
    /// Planeswalker loyalty abilities (CR 606).
    Loyalty,
    /// Activated abilities that target a permanent matching `ObjectFilter`.
    Targeting(Box<crate::program::ObjectFilter>),
    /// Equip abilities targeting a creature matching `ObjectFilter` (e.g. Strong Back, Dwarven Mauler).
    EquipTargeting(Box<crate::program::ObjectFilter>),
    /// Activated abilities of permanents matching `source` that target a permanent matching `target`.
    PermanentAndTargeting {
        source: Box<crate::program::ObjectFilter>,
        target: Box<crate::program::ObjectFilter>,
    },
    /// Exhaust abilities (`ActivationRestriction::Exhaust`, e.g. Boom Scholar).
    Exhaust,
    /// Power-up abilities (`ActivationRestriction::PowerUp`, e.g. Hulk, Gamma Goliath).
    PowerUp,
    /// Activated abilities of cards in controller's graveyard matching `ObjectFilter` (e.g. Embalmer's Tools).
    GraveyardCardFilter(Box<crate::program::ObjectFilter>),
    /// Equip abilities of the source permanent itself (e.g. granted by Firion, Wild Rose Warrior).
    SelfEquip,
    /// Unlocking a locked door of a Room permanent (CR 709.5e; e.g. Inquisitive Glimmer).
    UnlockRoom,
    /// Category-scoped activated abilities of permanents matching `source` (e.g. Bladehold War-Whip, Boom Scholar, Hulk).
    CategoryOnPermanent {
        category: Box<ActivatedCostScope>,
        source: Box<crate::program::ObjectFilter>,
    },
}

/// Event predicate matched by a generalized trigger multiplier (CR 603.2d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerMultiplierEvent {
    /// Any non-mana triggered ability of a matching permanent (Roaming Throne, Delney, Annie Joins Up).
    Any,
    /// A permanent matching `ObjectFilter` enters the battlefield (Panharmonicon, Yarok, Elesh Norn MoM).
    Enters(crate::program::ObjectFilter),
    /// A permanent matching `ObjectFilter` dies (Teysa Karlov, Drivnod).
    Dies(crate::program::ObjectFilter),
    /// A permanent matching `ObjectFilter` leaves the battlefield (Gandalf the White).
    LeavesBattlefield(crate::program::ObjectFilter),
    /// A creature matching `ObjectFilter` attacks (Isshin, Wulfgar).
    Attacks(crate::program::ObjectFilter),
    /// Casting or copying a spell matching `SpellFilter` (Veyran).
    SpellCastOrCopy(crate::program::SpellFilter),
    /// Dealing combat or any damage (Felix Five-Boots).
    DealsDamage {
        combat_only: bool,
        to_player_only: bool,
        source_controller: crate::program::ControllerFilter,
    },
    /// A room ability of a dungeon you own triggers (CR 309.4c; Hama Pashar, Dungeon Delver).
    DungeonRoom,
    /// A player drawing a card causes a triggered ability to trigger (CR 603.2d; Krang, the All-Powerful).
    PlayerDraw,
    /// A player matching `PlayerRelation` gaining life causes a triggered ability to trigger (CR 603.2d).
    PlayerGainsLife(crate::program::PlayerRelation),
    /// A face-down permanent matching `ObjectFilter` turning face up causes a triggered ability to trigger (CR 603.2d; Panoptic Projektor).
    TurnedFaceUp(crate::program::ObjectFilter),
    /// A permanent matching `ObjectFilter` being dealt damage causes a triggered ability to trigger (CR 603.2d; Wayta, Trainer Prodigy).
    DealtDamage(crate::program::ObjectFilter),
    /// Disjunction of multiplier cause events (Gandalf the White: enters OR leaves).
    AnyOf(Vec<TriggerMultiplierEvent>),
}

impl TriggerMultiplierEvent {
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        match self {
            Self::Any
            | Self::DealsDamage { .. }
            | Self::DungeonRoom
            | Self::PlayerDraw
            | Self::PlayerGainsLife(_) => {}
            Self::Enters(f)
            | Self::Dies(f)
            | Self::LeavesBattlefield(f)
            | Self::Attacks(f)
            | Self::TurnedFaceUp(f)
            | Self::DealtDamage(f) => f.rewrite_creature_type(from, to),
            Self::SpellCastOrCopy(f) => f.rewrite_creature_type(from, to),
            Self::AnyOf(items) => {
                for item in items {
                    item.rewrite_creature_type(from, to);
                }
            }
        }
    }

    pub(crate) fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), CharacteristicDefinitionError> {
        match self {
            Self::Any
            | Self::DealsDamage { .. }
            | Self::DungeonRoom
            | Self::PlayerDraw
            | Self::PlayerGainsLife(_) => Ok(()),
            Self::Enters(f)
            | Self::Dies(f)
            | Self::LeavesBattlefield(f)
            | Self::Attacks(f)
            | Self::TurnedFaceUp(f)
            | Self::DealtDamage(f) => f
                .validate_vocabulary(vocabulary)
                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType),
            Self::SpellCastOrCopy(f) => f
                .validate_vocabulary(vocabulary)
                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType),
            Self::AnyOf(items) => {
                if items.is_empty() {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                for item in items {
                    item.validate(vocabulary)?;
                }
                Ok(())
            }
        }
    }
}

/// Orthogonal CR 603.2d trigger multiplier specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerMultiplierRule {
    /// Additive extra triggers (typically 1 for "triggers an additional time").
    pub additional: u8,
    /// Cause event that must trigger the ability.
    pub event: TriggerMultiplierEvent,
    /// Optional filter on the permanent whose ability triggered.
    pub triggering_source: Option<PermanentSelector>,
    /// True for "another triggered ability" / non-self (Roaming Throne, Harmonic Prodigy).
    pub exclude_self: bool,
    /// True for death-trigger doublers (Teysa Karlov, Drivnod) where sacrifice triggers do not double.
    pub exclude_sacrifice_triggers: bool,
    /// True when this multiplier applies to triggered abilities of emblems owned by the controller (CR 603.2d).
    pub target_owned_emblems: bool,
}

/// Orthogonal static continuous ability replacing the flat 69-variant enum.
// `DamageRule` and `EventReplacement` store `Copy` filter specs inline; kept unboxed to preserve existing value ownership.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticContinuousAbility {
    /// Ordinary continuous effects generated by a battlefield source.
    Battlefield {
        id: StaticAbilityId,
        selector: PermanentSelector,
        parts: StaticParts,
    },
    /// Printed self-only definitions in every represented physical zone (CR 604.3a, 613.6).
    CharacteristicDefining {
        id: StaticAbilityId,
        parts: DefiningParts,
    },
    /// Spell cost discounts, taxes, and alternative-cost permissions.
    CostModifier {
        id: StaticAbilityId,
        modifier: SpellCostModifier,
    },
    /// Flash timing, library-top access, graveyard casting, extra land plays, and uncounterability.
    CastPermission {
        id: StaticAbilityId,
        permission: CastPermissionRule,
    },
    /// Static damage prevention, doubling, replacement, and lethality rules.
    DamageRule {
        id: StaticAbilityId,
        rule: StaticDamageRule,
    },
    /// Static draw replacements, limits, skips, and hand-size overrides.
    DrawRule {
        id: StaticAbilityId,
        rule: StaticDrawRule,
    },
    /// Static untap-step overrides.
    UntapRule {
        id: StaticAbilityId,
        rule: StaticUntapRule,
    },
    /// Static activation, casting, targeting, life-gain, and combat prohibitions.
    Restriction {
        id: StaticAbilityId,
        rule: StaticRestriction,
    },
    /// Static token/counter/loyalty/death-trigger/legend/mana/copy/ascend modifiers.
    Modifier {
        id: StaticAbilityId,
        rule: StaticModifierRule,
    },
    /// Conspiracy command-zone active ability with optional hidden named card slots.
    CommandZoneActive {
        id: StaticAbilityId,
        agenda: AgendaSpec,
    },
    /// Pre-game / opening-hand / deckbuilding rule (Conspiracy cards in the command zone).
    PregameRule {
        id: StaticAbilityId,
        rule: PregameRule,
    },
    /// Supplemental / variant reference rule (Undercity entry restriction, Max speed cap,
    /// Day/Night rules, Boss extra card plays, Commander Bounty `Wanted!` rules).
    SupplementalRule {
        id: StaticAbilityId,
        rule: Box<SupplementalVariantRule>,
    },
    /// CR 702.139a: Companion starting-deck constraint.
    Companion {
        id: StaticAbilityId,
        constraint: CompanionConstraint,
    },
    /// Commander deckbuilding rule (e.g. `Rulebreaker — A deck with this commander ...`).
    CommanderDeckRule {
        id: StaticAbilityId,
        rule: CommanderDeckRule,
    },
    /// CR 113.6a: A deck may have up to `max` cards named `name` (e.g. Seven Dwarves, Nazgul).
    DeckMaxCopies {
        id: StaticAbilityId,
        max: u8,
        name: String,
    },
    /// While this card is in a graveyard, effects from spells named `spell_name` count it as `count_as` (e.g. Diligent Farmhand, Pardic Firecat).
    GraveyardCountAsNamed {
        id: StaticAbilityId,
        spell_name: String,
        count_as: String,
    },
    /// Matching cards/permanents can't enter the battlefield (optionally restricted to `from_zones`, empty = from anywhere).
    ZoneEntryProhibition {
        id: StaticAbilityId,
        filter: Box<crate::program::ObjectFilter>,
        from_zones: Vec<crate::program::ZoneKind>,
    },
    /// Generalized event replacement rule (CR 614.1a: draw, life gain/loss, mill, explore, scry, extra turns).
    EventReplacement {
        id: StaticAbilityId,
        event: ReplaceableEvent,
        condition: Option<Box<crate::toolbox::ConditionExpr>>,
        action: StaticReplacementAction,
    },
    /// Static or temporary replacement modifying mana produced by tapping permanents or abilities (CR 614.1, 106.12).
    ManaReplacement {
        id: StaticAbilityId,
        rule: Box<ManaProductionReplacement>,
    },
    /// Static keywords granted to this permanent's controller (CR 702.16: player protection,
    /// including chosen card name / chosen card type / subtype / opponents).
    PlayerKeywordGrant {
        id: StaticAbilityId,
        keywords: Vec<super::KeywordAbility>,
    },
    /// Other players can't gain control of permanents matching `selector` (Guardian Beast).
    ControlChangeProhibition {
        id: StaticAbilityId,
        selector: PermanentSelector,
    },
    /// Opponents with hexproof can be targeted by this permanent's controller's spells and
    /// abilities as though they didn't have hexproof (e.g. Kaya, Bane of the Dead).
    IgnoreOpponentsPlayerHexproof { id: StaticAbilityId },
    /// Controller may spend mana of `from` colors as though it were mana of `to` colors
    /// (or any color when `to` is empty and `!colorless_only`). When `colorless_only` is true,
    /// mana of `from` colors may be spent only as though it were colorless mana (e.g. Celestial
    /// Dawn, False Dawn). When `self_activations_only` is true, applies only to activating this
    /// permanent's own abilities (e.g. Quicksilver Elemental).
    ManaSpendConversion {
        id: StaticAbilityId,
        from: BTreeSet<super::Color>,
        to: BTreeSet<super::Color>,
        colorless_only: bool,
        self_activations_only: bool,
    },
    /// Static ability that a qualifying player may pay `cost` as a special action to ignore
    /// until end of turn (CR 116.2e: Leonin Arbiter, Damping Engine, Lost in Thought, Volrath's Curse).
    IgnorableStatic {
        id: StaticAbilityId,
        payer: crate::program::PlayerRelation,
        cost: Box<crate::activated::ExtraActivationCost>,
        inner: Vec<StaticContinuousAbility>,
    },
    /// As this Equipment/Aura becomes attached to a permanent, choose characteristic(s)
    /// stored as the permanent's last chosen value (Sanctuary Blade, Psychic Paper).
    AsBecomesAttachedChoice {
        id: StaticAbilityId,
        choices: Vec<crate::land::EntryTap>,
    },
    /// Controller gets `count` additional vote(s) while voting (Brago's Representative, Ballot Broker, Tivit).
    AdditionalVotes { id: StaticAbilityId, count: u8 },
    /// Static combat-target restriction or forced-player attack requirement (The Aetherspark, Galactus, Public Enemy).
    CombatTargetRule {
        id: StaticAbilityId,
        selector: PermanentSelector,
        rule: CombatTargetRule,
    },
    /// Attacker may assign combat damage flexibly to defending player and/or creatures defending player controls (Cunning Giant, Butcher Orgg).
    FlexibleCombatDamage {
        id: StaticAbilityId,
        selector: PermanentSelector,
        target_filter: Box<crate::program::ObjectFilter>,
        divided_among_defending_and_creatures: bool,
        single_defending_creature: bool,
    },
    /// While `chooser` is choosing targets for a spell or ability they control, they must choose
    /// at least one legal permanent matching `filter` if able (CR 115.9, Flagbearer).
    MustTargetFilter {
        id: StaticAbilityId,
        chooser: crate::program::PlayerRelation,
        filter: Box<crate::program::ObjectFilter>,
    },
    /// Spells and abilities opponents control cannot cause certain actions (Tamiyo, Ashiok).
    OpponentEffectProhibition {
        id: StaticAbilityId,
        kind: OpponentEffectProhibitionKind,
    },
    /// Counters remain on this object as it moves between zones (CR 122.2; Skullbriar, Me the Immortal).
    CountersRemainOnZoneChange {
        id: StaticAbilityId,
        exclude_hand_and_library: bool,
    },
    /// Players can't sacrifice permanents matching `filter` to cast spells or activate abilities
    /// (CR 118.12; Angel of Jubilation, Yasharn).
    CostSacrificeRestriction {
        id: StaticAbilityId,
        filter: Box<crate::program::ObjectFilter>,
        except_mana: bool,
    },
    /// While casting this spell, objects matching `forbidden_filter` cannot be chosen as targets
    /// (CR 303.4a; Enthralling Hold, Dream Leash). Does not restrict non-cast attachment or SBA.
    CastTargetRestriction {
        id: StaticAbilityId,
        forbidden_filter: Box<crate::program::ObjectFilter>,
    },
    /// Controller may pay an alternative counter-removal cost from a matching battlefield permanent
    /// rather than paying this permanent's Crew or Saddle cost (e.g. Heart of Kiran).
    AlternativePowerCost {
        id: StaticAbilityId,
        kind: crate::activated::PowerAbility,
        remove_counter: crate::effects::CounterKind,
        amount: u8,
        from_filter: Box<crate::program::ObjectFilter>,
    },
    /// Player may pay `life` life any time they could activate a mana ability to add `add` mana
    /// (CR 605, e.g. Channel). Installed via `TemporaryRuleKind::TemporaryStatic` for spells.
    PayLifeAsManaAbility {
        id: StaticAbilityId,
        life: u16,
        add: crate::mana::ManaCost,
    },
    /// Runs `body` as the controller cascades, after the last card is exiled and before deciding
    /// whether to cast a nonland card (CR 702.85a, e.g. Averna, the Chaos Bloom).
    AsYouCascade {
        id: StaticAbilityId,
        body: Box<crate::program::ExecutableBody>,
    },
    /// Dynamic characteristic copy from a referenced card (Layer 1 full text or Layer 4 + 7b
    /// creature types and base P/T; e.g. Volrath's Shapeshifter, Duplicant).
    DynamicCardCopy {
        id: StaticAbilityId,
        source: DynamicCardCopySource,
        mode: DynamicCardCopyMode,
    },
}

/// Referenced donor card for [`StaticContinuousAbility::DynamicCardCopy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicCardCopySource {
    /// The last creature card currently exiled with this permanent (CR 607.2a; e.g. Duplicant).
    LastExiledWithSourceCreature,
    /// The top card of this permanent's controller's graveyard, if it is a creature card
    /// (e.g. Volrath's Shapeshifter).
    TopOfControllerGraveyardCreature,
    /// The permanent chosen as this permanent entered the battlefield (CR 607.2d / 707.2;
    /// e.g. Metamorphic Alteration).
    EntryChosenPermanent,
}

/// Which characteristics [`StaticContinuousAbility::DynamicCardCopy`] copies from the donor card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynamicCardCopyMode {
    /// Layer 4 + Layer 7b: adopts donor's printed power, toughness, and creature types,
    /// while retaining `keep_subtypes` (e.g. Duplicant: Shapeshifter).
    StatsAndCreatureTypes { keep_subtypes: Vec<CreatureTypeId> },
    /// Layer 1: adopts donor's full text (name, mana cost, color, types, subtypes, abilities,
    /// and base P/T), plus any `extra_activated` abilities (e.g. Volrath's Shapeshifter).
    FullText {
        extra_activated: Vec<crate::activated::ActivatedAbility>,
    },
    /// Layer 1: the permanent this Aura/Equipment is attached to becomes a copy of the donor's
    /// copiable values (e.g. Metamorphic Alteration).
    FullTextAttached,
}

/// Which action spells and abilities opponents control cannot cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpponentEffectProhibitionKind {
    /// Opponents' spells and abilities cannot cause the source's controller to discard cards or sacrifice permanents (Tamiyo, Collector of Tales).
    DiscardOrSacrifice,
    /// Opponents' spells and abilities cannot cause their controller to search their library (Ashiok, Dream Render).
    SearchOwnLibrary,
}

/// Static combat-target rule evaluated during attacker declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatTargetRule {
    /// Matching planeswalker/battle permanent cannot be attacked (The Aetherspark).
    CannotBeAttacked,
    /// Matching creature must attack the resolved player each combat if able.
    MustAttackPlayer(MustAttackPlayerTarget),
    /// The affected player cannot be attacked except by creatures matching `filter` (CR 508.1c, e.g. Island Sanctuary).
    ControllerCantBeAttackedExceptBy {
        filter: Box<crate::program::ObjectFilter>,
    },
    /// The controller of the source permanent cannot be attacked (`Personal Decoy`).
    ControllerCantBeAttacked,
    /// Matching tapped creatures may be declared as blockers as though they were untapped (CR 509.1a, e.g. Masako the Humorless).
    CanBlockAsThoughUntapped,
    /// Matching creatures may block an additional number of creatures each combat equal to the evaluated expression (CR 509.1a, e.g. Kemba's Legion).
    CanBlockAdditionalExpr(Box<crate::program::ValueExpr>),
    /// Matching creatures can attack opponents of the source's controller (and planeswalkers those
    /// opponents control) as though those creatures had haste (CR 508.1a / 302.6, e.g. Frenzied Saddlebrute).
    CanAttackOpponentsAsThoughHaste,
    /// Matching creatures can attack players (optionally only players who attacked the source's
    /// controller during their last turn) as though those creatures didn't have defender
    /// (CR 508.1a, e.g. Weathered Sentinels).
    CanAttackPlayersAsThoughNoDefender { attacked_controller_last_turn: bool },
    /// Matching creatures can block attackers matching `filter` as though the blocker had `keyword`
    /// (CR 509.1a, e.g. Dragon Hunter blocking Dragons as though it had reach).
    CanBlockAsThoughKeyword {
        filter: Box<crate::program::ObjectFilter>,
        keyword: super::KeywordAbility,
    },
    /// Matching creatures with negative power assign combat damage as though their power were
    /// positive (CR 510.1a, e.g. Loot, the Anomaly).
    AssignCombatDamageAsPositivePower,
}

/// Target player for [`CombatTargetRule::MustAttackPlayer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MustAttackPlayerTarget {
    /// An opponent of the attacker's controller with the highest life total (Galactus, Devourer of Worlds).
    OpponentWithMostLife,
    /// The controller of the permanent the rule's source is attached to (Public Enemy).
    AttachedController,
    /// A player noted during the draft for cards with the source's name (Cogwork Tracker).
    DraftNotedPlayer,
}

impl StaticContinuousAbility {
    /// The printed identity is independent of the effect's operating zone.
    #[must_use]
    pub fn id(&self) -> StaticAbilityId {
        match self {
            Self::Battlefield { id, .. }
            | Self::CharacteristicDefining { id, .. }
            | Self::CostModifier { id, .. }
            | Self::CastPermission { id, .. }
            | Self::DamageRule { id, .. }
            | Self::DrawRule { id, .. }
            | Self::UntapRule { id, .. }
            | Self::Restriction { id, .. }
            | Self::Modifier { id, .. }
            | Self::CommandZoneActive { id, .. }
            | Self::PregameRule { id, .. }
            | Self::SupplementalRule { id, .. }
            | Self::Companion { id, .. }
            | Self::CommanderDeckRule { id, .. }
            | Self::DeckMaxCopies { id, .. }
            | Self::AlternativePowerCost { id, .. }
            | Self::PayLifeAsManaAbility { id, .. }
            | Self::DynamicCardCopy { id, .. }
            | Self::AsYouCascade { id, .. }
            | Self::GraveyardCountAsNamed { id, .. }
            | Self::ZoneEntryProhibition { id, .. }
            | Self::EventReplacement { id, .. }
            | Self::ManaReplacement { id, .. }
            | Self::PlayerKeywordGrant { id, .. }
            | Self::ControlChangeProhibition { id, .. }
            | Self::IgnoreOpponentsPlayerHexproof { id }
            | Self::ManaSpendConversion { id, .. }
            | Self::IgnorableStatic { id, .. }
            | Self::AsBecomesAttachedChoice { id, .. }
            | Self::AdditionalVotes { id, .. }
            | Self::CombatTargetRule { id, .. }
            | Self::FlexibleCombatDamage { id, .. }
            | Self::MustTargetFilter { id, .. }
            | Self::OpponentEffectProhibition { id, .. }
            | Self::CountersRemainOnZoneChange { id, .. }
            | Self::CostSacrificeRestriction { id, .. }
            | Self::CastTargetRestriction { id, .. } => *id,
        }
    }

    /// Assign an identity within the combined text of a merged permanent.
    pub(crate) fn with_component_id(mut self, new_id: StaticAbilityId) -> Self {
        match &mut self {
            Self::Battlefield { id, .. }
            | Self::CharacteristicDefining { id, .. }
            | Self::CostModifier { id, .. }
            | Self::CastPermission { id, .. }
            | Self::DamageRule { id, .. }
            | Self::DrawRule { id, .. }
            | Self::UntapRule { id, .. }
            | Self::Restriction { id, .. }
            | Self::Modifier { id, .. }
            | Self::CommandZoneActive { id, .. }
            | Self::PregameRule { id, .. }
            | Self::SupplementalRule { id, .. }
            | Self::Companion { id, .. }
            | Self::CommanderDeckRule { id, .. }
            | Self::DeckMaxCopies { id, .. }
            | Self::AlternativePowerCost { id, .. }
            | Self::PayLifeAsManaAbility { id, .. }
            | Self::DynamicCardCopy { id, .. }
            | Self::AsYouCascade { id, .. }
            | Self::GraveyardCountAsNamed { id, .. }
            | Self::ZoneEntryProhibition { id, .. }
            | Self::EventReplacement { id, .. }
            | Self::ManaReplacement { id, .. }
            | Self::PlayerKeywordGrant { id, .. }
            | Self::ControlChangeProhibition { id, .. }
            | Self::IgnoreOpponentsPlayerHexproof { id }
            | Self::ManaSpendConversion { id, .. }
            | Self::IgnorableStatic { id, .. }
            | Self::AsBecomesAttachedChoice { id, .. }
            | Self::AdditionalVotes { id, .. }
            | Self::CombatTargetRule { id, .. }
            | Self::FlexibleCombatDamage { id, .. }
            | Self::MustTargetFilter { id, .. }
            | Self::OpponentEffectProhibition { id, .. }
            | Self::CountersRemainOnZoneChange { id, .. }
            | Self::CostSacrificeRestriction { id, .. }
            | Self::CastTargetRestriction { id, .. } => *id = new_id,
        }
        self
    }

    /// Whether this static ability requires a permanent program definition (rejected on instant/sorcery spells).
    #[must_use]
    pub(crate) fn requires_permanent(&self) -> bool {
        match self {
            Self::CharacteristicDefining { .. }
            | Self::CommandZoneActive { .. }
            | Self::PregameRule { .. }
            | Self::SupplementalRule { .. }
            | Self::Companion { .. }
            | Self::CommanderDeckRule { .. }
            | Self::DeckMaxCopies { .. }
            | Self::AlternativePowerCost { .. }
            | Self::PayLifeAsManaAbility { .. }
            | Self::GraveyardCountAsNamed { .. }
            | Self::CountersRemainOnZoneChange { .. }
            | Self::CastTargetRestriction { .. }
            | Self::Modifier {
                rule: StaticModifierRule::TabletopHonorStaticRule { .. },
                ..
            } => false,
            Self::Battlefield {
                selector, parts, ..
            } if selector.controller == super::ControllerSelector::SourceItself
                && !parts.0.is_empty()
                && parts
                    .0
                    .iter()
                    .all(|part| matches!(part, StaticPart::Abilities(_))) =>
            {
                false
            }
            Self::Battlefield { .. }
            | Self::DynamicCardCopy { .. }
            | Self::UntapRule { .. }
            | Self::DamageRule { .. }
            | Self::EventReplacement { .. }
            | Self::ManaReplacement { .. }
            | Self::ZoneEntryProhibition { .. }
            | Self::PlayerKeywordGrant { .. }
            | Self::ControlChangeProhibition { .. }
            | Self::IgnoreOpponentsPlayerHexproof { .. }
            | Self::ManaSpendConversion { .. }
            | Self::IgnorableStatic { .. }
            | Self::AsYouCascade { .. }
            | Self::AsBecomesAttachedChoice { .. }
            | Self::AdditionalVotes { .. }
            | Self::CombatTargetRule { .. }
            | Self::FlexibleCombatDamage { .. }
            | Self::MustTargetFilter { .. }
            | Self::OpponentEffectProhibition { .. }
            | Self::CostSacrificeRestriction { .. } => true,
            Self::CostModifier { modifier, .. } => !matches!(
                modifier,
                SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { .. }
                    | SpellCostModifier::HighManaValueProtected { .. }
                    | SpellCostModifier::AdditionalExtraCost {
                        self_only: true,
                        is_activation: false,
                        ..
                    }
            ),
            Self::CastPermission { permission, .. } => !matches!(
                permission,
                CastPermissionRule::GraveyardCreatureCast
                    | CastPermissionRule::GraveyardSelfConditional { .. }
                    | CastPermissionRule::ExileSelfConditional { .. }
                    | CastPermissionRule::ColorlessHandSpellsHaveCascade { .. }
                    | CastPermissionRule::GrantSpellCascade { .. }
                    | CastPermissionRule::ControllerSpellsCannotBeCountered(_)
                    | CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(_)
                    | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(_)
                    | CastPermissionRule::AllSpellsAndAbilitiesCannotBeCountered
            ),
            Self::DrawRule { rule, .. } => matches!(
                rule,
                StaticDrawRule::NoMaximumHandSize
                    | StaticDrawRule::AllPlayersNoMaximumHandSize
                    | StaticDrawRule::MaxHandSize(_)
                    | StaticDrawRule::MaxHandSizeExpr { .. }
            ),
            Self::Restriction { rule, .. } => !matches!(
                rule,
                StaticRestriction::ProhibitLifeAndCreatureCosts(_)
                    | StaticRestriction::ProhibitOpponentsCausingSacrifice
            ),
            Self::Modifier { rule, .. } => {
                !matches!(rule, StaticModifierRule::AdditionalBlockWhileMonarch)
            }
        }
    }

    /// Whether this static ability is admitted in `Program::additional_battlefield_abilities`.
    #[must_use]
    pub fn allowed_as_additional(&self) -> bool {
        matches!(
            self,
            Self::Battlefield { .. }
                | Self::CharacteristicDefining { .. }
                | Self::CostModifier { .. }
                | Self::CastPermission {
                    permission: CastPermissionRule::Flash { .. }
                        | CastPermissionRule::GraveyardCreatureCast
                        | CastPermissionRule::GraveyardLandPlay
                        | CastPermissionRule::SubtypeSpellsHaveReplicate(_)
                        | CastPermissionRule::GraveyardSubtypeEncore(_)
                        | CastPermissionRule::SeeLibraryTop { .. }
                        | CastPermissionRule::AllPlayersRevealLibraryTop
                        | CastPermissionRule::PlayWithTopOnForeheadRevealedToOthers
                        | CastPermissionRule::RevealHands { .. }
                        | CastPermissionRule::PlayLibraryTop(_)
                        | CastPermissionRule::PlayLibraryTopMatching { .. }
                        | CastPermissionRule::AdditionalLandPlays(_)
                        | CastPermissionRule::AllPlayersAdditionalLandPlays(_)
                        | CastPermissionRule::PlayersWithNamedChoiceAdditionalLandPlays { .. }
                        | CastPermissionRule::SuspendFromHandAtManaValue { .. }
                        | CastPermissionRule::UnlimitedLandPlays { .. }
                        | CastPermissionRule::ControllerSpellsCannotBeCountered(_)
                        | CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(_)
                        | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(_)
                        | CastPermissionRule::AllSpellsAndAbilitiesCannotBeCountered
                        | CastPermissionRule::LookAtSourceExiledCards
                        | CastPermissionRule::LookAtFaceDown { .. }
                        | CastPermissionRule::TapFilterForMana { .. }
                        | CastPermissionRule::GraveyardMatching { .. }
                        | CastPermissionRule::GraveyardSelfConditional { .. }
                        | CastPermissionRule::ExileSelfConditional { .. }
                        | CastPermissionRule::ExileMatching { .. }
                        | CastPermissionRule::GrantSpellKeyword { .. }
                        | CastPermissionRule::GrantSpellAbility { .. }
                        | CastPermissionRule::GrantSpellCascade { .. }
                        | CastPermissionRule::PlayLibraryTopFiltered { .. }
                        | CastPermissionRule::GraveyardMatchingOwnTurn { .. }
                        | CastPermissionRule::ExileMatchingExt { .. }
                        | CastPermissionRule::ZoneCastExt(_)
                        | CastPermissionRule::LoyaltyAsInstant { .. },
                    ..
                }
                | Self::DamageRule { .. }
                | Self::EventReplacement { .. }
                | Self::ZoneEntryProhibition { .. }
                | Self::PlayerKeywordGrant { .. }
                | Self::ControlChangeProhibition { .. }
                | Self::IgnoreOpponentsPlayerHexproof { .. }
                | Self::ManaSpendConversion { .. }
                | Self::IgnorableStatic { .. }
                | Self::AsBecomesAttachedChoice { .. }
                | Self::AdditionalVotes { .. }
                | Self::CombatTargetRule { .. }
                | Self::FlexibleCombatDamage { .. }
                | Self::MustTargetFilter { .. }
                | Self::OpponentEffectProhibition { .. }
                | Self::CountersRemainOnZoneChange { .. }
                | Self::CostSacrificeRestriction { .. }
                | Self::CastTargetRestriction { .. }
                | Self::DeckMaxCopies { .. }
                | Self::AlternativePowerCost { .. }
                | Self::PayLifeAsManaAbility { .. }
                | Self::DynamicCardCopy { .. }
                | Self::AsYouCascade { .. }
                | Self::PregameRule { .. }
                | Self::SupplementalRule { .. }
                | Self::GraveyardCountAsNamed { .. }
                | Self::DrawRule {
                    rule: StaticDrawRule::NoMaximumHandSize
                        | StaticDrawRule::AllPlayersNoMaximumHandSize
                        | StaticDrawRule::MaxHandSize(_)
                        | StaticDrawRule::MaxHandSizeExpr { .. }
                        | StaticDrawRule::OpponentsAtMostOne
                        | StaticDrawRule::PlayersAtMostOne
                        | StaticDrawRule::SkipControllerDrawStep
                        | StaticDrawRule::DrawDuringOpponentsDrawStep
                        | StaticDrawRule::DrawDuringOtherPlayersDrawStep
                        | StaticDrawRule::DrawFromBottom
                        | StaticDrawRule::DrawFromAnywhereInLibrary
                        | StaticDrawRule::RevealEachCardDrawn { .. }
                        | StaticDrawRule::ModifyDraw { .. }
                        | StaticDrawRule::EmptyDrawPutCounters { .. }
                        | StaticDrawRule::PlayersCannotDraw
                        | StaticDrawRule::OpponentsCannotDraw
                        | StaticDrawRule::RevealFirstCardDrawn { .. },
                    ..
                }
                | Self::UntapRule { .. }
                | Self::Restriction {
                    rule: StaticRestriction::CombatRequiresCityBlessing
                        | StaticRestriction::PreventLoyaltyActivations
                        | StaticRestriction::PreventCategoryActivations(_)
                        | StaticRestriction::SchemesCantBeSetInMotion
                        | StaticRestriction::PreventArtifactActivations
                        | StaticRestriction::PreventControlledTransform { .. }
                        | StaticRestriction::ProhibitLifeAndCreatureCosts(_)
                        | StaticRestriction::ProhibitOpponentsCausingSacrifice
                        | StaticRestriction::OpponentsCannotGainLife
                        | StaticRestriction::PlayersCannotGainLife
                        | StaticRestriction::EnchantedPlayerCannotGainLife
                        | StaticRestriction::CantPlayFromHand(_)
                        | StaticRestriction::DefendingPlayerCantCastSpells
                        | StaticRestriction::OthersEnterTapped(_)
                        | StaticRestriction::OthersEnterTappedAndAttacking { .. }
                        | StaticRestriction::PreventMatchingActivations { .. }
                        | StaticRestriction::PreventMatchingManaActivations { .. }
                        | StaticRestriction::PreventMatchingNonManaActivations { .. }
                        | StaticRestriction::IgnoreOpponentsHexproof { .. }
                        | StaticRestriction::ActivateAbilitiesAsThoughHaste(_)
                        | StaticRestriction::PreventGraveyardTargeting
                        | StaticRestriction::CannotBeSacrificed(_)
                        | StaticRestriction::CantBeBeamedUp(_)
                        | StaticRestriction::CantBeBeamedUpForGranted(_)
                        | StaticRestriction::TriggeredAbilitiesCantCauseSacrificeOrExile { .. }
                        | StaticRestriction::ControllerEffectsCantAffect { .. }
                        | StaticRestriction::CantLoseForEmptyLibrary { .. }
                        | StaticRestriction::CannotBeUntapped(_)
                        | StaticRestriction::CantBeTargetedBy { .. }
                        | StaticRestriction::CantBeTargetedByExtended { .. }
                        | StaticRestriction::ControllerOneSpellPerTurn
                        | StaticRestriction::OpponentsOneSpellPerTurn
                        | StaticRestriction::OpponentsCantCastDuringCombat
                        | StaticRestriction::OpponentsSorceryOnly
                        | StaticRestriction::ControllerLifeTotalCantChange { .. }
                        | StaticRestriction::PlayersCantSearchLibraries(_)
                        | StaticRestriction::PlayersCantCycle(_)
                        | StaticRestriction::CantSpendManaToCastSelf
                        | StaticRestriction::DontDieForZeroLoyalty(_)
                        | StaticRestriction::SkipStep { .. }
                        | StaticRestriction::RestrictOpponentsDuringOwnTurn
                        | StaticRestriction::RestrictGraveyardAndLibrary
                        | StaticRestriction::ControllerHasHexproof
                        | StaticRestriction::ControllerHasShroud
                        | StaticRestriction::ControllerCantLoseOpponentsCantWin
                        | StaticRestriction::ControllerCantLoseGame
                        | StaticRestriction::ControllerCantLoseForZeroLife
                        | StaticRestriction::ControllerCantWinOpponentsCantLose
                        | StaticRestriction::CantPlayLands { .. }
                        | StaticRestriction::CantVentureMoreThanOncePerTurn(_)
                        | StaticRestriction::PreventCounters { .. }
                        | StaticRestriction::OneSpellPerTurn
                        | StaticRestriction::SuppressEntersTriggers { .. }
                        | StaticRestriction::SuppressDiesTriggers { .. }
                        | StaticRestriction::ProhibitCasting { .. }
                        | StaticRestriction::EnterUntapped(_)
                        | StaticRestriction::ProhibitEntering(_)
                        | StaticRestriction::FlashSacrificeAtCleanup,
                    ..
                }
                | Self::Modifier {
                    rule: StaticModifierRule::IgnoreLegendForSelector(_)
                        | StaticModifierRule::IgnoreLegendRule
                        | StaticModifierRule::StateBasedActionsDontApply { .. }
                        | StaticModifierRule::UntilEndOfTurnEffectsDontEnd
                        | StaticModifierRule::StackIsFifo
                        | StaticModifierRule::ReverseTurnPhases
                        | StaticModifierRule::ReverseTurnOrder
                        | StaticModifierRule::TokensBecomeCards { .. }
                        | StaticModifierRule::ObjectsAreTokens(_)
                        | StaticModifierRule::ModifyDieRollResult { .. }
                        | StaticModifierRule::DoubleDoublingEffects
                        | StaticModifierRule::YouAreStartingPlayer
                        | StaticModifierRule::ChooseAnyNumberOfModes { .. }
                        | StaticModifierRule::HasAllCardNames(_)
                        | StaticModifierRule::MayChooseSelfWhileSearchingLibrary
                        | StaticModifierRule::ChecklistNodes { .. }
                        | StaticModifierRule::HasTextBoxOfExiledWithSelf(_)
                        | StaticModifierRule::GraveyardCreaturesCanAttackAndBlock(_)
                        | StaticModifierRule::CanBlockOrBeBlockedOnlyBy { .. }
                        | StaticModifierRule::TopOfLibraryAlsoOnBattlefield(_)
                        | StaticModifierRule::CombatDamageUsesTheStack
                        | StaticModifierRule::SequentialPhases
                        | StaticModifierRule::CanAttackDuringOpponentsTurns(_)
                        | StaticModifierRule::CountsAsMultipleObjects { .. }
                        | StaticModifierRule::PartyIsAlwaysFull
                        | StaticModifierRule::AllGraveyardsAreAlsoYours
                        | StaticModifierRule::TopOfLibraryIsFoodToken
                        | StaticModifierRule::CountersAreAlsoPredefinedTokens { .. }
                        | StaticModifierRule::ObjectsAreMonoAndContinuous(_)
                        | StaticModifierRule::YouChooseAllTargets
                        | StaticModifierRule::MakeAllChoicesFor(_)
                        | StaticModifierRule::TargetsChosenRandomly(_)
                        | StaticModifierRule::SwapCoinFlipWithD20
                        | StaticModifierRule::SwapD20WithCoinFlip
                        | StaticModifierRule::TapToRerollDie(_)
                        | StaticModifierRule::TapToModifyDieRoll { .. }
                        | StaticModifierRule::UninstallDieResultToReplaceRoll
                        | StaticModifierRule::CastFromGraveyardLifeLossManaOnly
                        | StaticModifierRule::AdditionalCardPlay { .. }
                        | StaticModifierRule::DayNightMarkerRule
                        | StaticModifierRule::ChecklistCardTypes(_)
                        | StaticModifierRule::ChecklistObjective { .. }
                        | StaticModifierRule::GrantAdventureToHandCards { .. }
                        | StaticModifierRule::RansomCost { .. }
                        | StaticModifierRule::ToughnessBecomesLoyalty(_)
                        | StaticModifierRule::ShareAttachmentsWith(_)
                        | StaticModifierRule::ShareCountersAndStickersWith(_)
                        | StaticModifierRule::MayChooseNotToUntapWithEffect { .. }
                        | StaticModifierRule::MayEnterStuckTo { .. }
                        | StaticModifierRule::MayActivateAbilitiesFromHand { .. }
                        | StaticModifierRule::CantCastSource { .. }
                        | StaticModifierRule::ConsumesAndConfusesEnchantedCreature
                        | StaticModifierRule::ChangeAllChosenNumberInstancesInText
                        | StaticModifierRule::EntersAsCopyOfXDifferentCreatures
                        | StaticModifierRule::WhileSearchingLibraryAction { .. }
                        | StaticModifierRule::SupplementalVariantRule { .. }
                        | StaticModifierRule::TabletopHonorStaticRule { .. }
                        | StaticModifierRule::AttachmentRestriction(_)
                        | StaticModifierRule::ThresholdDesignation(_)
                        | StaticModifierRule::DoublePlacedCounters
                        | StaticModifierRule::DoubleActorPlacedCounters
                        | StaticModifierRule::DoubleCreatedTokens
                        | StaticModifierRule::DevotionBonus(_)
                        | StaticModifierRule::NotLegendaryIfToken
                        | StaticModifierRule::DamageAsThoughWither
                        | StaticModifierRule::AttackingPlayerChoosesBlockers
                        | StaticModifierRule::AssignAttackerCombatDamage { .. }
                        | StaticModifierRule::AsFilterEntersBecome { .. }
                        | StaticModifierRule::DiscardFromHandAnyTimeAsInstant
                        | StaticModifierRule::PayLifeInsteadOfManaSymbol { .. }
                        | StaticModifierRule::DamageToControllerAsInfect
                        | StaticModifierRule::UnspentManaLossCausesLifeLoss
                        | StaticModifierRule::ActivateExhaustAsThoughNotActivated
                        | StaticModifierRule::GainLifeFromRadiation
                        | StaticModifierRule::AdditionalSelfPlusOneCounter
                        | StaticModifierRule::OtherCreaturesEnterWithSourceCounters
                        | StaticModifierRule::OthersEnterWithCounters { .. }
                        | StaticModifierRule::OthersEnterWithCountersExpr { .. }
                        | StaticModifierRule::OthersEnterWithCopyOfEachCounterKindOnSelf { .. }
                        | StaticModifierRule::ModifyCounters { .. }
                        | StaticModifierRule::HalveOpponentCounters
                        | StaticModifierRule::HalveTokens { .. }
                        | StaticModifierRule::AllPlayersAddMana
                        | StaticModifierRule::IgnoreSorceryActivationRestriction { .. }
                        | StaticModifierRule::ExileSelfIfWouldLeaveBattlefield
                        | StaticModifierRule::PlayerIsSubtype { .. }
                        | StaticModifierRule::ModifyTokens { .. }
                        | StaticModifierRule::ModifyTokenSubtype { .. }
                        | StaticModifierRule::BonusTokenOnCreate { .. }
                        | StaticModifierRule::ModifyLifeGain { .. }
                        | StaticModifierRule::ConditionalModifyLifeGain { .. }
                        | StaticModifierRule::MaximumLifeTotal { .. }
                        | StaticModifierRule::RetainMana { .. }
                        | StaticModifierRule::ConvertUnspentMana(_)
                        | StaticModifierRule::ModifyTokensFiltered { .. }
                        | StaticModifierRule::BonusTokenFiltered { .. }
                        | StaticModifierRule::StealCreatedTokens { .. }
                        | StaticModifierRule::CrewAndSaddlePowerBonus { .. }
                        | StaticModifierRule::ModifyMaxHandSize { .. }
                        | StaticModifierRule::ActivatedAbilityCost { .. }
                        | StaticModifierRule::BecomesDayIfNeither
                        | StaticModifierRule::ExtraEntryLoyalty
                        | StaticModifierRule::AdditionalCreatureDeathTrigger
                        | StaticModifierRule::AdditionalTrigger(_)
                        | StaticModifierRule::SpendManaAsAnyColor { .. },
                    ..
                }
        )
    }

    /// Rewrite printed color words in this static ability (CR 612.2 / Layer 3).
    /// Colored mana symbols (`ManaCost` / `ManaType`) are NOT changed by color-word text effects.
    pub(crate) fn rewrite_color_word_in_rule(
        &mut self,
        from: Option<super::Color>,
        to: super::Color,
    ) {
        let rewrite_color_set = |set: &mut BTreeSet<super::Color>| match from {
            Some(f) => {
                if set.remove(&f) {
                    set.insert(to);
                }
            }
            None => {
                if !set.is_empty() {
                    set.clear();
                    set.insert(to);
                }
            }
        };
        let rewrite_color = |c: &mut super::Color| match from {
            Some(f) => {
                if *c == f {
                    *c = to;
                }
            }
            None => *c = to,
        };
        let mana_type_to_color = |mt: ManaType| match mt {
            ManaType::White => Some(super::Color::White),
            ManaType::Blue => Some(super::Color::Blue),
            ManaType::Black => Some(super::Color::Black),
            ManaType::Red => Some(super::Color::Red),
            ManaType::Green => Some(super::Color::Green),
            ManaType::Colourless => None,
        };
        match self {
            Self::CostModifier { modifier, .. } => match modifier {
                SpellCostModifier::Discount { matching, .. }
                | SpellCostModifier::Increase { matching, .. }
                | SpellCostModifier::IncreaseMana { matching, .. }
                | SpellCostModifier::DiscountMana { matching, .. }
                | SpellCostModifier::DiscountHalfGeneric { matching, .. } => {
                    matching.object.rewrite_color_word(from, to);
                }
                SpellCostModifier::FirstSpellRule { filter, .. }
                | SpellCostModifier::AlternativeForMatching { filter, .. }
                | SpellCostModifier::AlternativeForMatchingWithRider { filter, .. } => {
                    filter.object.rewrite_color_word(from, to);
                }
                SpellCostModifier::OptionalPayLifeColorDiscount {
                    filter,
                    color,
                    only_reduce_color,
                    ..
                } => {
                    filter.rewrite_color_word(from, to);
                    if let Some(base_color) =
                        only_reduce_color.or_else(|| mana_type_to_color(*color))
                    {
                        let mut rewritten = base_color;
                        rewrite_color(&mut rewritten);
                        *only_reduce_color = Some(rewritten);
                    }
                }
                SpellCostModifier::AdditionalExtraCost { filter, .. }
                | SpellCostModifier::OptionalVariableManaForCounters { filter, .. } => {
                    filter.rewrite_color_word(from, to);
                }
                _ => {}
            },
            Self::CastPermission { permission, .. } => match permission {
                CastPermissionRule::Flash { matching, .. }
                | CastPermissionRule::GrantSpellKeyword { matching, .. }
                | CastPermissionRule::GrantSpellCascade { matching, .. } => {
                    matching.object.rewrite_color_word(from, to);
                }
                CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(matching)
                | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(matching) => {
                    matching.object.rewrite_color_word(from, to);
                }
                CastPermissionRule::PlayLibraryTopMatching { filter, .. }
                | CastPermissionRule::PlayLibraryTopFiltered { filter, .. }
                | CastPermissionRule::GraveyardMatching { filter, .. }
                | CastPermissionRule::GraveyardMatchingOwnTurn { filter, .. }
                | CastPermissionRule::ExileMatching { filter, .. }
                | CastPermissionRule::ExileMatchingExt { filter, .. } => {
                    filter.rewrite_color_word(from, to);
                }
                _ => {}
            },
            Self::Battlefield {
                selector, parts, ..
            } => {
                match (&mut selector.color, from) {
                    (super::ColorFilter::Has(c) | super::ColorFilter::Lacks(c), Some(f))
                        if *c == f =>
                    {
                        *c = to;
                    }
                    (super::ColorFilter::Has(c) | super::ColorFilter::Lacks(c), None) => {
                        *c = to;
                    }
                    (super::ColorFilter::AnyOf(m) | super::ColorFilter::LacksAll(m), Some(f)) => {
                        if (*m & f.bit()) != 0 {
                            *m &= !f.bit();
                            *m |= to.bit();
                        }
                    }
                    (super::ColorFilter::AnyOf(m) | super::ColorFilter::LacksAll(m), None)
                        if *m != 0 =>
                    {
                        *m = to.bit();
                    }
                    _ => {}
                }
                let rewrite_prot_kws = |kws: &mut BTreeSet<super::KeywordAbility>| {
                    let prot_kw = |c: super::Color| match c {
                        super::Color::White => super::KeywordAbility::ProtectionFromWhite,
                        super::Color::Blue => super::KeywordAbility::ProtectionFromBlue,
                        super::Color::Black => super::KeywordAbility::ProtectionFromBlack,
                        super::Color::Red => super::KeywordAbility::ProtectionFromRed,
                        super::Color::Green => super::KeywordAbility::ProtectionFromGreen,
                    };
                    match from {
                        Some(f) => {
                            if kws.remove(&prot_kw(f)) {
                                kws.insert(prot_kw(to));
                            }
                        }
                        None => {
                            let mut any = false;
                            for c in [
                                super::Color::White,
                                super::Color::Blue,
                                super::Color::Black,
                                super::Color::Red,
                                super::Color::Green,
                            ] {
                                if c != to && kws.remove(&prot_kw(c)) {
                                    any = true;
                                }
                            }
                            if any {
                                kws.insert(prot_kw(to));
                            }
                        }
                    }
                };
                for part in &mut parts.0 {
                    match part {
                        StaticPart::Color(
                            super::ColorOperation::Add(super::StaticColorOperand::Literal(colors))
                            | super::ColorOperation::Remove(super::StaticColorOperand::Literal(
                                colors,
                            ))
                            | super::ColorOperation::Set(super::StaticColorOperand::Literal(colors)),
                        ) => {
                            rewrite_color_set(colors);
                        }
                        StaticPart::Abilities(change) => {
                            rewrite_prot_kws(&mut change.granted_keywords);
                            rewrite_prot_kws(&mut change.removed_keywords);
                            rewrite_prot_kws(&mut change.suppressed_keywords);
                        }
                        _ => {}
                    }
                }
            }
            Self::DamageRule { rule, .. } => match rule {
                StaticDamageRule::ModifyDamage {
                    source, recipient, ..
                } => {
                    if let Some(filter) = source {
                        filter.rewrite_color_word(from, to);
                    }
                    if let StaticDamageRecipient::MatchingPermanent(filter)
                    | StaticDamageRecipient::MatchingPermanentOrPlayer {
                        permanent: filter,
                        ..
                    } = recipient
                    {
                        filter.rewrite_color_word(from, to);
                    }
                }
                StaticDamageRule::RedirectDamage {
                    source, from: rec, ..
                } => {
                    if let Some(filter) = source {
                        filter.rewrite_color_word(from, to);
                    }
                    if let StaticDamageRecipient::MatchingPermanent(filter)
                    | StaticDamageRecipient::MatchingPermanentOrPlayer {
                        permanent: filter,
                        ..
                    } = rec
                    {
                        filter.rewrite_color_word(from, to);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type_in_rule(&mut self, change: CreatureTypeTextChange) {
        let word = |kind: &mut CreatureTypeId| {
            if *kind == change.from {
                *kind = change.to;
            }
        };
        match self {
            Self::CostModifier { modifier, .. } => match modifier {
                SpellCostModifier::Discount {
                    matching, amount, ..
                } => {
                    matching.rewrite_creature_type(change.from, change.to);
                    if let SpellDiscount::Dynamic(expr) = amount {
                        expr.rewrite_creature_type(change.from, change.to);
                    }
                }
                SpellCostModifier::Increase { matching, .. }
                | SpellCostModifier::IncreaseMana { matching, .. } => {
                    matching.rewrite_creature_type(change.from, change.to);
                }
                SpellCostModifier::DiscountMana {
                    matching, scale, ..
                } => {
                    matching.rewrite_creature_type(change.from, change.to);
                    if let Some(expr) = scale {
                        expr.rewrite_creature_type(change.from, change.to);
                    }
                }
                SpellCostModifier::FirstSpellRule { filter, .. }
                | SpellCostModifier::AlternativeForMatching { filter, .. }
                | SpellCostModifier::AlternativeForMatchingWithRider { filter, .. } => {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { subtype, .. }
                | SpellCostModifier::FreeSubtypeCreatureSpells(subtype) => word(subtype),
                _ => {}
            },
            Self::CastPermission { permission, .. } => match permission {
                CastPermissionRule::Flash { matching, .. } => {
                    matching.rewrite_creature_type(change.from, change.to);
                }
                CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(matching)
                | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(matching) => {
                    matching.rewrite_creature_type(change.from, change.to);
                }
                CastPermissionRule::PlayLibraryTopMatching { filter, .. }
                | CastPermissionRule::PlayLibraryTopFiltered { filter, .. }
                | CastPermissionRule::GraveyardMatching { filter, .. }
                | CastPermissionRule::GraveyardMatchingOwnTurn { filter, .. }
                | CastPermissionRule::ExileMatching { filter, .. }
                | CastPermissionRule::ExileMatchingExt { filter, .. } => {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                CastPermissionRule::GrantSpellKeyword { matching, .. }
                | CastPermissionRule::GrantSpellCascade { matching, .. } => {
                    matching.rewrite_creature_type(change.from, change.to);
                }
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition } => {
                    condition.rewrite_creature_type(change.from, change.to);
                }
                CastPermissionRule::SubtypeSpellsHaveReplicate(subtype)
                | CastPermissionRule::GraveyardSubtypeEncore(subtype) => word(subtype),
                _ => {}
            },
            Self::DamageRule { rule, .. } => match rule {
                StaticDamageRule::ReplaceSubtypeCombatWithMill(subtype) => word(subtype),
                StaticDamageRule::ModifyDamage {
                    source,
                    recipient,
                    op,
                    ..
                } => {
                    if let Some(filter) = source {
                        filter.rewrite_creature_type(change.from, change.to);
                    }
                    if let StaticDamageRecipient::MatchingPermanent(filter)
                    | StaticDamageRecipient::MatchingPermanentOrPlayer {
                        permanent: filter,
                        ..
                    } = recipient
                    {
                        filter.rewrite_creature_type(change.from, change.to);
                    }
                    match op {
                        StaticDamageOp::AddExpr(expr)
                        | StaticDamageOp::FloorToExpr(expr)
                        | StaticDamageOp::PreventUpToExpr(expr) => {
                            expr.rewrite_creature_type(change.from, change.to);
                        }
                        StaticDamageOp::ReplaceWithBody(body) => {
                            crate::characteristics::text::rewrite_executable_body(body, change);
                        }
                        _ => {}
                    }
                }
                StaticDamageRule::RedirectDamage { source, from, .. } => {
                    if let Some(filter) = source {
                        filter.rewrite_creature_type(change.from, change.to);
                    }
                    if let StaticDamageRecipient::MatchingPermanent(filter)
                    | StaticDamageRecipient::MatchingPermanentOrPlayer {
                        permanent: filter,
                        ..
                    } = from
                    {
                        filter.rewrite_creature_type(change.from, change.to);
                    }
                }
                _ => {}
            },
            Self::EventReplacement {
                event,
                condition,
                action,
                ..
            } => {
                if let Some(cond) = condition {
                    crate::characteristics::text::static_source_condition(change, cond);
                }
                if let ReplaceableEvent::Explore { filter }
                | ReplaceableEvent::AssembleContraption { filter }
                | ReplaceableEvent::Connive { filter }
                | ReplaceableEvent::Untap { filter, .. }
                | ReplaceableEvent::Destroy { filter }
                | ReplaceableEvent::LeavesBattlefield { filter }
                | ReplaceableEvent::CyclingDraw { filter, .. } = event
                {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                match action {
                    StaticReplacementAction::ModifyAmount { add, .. } => {
                        add.rewrite_creature_type(change.from, change.to);
                    }
                    StaticReplacementAction::ReplaceWithBody { body, .. } => {
                        crate::characteristics::text::rewrite_executable_body(body, change);
                    }
                    StaticReplacementAction::Skip
                    | StaticReplacementAction::RollExtraDieIgnoreLowest
                    | StaticReplacementAction::RollExtraDieIgnoreHighest
                    | StaticReplacementAction::RollExtraDieIgnoreChosen
                    | StaticReplacementAction::PlaneswalkLookReorder { .. }
                    | StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                    | StaticReplacementAction::ModifyDieRollResult { .. }
                    | StaticReplacementAction::RerollDieResult { .. }
                    | StaticReplacementAction::RollMultipleDiceTakeTotal { .. }
                    | StaticReplacementAction::EnterUnderRuleController
                    | StaticReplacementAction::EnterThenSacrificeExcess { .. }
                    | StaticReplacementAction::RemoveAllMarkedDamage
                    | StaticReplacementAction::ExileAndPlayWithoutPaying
                    | StaticReplacementAction::FlipTwoCoinsIgnoreOne
                    | StaticReplacementAction::ForceCoinFlipWin { .. }
                    | StaticReplacementAction::CapPerTurn { .. }
                    | StaticReplacementAction::ExileTopInstead
                    | StaticReplacementAction::SearchTopN(_)
                    | StaticReplacementAction::ControlSearch
                    | StaticReplacementAction::NoteStatOnZoneChange { .. }
                    | StaticReplacementAction::ExileSearchedCards { .. }
                    | StaticReplacementAction::InvertToLifeLoss { .. }
                    | StaticReplacementAction::RemoveAllCountersInstead(_)
                    | StaticReplacementAction::PutCountersInstead { .. } => {}
                    StaticReplacementAction::ReplaceTokensWith { definitions, .. } => {
                        for definition in definitions {
                            definition.rewrite_creature_types(change);
                        }
                    }
                    StaticReplacementAction::ReplaceTokensWithCopyOf { donor, .. } => {
                        crate::characteristics::text::rewrite_object_query(change, donor);
                    }
                }
            }
            Self::ManaReplacement { rule, .. } => {
                if let Some(sel) = &mut rule.source_filter {
                    crate::characteristics::text::rewrite_selector_creature_type(change, sel);
                }
            }
            Self::Restriction { rule, .. } => match rule {
                StaticRestriction::ProhibitCasting {
                    filter,
                    player_condition,
                    ..
                } => {
                    filter.rewrite_creature_type(change.from, change.to);
                    if let Some(cond) = player_condition {
                        cond.rewrite_creature_type(change.from, change.to);
                    }
                }
                StaticRestriction::CantPlayLands {
                    player_condition,
                    filter,
                    ..
                } => {
                    if let Some(cond) = player_condition {
                        cond.rewrite_creature_type(change.from, change.to);
                    }
                    if let Some(f) = filter {
                        f.rewrite_creature_type(change.from, change.to);
                    }
                }
                StaticRestriction::OthersEnterTappedAndAttacking {
                    selector,
                    condition,
                } => {
                    if let Some(st) = &mut selector.creature_subtype {
                        word(st);
                    }
                    if let Some(st) = &mut selector.forbidden_creature_subtype {
                        word(st);
                    }
                    if selector.any_creature_subtypes.remove(&change.from) {
                        selector.any_creature_subtypes.insert(change.to);
                    }
                    for set in [
                        &mut selector.required_subtypes,
                        &mut selector.any_subtypes,
                        &mut selector.forbidden_subtypes,
                    ] {
                        if set.remove(&SelectorSubtype::Creature(change.from)) {
                            set.insert(SelectorSubtype::Creature(change.to));
                        }
                    }
                    if let Some(cond) = condition {
                        cond.rewrite_creature_type(change.from, change.to);
                    }
                }
                StaticRestriction::PreventMatchingActivations {
                    selector: sel,
                    player_condition,
                    ..
                }
                | StaticRestriction::PreventMatchingNonManaActivations {
                    selector: sel,
                    player_condition,
                    ..
                } => {
                    crate::characteristics::text::rewrite_selector_creature_type(change, sel);
                    if let Some(cond) = player_condition {
                        cond.rewrite_creature_type(change.from, change.to);
                    }
                }
                StaticRestriction::OthersEnterTapped(sel)
                | StaticRestriction::PreventMatchingManaActivations { selector: sel }
                | StaticRestriction::PreventControlledTransform { selector: sel, .. }
                | StaticRestriction::IgnoreOpponentsHexproof { selector: sel, .. }
                | StaticRestriction::ActivateAbilitiesAsThoughHaste(sel)
                | StaticRestriction::CannotBeSacrificed(sel)
                | StaticRestriction::CantBeBeamedUp(sel)
                | StaticRestriction::CantBeBeamedUpForGranted(sel)
                | StaticRestriction::TriggeredAbilitiesCantCauseSacrificeOrExile {
                    selector: sel,
                    ..
                }
                | StaticRestriction::CannotBeUntapped(sel)
                | StaticRestriction::CantBeTargetedBy { selector: sel, .. }
                | StaticRestriction::CantBeTargetedByExtended { selector: sel, .. }
                | StaticRestriction::EnterUntapped(sel)
                | StaticRestriction::ProhibitEntering(sel) => {
                    if let Some(st) = &mut sel.creature_subtype {
                        word(st);
                    }
                    if let Some(st) = &mut sel.forbidden_creature_subtype {
                        word(st);
                    }
                    if sel.any_creature_subtypes.remove(&change.from) {
                        sel.any_creature_subtypes.insert(change.to);
                    }
                    for set in [
                        &mut sel.required_subtypes,
                        &mut sel.any_subtypes,
                        &mut sel.forbidden_subtypes,
                    ] {
                        if set.remove(&SelectorSubtype::Creature(change.from)) {
                            set.insert(SelectorSubtype::Creature(change.to));
                        }
                    }
                }
                StaticRestriction::SuppressEntersTriggers {
                    entering, source, ..
                } => {
                    crate::characteristics::text::rewrite_selector_creature_type(change, entering);
                    if let Some(src) = source {
                        crate::characteristics::text::rewrite_selector_creature_type(change, src);
                    }
                }
                StaticRestriction::SuppressDiesTriggers { dying, source } => {
                    crate::characteristics::text::rewrite_selector_creature_type(change, dying);
                    if let Some(src) = source {
                        crate::characteristics::text::rewrite_selector_creature_type(change, src);
                    }
                }
                StaticRestriction::DontDieForZeroLoyalty(filter) => {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                _ => {}
            },
            Self::Modifier { rule, .. } => match rule {
                StaticModifierRule::IgnoreLegendForSelector(sel) => {
                    crate::characteristics::text::rewrite_selector_creature_type(change, sel);
                }
                StaticModifierRule::AttachmentRestriction(filter) => {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                StaticModifierRule::ConditionalModifyLifeGain { condition, .. } => {
                    condition.rewrite_creature_type(change.from, change.to);
                }
                StaticModifierRule::ActivatedAbilityCost { scope, scale, .. } => {
                    match scope {
                        ActivatedCostScope::PermanentFilter(filter)
                        | ActivatedCostScope::Targeting(filter)
                        | ActivatedCostScope::EquipTargeting(filter)
                        | ActivatedCostScope::GraveyardCardFilter(filter) => {
                            filter.rewrite_creature_type(change.from, change.to);
                        }
                        ActivatedCostScope::PermanentAndTargeting { source, target } => {
                            source.rewrite_creature_type(change.from, change.to);
                            target.rewrite_creature_type(change.from, change.to);
                        }
                        ActivatedCostScope::CategoryOnPermanent { source, .. } => {
                            source.rewrite_creature_type(change.from, change.to);
                        }
                        _ => {}
                    }
                    if let Some(expr) = scale {
                        expr.rewrite_creature_type(change.from, change.to);
                    }
                }
                StaticModifierRule::AdditionalTrigger(mult) => {
                    mult.event.rewrite_creature_type(change.from, change.to);
                    if let Some(sel) = &mut mult.triggering_source {
                        if let Some(st) = &mut sel.creature_subtype {
                            word(st);
                        }
                        if let Some(st) = &mut sel.forbidden_creature_subtype {
                            word(st);
                        }
                        if sel.any_creature_subtypes.remove(&change.from) {
                            sel.any_creature_subtypes.insert(change.to);
                        }
                        for set in [
                            &mut sel.required_subtypes,
                            &mut sel.any_subtypes,
                            &mut sel.forbidden_subtypes,
                        ] {
                            if set.remove(&SelectorSubtype::Creature(change.from)) {
                                set.insert(SelectorSubtype::Creature(change.to));
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Validate ordinary selectors/parts or finite self-only defining parts.
    ///
    /// # Errors
    /// Returns a typed selector, part, vocabulary or empty-definition failure.
    pub fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), CharacteristicDefinitionError> {
        let (selector, parts) = match self {
            Self::CostModifier { modifier, .. } => match modifier {
                SpellCostModifier::Discount {
                    matching, amount, ..
                } => {
                    if let SpellDiscount::Dynamic(expr) = amount {
                        expr.validate_world_expr(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::Increase {
                    matching, amount, ..
                } => {
                    if let SpellDiscount::Dynamic(expr) = amount {
                        expr.validate_world_expr(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::IncreaseMana { matching, mana, .. } => {
                    if !mana.valid() || mana.total() == 0.into() {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::DiscountMana {
                    matching,
                    mana,
                    scale,
                    ..
                } => {
                    if !mana.valid() || mana.total() == 0.into() {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    if let Some(expr) = scale {
                        expr.validate_world_expr(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::OptionalPayLifeColorDiscount { filter, .. }
                | SpellCostModifier::AdditionalExtraCost { filter, .. }
                | SpellCostModifier::OptionalVariableManaForCounters { filter, .. } => {
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::FirstSpellRule { filter, .. } => {
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::AlternativeForMatching { filter, mana, .. }
                | SpellCostModifier::AlternativeForMatchingWithRider { filter, mana, .. } => {
                    if !mana.valid() {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { subtype, .. }
                | SpellCostModifier::FreeSubtypeCreatureSpells(subtype) => {
                    return validate_subtypes(&BTreeSet::from([*subtype]), vocabulary);
                }
                SpellCostModifier::KeywordCastCost {
                    delta, set_cost, ..
                } => {
                    if *delta == 0 && set_cost.is_none() {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return Ok(());
                }
                SpellCostModifier::KeywordCastCostDynamic { per_unit, .. } => {
                    if *per_unit == 0 {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return Ok(());
                }
                SpellCostModifier::IncreaseExceptType { .. }
                | SpellCostModifier::ChosenTypeOneLessOfEachColor
                | SpellCostModifier::FreeColorlessHandSpellOnce
                | SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce
                | SpellCostModifier::NonartifactSpellsHaveImprovise
                | SpellCostModifier::HighManaValueProtected { .. }
                | SpellCostModifier::MinimumSpellCost(_) => return Ok(()),
                SpellCostModifier::DiscountHalfGeneric {
                    matching, halves, ..
                } => {
                    if *halves == 0 {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
            },
            Self::CastPermission { permission, .. } => match permission {
                CastPermissionRule::Flash { matching, .. } => {
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(matching)
                | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(matching) => {
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::PlayLibraryTopMatching { filter, .. }
                | CastPermissionRule::PlayLibraryTopFiltered { filter, .. }
                | CastPermissionRule::GraveyardMatching { filter, .. }
                | CastPermissionRule::GraveyardMatchingOwnTurn { filter, .. }
                | CastPermissionRule::ExileMatching { filter, .. }
                | CastPermissionRule::ExileMatchingExt { filter, .. } => {
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::GrantSpellKeyword { matching, .. }
                | CastPermissionRule::GrantSpellCascade { matching, .. } => {
                    return matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition } => {
                    return condition
                        .validate_world(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::SubtypeSpellsHaveReplicate(subtype)
                | CastPermissionRule::GraveyardSubtypeEncore(subtype) => {
                    return validate_subtypes(&BTreeSet::from([*subtype]), vocabulary);
                }
                CastPermissionRule::ControllerSpellsCannotBeCountered(types) => {
                    if types.is_empty() {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return Ok(());
                }
                CastPermissionRule::SeeLibraryTop { .. }
                | CastPermissionRule::AllPlayersRevealLibraryTop
                | CastPermissionRule::PlayWithTopOnForeheadRevealedToOthers
                | CastPermissionRule::RevealHands { .. }
                | CastPermissionRule::PlayLibraryTop(_)
                | CastPermissionRule::GraveyardCreatureCast
                | CastPermissionRule::GraveyardLandPlay
                | CastPermissionRule::ColorlessHandSpellsHaveCascade { .. }
                | CastPermissionRule::AdditionalLandPlays(_)
                | CastPermissionRule::AllPlayersAdditionalLandPlays(_)
                | CastPermissionRule::PlayersWithNamedChoiceAdditionalLandPlays { .. }
                | CastPermissionRule::UnlimitedLandPlays { .. }
                | CastPermissionRule::LookAtSourceExiledCards
                | CastPermissionRule::TapFilterForMana { .. }
                | CastPermissionRule::OwnerMayCastFromOpponentHand => return Ok(()),
                CastPermissionRule::LookAtFaceDown { selector, .. } => {
                    return selector.validate(vocabulary);
                }
                CastPermissionRule::CastAsThoughNamedCard {
                    filter, card_name, ..
                } => {
                    if card_name.is_empty() {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::SuspendFromHandAtManaValue { filter } => {
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                CastPermissionRule::GrantSpellAbility {
                    matching, grant, ..
                } => {
                    matching
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    if let GrantedSpellKeyword::Affinity(filter) = grant.as_ref() {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    return Ok(());
                }
                CastPermissionRule::ZoneCastExt(spec) => {
                    spec.filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    if let Some(mv) = &spec.max_mv {
                        mv.validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    return Ok(());
                }
                CastPermissionRule::LoyaltyAsInstant { selector } => {
                    if let Some(sel) = selector {
                        sel.validate(vocabulary)?;
                    }
                    return Ok(());
                }
                CastPermissionRule::AllSpellsAndAbilitiesCannotBeCountered => return Ok(()),
            },
            Self::DamageRule { rule, .. } => {
                match rule {
                    StaticDamageRule::ReplaceSubtypeCombatWithMill(subtype) => {
                        validate_subtypes(&BTreeSet::from([*subtype]), vocabulary)?;
                    }
                    StaticDamageRule::ModifyDamage {
                        source,
                        recipient,
                        op,
                        ..
                    }
                    | StaticDamageRule::ConditionalModifyDamage {
                        source,
                        recipient,
                        op,
                        ..
                    } => {
                        if let StaticDamageRule::ConditionalModifyDamage { condition, .. } = rule {
                            condition.validate_static_world(vocabulary)?;
                        }
                        if let Some(filter) = source {
                            filter
                                .validate_vocabulary(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                        if let StaticDamageRecipient::MatchingPermanent(filter)
                        | StaticDamageRecipient::MatchingPermanentOrPlayer {
                            permanent: filter,
                            ..
                        } = recipient
                        {
                            filter
                                .validate_vocabulary(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                        match op {
                            StaticDamageOp::AddExpr(expr)
                            | StaticDamageOp::FloorToExpr(expr)
                            | StaticDamageOp::PreventUpToExpr(expr) => {
                                if !expr.is_chosen_x() {
                                    expr.validate_world_condition(vocabulary).map_err(|_| {
                                        CharacteristicDefinitionError::ForeignCreatureType
                                    })?;
                                }
                            }
                            StaticDamageOp::PreventAndFollowup { mode, followup } => {
                                if matches!(mode, DamagePreventMode::UpTo(0)) {
                                    return Err(CharacteristicDefinitionError::EmptyParts);
                                }
                                if let DamagePreventFollowup::InlineBody(body) = followup {
                                    let rep_spec = crate::program::TriggerSpec::new(
                                        crate::program::TriggerEvent::PutIntoGraveyard {
                                            subject: crate::program::ObjectFilter::any(),
                                            player: crate::program::PlayerRelation::AnyParticipant,
                                            exclude_battlefield: false,
                                            from_library: false,
                                            own_turn_only: false,
                                        },
                                    );
                                    body.validate_in(
                                        vocabulary,
                                        crate::program::BodyContext::TriggerBound {
                                            condition: &rep_spec,
                                            grouping:
                                                crate::program::TriggerGrouping::EachOccurrence,
                                            bound_player: false,
                                        },
                                    )
                                    .map_err(|_| {
                                        CharacteristicDefinitionError::InvalidKeywordGrant
                                    })?;
                                    if !crate::effects::event_replacement::is_inline_replacement_body_supported(body) {
                                        return Err(
                                            CharacteristicDefinitionError::InvalidKeywordGrant,
                                        );
                                    }
                                }
                            }
                            StaticDamageOp::ReplaceWithBody(body) => {
                                let rep_spec = crate::program::TriggerSpec::new(
                                    crate::program::TriggerEvent::StepBegan {
                                        step: crate::turn::Step::Upkeep,
                                        player: crate::program::TriggerPlayerScope::Relation(
                                            crate::program::PlayerRelation::AnyParticipant,
                                        ),
                                    },
                                );
                                body.validate_in(
                                    vocabulary,
                                    crate::program::BodyContext::TriggerBound {
                                        condition: &rep_spec,
                                        grouping: crate::program::TriggerGrouping::EachOccurrence,
                                        bound_player: false,
                                    },
                                )
                                .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                                if !crate::effects::event_replacement::is_inline_replacement_body_supported(body) {
                                    return Err(CharacteristicDefinitionError::InvalidKeywordGrant);
                                }
                            }
                            _ => {}
                        }
                        if matches!(
                            op,
                            StaticDamageOp::Add(0)
                                | StaticDamageOp::Subtract(0)
                                | StaticDamageOp::Multiply(0 | 1)
                                | StaticDamageOp::PreventUpTo(0)
                                | StaticDamageOp::PreventAtMost(0)
                        ) || matches!(
                            op,
                            StaticDamageOp::AddDieRoll { sides } if sides.get() < 2
                        ) {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                    }
                    StaticDamageRule::RedirectDamage { source, from, .. } => {
                        if let Some(filter) = source {
                            filter
                                .validate_vocabulary(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                        if let StaticDamageRecipient::MatchingPermanent(filter)
                        | StaticDamageRecipient::MatchingPermanentOrPlayer {
                            permanent: filter,
                            ..
                        } = from
                        {
                            filter
                                .validate_vocabulary(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                    }
                    StaticDamageRule::MinimumLifeTotal { floor: 0, .. } => {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    _ => {}
                }
                return Ok(());
            }
            Self::ManaReplacement { rule, .. } => {
                if let Some(sel) = &rule.source_filter {
                    sel.validate(vocabulary)?;
                }
                if let ManaReplacementEffect::Multiply(factor) = rule.effect
                    && factor <= 1
                {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                if let ManaReplacementEffect::BasicLandMap(entries) = &rule.effect
                    && entries.is_empty()
                {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                return Ok(());
            }
            Self::EventReplacement {
                event,
                condition,
                action,
                ..
            } => {
                if let ReplaceableEvent::Explore { filter }
                | ReplaceableEvent::AssembleContraption { filter }
                | ReplaceableEvent::Connive { filter }
                | ReplaceableEvent::Untap { filter, .. }
                | ReplaceableEvent::Destroy { filter }
                | ReplaceableEvent::LeavesBattlefield { filter } = event
                {
                    filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
                if let Some(cond) = condition {
                    cond.validate_static_world(vocabulary)?;
                }
                match action {
                    StaticReplacementAction::ModifyAmount { add, multiply } => {
                        if *multiply == 0 || matches!(event, ReplaceableEvent::LoseGame { .. }) {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        add.validate_world_condition(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticReplacementAction::RerollDieResult { result, sides, .. } => {
                        if *sides <= 1 || *result == 0 || *result > *sides {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                    }
                    StaticReplacementAction::RollMultipleDiceTakeTotal { count } => {
                        if *count <= 1 {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                    }
                    StaticReplacementAction::Skip
                    | StaticReplacementAction::RollExtraDieIgnoreLowest
                    | StaticReplacementAction::RollExtraDieIgnoreHighest
                    | StaticReplacementAction::RollExtraDieIgnoreChosen
                    | StaticReplacementAction::PlaneswalkLookReorder { .. }
                    | StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                    | StaticReplacementAction::ModifyDieRollResult { .. }
                    | StaticReplacementAction::EnterUnderRuleController
                    | StaticReplacementAction::EnterThenSacrificeExcess { .. }
                    | StaticReplacementAction::RemoveAllMarkedDamage
                    | StaticReplacementAction::ExileAndPlayWithoutPaying
                    | StaticReplacementAction::FlipTwoCoinsIgnoreOne
                    | StaticReplacementAction::ForceCoinFlipWin { .. }
                    | StaticReplacementAction::CapPerTurn { .. }
                    | StaticReplacementAction::ExileTopInstead
                    | StaticReplacementAction::SearchTopN(_)
                    | StaticReplacementAction::ControlSearch
                    | StaticReplacementAction::NoteStatOnZoneChange { .. }
                    | StaticReplacementAction::ExileSearchedCards { .. }
                    | StaticReplacementAction::InvertToLifeLoss { .. }
                    | StaticReplacementAction::RemoveAllCountersInstead(_)
                    | StaticReplacementAction::PutCountersInstead { .. } => {}
                    StaticReplacementAction::ReplaceTokensWith { definitions, .. } => {
                        if definitions.is_empty() {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        for definition in definitions {
                            definition
                                .validate(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                    }
                    StaticReplacementAction::ReplaceTokensWithCopyOf { donor, .. } => {
                        donor
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticReplacementAction::ReplaceWithBody { optional, body } => {
                        let is_optional_skip = *optional
                            && body.instructions.is_empty()
                            && *body.target == crate::program::BodyTarget::None;
                        if !is_optional_skip {
                            let rep_spec = if matches!(event, ReplaceableEvent::CyclingDraw { .. })
                            {
                                crate::program::TriggerSpec::new(
                                    crate::program::TriggerEvent::PutIntoGraveyard {
                                        subject: crate::program::ObjectFilter::any(),
                                        player: crate::program::PlayerRelation::AnyParticipant,
                                        from_library: false,
                                        own_turn_only: false,
                                        exclude_battlefield: false,
                                    },
                                )
                            } else {
                                crate::program::TriggerSpec::new(
                                    crate::program::TriggerEvent::StepBegan {
                                        step: crate::turn::Step::Upkeep,
                                        player: crate::program::TriggerPlayerScope::Relation(
                                            crate::program::PlayerRelation::AnyParticipant,
                                        ),
                                    },
                                )
                            };
                            body.validate_in(
                                vocabulary,
                                crate::program::BodyContext::TriggerBound {
                                    condition: &rep_spec,
                                    grouping: crate::program::TriggerGrouping::EachOccurrence,
                                    bound_player: false,
                                },
                            )
                            .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                            if !matches!(event, ReplaceableEvent::CyclingDraw { .. })
                                && !crate::effects::event_replacement::is_inline_replacement_body_supported(
                                    body,
                                )
                            {
                                return Err(CharacteristicDefinitionError::InvalidKeywordGrant);
                            }
                        }
                    }
                }
                return Ok(());
            }
            Self::DrawRule { rule, .. } => {
                match rule {
                    StaticDrawRule::ModifyDraw { add, multiply, .. }
                        if *multiply == 0 || (*add == 0 && *multiply == 1) =>
                    {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    StaticDrawRule::EmptyDrawPutCounters { kind, amount }
                        if *amount == 0 || !kind.is_permanent() =>
                    {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    StaticDrawRule::MaxHandSizeExpr { value, .. } => {
                        value
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticDrawRule::RevealFirstCardDrawn { filter, body } => {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        body.validate_in(vocabulary, crate::program::BodyContext::Unbound)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    _ => {}
                }
                return Ok(());
            }
            Self::CommandZoneActive { .. } => {
                return Ok(());
            }
            Self::Companion { constraint, .. } => {
                if let CompanionConstraint::CreaturesOnlySubtypes(subtypes) = constraint {
                    let set: BTreeSet<CreatureTypeId> = subtypes.iter().copied().collect();
                    validate_subtypes(&set, vocabulary)?;
                }
                return Ok(());
            }
            Self::CommanderDeckRule { rule, .. } => {
                if let CommanderDeckRule::AllowCards {
                    filter,
                    color_identity,
                    land_allowance,
                } = rule
                {
                    filter.validate(vocabulary)?;
                    if matches!(filter, CommanderDeckCardFilter::None)
                        && (matches!(land_allowance, CommanderLandAllowance::None)
                            || !matches!(
                                color_identity,
                                CommanderColorIdentityAllowance::CommanderOnly
                            ))
                    {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    if matches!(
                        color_identity,
                        CommanderColorIdentityAllowance::ExtraChosenColors(0)
                    ) {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                }
                return Ok(());
            }
            Self::AlternativePowerCost {
                amount,
                remove_counter,
                from_filter,
                ..
            } => {
                if *amount == 0 || !remove_counter.is_permanent() {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                from_filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                return Ok(());
            }
            Self::PayLifeAsManaAbility { life, add, .. } => {
                if *life == 0 || (add.required.is_empty() && !add.generic.is_positive()) {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                return Ok(());
            }
            Self::DynamicCardCopy { mode, .. } => {
                if let DynamicCardCopyMode::StatsAndCreatureTypes { keep_subtypes } = mode {
                    let set: BTreeSet<CreatureTypeId> = keep_subtypes.iter().copied().collect();
                    validate_subtypes(&set, vocabulary)?;
                }
                return Ok(());
            }
            Self::AsYouCascade { body, .. } => {
                if body.instructions.is_empty() {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                return Ok(());
            }
            Self::DeckMaxCopies { max, name, .. } => {
                if *max == 0 || name.is_empty() {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                return Ok(());
            }
            Self::PregameRule { rule, .. } => {
                match rule {
                    PregameRule::BeforeOpeningHandNumberChoice { choices }
                        if choices.is_empty() =>
                    {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    PregameRule::StartingDeckRestriction {
                        forbidden_cards: Some(filter),
                        ..
                    } => {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    _ => {}
                }
                return Ok(());
            }
            Self::SupplementalRule { rule, .. } => {
                match rule.as_ref() {
                    SupplementalVariantRule::MaxSpeedCap(0) => {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    SupplementalVariantRule::AdditionalCardPlay { extra: 0, .. } => {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    SupplementalVariantRule::BountyRewardLevels(levels) if levels.is_empty() => {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    _ => {}
                }
                return Ok(());
            }
            Self::GraveyardCountAsNamed {
                spell_name,
                count_as,
                ..
            } => {
                if spell_name.is_empty() || count_as.is_empty() {
                    return Err(CharacteristicDefinitionError::EmptyParts);
                }
                return Ok(());
            }
            Self::ZoneEntryProhibition { filter, .. } => {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                return Ok(());
            }
            Self::PlayerKeywordGrant { keywords, .. } => {
                for kw in keywords {
                    if let super::KeywordAbility::ProtectionFromSubtype(sub) = kw {
                        let mut set = BTreeSet::new();
                        set.insert(sub.subtype);
                        validate_subtypes(&set, vocabulary)?;
                    }
                }
                return Ok(());
            }
            Self::ControlChangeProhibition { selector, .. } => {
                return selector.validate(vocabulary);
            }
            Self::IgnoreOpponentsPlayerHexproof { .. }
            | Self::ManaSpendConversion { .. }
            | Self::AsBecomesAttachedChoice { .. }
            | Self::AdditionalVotes { .. }
            | Self::OpponentEffectProhibition { .. }
            | Self::CountersRemainOnZoneChange { .. } => {
                return Ok(());
            }
            Self::CombatTargetRule { selector, rule, .. } => {
                selector.validate(vocabulary)?;
                if let CombatTargetRule::ControllerCantBeAttackedExceptBy { filter }
                | CombatTargetRule::CanBlockAsThoughKeyword { filter, .. } = rule
                {
                    filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
                return Ok(());
            }
            Self::FlexibleCombatDamage {
                selector,
                target_filter,
                ..
            } => {
                selector.validate(vocabulary)?;
                target_filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                return Ok(());
            }
            Self::MustTargetFilter { filter, .. }
            | Self::CostSacrificeRestriction { filter, .. }
            | Self::CastTargetRestriction {
                forbidden_filter: filter,
                ..
            } => {
                return filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
            }
            Self::IgnorableStatic { inner, .. } => {
                for rule in inner {
                    rule.validate(vocabulary)?;
                }
                return Ok(());
            }
            Self::UntapRule { rule, .. } => {
                match rule {
                    StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(selector)
                    | StaticUntapRule::UntapMatchingDuringEachPlayersUntap(selector) => {
                        return selector.validate(vocabulary);
                    }
                    StaticUntapRule::UntapCap { filter, .. } => {
                        return filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                    }
                    StaticUntapRule::OnlyUntapChosenType { types, .. } if types.is_empty() => {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    _ => {}
                }
                return Ok(());
            }
            Self::Restriction { rule, .. } => {
                return validate_static_restriction(rule, vocabulary);
            }
            Self::Modifier { rule, .. } => {
                match rule {
                    StaticModifierRule::IgnoreLegendForSelector(selector) => {
                        selector.validate(vocabulary)?;
                    }
                    StaticModifierRule::AttachmentRestriction(filter) => {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::OthersEnterWithCounters {
                        selector,
                        kind,
                        count,
                    } => {
                        if *count == 0 || !kind.is_permanent() {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        selector.validate(vocabulary)?;
                    }
                    StaticModifierRule::OthersEnterWithCountersExpr {
                        selector,
                        kind,
                        amount,
                    } => {
                        if !kind.is_permanent() {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        selector.validate(vocabulary)?;
                        amount
                            .validate_world_condition(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::OthersEnterWithCopyOfEachCounterKindOnSelf { selector } => {
                        selector.validate(vocabulary)?;
                    }
                    StaticModifierRule::AssignAttackerCombatDamage { filter, .. } => {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::AsFilterEntersBecome {
                        filter,
                        add_types,
                        subtypes,
                        base_pt,
                        ..
                    } => {
                        if add_types.is_empty() && subtypes.is_empty() && base_pt.is_none() {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        let set: BTreeSet<CreatureTypeId> = subtypes.iter().copied().collect();
                        validate_subtypes(&set, vocabulary)?;
                    }
                    StaticModifierRule::BonusTokenOnCreate { token, count, .. } => {
                        if *count == 0 {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        token
                            .validate(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                    }
                    StaticModifierRule::ModifyCounters {
                        selector,
                        counter_kind,
                        add,
                        multiply,
                        effect_only: _,
                    } => {
                        if *multiply == 0
                            || (*add == 0 && *multiply == 1)
                            || counter_kind.is_some_and(|k| !k.is_permanent())
                        {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        selector.validate(vocabulary)?;
                    }
                    StaticModifierRule::ModifyTokens { add, multiply, .. }
                    | StaticModifierRule::ModifyTokenSubtype { add, multiply, .. } => {
                        if *multiply == 0 || (*add == 0 && *multiply == 1) {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                    }
                    StaticModifierRule::ModifyTokensFiltered {
                        filter,
                        add,
                        multiply,
                        ..
                    } => {
                        if *multiply == 0 || (*add == 0 && *multiply == 1) {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::HalveTokens {
                        filter: Some(filter),
                        ..
                    } => {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::BonusTokenFiltered {
                        filter,
                        token,
                        count,
                        ..
                    } => {
                        if *count == 0 {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        token
                            .validate(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                    }
                    StaticModifierRule::StealCreatedTokens {
                        token_filter: Some(filter),
                        ..
                    } => {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::CrewAndSaddlePowerBonus {
                        selector,
                        abilities,
                        contribution,
                    } => {
                        if *abilities == 0
                            || matches!(
                                contribution,
                                PowerAbilityContribution::Bonus(0)
                                    | PowerAbilityContribution::Multiply(0 | 1)
                            )
                        {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        selector.validate(vocabulary)?;
                    }
                    StaticModifierRule::ModifyMaxHandSize { delta: 0, .. } => {
                        return Err(CharacteristicDefinitionError::EmptyParts);
                    }
                    StaticModifierRule::SpendManaAsAnyColor {
                        filter,
                        ability_source,
                        ..
                    } => {
                        if let Some(filter) = filter {
                            filter
                                .validate_vocabulary(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                        if let Some(src) = ability_source {
                            src.validate_vocabulary(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                    }
                    StaticModifierRule::ActivatedAbilityCost {
                        scope,
                        delta,
                        scale,
                        zero_cost,
                        loyalty_delta,
                        ..
                    } => {
                        if *delta == 0 && !*zero_cost && *loyalty_delta == 0 {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        match scope {
                            ActivatedCostScope::PermanentFilter(filter)
                            | ActivatedCostScope::Targeting(filter)
                            | ActivatedCostScope::EquipTargeting(filter)
                            | ActivatedCostScope::GraveyardCardFilter(filter) => {
                                filter.validate_vocabulary(vocabulary).map_err(|_| {
                                    CharacteristicDefinitionError::ForeignCreatureType
                                })?;
                            }
                            ActivatedCostScope::PermanentAndTargeting { source, target } => {
                                source.validate_vocabulary(vocabulary).map_err(|_| {
                                    CharacteristicDefinitionError::ForeignCreatureType
                                })?;
                                target.validate_vocabulary(vocabulary).map_err(|_| {
                                    CharacteristicDefinitionError::ForeignCreatureType
                                })?;
                            }
                            ActivatedCostScope::CategoryOnPermanent { source, .. } => {
                                source.validate_vocabulary(vocabulary).map_err(|_| {
                                    CharacteristicDefinitionError::ForeignCreatureType
                                })?;
                            }
                            _ => {}
                        }
                        if let Some(expr) = scale {
                            expr.validate_world_condition(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                    }
                    StaticModifierRule::ModifyLifeGain {
                        add,
                        multiply,
                        lose_instead,
                        ..
                    } => {
                        if (*multiply == 0 && (*add != 0 || *lose_instead))
                            || (!*lose_instead && *add == 0 && *multiply == 1)
                        {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                    }
                    StaticModifierRule::ConditionalModifyLifeGain {
                        condition,
                        add,
                        multiply,
                        ..
                    } => {
                        if *multiply == 0 || (*add == 0 && *multiply == 1) {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        condition
                            .validate_world(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    StaticModifierRule::MaximumLifeTotal { .. } => {}
                    StaticModifierRule::AdditionalTrigger(mult) => {
                        if mult.additional == 0 {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        mult.event.validate(vocabulary)?;
                        if let Some(sel) = &mult.triggering_source {
                            sel.validate(vocabulary)?;
                        }
                    }
                    _ => {}
                }
                return Ok(());
            }
            Self::Battlefield {
                selector, parts, ..
            } => (selector, parts),
            Self::CharacteristicDefining { parts, .. } => {
                validate_buckets(parts.0.iter().map(DefiningPart::bucket))?;
                for part in &parts.0 {
                    match part {
                        DefiningPart::CreatureTypes(DefiningCreatureTypes::Literal(values)) => {
                            validate_subtypes(values, vocabulary)?
                        }
                        DefiningPart::PowerToughness { power, toughness } => {
                            if power.is_none() && toughness.is_none() {
                                return Err(
                                    CharacteristicDefinitionError::EmptyPowerToughnessDefinition,
                                );
                            }
                            for expression in power.iter().chain(toughness) {
                                expression.validate(vocabulary)?;
                            }
                        }
                        DefiningPart::CreatureTypes(DefiningCreatureTypes::All)
                        | DefiningPart::LandSubtypes { .. }
                        | DefiningPart::CommanderChosenColor(_)
                        | DefiningPart::Colors(_) => {}
                    }
                }
                return Ok(());
            }
        };
        selector.validate(vocabulary)?;
        if selector.controlled_creatures_and_typed_tokens.is_some()
            && !matches!(
                parts.0.as_slice(),
                [StaticPart::Type(StaticTypeChange {
                    types: TypeOperation::Keep,
                    supertypes: TypeOperation::Keep,
                    land_subtypes: SubtypeOperation::Keep,
                    subtypes: SubtypeOperation::Add(StaticSubtypeOperand::SourceEntryCreatureType),
                })]
            )
        {
            return Err(CharacteristicDefinitionError::UnsupportedTypeOperation);
        }
        if parts
            .0
            .iter()
            .filter(|part| matches!(part, StaticPart::Abilities(_)))
            .count()
            > 1
        {
            return Err(CharacteristicDefinitionError::DuplicateBucket);
        }
        validate_buckets(parts.0.iter().map(StaticPart::bucket))?;
        for part in &parts.0 {
            if let StaticPart::GrantSubtypeProtection {
                types: StaticSubtypeOperand::Literal(types),
                ..
            } = part
                && (types.is_empty() || types.iter().any(|kind| vocabulary.label(*kind).is_none()))
            {
                return Err(CharacteristicDefinitionError::UnsupportedTypeOperation);
            }
            if let StaticPart::Abilities(change) = part {
                for trigger in &change.granted_triggers {
                    trigger
                        .validate_body(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                }
                change.validate_grants()?;
            }
            match part {
                StaticPart::BlockingRestriction(
                    BlockingRestriction::BlockerPowerAtLeastPowerOf(_)
                    | BlockingRestriction::CannotBlockObject(_),
                ) => {
                    return Err(CharacteristicDefinitionError::UnsupportedTypeOperation);
                }
                StaticPart::BlockingRestriction(
                    BlockingRestriction::OnlyBlockedBySubtype(kind)
                    | BlockingRestriction::CannotBlockSubtype(kind)
                    | BlockingRestriction::CannotBeBlockedBySubtype(kind),
                ) => {
                    validate_subtypes(&BTreeSet::from([*kind]), vocabulary)?;
                }
                StaticPart::BlockingRestriction(
                    BlockingRestriction::CannotBlockMatching(filter, _)
                    | BlockingRestriction::CannotBeBlockedByMatching(filter)
                    | BlockingRestriction::OnlyBlockedByMatching(filter)
                    | BlockingRestriction::CanBlockOnlyMatching(filter)
                    | BlockingRestriction::CannotAttackUnlessDefenderControls(filter)
                    | BlockingRestriction::MustBeBlockedByMatching { filter, .. },
                ) => {
                    filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
                StaticPart::CombatDeclarationTax(tax) => {
                    if let Some(filter) = tax.opposing_filter.as_deref() {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    if let Some(expr) = tax.generic_mana.as_ref() {
                        expr.validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                    if let Some(expr) = tax.life.as_ref() {
                        expr.validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                }
                StaticPart::GrantActivated(ability)
                | StaticPart::GrantActivatedRestricted { ability, .. }
                | StaticPart::GrantLoyalty { ability, .. } => {
                    if let StaticPart::GrantActivatedRestricted {
                        restriction,
                        extra_costs,
                        ..
                    } = part
                    {
                        if let Some(restriction) = restriction {
                            restriction
                                .validate(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                        }
                        for extra in extra_costs {
                            extra
                                .validate(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                        }
                    }
                    let is_grantor_sac = matches!(
                        ability.source_cost,
                        crate::activated::SourceCost::SacrificeSelected {
                            filter: crate::activated::SelectedSacrificeFilter::GrantingPermanent,
                            count: 1,
                            tap_source: true,
                            from_graveyard: false,
                        }
                    );
                    if ability.id.0 != 0
                        || !ability.mana_cost.valid()
                        || !matches!(
                            ability.source_cost,
                            crate::activated::SourceCost::PayLife { .. }
                                | crate::activated::SourceCost::None
                                | crate::activated::SourceCost::Tap
                                | crate::activated::SourceCost::Sacrifice
                                | crate::activated::SourceCost::TapSacrifice
                                | crate::activated::SourceCost::Untap
                                | crate::activated::SourceCost::PayEnergy { .. }
                                | crate::activated::SourceCost::ReturnSelfToHand { .. }
                                | crate::activated::SourceCost::Exile {
                                    from_graveyard: false,
                                    ..
                                }
                                | crate::activated::SourceCost::GenericX { .. }
                                | crate::activated::SourceCost::TapPermanents { .. }
                                | crate::activated::SourceCost::Counter { .. }
                                | crate::activated::SourceCost::SacrificeSelected {
                                    count: 1..,
                                    from_graveyard: false,
                                    ..
                                }
                                | crate::activated::SourceCost::Discard {
                                    mode: crate::activated::DiscardCostMode::SelectedOne
                                        | crate::activated::DiscardCostMode::Filtered { .. },
                                    ..
                                }
                                | crate::activated::SourceCost::ExileGraveyard { .. }
                                | crate::activated::SourceCost::Power { .. }
                                | crate::activated::SourceCost::HandDiscardSelf(
                                    crate::activated::HandDiscardKeyword::Cycling,
                                )
                                | crate::activated::SourceCost::GraveyardSelf { unearth: true }
                        )
                    {
                        return Err(CharacteristicDefinitionError::InvalidKeywordGrant);
                    }
                    if is_grantor_sac
                        != matches!(
                            ability.body.instructions.as_slice(),
                            [crate::program::Instruction::DealDamage(spec)]
                                if matches!(
                                    spec.recipients,
                                    crate::toolbox::DamageTargetQuery::FromGrantingPermanent
                                )
                        )
                    {
                        return Err(CharacteristicDefinitionError::InvalidKeywordGrant);
                    }
                    let body_context = match ability.source_cost {
                        crate::activated::SourceCost::Counter { kind, .. }
                            if !kind.is_permanent() =>
                        {
                            return Err(CharacteristicDefinitionError::InvalidKeywordGrant);
                        }
                        crate::activated::SourceCost::Counter {
                            delta:
                                crate::activated::CounterCostDelta::Remove(_)
                                | crate::activated::CounterCostDelta::RemoveAll,
                            ..
                        } => crate::program::BodyContext::Activated {
                            named_counter_cost: true,
                        },
                        crate::activated::SourceCost::SacrificeSelected {
                            filter:
                                crate::activated::SelectedSacrificeFilter::Creature
                                | crate::activated::SelectedSacrificeFilter::OtherCreature
                                | crate::activated::SelectedSacrificeFilter::Subtype(_),
                            count: 1,
                            from_graveyard: false,
                            ..
                        }
                        | crate::activated::SourceCost::PayLife {
                            sacrifice:
                                Some(
                                    crate::activated::SelectedSacrificeFilter::Creature
                                    | crate::activated::SelectedSacrificeFilter::OtherCreature,
                                ),
                            ..
                        } => crate::program::BodyContext::SacrificedCreature,
                        crate::activated::SourceCost::SacrificeSelected {
                            filter: crate::activated::SelectedSacrificeFilter::Matching(filter),
                            count: 1,
                            from_graveyard: false,
                            ..
                        } if filter.guarantees_creature() => {
                            crate::program::BodyContext::SacrificedCreature
                        }
                        crate::activated::SourceCost::PayLife {
                            sacrifice:
                                Some(crate::activated::SelectedSacrificeFilter::Matching(filter)),
                            ..
                        } if filter.guarantees_creature() => {
                            crate::program::BodyContext::SacrificedCreature
                        }
                        crate::activated::SourceCost::PayLife {
                            sacrifice: Some(_), ..
                        }
                        | crate::activated::SourceCost::SacrificeSelected {
                            count: 1,
                            from_graveyard: false,
                            ..
                        } => crate::program::BodyContext::SacrificedPermanent,
                        _ => crate::program::BodyContext::ACTIVATED,
                    };
                    ability
                        .body
                        .validate_in(vocabulary, body_context)
                        .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                }
                StaticPart::GrantTrigger(ability) => {
                    ability
                        .validate_body(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                }
                StaticPart::Text(change) => {
                    validate_subtypes(&BTreeSet::from([change.from, change.to]), vocabulary)?;
                }
                StaticPart::AllColorWordsToSourceChosen => {}
                StaticPart::Type(change) | StaticPart::TypeWithSubtypes { base: change, .. } => {
                    validate_battlefield_types(&change.types)?;
                    match &change.subtypes {
                        SubtypeOperation::Keep
                        | SubtypeOperation::Add(StaticSubtypeOperand::SourceCurrentSubtypes)
                        | SubtypeOperation::Set(StaticSubtypeOperand::SourceCurrentSubtypes)
                        | SubtypeOperation::Add(StaticSubtypeOperand::SourceEntryCreatureType)
                        | SubtypeOperation::Set(StaticSubtypeOperand::SourceEntryCreatureType)
                        | SubtypeOperation::Add(StaticSubtypeOperand::AllCreatureTypes)
                        | SubtypeOperation::Set(StaticSubtypeOperand::AllCreatureTypes) => {}
                        SubtypeOperation::Remove(values)
                        | SubtypeOperation::Add(StaticSubtypeOperand::Literal(values))
                        | SubtypeOperation::Add(StaticSubtypeOperand::ImprintedCreatureTypes {
                            keep: values,
                        })
                        | SubtypeOperation::Set(StaticSubtypeOperand::ImprintedCreatureTypes {
                            keep: values,
                        })
                        | SubtypeOperation::Set(StaticSubtypeOperand::Literal(values)) => {
                            validate_subtypes(values, vocabulary)?
                        }
                    }
                }
                StaticPart::SetPT(pair) | StaticPart::ModifyPT(pair) => {
                    for expression in [&pair.power, &pair.toughness] {
                        expression.validate(vocabulary)?;
                    }
                }
                StaticPart::ModifyPTHalfUnits { .. } => {}
                StaticPart::SetPower(expression) | StaticPart::SetToughness(expression) => {
                    expression.validate(vocabulary)?;
                }
                StaticPart::GrantRestriction(restriction) => {
                    validate_static_restriction(restriction, vocabulary)?;
                }
                StaticPart::GrantStatic(ability) => {
                    super::world_eval::validate_granted_static_ability(ability, vocabulary)?;
                }
                StaticPart::LandwalkOfBasicTypesAmong(filter) => {
                    filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
                StaticPart::GrantZoneReplacement {
                    ability: replacement,
                    ..
                } => {
                    if let crate::program::ZoneReplacementSubject::Matching { filter, .. } =
                        &replacement.subject
                    {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                }
                StaticPart::GrantStickerAbilities(
                    super::StickerAbilitySource::MatchingObjects(clauses),
                ) => {
                    for (filter, _) in clauses {
                        filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                }
                StaticPart::GrantStickerAbilities(super::StickerAbilitySource::SourceObject)
                | StaticPart::Names(_)
                | StaticPart::InheritCounteredCreatureAbilities
                | StaticPart::InheritZoneAbilities { .. }
                | StaticPart::InheritExiledCreatureAbilities
                | StaticPart::ControlSourceController
                | StaticPart::ControlMonarch
                | StaticPart::Color(_)
                | StaticPart::Abilities(_)
                | StaticPart::GrantFixedColorMana(_)
                | StaticPart::GrantAnyColorMana
                | StaticPart::GrantMana(_)
                | StaticPart::GrantSubtypeProtection { .. }
                | StaticPart::BlockingRestriction(_)
                | StaticPart::SetPTToOwnManaValue
                | StaticPart::GrantProtectionChosenColor
                | StaticPart::GrantProtectionChosenPlayer
                | StaticPart::RetainSourceAttachmentOnProtection
                | StaticPart::RetainAttachments { .. }
                | StaticPart::GrantProtectionControlledColors
                | StaticPart::ModifyPTPerOwnColor { .. }
                | StaticPart::ExtraPowerUpActivation
                | StaticPart::SwitchPT => {}
            }
        }
        Ok(())
    }
}

fn validate_static_restriction(
    rule: &StaticRestriction,
    vocabulary: &CreatureTypeVocabulary,
) -> Result<(), CharacteristicDefinitionError> {
    match rule {
        StaticRestriction::ProhibitCasting {
            filter,
            player_condition,
            ..
        } => {
            filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            if let Some(cond) = player_condition {
                cond.validate_trigger_world(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            Ok(())
        }
        StaticRestriction::CantPlayLands {
            player_condition,
            filter,
            ..
        } => {
            if let Some(cond) = player_condition {
                cond.validate_trigger_world(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            if let Some(f) = filter {
                f.validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            Ok(())
        }
        StaticRestriction::ProhibitCastingChosenName(names) => {
            if names.options().is_empty() {
                return Err(CharacteristicDefinitionError::EmptyParts);
            }
            Ok(())
        }
        StaticRestriction::OthersEnterTappedAndAttacking {
            selector,
            condition,
        } => {
            selector.validate(vocabulary)?;
            if let Some(cond) = condition {
                cond.validate_trigger_world(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            Ok(())
        }
        StaticRestriction::PreventMatchingActivations {
            selector,
            player_condition,
            ..
        }
        | StaticRestriction::PreventMatchingNonManaActivations {
            selector,
            player_condition,
            ..
        } => {
            selector.validate(vocabulary)?;
            if let Some(cond) = player_condition {
                cond.validate_trigger_world(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            Ok(())
        }
        StaticRestriction::OthersEnterTapped(selector)
        | StaticRestriction::PreventMatchingManaActivations { selector }
        | StaticRestriction::PreventControlledTransform { selector, .. }
        | StaticRestriction::IgnoreOpponentsHexproof { selector, .. }
        | StaticRestriction::ActivateAbilitiesAsThoughHaste(selector)
        | StaticRestriction::CannotBeSacrificed(selector)
        | StaticRestriction::CantBeBeamedUp(selector)
        | StaticRestriction::CantBeBeamedUpForGranted(selector)
        | StaticRestriction::TriggeredAbilitiesCantCauseSacrificeOrExile { selector, .. }
        | StaticRestriction::ControllerEffectsCantAffect { selector, .. }
        | StaticRestriction::CannotBeUntapped(selector)
        | StaticRestriction::CantBeTargetedBy { selector, .. }
        | StaticRestriction::CantBeTargetedByExtended { selector, .. }
        | StaticRestriction::EnterUntapped(selector)
        | StaticRestriction::ProhibitEntering(selector) => selector.validate(vocabulary),
        StaticRestriction::PreventCounters {
            selector, players, ..
        } => {
            if selector.is_none() && players.is_none() {
                return Err(CharacteristicDefinitionError::EmptyParts);
            }
            if let Some(sel) = selector {
                sel.validate(vocabulary)?;
            }
            Ok(())
        }
        StaticRestriction::SuppressEntersTriggers {
            entering, source, ..
        } => {
            entering.validate(vocabulary)?;
            if let Some(src) = source {
                src.validate(vocabulary)?;
            }
            Ok(())
        }
        StaticRestriction::SuppressDiesTriggers { dying, source } => {
            dying.validate(vocabulary)?;
            if let Some(src) = source {
                src.validate(vocabulary)?;
            }
            Ok(())
        }
        StaticRestriction::DontDieForZeroLoyalty(filter) => filter
            .validate_vocabulary(vocabulary)
            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType),
        _ => Ok(()),
    }
}

impl StaticModifierRule {
    /// Construct a single-mana-type retention rule for the controller.
    #[must_use]
    pub const fn retain_single_mana(kind: ManaType) -> Self {
        let (colors, include_colorless) = match kind {
            ManaType::White => (crate::program::ColorMask::WHITE, false),
            ManaType::Blue => (crate::program::ColorMask::BLUE, false),
            ManaType::Black => (crate::program::ColorMask::BLACK, false),
            ManaType::Red => (crate::program::ColorMask::RED, false),
            ManaType::Green => (crate::program::ColorMask::GREEN, false),
            ManaType::Colourless => (crate::program::ColorMask::EMPTY, true),
        };
        Self::RetainMana {
            colors,
            include_colorless,
            players: crate::program::PlayerRelation::Controller,
        }
    }
}

#[cfg(test)]
mod companion_tests {
    use super::*;

    fn deck_card(
        name: &str,
        mv: u16,
        types: &[CardType],
        subtypes: &[CreatureTypeId],
        activated: bool,
        dup_sym: u8,
    ) -> CompanionDeckCard {
        CompanionDeckCard {
            name: name.to_string(),
            mana_value: mv,
            card_types: types.iter().copied().collect(),
            creature_types: subtypes.iter().copied().collect(),
            has_activated_ability: activated,
            max_duplicate_mana_symbol: dup_sym,
            has_non_common_expansion_symbol: false,
        }
    }

    #[test]
    fn companion_constraint_validates_all_ten_companions() {
        let vocab = CreatureTypeVocabulary::new(
            "test".to_string(),
            [0u8; 32],
            vec!["Cat".to_string(), "Goblin".to_string()],
        )
        .unwrap();
        let cat = vocab.resolve_label("Cat").unwrap();
        let goblin = vocab.resolve_label("Goblin").unwrap();
        let land = deck_card("Forest", 0, &[CardType::Land], &[], true, 0);
        let bear = deck_card("Grizzly Bears", 2, &[CardType::Creature], &[cat], false, 1);
        let bolt = deck_card("Lightning Bolt", 1, &[CardType::Instant], &[], false, 1);
        let giant = deck_card("Hill Giant", 4, &[CardType::Creature], &[goblin], true, 2);

        // Lutri: nonland distinct names
        assert!(
            CompanionConstraint::NonlandDistinctNames.satisfies_starting_deck(
                &[land.clone(), land.clone(), bear.clone(), bolt.clone()],
                60,
            )
        );
        assert!(
            !CompanionConstraint::NonlandDistinctNames
                .satisfies_starting_deck(&[bear.clone(), bear.clone()], 60,)
        );

        // Exact copy count per nonland card (e.g. exactly 2 copies of each nonland card)
        assert!(
            CompanionConstraint::NonlandExactCopyCount(2).satisfies_starting_deck(
                &[
                    land.clone(),
                    land.clone(),
                    land.clone(),
                    bear.clone(),
                    bear.clone(),
                    bolt.clone(),
                    bolt.clone(),
                ],
                60,
            )
        );
        assert!(
            !CompanionConstraint::NonlandExactCopyCount(2).satisfies_starting_deck(
                &[land.clone(), bear.clone(), bear.clone(), bolt.clone()],
                60,
            )
        );
        assert!(
            !CompanionConstraint::NonlandExactCopyCount(2)
                .satisfies_starting_deck(&[bear.clone(), bear.clone(), bear.clone()], 60,)
        );

        // Gyruda (even) & Obosh (odd + lands)
        assert!(
            CompanionConstraint::ManaValueParity {
                odd: false,
                allow_lands: false,
            }
            .satisfies_starting_deck(&[land.clone(), bear.clone(), giant.clone()], 60)
        );
        assert!(
            CompanionConstraint::ManaValueParity {
                odd: true,
                allow_lands: true,
            }
            .satisfies_starting_deck(&[land.clone(), bolt.clone()], 60)
        );
        assert!(
            !CompanionConstraint::ManaValueParity {
                odd: true,
                allow_lands: true,
            }
            .satisfies_starting_deck(std::slice::from_ref(&bear), 60)
        );

        // Kaheera
        assert!(
            CompanionConstraint::CreaturesOnlySubtypes(vec![cat])
                .satisfies_starting_deck(&[bear.clone(), bolt.clone()], 60)
        );
        assert!(
            !CompanionConstraint::CreaturesOnlySubtypes(vec![cat])
                .satisfies_starting_deck(&[bear.clone(), giant.clone()], 60)
        );

        // Lurrus & Keruga
        assert!(
            CompanionConstraint::PermanentsMaxManaValue(2)
                .satisfies_starting_deck(&[land.clone(), bear.clone(), bolt.clone()], 60)
        );
        assert!(
            !CompanionConstraint::PermanentsMaxManaValue(2)
                .satisfies_starting_deck(std::slice::from_ref(&giant), 60)
        );
        assert!(
            CompanionConstraint::MinManaValue {
                min: 3,
                allow_lands: true,
            }
            .satisfies_starting_deck(&[land.clone(), giant.clone()], 60)
        );

        // Zirda, Umori, Yorion, Jegantha
        assert!(
            CompanionConstraint::PermanentsHaveActivatedAbility
                .satisfies_starting_deck(&[land.clone(), giant.clone(), bolt.clone()], 60)
        );
        assert!(
            !CompanionConstraint::PermanentsHaveActivatedAbility
                .satisfies_starting_deck(std::slice::from_ref(&bear), 60)
        );
        assert!(
            CompanionConstraint::NonlandSharesCardType
                .satisfies_starting_deck(&[land.clone(), bear.clone(), giant.clone()], 60)
        );
        assert!(
            !CompanionConstraint::NonlandSharesCardType
                .satisfies_starting_deck(&[bear.clone(), bolt.clone()], 60)
        );
        assert!(
            CompanionConstraint::MinDeckSizeExtra(2)
                .satisfies_starting_deck(&[land.clone(), bear.clone(), bolt.clone()], 1)
        );
        assert!(
            !CompanionConstraint::MinDeckSizeExtra(2)
                .satisfies_starting_deck(&[land.clone(), bear.clone()], 1)
        );
        assert!(
            CompanionConstraint::MaxDuplicateManaSymbols(1)
                .satisfies_starting_deck(&[land.clone(), bear.clone(), bolt.clone()], 60)
        );
        assert!(
            !CompanionConstraint::MaxDuplicateManaSymbols(1)
                .satisfies_starting_deck(std::slice::from_ref(&giant), 60)
        );
    }
}
