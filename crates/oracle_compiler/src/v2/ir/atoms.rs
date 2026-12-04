//! Core atomic IR types (keywords, counters, zones, filters, subjects, values, conditions)
//! re-exported from [`super`].

use serde::{Deserialize, Serialize};

use crate::ast::{
    CardTypeMask, ColorArity, ColorMask, CombatState, CompareOp, ControllerRelation,
    PlayerStatKind, Rounding, StatKind, SupertypeMask, TurnStepAst,
};

use super::{Ability, Cost, CountSpec, Effect, Replacement, StaticAbility};

/// Source byte span inside a normalized clause or face.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// Structured fail-closed parse error carrying exact source span and diagnostic reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParseError {
    pub span: Span,
    pub stage: ParseStage,
    pub message: String,
    pub text: String,
}

/// Pipeline stage where a `v2` parse error occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParseStage {
    Lexer,
    Cost,
    Trigger,
    Effect,
    Static,
    Replacement,
    Face,
}

/// Top-level compiled card in `v2::ir`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledCardV2 {
    pub oracle_id: String,
    pub name: String,
    pub layout: String,
    pub faces: Vec<CompiledFaceV2>,
    pub strictly_compiled: bool,
}

/// Compiled single card face in `v2::ir`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledFaceV2 {
    pub name: String,
    pub type_line: String,
    pub keywords: Vec<KeywordSpec>,
    pub abilities: Vec<Ability>,
    pub spell_effects: Vec<Effect>,
    pub statics: Vec<StaticAbility>,
    pub replacements: Vec<Replacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cleave_unbracketed_effects: Vec<Effect>,
    pub errors: Vec<ParseError>,
}

impl CompiledFaceV2 {
    /// True when every line/clause on this face parsed fail-closed with zero leftover tokens.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Typed mana symbol atom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManaSymbol {
    White,
    Blue,
    Black,
    Red,
    Green,
    Colorless,
    Snow,
    Generic(u16),
    VariableX,
    Tap,
    Untap,
    Energy,
    Ticket,
    Pawprint,
    AnyPhyrexian,
    Hybrid(Box<ManaSymbol>, Box<ManaSymbol>),
    Phyrexian(Box<ManaSymbol>),
}

/// Sequence of mana symbols (e.g. `{1}{R}`, `{U}{B}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManaCost {
    pub symbols: Vec<ManaSymbol>,
}

/// Typed keyword ability or keyword action identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeywordKind {
    Flying,
    FirstStrike,
    DoubleStrike,
    Deathtouch,
    Haste,
    Hexproof,
    Indestructible,
    Lifelink,
    Menace,
    Reach,
    Trample,
    Vigilance,
    Defender,
    Flash,
    Shroud,
    Ward,
    Equip,
    Kicker,
    Multikicker,
    Flashback,
    Cycling,
    Suspend,
    Spree,
    Protection,
    Enchant,
    Toxic,
    Afflict,
    Annihilator,
    Cascade,
    Convoke,
    Delve,
    Prowess,
    Wither,
    Infect,
    Undying,
    Persist,
    Exalted,
    Extort,
    Fear,
    Intimidate,
    Skulk,
    Shadow,
    Horsemanship,
    Flanking,
    Banding,
    Changeling,
    Devoid,
    Storm,
    SplitSecond,
    Rebound,
    Retrace,
    Buyback,
    Entwine,
    Overload,
    Miracle,
    Foretell,
    Plot,
    Warp,
    Escape,
    Unearth,
    Blitz,
    Dash,
    Evoke,
    Bestow,
    Ninjutsu,
    Morph,
    Disguise,
    Crew,
    Saddle,
    Station,
    Partner,
    Companion,
    Fuse,
    Plainswalk,
    Islandwalk,
    Swampwalk,
    Mountainwalk,
    Forestwalk,
    Landwalk,
    CumulativeUpkeep,
    Affinity,
    Madness,
    Echo,
    Megamorph,
    Vanishing,
    Fading,
    Soulbond,
    Evolve,
    Outlast,
    Exploit,
    Renown,
    Awaken,
    Surge,
    Emerge,
    Escalate,
    Fabricate,
    Improvise,
    Aftermath,
    Embalm,
    Eternalize,
    Ascend,
    Assist,
    JumpStart,
    Mentor,
    Riot,
    Spectacle,
    Afterlife,
    Mutate,
    Encore,
    Boast,
    Disturb,
    Decayed,
    Daybound,
    Nightbound,
    Cleave,
    Training,
    Reconfigure,
    Compleated,
    Casualty,
    Myriad,
    ReadAhead,
    Enlist,
    Squad,
    Prototype,
    ForMirrodin,
    Backup,
    Bargain,
    Craft,
    Offspring,
    Impending,
    StartYourEngines,
    Harmonize,
    Mobilize,
    Phasing,
    Rampage,
    Bushido,
    Modular,
    Sunburst,
    Dredge,
    Bloodthirst,
    Graft,
    Ripple,
    Recover,
    Frenzy,
    Absorb,
    AuraSwap,
    Fortify,
    Gravestorm,
    Poisonous,
    Transfigure,
    Champion,
    Hideaway,
    Prowl,
    Reinforce,
    Conspire,
    Devour,
    LevelUp,
    UmbraArmor,
    BattleCry,
    LivingWeapon,
    Scavenge,
    Unleash,
    Cipher,
    Tribute,
    Dethrone,
    HiddenAgenda,
    Melee,
    Undaunted,
    Ingest,
    Meld,
    Ravenous,
    Demonstrate,
    Freerunning,
    Splice,
    NinjutsuCommander,
    Typecycling,
    BasicLandcycling,
    ChooseABackground,
    DoctorsCompanion,
    FriendsForever,
    JobSelect,
    MoreThanMeetsTheEye,
    LivingMetal,
    Soulshift,
    Firebending,
    Replicate,
    Sneak,
    Teamwork,
    Mayhem,
    Amplify,
    Gift,
    Provoke,
    Transmute,
    Increment,
    Paradigm,
    Offering,
    Haunt,
    Storied,
    Tiered,
    WebSlinging,
    Epic,
    // --- Stage 4C Final 422 ---
    StickerKicker,
    SpaceSculptor,
    BandsWithOther,
}

/// Typed sticker category (`name`, `art`, `ability`, `power and toughness`, or any).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StickerKind {
    Any,
    Name,
    Art,
    Ability,
    PowerToughness,
}

/// Typed Bloomburrow Gift kind (`Gift a card`, `Gift a Treasure`, `Gift a tapped Fish`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GiftKind {
    Card,
    Treasure,
    Food,
    TappedFish,
    Octopus,
    ExtraTurn,
}

/// Optional typed parameter on a keyword (e.g. `Equip {2}`, `Ward {1}`, `Protection from red`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeywordParam {
    Cost(Vec<Cost>),
    Number(u16),
    NumberAndCost(u16, Vec<Cost>),
    CostAndBasePt(Vec<Cost>, i32, i32),
    FilterAndCost(Box<ObjectFilter>, Vec<Cost>),
    Filter(Box<ObjectFilter>),
    Color(ColorMask),
    ChosenColor,
    ChosenPlayer,
    ChosenCardName,
    Everything,
    Gift(GiftKind),
    VariableX,
    VariableXBound(Box<ValueExpr>),
    PartnerName(String),
    // --- Stage 4B Pillar 5 ---
    FilterAndNumber(Box<ObjectFilter>, ValueExpr),
    // --- Stage 4C Final 422 ---
    ChosenCardType,
    ChosenSubtype,
    /// `from each color among <filter>` (distinct from `Filter` so e.g. Empty-Shrine Kannushi
    /// is never conflated with "protection from permanents you control").
    ColorsAmong(Box<ObjectFilter>),
    /// Structured payload for `Craft with <materials> <cost>` (CR 702.167).
    Craft {
        cost: Vec<Cost>,
        materials: Vec<CraftMaterialSpec>,
    },
}

