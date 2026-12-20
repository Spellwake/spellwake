//! Unified composable numeric expression used by both effect amounts and branch conditions.
use super::{
    AffectedPlayers, AttackTriggerMode, BodyContext, CardTypeMask, CastEntryKind, ColorMask,
    Comparison, CreatureTypeSlot, DefinitionError, DiesTriggerMode, FlowFacts, ObjectFilter,
    PlayerTriggerAction, ResolvingPlayer, SourceZoneFilter, TriggerEvent, TriggerGrouping,
    TriggerPlayerScope, TriggerSpec,
};
use crate::effects::CounterKind;
use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
};
use std::{collections::BTreeSet, num::NonZeroU16};

/// Zone scanned by a [`ValueExpr::Count`] expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueZone {
    Battlefield,
    Graveyard(ResolvingPlayer),
    Hand(ResolvingPlayer),
    /// All players' graveyards combined.
    AllGraveyards,
    /// All opponents' graveyards combined.
    OpponentsGraveyards,
    /// All players' hands combined.
    AllHands,
    /// All opponents' hands combined.
    OpponentsHands,
    /// Exile (either all cards in exile, or cards owned by a specific resolving player).
    Exile(Option<ResolvingPlayer>),
    /// The stack (CR 405: spells and abilities currently on the stack).
    Stack,
    /// The command zone (CR 408: either all objects in the command zone or those owned by a resolving player).
    Command(Option<ResolvingPlayer>),
    /// Cards exiled with / imprinted by the ability source.
    LinkedExile,
    /// Cards in a resolving player's library.
    Library(ResolvingPlayer),
    /// Objects bound in `ExecEnv` at the given slot (falling back to companion LKI snapshots).
    Bound(crate::toolbox::BindingId),
    /// Objects moved, revealed, drawn, or affected by the preceding resolution action (LKI-aware).
    LastMoved,
    /// Triggering batch subjects captured on the resolving triggered ability (live or LKI).
    TriggerSubjects,
}

/// Orthogonal aggregation operator evaluated by [`ValueExpr::QueryAggregate`] over any [`crate::toolbox::ObjectQuery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryAggregateOp {
    /// Aggregate an [`ObjectStatKind`] via [`StatAggregate`] (`Max` / `Min` / `Sum` / `CountDistinct`).
    Stat {
        stat: ObjectStatKind,
        op: StatAggregate,
    },
    /// Number of distinct card types among returned objects.
    DistinctCardTypes,
    /// Number of distinct subtypes among returned objects (optionally restricted to one `CardType`).
    DistinctSubtypes(Option<super::CardType>),
    /// Number of distinct counter kinds present (>0) on returned objects.
    DistinctCounterKinds,
    /// Number of distinct colors among returned objects (0..=5).
    DistinctColors,
    /// Number of distinct unordered 2-color pairs among returned objects.
    DistinctColorPairs,
    /// Number of distinct printed mana costs among returned objects.
    DistinctManaCosts,
    /// Number of distinct card names among returned objects.
    DistinctNames,
    /// Maximum number of returned objects sharing a single creature subtype.
    MaxSharedCreatureType,
    /// Sum of distinct card types and distinct subtypes across returned objects.
    TotalTypesAndSubtypes,
    /// Sum of generic mana amounts in printed mana costs across returned objects.
    GenericManaInCost,
    /// Total colored mana symbols matching `ColorMask` in printed mana costs (Chroma/Devotion).
    Chroma(ColorMask),
    /// Isolated Unfinity name-sticker metadata query over queried objects.
    StickerMetadata(StickerMetadataQuery),
    /// Greatest number of stored die results on each queried object having the same numeric value (e.g. Centaur of Attention).
    GreatestStoredDieResultModeCount,
    /// Number of distinct non-empty printed expansion set codes among returned objects (`Symbol Status`).
    DistinctExpansionSymbols,
    /// Number of distinct non-empty printed artist names among returned objects (`Convention Maro`).
    DistinctArtists,
}

/// Isolated Unfinity sticker metadata query evaluated over name stickers on queried objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickerMetadataQuery {
    /// Count of unique vowels (A, E, I, O, U, Y) on name stickers attached to queried objects.
    UniqueVowels,
    /// Total occurrences of ASCII `letter` (case-insensitive) in name stickers on queried objects.
    LetterCount(u8),
    /// Count of name stickers on queried objects whose alphabetic letter count falls within `[min_letters, max_letters]`
    /// and optionally whose name begins with the ASCII letter chosen in `starts_with_letter_binding` (`1..=26` -> `'A'..='Z'`).
    NameStickerCount {
        min_letters: Option<u8>,
        max_letters: Option<u8>,
        starts_with_letter_binding: Option<crate::toolbox::BindingId>,
    },
}

/// Object statistic read by [`ValueExpr::ObjectStat`] or [`ValueExpr::Aggregate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectStatKind {
    Power,
    Toughness,
    ManaValue,
    Loyalty,
    /// Number of colors the object currently has (0 for colorless, 1..=5).
    ColorCount,
    /// Base power of the object (layer 7b, before counters and +X/+Y buffs).
    BasePower,
    /// Base toughness of the object (layer 7b, before counters and +X/+Y buffs).
    BaseToughness,
    /// Number of times this permanent has mutated (CR 702.140).
    MutatedCount,
    /// Number of times this permanent has attacked this turn.
    TimesAttackedThisTurn,
    /// Number chosen for this permanent as it entered or via its stored entry-number choice.
    EntryChosenNumber,
    /// Number of colored mana symbols in the object's mana cost (CR 202.2).
    ColoredManaSymbols,
    /// Number of mana symbols of a specific color in the object's mana cost (CR 202.2 / Chroma).
    ManaSymbolsOfColor(crate::characteristics::Color),
    /// Number of times this permanent regenerated during the current turn.
    TimesRegeneratedThisTurn,
    /// Total toxic value of this object (CR 702.164b).
    TotalToxic,
    /// Number of card types this object shares with cards exiled by the source permanent (e.g. Cemetery Prowler).
    SharedCardTypesWithSourceExiled,
    /// Number of colors this object shares with the source permanent's chosen color(s) (e.g. Tablet of the Guilds, Seal of the Guildpact).
    SharedColorsWithSourceChosen,
    /// Excess damage dealt to this object during the current spell or ability resolution (CR 120.4a).
    ExcessDamageDealtThisResolution,
    /// Amount of damage currently marked on this battlefield permanent (CR 120.6).
    MarkedDamage,
    /// Number of times modes were chosen when casting this modal spell (CR 700.2).
    ModesChosen,
    /// `1` if the object currently has any ability other than keyword abilities (CR 702), else `0`.
    HasNonKeywordAbilities,
    /// Number of whitespace-separated words in the object's current name(s).
    WordsInName,
    /// Number of distinct vowels (A, E, I, O, U, Y, case-insensitive) in the object's current name(s).
    UniqueVowelsInName,
    /// Number of occurrences of the chosen ASCII letter (`1..=26` -> `'A'..='Z'`, case-insensitive)
    /// in the object's current name(s). Reads `slot` when `Some`, or the source's stored entry letter.
    ChosenLetterCountInName(Option<crate::toolbox::BindingId>),
    /// Number of non-empty lines in the object's printed rules text (`Alexander Clamilton`).
    LinesOfRulesText,
    /// Number of non-empty lines in the object's printed flavor text (`Meet and Greet "Sisay"`).
    LinesOfFlavorText,
    /// Number of ASCII uppercase letters in the object's printed rules text, ignoring reminder text (`capital offense`).
    CapitalLettersInRulesText,
    /// Number of punctuation marks in the object's text box (`Punctuate`).
    PunctuationMarksInTextBox,
    /// Largest integer printed in the object's text box (`Pygmy Giant`).
    MaxNumberInTextBox,
    /// `1` if the object's printed rules text refers to any kind of counter (`Everythingamajig`, `Giant Fan`), else `0`.
    RefersToAnyCounter,
    /// `1` if all printed checklist card types on the object have been marked/covered (`Bucket List`), else `0`.
    ChecklistAllMarked,
    /// Number of triggered abilities currently on the object (`Trigger Happy`).
    TriggeredAbilityCount,
    /// `1` if the object has a hat in its art or via hat sticker (`Hat Trick`, `"Brims" Barone`), else `0`.
    HasHat,
    /// `1` if the object is currently held above the battlefield (`Hoisted Hireling`, Tabletop Honor System), else `0`.
    HeldAboveBattlefield,
    /// Number of physical hands touching this object (`A Real Handful`, Tabletop Honor System).
    HandsTouchingCount,
    /// Number of dice currently stacked on the object (`Boomstacker`, Tabletop Honor System).
    DiceInStack,
    /// `1` if the cracks in this object's art are completely covered (`Astroquarium`, Tabletop Honor System), else `0`.
    ArtCracksCovered,
    /// Number of people who have signed this object (`Autograph Book`, Tabletop Honor System).
    SignaturesCount,
    /// Number of untouched items in this object's art (`Juggletron`, Tabletop Honor System).
    UntouchedItemsInArtCount,
    /// Number of die roll results currently stored on this object (`Goblin Girder Gang`).
    StoredDieResultsCount,
    /// 1-based chosen/stored die roll result value attached to the object (`Souvenir T-Shirt`),
    /// returning 0 if no result is stored at that index.
    StoredDieResultAt(u8),
    /// Number of completed 3-in-a-row lines on this object's B-I-N-G-O grid (`B-I-N-G-O`).
    BingoRowsCompleted,
    /// `1` if the object's printed rarity matches any bit in the [`crate::program::CardRarity::mask_bit`] mask (`Well Done`), else `0`.
    HasRarityMask(u8),
    /// Alchemy persistent numeric intensity on the object (persists across zone changes by physical card).
    Intensity,
}

/// Aggregation operator over matching battlefield objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatAggregate {
    Max,
    Min,
    Sum,
    /// Number of distinct values, with objects lacking the statistic omitted.
    CountDistinct,
}

impl StatAggregate {
    /// Reduce the actual values of matching objects without narrowing rules integers.
    pub(crate) fn evaluate(self, values: impl Iterator<Item = RulesInteger>) -> RulesInteger {
        match self {
            Self::Max => values.max().unwrap_or_else(|| 0.into()),
            Self::Min => values.min().unwrap_or_else(|| 0.into()),
            Self::Sum => values.fold(0.into(), |total: RulesInteger, value| total.plus(&value)),
            Self::CountDistinct => RulesInteger::from_usize(values.collect::<BTreeSet<_>>().len()),
        }
    }
}

/// Subject whose statistic is read by [`ValueExpr::ObjectStat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueObjectRef {
    AbilitySource,
    TriggerSource,
    TargetObject,
    DyingSource,
    DyingCreature,
    EnteringPermanent,
    DestructionTarget,
    SacrificedCreature,
    LastSacrificedCreature,
    SacrificedPermanent,
    ExiledCostCreature,
    /// Card revealed as an additional cost to cast the resolving spell.
    RevealedCostCard,
    /// Card discarded as a cost to activate the resolving ability or cast the resolving spell.
    DiscardedCostCard,
    /// Object returned to hand as part of paying the spell's cast cost (e.g. Web-slinging, Sneak).
    ReturnedCostObject,
    TriggeringSpell,
    FinalSaga,
    /// Top card revealed by a reveal-only library look (`ZoneOp` with `ZoneDest::RevealOnly`) or `LibraryTopAction::MayRevealTop`.
    RevealedTop,
    /// Object that caused the current triggered ability to fire (e.g., entering/attacking/targeted/dying permanent).
    TriggerSubject,
    /// Permanent to which the ability source Aura or Equipment is attached.
    AttachedHost,
    /// Army token most recently created or grown by `PlayerKeywordAction::Amass` in this resolution.
    LastAmassedArmy,
    /// First object moved, revealed, drawn, or affected by the preceding resolution action (LKI-aware).
    LastMoved,
    /// First object destroyed by the preceding destruction action (LKI-first per CR 400.7/608.2h).
    LastDestroyed,
    /// First object bound in `ExecEnv` at the given slot (live on battlefield, LKI fallback when departed).
    BoundObject(crate::toolbox::BindingId),
}

/// Subject whose counters are counted by [`ValueExpr::CounterCount`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterSubjectRef {
    AbilitySource,
    /// CR 201.5 / 201.5b: The permanent (e.g. Aura or Equipment) that granted the
    /// currently resolving ability to another permanent.
    GrantingSource,
    TriggerSource,
    DyingSource,
    TargetObject,
    TriggerSubject,
    AttachedHost,
    ControllerExperience,
    ControllerEnergy,
    ControllerPoison,
    /// Arbitrary player counter kind on any resolving player (poison, energy, experience, rad, etc.).
    PlayerCounter(ResolvingPlayer, CounterKind),
}

/// Attached permanents counted by [`ValueExpr::AttachedCount`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachedCountKind {
    EquipmentOnSource,
    AurasAndEquipmentOnSource,
    CursesOnRelatedPlayer,
    /// Count of battlefield permanents attached to `host` matching `filter`
    /// (excluding the ability source when `exclude_source` is true).
    MatchingOnHost {
        host: ValueObjectRef,
        filter: Box<ObjectFilter>,
        exclude_source: bool,
    },
}

/// Player-agnostic zone kind for [`SourceStateExpr::InZone`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceZoneKind {
    Battlefield,
    Graveyard,
    Hand,
    Exile,
    Command,
    Stack,
    Library,
}

/// Tracked source trait for mana provenance queries ("mana from a Cave/Desert/Treasure/artifact/creature/snow/basic land spent to cast").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManaSourceTrait {
    Snow,
    Legendary,
    Treasure,
    Creature,
    Artifact,
    Cave,
    Desert,
    BasicLand,
    /// Mana produced specifically by the resolving ability's own source permanent
    /// ("using mana produced by this permanent").
    AbilitySource,
    /// Mana of a specific color or colorless type spent to cast the spell (e.g. Clay Champion).
    ManaType(crate::mana::ManaType),
    /// Mana produced by a source that could produce two or more colors of mana (e.g. Experiment Five `{Z}`).
    MulticolorProducer,
}

/// Source-permanent state or turn-history scalar read by [`ValueExpr::SourceState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStateExpr {
    /// `1` if the ability source entered the battlefield this turn, else `0`.
    EnteredThisTurn,
    /// `1` if the ability source attacked this turn, else `0`.
    AttackedThisTurn,
    /// `1` if the ability source attacked or blocked this turn, else `0`.
    AttackedOrBlockedThisTurn,
    /// `1` if the ability source is attacking or blocking in the current combat, else `0`.
    AttackedOrBlockedThisCombat,
    /// `1` if the ability source is currently the only attacking creature, else `0`.
    AttackingAlone,
    /// `1` if the ability source is saddled, else `0`.
    Saddled,
    /// `1` if the ability source is renowned, else `0`.
    Renowned,
    /// `1` if the ability source is currently paired with another creature (soulbond), else `0`.
    Paired,
    /// `1` if the ability source is monstrous (CR 701.31), else `0`.
    Monstrous,
    /// `1` if tribute was paid as the ability source entered the battlefield (CR 702.104), else `0`.
    TributePaid,
    /// `1` if the ability source is suspected (CR 701.58), else `0`.
    Suspected,
    /// `1` if the ability source Case is solved (CR 719), else `0`.
    Solved,
    /// `1` if the ability source is prepared, else `0`.
    Prepared,
    /// `1` if the source permanent is currently harnessed (CR 701.64), else `0`.
    Harnessed,
    /// `1` if the source permanent's Motivate cost has been paid, else `0`.
    Motivated,
    /// `1` if entry option index `u8` was chosen as the ability source entered, else `0`.
    EntryOptionChosen(u8),
    /// `1` if the ability source is goaded, else `0`.
    Goaded,
    /// `1` if the ability source was exerted this turn, else `0`.
    ExertedThisTurn,
    /// `1` if the ability source is currently in `zone`, else `0`.
    InZone(SourceZoneKind),
    /// Total damage dealt to the ability source this turn.
    DamageDealtThisTurn,
    /// Number of times any activated ability of the ability source was activated this turn.
    AbilityActivatedThisTurn,
    /// Number of times abilities of the ability source have resolved this turn.
    AbilityResolvedCountThisTurn,
    /// Total mana spent to cast the ability source.
    ManaSpentToCast,
    /// Number of distinct colors of mana spent to cast the ability source.
    ColorsSpentToCast,
    /// Amount of a specific mana type spent to cast the ability source.
    ManaTypeSpentToCast(crate::mana::ManaType),
    /// Amount of mana produced by sources matching a tracked source trait spent to cast the ability source.
    ManaSpentFromTrait(ManaSourceTrait),
    /// `1` if the ability source was cast from anywhere other than its caster's hand.
    CastFromOutsideHand,
    /// `1` if the ability source was cast from exile.
    CastFromExile,
    /// `1` if the ability source was cast from a graveyard.
    CastFromGraveyard,
    /// `1` if the ability source was cast during its controller's main phase.
    CastDuringMainPhase,
    /// `1` if the ability source was bargained.
    Bargained,
    /// `1` if the ability source's emerge cost was paid.
    PaidEmergeCost,
    /// `1` if a creature card exiled to pay the ability source's escape cost had `keyword`.
    EscapeExiledCreatureHadKeyword(crate::characteristics::KeywordAbility),
    /// `1` if the gift was promised for the ability source.
    GiftPromised,
    /// `1` if the ability source was cleaved.
    Cleaved,
    /// `1` if evidence was collected for the ability source.
    EvidenceCollected,
    /// `1` if the ability source is currently its controller's Ring-bearer (CR 701.52).
    IsRingBearer,
    /// `1` if the ability source entered the battlefield from a graveyard.
    EnteredFromGraveyard,
    /// `1` if an alternative or keyword casting cost was paid for the ability source.
    PaidAlternative,
    /// `1` if the ability source's Impending cost was paid (CR 702.176a), including copies.
    ImpendingPaid,
    /// `1` if the ability source was cast (optionally requiring by its current controller and/or from hand).
    WasCast {
        by_controller: bool,
        from_hand: bool,
    },
    /// `1` if the ability source entered the battlefield from `zone`.
    EnteredFromZone(super::SourceZoneFilter),
    /// `1` if the ability source was played (as a land play or cast spell) from `zone` (CR 601.1 / 305.4).
    PlayedFromZone(super::SourceZoneFilter),
    /// `1` if the related donor player is the ability source's controller, else `0`.
    DonorControlledByController,
    /// `1` if the source spell/permanent was kicked with printed kicker index `usize`, else `0`.
    KickedIndex(usize),
    /// `1` if the ability source is in a hand belonging to an opponent of its owner, else `0` (e.g. `X`).
    InOwnersOpponentHand,
}

/// Coarse turn phase tested by [`PlayerStatExpr::IsInPhase`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseCheck {
    Beginning,
    Main,
    Combat,
    Ending,
}

/// Turn-history statistic checked across active opponents.
/// Turn-start Commander Bounty (`Wanted!`) target player selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BountyTargetKind {
    NearestOpponentLeft,
    NearestOpponentRight,
    MostLifeOrTied,
    MostCardsInHandOrTied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpponentTurnStat {
    Discarded,
    Sacrificed,
    CastSpells,
    DrewCards,
    Attacked,
    GainedLife,
    LostLife,
    PlayedLand,
    CreatureEntered,
    PermanentLeft,
    SearchedLibrary,
    DealtNoncombatDamageLastTurn,
    AttackedControllerLastTurn,
}

/// Turn- and game-history scalar statistic read for a resolved player via [`PlayerStatExpr::TrackedStat`].
/// Scalar player metric evaluated per participant by [`TrackedPlayerStat::CountPlayersMatching`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerCountMetric {
    HandSize,
    GraveyardSize,
    Counter(crate::effects::CounterKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackedPlayerStat {
    CreaturesLeftBattlefieldThisTurn,
    OpponentsCreaturesExiledThisTurn,
    EnergyPaidOrLostThisTurn,
    UnspentMana(Option<crate::characteristics::Color>),
    ScriedOrSurveilledThisTurn,
    EmptyHandAtTurnStart,
    WasMonarchAtTurnStart,
    SpellsCastThisGame,
    /// Number of extra turns this player has begun during the current game.
    ExtraTurnsBegunThisGame,
    CurrentTurnNumber,
    /// Per-seat turn count if it is currently this seat's turn, otherwise `i64::MAX`
    /// (for "unless it's your first, second, or third turn of the game", e.g. Starting Town).
    OwnTurnNumberIfActive,
    AttackedControllerThisTurn {
        include_planeswalkers: bool,
    },
    AttackedControllerLastTurn,
    IsOpponentOfController,
    OpponentsAttackedThisTurn,
    AnyCounterPutOnControlledPermanentThisTurn(crate::effects::CounterKind),
    CastSpellOrPutPermanentLastTurn,
    DestroyedByControllerThisTurn,
    ReturnedToHandFromBattlefieldThisTurn,
    EnteredUnderControlLastTurn,
    /// Count participants (`!opponents_only || p != seat`) whose `metric` satisfies `comparison` `threshold`.
    CountPlayersMatching {
        opponents_only: bool,
        metric: PlayerCountMetric,
        comparison: super::Comparison,
        threshold: u8,
    },
    PlayersLostGame,
    OpponentMaxTurnStat(OpponentTurnStat),
    MaxDamageDealtBySingleSourceThisTurn,
    DealtCombatDamageSinceLastTurn,
    PermanentEnteredFaceDownThisTurn,
    TurnedPermanentFaceUpThisTurn,
    DealtNoncombatDamageThisTurn,
    UnlockedDoors,
    /// Number of distinct sources that dealt damage this turn matching the given source/recipient constraints.
    TurnDamageSourceCount {
        source_types: CardTypeMask,
        source_controlled_by_player: bool,
        recipient_is_player: bool,
        combat_only: bool,
    },
    /// Total number of spells with the current source's card name cast by the player this game (CR 601.2i).
    SpellsCastWithSourceNameThisGame,
    /// `1` if a permanent matching `card_types` controlled by an opponent (when `opponents_only`)
    /// or by the player (when `!opponents_only`) received excess damage this turn (CR 120.4a).
    PermanentDealtExcessDamageThisTurn {
        card_types: CardTypeMask,
        opponents_only: bool,
    },
    /// `1` if the player was directly attacked during the current step (CR 508.1).
    AttackedThisStep,
    /// Number of differently named dungeons the player has completed this game (CR 309.7).
    DistinctCompletedDungeons,
}

/// Boolean player-level Tabletop Honor System flag tested by [`PlayerStatExpr::TabletopPlayerFlag`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabletopPlayerFlag {
    WearingHat,
    Standing,
    Eating,
    TouchingOwnHand,
    MoreDifferentGenderInRoom,
}

/// Numeric player-level Tabletop Honor System metric read by [`PlayerStatExpr::TabletopPlayerCount`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabletopPlayerMetric {
    AgeYears,
    AgeDecades,
    /// Player height in half-feet (`Avatar of Me`, Tabletop Honor System).
    HeightHalfFeet,
    /// Player American shoe size in halves (`Avatar of Me`, Tabletop Honor System).
    ShoeSizeHalves,
    GamesLostSinceLastWin,
    PeopleWhoHighFived,
    MagicBrandedItemsWorn,
    VisibleRoomItem(crate::characteristics::VisibleRoomItem),
}

/// Printed metadata predicate tested on an object by [`PlayerStatExpr::ObjectPrintingPredicate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectPrintingPredicate {
    /// Object's printed artist matches `Some(name)` (case-insensitive) or the source's entry-chosen text (`None`).
    ArtBy(Option<String>),
    /// Object's printed watermark matches `Some(wm)` (case-insensitive) or the source's entry-chosen text (`None`).
    HasWatermark(Option<String>),
    /// Object's printed art tags contain `tag` (case-insensitive, e.g. `"tree"` for `Selfie Preservation`).
    HasArtTag(String),
    /// Object does not share a printed expansion set code with any permanent controlled by controller
    /// (when `check_battlefield`) or any card in controller's graveyard (when `check_graveyard`).
    DoesntShareExpansionSymbolWithController {
        check_battlefield: bool,
        check_graveyard: bool,
    },
}

/// Comparison predicate evaluated per player relative to an explicit `anchor` player
/// (e.g. CR 702.21a Ward costs where `anchor` is the Ward payer rather than controller).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AnchorPlayerComparison {
    MoreLands,
    AtLeastTwoMoreLands,
    MoreCreatures,
    FewerCreatures,
    MoreCardsInHand,
    BelowHalfStartingLife,
    AtMostHalfStartingLife,
    DealtCombatDamageThisTurn,
    DrewAtLeastThisTurn(u8),
    LandsEnteredAtLeastThisTurn(u8),
    AttackedByAnchorThisCombat,
}

