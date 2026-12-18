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
    /// Original Oracle paragraphs, indexed by the corresponding IR node.
    /// A single paragraph can emit multiple nodes, or consume several modal lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ability_text: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyword_text: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub static_text: Vec<String>,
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
    /// Unhinged fractional half-generic mana symbol `{½}`.
    HalfGeneric,
    /// Unhinged fractional half-red mana symbol `{HR}`.
    HalfRed,
    /// Unhinged infinite colorless mana symbol `{∞}`.
    Infinity,
    /// Playtest land-drop payment symbol `{D}` (`Boulder Jockey`).
    LandDrop,
    /// Playtest multicolor-source mana symbol `{Z}` (`Experiment Five`).
    MulticolorSource,
    VariableX,
    Tap,
    Untap,
    Energy,
    Ticket,
    Pawprint,
    Chaos,
    Acorn,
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
    BeamMeUp,
    Epic,
    // --- Stage 4C Final 422 ---
    StickerKicker,
    SpaceSculptor,
    BandsWithOther,
    DoubleAgenda,
    /// Unstable combat damage step keyword: deals first-strike, regular, and last-strike combat damage.
    TripleStrike,
    /// Unstable combat damage step keyword: deals combat damage in the last-strike combat damage step.
    LastStrike,
    /// Unstable keyword: damage dealt by this creature also causes you to create that many 1/1 green Squirrel tokens.
    Squirrellink,
    /// Unstable keyword (`Augment <cost>`): reveal from hand to combine with target host.
    Augment,
    /// Unstable (`Over My Dead Bodies`): damage dealt to a creature card exiles it instead.
    Undeathtouch,
    /// Unsanctioned (`Syr Cadian, Knight Owl`): damage dealt by Knights you control also causes you to gain that much life.
    Knightlifelink,
    /// Playtest (`Immersturm Battlefield`): `Host <cost>` keyword on Realm enchantments.
    Host,
    /// Playtest (`Hish of the Snake Cult`): creature with daunt can't be blocked by creatures with power 2 or less.
    Daunt,
    /// Playtest (`Maestros' Totally Safe Hideout`): `Land casualty N` keyword.
    LandCasualty,
    /// Playtest (`Bear with Set's Mechanic`): grants an additional combat phase for aggressive creatures.
    Aggressive,
    /// Playtest (`Can't Quite Recall`): cannot be included in your starting deck.
    Forbidden,
    /// Playtest (`Friarball`): copy spell for each different mana value among other spells/lands played this turn.
    Coststorm,
    /// Playtest (`Memory Bank`): exile until end of match; castable in another game this match.
    Bank,
    /// Playtest (`Muraganda Eldrazi`): counts as having no abilities.
    Deworded,
    /// Playtest (`Night of the Flying Merfolk`): Saga enters without lore counter; gains lore at end step.
    BedtimeStory,
    /// Playtest (`Seasoned Weaponsmith`): can be attacked directly.
    Tasty,
    /// Playtest (`Sliver of Hope`): prevent all damage that would be dealt to attacking creatures with hope.
    Hope,
    /// Playtest (`Toddler's Rage`, `Oddric, Lunar Marquis`): trample for blocking.
    Tantrum,
    /// Playtest (`Vazal, the Compleat`): your deck can have only one copy of this card.
    Megalegendary,
    /// Playtest (`Weaponized Scrap`): enters covering another artifact you control.
    Upgrade,
    /// Playtest (`Dairy Cow`): enters with five milk counters for each Forest and/or Plant you control.
    GrazingType,
    /// Playtest (`Avacyn's Collar, the Symbol of Her Church`): `Shackle {cost}`.
    Shackle,
    /// Playtest (`Biting Remark`): `Scrycast {cost}`.
    Scrycast,
    /// Playtest (`Boltfire`): `Flashforward {cost}`.
    Flashforward,
    /// Playtest (`Cleaver Blow`): `Multicleave {cost}`.
    Multicleave,
    /// Playtest (`Lazier Goblin`): `Motivate {cost}`.
    Motivate,
    /// Playtest (`Mirrored Lotus`): `Reflect {cost}`.
    Reflect,
    /// Playtest (`Panglacial Shinobi`): `Library ninjutsu {cost}`.
    LibraryNinjutsu,
    /// Playtest (`Pyromancy 101`): `Teach {cost}`.
    Teach,
    /// Playtest (`Spellmorph Raise Dead`): `Spellmorph {cost}`.
    Spellmorph,
    /// Playtest (`Sunimret`): `Reverse miracle {cost}`.
    ReverseMiracle,
    /// Playtest (`Arcanum Things`): `Equipment swap {cost}`.
    EquipmentSwap,
    /// Playtest (`Flavor Disaster`): `Negamorph {cost}`.
    Negamorph,
    /// Playtest (`All-Star Kicker`): `Assist kicker {cost}`.
    AssistKicker,
    /// Playtest (`Phyrexian Seedling`): proliferate when dealing damage.
    Proliferatelink,
    /// Playtest (`Kozilek, Compleated`): annihilator + infect hybrid.
    Annihinfect,
    /// Alchemy (`Double team`): when this creature attacks, if it's not a token, conjure a
    /// duplicate of the original card into your hand, then both perpetually lose double team.
    DoubleTeam,
    /// Alchemy (`Intensity` / `Starting intensity N`): persistent object-scoped numeric intensity.
    Intensity,
    /// Alchemy (`Specialize {cost}`): digital-only 6-face specialization (parsed in IR; Alchemy-gated in lowering).
    Specialize,
    /// Playtest (`Brigid, Who's Seen Some Stuff`): nimble keyword.
    Nimble,
    /// Playtest (`Brigid, Who's Seen Some Stuff`): thoughtweft keyword.
    Thoughtweft,
    /// Playtest (`Defender of the Queue`): positioning keyword.
    Positioning,
    /// Playtest (`Interplanar Brushwagg`): interplanar keyword.
    Interplanar,
    /// Playtest (`Blood Poet`): spark keyword.
    Spark,
    /// Un-set (`Jetpack Janitor`, `Aardwolf's Advantage`): alpha strike combat keyword.
    AlphaStrike,
    /// Un-set (`Blurry Beeble`): blurry evasion keyword.
    Blurry,
    /// Un-set (`Hurloon Wrangler`): denimwalk evasion keyword.
    Denimwalk,
    /// Un-set (`Nearby Planet`): has every land type (rangeling).
    Rangeling,
    /// Un-set (`Rocket-Powered Turbo Slug`): super haste keyword.
    SuperHaste,
    /// Un-set (`Garbage Elemental`): art menace keyword.
    ArtMenace,
    /// Un-set (`Our Market Research Shows...`): `Art rampage N` keyword.
    ArtRampage,
    /// Playtest (`Throat Wolf`): deals combat damage before creatures with first strike.
    FirstestStrike,
    /// Playtest (`Alberix, the Trade Planet`): exiles top five cards of your library as resources on entry.
    Planet,
    /// Playtest (`Champion of the Hareish`): writes one of this creature's creature types onto your buddy list on entry.
    BuddyList,
    /// Playtest (`Vuzzle Spaceship`): enters with N +1/+1 counters, removes counters instead of damage, activates threshold abilities.
    Spaceship,
    /// Playtest (`Loopy Lobster`): cycles through four printed stages whenever this permanent becomes tapped.
    FourFaced,
    /// Playtest (`Built Bear`, `Gold Mine`): deckbuilding / persistent cross-game legacy mechanic.
    Legacy,
    /// Unhinged (`Greater Morphling`): landwalk of your choice.
    LandwalkOfChoice,
    /// Unhinged (`Greater Morphling`): protection from a color of your choice.
    ProtectionFromColorOfChoice,
    /// Unfinity (`Blue Ribbon`): best in show keyword.
    BestInShow,
    /// Unstable (`Slaying Mantis`): just a second keyword (players can't move permanents while on stack).
    JustASecond,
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
    Monarchy,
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
    /// Unhinged (`Fascist Art Director`): protection from the artist of your choice.
    ArtistOfYourChoice,
    /// Unstable (`Knight of the Kitchen Sink`): protection from watermarks.
    Watermarks,
    /// Unstable (`Knight of the Kitchen Sink`): protection from cards with an exact word count in their name.
    WordCountInName(u8),
    /// Unstable (`Knight of the Kitchen Sink`): protection from even or odd collector numbers.
    CollectorNumberParity {
        even: bool,
    },
    /// Unstable (`Animate Library`): enchant a specific player's zone (e.g. `Enchant your library`).
    EnchantZone(ZoneRef),
    /// Playtest (`Zone of Flame`): `Enchant zone` (any zone).
    EnchantAnyZone,
    /// Playtest (`Soulmates`): `Enchant two creatures` (exact count of objects).
    EnchantMultiple {
        count: u8,
        filter: Box<ObjectFilter>,
    },
    /// Unfinity (`Proper Laboratory Attire`): protection from die rolls.
    DieRolls,
    /// Playtest (`Frenemy of the Guildpact`): protection from enemy-colored multicolored.
    EnemyColoredMulticolored,
    /// Unstable (`Knight of the Kitchen Sink`): protection from black borders.
    BlackBorders,
    /// Unfinity (`Knight in _____ Armor`): protection from names that start with the same letter as a name sticker on it.
    NamesStartingWithStickerLetter,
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
    /// Unsanctioned (`Acornelia, Fashionable Filcher`): `{A}` acorn counter.
    Acorn,
    /// Chosen counter kind (e.g. `By Gnome Means`: `one of that counter`).
    Chosen,
    /// Counter kind referenced in the rules text of a permanent (`Everythingamajig`: `one of those counters`).
    ReferencedByObject,
    /// Playtest (`Two by Four`): base power N counter.
    BasePower(i16),
    /// Playtest (`Two by Four`): base toughness N counter.
    BaseToughness(i16),
    /// Single-word named custom counter (validated non-article, no spaces).
    Named(String),
}

