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
    Fixed(NonZeroU8),
    ControlledCreaturesWithPlusOneCounters,
    Dynamic(Box<crate::program::ValueExpr>),
    /// Generic cost delta scaled by the number of targets chosen for the spell (CR 601.2f, e.g. Hinata, Dawn-Crowned).
    PerTarget(NonZeroU8),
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

/// Summary of a starting-deck card checked against a [`CompanionConstraint`] (CR 702.139a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionDeckCard {
    pub name: String,
    pub mana_value: u16,
    pub card_types: BTreeSet<CardType>,
    pub creature_types: BTreeSet<CreatureTypeId>,
    pub has_activated_ability: bool,
    pub max_duplicate_mana_symbol: u8,
}

/// Isolated deckbuilding constraint for Companion cards (CR 702.139a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompanionConstraint {
    /// Each nonland card in your starting deck has a different name (Lutri).
    NonlandDistinctNames,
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
    /// Controller may pay `life` life instead of a `color` mana symbol in a cost.
    /// When `filter` is `Some`, applies to at most one `color` symbol per matching spell (Defiler cycle).
    /// When `filter` is `None`, applies to each `color` symbol in any spell or activated ability cost (CR 118.9, e.g. K'rrik, Son of Yawgmoth).
    OptionalPayLifeColorDiscount {
        filter: Option<Box<crate::program::ObjectFilter>>,
        life: u8,
        color: ManaType,
    },
    /// As an additional cost to cast matching spells, controller may pay any amount of generic mana;
    /// the resulting permanent enters with that many additional `counter` counters (CR 601.2b, e.g. Chorus of the Conclave).
    OptionalVariableManaEntryCounters {
        filter: Box<crate::program::ObjectFilter>,
        counter: crate::effects::CounterKind,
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
    /// Spells that would cost less than `minimum` total mana cost `minimum` mana instead (CR 601.2f: Trinisphere).
    MinimumTotalCost { minimum: NonZeroU8 },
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
    /// Players matching `players` play with their hands revealed (CR 701.16: Telepathy, Revelation, Enduring Renewal).
    RevealHands {
        players: crate::program::PlayerRelation,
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
    /// Players matching `players` may look at face-down permanents or cards (e.g. Lens of Clarity).
    LookAtFaceDown {
        players: crate::program::PlayerRelation,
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
    Emerge(Option<crate::mana::ManaCost>),
    StickerKicker(crate::mana::ManaCost),
    Embalm(Option<crate::mana::ManaCost>),
    Offspring(crate::mana::ManaCost),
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
    /// Cast directly from controller's library while searching that library (CR 701.19, Panglacial Wurm).
    LibraryWhileSearching,
    Command,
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
    pub any_type: bool,
    /// When true on a temporary rule, target zone belongs to the bound player (e.g. Xanathar).
    pub bound_zone_owner: bool,
    /// When true, allows plotting qualifying cards from the listed zone(s) (CR 702.170, e.g. Fblthp).
    pub plot_from_zone: bool,
    /// When true, qualifying cards in the listed zone(s) have plot with plot cost equal to their mana cost.
    pub grant_plot_equal_to_mana_cost: bool,
    /// When true, allows one play or cast of each permanent type per turn from the listed zone(s) (e.g. Muldrotha).
    pub per_permanent_type_each_turn: bool,
}

/// Which damage recipients a generalized [`StaticDamageRule::ModifyDamage`] matches.
// Kept inline so `StaticDamageRecipient` remains `Copy` alongside zero-allocation `ObjectFilter`.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticDamageRecipient {
    Any,
    Opponents,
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
    },
    RemoveCountersFromSource {
        kind: crate::effects::CounterKind,
        per_prevented: bool,
    },
    InlineBody(Box<crate::program::ExecutableBody>),
    /// Deal damage equal to the prevented amount to the source permanent's controller.
    DealPreventedToSourceController,
}