/// One material requirement of a `Craft with <materials> <cost>` keyword (CR 702.167).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftMaterialSpec {
    /// Minimum number of matching permanents/graveyard cards to exile.
    pub min_count: u8,
    /// Maximum number (`Some(n)` for exact count `n`; `None` for `"<n> or more"`).
    pub max_count: Option<u8>,
    /// Filter describing the required material (default `ObjectFilter` = any other permanent/card).
    pub filter: ObjectFilter,
}

/// Typed keyword ability specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeywordSpec {
    pub kind: KeywordKind,
    pub param: Option<KeywordParam>,
}

/// Typed counter kind (eliminates `"a"`, `"an"`, `""`, and raw prose).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CounterKind {
    PlusOnePlusOne,
    MinusOneMinusOne,
    Loyalty,
    Time,
    Energy,
    Poison,
    Experience,
    Finality,
    Stun,
    Charge,
    Spore,
    Slumber,
    Lore,
    Shield,
    Oil,
    StunOrKeyword(KeywordKind),
    /// Arbitrary P/T counter (e.g. `-2/-2`, `+0/+1`, `+2/+2`).
    Pt(i8, i8),
    /// Explicitly unspecified counter kind (e.g. `Move a counter from ...`).
    Any,
    /// Single-word named custom counter (validated non-article, no spaces).
    Named(String),
}

/// Typed player reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerRef {
    You,
    TargetPlayer,
    TargetOpponent,
    EachPlayer,
    EachOpponent,
    EachOtherPlayer,
    EachOtherOpponent,
    AnyOpponent,
    AnyPlayer,
    ThatPlayer,
    DefendingPlayer,
    ActivePlayer,
    EnchantedPlayer,
    ItsController,
    ItsOwner,
    ThatObjectController,
    ThatSpellController,
    ChosenPlayer,
    LowestLifePlayer,
    HighestLifePlayer,
    MostObjectsPlayer,
    SearchedLibraryPlayer,
    // --- Stage 4B Pillar 5 ---
    PlayerToYourRight,
    PlayerToYourLeft,
    PlayerToTheirRight,
    PlayerToTheirLeft,
    OpponentToYourRight,
    OpponentToYourLeft,
    HighBidder,
    OpponentWithMostCardsInHand,
    OpponentWithMostLife,
    AttackingPlayer,
    TheVoter,
    FirstPlayer,
    SecondPlayer,
    StartingPlayer,
    Monarch,
    ItsControllersOpponents,
    ThatPlayersOpponents,
    EachTeammate,
    EachPlayerOnYourTeam,
    AnotherOpponent,
    NextOpponentInTurnOrder,
    // --- Stage 4C Final 422 ---
    OtherChosenPlayer,
    NotedPlayer,
    AnyOtherPlayer,
    PlayerWhoseTurnItIs,
    NextPlayerInChosenDirection,
    TiedPlayers,
    EachPlayerWithFewest,
    EachPlayerWithHighest,
    EachPlayerNotLowest,
    EachDefendingPlayer,
    Targeted {
        scope: PlayerTargetScope,
        count: PlayerTargetCount,
        filter: PlayerTargetFilter,
    },
    ThosePlayers,
    ThoseOpponents,
    TargetSpellController,
}

/// Scope for a compositional targeted player reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerTargetScope {
    AnyPlayer,
    Opponent,
}

/// Cardinality for a compositional targeted player reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerTargetCount {
    One,
    UpToOne,
    AnyNumber,
    YouAndAnother,
}

/// Additional relation/turn filter for a compositional targeted player reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerTargetFilter {
    Any,
    WhoseTurnItIs,
    OtherThanThatPlayer,
}

/// Typed zone category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneKind {
    Battlefield,
    Hand,
    Graveyard,
    Library,
    Exile,
    CommandZone,
    Stack,
    OutsideTheGame,
    // --- Stage 4C Final 422 ---
    PlanarDeck,
    DraftPool,
    BoosterPack,
}

/// Typed zone ownership qualifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneOwner {
    Default,
    You,
    Opponent,
    Opponents,
    TargetOpponent,
    TargetPlayer,
    DefendingPlayer,
    ThatPlayer,
    EachPlayer,
    Any,
    All,
    ItsOwner,
    TheirOwners,
    ItsController,
    TheirControllers,
    ThatCreatureOwner,
    // --- Stage 4C Final 422 ---
    ThoseOpponents,
    ThosePlayers,
    EnchantedPlayer,
}

/// Typed zone reference (zone + owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneRef {
    pub zone: ZoneKind,
    pub owner: ZoneOwner,
}

/// Position inside a library destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryPosition {
    Top,
    Bottom,
    TopOrBottom,
    Shuffled,
    FromTop(u16),
}

/// Order when placing multiple cards into a library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryOrder {
    AnyOrder,
    RandomOrder,
}

/// Typed destination for zone moves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneDest {
    pub zone: ZoneKind,
    pub owner: ZoneOwner,
    pub library_position: Option<LibraryPosition>,
    pub library_order: Option<LibraryOrder>,
    pub under_control: Option<ZoneOwner>,
}

/// Typed entry modifiers for battlefield/exile/token creation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryModifiers {
    pub tapped: bool,
    pub attacking: bool,
    pub face_down: bool,
    #[serde(default)]
    pub cloak: bool,
    #[serde(default)]
    pub airbend: bool,
    pub transformed: bool,
    pub with_counter: Option<(CounterKind, u16)>,
    pub attached_to: Option<Box<SubjectRef>>,
}

/// Bitflags for `ObjectFilter`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterFlags(pub u32);

impl FilterFlags {
    pub const EMPTY: Self = Self(0);
    pub const EXCLUDE_SELF: Self = Self(1 << 0);
    pub const DIFFERENT_NAMES: Self = Self(1 << 1);
    pub const ATTACKED_THIS_TURN: Self = Self(1 << 2);
    pub const DEALT_DAMAGE_THIS_TURN: Self = Self(1 << 3);
    pub const DIED_THIS_TURN: Self = Self(1 << 4);
    pub const ENTERED_THIS_TURN: Self = Self(1 << 5);
    pub const MODIFIED: Self = Self(1 << 6);
    pub const EQUIPPED: Self = Self(1 << 7);
    pub const ENCHANTED: Self = Self(1 << 8);
    pub const FACE_DOWN: Self = Self(1 << 9);
    pub const FACE_UP: Self = Self(1 << 10);
    pub const IS_COMMANDER: Self = Self(1 << 11);
    pub const NOT_COMMANDER: Self = Self(1 << 12);
    pub const WITH_ANY_COUNTER: Self = Self(1 << 13);
    pub const WITHOUT_COUNTERS: Self = Self(1 << 14);
    pub const EXILED_WITH_SELF: Self = Self(1 << 15);
    pub const LKI_PAST_TENSE: Self = Self(1 << 16);
    pub const TRANSFORMED: Self = Self(1 << 17);
    pub const KICKED: Self = Self(1 << 18);
    pub const GOADED: Self = Self(1 << 19);
    pub const SUSPECTED: Self = Self(1 << 20);
    pub const WARPED: Self = Self(1 << 21);
    pub const SUSPENDED: Self = Self(1 << 22);
    pub const DIFFERENT_POWERS: Self = Self(1 << 23);
    pub const HAS_ADVENTURE: Self = Self(1 << 24);
    pub const HAS_X_IN_MANA_COST: Self = Self(1 << 25);
    pub const AT_RANDOM: Self = Self(1 << 26);
    pub const SINGLE_TARGET: Self = Self(1 << 27);
    pub const BOTH_COLORS: Self = Self(1 << 28);
    pub const STICKERED: Self = Self(1 << 29);
    pub const RENOWNED: Self = Self(1 << 30);
    pub const NOT_ON_BATTLEFIELD: Self = Self(1 << 31);

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Prior-action reference kind within the same resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriorActionKind {
    ExiledThisWay,
    SacrificedThisWay,
    DestroyedThisWay,
    DiscardedThisWay,
    RevealedThisWay,
    RevealedByOtherPlayer,
    ReturnedThisWay,
    MilledThisWay,
    TappedThisWay,
    DealtDamageThisWay,
    DamagePreventedThisWay,
    EnergyPaidThisWay,
    SearchedThisWay,
    CreatedThisWay,
    CastThisWay,
    ExcessDamageThisWay,
    LookedAtScryingThisWay,
    CountersRemovedThisWay,
    LifePaidAsEntered,
    LifeGainedThisWay,
    LifeLostThisWay,
    DifferenceThisWay,
    DieRollResult,
    ChosenThisWay,
    NotChosenThisWay,
    ThatMany,
    // --- Stage 4B Pillar 5 ---
    ShuffledThisWay,
    GoadedThisWay,
    ManaLostThisWay,
    ManaPaidThisWayPrior,
    CounteredThisWay,
    GainedControlThisWay,
    PhasedOutThisWay,
    PutIntoHandThisWay,
    PlayedOrCastThisWay,
    // --- Stage 4C Final 422 ---
    BecameCreatureThisWay,
}

/// Shared characteristic property for relational predicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharedProperty {
    Color,
    CardType,
    PermanentType,
    CreatureType,
    LandType,
    Name,
    ManaValue,
    Power,
    Toughness,
}

