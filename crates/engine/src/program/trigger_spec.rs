//! Composable trigger specification unifying ordinary triggers, keyword triggers,
//! supplemental paper formats (Planechase, Archenemy), and opt-in Tabletop Honor-System triggers.
use super::{
    Comparison, CounterKeyword, DefinitionError, ObjectFilter, PlayerRelation, SpellFilter,
    UpkeepKeyword,
};
use crate::{effects::CounterKind, life::LifeChangeKind, object_identity::ObjectZone, turn::Step};
use spellwake_contracts::creature_types::{CreatureTypeId, CreatureTypeVocabulary};
use std::num::NonZeroU16;

/// Zone in which a triggered ability functions (CR 113.6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TriggerZone {
    #[default]
    Battlefield,
    Graveyard,
    Stack,
    CommandZone,
    /// Functions while the source is on the battlefield or in the command zone (e.g. Eminence).
    BattlefieldOrCommand,
    /// Functions while the source card is in exile (for example, Haunt CR 702.55c).
    Exile,
    /// Functions from any zone (for example, self-cycled triggers after discard).
    Any,
}

impl TriggerZone {
    /// Whether this trigger functions while its source is in `zone`.
    #[must_use]
    pub const fn matches(self, zone: ObjectZone) -> bool {
        match self {
            Self::Battlefield => matches!(zone, ObjectZone::Battlefield),
            Self::Graveyard => matches!(zone, ObjectZone::Graveyard(_)),
            Self::Stack => matches!(zone, ObjectZone::Stack),
            Self::CommandZone => matches!(zone, ObjectZone::Command),
            Self::BattlefieldOrCommand => {
                matches!(zone, ObjectZone::Battlefield | ObjectZone::Command)
            }
            Self::Exile => matches!(zone, ObjectZone::Exile),
            Self::Any => true,
        }
    }
}

/// Origin zone required for a zone-change trigger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TriggerFromZone {
    #[default]
    Any,
    Graveyard,
    ControllerGraveyard,
    OpponentGraveyard,
    Hand,
    Exile,
    Library,
    Battlefield,
    /// Origin zone is neither a graveyard nor exile.
    NotGraveyardOrExile,
    /// Origin zone is any zone other than the battlefield.
    NotBattlefield,
    /// Origin zone is any zone other than a hand.
    NotHand,
}

/// Cast-origin requirement on an entering permanent trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastEntryKind {
    Cast {
        from_hand: bool,
    },
    /// Entered the battlefield without being cast (for example, reanimated, blinked, put onto battlefield, or token).
    NotCast,
    Kicked,
    Evoked,
    /// Entered the battlefield without being put onto the battlefield by this triggered ability (CR 603.4, Kodama of the East Tree).
    NotPutByThisAbility,
    /// The entering spell's emerge cost was paid.
    Emerged,
}

/// Matching mode for a battlefield-to-graveyard trigger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiesTriggerMode {
    /// Standard creature death ("dies"); non-creature self allowed for `or_self()` nontoken-creature patterns.
    #[default]
    Creature,
    /// Any permanent put into a graveyard from the battlefield regardless of creature type.
    Permanent,
    /// Creature put into the ability controller's graveyard from the battlefield.
    ToControllerGraveyard,
    /// Creature dealt damage by the source earlier this turn dies.
    DamagedBySource,
    /// Creature dealt damage earlier this turn by the permanent the source Aura or Equipment is attached to dies.
    DamagedByAttachedHost,
    /// Death trigger granted by paying blitz.
    Blitz,
    /// Permanent put into a graveyard or command zone from the battlefield.
    OrCommandZone,
    /// Permanent haunted by this exiled card dies (CR 702.55b/c).
    HauntedCreature,
    /// Card matching `subject` is put into the command zone from anywhere (Myth Unbound).
    CommandZoneFromAnywhere,
    /// Permanent matching `subject` is destroyed (put into a graveyard from the battlefield by destruction).
    Destroyed,
    /// Permanent matching `subject` is destroyed by a spell or ability an opponent controls (Karmic Justice).
    DestroyedByOpponentSpellOrAbility,
}

/// Player scope for step and spell-cast triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerPlayerScope {
    Relation(PlayerRelation),
    EnchantedPlayer,
    /// Controller of the permanent to which the source Aura or Equipment is attached.
    AttachedHostController,
    /// The player who is currently the monarch.
    Monarch,
    /// The player chosen for this permanent (for example, "As ~ enters, choose a player").
    ChosenPlayer,
    /// The designated PvE Challenge Deck opponent seat.
    ChallengeDeck,
    /// A specific player bound when a delayed trigger is scheduled (`None` before scheduling, `Some(seat)` once bound).
    Specific(Option<crate::priority::SeatId>),
    /// Owner of a card exiled by this permanent (`linked_exiles`, e.g. GO TO JAIL).
    ExiledCardOwner,
    /// Plural opponents' team step (`At the beginning of your opponents' end step`),
    /// which matches opponents' shared turns once for the team rather than once per opponent.
    OpponentsTeam,
}

/// Attack-declaration matching mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackTriggerMode {
    /// Trigger once per matching declared attacker.
    Individual { capture_defender: bool },
    /// First time this incarnation attacks this turn.
    FirstThisTurn { highest_life: bool },
    /// Source attacks alongside at least `u8` other attackers.
    WithAtLeastOthers(u8),
    /// Source attacks the player with the most life (or tied).
    HighestLifeDefender,
    /// Source attacks alongside a creature you control with greater power (Training).
    WithStrongerCreature,
    /// Exactly one creature declared as an attacker by controller (Exalted / attacks alone).
    Alone,
    /// Exactly one creature declared as an attacker by controller, attacking a player directly.
    AloneAtPlayer,
    /// One or more controlled creatures of `CreatureTypeId` attack (captures group).
    GroupSubtype(CreatureTypeId),
    /// Controller attacks with creatures of total power at least `u16`.
    GroupTotalPowerAtLeast(u16),
    /// At least `minimum` creatures controlled by an opponent attack controller
    /// (optionally including planeswalkers controlled by controller when `include_planeswalkers`).
    OpponentsAtController {
        minimum: u8,
        include_planeswalkers: bool,
    },
    /// A creature attacks controller or a planeswalker they control.
    AtControllerOrPlaneswalker,
    /// One or more creatures attack an opponent or their planeswalker (cohorts by attacked target).
    AtOpponentOrPlaneswalker,
    /// Controller attacks a player with one or more equipped creatures (cohorts by defending player).
    EquippedAtPlayer,
    /// A matching creature attacks the ability controller directly (not a planeswalker).
    AtController,
    /// A matching creature attacks an opponent of the ability controller directly.
    AtOpponent,
    /// A matching creature attacks any player other than the ability controller directly (includes teammates).
    AtOtherPlayer,
    /// A matching creature attacks any player directly.
    AtPlayer,
    /// A matching creature attacks a planeswalker.
    AtPlaneswalker,
    /// A matching creature attacks the enchanted player.
    AtEnchantedPlayer,
    /// A matching creature attacks the enchanted player or a planeswalker they control.
    AtEnchantedPlayerOrPlaneswalker,
    /// At least `u8` matching creatures attack together in a single attack declaration.
    GroupAtLeast(u8),
    /// At least `u8` matching creatures attack a player in a single attack declaration.
    GroupAtLeastAtPlayer(u8),
    /// At least `u8` matching creatures attack the ability controller directly in a single attack declaration.
    GroupAtLeastAtController(u8),
    /// A matching creature attacks the player who is currently the monarch.
    AtMonarch,
    /// A matching creature attacks the player who currently has the initiative.
    AtInitiative,
    /// A matching creature attacks the player chosen for the source permanent/scheme (`entry_player_choices`).
    AtChosenPlayer,
    /// Subject attacks a player alongside at least `min_others` other attackers matching
    /// `other_filter` that attack either the same player (`same_target == true`) or different
    /// players (`same_target == false`).
    WithOthersTargetRelation {
        min_others: u8,
        same_target: bool,
        other_filter: super::SpellTargetObjectFilter,
    },
    /// At least `min_count` matching creatures attack together in a single attacking band (CR 702.22).
    Band { min_count: u8 },
}