/// Automated challenge-deck opponent identity in Theros PvE Challenge formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChallengeDeckPlayer {
    Hydra,
    Horde,
    Xenagos,
    /// Co-op PvE boss team (`the bosses`, `the boss team`).
    Bosses,
    /// Co-op PvE hero team (`the heroes`).
    Heroes,
    /// Each individual player on the hero team (`each hero`).
    EachHero,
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
    /// The player who exiled the current object (e.g. "the player who exiled it").
    ExilerOfIt,
    /// Named PvE challenge-deck opponent (`the Hydra`, `the Horde`, `Xenagos`).
    ChallengeDeck(ChallengeDeckPlayer),
    /// Your team as a collective unit (e.g. Two-Headed Giant `your team attacks with...`).
    YourTeam,
    /// The winner of the just-completed Magic subgame (`The winner`).
    SubgameWinner,
    /// Each player who didn't win the just-completed Magic subgame (`Each player who doesn't win the subgame`).
    EachSubgameNonWinner,
    /// A player who didn't win the just-completed Magic subgame (`a player who didn't win the subgame`).
    SubgameNonWinner,
    /// Owner of the card exiled by the source (`the exiled card's owner`).
    ExiledCardOwner,
    /// Unglued (`Ricochet`): the player with the lowest die-roll result.
    PlayerWithLowestDieResult,
    /// Unglued (`Team Spirit`): target player's team.
    TargetPlayersTeam,
    /// Unglued (`Get a Life`): each of that player's teammates.
    ThatPlayersTeammates,
    /// Un-set (`Defective Detective`, `Subcontract`, `Sacrifice Play`, `Kindslaver`, `Better Than One`): a person outside the game.
    PersonOutsideTheGame,
    /// Un-set (`Gobsmacked`, `Kindslaver`): the chosen person outside the game (`the chosen person`, `that person`).
    ChosenPersonOutsideTheGame,
    /// Un-set cross-game player reference (`Side Quest`, `Exit Through the Grift Shop`, `Gimme Five`).
    UnGamePlayer {
        targeted: bool,
        qualifier: UnGamePlayerQualifier,
    },
    /// Unhinged (`Stone-Cold Basilisk`): players currently turned to stone.
    StonedPlayers,
}

/// Cross-game qualifier for `PlayerRef::UnGamePlayer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnGamePlayerQualifier {
    VisibleFromSeat,
    CanHearYou,
    HighFivedYou,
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
    /// CR 407: The ante zone.
    Ante,
    /// Player's sideboard (`Seek Bolas's Counsel`: `from your sideboard`).
    Sideboard,
    /// Unstable (`The Grand Calcutron`): ordered revealed program zone replacing a player's hand.
    Program,
    /// Playtest (`Zone of Flame`): the zone enchanted by this Aura.
    EnchantedZone,
    /// Unhinged (`AWOL`): the absolutely-removed-from-the-freaking-game-forever zone.
    AbsolutelyRemovedFromTheFreakingGameForever,
    /// Playtest (`Whammy Burn`): the 5-card basic-land whammy deck zone.
    WhammyDeck,
}

/// Typed zone ownership qualifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneOwner {
    Default,
    You,
    Opponent,
    Opponents,
    TargetOpponent,
    /// Up to one target opponent's zone (`up to one target opponent's graveyard`).
    UpToOneTargetOpponent,
    TargetPlayer,
    /// Multi-target player zones (e.g. "two target players' libraries").
    TargetPlayers(u8),
    /// Multi-target opponent zones (e.g. "two target opponents' libraries").
    TargetOpponents(u8),
    DefendingPlayer,
    ThatPlayer,
    EachPlayer,
    Any,
    /// A single player's zone (e.g. `from a single graveyard`, `from a single player's graveyard`).
    SinglePlayer,
    /// A single opponent's zone (e.g. `from a single opponent's graveyard`).
    SingleOpponent,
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
    /// Named PvE challenge-deck opponent's zone (`the Hydra's library`, `Xenagos's graveyard`).
    ChallengeDeck(ChallengeDeckPlayer),
    /// Zone owned by the player seated to the actor's right (`the library of the player to their right`).
    PlayerToRight,
    /// Zone owned by the player seated to the actor's left (`the library of the player to their left`).
    PlayerToLeft,
    /// Unstable (`X`): zone owned by an opponent of the source object's owner (`~'s owner's opponent's hand`).
    SelfOwnersOpponent,
    /// Unstable (`X`): the hand zone currently containing the source object (`the hand ~ is in`).
    HandContainingSelf,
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
    /// Unstable (`Grusilda, Monster Masher`): multiple cards enter combined into one creature.
    #[serde(default)]
    pub combined_into_one: bool,
    /// Playtest (`Lich's Duel Mastery`): exiled face-down cards are marked as shields.
    #[serde(default)]
    pub as_shields: bool,
    pub with_counter: Option<(CounterKind, u16)>,
    pub attached_to: Option<Box<SubjectRef>>,
    /// CR 509.4b: Token or creature put onto the battlefield blocking a specific attacking creature
    /// (e.g. Flash Foliage).
    #[serde(default)]
    pub blocking: Option<Box<SubjectRef>>,
    /// CR 508.4: Specific player (and optional "or a planeswalker they control") that a token or
    /// permanent enters tapped and attacking (e.g. Adeline, Resplendent Cathar).
    #[serde(default)]
    pub attacking_defender: Option<(PlayerRef, bool)>,
}