/// Stat bound predicate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatBound {
    pub stat: StatKind,
    pub op: CompareOp,
    pub value: Box<ValueExpr>,
    /// True when the bound constrains the *combined total* across multiple chosen objects
    /// (e.g. "with total mana value 10 or less") rather than each object individually.
    #[serde(default)]
    pub total: bool,
}

/// Structured relational predicate on `ObjectFilter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterPredicate {
    AnyOf(Vec<ObjectFilter>),
    AttachedTo(Box<SubjectRef>),
    SharesPropertyWith {
        property: SharedProperty,
        reference: Box<SubjectRef>,
        negated: bool,
    },
    AffectedByPriorAction(PriorActionKind),
    NthSpellCastThisTurn(u8),
    Exclude(Box<SubjectRef>),
    TargetsSubject(Box<SubjectRef>),
    AttackedPlayerThisTurn(PlayerRef),
    DealtDamageToPlayerThisTurn(PlayerRef),
    ControlledByDifferentPlayers,
    FromOutsideHand,
    NotOwnedByController,
    NotManaAbility,
    HasCounterKind(CounterKind),
    HasNamedAbility(KeywordKind),
    HasManaAbility,
    HasBasicLandType,
    HasNameSticker,
    AmongPriorCards,
    OfChosenPlayer(PlayerRef),
    OfChosenColor,
    OfChosenCreatureType,
    OfChosenName,
    ManaCostIn(Vec<ManaCost>),
    InChosenPile,
    DrawnThisTurn,
    NamedSelf,
    Named(String),
    DealtDamageBySelfThisTurn,
    KickedWith(ManaCost),
    Modal,
    GreatestStat {
        stat: StatKind,
        scope: Box<ObjectFilter>,
    },
    LeastStat {
        stat: StatKind,
        scope: Box<ObjectFilter>,
    },
    SameController,
    OwnedAndControlledByYou,
    OfThatColor,
    LesserManaValue {
        or_equal: bool,
    },
    // --- Stage 4B Pillar 5 ---
    ManaValueParity {
        odd: bool,
    },
    ManaValueOfChosenQuality,
    MinCardTypes(u8),
    MinCreatureTypes(u8),
    DealtDamageBy {
        source: Box<ObjectFilter>,
        combat_only: bool,
        this_turn: bool,
    },
    DealtDamageToPlayer {
        player: PlayerRef,
        combat_only: bool,
    },
    DoubleFaced,
    Prepared,
    Foretold,
    Plotted,
    WasTurnedFaceUpThisTurn,
    PutCountersOnThisTurn {
        by: Option<PlayerRef>,
        kind: Option<CounterKind>,
    },
    ConvokedSelf,
    SaddledSelfThisTurn,
    CrewedBy(Box<SubjectRef>),
    FoughtThisTurn,
    NotPutThereThisCombat,
    CanEnchant(Box<SubjectRef>),
    CanBeEnchantedBy(Box<SubjectRef>),
    CouldTarget(Box<SubjectRef>),
    CouldBeTargetedBy(Box<SubjectRef>),
    WithActivatedAbility {
        non_mana_only: bool,
    },
    AttackingTarget(Box<SubjectRef>),
    BlockingTarget(Box<SubjectRef>),
    BlockedByTarget(Box<SubjectRef>),
    AttackingAlone,
    HasMostVotes,
    ExiledBySourceYouControlled {
        include_spells: bool,
    },
    UsedToCraft,
    SharesAllCardTypes,
    SharesAnyCardTypeWith(Box<SubjectRef>),
    SharesChosenTypeWith(Box<SubjectRef>),
    SharesColorWithManaSpent,
    CouldProduceMana(ManaSymbol),
    CastThisTurn,
    NotControlledContinuously,
    OfPlayerChoice(PlayerRef),
    MinCounters {
        kind: Option<CounterKind>,
        count: u16,
    },
    CardsAboveInGraveyard {
        filter: Box<ObjectFilter>,
        min_count: u8,
        directly: bool,
    },
    ControlledByPlayerMatching(Box<ConditionExpr>),
    ControlledByPlayerRef(PlayerRef),
    WithoutTapInActivationCost,
    PreviouslyDealtDamageBy {
        source: Box<SubjectRef>,
        combat_only: bool,
    },
    ActivatedThisTurn,
    AttackedOrBlockedThisTurn,
    AttackedThisCombat,
    DealtCombatDamageThisTurn,
    PutOntoBattlefieldWithSelf,
    ControlledContinuouslySinceTurnStart(PlayerRef),
    AttackedLastTurn(Option<PlayerRef>),
    BlockedByOnlySelf,
    NotBlockedByOther {
        blocker: Box<ObjectFilter>,
        this_combat: bool,
    },
    SharesColorWithMostRecentSpell,
    SharesColorWithManaProduced,
    ColorNotInCommanderIdentity(PlayerRef),
    ManaValueOtherThanChosen,
    TargetOfSpell,
    AlreadyChosen,
    NotAlreadyChosen,
    VotedSameChoiceAsYou,
    VotedDifferentChoiceFromYou,
    TappedLandForManaThisTurn,
    DealtCombatDamageByCount {
        filter: Box<ObjectFilter>,
        min_count: u8,
    },
    CastByPlayerThisTurn(PlayerRef),
    SurveilledThisTurn(PlayerRef),
    ExactColorCount(u8),
    NotExactColorCount(u8),
    EnteredSinceLastTurnEnded(PlayerRef),
    MilledThisTurn,
    WithTapActivatedAbility,
    AttackingSameTargetAs {
        reference: Box<SubjectRef>,
        opponents_only: bool,
    },
    BandedWithSelf,
    SplicedOntoThatSpell,
    PutIntoHandThisWay {
        actor: Option<PlayerRef>,
    },
    ExactlyThoseColors,
    IsTheCopy,
    FromSource(Box<ObjectFilter>),
    // --- Stage 4C Final 422 ---
    WithSticker {
        kind: StickerKind,
        min_letters: Option<u8>,
        max_letters: Option<u8>,
        starts_with_chosen_letter: bool,
        max_ticket_cost: Option<Box<ValueExpr>>,
    },
    OriginallyPrintedInExpansion(String),
    BlockedOrWasBlockedThisTurn {
        by: Option<Box<ObjectFilter>>,
        only_by: Option<Box<SubjectRef>>,
        negated_other_blocker: bool,
    },
    OfNotedCharacteristic {
        kind: super::CharacteristicKind,
        for_cards_named: Option<String>,
    },
    ExiledWithCardsNamed(String),
    DraftedNotInDeck,
    InSectorOfChoice,
    InSameSector,
    InPileWithChosenLabel,
    CouldProduceAnyManaOf(Box<SubjectRef>),
    TappedToPayForAbilitiesThisTurn(Box<SubjectRef>),
    CycledOrDiscardedThisTurn(PlayerRef),
    CounterPutNotRemovedWithSelf(CounterKind),
    CausedGuessOrPileThisTurn,
    NotPhasedOutWithSelf,
    NotAttackedBySelfLastCombat,
    /// Restricts an `is_ability` filter to activated abilities only (excluding triggered abilities).
    ActivatedAbilityOnly,
    BlockedBySubjectThisTurn(Box<SubjectRef>),
    DealtDamageBySelfThisGame,
    CanBlockAdditionalCreatures,
    ManaCostPayableBySpentX,
    ExactColorsPlusOne,
    PowerOfChosenQuality,
    WithVotesAtLeast(u8),
    DidntAttackExceptSummoningSick,
    ChosenForOpponent,
    PlayerStatComparison {
        stat: PlayerStatKind,
        op: CompareOp,
        reference: PlayerRef,
    },
    PlayerFilterCountComparison {
        filter: Box<ObjectFilter>,
        op: CompareOp,
        reference: PlayerRef,
        is_opponent: bool,
    },
    PlayerCoinOutcome {
        heads: bool,
    },
    PlayerChoseNumber {
        highest: bool,
        lowest: bool,
        negated: bool,
        exact_that_number: bool,
    },
    PlayerChoseOption(String),
    PlayerRevealedExtremeItems {
        fewest: bool,
    },
    PlayerExiledGreatestManaValue {
        revealed: bool,
    },
    PlayerDiscardedSharedCardType,
    PlayerWhoDid,
    PlayerNotedForCardsNamed(String),
    PlayerDraftedCardsNamed(String),
    AttackingSameTargetAsOpponent,
    CastBeforeThisTurn(PlayerRef),
    ManaValueEqualToChosenNumber,
    CardOfEachColor {
        nonland: bool,
    },
    WithNotedCounters,
    WithFirstChosenType,
    DraftColorsForCardsNamed(String),
    HasNonbasicLandType,
    InEachSector,
    DealtDamageToSubjectThisTurn(Box<SubjectRef>),
    OfChosenPlaneswalkerType,
    OfChosenKind,
    LoyaltyAbility,
    OrCouldProduceMana(ManaSymbol),
    IsRingBearer,
    IsOpponentOfThatPlayer,
    HistoricalBlockerZoneOwner {
        controlled: Box<SubjectRef>,
        blocker: Box<SubjectRef>,
    },
    CouldNotAttack,
    NotTargetedBy(Box<ObjectFilter>),
}

