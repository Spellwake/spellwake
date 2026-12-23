//! Strictly-typed, compact compositional Intermediate Representation (`v2::ir`) for Spellwake's
//! ground-up Oracle parser.
//!
//! Design invariants:
//! - Mirror Spellwake's Universal Rules Toolbox (~45 orthogonal primitives).
//! - ZERO raw-prose `String` escape hatches: every instruction, trigger, replacement, static,
//!   filter, value, condition, duration, and restriction is represented with typed enums/structs.
//! - Explicit distinction between conjunctive (`all_types`, e.g. `artifact creature`) and
//!   disjunctive (`any_types`, e.g. `artifact or creature`) card-type predicates.
//! - Fail-closed parsing: unparsed tokens return `Err(ParseError)` instead of silent dropping.

use serde::{Deserialize, Serialize};

use crate::ast::{CardTypeMask, ColorMask, StatKind, SupertypeMask, TurnStepAst};

mod atoms;
pub use atoms::*;

/// Strictly-typed effect duration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Duration {
    Instant,
    UntilEndOfTurn,
    UntilEndOfCombat,
    UntilYourNextTurn,
    UntilYourNextEndStep,
    UntilYourNextUpkeep,
    UntilEndOfNextTurn,
    UntilSourceLeaves,
    ForAsLongAs(Box<ConditionExpr>),
    ForAsLongAsExiled,
    ForTheRestOfTheGame,
    /// Duration scoped to the rest of the main game after a Magic subgame (`For the rest of the main game`).
    ForTheRestOfTheMainGame,
    Permanent,
    // --- Stage 4B Pillar 5 ---
    DuringNextTurnOf(PlayerRef),
    UntilNextTurnOf(PlayerRef),
    UntilEndOfPlayersNextTurn(PlayerRef),
    UntilPlayersNextEndStep(PlayerRef),
    UntilEndOfThatTurn,
    DuringThatCombat,
    // --- Stage 4C Final 422 ---
    UntilTurnedFaceDown(Box<SubjectRef>),
    UntilEndOfYourNextUpkeep,
    UntilPlayerCastsSpell {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    UntilRollAtMostWhileVisitingAttractions {
        player: PlayerRef,
        max_roll: u8,
    },
    UntilEndOfTurnOrAnyPlayerRolls(u8),
    UntilSourceFinishesResolving,
    WhileSpellIsResolving(Box<SubjectRef>),
    DuringNextCombatOf(PlayerRef),
    DuringAnyTurnWhenCondition(Box<ConditionExpr>),
    WhileRemainsOnTopOfLibrary(Box<SubjectRef>),
    RestOfDraftRound,
    UntilAPlayerPlaneswalks,
    /// Digital perpetual modification persisting across zone changes (`perpetually gains ...`).
    Perpetually,
    /// Unstable (`Five-Finger Discount`): scoped to the next time `player` casts `subject`.
    NextTimeCast {
        player: PlayerRef,
        subject: Box<SubjectRef>,
    },
    /// Playtest (`Squidnapper`): until `~` leaves the battlefield or the affected player pays `~`'s ransom.
    UntilSourceLeavesOrRansomPaid,
    /// Unfinity (`Killer Cosplay`): until this Equipment/Aura becomes unattached from the affected permanent.
    UntilSourceUnattached,
}

/// Typed color domain for dynamically-restricted mana production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManaColorDomain {
    CommanderColorIdentity,
    Among(Box<ObjectFilter>),
    ExiledWithSelf,
    OpponentsLandCouldProduce,
    ProducedBySubject {
        subject: Box<SubjectRef>,
        include_colorless: bool,
    },
    /// Un-set (`The Big Top`): any color that appears on `player`'s specified garment.
    OnPlayerClothing {
        player: PlayerRef,
        garment: ClothingKind,
    },
}

/// Real-world garment or clothing category referenced by Un-set attire cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClothingKind {
    Top,
    WomensClothing,
}

/// Typed mana production specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManaSpec {
    Exact(ManaCost),
    Choice(Vec<ManaCost>),
    AnyColor {
        amount: ValueExpr,
        single_color: bool,
    },
    ColorFromDomain {
        amount: ValueExpr,
        domain: ManaColorDomain,
    },
    AnyCombination {
        amount: ValueExpr,
        choices: Vec<ManaCost>,
    },
    DifferentColors(ValueExpr),
    ChosenColor(ValueExpr),
    ThatColor(ValueExpr),
    Either(Box<ManaSpec>, Box<ManaSpec>),
    Scaled {
        base: Box<ManaSpec>,
        scale: ValueExpr,
    },
    // --- Stage 4B Pillar 5 ---
    EqualToObjectManaCost(Box<SubjectRef>),
    // --- Stage 4C Final 422 ---
    CircledColors,
    LastNotedMana {
        include_amount: bool,
    },
    AnyCombinationOfSubjectColors {
        subject: Box<SubjectRef>,
        amount: ValueExpr,
    },
    DistinctColorsEach {
        count_per_color: ValueExpr,
        num_colors: u8,
    },
}

/// Typed mana spend purpose for `Spend this mana only to ...` or `Spend this mana only on ...`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManaSpendPurpose {
    CastSpells(Option<ObjectFilter>),
    CastFromZone(ZoneKind),
    ActivateAbilities(Option<ObjectFilter>),
    Foretell,
    CostsContainingX,
    CostsContainingColorless,
    AnyOf(Vec<ManaSpendPurpose>),
    // --- Stage 4B Pillar 5 ---
    GainClassLevel,
    TurnFaceUp(Option<Box<ObjectFilter>>),
    UnlockDoor,
    PayMorphCost,
    // --- Stage 4C Final 422 ---
    CastLastExiledWithSelf,
    TurnManifestedFaceUp,
    ActivateThisAbilityWithColor,
    /// Paying generic mana costs (e.g. Jegantha, the Wellspring).
    GenericManaCosts,
    /// Casting your Nth spell in a turn (`Spend this mana only to cast your second spell in a turn.`).
    CastNthSpellInTurn(u32),
    /// Paying Un-costs (`Underdome`: `Spend this mana only to pay Un-costs.`).
    PayUnCosts,
}

/// Typed mana spend restriction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManaSpendRule {
    pub only_for: bool,
    pub cast_from_zone: Option<ZoneKind>,
    pub spell_filter: Option<ObjectFilter>,
}

/// Typed copy-token exception clause (`, except it has haste`, `, except it isn't legendary`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyException {
    AddKeywords(Vec<KeywordSpec>),
    NotLegendary,
    AddTypes(CardTypeMask),
    AddAbility(Box<CompiledFaceV2>),
    HasThisAbility,
    KeepOwnName,
    EntersWithCounters {
        kind: CounterKind,
        count: ValueExpr,
        condition: Option<ConditionExpr>,
    },
    AddKeywordsConditional {
        keywords: Vec<KeywordSpec>,
        condition: ConditionExpr,
    },
    AddSupertypes {
        supertypes: SupertypeMask,
        keep_existing_types: bool,
    },
    SetColor(ColorMask),
    SetColorToLoopColor,
    KeepOwnOtherAbilities,
    SetBasePTAndTypes {
        power: Option<i32>,
        toughness: Option<i32>,
        subtypes: Vec<String>,
        types: CardTypeMask,
        keep_existing_types: bool,
    },
    // --- Stage 4B Pillar 5 ---
    RemoveSubtypes(Vec<String>),
    RemoveKeywords(Vec<KeywordSpec>),
    NoManaCost,
    SetName(String),
    SetColorWithKeep {
        colors: ColorMask,
        keep_existing: bool,
    },
    SetBasePTColorsAndTypes {
        power: Option<i32>,
        toughness: Option<i32>,
        colors: ColorMask,
        keep_existing_colors: bool,
        subtypes: Vec<String>,
        types: CardTypeMask,
        keep_existing_types: bool,
    },
    // --- Stage 4C Final 422 ---
    DontCopyColor,
    KeepSelfPowerToughness,
    HalfSourcePowerToughness {
        round_up: bool,
    },
    TotalPowerToughnessOf(Box<SubjectRef>),
    StartingLoyalty(ValueExpr),
    ConditionalExceptions {
        condition: Box<ConditionExpr>,
        exceptions: Vec<CopyException>,
    },
    EntersWithAdditionalCountersOfOtherPower,
    /// Permanent enters with additional counters equal to the same number and kinds of counters
    /// the copied permanent has on it (e.g. `Dominion Saboteur`, CR 614.1c + 707.2).
    CopyCountersFromCopied,
}

/// Non-WUBRG silver-border / un-set token color (`pink`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnColor {
    Pink,
}

fn is_empty_supertype(mask: &SupertypeMask) -> bool {
    mask.is_empty()
}

/// Typed token specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenSpec {
    Predefined(PredefinedToken),
    Creature {
        power: Option<ValueExpr>,
        toughness: Option<ValueExpr>,
        colors: ColorMask,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        un_colors: Vec<UnColor>,
        card_types: CardTypeMask,
        #[serde(default, skip_serializing_if = "is_empty_supertype")]
        supertypes: SupertypeMask,
        subtypes: Vec<String>,
        keywords: Vec<KeywordSpec>,
        abilities: Vec<CompiledFaceV2>,
        /// Explicit custom token name (CR 111.4), e.g. `Avacyn`, `Koma's Coil`, `Volo's Journal`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default)]
        chosen_color: bool,
        #[serde(default)]
        chosen_creature_type: bool,
        /// Unfinity (`Goblin Cruciverbalist`): token name chosen from a fixed list (e.g. `A, E, I, O, or U`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        name_choices: Vec<String>,
    },
    CopyOf {
        source: Box<SubjectRef>,
        exceptions: Vec<CopyException>,
    },
}

/// Well-known MTG predefined tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PredefinedToken {
    Treasure,
    Clue,
    Food,
    Blood,
    Map,
    Powerstone,
    Shard,
    Lander,
    Junk,
    Gold,
    Incubator,
    Role,
    Walker,
    Mutagen,
    WickedRole,
    MonsterRole,
    RoyalRole,
    SorcererRole,
    CursedRole,
    YoungHeroRole,
    VirtuousRole,
    Tarmogoyf,
    Heartwood,
    Vibranium,
    Mutavault,
    // --- Stage 4C Final 422 ---
    Gingerbrute,
    SpellgorgerWeird,
    GiantBadger,
    BlackLotus,
    FerozsBan,
    ScrybSprites,
    BaneslayerAngel,
    AkromaAngelOfWrath,
    LordOfThePit,
    /// `Second City`: Food artifact token with `{3}, {T}, Sacrifice this token: You gain 3 life and draw a card.`
    DeepDishPizza,
    /// Playtest (`Waste Land`): Wastes land token with `{T}: Add {C}.`
    Wastes,
    /// Playtest (`Dwarven Confluencer`): Mana Confluence land token.
    ManaConfluence,
    /// Playtest (`Questing Cosplayer`): Questing Role Aura token.
    QuestingRole,
    /// Playtest (`Map to Lorthos's Temple`): Lorthos, the Tidemaker token.
    LorthosTheTidemaker,
}

/// Typed cost atom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cost {
    Mana(ManaCost),
    ScaledMana {
        base: ManaCost,
        scale: ValueExpr,
    },
    TapSelf,
    UntapSelf,
    SkipNextTurn,
    PayLife(ValueExpr),
    PayEnergy(ValueExpr),
    SacrificeSelf,
    Sacrifice {
        count: ValueExpr,
        filter: ObjectFilter,
    },
    Discard {
        count: ValueExpr,
        filter: Option<ObjectFilter>,
        random: bool,
    },
    DiscardHand,
    ExileSelf,
    ExileGrantingSource,
    ExileSelfFromGraveyard,
    ExileSelfFromHand,
    PutSelfFromGraveyard {
        dest: ZoneDest,
    },
    Exile {
        count: ValueExpr,
        filter: ObjectFilter,
        from: Vec<ZoneRef>,
    },
    TapUntapped {
        count: ValueExpr,
        filter: ObjectFilter,
    },
    ReturnToHand {
        subject: SubjectRef,
    },
    PutCounters {
        kind: CounterKind,
        count: ValueExpr,
        subject: SubjectRef,
    },
    RemoveCounters {
        kind: CounterKind,
        count: ValueExpr,
        subject: Option<SubjectRef>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        all: bool,
    },
    Mill(ValueExpr),
    RevealFromHand {
        count: ValueExpr,
        filter: ObjectFilter,
    },
    ExertSelf,
    CollectEvidence(ValueExpr),
    ExileTop {
        zone: ZoneRef,
        count: ValueExpr,
    },
    UnattachSelf,
    Blight(ValueExpr),
    Waterbend(ManaCost),
    PutZone {
        subject: SubjectRef,
        dest: ZoneDest,
    },
    ChooseObject(SubjectRef),
    ChooseKeyword(Vec<KeywordKind>),
    Forage,
    PayAnyAmountLife,
    PayAnyAmountMana,
    UntapTapped {
        count: ValueExpr,
        filter: ObjectFilter,
    },
    RemoveEitherCounter {
        kind1: CounterKind,
        kind2: CounterKind,
        subject: Option<SubjectRef>,
    },
    Behold(ObjectFilter),
    RevealChosenPlayer,
    UnattachEquipment,
    Or(Box<Cost>, Box<Cost>),
    // --- Stage 4B Pillar 5 ---
    ExileTopMatching {
        zone: ZoneRef,
        filter: ObjectFilter,
        count: ValueExpr,
    },
    PayObjectManaCost {
        subject: SubjectRef,
        reduction: Option<ManaCost>,
    },
    RollDie {
        sides: u8,
        count: u8,
    },
    ChooseCharacteristic(CharacteristicKind),
    ChooseColorFrom(ColorMask),
    BeholdCount {
        count: ValueExpr,
        filter: ObjectFilter,
    },
    DiscardSelf,
    PayCostAnyNumberOfTimes(Box<Cost>),
    PayCostUpToTimes {
        cost: Box<Cost>,
        max: u8,
    },
    // --- Stage 4C Final 422 ---
    HavePlayerGainLife {
        player: PlayerRef,
        amount: ValueExpr,
    },
    /// Unsanctioned (`Acornelia, Fashionable Filcher`): pay `{A}` acorn counters (`Pay X {A}`).
    PayAcorn(ValueExpr),
    /// Unfinity (`Main Event Horizon`): choose one of the given alphabetical letter ranges (e.g. `A..=M` or `N..=Z`).
    ChooseLetterRange {
        ranges: Vec<(char, char)>,
    },
    /// Unstable (`Socketed Sprocketer`): uninstall a specific die result (e.g. `6`) from this permanent.
    UninstallDieResult {
        value: u8,
    },
    /// Playtest (`Gold Mine`): mark one of the source permanent's unmarked checklist nodes.
    MarkUnmarkedNodeOfSelf,
    /// Un-set (`Magic Word`, `Infernal Spawn of Evil`, `Moniker Mage`, `Bad Ass`, `I'm Rubber, You're Glue`, `Toy Boat`):
    /// perform a vocal/spoken action as a cost.
    VocalAction(VocalActionSpec),
    /// Unglued (`Clay Pigeon`): throw `object` into the air at least `min_height_feet` feet above your head (optionally while seated).
    ThrowIntoAir {
        object: Box<SubjectRef>,
        min_height_feet: u32,
        while_seated: bool,
    },
    /// Un-set (`Collector Protector`, `Knight of the Hokey Pokey`, `Mesa Chicken`, `Pietra, Crafter of Clowns`, `Urza's Contact Lenses`):
    /// perform a physical or social tabletop action as a cost.
    PhysicalTabletopAction(PhysicalCostAction),
    /// Unfinity (`Pie-Eating Contest`): gobble `amount` (take a bite of food or sacrifice a Food token).
    Gobble(ValueExpr),
}

/// Typed physical or social tabletop action paid as an activation cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalCostAction {
    GiveOpponentNonlandOutsideCard,
    DoTheHokeyPokey,
    StandUp,
    FlapYourArms,
    CluckLikeAChicken,
    TellUniqueJokeToBystander,
    ClapHandsTwice,
}

/// Manner in which a spoken phrase must be delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VocalManner {
    Quickly,
    InARobotVoice,
}

/// Structured vocal or spoken action used in costs, effects, and `unless` clauses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VocalActionSpec {
    /// Say a specific literal phrase (optionally in a specific manner).
    SayPhrase {
        phrase: String,
        manner: Option<VocalManner>,
    },
    /// Say or whisper the chosen word (`Magic Word`).
    SayChosenWord { whispered: bool },
    /// Say the chosen sentence (`Loose Lips`).
    SayChosenSentence,
    /// Say the flavor text on `subject` (`Carnivorous Death-Parrot`).
    SayFlavorText { subject: Box<SubjectRef> },
    /// Say a player's middle name (`Moniker Mage`).
    SayMiddleName { of_player: PlayerRef },
    /// Scream a phrase at the top of your lungs (`Red-Hot Hottie`).
    ScreamPhrase { phrase: String },
    /// Growl (`Bad Ass`).
    Growl,
    /// Apologize (`An Incident Has Occurred`).
    Apologize,
    /// Compliment a player (`Chivalrous Chevalier`, `Miss Demeanor`).
    Compliment {
        player: PlayerRef,
        on_game_play: bool,
    },
    /// Insult an object (`Mother of Goons`).
    Insult { subject: Box<SubjectRef> },
}

/// Specific combat sub-step for timing restrictions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatStepKind {
    DeclareAttackers,
    DeclareBlockers,
    CombatDamage,
}

/// Typed activation/cast timing restriction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivationRestriction {
    AsSorcery,
    AsInstant,
    DuringYourTurn,
    DuringYourUpkeep,
    DuringCombat,
    DuringEndOfCombat,
    BeforeCombat,
    DuringCombatBeforeBlockers,
    BeforeAttackers,
    OnceEachTurn,
    Boast,
    MaxTimesPerTurn(u8),
    Once,
    PowerUp,
    OnlyIf(Box<ConditionExpr>),
    AllowedPlayer(PlayerRef),
    ControlledContinuously,
    DuringCombatStep(CombatStepKind),
    // --- Stage 4C Final 422 ---
    Or(Box<ActivationRestriction>, Box<ActivationRestriction>),
    /// Unsanctioned (`Syr Cadian, Knight Owl`): `Activate only from sunrise to sunset` / `from sunset to sunrise`.
    TimeOfDay {
        from_sunrise_to_sunset: bool,
    },
    /// Unstable (`Shellephant`): may be activated while the source is in any zone.
    AnyZone,
    /// Unhinged (`_____`): may be activated anywhere, anytime.
    AnywhereAnytime,
}

/// Typed life adjustment kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifeOp {
    Gain,
    Lose,
    Set,
}

/// Typed zone operation kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneOpKind {
    Move,
    /// All-or-nothing move of an exact number of cards (`Place exactly two cards named ...`).
    MoveExact,
    Destroy {
        can_regenerate: bool,
    },
    Exile {
        face_down: bool,
        counters: Option<(CounterKind, ValueExpr)>,
    },
    /// CR 614.1a / 608.2n: Exile a resolving spell instead of putting it into a graveyard as it resolves.
    ExileOnResolve,
    Sacrifice,
    Discard {
        hand: bool,
        random: bool,
    },
    /// Shared-team / collective discard of a total number of cards (`discard a total of two cards`).
    DiscardTotal {
        random: bool,
    },
    /// CR 407: Move card(s) to the ante zone (`ante the top card of their library`).
    Ante,
    Draw,
    Mill,
    SearchLibrary {
        reveal: bool,
        shuffle: bool,
        exact: bool,
    },
    Shuffle,
    /// Playtest (`Plant a Sapling`): shuffle into library transformed.
    ShuffleTransformed,
    LookTop {
        reveal: bool,
    },
    LookAt,
    Reveal,
    CounterSpell {
        unless_pay: Option<Box<Cost>>,
    },
    SeparateIntoPiles {
        pile_count: u8,
        face_down_piles: u8,
    },
    ChoosePile,
    ExileUntilReveal {
        filter: Box<ObjectFilter>,
    },
}

/// Zero-argument state transition actions on an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectStateAction {
    Transform,
    TurnFaceUp,
    TurnFaceDown,
    Flip,
    Goad,
    Regenerate,
    DoesntUntapNextUntap,
    MustAttackEachCombat,
    Exert,
    Suspect,
    Detain,
    PhaseOut,
    Prepare,
    /// Assimilate keyword action: put a card onto the battlefield under your control with a +1/+1
    /// counter (or gain control of a permanent and put a +1/+1 counter on it); it's a Borg artifact
    /// creature and loses all other creature types.
    Assimilate,
    AssignsNoCombatDamage,
    SwitchPowerAndToughness,
    RemoveFromCombat,
    PutSticker,
    // --- Stage 4B Pillar 5 ---
    BecomeSaddled,
    BecomeUnprepared,
    BecomeUnblocked,
    BecomeBlocked,
    NoLongerSuspected,
    NoLongerSnow,
    UnlockDoor,
    RemoveFromEquipmentType,
    LockOrUnlockDoor,
    BecomeSnow,
    RemoveAllMarkedDamage,
    AdaptIgnoringCounters,
    PreventDestruction,
    // --- Stage 4C Final 422 ---
    Harness,
    PhaseIn,
    NoLongerGoaded,
    /// CR 701.26: Abandon an ongoing scheme (turn it face down and put it on the bottom of its owner's scheme deck).
    Abandon,
    /// Unstable (`Very Cryptic Command`): turn over a nontoken creature (flip/transform/turn face down).
    TurnOver,
}

/// Scaled keyword actions applied to an object (`Adapt N`, `Monstrosity N`, `Endure N`, `Explore N`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectKeywordAction {
    Adapt,
    Monstrosity,
    Endure,
    Explore,
}