/// Bitflags for `ObjectFilter`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterFlags(pub u64);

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
    /// Candidate card was exiled by the acting/grantee player themselves
    /// (e.g. "players may play cards they exiled this way", as opposed to shared "cards exiled this way").
    pub const EXILED_BY_ACTING_PLAYER: Self = Self(1 << 32);
    /// Spell was actually cast by the referenced player (e.g. "a spell you've cast",
    /// distinct from mere control or uncast spells put onto the stack).
    pub const CAST_BY_CONTROLLER: Self = Self(1 << 33);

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
    AbilityResolutionsThisTurn,
    ExiledThisWay,
    SacrificedThisWay,
    DestroyedThisWay,
    DiscardedThisWay,
    RevealedThisWay,
    ReturnedThisWay,
    MilledThisWay,
    DrawnThisWay,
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
    /// Card artist credit (`that shares an artist with ...`).
    Artist,
    /// Card watermark (`that shares a watermark with ...`).
    Watermark,
}

/// Typed card border / Un-set stamp category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardBorder {
    Black,
    White,
    Silver,
    SilverOrAcorn,
}

/// Typed artist selector for art-credit predicates and mutations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtistSpec {
    Chosen,
    OfYourChoice,
    Named(String),
}

/// Typed watermark selector for watermark predicates and counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WatermarkSpec {
    Any,
    Chosen,
    Named(String),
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
    /// True when the bound explicitly constrains *base* power or toughness (CR 208.4 / 613.4b,
    /// e.g. "with base power or toughness 1 or less") rather than current/derived P/T.
    #[serde(default)]
    pub base: bool,
}