/// Strictly-typed orthogonal object filter with explicit AND (`all_types`) vs OR (`any_types`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectFilter {
    /// Conjunctive card-type mask (e.g. `artifact creature` -> ARTIFACT | CREATURE).
    pub all_types: CardTypeMask,
    /// Disjunctive card-type mask (e.g. `artifact or creature` -> ARTIFACT | CREATURE).
    pub any_types: CardTypeMask,
    pub forbidden_types: CardTypeMask,
    pub required_supertypes: SupertypeMask,
    pub forbidden_supertypes: SupertypeMask,
    pub subtypes: Vec<String>,
    pub subtypes_match_any: bool,
    pub forbidden_subtypes: Vec<String>,
    pub any_colors: ColorMask,
    pub forbidden_colors: ColorMask,
    pub color_arity: Option<ColorArity>,
    pub controller: Option<ControllerRelation>,
    pub owner: Option<ControllerRelation>,
    pub zones: Vec<ZoneRef>,
    pub combat: Option<CombatState>,
    pub tapped: Option<bool>,
    pub token: Option<bool>,
    pub required_keywords: Vec<KeywordKind>,
    pub keywords_match_any: bool,
    pub forbidden_keywords: Vec<KeywordKind>,
    pub stat_bounds: Vec<StatBound>,
    pub flags: FilterFlags,
    pub predicates: Vec<FilterPredicate>,
    pub any_permanent: bool,
    pub any_card: bool,
    pub any_spell: bool,
    pub is_ability: bool,
    #[serde(default)]
    pub is_source: bool,
}

impl ObjectFilter {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.all_types.is_empty()
            && self.any_types.is_empty()
            && self.forbidden_types.is_empty()
            && self.required_supertypes.is_empty()
            && self.forbidden_supertypes.is_empty()
            && self.subtypes.is_empty()
            && self.forbidden_subtypes.is_empty()
            && self.any_colors.is_empty()
            && self.forbidden_colors.is_empty()
            && self.color_arity.is_none()
            && self.controller.is_none()
            && self.owner.is_none()
            && self.zones.is_empty()
            && self.combat.is_none()
            && self.tapped.is_none()
            && self.token.is_none()
            && self.required_keywords.is_empty()
            && self.forbidden_keywords.is_empty()
            && self.stat_bounds.is_empty()
            && self.flags.is_empty()
            && self.predicates.is_empty()
            && !self.any_permanent
            && !self.any_card
            && !self.any_spell
            && !self.is_ability
    }
}

/// Target cardinality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetCount {
    Exact(u16),
    UpTo(u16),
    Range(u16, u16),
    OneOrMore,
    VariableX,
    UpToX,
    AnyNumber,
}

/// Strictly-typed anaphoric reference (zero arbitrary prose strings!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnaphoraRef {
    It,
    Them,
    ThatCreature,
    ThatPermanent,
    ThatCard,
    ThatSpell,
    ThatToken,
    ThatLand,
    ThatObject,
    ThoseCreatures,
    ThosePermanents,
    ThoseCards,
    TheRest,
    TheExiledCard,
    OnePile,
    OtherPile,
    EquippedCreature,
    EnchantedCreature,
    EnchantedPermanent,
    SacrificedObject,
    ExiledObject,
    DestroyedObject,
    DiscardedObject,
    TheCopy,
    TheCopies,
    RevealedCard,
    SameTarget,
    BlightedCreature,
    ThatSource,
    ThatDamage,
    // --- Stage 4B Pillar 5 ---
    FirstCreature,
    SecondCreature,
    ChosenObject,
    // --- Stage 4C Final 422 ---
    ThoseTokens,
}

/// Strictly-typed subject/target reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectRef {
    SelfObject,
    Anaphora(AnaphoraRef),
    AnyTarget,
    AnyTargetCounted {
        count: TargetCount,
        another: bool,
    },
    TargetPlayer {
        opponent_only: bool,
        count: TargetCount,
    },
    TargetObject {
        filter: Box<ObjectFilter>,
        count: TargetCount,
        another: bool,
    },
    Player(PlayerRef),
    BothPairedCreatures,
    HandOf(PlayerRef),
    OneOfThem(ValueExpr),
    Each(Box<ObjectFilter>),
    All(Box<ObjectFilter>),
    Group(Box<ObjectFilter>),
    Counted {
        filter: Box<ObjectFilter>,
        count: CountSpec,
    },
    Compound(Vec<SubjectRef>),
    PlayersDealtCombatDamageBy {
        player: PlayerRef,
        source: Box<ObjectFilter>,
        this_game: bool,
    },
    PlayerWhoControls {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    // --- Stage 4B Pillar 5 ---
    PlayerWithCondition {
        player: PlayerRef,
        condition: Box<ConditionExpr>,
    },
    TargetPlayersWithCondition {
        count: TargetCount,
        opponent_only: bool,
        condition: Box<ConditionExpr>,
    },
    PlayerOtherThanController {
        player: PlayerRef,
        of: Box<SubjectRef>,
    },
    TopCardOf(ZoneRef),
    BottomCardOf(ZoneRef),
    LastChosenCard,
    ExiledCardsUsedToCraft,
    LastDamageSourceController {
        source: Box<ObjectFilter>,
        recipient: PlayerRef,
        combat_only: bool,
    },
}