/// Typed object mutation kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectMutation {
    Tap,
    Untap,
    ModifyPT {
        power: PtDelta,
        toughness: PtDelta,
        scale: Option<Box<ValueExpr>>,
    },
    SetDynamicBasePT {
        power: ValueExpr,
        toughness: ValueExpr,
        add_types: CardTypeMask,
        keep_existing_types: bool,
    },
    GrantKeywords(Vec<KeywordSpec>),
    RemoveKeywords(Vec<KeywordSpec>),
    RemoveAllAbilities,
    /// Unstable (`Modular Monstrosity`): loses all keyword abilities.
    RemoveAllKeywordAbilities,
    GrantAbility(Box<CompiledFaceV2>),
    PutCounters {
        kind: CounterKind,
        count: ValueExpr,
    },
    PutUpToCounters {
        kind: CounterKind,
        count: ValueExpr,
    },
    RemoveCounters {
        kind: CounterKind,
        count: Option<ValueExpr>,
        all: bool,
    },
    MoveCounters {
        from: Box<SubjectRef>,
        to: Box<SubjectRef>,
        kind: CounterKind,
        /// Number of counters to move, or `None` to move all matching counters (or any number when `any_number` is true).
        count: Option<ValueExpr>,
        /// True for "move any number of [kind] counters from X onto Y" (e.g. Forgotten Ancient, Bioshift).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        any_number: bool,
    },
    DistributeCounters {
        kind: CounterKind,
        count: ValueExpr,
        up_to: bool,
    },
    DoubleCounters {
        kind: Option<CounterKind>,
    },
    DoubleStat {
        power: bool,
        toughness: bool,
    },
    ScaleStat {
        power: bool,
        toughness: bool,
        factor: i8,
    },
    BecomeCopy {
        source: Box<SubjectRef>,
        exceptions: Vec<CopyException>,
    },
    BecomeColors {
        colors: ColorMask,
        keep_existing_colors: bool,
    },
    BecomeCreatureTypes {
        subtypes: Vec<String>,
        add_types: CardTypeMask,
        keep_existing_types: bool,
        base_pt: Option<(i32, i32)>,
        keywords: Vec<KeywordSpec>,
    },
    BecomeChosen(CharacteristicKind),
    GainControl {
        controller: PlayerRef,
    },
    AttachTo(Box<SubjectRef>),
    Unattach,
    ApplyRule(RuleRestrictionKind),
    CantBeRegenerated,
    StateAction(ObjectStateAction),
    KeywordAction {
        kind: ObjectKeywordAction,
        amount: ValueExpr,
    },
    CanBlockAdditional(u8),
    Fight(Box<SubjectRef>),
    RetainTypes(CardTypeMask),
    MustBlockThisTurn(Option<Box<SubjectRef>>),
    ChangeText(CharacteristicKind),
    RetargetTo(Box<SubjectRef>),
    // --- Stage 4B Pillar 5 ---
    RemoveSubtypes(Vec<String>),
    // --- Stage 4C Final 422 ---
    TripleStat {
        power: bool,
        toughness: bool,
    },
    PhaseOutUntil(Duration),
    LoseQuotedAbility(Box<CompiledFaceV2>),
    LoseAllBandsWithOther,
    ModifyBasePTFromModalChoice,
    PutSticker {
        kind: StickerKind,
        free: bool,
        max_ticket_cost: Option<ValueExpr>,
    },
    DistributeStickers {
        kind: StickerKind,
        max_count: u8,
        up_to: bool,
    },
    MoveCounterOfEachMissingKind {
        from: Box<SubjectRef>,
        not_on: Option<Box<SubjectRef>>,
    },
    MoveAnyNumberCounters {
        from: Box<SubjectRef>,
        to: Box<SubjectRef>,
        min_count: u8,
    },
    RemoveChosenCounter,
    AddChosenCounter,
    BecomeFoodArtifactWithAbility(Box<CompiledFaceV2>),
    SetBasePTFromStickers {
        power: Box<ValueExpr>,
        toughness: Box<ValueExpr>,
    },
    StopBlockingAndBlockOther {
        old: Option<Box<SubjectRef>>,
        new_target: Box<SubjectRef>,
    },
    BlockCreaturesOtherWasBlocking {
        creatures: Box<SubjectRef>,
    },
    AttackingTarget(Box<SubjectRef>),
    MustAttackTarget(Box<SubjectRef>),
    BecomeTypeOfSecondChosen,
    GainAbilityFromChosenAndLose {
        from: Box<SubjectRef>,
        to: Box<SubjectRef>,
    },
    EnterAsNonAuraEnchantment,
    EnterWithNotedCounters,
    ToggleTapUntapAll(Box<ObjectFilter>),
    GainIndicatedAbilityFromDieTable,
    BecomeCopyOfOriginalSpellOnStack,
    GainThatAbility,
    Connive(ValueExpr),
    /// Unstable: A permanent assembles one or more Contraptions (`it assembles a Contraption`).
    AssembleContraptions {
        count: ValueExpr,
    },
    /// Unstable: Reassemble a Contraption onto a sprocket (`Reassemble target Contraption`).
    ReassembleContraption {
        assembler: Option<Box<SubjectRef>>,
    },
    /// Unhinged (`Brushstroke Paintermage`): change a permanent's artist credit.
    SetArtist {
        artist: ArtistSpec,
    },
    /// Playtest (`Transcantation`): subject becomes a copy of the named card (e.g. `Lightning Bolt`).
    BecomeCopyOfNamedCard {
        card_name: String,
    },
    /// Playtest (`You're in Command`): subject becomes `player`'s commander.
    BecomeCommander(PlayerRef),
    /// Playtest (`Interplanar Brushwagg`): subject also attacks the player or planeswalker `reference` is attacking.
    AlsoAttackSameTargetAs(Box<SubjectRef>),
    /// Unfinity (`Log Flume`): creatures jump in a log together (must all be blocked together; your spells/abilities targeting one target all).
    JumpInALog,
    /// Playtest (`Blurry Visionary`): combined cards become a modal double-faced card.
    BecomeModalDoubleFacedCard,
    /// Unhinged (`_____`): card's name becomes the card name of your choice.
    BecomeChosenCardName,
    /// Unfinity (`Standard Procedure`): object becomes the chosen card.
    BecomeChosenCard,
    /// Unhinged (`Greater Morphling`): permanent becomes the colors of your choice.
    BecomeColorsOfChoice,
    /// CR 105.4 (`Quickchange`, `Prismwake Merrow`): permanent becomes the color or colors of your
    /// choice (any nonempty subset of the five MTG colors).
    BecomeColorOrColorsOfChoice {
        keep_existing_colors: bool,
    },
    /// Unhinged (`Greater Morphling`): permanent's expansion symbol becomes the symbol of your choice.
    BecomeExpansionSymbolOfChoice,
}

/// Zero-argument player keyword actions and game-state rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerActionKind {
    Proliferate,
    /// CR 701.54a: For each suspended card you own and each permanent you control with
    /// a time counter on it, add a time counter, remove a time counter, or leave unchanged.
    TimeTravel,
    Populate,
    Manifest,
    ManifestDread,
    VentureIntoDungeon,
    VentureIntoUndercity,
    RingTemptsYou,
    Forage,
    FlipCoin,
    Learn,
    Clash,
    BecomeMonarch,
    ExtraTurn,
    SkipNextTurn,
    WinGame,
    LoseGame,
    TakeInitiative,
    OpenAttraction,
    KeepManaAcrossSteps,
    RepeatProcessOnce,
    Recruit,
    FlashbackCostEqualsManaCost,
    SpendManaAsAnyColor,
    SpendManaAsAnyType,
    NoMaxHandSize,
    ChooseSameModeMultiple,
    XCantBeZero,
    LifeTotalCantChange,
    // --- Stage 4B Pillar 5 ---
    LoseAllUnspentMana,
    ForceActivateAllLandManaAbilities,
    IgnoreThisEffect,
    DoubleAllUnspentMana,
    ReverseTurnOrder,
    RollAgain,
    DoTheSame,
    AddManaLostThisWay,
    EndCombatPhase,
    BecomeNight,
    BecomeDay,
    ChooseHowPlayersVote,
    // --- Stage 4C Final 422 ---
    Planeswalk,
    ChaosEnsues,
    RollPlanarDie,
    RollToVisitAttractions,
    ClaimAttractionPrize,
    DoubleVariableX,
    SetVariableX(u32),
    DoubleLifeStakesWithEachFlip,
    DecideWhetherToFlipAgain,
    TargetsRemainUnchanged,
    RerollStoredResults,
    HideAtLeastOneItem,
    RevealChoicesSimultaneously,
    DetermineHighestAndLowest,
    DraftAdditionalCard,
    RemoveFromDraftFaceDown,
    RemoveFromDraftFaceUp,
    AddBoosterPackToDraft,
    DraftEntireBoosterPack,
    PassNextBoosterWithoutDrafting,
    OfferCardInPoolExchange,
    AcceptOneOffer,
    CircleTwoColors,
    /// Unglued (`Jack-in-the-Mox`, `Urza's Science Fair Project`): apply the die-roll table result indicated by the roll.
    ApplyIndicatedDieTableResult,
    /// Playtest (`Puresteel Angel`): the player loses this emblem.
    LoseSelfEmblem,
    /// Playtest (`All-Star Kicker`): a team passes the ball (one teammate gives a permanent or card in hand to another teammate).
    PassTheBall,
}

/// Scaled numeric player keyword actions (`Scry N`, `Surveil N`, `Investigate N`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScaledPlayerAction {
    Scry,
    Surveil,
    Investigate,
    Connive,
    Incubate,
    Discover,
    Bolster,
    Support,
    Fateseal,
    CollectEvidence,
    Earthbend,
    Blight,
}

/// Typed mana spending or retention rule applied to a player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManaRuleKind {
    SpendRestriction(ManaSpendRule),
    SpendPurpose(ManaSpendPurpose),
    SpendForbidden(ManaSpendPurpose),
    SpendOnlyColorOnX(ColorMask),
    KeepColorAcrossSteps(ColorMask),
}

/// Typed player mutation kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerMutation {
    AddMana(ManaSpec),
    ManaRule(ManaRuleKind),
    AddManaSpendRider {
        spell_filter: ObjectFilter,
        rider: Vec<Effect>,
    },
    GainCounters {
        kind: CounterKind,
        count: ValueExpr,
    },
    Action(PlayerActionKind),
    ScaledAction {
        kind: ScaledPlayerAction,
        amount: ValueExpr,
    },
    Amass {
        subtype: String,
        amount: ValueExpr,
    },
    Retarget {
        subject: Box<SubjectRef>,
        new_target: Option<Box<SubjectRef>>,
    },
    RetargetAtRandom {
        subject: Box<SubjectRef>,
    },
    RollDie {
        sides: u8,
        count: u8,
    },
    SkipNextStep(TurnStepAst),
    AdditionalLandPlay(u8),
    AdditionalCombat {
        followed_by_main: bool,
    },
    PayCost(Cost),
    GrantPlayPermission {
        cast_only: bool,
        subject: Box<SubjectRef>,
        free: bool,
    },
    CreateEmblem(Box<CompiledFaceV2>),
    Empower {
        planeswalker: String,
        amount: ValueExpr,
    },
    Behold(ObjectFilter),
    XMaxBound(ValueExpr),
    GameIsDraw,
    // --- Stage 4C Final 422 ---
    OpenAttractions(ValueExpr),
    ReduceSpeed {
        amount: ValueExpr,
        floor: u8,
    },
    StartSpeedIfNone,
    AdjustLoyaltyInline(LoyaltyDelta),
    NoteCharacteristic(NoteKind),
    RollDieAndIgnore {
        sides: u8,
        count: ValueExpr,
        keep_highest_only: bool,
        ignore_lowest: bool,
        subtract: Option<Box<ValueExpr>>,
    },
    RollDieAndStore {
        sides: u8,
        count: ValueExpr,
        target: Box<SubjectRef>,
    },
    ChooseFromNamedOptions {
        options: Vec<String>,
        secret: bool,
        unique_not_chosen: bool,
    },
    /// Choose a card name constrained by an object filter (e.g. `a legendary creature card name with the same mana value as that card`).
    ChooseFilteredCardName {
        filter: Box<ObjectFilter>,
    },
    GuessCardNameOnDraft {
        drafter: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    GuessNumberChosen,
    RedistributeLifeTotals,
    RepeatProcessSameWay {
        actions: Vec<SameWayKind>,
    },
    PayLifeAnyTimeAsManaAbility {
        life: u16,
        add: ManaCost,
    },
    PayCostAnyTimeAsInstant {
        cost: Box<Cost>,
    },
    ActivateLoyaltyAsThoughUnactivated(Box<SubjectRef>),
    PaySuspendCostInsteadOfManaCost,
    PlayFromOtherGraveyardsAsOwn,
    ControlPlayerDuring {
        target: PlayerRef,
        duration: Duration,
    },
    PlaysChosenCardIfAble,
    DivideCreaturesIntoLabeledPiles {
        filter: Box<ObjectFilter>,
        labels: Vec<String>,
    },
    ChooseOneOfTwoPiles {
        filter: Box<ObjectFilter>,
        only_chosen_can_block: bool,
    },
    TurnChosenPileFaceUp,
    ChooseOpponentControlsPermanentRotate(Box<ObjectFilter>),
    ChooseCreaturesOneAtATimeUntilAllChosen(Box<ObjectFilter>),
    BalanceKeepFewest {
        filter: Box<ObjectFilter>,
    },
    ChooseWhichCreaturesAttack,
    LookAtDraftPackOrNextCard(DraftLookTarget),
    RerollDiceWithCost {
        cost: Box<Cost>,
        once_each_turn: bool,
        your_turn_only: bool,
    },
    SkipEachInstanceOfChosenStepOrPhase,
    CountColors(Box<SubjectRef>),
    RepeatProcessForKeywords(Vec<KeywordKind>),
    PutLastLookedCardsOnTopInAnyOrder,
    CastFaceDownAsCreatureWithoutPaying {
        subject: Box<SubjectRef>,
        power: i32,
        toughness: i32,
        turn_up_replacement: bool,
    },
    BidLife {
        target: Option<Box<SubjectRef>>,
        initial_any_number: bool,
    },
    CreateCopyOfCardWithName {
        noted: bool,
        cast_free: bool,
    },
    ExchangeDieResultWithBaseStat {
        subject: Box<SubjectRef>,
        stat: StatKind,
    },
    DoTheSameWith(Box<SubjectRef>),
    LifePayMaxBound(ValueExpr),
    /// CR 701.25 / CR 904: Set one or more schemes in motion (or repeat a referenced scheme).
    SetSchemesInMotion {
        count: ValueExpr,
        repeat_subject: Option<Box<SubjectRef>>,
        again: bool,
    },
    /// CR 701.24 / CR 901: Planeswalk to a specific plane or planes (`Norn's Seedcore`, `Spatial Merging`).
    PlaneswalkTo {
        destination: Box<SubjectRef>,
        keep_current_planes: bool,
        simultaneous: bool,
    },
    /// CR 901: Trigger chaos abilities on specific plane card(s) (`The Fertile Lands of Saulvinia`, `Pools of Becoming`).
    TriggerChaosOn {
        target: Box<SubjectRef>,
    },
    /// Swap a player's last named choice between two options (`Two Streams Facility`).
    SwapNamedChoice {
        first: String,
        second: String,
    },
    /// CR 702.179: Increase a player's speed by the given amount (`Start Your Engines!`).
    IncreaseSpeed(ValueExpr),
    /// Unstable: Put the top card(s) of your Contraption deck face up onto your sprockets (`Assemble X Contraptions`).
    AssembleContraptions {
        count: ValueExpr,
    },
    /// Choose a random Magic card name matching a filter (`Discord, Lord of Disharmony`).
    ChooseRandomCardName {
        filter: Box<ObjectFilter>,
    },
    /// Draw card(s) from another player's library (`Very Cryptic Command`: `Draw a card from an opponent's library`).
    DrawFromLibrary {
        count: ValueExpr,
        library_owner: PlayerRef,
    },
    /// Choose an additional mode for a modal spell (`Your Wish Is My Command`).
    ChooseAdditionalMode,
    /// Unfinity (`Sole Performer`): add `{T}` tap symbols that can be spent to pay `{T}` activation costs.
    AddTapSymbols(u8),
    /// Unstable (`Clocknapper`): steal the chosen phase from `target_player` during their next turn.
    StealPhaseNextTurn {
        target_player: PlayerRef,
    },
    /// Playtest (`Puresteel Angel`): player loses all counters of the specified kind (e.g. poison counters).
    LoseAllCounters(CounterKind),
    /// Unhinged (`Stone-Cold Basilisk`): player is turned to stone (can't attack, block, cast spells, or activate abilities).
    TurnedToStone,
    /// Unstable (`Sly Spy`): player loses a finger (cannot roll dice or touch cards with it).
    LoseFinger,
}

/// Typed draft look-at target for `PlayerMutation::LookAtDraftPackOrNextCard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftLookTarget {
    UnopenedOrUnviewedPack,
    NextCardFromThisPack,
    NextCardByChosenPlayer,
}

/// Typed characteristic noted during resolution or draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteKind {
    LifeTotal,
    CardName,
    CreatureTypes,
    NumberAndKindOfCounters,
    ManaTypeSpent,
    ManaTypeAndAmountSpent,
    CardsDraftedThisRound,
    PlayerWhoPassed,
    UnnotedCreatureType,
}

/// Typed repeated-symmetry action for `Balance` / `Juxtapose` `the same way`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SameWayKind {
    DiscardCards,
    SacrificeCreatures,
    ExchangeArtifacts,
    ExchangeFilter(CardTypeMask),
}

/// Typed modal choice count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChoiceCount {
    Exact(u8),
    UpTo(u8),
    OneOrBoth,
    OneOrMore,
    VariableX,
    AnyNumber,
    UniqueOne,
    UniqueOnePerTurn,
    Repeatable(u8),
    RepeatableX,
    OneOrBothWithCommander,
    // --- Stage 4B Pillar 5 ---
    RandomOne,
    Random(u8),
    UpToX,
    UpToThatMany,
    UniqueOneNotChosen,
    RepeatableUpTo(u8),
    RepeatableUpToX,
    EachModeDifferentPlayer {
        min: u8,
        max: Option<u8>,
        up_to: bool,
    },
}

/// Typed characteristic choice category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CharacteristicKind {
    CreatureType,
    CardType,
    CardTypeFrom(crate::ast::CardTypeMask),
    Color,
    CardName,
    NonlandCardName,
    BasicLandType,
    BasicLandTypes(u8),
    OddOrEven,
    BinaryMode,
    Number,
    LandType,
    ColorWord,
    NonbasicLandCardName,
    // --- Stage 4B Pillar 5 ---
    CreatureCardName,
    NonbasicLandType,
    Direction,
    PlaneswalkerType,
    ArtifactCardName,
    EnchantmentCardName,
    InstantOrSorceryCardName,
    LandCardName,
    PermanentType,
    NonartifactNonlandCardName,
    // --- Stage 4C Final 422 ---
    Letter,
    Word,
    NumberInRange {
        min: u8,
        max: u8,
        #[serde(default)]
        exclude_previously_chosen: bool,
    },
    NumberAtLeast(u8),
    NumberAtMost(u8),
    /// Inclusive integer range, optionally chosen at random (e.g. Tibalt's Trickery:
    /// "Choose 1, 2, or 3 at random").
    NumberRange {
        min: i32,
        max: i32,
        #[serde(default)]
        random: bool,
    },
    Artist,
    Watermark,
    Rarity,
    Border,
    /// Unstable (`By Gnome Means`): any kind of counter a printed card refers to.
    PrintedCounterKind,
    /// Playtest (`Pithing Spyglass`): a keyword ability or ability word.
    KeywordOrAbilityWord,
    /// Unfinity (`Decisions, Decisions`): a consonant letter.
    Consonant,
    /// Unstable (`Clocknapper`): one of the five turn phases (beginning, first main, combat, postcombat main, ending).
    TurnPhase,
    /// Any card name except a basic land, including nonland cards.
    CardNameExceptBasicLand,
}

/// One mode in a modal spell/ability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModalMode {
    pub body: Vec<Effect>,
}

/// One mode in a Spree spell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpreeMode {
    pub cost: Vec<Cost>,
    pub body: Vec<Effect>,
}

/// Typed interactive choice kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChoiceKind {
    Modal {
        count: ChoiceCount,
        modes: Vec<ModalMode>,
    },
    Spree {
        modes: Vec<SpreeMode>,
    },
    VillainousChoice {
        options: Vec<Vec<Effect>>,
    },
    ChooseBranch(Vec<Vec<Effect>>),
    ChooseCharacteristic(CharacteristicKind),
    ChooseObject(SubjectRef),
    ChoosePlayerAtRandom(PlayerRef),
    ChooseColorsFromLands(PlayerRef),
    ChooseKeywordAndGrant {
        subject: SubjectRef,
        keywords: Vec<KeywordSpec>,
        duration: Duration,
    },
    // --- Stage 4B Pillar 5 ---
    ChooseCounterFromList {
        subject: SubjectRef,
        kinds: Vec<CounterKind>,
    },
    /// Choose a counter kind currently present on an object matching `SubjectRef`
    /// (e.g. Aven Courier: "choose a counter on a permanent you control").
    ChooseCounterOn(SubjectRef),
    /// Choose a counter kind at random from `kinds` that `subject` does not yet have
    /// (e.g. Crystalline Giant).
    ChooseRandomMissingCounter {
        subject: SubjectRef,
        kinds: Vec<CounterKind>,
    },
    ChooseAbilitiesFromList {
        count: u8,
        keywords: Vec<KeywordSpec>,
    },
    ModalConditionalUpgrade {
        base: u8,
        upgraded: u8,
        alt_chooser: Option<PlayerRef>,
        alt_optional: bool,
        condition: Box<ConditionExpr>,
        modes: Vec<ModalMode>,
    },
    ChooseColorOfFilter(Box<ObjectFilter>),
    ChooseNumberWithMin(u8),
    ChooseSharedCardTypeAmongCraftCards {
        min_cards: u8,
    },
    /// Choose one of a fixed list of named mode options (e.g., `choose Khans or Dragons`).
    ChooseNamedOptions(Vec<String>),
    /// Choose between `min` and `max` objects matching `filter` (e.g. `chooses one or two creatures they control`).
    ChooseObjectsRange {
        min: u8,
        max: u8,
        filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Persecute Artist`): choose an artist other than a named artist.
    ChooseArtistExcluding(String),
    /// Unstable (`Ineffable Blessing`): choose one of a restricted set of card borders.
    ChooseBorderFrom(Vec<CardBorder>),
}

/// Typed iteration domain for `Effect::ForEach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForEachDomain {
    Player(PlayerRef),
    PlayersMatching(Box<SubjectRef>),
    EachPlayerWhoCant(PlayerRef),
    /// Players matching `player` who did not perform `prior_action` during this resolution
    /// (e.g. `each opponent who didn't sacrifice a creature discards two cards`).
    EachPlayerWhoDidnt {
        player: PlayerRef,
        prior_action: Vec<Effect>,
    },
    EachPlayerWhoDidntMoveMatching {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Each player matching `base` except `excluded` (e.g. `Each player except that creature's controller`).
    EachPlayerExcept {
        base: PlayerRef,
        excluded: PlayerRef,
    },
    EachPlayerWhoDoes(PlayerRef),
    GraveyardWith(Box<ObjectFilter>),
    Object(Box<ObjectFilter>),
    ColorAmong(Box<ObjectFilter>),
    ColorsOfSubject(Box<SubjectRef>),
    CardType,
    Count(ValueExpr),
    EachUnitOfValue(ValueExpr),
    EachOpponentWithCondition(ConditionExpr),
    // --- Stage 4B Pillar 5 ---
    VoteFor(String),
    VoteReceived(Box<SubjectRef>),
    DieResultValue(u8),
    DieResultParity {
        odd: bool,
    },
    DistinctDieResult,
    ColorPair,
    ColoredManaSymbolIn(Box<SubjectRef>),
    CoinFlipOutcome {
        won: bool,
    },
    CardMovedToZoneThisWay {
        player: Option<PlayerRef>,
        zone: ZoneRef,
        library_pos: Option<LibraryPosition>,
        manifested: bool,
    },
    PlayerBeingAttacked {
        opponents_only: bool,
    },
    CounterPutThisTurn {
        kind: CounterKind,
        filter: Box<ObjectFilter>,
    },
    TargetObjects {
        count: TargetCount,
        filter: Box<ObjectFilter>,
    },
    NonlandCardType,
    CardTypeAmong(Box<ObjectFilter>),
    AdditionalManaPaid(ManaCost),
    KindOfCounterOn(Box<SubjectRef>),
    BasicLandTypeAmong(Box<ObjectFilter>),
    // --- Stage 4C Final 422 ---
    PermanentType,
    DifferentPowerAmong(Box<ObjectFilter>),
    ExcessOverYourFilter {
        target_player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    PlayerWhoChoseOption(String),
    OpponentWhoDidntDiscard {
        count: u8,
        filter: Box<ObjectFilter>,
    },
    CardLessThanDrawn {
        limit: u8,
    },
    ColoredManaSymbolInSubjectCost {
        color: Option<ColorMask>,
        subject: Box<SubjectRef>,
    },
    ManaGroupSpentToCastSpell(ManaCost),
    OtherDieResult,
    ManaInActivationCost,
    CreatureWithVotes,
}

/// Step owner for step-based triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepOwner {
    Next,
    NextThisTurn,
    NextTurn,
    YourNext,
    Your,
    Each,
    The,
    EachPlayer,
    EachOpponent,
    /// Plural opponent team possessive (`your opponents' end step`), triggering once per shared team step.
    YourOpponents,
    EachOtherPlayer,
    ThatPlayer,
    DefendingPlayer,
    EnchantedController,
    ChosenPlayer,
    ThatCombat,
    ThatTurn,
    /// Named PvE challenge-deck opponent's step (`the Hydra's end step`, `the Horde's first main phase`).
    ChallengeDeck(ChallengeDeckPlayer),
    /// The first occurrence of a step in the game (`at the beginning of the first upkeep of the game`).
    FirstOfTheGame,
    /// Owner of the card exiled by the source (`of the exiled card's owner`).
    ExiledCardOwner,
    /// First occurrence of the step in your next game with the specified player (`Double Cross` cycle).
    FirstInNextGameWith(PlayerRef),
}

/// Delayed trigger specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DelayedTriggerKind {
    Step {
        step: TurnStepAst,
        owner: StepOwner,
    },
    Event(TriggerSpec),
    /// One-shot event delayed trigger ("When you next ...").
    NextEvent(TriggerSpec),
    // --- Stage 4B Pillar 5 ---
    NextAction {
        player: PlayerRef,
        event: Box<TriggerEvent>,
    },
    WhenExcessDamageDealt {
        target: Option<Box<SubjectRef>>,
    },
    WhenDamagePrevented,
    WhenCounterRemovedThisWay {
        source: Option<Box<SubjectRef>>,
    },
    WhenStatBecomesThisWay {
        subject: Box<SubjectRef>,
        stat: StatKind,
        value: ValueExpr,
    },
    /// Unhinged (`Time Machine`): at the beginning of your upkeep on your turn `turn` in the next game with one of your opponents in this game.
    NextGameUpkeepOnTurn {
        turn: Box<ValueExpr>,
    },
}

/// Count specification for zone moves (`count`, `up_to`, `any_number`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountSpec {
    pub count: ValueExpr,
    pub up_to: bool,
    pub any_number: bool,
}