/// Block-declaration matching mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockTriggerKind {
    BecomesBlocked {
        capture_defender: bool,
    },
    Unblocked,
    Blocks,
    BlocksOrBecomesBlocked,
    /// Once per blocker blocking `subject`.
    BlockedByEach {
        without_flanking_only: bool,
    },
    /// Once per creature blocking or blocked by `subject`.
    BlocksOrBlockedByEach {
        required_subtype: Option<CreatureTypeId>,
    },
    /// Once per blocker matching `ObjectFilter` blocking `subject`.
    BlockedByMatching(Box<ObjectFilter>),
    /// Once per attacker matching `ObjectFilter` blocked by `subject`.
    BlocksMatching(Box<ObjectFilter>),
    /// `subject` becomes blocked by at least `min_count` creatures (optionally matching `blocker_filter`).
    BlockedByAtLeast {
        min_count: u8,
        blocker_filter: Option<Box<ObjectFilter>>,
    },
    /// `subject` blocks at least `min_count` creatures (optionally matching `attacker_filter`).
    BlocksAtLeast {
        min_count: u8,
        attacker_filter: Option<Box<ObjectFilter>>,
    },
    /// `subject` blocks or becomes blocked by a creature matching `ObjectFilter`.
    BlocksOrBlockedByMatching(Box<ObjectFilter>),
}

/// Damage recipient predicate on a `DealsDamage` trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageTriggerRecipient {
    /// Any damage recipient (player, creature, planeswalker, or battle).
    Any,
    AnyPlayer,
    Opponent,
    /// Any player other than the ability controller (includes teammates in team formats).
    OtherPlayer,
    Controller,
    EnchantedPlayer,
    /// Permanent that the trigger source (Aura/Equipment) is attached to.
    AttachedPermanent,
    /// The PvE Challenge Deck / Boss team (`challenge_deck_seat`).
    ChallengeDeck,
    /// Any player on the PvE Hero team (any seat != `challenge_deck_seat`).
    ChallengeHeroes,
    PlayerOrPlaneswalker,
    OpponentOrPlaneswalker,
    ControllerOrPlaneswalker,
    Creature,
    Planeswalker,
    Battle,
    SelfObject,
    PlayerOrBattle,
    PlaneswalkerOrBattle,
    OpponentOrBattle,
    PlayerPlaneswalkerOrBattle,
    /// Any permanent matching `ObjectFilter` (for example, a non-Wall creature or white creature you control).
    MatchingObject(ObjectFilter),
    /// Either the ability's controller or any permanent matching `ObjectFilter`.
    ControllerOrMatchingPermanent(ObjectFilter),
    /// The owner of the damage source (for example, "deals combat damage to its owner").
    SourceOwner,
    /// The player who cast/controlled the spell or ability that granted this triggered ability.
    /// Lowered as `Grantor(None)` and bound to `Grantor(Some(controller))` when materialized.
    Grantor(Option<crate::priority::SeatId>),
    /// A target of the damage-dealing spell on the stack (for example, Imodane, the Pyrohammer:
    /// "Whenever an instant or sorcery spell you control that targets only a single creature deals
    /// damage to that creature").
    TargetOfSource,
}

/// Counter-change trigger kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterTriggerKind {
    /// One or more +1/+1 counters placed on `subject`.
    PlusOnePlaced { by_controller_only: bool },
    /// One or more counters of `kind` (or any counter if `None`) placed or removed on `subject`.
    CounterChanged {
        kind: Option<CounterKind>,
        added: bool,
        by_controller_only: bool,
    },
    /// Last defense counter removed from source battle.
    LastDefenseRemoved,
    /// Last counter of `kind` (or any kind if `None`) removed from `subject`.
    LastCounterRemoved(Option<CounterKind>),
    /// Lore counter count crossed chapter `u8` on source Saga.
    SagaChapter(u8),
    /// Triggers when placing `kind` counters crosses `threshold`.
    NthCounterPlaced { kind: CounterKind, threshold: u8 },
}

/// State-triggered ability threshold (CR 603.8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateThresholdKind {
    SourceCounters {
        kind: CounterKind,
        comparison: Comparison,
        amount: u16,
    },
    ControlledSubtype {
        subtype: CreatureTypeId,
        minimum: u16,
    },
    /// General world-evaluable state-trigger condition (CR 603.8).
    Eval(Box<super::ResolutionCondition>),
    /// At least `min_count` battlefield permanents matching `filter` have names starting
    /// with the same ASCII letter (case-insensitive, CR 603.8).
    SharedStartingLetter {
        min_count: u8,
        filter: Box<ObjectFilter>,
    },
}

/// Filter predicate on [`PlayerTriggerAction::RolledDie`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DieRollTriggerFilter {
    /// Die roll equals this exact result (e.g., natural 20 for Critical Hit).
    Exact(u16),
    /// Die roll is at least this result (`result >= n`, e.g., "roll a 5 or higher on a die").
    AtLeast(u16),
    /// Die roll equals `value` on a die with exactly `sides` sides (e.g., 6 on a d6 for Chicken à la King).
    ExactWithSides { value: u16, sides: u16 },
    /// Die roll equals the die's highest natural result (`result == sides`, e.g., Netherese Puzzle-Ward).
    HighestNatural,
    /// The Nth die rolled by that player this turn (e.g., third die for Resolute Veggiesaur).
    NthThisTurn(u16),
}

/// Player-scoped action trigger.
// PlayerTriggerAction is intentionally Copy and zero-allocation; Sacrificed holds ObjectFilter inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerTriggerAction {
    Sacrificed(ObjectFilter),
    Discarded,
    /// Player discarded a card matching `ObjectFilter`.
    DiscardedMatching(ObjectFilter),
    /// A spell or ability an opponent controls caused the player to discard a card (optionally matching `ObjectFilter`).
    DiscardedByOpponent(Option<ObjectFilter>),
    Cycled {
        self_only: bool,
    },
    TokenCreated,
    DrewCard {
        nth_each_turn: Option<NonZeroU16>,
    },
    /// Player drew a card matching `ObjectFilter`.
    DrewMatchingCard(ObjectFilter),
    Scried,
    Surveilled,
    ArtifactTappedForMana,
    /// Any battlefield permanent matching `ObjectFilter` was tapped for mana.
    PermanentTappedForMana(ObjectFilter),
    SagaFinalChapterResolved,
    /// Player targeted an opponent, anything an opponent controls, or a card in an opponent's graveyard (CR 700.13).
    CommittedCrime,
    /// Player chose one or more targets for a spell or ability (CR 115.1, e.g. Psychic Battle).
    ChoseTargets,
    LandPlayed,
    /// Player played a land matching `ObjectFilter`.
    LandPlayedFiltered {
        filter: ObjectFilter,
        from_zone: TriggerFromZone,
    },
    /// Player drew a card other than the first card they draw in each of their draw steps.
    DrewCardExceptFirstInDrawStep,
    Proliferated,
    Explored,
    ShuffledLibrary,
    SearchedLibrary,
    FlippedCoin {
        won: Option<bool>,
    },
    RolledDie {
        filter: Option<DieRollTriggerFilter>,
    },
    BecameMonarch,
    GainedEnergy,
    SpellCountered,
    Investigated,
    Connived,
    Foraged,
    CollectedEvidence,
    Foretold,
    Saddled,
    Exerted,
    Plotted,
    Clashed,
    Exhausted,
    Evolved,
    RingTemptsYou,
    Expend(u16),
    Populated,
    Discovered,
    Ventured,
    CompletedDungeon,
    ManifestedDread,
    PaidLife,
    GaveGift,
    WonClash,
    /// Player copied a spell or ability (optionally restricted by `SpellFilter`).
    CopiedSpellOrAbility(Option<SpellFilter>),
    Enlisted,
    Trained,
    KickedSpell,
    ScryToBottom,
    Waterbended,
    /// Players finish voting (CR 701.32).
    FinishedVoting,
    /// A spell cast by `player` is countered.
    OwnSpellCountered,
    /// This spell itself is countered or fails to resolve due to illegal targets (e.g. Trial and Error).
    SelfSpellCounteredOrFizzled,
    /// Player earthbends a land.
    Earthbent,
    /// Player firebends (CR 702.189).
    Firebended,
    /// Player airbends one or more objects (CR 701.66).
    Airbended,
    /// Player created one or more tokens matching `ObjectFilter`.
    TokenCreatedFiltered(Box<ObjectFilter>),
    /// Player discarded one or more cards at random in a single batch (CR 603.2c).
    DiscardedAtRandom,
    /// Player selected one or more targets at random (CR 603.2c).
    SelectedTargetsAtRandom,
    /// Player chose one or more modes at random (CR 603.2c).
    ChoseModesAtRandom,
    /// Player flipped one or more coins in a single batch (CR 603.2c).
    FlippedOneOrMoreCoins,
    /// Player rolled one or more dice in a single batch (CR 603.2c).
    RolledOneOrMoreDice,
    /// Player opened an Attraction from their Attraction deck (CR 701.49).
    OpenedAttraction,
    /// Player visited an Attraction they control (CR 701.49a).
    VisitedAttraction,
    /// Player rolled a six-sided die to visit their Attractions (CR 701.49a).
    RolledToVisitAttractions,
    /// Player claimed the prize of an Attraction (Unfinity CR 701.51).
    ClaimedAttractionPrize,
    /// Player planeswalked to a new plane or phenomenon (CR 901.8 / 901.14).
    Planeswalked,
    /// Player rolled the planar die (CR 901.9). When `blank_only` is true, matches only blank results.
    RolledPlanarDie {
        blank_only: bool,
    },
    /// Player set a scheme in motion (CR 701.25 / CR 904.8).
    /// When `non_ongoing_only` is true, matches only non-ongoing schemes.
    SetSchemeInMotion {
        non_ongoing_only: bool,
    },
    /// A player took the initiative (CR 725).
    TookInitiative,
    /// Player assembled a Contraption (CR 701.39).
    AssembledContraption,
    /// Player cranked a Contraption (CR 701.39).
    CrankedContraption,
    /// Player cranked one or more Contraptions in a single cranking batch (CR 701.39 / 603.2c).
    CrankedOneOrMoreContraptions,
}