/// Dynamic variable identifier (`X`, `Y`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VarName {
    X,
    Y,
}

/// Aggregation operator for stat summation/extrema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AggregateOp {
    Sum,
    Max,
    Min,
}

/// Turn-history event kind counted in `ValueExpr::EventCountThisTurn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnEventKind {
    SpellCast,
    CardDrawn,
    CardDiscarded,
    LifeGained,
    LifeLost,
    CreatureDied,
}

/// Strictly-typed numeric expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueExpr {
    Const(i32),
    Var(VarName),
    PriorActionCount(PriorActionKind),
    Count(Box<ObjectFilter>),
    CounterCount {
        subject: Box<SubjectRef>,
        kind: CounterKind,
    },
    PlayerCounterCount {
        player: PlayerRef,
        kind: CounterKind,
    },
    DistinctCardTypes(ZoneRef),
    DomainCount(PlayerRef),
    Devotion(ColorMask),
    PartySize(PlayerRef),
    TimesKicked,
    ColorCount(Box<SubjectRef>),
    ObjectStat {
        subject: Box<SubjectRef>,
        stat: StatKind,
    },
    AggregateStat {
        op: AggregateOp,
        stat: StatKind,
        filter: Box<ObjectFilter>,
    },
    PlayerStat {
        player: PlayerRef,
        stat: PlayerStatKind,
    },
    OpponentsCount,
    EventCountThisTurn {
        event: TurnEventKind,
        player: Option<PlayerRef>,
        exclude_first: bool,
    },
    ManaSpentFromFilter(Box<ObjectFilter>),
    Speed(PlayerRef),
    SnowManaSpent,
    DistinctManaValues(ZoneRef),
    ManaPaidThisWay,
    ColorsOfManaSpent,
    TargetsBeyondFirst,
    CommanderCastCount(PlayerRef),
    DamageDealtToOpponentsThisTurn {
        noncombat_only: bool,
    },
    MutatedCount,
    DistinctCounterKinds(Box<ObjectFilter>),
    DistinctCardTypesAmong(Box<ObjectFilter>),
    PlayersWhoDidThisTurn {
        event: TurnEventKind,
        opponents_only: bool,
    },
    DamageDealtToPlayerThisTurn(PlayerRef),
    StatDifference(Box<SubjectRef>),
    HighestLifeTotal,
    ConvokedCount,
    VisitedAttractionsThisTurn,
    DifferenceBetween(Box<ValueExpr>, Box<ValueExpr>),
    CountPlayersWithCondition {
        opponents_only: bool,
        condition: Box<ConditionExpr>,
    },
    Add(Box<ValueExpr>, Box<ValueExpr>),
    Sub(Box<ValueExpr>, Box<ValueExpr>),
    Mul(Box<ValueExpr>, Box<ValueExpr>),
    Div {
        expr: Box<ValueExpr>,
        denom: i32,
        rounding: Rounding,
    },
    // --- Stage 4B Pillar 5 ---
    StartingLifeTotal(PlayerRef),
    HalfStartingLifeTotal {
        player: PlayerRef,
        rounding: Rounding,
    },
    CoinsHeadsCount,
    VotesCount {
        option_name: Option<String>,
        for_player: Option<PlayerRef>,
    },
    ModesChosenCount(Box<SubjectRef>),
    ManaSymbolSpentOnX(ManaSymbol),
    ChromaInManaCost {
        color: ColorMask,
        subject: Box<SubjectRef>,
    },
    ChromaInActivationCosts {
        color: ColorMask,
        subject: Box<SubjectRef>,
    },
    ChromaInZone {
        color: ColorMask,
        filter: Box<ObjectFilter>,
    },
    MaxPlayerCount {
        filter: Box<ObjectFilter>,
        opponents_only: bool,
    },
    MinPlayerCount {
        filter: Box<ObjectFilter>,
        opponents_only: bool,
    },
    MaxOpponentEventThisTurn {
        event: TurnEventKind,
    },
    HighestOpponentLife,
    CountersPutThisTurn {
        player: Option<PlayerRef>,
        kind: CounterKind,
        filter: Box<ObjectFilter>,
    },
    EnergyTurnCount {
        player: PlayerRef,
        paid: bool,
        lost: bool,
    },
    ExiledUnderOpponentsControlThisTurn(Box<ObjectFilter>),
    RingTemptedCount(PlayerRef),
    SpellsCastByPlayerThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    DieRollDistinctResults,
    PriorDifference,
    HighBid,
    PlayersBeingAttackedCount {
        opponents_only: bool,
    },
    TargetCount,
    TargetsMatchingCount {
        spell: Box<SubjectRef>,
        filter: Box<ObjectFilter>,
    },
    MaxSharedCreatureTypeCount(Box<ObjectFilter>),
    TokensCreatedThisTurn {
        player: PlayerRef,
        filter: Option<Box<ObjectFilter>>,
    },
    PermanentsSacrificedThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    CardsPutIntoGraveyardThisTurn {
        zone_owner: ZoneOwner,
        from: Option<ZoneKind>,
        exclude_from: Option<ZoneKind>,
    },
    PlayersAttackedThisCombat {
        attacker: PlayerRef,
        opponents_only: bool,
    },
    PlayersAttackedThisTurn {
        attacker: PlayerRef,
        opponents_only: bool,
    },
    AttackingPlayersTargetsCount {
        attacker: PlayerRef,
        opponents_only: bool,
    },
    TimesDescendedThisTurn(PlayerRef),
    DistinctColorPairsAmong(Box<ObjectFilter>),
    DistinctSubtypesAmong {
        filter: Box<ObjectFilter>,
        category: Option<CardTypeMask>,
    },
    DistinctSubtypesOfSubject(Box<SubjectRef>),
    DistinctCounterKindsOfSubject(Box<SubjectRef>),
    TotalTypesAndSubtypes(Box<SubjectRef>),
    GenericManaInCost(Box<SubjectRef>),
    MaxDamageDealtBySingleSourceThisTurn {
        source: Box<ObjectFilter>,
        target: Box<ObjectFilter>,
        include_players: bool,
    },
    SpellsCastOutsideHandThisTurn(PlayerRef),
    SharedCardTypesWithExiledBySelf,
    DistinctCardTypesSacrificedThisTurn {
        player: PlayerRef,
        filter: Option<Box<ObjectFilter>>,
    },
    DistinctManaCostsAmong(Box<ObjectFilter>),
    DungeonsCompleted {
        player: PlayerRef,
        distinct: bool,
    },
    KeywordsAmongListCount {
        filter: Box<ObjectFilter>,
        keywords: Vec<KeywordKind>,
    },
    GreatestNotedNumber,
    ExtremeChosenNumber(AggregateOp),
    ManaGroupSpentToCast(ManaCost),
    ExcessOverYourCount {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        your_filter: Box<ObjectFilter>,
    },
    DamageDealtToSubjectThisTurn {
        target: Box<SubjectRef>,
        source: Option<Box<ObjectFilter>>,
    },
    UnspentManaCount {
        player: PlayerRef,
        color: Option<ColorMask>,
    },
    TimesAttackedThisTurn(Box<SubjectRef>),
    PlayersWhoLostGame,
    MatchingChosenColorsCount(Box<SubjectRef>),
    KeywordNumericValue {
        subject: Box<SubjectRef>,
        keyword: KeywordKind,
    },
    ManaColorsSpentThisWay(ColorMask),
    OpponentsDealtDamageThisWay {
        combat_only: bool,
    },
    CreaturesLeftBattlefieldThisTurn(PlayerRef),
    DevotionToChosenColor,
    RingBearerPower(PlayerRef),
    MinimumDeckSize,
    ManaByPlayerThisWay {
        player: PlayerRef,
        lost: bool,
    },
    // --- Stage 4C Final 422 ---
    Pow {
        base: i32,
        exp: Box<ValueExpr>,
    },
    Min(Box<ValueExpr>, Box<ValueExpr>),
    UniqueVowelsOnSticker,
    LetterCountInNameStickers {
        subject: Box<SubjectRef>,
        letter: char,
    },
    StickerStatTotal {
        filter: Box<ObjectFilter>,
        stat: StatKind,
    },
    HighestNotedNumberForCardsNamed(String),
    CardsRemovedFromDraftWithCardsNamed(String),
    GreatestStoredResultsOfSameValue(Box<SubjectRef>),
    DieRollResultIndex(u8),
    DieRollMatchingCount {
        parity_even: Option<bool>,
        exact: Option<u8>,
    },
    LifeTotalAtTurnStart(PlayerRef),
    LifeLostWhenEntered(Box<SubjectRef>),
    LastNotedLifeTotal,
    ManaProducedBySubject(Box<SubjectRef>),
    CappedBy {
        expr: Box<ValueExpr>,
        caps: Vec<ValueExpr>,
    },
    LifeTotalBeforeDamage(Box<SubjectRef>),
    LoyaltyBeforeDamage(Box<SubjectRef>),
    ItemsRevealed(PlayerRef),
    NumberGuessed(PlayerRef),
    CreaturesChosenBeforeIt,
    AdditionalCostPaidCount(ManaCost),
    TimesRegeneratedThisTurn(Box<SubjectRef>),
    ThoseCardTypesCount,
    NotedTypesCount {
        card_name: Option<String>,
        subject: Option<Box<SubjectRef>>,
    },
    PlayerStatDifferenceFromMax {
        player: PlayerRef,
        stat: PlayerStatKind,
    },
    CountersChangedThisWay {
        kind: CounterKind,
        removed: bool,
        filter: Option<Box<ObjectFilter>>,
    },
    DamageDealtBySourceThisTurn {
        source: Box<ObjectFilter>,
        single_source: bool,
    },
    StickerCountOn {
        subject: Box<SubjectRef>,
        kind: StickerKind,
        min_letters: Option<u8>,
        max_letters: Option<u8>,
        starts_with_chosen_letter: bool,
    },
}