/// Structured relational predicate on `ObjectFilter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterPredicate {
    AnyOf(Vec<ObjectFilter>),
    AttachedTo(Box<SubjectRef>),
    /// Candidate permanent is the permanent that this Aura/Equipment/Fortification is attached to
    /// (e.g. "enchanted creature's activated abilities cost ...").
    IsAttachedHost,
    /// Candidate permanent has an attachment matching the inner filter attached to it
    /// (e.g. "a creature with a Communicator attached to it").
    HasAttached(Box<ObjectFilter>),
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
    /// Permanent or spell that was not cast from its controller's/owner's hand (including not cast at all).
    NotCastFromHand,
    NotOwnedByController,
    NotManaAbility,
    HasCounterKind(CounterKind),
    HasNamedAbility(KeywordKind),
    HasManaAbility,
    HasBasicLandType,
    HasNameSticker,
    AmongPriorCards,
    /// Permanent or object assimilated by the source object (CR 607.2 linked ability).
    AssimilatedWithSelf,
    /// Card in any zone other than the battlefield or the stack (hand, graveyard, library, exile, command).
    NotOnBattlefieldOrStack,
    OfChosenPlayer(PlayerRef),
    OfChosenColor,
    OfChosenCreatureType,
    OfChosenName,
    ManaCostIn(Vec<ManaCost>),
    InChosenPile,
    DrawnThisTurn,
    NamedSelf,
    Named(String),
    NameContains(String),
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
    ExactCopyCount(u8),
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
    IsSaddled,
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
    /// Card(s) revealed during this resolution by the specified player.
    RevealedBy(PlayerRef),
    /// Object dealt damage to `player` during this combat phase (`this combat`).
    DealtDamageToPlayerThisCombat {
        player: PlayerRef,
        combat_only: bool,
    },
    /// Permanent controlled by a player whose last named choice was the given option.
    ControlledByPlayerWhoLastChose(String),
    /// Disjunctive filter alternatives (e.g. `spell, permanent, card not on the battlefield`).
    AnyOfFilters(Vec<ObjectFilter>),
    /// Object is not in the specified zone (e.g. `card not on the battlefield`).
    NotInZone(ZoneKind),
    /// Double agenda: matches one of the card names chosen for the source (`with one of the chosen names`).
    HasOneOfChosenNames,
    /// Double agenda: matches the other chosen card name (`with the other chosen name`).
    HasOtherChosenName,
    /// Stack-object filter also includes Attraction visit abilities (`spell, ability, or Attraction visit`).
    OrAttractionVisit,
    /// Stack object that caused the specified player to roll that die (`that caused you to roll that die`).
    CausedDieRoll {
        roller: PlayerRef,
    },
    /// Unstable: permanent is combined (augmented/combined creature).
    IsCombined,
    /// Permanent was not put onto the battlefield with this ability this turn (`Ordinary Pony`).
    NotPutOntoBattlefieldWithThisAbilityThisTurn,
    /// Card has or lacks flavor text (`with flavor text` / `without flavor text`).
    HasFlavorText(bool),
    /// Card is on top of a library (`cards on top of a library`).
    OnTopOfLibrary,
    /// Card contains the chosen word in the specified text fields (`Bicycle Elemental`).
    HasChosenWordInText {
        name: bool,
        type_line: bool,
        rules_text: bool,
    },
    /// Unhinged (`Fraction Jackson`): card has a `½` printed on it.
    HasHalfFraction,
    /// Card has art by the specified artist (`with art by the chosen artist`, `with art by the artist of your choice`).
    HasArtBy(ArtistSpec),
    /// Plural objects share an artist with each other (`that share an artist`, `with the same artist`).
    ShareAnArtist,
    /// Card has the specified watermark (`with a watermark`, `with the chosen watermark`, `with a <Faction> watermark`).
    HasWatermark(WatermarkSpec),
    /// Card has the specified border or acorn security stamp (`silver-bordered`, `black-bordered`, `white-bordered`, `silver-bordered or acorn`).
    HasBorder(CardBorder),
    /// Card has the border chosen for the source (`with the chosen border`).
    HasChosenBorder,
    /// Card has the rarity chosen for the source (`with the chosen rarity`).
    HasChosenRarity,
    /// Card has the specified number of words in its name (`with exactly one word in its name`, `with exactly the chosen number of words in its name`).
    WordsInNameCount {
        count: Box<ValueExpr>,
        exact: bool,
    },
    /// Unstable/Unsanctioned (`Alexander Clamilton`, `Frazzled Editor`): card is wordy (4+ lines of rules text).
    IsWordy,
    /// Card has the specified feature depicted in its art (`with a squirrel in its art`, `with a smile in its art`).
    HasInArt(String),
    /// Card's collector number equals the chosen number (`Ineffable Blessing`).
    CollectorNumberEqualsChosenValue,
    /// Playtest (`Immersturm Battlefield`): creature is hosted at a Realm.
    IsHosted,
    /// Playtest (`Kaya, Ghost Haunter`): creature is haunted.
    IsHaunted,
    /// Spell targets a single player (`Ricochet`).
    TargetsSinglePlayer,
    /// Playtest (`High Troller`): spell or ability has one or more targets (`targeted spells and abilities`).
    IsTargeted,
    /// Unhinged (`Duh`): card has italicized reminder text printed on it.
    HasReminderText,
    /// Unstable (`Old Guard`): card does not have reminder text printed on it.
    WithoutReminderText,
    /// Un-set (`Rare-B-Gone`, `Lila, Hospitality Hostess`): object has one of the specified printed rarities.
    HasRarity(Vec<CardRarity>),
    /// Un-set (`Alpha Guard`, `Monkey Monkey Monkey`, `Katerina of Myra's Marvels`): name starts with the chosen letter.
    NameStartsWithChosenLetter,
    /// Un-set (`Gray Merchant of Alphabet`): name contains the chosen letter.
    NameContainsChosenLetter,
    /// Unhinged (`Zzzyxas's Abyss`): object with the first name alphabetically among `filter`.
    FirstAlphabeticallyAmong(Box<ObjectFilter>),
    /// Un-set (`Lexivore`): object with the most lines of text in its text box.
    MostLinesInTextBox,
    /// Unhinged (`First Come, First Served`): object with the lowest collector number among `filter`.
    LowestCollectorNumberAmong(Box<ObjectFilter>),
    /// Unstable (`Kindly Cognician`): object whose rules text refers to `filter`.
    RefersToInRulesText(Box<ObjectFilter>),
    /// Playtest (`Naturalize 2`): also matches emblems and gameplay trackers.
    OrEmblemOrGameplayTracker,
    /// Unstable (`Spike, Tournament Grinder`): card has been banned or restricted in a Constructed format.
    BannedOrRestrictedInConstructed,
    /// Unfinity (`Hardy of Myra's Marvels`): card has the specified number of lines of flavor text.
    FlavorTextLinesCount(Box<ValueExpr>),
    /// Unhinged (`Meddling Kids`, `Tainted Monkey`): card has the chosen word in its text box.
    HasChosenWordInTextBox,
    /// Un-set (`Urza's Hot Tub`, `Everythingamajig`): card shares a complete word in its name with `subject`.
    SharesCompleteWordInNameWith(Box<SubjectRef>),
    /// Unstable (`Sly Spy`): card with the longest name among the relevant collection.
    LongestNameAmong,
    /// Unfinity (`Decisions, Decisions`): card has the chosen letter in the first word of its name.
    ChosenLetterInFirstWordOfName,
    /// Playtest (`Scaled Destruction`): creature size category by total power and toughness (small <= 4, medium 5..=8, large >= 9).
    CreatureSize(CreatureSizeCategory),
    /// Playtest (`Defender of the Queue`): permanent adjacent to the left or right of `subject` in positioned order.
    AdjacentTo(Box<SubjectRef>),
    /// Unstable (`Sly Spy`): creature facing a specific horizontal direction in its art.
    FacingInArt(ArtFacingDirection),
    /// Playtest (`Problematic Volcano`): creature on the opposite side of the battlefield partition from the blocker.
    OnOtherSideOfSource,
    /// Unstable (`Oddly Uneven`): object with an odd (`odd: true`) or even (`odd: false`) number of words in its name.
    NameWordCountParity {
        odd: bool,
    },
    /// Unfinity (`Main Event Horizon`): object whose name begins with a letter in the chosen alphabetical range.
    NameBeginsWithLetterInChosenRange,
    /// Unfinity (`Treacherous Trapezist`): object whose name is alliterative (two or more capitalized words starting with the same letter).
    Alliterative,
    /// Unhinged (`Super Secret Tech`): premium (foil) spell or permanent.
    Premium,
    /// Unsanctioned (`Stet, Draconic Proofreader`): object whose name begins with the same letter as the exiled card.
    NameBeginsWithSameLetterAsExiled,
    /// Unhinged (`World-Bottling Kit`): permanent with the chosen Magic set's expansion symbol.
    HasChosenSetExpansionSymbol,
    /// Unfinity (`Ignacio of Myra's Marvels`): spell or permanent with the chosen object depicted in its art.
    ChosenObjectInArt,
    /// Unfinity (`Park Map`): card that doesn't share art with any permanent you control.
    DoesNotShareArtWithControlledPermanent,
    /// Unfinity (`Don't Try This at Home`): card or source depicting hot things (fire, explosions, etc.) in its art.
    HotArt,
    /// Unfinity (`Vorthos, Steward of Myth`): spell or permanent featuring the chosen Magic character in its name, flavor text, or art.
    ChosenCharacterInNameFlavorOrArt,
    /// Unfinity (`Goblin Haberdasher`, `T.A.P.P.E.R.`, `Goblin Girder Gang`): object wearing/having a hat in its art or via hat sticker (negated for `without a hat`).
    HasHat {
        negated: bool,
    },
    /// Unfinity (`Jermane, Pride of the Circus`): creature depicted with at least `count` legs in its art.
    HasLegsAtLeast(u32),
    /// Unfinity (`Leading Performance`): object whose name begins with either of the chosen letters.
    NameBeginsWithEitherChosenLetter,
    /// Unfinity (`Killer Cosplay`): card name with an identical mana cost to the attached creature.
    IdenticalManaCostToAttached,
    /// Unfinity (`Standard Procedure`): card currently legal in the named Magic format (e.g. `Standard`).
    CurrentlyLegalInFormat(String),
    /// Playtest (`Metagamer`): card in the winning deck(s) of the latest named event.
    InWinningDeckOfEvent(String),
    /// Unstable (`Baron Von Count`): spell with the source's indicated numeral in its mana cost, text box, power, or toughness.
    IndicatedNumeralInCharacteristics,
    /// Playtest (`Bucket List`): spell of a card type currently showing (unmarked) on the source permanent.
    OfTypeShowingOnSource,
    /// Unhinged (`S.N.O.T.`): cards stuck together to form the source creature.
    StuckTogetherFormingSelf,
    /// Un-set (`Ass Whuppin'`): permanent in any game you can see from your seat.
    InAnyGameVisibleFromSeat,
    /// Playtest (`Inspirational Antelope`): spell or permanent with the chosen keyword or ability word written in the blank (`__________`).
    WithChosenKeywordOrAbilityWord,
    /// Un-set / Collector (`Chaos Orb`, `Falling Star`, `Chaos Confetti`, `Slaying Mantis`, `Cramped Bunker`):
    /// permanent physically touched (or not touched when `negated: true`) by `source`.
    TouchedBy {
        source: Box<SubjectRef>,
        negated: bool,
        as_entered: bool,
    },
    /// Unfinity (`Scavenger Hunt`): card with the chosen item in its art.
    WithChosenItemInArt,
    /// Casual / Un-set (`Fluttershy`, `Bar Entry`): object with a specified art/physical feature.
    HasArtFeature(ArtFeature),
    /// Unglued (`Prismatic Wardrobe`): permanent that doesn't share a color with clothing worn by its controller.
    DoesNotShareColorWithControllerClothing,
    /// Unhinged (`Ladies' Knight`): spell cast by a player wearing at least `min_items` items of `clothing`.
    CastByPlayerWearing {
        clothing: super::ClothingKind,
        min_items: u32,
    },
    /// Unstable (`Ol' Buzzbark`): permanent physically touched by the current rolled die.
    TouchedByPhysicalDie,
    /// Unfinity (`Knife and Death`): permanent physically touched by the current thrown card.
    TouchedByThrownCard,
    /// Unglued (`Landfill`): permanent completely covered by the dropped cards.
    CompletelyCoveredByDroppedCards,
    /// Unhinged (`Stone-Cold Basilisk`): object whose name letter count satisfies `op` relative to `reference`.
    NameLetterCountCompare {
        op: CompareOp,
        reference: Box<SubjectRef>,
    },
    /// Promo (`Convention Maro`): object matches the deck-construction choice selected for `slot` (e.g. `'A'`).
    MatchesDeckChoiceSlot(char),
}