/// Status or physical-transition trigger on a permanent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTriggerKind {
    BecomesTapped,
    /// A player matching `PlayerRelation` taps a permanent matching `subject`.
    PlayerTaps(PlayerRelation),
    BecomesUntapped,
    TurnsFaceUp,
    Transforms,
    Phased {
        out: bool,
    },
    Mutated,
    Crewed,
    /// Mount becomes saddled (CR 702.171).
    Saddled,
    Exerted,
    Explored,
    ExploredCard {
        land: bool,
    },
    Regenerated,
    ClassLevelReached(u8),
    CaseSolved,
    BecomesMonstrous,
    /// Permanent becomes renowned (CR 702.112).
    BecomesRenowned,
    /// Permanent fights another creature (CR 701.12).
    Fought,
    /// Player matching `PlayerRelation` loses control of `subject` (controller changes or leaves battlefield).
    LostControl(PlayerRelation),
    /// Player matching `PlayerRelation` gains control of `subject` from another player (Risky Move).
    GainedControl(PlayerRelation),
    /// Equipment or Aura becomes unattached from a permanent.
    BecomesUnattached,
    /// Permanent evolves (CR 702.100a: puts a +1/+1 counter on itself with its evolve ability).
    Evolves,
    /// Card becomes plotted (CR 702.170).
    BecomesPlotted,
    /// Creature enlists another creature (CR 702.154).
    Enlisted,
    /// Creature trains (CR 702.149b: puts a +1/+1 counter on itself with its training ability).
    Trained,
    /// Creature mentors another creature (CR 702.134).
    Mentored,
    /// Creature is chosen as a player's Ring-bearer (CR 701.52a).
    ChosenAsRingBearer,
    /// Permanent is exiled as the direct result of the trigger source's champion ability (CR 702.72b).
    Championed,
}

/// Keyword cost family tracked by [`TriggerKeywordEvent::KeywordCostOutcome`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeywordCostKind {
    Echo,
    CumulativeUpkeep,
    Craft,
}

/// Event kind that caused a triggered ability to trigger (CR 603.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggeredAbilityCause {
    Entering,
    Attacking,
    TurningFaceUp,
}

/// Keyword-owned trigger event with specialized rules semantics.
// TriggerKeywordEvent is Copy and embedded inside TriggerEvent, which already holds ObjectFilter inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKeywordEvent {
    Upkeep(UpkeepKeyword),
    /// An upkeep keyword cost (echo or cumulative upkeep) on the source was paid or not paid.
    UpkeepOutcome {
        keyword: UpkeepKeyword,
        paid: bool,
    },
    /// A permanent entering, attacking, or turning face up causes a triggered ability to trigger
    /// (e.g. Strict Proctor, Aboleth Spawn, Firebender Ascension).
    TriggeredAbilityCausedBy {
        cause: TriggeredAbilityCause,
        permanent_filter: ObjectFilter,
        self_ability_only: bool,
    },
    Counter(CounterKeyword),
    Soulbond {
        entrant_only: bool,
    },
    Evolve,
    Graft,
    Increment,
    /// Instant or sorcery card with haunt is put into a graveyard after resolving (CR 702.55a).
    HauntSpellResolved,
    /// Keyword cost on this object was paid (`paid: true`) or not paid (`paid: false`).
    KeywordCostOutcome {
        keyword: KeywordCostKind,
        paid: bool,
    },
    /// Damage that would be dealt to a player matching `target` is prevented (CR 615).
    DamagePrevented {
        target: PlayerRelation,
    },
}

/// Planechase planar trigger event (207 real-paper Planes and Phenomena).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanarTriggerEvent {
    PlaneswalkToSelf,
    PlaneswalkAwayFromSelf,
    ChaosEnsues,
    EncounterPhenomenon,
}

/// Kind filter for `TriggerEvent::AbilityActivated`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActivatedAbilityKindFilter {
    /// Any non-mana activated ability.
    #[default]
    Any,
    /// A planeswalker loyalty ability (CR 606).
    Loyalty,
    /// An activated ability that does not have `{T}` in its activation cost.
    WithoutTapCost,
    /// An activated ability that has `{T}` in its activation cost (optionally excluding mana abilities, e.g. Imprison).
    WithTapCost { non_mana_only: bool },
    /// A boast activated ability (CR 702.142).
    Boast,
    /// A ninjutsu or commander ninjutsu activated ability (CR 702.49).
    Ninjutsu,
    /// A power-up activated ability (CR 702.193).
    PowerUp,
    /// A non-mana exhaust activated ability (CR 702.180).
    Exhaust,
    /// An eternalize or embalm activated ability (CR 702.128 / 702.129).
    EternalizeOrEmbalm,
    /// An equip activated ability (CR 702.6).
    Equip,
    /// An unearth activated ability (CR 702.84).
    Unearth,
    /// An encore activated ability (CR 702.141).
    Encore,
    /// An outlast activated ability (CR 702.107).
    Outlast,
    /// A mana ability that resolved and produced mana (CR 605.1 / 605.3).
    ManaAbility,
    /// An activated ability whose activation cost contains `{X}` or X in a cost (e.g. Unbound Flourishing).
    HasXInCost,
    /// An activated ability whose activation cost specifically contains a `{X}` mana symbol (e.g. Glava, Five-Advents Mage).
    HasXManaInCost,
}

/// Kind of stack object targeting the subject in `TriggerEvent::Targeted` / `PlayerTargeted`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TargetSourceKind {
    /// Any spell or ability.
    #[default]
    Any,
    /// Any spell (not an ability).
    SpellOnly,
    /// An instant or sorcery spell.
    InstantOrSorcery,
    /// An activated or triggered ability (not a spell).
    AbilityOnly,
    /// An Aura spell.
    AuraSpell,
    /// A backup triggered ability (CR 702.165).
    BackupAbility,
}