/// Signed power/toughness delta atom (`+2`, `-1`, `+X`, `+0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PtDelta {
    Fixed(i16),
    PlusX,
    MinusX,
    // --- Stage 4C Final 422 ---
    PlusY,
    MinusY,
}

/// Typed object state predicate for conditions (`~ is tapped`, `~ is untapped`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectStateKind {
    Tapped,
    Untapped,
    Attacking,
    Blocking,
    Blocked,
    Unblocked,
    Equipped,
    Enchanted,
    Modified,
    FaceDown,
    Paired,
    Saddled,
    AttackedOrBlockedThisTurn,
    Monstrous,
    AttackingAlone,
    // --- Stage 4B Pillar 5 ---
    Prepared,
    RingBearer,
    Legendary,
    Token,
}

/// Zero-argument boolean game/spell condition flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionFlag {
    PermanentDiedThisTurn,
    PermanentLeftThisTurn,
    HasCitysBlessing,
    HasInitiative,
    HasEnduringStory,
    GiftWasPromised,
    WasBargained,
    WonCoinFlip,
    CastUsingTeamwork,
    TributeNotPaid,
    AdditionalCostPaid,
    ManaSpentNoColor,
    FirstTimeEachTurn,
    IsFirstCombatPhase,
    ControlsSelf,
    IsYourTurn,
    IsDay,
    IsNight,
    CreatureAttackingYou,
    IsNotManaAbility,
    CardsExiledWithSelf,
    LesserManaValueSpell,
    NoCreaturesAttackedThisTurn,
    NoCreaturesOnBattlefield,
    NoOtherCreatureHasGreaterPower,
    WasKicked,
    WasCastFromHand,
    YouCastIt,
    CastDuringYourMainPhase,
    CastAsInstantOnly,
    SpellWarpedThisTurn,
    IsTheirTurn,
    IsNotTheirTurn,
    EvidenceWasCollected,
    ControlledTargetPermanent,
    CreatureCardPutIntoGraveyardThisTurn,
    // --- Stage 4B Pillar 5 ---
    LifePaidToActivate,
    SnowManaOfSpellColorSpent,
    WonAllCoinFlips,
    CoinCameUpHeads,
    HasAnotherUnattackedOpponent,
    HaventAddedManaWithThisAbility,
    HaventActivatedExhaustThisTurn,
    ScriedOrSurveilledThisTurn,
    PlayedOrCastOutsideHandThisTurn,
    CastOrActivatedFromGraveyardThisTurn,
    PermanentEnteredFaceDownThisTurn,
    TurnedPermanentFaceUpThisTurn,
    YouControlAllListed,
    NoOnePutCardOntoBattlefield,
    IsFirstSpellCastThisGame,
    NotStartingPlayer,
    CardsPutIntoExileThisTurn,
    AllExiledCardsChosen,
    CanMakeExchange,
    OpponentSearchedLibraryThisTurn,
    CastAnotherSpellWithSameNameThisGame,
    AllDefendingCreaturesBlockSelf,
    BentAllFourElementsThisTurn,
    ActivatedLoyaltyAbilityThisTurn,
    IsDefendingPlayer,
    WasMonarchAtTurnStart,
    NotDealtCombatDamageSinceLastTurn,
    StartedTurnUntapped,
    AttackedPlayerIsPoisoned,
    // --- Stage 4C Final 422 ---
    BothCoinsHeads,
    BothCoinsTails,
    WonBidding,
    ChoicesMatch,
    NoCreatureGotVotes,
    IsFirstEndStepOfTurn,
    IsYourCombatPhase,
    BothTargetsStillLegal,
    PlayerDoesEither,
    FaceUpDuringDraft,
    WasEmbalmed,
    YouAreOneOfThosePlayers,
    ThatPlayerIsYou,
    PlayersTiedForFewest,
    CardsTiedForGreatest,
    SpellOrAbilityHasXInCost,
    TwoCreaturesPutOntoBattlefieldThisWay,
    TwoOrMoreExiledSameName,
    TwoOrMorePlayersTiedForGreatest,
    /// Intervening-if check that an entering permanent was not put onto the battlefield with this ability.
    NotPutOntoBattlefieldWithThisAbility,
}