/// Replacement operation applied by [`StaticDamageRule::ModifyDamage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticDamageOp {
    Add(u8),
    /// Dynamic additive damage modifier evaluated from world state (CR 614.1, e.g. Fated Firepower).
    AddExpr(Box<crate::program::ValueExpr>),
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
    /// Damage dealt to matching recipients is dealt as though its source had wither (`infect: false`)
    /// or infect (`infect: true`), per CR 120.3b / 120.3d / 702.80a / 702.90b.
    /// (Everlasting Torment, Phyrexian Unlife.)
    DealDamageAsThough {
        recipient: StaticDamageRecipient,
        infect: bool,
    },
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
    /// Contraption assembly replacement when a permanent matching `filter` would assemble a
    /// Contraption (CR 701.40 / 614.1a, e.g. Steamflogger Boss).
    AssembleContraption {
        filter: crate::program::ObjectFilter,
    },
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
    /// Permanent enters the battlefield as a creature with the specified card types, creature subtypes,
    /// and base power/toughness via an indefinite Layer 4 + 7b continuous effect (CR 614.1c / 614.12;
    /// e.g. Displaced Dinosaurs).
    EnterAsCreatureTypesAndBasePt {
        add_types: BTreeSet<CardType>,
        add_subtypes: BTreeSet<CreatureTypeId>,
        keep_existing_types: bool,
        base_pt: (i32, i32),
    },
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
    /// Each player can't draw more than one card each turn (CR 101.2 / 121.2, Spirit of the Labyrinth).
    PlayersAtMostOne,
    /// Affected player(s) draw cards from the bottom of their library rather than the top (CR 121.1 / 614.1, River Song).
    DrawFromBottom {
        player: crate::program::PlayerRelation,
    },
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
    /// Affected player(s) reveal each card they draw (CR 701.16 / 121: Booby Trap).
    RevealEachCardDrawn {
        player: crate::program::TriggerPlayerScope,
    },
}

/// Static untap-step modification rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticUntapRule {
    UntapDuringOtherPlayersUntap,
    /// Untap all permanents matching `selector` during each other player's untap step (Seedborn Muse).
    UntapMatchingDuringOtherPlayersUntap(Box<PermanentSelector>),
    EnchantedCreatureUntapsOnlyForMonarch,
    EnchantedCreatureSkipsUntap,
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
    /// CR 504.1: Players matching `player` draw a card during each opponent's (or each other
    /// player's) draw step (e.g. Teferi, Who Slows the Sunset emblem).
    DrawDuringOtherPlayersDrawStep {
        player: crate::program::PlayerRelation,
        opponents_only: bool,
    },
    /// CR 502.3: Players matching `player` choose one card type from `allowed_types` during their
    /// untap step and can untap only permanents of the chosen type this step (e.g. Storage Matrix).
    OnlyUntapChosenType {
        player: crate::program::PlayerRelation,
        allowed_types: Vec<CardType>,
    },
}

/// Scope of triggers suppressed by [`StaticRestriction::SuppressEntersTriggers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerSuppressionScope {
    /// Enters-the-battlefield triggers only (Torpor Orb, Doorkeeper Thrull, Elesh Norn).
    Enters,
    /// Ward triggered abilities only (CR 702.21, Nowhere to Run).
    Ward,
    /// Both enters-the-battlefield and dying triggers (CR 603.6a / 603.10a, Hushbringer).
    EntersOrDies,
}

/// How [`StaticModifierRule::OtherCreaturesEnterWithSourceCounters`] derives entry counters
/// from counters currently on the static source (CR 614.1c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceCounterCopyMode {
    /// Other creatures you control enter with an additional +1/+1 counter for each +1/+1 counter
    /// on the static source (Master Biomancer).
    PlusOnePerSourcePlusOne,
    /// Matching permanents enter with one counter of each kind currently on the static source
    /// (Blue, Loyal Raptor).
    OneOfEachSourceKind(Box<PermanentSelector>),
}

/// State-based action exempted by [`StaticModifierRule::SbaExemption`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SbaExemptionKind {
    /// CR 704.5j: The "legend rule" doesn't apply (Mirror Gallery, Mirror Box, Cadric).
    LegendRule,
    /// CR 704.5i: Matching planeswalkers aren't put into their owners' graveyards for having 0 loyalty (Sanctum Lurker).
    ZeroLoyalty,
}

/// Source object copied by [`StaticModifierRule::EnterControlledCreaturesAsCopy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryCopySource {
    /// Entering creatures copy the permanent with this static ability (e.g. Essence of the Wild).
    Source,
    /// Entering creatures copy the permanent enchanted by this Aura (e.g. Infinite Reflection).
    Enchanted,
}