/// Core orthogonal `v2` effect instruction (~20 primitives, zero raw-prose Strings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    ZoneOp {
        actor: PlayerRef,
        op: ZoneOpKind,
        subject: SubjectRef,
        from: Vec<ZoneRef>,
        to: Option<ZoneDest>,
        modifiers: EntryModifiers,
        except: Option<Box<SubjectRef>>,
        count: Option<CountSpec>,
    },
    DealDamage {
        source: SubjectRef,
        target: SubjectRef,
        amount: ValueExpr,
        divided_by: Option<PlayerRef>,
    },
    PreventDamage {
        amount: Option<ValueExpr>,
        combat_only: bool,
        source: Option<SubjectRef>,
        target: Option<SubjectRef>,
        duration: Duration,
        one_shot: bool,
    },
    AdjustLife {
        player: PlayerRef,
        amount: ValueExpr,
        op: LifeOp,
    },
    MutateObject {
        subject: SubjectRef,
        mutation: ObjectMutation,
        duration: Duration,
    },
    MutatePlayer {
        player: PlayerRef,
        mutation: PlayerMutation,
        duration: Duration,
    },
    CreateToken {
        controller: PlayerRef,
        count: ValueExpr,
        spec: TokenSpec,
        modifiers: EntryModifiers,
    },
    CopyObject {
        actor: PlayerRef,
        subject: SubjectRef,
        count: ValueExpr,
        modifiers: EntryModifiers,
        exceptions: Vec<CopyException>,
    },
    ApplyContinuous {
        effect: Box<StaticAbility>,
        duration: Duration,
    },
    ApplyReplacement {
        replacement: Box<Replacement>,
        duration: Duration,
    },
    PromptChoice {
        chooser: PlayerRef,
        kind: ChoiceKind,
    },
    Optional {
        actor: PlayerRef,
        body: Vec<Effect>,
    },
    BranchCondition {
        condition: ConditionExpr,
        then_body: Vec<Effect>,
        else_body: Vec<Effect>,
    },
    IfPrevious {
        succeeded: bool,
        body: Vec<Effect>,
    },
    ReflexiveTrigger(Vec<Effect>),
    ReplacePrevious(Vec<Effect>),
    Unless {
        body: Vec<Effect>,
        payer: Option<PlayerRef>,
        cost: Option<Cost>,
        condition: Option<ConditionExpr>,
    },
    UnlessEffect {
        body: Vec<Effect>,
        unless: Vec<Effect>,
    },
    ForEach {
        over: ForEachDomain,
        body: Vec<Effect>,
    },
    BindVariable {
        var: VarName,
        expr: ValueExpr,
        body: Vec<Effect>,
    },
    DelayedTrigger {
        trigger: DelayedTriggerKind,
        body: Vec<Effect>,
    },
    ScopedDuration {
        duration: Duration,
        body: Vec<Effect>,
    },
    StartingWith {
        player: PlayerRef,
        body: Vec<Effect>,
    },
    ExchangeControl {
        subject: SubjectRef,
    },
    Meld,
    SameIsTrueFor {
        keywords: Vec<KeywordSpec>,
    },
    LicidAttach {
        end_cost: Cost,
    },
    Restriction(Vec<ActivationRestriction>),
    // --- Stage 4B Pillar 5 ---
    RepeatProcess {
        until: Option<ConditionExpr>,
        count: Option<ValueExpr>,
        any_number: bool,
        for_filters: Vec<ObjectFilter>,
    },
    Vote {
        voter: PlayerRef,
        secret: bool,
        domain: VoteDomain,
    },
    FriendOrFoe {
        friend_body: Vec<Effect>,
        foe_body: Vec<Effect>,
    },
    SecretlyChoose {
        chooser: PlayerRef,
        kind: ChoiceKind,
        reveal_immediately: bool,
    },
    Guess {
        guesser: PlayerRef,
        condition: ConditionExpr,
    },
    ExchangeStat {
        subject1: SubjectRef,
        stat1: StatKind,
        subject2: SubjectRef,
        stat2: StatKind,
        duration: Duration,
    },
    ExchangeTextBox {
        subject1: SubjectRef,
        subject2: Option<SubjectRef>,
    },
    RestartGame {
        keep_exiled: Option<ObjectFilter>,
    },
    ActivateLoyaltyTwiceThisTurn {
        subject: Option<SubjectRef>,
        additional: bool,
    },
    AdditionalStep {
        player: Option<PlayerRef>,
        step: TurnStepAst,
        is_beginning_phase: bool,
        count: ValueExpr,
    },
    CopyForEachOther {
        subject: SubjectRef,
        filter: ObjectFilter,
        include_players: bool,
    },
    OnlyFilterCanAttack {
        filter: ObjectFilter,
        duration: Duration,
    },
    AbilityCounterCap {
        kind: CounterKind,
        max: u16,
    },
    RollDieAdd {
        player: PlayerRef,
        sides: u8,
        count: ValueExpr,
        add: ValueExpr,
    },
    RollPriorDie {
        player: PlayerRef,
        count: ValueExpr,
    },
    EntersTappedAndAttacking {
        actor: PlayerRef,
        subject: SubjectRef,
        from: Vec<ZoneRef>,
        to: ZoneDest,
        defending: Option<PlayerRef>,
        or_planeswalker_or_battle: bool,
        modifiers: EntryModifiers,
        except: Option<Box<SubjectRef>>,
        count: Option<CountSpec>,
    },
    EntersBlocking {
        actor: PlayerRef,
        subject: SubjectRef,
        blocked: SubjectRef,
        from: Vec<ZoneRef>,
        to: ZoneDest,
    },
    EntersFlipped {
        actor: PlayerRef,
        subject: SubjectRef,
        from: Vec<ZoneRef>,
        to: ZoneDest,
        modifiers: EntryModifiers,
    },
    PutCardUnderLibraryTop {
        actor: PlayerRef,
        subject: SubjectRef,
        from: Vec<ZoneRef>,
        owner: ZoneOwner,
        depth: ValueExpr,
        count: Option<CountSpec>,
    },
    GainControlOfChosenPermanent {
        player: PlayerRef,
    },
    RepeatAsManyTimesAsYouChoose {
        body: Vec<Effect>,
    },
    ExileAllButBottom {
        player: PlayerRef,
        keep_count: ValueExpr,
        face_down: bool,
    },
    ExileTopUntilCondition {
        player: PlayerRef,
        condition: ConditionExpr,
    },
    PreventUpToDamage {
        target: Option<SubjectRef>,
        amount: ValueExpr,
        up_to: bool,
    },
    NextTimeReplacement {
        player: PlayerRef,
        event: Box<TriggerEvent>,
        instead: Vec<Effect>,
        duration: Duration,
    },
    NoteStatOnZoneChange {
        stat: StatKind,
        zone: ZoneRef,
    },
    FightDifferentTargets {
        fighters: SubjectRef,
        targets: SubjectRef,
    },
    ChangeAttackTargetTo {
        subject: SubjectRef,
        target: PlayerRef,
    },
    CostReducedBy {
        delta: ManaCost,
        scale: Option<ValueExpr>,
    },
    ControlPlayerNextTurn {
        controller: PlayerRef,
        target: PlayerRef,
        turn_owner: PlayerRef,
    },
    DiscardAnyTimeAsInstant {
        player: PlayerRef,
        subject: SubjectRef,
    },
    TapFilterForMana {
        player: PlayerRef,
        filter: ObjectFilter,
        duration: Duration,
    },
    ReorderGraveyard {
        actor: PlayerRef,
        graveyard: ZoneRef,
        at_random: bool,
    },
    ChooseBlockersRule {
        player: PlayerRef,
        which_block: bool,
        how_block: bool,
        subject: Option<SubjectRef>,
        duration: Duration,
    },
    HasNoEffect(SubjectRef),
    DefineVariable {
        var: VarName,
        expr: ValueExpr,
    },
    IfDidntPay {
        player: PlayerRef,
        cost: Cost,
        body: Vec<Effect>,
    },
    BiddingAction(BiddingActionKind),
    // --- Stage 4C Final 422 ---
    RestrictionNote(EffectRestrictionNote),
    ActivateLimitByValue {
        max: ValueExpr,
    },
    ExileOrRevealUntil {
        actor: PlayerRef,
        target_player: PlayerRef,
        reveal_only: bool,
        until_filter: Option<Box<ObjectFilter>>,
        until_count: Option<ValueExpr>,
        or_total_cards: Option<ValueExpr>,
        until_total_mv: Option<ValueExpr>,
    },
    SimultaneousZoneSwap {
        player: PlayerRef,
        sacrifice: SubjectRef,
        return_card: SubjectRef,
    },
    PutAndAttachMany {
        actor: PlayerRef,
        target: SubjectRef,
        from_battlefield: ObjectFilter,
        from_zones: Vec<ZoneRef>,
        zone_filter: ObjectFilter,
    },
    ActivateLoyaltyMoreTimesThisTurn {
        subject: Option<SubjectRef>,
        extra_times: u8,
    },
    RepeatProcessExceptCantChoose {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    BeforePriorFight(Vec<Effect>),
    ExileFromLibraryPosition {
        actor: PlayerRef,
        zone: ZoneRef,
        position: LibraryPosition,
        count: CountSpec,
    },
    DivideBlockersStep {
        player: PlayerRef,
        step: BlockerPileStep,
        duration: Duration,
    },
    /// Execute an effect sequence collectively as a team (e.g. `As a team, the heroes choose ...`).
    AsATeam(Vec<Effect>),
    /// CR 407: Change ownership of an object (`You own target card in the ante.`).
    ChangeOwnership {
        new_owner: PlayerRef,
        subject: Box<SubjectRef>,
    },
    /// CR 407: Exchange ownership of two objects (`Exchange ownership of <A> and <B>.`).
    ExchangeOwnership {
        first: Box<SubjectRef>,
        second: Box<SubjectRef>,
    },
    /// Exchange two cards between their zones (`Exchange that card with the top card of your library.`).
    ExchangeZones {
        first: Box<SubjectRef>,
        second: Box<SubjectRef>,
    },
    /// Conjure one or more named cards into a destination zone (`conjure a card named Mox Jet into your hand`).
    Conjure {
        actor: PlayerRef,
        count: ValueExpr,
        card_names: Vec<String>,
        random: bool,
        destination: ZoneDest,
        attached_to: Option<Box<SubjectRef>>,
        reveal: bool,
    },
    /// Alchemy (`Intensity`): perpetually increase, decrease, or set `subject`'s intensity.
    AdjustIntensity {
        subject: Box<SubjectRef>,
        op: IntensityOp,
        amount: ValueExpr,
    },
    /// CR 725: Play a Magic subgame (`Shahrazad`, `Enter the Dungeon`, `The Countdown Is at One`, `Tug of War`).
    PlaySubgame {
        starting_life: Option<ValueExpr>,
        using_libraries_as_decks: bool,
        under_the_table: bool,
        /// Unfinity (`Tug of War`): each player starts with up to N permanent cards with different names from their main-game library on the battlefield.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        starting_battlefield_unique_permanents_up_to: Option<u32>,
    },
    /// Reroll a die (`Reroll any die`, `reroll that die`, `Reroll to break ties`).
    RerollDie {
        target: RerollDieTarget,
    },
    /// Reflip a coin (`Reflip any coin`).
    ReflipCoin {
        target: ReflipCoinTarget,
    },
    /// Unstable (`Pippa, Duchess of Dice`): rolled die becomes a creature token with P/T equal to its result.
    DieBecomesCreatureToken {
        colors: ColorMask,
        subtype: String,
    },
    /// Unstable Augment/Host: combine an augment card with a host permanent.
    CombineWithHost {
        source: Box<SubjectRef>,
        source_zone: Option<ZoneRef>,
        host: Box<SubjectRef>,
    },
    /// Unstable Contraptions (`Clock of DOOOOOOOOOOOOM!`): advance the CRANK! counter to the next sprocket and crank.
    AdvanceCrankAndCrank {
        actor: PlayerRef,
    },
    /// Unstable (`Masterful Ninja`): object exists simultaneously in multiple zones for a duration.
    SimultaneousZones {
        subject: Box<SubjectRef>,
        zones: Vec<ZoneRef>,
        duration: Duration,
    },
    /// Cast a copy of a spell with the chosen/noted card name (`Discord, Lord of Disharmony`).
    CastCopyOfNamedSpell {
        player: PlayerRef,
        duration: Duration,
        any_type_mana: bool,
    },
    /// Planeswalk to a specific named plane (`Seek Bolas's Counsel`: `Planeswalk to Pools of Becoming.`).
    PlaneswalkTo(String),
    /// Mill all cards from a player's library except the bottom `keep` cards (`Truth or Dare`).
    MillAllButBottom {
        player: PlayerRef,
        keep: ValueExpr,
    },
    /// Commander Bounty variant (`OTJ`): claim the revealed bounty and collect its current reward level.
    CollectBountyReward,
    /// Playtest (`Bone Rattler`, `Gunk Slug`, `Time Sidewalk`): create named token cards into a non-battlefield zone.
    CreateTokenCards {
        actor: PlayerRef,
        count: ValueExpr,
        card_name: String,
        destination: ZoneRef,
        shuffle_into: bool,
    },
    /// Reveal cards from a specified zone (optionally at random) until a matching card is revealed (`Wormhole Warp`).
    RevealFromZoneUntil {
        actor: PlayerRef,
        zone: ZoneRef,
        at_random: bool,
        until_filter: Box<ObjectFilter>,
    },
    /// Un-set (`Jester's Sombrero`): remove cards from the match.
    RemoveFromMatch {
        subject: SubjectRef,
    },
    /// Playtest (`Kaya, Ghost Haunter`): exile a permanent haunting a target creature for a duration.
    ExileHaunting {
        subject: SubjectRef,
        target: SubjectRef,
        duration: Duration,
    },
    /// Unstable (`Phoebe, Head of S.N.E.A.K.`): steal a target creature's text box.
    StealTextBox {
        thief: SubjectRef,
        victim: SubjectRef,
        duration: Duration,
    },
    /// Unstable (`Everythingamajig`): change the kind of a moved/referenced counter.
    ChangeCounterKind {
        counter: SubjectRef,
        to: CounterKind,
    },
    /// Unstable (`The Grand Calcutron`): turn a player's hand into an ordered revealed program.
    HandBecomesProgram(PlayerRef),
    /// Unstable (`The Grand Calcutron`): place a card anywhere within a player's program.
    PlaceInProgram {
        player: PlayerRef,
        object: SubjectRef,
    },
    /// Playtest (`Rift`): draw fewer cards in opening hand.
    DrawFewerStartingCards {
        player: PlayerRef,
        count: u8,
    },
    /// Playtest (`The Heron Moon`): create a copy of a named card (outside the game / spell copy).
    CreateCardCopy {
        actor: PlayerRef,
        card_name: String,
    },
    /// Playtest (`Noble Ox`): attacking creatures become blocked by a specified blocker.
    BecomeBlockedBy {
        attackers: SubjectRef,
        blocker: SubjectRef,
    },
    /// Unfinity (`Scooch`): add or subtract `delta` from one of the listed adjustable targets.
    AdjustValueChoice {
        delta: i32,
        targets: Vec<AdjustableTarget>,
    },
    /// Playtest (`Do-Over`): restart the current turn, optionally leaving specified objects in exile.
    RestartTurn {
        except_in_exile: Vec<SubjectRef>,
    },
    /// Playtest (`Snap Judgment`): the player who wins this game also wins the match.
    GameWinnerWinsMatch,
    /// Playtest (`Impatient Iguana`): `player` becomes the starting player.
    BecomeStartingPlayer(PlayerRef),
    /// Playtest (`Celestine Cave Witch`): keyword action `curse <player>`.
    CursePlayer(PlayerRef),
    /// Playtest (`Frogkin Kidnapper`): keyword action `ransom <subject>`.
    Ransom(SubjectRef),
    /// Playtest (`Indicate`): spell whose sole effect is targeting an object matching `filter`.
    TargetOnly(Box<ObjectFilter>),
    /// Playtest (`Oracle of the Alpha`): conjure a named card set (e.g. the Power Nine) into `zone`.
    ConjureNamedSet {
        set: ConjureSet,
        zone: ZoneRef,
    },
    /// Playtest (`Chronobot`): switch a turn step with `opponent` for `duration`.
    SwitchStepWithOpponent {
        step: TurnStepAst,
        opponent: PlayerRef,
        duration: Duration,
    },
    /// Playtest (`Tenacious Pup`): `player` gets a boon carrying `trigger`.
    GainBoon {
        player: PlayerRef,
        one_time: bool,
        trigger: Box<Ability>,
    },
    /// Playtest (`A Girl and Her Dogs`): name `subject`.
    NameObject(SubjectRef),
    /// Un-set (`Booster Tutor`, `Opening Ceremony`): `player` opens a sealed Magic booster pack.
    OpenSealedBoosterPack {
        player: PlayerRef,
        reveal_and_take_one: bool,
    },
    /// Un-set (`More or Less`, `Very Cryptic Command`): add or subtract `delta` from a number or number word on `target`.
    AdjustTextNumber {
        target: SubjectRef,
        delta: i8,
        duration: Duration,
    },
    /// Unhinged (`Magical Hacker`): swap all `+` and `-` signs in `target`'s text.
    SwapPlusMinusInText {
        target: SubjectRef,
        duration: Duration,
    },
    /// Unstable (`Mary O'Kill`): switch an object matching `filter` (and optionally `~` when `include_self` is true) in `player`'s hand with one on the battlefield.
    SwitchHandWithBattlefield {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        include_self: bool,
    },
    /// Unglued (`Look at Me, I'm the DCI`): ban a card (optionally excluding basic lands) for the rest of the match.
    BanCardForMatch {
        player: PlayerRef,
        exclude_basic_lands: bool,
    },
    /// Unhinged (`Dumb Ass`): `chooser` chooses whether `creature` attacks for `duration`.
    PlayerChoosesWhetherAttacks {
        chooser: PlayerRef,
        creature: SubjectRef,
        duration: Duration,
    },
    /// Playtest (`You're in Command`): any other commanders `player` has are no longer their commander.
    RemoveOtherCommanders(PlayerRef),
    /// Playtest (`Oddric, Lunar Marquis`): `"The same is true for ... and the activated ability \"...\"."`
    SameIsTrueForAbility {
        ability: Box<Ability>,
    },
    /// Un-set (`Mirror Mirror`, `Everythingamajig`): exchange control of permanents and/or cards in hands, libraries, and graveyards with `other`.
    ExchangeControlAndZones {
        other: PlayerRef,
        include_permanents: bool,
        include_hands: bool,
        include_libraries: bool,
        include_graveyards: bool,
    },
    /// Unglued (`Get a Life`): atomic life-total exchange between `player_a` and `player_b`.
    ExchangeLifeTotals {
        player_a: PlayerRef,
        player_b: PlayerRef,
    },
    /// CR 701.10a / 119.5 (`Tree of Perdition`, `Tree of Redemption`, `Evra, Halcyon Witness`):
    /// atomic exchange of `player`'s life total with `subject`'s `stat` (Power or Toughness).
    ExchangeLifeWithStat {
        player: PlayerRef,
        subject: SubjectRef,
        stat: crate::ast::StatKind,
    },
    /// Unglued (`Gerrymandering`): randomly redistribute the exiled cards back to each player equal to the number of `prior_controlled` they controlled.
    RedistributeExiledCardsRandomlyByPriorController {
        prior_controlled: Box<SubjectRef>,
    },
    /// Playtest (`Red Herring`): exchange `~` from your hand with an object matching `permanent_filter` or `spell_filter`.
    ExchangeFromHandWithPermanentOrSpell {
        permanent_filter: Box<ObjectFilter>,
        spell_filter: Box<ObjectFilter>,
    },
    /// Playtest (`Red Herring`): if the exchanged permanent or spell was the target of an object matching `source_filter`, change that target to `~`.
    RetargetPriorExchangeTargetToSelf {
        source_filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Six-y Beast`): secretly put up to `max_counters` counters of `kind` on `~`, then `guesser` guesses the count.
    SecretlyPutCountersOpponentGuesses {
        max_counters: u8,
        kind: CounterKind,
        guesser: PlayerRef,
    },
    /// Playtest (`Werewhat`): `source` becomes `~`'s back face with nightbound.
    BecomeBackFaceWithNightbound {
        source: SubjectRef,
    },
    /// Playtest (`Bombardment`): transform owned cards matching `filter` for `duration` into cards with specified colors, types, name, mana cost, and spell effects.
    TransformOwnedCards {
        filter: Box<ObjectFilter>,
        duration: Duration,
        colors: ColorMask,
        card_types: CardTypeMask,
        name: String,
        mana_cost: ManaCost,
        granted_effects: Vec<Effect>,
        lose_all_other_characteristics: bool,
    },
    /// Playtest (`Kozilek, Compleated`): each player in `player` with more than `max_hand_size` cards in hand discards cards equal to the difference.
    DiscardExcessHand {
        player: PlayerRef,
        max_hand_size: ValueExpr,
    },
    /// Playtest (`The Many Deeds of Belzenlok`): copy chapter `chapter` ability of `object`.
    CopyChapterAbility {
        object: Box<SubjectRef>,
        chapter: u8,
    },
    /// Unhinged (`AWOL`): remove `subject` from the game (distinct from normal exile).
    RemoveFromGame {
        subject: SubjectRef,
    },
    /// Playtest (`Pick Your Poison`): choose any number of weighted modes whose weights sum to `exact_total`.
    WeightedBudgetModal {
        exact_total: u16,
        allow_repeat: bool,
        modes: Vec<WeightedModalMode>,
    },
    /// Playtest (`Tibalt the Chaotic`, `Jund 'Em Out`, `Who's That Praetor?`): choose one card name at random from `card_names` and perform `action`.
    ChooseRandomCardFromList {
        card_names: Vec<String>,
        action: RandomCardListAction,
    },
    /// Playtest (`Call from the Grave`): put a random card matching `filter` from a random graveyard onto the battlefield under `controller`'s control.
    PutRandomFromRandomGraveyard {
        filter: Box<ObjectFilter>,
        controller: PlayerRef,
    },
    /// Playtest (`Flanking Licid`): lose this ability, become a creature enchantment with `granted_static`, attach to target creature, and allow paying `end_cost` to end the effect.
    LicidAttachWithStatic {
        granted_static: Box<StaticAbility>,
        end_cost: Cost,
    },
    /// Playtest (`Zyym, Mesmeric Lord`): `player` orders cards in hand and reveals them one by one until `stopper` says stop, then discards the most recently revealed card.
    OrderAndRevealHandUntilStopThenDiscardLast {
        player: PlayerRef,
        stopper: PlayerRef,
    },
    /// Playtest (`Xyru Specter`): `target` discards `discard_count` unless they challenge you; if challenged and you reveal `reveal_count` cards matching `reveal_filter` from hand, they discard `challenge_fail_discard`.
    DiscardUnlessChallenged {
        target: PlayerRef,
        discard_count: u8,
        reveal_filter: Box<ObjectFilter>,
        reveal_count: u8,
        challenge_fail_discard: u8,
    },
    /// Unfinity (`Push Your Luck`): reveal cards from the top of your library until you decide to stop.
    RevealTopUntilDecideToStop,
    /// Unhinged (`B-I-N-G-O`): put a `counter` counter on the number equal to `value`.
    PutCounterOnManaValue {
        counter: CounterKind,
        value: ValueExpr,
    },
    /// Unhinged (`Ambiguity`): `player` may counter the next spell played or put an additional counter on a permanent that has already been played, but not countered.
    AmbiguityCounterOrAddCounter {
        player: PlayerRef,
    },
    /// Playtest (`Graveyard Dig`): alternative cast cost that ignores bracketed text on the spell.
    AlternativeCastIgnoreBracketedText {
        cost: Vec<Cost>,
    },
    /// Playtest (`Blurry Visionary`): put the looked-at cards back-to-back in the same sleeve with either card in front.
    PutBackToBackInSameSleeve,
    /// Playtest (`Duelists' Convocation International`): choose a random `count`-digit number and write it down.
    ChooseRandomDigits {
        count: u32,
    },
    /// Playtest (`Duelists' Convocation International`): cross out one of the matching uncrossed digits.
    CrossOutMatchingDigit,
    /// Playtest (`Alberix, the Trade Planet`): put `count` of the source's exiled resources into its owner's hand.
    PutSourceResourcesIntoOwnersHand {
        count: ValueExpr,
    },
    /// Playtest (`Alberix, the Trade Planet`): exile the top `count` card(s) of `player`'s library as a resource.
    ExileTopAsResource {
        player: PlayerRef,
        count: ValueExpr,
    },
    /// Playtest (`Champion of the Hareish`): write one of the triggering creature's creature types on your buddy list.
    WriteObjectCreatureTypeOnBuddyList,
    /// Playtest (`Whammy Burn`): shuffle `player`'s `zone` (e.g. whammy deck).
    ShuffleZone {
        player: PlayerRef,
        zone: ZoneKind,
    },
    /// Playtest (`Whammy Burn`): reveal cards from the top of `player`'s `zone` until revealing a card matching `stop_filter` or choosing to stop.
    RevealTopOfZoneUntilOrStop {
        player: PlayerRef,
        zone: ZoneKind,
        stop_filter: Box<ObjectFilter>,
    },
    /// Playtest (`Problematic Volcano`): starting with `starting_player`, each player assigns their creatures to the left or right of the source.
    AssignCreaturesToBattlefieldSide {
        starting_player: PlayerRef,
    },
    /// Playtest (`Problematic Volcano`): creatures enter to the left or right of the source.
    CreaturesEnterOnBattlefieldSide,
    /// Unglued (`Mine, Mine, Mine!`): `player` puts their entire library into their hand.
    PutLibraryIntoHand {
        player: PlayerRef,
    },
    /// Unstable (`Inhumaniac`): conditional effect branch executed when a die roll lands in `min..=max` (or `>= min` when `max` is `None`).
    DieRollResultBranch {
        min: u8,
        max: Option<u8>,
        body: Vec<Effect>,
    },
    /// Unsanctioned (`Stet, Draconic Proofreader`): delete the first letter of `target`'s name for `duration`.
    DeleteFirstLetterOfName {
        target: SubjectRef,
        duration: Duration,
    },
    /// Unhinged (`World-Bottling Kit`): choose a Magic set.
    ChooseMagicSet,
    /// Unfinity (`Abstract Iguanart`): note the first letter of the triggering spell's artist's name.
    NoteFirstLetterOfArtistName,
    /// Explicit no-op effect (`Do nothing.` / `~ has no effect.`).
    NoOp,
    /// Unglued (`Strategy, Schmategy`): resolve the effect indicated by the card's die-roll table.
    ResolveIndicatedTableEffect,
    /// Unglued (`Goblin Tutor`): search library for the card matching the die-roll table filter.
    SearchLibraryForIndicatedTableCard {
        player: PlayerRef,
        reveal: bool,
        destination: ZoneKind,
        shuffle: bool,
    },
    /// Unfinity (`Goblin Girder Gang`): store the just-rolled die result on the source permanent.
    StoreDieRollResultOnSource,
    /// Unstable (`Socketed Sprocketer`): uninstall all die results from the source permanent.
    UninstallAllDieResultsFromSource,
    /// Unstable (`Socketed Sprocketer`): install the just-rolled die result on the source permanent.
    InstallDieRollResultOnSource,
    /// Unfinity (`Leading Performance`): choose `count` letters of the alphabet.
    ChooseLetters {
        count: u8,
    },
    /// Unfinity (`Trigger Happy`): choose a triggered ability of `target`; it triggers under `controller`'s control.
    TriggerChosenAbilityOfTarget {
        target: SubjectRef,
        controller: PlayerRef,
    },
    /// Unhinged (`Togglodyte`): toggle `subject`'s ON/OFF switch.
    ToggleSwitch {
        subject: SubjectRef,
    },
    /// Unstable (`Split Screen`): deal `player`'s library into `count` separate libraries.
    DealLibraryIntoLibraries {
        player: PlayerRef,
        count: u8,
    },
    /// Unstable (`Split Screen`): shuffle `player`'s multiple libraries back together.
    ShuffleLibrariesTogether {
        player: PlayerRef,
    },
    /// Unfinity (`Truss, Chief Engineer`): add or subtract `delta` from a number or number word on `target`, floored at `min_value`.
    ModifyNumberOrWordOnObject {
        target: SubjectRef,
        delta: ValueExpr,
        min_value: u32,
        duration: Duration,
    },
    /// Unglued (`Jalum Grifter`): shuffle `subjects` face down together.
    ShuffleObjectsFaceDown {
        subjects: Vec<SubjectRef>,
    },
    /// Unglued (`Jalum Grifter`): `chooser` chooses one of the face-down shuffled cards.
    ChooseOneOfFaceDownCards {
        chooser: PlayerRef,
    },
    /// Unglued (`Jalum Grifter`): turn the face-down shuffled cards face up.
    TurnFaceDownCardsUp,
    /// Unstable / Unhinged (`Baron Von Count`, `Water Gun Balloon Game`): move a named counter along a printed numeral track.
    MoveCounterOnTrack {
        counter_type: String,
        owner: Option<PlayerRef>,
        direction: CounterTrackDirection,
        steps: u8,
    },
    /// Unstable / Unhinged (`Baron Von Count`, `Water Gun Balloon Game`): place or reset named counter(s) on a printed track position.
    PutCounterOnTrackPosition {
        counter_type: String,
        owner: Option<PlayerRef>,
        position: String,
        reset_all: bool,
    },
    /// Unstable (`Baron Von Count`): destroy `player` (target player loses the game).
    DestroyPlayer {
        player: PlayerRef,
    },
    /// Playtest (`Planequake`): open the named plot booster.
    OpenPlotBooster {
        name: String,
    },
    /// Playtest (`Bucket List`): put a counter over the triggering spell's card type on the source permanent.
    PutCounterOverSpellTypeOnSource,
    /// Playtest (`Map to Lorthos's Temple`): check off the just-completed checklist objective.
    CheckOffCompletedObjective,
    /// Unglued (`Spark Fiend`): skip rolling dice for the source permanent during future upkeeps.
    SkipFutureUpkeepDiceRollsForSource,
    /// Unglued (`Spark Fiend`): note the just-rolled die total for future upkeep checks.
    NoteDieRollTotal,
    /// Unstable (`Hangman`): target player guesses the noted word or an unguessed letter in that word.
    GuessNotedWordOrLetter {
        player: PlayerRef,
        exclude_controller: bool,
    },
    /// Unfinity (`Memory Test`): exile cards from the bottom of `player`'s library until `condition` holds.
    ExileBottomUntilCondition {
        player: PlayerRef,
        condition: ConditionExpr,
    },
    /// Unfinity (`Memory Test`): `chooser` names the specified face-down/exiled objects.
    NameObjects {
        chooser: PlayerRef,
        target: SubjectRef,
    },
    /// Unfinity (`Grand Marshal Macie`): choose an "until end of turn" or "this turn" effect; it doesn't end while source remains tapped.
    SuspendTurnDurationEffectWhileTapped,
    /// Unfinity (`Goblin Cruciverbalist`): spell a word using the first letters of names of permanents `controller` controls.
    SpellWordFromPermanentInitials {
        controller: PlayerRef,
        unused_this_game: bool,
    },
    /// Unfinity (`Tug of War`): as the subgame ends, the winner keeps one of their starting subgame battlefield cards on the main battlefield.
    SubgameWinnerKeepsStartingCard,
    /// Un-set / Black-border (`Infernius Spawnington III`, `Impounding Lot-Bot`, `Ow`, `Loose Lips`, `An Incident Has Occurred`, `Miss Demeanor`, `Carnivorous Death-Parrot`, `Rod of Spanking`, `Red-Hot Hottie`, `Chivalrous Chevalier`, `Mother of Goons`):
    /// `player` performs a structured vocal/spoken action (optionally repeated `repeat` times).
    PerformVocalAction {
        player: PlayerRef,
        action: VocalActionSpec,
        repeat: Option<ValueExpr>,
    },
    /// Unfinity (`Contortionist`, `Octo Opus`): fold `subject` in half.
    FoldInHalf {
        subject: Box<SubjectRef>,
    },
    /// Ponies (`Rainbow Dash`): `player` gets `percent`% cooler.
    GainCoolness {
        player: PlayerRef,
        percent: u32,
    },
    /// Ponies (`Rainbow Dash`): reset `player`'s coolness to 0%.
    ResetCoolness {
        player: PlayerRef,
    },
    /// Unhinged (`Eye to Eye`, `Face to Face`, `Head to Head`, `Mouth to Mouth`, `Side to Side`):
    /// `challenger` and `opponent` engage in a two-player tabletop contest/mini-game.
    TabletopContest {
        challenger: PlayerRef,
        opponent: PlayerRef,
        kind: TabletopContestKind,
    },
    /// Un-set (`Flavor Judge`, `Bag Check`, `Blue Ribbon`, `Rock Star`, `Squirrel Dealer`, `Ticking Mime Bomb`,
    /// `Art Appreciation`, `The Superlatorium`, `Guess Your Fate`, `It That Gets Left Hanging`, `Focused Funambulist`, `Phone a Friend`):
    /// prompt a person outside the game using a typed tabletop honor-system primitive.
    AskPersonOutsideTheGame {
        prompt: BystanderPromptKind,
    },
    /// Unstable (`Better Than One`): `actor` becomes `of`'s teammate.
    BecomeTeammate {
        actor: PlayerRef,
        of: PlayerRef,
    },
    /// Unstable (`Kindslaver`): neither player may advise `target` until `duration`.
    PreventAdvice {
        target: PlayerRef,
        duration: Duration,
    },
    /// Unfinity (`Gobsmacked`): `chooser` chooses a person outside the game.
    ChoosePersonOutsideTheGame {
        chooser: PlayerRef,
    },
    /// Unfinity (`The Superlatorium`, `Scavenger Hunt`): `chooser` chooses one of the listed quoted options (optionally at random).
    ChooseQuotedOption {
        chooser: PlayerRef,
        options: Vec<String>,
        at_random: bool,
    },
    /// Unfinity (`Focused Funambulist`): `player` puts an art sticker on the empty side of the balancing pole.
    PutArtStickerOnBalancingPole {
        player: PlayerRef,
    },
    /// Physical dexterity flip (`Chaos Orb`, `Falling Star`, `Orcish Paratroopers`):
    /// flip `object` (optionally onto `onto`) from a height of at least `min_height_feet` feet.
    PhysicalFlip {
        object: Box<SubjectRef>,
        onto: Option<PhysicalSurface>,
        min_height_feet: u32,
    },
    /// Unglued (`Chaos Confetti`): tear `object` into pieces.
    TearIntoPieces {
        object: Box<SubjectRef>,
    },
    /// Unglued (`Chaos Confetti`): throw the torn pieces onto `onto` from at least `min_distance_feet` feet.
    ThrowPieces {
        onto: PhysicalSurface,
        min_distance_feet: u32,
    },
    /// Unglued (`Chaos Confetti`): remove the torn pieces from the game.
    RemovePiecesFromGame,
    /// Un-set (`Gluetius Maximus`, `Volrath's Motion Sensor`): `chooser` chooses one of `owner`'s fingers or hands.
    ChooseBodyPart {
        chooser: PlayerRef,
        owner: PlayerRef,
        part: ChosenBodyPart,
    },
    /// Un-set (`Charm School`, `Volrath's Motion Sensor`): `player` balances `object` on `location`.
    BalanceOnBodyPart {
        player: PlayerRef,
        object: Box<SubjectRef>,
        location: BalanceLocation,
    },
    /// Un-set (`Working Stiff`, `Skull Saucer`, `Get Your Head in the Game`): `player` performs a physical posture setup.
    PhysicalPostureAction {
        player: PlayerRef,
        action: PhysicalPostureSetup,
    },
    /// Black-border banned (`Cramped Bunker`): `player` moves a permanent matching `filter` to touch `target` (exclusively if `exclusive`).
    MovePermanentToTouch {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        target: Box<SubjectRef>,
        exclusive: bool,
    },
    /// Unfinity (`Boomstacker`): `player` stacks `count` dice on top of `target`.
    StackDiceOn {
        player: PlayerRef,
        count: ValueExpr,
        target: Box<SubjectRef>,
    },
    /// Timed tabletop action (`Scavenger Hunt`, `Trivia Contest`, `Hot Fix`, `Carnival Barker`, `Modular Monstrosity`):
    /// `player` has `seconds` seconds to perform `action`.
    TimedAction {
        player: PlayerRef,
        seconds: u32,
        action: Vec<Effect>,
    },
    /// Unstable (`Hot Fix`): `At the end of those <seconds> seconds, <body>`.
    AfterTimedAction {
        seconds: u32,
        body: Vec<Effect>,
    },
    /// Unfinity (`Trivia Contest`): `chooser` chooses one of the listed trivia categories.
    ChooseTriviaCategory {
        chooser: PlayerRef,
        categories: Vec<TriviaCategory>,
    },
    /// Unfinity (`Trivia Contest`): `player` names something from the chosen category starting with the same letter as `same_first_letter_as`.
    NameFromChosenCategory {
        player: PlayerRef,
        same_first_letter_as: Box<SubjectRef>,
    },
    /// Unstable (`Hot Fix`): `player` looks at and rearranges the cards in their library.
    LookAndRearrangeLibrary {
        player: PlayerRef,
    },
    /// Unfinity (`Carnival Barker`): `player` lauds a permanent matching `filter` to people outside the game.
    LaudObjectToOutsidePeople {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Unstable (`Modular Monstrosity`): `chooser` chooses a creature-printed keyword not yet chosen for this card today.
    ChooseUnchosenCreatureKeywordToday {
        chooser: PlayerRef,
    },
    /// Un-set (`"Ach! Hans, Run!"`, `Emcee`): `player` says `phrase` followed by `name_target` (optionally standing up and/or in a deep, booming voice).
    SayPhraseWithName {
        player: PlayerRef,
        phrase: String,
        name_target: SayNameTarget,
        stand_up: bool,
        deep_booming_voice: bool,
    },
    /// Un-set (`Exit Through the Grift Shop`, `Surprise Party`): `player` says or yells `phrase`.
    SayPhrase {
        player: PlayerRef,
        phrase: String,
        yelled: bool,
    },
    /// Un-set (`Exit Through the Grift Shop`): `player` announces the name of an object matching `filter`.
    AnnounceCardName {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Unfinity (`Animate Object`): `chooser` chooses an external real-world object of `kind` from outside the game.
    ChooseExternalObject {
        chooser: PlayerRef,
        kind: ExternalObjectKind,
    },
    /// Unfinity (`D00-DL, Caricaturist`): `player` has `seconds` seconds to draw art for `subject`.
    TimedArtDrawing {
        player: PlayerRef,
        subject: Box<SubjectRef>,
        seconds: u16,
    },
    /// Unfinity (`D00-DL, Caricaturist`): `target` gains each `KeywordKind` if its art has the paired `ArtFeature`.
    GrantKeywordIfArtFeature {
        target: Box<SubjectRef>,
        grants: Vec<(KeywordKind, ArtFeature)>,
    },
    /// Unfinity (`Surprise Party`): `player` puts any number of hidden printed physical tokens onto the battlefield.
    PutHiddenPhysicalTokensOntoBattlefield {
        player: PlayerRef,
        subtypes: Vec<String>,
        non_touching: bool,
        hidden_before_cast: bool,
        unspotted_before_cast: bool,
    },
    /// Unhinged (`The Fallen Apart`): remove one of `choices` body parts from `target`.
    RemoveBodyPart {
        target: Box<SubjectRef>,
        choices: Vec<BodyPartKind>,
    },
    /// Unhinged (`Letter Bomb`): `player` physically signs `target`.
    SignCard {
        player: PlayerRef,
        target: Box<SubjectRef>,
    },
    /// Unhinged (`Letter Bomb`): `player` reveals each card they draw until they draw `card`.
    RevealDrawsUntilCard {
        player: PlayerRef,
        card: Box<SubjectRef>,
    },
    /// Casual / Un-set (`Applejack`, `Animate Object`): put a real-world object owned by `player` onto the battlefield as a creature token.
    PutExternalObjectAsToken {
        player: PlayerRef,
        object_kind: ExternalObjectKind,
        power: Option<u32>,
        toughness: Option<u32>,
        copy_characteristics: bool,
    },
    /// Casual / Un-set (`Fluttershy`): `player` stares down `target` until `duration`.
    StareDown {
        player: PlayerRef,
        target: Box<SubjectRef>,
        duration: Duration,
    },
    /// Un-set (`Ashnod's Coupon`): `actor` gets `recipient` a real-world `item`.
    FetchRealWorldItem {
        actor: PlayerRef,
        recipient: PlayerRef,
        item: RealWorldItem,
    },
    /// Un-set (`Ashnod's Coupon`): `player` pays any real-world costs for `item`.
    PayRealWorldCosts {
        player: PlayerRef,
        item: RealWorldItem,
    },
    /// Tabletop Honor System physical or verbal action performed by `player`.
    TabletopHonorAction {
        player: PlayerRef,
        prompt: String,
    },
    /// Tabletop Honor System: prompt `player` for how many cards (up to `max_count`) were balanced on
    /// their head and exile that many cards from the top of their library.
    TabletopHonorExileHeadCards {
        player: PlayerRef,
        max_count: u8,
        prompt: String,
    },
    /// Tabletop Honor System: `player` may reveal a qualifying outside-game card and put it into
    /// their hand (CR 400.11 wishboard).
    TabletopHonorWishToHand {
        player: PlayerRef,
        prompt: String,
    },
    /// Un-set (`Handy Dandy Clone Machine`, `Tchotchke Elemental`): `subject` must be represented physically by `representation`.
    RequirePhysicalRepresentation {
        subject: Box<SubjectRef>,
        representation: PhysicalRepresentation,
        cease_to_exist_otherwise: bool,
    },
    /// Casual (`In Residence`): `player` introduces `subject` (optionally with an introduction not yet used this game).
    IntroduceCard {
        player: PlayerRef,
        subject: Box<SubjectRef>,
        unique_this_game: bool,
    },
    /// Playtest (`Growth Charm`): resolve the spell effect of the named Magic card.
    NamedCardSpellEffect {
        card_name: String,
    },
    /// Unfinity (`Souvenir T-Shirt`): for each `count`, `player` rolls an additional `sides`-sided die.
    RollAdditionalDicePer {
        player: PlayerRef,
        sides: u32,
        count: ValueExpr,
    },
    /// Unfinity (`Souvenir T-Shirt`): `player` chooses `count` of the rolled die results.
    ChooseDieResults {
        player: PlayerRef,
        count: u32,
    },
    /// Unstable (`Ol' Buzzbark`): `player` rolls `count` `sides`-sided dice onto `surface` from at least `min_height_inches` inches.
    RollDiceOntoSurface {
        player: PlayerRef,
        count: ValueExpr,
        sides: u32,
        surface: PhysicalSurface,
        min_height_inches: ValueExpr,
    },
    /// Unstable (`Ol' Buzzbark`): execute `body` for each physically rolled die.
    ForEachPhysicalDie {
        body: Vec<Effect>,
    },
    /// Un-set (`Cover the Spot`, `Landfill`): `player` drops cards from `source` onto `onto` from at least `min_height_feet` feet.
    PhysicalDropCards {
        player: PlayerRef,
        source: PhysicalCardSource,
        onto: PhysicalSurface,
        one_at_a_time: bool,
        min_height_feet: u32,
    },
    /// Unfinity (`Dart Throw`, `Knife and Death`): `player` throws cards from `source` onto `onto` from a distance of `min_distance_feet` feet.
    PhysicalThrowCards {
        player: PlayerRef,
        source: PhysicalCardSource,
        onto: PhysicalSurface,
        one_at_a_time: bool,
        min_distance_feet: u32,
    },
    /// Unfinity (`Squirrel Stack`): `player` stacks dice on top of one another.
    StackDiceOnOneAnother {
        player: PlayerRef,
    },
    /// Unfinity (`Devil K. Nevil`): `player` jumps `object` over objects matching `filter`.
    PhysicalJumpOver {
        player: PlayerRef,
        object: Box<SubjectRef>,
        filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Pointy Finger of Doom`): `player` spins `object` in the middle of the table for at least `min_rotations` full rotations.
    SpinObject {
        player: PlayerRef,
        object: Box<SubjectRef>,
        min_rotations: u32,
    },
    /// Unglued (`Clam Session`): `player` sings at least `min_words` words of a song containing the chosen word.
    SingSongWithChosenWord {
        player: PlayerRef,
        min_words: u32,
    },
    /// Un-set (`Clam Session`): tabletop honor-system restriction (e.g. can't repeat a song).
    TabletopRestriction(TabletopRestrictionKind),
    /// Un-set (`Everythingamajig`, `My First Tome`): `player` says the flavor text on a card in their hand.
    SayFlavorTextFromHand {
        player: PlayerRef,
    },
    /// Unglued (`Squirrel Farm`): `player` reveals a card in their hand while covering the artist credit.
    RevealCardCoveringArtist {
        player: PlayerRef,
    },
    /// Un-set (`Everythingamajig`, `My First Tome`, `Squirrel Farm`): `guesser` guesses `attribute` of the hidden/revealed card.
    GuessCardAttribute {
        guesser: PlayerRef,
        attribute: CardGuessAttribute,
    },
    /// Unfinity (`Blufferfish`): `speaker` tells `listener` a statement about themselves and secretly notes whether it's true or false.
    TellStatementAndNoteTruth {
        speaker: PlayerRef,
        listener: PlayerRef,
    },
    /// Unfinity (`Blufferfish`): `guesser` guesses whether the statement is true or false.
    GuessTruthValue {
        guesser: PlayerRef,
    },
    /// Unfinity (`Spelling Bee`): `chooser` looks at the top card of `library_owner`'s library and chooses a word on it.
    ChooseWordOnTopLibraryCard {
        chooser: PlayerRef,
        library_owner: PlayerRef,
    },
    /// Unfinity (`Spelling Bee`): `speller` spells the chosen word.
    SpellChosenWord {
        speller: PlayerRef,
    },
    /// Unhinged (`Frankie Peanuts`): `asker` asks `target` a yes-or-no question.
    AskYesOrNoQuestion {
        asker: PlayerRef,
        target: PlayerRef,
    },
    /// Unhinged (`Frankie Peanuts`): `player` answers the question truthfully and abides by that answer if able until `duration`.
    AnswerTruthfullyAndAbide {
        player: PlayerRef,
        duration: Duration,
    },
    /// Unfinity (`Mobile Clone`): `player` uses a mobile device to take a picture of `target`.
    TakePictureOf {
        player: PlayerRef,
        target: Box<SubjectRef>,
    },
    /// Unfinity (`Mobile Clone`): the mobile device enters as a token that's a photocopy of the pictured creature.
    MobileDeviceEntersAsPhotocopy,
    /// Un-set (`Urza, Academy Headmaster`, `Urza's Fun House`): head to an external website and click `button_label`.
    ConsultExternalWebsite {
        url: String,
        button_label: String,
    },
    /// Unfinity (`Plate Spinning`): delayed trigger firing when a balanced card falls or touches another card.
    DelayedPhysicalBalanceTrigger {
        subject: PhysicalBalanceSubject,
        body: Vec<Effect>,
    },
}

/// Source of physical cards dropped or thrown onto the playing area (`Cover the Spot`, `Dart Throw`, `Knife and Death`, `Landfill`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalCardSource {
    OutsideGame(u32),
    ThoseCards,
}

/// Tabletop honor-system restriction (`Clam Session`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabletopRestrictionKind {
    CantRepeatSong,
}

/// Card attribute guessed by an opponent (`Everythingamajig`, `My First Tome`, `Squirrel Farm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardGuessAttribute {
    Name,
    Artist,
}

/// Name spoken after a quoted phrase (`"Ach! Hans, Run!"`, `Emcee`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SayNameTarget {
    AnyCreatureCardName,
    SubjectName(Box<SubjectRef>),
}