/// Art or physical card-illustration feature (`Fluttershy`, `Bar Entry`, `Knight of the Kitchen Sink`, `D00-DL, Caricaturist`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtFeature {
    Tail,
    HeadHigherThanBar,
    OpenMouthLooseLips,
    Wings,
    Sword,
    Shield,
    MeanEyes,
    Horns,
    Claws,
    Fangs,
    Footwear,
}

/// Physical body part tracked by Un-set cards (`The Fallen Apart`, `Farewell to Arms`, `Sly Spy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BodyPartKind {
    Arm,
    Leg,
    Hand,
    Finger,
}

/// Required physical posture/position for a chosen body part (`Farewell to Arms`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalBodyPosition {
    BehindOwnersBack,
}

/// Playtest (`Scaled Destruction`): creature size bucket by total power and toughness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreatureSizeCategory {
    Small,
    Medium,
    Large,
}

/// Unstable (`Sly Spy`): horizontal direction a creature faces in its art.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtFacingDirection {
    Left,
    Right,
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
    #[serde(default)]
    pub any_card_or_token: bool,
    pub any_spell: bool,
    pub is_ability: bool,
    #[serde(default)]
    pub is_triggered_ability: bool,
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
            && !self.any_card_or_token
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
    /// Un-set (`The Ultimate Nightmare of Wizards of the Coast® Customer Service`): named variable count (`Y`, `Z`).
    NamedVariable(char),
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
    ReturnedObject,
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
    /// Reference to the currently resolving ability (`copy this ability`).
    ThisAbility,
    /// Anaphoric reference to the second permanent named in a prior clause (`the second permanent`).
    SecondPermanent,
    /// Anaphoric reference to a counter moved by a prior clause (`the moved counter`).
    MovedCounter,
    /// Anaphoric reference to an enchanted library (`enchanted library`).
    EnchantedLibrary,
    /// Playtest (`Chatzuk, Mighty Guitarist`): each creature in the triggering attacking band.
    EachCreatureInThatBand,
    /// Playtest (`Soulmates`): one of the objects enchanted by a multi-enchant Aura.
    OneOfEnchantedObjects,
    /// Playtest (`Soulmates`): the other object enchanted by a multi-enchant Aura.
    OtherEnchantedObject,
}