/// Player-level scalar statistic read by [`ValueExpr::PlayerStat`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerStatExpr {
    ControllerLife,
    ControllerLifeAboveStarting,
    StartingLife(ResolvingPlayer),
    OpponentMaxLife,
    /// Minimum life total among active opponents (falls back to controller life if no opponents).
    OpponentMinLife,
    /// Maximum count of `CounterKind` across active opponents (e.g. Corrupted poison check).
    OpponentMaxCounter(CounterKind),
    /// Nonzero (`1`) if any active opponent performed the tracked turn action this turn.
    OpponentStatThisTurn(OpponentTurnStat),
    /// Global day/night state: `0 = Neither`, `1 = Day`, `2 = Night`.
    DayNightState,
    /// Current Commander Bounty (`Wanted!`) reward level (`1..=4`).
    BountyRewardLevel,
    /// `1` if the turn-start Commander Bounty target player (`kind`) was dealt combat damage
    /// this turn, otherwise `0`.
    BountyTargetDealtCombatDamageThisTurn(BountyTargetKind),
    /// `1` if a permanent matching `filter` controlled by `player` attacked alone this turn,
    /// otherwise `0`.
    ControlledCreatureAttackedAloneThisTurn {
        player: ResolvingPlayer,
        filter: Box<ObjectFilter>,
    },
    /// Minimum number of cards in any active participant's library.
    MinLibrarySize,
    OpponentsLifeLostThisTurn,
    CardsDrawnThisTurn,
    CardsShortOfHandSize(u8),
    LargestHandSize,
    ControllerIsMonarch,
    OpponentIsMonarch,
    NoMonarch,
    ControlsGreatestCreature,
    /// Turn/game-history scalar read for `ResolvingPlayer`.
    TrackedStat(ResolvingPlayer, TrackedPlayerStat),
    /// `1` when the resolved player is the active player, otherwise `0`.
    PlayerIsActivePlayer(ResolvingPlayer),
    /// Per-player coin flip outcome from the current resolution: `1` for heads, `0` for tails,
    /// `-1` if the resolved player has not flipped a coin during this resolution (CR 705.1).
    LastCoinFlipOutcome(ResolvingPlayer),
    /// `1` if the resolved player discarded a card during this resolution that shares a card type
    /// with a card discarded by the ability's controller during this resolution, otherwise `0`.
    DiscardedSharedCardTypeWithController(ResolvingPlayer),
    /// `1` if the ability source creature was declared attacking the resolved player directly
    /// during its controller's last combat phase, otherwise `0` (CR 508.1 / 508.4).
    AttackedBySourceLastCombat(ResolvingPlayer),
    ControllerIsAttacking,
    ControllerIsDefending,
    /// Current speed (0..=4) of `ResolvingPlayer` (CR 702.179).
    /// Speed of the specified player, or maximum speed among a multi-player group (CR 702.179).
    PlayerSpeed(super::AffectedPlayers),
    /// Number of distinct card types among cards in the graveyards of `AffectedPlayers` (CR 205.2a).
    GraveyardDistinctCardTypes(super::AffectedPlayers),
    /// Total number of turns the selected player(s) have taken this game (including the current turn).
    TurnsTakenThisGame(super::AffectedPlayers),
    /// Number of distinct non-creature subtypes among cards in `zone` (CR 205.3 / Subgoyf).
    DistinctNonCreatureSubtypesInZone(super::ValueZone),
    /// Number of active (living) players currently in the game.
    ActivePlayerCount,
    /// Number of emblems currently controlled by `ResolvingPlayer` in the command zone (CR 114).
    EmblemCount(ResolvingPlayer),
    /// `1` if `player` has no maximum hand size or has an effective maximum hand size other than `size`, else `0`.
    HasMaxHandSizeOtherThan {
        player: ResolvingPlayer,
        size: u16,
    },
    /// `1` if permanents on the battlefield controlled by `player` collectively contain all 26 English letters
    /// (`A..=Z`, case-insensitive) in their current names, else `0`.
    ControlsAllAlphabetLetters(ResolvingPlayer),
    /// Greatest number of spells and abilities from different sources simultaneously on the stack this turn.
    MaxSimultaneousDistinctStackSourcesThisTurn,
    ControllerLifeLostThisTurn,
    ControllerLifeGainedThisTurn,
    ControllerSpellsCastThisTurn,
    CastSpellTypeThisTurn(super::CardType),
    CastNoncreatureSpellsThisTurn,
    CastSpellsFromHandThisTurn,
    ControllerAttackedThisTurn,
    AttackingCreaturesThisTurn,
    ControllerDiscardedThisTurn,
    ControllerSacrificedThisTurn,
    PermanentLeftBattlefieldThisTurn,
    NonlandPermanentLeftBattlefieldThisTurn,
    /// Total nonland permanents that left the battlefield under any player's control this turn (Void).
    AnyNonlandPermanentLeftBattlefieldThisTurn,
    /// `1` if any spell was cast via its warp cost this turn, else `0` (Void).
    AnySpellWarpedThisTurn,
    EnteredPermanentThisTurn,
    EnteredTypeThisTurn(super::CardType),
    CreatureEnteredUnderControlThisTurn,
    PlayedLandThisTurn,
    CardsLeftGraveyardThisTurn,
    CreaturesDiedThisTurn,
    ControlledCreatureDiedThisTurn,
    CreatedTokensThisTurn,
    OpponentDealtDamageThisTurn {
        noncombat_only: bool,
    },
    DescendedThisTurn,
    CommittedCrimeThisTurn,
    /// Number of crimes committed by any resolving player this turn (CR 700.13).
    CrimesCommittedThisTurn(ResolvingPlayer),
    /// `1` if a land controlled by `player` could produce mana of `color`, else `0` (CR 106.7).
    LandsCanProduceColor {
        player: ResolvingPlayer,
        color: crate::characteristics::Color,
    },
    /// Number of distinct elemental bending actions (waterbend, earthbend, firebend, airbend)
    /// performed by the controller this turn (0..=4).
    DistinctElementalBendsThisTurn,
    ControllerHasDesignation(crate::characteristics::ThresholdDesignation),
    AnyOpponentPoisoned,
    /// Current life total of any resolving player.
    PlayerLife(ResolvingPlayer),
    /// Number of cards drawn by `ResolvingPlayer` during the previous turn.
    CardsDrawnLastTurn(ResolvingPlayer),
    /// `1` if `ResolvingPlayer` cast a spell since the source controller's last turn ended, else `0`.
    CastSpellSinceControllerLastTurnEnded(ResolvingPlayer),
    /// `1` if any opponent of the source controller cast a spell since the controller's last turn ended, else `0`.
    AnyOpponentCastSpellSinceControllerLastTurnEnded,
    /// `1` if `ResolvingPlayer` planeswalked to the source plane/phenomenon this turn, else `0`.
    PlaneswalkedToSourceThisTurn(ResolvingPlayer),
    /// Number of cards in any resolving player's hand.
    PlayerHandSize(ResolvingPlayer),
    /// Number of cards in any resolving player's library.
    PlayerLibrarySize(ResolvingPlayer),
    /// Number of cards in any resolving player's graveyard.
    PlayerGraveyardSize(ResolvingPlayer),
    /// `1` if the controller activated a loyalty ability this turn, else `0`.
    LoyaltyActivatedThisTurn,
    /// `1` if it is currently the controller's main phase, else `0`.
    IsOwnMainPhase,
    /// `1` if the controller has activated an exhaust ability on the source permanent, else `0`.
    ExhaustActivatedThisTurn,
    /// Number of dungeons the controller has completed this game (CR 309.7).
    CompletedDungeons,
    /// Number of times the Ring has tempted the controller (0..=4, CR 701.52).
    RingLevel,
    /// `1` if the controller currently has the initiative (CR 725), else `0`.
    HasInitiative,
    /// Number of combat phases that have begun this turn (1 during the first combat phase).
    CombatPhasesThisTurn,
    /// Number of cards put into the controller's graveyard from anywhere this turn.
    CardsEnteredGraveyardThisTurn,
    /// Number of counters placed on creatures by the controller this turn.
    CountersPlacedOnCreaturesThisTurn,
    /// Number of lands that entered the battlefield under `ResolvingPlayer`'s control this turn.
    LandsEnteredThisTurn(ResolvingPlayer),
    /// Number of dice rolled by the controller this turn.
    DiceRolledThisTurn,
    /// Total mana value of other spells the controller cast this turn.
    OtherSpellsCastManaValueThisTurn,
    /// Number of other spells the controller cast this turn (excluding the source if on the stack).
    OtherSpellsCastThisTurn,
    /// Maximum life lost by any single player this turn (0 if no player lost life).
    MaxPlayerLifeLostThisTurn,
    /// Number of spells matching `filter` cast by `players` this turn (optionally from `from_zone`).
    SpellsCastMatchingThisTurn {
        players: super::AffectedPlayers,
        filter: Box<ObjectFilter>,
        from_zone: Option<super::SourceZoneFilter>,
    },
    /// Number of spells matching `filter` cast by `players` this turn strictly BEFORE the triggering spell
    /// (CR 603.2 / Thousand-Year Storm).
    SpellsCastBeforeTriggerMatchingThisTurn {
        players: super::AffectedPlayers,
        filter: Box<ObjectFilter>,
        from_zone: Option<super::SourceZoneFilter>,
    },
    /// `1` if `player` activated an ability of a card in a graveyard this turn, else `0`.
    ActivatedGraveyardAbilityThisTurn(ResolvingPlayer),
    /// Total life lost by `player` during the previous turn.
    PlayerLifeLostLastTurn(ResolvingPlayer),
    /// Total spells cast by all players during the previous turn.
    SpellsCastLastTurn,
    /// Maximum spells cast by any single player during the previous turn.
    MaxPlayerSpellsCastLastTurn,
    /// Total cards put into exile this turn.
    CardsExiledThisTurn,
    /// Number of cards matching `filter` put into a graveyard this turn.
    GraveyardArrivalsMatchingThisTurn {
        filter: Box<ObjectFilter>,
        from_battlefield_only: bool,
        controller: Option<ResolvingPlayer>,
    },
    /// Number of objects matching `filter` sacrificed by `players` this turn.
    SacrificedMatchingThisTurn {
        players: super::AffectedPlayers,
        filter: Box<ObjectFilter>,
    },
    /// Total damage dealt by `subject` this turn (optionally to opponents / combat only).
    DamageDealtThisTurn {
        subject: ValueObjectRef,
        to_opponent_only: bool,
        combat_only: bool,
    },
    /// Total damage (or excess damage when `excess_only`) dealt to `subject` this turn.
    DamageReceivedThisTurn {
        subject: ValueObjectRef,
        excess_only: bool,
    },
    /// `1` if `player` controls the permanent matching `filter` with the greatest `stat` (or tied), else `0`.
    ControlsGreatestStat {
        player: ResolvingPlayer,
        filter: Box<ObjectFilter>,
        stat: ObjectStatKind,
    },
    /// `1` if `player` has the most life among active players (or tied when `allow_tie`), else `0`.
    PlayerHasMostLife {
        player: ResolvingPlayer,
        allow_tie: bool,
    },
    /// `1` if `player` has the most objects matching `filter` in `zone` (or tied when `allow_tie`), else `0`.
    PlayerControlsMost {
        player: ResolvingPlayer,
        zone: ValueZone,
        filter: Box<ObjectFilter>,
        allow_tie: bool,
    },
    /// `1` if the current turn step equals `step` (and active player matches `player` when `Some`), else `0`.
    IsInStep {
        step: crate::turn::Step,
        player: Option<ResolvingPlayer>,
    },
    /// `1` if the current turn phase equals `phase` (and active player matches `player` when `Some`), else `0`.
    IsInPhase {
        phase: PhaseCheck,
        player: Option<ResolvingPlayer>,
    },
    /// `1` if `player` was the starting player of the game (CR 103.2), else `0`.
    IsStartingPlayer(ResolvingPlayer),
    /// Highest number noted during the draft by `player` for cards named `card_name` (0 if none).
    DraftNotedMaxNumber {
        player: ResolvingPlayer,
        card_name: String,
    },
    /// Number of cards removed from the draft by `player` with cards named `card_name`.
    DraftRemovedCardCount {
        player: ResolvingPlayer,
        card_name: String,
    },
    /// `1` if `player` guessed correctly during the draft for cards named `card_name`, else `0`.
    DraftGuessedCorrectly {
        player: ResolvingPlayer,
        card_name: String,
    },
    /// `1` if `player` removed a card (optionally creature-only) with `keyword` from the draft
    /// with cards named `card_name`, else `0`.
    DraftRemovedWithKeyword {
        player: ResolvingPlayer,
        card_name: String,
        keyword: crate::characteristics::KeywordAbility,
        creature_only: bool,
    },
    /// `1` if every card in `player`'s card pool started the game in their library or command zone (Worldknit), else `0`.
    AllPoolCardsInLibraryOrCommand(ResolvingPlayer),
    /// `1` if the ability source's most recent physical dexterity flip turned over completely at least once, else `0`.
    PhysicalFlipTurnedOver,
    /// Number of cards revealed by `player` during the current turn (`Infernius Spawnington III, Esq.`).
    CardsRevealedThisTurn(ResolvingPlayer),
    /// `1` if `player` tapped a permanent (or nonland permanent when `nonland_only`) this turn, else `0`.
    TappedPermanentThisTurn {
        player: ResolvingPlayer,
        nonland_only: bool,
    },
    /// `1` if strictly one active player has won more Magic games today than any other (`Ghazbán Ogress`), else `0`.
    SinglePlayerWonMostGamesToday,
    /// `1` if the current calendar season matches (`Spirit of the Season`), else `0`.
    CurrentSeasonIs(crate::characteristics::CalendarSeason),
    /// Current wall-clock hour in 12-hour format (`1..=12`, `Elvish House Party`).
    CurrentHourTwelveHour,
    /// `1` if it is dark outdoors (`Old-Fashioned Vampire`), else `0`.
    DarkOutdoors,
    /// `1` if `player` (or any active opponent when `None`) satisfies the Tabletop Honor System
    /// boolean `flag` (inverted when `negated`), else `0`.
    TabletopPlayerFlag {
        player: Option<ResolvingPlayer>,
        flag: TabletopPlayerFlag,
        negated: bool,
    },
    /// `1` if `player` is taller (`taller: true`) or shorter (`taller: false`) than `other`
    /// (`None` = any active opponent, `Man of Measure`), else `0`.
    TabletopPlayerHeightComparison {
        player: ResolvingPlayer,
        other: Option<ResolvingPlayer>,
        taller: bool,
    },
    /// `1` if `viewer` can see `target` from their seat (`Gobsmacked`), else `0`.
    TabletopCanSeePlayer {
        viewer: ResolvingPlayer,
        target: ResolvingPlayer,
    },
    /// Numeric Tabletop Honor System metric for `player` (age, visible room items, high-fives, etc.).
    TabletopPlayerCount {
        player: ResolvingPlayer,
        metric: TabletopPlayerMetric,
    },
    /// Total fold count across battlefield permanents with the given English card name (`Octo Opus`).
    FoldsOnNamedPermanent(String),
    /// Dynamic count expression chosen during deck construction for `slot` (`Convention Maro`).
    DeckChoiceSlotCount(u8),
    /// `1` if the triggering/last die roll result is NOT already stored on the ability source (`Goblin Girder Gang`), else `0`.
    DieRollResultNotStoredOnSource,
    /// `1` if the chosen letter (in `slot`) has not yet been noted on the resolving source, else `0` (`Abstract Iguanart`).
    NotedLetterNotAlreadyNoted(Option<crate::toolbox::BindingId>),
    /// `1` if the triggering spell or land shares a mana value with any uncrossed chosen digit on the resolving source, else `0` (`Duelists' Convocation International`).
    SharesManaValueWithUncrossedDigit,
    /// `1` if all `count` chosen digits on the resolving source are crossed out, else `0` (`Duelists' Convocation International`).
    AllChosenDigitsCrossedOut {
        count: u32,
    },
    /// `1` if any creature type of the triggering object is on the controller's buddy list, else `0` (`Champion of the Hareish`).
    TriggerSubjectCreatureTypeOnBuddyList,
    /// `1` if the resolving source object is currently visible (not hidden) to opponents, else `0` (`Entirely Normal Armchair`).
    ObjectVisibleToOpponents,
    /// `1` if `player`'s name starts with the same letter as the bound exiled object, else `0` (`Stet, Draconic Proofreader`).
    PlayerNameStartsWithSameLetterAsBound(ResolvingPlayer, Option<crate::toolbox::BindingId>),
    /// `1` if `subject` satisfies the printed metadata `predicate`, else `0`.
    ObjectPrintingPredicate {
        subject: ValueObjectRef,
        predicate: ObjectPrintingPredicate,
    },
    /// Number of permanents controlled by the ability source's controller with the matching printed watermark
    /// (`Some(wm)` literal or `None` = source's entry-chosen text).
    CountWatermarkAmongControlled {
        watermark: Option<String>,
    },
    /// Number of distinct creature subtypes from `subtypes` present among creatures controlled by `player`,
    /// capped by the total number of distinct matching creatures controlled by `player` (`Auspicious Aquarium`).
    ControlDistinctCreatureTypesFromList {
        player: ResolvingPlayer,
        subtypes: Vec<CreatureTypeId>,
    },
    /// `1` if the two `ExecValue::Objects` bindings share at least one `ObjectId` (`The Superlatorium`), else `0`.
    BoundObjectsOverlap(crate::toolbox::BindingId, crate::toolbox::BindingId),
    /// `1` if `player`'s starting library had at least `excess` cards over the format minimum, else `0`.
    StartingLibraryOverMinimum {
        player: ResolvingPlayer,
        excess: u16,
    },
    /// `1` if `player` has lost at least one game in the current match, else `0`.
    HasLostGameThisMatch(ResolvingPlayer),
    /// `1` if `player` is "way behind" (at any point during this turn, an opponent had 10+ more life,
    /// controlled 3+ more creatures, or had 3+ more cards in hand), else `0`.
    IsWayBehind(ResolvingPlayer),
    /// `1` if `player` is an opponent of `source_player` and became afraid of `source_player` this turn
    /// (a Horror, Nightmare, enchantment, or face-down creature controlled by `source_player` entered
    /// the battlefield or attacked `player` this turn), else `0`.
    IsAfraidOf {
        player: ResolvingPlayer,
        source_player: ResolvingPlayer,
    },
    /// Number of creatures matching `filter` that attacked under `players`' control this turn.
    AttackedMatchingThisTurn {
        players: super::AffectedPlayers,
        filter: Box<ObjectFilter>,
    },
    /// Number of distinct creature powers among creatures controlled by `ResolvingPlayer` (Coven / Golden Ratio).
    ControlledDistinctCreaturePowers(ResolvingPlayer),
    /// Number of distinct card names among battlefield permanents controlled by `player` matching `filter` (Maze's End / Sandsteppe War Riders).
    ControlledDistinctNames {
        player: ResolvingPlayer,
        filter: Box<ObjectFilter>,
    },
    /// Number of battlefield permanents currently controlled by `player` matching `filter` that entered the battlefield this turn.
    FilteredEnteredThisTurn {
        player: ResolvingPlayer,
        filter: Box<ObjectFilter>,
    },
    /// Count of active players (or opponents of `anchor` when `opponents_only`) matching `kind`
    /// relative to `anchor` (CR 702.21a).
    PlayersMatchingAnchorComparison {
        anchor: ResolvingPlayer,
        opponents_only: bool,
        kind: AnchorPlayerComparison,
    },
    /// Number of active opponents who control more lands than the resolving controller.
    OpponentsWithMoreLandsThanController,
    /// Number of active opponents of `ResolvingPlayer` who were dealt damage this turn.
    OpponentsDealtDamageThisTurn(ResolvingPlayer),
    /// Number of active opponents who drew at least `min_cards` cards this turn.
    OpponentsDrewAtLeastThisTurn(u8),
    /// Number of active opponents who had at least `min_lands` lands enter under their control this turn.
    OpponentsLandsEnteredAtLeastThisTurn(u8),
    /// Total counters (of `kind`, or all counters if `None`) across all battlefield permanents matching `filter`.
    FilteredCounterTotal {
        filter: Box<ObjectFilter>,
        kind: Option<crate::effects::CounterKind>,
    },
    /// Number of active opponents who control fewer creatures than the resolving controller.
    OpponentsWithFewerCreaturesThanController,
    /// Number of active opponents who have more cards in hand than the resolving controller.
    OpponentsWithMoreCardsInHandThanController,
    /// Number of active opponents who were dealt combat damage this turn.
    OpponentsDealtCombatDamageThisTurn,
    /// Number of distinct players in `players` currently being attacked in combat (CR 508.1b / 508.5).
    PlayersBeingAttacked(super::AffectedPlayers),
    /// Number of active players who control more lands than the resolving controller.
    PlayersWithMoreLandsThanController,
    /// Number of distinct mana values among objects matching `filter` in `zone`.
    DistinctManaValuesMatching {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
    },
    /// Number of distinct card types among objects matching `filter` in `zone` (e.g. Keen-Eyed Curator, Loot).
    DistinctCardTypesMatching {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
    },
    /// Number of active opponents currently being attacked by controller's creatures.
    OpponentsAttackedThisCombat,
    /// Number of active opponents whose life total is strictly less than half their starting life total.
    OpponentsBelowHalfStartingLife,
    /// Players at or below half of their own starting life.
    PlayersAtMostHalfStartingLife,
    /// Number of active players who control at least two more lands than the resolving controller.
    PlayersWithAtLeastTwoMoreLandsThanController,
    /// Number of active opponents who control more creatures than the resolving controller.
    OpponentsWithMoreCreaturesThanController,
    /// Total counters of `kind` (`None` = all counter kinds) across all players in `players`
    /// (e.g. poison counters among opponents, rad counters among players, or any counters among players).
    PlayerCounterTotal {
        players: super::AffectedPlayers,
        kind: Option<crate::effects::CounterKind>,
    },
    /// Maximum number of cards in any active opponent's graveyard (0 if no opponents).
    OpponentMaxGraveyardSize,
    /// Total life lost by all active opponents during the previous turn (e.g. Feast on the Fallen).
    OpponentLostLifeLastTurn,
    /// Total cards drawn by all active opponents this turn (e.g. Heliod, the Radiant Dawn).
    OpponentsCardsDrawnThisTurn,
    /// Number of cards `ResolvingPlayer` has drawn this turn.
    PlayerCardsDrawnThisTurn(ResolvingPlayer),
    /// Total number of times `ResolvingPlayer` has cast a commander from the command zone this game.
    CommanderCastCount(ResolvingPlayer),
}

/// Subject tested by [`ValueExpr::ObjectMatches`] (evaluates to `1` if matched, `0` otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchObjectRef {
    AbilitySource,
    RevealedTop,
    DiscardedCard,
    MovedLibraryCard,
    DestructionTarget,
    DyingCreature,
    SacrificedCreature,
    TargetObject,
    TriggerSubject,
    AttachedHost,
    /// Any object affected/moved by the immediately preceding instruction in this resolution.
    LastAffected,
    /// Any object moved by the immediately preceding instruction that landed in a graveyard.
    LastMovedToGraveyard,
    /// Any object moved by the immediately preceding instruction that landed in exile.
    LastMovedToExile,
    /// Any object moved by the immediately preceding instruction that landed in hand.
    LastMovedToHand,
    /// Any object moved by the immediately preceding instruction that entered the battlefield.
    LastMovedToBattlefield,
    /// Current top card of `player`'s library.
    LibraryTop(ResolvingPlayer),
    /// Current top card of `player`'s graveyard.
    GraveyardTop(ResolvingPlayer),
}

/// Runtime event, stack, or resolution binding read by [`ValueExpr::EventValue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventValueKind {
    ChosenX,
    EnteredKickerX,
    EnteredKickerCount(usize),
    KickerCount(usize),
    PaidAlternative,
    Escaped,
    Bargained,
    CastDuringOwnMain,
    CastFromGraveyard,
    MatchedOccurrences,
    PaidCreatureTaps,
    PaidNamedCounters,
    LargestDiscard,
    DestroyedPermanents,
    ExiledMilledCreaturePower,
    MilledCardsManaValueSum,
    MilledCardsManaValueMax,
    DeclaredSubtypeAttackers,
    DeclaredAttackersAtController,
    TriggeringLifeChange,
    CombatDamageToPlayer,
    /// Amount of extra mana paid for a tax that triggered the current ability (`Tax Taker`).
    ManaPaidForTax,
    /// Number of creatures in the triggering `TriggerRelated::AttackGroup` (e.g. `Chatzuk, Mighty Guitarist`
    /// attacking band count).
    AttackGroupCount,
    DamageReceived,
    CreaturesDiedThisTurn,
    LastSacrificeSucceeded,
    LastActionSucceeded,
    LastActionCount,
    SelectedGraveyardExileCreatures,
    SourceAttackedThisTurn,
    TriggerSourceOnBattlefield,
    ManaSpentToCast,
    ColorsSpentToCast,
    ManaTypeSpentToCast(crate::mana::ManaType),
    ManaSpentFromTrait {
        source: ManaSourceTrait,
        triggering_spell: bool,
    },
    CastFromOutsideHand,
    CastFromExile,
    GiftPromised,
    Cleaved,
    EvidenceCollected,
    /// Final chosen or combined die roll result from the most recent `Instruction::RollDie`.
    LastDieRoll,
    /// Number of coin flips won during the most recent `Instruction::FlipCoins`.
    CoinFlipsWon,
    /// Number of coin flips lost during the most recent `Instruction::FlipCoins`.
    CoinFlipsLost,
    /// `1` if the most recent coin flip was won, else `0`.
    LastCoinFlipWon,
    /// Number chosen by `Instruction::PromptChoice` with `PromptDomain::Number`.
    ChosenNumber,
    /// 0-based option index chosen by `Instruction::PromptChoice` with `PromptDomain::Options`.
    ChosenOptionIndex,
    /// Vote count received by option `u8` in the most recent `PlayerMutation::Vote`.
    VoteCount(u8),
    /// Winning option index from the most recent `PlayerMutation::Vote`.
    WinningVoteOption,
    /// Count of nonland cards discarded during the most recent `Instruction::Connive`.
    LastNonlandDiscarded,
    /// Total mana spent to cast the spell that caused this triggered ability to trigger.
    TriggeringSpellManaSpent,

    /// `1` if an optional additional cost (kicker, bargain, buyback, entwine, etc.) was paid when casting this spell.
    AdditionalCostPaid,
    /// Total damage prevented during the current resolution (e.g. "if damage is prevented this way").
    DamagePreventedThisWay,
    /// Total damage that would have been dealt before a prevention effect applied (CR 615.12 "that many").
    DamageAttemptedThisWay,
    /// Total damage dealt during the current resolution (e.g. "equal to the damage dealt this way").
    DamageDealtThisResolution,
    /// Total excess damage dealt during the current resolution (e.g. "equal to the excess damage dealt this way").
    ExcessDamageDealtThisResolution,
    /// Number of distinct card types among objects moved/discarded/milled by the immediately preceding action (`last_action_lki`).
    DistinctCardTypesInLastMoved,
    /// Number of distinct card types among spells the resolving controller cast this turn.
    DistinctCardTypesCastThisTurn,
    /// Number of distinct card types among permanents the resolving controller sacrificed this turn.
    DistinctCardTypesSacrificedThisTurn,
    /// `1` if damage was dealt during this resolution (optionally combat-only, player-only, or opponent-only).
    DealtDamageThisWay {
        combat_only: bool,
        player_only: bool,
        opponent_only: bool,
    },
    /// `1` if `subject` shares a card type with a card currently exiled linked to the ability source.
    SharesCardTypeWithLinkedExile(MatchObjectRef),
    /// Total energy counters paid in the current resolution's most recent energy payment or activation cost.
    PaidEnergy,
    /// Count of counters added/removed, cards discarded, or objects affected in the triggering event (defaults to 1 per member).
    TriggerEventCount,
    /// Total mana spent to cast the triggering spell.
    TriggerSpellManaSpent,
}

/// How to aggregate a per-player [`TurnEventMetric`] across selected [`AffectedPlayers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEventAggregate {
    /// Sum of the metric across all matched players.
    Sum,
    /// Maximum metric value among matched players (`0` if none match).
    Max,
    /// Minimum metric value among matched players (`0` if none match).
    Min,
    /// Count of matched players whose metric value is `>= threshold`.
    CountAtLeast(u16),
}

/// Cast or entry provenance predicate evaluated by [`TurnEventMetric::ObjectEntryProvenance`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryProvenanceKind {
    /// Subject was cast as a spell.
    WasCast,
    /// Subject was cast as a spell and at least `1` mana was spent to cast it.
    WasCastWithMana,
    /// Subject entered from or was cast from the specified origin zone.
    EnteredOrCastFrom(SourceZoneKind),
    /// Subject devoured at least one creature as it entered (CR 702.82).
    DevouredCreature,
    /// Subject was cast as a spell with snow mana (`{S}`) of at least one of its own colors spent (e.g. Boreal Outrider).
    WasCastWithSnowManaOfOwnColor,
}