/// Real-world object placed onto the battlefield as a token (`Applejack`, `Animate Object`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExternalObjectKind {
    Toy,
    InanimateObject,
}

/// Real-world item referenced by an Un-set effect (`Ashnod's Coupon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RealWorldItem {
    Drink,
}

/// Physical representation requirement for a token or counter (`Handy Dandy Clone Machine`, `Shoe Tree`, `Tchotchke Elemental`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalRepresentation {
    UniqueHandAndTwoFingers,
    YourShoes,
    UniqueItemFittingOnSelf,
}

/// Physical surface for dexterity card-flipping/throwing (`Chaos Orb`, `Falling Star`, `Chaos Confetti`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalSurface {
    Battlefield,
    PlayingArea,
}

/// Chosen physical body part (`Gluetius Maximus`, `Volrath's Motion Sensor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChosenBodyPart {
    Finger,
    Hand,
}

/// Physical location for balancing a card (`Charm School`, `Volrath's Motion Sensor`, `Phyrexian Librarian`, `Plate Spinning`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BalanceLocation {
    YourHead,
    BackOfChosenHand,
    YourBody,
    OneOfYourFingertips,
}

/// Physical posture setup action (`Working Stiff`, `Skull Saucer`, `Get Your Head in the Game`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhysicalPostureSetup {
    StraightenArms,
    PutHeadOnTable,
    TouchObjectToHead(Box<SubjectRef>),
}