/// Core orthogonal trigger event replacing the flat 135-variant `OrdinaryCondition` enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerEvent {
    Enters {
        subject: ObjectFilter,
        from_zone: TriggerFromZone,
        cast_origin: Option<CastEntryKind>,
        attached_to_creature: bool,
    },
    LeavesBattlefield {
        subject: ObjectFilter,
    },
    /// A permanent matching `subject` leaves the battlefield without dying (destination is not a graveyard).
    LeavesBattlefieldWithoutDying {
        subject: ObjectFilter,
    },
    Dies {
        subject: ObjectFilter,
        mode: DiesTriggerMode,
    },
    PutIntoGraveyard {
        subject: ObjectFilter,
        player: PlayerRelation,
        from_library: bool,
        own_turn_only: bool,
        /// When true, ignores objects dying from the battlefield (`from anywhere other than the battlefield`).
        exclude_battlefield: bool,
    },
    /// An object matching `subject` is put into exile (optionally restricted to `from_zone`).
    Exiled {
        subject: ObjectFilter,
        from_zone: TriggerFromZone,
        /// When true, only matches exiles caused by a spell or ability controlled by the trigger's controller.
        by_controller_spell_or_ability: bool,
    },
    /// An object matching `subject` is returned/put into a player's hand from `from_zone`.
    ReturnedToHand {
        subject: ObjectFilter,
        from_zone: TriggerFromZone,
    },
    /// A card matching `subject` leaves a player's graveyard.
    LeavesGraveyard {
        subject: ObjectFilter,
        player: PlayerRelation,
    },
    StepBegan {
        step: Step,
        player: TriggerPlayerScope,
    },
    SpellCast {
        caster: TriggerPlayerScope,
        filter: SpellFilter,
        self_cast: bool,
        include_copy: bool,
        min_mana_value: Option<u16>,
    },
    Attacks {
        subject: ObjectFilter,
        mode: AttackTriggerMode,
    },
    BlocksOrBlocked {
        subject: ObjectFilter,
        kind: BlockTriggerKind,
    },
    DealsDamage {
        source: ObjectFilter,
        recipient: DamageTriggerRecipient,
        combat_only: bool,
    },
    /// Noncombat damage dealt by `source` to `recipient`.
    DealsNoncombatDamage {
        source: ObjectFilter,
        recipient: DamageTriggerRecipient,
    },
    /// An activated ability of a permanent matching `source_filter` is activated by `player`.
    AbilityActivated {
        player: PlayerRelation,
        source_filter: ObjectFilter,
        kind: ActivatedAbilityKindFilter,
    },
    /// A spell and/or ability is put onto the stack (CR 405, e.g. Grip of Chaos).
    PutOnStack {
        include_spells: bool,
        include_abilities: bool,
        single_target_only: bool,
    },
    /// An Aura or Equipment matching `subject` becomes attached to a permanent or player (optionally matching `target_filter`).
    BecomesAttached {
        subject: ObjectFilter,
        target_filter: Option<ObjectFilter>,
    },
    /// An object matching `subject` is put into a library.
    PutIntoLibrary {
        subject: ObjectFilter,
    },
    /// A creature matching `subject` exploits a creature (CR 702.110).
    Exploits {
        subject: ObjectFilter,
    },
    /// Day becomes night or night becomes day (CR 730.2).
    DayNightChanged,
    DealtDamage {
        subject: ObjectFilter,
        linked_player: bool,
    },
    Targeted {
        subject: ObjectFilter,
        by_opponent: bool,
        source_kind: TargetSourceKind,
        source_filter: Option<ObjectFilter>,
        only_target: bool,
    },
    /// A permanent matching `subject` becomes the target of a spell or ability controlled by the ability's controller.
    TargetedByController {
        subject: ObjectFilter,
        source_kind: TargetSourceKind,
        source_filter: Option<ObjectFilter>,
        only_target: bool,
    },
    /// A player matching `player` becomes the target of a spell or ability.
    PlayerTargeted {
        player: TriggerPlayerScope,
        source_controller: Option<PlayerRelation>,
        source_kind: TargetSourceKind,
    },
    CountersChanged {
        subject: ObjectFilter,
        kind: CounterTriggerKind,
    },
    StateThreshold(StateThresholdKind),
    PlayerAction {
        player: PlayerRelation,
        action: PlayerTriggerAction,
    },
    /// Player-action trigger scoped by [`TriggerPlayerScope`] (e.g. enchanted player, monarch, attached host controller).
    ScopedPlayerAction {
        player: TriggerPlayerScope,
        action: PlayerTriggerAction,
    },
    StatusChanged {
        subject: ObjectFilter,
        kind: StatusTriggerKind,
    },
    LifeChanged {
        kind: LifeChangeKind,
        player: PlayerRelation,
        exact_amount: Option<u16>,
    },
    PlayerLosesGame(PlayerRelation),
    /// Player-loses-game trigger scoped by [`TriggerPlayerScope`] (e.g. Curse of Vengeance: enchanted player loses the game).
    ScopedPlayerLosesGame(TriggerPlayerScope),
    Keyword(TriggerKeywordEvent),
    /// Disjunction of events ("When ~ enters or attacks", compound Planechase headers, etc.).
    AnyOf(Vec<TriggerEvent>),
    /// Planechase planar events.
    Planar(PlanarTriggerEvent),
    /// Archenemy scheme set in motion.
    SchemeSetInMotion,
    /// Opt-in Tabletop Honor-System trigger for physical/social/voice Un-cards.
    ManualTabletopClaim {
        prompt: Box<str>,
        any_player_can_trigger: bool,
    },
    /// A Room door is unlocked (or becomes fully unlocked) on a permanent matching `subject` (CR 709.5).
    DoorUnlocked {
        subject: ObjectFilter,
        fully_unlocked_only: bool,
        door: Option<super::SplitHalf>,
    },
    /// Universal interactive choice event (modal, villainous choice, dilemma, vote, etc.).
    ChoiceMade {
        category: Option<crate::toolbox::ChoiceCategory>,
        player: TriggerPlayerScope,
    },
    /// A permanent matching `subject` enters the battlefield without being played as a land.
    EntersWithoutBeingPlayed {
        subject: ObjectFilter,
    },
    /// Damage threshold trigger: `source` deals at least (or exactly) `min_damage` damage to `recipient`.
    /// When `batch_by_source` is true, simultaneous damage dealt by a single source to multiple
    /// matching recipients triggers at most once per source (CR 603.2c).
    DealsAtLeastDamage {
        source: ObjectFilter,
        recipient: DamageTriggerRecipient,
        min_damage: u16,
        exact: bool,
        combat_only: Option<bool>,
        batch_by_source: bool,
    },
    /// This Attraction is visited during the visit-your-Attractions step (CR 701.49).
    AttractionVisited,
    /// This Contraption is cranked during its controller's upkeep (CR 701.39).
    ContraptionCranked,
    /// A sticker matching `kind` is put on a permanent matching `subject` by a player matching `player` (CR 123 / CR 701.51).
    PutSticker {
        player: PlayerRelation,
        kind: super::StickerKindFilter,
        subject: ObjectFilter,
    },
    /// One or more cards matching `subject` enter and/or leave the zone enchanted by this Aura (Zone of Flame).
    EnchantedZoneChanged {
        enter: bool,
        leave: bool,
        subject: ObjectFilter,
    },
    /// Counters of `kind` (or any kind when `None`) are added to (`added = true`) or removed from (`added = false`) a matching player.
    PlayerCountersChanged {
        player: TriggerPlayerScope,
        kind: Option<crate::effects::CounterKind>,
        added: bool,
    },
    /// `source` deals excess damage to `recipient` (CR 120.4a).
    DealsExcessDamage {
        source: ObjectFilter,
        recipient: DamageTriggerRecipient,
        combat_only: Option<bool>,
    },
    /// A player matching `actor` taps a permanent matching `subject`.
    PlayerTapsPermanent {
        actor: TriggerPlayerScope,
        subject: ObjectFilter,
    },
    /// A spell or ability controlled by this ability's controller causes `player` to lose life
    /// (excluding damage-induced life loss, CR 120.3a), optionally requiring an exact amount.
    LifeLossFromControllerSpellOrAbility {
        player: PlayerRelation,
        exact_amount: Option<u16>,
    },
    /// Unstable (`Surgeon General Commander`): `player` augments, enchants, or mutates a matching permanent.
    PlayerAugmentsEnchantsOrMutates {
        player: TriggerPlayerScope,
        filter: ObjectFilter,
    },
    /// Playtest (`Tax Taker`): `payer` pays a tax from an object matching `source`.
    PlayerPaysTax {
        payer: TriggerPlayerScope,
        source: Box<ObjectFilter>,
    },
    /// Playtest (`Toofer, Keeper of the Full Grip`): a spell matching `spell_filter` causes controller to gain card advantage.
    SpellCausesCardAdvantage {
        spell_filter: Box<ObjectFilter>,
    },
    /// Unhinged (`Ambiguity`): a player casts a spell that counters a spell or enters with counters.
    AmbiguitySpellPlayed,
    /// Printed numeral counter track movement (`Baron Von Count`, `Water Gun Balloon Game`).
    CounterTrackMoved {
        counter_type: Box<str>,
        from_position: Option<Box<str>>,
        to_position: Option<Box<str>>,
        player: Option<TriggerPlayerScope>,
    },
    /// Playtest (`Map to Lorthos's Temple`): `player` completes a printed checklist objective on this permanent.
    ChecklistObjectiveCompleted {
        player: TriggerPlayerScope,
    },
    /// Unstable (`Hangman`): a player guesses the secretly noted word or all of its letters.
    NotedWordGuessed,
    /// Unfinity (`Haberthrasher`): a hat sticker is put on a matching permanent.
    PutHatStickerOn {
        subject: ObjectFilter,
    },
    /// Delayed trigger when the produced mana is spent (`Second City`).
    ThatManaIsSpent,
    /// Unhinged (`Letter Bomb`): `player` draws the specific tracked card.
    DrawsSpecificCard {
        player: TriggerPlayerScope,
    },
}