/// Compositional per-turn or cast/entry event-history metric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEventMetric {
    /// Total life lost by the player this turn.
    LifeLost,
    /// Total life gained by the player this turn.
    LifeGained,
    /// Number of cards drawn by the player this turn.
    CardsDrawn,
    /// Number of cards discarded by the player this turn.
    CardsDiscarded,
    /// Number of cards cycled by the player this turn.
    CardsCycled,
    /// `1` if the player has completed the named dungeon this game, else `0` (e.g. Acererak the Archlich).
    CompletedNamedDungeon(crate::characteristics::DungeonId),
    /// Total damage dealt to the player (or any recipient when `any_recipient` is true) this turn,
    /// optionally filtered by combat/noncombat and source.
    DamageDealtToPlayer {
        combat_only: bool,
        noncombat_only: bool,
        source_filter: Option<Box<ObjectFilter>>,
        any_recipient: bool,
    },
    /// Total damage dealt to `subject` this turn by sources matching `source_filter`.
    DamageDealtToObject {
        subject: ValueObjectRef,
        combat_only: bool,
        noncombat_only: bool,
        source_filter: Option<Box<ObjectFilter>>,
    },
    /// Total damage dealt this turn by sources matching `source_filter` controlled by `seat`.
    /// When `bound_source` is `Some(binding)`, restricts to the specific source `ObjectId`(s) bound there.
    DamageDealtBySource {
        source_filter: Option<Box<ObjectFilter>>,
        bound_source: Option<crate::toolbox::BindingId>,
    },
    /// Number of spells cast by the player this turn matching `filter` and optional origin zone.
    SpellsCast {
        filter: Option<Box<ObjectFilter>>,
        from_zone: Option<SourceZoneFilter>,
    },
    /// Number of cards put into the player's graveyard this turn matching `filter` and allowed origin zones.
    GraveyardArrivals {
        filter: Option<Box<ObjectFilter>>,
        from_zones: Vec<SourceZoneKind>,
    },
    /// Number of cards that left the player's graveyard this turn matching `filter`.
    GraveyardDepartures { filter: Option<Box<ObjectFilter>> },
    /// Number of counters of `kind` (`None` = any) placed by the player this turn on permanents matching `filter`.
    CountersPlaced {
        kind: Option<CounterKind>,
        filter: Option<Box<ObjectFilter>>,
    },
    /// Number of counters of `kind` (`None` = any) removed this turn from permanents controlled by the player matching `filter`.
    CountersRemoved {
        kind: Option<CounterKind>,
        filter: Option<Box<ObjectFilter>>,
    },
    /// Number of spells cast by the player this turn matching `filter` that were countered by a spell or ability an opponent controlled.
    SpellCounteredByOpponent { filter: Box<ObjectFilter> },
    /// Number of tokens created by the player this turn matching `filter`.
    TokensCreated { filter: Option<Box<ObjectFilter>> },
    /// Number of permanents sacrificed by the player this turn matching `filter`.
    PermanentsSacrificed { filter: Option<Box<ObjectFilter>> },
    /// Number of creatures with which the player attacked this turn matching `filter`.
    AttackedWith { filter: Option<Box<ObjectFilter>> },
    /// `1` if the player surveilled this turn, else `0`.
    Surveilled,
    /// `1` if the player played a land or cast a spell from exile this turn, else `0`.
    PlayedFromExile,
    /// `1` if `subject` satisfies `kind`, else `0`.
    ObjectEntryProvenance {
        subject: MatchObjectRef,
        kind: EntryProvenanceKind,
    },
    /// `1` if the player currently holds the monarch designation (CR 724), else `0`.
    IsMonarch,
    /// `1` if the player equals `other`, else `0`.
    SamePlayer { other: ResolvingPlayer },
    /// `1` if the player controls at least one battlefield permanent matching `filter`, else `0`.
    ControlsMatching { filter: Box<ObjectFilter> },
    /// Number of objects matching `filter` that attacked the player this turn.
    AttackedByFilter { filter: Box<ObjectFilter> },
    /// Number of creatures matching `filter` (or all creatures when `None`) that crewed `subject` this turn.
    ObjectCrewedBy {
        subject: MatchObjectRef,
        filter: Option<Box<ObjectFilter>>,
    },
    /// `1` if `subject` is currently in `zone`, else `0`.
    ObjectInZone {
        subject: MatchObjectRef,
        zone: SourceZoneKind,
    },
    /// `1` if `subject` is currently the top card of the queried player's library, else `0`.
    ObjectOnTopOfLibrary { subject: MatchObjectRef },
    /// `1` if stack spell/ability `subject` targets an object matching `filter` (or any player when `None`), else `0`.
    ObjectTargets {
        subject: MatchObjectRef,
        filter: Option<Box<ObjectFilter>>,
    },
    /// `1` if the most recent coin-flip batch has at least `min_count` flips and every flip matches `heads`, else `0`.
    LastCoinFlipsMatch { heads: bool, min_count: u8 },
    /// Number of permanents destroyed by spells or abilities the player controlled this turn.
    DestroyedByControllerThisTurn,
    /// `1` if the player has at least one active opponent not currently being attacked in combat, else `0`.
    HasAnotherUnattackedOpponent,
    /// Number of battlefield objects matching `filter` tied for the minimum value of `stat`.
    LeastStatTieCount {
        filter: Box<ObjectFilter>,
        stat: ObjectStatKind,
    },
    /// `1` if any two distinct objects affected by the immediately preceding action share `property`
    /// (excluding lands when `nonland_only`), else `0`.
    LastActionPairShares {
        property: crate::program::SharedObjectProperty,
        nonland_only: bool,
    },
    /// `1` if the player tapped a land for mana this turn, else `0` (e.g. Desolation).
    TappedLandForMana,
    /// `1` if the player voted for the same (`same_choice == true`) or a different
    /// (`same_choice == false`) choice as the resolving controller in the most recent vote.
    /// Whether the seat voted the same choice as (or a different choice from) `anchor` in the
    /// most recent vote.
    VotedRelativeToPlayer {
        anchor: ResolvingPlayer,
        same_choice: bool,
    },
    /// Number of times `step` has begun during the current turn (CR 500.8).
    StepCountThisTurn(crate::turn::Step),
    /// Number of distinct spells or abilities that caused one or more players to guess or to
    /// group cards or permanents into piles this turn (e.g. The Celestial Toymaker).
    SpellsOrAbilitiesCausedGuessOrPile,
    /// Number of Attractions visited by the player during the current turn (CR 701.49a).
    AttractionsVisited,
}

/// Compositional query over per-turn or cast/entry event history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnEventQuery {
    /// Event metric measured per player (or for an object subject).
    pub metric: TurnEventMetric,
    /// Player scope over which `metric` is evaluated.
    pub players: AffectedPlayers,
    /// Aggregation across the matched players.
    pub aggregate: TurnEventAggregate,
}

impl TurnEventQuery {
    /// Construct a new compositional turn-event query.
    #[must_use]
    pub const fn new(
        metric: TurnEventMetric,
        players: AffectedPlayers,
        aggregate: TurnEventAggregate,
    ) -> Self {
        Self {
            metric,
            players,
            aggregate,
        }
    }

    pub(crate) fn for_each_filter_mut(&mut self, f: &mut impl FnMut(&mut ObjectFilter)) {
        match &mut self.metric {
            TurnEventMetric::DamageDealtToPlayer {
                source_filter: Some(flt),
                ..
            }
            | TurnEventMetric::DamageDealtToObject {
                source_filter: Some(flt),
                ..
            }
            | TurnEventMetric::DamageDealtBySource {
                source_filter: Some(flt),
                ..
            }
            | TurnEventMetric::SpellsCast {
                filter: Some(flt), ..
            }
            | TurnEventMetric::GraveyardArrivals {
                filter: Some(flt), ..
            }
            | TurnEventMetric::GraveyardDepartures { filter: Some(flt) }
            | TurnEventMetric::CountersPlaced {
                filter: Some(flt), ..
            }
            | TurnEventMetric::CountersRemoved {
                filter: Some(flt), ..
            }
            | TurnEventMetric::SpellCounteredByOpponent { filter: flt }
            | TurnEventMetric::TokensCreated { filter: Some(flt) }
            | TurnEventMetric::PermanentsSacrificed { filter: Some(flt) }
            | TurnEventMetric::AttackedWith { filter: Some(flt) }
            | TurnEventMetric::ControlsMatching { filter: flt }
            | TurnEventMetric::AttackedByFilter { filter: flt }
            | TurnEventMetric::ObjectCrewedBy {
                filter: Some(flt), ..
            }
            | TurnEventMetric::ObjectTargets {
                filter: Some(flt), ..
            }
            | TurnEventMetric::LeastStatTieCount { filter: flt, .. } => f(flt),
            _ => {}
        }
    }

    pub(crate) fn filter_ref(&self) -> Option<&ObjectFilter> {
        match &self.metric {
            TurnEventMetric::DamageDealtToPlayer { source_filter, .. }
            | TurnEventMetric::DamageDealtToObject { source_filter, .. }
            | TurnEventMetric::DamageDealtBySource { source_filter, .. } => {
                source_filter.as_deref()
            }
            TurnEventMetric::SpellsCast { filter, .. }
            | TurnEventMetric::GraveyardArrivals { filter, .. }
            | TurnEventMetric::GraveyardDepartures { filter }
            | TurnEventMetric::CountersPlaced { filter, .. }
            | TurnEventMetric::CountersRemoved { filter, .. }
            | TurnEventMetric::TokensCreated { filter }
            | TurnEventMetric::PermanentsSacrificed { filter }
            | TurnEventMetric::AttackedWith { filter }
            | TurnEventMetric::ObjectCrewedBy { filter, .. }
            | TurnEventMetric::ObjectTargets { filter, .. } => filter.as_deref(),
            TurnEventMetric::ControlsMatching { filter }
            | TurnEventMetric::AttackedByFilter { filter }
            | TurnEventMetric::SpellCounteredByOpponent { filter }
            | TurnEventMetric::LeastStatTieCount { filter, .. } => Some(filter.as_ref()),
            _ => None,
        }
    }

    pub(crate) fn uses_target(&self) -> bool {
        let players_target = matches!(
            self.players,
            AffectedPlayers::One(
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetSpellController
                    | ResolvingPlayer::TargetOwner
            ) | AffectedPlayers::OpponentsOf(
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetSpellController
                    | ResolvingPlayer::TargetOwner
            ) | AffectedPlayers::EachPlayerExcept(
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetSpellController
                    | ResolvingPlayer::TargetOwner
            )
        );
        let metric_target = match &self.metric {
            TurnEventMetric::DamageDealtToObject { subject, .. } => {
                matches!(subject, ValueObjectRef::TargetObject)
            }
            TurnEventMetric::ObjectEntryProvenance { subject, .. }
            | TurnEventMetric::ObjectCrewedBy { subject, .. }
            | TurnEventMetric::ObjectInZone { subject, .. }
            | TurnEventMetric::ObjectOnTopOfLibrary { subject }
            | TurnEventMetric::ObjectTargets { subject, .. } => {
                matches!(subject, MatchObjectRef::TargetObject)
            }
            TurnEventMetric::SamePlayer { other } => matches!(
                other,
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetSpellController
                    | ResolvingPlayer::TargetOwner
            ),
            _ => false,
        };
        let filter_target = self.filter_ref().is_some_and(|f| f.has_target_player());
        players_target || metric_target || filter_target
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if let Some(flt) = self.filter_ref() {
            flt.validate_vocabulary(vocabulary)?;
        }
        Ok(())
    }
}

/// Composable numeric expression unifying effect amounts and resolution-condition operands.
/// Constant-parameter unary arithmetic operation evaluated by [`ValueExpr::UnaryMath`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryMathOp {
    /// Integer division of a sub-expression by a positive constant (rounding down or up).
    DivConst { divisor: NonZeroU16, round_up: bool },
    /// Raise `base` to the evaluated nonnegative integer exponent (`base ^ expr`), returning `0`
    /// for negative exponents and saturating exponents above `30` to avoid overflow (CR 107.1).
    PowBase { base: i32 },
}