/// Trivia category choice (`Trivia Contest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TriviaCategory {
    WhiteCard,
    BlueCard,
    BlackCard,
    RedCard,
    GreenCard,
    ArtifactCard,
    EnchantmentCard,
    InstantCard,
    SorceryCard,
    CreatureCard,
    LandCard,
    PlaneswalkerCard,
    CreatureType,
    Expansion,
    NamedMechanic,
    LegendaryCard,
}

/// Physical entry requirement (`Trapeze Artist`, `Slaying Mantis`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalEntryAction {
    FlippedFromHeightFeet(u32),
    ThrownFromDistanceFeet(u32),
}

/// Typed two-player tabletop contest / mini-game (`Eye to Eye`, `Face to Face`, `Head to Head`, `Mouth to Mouth`, `Side to Side`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabletopContestKind {
    StaringContest,
    RockPaperScissorsBestOfThree,
    SevenQuestions { card: Box<SubjectRef> },
    BreathHoldingContest,
    ArmWrestle,
}

/// Typed prompt for asking a person outside the game (maps to the 4 canonical tabletop honor-system primitives).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BystanderPromptKind {
    /// Yes/No attestation with an explicit quoted question (`Squirrel Dealer`, `Focused Funambulist`).
    YesNoQuoted(String),
    /// Yes/No attestation with a structured game question (`Flavor Judge`, `Bag Check`, `It That Gets Left Hanging`).
    YesNoQuestion(BystanderYesNoQuestion),
    /// Bystander selects an object matching `filter` using `criteria` (`Blue Ribbon`, `Rock Star`, `The Superlatorium`, `Ticking Mime Bomb`).
    ChooseObject {
        filter: Box<ObjectFilter>,
        criteria: BystanderSelectionCriteria,
    },
    /// Bystander rates `subject`'s new art on an integer scale `min..=max` (`Art Appreciation`).
    RateArtOnScale {
        subject: Box<SubjectRef>,
        min: u32,
        max: u32,
    },
    /// Give a bystander a one-word clue not on `card` (`Guess Your Fate`).
    GiveOneWordClue { card: Box<SubjectRef> },
    /// The bystander guesses a word (`Guess Your Fate`).
    GuessWord,
    /// Call someone and ask them to choose a mode (`Phone a Friend`).
    CallAndChooseMode,
}

/// Structured yes/no question posed to a person outside the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BystanderYesNoQuestion {
    /// `Flavor Judge`: "if the story of what will happen makes sense".
    StoryMakesSense,
    /// `Bag Check`: "if <subject> looks dangerous to them".
    LooksDangerous(Box<SubjectRef>),
    /// `It That Gets Left Hanging`: "to high-five <player>".
    HighFive(PlayerRef),
}

/// Structured selection criteria for a bystander object choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BystanderSelectionCriteria {
    /// `Blue Ribbon`: "which creature you control is most deserving of a blue ribbon".
    MostDeservingOfBlueRibbon,
    /// `Rock Star`: "which of them is most like a rock band".
    MostLikeRockBand,
    /// `The Superlatorium`: "the creature that best fits the chosen criteria".
    BestFitsChosenCriteria,
    /// `Ticking Mime Bomb`: "without speaking or indicating any specific creature, pantomime to a person outside the game, then they choose...".
    AfterPantomime,
}

/// Direction to move a counter along a printed numeral track (`Baron Von Count`, `Water Gun Balloon Game`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CounterTrackDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Single weighted option in [`Effect::WeightedBudgetModal`] (`Pick Your Poison`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightedModalMode {
    pub weight: u16,
    pub body: Vec<Effect>,
}

/// Action performed on a randomly chosen card name in [`Effect::ChooseRandomCardFromList`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RandomCardListAction {
    CastCopy {
        without_paying_mana_cost: bool,
        optional: bool,
    },
    CreateTokenCopy,
}

/// Operation for Alchemy `Effect::AdjustIntensity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IntensityOp {
    Increase,
    Decrease,
    Set,
}

/// Named card set for `Effect::ConjureNamedSet` (`Oracle of the Alpha`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConjureSet {
    PowerNine,
}

/// Typed target option for `Effect::AdjustValueChoice` (`Scooch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdjustableTarget {
    TargetCreaturePower,
    TargetPlayerLifeTotal,
    TargetDieRollResult,
}

/// Target of a [`Effect::RerollDie`] action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RerollDieTarget {
    AnyDie,
    ThatDie,
    PlayerRolledDie(PlayerRef),
    ToBreakTies,
}

/// Target of a [`Effect::ReflipCoin`] action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReflipCoinTarget {
    AnyCoin,
    ThatCoin,
}

/// Typed blocker-pile declaration step (e.g., `Camouflage` and remixes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockerPileStep {
    DivideCreaturesIntoPiles {
        filter: Box<ObjectFilter>,
        pile_count: ValueExpr,
    },
    AdditionalPilesForMultiBlockers {
        subject: Box<SubjectRef>,
    },
    AssignPilesAtRandom {
        attackers: Box<SubjectRef>,
    },
    BlockAssignedCreature {
        subject: Box<SubjectRef>,
    },
}

/// Strictly-typed non-dropped rule/restriction note attached to an effect sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectRestrictionNote {
    NewSubtypeCantBe(String),
    NewTargetsCantBeYouOrControlled,
    ChangingTargetsDoesntTriggerNamed(String),
    OnlyCreaturesCanBeEnchanted,
    OnlyChosenPilesCanBlockThisTurn,
    ResolvesIfTargetBecomesIllegal,
    CantReduceSpeedBelow(u8),
    DamageCantBePreventedOrRedirected(SubjectRef),
    LandManaAbilitiesOnlyForChosenCard,
    TriggerOnceEachTurn,
    /// CR 603.2h: `"Do this only once each turn."` limits performing the action (not triggering).
    DoThisOnlyOnceEachTurn,
    PreventDamageInsteadThisWay {
        amount: ValueExpr,
    },
    /// CR 407: Preceding ownership exchange persists outside the game (`This change in ownership is permanent.`).
    OwnershipChangePermanent,
}

/// Typed auction/bidding sub-action for `Effect::BiddingAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BiddingActionKind {
    Start { player: PlayerRef, initial_bid: u16 },
    TopHighBid { player: PlayerRef },
    EndIfHighBidStands,
}

/// Domain of options players vote on in `Effect::Vote`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoteDomain {
    NamedChoices(Vec<String>),
    Player { exclude_self: bool },
    Object(Box<ObjectFilter>),
    ObjectOrPlayer(Box<ObjectFilter>),
    Colors(ColorMask),
}

/// Typed static rule restriction kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleRestrictionKind {
    CantAttack,
    CantBlock,
    CantBlockSubject(Box<SubjectRef>),
    CantBlockOrBeBlockedBy(Box<ObjectFilter>),
    CantAttackOrBlock,
    CantBeBlocked,
    CantBeCountered,
    CantBeCopied,
    CantBeCast,
    CantBeTargetedBy(Box<ObjectFilter>),
    CantBeBlockedBy(Box<ObjectFilter>),
    CantBeBlockedExceptBy(Box<ObjectFilter>),
    CantBeBlockedByMoreThan(u8),
    /// Playtest (`Glimpse, the Unthinkable`): `~ can't be chosen.`
    CantBeChosen,
    CantBeBlockedExceptByCount(u8),
    CantAttackTarget(Box<SubjectRef>),
    CantAttackUnlessDefendingControls(Box<ObjectFilter>),
    CantAttackUnless(Box<ConditionExpr>),
    CantBlockUnless(Box<ConditionExpr>),
    CantAttackOrBlockUnless(Box<ConditionExpr>),
    CanBlockOnly(Box<ObjectFilter>),
    DamageCantBePrevented,
    ActivatedAbilitiesCantBeActivated {
        except_mana: bool,
    },
    MustBeBlocked,
    AreGoaded,
    CantAttackAlone,
    CantBlockAlone,
    CantAttackOrBlockAlone,
    CanOnlyAttackAlone,
    CanOnlyBlockAlone,
    CanOnlyAttackOrBlockAlone,
    CantBecomeUntapped,
    CantBeEnchantedBy(Box<ObjectFilter>),
    CantPhaseOut,
    CantEnterBattlefield {
        from_zones: Vec<ZoneKind>,
    },
    CantHaveCountersPutOn,
    CanBeTargetedWithoutHexproof,
    CantCauseSacrificeOrExile {
        player: PlayerRef,
        include_exile: bool,
        filter: Option<Box<ObjectFilter>>,
    },
    // --- Stage 4B Pillar 5 ---
    CantPhaseIn,
    CantBeSacrificed,
    CantProduceMana,
    CantTransform,
    CantBeTurnedFaceUp {
        during_your_turn: bool,
    },
    CantBeEquipped,
    CantBeEnchanted,
    CantHaveSpecificCounters(CounterKind),
    CantHaveMoreThanCounters {
        kind: CounterKind,
        max: u16,
    },
    CantBeCounteredBy(Box<ObjectFilter>),
    CantBeDestroyedByMultipleSources,
    CantCrewVehicles,
    CantCauseDiscardOrSacrifice(PlayerRef),
    CantCauseSearchLibrary(PlayerRef),
    ActivatedAbilitiesWithTapCantBeActivated,
    CategoryAbilitiesCantBeActivated(ActivationAbilityCategory),
    CantGainControlOfByOthers,
    CantBecomeSuspected,
    CantAttackPlayerAlreadyAttackedThisTurn,
    CantAttackDuringExtraTurns,
    MustBeBlockedByFilter(Box<ObjectFilter>),
    MustBeBlockedByAtLeast(u8),
    CountersCantBeRemoved(CounterKind),
    CombatDamageCantBePrevented,
    DamageNotRemovedDuringCleanup,
    DamageDoesntCauseLifeLoss,
    CanBeTargetedIgnoringHexproof {
        by: PlayerRef,
        hexproof: bool,
        shroud: bool,
    },
    AllAbleMustBlockSelf(Box<ObjectFilter>),
    CombatDamageByFilterCantBePrevented(Box<ObjectFilter>),
    MustBeBlockedByExactly(u8),
    CantBeAttackedExceptBy(Box<ObjectFilter>),
    RevealedAndCantBePlayed,
    // --- Stage 4C Final 422 ---
    CantBeBlockedExceptByFlyingAndChosenPile,
    BlockedOnlyBySameSector,
    DamageToFilterCantBePreventedOrRedirected {
        target_filter: Box<ObjectFilter>,
        redirect_target: Option<Box<SubjectRef>>,
    },
    CantBeRegenerated {
        this_turn: bool,
    },
    CantPlayOrCastExpansion(String),
    CantCastSharingColorWithMostRecentSpell,
    CantDraftRestOfRound,
    CantLookAtPacksMustDraftRandom,
    CantLeaveBattlefield,
    CantBeBeamedUp,
    /// Permanent cannot be bounced to pay the cost of a granted beam me up ability
    /// (e.g. "Scotty can't be beamed up to cast a spell this way"), without blocking
    /// a spell's own printed `Beam me up {COST}` ability.
    CantBeBeamedUpThisWay,
    /// CR 904: Schemes can't be set in motion.
    CantBeSetInMotion,
    /// Permanent can't become tapped unless it's being declared as an attacker (`Ood Sphere`).
    CantBecomeTappedExceptAttacking,
    /// Playtest (`Everlasting Lich`): permanent can't die.
    CantDie,
}

/// Typed player-level static restriction kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerRestrictionKind {
    CantAttack,
    CantBlock,
    CantCastSpells,
    CantActivateAbilities {
        except_mana: bool,
    },
    CastOnlyAsSorcery,
    PlaysWithHandRevealed,
    CantGainLife,
    CantSearchLibraries,
    CantDrawMoreThanOne,
    CantDrawCards,
    CantCastMoreThanOnePerTurn,
    NoMaxHandSize,
    CantWinGame,
    CantLoseGame,
    CantPlayFromHand,
    DontLoseUnspentMana(ColorMask),
    ConvertUnspentMana(ColorMask),
    CantCastDuringEarlyTurns {
        max_turn: u8,
    },
    // --- Stage 4B Pillar 5 ---
    CantPayLifeForCosts {
        except_mana: bool,
    },
    CantActivateLoyaltyAbilities,
    CantCycle,
    CantSpendManaToCastSelf,
    /// Player can't cast the source card (`X`: `That opponent can't cast ~`).
    CantCastSelf,
    CantVentureMoreThanOncePerTurn,
    CantGetPoisonCounters,
    CantPlayLands,
    CantPlayLandsFromGraveyard,
    CantCastSpellsFromGraveyard,
    CantLoseLife,
    OnlyUntapChosenType(CardTypeMask),
    RevealEachCardDrawn,
    CantActivateNonManaOrLoyalty,
    LifeTotalCantChange,
    CantBecomeMonarch,
    CantBlockWithMoreThanOne,
    DrawFromBottom,
    /// Playtest (`Heart of a Duelist`): may draw cards from anywhere in your library.
    MayDrawFromAnywhereInLibrary,
    /// Playtest (`Terry Pin, Turboturtle`): may ignore "Activate only as a sorcery" while activating abilities.
    IgnoreSorceryActivationRestriction,
    /// Playtest (`Rule with an Even Hand`): player can't attack with an odd (or even) number of creatures.
    CantAttackWithCreatureCountParity {
        odd: bool,
    },
    PlayAnyNumberOfLands,
    AttackOnlyChosenDirection {
        include_planeswalkers: bool,
    },
    /// Targeting restriction forbidding choosing the same player as a target more than once.
    CantTargetSamePlayerMoreThanOnce,
    /// Unglued (`Mine, Mine, Mine!`): players don't lose the game for drawing from an empty library.
    CantLoseForEmptyLibrary,
}

/// Permitted action under a `StaticAbility::OnlyPlayersCan` exclusivity rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerActionPermission {
    CastSpells,
    AttackWithCreatures,
}

/// Category of keyworded or named activated abilities for [`ActivationCostScope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivationAbilityCategory {
    Equip,
    Boast,
    Cycling,
    Ninjutsu,
    Unearth,
    Encore,
    Loyalty,
    Exhaust,
    /// CR 702.180: Non-mana exhaust ability (`an exhaust ability that isn't a mana ability`).
    ExhaustNonMana,
    PowerUp,
    // --- Stage 4B Pillar 5 ---
    Outlast,
    Eternalize,
    Embalm,
    Plot,
    Warp,
    Bestow,
}

/// Scope of activated abilities affected by [`StaticAbility::ActivationCostModifier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivationCostScope {
    /// Inline cost modifier applying only to the enclosing ability (`This ability costs ...`).
    ThisAbility,
    /// Self permanent's equip ability (`~'s equip ability costs {M} less to activate [if it targets <flt>]`).
    SelfEquip {
        target_filter: Option<Box<ObjectFilter>>,
    },
    /// Any activated ability (`Activated abilities cost ...`).
    Any { except_mana: bool },
    /// Activated abilities of objects matching `filter` (`Activated abilities of <flt> cost ...`).
    OfObjects {
        filter: Box<ObjectFilter>,
        except_mana: bool,
    },
    /// Activated abilities of a specific keyword/category (`Equip`, `Cycling`, `Boast`, etc.).
    Category {
        kind: ActivationAbilityCategory,
        source_filter: Option<Box<ObjectFilter>>,
    },
    /// Activated abilities that target an object matching `target_filter`.
    Targeting {
        equip_only: bool,
        source_filter: Option<Box<ObjectFilter>>,
        target_filter: Box<ObjectFilter>,
    },
}

/// Zone/card visibility rule kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisibilityKind {
    LookAtTop(ZoneRef),
    LookAtExiledWithSelf,
    PlayWithTopRevealed,
    PlayWithTopOnForeheadRevealedToOthers,
}

/// Play/cast permission mode across zones, timing, and alternative costs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CastPermissionMode {
    PlayFromZone {
        top_only: bool,
        lands: bool,
        spells: bool,
    },
    CastFromZone,
    AsThoughFlash {
        extra_cost: Option<Box<Cost>>,
    },
    OncePerTurn {
        free: bool,
        alt_cost: Option<Vec<Cost>>,
    },
    FirstSpellFree,
    WithoutPaying,
    /// Playtest (`Form of the Mulldrifter`, `The Colossal Dreadmaw`): cast cards as though they were the named card.
    AsThoughNamedCard(String),
    AlternativeCost(Vec<Cost>),
}

/// Trigger-count modification rule kind (doublers and suppression).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerModifierKind {
    AdditionalTriggers,
    AdditionalOnEnters,
    AdditionalOnDies,
    AdditionalOnEntersOrLeaves,
    AdditionalOnAttacks,
    AdditionalOnSpellCastOrCopy,
    AdditionalOnCombatDamageToPlayer,
    EntersDontTrigger,
    AdditionalOnAbility,
    // --- Stage 4B Pillar 5 ---
    EntersOrDiesDontTrigger,
    AdditionalOnTurnFaceUp,
    AdditionalOnDealtDamage,
    AdditionalOnDungeonRoom,
    WardDontTrigger,
}

/// Hand-size modification rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandSizeRule {
    Delta(i16),
    Set(ValueExpr),
}

/// Subject-scoped static rule kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectStaticRule {
    CanAttackWithDefender,
    /// CR 113.1 / 702.10b: Can attack as though it had haste without granting the Haste keyword.
    CanAttackAsThoughHaste,
    DoesntUntap,
    MustAttack,
    CanBlockAdditional(u8),
    CanBlockAnyNumber,
    EntersTapped,
    EntersUntapped,
    MayNotUntap,
    AllCreatureTypes,
    UntapDuringEachOtherUntap,
    /// Permanent untaps during each player's untap step (`Horizon Boughs`).
    UntapDuringEachPlayerUntap,
    AdditionalTypesChosen,
    IsChosenColor,
    IsChosenType,
    AssignDamageByToughness,
    /// Playtest (`Narod, the Beige Flower`): creature assigns combat damage equal to its mana value rather than its power.
    AssignDamageByManaValue,
    AssignDamageAsUnblocked,
    AllMustBlock,
    IgnoreKeywordForBlocking(KeywordKind),
    CopyActivatedAbilities(ObjectFilter),
    RemoveTypes(CardTypeMask),
    SetSupertypes {
        supertypes: SupertypeMask,
        keep_existing: bool,
    },
    LoseAllLandTypes,
    LoseAllCreatureTypes,
    /// If a triggered ability of the subject triggers, that ability triggers an additional time
    /// (e.g. `Lwaxana Troi, Charming Guest`, CR 603.2d).
    TriggersAdditionalTime,
    SetColors {
        colors: ColorMask,
        keep_existing: bool,
    },
    LoseKeywords(Vec<KeywordSpec>),
    CantHaveOrGainKeywords(Vec<KeywordSpec>),
    // --- Stage 4B Pillar 5 ---
    CanAttackOpponentsAsThoughHaste,
    CanBlockAdditionalExpr(ValueExpr),
    SetNameAndCreatureTypeLastChosen,
    MustAttackPlayer(PlayerRef),
    UseToughnessForAction {
        crew: bool,
        saddle: bool,
        station: bool,
    },
    PowerMultiplierForAction {
        crew: bool,
        saddle: bool,
        station: bool,
        station_spacecraft_only: bool,
        factor: u8,
    },
    PowerBonusForAction {
        crew: bool,
        saddle: bool,
        station: bool,
        station_spacecraft_only: bool,
        bonus: u8,
    },
    CanBlockAsThoughUntapped,
    BoastTwicePerTurn,
    AssignDamageAsPositivePower,
    HasChosenAbilities,
    EveryNonbasicLandType {
        keep_existing: bool,
    },
    IsChosenColorWithKeep {
        keep_existing: bool,
    },
    LethalDamageByPower,
    ExtraPowerUpActivation,
    /// Unstable (`Do-It-Yourself Seraph`): has the text box of each card exiled with self in addition to its own.
    HasTextBoxOfExiledWithSelf,
    /// Unstable (`Over My Dead Bodies`): creature cards in graveyards can attack and block as though on the battlefield.
    CanAttackAndBlockAsThoughOnBattlefield,
    /// Unstable (`Over My Dead Bodies`): can block or be blocked only by objects matching `filter`.
    CanBlockOrBeBlockedOnlyBy(Box<ObjectFilter>),
    /// Unstable (`Yet Another Aether Vortex`): object is also on the battlefield under its owner's control.
    AlsoOnBattlefieldUnderOwnersControl,
    /// This creature must block if able. AllMustBlock instead attracts blockers to an attacker.
    MustBlockEachCombatIfAble,
}

/// Scope of attachments retained by a `"This effect doesn't remove ..."` clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetainAttachmentScope {
    /// `"This effect doesn't remove ~"` (self Aura only).
    SelfOnly,
    /// `"This effect doesn't remove Auras"` (all Auras).
    Auras,
    /// `"This effect doesn't remove Auras [that are] already attached to it/them/those <noun>"`.
    AurasAlreadyAttached,
    /// `"This effect doesn't remove Auras and Equipment [you control] that are already attached to it"`.
    AurasAndEquipmentAlreadyAttached { you_control: bool },
}

/// Zero-argument or scalar global static card flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaticFlagKind {
    CanBeCommander,
    MayExertOnAttack,
    DontLoseForZeroLife,
    EntersUnderOpponentControl,
    AppliesInAllZones,
    FlashSacrificeAtCleanup,
    NamedSourcesCantActivate,
    LoyaltyAsInstant,
    AllColors,
    EntersPrepared,
    AnyNumberInDeck,
    DraftFaceUp,
    RetainAttachment(RetainAttachmentScope),
    CostReductionRule,
    CrewPowerBonus(i32),
    // --- Stage 4B Pillar 5 ---
    DevotionBonus(u8),
    NotLegendaryIfToken,
    ControlOpponentsWhileSearching,
    VoteAdditionalTime,
    ChooseColorBeforeGame,
    DamageAsThoughWither,
    AttackingPlayerChoosesBlockers,
    DeckMaxCopies(u8),
    DamageToYouAsInfect,
    MinimumSpellCost(u8),
    UnspentManaLossDealsDamage,
    GainLifeFromRadiation,
    ChangeAllColorWordsToChosen,
    ActivateExhaustAsThoughNotActivated,
    XCantBeZero,
    /// CR 407.1: Remove this card from your deck before playing if not playing for ante.
    RemoveFromDeckUnlessPlayingForAnte,
    /// Conspiracy (`Power Play`): You are the starting player (random tiebreaker if multiple).
    YouAreStartingPlayer,
}

/// Class / Leveler card structural marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LevelMarker {
    ClassLevel(u8),
    Band { min: u8, max: Option<u8> },
    BasePT(i32, i32),
}