/// Player-scoped boolean condition predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerConditionKind {
    AttackedThisTurn,
    AttackedThisStep,
    IsMonarch,
    HasFullParty,
    Poisoned,
    CardsLeftGraveyardThisTurn,
    LandEnteredThisTurn,
    CompletedDungeon,
    DescendedThisTurn,
    CastSpellFromHandThisTurn,
    ControlsCommander,
    CommittedCrimeThisTurn,
    LostLifeLastTurn,
    LostLifeThisTurn,
    PlayedLandThisTurn,
    PlayedFromExileThisTurn,
    NoOpponentHasMoreLifeThan,
    NoOtherCreaturesAttacking,
    ControlsMostCreatures,
    DealtDamageThisTurn {
        combat_only: bool,
    },
    DealtDamageThisWay,
    LifeAboveStarting {
        margin: i32,
    },
    AttackedWithCount {
        min_count: u16,
    },
    AttackedWithTotalPower {
        min_power: i32,
    },
    SurveilledThisTurn,
    LifeAtMostHalfStarting,
    // --- Stage 4B Pillar 5 ---
    RolledDiceThisTurn(u8),
    RolledDieResult {
        op: CompareOp,
        value: u8,
    },
    RolledDoubles,
    WonCoinFlip,
    LostCoinFlip,
    WonCoinFlips {
        op: CompareOp,
        count: u8,
    },
    GuessedCorrectly,
    HadNoCardsInHandAtTurnStart,
    CreatedTokenThisTurn,
    DealtNoncombatDamageLastTurn,
    AttackedYouLastTurn,
    AttackedYouThisTurn {
        combat_only: bool,
        include_planeswalkers: bool,
    },
    AttackingPlayer(PlayerRef),
    HasUnspentMana(u16),
    HasInitiative,
    HasInitiativeOrAttackingHasInitiative,
    ReceivedNoVotes,
    ChoseLowestNumber,
    ControlsMorePermanentsThanEachOther,
    LifeLessThanHalfStarting,
    IsOpponentOfYou,
    HasMoreLifeThanAnotherOpponent,
    WithinFirstThreeTurns,
    ExiledTwoCardsWithSameName,
    PlayedOrCastThisWay {
        land_allowed: bool,
    },
    // --- Stage 4C Final 422 ---
    CoinOutcome {
        heads: bool,
    },
}

/// Subject-scoped boolean condition predicate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectConditionKind {
    RemainsExiled,
    NotCastOrNoManaSpent,
    EnteredThisTurn,
    HadCountersOnIt,
    HasChosenName,
    WasCast,
    InCommandZoneOrBattlefield,
    AttackedBattleThisTurn,
    DealtDamageThisTurn {
        combat_only: bool,
        #[serde(default)]
        to_opponent_only: bool,
    },
    AttackedThisCombat {
        or_blocked: bool,
    },
    HasntDealtDamageYet {
        combat_only: bool,
    },
    HasCounters(Option<CounterKind>),
    DamageDealtThisTurn {
        min_damage: u16,
    },
    DealtExcessDamageThisTurn,
    // --- Stage 4B Pillar 5 ---
    AttackedLastTurn,
    AttackedOrBlockedSinceLastUpkeep,
    WasBlockedThisTurn,
    WasCrewedByCount {
        op: CompareOp,
        count: u8,
    },
    CrewedByFilter(Box<ObjectFilter>),
    EnlistedThisCombat,
    PutCountersOnThisTurn {
        by: Option<PlayerRef>,
        kind: Option<CounterKind>,
    },
    IsDeclaredAsAttacker,
    WasCastSpellCountered {
        by_controller: Option<PlayerRef>,
        this_turn: bool,
    },
    DealtDamageBySelfThisTurn {
        combat_only: bool,
    },
    DealtDamageToPlayerThisWay {
        player: PlayerRef,
        combat_only: bool,
    },
    WasAttackedByFilterThisTurn(Box<ObjectFilter>),
    WouldDestroy(Box<ObjectFilter>),
    HasCounterOfThatKind,
    CameUnderYourControlThisTurn,
    RegeneratesThisWay,
    HadToAttack {
        this_combat: bool,
    },
    AttackedYouOrPlaneswalker,
    FirstTimeCountersPutThisTurn(Option<CounterKind>),
    FirstTimeTappedThisTurn,
    StatDifferentFromBase(StatKind),
    HasAbilityText(Box<CompiledFaceV2>),
    PairedWithFilter(Box<ObjectFilter>),
    ProtectedByOpponent,
    CardsAboveInGraveyard {
        zone_owner: ZoneOwner,
        filter: Box<ObjectFilter>,
        min_count: u8,
        directly: bool,
    },
    // --- Stage 4C Final 422 ---
    AttackedThisTurn,
}

/// Zone-level diversity or emptiness metric kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneMetricKind {
    DistinctCardTypes,
    DistinctPermanentTypes,
    IsEmpty,
}

/// Filter-level condition metric kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterConditionKind {
    RevealedThisWay,
    ManaSpentFrom,
    ColorsAmong,
    CountersAmong,
    OpponentControlsMoreBy,
}

/// Spell/cost/turn event condition check kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventCheckKind {
    ManaCostSpent(ManaCost),
    KickedWith(ManaCost),
    KeywordCostPaid(KeywordKind),
    PriorObjectEvent(PriorActionKind),
    DidntPutInZone(ZoneKind),
    MostCommonColor(ColorMask),
    ResolutionCountThisTurn(u8),
    PlayersLostGame(u8),
    SpellsCastLastTurn { op: CompareOp, count: u16 },
    DuringStep(TurnStepAst),
    TiedForExtremeStat { stat: StatKind, greatest: bool },
}