/// Activation-limit modification applied by [`StaticModifierRule::ActivationLimitModifier`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationLimitRule {
    /// CR 702.180: Controller may activate exhaust abilities as though they haven't been activated
    /// (e.g. Elvish Refueler).
    ActivateExhaustAsThoughNotActivated,
    /// CR 702.193: Each power-up ability of permanents matching `selector` can be activated
    /// an additional time (e.g. Wonder Man, Hollywood Hero).
    ExtraPowerUpActivation(Box<PermanentSelector>),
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
    PreventArtifactActivations,
    /// Matching permanents cannot transform (or cannot be turned face up when `face_up_only` is true).
    PreventControlledTransform {
        selector: Box<PermanentSelector>,
        face_up_only: bool,
        during_controller_turn_only: bool,
    },
    ProhibitLifeAndCreatureCosts(ProhibitedCostScope),
    /// Spells/abilities matching `source_controller` (optionally only triggered abilities)
    /// cannot cause the permanent's controller to sacrifice (and optionally exile) matching
    /// permanents (CR 701.17 / 406 / 101.2; e.g. Sigarda, Tajuru Preserver, The Master, Multiplied).
    ProhibitOpponentsCausingSacrifice {
        source_controller: crate::program::PlayerRelation,
        triggered_abilities_only: bool,
        affected_objects: Option<Box<crate::program::ObjectFilter>>,
        prohibit_exile: bool,
    },
    /// Players matching `players` (and/or the enchanted player when `enchanted_player` is true)
    /// can't gain life (CR 119.7: Erebos, Sulfuric Vortex, Grievous Wound).
    PlayersCannotGainLife {
        players: Option<crate::program::PlayerRelation>,
        enchanted_player: bool,
    },
    OthersEnterTapped(Box<PermanentSelector>),
    PreventMatchingActivations {
        selector: Box<PermanentSelector>,
        tap_cost_only: bool,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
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
    /// Players matching this relation cannot play lands (optionally gated by a per-player
    /// condition, optionally restricted to lands played from hand when `from_hand_only` is true,
    /// and optionally restricted to lands matching `filter`, e.g. Null Chamber).
    CantPlayLands {
        player: crate::program::PlayerRelation,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
        from_hand_only: bool,
        filter: Option<Box<crate::program::ObjectFilter>>,
    },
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
    /// Matching permanents entering (or dying, or ward abilities of matching permanents) don't cause abilities to trigger
    /// (CR 603.2 / 603.6a / 603.6c / 702.21: Torpor Orb, Hushbringer, Doorkeeper Thrull, Elesh Norn, Nowhere to Run).
    SuppressEntersTriggers {
        entering: Box<PermanentSelector>,
        source: Option<Box<PermanentSelector>>,
        kind: TriggerSuppressionKind,
    },
    /// Players matching `player` cannot cast spells matching `filter` (optionally gated by a per-player condition),
    /// or when `cant_spend_mana_self` is true, mana cannot be spent to cast the source spell itself (CR 101.2 / 601.2h, e.g. Hogaak).
    ProhibitCasting {
        player: crate::program::PlayerRelation,
        filter: Box<SpellFilter>,
        player_condition: Option<Box<crate::program::ResolutionCondition>>,
        cant_spend_mana_self: bool,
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
    /// `allow_loyalty` is true; or only cycling abilities when `cycling_only` is true;
    /// Faith's Fetters, Damping Matrix, Overwhelming Splendor, Stabilizer).
    PreventMatchingNonManaActivations {
        selector: Box<PermanentSelector>,
        players: Option<crate::program::PlayerRelation>,
        enchanted_player: bool,
        allow_loyalty: bool,
        cycling_only: bool,
    },
    /// Cards in graveyards can't be the targets of spells or abilities (Ground Seal, Silent Gravestone).
    PreventGraveyardTargeting,
    /// Matching permanents can't be sacrificed (Hithlain Rope, Alexios, Assault Suit).
    CannotBeSacrificed(Box<PermanentSelector>),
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
    /// Opponents of source controller can't cast spells during combat (Marisi).
    OpponentsCantCastDuringCombat,
    /// Opponents of source controller can cast spells only any time they could cast a sorcery (Teferi).
    OpponentsSorceryOnly,
    /// Source controller's life total can't change (or damage doesn't cause them to lose life when `damage_only` is true).
    ControllerLifeTotalCantChange {
        damage_only: bool,
    },
    /// Players matching `player` can't search libraries (Stranglehold, Ashiok, Shadow of Doubt),
    /// or when `venture_once_per_turn` is true, can't venture into the dungeon more than once each turn (Keen-Eared Sentry).
    PlayersCantSearchLibraries {
        player: crate::program::PlayerRelation,
        venture_once_per_turn: bool,
    },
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticModifierRule {
    /// When this permanent leaves the battlefield while it has this ability, its active
    /// `StaticContinuousAbility::Battlefield` effects continue until end of turn
    /// (CR 611.2a / 611.3b; Titania's Song).
    LingerStaticAbilitiesUntilEot,
    DoublePlacedCounters,
    AdditionalSelfPlusOneCounter,
    OtherCreaturesEnterWithSourceCounters(SourceCounterCopyMode),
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
    /// Modify counters placed on matching permanents (Hardened Scales, Benevolent Hydra, Branching Evolution).
    ModifyCounters {
        selector: Box<PermanentSelector>,
        counter_kind: Option<crate::effects::CounterKind>,
        add: u8,
        multiply: u8,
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
    /// Modify or invert life gained by players matching `player` (Boon Reflection, Angel of Vitality, Tainted Remedy).
    ModifyLifeGain {
        player: crate::program::PlayerRelation,
        add: u8,
        multiply: u8,
        lose_instead: bool,
        condition: Option<Box<crate::program::ResolutionCondition>>,
    },
    /// Controller gains life rather than losing life from radiation (CR 725.1; Strong, the Brutish Thespian).
    GainLifeFromRadiation,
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
    /// Creatures entering under controller's control enter as a copy of the given source.
    EnterControlledCreaturesAsCopy(EntryCopySource),
    /// Controller's devotion to each color and each combination of colors is increased by `amount` (CR 700.5; Altar of the Pantheon).
    DevotionBonus(u8),
    /// Exempt matching permanents (or all permanents when `selector` is `None`) from the given SBA.
    SbaExemption {
        kind: SbaExemptionKind,
        selector: Option<Box<PermanentSelector>>,
    },
    /// Unspent mana policy as steps and phases end (CR 500.4: Omnath, Kruphix, Horizon Stone, Yurlok).
    UnspentMana(UnspentManaPolicy),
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
    /// Modify per-incarnation activation limits on exhaust or power-up abilities (CR 702.180 / 702.193).
    ActivationLimitModifier(ActivationLimitRule),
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
    /// Room door unlock special actions (CR 709.5e; e.g. Inquisitive Glimmer).
    Unlock,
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
    /// A permanent matching `ObjectFilter` is turned face up (CR 708.8; Panoptic Projektor).
    TurnedFaceUp(crate::program::ObjectFilter),
    /// Casting or copying a spell matching `SpellFilter` (Veyran).
    SpellCastOrCopy(crate::program::SpellFilter),
    /// Dealing combat or any damage (Felix Five-Boots).
    DealsDamage {
        combat_only: bool,
        to_player_only: bool,
        source_controller: crate::program::ControllerFilter,
    },
    /// A permanent matching `ObjectFilter` being dealt damage (CR 603.2d; Wayta, Trainer Prodigy).
    DealtDamage(crate::program::ObjectFilter),
    /// A room ability of a dungeon you own triggers (CR 309.4c; Hama Pashar, Dungeon Delver).
    DungeonRoom,
    /// A player drawing a card causes a triggered ability to trigger (CR 603.2d; Krang, the All-Powerful).
    PlayerDraw,
    /// Disjunction of multiplier cause events (Gandalf the White: enters OR leaves).
    AnyOf(Vec<TriggerMultiplierEvent>),
}

impl TriggerMultiplierEvent {
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        match self {
            Self::Any | Self::DealsDamage { .. } | Self::DungeonRoom | Self::PlayerDraw => {}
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
            Self::Any | Self::DealsDamage { .. } | Self::DungeonRoom | Self::PlayerDraw => Ok(()),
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
    /// CR 702.139a: Companion starting-deck constraint.
    Companion {
        id: StaticAbilityId,
        constraint: CompanionConstraint,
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
    /// (or any color when `to` is empty). When `self_activations_only` is true, applies
    /// only to activating this permanent's own abilities (e.g. Quicksilver Elemental).
    ManaSpendConversion {
        id: StaticAbilityId,
        from: BTreeSet<super::Color>,
        to: BTreeSet<super::Color>,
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
    /// stored as the permanent's last chosen value (Sanctuary Blade, Psychic Paper, Dinosaur Headdress).
    AsBecomesAttachedChoice {
        id: StaticAbilityId,
        choices: Vec<crate::land::EntryTap>,
        /// When true, choose an exiled creature card used to craft this permanent (CR 607.2a).
        choose_crafted_exile_creature: bool,
    },
    /// Controller gets `count` additional vote(s) while voting (Brago's Representative, Ballot Broker, Tivit).
    AdditionalVotes { id: StaticAbilityId, count: u8 },
    /// Static combat-target restriction or forced-player attack requirement (The Aetherspark, Galactus, Public Enemy).
    CombatTargetRule {
        id: StaticAbilityId,
        selector: PermanentSelector,
        rule: CombatTargetRule,
    },
    /// Attacker combat damage assignment override: flexible target division (Cunning Giant, Butcher Orgg)
    /// or defending player assigning attacker's combat damage (CR 510.1c; Defensive Formation).
    FlexibleCombatDamage {
        id: StaticAbilityId,
        selector: PermanentSelector,
        target_filter: Box<crate::program::ObjectFilter>,
        divided_among_defending_and_creatures: bool,
        single_defending_creature: bool,
        /// When true, the defending player assigns combat damage of matching attacking creatures
        /// rather than the attacking player, dividing it freely among blocking creatures.
        defending_player_assigns: bool,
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
    /// Duration-scoped instant-speed special action installed via `TemporaryRuleKind::TemporaryStatic`
    /// (CR 116.2 / CR 611.2a, e.g. Guardian Angel). Activated via `GameCommand::ActivateGranted`
    /// with `effect: EffectInstanceKey::TemporaryStatic(rule_id)` whenever the player has priority.
    InstantSpecialAction {
        id: StaticAbilityId,
        cost: crate::mana::ManaCost,
        body: Box<crate::program::ExecutableBody>,
        /// When true, this special action is active while this card is in its owner's hand
        /// (CR 116.2; e.g. Circling Vultures). When false, it is installed via `TemporaryStatic`.
        from_hand: bool,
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
    /// The last exiled creature card chosen when this Equipment became attached to the creature
    /// (CR 607.2a / 613.1a; e.g. Paleontologist's Pick-Axe // Dinosaur Headdress).
    LastChosenCraftedCardOfAttachedEquipment,
    /// The permanent chosen as this attached Aura/Equipment entered the battlefield
    /// (CR 707.2 / 613.1a; e.g. Metamorphic Alteration).
    EntryChosenPermanentOfAttachedSource,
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
    /// Matching creatures cannot attack a player unless that player cast a spell or put a
    /// nontoken permanent onto the battlefield during their last turn (CR 508.1c, e.g. Arboria).
    CannotBeAttackedUnlessCastOrPutNontokenLastTurn,
    /// The attacking player chooses how each creature blocks each combat (CR 509.1, e.g. Invasion Plans).
    AttackingPlayerChoosesBlockers,
    /// Matching attacking creatures can be blocked only by creatures with the same `TagKey::Partition(partition)` value (CR 702.159).
    BlockedOnlyBySamePartition { partition: u16 },
    /// Matching attacking creatures can't be blocked except by creatures with flying and creatures with the same `TagKey::Partition(partition)` value (Raging River).
    CantBeBlockedExceptByFlyingAndPartition { partition: u16 },
}

/// Target player for [`CombatTargetRule::MustAttackPlayer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MustAttackPlayerTarget {
    /// An opponent of the attacker's controller with the highest life total (Galactus, Devourer of Worlds).
    OpponentWithMostLife,
    /// The controller of the permanent the rule's source is attached to (Public Enemy).
    AttachedController,
    /// A player noted during draft by the attacker's controller for cards with the source's name (e.g. Cogwork Tracker).
    NotedDraftPlayer,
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
            | Self::Companion { id, .. }
            | Self::DeckMaxCopies { id, .. }
            | Self::AlternativePowerCost { id, .. }
            | Self::PayLifeAsManaAbility { id, .. }
            | Self::DynamicCardCopy { id, .. }
            | Self::AsYouCascade { id, .. }
            | Self::InstantSpecialAction { id, .. }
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
            | Self::Companion { id, .. }
            | Self::DeckMaxCopies { id, .. }
            | Self::AlternativePowerCost { id, .. }
            | Self::PayLifeAsManaAbility { id, .. }
            | Self::DynamicCardCopy { id, .. }
            | Self::AsYouCascade { id, .. }
            | Self::InstantSpecialAction { id, .. }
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
            | Self::Companion { .. }
            | Self::DeckMaxCopies { .. }
            | Self::AlternativePowerCost { .. }
            | Self::PayLifeAsManaAbility { .. }
            | Self::GraveyardCountAsNamed { .. }
            | Self::CountersRemainOnZoneChange { .. }
            | Self::CastTargetRestriction { .. } => false,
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
            | Self::InstantSpecialAction { .. }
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
                    | StaticRestriction::ProhibitOpponentsCausingSacrifice { .. }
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
                        | CastPermissionRule::RevealHands { .. }
                        | CastPermissionRule::PlayLibraryTop(_)
                        | CastPermissionRule::PlayLibraryTopMatching { .. }
                        | CastPermissionRule::AdditionalLandPlays(_)
                        | CastPermissionRule::AllPlayersAdditionalLandPlays(_)
                        | CastPermissionRule::UnlimitedLandPlays { .. }
                        | CastPermissionRule::ControllerSpellsCannotBeCountered(_)
                        | CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(_)
                        | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(_)
                        | CastPermissionRule::LookAtSourceExiledCards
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
                | Self::InstantSpecialAction { .. }
                | Self::GraveyardCountAsNamed { .. }
                | Self::DrawRule {
                    rule: StaticDrawRule::NoMaximumHandSize
                        | StaticDrawRule::AllPlayersNoMaximumHandSize
                        | StaticDrawRule::MaxHandSize(_)
                        | StaticDrawRule::MaxHandSizeExpr { .. }
                        | StaticDrawRule::OpponentsAtMostOne
                        | StaticDrawRule::PlayersAtMostOne
                        | StaticDrawRule::DrawFromBottom { .. }
                        | StaticDrawRule::SkipControllerDrawStep
                        | StaticDrawRule::ModifyDraw { .. }
                        | StaticDrawRule::EmptyDrawPutCounters { .. }
                        | StaticDrawRule::PlayersCannotDraw
                        | StaticDrawRule::OpponentsCannotDraw
                        | StaticDrawRule::RevealFirstCardDrawn { .. }
                        | StaticDrawRule::RevealEachCardDrawn { .. },
                    ..
                }
                | Self::UntapRule { .. }
                | Self::Restriction {
                    rule: StaticRestriction::CombatRequiresCityBlessing
                        | StaticRestriction::PreventLoyaltyActivations
                        | StaticRestriction::PreventArtifactActivations
                        | StaticRestriction::PreventControlledTransform { .. }
                        | StaticRestriction::ProhibitLifeAndCreatureCosts(_)
                        | StaticRestriction::ProhibitOpponentsCausingSacrifice { .. }
                        | StaticRestriction::PlayersCannotGainLife { .. }
                        | StaticRestriction::OthersEnterTapped(_)
                        | StaticRestriction::PreventMatchingActivations { .. }
                        | StaticRestriction::PreventMatchingNonManaActivations { .. }
                        | StaticRestriction::IgnoreOpponentsHexproof { .. }
                        | StaticRestriction::ActivateAbilitiesAsThoughHaste(_)
                        | StaticRestriction::PreventGraveyardTargeting
                        | StaticRestriction::CannotBeSacrificed(_)
                        | StaticRestriction::CannotBeUntapped(_)
                        | StaticRestriction::CantBeTargetedBy { .. }
                        | StaticRestriction::CantBeTargetedByExtended { .. }
                        | StaticRestriction::ControllerOneSpellPerTurn
                        | StaticRestriction::OpponentsCantCastDuringCombat
                        | StaticRestriction::OpponentsSorceryOnly
                        | StaticRestriction::ControllerLifeTotalCantChange { .. }
                        | StaticRestriction::PlayersCantSearchLibraries { .. }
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
                        | StaticRestriction::PreventCounters { .. }
                        | StaticRestriction::OneSpellPerTurn
                        | StaticRestriction::SuppressEntersTriggers { .. }
                        | StaticRestriction::ProhibitCasting { .. }
                        | StaticRestriction::EnterUntapped(_)
                        | StaticRestriction::ProhibitEntering(_)
                        | StaticRestriction::FlashSacrificeAtCleanup,
                    ..
                }
                | Self::Modifier {
                    rule: StaticModifierRule::SbaExemption { .. }
                        | StaticModifierRule::AttachmentRestriction(_)
                        | StaticModifierRule::ThresholdDesignation(_)
                        | StaticModifierRule::DoublePlacedCounters
                        | StaticModifierRule::LingerStaticAbilitiesUntilEot
                        | StaticModifierRule::AdditionalSelfPlusOneCounter
                        | StaticModifierRule::OtherCreaturesEnterWithSourceCounters(_)
                        | StaticModifierRule::OthersEnterWithCounters { .. }
                        | StaticModifierRule::OthersEnterWithCountersExpr { .. }
                        | StaticModifierRule::ModifyCounters { .. }
                        | StaticModifierRule::HalveOpponentCounters
                        | StaticModifierRule::ModifyTokens { .. }
                        | StaticModifierRule::ModifyTokenSubtype { .. }
                        | StaticModifierRule::BonusTokenOnCreate { .. }
                        | StaticModifierRule::ModifyLifeGain { .. }
                        | StaticModifierRule::GainLifeFromRadiation
                        | StaticModifierRule::UnspentMana(_)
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
                        | StaticModifierRule::SpendManaAsAnyColor { .. }
                        | StaticModifierRule::DevotionBonus(_),
                    ..
                }
        )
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
                | SpellCostModifier::AlternativeForMatching { filter, .. } => {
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
                | ReplaceableEvent::Connive { filter }
                | ReplaceableEvent::Untap { filter, .. }
                | ReplaceableEvent::Destroy { filter }
                | ReplaceableEvent::CyclingDraw { filter, .. }
                | ReplaceableEvent::AssembleContraption { filter } = event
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
                    | StaticReplacementAction::EnterUnderRuleController
                    | StaticReplacementAction::EnterAsCreatureTypesAndBasePt { .. }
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
                    | StaticReplacementAction::RemoveAllCountersInstead(_) => {}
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
                StaticRestriction::OthersEnterTapped(sel)
                | StaticRestriction::PreventControlledTransform { selector: sel, .. }
                | StaticRestriction::PreventMatchingActivations { selector: sel, .. }
                | StaticRestriction::PreventMatchingNonManaActivations { selector: sel, .. }
                | StaticRestriction::IgnoreOpponentsHexproof { selector: sel, .. }
                | StaticRestriction::ActivateAbilitiesAsThoughHaste(sel)
                | StaticRestriction::CannotBeSacrificed(sel)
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
                _ => {}
            },
            Self::Modifier { rule, .. } => match rule {
                StaticModifierRule::OtherCreaturesEnterWithSourceCounters(
                    SourceCounterCopyMode::OneOfEachSourceKind(sel),
                ) => {
                    crate::characteristics::text::rewrite_selector_creature_type(change, sel);
                }
                StaticModifierRule::SbaExemption {
                    selector: Some(sel),
                    ..
                }
                | StaticModifierRule::ActivationLimitModifier(
                    ActivationLimitRule::ExtraPowerUpActivation(sel),
                ) => {
                    crate::characteristics::text::rewrite_selector_creature_type(change, sel);
                }
                StaticModifierRule::AttachmentRestriction(filter) => {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                StaticModifierRule::ModifyLifeGain {
                    condition: Some(condition),
                    ..
                } => {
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
                SpellCostModifier::OptionalPayLifeColorDiscount { filter, .. } => {
                    if let Some(f) = filter {
                        return f
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                    }
                    return Ok(());
                }
                SpellCostModifier::OptionalVariableManaEntryCounters { filter, .. }
                | SpellCostModifier::AdditionalExtraCost { filter, .. } => {
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::FirstSpellRule { filter, .. } => {
                    return filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                }
                SpellCostModifier::AlternativeForMatching { filter, mana, .. } => {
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
                SpellCostModifier::IncreaseExceptType { .. }
                | SpellCostModifier::ChosenTypeOneLessOfEachColor
                | SpellCostModifier::FreeColorlessHandSpellOnce
                | SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce
                | SpellCostModifier::NonartifactSpellsHaveImprovise
                | SpellCostModifier::HighManaValueProtected { .. }
                | SpellCostModifier::MinimumTotalCost { .. } => return Ok(()),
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
                | CastPermissionRule::RevealHands { .. }
                | CastPermissionRule::PlayLibraryTop(_)
                | CastPermissionRule::GraveyardCreatureCast
                | CastPermissionRule::GraveyardLandPlay
                | CastPermissionRule::ColorlessHandSpellsHaveCascade { .. }
                | CastPermissionRule::AdditionalLandPlays(_)
                | CastPermissionRule::AllPlayersAdditionalLandPlays(_)
                | CastPermissionRule::UnlimitedLandPlays { .. }
                | CastPermissionRule::LookAtSourceExiledCards
                | CastPermissionRule::TapFilterForMana { .. }
                | CastPermissionRule::LookAtFaceDown { .. } => return Ok(()),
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
                | ReplaceableEvent::Connive { filter }
                | ReplaceableEvent::Untap { filter, .. }
                | ReplaceableEvent::Destroy { filter } = event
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
                    StaticReplacementAction::Skip
                    | StaticReplacementAction::RollExtraDieIgnoreLowest
                    | StaticReplacementAction::RollExtraDieIgnoreHighest
                    | StaticReplacementAction::RollExtraDieIgnoreChosen
                    | StaticReplacementAction::PlaneswalkLookReorder { .. }
                    | StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                    | StaticReplacementAction::ModifyDieRollResult { .. }
                    | StaticReplacementAction::EnterUnderRuleController
                    | StaticReplacementAction::EnterAsCreatureTypesAndBasePt { .. }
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
                    | StaticReplacementAction::RemoveAllCountersInstead(_) => {}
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
                            && body.target == crate::program::BodyTarget::None;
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
            Self::AsYouCascade { body, .. } | Self::InstantSpecialAction { body, .. } => {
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
            | Self::AsBecomesAttachedChoice { .. }
            | Self::ManaSpendConversion { .. }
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
                    StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(selector) => {
                        return selector.validate(vocabulary);
                    }
                    StaticUntapRule::UntapCap { filter, .. } => {
                        return filter
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType);
                    }
                    StaticUntapRule::OnlyUntapChosenType { allowed_types, .. }
                        if allowed_types.is_empty() =>
                    {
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
                    StaticModifierRule::OtherCreaturesEnterWithSourceCounters(
                        SourceCounterCopyMode::OneOfEachSourceKind(selector),
                    ) => {
                        selector.validate(vocabulary)?;
                    }
                    StaticModifierRule::SbaExemption {
                        selector: Some(selector),
                        ..
                    }
                    | StaticModifierRule::ActivationLimitModifier(
                        ActivationLimitRule::ExtraPowerUpActivation(selector),
                    ) => {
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
                            || matches!(contribution, PowerAbilityContribution::Bonus(0))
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
                        condition,
                        ..
                    } => {
                        if (*multiply == 0 && (*add != 0 || *lose_instead))
                            || (!*lose_instead && *add == 0 && *multiply == 1)
                        {
                            return Err(CharacteristicDefinitionError::EmptyParts);
                        }
                        if let Some(cond) = condition {
                            cond.validate_world(vocabulary)
                                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                        }
                    }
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
                        DefiningPart::LandTypes { types, .. } => {
                            if types.is_empty() {
                                return Err(CharacteristicDefinitionError::EmptyParts);
                            }
                        }
                        DefiningPart::CreatureTypes(DefiningCreatureTypes::All)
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
                StaticPart::Text(super::StaticTextChange::CreatureType(change)) => {
                    validate_subtypes(&BTreeSet::from([change.from, change.to]), vocabulary)?;
                }
                StaticPart::Text(super::StaticTextChange::AllColorWordsToSourceEntryColor) => {}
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
                StaticPart::SetPower(expression) | StaticPart::SetToughness(expression) => {
                    expression.validate(vocabulary)?;
                }
                StaticPart::GrantRestriction(restriction) => {
                    validate_static_restriction(restriction, vocabulary)?;
                }
                StaticPart::GrantStatic(ability) => {
                    super::world_eval::validate_granted_static_ability(ability, vocabulary)?;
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
                StaticPart::Names(_)
                | StaticPart::InheritCounteredCreatureAbilities
                | StaticPart::InheritZoneAbilities { .. }
                | StaticPart::InheritExiledCreatureAbilities
                | StaticPart::ControlSourceController { .. }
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
                | StaticPart::RetainSourceAttachmentOnProtection(_)
                | StaticPart::GrantProtectionControlledColors
                | StaticPart::ModifyPTPerOwnColor { .. }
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
        StaticRestriction::OthersEnterTapped(selector)
        | StaticRestriction::PreventControlledTransform { selector, .. }
        | StaticRestriction::PreventMatchingActivations { selector, .. }
        | StaticRestriction::PreventMatchingNonManaActivations { selector, .. }
        | StaticRestriction::IgnoreOpponentsHexproof { selector, .. }
        | StaticRestriction::ActivateAbilitiesAsThoughHaste(selector)
        | StaticRestriction::CannotBeSacrificed(selector)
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
        _ => Ok(()),
    }
}

/// Trigger event family suppressed by [`StaticRestriction::SuppressEntersTriggers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TriggerSuppressionKind {
    /// Suppress enters-the-battlefield triggers (CR 603.6a: Torpor Orb, Doorkeeper Thrull, Elesh Norn).
    Enters,
    /// Suppress both enters-the-battlefield and dies triggers (CR 603.6a / 603.6c: Hushbringer).
    EntersOrDies,
    /// Suppress ward triggers of matching permanents (CR 702.21: Nowhere to Run).
    Ward,
}

/// Unspent mana expiration policy as steps and phases end (CR 500.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnspentManaPolicy {
    /// Retain unspent mana of the specified colors and/or colorless for matching players (Omnath, Leyline Tyrant).
    Retain {
        colors: crate::program::ColorMask,
        include_colorless: bool,
        players: crate::program::PlayerRelation,
    },
    /// Convert unspent mana into `ManaType` instead of emptying (Kruphix, Horizon Stone).
    Convert(ManaType),
    /// A player losing unspent mana loses that much life (Yurlok of Scorch Thrash).
    LoseLife,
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
        Self::UnspentMana(UnspentManaPolicy::Retain {
            colors,
            include_colorless,
            players: crate::program::PlayerRelation::Controller,
        })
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