/// Strictly-typed subject/target reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectRef {
    SelfObject,
    /// CR 201.5 / 201.5b: Outer granting permanent's own name referenced inside a
    /// quoted granted ability (e.g. Rakdos Riteknife's `"Put a blood counter on ~"`).
    GrantingSource,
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
    /// Strictly-typed `the player or planeswalker (it's|it is|that creature is) attacking`
    /// (and with `include_battles: true`, `the player, planeswalker, or battle ... is attacking`).
    AttackedPlayerOrPlaneswalker {
        include_battles: bool,
    },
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
    /// Disjunctive (`or`, `and_or == false`) or optional-conjunctive (`and/or`, `and_or == true`)
    /// multi-item indefinite subject list, distinct from mandatory conjunctive `Compound` (`and`).
    CompoundChoice {
        items: Vec<SubjectRef>,
        and_or: bool,
    },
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
    /// Unglued (`Landfill`): the cards you dropped onto the playing area.
    DroppedCards,
    /// Unhinged (`Pointy Finger of Doom`): the closest permanent the finger points to.
    ClosestPermanentPointedTo,
    /// Unfinity (`Plate Spinning`): a card from outside the game.
    CardFromOutsideGame,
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
    /// Alchemy persistent numeric intensity on `subject` (`~'s intensity`, `its intensity`).
    ObjectIntensity(Box<SubjectRef>),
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
    CoinsTailsCount,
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
    /// Lowest life total among your opponents (`the lowest life total among your opponents`).
    LowestOpponentLife,
    /// Player-scoped count of objects/events affected by a prior action in this resolution
    /// (e.g. `the number of cards that player discarded`).
    PlayerPriorActionCount {
        player: PlayerRef,
        action: PriorActionKind,
    },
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
    /// Fresh die roll evaluated inline as a numeric value (`the result of a six-sided die roll`).
    FreshDieRoll {
        sides: u8,
    },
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
    CrimesCommittedThisTurn(PlayerRef),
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
    /// Amount of damage currently marked on the referenced permanent (CR 120.6).
    DamageMarkedOn(Box<SubjectRef>),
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
    DilemmasFacedThisTurn,
    /// Unhinged exact half-integer quantity (in half-units: `1` = `½`, `3` = `1½`, `5` = `2½`).
    HalfUnits(i32),
    /// Number of words in the specified object's name (`for each word in that spell's name`).
    WordsInName(Box<SubjectRef>),
    /// Amount of mana paid for the triggering tax (`Tax Taker`).
    ManaPaidForTax,
    /// Number of lines of rules text of the specified card (`Alexander Clamilton`).
    LinesOfRulesText(Box<SubjectRef>),
    /// Count of matching watermarks among objects matching `filter` (`Druid of the Sacred Beaker`).
    CountWatermarks {
        watermark: WatermarkSpec,
        filter: Box<ObjectFilter>,
    },
    /// The number chosen for the source object (`the chosen number`).
    ChosenNumber,
    /// Playtest (`Chatzuk, Mighty Guitarist`): number of creatures in the triggering attacking band.
    CountInThatBand,
    /// Playtest (`Control Win Condition`): number of turns `player` has taken this game.
    TurnsTakenThisGame(PlayerRef),
    /// Playtest (`Subgoyf`): number of different non-creature subtypes among cards in `zone`.
    DistinctNonCreatureSubtypesInZone(ZoneRef),
    /// Unstable (`Busted!`): maximum word count in the name among objects matching `filter`.
    MaxWordsInNameAmong(Box<ObjectFilter>),
    /// Unfinity (`Disemvowel`): number of unique vowels in `subject`'s name.
    UniqueVowelsInName(Box<SubjectRef>),
    /// Unfinity (`Meet and Greet "Sisay"`): number of lines of flavor text on `subject`.
    LinesOfFlavorText(Box<SubjectRef>),
    /// Un-set (`Just Desserts`, `Pie-roclasm`): mathematical constant π.
    Pi,
    /// Un-set (`capital offense`): number of times a capital letter appears in `subject`'s rules text.
    CapitalLettersInRulesText(Box<SubjectRef>),
    /// Unhinged (`Punctuate`): number of punctuation marks in `subject`'s text box.
    PunctuationMarksInTextBox(Box<SubjectRef>),
    /// Unhinged (`When Fluffy Bunnies Attack`): number of times the letter of your choice appears in `subject`'s name.
    LetterCountInName(Box<SubjectRef>),
    /// Unhinged (`Pygmy Giant`): a number printed in `subject`'s text box.
    NumberInTextBox(Box<SubjectRef>),
    /// Unhinged (`Symbol Status`): number of different expansion symbols among objects matching `filter`.
    DistinctExpansionSymbols(Box<ObjectFilter>),
    /// Playtest (`Geometric Weird`): greatest number of objects matching `filter` from different sources on the stack simultaneously that turn.
    MaxSimultaneousDistinctStackSourcesThisTurn(Box<ObjectFilter>),
    /// Unhinged (`B-I-N-G-O`): number of sets of three numbers in a row with `CounterKind` counters on them.
    BingoRowsWithCounter(CounterKind),
    /// Unfinity (`Staff of the Letter Magus`): number of times the chosen letter appears in the triggering spell's name.
    ChosenLetterOccurrencesInSpellName,
    /// Unfinity (`Goblin Girder Gang`): number of die roll results stored on the source permanent.
    StoredDieResultsOnSource,
    /// Unhinged (`Elvish House Party`): current wall-clock hour using the twelve-hour system.
    CurrentHourTwelveHour,
    /// Unhinged (`S.N.O.T.`): mathematical square of an inner numeric expression.
    Squared(Box<ValueExpr>),
    /// Unfinity (`Goblin Cruciverbalist`): number of letters in the word just spelled.
    LettersInSpelledWord,
    /// Unglued (`Gus`): number of Magic games you have lost to an opponent since you last won a game against them.
    GamesLostToOpponentSinceLastWin,
    /// Unstable/Black-border (`Infernius Spawnington III, Esq.`): number of cards `player` has revealed this turn.
    CardsRevealedThisTurn {
        player: PlayerRef,
    },
    /// Unhinged (`Granny's Payback`): `player`'s real-world age in years.
    PlayerAge {
        player: PlayerRef,
    },
    /// Unfinity (`Octo Opus`): number of folds on permanents with the given name (e.g. `Contortionist`).
    FoldsOnNamedPermanent {
        name: String,
    },
    /// Unfinity (`Amped Up`, `Mistakes Were Made`, `Now You See Me . . .`, `Questionable Cuisine`, `Super-Duper Lost`):
    /// count of a physical room item visible from the player's seat.
    VisibleFromSeatCount {
        item: VisibleSeatItem,
    },
    /// Unfinity (`Boomstacker`): number of dice stacked on `target`.
    DiceInStack {
        target: Box<SubjectRef>,
    },
    /// Unfinity (`Carnival Barker`): number of people outside the game who applauded.
    OutsidePeopleWhoApplauded,
    /// Unfinity (`Autograph Book`): number of people who have signed `subject`.
    CountPeopleWhoSigned {
        subject: Box<SubjectRef>,
    },
    /// Unhinged (`Avatar of Me`): number of ten-year periods `player` has been alive.
    PlayerAgeInDecades {
        player: PlayerRef,
    },
    /// Unhinged (`Avatar of Me`): `player`'s height in feet (optionally rounded to the nearest ½).
    PlayerHeightInFeet {
        player: PlayerRef,
        round_to_nearest_half: bool,
    },
    /// Unhinged (`Avatar of Me`): `player`'s American shoe size (optionally rounded to the nearest ½).
    PlayerAmericanShoeSize {
        player: PlayerRef,
        round_to_nearest_half: bool,
    },
    /// Unfinity (`Souvenir T-Shirt`): number of Magic-branded items `player` is wearing.
    MagicBrandedItemsWorn {
        player: PlayerRef,
    },
    /// Unfinity (`Souvenir T-Shirt`): the `index`-th (1-based) chosen die result.
    ChosenDieResult {
        index: u32,
    },
    /// Unfinity (`Squirrel Stack`): number of dice `player` stacked above `threshold`.
    DiceStackedAbove {
        player: PlayerRef,
        threshold: u32,
    },
    /// Unfinity (`Juggletron`): number of items in `subject`'s art not touching `subject`, another item, or the card frame.
    UntouchedItemsInArt {
        subject: Box<SubjectRef>,
    },
    /// Unstable (`Gimme Five`): number of people who high-five `player` within `seconds` seconds.
    PeopleWhoHighFived {
        player: PlayerRef,
        seconds: u16,
    },
    /// Promo (`Convention Maro`): numeric count evaluated from the deck-construction choice selected for `slot` (e.g. `'B'`).
    DeckChoiceSlotCount(char),
    /// Distinct artists among objects matching `filter` (`Convention Maro` B3).
    DistinctArtists(Box<ObjectFilter>),
}

/// Real-world room item counted via line-of-sight from the player's seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VisibleSeatItem {
    ElectricalSocketInWallOrFloor,
    FireExtinguisher,
    MirrorOnWall,
    TrashCan,
    Door,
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
    /// Unhinged signed half-integer P/T delta (in half-units: `+3½` = `7`, `+1½` = `3`, `-½` = `-1`).
    HalfUnits(i16),
}

/// Typed object state predicate for conditions (`~ is tapped`, `~ is untapped`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectStateKind {
    Tapped,
    Untapped,
    Attacking,
    Blocking,
    AttackingOrBlocking,
    Blocked,
    Unblocked,
    Equipped,
    /// Playtest (`Kaya, Ghost Haunter`): creature is currently haunted.
    Haunted,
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
    PaidEmergeCost,
    /// The entering permanent, which need not be the ability source, was cast via emerge.
    ItEmerged,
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
    /// Another player spent mana to cast the spell via CR 702.132 Assist (e.g. Yume, Chronicler of Valor).
    AnotherPlayerSpentManaToCast,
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
    /// Conspiracy (`Worldknit`): every card in your card pool started the game in your library or command zone.
    EveryCardInPoolStartedInLibraryOrCommandZone,
    /// Dice roll produced matching results (`If they roll doubles` / `If both results are the same`).
    RolledDoubles,
    /// You were the starting player / went first this game (`Patient Turtle`, `Forsaken Crossroads`).
    WasStartingPlayer,
    /// Rolled die total matches an earlier total rolled this turn for this ability (`Free-Range Chicken`).
    DieRollTotalMatchesEarlierRollThisTurn,
    TwoCreaturesPutOntoBattlefieldThisWay,
    TwoOrMoreExiledSameName,
    TwoOrMorePlayersTiedForGreatest,
    /// Intervening-if check that an entering permanent was not put onto the battlefield with this ability.
    NotPutOntoBattlefieldWithThisAbility,
    IsCombatPhase,
    IsMainPhase,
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
    HasBegunExtraTurnThisGame,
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
    /// Player cast a spell since your last turn ended.
    CastSpellSinceYourLastTurnEnded,
    /// Player planeswalked to this plane this turn.
    PlaneswalkedToSelfThisTurn,
    /// Player drew a card last turn.
    DrewCardLastTurn,
}