/// Strictly-typed boolean condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionExpr {
    Compare {
        lhs: Box<ValueExpr>,
        op: CompareOp,
        rhs: Box<ValueExpr>,
    },
    Controls {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    ControlsSubject {
        player: PlayerRef,
        subject: Box<SubjectRef>,
    },
    ControlsMoreThan {
        player: PlayerRef,
        other: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    HasKeyword {
        subject: Box<SubjectRef>,
        keyword: KeywordKind,
    },
    SubjectState {
        subject: Box<SubjectRef>,
        state: ObjectStateKind,
    },
    SubjectMatches {
        subject: Box<SubjectRef>,
        filter: Box<ObjectFilter>,
    },
    SubjectCombatWith {
        subject: Box<SubjectRef>,
        other: Box<ObjectFilter>,
    },
    SubjectAttachedTo {
        subject: Box<SubjectRef>,
        target: Box<ObjectFilter>,
    },
    AttachedCount {
        subject: Box<SubjectRef>,
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    SharesTypeWith {
        subject: Box<SubjectRef>,
        other: Box<SubjectRef>,
        kind: SharedProperty,
    },
    HasGreaterStatThan {
        subject: Box<SubjectRef>,
        other: Box<SubjectRef>,
        stat: Option<StatKind>,
    },
    TargetsFilter {
        subject: Box<SubjectRef>,
        filter: Box<ObjectFilter>,
    },
    ManaCostContains {
        subject: Box<SubjectRef>,
        symbol: ManaSymbol,
    },
    InZone {
        subject: Box<SubjectRef>,
        zone: ZoneRef,
    },
    CastFromZone {
        subject: Box<SubjectRef>,
        zone: ZoneRef,
    },
    ZoneHasCount {
        filter: Box<ObjectFilter>,
        zone: ZoneRef,
        min_count: u16,
    },
    TopCardMatches {
        zone: ZoneRef,
        filter: Box<ObjectFilter>,
    },
    LibraryHasAtMost {
        count: u16,
    },
    DealtExcessDamageThisWay,
    ZoneMetric {
        zone: ZoneRef,
        kind: ZoneMetricKind,
        min_count: u16,
    },
    PlayerTurnEvent {
        player: PlayerRef,
        event: TurnEventKind,
        filter: Option<Box<ObjectFilter>>,
        min_count: u16,
    },
    PlayerHasCounters {
        player: PlayerRef,
        kind: CounterKind,
        min_count: u16,
    },
    PermanentEnteredThisTurn {
        filter: Box<ObjectFilter>,
        controller: PlayerRef,
        min_count: u16,
    },
    SacrificedPermanentThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    PriorActionMatched {
        action: PriorActionKind,
        filter: Box<ObjectFilter>,
    },
    ColoredManaSpent {
        color: ColorMask,
        min_count: u8,
    },
    Flag(ConditionFlag),
    PlayerCheck {
        player: PlayerRef,
        kind: PlayerConditionKind,
    },
    SubjectCheck {
        subject: Box<SubjectRef>,
        kind: SubjectConditionKind,
    },
    FilterCheck {
        filter: Box<ObjectFilter>,
        kind: FilterConditionKind,
        value: u16,
    },
    EventCheck(EventCheckKind),
    Not(Box<ConditionExpr>),
    And(Box<ConditionExpr>, Box<ConditionExpr>),
    Or(Box<ConditionExpr>, Box<ConditionExpr>),
    // --- Stage 4B Pillar 5 ---
    ValueParity {
        expr: Box<ValueExpr>,
        odd: bool,
    },
    ValueIsPrime(Box<ValueExpr>),
    RingTemptedAtLeast {
        player: PlayerRef,
        min_count: u8,
    },
    VoteOutcome {
        option_name: String,
        tied_wins: bool,
    },
    PlayerChoseOption {
        player: PlayerRef,
        option_name: String,
    },
    PlayerPaysCost {
        player: PlayerRef,
        cost: Box<Cost>,
        scale: Option<Box<ValueExpr>>,
    },
    SourcesDealtDamageThisTurn {
        controller: PlayerRef,
        min_count: u16,
    },
    CardsPutIntoGraveyardsThisTurn {
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    TwoCardsSharedPropertyMilled {
        property: SharedProperty,
        nonland_only: bool,
    },
    AttackedWithFilterThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    CompletedNamedDungeon(DungeonName),
    CardsLeftGraveyardThisTurn {
        player: PlayerRef,
        min_count: u16,
    },
    SacrificedCountThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    CardsWithDifferentManaValues {
        action: PriorActionKind,
        min_count: u8,
    },
    BothFiltersAttackedThisCombat(Box<ObjectFilter>, Box<ObjectFilter>),
    DealtDamageByAnyOf {
        target: Box<SubjectRef>,
        source: Box<ObjectFilter>,
        combat_only: bool,
    },
    EitherColorOtherIsnt,
    CardsPutIntoGraveyardExcludingBattlefield {
        filter: Box<ObjectFilter>,
        zone: ZoneRef,
        min_count: u16,
    },
    DidntDiscardCountThisWay {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        op: CompareOp,
        count: u16,
    },
    SubjectEntersThisWay(Box<ObjectFilter>),
    CastSpellOrPutPermanentLastTurn {
        player: PlayerRef,
        spell_filter: Box<ObjectFilter>,
        permanent_filter: Box<ObjectFilter>,
    },
    HasNegativePower(Box<SubjectRef>),
    MostCommonColorMatches {
        filter: Box<ObjectFilter>,
        tied_ok: bool,
    },
    CounterPutOnPermanentThisTurn {
        kind: CounterKind,
        subject: Box<SubjectRef>,
    },
    CounterRemovedThisTurn {
        kind: Option<CounterKind>,
        subject: Box<SubjectRef>,
    },
    DealtNoncombatDamageThisTurn(Box<SubjectRef>),
    DeckNoCardExceedsDuplicateManaSymbol(u8),
    DieRollExtremeResult {
        player: PlayerRef,
        highest: bool,
        tied_ok: bool,
    },
    UnlockedDoorsAtLeast {
        player: PlayerRef,
        min_count: u8,
        different_names: bool,
    },
    PermanentDestroyedByControllerThisTurn {
        filter: Box<ObjectFilter>,
        by: PlayerRef,
    },
    ReturnedToHandFromBattlefieldThisTurn {
        filter: Box<ObjectFilter>,
        hand_owner: ZoneOwner,
    },
    DealtDamageByFilterCountThisTurn {
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    AttackedWithExactlyOneOther {
        filter: Box<ObjectFilter>,
        this_combat: bool,
    },
    EnteredUnderYourControlLastTurn(Box<ObjectFilter>),
    PutCountersOnObjectsThisWay {
        player: PlayerRef,
        kind: Option<CounterKind>,
        filter: Box<ObjectFilter>,
        op: CompareOp,
        count: u16,
    },
    PutObjectsIntoZoneThisWay {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        dest: ZoneKind,
        tapped: bool,
        op: CompareOp,
        count: u16,
    },
    OwnsSubject(Box<SubjectRef>),
    FirstLandPlayedFilterThisTurn(Box<ObjectFilter>),
    SacrificedFilterToActivate(Box<ObjectFilter>),
    OpponentsOfPlayerDealtDamageThisTurn {
        player: PlayerRef,
        none: bool,
    },
    PlayerPutCardIntoZoneThisWay {
        player: PlayerRef,
        subject: Box<SubjectRef>,
        dest: ZoneDest,
    },
    CastAnotherSpellNamedThisGame(String),
    // --- Stage 4C Final 422 ---
    RolledExactValueCount {
        player: PlayerRef,
        value: u8,
        exact_count: u8,
    },
    PlayerCycledThisTurn {
        player: PlayerRef,
        min_count: u16,
    },
    CycledCardNamedThisGame {
        player: PlayerRef,
        name: String,
        min_count: u16,
    },
    PlayerRemovedLoyaltyCountersToActivate {
        player: PlayerRef,
        min_count: u16,
    },
    SourcesDealtNoncombatDamageThisTurn {
        filter: Box<ObjectFilter>,
        min_damage: u16,
    },
    SubjectHasAnotherActivatedAbility(Box<SubjectRef>),
    CreatureLeftBattlefieldUnderControlThisTurn(PlayerRef),
    PlayerWasDealtCombatDamageThisTurn {
        player: PlayerRef,
        min_damage: u16,
    },
    AnySubjectStatEqualsChosenNumber {
        subjects: Box<SubjectRef>,
        power: bool,
        toughness: bool,
    },
    BlockingComposition {
        target: Box<SubjectRef>,
        required: Box<ObjectFilter>,
        forbidden: Box<ObjectFilter>,
    },
    EachCouldExchangeBlockers {
        subject: Box<SubjectRef>,
        as_attackers: bool,
    },
    EachOpponentChoseOption(String),
    SubjectAttackingOrBlockingAlone(Box<SubjectRef>),
    EntersAsFilter(Box<ObjectFilter>),
    SubjectBlockedOrBeenBlockedSinceLastUpkeep(Box<SubjectRef>),
    SubjectExploited(Box<SubjectRef>, Box<SubjectRef>),
    SubjectRegeneratedThisTurn(Box<SubjectRef>),
    SubjectHasMinColoredManaSymbols {
        subject: Box<SubjectRef>,
        min_count: u8,
    },
    SubjectAndOthersAttackedThisCombat {
        subject: Box<SubjectRef>,
        min_others: u8,
    },
    LibraryContainsExactChosenCount {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    PlayerPaidOnlyCost {
        player: PlayerRef,
        cost: Box<Cost>,
    },
    SubjectUnattachedFrom(Box<ObjectFilter>),
    SubjectHadFilter(Box<SubjectRef>, Box<ObjectFilter>),
    SubjectIsOnlyControllerChosenColor(Box<SubjectRef>),
    PlayerGuessedForCardsNamed {
        player: PlayerRef,
        name: String,
    },
    RemovedFromDraftWithCardsNamed {
        player: PlayerRef,
        name: String,
        filter: Box<ObjectFilter>,
    },
    SubjectNotTurnedFaceUp(Box<SubjectRef>),
    CostPaidTimesAtLeast {
        player: PlayerRef,
        min_times: u8,
    },
    RevealedExactChosenCount {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    FilteredCardsLeftGraveyardThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        min_count: u16,
    },
    PutIntoZoneUntilFilterOrCount {
        filter: Box<ObjectFilter>,
        max_cards: Box<ValueExpr>,
        zone: ZoneRef,
    },
    CantPerformAction {
        player: PlayerRef,
        sacrifice: bool,
        subject: Box<SubjectRef>,
    },
    /// Named entry mode chosen for this permanent (e.g. `Khans`, `Dragons`, `Abzan`, `Mardu`).
    ChosenModeLabel(String),
}

/// Typed dungeon name for `ConditionExpr::CompletedNamedDungeon`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DungeonName {
    DungeonOfTheMadMage,
    LostMineOfPhandelver,
    TombOfAnnihilation,
    Undercity,
}