impl TriggerEvent {
    /// Bind any unbound [`TriggerPlayerScope::Specific(None)`] inside this event to `seat`.
    pub fn bind_specific_player_scope(&mut self, seat: crate::priority::SeatId) {
        let bind = |scope: &mut TriggerPlayerScope| {
            if matches!(scope, TriggerPlayerScope::Specific(None)) {
                *scope = TriggerPlayerScope::Specific(Some(seat));
            }
        };
        match self {
            Self::StepBegan { player, .. }
            | Self::ScopedPlayerAction { player, .. }
            | Self::ScopedPlayerLosesGame(player)
            | Self::ChoiceMade { player, .. }
            | Self::PlayerCountersChanged { player, .. }
            | Self::PlayerAugmentsEnchantsOrMutates { player, .. }
            | Self::ChecklistObjectiveCompleted { player }
            | Self::DrawsSpecificCard { player } => bind(player),
            Self::PlayerPaysTax { payer, .. } => bind(payer),
            Self::CounterTrackMoved {
                player: Some(player),
                ..
            } => bind(player),
            Self::SpellCast { caster, .. } => bind(caster),
            Self::PlayerTapsPermanent { actor, .. } => bind(actor),
            Self::AnyOf(events) => {
                for ev in events {
                    ev.bind_specific_player_scope(seat);
                }
            }
            _ => {}
        }
    }