/// Filter-scoped static rule kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterStaticKind {
    DoubleDamage,
    AlsoAttacksIfAble,
    ActivateAbilitiesAsHaste,
    SpendManaAsAnyColor,
    SpendManaAsAnyType,
    SpendManaAsAnyColorForAbilities,
    SpendManaAsAnyTypeForAbilities,
    AttachmentRestriction,
}

/// Typed static ability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaticAbility {
    ContinuousModifyPT {
        subject: SubjectRef,
        power: PtDelta,
        toughness: PtDelta,
        grant_keywords: Vec<KeywordSpec>,
        scale: Option<Box<ValueExpr>>,
        condition: Option<ConditionExpr>,
    },
    GrantKeywords {
        subject: SubjectRef,
        keywords: Vec<KeywordSpec>,
        condition: Option<ConditionExpr>,
    },
    GrantAbility {
        subject: SubjectRef,
        ability: Box<CompiledFaceV2>,
        condition: Option<ConditionExpr>,
    },
    CostModifier {
        subject: ObjectFilter,
        #[serde(default)]
        self_spell: bool,
        delta: ManaCost,
        less: bool,
        scale: Option<ValueExpr>,
        min_mana: Option<u8>,
        condition: Option<ConditionExpr>,
    },
    RuleRestriction {
        subject: Option<SubjectRef>,
        rule: RuleRestrictionKind,
        condition: Option<ConditionExpr>,
    },
    PlayerRestriction {
        player: PlayerRef,
        restriction: PlayerRestrictionKind,
        condition: Option<ConditionExpr>,
    },
    /// Exclusivity rule (`only <players> can <permissions>`).
    OnlyPlayersCan {
        players: Vec<PlayerRef>,
        permissions: Vec<PlayerActionPermission>,
    },
    SkipStep {
        player: PlayerRef,
        step: TurnStepAst,
    },
    SetSubtypes {
        subject: SubjectRef,
        subtypes: Vec<String>,
        keep_existing: bool,
    },
    SetCardTypes {
        subject: SubjectRef,
        card_types: CardTypeMask,
        keep_existing: bool,
    },
    Conditional {
        condition: ConditionExpr,
        inner: Box<StaticAbility>,
    },
    RemoveAllAbilities {
        subject: SubjectRef,
        except_mana: bool,
    },
    SetBasePT {
        subject: SubjectRef,
        power: i32,
        toughness: i32,
    },
    AdditionalCost {
        costs: Vec<Cost>,
        optional: bool,
        spell_filter: Option<ObjectFilter>,
    },
    AlternativeCost(Vec<Cost>),
    DynamicBasePT {
        subject: Option<SubjectRef>,
        power: Option<ValueExpr>,
        toughness: Option<ValueExpr>,
    },
    EntersWithCountersStatic {
        subject: SubjectRef,
        kind: CounterKind,
        count: ValueExpr,
        additional: bool,
        condition: Option<ConditionExpr>,
    },
    ControlEnchanted {
        controller: PlayerRef,
    },
    ActivationCostModifier {
        scope: ActivationCostScope,
        activator: Option<PlayerRef>,
        delta: ManaCost,
        less: bool,
        scale: Option<ValueExpr>,
        min_mana: Option<u8>,
        condition: Option<ConditionExpr>,
    },
    CantUntapMoreThan {
        player: PlayerRef,
        max: u8,
        filter: Option<ObjectFilter>,
        condition: Option<ConditionExpr>,
    },
    PreventDamageStatic {
        combat_only: bool,
        noncombat_only: bool,
        source: Option<SubjectRef>,
        target: Option<SubjectRef>,
    },
    AdditionalLandPlayStatic {
        player: PlayerRef,
        extra: u8,
    },
    CantCastSpellsMatching {
        player: PlayerRef,
        filter: ObjectFilter,
        condition: Option<ConditionExpr>,
    },
    MaxAttackersPerCombat {
        max: u8,
        target: Option<SubjectRef>,
    },
    RevealOpeningHand {
        effect: Vec<Effect>,
    },
    LegendRuleDoesntApply(Option<ObjectFilter>),
    ConditionalReplacement {
        condition: ConditionExpr,
        replacement: Box<Replacement>,
    },
    AttackTax {
        target: SubjectRef,
        cost: Cost,
        per_creature: bool,
    },
    BindVariable {
        var: VarName,
        expr: ValueExpr,
        inner: Box<StaticAbility>,
    },
    NextSpellModifier {
        filter: ObjectFilter,
        effect: Box<StaticAbility>,
    },
    VisibilityRule {
        player: PlayerRef,
        kind: VisibilityKind,
    },
    ZoneCastPermission {
        player: PlayerRef,
        filter: Option<ObjectFilter>,
        subject: Option<SubjectRef>,
        zone: Option<ZoneRef>,
        mode: CastPermissionMode,
        condition: Option<ConditionExpr>,
    },
    TriggerModifier {
        kind: TriggerModifierKind,
        filter: ObjectFilter,
        permanent_filter: Option<ObjectFilter>,
        extra_count: u8,
    },
    HandSize {
        player: PlayerRef,
        rule: HandSizeRule,
    },
    SubjectRule {
        subject: SubjectRef,
        rule: SubjectStaticRule,
        condition: Option<ConditionExpr>,
    },
    GlobalFlag(StaticFlagKind),
    LevelStructure(LevelMarker),
    FilterRule {
        filter: ObjectFilter,
        kind: FilterStaticKind,
    },
    SameIsTrueFor {
        keywords: Vec<KeywordSpec>,
    },
    KeywordCostFormula {
        keyword: KeywordKind,
        extra_cost: Option<Vec<Cost>>,
    },
    Compound(Vec<StaticAbility>),
    // --- Stage 4B Pillar 5 ---
    CompanionRestriction(Box<ConditionExpr>),
    CountersRemainOnZoneChange {
        subject: SubjectRef,
        exclude_zones: Vec<ZoneKind>,
    },
    MaxBlockersPerCombat(u8),
    BaseStatSingle {
        subject: SubjectRef,
        stat: StatKind,
        value: i32,
    },
    IsCopyOf {
        subject: SubjectRef,
        source: SubjectRef,
    },
    HasAbilitiesOf {
        subject: SubjectRef,
        source: SubjectRef,
        scope: AbilityCopyScope,
        exclude_loyalty: bool,
    },
    DontDieForZeroLoyalty(ObjectFilter),
    BlockAsThoughKeyword {
        subject: SubjectRef,
        filter: ObjectFilter,
        keyword: KeywordKind,
    },
    KeywordCostModifier {
        keyword: KeywordKind,
        delta: ManaCost,
        less: bool,
        zone: Option<ZoneRef>,
        any_players_turn: bool,
    },
    AsBecomesAttached(Vec<Effect>),
    CastFromZoneUsingKeyword {
        filter: Option<ObjectFilter>,
        zones: Vec<(ZoneRef, bool)>,
        keyword: KeywordKind,
    },
    HasAllNonlegendaryCreatureNames(SubjectRef),
    SetNameStatic {
        subject: SubjectRef,
        name: String,
    },
    CanAttackPlayersAsThoughNoDefender {
        subject: SubjectRef,
        condition: ConditionExpr,
    },
    EachPlayerMustRedirectTarget {
        player: PlayerRef,
        source_filter: Option<ObjectFilter>,
        filter: ObjectFilter,
    },
    EquipWithRestriction {
        cost: Vec<Cost>,
        restriction: ActivationRestriction,
    },
    MayRevealFirstCardDrawn {
        rider: Vec<Effect>,
    },
    ContinuesUntilEndOfTurnIfLeaves,
    KeywordWithRestriction {
        keyword: KeywordSpec,
        restriction: ActivationRestriction,
    },
    SpendColorAsColor {
        from: ColorMask,
        to: Option<ColorMask>,
        self_activations_only: bool,
    },
    LookAdditionalCards {
        action: ScaledPlayerAction,
        extra: u8,
    },
    EntersAsCopyOfStatic {
        filter: ObjectFilter,
        source: SubjectRef,
    },
    MayEnterTappedWithRider {
        rider: Vec<Effect>,
    },
    AsFilterEntersMutate {
        filter: ObjectFilter,
        mutation: ObjectMutation,
    },
    AdditionalNonManaCost {
        subject: ObjectFilter,
        is_activation: bool,
        mana_abilities_only: bool,
        self_only: bool,
        cost: Cost,
        scale: Option<ValueExpr>,
    },
    CostModifierMaxCap {
        inner: Box<StaticAbility>,
        max: ManaCost,
    },
    PtModifierMaxCap {
        inner: Box<StaticAbility>,
        max: i32,
    },
    CumulativeUpkeepAction {
        body: Vec<Effect>,
    },
    ProtectionFromDynamic {
        subject: SubjectRef,
        predicate: FilterPredicate,
    },
    ActivateGrantedAbilitiesOnceEachTurn,
    SpendAnyColorForGrantedAbilities,
    PayAlternativeKeywordCost {
        subject: Option<SubjectRef>,
        keyword: Option<KeywordKind>,
        category: Option<ActivationAbilityCategory>,
        first_each_turn: bool,
        alt_cost: Vec<Cost>,
    },
    CastFromHandWithCostReduction {
        condition: ConditionExpr,
        alt_cost: Vec<Cost>,
    },
    ActivateLoyaltyTwiceEachTurn(Option<SubjectRef>),
    AfterDieRollModifyResult {
        cost: Cost,
        delta: i8,
        once_each_turn: bool,
    },
    SubjectNoLongerSnow(SubjectRef),
    CastWhileSearchingLibrary,
    MulliganExileHandDraw,
    LandwalkOfBasicTypesAmong {
        subject: SubjectRef,
        filter: ObjectFilter,
    },
    IgnoreEffectWithCost {
        player: PlayerRef,
        cost: Cost,
        duration: Duration,
        inner: Option<Box<StaticAbility>>,
    },
    ZoneCastPermissionExt {
        player: PlayerRef,
        filter: Option<ObjectFilter>,
        zones: Vec<(ZoneRef, bool)>,
        mode: CastPermissionMode,
        spend_as_any_color: bool,
        mana_source_filter: Option<ObjectFilter>,
        on_cast_rider: Option<Vec<Effect>>,
        condition: Option<ConditionExpr>,
    },
    EntersWithCopyOfEachCounterKindOnSelf {
        subject: SubjectRef,
    },
    LookAtFaceDownAnyTime {
        player: PlayerRef,
        filter: ObjectFilter,
    },
    LookAtSubjectAnyTime {
        player: PlayerRef,
        subject: SubjectRef,
    },
    AssignAttackerDamage {
        filter: ObjectFilter,
        attacking_you_only: bool,
        divide_as_chosen: bool,
    },
    UnlockCostReduction(ManaCost),
    ActivateFromHandAnyTime {
        subject: SubjectRef,
    },
    DiscardAnyTimeAsInstant {
        player: PlayerRef,
        subject: SubjectRef,
    },
    PayLifeInsteadOfManaSymbol {
        symbol: ManaSymbol,
        life: u16,
    },
    DrawDuringStep {
        player: PlayerRef,
        step_owner: StepOwner,
    },
    PlayerCantSacrificeForCosts {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        except_mana: bool,
        condition: Option<ConditionExpr>,
    },
    PlayerCantSacrificeSubject {
        player: PlayerRef,
        subject: Box<SubjectRef>,
        condition: Option<ConditionExpr>,
    },
    PlayerCantPlayLandsMatching {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        condition: Option<ConditionExpr>,
    },
    PlayerCantChooseUntappedTarget {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        condition: Option<ConditionExpr>,
    },
    PlayerMustAttackWithAtLeastOne {
        player: PlayerRef,
        filter: Option<Box<ObjectFilter>>,
        target: Option<Box<SubjectRef>>,
        condition: Option<ConditionExpr>,
    },
    // --- Stage 4C Final 422 ---
    DraftPhaseRule {
        timing: DraftTiming,
        body: Vec<Effect>,
    },
    DeckMaxCopiesNamed {
        max: u8,
        name: String,
    },
    EffectsCountAsNamed {
        spell_name: String,
        count_as: String,
    },
    LoyaltyAbilitiesCostAdditionalDelta(i8),
    FirstCardForetellCost(ManaCost),
    FirstSpellWithManaSourceGainsKeyword {
        source: ObjectFilter,
        keyword: KeywordKind,
    },
    AsYouCascade(Vec<Effect>),
    SpendOnlyColoredManaOnX,
    MaxOneManaPerColorSpentThisWay,
    HasFullTextOf {
        subject: SubjectRef,
        source: SubjectRef,
        extra_ability: Option<Box<CompiledFaceV2>>,
    },
    HasStatsAndTypesOf {
        subject: SubjectRef,
        source: SubjectRef,
        keep_subtypes: Vec<String>,
        last_only: bool,
    },
    HasAbilitiesOfStickers {
        subject: SubjectRef,
        filter: Option<Box<ObjectFilter>>,
    },
    LandsOfFirstChosenTypeAreSecond,
    AssignCombatDamageFlexible {
        subject: SubjectRef,
        target_filter: Box<ObjectFilter>,
        divided_among_defending_and_creatures: bool,
        single_defending_creature: bool,
    },
    AttackingDoesntTapCreatures {
        condition: Option<ConditionExpr>,
    },
    TapLandForManaColorOverride {
        filter: ObjectFilter,
        produce: ManaSpec,
        condition: Option<ConditionExpr>,
    },
    DeckAlsoAllowsLands {
        inner: Box<StaticAbility>,
    },
    CopyKeywordExceptions(Vec<CopyException>),
    CommanderDeckRule(CommanderDeckRuleKind),
    PlayerCantSacrifice {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
        condition: Option<ConditionExpr>,
    },
    AsSetInMotion(Vec<Effect>),
    /// CR 901: Blank rolls of the planar die are treated as `{CHAOS}` rolls (`Chaotic Aether`).
    PlanarDieBlankIsChaos,
    /// CR 116.2: Special action usable any time the specified player could cast a sorcery (`Talon Gates`).
    SorcerySpeedSpecialAction {
        player: PlayerRef,
        body: Vec<Effect>,
    },
    /// CR 309: Entry restriction requiring a specific venture action to enter this dungeon (`Undercity`).
    EnterDungeonOnlyVia(PlayerActionKind),
    /// CR 702.179: Maximum speed cap rule (`Max speed is 4`).
    MaxSpeed(u8),
    /// Player(s) play additional card(s) each turn (`The bosses play an additional card each turn.`).
    AdditionalCardPlayStatic {
        player: PlayerRef,
        extra: u8,
    },
    /// CR 730.2: Turn-based day/night state transition effect (`As it becomes day/night, transform all ...`).
    OnDayNightTransition {
        becomes_night: bool,
        body: Vec<Effect>,
    },
    /// CR 730.2b: Permanents with daybound enter the battlefield nightbound (`Permanents enter the battlefield nightbound.`).
    PermanentsEnterNightbound,
    /// CR 730.2a: Turn-based day/night shift rule based on spells cast during a player's own turn.
    DayNightShiftRule {
        min_spells: Option<u8>,
        max_spells: Option<u8>,
        becomes_night: bool,
    },
    /// CR 704 override (`Rules Lawyer`): State-based actions don't apply to the specified player and/or permanents.
    StateBasedActionsDontApply {
        player: PlayerRef,
        filter: Option<Box<ObjectFilter>>,
    },
    /// Conspiracy (`Advantageous Proclamation`): Modify minimum deck size by a signed delta.
    ModifyMinimumDeckSize {
        player: PlayerRef,
        delta: i32,
    },
    /// Conspiracy (`Emissary's Ploy`): Pregame number choice before drawing opening hand.
    BeforeOpeningHandChoice {
        choices: Vec<u32>,
    },
    /// Conspiracy (`Sovereign's Realm`): Starting deck restriction and/or starting hand size override.
    StartingDeckRestriction {
        forbidden_cards: Option<Box<ObjectFilter>>,
        starting_hand_size: Option<u8>,
    },
    /// Conspiracy (`Backup Plan`): Draw an additional opening hand and shuffle unkept hands before mulligans.
    AdditionalOpeningHand {
        cards: u32,
        shuffle_unkept_before_mulligans: bool,
    },
    /// Unstable (`Wall of Fortune`): tap an untapped permanent matching `filter` to have `target_player` reroll a die.
    TapToRerollDie {
        filter: Box<ObjectFilter>,
        target_player: PlayerRef,
    },
    /// Unstable (`Squirrel-Powered Scheme`): modify the result of each die rolled by `player` by `delta`.
    ModifyDieRollResult {
        player: PlayerRef,
        delta: i32,
    },
    /// `The top card of your library is a Food token. [It's still a card.]` (`All-You-Can-Eat Buffet`).
    TopOfLibraryIsFoodToken {
        player: PlayerRef,
        still_card: bool,
    },
    /// Unstable (`Ninja`): you may activate this card's augment ability any time you could cast an instant.
    ActivateAugmentAsInstant,
    /// Unstable (`Graveyard Busybody`): all graveyards are also your graveyards.
    AllGraveyardsAreAlsoYours,
    /// Playtest (`You Compleat Me`): player's maximum life total is capped at `max`.
    MaximumLifeTotal {
        player: PlayerRef,
        max: ValueExpr,
    },
    /// Commander Bounty variant (`Wanted!`): deck setup and turn-based bounty offering/escalation rules.
    BountyVariantRule(BountyRuleKind),
    /// Commander Bounty variant (`Wanted!`): escalating reward levels 1..=N.
    BountyRewardLevels(Vec<BountyRewardLevel>),
    /// Un-set (`Pinkie Pie`): your party consists of each permanent matching `filter`, and your party is always full.
    PartyIsAlwaysFull {
        filter: Box<ObjectFilter>,
    },
    /// Unstable (`The Grand Calcutron`): players can play only the first card of their program.
    CanPlayOnlyFirstCardOfProgram(PlayerRef),
    /// Unstable (`Animate Library`): enchanted library becomes a creature on the battlefield with P/T equal to its card count.
    AnimateLibrary {
        subject: SubjectRef,
        types: CardTypeMask,
        on_battlefield: bool,
        pt: ValueExpr,
        keeps_library: bool,
    },
    /// Unstable (`X`): player may activate abilities of `subject` while it is in `zone`.
    MayActivateAbilitiesFromZone {
        player: PlayerRef,
        subject: SubjectRef,
        zone: ZoneRef,
    },
    /// Playtest (`Stack of Paperwork`): combat damage uses the stack.
    CombatDamageUsesTheStack,
    /// Playtest (`Queue of Beetles`): the stack resolves FIFO instead of LIFO.
    StackIsFifo,
    /// Playtest (`Runed Terror`): players take phases sequentially instead of turns as normal.
    SequentialPhases,
    /// Playtest (`Intangible Vibes`): matching objects are considered tokens.
    ObjectsAreTokens(SubjectRef),
    /// Playtest (`High Troller`): targets of matching spells and abilities are chosen randomly.
    TargetsChosenRandomly(Box<ObjectFilter>),
    /// Playtest (`Buried Ogre`, `Rift`): pregame option to start the game with this card in `zone`, with optional rider effects.
    PregameStartInZone {
        zone: ZoneRef,
        rider: Vec<Effect>,
    },
    /// Playtest (`Five Kids in a Trenchcoat`): subject counts as `count` matching objects for spells and effects that count them.
    CountsAsMultipleObjects {
        subject: SubjectRef,
        count: u16,
        as_filter: Box<ObjectFilter>,
        counted_filter: Box<ObjectFilter>,
    },
    /// Unfinity (`Claire D'Loon, Joy Sculptor`): tokens owned by `owner` become cards that are still tokens.
    TokensBecomeCards {
        owner: PlayerRef,
    },
    /// Playtest (`Siege Elemental`): matching creatures can block (e.g. `Tapped creatures can block`).
    CanBlock(SubjectRef),
    /// Playtest (`A Good Thing`): sources matching `source_filter` can't perform any of `actions` on `subject`.
    CantAffectWithActions {
        source_filter: Box<ObjectFilter>,
        subject: SubjectRef,
        actions: Vec<ForbiddenActionKind>,
    },
    /// Unstable (`Snickering Squirrel`): you may tap this creature to modify the result of a die rolled by `roller` by `delta`.
    TapToModifyDieRoll {
        delta: i32,
        roller: PlayerRef,
    },
    /// Playtest (`Maro's Gone Nuts`): double any effect that doubles.
    DoubleDoublingEffects,
    /// Playtest (`Orb of Origin`): matching artifacts are mono and continuous.
    ObjectsAreMonoAndContinuous(Box<ObjectFilter>),
    /// Playtest (`Spuzzem Strategist`): `player` makes all choices for objects matching `filter`.
    MakeAllChoicesFor {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Playtest (`Enroll in the Coalition`): while choosing targets, opponents must choose at least one `subtype` if able.
    OpponentsMustTargetSubtypeIfAble {
        subtype: String,
    },
    /// Playtest (`Impatient Iguana`): opening-hand reveal action.
    OpeningHandRevealAction {
        condition: Option<ConditionExpr>,
        effects: Vec<Effect>,
    },
    /// Playtest (`No-Regrets Egret`): reveal from hand any time you could mulligan to perform `effects`.
    MulliganRevealAction {
        effects: Vec<Effect>,
    },
    /// Playtest (`Glimpse, the Unthinkable`): `The name ~ can't be chosen.`
    SelfNameCantBeChosen,
    /// Playtest (`Ruff, Underdog Champ`): subtype alias (e.g. `Hounds are Dogs.`).
    SubtypeCountsAsSubtype {
        from: String,
        to: String,
    },
    /// Unhinged (`Staying Power`): `"Until end of turn" and "this turn" effects don't end.`
    UntilEndOfTurnEffectsDontEnd,
    /// Unhinged (`Gleemax`): you choose all targets for all spells and abilities.
    YouChooseAllTargets,
    /// Unfinity (`Far Out`): rather than choose the indicated number of modes, choose one or more modes.
    ChooseAnyNumberOfModes {
        no_repeat_modes: bool,
    },
    /// Unhinged (`R&D's Secret Lair`): play cards as written; ignore all errata.
    PlayCardsAsWrittenIgnoreErrata,
    /// Unstable (`Party Crasher`): `subject` can attack once each combat during each opponent's turn.
    CanAttackDuringOpponentsTurns {
        subject: SubjectRef,
    },
    /// Unfinity (`Icing Manipulator`): each `counter` on a `host_filter` is also a `token` token.
    CountersAreAlsoPredefinedTokens {
        counter: CounterKind,
        host_filter: Box<ObjectFilter>,
        token: PredefinedToken,
    },
    /// Unglued (`Cardboard Carapace`): for each other card named `card_name` (`None` = `~`) outside the game, `subject` gets +P/+T.
    GrantBonusPerOutsideCard {
        subject: SubjectRef,
        card_name: Option<String>,
        power: i16,
        toughness: i16,
    },
    /// Playtest (`Yawgmoth's Day Planner`): only mana produced by abilities that caused you to lose life may be spent to cast spells via the preceding permission.
    CastPermissionOnlyLifeLossMana,
    /// Playtest (`Omnipresent Impostor`): `subject` has all card names.
    HasAllCardNames {
        subject: SubjectRef,
    },
    /// Playtest (`Omnipresent Impostor`): while searching `library_owner`'s library for `search_subject`, you may choose `~` as one of those cards.
    MayChooseSelfWhileSearchingLibrary {
        library_owner: ZoneOwner,
        search_subject: Box<SubjectRef>,
    },
    /// Playtest (`Pithing Spyglass`): all objects matching `filter` in all zones lose the chosen keyword ability or ability word and all text tied to it.
    LoseChosenKeywordOrAbilityWordAllZones {
        filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Richard Garfield, Ph.D.`): play objects matching `play_filter` as though they were other objects matching `other_filter` of your choice with the same mana cost.
    MayPlayCardsAsOtherCardsWithSameManaCost {
        play_filter: Box<ObjectFilter>,
        other_filter: Box<ObjectFilter>,
        no_repeat_names: bool,
    },
    /// Playtest (`Pokey, the Scallywagg`): if you would flip a coin, you may instead roll a d20 (1-10 tails, 11-20 heads).
    SwapCoinFlipWithD20,
    /// Playtest (`Pokey, the Scallywagg`): if you would roll a d20, you may instead flip a coin (tails 1, heads 20).
    SwapD20WithCoinFlip,
    /// Unfinity (`It Came from Planet Glurg`): you may have `~` enter as a copy of X different objects matching `filter`.
    EntersAsCopyOfXDifferentCreatures {
        filter: Box<ObjectFilter>,
    },
    /// Unsanctioned (`B.O.B.`): the number of loyalty counters on `subject` is equal to `count`.
    LoyaltyEqualsCount {
        subject: SubjectRef,
        count: ValueExpr,
    },
    /// Playtest (`Starting Town NPC`): cards matching `filter` have an Adventure with `mana_cost`, `name`, `card_types`, and `body`.
    GrantAdventureToCards {
        filter: Box<ObjectFilter>,
        mana_cost: ManaCost,
        name: String,
        card_types: CardTypeMask,
        body: Vec<Effect>,
    },
    /// Playtest (`Squidnapper`): `Ransom — <cost>` static ability declaring the ransom payment cost.
    Ransom {
        cost: Vec<Cost>,
    },
    /// Playtest (`Planeswalkerificate`): `subject`'s toughness becomes its loyalty.
    ToughnessBecomesLoyalty {
        subject: SubjectRef,
    },
    /// Playtest (`Planeswalkerificate`): `subject` gains the specified loyalty abilities.
    GrantLoyaltyAbilities {
        subject: SubjectRef,
        abilities: Vec<Ability>,
    },
    /// Playtest (`Marchesa's Surprise Party`): Conspiracy Secret Mission with secretly chosen `conditions` and `reward`.
    SecretMission {
        conditions: Vec<ConditionExpr>,
        reward: Vec<Effect>,
    },
    /// Playtest (`Throat Wolf`): you may cast `subject` during an opponent's combat phase.
    MayCastDuringOpponentsCombat {
        subject: SubjectRef,
    },
    /// Playtest (`Throat Wolf`): after each opponent's first combat phase of each turn, there is an additional combat phase in which only `only_attacker` can attack.
    AdditionalCombatAfterOpponentsFirstCombat {
        only_attacker: SubjectRef,
    },
    /// Unhinged (`Topsy Turvy`): the phases of each player's turn are reversed.
    ReverseTurnPhases,
    /// Unhinged (`Topsy Turvy`): the turn order is reversed.
    ReverseTurnOrder,
    /// Unfinity (`Staff of the Letter Magus`): as this enters, choose a consonant other than `excluded`.
    AsEntersChooseConsonantExcluding {
        excluded: Vec<char>,
    },
    /// Unfinity (`Vorthos, Steward of Myth`): as this enters, choose a named Magic character.
    AsEntersChooseNamedMagicCharacter,
    /// Unhinged (`Look at Me, I'm R&D`): as this enters, choose a number and a second number one higher or one lower than the first.
    AsEntersChooseNumberAndAdjacent,
    /// Unhinged (`Look at Me, I'm R&D`): all instances of the first chosen number in the full text of each permanent, spell, and card in any zone are changed to the second chosen number.
    ChangeAllChosenNumberInstancesInText,
    /// Unstable (`Socketed Sprocketer`): you may uninstall a stored die result from this permanent to use it for a die you rolled.
    UninstallDieResultToReplaceRoll,
    /// Unhinged (`Togglodyte`): permanent enters the battlefield turned on (`on: true`) or turned off (`on: false`).
    EntersWithSwitchState {
        on: bool,
    },
    /// Unstable (`Split Screen`): `player` plays with the top card of each of their libraries revealed.
    PlayWithLibrariesTopRevealed {
        player: PlayerRef,
    },
    /// Unfinity (`Solaflora, Intergalactic Icon`): attachments matching `attachment_filter` attached to this permanent affect `target_filter` as though attached to them.
    ShareAttachmentsWith {
        attachment_filter: ObjectFilter,
        target_filter: ObjectFilter,
    },
    /// Unfinity (`Solaflora, Intergalactic Icon`): counters and stickers on this permanent affect `target_filter` as though on them.
    ShareCountersAndStickersWith {
        target_filter: ObjectFilter,
    },
    /// Playtest / Un-set (`Animate Graveyard`): enchanted graveyard is a creature on the battlefield with P/T equal to its card count, text boxes of all creature cards in it, and is still a graveyard.
    EnchantedGraveyardIsCreature,
    /// Unstable / Unhinged (`Baron Von Count`, `Water Gun Balloon Game`): enters with a named counter on a printed track position (optionally one per player).
    EntersWithCounterOnTrack {
        counter_type: String,
        each_player: bool,
        position: String,
    },
    /// Playtest (`Gold Mine`): printed row of `count` unmarked checklist nodes (`☐, ☐, ...`).
    ChecklistNodes {
        count: u32,
    },
    /// Playtest (`Bucket List`): printed row of checklist card types (`☐ artifact ☐ creature ...`).
    ChecklistCardTypes {
        types: Vec<CardTypeMask>,
    },
    /// Playtest (`Map to Lorthos's Temple`): printed checklist objective (`☐ <Name> — <TriggerEvent>`).
    ChecklistObjective {
        name: String,
        condition: Box<TriggerEvent>,
    },
    /// Playtest (`Vuzzle Spaceship`): counter-threshold ability (`Thrusters [6] → Flying`).
    CounterThresholdAbility {
        label: String,
        threshold: u32,
        face: Box<CompiledFaceV2>,
    },
    /// Playtest (`Catch of the Day`): as this permanent enters, choose one for each of the following categories.
    EntersChooseFromCategories,
    /// Playtest (`Catch of the Day`): one category row (`Keyword → ...`, `Size → ...`, `Whenever this creature attacks → ...`).
    CategoryChoiceRow {
        category: CategoryChoiceKind,
        options: Vec<CategoryChoiceOption>,
    },
    /// Playtest (`Built Bear`): legacy point-buy option row (`1 point each → ...`, `2 points → ...`).
    LegacyPointOptionRow {
        point_cost: u32,
        per_option: bool,
        options: Vec<CategoryChoiceOption>,
    },
    /// Playtest (`Loopy Lobster`): numbered stage definition (`Stage 1 — (1/4) ...`).
    StageFace {
        stage: u8,
        power: i32,
        toughness: i32,
        face: Box<CompiledFaceV2>,
    },
    /// Unstable (`Hangman`): as this permanent enters, secretly note a word with `min_letters` to `max_letters` letters.
    EntersSecretlyNoteWord {
        min_letters: u32,
        max_letters: u32,
    },
    /// Unstable (`Buzzing Whack-a-Doodle`): as this enters, you and an opponent secretly choose from `options`; matching grants that mode, else `fallback_mode`.
    EntersSecretChoiceMatch {
        options: Vec<String>,
        fallback_mode: String,
    },
    /// Unfinity (`Grand Marshal Macie`): you may choose not to untap this permanent during your untap step; if you do, execute `effect`.
    MayChooseNotToUntapWithEffect {
        effect: Vec<Effect>,
    },
    /// Unhinged (`S.N.O.T.`): you may have this enter stuck to a matching permanent so they form a single creature.
    MayEnterStuckTo {
        filter: ObjectFilter,
    },
    /// Unhinged (`Curse of the Fire Penguin`): this enchantment consumes and confuses enchanted creature.
    ConsumesAndConfusesEnchantedCreature,
    /// Unhinged (`Gotcha` family): if `actor` performs `event`, you may say `phrase`; when you do, execute `then_effects`.
    Gotcha {
        actor: PlayerRef,
        event: GotchaEvent,
        phrase: String,
        then_effects: Vec<Effect>,
    },
    /// Unglued (`Bronze Calendar`): `player` must speak in a restricted voice.
    MustSpeakInVoice {
        player: PlayerRef,
        voice: VoiceRestriction,
    },
    /// Playtest (`Inspirational Antelope`): before the game starts, choose a keyword or ability word and write it in the blank.
    BeforeGameChooseKeywordOrAbilityWord,
    /// Unhinged (`Avatar of Me`): `subject` is the color of `player`'s eyes.
    ColorOfPlayerEyes {
        subject: Box<SubjectRef>,
        player: PlayerRef,
    },
    /// Unhinged (`Shoe Tree`): `subject` enters with up to `max_count` `kind` counters represented physically by `representation`.
    EntersWithUpToPhysicalCounters {
        subject: Box<SubjectRef>,
        kind: CounterKind,
        max_count: u32,
        representation: PhysicalRepresentation,
    },
    /// Un-set (`Cheatyface`, `Entirely Normal Armchair`): while `condition` holds (e.g. in your hand), you may hide or sneak this card onto the battlefield.
    HideOrSneakFromHand {
        condition: Option<ConditionExpr>,
        catch_exile_immediately: bool,
    },
    /// Unhinged (`The Fallen Apart`): `subject` enters with `arms` arms and `legs` legs.
    EntersWithBodyParts {
        subject: Box<SubjectRef>,
        arms: u8,
        legs: u8,
    },
    /// Unhinged (`Farewell to Arms`): as this permanent enters, choose a physical `part` of `owner`.
    AsEntersChooseBodyPart {
        owner: PlayerRef,
        part: BodyPartKind,
    },
    /// Unsanctioned (`Rings a Bell`): after you say the chosen word for the first time each turn, an opponent may ring/imitate a bell within `response_seconds` seconds; if none does, execute `on_no_response`.
    FirstTimeSayChosenWordChallenge {
        response_seconds: u16,
        on_no_response: Vec<Effect>,
    },
    /// Unglued (`Sorry`): before any player casts a spell matching `filter`, they may say `word`; if not, another player may say `word` to counter it.
    BeforeCastSpellSayWordOrCounter {
        filter: Box<ObjectFilter>,
        word: String,
    },
    /// Unhinged (`Infernal Spawn of Infernal Spawn of Evil`): while searching your library, you may pay `cost`, optionally reveal this card and say `say_phrase`, and if you do, execute `effects`.
    WhileSearchingLibraryAction {
        once_each_turn: bool,
        cost: Vec<Cost>,
        reveal_self: bool,
        say_phrase: Option<String>,
        effects: Vec<Effect>,
    },
    /// Promo (`Convention Maro`): deck-construction choice header declaring choice slots (e.g. `['A', 'B']`).
    DeckConstructionChoiceHeader {
        slots: Vec<char>,
    },
    /// Promo (`Convention Maro`): typed deck-construction options for choice `slot`.
    DeckConstructionChoiceRow {
        slot: char,
        options: Vec<DeckChoiceOption>,
    },
    /// Tabletop Honor System manual-claim trigger (`Atinlay Igpay`, `Question Elemental?`,
    /// `Form of the Approach of the Second Sun`, `Bureaucracy`): when the tabletop event occurs and
    /// is claimed, execute `then_effects`.
    TabletopHonorTrigger {
        prompt: String,
        any_player_can_trigger: bool,
        then_effects: Vec<Effect>,
    },
    /// Tabletop Honor System static/pregame/parody/paired-card rule (`Photo Op` pregame,
    /// `Abbot of the Sacred Meeple`, paired two-card permanent rules).
    TabletopHonorRule {
        description: String,
    },
}

/// One typed deck-construction option in `StaticAbility::DeckConstructionChoiceRow`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckChoiceOption {
    pub index: u8,
    pub value: DeckChoiceOptionValue,
}

