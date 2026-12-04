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
}

/// Typed color domain for dynamically-restricted mana production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManaColorDomain {
    CommanderColorIdentity,
    Among(Box<ObjectFilter>),
    ExiledWithSelf,
    OpponentsLandCouldProduce,
    ProducedBySubject(Box<SubjectRef>),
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
}

/// Typed token specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenSpec {
    Predefined(PredefinedToken),
    Creature {
        power: Option<ValueExpr>,
        toughness: Option<ValueExpr>,
        colors: ColorMask,
        card_types: CardTypeMask,
        subtypes: Vec<String>,
        keywords: Vec<KeywordSpec>,
        abilities: Vec<CompiledFaceV2>,
        #[serde(default)]
        chosen_color: bool,
        #[serde(default)]
        chosen_creature_type: bool,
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
    PowerUp,
    MaxTimesPerTurn(u8),
    Once,
    OnlyIf(Box<ConditionExpr>),
    AllowedPlayer(PlayerRef),
    ControlledContinuously,
    DuringCombatStep(CombatStepKind),
    // --- Stage 4C Final 422 ---
    Or(Box<ActivationRestriction>, Box<ActivationRestriction>),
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
    Destroy {
        can_regenerate: bool,
    },
    Exile {
        face_down: bool,
        counters: Option<(CounterKind, ValueExpr)>,
    },
    Sacrifice,
    Discard {
        hand: bool,
        random: bool,
    },
    Draw,
    Mill,
    SearchLibrary {
        reveal: bool,
        shuffle: bool,
        exact: bool,
    },
    Shuffle,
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
    GrantAbility(Box<CompiledFaceV2>),
    PutCounters {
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
        count: ValueExpr,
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
}

/// Zero-argument player keyword actions and game-state rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerActionKind {
    Proliferate,
    Populate,
    Manifest,
    ManifestDread,
    VentureIntoDungeon,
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
        #[serde(default)]
        at_random: bool,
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
    NumberInRange {
        min: u8,
        max: u8,
        #[serde(default)]
        exclude_previously_chosen: bool,
    },
    NumberAtLeast(u8),
    NumberAtMost(u8),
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
}

/// Typed iteration domain for `Effect::ForEach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForEachDomain {
    Player(PlayerRef),
    PlayersMatching(Box<SubjectRef>),
    EachPlayerWhoCant(PlayerRef),
    EachPlayerWhoDidntMoveMatching {
        player: PlayerRef,
        filter: Box<ObjectFilter>,
    },
    EachPlayerWhoDoes(PlayerRef),
    GraveyardWith(Box<ObjectFilter>),
    Object(Box<ObjectFilter>),
    ColorAmong(Box<ObjectFilter>),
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
    NextTurn,
    YourNext,
    Your,
    Each,
    The,
    EachPlayer,
    EachOpponent,
    EachOtherPlayer,
    ThatPlayer,
    DefendingPlayer,
    EnchantedController,
    ChosenPlayer,
    ThatCombat,
    ThatTurn,
}

/// Delayed trigger specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DelayedTriggerKind {
    Step {
        step: TurnStepAst,
        owner: StepOwner,
    },
    Event(TriggerSpec),
    /// One-shot delayed event trigger ("When you next cast ... or activate ...").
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
    PreventDamageInsteadThisWay { amount: ValueExpr },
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
        also_exile: bool,
        objects: Option<Box<ObjectFilter>>,
        triggered_abilities_only: bool,
    },
    // --- Stage 4B Pillar 5 ---
    CantPhaseIn,
    CantBeSacrificed,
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
}

/// Typed player-level static restriction kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerRestrictionKind {
    CantCastSpells,
    CantActivateAbilities { except_mana: bool },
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
    CantCastDuringEarlyTurns { max_turn: u8 },
    // --- Stage 4B Pillar 5 ---
    CantPayLifeForCosts { except_mana: bool },
    CantActivateLoyaltyAbilities,
    CantCycle,
    CantSpendManaToCastSelf,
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
    PlayAnyNumberOfLands,
    AttackOnlyChosenDirection { include_planeswalkers: bool },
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
    AdditionalOnDealtDamage,
    EntersDontTrigger,
    AdditionalOnAbility,
    // --- Stage 4B Pillar 5 ---
    EntersOrDiesDontTrigger,
    AdditionalOnTurnFaceUp,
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
    DoesntUntap,
    MustAttack,
    CanBlockAdditional(u8),
    CanBlockAnyNumber,
    EntersTapped,
    EntersUntapped,
    MayNotUntap,
    AllCreatureTypes,
    UntapDuringEachOtherUntap,
    AdditionalTypesChosen,
    IsChosenColor,
    IsChosenType,
    AssignDamageByToughness,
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
}

/// Miscellaneous typed replacement rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplacementRuleKind {
    LeaveBattlefieldExileInstead,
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
    ManaOverride(ManaCost),
    LifeFloor(i32),
    ExploreAgain(ObjectFilter),
    HalveOpponentCounters,
}

/// Typed replacement effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Replacement {
    EntersTapped {
        unless: Option<ConditionExpr>,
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
    ClaimThisAttractionPrize,
    RollToVisitAttractions,
    PlaceSticker,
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
}

/// Player + filtered-object trigger kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerObjectTriggerKind {
    ControlNo,
    TappedForMana,
    CardDiscarded,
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
    DealsDamage {
        combat_only: bool,
        noncombat_only: bool,
        source: Option<SubjectRef>,
        target: Option<SubjectRef>,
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
    },
    LifeChanged {
        player: PlayerRef,
        gained: bool,
    },
    CounterPlaced {
        subject: SubjectRef,
        kind: Option<CounterKind>,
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
}

/// Cause kind for `TriggerEvent::TriggeredAbilityCausedBy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerCauseKind {
    Entering,
    Attacking,
    TurningFaceUp,
}

/// Trigger specification (one or more events + optional intervening-if).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerSpec {
    pub events: Vec<TriggerEvent>,
    pub intervening_if: Option<ConditionExpr>,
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
}