/// Subject-scoped boolean condition predicate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectConditionKind {
    RemainsExiled,
    /// Subject card is currently on top of the specified player's library (e.g. `Commander Spock`).
    OnTopOfLibrary(ZoneOwner),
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
    AllShareCardType,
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
    /// `<player> put <op> <count> [<kind>] counters [on <filter>] this way` (counts counters placed).
    PutCountersCountThisWay {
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
    /// Intervening-if condition checking whether at least one recipient of the triggering
    /// damage event was dealt exactly `amount` of that damage.
    DamageEventRecipientDealtExact {
        amount: u32,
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
    /// Player chose an N-th object matching `filter` during this resolution (e.g. `each player who chose a second creature`).
    PlayerChoseOrdinalObject {
        player: PlayerRef,
        ordinal: u8,
        filter: Box<ObjectFilter>,
    },
    /// Player's last named option choice matches `option` (e.g. `who last chose green anchor`).
    PlayerLastChoseNamedOption {
        player: PlayerRef,
        option: String,
    },
    /// A permanent matching `filter` controlled by `player` attacked alone this turn (`Bounty: Squeakers the Sly`).
    ControlledCreatureAttackedAloneThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Bounty minigame target player (snapshot as turn began) was dealt combat damage this turn.
    BountyTargetDealtCombatDamageThisTurn(BountyTargetKind),
    /// Subject object's art is by the specified artist (`If that card's art is by Wayne England`).
    ObjectArtBy {
        subject: Box<SubjectRef>,
        artist: ArtistSpec,
    },
    /// Subject object has the specified watermark (`If it has an Agents of S.N.E.A.K. watermark`).
    ObjectHasWatermark {
        subject: Box<SubjectRef>,
        watermark: WatermarkSpec,
    },
    /// Player controls at least `count` distinct creatures matching the card's preceding subtype list (`Auspicious Aquarium`).
    ControlDistinctCreaturesFromList {
        player: PlayerRef,
        count: ValueExpr,
    },
    /// Subject permanent's rules text refers to any kind of counter (`Everythingamajig`).
    ObjectRefersToAnyCounter(Box<SubjectRef>),
    /// Comparison on the number of cards in a typed zone (`that player's program has fewer than five cards`).
    ZoneCardCount {
        zone: ZoneRef,
        op: CompareOp,
        value: Box<ValueExpr>,
    },
    /// Comparison on the number of players currently in the game (`there are three or more players in the game`).
    PlayerCount {
        op: CompareOp,
        count: ValueExpr,
    },
    /// Playtest (`Baneslayer Aspirant`): `player` has at least `min_count` emblems.
    PlayerHasEmblems {
        player: PlayerRef,
        min_count: u16,
    },
    /// Playtest (`Learned Learner`): `player` has a maximum hand size other than `size`.
    MaximumHandSizeNot {
        player: PlayerRef,
        size: u16,
    },
    /// Playtest (`Fetching Garden`): `subject` was played from `zone`.
    WasPlayedFromZone {
        subject: Box<SubjectRef>,
        zone: ZoneRef,
    },
    /// Playtest (`TL;DR`): `subject` has any abilities other than keywords.
    ObjectHasNonKeywordAbilities(Box<SubjectRef>),
    /// Unfinity (`Well Done`): `subject` has one of the specified printed rarities.
    ObjectHasRarity {
        subject: Box<SubjectRef>,
        rarities: Vec<CardRarity>,
    },
    /// Playtest (`Witty Demon`): `player`'s starting library had at least `min_excess` cards over the minimum.
    StartingLibraryOverMinimum {
        player: PlayerRef,
        min_excess: u16,
    },
    /// Unfinity (`Meet and Greet "Sisay"`): `subject` does not share an expansion symbol with any object matching `others`.
    DoesntShareExpansionSymbolWith {
        subject: Box<SubjectRef>,
        others: Vec<ObjectFilter>,
    },
    /// Playtest (`Knight of Lost Causes`): `player` is way behind.
    PlayerWayBehind(PlayerRef),
    /// Playtest (`Ruff, Underdog Champ`): `player` has lost a game this match.
    LostGameThisMatch(PlayerRef),
    /// Unhinged (`Now I Know My ABC's`): `player` controls permanents with names including all 26 English letters.
    ControlsAllAlphabetLetters(PlayerRef),
    /// Playtest (`Lutri, Pauper Otter`): starting deck contains no cards with a silver, gold, orange, or purple expansion symbol.
    StartingDeckNoExpansionSymbolColors,
    /// Playtest (`Impatient Iguana`): `player` is not the starting player.
    NotStartingPlayer(PlayerRef),
    /// Unhinged (`Smart Ass`): `player` has no cards with the chosen name in their hand.
    PlayerHasNoCardsWithChosenNameInHand(PlayerRef),
    /// Unhinged (`Smart Ass`): `player` didn't reveal their hand.
    PlayerDidNotRevealHand(PlayerRef),
    /// Unfinity (`Push Your Luck`): total mana value of the cards revealed this way satisfies `cmp` `value`.
    RevealedTotalManaValue {
        cmp: CompareOp,
        value: u32,
    },
    /// Unglued (`Burning Cinder Fury of Crimson Chaos Fire`): `player` didn't tap any permanent matching `filter` that turn.
    PlayerDidNotTapPermanentThisTurn {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Playtest (`Creepy Crawler`): `player` is afraid of `of`.
    PlayerAfraidOf {
        player: PlayerRef,
        of: PlayerRef,
    },
    /// Playtest (`Duelists' Convocation International`): the triggering land/spell shares a mana value with one or more uncrossed digits in the chosen number.
    SharesManaValueWithUncrossedDigit,
    /// Playtest (`Duelists' Convocation International`): all `count` chosen digits have been crossed out.
    AllChosenDigitsCrossedOut {
        count: u32,
    },
    /// Playtest (`Champion of the Hareish`): one of the triggering creature's creature types is on your buddy list.
    ObjectCreatureTypeOnBuddyList,
    /// Unstable (`Selfie Preservation`): the revealed card has `item` depicted in its art.
    ItemInArt {
        item: String,
    },
    /// Unfinity (`Abstract Iguanart`): the just-noted letter wasn't already noted.
    NotedLetterNotAlreadyNoted,
    /// Unfinity (`Goblin Girder Gang`): the die roll result isn't stored on the source permanent.
    DieRollResultNotStoredOnSource,
    /// Unhinged (`Togglodyte`): permanent's ON/OFF switch is in the given state (`on: true` / `false`).
    ObjectSwitchState {
        subject: Box<SubjectRef>,
        on: bool,
    },
    /// Unglued (`Jalum Grifter`): the opponent chose the source card from the face-down shuffled pile.
    ChosenFaceDownCardIsSelf,
    /// Playtest (`Bucket List`, `Map to Lorthos's Temple`): all checklist items/types on the source are marked/checked off.
    AllChecklistItemsMarked {
        expected_count: Option<u32>,
    },
    /// Unglued (`Spark Fiend`): the just-rolled die total equals one of the listed values.
    RolledAnyOf(Vec<u32>),
    /// Unglued (`Spark Fiend`): the just-rolled die total is any total other than previously enumerated totals.
    RolledAnyOtherTotal,
    /// Unglued (`Spark Fiend`): the just-rolled die total equals the previously noted total.
    RolledNotedTotal,
    /// Unfinity (`Memory Test`): the player named the face-down exiled cards correctly.
    NamedCardsCorrectly,
    /// Unsanctioned (`Spirit of the Season`): the current real-world calendar season matches `Season`.
    CurrentSeason(Season),
    /// Ponies (`Rainbow Dash`): `player`'s coolness percentage is at least `percent`.
    CoolnessAtLeast {
        player: PlayerRef,
        percent: u32,
    },
    /// Unglued (`Ghazbán Ogress`): a single player has won more Magic games today than any other player.
    SinglePlayerWonMostGamesToday,
    /// Unfinity (`"Brims" Barone`, `Hat Trick`): `player` is wearing a hat.
    PlayerWearingHat {
        player: PlayerRef,
    },
    /// Unfinity (`Hat Trick`): `subject` has a hat in its art or via hat sticker.
    ObjectHasHat {
        subject: Box<SubjectRef>,
    },
    /// Unstable (`Standing Army`): `player` is standing.
    PlayerStanding {
        player: PlayerRef,
    },
    /// Unhinged (`Fat Ass`): `player` is eating.
    PlayerEating {
        player: PlayerRef,
    },
    /// Unstable (`Old-Fashioned Vampire`): it is dark outdoors.
    DarkOutdoors,
    /// Unstable (`Hoisted Hireling`): `subject` is being held above the battlefield.
    HeldAboveBattlefield {
        subject: Box<SubjectRef>,
    },
    /// Unhinged (`Man of Measure`): `player` is taller (`taller: true`) or shorter (`taller: false`) than `other`.
    PlayerHeightComparison {
        player: PlayerRef,
        other: PlayerRef,
        taller: bool,
    },
    /// Un-set (`Flavor Judge`, `Bag Check`, `Squirrel Dealer`, `Focused Funambulist`, `It That Gets Left Hanging`, `Phone a Friend`):
    /// the bystander answered affirmatively (`expected: true`) or negatively / declined (`expected: false`).
    BystanderAnswered {
        expected: bool,
    },
    /// Unfinity (`The Superlatorium`): the bystander chose the same creature as `player`.
    BystanderChoseSameObject {
        player: PlayerRef,
    },
    /// Unfinity (`Guess Your Fate`): the bystander's guessed word appears in the bottom card's name.
    BystanderGuessInCardName,
    /// Unfinity (`Gobsmacked`): `viewer` can see `target` from their seat.
    CanSeePlayerFromSeat {
        viewer: PlayerRef,
        target: PlayerRef,
    },
    /// Physical dexterity flip outcome (`Chaos Orb`, `Falling Star`, `Orcish Paratroopers`, `Trapeze Artist`).
    FlipTurnedOver {
        object: Box<SubjectRef>,
        must_land_face_up: bool,
        negated: bool,
    },
    /// Unglued (`Clay Pigeon`): `player` catches `object` with one hand.
    CaughtWithOneHand {
        player: PlayerRef,
        object: Box<SubjectRef>,
    },
    /// Unstable (`Hot Fix`): `player` is touching one or more of the library cards at the end of the timer.
    PlayerTouchingCards {
        player: PlayerRef,
    },
    /// Unglued (`Goblin S.W.A.T. Team`): `player` swats the table within `seconds` seconds.
    PlayerSwatsTableWithinSeconds {
        player: PlayerRef,
        seconds: u32,
    },
    /// Casual (`Applejack`): real-world toy/external object has the specified physical trait.
    ExternalObjectHasTrait(ExternalObjectTrait),
    /// Unfinity (`Pietra, Crafter of Clowns`): the bystander laughed at the joke.
    BystanderLaughed,
    /// Unglued (`Sex Appeal`): more people in the room are of a different gender than `player`.
    MorePeopleInRoomOfDifferentGender {
        player: PlayerRef,
    },
    /// Unfinity (`A Real Handful`): at least `min_hands` physical hands are touching `target`.
    HandsTouchingAtLeast {
        target: Box<SubjectRef>,
        min_hands: u32,
    },
    /// Unglued (`Deadhead`): `player` is (or isn't when `negated: true`) touching their physical hand of cards.
    PlayerTouchingOwnHand {
        player: PlayerRef,
        negated: bool,
    },
    /// Unfinity (`Cover the Spot`): the dropped cards completely cover `target`.
    DroppedCardsCompletelyCover {
        target: Box<SubjectRef>,
    },
    /// Unfinity (`Dart Throw`): the thrown card touches `target`.
    ThrownCardTouches {
        target: Box<SubjectRef>,
    },
    /// Unfinity (`Squirrel Stack`): `player` stacked at least `min_dice` dice.
    StackedDiceAtLeast {
        player: PlayerRef,
        min_dice: u32,
    },
    /// Unfinity (`Devil K. Nevil`): the jumped object cleared the chosen creatures.
    ClearedJumpedObjects,
    /// Unhinged (`Land Aid '04`): `player` sang a song the whole time while searching and shuffling.
    SangSongWhileSearchingAndShuffling {
        player: PlayerRef,
    },
    /// Un-set (`Everythingamajig`, `My First Tome`, `Squirrel Farm`): the opponent guessed wrong.
    OpponentGuessedWrong,
    /// Unfinity (`Blufferfish`): `player` guessed correctly.
    GuessedCorrectly {
        player: PlayerRef,
    },
    /// Unfinity (`Spelling Bee`): `player` spelled the chosen word correctly.
    SpelledWordCorrectly {
        player: PlayerRef,
    },
    /// Unfinity (`Astroquarium`): the cracks in `subject`'s art are completely covered.
    ArtCracksCompletelyCovered {
        subject: Box<SubjectRef>,
    },
    /// Unsanctioned (`Entirely Normal Armchair`): `player` physically sees `subject`.
    PlayerSees {
        player: PlayerRef,
        subject: Box<SubjectRef>,
    },
    /// Unhinged (`The Fallen Apart`): `subject` has no remaining `part`s.
    SubjectHasNoBodyPart {
        subject: Box<SubjectRef>,
        part: BodyPartKind,
    },
}

/// Physical trait checked on a real-world object (`Applejack`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExternalObjectTrait {
    Wings,
    Horn,
    Neither,
}

/// Real-world calendar season (`Spirit of the Season`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

/// Typed printed card rarity (`Common`, `Uncommon`, `Rare`, `MythicRare`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardRarity {
    Common,
    Uncommon,
    Rare,
    MythicRare,
}

/// Bounty minigame target player selector as the turn began (`OTJ` Bounty cards).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BountyTargetKind {
    NearestOpponentLeft,
    NearestOpponentRight,
    MostLifeOrTied,
    MostCardsInHandOrTied,
}

/// Typed dungeon name for `ConditionExpr::CompletedNamedDungeon`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DungeonName {
    DungeonOfTheMadMage,
    LostMineOfPhandelver,
    TombOfAnnihilation,
    Undercity,
}