/// Strictly typed option payload for `DeckChoiceOption`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeckChoiceOptionValue {
    SpellMatchesFilter(Box<ObjectFilter>),
    SpellHasWatermarkOrLandscapeOrientation,
    Count(ValueExpr),
}

/// Real-world verbal or physical event watched by a `Gotcha` ability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GotchaEvent {
    /// Opponent says any of the listed words (`Creature Guy`, `Deal Damage`, `Kill! Destroy!`, `Save Life`, `Spell Counter`).
    SaysAnyOfWords(Vec<String>),
    /// Opponent says a number (`Number Crunch`).
    SaysANumber,
    /// Opponent says a word that's in the name of an object matching `ObjectFilter` (`Name Dropping`).
    SaysWordInCardName(Box<ObjectFilter>),
    /// Opponent laughs (`Laughing Hyena`).
    Laughs,
    /// Opponent touches the table with their hand (`Cardpecker`).
    TouchesTableWithHand,
    /// Opponent touches their face (`Touch and Go`).
    TouchesTheirFace,
    /// Opponent audibly flicks the cards in their hand (`Stop That`).
    AudiblyFlicksCardsInHand,
}

/// Voice restriction enforced by `StaticAbility::MustSpeakInVoice` (`Bronze Calendar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VoiceRestriction {
    OtherThanNormal,
}

/// Category header in `StaticAbility::CategoryChoiceRow` (`Catch of the Day`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CategoryChoiceKind {
    Keyword,
    Size,
    OnAttack,
}

/// Option payload in `CategoryChoiceRow` / `LegacyPointOptionRow` (`Catch of the Day`, `Built Bear`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CategoryChoiceOption {
    Keyword(KeywordSpec),
    BasePt(i32, i32),
    PtMod(PtDelta, PtDelta),
    Effects(Vec<Effect>),
    Face(Box<CompiledFaceV2>),
}

/// Typed forbidden action in `StaticAbility::CantAffectWithActions` (`A Good Thing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForbiddenActionKind {
    Destroy,
    Exile,
    Target,
    CauseControllerToSacrifice,
}

/// Typed Commander Bounty variant rule (`Wanted!` back face).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BountyRuleKind {
    PregameDeckSetup { min_unique: u8 },
    RevealOnStartingPlayersNthTurn(u8),
    ClaimDuringYourTurn,
    OfferNextOrRestockEachTurn,
    EscalateIfUnclaimedLastTurn,
}

/// One reward level row on a Commander Bounty `Wanted!` card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BountyRewardLevel {
    pub level: u8,
    pub is_max: bool,
    pub effects: Vec<Effect>,
}

/// Typed color-identity relaxation for `CommanderDeckRuleKind::AllowCards`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommanderColorIdentityAllowance {
    CommanderOnly,
    ExtraChosenColors(i32),
    Any,
}

/// Typed land allowance for `CommanderDeckRuleKind::AllowCards`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommanderLandAllowance {
    None,
    BasicLandsOnly,
    AnyLands,
}

/// Typed deckbuilding rule for commander cards (`A deck with this commander ...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommanderDeckRuleKind {
    NoMaxDeckSize,
    AllowCards {
        filter: Box<ObjectFilter>,
        color_identity: CommanderColorIdentityAllowance,
        land_allowance: CommanderLandAllowance,
    },
}

/// Typed draft/deckbuilding phase timing for `StaticAbility::DraftPhaseRule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftTiming {
    RevealAsDraft,
    AsYouDraft(ObjectFilter),
    DuringDraft,
    AfterDraftingCount(u8),
    BeforeShuffleToStart,
    ImmediatelyAfterDraft,
    InsteadOfDrafting,
    PassLastCardToDrafter(String),
    AsYouCreateDeck,
}

/// Scope of abilities copied in `StaticAbility::HasAbilitiesOf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbilityCopyScope {
    All,
    ActivatedOnly,
    ActivatedAndTriggered,
    LoyaltyOnly,
    // --- Stage 4C Final 422 ---
    TriggeredOnly,
}

/// Token replacement rule kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenReplacementKind {
    Multiply(u8),
    Bonus {
        spec: Box<TokenSpec>,
        count: ValueExpr,
    },
    Replace(Box<TokenSpec>),
    /// Playtest (`Halving Season`): halve the number of tokens created, rounded per `rounding`.
    Halve {
        rounding: crate::ast::Rounding,
    },
}

/// Damage replacement rule kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamageReplacement {
    ModifyDynamic {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        add: ValueExpr,
    },
    ModifyNoncombat {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        add: ValueExpr,
    },
    Cap {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        threshold: i32,
        capped_to: i32,
    },
    UnpreventableBySource(SubjectRef),
    PreventAll {
        target: SubjectRef,
    },
    PreventWithRider {
        target: SubjectRef,
        condition: Option<ConditionExpr>,
        rider: Vec<Effect>,
    },
    PreventAllBut {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        remaining: u16,
    },
    PreventFixed {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        amount: ValueExpr,
    },
    RedirectAll {
        from: SubjectRef,
        to: SubjectRef,
    },
    RedirectNext {
        amount: ValueExpr,
        from: SubjectRef,
        to: SubjectRef,
    },
    ReplaceNext {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        instead: Vec<Effect>,
    },
    DoubleCombatToPlayer {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
    },
    PreventSourceWithRider {
        source: ObjectFilter,
        target: Option<SubjectRef>,
        combat_only: bool,
        rider: Vec<Effect>,
    },
    PreventCombatFixed {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        amount: ValueExpr,
    },
    // --- Stage 4B Pillar 5 ---
    FloorNoncombatDamageToSelfPower {
        source: ObjectFilter,
    },
    /// Playtest (`Underdark Beholder`): if `~` would be dealt damage, remove that many `kind` counters from it instead; if you can't, sacrifice it.
    RemoveCountersInsteadOrSacrifice {
        kind: CounterKind,
    },
}

/// Player-targeted replacement rule kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerReplacementKind {
    SkipStep {
        step: TurnStepAst,
        optional: bool,
    },
    SkipExtraTurn,
    LoseLifeMultiply {
        factor: u8,
        during_your_turn: bool,
    },
    ModifyLifeGain {
        add: i16,
        factor: u8,
    },
    MultiplyMill {
        factor: u8,
    },
    SkipDraw,
    DrawMultiply {
        factor: u8,
        except_first_draw_step: bool,
    },
    SplitOpponentsMultipleDraw,
    ExileDrawnCardsFaceUp,
    DrawExceptFirstInstead {
        instead: Vec<Effect>,
    },
    TapLandManaMultiply {
        basic_only: bool,
        factor: u8,
    },
    RollDicePlusOneIgnoreLowest,
    // --- Stage 4B Pillar 5 ---
    FlipTwoCoinsIgnoreOne,
    FirstCoinFlipHeads {
        win_flips: bool,
    },
    DrawFromExiledPile,
    LearnInstead(Vec<Effect>),
    RollDiceIgnoreOne {
        planar: bool,
    },
    SearchLibraryExileInstead {
        play_while_exiled: bool,
        spend_as_any_color: bool,
    },
    PayLifeExileTopInstead,
    SearchTopNInstead(u8),
    SkipDrawStepWithRider(Vec<Effect>),
    MaySkipTurnIf {
        condition: Box<ConditionExpr>,
        rider: Vec<Effect>,
    },
    LoseGameInstead(Vec<Effect>),
    LifeToZeroInstead(Vec<Effect>),
    DiscardToLibraryTopOptional,
    MaySkipDraw,
    PoisonCapOnePerTurn,
    DrawRevealOptionalPayDiscard {
        cost: Box<Cost>,
        otherwise_draw: bool,
    },
    DrawExileOpponentLibraryFaceDown,
    CopySpellPlusOne {
        may_choose_new_targets: bool,
    },
    VillainousChoiceAdditionalTime,
    /// Playtest (`Mana Abundance`): if a player would add mana, all players add that mana instead.
    AllPlayersAddMana,
}

/// Miscellaneous typed replacement rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplacementRuleKind {
    LeaveBattlefieldExileInstead,
    /// `"If (that spell | a spell cast this way | ...) would be put into a graveyard, exile it instead."`
    CastSpellGraveyardExileInstead,
    OpeningHandOnBattlefield,
    BecomesDayOnEnter,
    EntersWithChoiceCounter {
        kind1: CounterKind,
        kind2: CounterKind,
    },
    EntersWithKeywords(Vec<KeywordSpec>),
    EscapesWithCounters {
        kind: CounterKind,
        count: ValueExpr,
    },
    EscapesWithKeywordCountersFromExiled(Vec<KeywordKind>),
    ManaOverride(ManaCost),
    LifeFloor(i32),
    ExploreAgain(ObjectFilter),
    HalveOpponentCounters,
}

/// Typed replacement effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Replacement {
    /// Class level >= `level` replacement effect (CR 716.2a: active only once this Class reaches `level`).
    ClassLevelGated {
        level: u8,
        inner: Box<Replacement>,
    },
    EntersTapped {
        unless: Option<ConditionExpr>,
    },
    /// Matching permanents enter tapped and attacking (CR 508.4, CR 614.1c, e.g. Kira Nerys).
    SubjectEntersTappedAndAttacking {
        filter: ObjectFilter,
    },
    EntersWithCounters {
        subject: Option<SubjectRef>,
        kind: CounterKind,
        count: ValueExpr,
        additional: bool,
    },
    AsEnters(Vec<Effect>),
    /// `As ~ is turned face up, <effects>` (CR 614.1c/e, 708.8 — applies only on turn-up, not face-up entry).
    AsTurnedFaceUp(Vec<Effect>),
    EnterAsCopy {
        optional: bool,
        filter: ObjectFilter,
        exceptions: Vec<CopyException>,
    },
    EnterAsCopyWithRider {
        optional: bool,
        filter: ObjectFilter,
        exceptions: Vec<CopyException>,
        rider: Vec<Effect>,
    },
    LoseLifeInsteadOfGain(PlayerRef),
    ModifyDamage {
        source: Option<ObjectFilter>,
        target: Option<SubjectRef>,
        add: i16,
        factor: u8,
    },
    TokenRule {
        controller: PlayerRef,
        filter: Option<ObjectFilter>,
        rule: TokenReplacementKind,
    },
    CounterRule {
        filter: ObjectFilter,
        include_players: bool,
        kind: Option<CounterKind>,
        add: i16,
        factor: u8,
        /// CR 609.1 / 614.16: `true` when the clause restricts to `"If an effect would put..."`
        /// (e.g., Doubling Season), so non-effect turn-based actions and costs are only modified
        /// if another effect has already modified the event.
        effect_only: bool,
    },
    /// Playtest (`Halving Season`): if `actor` would put one or more counters on a permanent (or player), put half that many instead.
    HalveCounters {
        actor: PlayerRef,
        include_players: bool,
        rounding: crate::ast::Rounding,
    },
    /// Playtest (`Domesticated Mammoth`): enters the battlefield with a token copy of a named Aura/card attached to it.
    EntersWithAttachedTokenCopy {
        card_name: String,
    },
    DamageRule(DamageReplacement),
    PlayerRule {
        player: PlayerRef,
        rule: PlayerReplacementKind,
    },
    Rule(ReplacementRuleKind),
    Compound(Vec<Replacement>),
    ConditionalEnters {
        condition: ConditionExpr,
        inner: Box<Replacement>,
    },
    EventInstead {
        event: TriggerEvent,
        instead: Vec<Effect>,
    },
    // --- Stage 4B Pillar 5 ---
    TokenControllerOverride {
        from: PlayerRef,
        to: PlayerRef,
    },
    ExcessDamageRedirect {
        from: SubjectRef,
        target: SubjectRef,
        rider: Option<Vec<Effect>>,
    },
    DyingDealtDamageExile {
        source: ObjectFilter,
    },
    RedirectDamageToPlayer {
        from: SubjectRef,
        to: PlayerRef,
        optional: bool,
    },
    CommanderTaxLifeInstead {
        life: u16,
        optional: bool,
    },
    PreventDamageThreshold {
        max_damage: u16,
        target: SubjectRef,
    },
    LandTappedManaOverride {
        player: Option<PlayerRef>,
        filter: ObjectFilter,
        min_mana: Option<u8>,
        produce: ManaSpec,
        override_amount: bool,
    },
    PermanentTappedManaMultiply {
        factor: u8,
    },
    CounterSpellExileInstead {
        source: ObjectFilter,
        rider: Vec<Effect>,
    },
    UntapRemoveCountersInstead {
        counter: CounterKind,
    },
    ColoredManaOverride {
        color: ColorMask,
    },
    TriggerOnPlayerDrawAdditional {
        filter: ObjectFilter,
    },
    TriggerOnPlayerGainLifeAdditional {
        player: PlayerRef,
        filter: ObjectFilter,
    },
    AddCounterPlusOne {
        filter: ObjectFilter,
        kind: Option<CounterKind>,
        include_player: Option<PlayerRef>,
    },
    ConniveInstead {
        filter: ObjectFilter,
        instead: Vec<Effect>,
    },
    SpellOrAbilityLifeGainBecomesLoss,
    BasicLandManaOverride(Vec<(String, ManaCost)>),
    ModularCounterPlusOne {
        filter: ObjectFilter,
    },
    EntersWithFewerCounters {
        subject: Option<SubjectRef>,
        kind: CounterKind,
        count: ValueExpr,
    },
    NoteStatOnZoneChange {
        stat: StatKind,
        zone: ZoneKind,
        filter: ObjectFilter,
    },
    // --- Stage 4C Final 422 ---
    PlaneswalkInstead(Vec<Effect>),
    AssembleContraptionMultiply {
        filter: ObjectFilter,
        count: u8,
    },
    RollDiceWithRider {
        sides: u8,
        rider: Vec<Effect>,
    },
    RollDicePlusOneOpponentIgnores {
        target: PlayerRef,
    },
    GraveyardToLibraryBottomRevealed {
        player: PlayerRef,
        filter: ObjectFilter,
    },
    CyclingDrawInstead {
        filter: ObjectFilter,
        instead: Vec<Effect>,
    },
    LandEnterWithExcessSacrifice {
        player: PlayerRef,
    },
    DamageToPlaneswalkerLeavesOneLoyalty {
        filter: ObjectFilter,
    },
    DamageHealsPreviousDamage {
        target: SubjectRef,
    },
    DamageCombatMultiplyToOpponent {
        source: SubjectRef,
        opponent: PlayerRef,
        factor: u8,
    },
    DamageFromTargetingSpellPrevented {
        target: SubjectRef,
    },
    OneDamageRemoveCounterInstead {
        target: SubjectRef,
        counter: CounterKind,
        prevent: bool,
    },
    FirstExtraDrawEachTurnInstead {
        player: PlayerRef,
        count: u8,
    },
    EntersFromExileShuffleInstead {
        filter: ObjectFilter,
    },
    EntersOrTurnedFaceUpAsCopy {
        optional: bool,
        filter: ObjectFilter,
        exceptions: Vec<CopyException>,
        duration: Duration,
    },
    SpellResolvesToHandInstead {
        player: PlayerRef,
        filter: ObjectFilter,
    },
    NextDrawInstead {
        player: PlayerRef,
        instead: Vec<Effect>,
    },
    CycledEnoughTimesEnterBattlefield {
        name: String,
        min_count: u8,
    },
    CreatureDealtDamageByDiesExile {
        source: SubjectRef,
    },
    TurnFaceUpBeforeEvents {
        subject: SubjectRef,
        on_damage: bool,
        on_dealt_damage: bool,
        on_tapped: bool,
    },
    TargetedLandManaColorOverride {
        subject: SubjectRef,
        replaced_color: Option<ColorMask>,
        produce: ManaSpec,
    },
    /// CR 901: If a player would planeswalk as a result of rolling the planar die, perform `instead` (`Fixed Point in Time`).
    PlaneswalkFromPlanarDieInstead {
        player: PlayerRef,
        instead: Vec<Effect>,
    },
    /// Unstable (`Clam-I-Am`): if `player` rolls `result` on an `N`-sided die, `reroller` may reroll it.
    RerollDieResult {
        player: PlayerRef,
        reroller: PlayerRef,
        result: u8,
        sides: u8,
        optional: bool,
    },
    /// Unstable (`The Big Idea`): roll `count` dice instead of one and use the total of those results.
    RollMultipleDiceTakeTotal {
        player: PlayerRef,
        sides: u8,
        count: u8,
        next_time_only: bool,
    },
    /// Playtest (`Lich's Duel Mastery`): if `player` would lose life, instead put a shield into hand or run `fallback`.
    LoseLifePutShieldInHandOr {
        player: PlayerRef,
        fallback: Vec<Effect>,
    },
    /// Playtest (`Abian, Luvion Usurper`): `As ~ enters, you become ~.`
    EntersYouBecomeSelf,
    /// Un-set (`Animate Graveyard`): if enchanted graveyard would leave the battlefield, perform `instead`.
    EnchantedGraveyardLeavesInstead {
        instead: Vec<Effect>,
    },
    /// Unfinity (`Nocturno of Myra's Marvels`): `As ~ enters, choose a word with at least `min_letters` letters.`
    EntersChooseWord {
        min_letters: u8,
    },
    /// Unhinged (`Loose Lips`): `As ~ enters, choose a sentence with `max_words` or fewer words.`
    EntersChooseSentence {
        max_words: u8,
    },
    /// Un-set (`Trapeze Artist`, `Slaying Mantis`): `~ enters by being flipped/thrown ...` with optional fail branch.
    EntersByPhysicalAction {
        action: PhysicalEntryAction,
        fail_condition: Option<ConditionExpr>,
        fail_body: Vec<Effect>,
    },
}