impl UnaryMathOp {
    /// Evaluate this unary arithmetic operation on `value`.
    #[must_use]
    pub fn evaluate(self, value: RulesInteger) -> Option<RulesInteger> {
        match self {
            Self::DivConst { divisor, round_up } => {
                let d = usize::from(divisor.get());
                if d == 2 {
                    Some(if round_up {
                        value.nonnegative_half_rounded_up()
                    } else {
                        value.nonnegative_half_rounded_down()
                    })
                } else {
                    let n = value.to_usize()?;
                    let result = if round_up { n.div_ceil(d) } else { n / d };
                    Some(RulesInteger::from_usize(result))
                }
            }
            Self::PowBase { base } => {
                let Some(exp) = value.to_usize() else {
                    return Some(RulesInteger::from(0));
                };
                let clamped = u32::try_from(exp.min(30)).unwrap_or(30);
                Some(RulesInteger::from(i64::from(base).saturating_pow(clamped)))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueExpr {
    /// Exact signed integer literal.
    Literal(RulesInteger),
    /// Count objects matching `filter` in `zone`, optionally scoped to a resolving player's battlefield permanents.
    Count {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
        controller_scope: Option<ResolvingPlayer>,
    },
    /// Maximum count of objects matching `filter` in `zone` across all active opponents.
    OpponentMaxCount {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
    },
    /// Minimum count of objects matching `filter` in `zone` across all active opponents.
    OpponentMinCount {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
    },
    /// Maximum count of objects matching `filter` in `zone` across all active participants.
    AnyPlayerMaxCount {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
    },
    /// CR 700.8: number of creatures in controller's party (0..=4) for `[Cleric, Rogue, Warrior, Wizard]`.
    PartyCount(Box<[CreatureTypeId; 4]>),
    /// Number of distinct WUBRG colors among battlefield permanents matching `filter` (0..=5).
    DistinctColors { filter: Box<ObjectFilter> },
    /// Count of objects affected by the immediately preceding resolution action whose LKI matches `filter`.
    LastActionMatchingCount(Box<ObjectFilter>),
    /// Number of distinct mana values among cards in `player`'s graveyard.
    DistinctManaValuesInGraveyard(ResolvingPlayer),
    /// Source-permanent state or turn-history scalar.
    SourceState(SourceStateExpr),
    /// Count other battlefield creatures controlled by the resolving player sharing a subtype with the trigger source.
    CountOtherSharingSourceSubtype,
    /// Count creatures currently attacking the resolving controller directly (not a planeswalker).
    CountAttackingController,
    /// Aggregate a statistic across battlefield objects matching `filter`.
    Aggregate {
        filter: Box<ObjectFilter>,
        stat: ObjectStatKind,
        op: StatAggregate,
    },
    /// CR 123.5c: Sum of power (`toughness == false`) or toughness (`toughness == true`) across
    /// all power/toughness stickers on battlefield permanents matching `filter`.
    StickerStatTotal {
        filter: Box<ObjectFilter>,
        toughness: bool,
    },
    /// Aggregate a statistic across objects matching `filter` in any [`ValueZone`] (including LKI-aware resolution zones).
    ZoneAggregate {
        zone: ValueZone,
        filter: Box<ObjectFilter>,
        stat: ObjectStatKind,
        op: StatAggregate,
    },
    /// Read a stat from a specific resolving or bound object.
    ObjectStat {
        subject: ValueObjectRef,
        stat: ObjectStatKind,
    },
    /// Count counters of `kind` (`None` = all counters) on `subject`.
    CounterCount {
        subject: CounterSubjectRef,
        kind: Option<CounterKind>,
    },
    /// Count permanents attached to the source or related player.
    AttachedCount(AttachedCountKind),
    /// Read a player-level statistic.
    PlayerStat(PlayerStatExpr),
    /// Evaluates to `1` if `subject` matches `filter`, else `0`.
    ObjectMatches {
        subject: MatchObjectRef,
        filter: Box<ObjectFilter>,
    },
    /// Read a stack, trigger, or cursor runtime binding.
    EventValue(EventValueKind),
    /// Multiply a sub-expression by an integer factor.
    Scale {
        expr: Box<ValueExpr>,
        factor: RulesInteger,
    },
    /// Constant-parameter unary arithmetic operation on a sub-expression.
    UnaryMath {
        expr: Box<ValueExpr>,
        op: UnaryMathOp,
    },
    /// Sum of two sub-expressions.
    Add(Box<ValueExpr>, Box<ValueExpr>),
    /// Exact integer product of two value expressions (`a * b`).
    Mul(Box<ValueExpr>, Box<ValueExpr>),
    /// Difference of two sub-expressions (`left - right`).
    Sub(Box<ValueExpr>, Box<ValueExpr>),
    /// CR 305.6: number of distinct basic land types among lands `ResolvingPlayer` controls (0..=5).
    DomainCount(ResolvingPlayer),
    /// Number of opponents of the resolving player.
    OpponentsCount,
    /// CR 700.5: controller's devotion to the specified color mask.
    Devotion(ColorMask),
    /// CR 700.5: controller's devotion to the color chosen during this resolution (or on source entry).
    DevotionToChosenColor,
    /// CR 903.3: maximum value of `stat` among all physical commander cards owned by `player` across all zones (0 if none).
    CommanderStat {
        player: ResolvingPlayer,
        stat: ObjectStatKind,
    },
    /// Conditional numeric selection (`if left <cmp> right { then_value } else { else_value }`).
    Conditional {
        left: Box<ValueExpr>,
        comparison: Comparison,
        right: Box<ValueExpr>,
        then_value: Box<ValueExpr>,
        else_value: Box<ValueExpr>,
    },
    /// Read an integer bound in `ExecEnv` (defaults to 0 when unset).
    BoundInt(crate::toolbox::BindingId),
    /// Count objects/snapshots/players/piles bound in `ExecEnv`, optionally filtered.
    BoundCount {
        binding: crate::toolbox::BindingId,
        filter: Option<Box<ObjectFilter>>,
    },
    /// Aggregate power, toughness, or mana value across objects or LKI snapshots bound in `ExecEnv`.
    BoundStat {
        binding: crate::toolbox::BindingId,
        stat: ObjectStatKind,
        op: StatAggregate,
    },
    /// Count objects returned by any composable `ObjectQuery`.
    QueryCount(Box<crate::toolbox::ObjectQuery>),
    /// Aggregate an orthogonal property across objects returned by any composable `ObjectQuery`.
    QueryAggregate {
        query: Box<crate::toolbox::ObjectQuery>,
        op: QueryAggregateOp,
    },
    /// Read a numeric generic state track from `StateTrackStore` (summed across matched keys).
    StateTrackInt(Box<crate::toolbox::StateTrackKeySpec>),
    /// Count recorded interactive choices in `EffectWindow::choice_history`.
    ChoiceHistoryCount {
        category: Option<crate::toolbox::ChoiceCategory>,
        chooser: Option<Box<crate::toolbox::PlayerSelector>>,
        this_turn_only: bool,
    },
    /// Exact post-replacement counter total placed by the preceding counter-add op, optionally
    /// filtered by counter `kind` and recipient `filter`.
    LastCountersPlaced {
        kind: Option<crate::effects::CounterKind>,
        filter: Option<Box<ObjectFilter>>,
    },
    /// Compositional query over per-turn or cast/entry event history.
    TurnEvent(Box<TurnEventQuery>),
}

impl ValueExpr {
    pub fn materialize_instance_tags(&mut self, instance_id: u64) {
        match self {
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.materialize_instance_tags(instance_id);
            }
            Self::Add(a, b) | Self::Mul(a, b) | Self::Sub(a, b) => {
                a.materialize_instance_tags(instance_id);
                b.materialize_instance_tags(instance_id);
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.materialize_instance_tags(instance_id);
                right.materialize_instance_tags(instance_id);
                then_value.materialize_instance_tags(instance_id);
                else_value.materialize_instance_tags(instance_id);
            }
            Self::QueryCount(q) | Self::QueryAggregate { query: q, .. } => {
                q.materialize_instance_tags(instance_id);
            }
            Self::StateTrackInt(key) => key.materialize_instance_tags(instance_id),
            Self::ChoiceHistoryCount {
                chooser: Some(p), ..
            } => {
                p.materialize_instance_tags(instance_id);
            }
            _ => {}
        }
    }

    /// Exact integer literal.
    #[must_use]
    pub fn literal(value: impl Into<RulesInteger>) -> Self {
        Self::Literal(value.into())
    }

    /// Announced X of the resolving spell or activation.
    #[must_use]
    pub const fn chosen_x() -> Self {
        Self::EventValue(EventValueKind::ChosenX)
    }

    /// Count battlefield permanents matching `filter`.
    #[must_use]
    pub fn count_battlefield(filter: ObjectFilter) -> Self {
        Self::Count {
            zone: ValueZone::Battlefield,
            filter: Box::new(filter),
            controller_scope: None,
        }
    }

    /// Count battlefield permanents controlled by `player` matching `filter`.
    #[must_use]
    pub fn count_player_battlefield(player: ResolvingPlayer, filter: ObjectFilter) -> Self {
        Self::Count {
            zone: ValueZone::Battlefield,
            filter: Box::new(filter),
            controller_scope: Some(player),
        }
    }

    /// Count cards in `player`'s graveyard matching `filter`.
    #[must_use]
    pub fn count_graveyard(player: ResolvingPlayer, filter: ObjectFilter) -> Self {
        Self::Count {
            zone: ValueZone::Graveyard(player),
            filter: Box::new(filter),
            controller_scope: None,
        }
    }

    /// Count cards in `player`'s hand.
    #[must_use]
    pub fn count_hand(player: ResolvingPlayer) -> Self {
        Self::Count {
            zone: ValueZone::Hand(player),
            filter: Box::new(ObjectFilter::any()),
            controller_scope: None,
        }
    }

    /// Aggregate a stat over battlefield objects matching `filter`.
    #[must_use]
    pub fn aggregate(filter: ObjectFilter, stat: ObjectStatKind, op: StatAggregate) -> Self {
        Self::Aggregate {
            filter: Box::new(filter),
            stat,
            op,
        }
    }

    /// Aggregate a stat over objects matching `filter` in `zone`.
    #[must_use]
    pub fn zone_aggregate(
        zone: ValueZone,
        filter: ObjectFilter,
        stat: ObjectStatKind,
        op: StatAggregate,
    ) -> Self {
        Self::ZoneAggregate {
            zone,
            filter: Box::new(filter),
            stat,
            op,
        }
    }

    /// Read a stat from a bound or resolving object.
    #[must_use]
    pub const fn object_stat(subject: ValueObjectRef, stat: ObjectStatKind) -> Self {
        Self::ObjectStat { subject, stat }
    }

    /// Count counters on `subject`.
    #[must_use]
    pub const fn counters(subject: CounterSubjectRef, kind: Option<CounterKind>) -> Self {
        Self::CounterCount { subject, kind }
    }

    /// Test whether `subject` matches `filter` (`1` or `0`).
    #[must_use]
    pub fn object_matches(subject: MatchObjectRef, filter: ObjectFilter) -> Self {
        Self::ObjectMatches {
            subject,
            filter: Box::new(filter),
        }
    }

    /// Read a runtime event or stack binding.
    #[must_use]
    pub const fn event(kind: EventValueKind) -> Self {
        Self::EventValue(kind)
    }

    /// Multiply this expression by `factor`.
    #[must_use]
    pub fn scaled(self, factor: impl Into<RulesInteger>) -> Self {
        Self::Scale {
            expr: Box::new(self),
            factor: factor.into(),
        }
    }

    /// Divide this expression by `divisor`, rounding down or up.
    #[must_use]
    pub fn div_const(self, divisor: NonZeroU16, round_up: bool) -> Self {
        Self::UnaryMath {
            expr: Box::new(self),
            op: UnaryMathOp::DivConst { divisor, round_up },
        }
    }

    /// Divide this expression by `divisor`, rounding down.
    #[must_use]
    pub fn div_down(self, divisor: NonZeroU16) -> Self {
        self.div_const(divisor, false)
    }

    /// Raise `base` to the power of this expression (`base ^ self`).
    #[must_use]
    pub fn pow_base(base: i32, exp: Self) -> Self {
        Self::UnaryMath {
            expr: Box::new(exp),
            op: UnaryMathOp::PowBase { base },
        }
    }

    /// Divide this expression by 2, rounding down.
    #[must_use]
    pub fn half_down(self) -> Self {
        const TWO: NonZeroU16 = match NonZeroU16::new(2) {
            Some(v) => v,
            None => unreachable!(),
        };
        self.div_down(TWO)
    }

    /// Conditional numeric branch (`if left <cmp> right { then_value } else { else_value }`).
    #[must_use]
    pub fn conditional(
        left: Self,
        comparison: Comparison,
        right: Self,
        then_value: Self,
        else_value: Self,
    ) -> Self {
        Self::Conditional {
            left: Box::new(left),
            comparison,
            right: Box::new(right),
            then_value: Box::new(then_value),
            else_value: Box::new(else_value),
        }
    }

    /// Convenience: count permanents controlled by the resolving player that have `kind`.
    #[must_use]
    pub fn controlled_type(kind: super::CardType) -> Self {
        Self::count_battlefield(
            ObjectFilter::any_types(CardTypeMask::from_card_type(kind)).controlled(),
        )
    }

    /// Convenience: count permanents controlled by the resolving player that have creature subtype `kind`.
    #[must_use]
    pub fn controlled_subtype(kind: CreatureTypeId) -> Self {
        Self::count_battlefield(ObjectFilter::any().controlled().with_subtype(kind))
    }

    /// Return the exact literal value if this expression is a literal.
    #[must_use]
    pub const fn as_literal(&self) -> Option<&RulesInteger> {
        match self {
            Self::Literal(value) => Some(value),
            _ => None,
        }
    }

    /// True if this expression is `ChosenX`.
    #[must_use]
    pub const fn is_chosen_x(&self) -> bool {
        matches!(self, Self::EventValue(EventValueKind::ChosenX))
    }

    /// Return a copy of this expression with any `EventValue(ChosenX)` replaced by `Literal(chosen_x)`.
    #[must_use]
    pub fn substitute_chosen_x(&self, chosen_x: &RulesInteger) -> Self {
        match self {
            Self::EventValue(EventValueKind::ChosenX) => Self::Literal(chosen_x.clone()),
            Self::Scale { expr, factor } => Self::Scale {
                expr: Box::new(expr.substitute_chosen_x(chosen_x)),
                factor: factor.clone(),
            },
            Self::UnaryMath { expr, op } => Self::UnaryMath {
                expr: Box::new(expr.substitute_chosen_x(chosen_x)),
                op: *op,
            },
            Self::Add(a, b) => Self::Add(
                Box::new(a.substitute_chosen_x(chosen_x)),
                Box::new(b.substitute_chosen_x(chosen_x)),
            ),
            Self::Mul(a, b) => Self::Mul(
                Box::new(a.substitute_chosen_x(chosen_x)),
                Box::new(b.substitute_chosen_x(chosen_x)),
            ),
            Self::Sub(a, b) => Self::Sub(
                Box::new(a.substitute_chosen_x(chosen_x)),
                Box::new(b.substitute_chosen_x(chosen_x)),
            ),
            Self::Conditional {
                left,
                comparison,
                right,
                then_value,
                else_value,
            } => Self::Conditional {
                left: Box::new(left.substitute_chosen_x(chosen_x)),
                comparison: *comparison,
                right: Box::new(right.substitute_chosen_x(chosen_x)),
                then_value: Box::new(then_value.substitute_chosen_x(chosen_x)),
                else_value: Box::new(else_value.substitute_chosen_x(chosen_x)),
            },
            other => other.clone(),
        }
    }

    /// True if this expression can be evaluated during battlefield entry using world state plus the spell's chosen X.
    #[must_use]
    pub fn is_entry_world_evaluable(&self) -> bool {
        self.substitute_chosen_x(&RulesInteger::from(0))
            .is_world_evaluable()
    }

    /// Validate that this expression is entry-world-evaluable and references only known creature types.
    pub(crate) fn validate_entry_world_condition(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.substitute_chosen_x(&RulesInteger::from(0))
            .validate_world_condition(vocabulary)
    }

    /// True if this expression reads `AbilitySource` counters of some kind.
    #[must_use]
    pub const fn ability_source_counter_kind(&self) -> Option<CounterKind> {
        match self {
            Self::CounterCount {
                subject: CounterSubjectRef::AbilitySource,
                kind: Some(kind),
            } => Some(*kind),
            _ => None,
        }
    }

    /// True if this expression requires a live or last-known `AbilitySource` binding.
    #[must_use]
    pub fn references_ability_source(&self) -> bool {
        match self {
            Self::ObjectStat {
                subject: ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost,
                ..
            }
            | Self::CounterCount {
                subject:
                    CounterSubjectRef::AbilitySource
                    | CounterSubjectRef::GrantingSource
                    | CounterSubjectRef::AttachedHost,
                ..
            }
            | Self::ObjectMatches {
                subject: MatchObjectRef::AbilitySource | MatchObjectRef::AttachedHost,
                ..
            }
            | Self::SourceState(_) => true,
            Self::Count { filter, .. }
            | Self::OpponentMaxCount { filter, .. }
            | Self::OpponentMinCount { filter, .. }
            | Self::AnyPlayerMaxCount { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter)
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::ZoneAggregate { filter, .. } => filter.excludes_ability_source(),
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.references_ability_source()
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.references_ability_source() || b.references_ability_source()
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.references_ability_source()
                    || right.references_ability_source()
                    || then_value.references_ability_source()
                    || else_value.references_ability_source()
            }
            _ => false,
        }
    }

    /// True if this expression can be evaluated purely against a world snapshot without resolution/stack state.
    #[must_use]
    pub fn is_world_evaluable(&self) -> bool {
        let world_player = |p: ResolvingPlayer| {
            matches!(
                p,
                ResolvingPlayer::Controller
                    | ResolvingPlayer::ActivePlayer
                    | ResolvingPlayer::EnchantedPlayer
                    | ResolvingPlayer::AttachedHostController
                    | ResolvingPlayer::SourceChosenPlayer
                    | ResolvingPlayer::DefendingPlayer
                    | ResolvingPlayer::SourceOwner
                    | ResolvingPlayer::ChallengeDeck
                    | ResolvingPlayer::PersonOutsideTheGame
            )
        };
        let world_filter =
            |f: &ObjectFilter| f.chosen_type_slot().is_none() && !f.has_related_player();
        match self {
            Self::Literal(_)
            | Self::OpponentsCount
            | Self::Devotion(_)
            | Self::PartyCount(_)
            | Self::CountOtherSharingSourceSubtype
            | Self::CountAttackingController => true,
            Self::DomainCount(p) | Self::CommanderStat { player: p, .. } => world_player(*p),
            Self::DevotionToChosenColor => false,
            Self::StateTrackInt(spec) => {
                matches!(
                    &spec.scope,
                    crate::toolbox::StateTrackScope::Object(q)
                        if matches!(q.as_ref(), crate::toolbox::ObjectQuery::Source)
                ) || matches!(
                    &spec.scope,
                    crate::toolbox::StateTrackScope::Player(p)
                        if matches!(
                            p.as_ref(),
                            crate::toolbox::PlayerSelector::Resolving(ResolvingPlayer::Controller)
                        )
                )
            }
            Self::ChoiceHistoryCount {
                category: Some(crate::toolbox::ChoiceCategory::Modal),
                chooser,
                this_turn_only: true,
            } => chooser.as_deref().is_none_or(|p| !p.uses_target()),
            Self::BoundInt(_)
            | Self::BoundCount { .. }
            | Self::BoundStat { .. }
            | Self::ChoiceHistoryCount { .. }
            | Self::LastCountersPlaced { .. } => false,
            Self::QueryCount(q) => q.is_world_evaluable(),
            Self::QueryAggregate { query: q, op } => {
                !matches!(
                    op,
                    QueryAggregateOp::StickerMetadata(StickerMetadataQuery::NameStickerCount {
                        starts_with_letter_binding: Some(_),
                        ..
                    })
                ) && q.is_world_evaluable()
            }
            Self::TurnEvent(q) => {
                let players_ok = match q.players {
                    AffectedPlayers::One(p)
                    | AffectedPlayers::OpponentsOf(p)
                    | AffectedPlayers::EachPlayerExcept(p) => world_player(p),
                    AffectedPlayers::BoundSlot(_) => false,
                    _ => true,
                };
                let filter_ok = q.filter_ref().is_none_or(world_filter);
                let subject_ok = match &q.metric {
                    TurnEventMetric::DamageDealtToObject { subject, .. } => matches!(
                        subject,
                        ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost
                    ),
                    TurnEventMetric::ObjectEntryProvenance { subject, .. }
                    | TurnEventMetric::ObjectCrewedBy { subject, .. }
                    | TurnEventMetric::ObjectInZone { subject, .. }
                    | TurnEventMetric::ObjectOnTopOfLibrary { subject } => matches!(
                        subject,
                        MatchObjectRef::AbilitySource | MatchObjectRef::AttachedHost
                    ),
                    TurnEventMetric::ObjectTargets { .. }
                    | TurnEventMetric::LastActionPairShares { .. }
                    | TurnEventMetric::VotedRelativeToPlayer { .. } => false,
                    TurnEventMetric::SamePlayer { other } => world_player(*other),
                    _ => true,
                };
                players_ok && filter_ok && subject_ok
            }
            Self::SourceState(kind) => !matches!(kind, SourceStateExpr::Goaded),
            Self::Count {
                zone,
                filter,
                controller_scope,
            } => {
                let zone_ok = match *zone {
                    ValueZone::Battlefield
                    | ValueZone::AllGraveyards
                    | ValueZone::OpponentsGraveyards
                    | ValueZone::AllHands
                    | ValueZone::OpponentsHands
                    | ValueZone::Exile(None)
                    | ValueZone::Stack
                    | ValueZone::Command(None)
                    | ValueZone::LinkedExile => true,
                    ValueZone::Graveyard(p)
                    | ValueZone::Hand(p)
                    | ValueZone::Library(p)
                    | ValueZone::Exile(Some(p))
                    | ValueZone::Command(Some(p)) => world_player(p),
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        false
                    }
                };
                zone_ok && controller_scope.is_none_or(world_player) && world_filter(filter)
            }
            Self::OpponentMaxCount { zone, filter }
            | Self::OpponentMinCount { zone, filter }
            | Self::AnyPlayerMaxCount { zone, filter } => {
                matches!(
                    zone,
                    ValueZone::Battlefield
                        | ValueZone::Graveyard(_)
                        | ValueZone::Hand(_)
                        | ValueZone::Library(_)
                        | ValueZone::Exile(_)
                        | ValueZone::Stack
                        | ValueZone::Command(_)
                ) && world_filter(filter)
            }
            Self::LastActionMatchingCount(_) => false,
            Self::DistinctColors { filter }
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. } => world_filter(filter),
            Self::ZoneAggregate { zone, filter, .. } => {
                let zone_ok = match *zone {
                    ValueZone::Battlefield
                    | ValueZone::AllGraveyards
                    | ValueZone::OpponentsGraveyards
                    | ValueZone::AllHands
                    | ValueZone::OpponentsHands
                    | ValueZone::Exile(None)
                    | ValueZone::Stack
                    | ValueZone::Command(None)
                    | ValueZone::LinkedExile => true,
                    ValueZone::Graveyard(p)
                    | ValueZone::Hand(p)
                    | ValueZone::Library(p)
                    | ValueZone::Exile(Some(p))
                    | ValueZone::Command(Some(p)) => world_player(p),
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        false
                    }
                };
                zone_ok && world_filter(filter)
            }
            Self::DistinctManaValuesInGraveyard(p) => world_player(*p),
            Self::ObjectStat { subject, stat } => {
                if matches!(stat, ObjectStatKind::ChosenLetterCountInName(Some(_))) {
                    return false;
                }
                matches!(
                    subject,
                    ValueObjectRef::AbilitySource
                        | ValueObjectRef::TriggerSource
                        | ValueObjectRef::AttachedHost
                ) || (matches!(subject, ValueObjectRef::TriggerSubject)
                    && matches!(
                        stat,
                        ObjectStatKind::SharedCardTypesWithSourceExiled
                            | ObjectStatKind::SharedColorsWithSourceChosen
                    ))
            }
            Self::CounterCount { subject, .. } => match subject {
                CounterSubjectRef::AbilitySource
                | CounterSubjectRef::GrantingSource
                | CounterSubjectRef::TriggerSource
                | CounterSubjectRef::AttachedHost
                | CounterSubjectRef::ControllerExperience
                | CounterSubjectRef::ControllerEnergy
                | CounterSubjectRef::ControllerPoison => true,
                CounterSubjectRef::PlayerCounter(p, _) => world_player(*p),
                _ => false,
            },
            Self::AttachedCount(kind) => match kind {
                AttachedCountKind::EquipmentOnSource
                | AttachedCountKind::AurasAndEquipmentOnSource => true,
                AttachedCountKind::MatchingOnHost { host, filter, .. } => {
                    matches!(
                        host,
                        ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost
                    ) && world_filter(filter)
                }
                AttachedCountKind::CursesOnRelatedPlayer => false,
            },
            Self::PlayerStat(stat) => match stat {
                PlayerStatExpr::CardsShortOfHandSize(_)
                | PlayerStatExpr::LastCoinFlipOutcome(_)
                | PlayerStatExpr::DiscardedSharedCardTypeWithController(_)
                | PlayerStatExpr::AttackedBySourceLastCombat(_) => false,
                PlayerStatExpr::PlayerIsActivePlayer(p)
                | PlayerStatExpr::PlayerLife(p)
                | PlayerStatExpr::CrimesCommittedThisTurn(p)
                | PlayerStatExpr::LandsCanProduceColor { player: p, .. }
                | PlayerStatExpr::StartingLife(p)
                | PlayerStatExpr::TrackedStat(p, _)
                | PlayerStatExpr::PlayerHandSize(p)
                | PlayerStatExpr::PlayerLibrarySize(p)
                | PlayerStatExpr::PlayerGraveyardSize(p)
                | PlayerStatExpr::LandsEnteredThisTurn(p)
                | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(p)
                | PlayerStatExpr::PlayerLifeLostLastTurn(p)
                | PlayerStatExpr::CardsDrawnLastTurn(p)
                | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(p)
                | PlayerStatExpr::PlaneswalkedToSourceThisTurn(p)
                | PlayerStatExpr::ControlledDistinctCreaturePowers(p)
                | PlayerStatExpr::PlayerCardsDrawnThisTurn(p)
                | PlayerStatExpr::CommanderCastCount(p)
                | PlayerStatExpr::OpponentsDealtDamageThisTurn(p)
                | PlayerStatExpr::PlayersMatchingAnchorComparison { anchor: p, .. } => {
                    world_player(*p)
                }
                PlayerStatExpr::ControlledDistinctNames { player, filter }
                | PlayerStatExpr::FilteredEnteredThisTurn { player, filter } => {
                    world_player(*player) && world_filter(filter.as_ref())
                }
                PlayerStatExpr::OpponentsWithMoreLandsThanController
                | PlayerStatExpr::OpponentsDrewAtLeastThisTurn(_)
                | PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(_)
                | PlayerStatExpr::OpponentsWithFewerCreaturesThanController
                | PlayerStatExpr::OpponentsWithMoreCardsInHandThanController
                | PlayerStatExpr::OpponentsDealtCombatDamageThisTurn
                | PlayerStatExpr::PlayersWithMoreLandsThanController
                | PlayerStatExpr::OpponentsAttackedThisCombat
                | PlayerStatExpr::PlayersAtMostHalfStartingLife
                | PlayerStatExpr::OpponentsBelowHalfStartingLife
                | PlayerStatExpr::PlayersWithAtLeastTwoMoreLandsThanController
                | PlayerStatExpr::OpponentsWithMoreCreaturesThanController
                | PlayerStatExpr::OpponentMaxGraveyardSize
                | PlayerStatExpr::OpponentLostLifeLastTurn
                | PlayerStatExpr::OpponentsCardsDrawnThisTurn
                | PlayerStatExpr::ActivePlayerCount => true,
                PlayerStatExpr::MaxSimultaneousDistinctStackSourcesThisTurn => false,
                PlayerStatExpr::EmblemCount(p)
                | PlayerStatExpr::HasMaxHandSizeOtherThan { player: p, .. }
                | PlayerStatExpr::ControlsAllAlphabetLetters(p) => world_player(*p),
                PlayerStatExpr::PlayersBeingAttacked(players)
                | PlayerStatExpr::PlayerSpeed(players)
                | PlayerStatExpr::GraveyardDistinctCardTypes(players)
                | PlayerStatExpr::TurnsTakenThisGame(players)
                | PlayerStatExpr::PlayerCounterTotal { players, .. } => match players {
                    super::AffectedPlayers::EachPlayer
                    | super::AffectedPlayers::EachOpponent
                    | super::AffectedPlayers::EachOtherPlayer
                    | super::AffectedPlayers::YourTeam
                    | super::AffectedPlayers::StonedPlayers => true,
                    super::AffectedPlayers::One(p)
                    | super::AffectedPlayers::OpponentsOf(p)
                    | super::AffectedPlayers::EachPlayerExcept(p) => world_player(*p),
                    super::AffectedPlayers::BoundSlot(_) => false,
                },
                PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => match zone {
                    ValueZone::Battlefield
                    | ValueZone::AllGraveyards
                    | ValueZone::OpponentsGraveyards
                    | ValueZone::AllHands
                    | ValueZone::OpponentsHands
                    | ValueZone::Exile(None)
                    | ValueZone::Stack
                    | ValueZone::Command(None)
                    | ValueZone::LinkedExile => true,
                    ValueZone::Graveyard(p)
                    | ValueZone::Hand(p)
                    | ValueZone::Library(p)
                    | ValueZone::Exile(Some(p))
                    | ValueZone::Command(Some(p)) => world_player(*p),
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        false
                    }
                },
                PlayerStatExpr::FilteredCounterTotal { filter, .. } => {
                    world_filter(filter.as_ref())
                }
                PlayerStatExpr::DistinctManaValuesMatching { zone, filter }
                | PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                    let zone_ok = match zone {
                        ValueZone::Battlefield
                        | ValueZone::AllGraveyards
                        | ValueZone::OpponentsGraveyards
                        | ValueZone::AllHands
                        | ValueZone::OpponentsHands
                        | ValueZone::Exile(None)
                        | ValueZone::Stack
                        | ValueZone::Command(None)
                        | ValueZone::LinkedExile => true,
                        ValueZone::Graveyard(p)
                        | ValueZone::Hand(p)
                        | ValueZone::Library(p)
                        | ValueZone::Exile(Some(p))
                        | ValueZone::Command(Some(p)) => world_player(*p),
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            false
                        }
                    };
                    zone_ok && world_filter(filter.as_ref())
                }
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SacrificedMatchingThisTurn { players, filter }
                | PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                    let players_ok = match players {
                        super::AffectedPlayers::One(p) => world_player(*p),
                        _ => true,
                    };
                    players_ok && world_filter(filter.as_ref())
                }
                PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter, controller, ..
                } => controller.is_none_or(world_player) && world_filter(filter.as_ref()),
                PlayerStatExpr::ControlsGreatestStat { player, filter, .. } => {
                    world_player(*player) && world_filter(filter.as_ref())
                }
                PlayerStatExpr::PlayerHasMostLife { player, .. } => world_player(*player),
                PlayerStatExpr::PlayerControlsMost {
                    player,
                    zone,
                    filter,
                    ..
                } => {
                    let zone_ok = match *zone {
                        ValueZone::Battlefield
                        | ValueZone::AllGraveyards
                        | ValueZone::OpponentsGraveyards
                        | ValueZone::AllHands
                        | ValueZone::OpponentsHands
                        | ValueZone::Exile(None)
                        | ValueZone::Stack
                        | ValueZone::Command(None)
                        | ValueZone::LinkedExile => true,
                        ValueZone::Graveyard(p)
                        | ValueZone::Hand(p)
                        | ValueZone::Library(p)
                        | ValueZone::Exile(Some(p))
                        | ValueZone::Command(Some(p)) => world_player(p),
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            false
                        }
                    };
                    zone_ok && world_player(*player) && world_filter(filter.as_ref())
                }
                PlayerStatExpr::IsInStep { player, .. }
                | PlayerStatExpr::IsInPhase { player, .. } => player.is_none_or(world_player),
                PlayerStatExpr::IsStartingPlayer(player)
                | PlayerStatExpr::DraftNotedMaxNumber { player, .. }
                | PlayerStatExpr::DraftRemovedCardCount { player, .. }
                | PlayerStatExpr::DraftGuessedCorrectly { player, .. }
                | PlayerStatExpr::DraftRemovedWithKeyword { player, .. }
                | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(player)
                | PlayerStatExpr::StartingLibraryOverMinimum { player, .. }
                | PlayerStatExpr::HasLostGameThisMatch(player)
                | PlayerStatExpr::IsWayBehind(player)
                | PlayerStatExpr::CardsRevealedThisTurn(player)
                | PlayerStatExpr::TappedPermanentThisTurn { player, .. }
                | PlayerStatExpr::TabletopPlayerCount { player, .. }
                | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player, .. } => {
                    world_player(*player)
                }
                PlayerStatExpr::TabletopPlayerFlag { player, .. } => {
                    player.is_none_or(world_player)
                }
                PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                    world_player(*player) && other.is_none_or(world_player)
                }
                PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                    world_player(*viewer) && world_player(*target)
                }
                PlayerStatExpr::PhysicalFlipTurnedOver
                | PlayerStatExpr::SinglePlayerWonMostGamesToday
                | PlayerStatExpr::CurrentSeasonIs(_)
                | PlayerStatExpr::CurrentHourTwelveHour
                | PlayerStatExpr::DarkOutdoors
                | PlayerStatExpr::FoldsOnNamedPermanent(_)
                | PlayerStatExpr::DeckChoiceSlotCount(_)
                | PlayerStatExpr::DieRollResultNotStoredOnSource
                | PlayerStatExpr::NotedLetterNotAlreadyNoted(_)
                | PlayerStatExpr::SharesManaValueWithUncrossedDigit
                | PlayerStatExpr::AllChosenDigitsCrossedOut { .. }
                | PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList
                | PlayerStatExpr::ObjectVisibleToOpponents
                | PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _)
                | PlayerStatExpr::CountWatermarkAmongControlled { .. } => true,
                PlayerStatExpr::BoundObjectsOverlap(_, _) => false,
                PlayerStatExpr::ObjectPrintingPredicate { subject, .. } => matches!(
                    subject,
                    ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost
                ),
                PlayerStatExpr::IsAfraidOf {
                    player,
                    source_player,
                } => world_player(*player) && world_player(*source_player),
                PlayerStatExpr::DamageDealtThisTurn { subject, .. }
                | PlayerStatExpr::DamageReceivedThisTurn { subject, .. } => matches!(
                    subject,
                    ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost
                ),
                _ => true,
            },
            Self::ObjectMatches { subject, filter } => {
                let subj_ok = match subject {
                    MatchObjectRef::AbilitySource | MatchObjectRef::AttachedHost => true,
                    MatchObjectRef::LibraryTop(p) | MatchObjectRef::GraveyardTop(p) => {
                        world_player(*p)
                    }
                    _ => false,
                };
                subj_ok && world_filter(filter)
            }
            Self::EventValue(kind) => matches!(
                kind,
                EventValueKind::CreaturesDiedThisTurn
                    | EventValueKind::EnteredKickerX
                    | EventValueKind::SourceAttackedThisTurn
                    | EventValueKind::ManaSpentToCast
                    | EventValueKind::ColorsSpentToCast
                    | EventValueKind::ManaTypeSpentToCast(_)
                    | EventValueKind::ManaSpentFromTrait {
                        triggering_spell: false,
                        ..
                    }
                    | EventValueKind::CastFromOutsideHand
                    | EventValueKind::CastFromExile
                    | EventValueKind::CastFromGraveyard
                    | EventValueKind::CastDuringOwnMain
                    | EventValueKind::Bargained
                    | EventValueKind::GiftPromised
                    | EventValueKind::Cleaved
                    | EventValueKind::EvidenceCollected
                    | EventValueKind::PaidAlternative
                    | EventValueKind::Escaped
                    | EventValueKind::KickerCount(_)
                    | EventValueKind::AdditionalCostPaid
                    | EventValueKind::DistinctCardTypesCastThisTurn
                    | EventValueKind::DistinctCardTypesSacrificedThisTurn
            ),
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => expr.is_world_evaluable(),
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.is_world_evaluable() && b.is_world_evaluable()
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.is_world_evaluable()
                    && right.is_world_evaluable()
                    && then_value.is_world_evaluable()
                    && else_value.is_world_evaluable()
            }
        }
    }

    /// True if this expression can be evaluated at trigger time against a world snapshot plus trigger event context.
    #[must_use]
    pub fn is_trigger_world_evaluable(&self) -> bool {
        let trig_player = |p: ResolvingPlayer| {
            matches!(
                p,
                ResolvingPlayer::Controller
                    | ResolvingPlayer::ActivePlayer
                    | ResolvingPlayer::EnchantedPlayer
                    | ResolvingPlayer::AttachedHostController
                    | ResolvingPlayer::TriggerSubjectController
                    | ResolvingPlayer::TriggerSubjectOwner
                    | ResolvingPlayer::SourceChosenPlayer
                    | ResolvingPlayer::UniqueRelatedPlayer
                    | ResolvingPlayer::DefendingPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetOwner
                    | ResolvingPlayer::SourceOwner
                    | ResolvingPlayer::ChallengeDeck
                    | ResolvingPlayer::PersonOutsideTheGame
            )
        };
        let world_filter = |f: &ObjectFilter| {
            f.chosen_type_slot().is_none()
                && !f.any_clause(|c| {
                    c.controller == super::ControllerFilter::OtherOpponent
                        || c.owner == super::ControllerFilter::OtherOpponent
                        || c.flags.contains(
                            super::ObjectFilterFlags::COULD_BE_TARGETED_BY_TRIGGERING_SPELL,
                        )
                })
        };
        match self {
            Self::Literal(_)
            | Self::OpponentsCount
            | Self::Devotion(_)
            | Self::PartyCount(_)
            | Self::CountOtherSharingSourceSubtype
            | Self::CountAttackingController => true,
            Self::DomainCount(p) | Self::CommanderStat { player: p, .. } => trig_player(*p),
            Self::DevotionToChosenColor => false,
            Self::StateTrackInt(spec) => {
                matches!(
                    &spec.scope,
                    crate::toolbox::StateTrackScope::Object(q)
                        if matches!(q.as_ref(), crate::toolbox::ObjectQuery::Source)
                ) || matches!(
                    &spec.scope,
                    crate::toolbox::StateTrackScope::Player(p)
                        if matches!(
                            p.as_ref(),
                            crate::toolbox::PlayerSelector::Resolving(ResolvingPlayer::Controller)
                        )
                )
            }
            Self::ChoiceHistoryCount {
                category: Some(crate::toolbox::ChoiceCategory::Modal),
                chooser,
                this_turn_only: true,
            } => chooser.as_deref().is_none_or(|p| !p.uses_target()),
            Self::BoundInt(_)
            | Self::BoundCount { .. }
            | Self::BoundStat { .. }
            | Self::ChoiceHistoryCount { .. }
            | Self::LastCountersPlaced { .. } => false,
            Self::QueryCount(q) => q.is_world_evaluable(),
            Self::QueryAggregate { query: q, op } => {
                !matches!(
                    op,
                    QueryAggregateOp::StickerMetadata(StickerMetadataQuery::NameStickerCount {
                        starts_with_letter_binding: Some(_),
                        ..
                    })
                ) && q.is_world_evaluable()
            }
            Self::TurnEvent(q) => {
                let players_ok = match q.players {
                    AffectedPlayers::One(p)
                    | AffectedPlayers::OpponentsOf(p)
                    | AffectedPlayers::EachPlayerExcept(p) => trig_player(p),
                    AffectedPlayers::BoundSlot(_) => false,
                    _ => true,
                };
                let filter_ok = q.filter_ref().is_none_or(world_filter);
                let subject_ok = match &q.metric {
                    TurnEventMetric::DamageDealtToObject { subject, .. } => matches!(
                        subject,
                        ValueObjectRef::AbilitySource
                            | ValueObjectRef::AttachedHost
                            | ValueObjectRef::TriggerSubject
                    ),
                    TurnEventMetric::ObjectEntryProvenance { subject, .. }
                    | TurnEventMetric::ObjectCrewedBy { subject, .. }
                    | TurnEventMetric::ObjectInZone { subject, .. }
                    | TurnEventMetric::ObjectOnTopOfLibrary { subject } => matches!(
                        subject,
                        MatchObjectRef::AbilitySource
                            | MatchObjectRef::AttachedHost
                            | MatchObjectRef::TriggerSubject
                    ),
                    TurnEventMetric::ObjectTargets { .. }
                    | TurnEventMetric::LastActionPairShares { .. }
                    | TurnEventMetric::VotedRelativeToPlayer { .. } => false,
                    TurnEventMetric::SamePlayer { other } => trig_player(*other),
                    _ => true,
                };
                players_ok && filter_ok && subject_ok
            }
            Self::SourceState(kind) => !matches!(kind, SourceStateExpr::Goaded),
            Self::Count {
                zone,
                filter,
                controller_scope,
            } => {
                let zone_ok = match *zone {
                    ValueZone::Battlefield
                    | ValueZone::AllGraveyards
                    | ValueZone::OpponentsGraveyards
                    | ValueZone::AllHands
                    | ValueZone::OpponentsHands
                    | ValueZone::Exile(None)
                    | ValueZone::Stack
                    | ValueZone::Command(None)
                    | ValueZone::LinkedExile => true,
                    ValueZone::Graveyard(p)
                    | ValueZone::Hand(p)
                    | ValueZone::Library(p)
                    | ValueZone::Exile(Some(p))
                    | ValueZone::Command(Some(p)) => trig_player(p),
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        false
                    }
                };
                zone_ok && controller_scope.is_none_or(trig_player) && world_filter(filter)
            }
            Self::OpponentMaxCount { zone, filter }
            | Self::OpponentMinCount { zone, filter }
            | Self::AnyPlayerMaxCount { zone, filter } => {
                matches!(
                    zone,
                    ValueZone::Battlefield
                        | ValueZone::Graveyard(_)
                        | ValueZone::Hand(_)
                        | ValueZone::Library(_)
                        | ValueZone::Exile(_)
                        | ValueZone::Stack
                        | ValueZone::Command(_)
                ) && world_filter(filter)
            }
            Self::LastActionMatchingCount(_) => false,
            Self::DistinctColors { filter }
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. } => world_filter(filter),
            Self::ZoneAggregate { zone, filter, .. } => {
                let zone_ok = match *zone {
                    ValueZone::Battlefield
                    | ValueZone::AllGraveyards
                    | ValueZone::OpponentsGraveyards
                    | ValueZone::AllHands
                    | ValueZone::OpponentsHands
                    | ValueZone::Exile(None)
                    | ValueZone::Stack
                    | ValueZone::Command(None)
                    | ValueZone::LinkedExile => true,
                    ValueZone::Graveyard(p)
                    | ValueZone::Hand(p)
                    | ValueZone::Library(p)
                    | ValueZone::Exile(Some(p))
                    | ValueZone::Command(Some(p)) => trig_player(p),
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        false
                    }
                };
                zone_ok && world_filter(filter)
            }
            Self::DistinctManaValuesInGraveyard(p) => trig_player(*p),
            Self::ObjectStat { subject, stat } => {
                if matches!(stat, ObjectStatKind::ChosenLetterCountInName(Some(_))) {
                    return false;
                }
                matches!(
                    subject,
                    ValueObjectRef::AbilitySource
                        | ValueObjectRef::TriggerSource
                        | ValueObjectRef::AttachedHost
                        | ValueObjectRef::TriggerSubject
                        | ValueObjectRef::DyingCreature
                        | ValueObjectRef::EnteringPermanent
                        | ValueObjectRef::TriggeringSpell
                )
            }
            Self::CounterCount { subject, .. } => match subject {
                CounterSubjectRef::AbilitySource
                | CounterSubjectRef::GrantingSource
                | CounterSubjectRef::TriggerSource
                | CounterSubjectRef::AttachedHost
                | CounterSubjectRef::TriggerSubject
                | CounterSubjectRef::ControllerExperience
                | CounterSubjectRef::ControllerEnergy
                | CounterSubjectRef::ControllerPoison => true,
                CounterSubjectRef::PlayerCounter(p, _) => trig_player(*p),
                _ => false,
            },
            Self::AttachedCount(kind) => match kind {
                AttachedCountKind::EquipmentOnSource
                | AttachedCountKind::AurasAndEquipmentOnSource => true,
                AttachedCountKind::MatchingOnHost { host, filter, .. } => {
                    matches!(
                        host,
                        ValueObjectRef::AbilitySource
                            | ValueObjectRef::AttachedHost
                            | ValueObjectRef::TriggerSubject
                    ) && world_filter(filter)
                }
                AttachedCountKind::CursesOnRelatedPlayer => false,
            },
            Self::PlayerStat(stat) => match stat {
                PlayerStatExpr::CardsShortOfHandSize(_)
                | PlayerStatExpr::LastCoinFlipOutcome(_)
                | PlayerStatExpr::DiscardedSharedCardTypeWithController(_)
                | PlayerStatExpr::AttackedBySourceLastCombat(_) => false,
                PlayerStatExpr::PlayerIsActivePlayer(p)
                | PlayerStatExpr::PlayerLife(p)
                | PlayerStatExpr::CrimesCommittedThisTurn(p)
                | PlayerStatExpr::LandsCanProduceColor { player: p, .. }
                | PlayerStatExpr::StartingLife(p)
                | PlayerStatExpr::TrackedStat(p, _)
                | PlayerStatExpr::PlayerHandSize(p)
                | PlayerStatExpr::PlayerLibrarySize(p)
                | PlayerStatExpr::PlayerGraveyardSize(p)
                | PlayerStatExpr::LandsEnteredThisTurn(p)
                | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(p)
                | PlayerStatExpr::PlayerLifeLostLastTurn(p)
                | PlayerStatExpr::CardsDrawnLastTurn(p)
                | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(p)
                | PlayerStatExpr::PlaneswalkedToSourceThisTurn(p)
                | PlayerStatExpr::ControlledDistinctCreaturePowers(p)
                | PlayerStatExpr::PlayerCardsDrawnThisTurn(p)
                | PlayerStatExpr::CommanderCastCount(p)
                | PlayerStatExpr::OpponentsDealtDamageThisTurn(p)
                | PlayerStatExpr::PlayersMatchingAnchorComparison { anchor: p, .. } => {
                    trig_player(*p)
                }
                PlayerStatExpr::ControlledDistinctNames { player, filter }
                | PlayerStatExpr::FilteredEnteredThisTurn { player, filter } => {
                    trig_player(*player) && world_filter(filter.as_ref())
                }
                PlayerStatExpr::OpponentsWithMoreLandsThanController
                | PlayerStatExpr::OpponentsDrewAtLeastThisTurn(_)
                | PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(_)
                | PlayerStatExpr::OpponentsWithFewerCreaturesThanController
                | PlayerStatExpr::OpponentsWithMoreCardsInHandThanController
                | PlayerStatExpr::OpponentsDealtCombatDamageThisTurn
                | PlayerStatExpr::PlayersWithMoreLandsThanController
                | PlayerStatExpr::OpponentsAttackedThisCombat
                | PlayerStatExpr::PlayersAtMostHalfStartingLife
                | PlayerStatExpr::OpponentsBelowHalfStartingLife
                | PlayerStatExpr::PlayersWithAtLeastTwoMoreLandsThanController
                | PlayerStatExpr::OpponentsWithMoreCreaturesThanController
                | PlayerStatExpr::OpponentMaxGraveyardSize
                | PlayerStatExpr::OpponentLostLifeLastTurn
                | PlayerStatExpr::OpponentsCardsDrawnThisTurn
                | PlayerStatExpr::ActivePlayerCount => true,
                PlayerStatExpr::MaxSimultaneousDistinctStackSourcesThisTurn => false,
                PlayerStatExpr::EmblemCount(p)
                | PlayerStatExpr::HasMaxHandSizeOtherThan { player: p, .. }
                | PlayerStatExpr::ControlsAllAlphabetLetters(p) => trig_player(*p),
                PlayerStatExpr::PlayersBeingAttacked(players)
                | PlayerStatExpr::PlayerSpeed(players)
                | PlayerStatExpr::GraveyardDistinctCardTypes(players)
                | PlayerStatExpr::TurnsTakenThisGame(players)
                | PlayerStatExpr::PlayerCounterTotal { players, .. } => match players {
                    super::AffectedPlayers::EachPlayer
                    | super::AffectedPlayers::EachOpponent
                    | super::AffectedPlayers::EachOtherPlayer
                    | super::AffectedPlayers::YourTeam
                    | super::AffectedPlayers::StonedPlayers => true,
                    super::AffectedPlayers::One(p)
                    | super::AffectedPlayers::OpponentsOf(p)
                    | super::AffectedPlayers::EachPlayerExcept(p) => trig_player(*p),
                    super::AffectedPlayers::BoundSlot(_) => false,
                },
                PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => match zone {
                    ValueZone::Battlefield
                    | ValueZone::AllGraveyards
                    | ValueZone::OpponentsGraveyards
                    | ValueZone::AllHands
                    | ValueZone::OpponentsHands
                    | ValueZone::Exile(None)
                    | ValueZone::Stack
                    | ValueZone::Command(None)
                    | ValueZone::LinkedExile => true,
                    ValueZone::Graveyard(p)
                    | ValueZone::Hand(p)
                    | ValueZone::Library(p)
                    | ValueZone::Exile(Some(p))
                    | ValueZone::Command(Some(p)) => trig_player(*p),
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        false
                    }
                },
                PlayerStatExpr::FilteredCounterTotal { filter, .. } => {
                    world_filter(filter.as_ref())
                }
                PlayerStatExpr::DistinctManaValuesMatching { zone, filter }
                | PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                    let zone_ok = match zone {
                        ValueZone::Battlefield
                        | ValueZone::AllGraveyards
                        | ValueZone::OpponentsGraveyards
                        | ValueZone::AllHands
                        | ValueZone::OpponentsHands
                        | ValueZone::Exile(None)
                        | ValueZone::Stack
                        | ValueZone::Command(None)
                        | ValueZone::LinkedExile => true,
                        ValueZone::Graveyard(p)
                        | ValueZone::Hand(p)
                        | ValueZone::Library(p)
                        | ValueZone::Exile(Some(p))
                        | ValueZone::Command(Some(p)) => trig_player(*p),
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            false
                        }
                    };
                    zone_ok && world_filter(filter.as_ref())
                }
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SacrificedMatchingThisTurn { players, filter }
                | PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                    let players_ok = match players {
                        super::AffectedPlayers::One(p) => trig_player(*p),
                        _ => true,
                    };
                    players_ok && world_filter(filter.as_ref())
                }
                PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter, controller, ..
                } => controller.is_none_or(trig_player) && world_filter(filter.as_ref()),
                PlayerStatExpr::ControlsGreatestStat { player, filter, .. } => {
                    trig_player(*player) && world_filter(filter.as_ref())
                }
                PlayerStatExpr::PlayerHasMostLife { player, .. } => trig_player(*player),
                PlayerStatExpr::PlayerControlsMost {
                    player,
                    zone,
                    filter,
                    ..
                } => {
                    let zone_ok = match *zone {
                        ValueZone::Battlefield
                        | ValueZone::AllGraveyards
                        | ValueZone::OpponentsGraveyards
                        | ValueZone::AllHands
                        | ValueZone::OpponentsHands
                        | ValueZone::Exile(None)
                        | ValueZone::Stack
                        | ValueZone::Command(None)
                        | ValueZone::LinkedExile => true,
                        ValueZone::Graveyard(p)
                        | ValueZone::Hand(p)
                        | ValueZone::Library(p)
                        | ValueZone::Exile(Some(p))
                        | ValueZone::Command(Some(p)) => trig_player(p),
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            false
                        }
                    };
                    zone_ok && trig_player(*player) && world_filter(filter.as_ref())
                }
                PlayerStatExpr::IsInStep { player, .. }
                | PlayerStatExpr::IsInPhase { player, .. } => player.is_none_or(trig_player),
                PlayerStatExpr::IsStartingPlayer(player)
                | PlayerStatExpr::DraftNotedMaxNumber { player, .. }
                | PlayerStatExpr::DraftRemovedCardCount { player, .. }
                | PlayerStatExpr::DraftGuessedCorrectly { player, .. }
                | PlayerStatExpr::DraftRemovedWithKeyword { player, .. }
                | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(player)
                | PlayerStatExpr::StartingLibraryOverMinimum { player, .. }
                | PlayerStatExpr::HasLostGameThisMatch(player)
                | PlayerStatExpr::IsWayBehind(player)
                | PlayerStatExpr::CardsRevealedThisTurn(player)
                | PlayerStatExpr::TappedPermanentThisTurn { player, .. }
                | PlayerStatExpr::TabletopPlayerCount { player, .. }
                | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player, .. } => {
                    trig_player(*player)
                }
                PlayerStatExpr::TabletopPlayerFlag { player, .. } => player.is_none_or(trig_player),
                PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                    trig_player(*player) && other.is_none_or(trig_player)
                }
                PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                    trig_player(*viewer) && trig_player(*target)
                }
                PlayerStatExpr::PhysicalFlipTurnedOver
                | PlayerStatExpr::SinglePlayerWonMostGamesToday
                | PlayerStatExpr::CurrentSeasonIs(_)
                | PlayerStatExpr::CurrentHourTwelveHour
                | PlayerStatExpr::DarkOutdoors
                | PlayerStatExpr::FoldsOnNamedPermanent(_)
                | PlayerStatExpr::DeckChoiceSlotCount(_)
                | PlayerStatExpr::DieRollResultNotStoredOnSource
                | PlayerStatExpr::NotedLetterNotAlreadyNoted(_)
                | PlayerStatExpr::SharesManaValueWithUncrossedDigit
                | PlayerStatExpr::AllChosenDigitsCrossedOut { .. }
                | PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList
                | PlayerStatExpr::ObjectVisibleToOpponents
                | PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _)
                | PlayerStatExpr::CountWatermarkAmongControlled { .. } => true,
                PlayerStatExpr::BoundObjectsOverlap(_, _) => false,
                PlayerStatExpr::ObjectPrintingPredicate { subject, .. } => matches!(
                    subject,
                    ValueObjectRef::AbilitySource
                        | ValueObjectRef::TriggerSource
                        | ValueObjectRef::AttachedHost
                        | ValueObjectRef::TriggerSubject
                        | ValueObjectRef::TriggeringSpell
                ),
                PlayerStatExpr::IsAfraidOf {
                    player,
                    source_player,
                } => trig_player(*player) && trig_player(*source_player),
                PlayerStatExpr::DamageDealtThisTurn { subject, .. }
                | PlayerStatExpr::DamageReceivedThisTurn { subject, .. } => matches!(
                    subject,
                    ValueObjectRef::AbilitySource
                        | ValueObjectRef::TriggerSource
                        | ValueObjectRef::AttachedHost
                        | ValueObjectRef::TriggerSubject
                ),
                _ => true,
            },
            Self::ObjectMatches { subject, filter } => {
                let subj_ok = match subject {
                    MatchObjectRef::AbilitySource
                    | MatchObjectRef::AttachedHost
                    | MatchObjectRef::TriggerSubject
                    | MatchObjectRef::DyingCreature => true,
                    MatchObjectRef::LibraryTop(p) | MatchObjectRef::GraveyardTop(p) => {
                        trig_player(*p)
                    }
                    _ => false,
                };
                subj_ok && world_filter(filter)
            }
            Self::EventValue(kind) => match kind {
                EventValueKind::EnteredKickerX
                | EventValueKind::CreaturesDiedThisTurn
                | EventValueKind::SourceAttackedThisTurn
                | EventValueKind::ManaSpentToCast
                | EventValueKind::ColorsSpentToCast
                | EventValueKind::ManaTypeSpentToCast(_)
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: false,
                    ..
                }
                | EventValueKind::CastFromOutsideHand
                | EventValueKind::CastFromExile
                | EventValueKind::CastFromGraveyard
                | EventValueKind::CastDuringOwnMain
                | EventValueKind::Bargained
                | EventValueKind::GiftPromised
                | EventValueKind::Cleaved
                | EventValueKind::EvidenceCollected
                | EventValueKind::PaidAlternative
                | EventValueKind::Escaped
                | EventValueKind::KickerCount(_)
                | EventValueKind::TriggeringSpellManaSpent
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: true,
                    ..
                }
                | EventValueKind::DistinctCardTypesCastThisTurn
                | EventValueKind::DistinctCardTypesSacrificedThisTurn
                | EventValueKind::AdditionalCostPaid => true,
                EventValueKind::SharesCardTypeWithLinkedExile(subject) => match subject {
                    MatchObjectRef::AbilitySource
                    | MatchObjectRef::AttachedHost
                    | MatchObjectRef::TriggerSubject
                    | MatchObjectRef::DyingCreature => true,
                    MatchObjectRef::LibraryTop(p) | MatchObjectRef::GraveyardTop(p) => {
                        trig_player(*p)
                    }
                    _ => false,
                },
                _ => false,
            },
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.is_trigger_world_evaluable()
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.is_trigger_world_evaluable() && b.is_trigger_world_evaluable()
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.is_trigger_world_evaluable()
                    && right.is_trigger_world_evaluable()
                    && then_value.is_trigger_world_evaluable()
                    && else_value.is_trigger_world_evaluable()
            }
        }
    }

    /// Validate that this expression is world-evaluable and references only valid creature types.
    pub fn validate_world_expr(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if !self.is_world_evaluable() {
            return Err(DefinitionError::InvalidInstruction);
        }
        self.validate_trigger_world_condition(vocabulary)
    }

    /// Validate that this expression is trigger-world-evaluable and references only valid creature types.
    pub(crate) fn validate_trigger_world_condition(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if !self.is_trigger_world_evaluable() {
            return Err(DefinitionError::InvalidInstruction);
        }
        match self {
            Self::Count { filter, .. }
            | Self::OpponentMaxCount { filter, .. }
            | Self::OpponentMinCount { filter, .. }
            | Self::AnyPlayerMaxCount { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter)
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::ZoneAggregate { filter, .. }
            | Self::ObjectMatches { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::PlayerStat(
                PlayerStatExpr::SpellsCastMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { filter, .. }
                | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SacrificedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlsGreatestStat { filter, .. }
                | PlayerStatExpr::PlayerControlsMost { filter, .. }
                | PlayerStatExpr::AttackedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlledDistinctNames { filter, .. }
                | PlayerStatExpr::FilteredEnteredThisTurn { filter, .. }
                | PlayerStatExpr::FilteredCounterTotal { filter, .. }
                | PlayerStatExpr::DistinctManaValuesMatching { filter, .. },
            ) => filter.validate_vocabulary(vocabulary),
            Self::BoundInt(_)
            | Self::BoundCount { .. }
            | Self::BoundStat { .. }
            | Self::QueryCount(_)
            | Self::QueryAggregate { .. }
            | Self::StateTrackInt(_)
            | Self::ChoiceHistoryCount { .. }
            | Self::LastCountersPlaced { .. } => Ok(()),
            Self::TurnEvent(q) => q.validate_vocabulary(vocabulary),
            Self::PartyCount(roles) => {
                if roles.iter().any(|ct| vocabulary.label(*ct).is_none()) {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                Ok(())
            }
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.validate_trigger_world_condition(vocabulary)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.validate_trigger_world_condition(vocabulary)?;
                b.validate_trigger_world_condition(vocabulary)
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.validate_trigger_world_condition(vocabulary)?;
                right.validate_trigger_world_condition(vocabulary)?;
                then_value.validate_trigger_world_condition(vocabulary)?;
                else_value.validate_trigger_world_condition(vocabulary)
            }
            _ => Ok(()),
        }
    }

    /// Validate that this expression is purely world-evaluable and references only valid creature types.
    pub(crate) fn validate_world_condition(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if !self.is_world_evaluable() {
            return Err(DefinitionError::InvalidInstruction);
        }
        match self {
            Self::Count { filter, .. }
            | Self::OpponentMaxCount { filter, .. }
            | Self::OpponentMinCount { filter, .. }
            | Self::AnyPlayerMaxCount { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter)
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::ZoneAggregate { filter, .. }
            | Self::ObjectMatches { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::PlayerStat(
                PlayerStatExpr::SpellsCastMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { filter, .. }
                | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SacrificedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlsGreatestStat { filter, .. }
                | PlayerStatExpr::PlayerControlsMost { filter, .. }
                | PlayerStatExpr::AttackedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlledDistinctNames { filter, .. }
                | PlayerStatExpr::FilteredEnteredThisTurn { filter, .. }
                | PlayerStatExpr::FilteredCounterTotal { filter, .. }
                | PlayerStatExpr::DistinctManaValuesMatching { filter, .. },
            ) => filter.validate_vocabulary(vocabulary),
            Self::PartyCount(roles) => {
                if roles.iter().any(|ct| vocabulary.label(*ct).is_none()) {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                Ok(())
            }
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.validate_world_condition(vocabulary)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.validate_world_condition(vocabulary)?;
                b.validate_world_condition(vocabulary)
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.validate_world_condition(vocabulary)?;
                right.validate_world_condition(vocabulary)?;
                then_value.validate_world_condition(vocabulary)?;
                else_value.validate_world_condition(vocabulary)
            }
            _ => Ok(()),
        }
    }

    /// True if this expression reads `TargetPlayer` tapped creatures on the battlefield.
    #[must_use]
    pub fn is_target_player_tapped_creatures(&self) -> bool {
        matches!(
            self,
            Self::Count {
                zone: ValueZone::Battlefield,
                controller_scope: Some(ResolvingPlayer::TargetPlayer),
                filter,
            } if **filter == ObjectFilter::creature().tapped()
        )
    }

    /// True if this expression reads `TargetPlayer`'s hand size.
    #[must_use]
    pub fn is_target_player_hand_size(&self) -> bool {
        matches!(
            self,
            Self::Count {
                zone: ValueZone::Hand(ResolvingPlayer::TargetPlayer),
                filter,
                controller_scope: None,
            } if **filter == ObjectFilter::any()
        )
    }

    /// True if this expression references the resolving ability/trigger source directly.
    #[must_use]
    pub fn references_trigger_source_stat(&self) -> bool {
        matches!(
            self,
            Self::ObjectStat {
                subject: ValueObjectRef::TriggerSource,
                stat: ObjectStatKind::Power,
            } | Self::CounterCount {
                subject: CounterSubjectRef::TriggerSource,
                kind: Some(CounterKind::PlusOne),
            }
        )
    }

    /// True if this expression directly reads from the resolving spell or ability's target.
    /// Validate creature-type vocabulary references inside this expression.
    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::BoundCount {
                filter: Some(f), ..
            }
            | Self::ZoneAggregate { filter: f, .. } => f
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::QueryCount(q) | Self::QueryAggregate { query: q, .. } => {
                q.validate_vocabulary(vocabulary)
            }
            Self::StateTrackInt(spec) => match spec.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => Ok(()),
                crate::toolbox::StateTrackScope::Player(p) => p.validate_vocabulary(vocabulary),
                crate::toolbox::StateTrackScope::Object(q) => q.validate_vocabulary(vocabulary),
            },
            Self::ChoiceHistoryCount {
                chooser: Some(p), ..
            } => p.validate_vocabulary(vocabulary),
            Self::LastCountersPlaced {
                filter: Some(f), ..
            } => f.validate_vocabulary(vocabulary),
            Self::TurnEvent(q) => q.validate_vocabulary(vocabulary),
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.validate_vocabulary(vocabulary)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.validate_vocabulary(vocabulary)?;
                b.validate_vocabulary(vocabulary)
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.validate_vocabulary(vocabulary)?;
                right.validate_vocabulary(vocabulary)?;
                then_value.validate_vocabulary(vocabulary)?;
                else_value.validate_vocabulary(vocabulary)
            }
            _ => Ok(()),
        }
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Count {
                zone,
                filter,
                controller_scope,
                ..
            } => {
                let role_uses = |r: ResolvingPlayer| {
                    matches!(
                        r,
                        ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                    )
                };
                controller_scope.is_some_and(role_uses)
                    || filter.has_target_player()
                    || filter.uses_target_permanent()
                    || matches!(
                            zone,
                            ValueZone::Hand(r)
                                | ValueZone::Graveyard(r)
                                | ValueZone::Library(r)
                                | ValueZone::Exile(Some(r))
                    | ValueZone::Command(Some(r))
                                if role_uses(*r)
                        )
            }
            Self::ZoneAggregate { zone, filter, .. } => {
                let role_uses = |r: ResolvingPlayer| {
                    matches!(
                        r,
                        ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                    )
                };
                filter.has_target_player()
                    || filter.uses_target_permanent()
                    || matches!(
                            zone,
                            ValueZone::Hand(r)
                                | ValueZone::Graveyard(r)
                                | ValueZone::Library(r)
                                | ValueZone::Exile(Some(r))
                    | ValueZone::Command(Some(r))
                                if role_uses(*r)
                        )
            }
            Self::CommanderStat { player, .. } => matches!(
                player,
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetOwner
                    | ResolvingPlayer::TargetSpellController
            ),
            Self::PlayerStat(stat) => {
                let role_uses = |r: ResolvingPlayer| {
                    matches!(
                        r,
                        ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                    )
                };
                match stat {
                    PlayerStatExpr::PlayerIsActivePlayer(r)
                    | PlayerStatExpr::LastCoinFlipOutcome(r)
                    | PlayerStatExpr::DiscardedSharedCardTypeWithController(r)
                    | PlayerStatExpr::AttackedBySourceLastCombat(r)
                    | PlayerStatExpr::PlayerLife(r)
                    | PlayerStatExpr::CrimesCommittedThisTurn(r)
                    | PlayerStatExpr::LandsCanProduceColor { player: r, .. }
                    | PlayerStatExpr::StartingLife(r)
                    | PlayerStatExpr::TrackedStat(r, _)
                    | PlayerStatExpr::PlayerHandSize(r)
                    | PlayerStatExpr::PlayerLibrarySize(r)
                    | PlayerStatExpr::PlayerGraveyardSize(r)
                    | PlayerStatExpr::LandsEnteredThisTurn(r)
                    | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(r)
                    | PlayerStatExpr::PlayerLifeLostLastTurn(r)
                    | PlayerStatExpr::CardsDrawnLastTurn(r)
                    | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(r)
                    | PlayerStatExpr::PlaneswalkedToSourceThisTurn(r)
                    | PlayerStatExpr::ControlledDistinctCreaturePowers(r)
                    | PlayerStatExpr::PlayerCardsDrawnThisTurn(r)
                    | PlayerStatExpr::CommanderCastCount(r)
                    | PlayerStatExpr::PlayerHasMostLife { player: r, .. } => role_uses(*r),
                    PlayerStatExpr::ControlsGreatestStat {
                        player: r, filter, ..
                    }
                    | PlayerStatExpr::ControlledDistinctNames { player: r, filter }
                    | PlayerStatExpr::FilteredEnteredThisTurn { player: r, filter } => {
                        role_uses(*r) || filter.has_target_player()
                    }
                    PlayerStatExpr::PlayerControlsMost {
                        player: r,
                        zone,
                        filter,
                        ..
                    } => {
                        role_uses(*r)
                            || filter.has_target_player()
                            || matches!(
                                zone,
                                ValueZone::Hand(p)
                                    | ValueZone::Graveyard(p)
                                    | ValueZone::Library(p)
                                    | ValueZone::Exile(Some(p))
                                    | ValueZone::Command(Some(p))
                                    if role_uses(*p)
                            )
                    }
                    PlayerStatExpr::TurnsTakenThisGame(
                        super::AffectedPlayers::One(r)
                        | super::AffectedPlayers::OpponentsOf(r)
                        | super::AffectedPlayers::EachPlayerExcept(r),
                    )
                    | PlayerStatExpr::EmblemCount(r)
                    | PlayerStatExpr::HasMaxHandSizeOtherThan { player: r, .. }
                    | PlayerStatExpr::ControlsAllAlphabetLetters(r) => role_uses(*r),
                    PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => matches!(
                        zone,
                        ValueZone::Hand(p)
                            | ValueZone::Graveyard(p)
                            | ValueZone::Library(p)
                            | ValueZone::Exile(Some(p))
                            | ValueZone::Command(Some(p))
                            if role_uses(*p)
                    ),
                    PlayerStatExpr::DistinctManaValuesMatching { zone, filter }
                    | PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                        filter.has_target_player()
                            || filter.uses_target_permanent()
                            || matches!(
                                zone,
                                ValueZone::Hand(p)
                                    | ValueZone::Graveyard(p)
                                    | ValueZone::Library(p)
                                    | ValueZone::Exile(Some(p))
                                    | ValueZone::Command(Some(p))
                                    if role_uses(*p)
                            )
                    }
                    PlayerStatExpr::FilteredCounterTotal { filter, .. } => {
                        filter.has_target_player() || filter.uses_target_permanent()
                    }
                    PlayerStatExpr::IsInStep {
                        player: Some(r), ..
                    }
                    | PlayerStatExpr::IsInPhase {
                        player: Some(r), ..
                    }
                    | PlayerStatExpr::IsStartingPlayer(r)
                    | PlayerStatExpr::DraftNotedMaxNumber { player: r, .. }
                    | PlayerStatExpr::DraftRemovedCardCount { player: r, .. }
                    | PlayerStatExpr::DraftGuessedCorrectly { player: r, .. }
                    | PlayerStatExpr::DraftRemovedWithKeyword { player: r, .. }
                    | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(r)
                    | PlayerStatExpr::StartingLibraryOverMinimum { player: r, .. }
                    | PlayerStatExpr::HasLostGameThisMatch(r)
                    | PlayerStatExpr::IsWayBehind(r)
                    | PlayerStatExpr::CardsRevealedThisTurn(r)
                    | PlayerStatExpr::TappedPermanentThisTurn { player: r, .. }
                    | PlayerStatExpr::TabletopPlayerCount { player: r, .. }
                    | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player: r, .. } => {
                        role_uses(*r)
                    }
                    PlayerStatExpr::TabletopPlayerFlag { player, .. } => {
                        player.is_some_and(role_uses)
                    }
                    PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                        role_uses(*player) || other.is_some_and(role_uses)
                    }
                    PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                        role_uses(*viewer) || role_uses(*target)
                    }
                    PlayerStatExpr::PhysicalFlipTurnedOver
                    | PlayerStatExpr::SinglePlayerWonMostGamesToday
                    | PlayerStatExpr::CurrentSeasonIs(_)
                    | PlayerStatExpr::CurrentHourTwelveHour
                    | PlayerStatExpr::DarkOutdoors
                    | PlayerStatExpr::FoldsOnNamedPermanent(_)
                    | PlayerStatExpr::DeckChoiceSlotCount(_)
                    | PlayerStatExpr::DieRollResultNotStoredOnSource
                    | PlayerStatExpr::NotedLetterNotAlreadyNoted(_)
                    | PlayerStatExpr::SharesManaValueWithUncrossedDigit
                    | PlayerStatExpr::AllChosenDigitsCrossedOut { .. }
                    | PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList
                    | PlayerStatExpr::ObjectVisibleToOpponents
                    | PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _)
                    | PlayerStatExpr::CountWatermarkAmongControlled { .. }
                    | PlayerStatExpr::BoundObjectsOverlap(_, _) => false,
                    PlayerStatExpr::ObjectPrintingPredicate { subject, .. } => {
                        matches!(subject, ValueObjectRef::TargetObject)
                    }
                    PlayerStatExpr::IsAfraidOf {
                        player,
                        source_player,
                    } => role_uses(*player) || role_uses(*source_player),
                    PlayerStatExpr::SpellsCastMatchingThisTurn {
                        players, filter, ..
                    }
                    | PlayerStatExpr::SacrificedMatchingThisTurn { players, filter }
                    | PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                        matches!(players, super::AffectedPlayers::One(r) if role_uses(*r))
                            || filter.has_target_player()
                    }
                    PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                        controller,
                        filter,
                        ..
                    } => controller.is_some_and(role_uses) || filter.has_target_player(),
                    PlayerStatExpr::DamageDealtThisTurn {
                        subject: ValueObjectRef::TargetObject,
                        ..
                    }
                    | PlayerStatExpr::DamageReceivedThisTurn {
                        subject: ValueObjectRef::TargetObject,
                        ..
                    } => true,
                    _ => false,
                }
            }
            Self::ObjectStat {
                subject: ValueObjectRef::TargetObject,
                ..
            }
            | Self::ObjectMatches {
                subject: MatchObjectRef::TargetObject,
                ..
            }
            | Self::CounterCount {
                subject: CounterSubjectRef::TargetObject,
                ..
            } => true,
            Self::CounterCount {
                subject: CounterSubjectRef::PlayerCounter(r, _),
                ..
            }
            | Self::ObjectMatches {
                subject: MatchObjectRef::LibraryTop(r) | MatchObjectRef::GraveyardTop(r),
                ..
            } => matches!(
                r,
                ResolvingPlayer::TargetPlayer
                    | ResolvingPlayer::TargetController
                    | ResolvingPlayer::TargetOwner
                    | ResolvingPlayer::TargetSpellController
            ),
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => expr.uses_target(),
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.uses_target() || b.uses_target()
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.uses_target()
                    || right.uses_target()
                    || then_value.uses_target()
                    || else_value.uses_target()
            }
            Self::BoundInt(_) => false,
            Self::BoundCount { filter, .. } => {
                filter.as_ref().is_some_and(|f| f.uses_target_permanent())
            }
            Self::BoundStat { .. } => false,
            Self::QueryCount(q) | Self::QueryAggregate { query: q, .. } => q.uses_target(),
            Self::StateTrackInt(spec) => match spec.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => false,
                crate::toolbox::StateTrackScope::Player(p) => p.uses_target(),
                crate::toolbox::StateTrackScope::Object(q) => q.uses_target(),
            },
            Self::ChoiceHistoryCount { chooser, .. } => {
                chooser.as_ref().is_some_and(|p| p.uses_target())
            }
            Self::LastCountersPlaced { filter, .. } => {
                filter.as_ref().is_some_and(|f| f.uses_target_permanent())
            }
            Self::TurnEvent(q) => q.uses_target(),
            _ => false,
        }
    }

    /// Whether this expression (or any nested filter/query/sub-expression) references
    /// `ResolvingPlayer::DefendingPlayer` or `ControllerFilter::DefendingPlayer`.
    #[must_use]
    pub fn references_defending_player(&self) -> bool {
        self.references_resolving_player(ResolvingPlayer::DefendingPlayer)
    }

    /// Whether this expression (or any nested filter/query/sub-expression) references
    /// `ResolvingPlayer::ActivePlayer` or `ControllerFilter::ActivePlayer` (CR 805.9).
    #[must_use]
    pub fn references_active_player(&self) -> bool {
        self.references_resolving_player(ResolvingPlayer::ActivePlayer)
    }

    /// Whether this expression references `role` (or its matching `ControllerFilter`).
    #[must_use]
    pub fn references_resolving_player(&self, role: ResolvingPlayer) -> bool {
        let is_role = |r: ResolvingPlayer| r == role;
        let ap_role = |ap: super::AffectedPlayers| {
            matches!(
                ap,
                super::AffectedPlayers::One(r)
                    | super::AffectedPlayers::OpponentsOf(r)
                    | super::AffectedPlayers::EachPlayerExcept(r)
                    if r == role
            )
        };
        let zone_role = |zone: &ValueZone| {
            matches!(
                zone,
                ValueZone::Hand(r)
                    | ValueZone::Graveyard(r)
                    | ValueZone::Library(r)
                    | ValueZone::Exile(Some(r))
                    | ValueZone::Command(Some(r))
                    if is_role(*r)
            )
        };
        match self {
            Self::Count {
                zone,
                filter,
                controller_scope,
                ..
            } => {
                controller_scope.is_some_and(is_role)
                    || filter.has_resolving_player_role(role)
                    || zone_role(zone)
            }
            Self::ZoneAggregate { zone, filter, .. } => {
                filter.has_resolving_player_role(role) || zone_role(zone)
            }
            Self::CommanderStat { player, .. } => is_role(*player),
            Self::PlayerStat(stat) => match stat {
                PlayerStatExpr::PlayerIsActivePlayer(r)
                | PlayerStatExpr::LastCoinFlipOutcome(r)
                | PlayerStatExpr::DiscardedSharedCardTypeWithController(r)
                | PlayerStatExpr::AttackedBySourceLastCombat(r)
                | PlayerStatExpr::PlayerLife(r)
                | PlayerStatExpr::CrimesCommittedThisTurn(r)
                | PlayerStatExpr::LandsCanProduceColor { player: r, .. }
                | PlayerStatExpr::StartingLife(r)
                | PlayerStatExpr::TrackedStat(r, _)
                | PlayerStatExpr::PlayerHandSize(r)
                | PlayerStatExpr::PlayerLibrarySize(r)
                | PlayerStatExpr::PlayerGraveyardSize(r)
                | PlayerStatExpr::LandsEnteredThisTurn(r)
                | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(r)
                | PlayerStatExpr::PlayerLifeLostLastTurn(r)
                | PlayerStatExpr::CardsDrawnLastTurn(r)
                | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(r)
                | PlayerStatExpr::PlaneswalkedToSourceThisTurn(r)
                | PlayerStatExpr::ControlledDistinctCreaturePowers(r)
                | PlayerStatExpr::PlayerCardsDrawnThisTurn(r)
                | PlayerStatExpr::CommanderCastCount(r)
                | PlayerStatExpr::PlayerHasMostLife { player: r, .. }
                | PlayerStatExpr::EmblemCount(r)
                | PlayerStatExpr::HasMaxHandSizeOtherThan { player: r, .. }
                | PlayerStatExpr::ControlsAllAlphabetLetters(r)
                | PlayerStatExpr::IsInStep {
                    player: Some(r), ..
                }
                | PlayerStatExpr::IsInPhase {
                    player: Some(r), ..
                }
                | PlayerStatExpr::IsStartingPlayer(r)
                | PlayerStatExpr::DraftNotedMaxNumber { player: r, .. }
                | PlayerStatExpr::DraftRemovedCardCount { player: r, .. }
                | PlayerStatExpr::DraftGuessedCorrectly { player: r, .. }
                | PlayerStatExpr::DraftRemovedWithKeyword { player: r, .. }
                | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(r)
                | PlayerStatExpr::StartingLibraryOverMinimum { player: r, .. }
                | PlayerStatExpr::HasLostGameThisMatch(r)
                | PlayerStatExpr::IsWayBehind(r)
                | PlayerStatExpr::CardsRevealedThisTurn(r)
                | PlayerStatExpr::TappedPermanentThisTurn { player: r, .. }
                | PlayerStatExpr::TabletopPlayerCount { player: r, .. }
                | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player: r, .. } => {
                    is_role(*r)
                }
                PlayerStatExpr::ControlsGreatestStat {
                    player: r, filter, ..
                }
                | PlayerStatExpr::ControlledDistinctNames { player: r, filter }
                | PlayerStatExpr::FilteredEnteredThisTurn { player: r, filter } => {
                    is_role(*r) || filter.has_resolving_player_role(role)
                }
                PlayerStatExpr::PlayerControlsMost {
                    player: r,
                    zone,
                    filter,
                    ..
                } => is_role(*r) || filter.has_resolving_player_role(role) || zone_role(zone),
                PlayerStatExpr::TurnsTakenThisGame(ap) => ap_role(*ap),
                PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => zone_role(zone),
                PlayerStatExpr::DistinctManaValuesMatching { zone, filter }
                | PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                    filter.has_resolving_player_role(role) || zone_role(zone)
                }
                PlayerStatExpr::FilteredCounterTotal { filter, .. } => {
                    filter.has_resolving_player_role(role)
                }
                PlayerStatExpr::TabletopPlayerFlag { player, .. } => player.is_some_and(is_role),
                PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                    is_role(*player) || other.is_some_and(is_role)
                }
                PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                    is_role(*viewer) || is_role(*target)
                }
                PlayerStatExpr::IsAfraidOf {
                    player,
                    source_player,
                } => is_role(*player) || is_role(*source_player),
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SacrificedMatchingThisTurn { players, filter }
                | PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                    ap_role(*players) || filter.has_resolving_player_role(role)
                }
                PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    controller, filter, ..
                } => controller.is_some_and(is_role) || filter.has_resolving_player_role(role),
                _ => false,
            },
            Self::CounterCount {
                subject: CounterSubjectRef::PlayerCounter(r, _),
                ..
            }
            | Self::ObjectMatches {
                subject: MatchObjectRef::LibraryTop(r) | MatchObjectRef::GraveyardTop(r),
                ..
            } => is_role(*r),
            Self::ObjectMatches { filter, .. } => filter.has_resolving_player_role(role),
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.references_resolving_player(role)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.references_resolving_player(role) || b.references_resolving_player(role)
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.references_resolving_player(role)
                    || right.references_resolving_player(role)
                    || then_value.references_resolving_player(role)
                    || else_value.references_resolving_player(role)
            }
            Self::BoundCount { filter, .. } | Self::LastCountersPlaced { filter, .. } => filter
                .as_ref()
                .is_some_and(|f| f.has_resolving_player_role(role)),
            Self::QueryCount(q) | Self::QueryAggregate { query: q, .. } => {
                q.references_resolving_player(role)
            }
            Self::StateTrackInt(spec) => match spec.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => false,
                crate::toolbox::StateTrackScope::Player(p) => p.references_resolving_player(role),
                crate::toolbox::StateTrackScope::Object(q) => q.references_resolving_player(role),
            },
            Self::ChoiceHistoryCount { chooser, .. } => chooser
                .as_ref()
                .is_some_and(|p| p.references_resolving_player(role)),
            Self::TurnEvent(q) => ap_role(q.players),
            _ => false,
        }
    }

    /// Determine the target operand family required by any target references inside this expression.
    pub(super) fn required_operand_family(
        &self,
        target: &super::BodyTarget,
    ) -> Result<Option<super::OperandFamily>, super::DefinitionError> {
        use super::{AnyTargetKind, BodyTarget, DefinitionError, OperandFamily, TargetZone};
        let merge = |acc: &mut Option<OperandFamily>, next: Option<OperandFamily>| {
            if let Some(f) = next {
                if let Some(existing) = *acc
                    && existing != f
                {
                    return Err(DefinitionError::OperandFamily);
                }
                *acc = Some(f);
            }
            Ok(())
        };
        let role_family = |r: ResolvingPlayer| -> Result<Option<OperandFamily>, DefinitionError> {
            match r {
                ResolvingPlayer::TargetPlayer => match target {
                    BodyTarget::Player { .. } => Ok(Some(OperandFamily::Player)),
                    BodyTarget::AnyTarget(
                        AnyTargetKind::Any
                        | AnyTargetKind::AnyOther
                        | AnyTargetKind::PlayerOrPlaneswalker
                        | AnyTargetKind::OpponentOrPlaneswalker,
                    ) => Ok(Some(OperandFamily::DamageRecipient)),
                    _ => Err(DefinitionError::OperandFamily),
                },
                ResolvingPlayer::TargetController => match target {
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                    | BodyTarget::SpellOrPermanent { .. } => Ok(Some(OperandFamily::Permanent)),
                    BodyTarget::Player { .. } => Ok(Some(OperandFamily::Player)),
                    BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    } => Ok(Some(OperandFamily::Spell)),
                    BodyTarget::AnyTarget(
                        AnyTargetKind::Any
                        | AnyTargetKind::AnyOther
                        | AnyTargetKind::CreatureOrPlayer
                        | AnyTargetKind::PlayerOrPlaneswalker
                        | AnyTargetKind::OpponentOrPlaneswalker,
                    ) => Ok(Some(OperandFamily::DamageRecipient)),
                    _ => Err(DefinitionError::OperandFamily),
                },
                ResolvingPlayer::TargetOwner => match target {
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                    | BodyTarget::SpellOrPermanent { .. } => Ok(Some(OperandFamily::Permanent)),
                    BodyTarget::Object {
                        zone:
                            TargetZone::OwnGraveyard
                            | TargetZone::OwnGraveyardOrExile { .. }
                            | TargetZone::AnyGraveyard { .. },
                        ..
                    } => Ok(Some(OperandFamily::GraveyardCard)),
                    BodyTarget::Object {
                        zone:
                            TargetZone::Exile { .. }
                            | TargetZone::Ante
                            | TargetZone::Stack
                            | TargetZone::Hand { .. },
                        ..
                    } => Ok(Some(OperandFamily::ExiledCard)),
                    BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    } => Ok(Some(OperandFamily::Spell)),
                    BodyTarget::AnyTarget(
                        AnyTargetKind::Any
                        | AnyTargetKind::AnyOther
                        | AnyTargetKind::CreatureOrPlayer
                        | AnyTargetKind::PlayerOrPlaneswalker
                        | AnyTargetKind::OpponentOrPlaneswalker,
                    ) => Ok(Some(OperandFamily::DamageRecipient)),
                    _ => Err(DefinitionError::OperandFamily),
                },
                ResolvingPlayer::TargetSpellController => match target {
                    BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    } => Ok(Some(OperandFamily::Spell)),
                    BodyTarget::Spell {
                        include_abilities: true,
                        ..
                    }
                    | BodyTarget::StackEntry(_) => Ok(Some(OperandFamily::StackEntry)),
                    _ => Err(DefinitionError::OperandFamily),
                },
                _ => Ok(None),
            }
        };
        match self {
            Self::TurnEvent(q) => {
                let mut out = None;
                match q.players {
                    AffectedPlayers::One(r)
                    | AffectedPlayers::OpponentsOf(r)
                    | AffectedPlayers::EachPlayerExcept(r) => {
                        merge(&mut out, role_family(r)?)?;
                    }
                    _ => {}
                }
                if q.filter_ref().is_some_and(|f| f.has_target_player()) {
                    merge(&mut out, Some(OperandFamily::Player))?;
                }
                match &q.metric {
                    TurnEventMetric::DamageDealtToObject {
                        subject: ValueObjectRef::TargetObject,
                        ..
                    }
                    | TurnEventMetric::ObjectEntryProvenance {
                        subject: MatchObjectRef::TargetObject,
                        ..
                    }
                    | TurnEventMetric::ObjectCrewedBy {
                        subject: MatchObjectRef::TargetObject,
                        ..
                    }
                    | TurnEventMetric::ObjectInZone {
                        subject: MatchObjectRef::TargetObject,
                        ..
                    }
                    | TurnEventMetric::ObjectOnTopOfLibrary {
                        subject: MatchObjectRef::TargetObject,
                    }
                    | TurnEventMetric::ObjectTargets {
                        subject: MatchObjectRef::TargetObject,
                        ..
                    } => {
                        let fam = match target {
                            BodyTarget::Object {
                                zone: TargetZone::Battlefield,
                                ..
                            }
                            | BodyTarget::SpellOrPermanent { .. } => OperandFamily::Permanent,
                            BodyTarget::Spell { .. } => OperandFamily::Spell,
                            BodyTarget::StackEntry(_) => OperandFamily::StackEntry,
                            BodyTarget::AnyTarget(_) => OperandFamily::DamageRecipient,
                            _ => OperandFamily::Permanent,
                        };
                        merge(&mut out, Some(fam))?;
                    }
                    TurnEventMetric::SamePlayer { other } => {
                        merge(&mut out, role_family(*other)?)?;
                    }
                    _ => {}
                }
                Ok(out)
            }
            Self::Count {
                zone,
                filter,
                controller_scope,
            } => {
                let mut out = None;
                if let Some(r) = controller_scope {
                    merge(&mut out, role_family(*r)?)?;
                }
                if let ValueZone::Hand(r)
                | ValueZone::Graveyard(r)
                | ValueZone::Library(r)
                | ValueZone::Exile(Some(r))
                | ValueZone::Command(Some(r)) = zone
                {
                    merge(&mut out, role_family(*r)?)?;
                }
                if filter.has_target_player() {
                    merge(&mut out, Some(OperandFamily::Player))?;
                }
                Ok(out)
            }
            Self::ZoneAggregate { zone, filter, .. } => {
                let mut out = None;
                if let ValueZone::Hand(r)
                | ValueZone::Graveyard(r)
                | ValueZone::Library(r)
                | ValueZone::Exile(Some(r))
                | ValueZone::Command(Some(r)) = zone
                {
                    merge(&mut out, role_family(*r)?)?;
                }
                if filter.has_target_player() {
                    merge(&mut out, Some(OperandFamily::Player))?;
                }
                Ok(out)
            }
            Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter) => {
                if filter.has_target_player() {
                    Ok(Some(OperandFamily::Player))
                } else {
                    Ok(None)
                }
            }
            Self::PlayerStat(stat) => match stat {
                PlayerStatExpr::PlayerIsActivePlayer(r)
                | PlayerStatExpr::LastCoinFlipOutcome(r)
                | PlayerStatExpr::DiscardedSharedCardTypeWithController(r)
                | PlayerStatExpr::AttackedBySourceLastCombat(r)
                | PlayerStatExpr::PlayerLife(r)
                | PlayerStatExpr::PlayerHandSize(r)
                | PlayerStatExpr::PlayerLibrarySize(r)
                | PlayerStatExpr::PlayerGraveyardSize(r)
                | PlayerStatExpr::LandsEnteredThisTurn(r)
                | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(r)
                | PlayerStatExpr::PlayerLifeLostLastTurn(r)
                | PlayerStatExpr::CardsDrawnLastTurn(r)
                | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(r)
                | PlayerStatExpr::PlaneswalkedToSourceThisTurn(r)
                | PlayerStatExpr::ControlledDistinctCreaturePowers(r)
                | PlayerStatExpr::PlayerCardsDrawnThisTurn(r)
                | PlayerStatExpr::CommanderCastCount(r)
                | PlayerStatExpr::PlayerHasMostLife { player: r, .. }
                | PlayerStatExpr::IsStartingPlayer(r)
                | PlayerStatExpr::DraftNotedMaxNumber { player: r, .. }
                | PlayerStatExpr::DraftRemovedCardCount { player: r, .. }
                | PlayerStatExpr::DraftGuessedCorrectly { player: r, .. }
                | PlayerStatExpr::DraftRemovedWithKeyword { player: r, .. }
                | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(r)
                | PlayerStatExpr::StartingLibraryOverMinimum { player: r, .. }
                | PlayerStatExpr::HasLostGameThisMatch(r)
                | PlayerStatExpr::IsWayBehind(r)
                | PlayerStatExpr::CardsRevealedThisTurn(r)
                | PlayerStatExpr::TappedPermanentThisTurn { player: r, .. }
                | PlayerStatExpr::TabletopPlayerCount { player: r, .. }
                | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player: r, .. } => {
                    role_family(*r)
                }
                PlayerStatExpr::TabletopPlayerFlag {
                    player: Some(r), ..
                } => role_family(*r),
                PlayerStatExpr::TabletopPlayerFlag { player: None, .. } => Ok(None),
                PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                    let a = role_family(*player)?;
                    let b = match other {
                        Some(o) => role_family(*o)?,
                        None => None,
                    };
                    match (a, b) {
                        (None, x) | (x, None) => Ok(x),
                        (Some(x), Some(y)) if x == y => Ok(Some(x)),
                        _ => Err(DefinitionError::InvalidInstruction),
                    }
                }
                PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                    let a = role_family(*viewer)?;
                    let b = role_family(*target)?;
                    match (a, b) {
                        (None, x) | (x, None) => Ok(x),
                        (Some(x), Some(y)) if x == y => Ok(Some(x)),
                        _ => Err(DefinitionError::InvalidInstruction),
                    }
                }
                PlayerStatExpr::PhysicalFlipTurnedOver
                | PlayerStatExpr::SinglePlayerWonMostGamesToday
                | PlayerStatExpr::CurrentSeasonIs(_)
                | PlayerStatExpr::CurrentHourTwelveHour
                | PlayerStatExpr::DarkOutdoors
                | PlayerStatExpr::FoldsOnNamedPermanent(_)
                | PlayerStatExpr::DeckChoiceSlotCount(_)
                | PlayerStatExpr::DieRollResultNotStoredOnSource
                | PlayerStatExpr::NotedLetterNotAlreadyNoted(_)
                | PlayerStatExpr::SharesManaValueWithUncrossedDigit
                | PlayerStatExpr::AllChosenDigitsCrossedOut { .. }
                | PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList
                | PlayerStatExpr::ObjectVisibleToOpponents
                | PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _)
                | PlayerStatExpr::CountWatermarkAmongControlled { .. }
                | PlayerStatExpr::BoundObjectsOverlap(_, _)
                | PlayerStatExpr::ObjectPrintingPredicate { .. } => Ok(None),
                PlayerStatExpr::IsAfraidOf {
                    player,
                    source_player,
                } => {
                    let a = role_family(*player)?;
                    let b = role_family(*source_player)?;
                    match (a, b) {
                        (None, other) | (other, None) => Ok(other),
                        (Some(x), Some(y)) if x == y => Ok(Some(x)),
                        _ => Err(DefinitionError::InvalidInstruction),
                    }
                }
                PlayerStatExpr::IsInStep { player, .. }
                | PlayerStatExpr::IsInPhase { player, .. } => {
                    if let Some(r) = player {
                        role_family(*r)
                    } else {
                        Ok(None)
                    }
                }
                PlayerStatExpr::ControlsGreatestStat { player, filter, .. }
                | PlayerStatExpr::ControlledDistinctNames { player, filter }
                | PlayerStatExpr::FilteredEnteredThisTurn { player, filter } => {
                    let mut out = role_family(*player)?;
                    if filter.has_target_player() {
                        merge(&mut out, Some(OperandFamily::Player))?;
                    }
                    Ok(out)
                }
                PlayerStatExpr::PlayerControlsMost {
                    player,
                    zone,
                    filter,
                    ..
                } => {
                    let mut out = role_family(*player)?;
                    if let ValueZone::Hand(r)
                    | ValueZone::Graveyard(r)
                    | ValueZone::Library(r)
                    | ValueZone::Exile(Some(r))
                    | ValueZone::Command(Some(r)) = zone
                    {
                        merge(&mut out, role_family(*r)?)?;
                    }
                    if filter.has_target_player() {
                        merge(&mut out, Some(OperandFamily::Player))?;
                    }
                    Ok(out)
                }
                PlayerStatExpr::TurnsTakenThisGame(
                    super::AffectedPlayers::One(r)
                    | super::AffectedPlayers::OpponentsOf(r)
                    | super::AffectedPlayers::EachPlayerExcept(r),
                )
                | PlayerStatExpr::EmblemCount(r)
                | PlayerStatExpr::HasMaxHandSizeOtherThan { player: r, .. }
                | PlayerStatExpr::ControlsAllAlphabetLetters(r) => role_family(*r),
                PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => {
                    if let ValueZone::Hand(r)
                    | ValueZone::Graveyard(r)
                    | ValueZone::Library(r)
                    | ValueZone::Exile(Some(r))
                    | ValueZone::Command(Some(r)) = zone
                    {
                        role_family(*r)
                    } else {
                        Ok(None)
                    }
                }
                PlayerStatExpr::DistinctManaValuesMatching { zone, filter }
                | PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                    let mut out = None;
                    if let ValueZone::Hand(r)
                    | ValueZone::Graveyard(r)
                    | ValueZone::Library(r)
                    | ValueZone::Exile(Some(r))
                    | ValueZone::Command(Some(r)) = zone
                    {
                        merge(&mut out, role_family(*r)?)?;
                    }
                    if filter.has_target_player() {
                        merge(&mut out, Some(OperandFamily::Player))?;
                    }
                    if filter.uses_target_permanent() {
                        merge(&mut out, Some(OperandFamily::Permanent))?;
                    }
                    Ok(out)
                }
                PlayerStatExpr::FilteredCounterTotal { filter, .. } => {
                    let mut out = None;
                    if filter.has_target_player() {
                        merge(&mut out, Some(OperandFamily::Player))?;
                    }
                    if filter.uses_target_permanent() {
                        merge(&mut out, Some(OperandFamily::Permanent))?;
                    }
                    Ok(out)
                }
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                    players, filter, ..
                }
                | PlayerStatExpr::SacrificedMatchingThisTurn { players, filter }
                | PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                    let mut out = if let super::AffectedPlayers::One(r) = players {
                        role_family(*r)?
                    } else {
                        None
                    };
                    if filter.has_target_player() {
                        merge(&mut out, Some(OperandFamily::Player))?;
                    }
                    Ok(out)
                }
                PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter, controller, ..
                } => {
                    let mut out = if let Some(r) = controller {
                        role_family(*r)?
                    } else {
                        None
                    };
                    if filter.has_target_player() {
                        merge(&mut out, Some(OperandFamily::Player))?;
                    }
                    Ok(out)
                }
                PlayerStatExpr::DamageDealtThisTurn {
                    subject: ValueObjectRef::TargetObject,
                    ..
                }
                | PlayerStatExpr::DamageReceivedThisTurn {
                    subject: ValueObjectRef::TargetObject,
                    ..
                } => match target {
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    } => Ok(Some(OperandFamily::Permanent)),
                    BodyTarget::AnyTarget(
                        AnyTargetKind::Any
                        | AnyTargetKind::AnyOther
                        | AnyTargetKind::CreatureOrPlayer
                        | AnyTargetKind::PlayerOrPlaneswalker
                        | AnyTargetKind::OpponentOrPlaneswalker,
                    ) => Ok(Some(OperandFamily::DamageRecipient)),
                    _ => Err(DefinitionError::OperandFamily),
                },
                _ => Ok(None),
            },
            Self::CounterCount {
                subject: CounterSubjectRef::PlayerCounter(r, _),
                ..
            }
            | Self::ObjectMatches {
                subject: MatchObjectRef::LibraryTop(r) | MatchObjectRef::GraveyardTop(r),
                ..
            } => role_family(*r),
            Self::ObjectStat {
                subject: ValueObjectRef::TargetObject,
                ..
            }
            | Self::ObjectMatches {
                subject: MatchObjectRef::TargetObject,
                ..
            }
            | Self::CounterCount {
                subject: CounterSubjectRef::TargetObject,
                ..
            } => match target {
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
                | BodyTarget::SpellOrPermanent { .. } => Ok(Some(OperandFamily::Permanent)),
                BodyTarget::AnyTarget(
                    AnyTargetKind::Any
                    | AnyTargetKind::AnyOther
                    | AnyTargetKind::CreatureOrPlayer
                    | AnyTargetKind::PlayerOrPlaneswalker
                    | AnyTargetKind::OpponentOrPlaneswalker,
                ) => Ok(Some(OperandFamily::DamageRecipient)),
                BodyTarget::Spell {
                    include_abilities: false,
                    ..
                } => Ok(Some(OperandFamily::Spell)),
                BodyTarget::Object {
                    zone:
                        TargetZone::OwnGraveyard
                        | TargetZone::OwnGraveyardOrExile { .. }
                        | TargetZone::AnyGraveyard { .. },
                    ..
                } => Ok(Some(OperandFamily::GraveyardCard)),
                BodyTarget::Object {
                    zone: TargetZone::Exile { .. },
                    ..
                } => Ok(Some(OperandFamily::ExiledCard)),
                _ => Err(DefinitionError::OperandFamily),
            },
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.required_operand_family(target)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                let mut out = a.required_operand_family(target)?;
                merge(&mut out, b.required_operand_family(target)?)?;
                Ok(out)
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                let mut out = None;
                for sub in [left, right, then_value, else_value] {
                    merge(&mut out, sub.required_operand_family(target)?)?;
                }
                Ok(out)
            }
            _ => Ok(None),
        }
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        match self {
            Self::Count { filter, .. }
            | Self::OpponentMaxCount { filter, .. }
            | Self::OpponentMinCount { filter, .. }
            | Self::AnyPlayerMaxCount { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter)
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::ZoneAggregate { filter, .. }
            | Self::ObjectMatches { filter, .. } => filter.rewrite_creature_type(from, to),
            Self::BoundInt(_)
            | Self::BoundCount { .. }
            | Self::BoundStat { .. }
            | Self::QueryCount(_)
            | Self::QueryAggregate { .. }
            | Self::StateTrackInt(_)
            | Self::ChoiceHistoryCount { .. } => {}
            Self::LastCountersPlaced {
                filter: Some(f), ..
            } => f.rewrite_creature_type(from, to),
            Self::LastCountersPlaced { filter: None, .. } => {}
            Self::TurnEvent(q) => q.for_each_filter_mut(&mut |flt| {
                flt.rewrite_creature_type(from, to);
            }),
            Self::PartyCount(roles) => {
                for role in roles.iter_mut() {
                    if *role == from {
                        *role = to;
                    }
                }
            }
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.rewrite_creature_type(from, to);
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.rewrite_creature_type(from, to);
                b.rewrite_creature_type(from, to);
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.rewrite_creature_type(from, to);
                right.rewrite_creature_type(from, to);
                then_value.rewrite_creature_type(from, to);
                else_value.rewrite_creature_type(from, to);
            }
            Self::PlayerStat(
                PlayerStatExpr::SpellsCastMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { filter, .. }
                | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SacrificedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlsGreatestStat { filter, .. }
                | PlayerStatExpr::PlayerControlsMost { filter, .. }
                | PlayerStatExpr::AttackedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlledDistinctNames { filter, .. }
                | PlayerStatExpr::FilteredEnteredThisTurn { filter, .. }
                | PlayerStatExpr::FilteredCounterTotal { filter, .. }
                | PlayerStatExpr::DistinctManaValuesMatching { filter, .. },
            ) => filter.rewrite_creature_type(from, to),
            Self::Literal(_)
            | Self::CountOtherSharingSourceSubtype
            | Self::CountAttackingController
            | Self::DomainCount(_)
            | Self::OpponentsCount
            | Self::Devotion(_)
            | Self::DevotionToChosenColor
            | Self::CommanderStat { .. }
            | Self::DistinctManaValuesInGraveyard(_)
            | Self::SourceState(_)
            | Self::ObjectStat { .. }
            | Self::CounterCount { .. }
            | Self::AttachedCount(_)
            | Self::PlayerStat(_)
            | Self::EventValue(_) => {}
        }
    }

    /// Validate a numeric effect-amount expression against the enclosing instruction context.
    pub(super) fn validate_amount(
        &self,
        defined_slots: &BTreeSet<CreatureTypeSlot>,
        context: BodyContext<'_>,
        facts: &FlowFacts,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Literal(value) => {
                if *value < 0.into() {
                    Err(DefinitionError::InvalidInstruction)
                } else {
                    Ok(())
                }
            }
            Self::BoundInt(_) | Self::BoundStat { .. } => Ok(()),
            Self::BoundCount { filter, .. } => {
                if let Some(f) = filter {
                    f.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
            Self::QueryCount(q) | Self::QueryAggregate { query: q, .. } => {
                q.validate_vocabulary(vocabulary)
            }
            Self::StateTrackInt(spec) => match spec.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => Ok(()),
                crate::toolbox::StateTrackScope::Player(p) => p.validate_vocabulary(vocabulary),
                crate::toolbox::StateTrackScope::Object(q) => q.validate_vocabulary(vocabulary),
            },
            Self::ChoiceHistoryCount { chooser, .. } => {
                if let Some(p) = chooser {
                    p.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::LastCountersPlaced { filter, .. } => {
                if let Some(f) = filter {
                    f.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::TurnEvent(q) => q.validate_vocabulary(vocabulary),
            Self::Scale { expr, factor } => {
                if !factor.is_positive() {
                    return Err(DefinitionError::InvalidInstruction);
                }
                expr.validate_amount(defined_slots, context, facts, vocabulary)
            }
            Self::UnaryMath { expr, .. } => {
                expr.validate_amount(defined_slots, context, facts, vocabulary)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.validate_amount(defined_slots, context, facts, vocabulary)?;
                b.validate_amount(defined_slots, context, facts, vocabulary)
            }
            Self::DomainCount(_)
            | Self::OpponentsCount
            | Self::Devotion(_)
            | Self::DevotionToChosenColor
            | Self::CommanderStat { .. }
            | Self::DistinctManaValuesInGraveyard(_) => Ok(()),
            Self::SourceState(kind) => {
                if context.has_source() || is_cast_time_unbound_safe(*kind) {
                    Ok(())
                } else {
                    Err(DefinitionError::InvalidInstruction)
                }
            }
            Self::PartyCount(roles) => {
                if roles.iter().any(|ct| vocabulary.label(*ct).is_none()) {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                Ok(())
            }
            Self::OpponentMaxCount { filter, .. }
            | Self::OpponentMinCount { filter, .. }
            | Self::AnyPlayerMaxCount { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter) => {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(slot) = filter.chosen_type_slot()
                    && !defined_slots.contains(&slot)
                {
                    return Err(DefinitionError::UndefinedCreatureTypeSlot);
                }
                Ok(())
            }
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.validate_amount(defined_slots, context, facts, vocabulary)?;
                right.validate_amount(defined_slots, context, facts, vocabulary)?;
                then_value.validate_amount(defined_slots, context, facts, vocabulary)?;
                else_value.validate_amount(defined_slots, context, facts, vocabulary)
            }
            Self::Count {
                zone,
                filter,
                controller_scope: _,
            } => {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(slot) = filter.chosen_type_slot()
                    && !defined_slots.contains(&slot)
                {
                    return Err(DefinitionError::UndefinedCreatureTypeSlot);
                }
                if filter.excludes_ability_source() && !context.has_source() {
                    return Err(DefinitionError::InvalidInstruction);
                }
                if *zone == ValueZone::Battlefield {
                    let allowed_any_types = CardTypeMask::PERMANENT
                        .union(CardTypeMask::INSTANT)
                        .union(CardTypeMask::SORCERY);
                    let invalid_non_perm = |c: &super::ObjectClause| {
                        !c.any_types.is_empty()
                            && (c.any_types.bits() & !allowed_any_types.bits()) != 0
                    };
                    if filter.any_clause(invalid_non_perm) {
                        return Err(DefinitionError::InvalidInstruction);
                    }
                }
                Ok(())
            }
            Self::CountOtherSharingSourceSubtype => {
                if matches!(context, BodyContext::TriggerBound { .. }) {
                    Ok(())
                } else {
                    Err(DefinitionError::InvalidInstruction)
                }
            }
            Self::CountAttackingController => Ok(()),
            Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::ZoneAggregate { filter, .. } => {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(slot) = filter.chosen_type_slot()
                    && !defined_slots.contains(&slot)
                {
                    return Err(DefinitionError::UndefinedCreatureTypeSlot);
                }
                if filter.excludes_ability_source() && !context.has_source() {
                    return Err(DefinitionError::InvalidInstruction);
                }
                Ok(())
            }
            Self::ObjectStat { subject, stat } => match subject {
                ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost => {
                    if context.has_source() {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::TriggerSource | ValueObjectRef::TriggerSubject => {
                    if matches!(context, BodyContext::TriggerBound { .. }) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::RevealedTop
                | ValueObjectRef::LastAmassedArmy
                | ValueObjectRef::LastMoved
                | ValueObjectRef::LastDestroyed
                | ValueObjectRef::BoundObject(_) => Ok(()),
                ValueObjectRef::TargetObject => match stat {
                    ObjectStatKind::Power
                    | ObjectStatKind::Toughness
                    | ObjectStatKind::BasePower
                    | ObjectStatKind::BaseToughness => {
                        if facts.exact_creature_target || facts.has_object_or_spell_target {
                            Ok(())
                        } else {
                            Err(DefinitionError::OperandFamily)
                        }
                    }
                    ObjectStatKind::ManaValue
                    | ObjectStatKind::Loyalty
                    | ObjectStatKind::ColorCount
                    | ObjectStatKind::MutatedCount
                    | ObjectStatKind::TimesAttackedThisTurn
                    | ObjectStatKind::EntryChosenNumber
                    | ObjectStatKind::ColoredManaSymbols
                    | ObjectStatKind::ManaSymbolsOfColor(_)
                    | ObjectStatKind::TimesRegeneratedThisTurn
                    | ObjectStatKind::TotalToxic
                    | ObjectStatKind::ModesChosen
                    | ObjectStatKind::HasNonKeywordAbilities
                    | ObjectStatKind::WordsInName
                    | ObjectStatKind::UniqueVowelsInName
                    | ObjectStatKind::ChosenLetterCountInName(_)
                    | ObjectStatKind::LinesOfRulesText
                    | ObjectStatKind::LinesOfFlavorText
                    | ObjectStatKind::CapitalLettersInRulesText
                    | ObjectStatKind::PunctuationMarksInTextBox
                    | ObjectStatKind::MaxNumberInTextBox
                    | ObjectStatKind::RefersToAnyCounter
                    | ObjectStatKind::ChecklistAllMarked
                    | ObjectStatKind::TriggeredAbilityCount
                    | ObjectStatKind::HasHat
                    | ObjectStatKind::HeldAboveBattlefield
                    | ObjectStatKind::HandsTouchingCount
                    | ObjectStatKind::DiceInStack
                    | ObjectStatKind::ArtCracksCovered
                    | ObjectStatKind::SignaturesCount
                    | ObjectStatKind::UntouchedItemsInArtCount
                    | ObjectStatKind::StoredDieResultsCount
                    | ObjectStatKind::StoredDieResultAt(_)
                    | ObjectStatKind::BingoRowsCompleted
                    | ObjectStatKind::HasRarityMask(_)
                    | ObjectStatKind::SharedCardTypesWithSourceExiled
                    | ObjectStatKind::SharedColorsWithSourceChosen
                    | ObjectStatKind::ExcessDamageDealtThisResolution
                    | ObjectStatKind::MarkedDamage
                    | ObjectStatKind::Intensity => {
                        if facts.has_object_or_spell_target {
                            Ok(())
                        } else {
                            Err(DefinitionError::OperandFamily)
                        }
                    }
                },
                ValueObjectRef::DyingSource => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(
                                event,
                                TriggerEvent::Dies {
                                    subject,
                                    mode: DiesTriggerMode::Creature,
                                } if *subject == ObjectFilter::self_object()
                            )
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::DyingCreature => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(
                                event,
                                TriggerEvent::Dies {
                                    mode: DiesTriggerMode::Creature
                                        | DiesTriggerMode::DamagedBySource,
                                    ..
                                }
                            )
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::EnteringPermanent => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(event, TriggerEvent::Enters { .. })
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::DestructionTarget => {
                    if facts.checked_destruction_target {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::SacrificedCreature => {
                    if matches!(
                        context,
                        BodyContext::SacrificedCreature | BodyContext::SacrificedPermanent
                    ) || matches!(
                        context,
                        BodyContext::TriggerBound { condition, .. }
                            if matches!(condition.event, super::TriggerEvent::Enters { .. })
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::LastSacrificedCreature => {
                    if facts.definitely_sacrificed {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::SacrificedPermanent => {
                    if matches!(
                        context,
                        BodyContext::SacrificedPermanent | BodyContext::SacrificedCreature
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::ExiledCostCreature => {
                    if matches!(context, BodyContext::ExiledCreatureCost) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::RevealedCostCard => {
                    if matches!(context, BodyContext::RevealedCreature) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::DiscardedCostCard => {
                    if matches!(context, BodyContext::DiscardedCardCost) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::ReturnedCostObject => Ok(()),
                ValueObjectRef::TriggeringSpell => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(event, TriggerEvent::SpellCast { .. })
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                ValueObjectRef::FinalSaga => {
                    if matches!(
                        context,
                        BodyContext::TriggerBound {
                            condition: TriggerSpec {
                                event: TriggerEvent::PlayerAction {
                                    action: PlayerTriggerAction::SagaFinalChapterResolved,
                                    ..
                                } | TriggerEvent::ScopedPlayerAction {
                                    action: PlayerTriggerAction::SagaFinalChapterResolved,
                                    ..
                                },
                                ..
                            },
                            grouping: TriggerGrouping::EachOccurrence,
                            ..
                        }
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
            },
            Self::CounterCount { subject, kind } => match subject {
                CounterSubjectRef::AbilitySource | CounterSubjectRef::GrantingSource => {
                    if kind.is_none_or(CounterKind::is_permanent) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::AttachedHost => {
                    if kind.is_none_or(CounterKind::is_permanent) && context.has_source() {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::TargetObject => {
                    if kind.is_none_or(CounterKind::is_permanent)
                        && facts.has_object_or_spell_target
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::TriggerSource | CounterSubjectRef::TriggerSubject => {
                    if matches!(context, BodyContext::TriggerBound { .. }) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::DyingSource => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(
                                event,
                                TriggerEvent::Dies {
                                    subject,
                                    mode: DiesTriggerMode::Creature,
                                } if *subject == ObjectFilter::self_object()
                            )
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::ControllerExperience
                | CounterSubjectRef::ControllerEnergy
                | CounterSubjectRef::ControllerPoison => Ok(()),
                CounterSubjectRef::PlayerCounter(role, _) => role
                    .validate(
                        context,
                        &super::BodyTarget::None,
                        facts.definitely_exiled_target,
                    )
                    .or(
                        if matches!(
                            role,
                            ResolvingPlayer::Controller
                                | ResolvingPlayer::TargetPlayer
                                | ResolvingPlayer::TargetController
                                | ResolvingPlayer::TargetOwner
                                | ResolvingPlayer::TargetSpellController
                                | ResolvingPlayer::UniqueRelatedPlayer
                                | ResolvingPlayer::ActivePlayer
                                | ResolvingPlayer::EnchantedPlayer
                                | ResolvingPlayer::AttachedHostController
                                | ResolvingPlayer::TriggerSubjectController
                                | ResolvingPlayer::TriggerSubjectOwner
                                | ResolvingPlayer::SourceChosenPlayer
                                | ResolvingPlayer::DefendingPlayer
                                | ResolvingPlayer::ChosenPlayer
                                | ResolvingPlayer::LoopPlayer
                                | ResolvingPlayer::RandomOpponent
                                | ResolvingPlayer::SourceOwner
                        ) {
                            Ok(None)
                        } else {
                            Err(DefinitionError::UnboundResolvingPlayer)
                        },
                    )
                    .map(|_| ()),
            },
            Self::AttachedCount(kind) => match kind {
                AttachedCountKind::EquipmentOnSource
                | AttachedCountKind::AurasAndEquipmentOnSource => {
                    if context.has_source() {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                AttachedCountKind::MatchingOnHost { host, filter, .. } => {
                    filter.validate_vocabulary(vocabulary)?;
                    match host {
                        ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost => {
                            if context.has_source() {
                                Ok(())
                            } else {
                                Err(DefinitionError::InvalidInstruction)
                            }
                        }
                        _ => Ok(()),
                    }
                }
                AttachedCountKind::CursesOnRelatedPlayer => {
                    if matches!(
                        context,
                        BodyContext::TriggerBound {
                            condition: TriggerSpec {
                                event: TriggerEvent::StepBegan {
                                    step: crate::turn::Step::Upkeep,
                                    player: TriggerPlayerScope::EnchantedPlayer,
                                },
                                ..
                            },
                            grouping: TriggerGrouping::EachOccurrence,
                            ..
                        }
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
            },
            Self::PlayerStat(stat) => match stat {
                PlayerStatExpr::CardsShortOfHandSize(limit) => {
                    if *limit > 0
                        && matches!(
                            context,
                            BodyContext::TriggerBound {
                                condition: TriggerSpec {
                                    intervening_if: Some(cond),
                                    ..
                                },
                                ..
                            } if cond.as_hand_size_below() == Some(*limit)
                        )
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                PlayerStatExpr::ControllerLife
                | PlayerStatExpr::ControllerLifeAboveStarting
                | PlayerStatExpr::OpponentMaxLife
                | PlayerStatExpr::OpponentMinLife
                | PlayerStatExpr::OpponentMaxCounter(_)
                | PlayerStatExpr::OpponentStatThisTurn(_)
                | PlayerStatExpr::DayNightState
                | PlayerStatExpr::BountyRewardLevel
                | PlayerStatExpr::BountyTargetDealtCombatDamageThisTurn(_)
                | PlayerStatExpr::ControlledCreatureAttackedAloneThisTurn { .. }
                | PlayerStatExpr::MinLibrarySize
                | PlayerStatExpr::OpponentsLifeLostThisTurn
                | PlayerStatExpr::CardsDrawnThisTurn
                | PlayerStatExpr::LargestHandSize
                | PlayerStatExpr::ControllerIsMonarch
                | PlayerStatExpr::OpponentIsMonarch
                | PlayerStatExpr::NoMonarch
                | PlayerStatExpr::ControlsGreatestCreature
                | PlayerStatExpr::ControllerIsAttacking
                | PlayerStatExpr::ControllerIsDefending
                | PlayerStatExpr::PlayerSpeed(_)
                | PlayerStatExpr::GraveyardDistinctCardTypes(_)
                | PlayerStatExpr::TurnsTakenThisGame(_)
                | PlayerStatExpr::DistinctNonCreatureSubtypesInZone(_)
                | PlayerStatExpr::ActivePlayerCount
                | PlayerStatExpr::EmblemCount(_)
                | PlayerStatExpr::HasMaxHandSizeOtherThan { .. }
                | PlayerStatExpr::ControlsAllAlphabetLetters(_)
                | PlayerStatExpr::MaxSimultaneousDistinctStackSourcesThisTurn
                | PlayerStatExpr::ControllerLifeLostThisTurn
                | PlayerStatExpr::ControllerLifeGainedThisTurn
                | PlayerStatExpr::ControllerSpellsCastThisTurn
                | PlayerStatExpr::CastSpellTypeThisTurn(_)
                | PlayerStatExpr::CastNoncreatureSpellsThisTurn
                | PlayerStatExpr::CastSpellsFromHandThisTurn
                | PlayerStatExpr::ControllerAttackedThisTurn
                | PlayerStatExpr::AttackingCreaturesThisTurn
                | PlayerStatExpr::ControllerDiscardedThisTurn
                | PlayerStatExpr::ControllerSacrificedThisTurn
                | PlayerStatExpr::PermanentLeftBattlefieldThisTurn
                | PlayerStatExpr::NonlandPermanentLeftBattlefieldThisTurn
                | PlayerStatExpr::AnyNonlandPermanentLeftBattlefieldThisTurn
                | PlayerStatExpr::AnySpellWarpedThisTurn
                | PlayerStatExpr::EnteredPermanentThisTurn
                | PlayerStatExpr::EnteredTypeThisTurn(_)
                | PlayerStatExpr::CreatureEnteredUnderControlThisTurn
                | PlayerStatExpr::PlayedLandThisTurn
                | PlayerStatExpr::CardsLeftGraveyardThisTurn
                | PlayerStatExpr::CreaturesDiedThisTurn
                | PlayerStatExpr::ControlledCreatureDiedThisTurn
                | PlayerStatExpr::CreatedTokensThisTurn
                | PlayerStatExpr::OpponentDealtDamageThisTurn { .. }
                | PlayerStatExpr::DescendedThisTurn
                | PlayerStatExpr::CommittedCrimeThisTurn
                | PlayerStatExpr::DistinctElementalBendsThisTurn
                | PlayerStatExpr::ControllerHasDesignation(_)
                | PlayerStatExpr::AnyOpponentPoisoned
                | PlayerStatExpr::LoyaltyActivatedThisTurn
                | PlayerStatExpr::IsOwnMainPhase
                | PlayerStatExpr::ExhaustActivatedThisTurn
                | PlayerStatExpr::CompletedDungeons
                | PlayerStatExpr::RingLevel
                | PlayerStatExpr::HasInitiative
                | PlayerStatExpr::CombatPhasesThisTurn
                | PlayerStatExpr::CardsEnteredGraveyardThisTurn
                | PlayerStatExpr::CountersPlacedOnCreaturesThisTurn
                | PlayerStatExpr::DiceRolledThisTurn
                | PlayerStatExpr::OtherSpellsCastManaValueThisTurn
                | PlayerStatExpr::OtherSpellsCastThisTurn
                | PlayerStatExpr::MaxPlayerLifeLostThisTurn
                | PlayerStatExpr::CardsExiledThisTurn
                | PlayerStatExpr::SpellsCastLastTurn
                | PlayerStatExpr::AnyOpponentCastSpellSinceControllerLastTurnEnded
                | PlayerStatExpr::MaxPlayerSpellsCastLastTurn
                | PlayerStatExpr::OpponentsWithMoreLandsThanController
                | PlayerStatExpr::OpponentsDealtDamageThisTurn(_)
                | PlayerStatExpr::PlayersMatchingAnchorComparison { .. }
                | PlayerStatExpr::OpponentsDrewAtLeastThisTurn(_)
                | PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(_)
                | PlayerStatExpr::OpponentsWithFewerCreaturesThanController
                | PlayerStatExpr::OpponentsWithMoreCardsInHandThanController
                | PlayerStatExpr::OpponentsDealtCombatDamageThisTurn
                | PlayerStatExpr::PlayersBeingAttacked(_)
                | PlayerStatExpr::PlayersWithMoreLandsThanController
                | PlayerStatExpr::OpponentsAttackedThisCombat
                | PlayerStatExpr::PlayersAtMostHalfStartingLife
                | PlayerStatExpr::OpponentsBelowHalfStartingLife
                | PlayerStatExpr::PlayersWithAtLeastTwoMoreLandsThanController
                | PlayerStatExpr::OpponentsWithMoreCreaturesThanController
                | PlayerStatExpr::PlayerCounterTotal { .. }
                | PlayerStatExpr::OpponentMaxGraveyardSize
                | PlayerStatExpr::OpponentLostLifeLastTurn
                | PlayerStatExpr::OpponentsCardsDrawnThisTurn => Ok(()),
                PlayerStatExpr::FilteredCounterTotal { filter, .. }
                | PlayerStatExpr::DistinctManaValuesMatching { filter, .. }
                | PlayerStatExpr::DistinctCardTypesMatching { filter, .. } => filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction),
                PlayerStatExpr::SpellsCastMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { filter, .. }
                | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SacrificedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::AttackedMatchingThisTurn { filter, .. } => filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction),
                PlayerStatExpr::ControlsGreatestStat { player, filter, .. }
                | PlayerStatExpr::PlayerControlsMost { player, filter, .. }
                | PlayerStatExpr::ControlledDistinctNames { player, filter }
                | PlayerStatExpr::FilteredEnteredThisTurn { player, filter } => {
                    filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                    if matches!(
                        player,
                        ResolvingPlayer::Controller
                            | ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                            | ResolvingPlayer::UniqueRelatedPlayer
                            | ResolvingPlayer::ActivePlayer
                            | ResolvingPlayer::EnchantedPlayer
                            | ResolvingPlayer::AttachedHostController
                            | ResolvingPlayer::TriggerSubjectController
                            | ResolvingPlayer::TriggerSubjectOwner
                            | ResolvingPlayer::SourceChosenPlayer
                            | ResolvingPlayer::DefendingPlayer
                            | ResolvingPlayer::ChosenPlayer
                            | ResolvingPlayer::LoopPlayer
                            | ResolvingPlayer::RandomOpponent
                            | ResolvingPlayer::SourceOwner
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundResolvingPlayer)
                    }
                }
                PlayerStatExpr::PhysicalFlipTurnedOver
                | PlayerStatExpr::TabletopPlayerFlag { player: None, .. }
                | PlayerStatExpr::SinglePlayerWonMostGamesToday
                | PlayerStatExpr::CurrentSeasonIs(_)
                | PlayerStatExpr::CurrentHourTwelveHour
                | PlayerStatExpr::DarkOutdoors
                | PlayerStatExpr::FoldsOnNamedPermanent(_)
                | PlayerStatExpr::DeckChoiceSlotCount(_)
                | PlayerStatExpr::DieRollResultNotStoredOnSource
                | PlayerStatExpr::NotedLetterNotAlreadyNoted(_)
                | PlayerStatExpr::SharesManaValueWithUncrossedDigit
                | PlayerStatExpr::AllChosenDigitsCrossedOut { .. }
                | PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList
                | PlayerStatExpr::ObjectVisibleToOpponents
                | PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _)
                | PlayerStatExpr::CountWatermarkAmongControlled { .. }
                | PlayerStatExpr::BoundObjectsOverlap(_, _)
                | PlayerStatExpr::ObjectPrintingPredicate { .. } => Ok(()),
                PlayerStatExpr::CardsRevealedThisTurn(role)
                | PlayerStatExpr::TappedPermanentThisTurn { player: role, .. }
                | PlayerStatExpr::TabletopPlayerFlag {
                    player: Some(role), ..
                }
                | PlayerStatExpr::TabletopPlayerCount { player: role, .. }
                | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player: role, .. } => {
                    if matches!(
                        role,
                        ResolvingPlayer::Controller
                            | ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                            | ResolvingPlayer::UniqueRelatedPlayer
                            | ResolvingPlayer::ActivePlayer
                            | ResolvingPlayer::EnchantedPlayer
                            | ResolvingPlayer::DefendingPlayer
                            | ResolvingPlayer::ChosenPlayer
                            | ResolvingPlayer::LoopPlayer
                            | ResolvingPlayer::RandomOpponent
                            | ResolvingPlayer::SourceOwner
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundResolvingPlayer)
                    }
                }
                PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                    for role in [Some(player), other.as_ref()].into_iter().flatten() {
                        if !matches!(
                            role,
                            ResolvingPlayer::Controller
                                | ResolvingPlayer::TargetPlayer
                                | ResolvingPlayer::TargetController
                                | ResolvingPlayer::TargetOwner
                                | ResolvingPlayer::TargetSpellController
                                | ResolvingPlayer::UniqueRelatedPlayer
                                | ResolvingPlayer::ActivePlayer
                                | ResolvingPlayer::EnchantedPlayer
                                | ResolvingPlayer::DefendingPlayer
                                | ResolvingPlayer::ChosenPlayer
                                | ResolvingPlayer::LoopPlayer
                                | ResolvingPlayer::RandomOpponent
                                | ResolvingPlayer::SourceOwner
                        ) {
                            return Err(DefinitionError::UnboundResolvingPlayer);
                        }
                    }
                    Ok(())
                }
                PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                    for role in [viewer, target] {
                        if !matches!(
                            role,
                            ResolvingPlayer::Controller
                                | ResolvingPlayer::TargetPlayer
                                | ResolvingPlayer::TargetController
                                | ResolvingPlayer::TargetOwner
                                | ResolvingPlayer::TargetSpellController
                                | ResolvingPlayer::UniqueRelatedPlayer
                                | ResolvingPlayer::ActivePlayer
                                | ResolvingPlayer::EnchantedPlayer
                                | ResolvingPlayer::DefendingPlayer
                                | ResolvingPlayer::ChosenPlayer
                                | ResolvingPlayer::LoopPlayer
                                | ResolvingPlayer::RandomOpponent
                                | ResolvingPlayer::SourceOwner
                        ) {
                            return Err(DefinitionError::UnboundResolvingPlayer);
                        }
                    }
                    Ok(())
                }
                PlayerStatExpr::IsAfraidOf {
                    player,
                    source_player,
                } => {
                    for role in [player, source_player] {
                        if !matches!(
                            role,
                            ResolvingPlayer::Controller
                                | ResolvingPlayer::TargetPlayer
                                | ResolvingPlayer::TargetController
                                | ResolvingPlayer::TargetOwner
                                | ResolvingPlayer::TargetSpellController
                                | ResolvingPlayer::UniqueRelatedPlayer
                                | ResolvingPlayer::ActivePlayer
                                | ResolvingPlayer::EnchantedPlayer
                                | ResolvingPlayer::AttachedHostController
                                | ResolvingPlayer::TriggerSubjectController
                                | ResolvingPlayer::TriggerSubjectOwner
                                | ResolvingPlayer::SourceChosenPlayer
                                | ResolvingPlayer::DefendingPlayer
                                | ResolvingPlayer::ChosenPlayer
                                | ResolvingPlayer::LoopPlayer
                                | ResolvingPlayer::RandomOpponent
                                | ResolvingPlayer::SourceOwner
                        ) {
                            return Err(DefinitionError::UnboundResolvingPlayer);
                        }
                    }
                    Ok(())
                }
                PlayerStatExpr::IsStartingPlayer(role)
                | PlayerStatExpr::DraftNotedMaxNumber { player: role, .. }
                | PlayerStatExpr::DraftRemovedCardCount { player: role, .. }
                | PlayerStatExpr::DraftGuessedCorrectly { player: role, .. }
                | PlayerStatExpr::DraftRemovedWithKeyword { player: role, .. }
                | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(role)
                | PlayerStatExpr::StartingLibraryOverMinimum { player: role, .. }
                | PlayerStatExpr::HasLostGameThisMatch(role)
                | PlayerStatExpr::IsWayBehind(role) => {
                    if !matches!(
                        role,
                        ResolvingPlayer::Controller
                            | ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                            | ResolvingPlayer::UniqueRelatedPlayer
                            | ResolvingPlayer::ActivePlayer
                            | ResolvingPlayer::EnchantedPlayer
                            | ResolvingPlayer::AttachedHostController
                            | ResolvingPlayer::TriggerSubjectController
                            | ResolvingPlayer::TriggerSubjectOwner
                            | ResolvingPlayer::SourceChosenPlayer
                            | ResolvingPlayer::DefendingPlayer
                            | ResolvingPlayer::ChosenPlayer
                            | ResolvingPlayer::LoopPlayer
                            | ResolvingPlayer::RandomOpponent
                            | ResolvingPlayer::SourceOwner
                    ) {
                        return Err(DefinitionError::UnboundResolvingPlayer);
                    }
                    Ok(())
                }
                PlayerStatExpr::IsInStep { player, .. }
                | PlayerStatExpr::IsInPhase { player, .. } => {
                    if let Some(role) = player
                        && !matches!(
                            role,
                            ResolvingPlayer::Controller
                                | ResolvingPlayer::TargetPlayer
                                | ResolvingPlayer::TargetController
                                | ResolvingPlayer::TargetOwner
                                | ResolvingPlayer::TargetSpellController
                                | ResolvingPlayer::UniqueRelatedPlayer
                                | ResolvingPlayer::ActivePlayer
                                | ResolvingPlayer::EnchantedPlayer
                                | ResolvingPlayer::AttachedHostController
                                | ResolvingPlayer::TriggerSubjectController
                                | ResolvingPlayer::TriggerSubjectOwner
                                | ResolvingPlayer::SourceChosenPlayer
                                | ResolvingPlayer::DefendingPlayer
                                | ResolvingPlayer::ChosenPlayer
                                | ResolvingPlayer::LoopPlayer
                                | ResolvingPlayer::RandomOpponent
                                | ResolvingPlayer::SourceOwner
                        )
                    {
                        return Err(DefinitionError::UnboundResolvingPlayer);
                    }
                    Ok(())
                }
                PlayerStatExpr::DamageDealtThisTurn { subject, .. }
                | PlayerStatExpr::DamageReceivedThisTurn { subject, .. } => match subject {
                    ValueObjectRef::AbilitySource | ValueObjectRef::AttachedHost => {
                        if context.has_source() {
                            Ok(())
                        } else {
                            Err(DefinitionError::InvalidInstruction)
                        }
                    }
                    ValueObjectRef::TriggerSource | ValueObjectRef::TriggerSubject => {
                        if matches!(context, BodyContext::TriggerBound { .. }) {
                            Ok(())
                        } else {
                            Err(DefinitionError::InvalidInstruction)
                        }
                    }
                    ValueObjectRef::TargetObject => {
                        if facts.has_object_or_spell_target {
                            Ok(())
                        } else {
                            Err(DefinitionError::OperandFamily)
                        }
                    }
                    _ => Ok(()),
                },
                PlayerStatExpr::PlayerIsActivePlayer(role)
                | PlayerStatExpr::LastCoinFlipOutcome(role)
                | PlayerStatExpr::DiscardedSharedCardTypeWithController(role)
                | PlayerStatExpr::AttackedBySourceLastCombat(role) => {
                    // Target-dependent roles are checked against the actual body target by
                    // required_operand_family. Other roles must exist in this entry context.
                    if matches!(
                        role,
                        ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                    ) {
                        Ok(())
                    } else {
                        role.validate(
                            context,
                            &super::BodyTarget::None,
                            facts.definitely_exiled_target,
                        )
                        .map(|_| ())
                    }
                }
                PlayerStatExpr::PlayerLife(role)
                | PlayerStatExpr::CrimesCommittedThisTurn(role)
                | PlayerStatExpr::LandsCanProduceColor { player: role, .. }
                | PlayerStatExpr::StartingLife(role)
                | PlayerStatExpr::TrackedStat(role, _)
                | PlayerStatExpr::PlayerHandSize(role)
                | PlayerStatExpr::PlayerLibrarySize(role)
                | PlayerStatExpr::PlayerGraveyardSize(role)
                | PlayerStatExpr::LandsEnteredThisTurn(role)
                | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(role)
                | PlayerStatExpr::PlayerLifeLostLastTurn(role)
                | PlayerStatExpr::CardsDrawnLastTurn(role)
                | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(role)
                | PlayerStatExpr::PlaneswalkedToSourceThisTurn(role)
                | PlayerStatExpr::ControlledDistinctCreaturePowers(role)
                | PlayerStatExpr::PlayerCardsDrawnThisTurn(role)
                | PlayerStatExpr::CommanderCastCount(role)
                | PlayerStatExpr::PlayerHasMostLife { player: role, .. } => {
                    if matches!(
                        role,
                        ResolvingPlayer::Controller
                            | ResolvingPlayer::TargetPlayer
                            | ResolvingPlayer::TargetController
                            | ResolvingPlayer::TargetOwner
                            | ResolvingPlayer::TargetSpellController
                            | ResolvingPlayer::UniqueRelatedPlayer
                            | ResolvingPlayer::ActivePlayer
                            | ResolvingPlayer::EnchantedPlayer
                            | ResolvingPlayer::AttachedHostController
                            | ResolvingPlayer::TriggerSubjectController
                            | ResolvingPlayer::TriggerSubjectOwner
                            | ResolvingPlayer::SourceChosenPlayer
                            | ResolvingPlayer::DefendingPlayer
                            | ResolvingPlayer::ChosenPlayer
                            | ResolvingPlayer::LoopPlayer
                            | ResolvingPlayer::RandomOpponent
                            | ResolvingPlayer::SourceOwner
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundResolvingPlayer)
                    }
                }
            },
            Self::ObjectMatches { filter, .. } => filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::EventValue(kind) => match kind {
                EventValueKind::ChosenX => {
                    if facts.defined_resolution_x || facts.maybe_defined_resolution_x {
                        Ok(())
                    } else if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                    {
                        if grouping == TriggerGrouping::EachOccurrence
                            && (matches!(
                                &condition.event,
                                TriggerEvent::Enters { subject, .. }
                                    if *subject == ObjectFilter::self_object()
                            ) || matches!(
                                &condition.event,
                                TriggerEvent::SpellCast { .. }
                                    | TriggerEvent::PlayerAction {
                                        action: crate::program::PlayerTriggerAction::Cycled { .. },
                                        ..
                                    }
                                    | TriggerEvent::StatusChanged {
                                        kind: crate::program::StatusTriggerKind::BecomesMonstrous
                                            | crate::program::StatusTriggerKind::TurnsFaceUp,
                                        ..
                                    }
                            ))
                        {
                            Ok(())
                        } else {
                            Err(DefinitionError::InvalidInstruction)
                        }
                    } else {
                        Ok(())
                    }
                }
                EventValueKind::MatchedOccurrences => {
                    if matches!(context, BodyContext::TriggerBound { .. }) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundTriggerAmount)
                    }
                }
                EventValueKind::PaidCreatureTaps => {
                    if matches!(context, BodyContext::TapCreatureCost) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::PaidNamedCounters => {
                    if matches!(
                        context,
                        BodyContext::Activated {
                            named_counter_cost: true
                        }
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::TriggeringLifeChange => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(event, TriggerEvent::LifeChanged { .. })
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::MilledCardsManaValueSum
                | EventValueKind::MilledCardsManaValueMax => {
                    if facts.definitely_milled_top {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::LargestDiscard => {
                    if facts.definitely_discarded {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::DeclaredSubtypeAttackers => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(
                                event,
                                TriggerEvent::Attacks {
                                    mode: AttackTriggerMode::GroupSubtype(_),
                                    ..
                                }
                            )
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::EnteredKickerX | EventValueKind::EnteredKickerCount(_) => {
                    if matches!(
                        context,
                        BodyContext::TriggerBound {
                            condition: TriggerSpec {
                                event: TriggerEvent::Enters {
                                    cast_origin: Some(CastEntryKind::Kicked),
                                    ..
                                },
                                ..
                            },
                            grouping: TriggerGrouping::EachOccurrence,
                            ..
                        }
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::ExiledMilledCreaturePower => {
                    if facts.definitely_exiled_milled {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::DestroyedPermanents => {
                    if facts.definitely_destroyed {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::ManaPaidForTax | EventValueKind::AttackGroupCount => Ok(()),
                EventValueKind::CombatDamageToPlayer => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && (is_single_event_grouping(grouping)
                            || matches!(
                                grouping,
                                TriggerGrouping::OneOrMoreTogether
                                    | TriggerGrouping::OneOrMoreOnceEachTurn
                                    | TriggerGrouping::MaxPerTurn(_)
                                    | TriggerGrouping::OncePerInstance
                                    | TriggerGrouping::OneOrMoreByPlayer
                            ))
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(
                                event,
                                TriggerEvent::DealsDamage { .. }
                                    | TriggerEvent::DealsNoncombatDamage { .. }
                                    | TriggerEvent::DealsAtLeastDamage { .. }
                            )
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::DamageReceived => {
                    if matches!(
                        context,
                        BodyContext::TriggerBound {
                            condition: TriggerSpec {
                                event: TriggerEvent::DealtDamage { .. },
                                ..
                            },
                            ..
                        }
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                EventValueKind::KickerCount(_)
                | EventValueKind::PaidAlternative
                | EventValueKind::Escaped
                | EventValueKind::Bargained
                | EventValueKind::CastDuringOwnMain
                | EventValueKind::CastFromGraveyard
                | EventValueKind::DeclaredAttackersAtController
                | EventValueKind::CreaturesDiedThisTurn
                | EventValueKind::LastSacrificeSucceeded
                | EventValueKind::LastActionSucceeded
                | EventValueKind::LastActionCount
                | EventValueKind::SelectedGraveyardExileCreatures
                | EventValueKind::SourceAttackedThisTurn
                | EventValueKind::TriggerSourceOnBattlefield
                | EventValueKind::ManaSpentToCast
                | EventValueKind::ColorsSpentToCast
                | EventValueKind::ManaTypeSpentToCast(_)
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: false,
                    ..
                }
                | EventValueKind::CastFromOutsideHand
                | EventValueKind::CastFromExile
                | EventValueKind::GiftPromised
                | EventValueKind::Cleaved
                | EventValueKind::EvidenceCollected
                | EventValueKind::LastDieRoll
                | EventValueKind::CoinFlipsWon
                | EventValueKind::CoinFlipsLost
                | EventValueKind::LastCoinFlipWon
                | EventValueKind::ChosenNumber
                | EventValueKind::ChosenOptionIndex
                | EventValueKind::VoteCount(_)
                | EventValueKind::WinningVoteOption
                | EventValueKind::LastNonlandDiscarded
                | EventValueKind::TriggeringSpellManaSpent
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: true,
                    ..
                }
                | EventValueKind::AdditionalCostPaid
                | EventValueKind::DamagePreventedThisWay
                | EventValueKind::DamageAttemptedThisWay
                | EventValueKind::DamageDealtThisResolution
                | EventValueKind::ExcessDamageDealtThisResolution
                | EventValueKind::DistinctCardTypesInLastMoved
                | EventValueKind::DistinctCardTypesCastThisTurn
                | EventValueKind::DistinctCardTypesSacrificedThisTurn
                | EventValueKind::DealtDamageThisWay { .. }
                | EventValueKind::SharesCardTypeWithLinkedExile(_)
                | EventValueKind::PaidEnergy
                | EventValueKind::TriggerEventCount
                | EventValueKind::TriggerSpellManaSpent => Ok(()),
            },
        }
    }

    /// Validate a condition operand against the enclosing branch context.
    pub(super) fn validate_condition(
        &self,
        context: BodyContext<'_>,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Literal(_)
            | Self::CountAttackingController
            | Self::DistinctManaValuesInGraveyard(_)
            | Self::BoundInt(_)
            | Self::BoundStat { .. } => Ok(()),
            Self::BoundCount { filter, .. } => {
                if let Some(f) = filter {
                    f.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
            Self::QueryCount(q) | Self::QueryAggregate { query: q, .. } => {
                q.validate_vocabulary(vocabulary)
            }
            Self::StateTrackInt(spec) => match spec.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => Ok(()),
                crate::toolbox::StateTrackScope::Player(p) => p.validate_vocabulary(vocabulary),
                crate::toolbox::StateTrackScope::Object(q) => q.validate_vocabulary(vocabulary),
            },
            Self::ChoiceHistoryCount { chooser, .. } => {
                if let Some(p) = chooser {
                    p.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::LastCountersPlaced { filter, .. } => {
                if let Some(f) = filter {
                    f.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::TurnEvent(q) => q.validate_vocabulary(vocabulary),
            Self::PlayerStat(stat) => match stat {
                PlayerStatExpr::SpellsCastMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { filter, .. }
                | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter, .. }
                | PlayerStatExpr::SacrificedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlsGreatestStat { filter, .. }
                | PlayerStatExpr::PlayerControlsMost { filter, .. }
                | PlayerStatExpr::AttackedMatchingThisTurn { filter, .. }
                | PlayerStatExpr::ControlledDistinctNames { filter, .. }
                | PlayerStatExpr::FilteredEnteredThisTurn { filter, .. }
                | PlayerStatExpr::FilteredCounterTotal { filter, .. }
                | PlayerStatExpr::DistinctManaValuesMatching { filter, .. }
                | PlayerStatExpr::DistinctCardTypesMatching { filter, .. } => filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction),
                _ => Ok(()),
            },
            Self::SourceState(kind) => {
                if !matches!(context, BodyContext::Unbound) || is_cast_time_unbound_safe(*kind) {
                    Ok(())
                } else {
                    Err(DefinitionError::InvalidInstruction)
                }
            }
            Self::PartyCount(roles) => {
                if roles.iter().any(|ct| vocabulary.label(*ct).is_none()) {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                Ok(())
            }
            Self::Count { filter, .. }
            | Self::OpponentMaxCount { filter, .. }
            | Self::OpponentMinCount { filter, .. }
            | Self::AnyPlayerMaxCount { filter, .. }
            | Self::DistinctColors { filter }
            | Self::LastActionMatchingCount(filter)
            | Self::Aggregate { filter, .. }
            | Self::StickerStatTotal { filter, .. }
            | Self::ZoneAggregate { filter, .. } => filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::CountOtherSharingSourceSubtype => {
                if matches!(context, BodyContext::TriggerBound { .. }) {
                    Ok(())
                } else {
                    Err(DefinitionError::UnboundTriggerCondition)
                }
            }
            Self::ObjectMatches { subject, filter } => {
                let vocab_ok = filter.validate_vocabulary(vocabulary).is_ok();
                match subject {
                    MatchObjectRef::SacrificedCreature => {
                        if matches!(
                            context,
                            BodyContext::SacrificedCreature | BodyContext::SacrificedPermanent
                        ) && vocab_ok
                        {
                            Ok(())
                        } else {
                            Err(DefinitionError::InvalidInstruction)
                        }
                    }
                    MatchObjectRef::DyingCreature => {
                        if let BodyContext::TriggerBound {
                            condition,
                            grouping,
                            ..
                        } = context
                            && is_single_event_grouping(grouping)
                            && trigger_event_all(&condition.event, &|event| {
                                matches!(
                                    event,
                                    TriggerEvent::Dies {
                                        mode: DiesTriggerMode::Creature
                                            | DiesTriggerMode::DamagedBySource,
                                        ..
                                    }
                                )
                            })
                            && vocab_ok
                        {
                            Ok(())
                        } else {
                            Err(DefinitionError::UnboundTriggerCondition)
                        }
                    }
                    MatchObjectRef::AbilitySource | MatchObjectRef::AttachedHost => {
                        if vocab_ok && !matches!(context, BodyContext::Unbound) {
                            Ok(())
                        } else {
                            Err(DefinitionError::InvalidInstruction)
                        }
                    }
                    MatchObjectRef::TriggerSubject => {
                        if vocab_ok && matches!(context, BodyContext::TriggerBound { .. }) {
                            Ok(())
                        } else {
                            Err(DefinitionError::UnboundTriggerCondition)
                        }
                    }
                    MatchObjectRef::DestructionTarget
                    | MatchObjectRef::TargetObject
                    | MatchObjectRef::RevealedTop
                    | MatchObjectRef::DiscardedCard
                    | MatchObjectRef::MovedLibraryCard
                    | MatchObjectRef::LastAffected
                    | MatchObjectRef::LastMovedToGraveyard
                    | MatchObjectRef::LastMovedToExile
                    | MatchObjectRef::LastMovedToHand
                    | MatchObjectRef::LastMovedToBattlefield
                    | MatchObjectRef::LibraryTop(_)
                    | MatchObjectRef::GraveyardTop(_) => {
                        if vocab_ok {
                            Ok(())
                        } else {
                            Err(DefinitionError::InvalidInstruction)
                        }
                    }
                }
            }
            Self::CounterCount { subject, kind } => match subject {
                CounterSubjectRef::AbilitySource | CounterSubjectRef::GrantingSource => {
                    if kind.is_none_or(CounterKind::is_permanent) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::AttachedHost => {
                    if kind.is_none_or(CounterKind::is_permanent) && context.has_source() {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::TargetObject => {
                    if kind.is_none_or(CounterKind::is_permanent) {
                        Ok(())
                    } else {
                        Err(DefinitionError::InvalidInstruction)
                    }
                }
                CounterSubjectRef::ControllerExperience
                | CounterSubjectRef::ControllerEnergy
                | CounterSubjectRef::ControllerPoison
                | CounterSubjectRef::PlayerCounter(_, _) => Ok(()),
                CounterSubjectRef::TriggerSource
                | CounterSubjectRef::TriggerSubject
                | CounterSubjectRef::DyingSource => {
                    if matches!(context, BodyContext::TriggerBound { .. }) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundTriggerCondition)
                    }
                }
            },
            Self::ObjectStat { subject, .. } => match subject {
                ValueObjectRef::TargetObject => Ok(()),
                _ => {
                    let empty_slots = BTreeSet::new();
                    self.validate_amount(&empty_slots, context, &FlowFacts::default(), vocabulary)
                }
            },
            Self::AttachedCount(_) => {
                let empty_slots = BTreeSet::new();
                self.validate_amount(&empty_slots, context, &FlowFacts::default(), vocabulary)
            }
            Self::EventValue(kind) => match kind {
                EventValueKind::TriggerSourceOnBattlefield => {
                    if matches!(context, BodyContext::TriggerBound { .. }) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundTriggerCondition)
                    }
                }
                EventValueKind::SourceAttackedThisTurn => {
                    if matches!(
                        context,
                        BodyContext::TriggerBound {
                            condition: TriggerSpec {
                                intervening_if: Some(cond),
                                ..
                            },
                            ..
                        } if cond.is_source_did_not_attack_this_turn()
                    ) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundTriggerCondition)
                    }
                }
                EventValueKind::DeclaredAttackersAtController => {
                    if let BodyContext::TriggerBound {
                        condition,
                        grouping,
                        ..
                    } = context
                        && is_single_event_grouping(grouping)
                        && trigger_event_all(&condition.event, &|event| {
                            matches!(
                                event,
                                TriggerEvent::Attacks {
                                    mode: AttackTriggerMode::OpponentsAtController {
                                        minimum: 2,
                                        ..
                                    },
                                    ..
                                }
                            )
                        })
                    {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundTriggerCondition)
                    }
                }
                EventValueKind::MatchedOccurrences => {
                    if matches!(context, BodyContext::TriggerBound { .. }) {
                        Ok(())
                    } else {
                        Err(DefinitionError::UnboundTriggerCondition)
                    }
                }
                EventValueKind::ChosenX
                | EventValueKind::CastDuringOwnMain
                | EventValueKind::CastFromGraveyard
                | EventValueKind::PaidAlternative
                | EventValueKind::Escaped
                | EventValueKind::Bargained
                | EventValueKind::KickerCount(_)
                | EventValueKind::CreaturesDiedThisTurn
                | EventValueKind::LastSacrificeSucceeded
                | EventValueKind::LastActionSucceeded
                | EventValueKind::LastActionCount
                | EventValueKind::SelectedGraveyardExileCreatures
                | EventValueKind::EnteredKickerCount(_)
                | EventValueKind::PaidCreatureTaps
                | EventValueKind::PaidNamedCounters
                | EventValueKind::LargestDiscard
                | EventValueKind::DestroyedPermanents
                | EventValueKind::ExiledMilledCreaturePower
                | EventValueKind::MilledCardsManaValueSum
                | EventValueKind::MilledCardsManaValueMax
                | EventValueKind::DeclaredSubtypeAttackers
                | EventValueKind::TriggeringLifeChange
                | EventValueKind::CombatDamageToPlayer
                | EventValueKind::ManaPaidForTax
                | EventValueKind::AttackGroupCount
                | EventValueKind::DamageReceived
                | EventValueKind::ManaSpentToCast
                | EventValueKind::ColorsSpentToCast
                | EventValueKind::ManaTypeSpentToCast(_)
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: false,
                    ..
                }
                | EventValueKind::CastFromOutsideHand
                | EventValueKind::CastFromExile
                | EventValueKind::GiftPromised
                | EventValueKind::Cleaved
                | EventValueKind::EvidenceCollected
                | EventValueKind::LastDieRoll
                | EventValueKind::CoinFlipsWon
                | EventValueKind::CoinFlipsLost
                | EventValueKind::LastCoinFlipWon
                | EventValueKind::ChosenNumber
                | EventValueKind::ChosenOptionIndex
                | EventValueKind::VoteCount(_)
                | EventValueKind::WinningVoteOption
                | EventValueKind::LastNonlandDiscarded
                | EventValueKind::TriggeringSpellManaSpent
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: true,
                    ..
                }
                | EventValueKind::AdditionalCostPaid
                | EventValueKind::DamagePreventedThisWay
                | EventValueKind::DamageAttemptedThisWay
                | EventValueKind::DamageDealtThisResolution
                | EventValueKind::ExcessDamageDealtThisResolution
                | EventValueKind::DistinctCardTypesInLastMoved
                | EventValueKind::DistinctCardTypesCastThisTurn
                | EventValueKind::DistinctCardTypesSacrificedThisTurn
                | EventValueKind::DealtDamageThisWay { .. }
                | EventValueKind::SharesCardTypeWithLinkedExile(_)
                | EventValueKind::PaidEnergy
                | EventValueKind::TriggerEventCount
                | EventValueKind::TriggerSpellManaSpent
                | EventValueKind::EnteredKickerX => Ok(()),
            },
            Self::Scale { expr, .. } | Self::UnaryMath { expr, .. } => {
                expr.validate_condition(context, vocabulary)
            }
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) => {
                a.validate_condition(context, vocabulary)?;
                b.validate_condition(context, vocabulary)
            }
            Self::DomainCount(_)
            | Self::OpponentsCount
            | Self::Devotion(_)
            | Self::DevotionToChosenColor
            | Self::CommanderStat { .. } => Ok(()),
            Self::Conditional {
                left,
                right,
                then_value,
                else_value,
                ..
            } => {
                left.validate_condition(context, vocabulary)?;
                right.validate_condition(context, vocabulary)?;
                then_value.validate_condition(context, vocabulary)?;
                else_value.validate_condition(context, vocabulary)
            }
        }
    }
}

fn trigger_event_all<F>(event: &TriggerEvent, predicate: &F) -> bool
where
    F: Fn(&TriggerEvent) -> bool,
{
    match event {
        TriggerEvent::AnyOf(events) => {
            !events.is_empty()
                && events
                    .iter()
                    .all(|inner| trigger_event_all(inner, predicate))
        }
        other => predicate(other),
    }
}

const fn is_single_event_grouping(grouping: TriggerGrouping) -> bool {
    matches!(
        grouping,
        TriggerGrouping::EachOccurrence
            | TriggerGrouping::OneOrMoreOnceEachTurn
            | TriggerGrouping::MaxPerTurn(_)
            | TriggerGrouping::OncePerInstance
    )
}

const fn is_cast_time_unbound_safe(kind: SourceStateExpr) -> bool {
    matches!(
        kind,
        SourceStateExpr::CastFromGraveyard
            | SourceStateExpr::CastFromExile
            | SourceStateExpr::ManaSpentToCast
            | SourceStateExpr::Bargained
            | SourceStateExpr::PaidEmergeCost
            | SourceStateExpr::EscapeExiledCreatureHadKeyword(_)
            | SourceStateExpr::EvidenceCollected
            | SourceStateExpr::KickedIndex(_)
    )
}