    /// Whether this event uses look-back-in-time (CR 603.10) source discovery.
    #[must_use]
    pub fn is_lookback(&self) -> bool {
        match self {
            Self::LeavesBattlefield { .. }
            | Self::LeavesBattlefieldWithoutDying { .. }
            | Self::Dies { .. }
            | Self::ReturnedToHand { .. }
            | Self::PutIntoLibrary { .. }
            | Self::Exiled {
                from_zone: TriggerFromZone::Battlefield,
                ..
            }
            | Self::PlayerLosesGame(_)
            | Self::ScopedPlayerLosesGame(_) => true,
            Self::StatusChanged {
                kind: StatusTriggerKind::Phased { out: true } | StatusTriggerKind::LostControl(_),
                ..
            } => true,
            Self::CountersChanged {
                kind:
                    CounterTriggerKind::PlusOnePlaced {
                        by_controller_only: true,
                    },
                ..
            } => true,
            Self::PlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(_) | PlayerTriggerAction::SagaFinalChapterResolved,
                ..
            }
            | Self::ScopedPlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(_) | PlayerTriggerAction::SagaFinalChapterResolved,
                ..
            } => true,
            Self::Keyword(TriggerKeywordEvent::Counter(k)) => k.death_return(),
            Self::Keyword(TriggerKeywordEvent::KeywordCostOutcome {
                keyword: KeywordCostKind::Craft,
                ..
            }) => true,
            Self::AnyOf(events) => events.iter().any(Self::is_lookback),
            _ => false,
        }
    }

    /// Whether this event participates in the `lookback` (`true` = before-state, `false` = after-state)
    /// trigger discovery pass. Compound `AnyOf` triggers participate in every pass needed by their sub-events.
    #[must_use]
    pub fn matches_lookback_pass(&self, lookback: bool) -> bool {
        match self {
            Self::AnyOf(events) => events.iter().any(|ev| ev.matches_lookback_pass(lookback)),
            _ => self.is_lookback() == lookback,
        }
    }

    /// Returns `true` if this trigger event (or any leaf inside `AnyOf`) satisfies `pred`.
    pub(crate) fn any_leaf(&self, pred: &mut impl FnMut(&Self) -> bool) -> bool {
        match self {
            Self::AnyOf(events) => events.iter().any(|ev| ev.any_leaf(pred)),
            other => pred(other),
        }
    }

    /// Whether this trigger event triggers solely from the activation or resolution of an
    /// activated mana ability or from mana being added to a player's mana pool (CR 605.1b).
    #[must_use]
    pub fn triggers_from_mana_ability(&self) -> bool {
        match self {
            Self::PlayerAction {
                action:
                    PlayerTriggerAction::ArtifactTappedForMana
                    | PlayerTriggerAction::PermanentTappedForMana(_),
                ..
            }
            | Self::ScopedPlayerAction {
                action:
                    PlayerTriggerAction::ArtifactTappedForMana
                    | PlayerTriggerAction::PermanentTappedForMana(_),
                ..
            }
            | Self::AbilityActivated {
                kind: ActivatedAbilityKindFilter::ManaAbility,
                ..
            } => true,
            Self::AnyOf(events) => {
                !events.is_empty() && events.iter().all(Self::triggers_from_mana_ability)
            }
            _ => false,
        }
    }

    /// Rewrite printed color words when a Layer 3 text-changing effect applies (CR 612.2).
    pub(crate) fn rewrite_color_word(
        &mut self,
        from: Option<crate::characteristics::Color>,
        to: crate::characteristics::Color,
    ) {
        match self {
            Self::Enters { subject, .. }
            | Self::LeavesBattlefield { subject }
            | Self::LeavesBattlefieldWithoutDying { subject }
            | Self::Dies { subject, .. }
            | Self::PutIntoGraveyard { subject, .. }
            | Self::Exiled { subject, .. }
            | Self::ReturnedToHand { subject, .. }
            | Self::LeavesGraveyard { subject, .. }
            | Self::DealtDamage { subject, .. }
            | Self::CountersChanged { subject, .. }
            | Self::StatusChanged { subject, .. }
            | Self::DoorUnlocked { subject, .. }
            | Self::EntersWithoutBeingPlayed { subject }
            | Self::PutSticker { subject, .. }
            | Self::EnchantedZoneChanged { subject, .. }
            | Self::PlayerTapsPermanent { subject, .. }
            | Self::PutHatStickerOn { subject }
            | Self::PutIntoLibrary { subject }
            | Self::Exploits { subject } => subject.rewrite_color_word(from, to),
            Self::PlayerAugmentsEnchantsOrMutates { filter, .. } => {
                filter.rewrite_color_word(from, to);
            }
            Self::PlayerPaysTax { source, .. } => {
                source.rewrite_color_word(from, to);
            }
            Self::SpellCausesCardAdvantage { spell_filter } => {
                spell_filter.rewrite_color_word(from, to);
            }
            Self::Targeted {
                subject,
                source_filter,
                ..
            }
            | Self::TargetedByController {
                subject,
                source_filter,
                ..
            } => {
                subject.rewrite_color_word(from, to);
                if let Some(sf) = source_filter {
                    sf.rewrite_color_word(from, to);
                }
            }
            Self::DealsDamage {
                source, recipient, ..
            }
            | Self::DealsNoncombatDamage {
                source, recipient, ..
            }
            | Self::DealsAtLeastDamage {
                source, recipient, ..
            }
            | Self::DealsExcessDamage {
                source, recipient, ..
            } => {
                source.rewrite_color_word(from, to);
                match recipient {
                    DamageTriggerRecipient::MatchingObject(f)
                    | DamageTriggerRecipient::ControllerOrMatchingPermanent(f) => {
                        f.rewrite_color_word(from, to);
                    }
                    _ => {}
                }
            }
            Self::AbilityActivated { source_filter, .. } => {
                source_filter.rewrite_color_word(from, to);
            }
            Self::BecomesAttached {
                subject,
                target_filter,
            } => {
                subject.rewrite_color_word(from, to);
                if let Some(tf) = target_filter {
                    tf.rewrite_color_word(from, to);
                }
            }
            Self::SpellCast { filter, .. } => filter.object.rewrite_color_word(from, to),
            Self::Attacks { subject, .. } => subject.rewrite_color_word(from, to),
            Self::BlocksOrBlocked { subject, kind } => {
                subject.rewrite_color_word(from, to);
                match kind {
                    BlockTriggerKind::BlockedByMatching(other)
                    | BlockTriggerKind::BlocksMatching(other)
                    | BlockTriggerKind::BlocksOrBlockedByMatching(other)
                    | BlockTriggerKind::BlockedByAtLeast {
                        blocker_filter: Some(other),
                        ..
                    }
                    | BlockTriggerKind::BlocksAtLeast {
                        attacker_filter: Some(other),
                        ..
                    } => other.rewrite_color_word(from, to),
                    _ => {}
                }
            }
            Self::PlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(filter)
                    | PlayerTriggerAction::PermanentTappedForMana(filter)
                    | PlayerTriggerAction::DiscardedMatching(filter)
                    | PlayerTriggerAction::DiscardedByOpponent(Some(filter))
                    | PlayerTriggerAction::DrewMatchingCard(filter)
                    | PlayerTriggerAction::LandPlayedFiltered { filter, .. },
                ..
            }
            | Self::ScopedPlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(filter)
                    | PlayerTriggerAction::PermanentTappedForMana(filter)
                    | PlayerTriggerAction::DiscardedMatching(filter)
                    | PlayerTriggerAction::DiscardedByOpponent(Some(filter))
                    | PlayerTriggerAction::DrewMatchingCard(filter)
                    | PlayerTriggerAction::LandPlayedFiltered { filter, .. },
                ..
            } => filter.rewrite_color_word(from, to),
            Self::AnyOf(events) => {
                for ev in events {
                    ev.rewrite_color_word(from, to);
                }
            }
            _ => {}
        }
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        let word = |kind: &mut CreatureTypeId| {
            if *kind == from {
                *kind = to;
            }
        };
        match self {
            Self::Enters { subject, .. }
            | Self::LeavesBattlefield { subject }
            | Self::LeavesBattlefieldWithoutDying { subject }
            | Self::Dies { subject, .. }
            | Self::PutIntoGraveyard { subject, .. }
            | Self::Exiled { subject, .. }
            | Self::ReturnedToHand { subject, .. }
            | Self::LeavesGraveyard { subject, .. }
            | Self::DealtDamage { subject, .. }
            | Self::CountersChanged { subject, .. }
            | Self::StatusChanged { subject, .. }
            | Self::DoorUnlocked { subject, .. }
            | Self::EntersWithoutBeingPlayed { subject }
            | Self::PutSticker { subject, .. }
            | Self::EnchantedZoneChanged { subject, .. }
            | Self::PlayerTapsPermanent { subject, .. }
            | Self::PutHatStickerOn { subject } => subject.rewrite_creature_type(from, to),
            Self::PlayerAugmentsEnchantsOrMutates { filter, .. } => {
                filter.rewrite_creature_type(from, to);
            }
            Self::PlayerPaysTax { source, .. } => {
                source.rewrite_creature_type(from, to);
            }
            Self::SpellCausesCardAdvantage { spell_filter } => {
                spell_filter.rewrite_creature_type(from, to);
            }
            Self::Targeted {
                subject,
                source_filter,
                ..
            }
            | Self::TargetedByController {
                subject,
                source_filter,
                ..
            } => {
                subject.rewrite_creature_type(from, to);
                if let Some(sf) = source_filter {
                    sf.rewrite_creature_type(from, to);
                }
            }
            Self::DealsDamage {
                source, recipient, ..
            }
            | Self::DealsNoncombatDamage {
                source, recipient, ..
            }
            | Self::DealsAtLeastDamage {
                source, recipient, ..
            }
            | Self::DealsExcessDamage {
                source, recipient, ..
            } => {
                source.rewrite_creature_type(from, to);
                match recipient {
                    DamageTriggerRecipient::MatchingObject(f)
                    | DamageTriggerRecipient::ControllerOrMatchingPermanent(f) => {
                        f.rewrite_creature_type(from, to);
                    }
                    _ => {}
                }
            }
            Self::AttractionVisited
            | Self::ContraptionCranked
            | Self::PlayerCountersChanged { .. }
            | Self::PutOnStack { .. } => {}
            Self::AbilityActivated { source_filter, .. } => {
                source_filter.rewrite_creature_type(from, to);
            }
            Self::BecomesAttached {
                subject,
                target_filter,
            } => {
                subject.rewrite_creature_type(from, to);
                if let Some(tf) = target_filter {
                    tf.rewrite_creature_type(from, to);
                }
            }
            Self::PutIntoLibrary { subject } | Self::Exploits { subject } => {
                subject.rewrite_creature_type(from, to);
            }
            Self::SpellCast { filter, .. } => filter.rewrite_creature_type(from, to),
            Self::Attacks { subject, mode } => {
                subject.rewrite_creature_type(from, to);
                match mode {
                    AttackTriggerMode::GroupSubtype(kind) => word(kind),
                    AttackTriggerMode::WithOthersTargetRelation { other_filter, .. } => {
                        if let Some(kind) = &mut other_filter.subtype {
                            word(kind);
                        }
                    }
                    _ => {}
                }
            }
            Self::BlocksOrBlocked { subject, kind } => {
                subject.rewrite_creature_type(from, to);
                match kind {
                    BlockTriggerKind::BlocksOrBlockedByEach {
                        required_subtype: Some(subtype),
                    } => word(subtype),
                    BlockTriggerKind::BlockedByMatching(other)
                    | BlockTriggerKind::BlocksMatching(other)
                    | BlockTriggerKind::BlocksOrBlockedByMatching(other)
                    | BlockTriggerKind::BlockedByAtLeast {
                        blocker_filter: Some(other),
                        ..
                    }
                    | BlockTriggerKind::BlocksAtLeast {
                        attacker_filter: Some(other),
                        ..
                    } => {
                        other.rewrite_creature_type(from, to);
                    }
                    _ => {}
                }
            }
            Self::StateThreshold(StateThresholdKind::ControlledSubtype { subtype, .. }) => {
                word(subtype);
            }
            Self::StateThreshold(StateThresholdKind::Eval(cond)) => {
                cond.rewrite_creature_type(from, to);
            }
            Self::StateThreshold(StateThresholdKind::SharedStartingLetter { filter, .. }) => {
                filter.rewrite_creature_type(from, to);
            }
            Self::PlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(filter)
                    | PlayerTriggerAction::PermanentTappedForMana(filter)
                    | PlayerTriggerAction::DiscardedMatching(filter)
                    | PlayerTriggerAction::DiscardedByOpponent(Some(filter))
                    | PlayerTriggerAction::DrewMatchingCard(filter)
                    | PlayerTriggerAction::LandPlayedFiltered { filter, .. },
                ..
            }
            | Self::ScopedPlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(filter)
                    | PlayerTriggerAction::PermanentTappedForMana(filter)
                    | PlayerTriggerAction::DiscardedMatching(filter)
                    | PlayerTriggerAction::DiscardedByOpponent(Some(filter))
                    | PlayerTriggerAction::DrewMatchingCard(filter)
                    | PlayerTriggerAction::LandPlayedFiltered { filter, .. },
                ..
            } => filter.rewrite_creature_type(from, to),
            Self::AnyOf(events) => {
                for event in events {
                    event.rewrite_creature_type(from, to);
                }
            }
            Self::Keyword(TriggerKeywordEvent::TriggeredAbilityCausedBy {
                permanent_filter,
                ..
            }) => {
                permanent_filter.rewrite_creature_type(from, to);
            }
            Self::StepBegan { .. }
            | Self::StateThreshold(StateThresholdKind::SourceCounters { .. })
            | Self::PlayerAction { .. }
            | Self::ScopedPlayerAction { .. }
            | Self::PlayerTargeted { .. }
            | Self::LifeChanged { .. }
            | Self::LifeLossFromControllerSpellOrAbility { .. }
            | Self::PlayerLosesGame(_)
            | Self::ScopedPlayerLosesGame(_)
            | Self::Keyword(_)
            | Self::Planar(_)
            | Self::DayNightChanged
            | Self::SchemeSetInMotion
            | Self::ManualTabletopClaim { .. }
            | Self::ChoiceMade { .. }
            | Self::AmbiguitySpellPlayed
            | Self::CounterTrackMoved { .. }
            | Self::ChecklistObjectiveCompleted { .. }
            | Self::NotedWordGuessed
            | Self::ThatManaIsSpent
            | Self::DrawsSpecificCard { .. } => {}
        }
    }

    /// Validate that every referenced creature subtype exists in `vocabulary`.
    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        let check = |kind: CreatureTypeId| {
            if vocabulary.label(kind).is_none() {
                Err(DefinitionError::ForeignCreatureType)
            } else {
                Ok(())
            }
        };
        match self {
            Self::Enters { subject, .. }
            | Self::LeavesBattlefield { subject }
            | Self::LeavesBattlefieldWithoutDying { subject }
            | Self::Dies { subject, .. }
            | Self::PutIntoGraveyard { subject, .. }
            | Self::Exiled { subject, .. }
            | Self::ReturnedToHand { subject, .. }
            | Self::LeavesGraveyard { subject, .. }
            | Self::DealtDamage { subject, .. }
            | Self::CountersChanged { subject, .. }
            | Self::StatusChanged { subject, .. }
            | Self::DoorUnlocked { subject, .. }
            | Self::EntersWithoutBeingPlayed { subject }
            | Self::PutSticker { subject, .. }
            | Self::EnchantedZoneChanged { subject, .. }
            | Self::PlayerTapsPermanent { subject, .. }
            | Self::PutHatStickerOn { subject } => subject.validate_vocabulary(vocabulary),
            Self::PlayerAugmentsEnchantsOrMutates { filter, .. } => {
                filter.validate_vocabulary(vocabulary)
            }
            Self::PlayerPaysTax { source, .. } => source.validate_vocabulary(vocabulary),
            Self::SpellCausesCardAdvantage { spell_filter } => {
                spell_filter.validate_vocabulary(vocabulary)
            }
            Self::Targeted {
                subject,
                source_filter,
                ..
            }
            | Self::TargetedByController {
                subject,
                source_filter,
                ..
            } => {
                subject.validate_vocabulary(vocabulary)?;
                if let Some(sf) = source_filter {
                    sf.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::DealsDamage {
                source, recipient, ..
            }
            | Self::DealsNoncombatDamage {
                source, recipient, ..
            }
            | Self::DealsAtLeastDamage {
                source, recipient, ..
            }
            | Self::DealsExcessDamage {
                source, recipient, ..
            } => {
                source.validate_vocabulary(vocabulary)?;
                match recipient {
                    DamageTriggerRecipient::MatchingObject(f)
                    | DamageTriggerRecipient::ControllerOrMatchingPermanent(f) => {
                        f.validate_vocabulary(vocabulary)?;
                    }
                    _ => {}
                }
                Ok(())
            }
            Self::AttractionVisited
            | Self::ContraptionCranked
            | Self::PlayerCountersChanged { .. }
            | Self::PutOnStack { .. } => Ok(()),
            Self::AbilityActivated { source_filter, .. } => {
                source_filter.validate_vocabulary(vocabulary)
            }
            Self::BecomesAttached {
                subject,
                target_filter,
            } => {
                subject.validate_vocabulary(vocabulary)?;
                if let Some(tf) = target_filter {
                    tf.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::PutIntoLibrary { subject } | Self::Exploits { subject } => {
                subject.validate_vocabulary(vocabulary)
            }
            Self::SpellCast { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::Attacks { subject, mode } => {
                subject.validate_vocabulary(vocabulary)?;
                match *mode {
                    AttackTriggerMode::GroupSubtype(kind) => check(kind)?,
                    AttackTriggerMode::WithOthersTargetRelation { other_filter, .. } => {
                        if let Some(kind) = other_filter.subtype {
                            check(kind)?;
                        }
                    }
                    AttackTriggerMode::Band { min_count } if min_count < 2 => {
                        return Err(DefinitionError::InvalidInstruction);
                    }
                    _ => {}
                }
                Ok(())
            }
            Self::BlocksOrBlocked { subject, kind } => {
                subject.validate_vocabulary(vocabulary)?;
                match kind {
                    BlockTriggerKind::BlocksOrBlockedByEach {
                        required_subtype: Some(subtype),
                    } => check(*subtype)?,
                    BlockTriggerKind::BlockedByMatching(other)
                    | BlockTriggerKind::BlocksMatching(other)
                    | BlockTriggerKind::BlocksOrBlockedByMatching(other)
                    | BlockTriggerKind::BlockedByAtLeast {
                        blocker_filter: Some(other),
                        ..
                    }
                    | BlockTriggerKind::BlocksAtLeast {
                        attacker_filter: Some(other),
                        ..
                    } => {
                        other.validate_vocabulary(vocabulary)?;
                    }
                    _ => {}
                }
                Ok(())
            }
            Self::StateThreshold(StateThresholdKind::ControlledSubtype { subtype, .. }) => {
                check(*subtype)
            }
            Self::StateThreshold(StateThresholdKind::Eval(cond)) => cond.validate_world(vocabulary),
            Self::StateThreshold(StateThresholdKind::SharedStartingLetter {
                min_count,
                filter,
            }) => {
                if *min_count < 2 {
                    return Err(DefinitionError::InvalidInstruction);
                }
                filter.validate_vocabulary(vocabulary)
            }
            Self::PlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(filter)
                    | PlayerTriggerAction::PermanentTappedForMana(filter)
                    | PlayerTriggerAction::DiscardedMatching(filter)
                    | PlayerTriggerAction::DiscardedByOpponent(Some(filter))
                    | PlayerTriggerAction::DrewMatchingCard(filter)
                    | PlayerTriggerAction::LandPlayedFiltered { filter, .. },
                ..
            }
            | Self::ScopedPlayerAction {
                action:
                    PlayerTriggerAction::Sacrificed(filter)
                    | PlayerTriggerAction::PermanentTappedForMana(filter)
                    | PlayerTriggerAction::DiscardedMatching(filter)
                    | PlayerTriggerAction::DiscardedByOpponent(Some(filter))
                    | PlayerTriggerAction::DrewMatchingCard(filter)
                    | PlayerTriggerAction::LandPlayedFiltered { filter, .. },
                ..
            } => filter.validate_vocabulary(vocabulary),
            Self::AnyOf(events) => {
                if events.is_empty() {
                    return Err(DefinitionError::InvalidInstruction);
                }
                for event in events {
                    event.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::Keyword(TriggerKeywordEvent::TriggeredAbilityCausedBy {
                permanent_filter,
                ..
            }) => permanent_filter.validate_vocabulary(vocabulary),
            Self::StepBegan { .. }
            | Self::StateThreshold(StateThresholdKind::SourceCounters { .. })
            | Self::PlayerAction { .. }
            | Self::ScopedPlayerAction { .. }
            | Self::PlayerTargeted { .. }
            | Self::LifeChanged { .. }
            | Self::LifeLossFromControllerSpellOrAbility { .. }
            | Self::PlayerLosesGame(_)
            | Self::ScopedPlayerLosesGame(_)
            | Self::Keyword(_)
            | Self::Planar(_)
            | Self::DayNightChanged
            | Self::SchemeSetInMotion
            | Self::ManualTabletopClaim { .. }
            | Self::ChoiceMade { .. }
            | Self::AmbiguitySpellPlayed
            | Self::CounterTrackMoved { .. }
            | Self::ChecklistObjectiveCompleted { .. }
            | Self::NotedWordGuessed
            | Self::ThatManaIsSpent
            | Self::DrawsSpecificCard { .. } => Ok(()),
        }
    }
}

/// Complete composable trigger header: event, active zone, and optional intervening-if condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerSpec {
    pub event: TriggerEvent,
    pub zone: TriggerZone,
    pub intervening_if: Option<crate::toolbox::ConditionExpr>,
    /// Whether `intervening_if` should also be automatically re-checked on resolution (CR 603.4).
    pub recheck_on_resolution: bool,
}

impl TriggerSpec {
    /// Battlefield trigger with no intervening-if condition.
    #[must_use]
    pub const fn new(event: TriggerEvent) -> Self {
        Self {
            event,
            zone: TriggerZone::Battlefield,
            intervening_if: None,
            recheck_on_resolution: false,
        }
    }

    /// Override the zone in which this trigger functions.
    #[must_use]
    pub const fn in_zone(mut self, zone: TriggerZone) -> Self {
        self.zone = zone;
        self
    }

    /// Attach a trigger-time condition (resolution re-checking is handled by body guards if needed).
    #[must_use]
    pub fn only_if(mut self, condition: crate::toolbox::ConditionExpr) -> Self {
        self.intervening_if = Some(condition);
        self
    }

    /// Attach an intervening-if condition that is also automatically re-checked on resolution (CR 603.4).
    #[must_use]
    pub fn only_if_rechecked(mut self, condition: crate::toolbox::ConditionExpr) -> Self {
        self.intervening_if = Some(condition);
        self.recheck_on_resolution = true;
        self
    }

    /// Enters-the-battlefield trigger for permanents matching `subject`.
    #[must_use]
    pub const fn enters(subject: ObjectFilter) -> Self {
        Self::new(TriggerEvent::Enters {
            subject,
            from_zone: TriggerFromZone::Any,
            cast_origin: None,
            attached_to_creature: false,
        })
    }

    /// Trigger when this permanent enters the battlefield.
    #[must_use]
    pub const fn self_enters() -> Self {
        Self::enters(ObjectFilter::self_object())
    }

    /// Leaves-the-battlefield trigger for permanents matching `subject`.
    #[must_use]
    pub const fn leaves_battlefield(subject: ObjectFilter) -> Self {
        Self::new(TriggerEvent::LeavesBattlefield { subject })
    }

    /// Creature death trigger ("dies") for objects matching `subject`.
    #[must_use]
    pub const fn dies(subject: ObjectFilter) -> Self {
        let mode = match subject {
            ObjectFilter::Clause(clause)
                if matches!(clause.source_relation, super::SourceRelation::SelfObject) =>
            {
                DiesTriggerMode::Permanent
            }
            _ => DiesTriggerMode::Creature,
        };
        Self::new(TriggerEvent::Dies { subject, mode })
    }

    /// Trigger when this permanent dies (CR 700.4).
    #[must_use]
    pub const fn self_dies() -> Self {
        Self::new(TriggerEvent::Dies {
            subject: ObjectFilter::self_object(),
            mode: DiesTriggerMode::Permanent,
        })
    }

    /// Trigger when a permanent matching `subject` becomes tapped.
    #[must_use]
    pub const fn becomes_tapped(subject: ObjectFilter) -> Self {
        Self::new(TriggerEvent::StatusChanged {
            subject,
            kind: StatusTriggerKind::BecomesTapped,
        })
    }

    /// Trigger at the beginning of `step` for `player`.
    #[must_use]
    pub const fn step_began(step: Step, player: PlayerRelation) -> Self {
        Self::new(TriggerEvent::StepBegan {
            step,
            player: TriggerPlayerScope::Relation(player),
        })
    }

    /// Trigger when `player` casts a spell matching `filter`.
    #[must_use]
    pub const fn spell_cast(player: PlayerRelation, filter: SpellFilter) -> Self {
        Self::new(TriggerEvent::SpellCast {
            caster: TriggerPlayerScope::Relation(player),
            filter,
            self_cast: false,
            include_copy: false,
            min_mana_value: None,
        })
    }

    /// Trigger on the stack when this spell is cast.
    #[must_use]
    pub const fn self_cast() -> Self {
        Self::new(TriggerEvent::SpellCast {
            caster: TriggerPlayerScope::Relation(PlayerRelation::Controller),
            filter: SpellFilter::any(),
            self_cast: true,
            include_copy: false,
            min_mana_value: None,
        })
        .in_zone(TriggerZone::Stack)
    }

    /// Trigger when this permanent attacks.
    #[must_use]
    pub const fn self_attacks() -> Self {
        Self::new(TriggerEvent::Attacks {
            subject: ObjectFilter::self_object(),
            mode: AttackTriggerMode::Individual {
                capture_defender: false,
            },
        })
    }

    /// Trigger when this permanent deals combat damage to a player.
    #[must_use]
    pub const fn self_deals_combat_damage_to_player() -> Self {
        Self::new(TriggerEvent::DealsDamage {
            source: ObjectFilter::self_object(),
            recipient: DamageTriggerRecipient::AnyPlayer,
            combat_only: true,
        })
    }

    /// Trigger when `player` gains or loses life.
    #[must_use]
    pub const fn life_changed(kind: LifeChangeKind, player: PlayerRelation) -> Self {
        Self::new(TriggerEvent::LifeChanged {
            kind,
            player,
            exact_amount: None,
        })
    }

    /// Trigger on a player action (draw, discard, sacrifice, cycle, scry, surveil, token created).
    #[must_use]
    pub const fn player_action(player: PlayerRelation, action: PlayerTriggerAction) -> Self {
        Self::new(TriggerEvent::PlayerAction { player, action })
    }

    /// Compound disjunction trigger ("When ~ enters or attacks", etc.).
    #[must_use]
    pub fn any_of(events: Vec<TriggerEvent>) -> Self {
        Self::new(TriggerEvent::AnyOf(events))
    }

    /// Keyword-owned trigger event.
    #[must_use]
    pub const fn keyword(event: TriggerKeywordEvent) -> Self {
        Self::new(TriggerEvent::Keyword(event))
    }

    /// Counter-keyword trigger (fading, vanishing, suspend, persist, undying).
    #[must_use]
    pub const fn counter_keyword(keyword: CounterKeyword) -> Self {
        Self::keyword(TriggerKeywordEvent::Counter(keyword))
    }

    /// Upkeep-keyword trigger (echo, cumulative upkeep, other-creatures upkeep).
    #[must_use]
    pub const fn upkeep_keyword(keyword: UpkeepKeyword) -> Self {
        Self::keyword(TriggerKeywordEvent::Upkeep(keyword))
    }

    /// State-triggered ability threshold (CR 603.8).
    #[must_use]
    pub fn state_threshold(kind: StateThresholdKind) -> Self {
        Self::new(TriggerEvent::StateThreshold(kind))
    }

    /// Status or physical-transition trigger on a permanent.
    #[must_use]
    pub const fn status_changed(subject: ObjectFilter, kind: StatusTriggerKind) -> Self {
        Self::new(TriggerEvent::StatusChanged { subject, kind })
    }

    /// Attack-declaration trigger.
    #[must_use]
    pub const fn attacks(subject: ObjectFilter, mode: AttackTriggerMode) -> Self {
        Self::new(TriggerEvent::Attacks { subject, mode })
    }

    /// Block-declaration trigger.
    #[must_use]
    pub const fn blocks_or_blocked(subject: ObjectFilter, kind: BlockTriggerKind) -> Self {
        Self::new(TriggerEvent::BlocksOrBlocked { subject, kind })
    }

    /// Damage-dealt trigger.
    #[must_use]
    pub const fn deals_damage(
        source: ObjectFilter,
        recipient: DamageTriggerRecipient,
        combat_only: bool,
    ) -> Self {
        Self::new(TriggerEvent::DealsDamage {
            source,
            recipient,
            combat_only,
        })
    }

    /// Counter-change trigger.
    #[must_use]
    pub const fn counters_changed(subject: ObjectFilter, kind: CounterTriggerKind) -> Self {
        Self::new(TriggerEvent::CountersChanged { subject, kind })
    }

    /// Whether every supported trigger event captures a related player participant.
    #[must_use]
    pub const fn captures_related_player(&self) -> bool {
        true
    }

    /// Whether this trigger uses look-back-in-time (CR 603.10) source discovery.
    #[must_use]
    pub fn is_lookback(&self) -> bool {
        self.event.is_lookback()
    }

    /// Whether this trigger participates in the given lookback discovery pass.
    #[must_use]
    pub fn matches_lookback_pass(&self, lookback: bool) -> bool {
        self.event.matches_lookback_pass(lookback)
    }

    /// Whether this trigger functions while its source is in `zone`.
    #[must_use]
    pub const fn functions_in_zone(&self, zone: ObjectZone) -> bool {
        self.zone.matches(zone)
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        self.event.rewrite_creature_type(from, to);
        if let Some(cond) = &mut self.intervening_if {
            cond.rewrite_creature_type(from, to);
        }
    }

    /// Rewrite printed color words when a Layer 3 text-changing effect applies (CR 612.2).
    pub(crate) fn rewrite_color_word(
        &mut self,
        from: Option<crate::characteristics::Color>,
        to: crate::characteristics::Color,
    ) {
        self.event.rewrite_color_word(from, to);
    }

    /// Validate that every referenced creature subtype exists in `vocabulary`.
    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.event.validate_vocabulary(vocabulary)?;
        if let Some(cond) = &self.intervening_if {
            cond.validate_trigger_world(vocabulary)?;
        }
        Ok(())
    }
}