/// Single-player trigger action kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerTriggerKind {
    CardDrawn,
    CardDiscarded,
    LandPlayed,
    CommitCrime,
    ScryOrSurveil,
    Scry,
    Surveil,
    ActivateExhaust,
    CreateOrSacrificeToken,
    SearchesLibrary,
    ExertsCreature,
    CompletesDungeon,
    /// CR 724: Player takes the initiative (`The Initiative`).
    TakeInitiative,
    ShufflesLibrary,
    LosesGame,
    BecomesMonarch,
    IsAttacked,
    WinClash,
    WinCoinFlip,
    LoyaltyAbilityActivated,
    CountersSpell,
    SaddlesOrCrews,
    SagaFinalChapterResolved,
    Proliferates,
    ForetellsCard,
    Discovers,
    Clashes,
    ActivatesBoast,
    GainsControlOfSelf,
    FinishesVoting,
    Forages,
    InvestigatesFirstTime,
    // --- Stage 4B Pillar 5 ---
    ManifestDread,
    GiveGift,
    CollectEvidence,
    SolveCase,
    ChooseRingBearer,
    LoseCoinFlip,
    RollHighestDieResult,
    RollNthDie(u8),
    ChooseTargets,
    Waterbend,
    Earthbend,
    Firebend,
    Airbend,
    // --- Stage 4C Final 422 ---
    OpenAttraction,
    VisitAttraction,
    ClaimAttractionPrize,
    RollToVisitAttractions,
    PlaceSticker,
    PlaneswalkToSelf,
    PlaneswalkAwayFromSelf,
    Planeswalks,
    EncounterSelf,
    RollPlanarDie,
    RollPlanarDieBlank,
    SetSelfInMotion,
    /// CR 701.25: Player sets a scheme (optionally non-ongoing) in motion.
    SetSchemeInMotion {
        non_ongoing_only: bool,
    },
    FaceDilemma,
    CrankSelf,
    CrankContraption,
    CrankOneOrMoreContraptions,
    AssembleContraption,
    DiscardAtRandom,
    SelectTargetsAtRandom,
    ChooseModesAtRandom,
    FlipOneOrMoreCoins,
    RollOneOrMoreDice,
    OneOrMoreCardsDiscarded,
}

/// Single-subject state-transition trigger kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectTriggerKind {
    AttacksAndNotBlocked,
    BecomesTapped,
    BecomesUntapped,
    TurnedFaceUp,
    Transforms,
    Exploits,
    BecomesMonstrous,
    BecomesCrewed,
    BecomesUnattached,
    DiesOrHauntedDies,
    Mutates,
    CrewsVehicle,
    PhasesIn,
    PhasesOut,
    Exerted,
    Regenerates,
    Connives,
    Explores,
    Trains,
    IsMilled,
    IsSacrificedOrDestroyed,
    BecomesRenowned,
    EnlistsCreature,
    BecomesSaddledFirstTime,
    Evolves,
    // --- Stage 4B Pillar 5 ---
    BecomesPlotted,
    Fights,
    IsCountered,
    IsChampioned,
    Mentors,
    Adapts,
    /// Playtest (`Trial and Error`): spell is countered or fizzles (all targets become illegal).
    IsCounteredOrFizzles,
}

/// Player + filtered-object trigger kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerObjectTriggerKind {
    ControlNo,
    TappedForMana,
    CardDiscarded,
    CardDrawn,
    CardPlayed,
    TapOpponentCreature,
    CreatesTokens,
    MillsCard,
}

/// Counter-related trigger event kind (beyond basic `CounterPlaced` / `LastCounterRemoved`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CounterTriggerKind {
    Removed {
        while_exiled: bool,
        last_counter: bool,
    },
    Threshold {
        min_count: u16,
    },
    HasNone,
    NthPut {
        nth: u8,
    },
}

/// Zero-argument global trigger event kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlobalTriggerKind {
    DayNightChanged,
    RingTemptsYou,
    NoCreaturesOnBattlefield,
    ChaosEnsues,
}

/// Typed trigger event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerEvent {
    ZoneChange {
        from: Option<ZoneKind>,
        exclude_from: Option<ZoneKind>,
        to: Option<ZoneKind>,
        subject: SubjectRef,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_controller_spell_or_ability: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entered_tapped: Option<bool>,
    },
    Dies {
        subject: SubjectRef,
    },
    SpellCast {
        caster: PlayerRef,
        spell: Option<ObjectFilter>,
        from_outside_hand: bool,
    },
    SpellCopied {
        caster: PlayerRef,
        spell: Option<ObjectFilter>,
    },
    Attacks {
        subject: Option<SubjectRef>,
        player: Option<PlayerRef>,
        or_planeswalker: bool,
    },
    /// Playtest (`Chatzuk, Mighty Guitarist`): `min_count` or more matching creatures attack in a band.
    AttackInBand {
        filter: ObjectFilter,
        min_count: u16,
    },
    DealsDamage {
        combat_only: bool,
        noncombat_only: bool,
        source: Option<SubjectRef>,
        target: Option<SubjectRef>,
    },
    DealsThresholdDamage {
        combat_only: bool,
        noncombat_only: bool,
        source: Option<SubjectRef>,
        target: Option<SubjectRef>,
        exact: bool,
        amount: u16,
    },
    LifeLossFromControllerSpellOrAbility {
        player: PlayerRef,
        exact_amount: Option<u16>,
    },
    DealsExcessDamage {
        combat_only: bool,
        noncombat_only: bool,
        source: Option<SubjectRef>,
        target: Option<SubjectRef>,
    },
    StepBegins {
        step: TurnStepAst,
        owner: StepOwner,
    },
    StepEnds {
        step: TurnStepAst,
        owner: StepOwner,
    },
    PermanentSacrificed {
        player: PlayerRef,
        subject: SubjectRef,
        #[serde(default)]
        one_or_more: bool,
    },
    LifeChanged {
        player: PlayerRef,
        gained: bool,
        #[serde(default)]
        exact_amount: Option<u16>,
        #[serde(default)]
        one_or_more: bool,
    },
    CounterPlaced {
        subject: SubjectRef,
        kind: Option<CounterKind>,
        #[serde(default)]
        by_controller_only: bool,
    },
    CounterEvent {
        subject: SubjectRef,
        kind: CounterKind,
        event: CounterTriggerKind,
    },
    LastCounterRemoved {
        subject: SubjectRef,
        kind: CounterKind,
    },
    BecomesTarget {
        subject: SubjectRef,
        source: ObjectFilter,
    },
    Blocks {
        subject: SubjectRef,
        blocked: Option<Box<SubjectRef>>,
    },
    BecomesBlocked {
        subject: SubjectRef,
        by: Option<Box<SubjectRef>>,
    },
    DealtDamage {
        subject: SubjectRef,
        combat_only: bool,
    },
    Cycled {
        player: PlayerRef,
        self_card: bool,
    },
    NthCardDrawn {
        player: PlayerRef,
        nth: u8,
    },
    UnlockDoor {
        player: PlayerRef,
        fully_unlocked: bool,
    },
    AbilityActivated {
        player: PlayerRef,
        non_mana_only: bool,
        #[serde(default)]
        has_x_mana_in_cost: bool,
    },
    AttacksWithOthers {
        subject: Option<SubjectRef>,
        min_count: u8,
    },
    PlayerAttacksWith {
        player: PlayerRef,
        defender: Option<PlayerRef>,
        filter: ObjectFilter,
        min_count: u8,
    },
    RolledDie {
        player: PlayerRef,
        value: u8,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        at_least: bool,
    },
    ClassBecomesLevel {
        level: u8,
    },
    LoseControl {
        player: PlayerRef,
        subject: SubjectRef,
    },
    Expend {
        player: PlayerRef,
        amount: u8,
    },
    BecomesAttached {
        subject: SubjectRef,
        target: ObjectFilter,
    },
    ForcedDiscard {
        player: PlayerRef,
        subject: SubjectRef,
    },
    PlayerAction {
        player: PlayerRef,
        action: PlayerTriggerKind,
    },
    SubjectState {
        subject: SubjectRef,
        event: SubjectTriggerKind,
    },
    PlayerObjectEvent {
        player: PlayerRef,
        kind: PlayerObjectTriggerKind,
        filter: Option<ObjectFilter>,
    },
    LandAbilityAddsMana {
        player: PlayerRef,
        chosen_color_only: bool,
    },
    TargetsOnlySelf {
        source: ObjectFilter,
    },
    StateTrigger {
        condition: Box<ConditionExpr>,
    },
    KeywordCostPaid {
        keyword: KeywordKind,
    },
    PlayerShufflesLibrary {
        player: PlayerRef,
    },
    Global(GlobalTriggerKind),
    // --- Stage 4B Pillar 5 ---
    ActivateKeywordAbility {
        player: PlayerRef,
        category: ActivationAbilityCategory,
        source: Option<SubjectRef>,
    },
    ActivateLoyaltyAbilityOf {
        player: PlayerRef,
        subject: SubjectRef,
    },
    ActivateAbilityWithoutTap {
        player: PlayerRef,
        subject: SubjectRef,
    },
    /// Player activates an ability of `subject` with `{T}` in its activation cost (e.g. `Imprison`).
    ActivateAbilityWithTap {
        player: PlayerRef,
        subject: SubjectRef,
        non_mana_only: bool,
    },
    /// Any player rolls a specific value on a die (`Whenever a 6 is rolled on a six-sided die`).
    DieRolledValue {
        value: u8,
        sides: Option<u8>,
    },
    /// Unstable (`Surgeon General Commander`): `Whenever you augment, enchant, or mutate a <filter>`.
    PlayerAugmentsEnchantsOrMutates {
        player: PlayerRef,
        filter: ObjectFilter,
    },
    AbilityActivatedMatching {
        player: PlayerRef,
        source: Option<SubjectRef>,
        required_cost: Option<ManaCost>,
    },
    TriggeredAbilityCausedBy {
        cause: TriggerCauseKind,
        permanent_filter: ObjectFilter,
        self_ability_only: bool,
    },
    DamagePrevented {
        target: SubjectRef,
    },
    Destroys {
        source: ObjectFilter,
        target: ObjectFilter,
        batch: bool,
    },
    WouldBeDestroyed(SubjectRef),
    RolledNaturalDie {
        player: PlayerRef,
        value: u8,
    },
    ZoneChangeExcluding {
        subject: SubjectRef,
        from: Option<ZoneKind>,
        exclude_from: Vec<ZoneKind>,
        to: Option<ZoneKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entered_tapped: Option<bool>,
    },
    MultiAttackTargetRelation {
        filter: ObjectFilter,
        min_count: u8,
        same_target: bool,
    },
    ScryToBottom {
        player: PlayerRef,
        batch: bool,
        filter: Option<Box<ObjectFilter>>,
    },
    // --- Stage 4C Final 422 ---
    PutStickerOn {
        player: PlayerRef,
        kind: StickerKind,
        subject: SubjectRef,
    },
    /// Unfinity (`Haberthrasher`): a hat sticker is put on a matching permanent.
    PutHatStickerOn {
        subject: SubjectRef,
    },
    /// Unstable (`Baron Von Count`): a named counter on this permanent moves from `position`.
    CounterMovesFromPosition {
        counter_type: String,
        position: String,
    },
    /// Unhinged (`Water Gun Balloon Game`): a player's named counter on this permanent hits `position`.
    PlayerCounterHitsPosition {
        player: PlayerRef,
        counter_type: String,
        position: String,
    },
    /// Playtest (`Map to Lorthos's Temple`): `player` completes one of the printed checklist objectives.
    CompleteChecklistObjective {
        player: PlayerRef,
    },
    /// Unstable (`Hangman`): a player guesses the noted word or all of its letters.
    PlayerGuessesNotedWordOrAllLetters,
    VisitSubject {
        player: PlayerRef,
        subject: SubjectRef,
    },
    PermanentsOnBattlefield {
        filter: Box<ObjectFilter>,
        min_count: Option<CountSpec>,
    },
    SubjectAndOthersAttackRelation {
        subject: SubjectRef,
        filter: ObjectFilter,
        min_others: u8,
        same_target: bool,
    },
    PayOptionalCostTimes {
        player: PlayerRef,
        min_times: u8,
    },
    CardDrawnThisWay,
    CreatureDealtDamageByDiesThisTurn {
        source: SubjectRef,
    },
    /// Delayed trigger: `Whenever a creature that fought this way dies this turn, <body>`
    /// (e.g. `T'Pring, Never Parted`, CR 603.7 + 701.12).
    CreatureFoughtThisWayDiesThisTurn,
    PlayerCastsFirstSpellOfGame(PlayerRef),
    NextSpellCastTargetingSingleOpponent {
        player: PlayerRef,
        filter: ObjectFilter,
    },
    EquipmentAttachedThisWay {
        target: SubjectRef,
    },
    ObjectPutIntoZoneThisWay {
        subject: SubjectRef,
        dest: ZoneKind,
    },
    SubjectPutIntoZoneThisTurn {
        subject: SubjectRef,
        dest: ZoneKind,
    },
    /// Delayed trigger when the produced mana is spent (`Second City`).
    ThatManaIsSpent,
    /// Playtest (`Tax Taker`): player pays a tax from an object matching `source`.
    PlayerPaysTax {
        payer: PlayerRef,
        source: Box<ObjectFilter>,
    },
    /// Playtest (`Toofer, Keeper of the Full Grip`): a spell matching `spell_filter` causes you to gain card advantage.
    SpellCausesCardAdvantage {
        spell_filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Bloodletter`): names of at least `min_count` objects matching `filter` begin with the same letter.
    PermanentsShareStartingLetter {
        min_count: u8,
        filter: Box<ObjectFilter>,
    },
    /// Unglued (`Burning Cinder Fury of Crimson Chaos Fire`): `player` taps a permanent matching `filter`.
    PlayerTapsPermanent {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Ambiguity`): a player plays a spell that counters a spell that has been played or a spell that enters with counters.
    AmbiguitySpellPlayed,
    /// Un-set / Black-border (`Goblin Mime`, `Censorship`, `Keeper of the Sacred Word`, `Bronze Calendar`, `I'm Rubber, You're Glue`):
    /// `player` speaks matching `filter`.
    PlayerSpeaks {
        player: PlayerRef,
        filter: SpeechFilter,
    },
    /// Un-set (`Hazmat Suit (Used)`, `Vile Bile`, `Gluetius Maximus`, `Handcuffs`, `Skull Saucer`, `Get Your Head in the Game`):
    /// physical touch or stop-touching trigger.
    PhysicalTouch {
        actor: PlayerRef,
        body_part: PhysicalBodyPart,
        target: Box<SubjectRef>,
        negated: bool,
    },
    /// Un-set (`Charm School`, `Volrath's Motion Sensor`, `Boomstacker`):
    /// a balanced card or dice stack falls.
    PhysicalBalanceLost {
        subject: PhysicalBalanceSubject,
    },
    /// Unglued (`Working Stiff`): `player` breaks a required physical posture (e.g. bends an elbow).
    PhysicalPostureBroken {
        player: PlayerRef,
        action: PhysicalPostureBreak,
    },
    /// Unhinged (`Stone-Cold Basilisk`): `player` reads this permanent (honor-system tabletop trigger).
    ReadsSource {
        player: PlayerRef,
    },
    /// Unhinged (`Farewell to Arms`): the chosen physical `part` leaves its required `position` (honor-system tabletop trigger).
    ChosenBodyPartPositionLost {
        part: BodyPartKind,
        position: PhysicalBodyPosition,
    },
    /// Unsanctioned (`Common Courtesy`): `caster` casts a spell without asking your permission.
    CastSpellWithoutPermission {
        caster: PlayerRef,
    },
    /// Unsanctioned (`Common Courtesy`): `caster` asks your permission to cast a spell and you refuse.
    PermissionRefusedForSpell {
        caster: PlayerRef,
    },
    /// Unhinged (`Letter Bomb`): `player` draws the specific tracked `card`.
    DrawsSpecificCard {
        player: PlayerRef,
        card: Box<SubjectRef>,
    },
}

/// Physical body part involved in `TriggerEvent::PhysicalTouch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalBodyPart {
    SkinOrFingernail,
    ChosenFinger,
    HandsEachOther,
    HeadOnTable,
    SelfOnHead,
}

/// Subject of `TriggerEvent::PhysicalBalanceLost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalBalanceSubject {
    SelfOffHead,
    SelfOffChosenHand,
    DiceStack,
    BalancedCardFallsOrTouchesAnother,
    ThatCardFallsOrTouchesAnother,
}

/// Posture break action in `TriggerEvent::PhysicalPostureBroken`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalPostureBreak {
    BendElbow,
}

/// Speech filter for `TriggerEvent::PlayerSpeaks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpeechFilter {
    /// Any speech (`Goblin Mime`).
    Any,
    /// Saying the chosen word (`Censorship`, `Keeper of the Sacred Word`).
    ChosenWord,
    /// Speaking in their normal voice (`Bronze Calendar`).
    InNormalVoice,
    /// Speaking in non-rhyming sentences (`I'm Rubber, You're Glue`).
    InNonRhymingSentences,
    /// Saying `"sorry"` at any other time (`Sorry`).
    WordSorryAtOtherTime,
}

/// Cause kind for `TriggerEvent::TriggeredAbilityCausedBy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerCauseKind {
    Entering,
    Attacking,
    TurningFaceUp,
}

/// Trigger specification (one or more events + optional intervening-if + optional trigger-time condition).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerSpec {
    pub events: Vec<TriggerEvent>,
    /// CR 603.4 intervening-if clause (`, if <cond>`): checked at trigger time AND on resolution.
    pub intervening_if: Option<ConditionExpr>,
    /// Trigger-time-only condition (e.g., `while saddled`, `while <cond>`): checked ONLY when the
    /// trigger event occurs, NOT re-checked on resolution (CR 603.4, CR 702.171a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_time_cond: Option<ConditionExpr>,
}

impl TriggerSpec {
    /// Returns `true` if this trigger has neither an intervening-if nor a trigger-time-only condition.
    #[must_use]
    pub const fn has_no_conditions(&self) -> bool {
        self.intervening_if.is_none() && self.trigger_time_cond.is_none()
    }
}

/// Planeswalker loyalty cost delta (`+1`, `-2`, `0`, `-X`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoyaltyDelta {
    Fixed(i16),
    MinusX,
}

/// Typed payload for a sticker row (`{TK}{TK} — 1/5` or `{TK}{TK}{TK} — Whenever ...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StickerPayload {
    BasePt(i32, i32),
    Face(Box<CompiledFaceV2>),
}

/// Typed payload for a die-roll table or Station threshold row (`1—9 | ...`, `9+ | ...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableRowPayload {
    Effects(Vec<Effect>),
    Face(Box<CompiledFaceV2>),
    Filter(Box<ObjectFilter>),
}

/// Compiled card ability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ability {
    Activated {
        cost: Vec<Cost>,
        body: Vec<Effect>,
        restrictions: Vec<ActivationRestriction>,
    },
    Triggered {
        trigger: TriggerSpec,
        body: Vec<Effect>,
    },
    Loyalty {
        delta: LoyaltyDelta,
        body: Vec<Effect>,
    },
    SagaChapter {
        chapters: Vec<u8>,
        body: Vec<Effect>,
    },
    /// CR 309: Dungeon room ability with its room name, outgoing room links, and room effect body.
    DungeonRoom {
        name: String,
        leads_to: Vec<String>,
        body: Vec<Effect>,
    },
    TableRow {
        min: u16,
        max: Option<u16>,
        open_ended: bool,
        payload: TableRowPayload,
    },
    StickerRow {
        ticket_cost: u8,
        payload: StickerPayload,
    },
    CaseSolveCondition(ConditionExpr),
    CaseSolved(Box<CompiledFaceV2>),
    // --- Stage 4B Pillar 5 ---
    InfinityHarnessed(Box<CompiledFaceV2>),
    /// Unstable Augment card standalone trigger header (`When this creature enters,`).
    AugmentTriggerHeader(TriggerSpec),
    /// Unstable Augment card standalone activated cost header (`{5}:`).
    AugmentActivatedHeader(Vec<Cost>),
}
