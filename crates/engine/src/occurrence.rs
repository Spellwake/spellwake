//! Transition-local semantic facts and owned ordinary-trigger captures.
//! Journals never own accepted game history or drive discovery by replay.

pub use crate::characteristics::CardType;
#[cfg(test)]
use crate::mana::ManaAbilityId;
use crate::{
    activated::ActivatedAbilityId,
    characteristics::{
        CharacteristicState, Color, ContinuousEffectId, EvaluatedCharacteristics, KeywordAbility,
        PowerToughness, PowerToughnessCounters, PrintedAbilityRoster, PrintedPowerToughness,
        PrintedText, ResolvedContinuousEffect,
    },
    checks::{CheckBoundary, CheckEventId},
    combat::{
        AssignmentOrigin, AttackDeclaration, AttackingCreature, BlockDeclaration, BlockStatus,
        BlockingCreature, CombatDamageAssignment, CombatState, Combatant, DeclarationOrigin,
    },
    damage::{
        AppliedDamage, DamageAttemptId, DamageBatchId, DamageEffectCreation, DamageKind,
        DamageMultiplication, DamageOrigin, DamageRecipient, PreventionApplication,
    },
    life::{LifeChange, LifeState},
    mana::{ManaPaymentRecord, ManaProductionRecord, ManaType},
    object_identity::{
        ControllerChange, GameObject, GameObjects, ObjectId, ObjectStatusChange, ObjectZone,
    },
    priority::SeatId,
    program::{
        AttackTriggerMode, CreatureTypeSlot, ExecutableBody, ObjectFilter, PlayerRelation,
        PlayerTriggerAction, SpellFilter, TriggerEvent, TriggerGrouping, TriggerKeywordEvent,
        TriggeredAbility, TriggeredAbilityId,
    },
    shuffle::ShuffleRecord,
    stack_window::{SpellCopyObject, StackEntryId, StackKind, StackWindow},
    targets::TargetChoice,
    turn::{TurnPosition, TurnScheduler},
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod causes;
pub use causes::{TriggerCauseKey, TriggerCauseMember, TriggerCauseSet};
mod matching;
use matching::{match_trigger_event, player_matches};

#[cfg(test)]
mod transport_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventId(u64);
impl EventId {
    pub fn sequence(self) -> u64 {
        self.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OccurrenceId {
    pub event: EventId,
    pub index: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TriggerInstanceId(u64);
impl TriggerInstanceId {
    pub fn sequence(self) -> u64 {
        self.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlacementWaveId(u64);
impl PlacementWaveId {
    pub fn sequence(self) -> u64 {
        self.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerError {
    EventIdentityExhausted,
    OccurrenceIndexExhausted,
    InstanceIdentityExhausted,
    WaveIdentityExhausted,
    EmptyEvent,
    /// An internally formed group is empty, mixed, duplicated or has a wrong key.
    InvalidTriggerCauses,
    /// A causal collection cannot be represented by addressable native storage.
    TriggerCauseCapacity,
    WrongOrderFrame,
    /// A placement-target frame differs from the exact current pending choice.
    WrongTargetFrame,
    InvalidTriggerOrder,
    /// An internally fabricated view disagrees with its evaluated roster.
    InvalidWorld,
}

/// Bounded trigger-time information from one evaluated physical cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportedAppearance {
    /// Actual casting player and whether they cast this stack incarnation from their hand.
    pub cast_origin: Option<(SeatId, bool)>,
    /// X on this exact stack incarnation, including a copy of a permanent spell.
    pub spell_x: Option<RulesInteger>,
    /// Kicker payment counts on this exact stack incarnation (e.g. Squad, Multikicker).
    pub kicker_choices: BTreeMap<usize, RulesInteger>,
    /// Current attachment host captured at the event cut.
    pub attached_to: Option<crate::targets::TargetRef>,
    /// This exact permanent has resolved a saddle ability this turn.
    pub saddled: bool,
    /// Whether this permanent was attacking at the captured cut (LKI for LTB triggers).
    pub attacking: bool,
    /// Whether this permanent was blocking at the captured cut (LKI for LTB triggers).
    pub blocking: bool,
    /// Physical owner if this object is a commander in this game.
    pub commander_owner: Option<SeatId>,
    pub object: GameObject,
    pub copiable_names: spellwake_contracts::names::ObjectNames,
    pub current_names: spellwake_contracts::names::ObjectNames,
    pub copiable_supertypes: BTreeSet<crate::program::Supertype>,
    pub current_supertypes: BTreeSet<crate::program::Supertype>,
    pub copiable_card_types: BTreeSet<CardType>,
    pub copiable_creature_subtypes: BTreeSet<CreatureTypeId>,
    pub copiable_land_subtypes: BTreeSet<crate::land::LandType>,
    pub copiable_spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
    pub copiable_artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    pub copiable_enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    pub copiable_planeswalker_subtypes: BTreeSet<crate::program::PlaneswalkerSubtype>,
    pub types: BTreeSet<CardType>,
    pub creature_subtypes: BTreeSet<CreatureTypeId>,
    pub land_subtypes: BTreeSet<crate::land::LandType>,
    pub spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
    pub artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    pub enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    pub planeswalker_subtypes: BTreeSet<crate::program::PlaneswalkerSubtype>,
    pub intrinsic_mana: BTreeSet<crate::land::BasicLandType>,
    pub colors: BTreeSet<Color>,
    pub abilities: PrintedAbilityRoster,
    /// Layer-3 printed definitions at this exact cut, including removed printed
    /// abilities; the separate roster determines which ones actually exist.
    /// Keep this owned snapshot out of line. A zone change holds two appearances,
    /// and the unoptimized trigger matcher reserves space for every match arm.
    pub printed_text: Box<PrintedText>,
    /// Surviving printed and granted keywords at this appearance.
    pub keywords: BTreeSet<KeywordAbility>,
    /// Boundary preceding the captured upkeep for an echo source. The acquired control epoch is on its physical appearance.
    pub previous_upkeep: Option<crate::object_identity::ControlEpoch>,
    pub time_counters: Option<RulesInteger>,
    pub fade_counters: Option<RulesInteger>,
    pub renowned: bool,
    /// This exact permanent has become monstrous (CR 701.31).
    pub monstrous: bool,
    /// This exact permanent is suspected (CR 701.58).
    pub suspected: bool,
    /// This exact permanent is goaded (CR 701.38).
    pub goaded: bool,
    /// This exact Case permanent is solved (CR 719.3).
    pub solved: bool,
    /// This exact permanent is prepared.
    pub prepared: bool,
    /// This exact permanent was exerted this turn (CR 701.39).
    pub exerted: bool,
    /// Persistent Alchemy intensity value at this appearance.
    pub intensity: u32,
    /// This object's copiable definition has an Adventure alternative face (CR 715).
    pub has_adventure: bool,
    pub has_x_in_cost: bool,
    pub has_phyrexian_in_cost: bool,
    pub has_toxic: bool,
    pub has_no_abilities: bool,
    pub has_non_keyword_abilities: bool,
    pub toxic_value: Option<RulesInteger>,
    /// Whether the creature had the granted evasion ability at this cut.
    pub granted_unblockable: bool,
    /// Current independent exalted grants at this cut.
    pub granted_exalted: BTreeMap<crate::characteristics::EffectInstanceKey, u16>,
    /// Ordinary triggers keyed by the effect granting each instance at this cut.
    pub granted_triggers:
        BTreeMap<crate::characteristics::EffectInstanceKey, Vec<TriggeredAbility>>,
    /// Surviving combat keyword instances indexed by the effect that granted them.
    pub granted_combat_keywords: BTreeMap<
        crate::characteristics::EffectInstanceKey,
        Vec<crate::program::CombatTriggerKeyword>,
    >,
    pub copiable_power_toughness: Option<PrintedPowerToughness>,
    pub battlefield_counters: Option<PowerToughnessCounters>,
    /// Exact map of every positive permanent counter kind on this object on the battlefield (LKI).
    pub battlefield_all_counters: Option<BTreeMap<crate::effects::CounterKind, RulesInteger>>,
    /// All counter kinds on the battlefield incarnation at the captured cut.
    pub battlefield_total_counters: Option<RulesInteger>,
    pub battlefield_marked_damage: Option<RulesInteger>,
    /// Current numeric values in this appearance's exact zone (CR 208.3).
    pub current_power_toughness: Option<PowerToughness>,
    /// Current mana value of this object in its zone (including chosen X on the stack; CR 202.3).
    pub mana_value: RulesInteger,
}
/// Owned before/after values from the same complete operation boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacteristicAppearanceChange {
    pub object: ObjectId,
    pub before: SupportedAppearance,
    pub after: SupportedAppearance,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedDamageRemoval {
    pub object: ObjectId,
    pub previous: RulesInteger,
}
impl SupportedAppearance {
    pub(crate) fn synthetic_emblem(controller: SeatId) -> Self {
        let empty = crate::program::Program::enchantment(None);
        Self {
            cast_origin: None,
            spell_x: None,
            kicker_choices: BTreeMap::new(),
            attached_to: None,
            saddled: false,
            attacking: false,
            blocking: false,
            commander_owner: None,
            object: GameObject::synthetic_emblem(controller),
            copiable_names: spellwake_contracts::names::ObjectNames::nameless(),
            current_names: spellwake_contracts::names::ObjectNames::nameless(),
            copiable_supertypes: BTreeSet::new(),
            current_supertypes: BTreeSet::new(),
            copiable_card_types: BTreeSet::new(),
            copiable_creature_subtypes: BTreeSet::new(),
            copiable_land_subtypes: BTreeSet::new(),
            copiable_spell_subtypes: BTreeSet::new(),
            copiable_artifact_subtypes: BTreeSet::new(),
            copiable_enchantment_subtypes: BTreeSet::new(),
            copiable_planeswalker_subtypes: BTreeSet::new(),
            types: BTreeSet::new(),
            creature_subtypes: BTreeSet::new(),
            land_subtypes: BTreeSet::new(),
            spell_subtypes: BTreeSet::new(),
            artifact_subtypes: BTreeSet::new(),
            enchantment_subtypes: BTreeSet::new(),
            planeswalker_subtypes: BTreeSet::new(),
            intrinsic_mana: BTreeSet::new(),
            colors: BTreeSet::new(),
            abilities: PrintedAbilityRoster::empty_emblem(ObjectId::SENTINEL),
            printed_text: Box::new(PrintedText::from_program(&empty)),
            keywords: BTreeSet::new(),
            previous_upkeep: None,
            time_counters: None,
            fade_counters: None,
            renowned: false,
            monstrous: false,
            suspected: false,
            goaded: false,
            solved: false,
            prepared: false,
            exerted: false,
            intensity: 0,
            has_adventure: false,
            has_x_in_cost: false,
            has_phyrexian_in_cost: false,
            has_toxic: false,
            has_no_abilities: false,
            has_non_keyword_abilities: false,
            toxic_value: None,
            granted_unblockable: false,
            granted_exalted: BTreeMap::new(),
            granted_triggers: BTreeMap::new(),
            granted_combat_keywords: BTreeMap::new(),
            copiable_power_toughness: None,
            battlefield_counters: None,
            battlefield_all_counters: None,
            battlefield_total_counters: None,
            battlefield_marked_damage: None,
            current_power_toughness: None,
            mana_value: 0.into(),
        }
    }
    /// CR 702.30a checks acquisition since the start of the controller's previous upkeep.
    /// If the controller has never had an upkeep yet, the intervening-if condition is false.
    pub(crate) fn echo_condition(&self) -> bool {
        self.object
            .control_epoch()
            .is_some_and(|epoch| self.previous_upkeep.is_some_and(|cut| epoch > cut))
    }
    pub fn is_creature(&self) -> bool {
        self.types.contains(&CardType::Creature)
    }
}

/// One checked physical spell at its actual completed casting cut (CR 601.2i).
/// The immutable capture survives later countering, resolution or source departure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastOccurrence {
    cast_from_graveyard: bool,
    cast_from_exile: bool,
    cast_from_hand: bool,
    cast_from_library: Option<SeatId>,
    pub(crate) ordinal_this_turn: Option<RulesInteger>,
    /// 1-based ordinal this turn among spells cast by `controller` that spent mana with each source trait.
    pub(crate) mana_trait_ordinals_this_turn: BTreeMap<crate::program::ManaSourceTrait, u32>,
    mana_value: RulesInteger,
    pub(crate) copy_source: Option<Box<crate::effects::cast_copies::CastCopySource>>,
    cast_original_object: Option<ObjectId>,
    spent_for_increment: Option<RulesInteger>,
    total_mana_spent: RulesInteger,
    entry: StackEntryId,
    controller: SeatId,
    spell: SupportedAppearance,
    /// Number of distinct targeted objects matching the triggering spell filter (e.g. Arcee, Acrobatic Coupe).
    pub(crate) matched_target_count: usize,
    /// CR 702.132 Assist: another player who spent positive mana toward this spell's generic cost.
    pub(crate) assisted_by: Option<SeatId>,
}
impl CastOccurrence {
    /// Mana value of the resulting stack spell when the cast completed.
    pub fn ordinal_this_turn(&self) -> Option<&RulesInteger> {
        self.ordinal_this_turn.as_ref()
    }
    pub fn mana_value(&self) -> &RulesInteger {
        &self.mana_value
    }
    /// Actual mana spent when an increment ability could observe this cast.
    pub fn spent_for_increment(&self) -> Option<&RulesInteger> {
        self.spent_for_increment.as_ref()
    }
    /// Total mana spent to cast this spell at cast completion (CR 601.2i).
    pub fn total_mana_spent(&self) -> &RulesInteger {
        &self.total_mana_spent
    }

    /// The actual canonical stack entry created by this cast.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// The spell's controller when casting completed, also its actual caster here.
    pub fn controller(&self) -> SeatId {
        self.controller
    }
    /// CR 702.132 Assist: another player who spent positive mana toward this spell's generic cost.
    pub fn assisted_by(&self) -> Option<SeatId> {
        self.assisted_by
    }
    /// The evaluated new stack incarnation, independently of the prior hand object.
    pub fn spell(&self) -> &SupportedAppearance {
        &self.spell
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningMovePhase {
    ReturnForMulligan,
    ChargedBottom,
    PregameBattlefield,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningShufflePhase {
    Initial,
    Mulligan,
}
/// Represented simultaneous movement requirements, distinct from destruction
/// replacements or controller choices. Further SBA families qualify separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StateBasedMoveReason {
    IllegalAura,
    ZeroToughness,
    /// A planeswalker with no loyalty counters (CR 704.5i).
    ZeroLoyalty,
    /// A battle with zero defense, after any pending Siege trigger leaves the stack.
    ZeroDefense,
    /// No active player can protect this battle (CR 310.11).
    NoBattleProtector,
    /// The final chapter has been reached and all chapter abilities have left the stack.
    CompletedSaga,
    LethalDestruction,
    DeathtouchDestruction,
    Legend,
    World,
}
impl StateBasedMoveReason {
    const fn bit(self) -> u16 {
        match self {
            Self::IllegalAura => 32,
            Self::ZeroToughness => 1,
            Self::ZeroLoyalty => 64,
            Self::ZeroDefense => 256,
            Self::NoBattleProtector => 512,
            Self::CompletedSaga => 128,
            Self::LethalDestruction => 2,
            Self::DeathtouchDestruction => 16,
            Self::Legend => 4,
            Self::World => 8,
        }
    }
}
/// Nonempty closed cause set. Only singleton construction and union are exposed;
/// the private bit representation cannot be authored as an empty/unknown wire set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateBasedMoveReasons(u16);
impl StateBasedMoveReasons {
    /// One applicable typed reason establishes the nonempty invariant.
    pub const fn new(reason: StateBasedMoveReason) -> Self {
        Self(reason.bit())
    }
    /// Whether this exact represented cause participates in the same movement.
    pub const fn contains(self, reason: StateBasedMoveReason) -> bool {
        self.0 & reason.bit() != 0
    }
    /// Stable rule-family order, independent of insertion/observation order.
    pub fn iter(self) -> impl Iterator<Item = StateBasedMoveReason> {
        [
            StateBasedMoveReason::ZeroToughness,
            StateBasedMoveReason::ZeroLoyalty,
            StateBasedMoveReason::ZeroDefense,
            StateBasedMoveReason::NoBattleProtector,
            StateBasedMoveReason::CompletedSaga,
            StateBasedMoveReason::LethalDestruction,
            StateBasedMoveReason::DeathtouchDestruction,
            StateBasedMoveReason::Legend,
            StateBasedMoveReason::World,
            StateBasedMoveReason::IllegalAura,
        ]
        .into_iter()
        .filter(move |reason| self.contains(*reason))
    }
    pub(crate) fn insert(&mut self, reason: StateBasedMoveReason) {
        self.0 |= reason.bit();
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneReason {
    /// An object is exiled when its controller has left the game (CR 800.4a, 800.4c).
    PlayerDeparture,
    CascadeExile,
    CascadeBottom,
    /// A madness trigger resolved without casting the exiled card.
    MadnessDeclined,
    Ingest {
        player: SeatId,
    },
    CommanderReturn,
    Plot,
    Foretell,
    Suspend,
    /// Companion put into hand via the CR 116.2g / 702.139a special action.
    Companion,
    DelveCost,
    /// Other graveyard card exiled while paying an escape cost.
    EscapeCost,
    AlternativeHandExileCost,
    Surveil {
        player: SeatId,
    },
    Mill {
        player: SeatId,
    },
    Opening(OpeningMovePhase),
    LandPlay,
    CastAnnouncement,
    PermanentResolution,
    ResolutionExit,
    AllTargetsIllegalExit,
    Destroyed,
    /// Exiled by a resolving instruction.
    ExiledByEffect,
    /// Exiled by a Champion ETB ability of `source` (CR 702.72b).
    Champion {
        source: ObjectId,
    },
    /// A searched card was put into its owner's hand.
    SearchToHand,
    /// A searched library card was put into its owner’s graveyard.
    SearchToGraveyard,
    /// Revealed library cards put into their owner’s graveyard.
    RevealedToGraveyard,
    PutLibraryCohortIntoGraveyard,
    /// A graveyard card moved into its owner’s library for a shuffle.
    ShuffleGraveyardIntoLibrary,
    ShuffleHandAndGraveyardIntoLibrary,
    /// A permanent moves into its owner’s library before shuffling.
    ShufflePermanentIntoLibrary,
    /// An effect put a card or token at the specified end of its owner's library.
    PutIntoOwnersLibrary(crate::program::LibraryPlacement),
    /// Previously exiled land cards move to the bottom in a random order.
    ExiledCardsToLibraryBottom,
    /// A card from a looked-at library segment moved to hand.
    LookTopToHand,
    SearchToExile,
    /// A searched library card entered the battlefield.
    SearchToBattlefield,
    /// A looked-at library card was put onto the battlefield.
    LookTopToBattlefield,
    HandToBattlefield,
    ExileToBattlefield,
    /// A real non-token card was conjured into a zone.
    Conjure,
    Manifest,
    /// A targeted creature card returned from its controller's graveyard.
    ReturnFromGraveyardToBattlefield,
    ReturnFromSacrifice,
    /// A card returned as the linked source's exile duration ended.
    ReturnFromLinkedExile,
    /// A library creature entered as its controller resolved transfigure.
    TransfigureEntry,
    /// Returned by an unearth ability on resolution.
    NinjutsuEntry,
    UnearthReturn,
    PersistReturn,
    UndyingReturn,
    /// Exiled by the delayed unearth trigger.
    UnearthExile,
    DashReturn,
    WarpExile,
    ReturnToOwnersHand,
    Countered,
    SacrificeCost,
    ExileCost,
    /// Discarded to pay a transmute activation, independent of cycling.
    TransmuteDiscard {
        player: SeatId,
    },
    /// This card was discarded to pay for a particular cycling activation.
    CycleDiscard {
        player: SeatId,
    },
    /// An affected controller's selected-object effect, distinct from payment.
    Sacrifice {
        player: SeatId,
    },
    Draw {
        player: SeatId,
    },
    Discard {
        player: SeatId,
    },
    StateBased(StateBasedMoveReasons),
    /// A disclosed actual mutation/publisher unit, never an ordinary player command.
    MechanismUnit,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneOccurrence {
    /// Other destination objects for the same single permanent departure.
    pub additional_arrivals: Vec<SupportedAppearance>,
    /// This discard was actually replaced by its own madness ability.
    pub madness: bool,
    pub before: SupportedAppearance,
    pub after: SupportedAppearance,
    pub reason: ZoneReason,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusReason {
    Effect,
    Regeneration,
    CastObjectCost,
    UntapTurn,
    ManaAbilityCost,
    ActivatedAbilityCost,
    AttackDeclaration,
    MechanismUnit,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerRelated {
    MiracleRevealed(ObjectId),
    /// Mana actually paid for the separately targeted graveyard return.
    GraveyardReturnPaid {
        mana_value: RulesInteger,
    },
    /// A nonland discard created this reflexive damage trigger.
    ReflexiveDiscardDamage {
        amount: RulesInteger,
    },
    /// A generalized CR 603.12 reflexive trigger generated during resolution.
    ReflexiveTrigger {
        chosen_x: Option<RulesInteger>,
        subject: Option<ObjectId>,
    },
    CardDrawn {
        player: SeatId,
        card: ObjectId,
    },
    /// A player lost the game.
    PlayerLost(SeatId),
    /// A die roll result captured by a die-roll or visit-Attractions trigger (CR 603.4).
    DieRollResult(u16),
    ActionAmount(RulesInteger),
    LeftGame(ObjectId),
    SagaChapter {
        number: u8,
    },
    FinalSagaChapter {
        saga: ObjectId,
        mana_value: RulesInteger,
    },
    SubtypeCombatDamage {
        creature: ObjectId,
        player: SeatId,
        attempt: DamageAttemptId,
        amount: RulesInteger,
    },
    AttachedCreatureDamaged {
        creature: ObjectId,
        attempt: DamageAttemptId,
        amount: RulesInteger,
    },
    DamageToOpponent {
        source: ObjectId,
        player: SeatId,
        attempt: DamageAttemptId,
        amount: RulesInteger,
    },
    DamageDealtToPermanent {
        recipient: ObjectId,
        attempt: DamageAttemptId,
        amount: RulesInteger,
    },
    DamageReceived {
        attempt: DamageAttemptId,
        amount: RulesInteger,
        permanent: Option<ObjectId>,
    },
    DamageSource(crate::damage::DamageSourceId),
    TargetingEntry(StackEntryId),
    /// A permanent observed as a target, bound without targeting it with the trigger.
    TargetedPermanent(ObjectId),
    CounterSource(ObjectId),
    /// Object and exact positive counter delta observed by a counter-change trigger.
    CounterDelta {
        object: ObjectId,
        delta: RulesInteger,
        kind: Option<crate::effects::CounterKind>,
    },
    StateTriggerSource(ObjectId),
    Phased(ObjectId),
    Mutated(ObjectId),
    /// Exact battlefield object from the declaration. It is not a spell or ability target.
    AttackedAlone(ObjectId),
    AttackedWithTotalPower(RulesInteger),
    DeclaredSubtypeAttackers(Vec<ObjectId>),
    /// Exact permanent that attacked, blocked, became blocked, or blocked the trigger source.
    Combatant(ObjectId),
    ManaSource(ObjectId),
    AttackGroup {
        attacked: crate::targets::TargetRef,
        creatures: Vec<ObjectId>,
    },
    CombatDamageToPlaneswalker {
        planeswalker: ObjectId,
        attempt: DamageAttemptId,
        amount: RulesInteger,
    },
    CombatDamageToPlayer {
        source: ObjectId,
        amount: RulesInteger,
        player: SeatId,
        attempt: DamageAttemptId,
    },
    LibraryAction(crate::effects::LibraryAction),
    /// Own the complete causing spell, not a later lookup or a printed-name alias.
    SpellCast(Box<CastOccurrence>),
    SpellCopied {
        entry: StackEntryId,
        card_types: BTreeSet<CardType>,
    },
    AbilityForCopy(std::sync::Arc<crate::effects::CapturedAbilityCopy>),
    TokenCreated {
        creator: SeatId,
        after: SupportedAppearance,
    },
    LifeChanged(LifeChange),
    ZoneChange {
        before: SupportedAppearance,
        after: SupportedAppearance,
    },
    StatusChange(ObjectStatusChange),
    Discard {
        player: SeatId,
        before: SupportedAppearance,
        after: SupportedAppearance,
    },
    Step {
        position: TurnPosition,
        active: SeatId,
    },
    /// A Planechase planar event observed by a planar trigger (CR 901).
    Planar {
        event: crate::program::PlanarTriggerEvent,
        plane: ObjectId,
    },
    /// An Archenemy scheme set in motion (CR 904).
    SchemeSetInMotion {
        scheme: ObjectId,
    },
    /// An individual damage occurrence from a spell copy or emblem. The separate
    /// `DamageSource` key groups by source only for once-per-source triggers.
    NonObjectDamage {
        source: crate::damage::DamageSourceId,
        attempt: DamageAttemptId,
        amount: RulesInteger,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlayerLossReason {
    /// At least 21 combat damage dealt by this same physical commander.
    CommanderCombatDamage(crate::object_identity::CardId),
    NonpositiveLife,
    TenPoisonCounters,
    FailedDraw,
    Conceded,
    Effect,
}
/// A source-attributed poison-counter result. Multiple contributions can share a simultaneous cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoisonContribution {
    pub origin: PoisonOrigin,
    pub source: crate::damage::DamageSourceId,
    pub controller: SeatId,
    pub amount: RulesInteger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoisonOrigin {
    Infect(DamageAttemptId),
    Toxic(DamageAttemptId),
    Poisonous(StackEntryId),
    Effect(StackEntryId),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryCompletion {
    Resolved,
    AllTargetsIllegal,
    /// An intervening-if trigger's condition failed immediately before resolution.
    InterveningIfFalse,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawOrigin {
    Opening,
    Turn {
        position: TurnPosition,
    },
    Instruction {
        entry: StackEntryId,
        instruction: usize,
    },
    MechanismUnit,
}
/// Family/context identity is typed; arbitrary strings cannot subscribe as triggers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventCause {
    TurnFaceUp {
        actor: SeatId,
        source: ObjectId,
        payment: crate::mana::ManaPayment,
    },
    /// Face-up special action paid from hand without creating a stack entry.
    Foretell {
        actor: SeatId,
        source: ObjectId,
        payment: crate::mana::ManaPayment,
    },
    Suspend {
        actor: SeatId,
        source: ObjectId,
        payment: crate::mana::ManaPayment,
    },
    /// CR 103.2b / 702.139a: Reveal a companion card from outside the game.
    RevealCompanion {
        actor: SeatId,
        card: ObjectId,
    },
    /// CR 116.2g / 702.139a: Pay {3} to put a revealed companion into hand.
    CompanionToHand {
        actor: SeatId,
        source: ObjectId,
        payment: crate::mana::ManaPayment,
    },
    EncounterEnded {
        actor: SeatId,
    },
    RollPlanarDie {
        actor: SeatId,
    },
    DiscardSpecialAction {
        actor: SeatId,
        source: ObjectId,
    },
    Plot {
        actor: SeatId,
        source: ObjectId,
        payment: crate::mana::ManaPayment,
    },
    TriggerTargetsBound {
        entry: StackEntryId,
    },
    /// Other graveyard cards exiled together as one escape cost.
    EscapePayment {
        entry: StackEntryId,
    },
    /// One selected object contributed to the cost of the identified spell.
    CastLifePayment {
        entry: StackEntryId,
    },
    CastObjectPayment {
        entry: StackEntryId,
        resource: crate::mana::CastResource,
    },
    OpeningShuffle {
        player: SeatId,
        phase: OpeningShufflePhase,
    },
    Draw {
        player: SeatId,
        origin: DrawOrigin,
    },
    OpeningCardsMoved {
        phase: OpeningMovePhase,
        cohort: Vec<SeatId>,
    },
    LandPlay {
        actor: SeatId,
    },
    CastAnnouncement {
        entry: StackEntryId,
    },
    CastCompleted {
        entry: StackEntryId,
    },
    ActivatedAbilityCost {
        entry: StackEntryId,
        ability: ActivatedAbilityId,
    },
    ActivatedAbilityCompleted {
        entry: StackEntryId,
        ability: ActivatedAbilityId,
    },
    ManaAbilityCost {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    },
    ManaAbilityActivated {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    },
    ManaProduced {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    },
    ManaDebited {
        entry: StackEntryId,
    },
    Instruction {
        entry: StackEntryId,
        instruction: usize,
    },
    CounterSpell {
        entry: StackEntryId,
        instruction: usize,
        target: StackEntryId,
    },
    ResolutionCompleted {
        entry: StackEntryId,
        completion: EntryCompletion,
    },
    UntapTurn {
        active: SeatId,
    },
    CleanupDiscard {
        event: CheckEventId,
        boundary: CheckBoundary,
    },
    CleanupCharacteristics {
        position: TurnPosition,
    },
    StateBasedActions {
        event: CheckEventId,
        boundary: CheckBoundary,
    },
    /// Immediate CR 800.4a consequences, following any checked player losses.
    PlayerDeparture,
    DamageAdjusted {
        batch: DamageBatchId,
    },
    DamageDealt {
        batch: DamageBatchId,
    },
    DamageResults {
        batch: DamageBatchId,
    },
    AttackCostPaid {
        position: TurnPosition,
        player: SeatId,
    },
    AttackTaps {
        position: TurnPosition,
        actor: SeatId,
    },
    AttackersDeclared {
        position: TurnPosition,
        actor: SeatId,
    },
    BlockersDeclared {
        position: TurnPosition,
        actor: SeatId,
    },
    CombatDamageAssigned {
        position: TurnPosition,
        actor: SeatId,
        origin: AssignmentOrigin,
    },
    CombatEnded {
        position: TurnPosition,
    },
    ManaPoolsEmptied {
        ended: TurnPosition,
    },
    /// The scheduler passed departed seats before opening the next actual turn.
    TurnOrderAdvanced {
        position: TurnPosition,
    },
    StepBegan {
        position: TurnPosition,
    },
    MechanismUnit,
}
/// One canonical occurrence. Overlapping move properties share its one identity.
// `KeywordActionPerformed` holds `PlayerTriggerAction` inline matching `ObjectFilter` value semantics.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RulesOccurrence {
    /// A scheduled turn of a departed player would have started (CR 800.4k, 800.4m).
    TurnsSkipped {
        players: BTreeSet<SeatId>,
        expired_effects: Vec<ContinuousEffectId>,
    },
    /// A visible permanent left the game without moving to another zone.
    PermanentLeftGame {
        before: Box<SupportedAppearance>,
    },
    /// Result of a fair rules-engine coin flip for the resolving player.
    CoinFlipped {
        player: SeatId,
        won: bool,
    },
    /// A public vote for one exact card during a resolving spell or ability.
    CardVoteCast {
        player: SeatId,
        object: ObjectId,
    },
    GraveyardReturnPaid {
        source: Box<SupportedAppearance>,
        controller: SeatId,
        mana_value: RulesInteger,
    },
    StackExiledToEndTurn {
        entries: Vec<StackEntryId>,
    },
    /// A qualifying discard generated a separately targeted reflexive trigger.
    ReflexiveDiscardDamage {
        source: Box<SupportedAppearance>,
        controller: SeatId,
        amount: RulesInteger,
    },
    /// A generalized CR 603.12 reflexive trigger created during ability/spell resolution.
    ReflexiveTrigger {
        source: Box<SupportedAppearance>,
        controller: SeatId,
        body: Box<ExecutableBody>,
        chosen_x: Option<RulesInteger>,
        subject: Option<ObjectId>,
        related_player: Option<SeatId>,
    },
    CommanderTypeManaSpent {
        source: Box<SupportedAppearance>,
        player: SeatId,
        units: RulesInteger,
    },
    /// A mana-spend rider triggered when mana with a spend effect was spent to cast a matching spell.
    ManaSpendTriggered {
        source: Box<SupportedAppearance>,
        player: SeatId,
        body: Box<ExecutableBody>,
        stack_subject: Option<StackEntryId>,
        units: RulesInteger,
    },
    /// Mana added by a resolving effect, not a mana-ability activation.
    ManaAddedByEffect {
        entry: StackEntryId,
        player: SeatId,
        produced: BTreeMap<ManaType, RulesInteger>,
        before: BTreeMap<ManaType, RulesInteger>,
        after: BTreeMap<ManaType, RulesInteger>,
    },
    /// A persistent source-independent emblem was created in the command zone.
    Phased {
        objects: Vec<ObjectId>,
        out: bool,
    },
    Mutated {
        permanent: ObjectId,
    },
    /// A Class permanent reached the indicated level (CR 716).
    ClassLevelReached {
        object: ObjectId,
        level: u8,
    },
    /// A Case permanent became solved (CR 719).
    CaseSolved {
        object: ObjectId,
    },
    /// A permanent became monstrous (CR 701.31).
    BecameMonstrous {
        object: ObjectId,
        count: RulesInteger,
    },
    /// A Room door was unlocked (CR 709.5).
    DoorUnlocked {
        object: ObjectId,
        player: SeatId,
        half: crate::program::SplitHalf,
        fully_unlocked: bool,
    },
    /// A Planechase planar trigger event occurred (CR 901).
    PlanarEvent {
        event: crate::program::PlanarTriggerEvent,
        plane: ObjectId,
        player: SeatId,
    },
    /// A player rolled the planar die (CR 901.9).
    PlanarDieRolled {
        player: SeatId,
        outcome: crate::variants::PlanarDieOutcome,
    },
    /// A player assembled a Contraption onto the battlefield (CR 701.39).
    ContraptionAssembled {
        player: SeatId,
        contraption: ObjectId,
    },
    /// A player cranked a Contraption on their active sprocket (CR 701.39).
    ContraptionCranked {
        player: SeatId,
        contraption: ObjectId,
    },
    /// An Archenemy scheme was set in motion (CR 701.24 / 904.8).
    SchemeSetInMotion {
        scheme: ObjectId,
        archenemy: SeatId,
    },
    /// A player rolled a die (CR 706).
    DieRolled {
        player: SeatId,
        sides: u16,
        result: u16,
    },
    /// A player opened an Attraction from their Attraction deck onto the battlefield (CR 701.49).
    AttractionOpened {
        player: SeatId,
        attraction: ObjectId,
    },
    /// A player rolled a six-sided die to visit their Attractions (CR 701.49a).
    RolledToVisitAttractions {
        player: SeatId,
        result: u16,
    },
    /// A player visited an Attraction they control whose light matched the visit roll (CR 701.49a).
    AttractionVisited {
        player: SeatId,
        attraction: ObjectId,
    },
    /// A player claimed the prize of an Attraction (Unfinity CR 701.51).
    AttractionPrizeClaimed {
        player: SeatId,
        attraction: ObjectId,
    },
    /// A player put a sticker of `kind` onto `object` (CR 123 / CR 701.51).
    StickerPut {
        player: SeatId,
        object: ObjectId,
        kind: crate::toolbox::StickerKind,
    },
    /// Votes were tallied for a resolving `PlayerMutation::Vote`.
    VotesCast {
        options: Vec<String>,
        counts: Vec<u16>,
    },
    /// A prepared permanent cast a copy of its spell face and became unprepared.
    PreparedSpellCast {
        source: ObjectId,
        entry: StackEntryId,
    },
    AttackDefenderChanged {
        attacker: ObjectId,
        from: crate::targets::TargetRef,
        to: crate::targets::TargetRef,
    },
    EmblemActivated {
        entry: StackEntryId,
        emblem: crate::emblem::EmblemId,
        controller: SeatId,
    },
    EmblemCreated {
        emblem: crate::emblem::Emblem,
    },
    SpeedChanged {
        player: SeatId,
        before: u8,
        after: u8,
    },
    /// A player gained or changed the unique monarch designation.
    MonarchChanged {
        before: Option<SeatId>,
        after: Option<SeatId>,
    },
    CityBlessingGained {
        player: SeatId,
    },
    TookInitiative {
        player: SeatId,
    },
    DayNightChanged {
        before: crate::day_night::DayNight,
        after: crate::day_night::DayNight,
    },
    Transformed {
        before: Box<SupportedAppearance>,
        after: Box<SupportedAppearance>,
    },
    TurnedFaceUp {
        before: Box<SupportedAppearance>,
        after: Box<SupportedAppearance>,
        ability: usize,
        chosen_x: Option<RulesInteger>,
    },
    TurnedFaceUpByEffect {
        before: Box<SupportedAppearance>,
        after: Box<SupportedAppearance>,
    },
    FaceDownRevealed {
        object: GameObject,
    },
    /// A card revealed from a looked-at library segment.
    LibraryCardRevealed {
        object: GameObject,
    },
    /// The discover value, independent of any card found.
    Discovered {
        player: SeatId,
        value: RulesInteger,
    },
    /// The permanent explored, including when its library was empty.
    Explored {
        revealed_land: Option<bool>,
        source: GameObject,
        controller: SeatId,
    },
    /// A card revealed from hand while choosing how a permanent enters.
    HandCardRevealed {
        object: GameObject,
    },
    /// A privately offered first draw was revealed for its Miracle ability.
    MiracleRevealed {
        object: Box<SupportedAppearance>,
    },
    /// Actual object and opposing controller captured when the target was chosen.
    PermanentTargeted {
        object: ObjectId,
        entry: StackEntryId,
        controller: SeatId,
        instant_or_sorcery: bool,
    },
    /// Actual player and targeting entry captured when a player was chosen as a target.
    PlayerTargeted {
        player: SeatId,
        entry: StackEntryId,
        controller: SeatId,
        spell: bool,
        instant_or_sorcery: bool,
    },
    /// Actual spell or ability on the stack targeted by another stack entry (CR 700.13).
    StackEntryTargeted {
        target_entry: StackEntryId,
        target_controller: SeatId,
        entry: StackEntryId,
        controller: SeatId,
    },
    /// An extra turn was scheduled for this player.
    AdditionalCombatCreated,
    ExtraTurnCreated {
        player: SeatId,
    },
    RegenerationShieldCreated {
        object: ObjectId,
        entry: StackEntryId,
        instruction: usize,
    },
    PermanentRegenerated {
        object: ObjectId,
        entry: StackEntryId,
        instruction: usize,
        removed_damage: RulesInteger,
        removed_from_combat: bool,
    },
    CreaturesGoaded {
        player: SeatId,
        objects: Vec<ObjectId>,
    },
    TurnPreventionCreated {
        creator: StackEntryId,
        instruction: usize,
        controller: SeatId,
        filter: crate::damage::TurnPreventionFilter,
    },
    TurnPreventionSpecCreated {
        creator: StackEntryId,
        instruction: usize,
        controller: SeatId,
        spec: Box<crate::damage::TurnPreventionSpec>,
    },
    /// Damage prevented by a persistent source-independent emblem.
    EmblemDamagePrevented {
        emblem: crate::emblem::EmblemId,
        source: crate::damage::DamageSourceId,
        batch: crate::damage::DamageBatchId,
        stage: u64,
        recipient: crate::damage::DamageRecipient,
        allocations: Vec<crate::damage::DamageAllocation>,
    },
    StaticDamageMultiplied {
        source: ObjectId,
        batch: crate::damage::DamageBatchId,
        stage: u64,
        attempt: crate::damage::DamageAttemptId,
        before: RulesInteger,
        after: RulesInteger,
    },
    DamageReplacedWithMill {
        source: ObjectId,
        batch: crate::damage::DamageBatchId,
        stage: u64,
        player: SeatId,
        allocations: Vec<crate::damage::DamageAllocation>,
    },
    StaticDamagePrevented {
        source: ObjectId,
        batch: crate::damage::DamageBatchId,
        stage: u64,
        recipient: crate::damage::DamageRecipient,
        allocations: Vec<crate::damage::DamageAllocation>,
    },
    TurnDamagePrevented {
        creator: StackEntryId,
        instruction: usize,
        batch: crate::damage::DamageBatchId,
        stage: u64,
        recipient: crate::damage::DamageRecipient,
        allocations: Vec<crate::damage::DamageAllocation>,
    },
    /// One existing stack object acquired the final target plan after a retarget effect.
    SpellControllerChanged {
        entry: StackEntryId,
        before: SeatId,
        after: SeatId,
    },
    StackTargetsChanged {
        entry: StackEntryId,
        actor: SeatId,
        before: Vec<TargetChoice>,
        after: Vec<TargetChoice>,
        suppress_source_name: Option<String>,
    },
    /// A player chose one or more targets for a spell or ability (CR 115.1, e.g. Psychic Battle).
    TargetsChosen {
        entry: StackEntryId,
        actor: SeatId,
        suppress_source_name: Option<String>,
    },
    AbilityCountered {
        entry: StackEntryId,
    },
    /// A creature-powered activation resolved on its source.
    PowerAbilityResolved {
        source: ObjectId,
        kind: crate::activated::PowerAbility,
        contributors: Vec<ObjectId>,
        /// Actual charge counters placed by a station activation, including zero.
        charge_placed: Option<spellwake_contracts::RulesInteger>,
    },
    AttachmentChanged {
        source: ObjectId,
        before: Option<crate::targets::TargetRef>,
        after: Option<crate::targets::TargetRef>,
    },
    LibraryAction(crate::effects::LibraryAction),
    TokenCreated {
        creator: SeatId,
        after: Box<SupportedAppearance>,
    },
    TokenCeased {
        object: GameObject,
    },
    ControllerChanged(ControllerChange),
    LifeChanged(LifeChange),
    CreatureTypeChosen {
        entry: StackEntryId,
        instruction: usize,
        slot: CreatureTypeSlot,
        chooser: SeatId,
        value: spellwake_contracts::creature_types::CreatureTypeId,
    },
    ZoneChange(Box<ZoneOccurrence>),
    StatusChange {
        change: ObjectStatusChange,
        reason: StatusReason,
    },
    Shuffled(ShuffleRecord),
    FailedDraw {
        player: SeatId,
        attempts: RulesInteger,
    },
    CastCompleted(Box<CastOccurrence>),
    ActivatedAbility {
        entry: StackEntryId,
        source: GameObject,
        ability: ActivatedAbilityId,
    },
    ManaAbility {
        source: GameObject,
        ability: crate::mana::ManaAbilityRef,
        controller: SeatId,
    },
    ManaProduced {
        production: ManaProductionRecord,
        before: BTreeMap<ManaType, RulesInteger>,
        after: BTreeMap<ManaType, RulesInteger>,
    },
    /// One positive type row; all rows share the payment's single event/world.
    ManaDebited {
        payment: ManaPaymentRecord,
        mana_type: ManaType,
        amount: RulesInteger,
        before: RulesInteger,
        after: RulesInteger,
    },
    /// Unprotected mana expired while other units remained in the same pool.
    ManaExpired {
        player: SeatId,
        expired: BTreeMap<ManaType, RulesInteger>,
        remaining: BTreeMap<ManaType, RulesInteger>,
    },
    ArtifactTappedForMana {
        source: ObjectId,
        actor: SeatId,
    },
    PermanentTappedForMana {
        source: ObjectId,
        actor: SeatId,
        appearance: Box<SupportedAppearance>,
        produced_types: BTreeSet<ManaType>,
    },
    CardDrawOrdinal {
        player: SeatId,
        number: RulesInteger,
        card: ObjectId,
    },
    ManaPoolEmptied {
        player: SeatId,
        previous: BTreeMap<ManaType, RulesInteger>,
    },
    AbilityCopied {
        entry: StackEntryId,
        original: StackEntryId,
        controller: SeatId,
        targets: Vec<TargetChoice>,
    },
    CopyCreated {
        copiable_keywords: BTreeSet<KeywordAbility>,
        copiable_card_types: BTreeSet<CardType>,
        copiable_creature_subtypes: BTreeSet<CreatureTypeId>,
        copiable_spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
        copiable_artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
        copiable_enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
        copiable_names: spellwake_contracts::names::ObjectNames,
        copiable_supertypes: BTreeSet<crate::program::Supertype>,
        copiable_triggered: Vec<TriggeredAbility>,
        entry: StackEntryId,
        original: StackEntryId,
        controller: SeatId,
        targets: Vec<TargetChoice>,
    },
    /// Actual uninterrupted World membership change; never a copiable timestamp.
    WorldTenureChanged(crate::characteristics::WorldTenureChange),
    CopyMoved {
        before: SpellCopyObject,
        after: SpellCopyObject,
    },
    CopyCeased {
        copy: SpellCopyObject,
    },
    /// A resolved player acquires lasting protection from this chosen color.
    PlayerProtectionGranted {
        player: SeatId,
        color: crate::characteristics::Color,
    },
    ContinuousEffectCreated {
        effect: ResolvedContinuousEffect,
        appearances: Vec<CharacteristicAppearanceChange>,
    },
    /// Source-dependent continuous effects ended before the next game action.
    SourceControlEffectsEnded {
        effects: Vec<ContinuousEffectId>,
    },
    CleanupCharacteristics {
        expired_effects: Vec<ContinuousEffectId>,
        marks_removed: Vec<MarkedDamageRemoval>,
        appearances: Vec<CharacteristicAppearanceChange>,
    },
    CombatantsRemoved {
        participants: Vec<Combatant>,
    },
    TimeCounterRemoved {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    FadeCounterRemoved {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    AgeCounterPlaced {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    /// An upkeep keyword cost (echo or cumulative upkeep) on `object` was paid or not paid by `player`.
    UpkeepKeywordOutcome {
        object: ObjectId,
        player: SeatId,
        keyword: crate::program::UpkeepKeyword,
        paid: bool,
    },
    KeywordCostResolved {
        object: ObjectId,
        player: SeatId,
        keyword: crate::program::KeywordCostKind,
        paid: bool,
    },
    /// A triggered ability was placed onto the stack, caused by a permanent entering,
    /// attacking, or turning face up.
    TriggeredAbilityPlaced {
        entry: StackEntryId,
        ability_source: ObjectId,
        ability_controller: SeatId,
        cause: crate::program::TriggeredAbilityCause,
        causing_permanent: ObjectId,
    },
    /// Physical loyalty counters changed while paying an activated ability cost.
    PermanentCountersDoubled {
        selected: BTreeMap<crate::targets::TargetRef, BTreeSet<crate::effects::CounterKind>>,
    },
    Proliferated {
        player: SeatId,
        selected: BTreeMap<crate::targets::TargetRef, BTreeSet<crate::effects::CounterKind>>,
    },
    LoreCountersChanged {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
        exact_chapter_only: bool,
    },
    /// A state-trigger condition became eligible and has no pending instance (CR 603.8).
    CounterThresholdMet {
        object: ObjectId,
        definition: TriggeredAbilityId,
        grant: Option<crate::characteristics::EffectInstanceKey>,
        kind: crate::effects::CounterKind,
    },
    SubtypeThresholdMet {
        object: ObjectId,
        definition: TriggeredAbilityId,
        grant: Option<crate::characteristics::EffectInstanceKey>,
    },
    /// A general world-evaluable state-trigger condition became true (CR 603.8).
    StateConditionMet {
        object: ObjectId,
        definition: TriggeredAbilityId,
        grant: Option<crate::characteristics::EffectInstanceKey>,
    },
    /// A player performed a tracked keyword action (for example collect evidence, exert, investigate, connive).
    KeywordActionPerformed {
        player: SeatId,
        action: crate::program::PlayerTriggerAction,
    },
    PermanentCounterChanged {
        object: ObjectId,
        kind: crate::effects::CounterKind,
        before: RulesInteger,
        after: RulesInteger,
    },
    SuspectCountersChanged {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    ChargeCountersChanged {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    StorageCountersChanged {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    LoyaltyCountersChanged {
        object: ObjectId,
        before: RulesInteger,
        after: RulesInteger,
    },
    CountersPlaced {
        object: ObjectId,
        before: PowerToughnessCounters,
        added: PowerToughnessCounters,
        after: PowerToughnessCounters,
        before_appearance: Box<SupportedAppearance>,
        after_appearance: Box<SupportedAppearance>,
    },
    /// Counters removed by a resolving ordinary effect.
    PowerToughnessCountersRemoved {
        object: ObjectId,
        before: PowerToughnessCounters,
        after: PowerToughnessCounters,
    },
    CounterRemovedForGraft {
        object: ObjectId,
        before: PowerToughnessCounters,
        after: PowerToughnessCounters,
    },
    CountersCancelled {
        object: ObjectId,
        before: PowerToughnessCounters,
        removed: PowerToughnessCounters,
        after: PowerToughnessCounters,
    },
    DamageEffectCreated(DamageEffectCreation),
    DamagePrevented {
        application: PreventionApplication,
        damage_before: BTreeMap<DamageAttemptId, RulesInteger>,
        shield_before: RulesInteger,
    },
    ProtectionPrevented(crate::damage::ProtectionPrevention),
    DamageMultiplied(DamageMultiplication),
    DamageDealt {
        damage: AppliedDamage,
        source_subtypes: BTreeSet<CreatureTypeId>,
        kind: DamageKind,
        origin: DamageOrigin,
    },
    DamageResult {
        recipient: DamageRecipient,
        before: RulesInteger,
        after: RulesInteger,
        components: Vec<DamageAttemptId>,
    },
    CreatureEvolved {
        object: ObjectId,
    },
    CreatureEnlisted {
        object: ObjectId,
        controller: SeatId,
    },
    CreatureTrained {
        object: ObjectId,
        controller: SeatId,
    },
    RingBearerChosen {
        player: SeatId,
        bearer: ObjectId,
    },
    CreatureMentored {
        source: ObjectId,
        target: ObjectId,
    },
    BecameRenowned {
        object: ObjectId,
    },
    ExperienceCountersChanged {
        player: SeatId,
        before: RulesInteger,
        after: RulesInteger,
    },
    PlayerCounterChanged {
        player: SeatId,
        kind: crate::effects::CounterKind,
        before: RulesInteger,
        after: RulesInteger,
    },
    PlayerPoisoned {
        player: SeatId,
        before: RulesInteger,
        after: RulesInteger,
        contributions: Vec<PoisonContribution>,
    },
    PlayerLost {
        player: SeatId,
        reasons: BTreeSet<PlayerLossReason>,
    },
    AttackCostPaid {
        player: SeatId,
        cost: crate::combat::AttackCost,
        white_symbols_paid_with_life: RulesInteger,
        mana: Vec<crate::mana::ManaSpend>,
    },
    AttackersDeclared {
        origin: DeclarationOrigin,
        selected: Vec<AttackDeclaration>,
        membership: Vec<AttackingCreature>,
    },
    BlockersDeclared {
        origin: DeclarationOrigin,
        selected: Vec<BlockDeclaration>,
        membership: Vec<BlockingCreature>,
        statuses: Vec<(ObjectId, BlockStatus, BlockStatus)>,
    },
    CombatDamageAssigned(CombatDamageAssignment),
    CombatEnded {
        previous: Option<CombatState>,
    },
    FinalSagaChapterCompleted {
        saga: ObjectId,
        controller: SeatId,
        mana_value: RulesInteger,
    },
    EntryCompleted {
        entry: StackEntryId,
        controller: SeatId,
        kind: StackKind,
        completion: EntryCompletion,
    },
    StepBegan {
        position: TurnPosition,
        active: SeatId,
    },
    /// Two creatures fought each other (CR 701.12).
    PermanentFought {
        object: ObjectId,
        opponent: ObjectId,
    },
    /// A player resolved a universal toolbox `PromptChoice` (modal, villainous choice, dilemma, vote, etc.).
    ChoiceMade {
        chooser: SeatId,
        source: Option<ObjectId>,
        category: crate::toolbox::ChoiceCategory,
        option_indices: Vec<u8>,
        chosen_count: usize,
    },
    /// Opt-in Tabletop Honor System trigger claim for physical/vocal/social Un-cards.
    ManualTabletopClaim {
        source: ObjectId,
        claimant: SeatId,
        prompt: String,
    },
    /// A player paid a tax imposed by a spell or permanent (e.g. Tax Taker).
    TaxPaid {
        payer: SeatId,
        source: Option<ObjectId>,
        mana_paid: u16,
    },
    /// A resolving spell caused its controller to gain net card advantage over opponents (Toofer).
    SpellCausedCardAdvantage {
        controller: SeatId,
        spell: ObjectId,
    },
    /// A named counter on a permanent's printed numeral track moved (Baron Von Count, Water Gun Balloon Game).
    CounterTrackMoved {
        source: ObjectId,
        player: Option<SeatId>,
        counter_type: String,
        from_position: Option<String>,
        to_position: Option<String>,
    },
    /// A player completed a printed checklist objective on a permanent (Map to Lorthos's Temple).
    ChecklistObjectiveCompleted {
        source: ObjectId,
        player: SeatId,
        objective_index: u8,
    },
    /// A player guessed the secretly noted word or all of its letters on a permanent (Hangman).
    NotedWordGuessed {
        source: ObjectId,
        player: SeatId,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventOccurrence {
    pub id: OccurrenceId,
    pub value: RulesOccurrence,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesEvent {
    pub id: EventId,
    pub cause: EventCause,
    pub occurrences: Vec<EventOccurrence>,
}
impl RulesOccurrence {
    /// Previous battlefield appearance for effects that need a departed permanent's information.
    pub(crate) fn departing_permanent(&self) -> Option<&SupportedAppearance> {
        match self {
            Self::PermanentLeftGame { before } => Some(before),
            Self::ZoneChange(change)
                if change.before.object.zone() == ObjectZone::Battlefield
                    && change.after.object.zone() != ObjectZone::Battlefield =>
            {
                Some(&change.before)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingInstance {
    pub id: TriggerInstanceId,
    /// Printed definition ID or zero-based occurrence within this grant.
    pub definition: TriggeredAbilityId,
    /// Together with the source and definition ID, identifies a granted ability instance.
    pub granting_effect: Option<crate::characteristics::EffectInstanceKey>,
    pub causes: TriggerCauseSet,
    pub source: SupportedAppearance,
    pub controller: SeatId,
    pub body: ExecutableBody,
    pub upkeep_keyword: Option<crate::program::UpkeepKeyword>,
    /// Exact total mana produced by the causing mana ability when triggered by `ManaProduced`.
    pub mana_produced: Option<RulesInteger>,
    /// Per-instance snapshotted object bindings for linked delayed triggers (CR 603.7 / CR 607).
    pub bound_env_objects: Vec<(crate::toolbox::BindingId, Vec<ObjectId>)>,
    /// True when this triggered ability is a CR 605.1b triggered mana ability that resolves
    /// immediately without using the stack (CR 605.4a).
    pub is_mana_ability: bool,
}
/// Execution keeps no duplicate controller; the real StackEntry controls the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerBinding {
    pub instance: TriggerInstanceId,
    /// Printed definition ID or zero-based occurrence within this grant.
    pub definition: TriggeredAbilityId,
    /// Together with the source and definition ID, identifies a granted ability instance.
    pub granting_effect: Option<crate::characteristics::EffectInstanceKey>,
    pub causes: TriggerCauseSet,
    pub source: SupportedAppearance,
    pub upkeep_keyword: Option<crate::program::UpkeepKeyword>,
    /// Exact total mana produced by the causing mana ability when triggered by `ManaProduced`.
    pub mana_produced: Option<RulesInteger>,
    /// Per-instance snapshotted object bindings for linked delayed triggers (CR 603.7 / CR 607).
    pub bound_env_objects: Vec<(crate::toolbox::BindingId, Vec<ObjectId>)>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutionBindings {
    pub trigger: Option<TriggerBinding>,
}
impl WaitingInstance {
    /// Read the source as it was when this trigger fired, even if it has left play.
    pub fn oracle_text(&self) -> Option<&std::sync::Arc<str>> {
        if self.granting_effect.is_some() || self.source.object.face_down().is_some() {
            return None;
        }
        self.source.printed_text.activation_tables.oracle_text.get(
            &crate::characteristics::PrintedAbilityKind::Triggered(self.definition),
        )
    }

    pub(crate) fn into_payload_parts(self) -> (ExecutableBody, TriggerBinding) {
        let binding = TriggerBinding {
            instance: self.id,
            definition: self.definition,
            granting_effect: self.granting_effect,
            causes: self.causes,
            source: self.source,
            upkeep_keyword: self.upkeep_keyword,
            mana_produced: self.mana_produced,
            bound_env_objects: self.bound_env_objects,
        };
        (self.body, binding)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerPlacement {
    pub instance: TriggerInstanceId,
    pub wave: PlacementWaveId,
    pub controller: SeatId,
    pub position: usize,
    pub entry: StackEntryId,
}
/// Required placement-time target selection, before priority can be granted.
/// Its private fields describe one exact pending native revision, not host authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerTargetChoice {
    pub(crate) modal: Option<TriggerModesChoice>,
    pub(crate) target_slots: Option<Vec<crate::targets::TargetSlotDomain>>,
    pub(crate) secondary_targets:
        Option<BTreeMap<crate::targets::TargetRef, Vec<crate::targets::TargetRef>>>,
    pub(crate) bounds: Option<(usize, usize)>,
    pub(crate) ordered_any: bool,
    pub(crate) divides_three_damage: bool,
    pub(crate) revision: u64,
    pub(crate) boundary: CheckBoundary,
    pub(crate) event: CheckEventId,
    pub(crate) wave: PlacementWaveId,
    pub(crate) chooser: SeatId,
    pub(crate) instance: TriggerInstanceId,
    pub(crate) entry: StackEntryId,
    pub(crate) domain: Vec<crate::targets::TargetRef>,
}
/// Available printed modes and the exact current domain of each mode's target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerModesChoice {
    pub minimum: u8,
    pub maximum: u8,
    pub distinct_targets: bool,
    pub allow_repeat: bool,
    pub optional: bool,
    pub modes: Vec<TriggerModeOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerModeOption {
    pub index: u8,
    pub multiple: Option<(usize, usize)>,
    pub target_required: bool,
    pub targets: Vec<crate::targets::TargetRef>,
}

impl TriggerTargetChoice {
    pub fn target_slots(&self) -> Option<&[crate::targets::TargetSlotDomain]> {
        self.target_slots.as_deref()
    }
    pub fn modal(&self) -> Option<&TriggerModesChoice> {
        self.modal.as_ref()
    }
    /// Legal optional creature targets grouped by the chosen first target.
    pub fn secondary_targets(
        &self,
    ) -> Option<&BTreeMap<crate::targets::TargetRef, Vec<crate::targets::TargetRef>>> {
        self.secondary_targets.as_ref()
    }
    /// Multiple objects picked for the same printed occurrence of "target".
    pub fn permanent_target_bounds(&self) -> Option<(usize, usize)> {
        if self.ordered_any { None } else { self.bounds }
    }
    /// Ordered choice of any-target recipients, with the first chosen separately meaningful.
    pub fn ordered_any_target_bounds(&self) -> Option<(usize, usize)> {
        if self.ordered_any { self.bounds } else { None }
    }
    /// Divide three damage among the ordered recipients, assigning any remainder to the first.
    pub fn divides_three_damage(&self) -> bool {
        self.divides_three_damage
    }

    /// Malformed-frame probe with no change to the owning wave allocator.
    #[cfg(test)]
    pub(crate) fn qualification_with_next_wave(&self) -> Result<Self, TriggerError> {
        let wave = self
            .wave
            .0
            .checked_add(1)
            .ok_or(TriggerError::WaveIdentityExhausted)?;
        Ok(Self {
            wave: PlacementWaveId(wave),
            ..self.clone()
        })
    }
    /// Executor revision at which this view was offered.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Actual checks boundary; placement occurs only under Priority checks.
    pub fn boundary(&self) -> CheckBoundary {
        self.boundary
    }
    /// The current state-check iteration.
    pub fn event(&self) -> CheckEventId {
        self.event
    }
    /// Frozen APNAP placement wave.
    pub fn wave(&self) -> PlacementWaveId {
        self.wave
    }
    /// Captured controller responsible for this choice.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Waiting instance that still owns the captured body and causes.
    pub fn instance(&self) -> TriggerInstanceId {
        self.instance
    }
    /// Actual provisional stack entry, without an installed body yet.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Nonempty unique legal domain in native TargetRef order.
    pub fn domain(&self) -> &[crate::targets::TargetRef] {
        &self.domain
    }
}
/// Placement removal is separate from later resolution target failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerRemovalReason {
    /// No legal choice exists for a required single target (CR 603.3d).
    NoLegalTargets,
}
/// Exact current ordinary cohort domain; the reply chooses bottom-to-top order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerOrder {
    pub(crate) revision: u64,
    pub(crate) boundary: CheckBoundary,
    pub(crate) event: CheckEventId,
    pub(crate) wave: PlacementWaveId,
    pub(crate) chooser: SeatId,
    pub(crate) instances: Vec<TriggerInstanceId>,
}
impl TriggerOrder {
    /// Explicit malformed-frame probe, unavailable in production builds.
    /// This clones only the offered frame and never touches the owner's allocator.
    #[cfg(test)]
    pub(crate) fn qualification_with_next_wave(&self) -> Result<Self, TriggerError> {
        let wave = self
            .wave
            .0
            .checked_add(1)
            .ok_or(TriggerError::WaveIdentityExhausted)?;
        Ok(Self {
            wave: PlacementWaveId(wave),
            ..self.clone()
        })
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn boundary(&self) -> CheckBoundary {
        self.boundary
    }
    pub fn event(&self) -> CheckEventId {
        self.event
    }
    pub fn wave(&self) -> PlacementWaveId {
        self.wave
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn instances(&self) -> &[TriggerInstanceId] {
        &self.instances
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RulesRecord {
    /// Declaring attackers was reversed before the attack cost was paid.
    AttackDeclarationReversed {
        player: SeatId,
        attackers: Vec<ObjectId>,
        kept_mana_abilities: bool,
        reversed_mana: BTreeSet<crate::game::AttackManaId>,
        retracted_tap_triggers: BTreeSet<TriggerInstanceId>,
    },
    /// An unfinished child cast was reversed after irreversible mana effects.
    CastAnnouncementReversed {
        entry: StackEntryId,
        stack_object: ObjectId,
        restored: ObjectId,
    },
    /// A source-independent emblem triggered from one actual spell cast.
    EmblemTriggerDiscovered {
        instance: TriggerInstanceId,
        controller: SeatId,
        emblem: crate::emblem::EmblemId,
        cause: OccurrenceId,
    },
    /// A source-free inherent monarch trigger, controlled by the former monarch.
    MonarchTriggerDiscovered {
        instance: TriggerInstanceId,
        controller: SeatId,
        beneficiary: Option<SeatId>,
        causes: Vec<OccurrenceId>,
    },
    /// A source-independent delayed trigger from an already resolved spell copy.
    DelayedCopyTriggerDiscovered {
        instance: TriggerInstanceId,
        controller: SeatId,
        original: StackEntryId,
        cause: OccurrenceId,
    },
    /// A player's inherent speed trigger has no object source (CR 718).
    SpeedTriggerDiscovered {
        instance: TriggerInstanceId,
        controller: SeatId,
        causes: Vec<OccurrenceId>,
    },
    /// Root-owned immediate end; not a triggerable event or child allocation.
    GameConcluded {
        conclusion: crate::game::GameConclusion,
    },
    /// Resolution-time choice, independent of trigger discovery and placement.
    OptionalEffectOutcome {
        entry: StackEntryId,
        instruction: usize,
        chooser: SeatId,
        outcome: crate::effects::OptionalEffectChoice,
        next: usize,
    },
    /// The resolving instruction's original chooser has been replaced under CR 800.4g.
    ChooserReplaced {
        entry: StackEntryId,
        instruction: usize,
        departed: SeatId,
        chooser: SeatId,
        selected: SeatId,
    },
    /// Actual quoted resolution cost and explicit result; not a Magic event.
    ResolutionPaymentOutcome {
        entry: StackEntryId,
        instruction: usize,
        payer: SeatId,
        cost: crate::mana::ManaCost,
        restricted_colors: Option<[crate::mana::ManaType; 2]>,
        outcome: crate::effects::ResolutionPaymentOutcome,
        next: usize,
    },
    /// Actual conditional instruction evaluation; not a Magic event.
    InstructionBranch {
        entry: StackEntryId,
        instruction: usize,
        condition: crate::program::ResolutionCondition,
        left: RulesInteger,
        right: RulesInteger,
        result: bool,
        next: usize,
    },
    /// Actual forward jump; does not publish a triggerable occurrence.
    InstructionJump {
        entry: StackEntryId,
        instruction: usize,
        next: usize,
    },
    Event(RulesEvent),
    TriggerDiscovered(Box<WaitingInstance>),
    TriggerPlacementStarted(TriggerPlacement),
    TriggerTargetSelected {
        placement: TriggerPlacement,
        target: crate::targets::TargetChoice,
    },
    TriggerRemoved {
        placement: TriggerPlacement,
        reason: TriggerRemovalReason,
    },
    TriggerPlaced(TriggerPlacement),
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesJournal {
    pub records: Vec<RulesRecord>,
}
impl RulesJournal {
    pub fn append(&mut self, mut other: Self) {
        self.records.append(&mut other.records);
    }
}
/// A successful local transition always transports its current append with its state/result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesTransition<S, R> {
    state: Box<S>,
    result: R,
    append: RulesJournal,
}
impl<S, R> RulesTransition<S, R> {
    pub(crate) fn new(state: S, result: R, append: RulesJournal) -> Self {
        Self {
            state: Box::new(state),
            result,
            append,
        }
    }
    pub fn state(&self) -> &S {
        &self.state
    }
    pub fn result(&self) -> &R {
        &self.result
    }
    pub fn append(&self) -> &RulesJournal {
        &self.append
    }
    pub fn into_parts(self) -> (S, R, RulesJournal) {
        (*self.state, self.result, self.append)
    }
    pub(crate) fn into_boxed_parts(self) -> (Box<S>, R, RulesJournal) {
        (self.state, self.result, self.append)
    }
    /// Change a typed result without dropping the successor or its current append.
    pub fn map_result<T>(self, map: impl FnOnce(R) -> T) -> RulesTransition<S, T> {
        RulesTransition {
            state: self.state,
            result: map(self.result),
            append: self.append,
        }
    }
    /// Explicitly discard the operation result and append outside receipt-preserving paths.
    pub fn into_state(self) -> S {
        *self.state
    }
}

/// Complete relevant immutable queries at one actual cut, not a replayed journal world.
pub(crate) struct RulesView<'a> {
    pub(crate) active_planes: Vec<ObjectId>,
    pub(crate) previous_turn_casts: Option<crate::program::PreviousTurnCastCondition>,
    pub(crate) window: &'a StackWindow,
    pub(crate) cards: &'a GameObjects,
    pub(crate) name_rules: &'a spellwake_contracts::names::NameRules,
    pub(crate) programs: &'a BTreeMap<crate::object_identity::CardId, crate::program::Program>,
    pub(crate) characteristics: &'a CharacteristicState,
    pub(crate) evaluated: Arc<EvaluatedCharacteristics>,
    pub(crate) marks: &'a BTreeMap<ObjectId, RulesInteger>,
    pub(crate) mana: &'a BTreeMap<(SeatId, ManaType), RulesInteger>,
    pub(crate) life: &'a LifeState,
    pub(crate) combat: Option<&'a CombatState>,
    pub(crate) step: Option<crate::turn::Step>,
    pub(crate) turn: Option<&'a TurnScheduler>,
    pub(crate) emperor: Option<&'a crate::variants::EmperorState>,
    pub(crate) range_of_influence: Option<u8>,
    pub(crate) teams: &'a BTreeMap<SeatId, crate::variants::TeamId>,
}
impl RulesView<'_> {
    /// CR 801.2c / CR 809.4: Returns whether `target_seat` is within `source_seat`'s range of
    /// influence, honoring per-role Emperor influence when present and turn-start seating order.
    pub(crate) fn seats_within_roi(&self, source_seat: SeatId, target_seat: SeatId) -> bool {
        let live = self.window.participants();
        if !live.contains(&source_seat) || !live.contains(&target_seat) {
            return false;
        }
        let seats = if self.characteristics.roi_turn_start_seats.is_empty() {
            live
        } else {
            &self.characteristics.roi_turn_start_seats
        };
        let range = self
            .emperor
            .map(|emp| emp.influence(source_seat))
            .or(self.characteristics.range_of_influence)
            .or(self.range_of_influence);
        crate::variants::seats_within_range_of_influence(seats, range, source_seat, target_seat)
    }
    pub(crate) fn opponent_lost_life(&self, controller: SeatId, minimum: u8) -> bool {
        self.characteristics
            .life_lost_this_turn
            .iter()
            .any(|(&seat, amount)| {
                player_matches(PlayerRelation::Opponent, controller, seat, self)
                    && amount >= &i64::from(minimum).into()
            })
    }
    pub(crate) fn controls_own_commander(&self, controller: SeatId) -> bool {
        self.evaluated.objects.values().any(|view| {
            view.zone == ObjectZone::Battlefield
                && view.commander_owner == Some(controller)
                && view.controller == Some(controller)
        })
    }
    /// Whether a controller has an artifact tied for the greatest current mana value.
    pub(crate) fn controls_greatest_artifact(&self, controller: SeatId) -> bool {
        let mut greatest: Option<RulesInteger> = None;
        let mut greatest_owned: Option<RulesInteger> = None;
        for object in self.evaluated.objects.values().filter(|object| {
            object.zone == ObjectZone::Battlefield
                && object.has_type(crate::program::CardType::Artifact)
                && self.characteristics.object_within_roi(
                    self.window.participants(),
                    controller,
                    object.object,
                    object.controller,
                    object.owner,
                )
        }) {
            let Some(physical) = self.cards.get(object.object) else {
                return false;
            };
            let value = if physical.face_down().is_some() {
                Some(0.into())
            } else if physical.transformed()
                && self
                    .characteristics
                    .copied_definition(object.object)
                    .is_none()
            {
                physical
                    .front_program(self.programs)
                    .map(crate::program::Program::mana_value)
            } else {
                self.characteristics
                    .copiable_definition(physical, self.programs)
                    .map(|(program, _)| program.mana_value())
            };
            let Some(value) = value else {
                return false;
            };
            if greatest.as_ref().is_none_or(|old| &value > old) {
                greatest = Some(value.clone());
            }
            if object.controller == Some(controller)
                && greatest_owned.as_ref().is_none_or(|old| &value > old)
            {
                greatest_owned = Some(value);
            }
        }
        greatest.is_some() && greatest == greatest_owned
    }
    fn land_count(&self, seat: SeatId) -> usize {
        self.evaluated
            .objects
            .values()
            .filter(|object| {
                object.zone == ObjectZone::Battlefield
                    && object.controller == Some(seat)
                    && object.has_type(crate::program::CardType::Land)
            })
            .count()
    }
    pub(crate) fn opponent_has_more_lands(&self, controller: SeatId) -> bool {
        let own = self.land_count(controller);
        self.window.participants().iter().copied().any(|seat| {
            !crate::variants::are_teammates(self.teams, controller, seat)
                && self.land_count(seat) > own
        })
    }
    pub(crate) fn players_with_more_lands(&self, controller: SeatId) -> usize {
        let own = self.land_count(controller);
        self.window
            .participants()
            .iter()
            .copied()
            .filter(|&seat| seat != controller && self.land_count(seat) > own)
            .count()
    }
    /// Capture only the canonical physical spell in this actual completed world.
    ///
    /// # Errors
    /// Returns `InvalidWorld` for a missing/noncard entry, inconsistent identities
    /// or controllers, or unavailable evaluated physical Stack appearance.
    pub(crate) fn cast_occurrence(
        &self,
        entry: StackEntryId,
        controller: SeatId,
        spend: &[crate::mana::ManaSpend],
        mana_value: RulesInteger,
    ) -> Result<CastOccurrence, TriggerError> {
        let actual = self
            .window
            .entries()
            .iter()
            .find(|value| value.id() == entry)
            .ok_or(TriggerError::InvalidWorld)?;
        if actual.controller() != controller || !self.window.participants().contains(&controller) {
            return Err(TriggerError::InvalidWorld);
        }
        let StackKind::CardSpell(object) = actual.kind() else {
            return Err(TriggerError::InvalidWorld);
        };
        let current = self
            .evaluated
            .get(*object)
            .ok_or(TriggerError::InvalidWorld)?;
        let mut spell = self.appearance(*object).ok_or(TriggerError::InvalidWorld)?;
        spell.mana_value = mana_value.clone();
        let is_cast_spell_copy =
            spell.object.is_spell_copy() || spell.object.is_permanent_spell_copy();
        if spell.object.zone() != ObjectZone::Stack
            || spell.object.controller() != Some(controller)
            || (spell.object.card_id().is_none() && !is_cast_spell_copy)
            || current.object != *object
            || current.controller != Some(controller)
            || current.abilities.source != *object
            || current.abilities.card != spell.object.card_id()
        {
            return Err(TriggerError::InvalidWorld);
        }
        let increment = self.evaluated.objects.values().any(|current| {
            current.zone == ObjectZone::Battlefield
                && current.controller == Some(controller)
                && current.printed_text.triggered.iter().any(|ability| {
                    *ability.condition.event
                        == TriggerEvent::Keyword(TriggerKeywordEvent::Increment)
                        && current.abilities.triggered.contains(&ability.id)
                })
        });
        Ok(CastOccurrence {
            cast_from_library: actual.cast_from_library,
            cast_from_graveyard: actual.cast_from_graveyard,
            cast_from_exile: actual.cast_summary.cast_from_exile,
            cast_from_hand: actual.cast_from_any_hand(),
            cast_original_object: actual.cast_original_object,
            ordinal_this_turn: None,
            mana_trait_ordinals_this_turn: BTreeMap::new(),
            mana_value,
            copy_source: None,
            spent_for_increment: increment.then(|| {
                spend
                    .iter()
                    .fold(RulesInteger::from(0), |sum, mana| sum.plus(&mana.amount))
            }),
            total_mana_spent: actual.cast_summary.total_mana.clone(),
            entry,
            controller,
            spell,
            matched_target_count: 0,
            assisted_by: None,
        })
    }

    /// CR 707.12 / 707.14: Build a `CastOccurrence` for casting a copy of a card (e.g.
    /// Panoptic Mirror in exile, Magar noted graveyard card, Garth outside the game).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn card_copy_cast_occurrence(
        &self,
        entry: StackEntryId,
        controller: SeatId,
        source_card: ObjectId,
        program: &crate::program::Program,
        mana_value: RulesInteger,
        spend: &[crate::mana::ManaSpend],
        from_graveyard: bool,
        from_exile: bool,
        from_hand: bool,
        from_library: Option<SeatId>,
    ) -> Option<CastOccurrence> {
        let mut spell = self.appearance(source_card)?;
        spell.cast_origin = Some((controller, from_hand));
        spell.mana_value = mana_value.clone();
        spell.copiable_names = program.names.clone();
        spell.current_names = program.names.clone();
        spell.copiable_card_types = program.card_types.clone();
        spell.types = program.card_types.clone();
        spell.copiable_supertypes = program.supertypes.clone();
        spell.current_supertypes = program.supertypes.clone();
        spell.copiable_creature_subtypes = program.creature_subtypes.clone();
        spell.creature_subtypes = program.creature_subtypes.clone();
        spell.copiable_spell_subtypes = program.spell_subtypes.clone();
        spell.spell_subtypes = program.spell_subtypes.clone();
        spell.copiable_artifact_subtypes = program.artifact_subtypes.clone();
        spell.artifact_subtypes = program.artifact_subtypes.clone();
        spell.copiable_enchantment_subtypes = program.enchantment_subtypes.clone();
        spell.enchantment_subtypes = program.enchantment_subtypes.clone();
        let total_mana_spent = spend
            .iter()
            .fold(RulesInteger::from(0), |acc, m| acc.plus(&m.amount));
        Some(CastOccurrence {
            cast_from_library: from_library,
            cast_from_graveyard: from_graveyard,
            cast_from_exile: from_exile,
            cast_from_hand: from_hand,
            cast_original_object: Some(source_card),
            ordinal_this_turn: None,
            mana_trait_ordinals_this_turn: BTreeMap::new(),
            mana_value,
            copy_source: None,
            spent_for_increment: None,
            total_mana_spent,
            entry,
            controller,
            spell,
            matched_target_count: 0,
            assisted_by: None,
        })
    }
    pub(crate) fn mana_pool(&self, player: SeatId) -> Option<BTreeMap<ManaType, RulesInteger>> {
        self.window.participants().contains(&player).then(|| {
            ManaType::ALL
                .into_iter()
                .map(|kind| {
                    (
                        kind,
                        self.mana
                            .get(&(player, kind))
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                    )
                })
                .collect()
        })
    }
    pub(crate) fn appearance(&self, object: ObjectId) -> Option<SupportedAppearance> {
        self.appearance_with_lki(object, None)
    }
    pub(crate) fn appearance_with_lki(
        &self,
        object: ObjectId,
        lki: Option<&crate::characteristics::ObjectCharacteristics>,
    ) -> Option<SupportedAppearance> {
        let physical = self.cards.get(object)?;
        let use_lki = physical.zone() != ObjectZone::Battlefield && lki.is_some();
        let current = if use_lki {
            lki?
        } else {
            self.evaluated.get(object)?
        };
        let battlefield = physical.zone() == ObjectZone::Battlefield || use_lki;
        let stack_spell = (physical.zone() == ObjectZone::Stack)
            .then(|| {
                self.window
                    .entries()
                    .iter()
                    .chain(self.window.resolving())
                    .find(|entry| self.window.spell_object(entry) == Some(object))
            })
            .flatten();
        Some(SupportedAppearance {
            cast_origin: stack_spell.and_then(crate::stack_window::StackEntry::cast_origin),
            spell_x: stack_spell
                .and_then(crate::stack_window::StackEntry::chosen_x)
                .cloned(),
            kicker_choices: stack_spell
                .map(|entry| entry.kicker_choices().clone())
                .or_else(|| {
                    self.characteristics
                        .kicker_counts
                        .get(&object)
                        .cloned()
                        .filter(|counts| !counts.is_empty())
                })
                .unwrap_or_else(|| {
                    if self.characteristics.kicked.contains(&object) {
                        BTreeMap::from([(0, 1.into())])
                    } else {
                        BTreeMap::new()
                    }
                }),
            commander_owner: current.commander_owner,
            object: physical.clone(),
            copiable_names: current.defined.names.clone(),
            current_names: current.current_names.clone(),
            copiable_supertypes: current.defined.supertypes.clone(),
            current_supertypes: current.current_supertypes.clone(),
            copiable_card_types: current.defined.types.clone(),
            copiable_creature_subtypes: current.defined.creature_subtypes.clone(),
            copiable_land_subtypes: current.defined.land_subtypes.clone(),
            copiable_spell_subtypes: current.defined.spell_subtypes.clone(),
            copiable_artifact_subtypes: current.defined.artifact_subtypes.clone(),
            copiable_enchantment_subtypes: current.defined.enchantment_subtypes.clone(),
            copiable_planeswalker_subtypes: current.defined.planeswalker_subtypes.clone(),
            types: current.current_types.clone(),
            creature_subtypes: current.current_creature_subtypes.clone(),
            land_subtypes: current.current_land_subtypes.clone(),
            spell_subtypes: current.current_spell_subtypes.clone(),
            artifact_subtypes: current.current_artifact_subtypes.clone(),
            enchantment_subtypes: current.current_enchantment_subtypes.clone(),
            planeswalker_subtypes: current.current_planeswalker_subtypes.clone(),
            intrinsic_mana: current.intrinsic_mana.clone(),
            colors: current.current_colors.clone(),
            abilities: current.abilities.clone(),
            printed_text: current.printed_text.clone(),
            saddled: current.saddled,
            attacking: self
                .combat
                .is_some_and(|combat| combat.attacker(object).is_some()),
            blocking: self
                .combat
                .is_some_and(|combat| combat.blocker(object).is_some()),
            attached_to: current.attached_to,
            keywords: current.keywords.clone(),
            time_counters: self.characteristics.time_counters.get(&object).cloned(),
            fade_counters: self.characteristics.fade.get(&object).cloned(),
            previous_upkeep: current
                .printed_text
                .triggered
                .iter()
                .any(|a| {
                    *a.condition.event
                        == TriggerEvent::Keyword(TriggerKeywordEvent::Upkeep(
                            crate::program::UpkeepKeyword::Echo,
                        ))
                })
                .then(|| {
                    self.characteristics
                        .upkeep_cuts
                        .as_ref()?
                        .get(&physical.controller()?)
                        .copied()
                })
                .flatten(),
            renowned: self.characteristics.renowned.contains(&object),
            monstrous: self.characteristics.monstrous.contains(&object),
            suspected: self
                .characteristics
                .suspect_counters
                .get(&object)
                .is_some_and(RulesInteger::is_positive),
            goaded: false,
            solved: self.characteristics.solved_cases.contains(&object),
            prepared: self.characteristics.prepared.contains(&object),
            exerted: self
                .characteristics
                .exerted_objects_this_turn
                .contains(&object),
            intensity: current.intensity,
            has_adventure: current.defined.has_adventure,
            has_x_in_cost: current.defined.has_x_in_cost,
            has_phyrexian_in_cost: current.defined.has_phyrexian_in_cost,
            has_toxic: current
                .toxic_value
                .as_ref()
                .is_some_and(crate::RulesInteger::is_positive),
            has_no_abilities: current.has_no_abilities(),
            has_non_keyword_abilities: current.has_non_keyword_abilities(),
            toxic_value: current.toxic_value.clone(),
            granted_triggers: current.granted_triggers.clone(),
            granted_unblockable: current.granted_unblockable,
            granted_exalted: current.granted_exalted.clone(),
            granted_combat_keywords: current.granted_combat_keywords.clone(),
            copiable_power_toughness: current.defined.printed_pt.clone(),
            battlefield_total_counters: battlefield
                .then(|| self.characteristics.total_permanent_counters(object)),
            battlefield_counters: battlefield.then(|| self.characteristics.counters(object)),
            battlefield_all_counters: battlefield
                .then(|| self.characteristics.all_permanent_counters(object)),
            battlefield_marked_damage: battlefield
                .then(|| self.marks.get(&object).cloned().unwrap_or_else(|| 0.into())),
            current_power_toughness: current
                .power_toughness
                .as_ref()
                .map(|pt| pt.derived.clone()),
            mana_value: current.defined.mana_value.clone(),
        })
    }
}

/// Prepend a resolution-time CR 603.4 intervening-if guard to `body` (and any modal branches).
fn prepend_intervening_if_recheck(body: &mut ExecutableBody, cond: &crate::toolbox::ConditionExpr) {
    let prepend = |target_body: &mut ExecutableBody| {
        for op in &mut target_body.instructions {
            op.shift_jumps(1, 0);
        }
        let end = target_body.instructions.len().saturating_add(1);
        target_body.instructions.insert(
            0,
            crate::program::Instruction::BranchCondition {
                condition: Box::new(cond.clone()),
                destination: end,
            },
        );
    };
    if let Some(modes) = &mut body.triggered_modes {
        for option in &mut modes.options {
            prepend(option);
        }
    } else {
        prepend(body);
    }
}

/// Pure event shape admission, before any identity allocation or world query.
pub(crate) fn validate_event_shape(values: &[RulesOccurrence]) -> Result<(), TriggerError> {
    if values.is_empty() {
        Err(TriggerError::EmptyEvent)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DelayedStepAction {
    ReturnExiledWithCounters {
        objects: Vec<ObjectId>,
        owner_controls: bool,
    },
    Exile {
        step: crate::turn::Step,
        objects: Vec<ObjectId>,
    },
    Sacrifice {
        step: crate::turn::Step,
        objects: Vec<ObjectId>,
    },
    Cast {
        object: ObjectId,
        kind: crate::program::EndStepCast,
    },
    ReturnPermanentToHand(ObjectId),
    Unearth(ObjectId),
    Rebound(ObjectId),
    /// Recurring upkeep trigger for a spell exiled with delay counters (e.g. Ertai's Meddling).
    /// Fires on each of `owner`'s upkeeps while `exiled` remains in Exile.
    DelaySpellTick {
        exiled: ObjectId,
        owner: SeatId,
    },
    /// Generalized CR 603.7 delayed step trigger executing an authored body.
    ExecuteBody {
        step: crate::turn::StepTarget,
        own_step_only: bool,
        /// Explicit seat whose step triggers this delayed ability (overrides `own_step_only` when set).
        step_owner: Option<SeatId>,
        /// Minimum turn number on which this trigger may fire (e.g. `current_turn + 1` for
        /// extra-turn triggers like "At the beginning of that turn's end step").
        min_turn: Option<u64>,
        /// Maximum turn number on which this trigger may fire (CR 603.7b "this turn").
        max_turn: Option<u64>,
        body: Box<ExecutableBody>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct DelayedStepTrigger {
    source: SupportedAppearance,
    controller: SeatId,
    action: DelayedStepAction,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WaitingEmblem {
    pub controller: SeatId,
    pub emblem: crate::emblem::EmblemId,
    pub body: ExecutableBody,
    pub trigger: Option<TriggerBinding>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AbilityCopyWatch {
    NextLoyalty,
}
/// Public category for a pending delayed effect, without its captured objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelayedTriggerKind {
    ReturnExiled,
    Sacrifice,
    CopySpell,
    CopyAbility,
    Venture,
    DungeonRoom,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DelayedCopyAction {
    ReturnExiledWithCounters {
        objects: Vec<ObjectId>,
        owner_controls: bool,
    },
    Sacrifice(Vec<ObjectId>),
    SpellTwice(Box<CastOccurrence>, BTreeSet<crate::characteristics::Color>),
    AbilityTwice(
        Arc<crate::effects::CapturedAbilityCopy>,
        BTreeSet<crate::characteristics::Color>,
    ),
    /// CR 726.2 inherent trigger: "Whenever a player takes the initiative, that player ventures into Undercity."
    InitiativeVenture,
    /// CR 309.4c dungeon room triggered ability (with optional CR 309.6/704.5t completion on bottommost room).
    DungeonRoom {
        ops: Vec<crate::program::Instruction>,
        complete_dungeon: Option<crate::characteristics::DungeonId>,
    },
}
/// Only checked counters and owned waiting instances survive acceptance.
/// Event-driven delayed triggered ability (CR 603.7) scheduled by `Instruction::ScheduleDelayedEventTrigger`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DelayedEventTrigger {
    source: SupportedAppearance,
    controller: SeatId,
    trigger: crate::program::TriggerSpec,
    extra_triggers: Vec<crate::program::TriggerSpec>,
    grouping: TriggerGrouping,
    body: ExecutableBody,
    expires: crate::characteristics::ResolvedDuration,
    once: bool,
    bound_target: Option<ObjectId>,
    bound_player: Option<SeatId>,
    /// When set, `StatusTriggerKind::Regenerated` only matches `PermanentRegenerated`
    /// occurrences whose consumed shield was created by this exact resolving stack entry (CR 701.15a).
    bound_regen_entry: Option<StackEntryId>,
    /// Per-instance snapshotted object bindings seeded into the trigger's `ExecEnv` on resolution.
    bound_env_objects: Vec<(crate::toolbox::BindingId, Vec<ObjectId>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TriggerState {
    next_event: u64,
    next_instance: u64,
    next_wave: u64,
    waiting: BTreeMap<TriggerInstanceId, WaitingInstance>,
    triggering_causes:
        BTreeMap<TriggerInstanceId, (crate::program::TriggeredAbilityCause, ObjectId)>,
    turned_face_up_chosen_x: BTreeMap<TriggerInstanceId, RulesInteger>,
    speed_waiting: BTreeMap<TriggerInstanceId, SeatId>,
    monarch_waiting: BTreeMap<TriggerInstanceId, (SeatId, Option<SeatId>)>,
    emblem_waiting: BTreeMap<TriggerInstanceId, WaitingEmblem>,
    delayed_emblem_returns: Vec<(crate::emblem::EmblemId, SeatId, ObjectId)>,
    delayed_copy_waiting: BTreeMap<TriggerInstanceId, (SeatId, StackEntryId, DelayedCopyAction)>,
    delayed_copy_steps: Vec<(SeatId, StackEntryId, crate::turn::Step, DelayedCopyAction)>,
    earthbent_returns: BTreeMap<ObjectId, (SupportedAppearance, SeatId)>,
    speed_triggered_turn: BTreeSet<(u64, SeatId)>,
    current_speed_turn: Option<(u64, Vec<SeatId>)>,
    declared_attackers_this_turn: BTreeSet<ObjectId>,
    once_this_turn: BTreeMap<
        (
            ObjectId,
            Option<crate::characteristics::EffectInstanceKey>,
            TriggeredAbilityId,
        ),
        u8,
    >,
    once_ever: BTreeSet<(
        ObjectId,
        Option<crate::characteristics::EffectInstanceKey>,
        TriggeredAbilityId,
    )>,
    delayed_steps: Vec<DelayedStepTrigger>,
    delayed_event_triggers: Vec<DelayedEventTrigger>,
    next_spell_or_loyalty: Vec<(
        SeatId,
        StackEntryId,
        BTreeSet<crate::characteristics::Color>,
    )>,
    ability_copy_watches: Vec<(SupportedAppearance, SeatId, AbilityCopyWatch)>,
}
impl Default for TriggerState {
    fn default() -> Self {
        Self {
            next_event: 1,
            next_instance: 1,
            next_wave: 1,
            waiting: BTreeMap::new(),
            triggering_causes: BTreeMap::new(),
            turned_face_up_chosen_x: BTreeMap::new(),
            speed_waiting: BTreeMap::new(),
            monarch_waiting: BTreeMap::new(),
            emblem_waiting: BTreeMap::new(),
            delayed_emblem_returns: Vec::new(),
            delayed_copy_waiting: BTreeMap::new(),
            delayed_copy_steps: Vec::new(),
            earthbent_returns: BTreeMap::new(),
            speed_triggered_turn: BTreeSet::new(),
            current_speed_turn: None,
            declared_attackers_this_turn: BTreeSet::new(),
            once_this_turn: BTreeMap::new(),
            once_ever: BTreeSet::new(),
            delayed_steps: vec![],
            delayed_event_triggers: vec![],
            next_spell_or_loyalty: Vec::new(),
            ability_copy_watches: vec![],
        }
    }
}
/// Also used by the explicitly pure operational boundary unit; never allocate a huge Vec.
pub(crate) fn next_occurrence_index(index: u64) -> Result<(u64, u64), TriggerError> {
    let next = index
        .checked_add(1)
        .ok_or(TriggerError::OccurrenceIndexExhausted)?;
    Ok((index, next))
}
impl TriggerState {
    pub(crate) fn retain_waiting_for(&mut self, players: &[SeatId]) {
        self.waiting
            .retain(|_, instance| players.contains(&instance.controller));
        self.speed_waiting
            .retain(|_, player| players.contains(player));
        self.monarch_waiting
            .retain(|_, (player, _)| players.contains(player));
        self.emblem_waiting
            .retain(|_, instance| players.contains(&instance.controller));
        self.delayed_copy_waiting
            .retain(|_, (player, _, _)| players.contains(player));
    }
    pub(crate) fn attack_allocation_mark(&self) -> [u64; 3] {
        [self.next_event, self.next_instance, self.next_wave]
    }
    pub(crate) fn retain_attack_mark(&mut self, mark: [u64; 3]) {
        self.next_event = self.next_event.max(mark[0]);
        self.next_instance = self.next_instance.max(mark[1]);
        self.next_wave = self.next_wave.max(mark[2]);
    }

    pub(crate) fn delayed_registrations_count(&self) -> usize {
        self.delayed_steps.len()
            + self.delayed_event_triggers.len()
            + self.delayed_copy_steps.len()
            + self.delayed_emblem_returns.len()
            + self.earthbent_returns.len()
            + self.next_spell_or_loyalty.len()
            + self.ability_copy_watches.len()
    }

    pub(crate) fn reset_once_each_turn(&mut self) {
        self.once_this_turn.clear();
        self.declared_attackers_this_turn.clear();
        self.ability_copy_watches.clear();
        self.next_spell_or_loyalty.clear();
    }

    pub(crate) fn watch_ability_copy(
        &mut self,
        source: SupportedAppearance,
        player: SeatId,
        watch: AbilityCopyWatch,
    ) {
        self.ability_copy_watches.push((source, player, watch));
    }
    pub(crate) fn expire_end_of_turn_watches(&mut self) {
        self.ability_copy_watches.clear();
        self.next_spell_or_loyalty.clear();
    }
    pub(crate) fn watch_next_spell_or_loyalty(
        &mut self,
        player: SeatId,
        source: StackEntryId,
        colors: BTreeSet<crate::characteristics::Color>,
    ) {
        self.next_spell_or_loyalty.push((player, source, colors));
    }
    pub(crate) fn watches_next_spell(&self, player: SeatId) -> bool {
        self.next_spell_or_loyalty
            .iter()
            .any(|(controller, _, _)| *controller == player)
    }
    pub(crate) fn watches_ability_copies(&self) -> bool {
        !self.ability_copy_watches.is_empty() || !self.next_spell_or_loyalty.is_empty()
    }
    fn match_next_spell_or_loyalty(
        &mut self,
        id: OccurrenceId,
        controller: SeatId,
        journal: &mut Vec<RulesRecord>,
        action: impl Fn(BTreeSet<crate::characteristics::Color>) -> DelayedCopyAction,
    ) -> Result<(), TriggerError> {
        for (player, original, colors) in std::mem::take(&mut self.next_spell_or_loyalty) {
            if controller != player {
                self.next_spell_or_loyalty.push((player, original, colors));
                continue;
            }
            let instance = TriggerInstanceId(self.next_instance);
            self.next_instance = self
                .next_instance
                .checked_add(1)
                .ok_or(TriggerError::InstanceIdentityExhausted)?;
            self.delayed_copy_waiting
                .insert(instance, (player, original, action(colors)));
            journal.push(RulesRecord::DelayedCopyTriggerDiscovered {
                instance,
                controller,
                original,
                cause: id,
            });
        }
        Ok(())
    }
    pub(crate) fn discover_ability_copies(
        &mut self,
        occurrence: OccurrenceId,
        controller: SeatId,
        source: std::sync::Arc<crate::effects::CapturedAbilityCopy>,
        loyalty: bool,
        _types: &BTreeSet<crate::program::PlaneswalkerSubtype>,
        journal: &mut RulesJournal,
    ) -> Result<(), TriggerError> {
        if loyalty {
            self.match_next_spell_or_loyalty(
                occurrence,
                controller,
                &mut journal.records,
                |colors| DelayedCopyAction::AbilityTwice(source.clone(), colors),
            )?;
        }
        for (appearance, player, watch) in std::mem::take(&mut self.ability_copy_watches) {
            let AbilityCopyWatch::NextLoyalty = watch;
            let matches = player == controller && loyalty;
            if matches {
                let causes = TriggerCauseSet::new(
                    occurrence.event,
                    TriggerCauseKey::Occurrence(occurrence),
                    vec![TriggerCauseMember {
                        occurrence,
                        related_player: Some(player),
                        related: TriggerRelated::AbilityForCopy(source.clone()),
                    }],
                )?;
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    source: appearance.clone(),
                    controller: player,
                    causes,
                    body: ExecutableBody::new(
                        crate::program::BodyTarget::None,
                        vec![crate::program::Instruction::StackOp(Box::new(
                            crate::toolbox::StackOpSpec::copy_captured_ability(),
                        ))],
                    ),
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                journal
                    .records
                    .push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
            if !matches {
                self.ability_copy_watches.push((appearance, player, watch));
            }
        }
        Ok(())
    }
    /// Undo discoveries caused solely by a reversed cast announcement; later
    /// mana-ability events and their triggers remain intact.
    pub(crate) fn reverse_cast_announcement(&mut self, event: EventId) {
        self.waiting
            .retain(|_, instance| instance.causes.event() != event);
    }
    /// Schedule a delayed return trigger for an earthbent land if it dies or is exiled.
    pub fn delay_earthbend_return(
        &mut self,
        land: ObjectId,
        source: SupportedAppearance,
        controller: SeatId,
    ) {
        self.earthbent_returns.insert(land, (source, controller));
    }
    pub(crate) fn delay_return_with_counters(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        objects: Vec<ObjectId>,
        owner_controls: bool,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::ReturnExiledWithCounters {
                objects,
                owner_controls,
            },
        });
    }
    pub(crate) fn delay_copy_return_with_counters(
        &mut self,
        original: StackEntryId,
        controller: SeatId,
        objects: Vec<ObjectId>,
        owner_controls: bool,
    ) {
        self.delayed_copy_steps.push((
            controller,
            original,
            crate::turn::Step::End,
            DelayedCopyAction::ReturnExiledWithCounters {
                objects,
                owner_controls,
            },
        ));
    }
    pub(crate) fn delay_copy_sacrifice(
        &mut self,
        original: StackEntryId,
        controller: SeatId,
        step: crate::turn::Step,
        objects: Vec<ObjectId>,
    ) {
        self.delayed_copy_steps.push((
            controller,
            original,
            step,
            DelayedCopyAction::Sacrifice(objects),
        ));
    }
    pub(crate) fn attacked_this_turn(&self, object: ObjectId) -> bool {
        self.declared_attackers_this_turn.contains(&object)
    }
    pub(crate) fn delayed_copy_waiting(
        &self,
    ) -> &BTreeMap<TriggerInstanceId, (SeatId, StackEntryId, DelayedCopyAction)> {
        &self.delayed_copy_waiting
    }
    pub(crate) fn delayed_event_trigger_events(
        &self,
    ) -> impl Iterator<Item = &crate::program::TriggerEvent> {
        self.delayed_event_triggers
            .iter()
            .map(|delay| delay.trigger.event.as_ref())
    }
    pub(crate) fn queue_immediate_delayed_copy(
        &mut self,
        controller: SeatId,
        original: StackEntryId,
        action: DelayedCopyAction,
    ) -> Result<TriggerInstanceId, TriggerError> {
        let instance = TriggerInstanceId(self.next_instance);
        self.next_instance = self
            .next_instance
            .checked_add(1)
            .ok_or(TriggerError::InstanceIdentityExhausted)?;
        self.delayed_copy_waiting
            .insert(instance, (controller, original, action));
        Ok(instance)
    }
    pub(crate) fn take_delayed_copy(
        &mut self,
        id: TriggerInstanceId,
    ) -> Option<(SeatId, StackEntryId, DelayedCopyAction)> {
        self.delayed_copy_waiting.remove(&id)
    }
    pub(crate) fn delay_permanent_return_to_hand(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        object: ObjectId,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::ReturnPermanentToHand(object),
        });
    }
    pub(crate) fn delay_exile(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        step: crate::turn::Step,
        objects: Vec<ObjectId>,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::Exile { step, objects },
        });
    }
    pub(crate) fn delay_sacrifice(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        step: crate::turn::Step,
        objects: Vec<ObjectId>,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::Sacrifice { step, objects },
        });
    }
    pub(crate) fn delay_cast(
        &mut self,
        source: SupportedAppearance,
        object: ObjectId,
        kind: crate::program::EndStepCast,
        controller: SeatId,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::Cast { object, kind },
        });
    }
    pub(crate) fn delay_unearth(
        &mut self,
        source: SupportedAppearance,
        object: ObjectId,
        controller: SeatId,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::Unearth(object),
        });
    }
    pub(crate) fn delay_rebound(
        &mut self,
        source: SupportedAppearance,
        object: ObjectId,
        controller: SeatId,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::Rebound(object),
        });
    }
    pub(crate) fn schedule_delay_spell_tick(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        exiled: ObjectId,
        owner: SeatId,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::DelaySpellTick { exiled, owner },
        });
    }
    pub(crate) fn remove_delay_spell_tick(&mut self, exiled: ObjectId) {
        self.delayed_steps.retain(|delay| {
            !matches!(
                delay.action,
                DelayedStepAction::DelaySpellTick { exiled: id, .. } if id == exiled
            )
        });
    }
    pub(crate) fn delay_step_body(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        step: crate::turn::Step,
        own_step_only: bool,
        body: Box<ExecutableBody>,
    ) {
        self.delay_step_body_with_owner(
            source,
            controller,
            crate::turn::StepTarget::Exact(step),
            own_step_only,
            None,
            None,
            None,
            body,
        );
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn delay_step_body_with_owner(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        step: crate::turn::StepTarget,
        own_step_only: bool,
        step_owner: Option<SeatId>,
        min_turn: Option<u64>,
        max_turn: Option<u64>,
        body: Box<ExecutableBody>,
    ) {
        self.delayed_steps.push(DelayedStepTrigger {
            source,
            controller,
            action: DelayedStepAction::ExecuteBody {
                step,
                own_step_only,
                step_owner,
                min_turn,
                max_turn,
                body,
            },
        });
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn delay_event_trigger(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        trigger: crate::program::TriggerSpec,
        extra_triggers: Vec<crate::program::TriggerSpec>,
        body: ExecutableBody,
        expires: crate::characteristics::ResolvedDuration,
        once: bool,
        bound_target: Option<ObjectId>,
        bound_player: Option<SeatId>,
        bound_regen_entry: Option<StackEntryId>,
        bound_env_objects: Vec<(crate::toolbox::BindingId, Vec<ObjectId>)>,
    ) {
        self.delay_event_trigger_grouped(
            source,
            controller,
            trigger,
            extra_triggers,
            TriggerGrouping::EachOccurrence,
            body,
            expires,
            once,
            bound_target,
            bound_player,
            bound_regen_entry,
            bound_env_objects,
        );
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn delay_event_trigger_grouped(
        &mut self,
        source: SupportedAppearance,
        controller: SeatId,
        trigger: crate::program::TriggerSpec,
        extra_triggers: Vec<crate::program::TriggerSpec>,
        grouping: TriggerGrouping,
        body: ExecutableBody,
        expires: crate::characteristics::ResolvedDuration,
        once: bool,
        bound_target: Option<ObjectId>,
        bound_player: Option<SeatId>,
        bound_regen_entry: Option<StackEntryId>,
        bound_env_objects: Vec<(crate::toolbox::BindingId, Vec<ObjectId>)>,
    ) {
        self.delayed_event_triggers.push(DelayedEventTrigger {
            source,
            controller,
            trigger,
            extra_triggers,
            grouping,
            body,
            expires,
            once,
            bound_target,
            bound_player,
            bound_regen_entry,
            bound_env_objects,
        });
    }
    pub(crate) fn expire_delayed_event_triggers_at_cleanup(
        &mut self,
        active_team: &[SeatId],
        turn: u64,
    ) {
        self.delayed_event_triggers
            .retain(|delay| !delay.expires.expires_at_cleanup_for_team(active_team, turn));
    }
    pub(crate) fn expire_delayed_event_triggers_at_end_of_combat(&mut self) {
        self.delayed_event_triggers
            .retain(|delay| !delay.expires.expires_at_end_of_combat());
    }
    pub(crate) fn expire_delayed_event_triggers_at_turn_start(
        &mut self,
        active: SeatId,
        turn: u64,
    ) {
        self.delayed_event_triggers
            .retain(|delay| !delay.expires.expires_at_turn_start(active, turn));
    }
    pub(crate) fn expire_delayed_event_triggers_on_planeswalk(&mut self) {
        self.delayed_event_triggers.retain(|delay| {
            !matches!(
                delay.expires,
                crate::characteristics::ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilAPlayerPlaneswalks
                )
            )
        });
    }
    pub(crate) fn counters(&self) -> (u64, u64, u64) {
        (self.next_event, self.next_instance, self.next_wave)
    }
    #[cfg(test)]
    pub(crate) fn set_test_next_event(&mut self, next: u64) {
        self.next_event = next;
    }
    #[cfg(test)]
    pub(crate) fn set_test_next_instance(&mut self, next: u64) {
        self.next_instance = next;
    }
    #[cfg(test)]
    pub(crate) fn set_test_next_wave(&mut self, next: u64) {
        self.next_wave = next;
    }
    pub(crate) fn enter_speed_turn(&mut self, number: u64, active: SeatId) {
        match &mut self.current_speed_turn {
            Some((turn_no, seats)) if *turn_no == number => {
                if !seats.contains(&active) {
                    seats.push(active);
                }
            }
            _ => {
                self.current_speed_turn = Some((number, vec![active]));
            }
        }
    }
    pub(crate) fn speed_waiting(&self) -> &BTreeMap<TriggerInstanceId, SeatId> {
        &self.speed_waiting
    }
    pub(crate) fn monarch_waiting(&self) -> &BTreeMap<TriggerInstanceId, (SeatId, Option<SeatId>)> {
        &self.monarch_waiting
    }
    pub(crate) fn take_monarch(
        &mut self,
        id: TriggerInstanceId,
    ) -> Option<(SeatId, Option<SeatId>)> {
        self.monarch_waiting.remove(&id)
    }
    pub(crate) fn expire_attack_triggers(&mut self, _active: SeatId, _skipped: &BTreeSet<SeatId>) {}
    pub(crate) fn delay_emblem_return(
        &mut self,
        emblem: crate::emblem::EmblemId,
        controller: SeatId,
        object: ObjectId,
    ) {
        self.delayed_emblem_returns
            .push((emblem, controller, object));
    }
    pub(crate) fn emblem_waiting(&self) -> &BTreeMap<TriggerInstanceId, WaitingEmblem> {
        &self.emblem_waiting
    }
    pub(crate) fn take_emblem(&mut self, id: TriggerInstanceId) -> Option<WaitingEmblem> {
        self.emblem_waiting.remove(&id)
    }
    pub(crate) fn take_speed(&mut self, id: TriggerInstanceId) -> Option<SeatId> {
        self.speed_waiting.remove(&id)
    }
    pub(crate) fn waiting_count(&self) -> usize {
        self.waiting.len()
            + self.speed_waiting.len()
            + self.monarch_waiting.len()
            + self.emblem_waiting.len()
            + self.delayed_copy_waiting.len()
    }
    pub(crate) fn waiting_controller(&self, id: TriggerInstanceId) -> Option<SeatId> {
        self.waiting
            .get(&id)
            .map(|x| x.controller)
            .or_else(|| self.speed_waiting.get(&id).copied())
            .or_else(|| {
                self.monarch_waiting
                    .get(&id)
                    .map(|(controller, _)| *controller)
            })
            .or_else(|| {
                self.emblem_waiting
                    .get(&id)
                    .map(|waiting| waiting.controller)
            })
            .or_else(|| self.delayed_copy_waiting.get(&id).map(|waiting| waiting.0))
    }
    /// CR 724.1a only removes triggered abilities which are already waiting.
    pub(crate) fn clear_waiting_at_end_turn(&mut self) {
        self.waiting.clear();
        self.speed_waiting.clear();
        self.monarch_waiting.clear();
        self.emblem_waiting.clear();
        self.delayed_copy_waiting.clear();
    }
    pub(crate) fn discard_undone_attack_taps(&mut self, ids: &BTreeSet<TriggerInstanceId>) {
        for id in ids {
            if let Some(instance) = self.waiting.remove(id) {
                self.once_this_turn.remove(&(
                    instance.source.object.id(),
                    instance.granting_effect,
                    instance.definition,
                ));
            }
        }
    }
    pub(crate) fn waiting(&self) -> &BTreeMap<TriggerInstanceId, WaitingInstance> {
        &self.waiting
    }
    pub(crate) fn once_this_turn(
        &self,
    ) -> &BTreeMap<
        (
            ObjectId,
            Option<crate::characteristics::EffectInstanceKey>,
            TriggeredAbilityId,
        ),
        u8,
    > {
        &self.once_this_turn
    }
    pub(crate) fn once_ever(
        &self,
    ) -> &BTreeSet<(
        ObjectId,
        Option<crate::characteristics::EffectInstanceKey>,
        TriggeredAbilityId,
    )> {
        &self.once_ever
    }
    pub(crate) fn start_wave(mut self) -> Result<(Self, PlacementWaveId), TriggerError> {
        let next = self
            .next_wave
            .checked_add(1)
            .ok_or(TriggerError::WaveIdentityExhausted)?;
        let wave = PlacementWaveId(self.next_wave);
        self.next_wave = next;
        Ok((self, wave))
    }
    pub(crate) fn take_waiting(
        mut self,
        ids: &[TriggerInstanceId],
    ) -> Result<(Self, Vec<WaitingInstance>), TriggerError> {
        let mut values = Vec::new();
        for id in ids {
            values.push(
                self.waiting
                    .remove(id)
                    .ok_or(TriggerError::InvalidTriggerOrder)?,
            );
        }
        Ok((self, values))
    }

    pub(crate) fn take_triggering_cause(
        &mut self,
        id: TriggerInstanceId,
    ) -> Option<(crate::program::TriggeredAbilityCause, ObjectId)> {
        self.triggering_causes.remove(&id)
    }

    pub(crate) fn turned_face_up_chosen_x(&self, id: TriggerInstanceId) -> Option<&RulesInteger> {
        self.turned_face_up_chosen_x.get(&id)
    }

    pub(crate) fn take_turned_face_up_chosen_x(
        &mut self,
        id: TriggerInstanceId,
    ) -> Option<RulesInteger> {
        self.turned_face_up_chosen_x.remove(&id)
    }
}

fn turned_face_up_x_for_causes(
    causes: &TriggerCauseSet,
    occurrences: &[EventOccurrence],
) -> Option<RulesInteger> {
    for member in causes.members() {
        if let Some(recorded) = occurrences.iter().find(|row| row.id == member.occurrence)
            && let RulesOccurrence::TurnedFaceUp {
                chosen_x: Some(x), ..
            } = &recorded.value
        {
            return Some(x.clone());
        }
    }
    None
}

fn mana_produced_from_causes(
    causes: &TriggerCauseSet,
    occurrences: &[EventOccurrence],
) -> Option<RulesInteger> {
    let mut found = false;
    let mut total = RulesInteger::from(0);
    for member in causes.members() {
        let Some(recorded) = occurrences.iter().find(|row| row.id == member.occurrence) else {
            continue;
        };
        if let RulesOccurrence::ManaProduced { production, .. } = &recorded.value {
            found = true;
            for amount in production.produced.values() {
                total = total.plus(amount);
            }
        }
    }
    found.then_some(total)
}

fn classify_triggering_cause(
    causes: &TriggerCauseSet,
    occurrences: &[EventOccurrence],
    source_id: ObjectId,
) -> Option<(crate::program::TriggeredAbilityCause, ObjectId)> {
    use crate::program::TriggeredAbilityCause;
    for member in causes.members() {
        let Some(recorded) = occurrences.iter().find(|row| row.id == member.occurrence) else {
            continue;
        };
        match &recorded.value {
            RulesOccurrence::ZoneChange(change)
                if change.after.object.zone() == ObjectZone::Battlefield
                    && change.before.object.zone() != ObjectZone::Battlefield =>
            {
                return Some((TriggeredAbilityCause::Entering, change.after.object.id()));
            }
            RulesOccurrence::AttackersDeclared { selected, .. } => {
                let attacker = match &member.related {
                    TriggerRelated::Combatant(id) | TriggerRelated::AttackedAlone(id) => Some(*id),
                    TriggerRelated::AttackGroup { creatures, .. }
                    | TriggerRelated::DeclaredSubtypeAttackers(creatures) => {
                        creatures.first().copied()
                    }
                    _ => selected
                        .iter()
                        .find(|a| a.attacker == source_id)
                        .or_else(|| selected.first())
                        .map(|a| a.attacker),
                };
                if let Some(id) = attacker {
                    return Some((TriggeredAbilityCause::Attacking, id));
                }
            }
            RulesOccurrence::TurnedFaceUp { after, .. }
            | RulesOccurrence::TurnedFaceUpByEffect { after, .. } => {
                return Some((TriggeredAbilityCause::TurningFaceUp, after.object.id()));
            }
            _ => {}
        }
    }
    None
}

impl TriggerState {
    /// Consume only a tentative owning transaction. Failure returns no partial append/state.
    pub(crate) fn publish(
        mut self,
        cause: EventCause,
        values: Vec<RulesOccurrence>,
        before: &RulesView<'_>,
        after: &RulesView<'_>,
    ) -> Result<RulesTransition<Self, EventId>, TriggerError> {
        validate_event_shape(&values)?;
        let next = self
            .next_event
            .checked_add(1)
            .ok_or(TriggerError::EventIdentityExhausted)?;
        let id = EventId(self.next_event);
        self.next_event = next;
        let mut index = 0;
        let mut occurrences = Vec::new();
        for value in values {
            let (allocated, next) = next_occurrence_index(index)?;
            occurrences.push(EventOccurrence {
                id: OccurrenceId {
                    event: id,
                    index: allocated,
                },
                value,
            });
            index = next;
        }
        let event = RulesEvent {
            id,
            cause,
            occurrences,
        };
        let mut discoveries = Vec::new();
        for (source, _) in self.earthbent_returns.values_mut() {
            if let Some(current) = before.appearance(source.object.id()) {
                *source = current;
            }
        }
        let mut sources = BTreeMap::new();
        let cycled: BTreeSet<_> = event
            .occurrences
            .iter()
            .filter_map(|row| match &row.value {
                RulesOccurrence::ZoneChange(change)
                    if matches!(change.reason, ZoneReason::CycleDiscard { .. }) =>
                {
                    Some(change.after.object.id())
                }
                _ => None,
            })
            .collect();
        let check_suspended = event.occurrences.iter().any(|row| match &row.value {
            RulesOccurrence::StepBegan { position, .. } => {
                position.step == crate::turn::Step::Upkeep
            }
            RulesOccurrence::TimeCounterRemoved { after, .. } => !after.is_positive(),
            _ => false,
        });
        for (view, lookback) in [(before, true), (after, false)] {
            for object in view.cards.iter().filter(|object| {
                matches!(
                    object.zone(),
                    ObjectZone::Battlefield
                        | ObjectZone::Stack
                        | ObjectZone::Graveyard(_)
                        | ObjectZone::Exile
                        | ObjectZone::Command
                ) || (!lookback && cycled.contains(&object.id()))
            }) {
                let current = view
                    .evaluated
                    .get(object.id())
                    .ok_or(TriggerError::InvalidWorld)?;
                if current.object != object.id()
                    || current.controller != object.controller()
                    || current.abilities.source != object.id()
                    || current.abilities.card != object.card_id()
                {
                    return Err(TriggerError::InvalidWorld);
                }
                // Face-down cards in the shared deck cannot trigger. A departing plane
                // still observes its own planeswalk-away event.
                let planar_source = object.zone() == ObjectZone::Command
                    && (current.has_type(CardType::Plane)
                        || current.has_type(CardType::Phenomenon));
                if planar_source
                    && !view.active_planes.contains(&object.id())
                    && !event.occurrences.iter().any(|row| {
                        matches!(row.value,
                        RulesOccurrence::PlanarEvent { plane, .. } if plane == object.id())
                    })
                {
                    continue;
                }
                let suspend = !lookback
                    && object.zone() == ObjectZone::Exile
                    && check_suspended
                    && (matches!(
                        current.printed_text.exile_action,
                        Some(
                            crate::program::ExileAction::Suspend { .. }
                                | crate::program::ExileAction::SuspendX { .. },
                        )
                    ) || view.characteristics.granted_suspend.contains(&object.id()));
                let has_triggers = !current.abilities.triggered.is_empty()
                    || !current.granted_triggers.is_empty()
                    || !current.granted_exalted.is_empty()
                    || !current.granted_combat_keywords.is_empty();
                if !suspend && !has_triggers {
                    continue;
                }
                let mut abilities = Vec::new();
                if suspend {
                    use crate::program::CounterKeyword;
                    let mut free_ids = (0..=u64::MAX).map(TriggeredAbilityId).filter(|id| {
                        !current
                            .printed_text
                            .triggered
                            .iter()
                            .any(|ability| ability.id == *id)
                    });
                    for kind in [
                        CounterKeyword::SuspendUpkeep,
                        CounterKeyword::SuspendLastCounter,
                    ] {
                        let id = free_ids
                            .next()
                            .ok_or(TriggerError::InstanceIdentityExhausted)?;
                        abilities.push((None, std::borrow::Cow::Owned(kind.ability(id))));
                    }
                }
                let scheme_inactive = object.zone() == ObjectZone::Command
                    && current.has_type(crate::program::CardType::Scheme)
                    && view
                        .characteristics
                        .active_ongoing_schemes
                        .as_ref()
                        .is_some_and(|active| !active.contains_key(&object.id()));
                for (effect, granted) in &current.granted_triggers {
                    for ability in granted {
                        if scheme_inactive
                            && !matches!(
                                &*ability.condition.event,
                                crate::program::TriggerEvent::SchemeSetInMotion
                            )
                        {
                            continue;
                        }
                        if ability.condition.functions_in_zone(object.zone())
                            && ability.condition.matches_lookback_pass(lookback)
                        {
                            abilities.push((Some(*effect), std::borrow::Cow::Borrowed(ability)));
                        }
                    }
                }
                for definition in &current.abilities.triggered {
                    let ability = current
                        .printed_text
                        .triggered
                        .iter()
                        .find(|ability| ability.id == *definition)
                        .ok_or(TriggerError::InvalidWorld)?;
                    if scheme_inactive
                        && !matches!(
                            &*ability.condition.event,
                            crate::program::TriggerEvent::SchemeSetInMotion
                        )
                    {
                        continue;
                    }
                    if ability.condition.functions_in_zone(object.zone())
                        && ability.condition.matches_lookback_pass(lookback)
                    {
                        abilities.push((None, std::borrow::Cow::Borrowed(ability)));
                    }
                }
                if !lookback
                    && object.zone() == ObjectZone::Battlefield
                    && event
                        .occurrences
                        .iter()
                        .any(|row| matches!(row.value, RulesOccurrence::AttackersDeclared { .. }))
                {
                    for (&grant, &count) in &current.granted_exalted {
                        for ordinal in 0..count {
                            abilities.push((
                                Some(grant),
                                std::borrow::Cow::Owned(TriggeredAbility::exalted(
                                    TriggeredAbilityId(u64::from(ordinal)),
                                )),
                            ));
                        }
                    }
                }
                if !lookback
                    && object.zone() == ObjectZone::Battlefield
                    && event.occurrences.iter().any(|row| {
                        matches!(
                            row.value,
                            RulesOccurrence::CastCompleted(_)
                                | RulesOccurrence::DamageDealt { .. }
                                | RulesOccurrence::AttackersDeclared { .. }
                                | RulesOccurrence::BlockersDeclared { .. }
                        )
                    })
                {
                    for (&grant, keywords) in &current.granted_combat_keywords {
                        for (index, keyword) in keywords.iter().enumerate() {
                            // Exalted occupies [0, granted_exalted) in the same effect's definition namespace.
                            let exalted = current.granted_exalted.get(&grant).copied().unwrap_or(0);
                            let ordinal = u64::try_from(index)
                                .ok()
                                .and_then(|index| index.checked_add(u64::from(exalted)))
                                .ok_or(TriggerError::InstanceIdentityExhausted)?;
                            let ability = TriggeredAbility::combat_keyword(
                                TriggeredAbilityId(ordinal),
                                keyword.clone(),
                            );
                            abilities.push((Some(grant), std::borrow::Cow::Owned(ability)));
                        }
                    }
                }
                if abilities.is_empty() {
                    continue;
                }
                let source = view
                    .appearance(object.id())
                    .ok_or(TriggerError::InvalidWorld)?;
                let controller = current
                    .controller
                    .or_else(|| planar_source.then(|| view.window.active_player()))
                    .or_else(|| {
                        (suspend
                            || cycled.contains(&object.id())
                            || matches!(
                                object.zone(),
                                ObjectZone::Graveyard(_) | ObjectZone::Exile | ObjectZone::Command
                            ))
                        .then_some(object.owner())
                    })
                    .ok_or(TriggerError::InvalidWorld)?;
                if !after.window.participants().contains(&controller) {
                    continue;
                }
                for (grant, ability) in abilities {
                    sources.insert(
                        (object.id(), grant, ability.id),
                        (source.clone(), controller, ability),
                    );
                }
            }
        }
        // The spell owns each granted trigger. Eligibility is checked after all
        // casting costs have been paid, when a granting permanent may have left.
        for row in &event.occurrences {
            let RulesOccurrence::CastCompleted(cast) = &row.value else {
                continue;
            };
            let spell = cast.spell();
            // CR 707.12: When a copy of a card in another zone (e.g. exile via Panoptic Mirror)
            // is cast, the original card remains in its zone while the cast copy lives on the
            // stack as a `StackKind::SpellCopy`. Its on-cast stack-zone triggered abilities
            // (Cascade, Storm, Eldrazi cast triggers, etc.) trigger from the cast copy.
            if spell.object.zone() != ObjectZone::Stack
                && after.window.entries().iter().any(|e| {
                    e.id() == cast.entry() && matches!(e.kind(), StackKind::SpellCopy { .. })
                })
                && let Some(current) = after.evaluated.get(spell.object.id())
            {
                for ability in &current.printed_text.triggered {
                    if ability.condition.functions_in_zone(ObjectZone::Stack) {
                        sources.insert(
                            (spell.object.id(), None, ability.id),
                            (
                                spell.clone(),
                                cast.controller(),
                                std::borrow::Cow::Borrowed(ability),
                            ),
                        );
                    }
                }
            }
            for permanent in after
                .evaluated
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                for rule in permanent
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&permanent.printed_text.additional_battlefield_abilities)
                {
                    let (id, count) = match rule {
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::ColorlessHandSpellsHaveCascade {
                                    minimum_mana_value,
                                    count,
                                },
                        } => {
                            if permanent.controller != Some(cast.controller())
                                || !spell.colors.is_empty()
                                || spell.cast_origin != Some((cast.controller(), true))
                                || cast.mana_value() < &i64::from(*minimum_mana_value).into()
                            {
                                continue;
                            }
                            (*id, *count)
                        }
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::GrantSpellCascade {
                                    any_player,
                                    matching,
                                    count,
                                    mana_source_trait,
                                    first_with_trait_each_turn,
                                },
                        } => {
                            if (!*any_player && permanent.controller != Some(cast.controller()))
                                || !matching.matches_spell_appearance(spell)
                            {
                                continue;
                            }
                            if let Some(req_trait) = mana_source_trait {
                                let Some(&ord) = cast.mana_trait_ordinals_this_turn.get(req_trait)
                                else {
                                    continue;
                                };
                                if *first_with_trait_each_turn && ord != 1 {
                                    continue;
                                }
                            }
                            (*id, *count)
                        }
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::GrantSpellAbility {
                                    any_player,
                                    matching,
                                    grant,
                                },
                        } if matches!(
                            grant.as_ref(),
                            crate::characteristics::GrantedSpellKeyword::Demonstrate
                        ) =>
                        {
                            if (!*any_player && permanent.controller != Some(cast.controller()))
                                || !matching.matches_spell_appearance(spell)
                            {
                                continue;
                            }
                            if !(permanent.abilities.continuous == Some(*id)
                                || permanent
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(id))
                            {
                                continue;
                            }
                            let grant_key = crate::characteristics::EffectInstanceKey::Static {
                                source: permanent.object,
                                ability: *id,
                            };
                            let ability = TriggeredAbility::demonstrate(TriggeredAbilityId(0));
                            sources.insert(
                                (spell.object.id(), Some(grant_key), ability.id),
                                (
                                    spell.clone(),
                                    cast.controller(),
                                    std::borrow::Cow::Owned(ability),
                                ),
                            );
                            continue;
                        }
                        _ => continue,
                    };
                    if !(permanent.abilities.continuous == Some(id)
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&id))
                    {
                        continue;
                    }
                    let grant = crate::characteristics::EffectInstanceKey::Static {
                        source: permanent.object,
                        ability: id,
                    };
                    for n in 0..count.get() {
                        let ability = TriggeredAbility::cascade(TriggeredAbilityId(u64::from(n)));
                        sources.insert(
                            (spell.object.id(), Some(grant), ability.id),
                            (
                                spell.clone(),
                                cast.controller(),
                                std::borrow::Cow::Owned(ability),
                            ),
                        );
                    }
                }
            }
        }
        for ((object, granting_effect, ability_id), (source, controller, ability)) in sources {
            if (matches!(
                &*ability.condition.event,
                TriggerEvent::Attacks {
                    mode: AttackTriggerMode::FirstThisTurn { .. },
                    ..
                }
            ) || ability
                .condition
                .intervening_if
                .as_ref()
                .is_some_and(crate::toolbox::ConditionExpr::is_source_did_not_attack_this_turn))
                && self.attacked_this_turn(object)
            {
                continue;
            }
            let once_key = (object, granting_effect, ability_id);
            let turn_cap: Option<u8> = match ability.grouping {
                TriggerGrouping::OneOrMoreOnceEachTurn => Some(1),
                TriggerGrouping::MaxPerTurn(limit) => Some(limit),
                _ => None,
            };
            let once_per_instance = ability.grouping == TriggerGrouping::OncePerInstance;
            if once_per_instance && self.once_ever.contains(&once_key) {
                continue;
            }
            let remaining_cap: Option<usize> = turn_cap.map(|limit| {
                usize::from(
                    limit.saturating_sub(self.once_this_turn.get(&once_key).copied().unwrap_or(0)),
                )
            });
            if remaining_cap == Some(0) {
                continue;
            }
            let mut members = Vec::new();
            members
                .try_reserve(event.occurrences.len())
                .map_err(|_| TriggerError::TriggerCauseCapacity)?;
            for occurrence in &event.occurrences {
                match_trigger_event(
                    &ability.condition.event,
                    ability.condition.intervening_if.as_ref(),
                    &ability,
                    &source,
                    controller,
                    occurrence,
                    &event.occurrences,
                    &event.cause,
                    object,
                    ability_id,
                    granting_effect,
                    before,
                    after,
                    &mut members,
                )?;
            }
            if !members.is_empty() {
                if turn_cap.is_some() {
                    let count = self.once_this_turn.entry(once_key).or_insert(0);
                    *count = count.saturating_add(1);
                }
                if once_per_instance {
                    self.once_ever.insert(once_key);
                }
            }
            let target_binds_related_player = std::iter::once(&ability.body.target)
                .chain(
                    ability
                        .body
                        .triggered_modes
                        .iter()
                        .flat_map(|modes| modes.options.iter().map(|option| &option.target)),
                )
                .any(|target| {
                    matches!(
                        target.as_ref(),
                        crate::program::BodyTarget::Object {
                            zone: crate::program::TargetZone::Battlefield,
                            filter,
                        } if filter.has_related_player()
                    )
                });
            let effective_grouping = if target_binds_related_player
                && ability.grouping == TriggerGrouping::OneOrMoreTogether
            {
                TriggerGrouping::OneOrMoreByPlayer
            } else {
                ability.grouping
            };
            for causes in causes::group_matches(id, effective_grouping, members)? {
                let extra = additional_trigger_count(
                    ability.as_ref(),
                    &source,
                    controller,
                    &causes,
                    before,
                    after,
                );
                let mut body = ability.body.clone();
                use crate::program::BodyTarget;
                for target in std::iter::once(&mut body.target).chain(
                    body.triggered_modes.iter_mut().flat_map(|modes| {
                        modes.options.iter_mut().map(|option| &mut option.target)
                    }),
                ) {
                    **target = target
                        .as_ref()
                        .clone()
                        .with_ability_source(source.object.id());
                    if let BodyTarget::Object {
                        zone: crate::program::TargetZone::Battlefield,
                        filter,
                    } = target.as_mut()
                        && filter.has_related_player()
                    {
                        let player = causes
                            .members()
                            .first()
                            .and_then(|c| {
                                c.related_player.or_else(|| match &c.related {
                                    TriggerRelated::ZoneChange { before, after } => {
                                        if before.object.zone() == ObjectZone::Battlefield
                                            && after.object.zone() != ObjectZone::Battlefield
                                        {
                                            before
                                                .object
                                                .controller()
                                                .or(Some(before.object.owner()))
                                        } else {
                                            after
                                                .object
                                                .controller()
                                                .or_else(|| before.object.controller())
                                                .or(Some(after.object.owner()))
                                        }
                                    }
                                    _ => None,
                                })
                            })
                            .ok_or(TriggerError::InvalidTriggerCauses)?;
                        if causes.members().iter().any(|c| {
                            let c_player = c.related_player.or_else(|| match &c.related {
                                TriggerRelated::ZoneChange { before, after } => {
                                    if before.object.zone() == ObjectZone::Battlefield
                                        && after.object.zone() != ObjectZone::Battlefield
                                    {
                                        before.object.controller().or(Some(before.object.owner()))
                                    } else {
                                        after
                                            .object
                                            .controller()
                                            .or_else(|| before.object.controller())
                                            .or(Some(after.object.owner()))
                                    }
                                }
                                _ => None,
                            });
                            c_player != Some(player)
                        }) {
                            return Err(TriggerError::InvalidTriggerCauses);
                        }
                        *filter = filter.bind_related_player(player);
                    }
                }
                if ability.condition.recheck_on_resolution
                    && let Some(cond) = &ability.condition.intervening_if
                {
                    prepend_intervening_if_recheck(&mut body, cond);
                }
                let effective_controller =
                    if matches!(&*ability.condition.event, TriggerEvent::Planar(_)) {
                        causes
                            .members()
                            .first()
                            .and_then(|m| m.related_player)
                            .unwrap_or_else(|| after.window.active_player())
                    } else if source.object.zone() == ObjectZone::Command
                        && (source.types.contains(&CardType::Plane)
                            || source.types.contains(&CardType::Phenomenon))
                    {
                        after.window.active_player()
                    } else {
                        controller
                    };
                // CR 101.2: "This ability triggers only once each turn" (or N times per turn)
                // caps the total trigger instances even when trigger doublers (e.g. Fractured
                // Realm, Panharmonicon) would otherwise add extra instances.
                let effective_extra = match remaining_cap {
                    Some(rem) => extra.min(rem.saturating_sub(1)),
                    None => extra,
                };
                if turn_cap.is_some() && effective_extra > 0 {
                    let count = self.once_this_turn.entry(once_key).or_insert(0);
                    *count = count.saturating_add(u8::try_from(effective_extra).unwrap_or(u8::MAX));
                }
                for _ in 0..=effective_extra {
                    let instance = WaitingInstance {
                        id: TriggerInstanceId(self.next_instance),
                        definition: ability.id,
                        granting_effect,
                        causes: causes.clone(),
                        source: source.clone(),
                        controller: effective_controller,
                        body: body.clone(),
                        upkeep_keyword: match &*ability.condition.event {
                            crate::program::TriggerEvent::Keyword(
                                crate::program::TriggerKeywordEvent::Upkeep(kw),
                            ) => Some(*kw),
                            _ => None,
                        },
                        mana_produced: mana_produced_from_causes(&causes, &event.occurrences),
                        bound_env_objects: Vec::new(),
                        is_mana_ability: ability.is_mana_ability(),
                    };
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.waiting.insert(instance.id, instance.clone());
                    if let Some(cause) = classify_triggering_cause(
                        &instance.causes,
                        &event.occurrences,
                        instance.source.object.id(),
                    ) {
                        self.triggering_causes.insert(instance.id, cause);
                        if let Some(x) =
                            turned_face_up_x_for_causes(&instance.causes, &event.occurrences)
                        {
                            self.turned_face_up_chosen_x.insert(instance.id, x);
                        }
                    }
                    discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                }
            }
        }
        // Match active event-driven delayed triggers (CR 603.7).
        if !self.delayed_event_triggers.is_empty() {
            let existing = std::mem::take(&mut self.delayed_event_triggers);
            let mut retained = Vec::with_capacity(existing.len());
            for delay in existing {
                let expired_by_state = match delay.expires {
                    crate::characteristics::ResolvedDuration::WhileAbilitySourceTapped
                    | crate::characteristics::ResolvedDuration::WhileSourceTapped { .. } => !after
                        .evaluated
                        .get(delay.source.object.id())
                        .is_some_and(|o| {
                            o.zone == ObjectZone::Battlefield && o.tapped == Some(true)
                        }),
                    crate::characteristics::ResolvedDuration::WhileAbilitySourceOnBattlefield => {
                        !after
                            .evaluated
                            .get(delay.source.object.id())
                            .is_some_and(|o| o.zone == ObjectZone::Battlefield)
                    }
                    crate::characteristics::ResolvedDuration::WhileSourceOnBattlefield {
                        source: watched,
                    } => !after
                        .evaluated
                        .get(watched)
                        .is_some_and(|o| o.zone == ObjectZone::Battlefield),
                    crate::characteristics::ResolvedDuration::WhileObjectInZone {
                        zone,
                        watched,
                    } => match watched.or(delay.bound_target) {
                        Some(obj_id) => !after.evaluated.get(obj_id).is_some_and(|o| match zone {
                            crate::program::SourceZoneFilter::Battlefield
                            | crate::program::SourceZoneFilter::AnyBattlefield => {
                                o.zone == ObjectZone::Battlefield
                            }
                            crate::program::SourceZoneFilter::Exile
                            | crate::program::SourceZoneFilter::LinkedExile => {
                                o.zone == ObjectZone::Exile
                            }
                            crate::program::SourceZoneFilter::OpponentExile => {
                                o.zone == ObjectZone::Exile
                                    && player_matches(
                                        PlayerRelation::Opponent,
                                        delay.controller,
                                        o.owner,
                                        after,
                                    )
                            }
                            crate::program::SourceZoneFilter::Graveyard => {
                                o.zone == ObjectZone::Graveyard(delay.controller)
                            }
                            crate::program::SourceZoneFilter::AnyGraveyard => {
                                matches!(o.zone, ObjectZone::Graveyard(_))
                            }
                            crate::program::SourceZoneFilter::OpponentGraveyard => {
                                matches!(o.zone, ObjectZone::Graveyard(s) if player_matches(PlayerRelation::Opponent, delay.controller, s, after))
                            }
                            crate::program::SourceZoneFilter::Hand => {
                                o.zone == ObjectZone::Hand(delay.controller)
                            }
                            crate::program::SourceZoneFilter::OpponentHand => {
                                matches!(o.zone, ObjectZone::Hand(s) if player_matches(PlayerRelation::Opponent, delay.controller, s, after))
                            }
                            crate::program::SourceZoneFilter::HandOrGraveyard => {
                                o.zone == ObjectZone::Hand(delay.controller)
                                    || o.zone == ObjectZone::Graveyard(delay.controller)
                            }
                            crate::program::SourceZoneFilter::YourLibrary => {
                                o.zone == ObjectZone::Library(delay.controller)
                            }
                            crate::program::SourceZoneFilter::CommandZone => {
                                o.zone == ObjectZone::Command
                            }
                            _ => false,
                        }),
                        None => true,
                    },
                    crate::characteristics::ResolvedDuration::WhileControllingAbilitySource
                    | crate::characteristics::ResolvedDuration::WhileSourceControlled { .. } => {
                        !after.evaluated.get(delay.source.object.id()).is_some_and(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(delay.controller)
                        })
                    }
                    crate::characteristics::ResolvedDuration::WhileControllingTappedAbilitySource
                    | crate::characteristics::ResolvedDuration::WhileSourceControlledAndTapped {
                        ..
                    } => !after.evaluated.get(delay.source.object.id()).is_some_and(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.tapped == Some(true)
                            && o.controller == Some(delay.controller)
                    }),
                    crate::characteristics::ResolvedDuration::WhilePlayerHasCounter {
                        player,
                        ref counter,
                    } => !player.or(delay.bound_player).is_some_and(|seat| {
                        after
                            .characteristics
                            .player_counter_count(seat, counter)
                            .is_positive()
                    }),
                    _ => false,
                };
                if expired_by_state {
                    continue;
                }
                let mut matched_batches: Vec<(
                    Vec<TriggerCauseMember>,
                    Option<&crate::toolbox::ConditionExpr>,
                )> = Vec::new();
                for spec in std::iter::once(&delay.trigger).chain(delay.extra_triggers.iter()) {
                    let synth_ability = crate::program::TriggeredAbility {
                        id: TriggeredAbilityId(0),
                        condition: spec.clone(),
                        grouping: delay.grouping,
                        body: delay.body.clone(),
                    };
                    let bound_is_damage_source = delay.bound_target.is_some()
                        && matches!(
                            *spec.event,
                            crate::program::TriggerEvent::Dies {
                                mode: crate::program::DiesTriggerMode::DamagedBySource,
                                ..
                            }
                        );
                    let match_source_id = if bound_is_damage_source {
                        delay.bound_target.unwrap_or(delay.source.object.id())
                    } else {
                        delay.source.object.id()
                    };
                    let mut spec_members = Vec::new();
                    for occurrence in &event.occurrences {
                        if let Some(expected_entry) = delay.bound_regen_entry
                            && let RulesOccurrence::PermanentRegenerated {
                                entry: regen_entry, ..
                            } = occurrence.value
                            && regen_entry != expected_entry
                        {
                            continue;
                        }
                        match_trigger_event(
                            &synth_ability.condition.event,
                            synth_ability.condition.intervening_if.as_ref(),
                            &synth_ability,
                            &delay.source,
                            delay.controller,
                            occurrence,
                            &event.occurrences,
                            &event.cause,
                            match_source_id,
                            synth_ability.id,
                            None,
                            before,
                            after,
                            &mut spec_members,
                        )?;
                    }
                    if !bound_is_damage_source && let Some(bound_id) = delay.bound_target {
                        spec_members.retain(|m| {
                            m.subject_object_id() == Some(bound_id)
                                || matches!(
                                    &m.related,
                                    TriggerRelated::ZoneChange { before, .. }
                                        if before.object.id() == bound_id
                                )
                        });
                    }
                    if let Some(seat) = delay.bound_player {
                        for member in &mut spec_members {
                            member.related_player = Some(seat);
                        }
                    }
                    if !spec_members.is_empty() {
                        let recheck = spec
                            .recheck_on_resolution
                            .then_some(spec.intervening_if.as_ref())
                            .flatten();
                        if delay.grouping != crate::program::TriggerGrouping::EachOccurrence
                            && let Some((existing_members, _)) = matched_batches
                                .iter_mut()
                                .find(|(_, existing_recheck)| *existing_recheck == recheck)
                        {
                            existing_members.extend(spec_members);
                        } else {
                            matched_batches.push((spec_members, recheck));
                        }
                        if delay.once
                            && delay.grouping == crate::program::TriggerGrouping::EachOccurrence
                        {
                            break;
                        }
                    }
                }
                let fired = !matched_batches.is_empty();
                if fired {
                    'emit_delay: for (members, recheck_cond) in matched_batches {
                        for causes in causes::group_matches(id, delay.grouping, members)? {
                            let mut delayed_body = delay.body.clone();
                            if let Some(cond) = recheck_cond {
                                prepend_intervening_if_recheck(&mut delayed_body, cond);
                            }
                            let is_mana_ability = !delayed_body.requires_target()
                                && delayed_body.could_add_mana()
                                && delay.trigger.event.triggers_from_mana_ability();
                            let instance = WaitingInstance {
                                id: TriggerInstanceId(self.next_instance),
                                definition: TriggeredAbilityId(0),
                                granting_effect: None,
                                causes,
                                source: delay.source.clone(),
                                controller: delay.controller,
                                body: delayed_body,
                                upkeep_keyword: None,
                                mana_produced: None,
                                bound_env_objects: delay.bound_env_objects.clone(),
                                is_mana_ability,
                            };
                            self.next_instance = self
                                .next_instance
                                .checked_add(1)
                                .ok_or(TriggerError::InstanceIdentityExhausted)?;
                            self.waiting.insert(instance.id, instance.clone());
                            discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                            if delay.once {
                                break 'emit_delay;
                            }
                        }
                    }
                }
                if !(delay.once && fired) {
                    retained.push(delay);
                }
            }
            self.delayed_event_triggers = retained;
        }
        for occurrence in &event.occurrences {
            if let RulesOccurrence::CastCompleted(cast) = &occurrence.value
                && let Some(stack) = after
                    .window
                    .entries()
                    .iter()
                    .find(|entry| entry.id() == cast.entry())
                && !stack.granted_replicate.is_empty()
                && let Some(spell) = after.evaluated.get(cast.spell().object.id())
            {
                for grant in after.evaluated.replicate_grants(cast.controller(), spell) {
                    let Some(&index) = stack.granted_replicate.get(&grant) else {
                        continue;
                    };
                    let ability = TriggeredAbility::spell_copies(
                        TriggeredAbilityId(0),
                        crate::program::CastCopyKeyword::Replicate(index),
                    );
                    let causes = TriggerCauseSet::new(
                        id,
                        TriggerCauseKey::Occurrence(occurrence.id),
                        vec![TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(cast.controller()),
                            related: TriggerRelated::SpellCast(cast.clone()),
                        }],
                    )?;
                    let instance = WaitingInstance {
                        id: TriggerInstanceId(self.next_instance),
                        definition: ability.id,
                        granting_effect: Some(grant),
                        causes,
                        source: cast.spell().clone(),
                        controller: cast.controller(),
                        body: ability.body,
                        upkeep_keyword: None,
                        mana_produced: None,
                        bound_env_objects: Vec::new(),
                        is_mana_ability: false,
                    };
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.waiting.insert(instance.id, instance.clone());
                    if let Some(cause) = classify_triggering_cause(
                        &instance.causes,
                        &event.occurrences,
                        instance.source.object.id(),
                    ) {
                        self.triggering_causes.insert(instance.id, cause);
                        if let Some(x) =
                            turned_face_up_x_for_causes(&instance.causes, &event.occurrences)
                        {
                            self.turned_face_up_chosen_x.insert(instance.id, x);
                        }
                    }
                    discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                }
            }
            if let RulesOccurrence::CastCompleted(cast) = &occurrence.value
                && SpellFilter::instant_or_sorcery().matches_spell_appearance(cast.spell())
                && self.watches_next_spell(cast.controller())
            {
                if cast.copy_source.is_none() {
                    return Err(TriggerError::InvalidWorld);
                }
                self.match_next_spell_or_loyalty(
                    occurrence.id,
                    cast.controller(),
                    &mut discoveries,
                    |colors| DelayedCopyAction::SpellTwice(cast.clone(), colors),
                )?;
            }
            if let RulesOccurrence::ZoneChange(change) = &occurrence.value
                && change.before.object.zone() == ObjectZone::Battlefield
                && change.after.object.zone() != ObjectZone::Battlefield
                && let Some((source, controller)) =
                    self.earthbent_returns.remove(&change.before.object.id())
                && !change.before.object.is_token()
                && matches!(
                    change.after.object.zone(),
                    ObjectZone::Graveyard(_) | ObjectZone::Exile
                )
            {
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        },
                    }],
                )?;
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    causes,
                    source,
                    controller,
                    body: ExecutableBody::new(
                        crate::program::BodyTarget::None,
                        vec![crate::program::Instruction::MutateObject(Box::new(
                            crate::toolbox::MutateObjectSpec::return_earthbent_card(),
                        ))],
                    ),
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
        }
        for occurrence in &event.occurrences {
            if let RulesOccurrence::CommanderTypeManaSpent {
                source,
                player,
                units,
            } = &occurrence.value
            {
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*player),
                        related: TriggerRelated::ManaSource(source.object.id()),
                    }],
                )?;
                for _ in 0..units
                    .to_usize()
                    .ok_or(TriggerError::InstanceIdentityExhausted)?
                {
                    let instance = WaitingInstance {
                        id: TriggerInstanceId(self.next_instance),
                        definition: TriggeredAbilityId(0),
                        granting_effect: None,
                        causes: causes.clone(),
                        source: source.as_ref().clone(),
                        controller: *player,
                        body: ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::MutatePlayer(Box::new(
                                crate::toolbox::MutatePlayerSpec::scry(
                                    crate::program::ResolvingPlayer::Controller,
                                    crate::program::ValueExpr::Literal(1.into()),
                                ),
                            ))],
                        ),
                        upkeep_keyword: None,
                        mana_produced: None,
                        bound_env_objects: Vec::new(),
                        is_mana_ability: false,
                    };
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.waiting.insert(instance.id, instance.clone());
                    if let Some(cause) = classify_triggering_cause(
                        &instance.causes,
                        &event.occurrences,
                        instance.source.object.id(),
                    ) {
                        self.triggering_causes.insert(instance.id, cause);
                        if let Some(x) =
                            turned_face_up_x_for_causes(&instance.causes, &event.occurrences)
                        {
                            self.turned_face_up_chosen_x.insert(instance.id, x);
                        }
                    }
                    discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                }
            }
            if let RulesOccurrence::ManaSpendTriggered {
                source,
                player,
                body,
                stack_subject,
                units,
            } = &occurrence.value
            {
                let related = match stack_subject {
                    Some(entry_id) => TriggerRelated::TargetingEntry(*entry_id),
                    None => TriggerRelated::ManaSource(source.object.id()),
                };
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*player),
                        related,
                    }],
                )?;
                for _ in 0..units
                    .to_usize()
                    .ok_or(TriggerError::InstanceIdentityExhausted)?
                {
                    let instance = WaitingInstance {
                        id: TriggerInstanceId(self.next_instance),
                        definition: TriggeredAbilityId(0),
                        granting_effect: None,
                        causes: causes.clone(),
                        source: source.as_ref().clone(),
                        controller: *player,
                        body: body.as_ref().clone(),
                        upkeep_keyword: None,
                        mana_produced: None,
                        bound_env_objects: Vec::new(),
                        is_mana_ability: false,
                    };
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.waiting.insert(instance.id, instance.clone());
                    if let Some(cause) = classify_triggering_cause(
                        &instance.causes,
                        &event.occurrences,
                        instance.source.object.id(),
                    ) {
                        self.triggering_causes.insert(instance.id, cause);
                        if let Some(x) =
                            turned_face_up_x_for_causes(&instance.causes, &event.occurrences)
                        {
                            self.turned_face_up_chosen_x.insert(instance.id, x);
                        }
                    }
                    discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                }
            }
            if let RulesOccurrence::GraveyardReturnPaid {
                source,
                controller,
                mana_value,
            } = &occurrence.value
            {
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*controller),
                        related: TriggerRelated::GraveyardReturnPaid {
                            mana_value: mana_value.clone(),
                        },
                    }],
                )?;
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    causes,
                    source: source.as_ref().clone(),
                    controller: *controller,
                    body: ExecutableBody::new(
                        crate::program::BodyTarget::filtered_own_graveyard(
                            crate::program::ObjectFilter::creature(),
                        ),
                        vec![crate::program::Instruction::ZoneOp(Box::new(
                            crate::toolbox::ZoneOpSpec::return_graveyard_creature_with_corpse(
                                mana_value.clone(),
                            ),
                        ))],
                    ),
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
            if let RulesOccurrence::ReflexiveTrigger {
                source,
                controller,
                body,
                chosen_x,
                subject,
                related_player,
            } = &occurrence.value
            {
                let effective_related_player = related_player.or(Some(*controller));
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: effective_related_player,
                        related: TriggerRelated::ReflexiveTrigger {
                            chosen_x: chosen_x.clone(),
                            subject: *subject,
                        },
                    }],
                )?;
                let mut instance_body = body.as_ref().clone();
                instance_body.target =
                    Box::new(instance_body.target.with_ability_source(source.object.id()));
                if let Some(player) = effective_related_player {
                    match &mut *instance_body.target {
                        crate::program::BodyTarget::Object { filter, .. }
                            if filter.has_related_player() =>
                        {
                            *filter = filter.bind_related_player(player);
                        }
                        crate::program::BodyTarget::MultiTarget(spec) => {
                            for slot in &mut spec.slots {
                                if let crate::program::SingleTargetKind::Object { filter, .. } =
                                    &mut slot.kind
                                    && filter.has_related_player()
                                {
                                    *filter = filter.bind_related_player(player);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    causes,
                    source: source.as_ref().clone(),
                    controller: *controller,
                    body: instance_body,
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
            if let RulesOccurrence::ReflexiveDiscardDamage {
                source,
                controller,
                amount,
            } = &occurrence.value
            {
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*controller),
                        related: TriggerRelated::ReflexiveDiscardDamage {
                            amount: amount.clone(),
                        },
                    }],
                )?;
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    causes,
                    source: source.as_ref().clone(),
                    controller: *controller,
                    body: ExecutableBody::new(
                        crate::program::BodyTarget::filtered_permanent(
                            crate::program::ObjectFilter::creature_or_planeswalker(),
                        ),
                        vec![crate::program::Instruction::DealDamage(Box::new(
                            crate::toolbox::DealDamageSpec {
                                source: crate::toolbox::DamageSourceQuery::EntrySource,
                                recipients: crate::toolbox::DamageTargetQuery::Targets,
                                amount: crate::program::DamageAmountSpec::Expr(
                                    crate::program::ValueExpr::Literal(amount.clone()),
                                ),
                                exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                            },
                        ))],
                    ),
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
            if let RulesOccurrence::MiracleRevealed { object } = &occurrence.value {
                let controller = object.object.owner();
                if object.object.zone() != ObjectZone::Hand(controller) {
                    return Err(TriggerError::InvalidWorld);
                }
                let mut matched_any = false;
                let has_granted_miracle = after
                    .evaluated
                    .get(object.object.id())
                    .is_some_and(|revealed_chars| {
                        after.evaluated.objects.values().any(|perm| {
                            perm.zone == ObjectZone::Battlefield
                                && perm.controller.is_some()
                                && after.appearance(perm.object).is_some_and(|source_app| {
                                    perm.active_battlefield_rules().any(|rule| {
                                        matches!(
                                            rule,
                                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                                permission:
                                                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                                                        any_player,
                                                        matching,
                                                        grant,
                                                    },
                                                ..
                                            } if matches!(
                                                grant.as_ref(),
                                                crate::characteristics::GrantedSpellKeyword::Miracle(_)
                                            ) && (*any_player || perm.controller == Some(controller))
                                                && matching::matches_evaluated_permanent(
                                                    matching.object,
                                                    &source_app,
                                                    perm.controller.unwrap_or(controller),
                                                    revealed_chars,
                                                    after,
                                                )
                                        )
                                    })
                                })
                        })
                    });
                if object.printed_text.miracle.is_some() || has_granted_miracle {
                    matched_any = true;
                    let causes = TriggerCauseSet::new(
                        id,
                        TriggerCauseKey::Occurrence(occurrence.id),
                        vec![TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::MiracleRevealed(object.object.id()),
                        }],
                    )?;
                    let instance = WaitingInstance {
                        id: TriggerInstanceId(self.next_instance),
                        definition: TriggeredAbilityId(0),
                        granting_effect: None,
                        causes,
                        source: object.as_ref().clone(),
                        controller,
                        body: ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::StackOp(Box::new(
                                crate::toolbox::StackOpSpec::miracle_cast(object.object.id()),
                            ))],
                        ),
                        upkeep_keyword: None,
                        mana_produced: None,
                        bound_env_objects: Vec::new(),
                        is_mana_ability: false,
                    };
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.waiting.insert(instance.id, instance.clone());
                    discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                }
                if let Some(revealed_chars) = after.evaluated.get(object.object.id()) {
                    for perm in after.evaluated.objects.values() {
                        if perm.zone != ObjectZone::Battlefield
                            || perm.controller != Some(controller)
                        {
                            continue;
                        }
                        let Some(source_app) = after.appearance(perm.object) else {
                            continue;
                        };
                        for rule in perm.active_battlefield_rules() {
                            if let crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule:
                                    crate::characteristics::StaticDrawRule::RevealFirstCardDrawn {
                                        filter,
                                        body,
                                    },
                                ..
                            } = rule
                            {
                                matched_any = true;
                                if matching::matches_evaluated_permanent(
                                    **filter,
                                    &source_app,
                                    controller,
                                    revealed_chars,
                                    after,
                                ) {
                                    let causes = TriggerCauseSet::new(
                                        id,
                                        TriggerCauseKey::Occurrence(occurrence.id),
                                        vec![TriggerCauseMember {
                                            occurrence: occurrence.id,
                                            related_player: Some(controller),
                                            related: TriggerRelated::MiracleRevealed(
                                                object.object.id(),
                                            ),
                                        }],
                                    )?;
                                    let instance = WaitingInstance {
                                        id: TriggerInstanceId(self.next_instance),
                                        definition: TriggeredAbilityId(0),
                                        granting_effect: None,
                                        causes,
                                        source: source_app.clone(),
                                        controller,
                                        body: body.as_ref().clone(),
                                        upkeep_keyword: None,
                                        mana_produced: None,
                                        bound_env_objects: Vec::new(),
                                        is_mana_ability: false,
                                    };
                                    self.next_instance = self
                                        .next_instance
                                        .checked_add(1)
                                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                                    self.waiting.insert(instance.id, instance.clone());
                                    discoveries
                                        .push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                                }
                            }
                        }
                    }
                }
                if !matched_any {
                    return Err(TriggerError::InvalidWorld);
                }
            }
            // CR 702.74a / 400.7b: A permanent cast via a granted Evoke cost (even if the
            // Evoke granter left the battlefield during CR 601.2h) triggers its Evoke sacrifice
            // ability when it enters the battlefield.
            if let RulesOccurrence::ZoneChange(change) = &occurrence.value
                && change.before.object.zone() == ObjectZone::Stack
                && change.after.object.zone() == ObjectZone::Battlefield
                && after
                    .characteristics
                    .evoked
                    .contains(&change.after.object.id())
                && !change.after.printed_text.triggered.iter().any(|ab| {
                    matches!(
                        &*ab.condition.event,
                        TriggerEvent::Enters {
                            cast_origin: Some(crate::program::CastEntryKind::Evoked),
                            ..
                        }
                    )
                })
                && let Some(controller) = change.after.object.controller()
            {
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        },
                    }],
                )?;
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    causes,
                    source: change.after.clone(),
                    controller,
                    body: ExecutableBody::new(
                        crate::program::BodyTarget::None,
                        vec![crate::program::Instruction::MutateObject(Box::new(
                            crate::toolbox::MutateObjectSpec::sacrifice_evoked(),
                        ))],
                    ),
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
            if let RulesOccurrence::ZoneChange(change) = &occurrence.value
                && change.madness
            {
                let source = &change.after;
                let controller = source.object.owner();
                if source.object.zone() != ObjectZone::Exile
                    || change.before.object.zone() != ObjectZone::Hand(controller)
                    || change.before.printed_text.madness.is_none()
                {
                    return Err(TriggerError::InvalidWorld);
                }
                let causes = TriggerCauseSet::new(
                    id,
                    TriggerCauseKey::Occurrence(occurrence.id),
                    vec![TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::Discard {
                            player: controller,
                            before: change.before.clone(),
                            after: source.clone(),
                        },
                    }],
                )?;
                let instance = WaitingInstance {
                    id: TriggerInstanceId(self.next_instance),
                    definition: TriggeredAbilityId(0),
                    granting_effect: None,
                    causes,
                    source: source.clone(),
                    controller,
                    body: ExecutableBody::new(
                        crate::program::BodyTarget::None,
                        vec![crate::program::Instruction::StackOp(Box::new(
                            crate::toolbox::StackOpSpec::madness_cast(),
                        ))],
                    ),
                    upkeep_keyword: None,
                    mana_produced: None,
                    bound_env_objects: Vec::new(),
                    is_mana_ability: false,
                };
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.waiting.insert(instance.id, instance.clone());
                discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
            }
            if let RulesOccurrence::StepBegan { position, active } = &occurrence.value {
                use crate::{program::Instruction, turn::Step};
                if position.step == Step::End {
                    for (emblem, controller, object) in
                        std::mem::take(&mut self.delayed_emblem_returns)
                    {
                        let instance = TriggerInstanceId(self.next_instance);
                        self.next_instance = self
                            .next_instance
                            .checked_add(1)
                            .ok_or(TriggerError::InstanceIdentityExhausted)?;
                        self.emblem_waiting.insert(
                            instance,
                            WaitingEmblem {
                                emblem,
                                controller,
                                body: ExecutableBody::new(
                                    crate::program::BodyTarget::None,
                                    vec![Instruction::ZoneOp(Box::new(
                                        crate::toolbox::ZoneOpSpec::return_delayed_graveyard_card(
                                            object,
                                        ),
                                    ))],
                                ),
                                trigger: None,
                            },
                        );
                        discoveries.push(RulesRecord::EmblemTriggerDiscovered {
                            instance,
                            controller,
                            emblem,
                            cause: occurrence.id,
                        });
                    }
                }
                self.delayed_steps.retain(|delay| match &delay.action {
                    DelayedStepAction::ExecuteBody {
                        max_turn: Some(max),
                        ..
                    } => position.number <= *max,
                    DelayedStepAction::DelaySpellTick { exiled, .. } => after
                        .cards
                        .get(*exiled)
                        .is_some_and(|c| c.zone() == ObjectZone::Exile),
                    _ => true,
                });
                let mut ready = self
                    .delayed_steps
                    .extract_if(.., |delay| match &delay.action {
                        DelayedStepAction::Exile { step, .. }
                        | DelayedStepAction::Sacrifice { step, .. } => position.step == *step,
                        DelayedStepAction::ReturnExiledWithCounters { .. }
                        | DelayedStepAction::ReturnPermanentToHand(_)
                        | DelayedStepAction::Cast { .. }
                        | DelayedStepAction::Unearth(_) => position.step == Step::End,
                        DelayedStepAction::Rebound(_) => {
                            position.step == Step::Upkeep
                                && after
                                    .characteristics
                                    .is_active_seat(*active, delay.controller)
                        }
                        DelayedStepAction::DelaySpellTick { .. } => false,
                        DelayedStepAction::ExecuteBody {
                            step,
                            own_step_only,
                            step_owner,
                            min_turn,
                            max_turn,
                            ..
                        } => {
                            let turn_ok = min_turn.is_none_or(|min| position.number >= min)
                                && max_turn.is_none_or(|max| position.number <= max);
                            let owner_ok = match step_owner {
                                Some(seat) => after.characteristics.is_active_seat(*active, *seat),
                                None => {
                                    !*own_step_only
                                        || after
                                            .characteristics
                                            .is_active_seat(*active, delay.controller)
                                }
                            };
                            step.matches(position.step) && turn_ok && owner_ok
                        }
                    })
                    .collect::<Vec<_>>();
                // Recurring upkeep triggers for delayed-exile spells remain registered until
                // the card leaves exile or its last delay counter is removed.
                if position.step == Step::Upkeep {
                    for delay in &self.delayed_steps {
                        if let DelayedStepAction::DelaySpellTick { owner, .. } = delay.action
                            && after.characteristics.is_active_seat(*active, owner)
                        {
                            ready.push(delay.clone());
                        }
                    }
                }
                let copies = self
                    .delayed_copy_steps
                    .extract_if(.., |(_, _, step, _)| position.step == *step)
                    .collect::<Vec<_>>();
                for (controller, original, _, action) in copies {
                    let instance = TriggerInstanceId(self.next_instance);
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.delayed_copy_waiting
                        .insert(instance, (controller, original, action));
                    discoveries.push(RulesRecord::DelayedCopyTriggerDiscovered {
                        instance,
                        controller,
                        original,
                        cause: occurrence.id,
                    });
                }
                for DelayedStepTrigger {
                    source,
                    controller,
                    action,
                } in ready
                {
                    let delayed_body = if let DelayedStepAction::ExecuteBody { body, .. } = action {
                        let mut b = *body;
                        b.target = Box::new(b.target.with_ability_source(source.object.id()));
                        b
                    } else {
                        let instructions = match action {
                            DelayedStepAction::Exile { objects, .. } => {
                                vec![Instruction::ZoneOp(Box::new(
                                    crate::toolbox::ZoneOpSpec::exile_delayed_objects(objects),
                                ))]
                            }
                            DelayedStepAction::Sacrifice { objects, .. } => {
                                vec![Instruction::ZoneOp(Box::new(
                                    crate::toolbox::ZoneOpSpec::sacrifice_delayed_objects(objects),
                                ))]
                            }
                            DelayedStepAction::Cast { object, kind } => {
                                vec![Instruction::StackOp(Box::new(
                                    crate::toolbox::StackOpSpec::end_step_cast(
                                        kind,
                                        object,
                                        position.number,
                                    ),
                                ))]
                            }
                            DelayedStepAction::ReturnExiledWithCounters {
                                objects,
                                owner_controls,
                            } => {
                                vec![Instruction::ZoneOp(Box::new(
                                    crate::toolbox::ZoneOpSpec::return_delayed_exile_with_counters(
                                        objects,
                                        owner_controls,
                                    ),
                                ))]
                            }
                            DelayedStepAction::ReturnPermanentToHand(object) => {
                                vec![Instruction::ZoneOp(Box::new(
                                    crate::toolbox::ZoneOpSpec::return_delayed_permanent_to_hand(
                                        object,
                                    ),
                                ))]
                            }
                            DelayedStepAction::Unearth(object) => {
                                vec![Instruction::MutateObject(Box::new(
                                    crate::toolbox::MutateObjectSpec::exile_unearthed(object),
                                ))]
                            }
                            DelayedStepAction::Rebound(object) => {
                                vec![Instruction::StackOp(Box::new(
                                    crate::toolbox::StackOpSpec::rebound_cast(object),
                                ))]
                            }
                            DelayedStepAction::DelaySpellTick { exiled, .. } => {
                                vec![Instruction::StackOp(Box::new(
                                    crate::toolbox::StackOpSpec::tick_delayed_exiled_spell(exiled),
                                ))]
                            }
                            DelayedStepAction::ExecuteBody { .. } => unreachable!(),
                        };
                        ExecutableBody::new(crate::program::BodyTarget::None, instructions)
                    };
                    let causes = TriggerCauseSet::new(
                        id,
                        TriggerCauseKey::Occurrence(occurrence.id),
                        vec![TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*active),
                            related: TriggerRelated::Step {
                                position: *position,
                                active: *active,
                            },
                        }],
                    )?;
                    let instance = WaitingInstance {
                        id: TriggerInstanceId(self.next_instance),
                        definition: TriggeredAbilityId(0),
                        granting_effect: None,
                        causes,
                        source,
                        controller,
                        body: delayed_body,
                        upkeep_keyword: None,
                        mana_produced: None,
                        bound_env_objects: Vec::new(),
                        is_mana_ability: false,
                    };
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.waiting.insert(instance.id, instance.clone());
                    if let Some(cause) = classify_triggering_cause(
                        &instance.causes,
                        &event.occurrences,
                        instance.source.object.id(),
                    ) {
                        self.triggering_causes.insert(instance.id, cause);
                        if let Some(x) =
                            turned_face_up_x_for_causes(&instance.causes, &event.occurrences)
                        {
                            self.turned_face_up_chosen_x.insert(instance.id, x);
                        }
                    }
                    discoveries.push(RulesRecord::TriggerDiscovered(Box::new(instance)));
                }
            }
        }
        if let Some((turn_no, active_seats)) = self.current_speed_turn.clone() {
            for active in active_seats {
                let turn_id = (turn_no, active);
                let speed = before
                    .characteristics
                    .speed
                    .get(&active)
                    .copied()
                    .unwrap_or(0);
                if (1..4).contains(&speed) && !self.speed_triggered_turn.contains(&turn_id) {
                    let causes = event
                        .occurrences
                        .iter()
                        .filter_map(|row| {
                            matches!(
                                &row.value,
                                RulesOccurrence::LifeChanged(change)
                                    if change.kind == crate::life::LifeChangeKind::Loss
                                        && player_matches(
                                            PlayerRelation::Opponent,
                                            active,
                                            change.player,
                                            after,
                                        )
                            )
                            .then_some(row.id)
                        })
                        .collect::<Vec<_>>();
                    if !causes.is_empty() {
                        let instance = TriggerInstanceId(self.next_instance);
                        self.next_instance = self
                            .next_instance
                            .checked_add(1)
                            .ok_or(TriggerError::InstanceIdentityExhausted)?;
                        self.speed_triggered_turn.insert(turn_id);
                        self.speed_waiting.insert(instance, active);
                        discoveries.push(RulesRecord::SpeedTriggerDiscovered {
                            instance,
                            controller: active,
                            causes,
                        });
                    }
                }
            }
        }
        if let Some(monarch) = before.characteristics.monarch {
            for row in &event.occurrences {
                let action = match &row.value {
                    RulesOccurrence::StepBegan { position, active }
                        if after.characteristics.is_active_seat(*active, monarch)
                            && position.step == crate::turn::Step::End =>
                    {
                        Some(None)
                    }
                    RulesOccurrence::DamageDealt {
                        damage,
                        kind: DamageKind::Combat,
                        ..
                    } if damage.target == crate::damage::DamageRecipient::Player(monarch)
                        && matches!(damage.source.id(), crate::damage::DamageSourceId::Object(id) if before.evaluated.get(id).is_some_and(|object| object.is_creature())) =>
                    {
                        Some(Some(damage.source.controller()))
                    }
                    _ => None,
                };
                if let Some(beneficiary) = action {
                    let instance = TriggerInstanceId(self.next_instance);
                    self.next_instance = self
                        .next_instance
                        .checked_add(1)
                        .ok_or(TriggerError::InstanceIdentityExhausted)?;
                    self.monarch_waiting
                        .insert(instance, (monarch, beneficiary));
                    discoveries.push(RulesRecord::MonarchTriggerDiscovered {
                        instance,
                        controller: monarch,
                        beneficiary,
                        causes: vec![row.id],
                    });
                }
            }
        }
        for row in &event.occurrences {
            let RulesOccurrence::StepBegan { position, active } = &row.value else {
                continue;
            };
            if position.step != crate::turn::Step::Upkeep {
                continue;
            }
            for emblem in before.characteristics.emblems.values() {
                let crate::emblem::EmblemDefinition::UpkeepDamage { amount } = &emblem.definition
                else {
                    continue;
                };
                if !after
                    .characteristics
                    .is_active_seat(*active, emblem.controller)
                {
                    continue;
                }
                let instance = TriggerInstanceId(self.next_instance);
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.emblem_waiting.insert(
                    instance,
                    WaitingEmblem {
                        controller: emblem.controller,
                        emblem: emblem.id,
                        body: ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::DealDamage(Box::new(
                                crate::toolbox::DealDamageSpec {
                                    source: crate::toolbox::DamageSourceQuery::EntrySource,
                                    recipients: crate::toolbox::DamageTargetQuery::Players(
                                        crate::toolbox::PlayerSelector::Resolving(
                                            crate::program::ResolvingPlayer::Controller,
                                        ),
                                    ),
                                    amount: crate::program::DamageAmountSpec::Expr(
                                        crate::program::ValueExpr::Literal(amount.clone()),
                                    ),
                                    exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                },
                            ))],
                        ),
                        trigger: None,
                    },
                );
                discoveries.push(RulesRecord::EmblemTriggerDiscovered {
                    instance,
                    controller: emblem.controller,
                    emblem: emblem.id,
                    cause: row.id,
                });
            }
        }
        for row in &event.occurrences {
            let RulesOccurrence::ZoneChange(change) = &row.value else {
                continue;
            };
            let ObjectZone::Graveyard(owner) = change.after.object.zone() else {
                continue;
            };
            for emblem in after
                .characteristics
                .emblems
                .values()
                .filter(|emblem| emblem.controller == owner)
            {
                use crate::{
                    emblem::EmblemDefinition,
                    program::{BodyTarget, Instruction, ResolvingPlayer},
                };
                let object = change.after.object.id();
                let instructions = match emblem.definition {
                    EmblemDefinition::ReturnFallenArtifacts
                        if change.before.object.zone() == ObjectZone::Battlefield
                            && change.before.types.contains(&CardType::Artifact) =>
                    {
                        vec![Instruction::MutateObject(Box::new(
                            crate::toolbox::MutateObjectSpec::schedule_artifact_return(object),
                        ))]
                    }
                    EmblemDefinition::UnlimitedHandWithGraveyardReturn
                        if change.after.object.card_id().is_some() =>
                    {
                        vec![
                            Instruction::OptionalSequence {
                                chooser: ResolvingPlayer::Controller,
                                instructions: 1,
                            },
                            Instruction::ZoneOp(Box::new(
                                crate::toolbox::ZoneOpSpec::return_delayed_graveyard_to_hand(
                                    object,
                                ),
                            )),
                        ]
                    }
                    _ => continue,
                };
                let instance = TriggerInstanceId(self.next_instance);
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.emblem_waiting.insert(
                    instance,
                    WaitingEmblem {
                        emblem: emblem.id,
                        controller: owner,
                        body: ExecutableBody::new(BodyTarget::None, instructions),
                        trigger: None,
                    },
                );
                discoveries.push(RulesRecord::EmblemTriggerDiscovered {
                    instance,
                    controller: owner,
                    emblem: emblem.id,
                    cause: row.id,
                });
            }
        }
        for row in &event.occurrences {
            let RulesOccurrence::CastCompleted(cast) = &row.value else {
                continue;
            };
            for emblem in before.characteristics.emblems.values() {
                let crate::emblem::EmblemDefinition::SpellcastDamage {
                    amount,
                    noncreature_only,
                } = &emblem.definition
                else {
                    continue;
                };
                if cast.controller() != emblem.controller
                    || (*noncreature_only && cast.spell().is_creature())
                {
                    continue;
                }
                let instance = TriggerInstanceId(self.next_instance);
                self.next_instance = self
                    .next_instance
                    .checked_add(1)
                    .ok_or(TriggerError::InstanceIdentityExhausted)?;
                self.emblem_waiting.insert(
                    instance,
                    WaitingEmblem {
                        controller: emblem.controller,
                        emblem: emblem.id,
                        body: ExecutableBody::new(
                            crate::program::BodyTarget::SINGLE_ANY_TARGET,
                            vec![crate::program::Instruction::DealDamage(Box::new(
                                crate::toolbox::DealDamageSpec {
                                    source: crate::toolbox::DamageSourceQuery::EntrySource,
                                    recipients: crate::toolbox::DamageTargetQuery::Targets,
                                    amount: crate::program::DamageAmountSpec::Expr(
                                        crate::program::ValueExpr::Literal(amount.clone()),
                                    ),
                                    exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                },
                            ))],
                        ),
                        trigger: None,
                    },
                );
                discoveries.push(RulesRecord::EmblemTriggerDiscovered {
                    instance,
                    controller: emblem.controller,
                    emblem: emblem.id,
                    cause: row.id,
                });
            }
        }
        for emblem in before.characteristics.emblems.values() {
            let crate::emblem::EmblemDefinition::Authored { triggered, .. } = &emblem.definition
            else {
                continue;
            };
            if triggered.is_empty() {
                continue;
            }
            let synth = SupportedAppearance::synthetic_emblem(emblem.controller);
            let synth_id = synth.object.id();
            for ability in triggered {
                let mut members = Vec::new();
                for row in &event.occurrences {
                    matching::match_trigger_event(
                        &ability.condition.event,
                        ability.condition.intervening_if.as_ref(),
                        ability,
                        &synth,
                        emblem.controller,
                        row,
                        &event.occurrences,
                        &event.cause,
                        synth_id,
                        ability.id,
                        None,
                        before,
                        after,
                        &mut members,
                    )?;
                }
                if members.is_empty() {
                    continue;
                }
                let groups: Vec<(TriggerCauseKey, Vec<TriggerCauseMember>)> = match ability.grouping
                {
                    crate::program::TriggerGrouping::EachOccurrence => members
                        .into_iter()
                        .map(|m| (TriggerCauseKey::Occurrence(m.occurrence), vec![m]))
                        .collect(),
                    crate::program::TriggerGrouping::OneOrMoreTogether
                    | crate::program::TriggerGrouping::OneOrMoreOnceEachTurn
                    | crate::program::TriggerGrouping::MaxPerTurn(_)
                    | crate::program::TriggerGrouping::OncePerInstance
                    | crate::program::TriggerGrouping::OneOrMoreByPlayer => {
                        vec![(TriggerCauseKey::Together, members)]
                    }
                };
                for (cause_key, group) in groups {
                    let Some(first_cause) = group.first().map(|m| m.occurrence) else {
                        continue;
                    };
                    let causes = TriggerCauseSet::new(event.id, cause_key, group)?;
                    let extra = additional_emblem_trigger_count(
                        ability,
                        emblem.controller,
                        &causes,
                        before,
                        after,
                    );
                    for _ in 0..=extra {
                        let instance = TriggerInstanceId(self.next_instance);
                        self.next_instance = self
                            .next_instance
                            .checked_add(1)
                            .ok_or(TriggerError::InstanceIdentityExhausted)?;
                        let trigger_binding = TriggerBinding {
                            instance,
                            definition: ability.id,
                            granting_effect: None,
                            causes: causes.clone(),
                            source: synth.clone(),
                            upkeep_keyword: None,
                            mana_produced: None,
                            bound_env_objects: Vec::new(),
                        };
                        self.emblem_waiting.insert(
                            instance,
                            WaitingEmblem {
                                controller: emblem.controller,
                                emblem: emblem.id,
                                body: ability.body.clone(),
                                trigger: Some(trigger_binding),
                            },
                        );
                        discoveries.push(RulesRecord::EmblemTriggerDiscovered {
                            instance,
                            controller: emblem.controller,
                            emblem: emblem.id,
                            cause: first_cause,
                        });
                    }
                }
            }
        }
        for occurrence in &event.occurrences {
            if let RulesOccurrence::AttackersDeclared { selected, .. } = &occurrence.value {
                self.declared_attackers_this_turn
                    .extend(selected.iter().map(|attack| attack.attacker));
            }
        }
        let mut records = vec![RulesRecord::Event(event)];
        records.append(&mut discoveries);
        Ok(RulesTransition::new(self, id, RulesJournal { records }))
    }
}

fn additional_trigger_count(
    ability: &TriggeredAbility,
    source: &SupportedAppearance,
    controller: SeatId,
    causes: &TriggerCauseSet,
    before: &RulesView<'_>,
    after: &RulesView<'_>,
) -> usize {
    if source.object.zone() != ObjectZone::Battlefield {
        return 0;
    }
    additional_trigger_count_for(
        ability,
        Some(source.object.id()),
        controller,
        causes,
        before,
        after,
    )
}

fn additional_emblem_trigger_count(
    ability: &TriggeredAbility,
    controller: SeatId,
    causes: &TriggerCauseSet,
    before: &RulesView<'_>,
    after: &RulesView<'_>,
) -> usize {
    additional_trigger_count_for(ability, None, controller, causes, before, after)
}

fn additional_trigger_count_for(
    ability: &TriggeredAbility,
    source_object: Option<ObjectId>,
    controller: SeatId,
    causes: &TriggerCauseSet,
    before: &RulesView<'_>,
    after: &RulesView<'_>,
) -> usize {
    use crate::characteristics::{
        StaticContinuousAbility, StaticModifierRule, TriggerMultiplierEvent,
    };
    let for_emblem = source_object.is_none();
    let cut = if ability.condition.is_lookback() {
        before
    } else {
        after
    };
    let is_sacrifice_trigger = matches!(
        &*ability.condition.event,
        TriggerEvent::PlayerAction {
            action: PlayerTriggerAction::Sacrificed(_),
            ..
        } | TriggerEvent::ScopedPlayerAction {
            action: PlayerTriggerAction::Sacrificed(_),
            ..
        }
    );
    let is_creature_death = !is_sacrifice_trigger
        && causes.members().iter().any(|member| {
            matches!(
                &member.related,
                TriggerRelated::ZoneChange { before, after }
                    if before.object.zone() == ObjectZone::Battlefield
                        && before.is_creature()
                        && matches!(after.object.zone(), ObjectZone::Graveyard(_))
            )
        });
    fn controller_filter_matches(
        cf: crate::program::ControllerFilter,
        candidate: Option<SeatId>,
        owner: Option<SeatId>,
        controller: SeatId,
        enchanted_player: Option<SeatId>,
        teams: &BTreeMap<SeatId, crate::variants::TeamId>,
    ) -> bool {
        match cf {
            crate::program::ControllerFilter::Any => true,
            crate::program::ControllerFilter::You => candidate == Some(controller),
            crate::program::ControllerFilter::Opponent => candidate
                .is_some_and(|seat| !crate::variants::are_teammates(teams, controller, seat)),
            crate::program::ControllerFilter::NotYou => {
                candidate.is_some_and(|seat| seat != controller)
            }
            crate::program::ControllerFilter::YourTeam => candidate
                .is_some_and(|seat| crate::variants::are_teammates(teams, controller, seat)),
            crate::program::ControllerFilter::OwnerYou => owner == Some(controller),
            crate::program::ControllerFilter::OwnerOpponent => {
                owner.is_some_and(|seat| !crate::variants::are_teammates(teams, controller, seat))
            }
            crate::program::ControllerFilter::EnchantedPlayer => {
                enchanted_player.is_some_and(|seat| candidate == Some(seat))
            }
            crate::program::ControllerFilter::Player(seat) => candidate == Some(seat),
            crate::program::ControllerFilter::OpponentOf(Some(seat)) => {
                candidate.is_some_and(|cand| !crate::variants::are_teammates(teams, seat, cand))
            }
            crate::program::ControllerFilter::RelatedPlayer
            | crate::program::ControllerFilter::OpponentOf(None)
            | crate::program::ControllerFilter::OtherOpponent
            | crate::program::ControllerFilter::ChallengeDeck
            | crate::program::ControllerFilter::ChallengeHeroes
            | crate::program::ControllerFilter::TargetPlayer
            | crate::program::ControllerFilter::TargetOpponent
            | crate::program::ControllerFilter::ActivePlayer
            | crate::program::ControllerFilter::DefendingPlayer
            | crate::program::ControllerFilter::FirstTargetController
            | crate::program::ControllerFilter::PlayerToLeft
            | crate::program::ControllerFilter::PlayerToRight
            | crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer
            | crate::program::ControllerFilter::PlayerToRightOfLoopPlayer
            | crate::program::ControllerFilter::NextPlayerInDirection(_)
            | crate::program::ControllerFilter::TargetPlayersTeam => false,
        }
    }
    fn matches_multiplier_object(
        filter: ObjectFilter,
        mult_source: Option<ObjectId>,
        controller: SeatId,
        enchanted_player: Option<SeatId>,
        teams: &BTreeMap<SeatId, crate::variants::TeamId>,
        view: &crate::characteristics::ObjectCharacteristics,
    ) -> bool {
        let excluded = BTreeSet::new();
        let mv_fn = || Some(view.defined.mana_value.clone());
        let clause_ok = |c: crate::program::ObjectClause| -> bool {
            let source_ok = match c.source_relation {
                crate::program::SourceRelation::Any => true,
                crate::program::SourceRelation::SelfObject => mult_source == Some(view.object),
                crate::program::SourceRelation::OtherThanAbilitySource
                | crate::program::SourceRelation::OtherThanTriggerSource => {
                    mult_source != Some(view.object)
                }
                crate::program::SourceRelation::OtherThanBound(id) => view.object != id,
                _ => false,
            };
            if !source_ok {
                return false;
            }
            if !controller_filter_matches(
                c.controller,
                view.controller,
                Some(view.owner),
                controller,
                enchanted_player,
                teams,
            ) {
                return false;
            }
            let owner_ok = match c.owner {
                crate::program::ControllerFilter::Any => true,
                crate::program::ControllerFilter::You
                | crate::program::ControllerFilter::OwnerYou => view.owner == controller,
                crate::program::ControllerFilter::Opponent
                | crate::program::ControllerFilter::OwnerOpponent => {
                    !crate::variants::are_teammates(teams, controller, view.owner)
                }
                crate::program::ControllerFilter::NotYou => view.owner != controller,
                crate::program::ControllerFilter::YourTeam => {
                    crate::variants::are_teammates(teams, controller, view.owner)
                }
                crate::program::ControllerFilter::EnchantedPlayer => {
                    enchanted_player == Some(view.owner)
                }
                crate::program::ControllerFilter::Player(seat) => view.owner == seat,
                crate::program::ControllerFilter::OpponentOf(Some(seat)) => {
                    !crate::variants::are_teammates(teams, seat, view.owner)
                }
                _ => false,
            };
            if !owner_ok {
                return false;
            }
            c.matches_static_characteristics(view, &excluded, mv_fn)
        };
        filter.any_clause(|&clause| clause_ok(clause))
    }
    fn matches_spell_caster(
        filter: ObjectFilter,
        caster: SeatId,
        owner: Option<SeatId>,
        controller: SeatId,
        enchanted_player: Option<SeatId>,
        teams: &BTreeMap<SeatId, crate::variants::TeamId>,
    ) -> bool {
        let clause_ok = |c: crate::program::ObjectClause| -> bool {
            controller_filter_matches(
                c.controller,
                Some(caster),
                owner,
                controller,
                enchanted_player,
                teams,
            ) && match c.owner {
                crate::program::ControllerFilter::Any => true,
                crate::program::ControllerFilter::You
                | crate::program::ControllerFilter::OwnerYou => owner == Some(controller),
                crate::program::ControllerFilter::Opponent
                | crate::program::ControllerFilter::OwnerOpponent => owner
                    .is_some_and(|seat| !crate::variants::are_teammates(teams, controller, seat)),
                crate::program::ControllerFilter::NotYou => {
                    owner.is_some_and(|seat| seat != controller)
                }
                crate::program::ControllerFilter::YourTeam => owner
                    .is_some_and(|seat| crate::variants::are_teammates(teams, controller, seat)),
                crate::program::ControllerFilter::EnchantedPlayer => {
                    enchanted_player.is_some_and(|seat| owner == Some(seat))
                }
                crate::program::ControllerFilter::Player(seat) => owner == Some(seat),
                crate::program::ControllerFilter::OpponentOf(Some(seat)) => {
                    owner.is_some_and(|cand| !crate::variants::are_teammates(teams, seat, cand))
                }
                _ => false,
            }
        };
        filter.any_clause(|&clause| clause_ok(clause))
    }
    // Evaluating a trigger-multiplier predicate requires before/after/cut views plus event and controller context.
    #[allow(clippy::too_many_arguments)]
    fn check_ev(
        ev: &TriggerMultiplierEvent,
        trigger_event: &TriggerEvent,
        mult_source: Option<ObjectId>,
        controller: SeatId,
        causes: &TriggerCauseSet,
        before: &RulesView<'_>,
        after: &RulesView<'_>,
        cut: &RulesView<'_>,
    ) -> bool {
        let enchanted_player = mult_source
            .and_then(|src| cut.characteristics.attachments.get(&src).copied())
            .and_then(|host| match host {
                crate::targets::TargetRef::Player(seat) => Some(seat),
                _ => None,
            });
        // CR 603.6a: Leaves-zone / dies / put-into-graveyard / exiled triggers are not
        // enters-the-battlefield triggers even if the moved card's destination is the battlefield.
        let is_non_etb_zone_trigger = matches!(
            trigger_event,
            TriggerEvent::LeavesGraveyard { .. }
                | TriggerEvent::LeavesBattlefield { .. }
                | TriggerEvent::LeavesBattlefieldWithoutDying { .. }
                | TriggerEvent::Dies { .. }
                | TriggerEvent::PutIntoGraveyard { .. }
                | TriggerEvent::Exiled { .. }
        );
        match ev {
            TriggerMultiplierEvent::Any => true,
            TriggerMultiplierEvent::Enters(filter) => {
                !is_non_etb_zone_trigger
                    && causes.members().iter().any(|m| {
                        matches!(
                        &m.related,
                        TriggerRelated::ZoneChange { before: b, after: a }
                            if b.object.zone() != ObjectZone::Battlefield
                                && a.object.zone() == ObjectZone::Battlefield
                                && after
                                    .evaluated
                                    .get(a.object.id())
                                    .or_else(|| cut.evaluated.get(a.object.id()))
                                    .is_some_and(|view| {
                                        matches_multiplier_object(
                                            *filter,
                                            mult_source,
                                            controller,
                                            enchanted_player,
                                            after.teams,
                                            view,
                                        )
                                    })
                        )
                    })
            }
            TriggerMultiplierEvent::Dies(filter) => causes.members().iter().any(|m| {
                matches!(
                    &m.related,
                    TriggerRelated::ZoneChange { before: b, after: a }
                        if b.object.zone() == ObjectZone::Battlefield
                            && matches!(a.object.zone(), ObjectZone::Graveyard(_))
                            && before
                                .evaluated
                                .get(b.object.id())
                                .or_else(|| cut.evaluated.get(b.object.id()))
                                .is_some_and(|view| {
                                    matches_multiplier_object(
                                        *filter,
                                        mult_source,
                                        controller,
                                        enchanted_player,
                                        after.teams,
                                        view,
                                    )
                                })
                )
            }),
            TriggerMultiplierEvent::LeavesBattlefield(filter) => causes.members().iter().any(|m| {
                matches!(
                    &m.related,
                    TriggerRelated::ZoneChange { before: b, after: a }
                        if b.object.zone() == ObjectZone::Battlefield
                            && a.object.zone() != ObjectZone::Battlefield
                            && before
                                .evaluated
                                .get(b.object.id())
                                .or_else(|| cut.evaluated.get(b.object.id()))
                                .is_some_and(|view| {
                                    matches_multiplier_object(
                                        *filter,
                                        mult_source,
                                        controller,
                                        enchanted_player,
                                        after.teams,
                                        view,
                                    )
                                })
                )
            }),
            TriggerMultiplierEvent::Attacks(filter) => causes.members().iter().any(|m| {
                let attacker_ids: Vec<ObjectId> = match &m.related {
                    TriggerRelated::Combatant(id) | TriggerRelated::AttackedAlone(id) => vec![*id],
                    TriggerRelated::AttackGroup { creatures, .. }
                    | TriggerRelated::DeclaredSubtypeAttackers(creatures) => creatures.clone(),
                    _ => Vec::new(),
                };
                attacker_ids.iter().any(|id| {
                    after
                        .evaluated
                        .get(*id)
                        .or_else(|| cut.evaluated.get(*id))
                        .is_some_and(|view| {
                            matches_multiplier_object(
                                *filter,
                                mult_source,
                                controller,
                                enchanted_player,
                                after.teams,
                                view,
                            )
                        })
                })
            }),
            TriggerMultiplierEvent::SpellCastOrCopy(spell_filter) => {
                causes.members().iter().any(|m| match &m.related {
                    TriggerRelated::SpellCast(cast) => {
                        let owner = Some(cast.spell().object.owner());
                        let zone_ok = match spell_filter.cast_zone {
                            crate::program::SpellCastZoneFilter::Any => true,
                            crate::program::SpellCastZoneFilter::OwnLibrary => {
                                cast.cast_from_library == Some(controller)
                            }
                            crate::program::SpellCastZoneFilter::Graveyard => {
                                cast.cast_from_graveyard
                            }
                            crate::program::SpellCastZoneFilter::Exile => cast.cast_from_exile,
                            crate::program::SpellCastZoneFilter::Hand => cast.cast_from_hand,
                            crate::program::SpellCastZoneFilter::NotOwnersHand => !cast
                                .spell()
                                .cast_origin
                                .is_some_and(|(_, from_hand)| from_hand),
                            crate::program::SpellCastZoneFilter::LinkedExile => false,
                            crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                                use crate::program::SpellCastZoneFilter as Z;
                                ((mask & Z::ZONE_HAND) != 0 && cast.cast_from_hand)
                                    || ((mask & Z::ZONE_GRAVEYARD) != 0 && cast.cast_from_graveyard)
                                    || ((mask & Z::ZONE_EXILE) != 0 && cast.cast_from_exile)
                                    || ((mask & Z::ZONE_LIBRARY) != 0
                                        && cast.cast_from_library.is_some())
                                    || ((mask & Z::ZONE_COMMAND) != 0
                                        && !cast.cast_from_hand
                                        && !cast.cast_from_graveyard
                                        && !cast.cast_from_exile
                                        && cast.cast_from_library.is_none()
                                        && cast.spell.commander_owner.is_some())
                            }
                        };
                        zone_ok
                            && spell_filter.ordinal_this_turn.is_none()
                            && spell_filter.target_shape == crate::program::SpellTargetShape::Any
                            && spell_filter.special == crate::program::SpellSpecialFilter::None
                            && matches_spell_caster(
                                spell_filter.object,
                                cast.controller(),
                                owner,
                                controller,
                                enchanted_player,
                                after.teams,
                            )
                            && spell_filter.matches_spell_appearance(cast.spell())
                    }
                    TriggerRelated::SpellCopied { card_types, .. } => {
                        m.related_player.is_some_and(|copier| {
                            matches_spell_caster(
                                spell_filter.object,
                                copier,
                                None,
                                controller,
                                enchanted_player,
                                after.teams,
                            )
                        }) && spell_filter.matches_card_types(card_types)
                    }
                    _ => false,
                })
            }
            TriggerMultiplierEvent::DealsDamage {
                combat_only,
                to_player_only,
                source_controller,
            } => causes.members().iter().any(|m| {
                let dealer_ctrl_ok = |dealer: ObjectId| -> bool {
                    let view = after
                        .evaluated
                        .get(dealer)
                        .or_else(|| before.evaluated.get(dealer))
                        .or_else(|| cut.evaluated.get(dealer));
                    controller_filter_matches(
                        *source_controller,
                        view.and_then(|v| v.controller),
                        view.map(|v| v.owner),
                        controller,
                        enchanted_player,
                        after.teams,
                    )
                };
                match &m.related {
                    TriggerRelated::CombatDamageToPlayer { source: dealer, .. }
                    | TriggerRelated::SubtypeCombatDamage {
                        creature: dealer, ..
                    } => dealer_ctrl_ok(*dealer),
                    TriggerRelated::CombatDamageToPlaneswalker { .. } => {
                        !*to_player_only
                            && *source_controller == crate::program::ControllerFilter::Any
                    }
                    TriggerRelated::DamageToOpponent { .. } => {
                        !*combat_only && *source_controller == crate::program::ControllerFilter::Any
                    }
                    TriggerRelated::DamageDealtToPermanent { .. }
                    | TriggerRelated::AttachedCreatureDamaged { .. }
                    | TriggerRelated::DamageReceived { .. } => {
                        !*combat_only
                            && !*to_player_only
                            && *source_controller == crate::program::ControllerFilter::Any
                    }
                    _ => false,
                }
            }),
            TriggerMultiplierEvent::DungeonRoom => false,
            TriggerMultiplierEvent::PlayerDraw => causes
                .members()
                .iter()
                .any(|m| matches!(&m.related, TriggerRelated::CardDrawn { .. })),
            TriggerMultiplierEvent::PlayerGainsLife(relation) => causes.members().iter().any(|m| {
                matches!(
                    &m.related,
                    TriggerRelated::LifeChanged(change)
                        if change.kind == crate::life::LifeChangeKind::Gain
                            && player_matches(*relation, controller, change.player, cut)
                )
            }),
            TriggerMultiplierEvent::TurnedFaceUp(filter) => causes.members().iter().any(|m| {
                matches!(
                    &m.related,
                    TriggerRelated::StatusChange(change)
                        if change.before.face_down().is_some()
                            && change.after.face_down().is_none()
                            && before
                                .evaluated
                                .get(change.before.id())
                                .or_else(|| after.evaluated.get(change.after.id()))
                                .or_else(|| cut.evaluated.get(change.after.id()))
                                .is_some_and(|view| {
                                    matches_multiplier_object(
                                        *filter,
                                        mult_source,
                                        controller,
                                        enchanted_player,
                                        after.teams,
                                        view,
                                    )
                                })
                )
            }),
            TriggerMultiplierEvent::DealtDamage(filter) => causes.members().iter().any(|m| {
                let recipient = match &m.related {
                    TriggerRelated::DamageDealtToPermanent { recipient, .. } => Some(*recipient),
                    TriggerRelated::AttachedCreatureDamaged { creature, .. } => Some(*creature),
                    TriggerRelated::DamageReceived { permanent, .. } => *permanent,
                    _ => None,
                };
                recipient.is_some_and(|id| {
                    cut.evaluated
                        .get(id)
                        .or_else(|| before.evaluated.get(id))
                        .or_else(|| after.evaluated.get(id))
                        .is_some_and(|view| {
                            matches_multiplier_object(
                                *filter,
                                mult_source,
                                controller,
                                enchanted_player,
                                after.teams,
                                view,
                            )
                        })
                })
            }),
            TriggerMultiplierEvent::AnyOf(items) => items.iter().any(|item| {
                check_ev(
                    item,
                    trigger_event,
                    mult_source,
                    controller,
                    causes,
                    before,
                    after,
                    cut,
                )
            }),
        }
    }
    let mut total = 0usize;
    for permanent in cut
        .evaluated
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.controller == Some(controller))
    {
        for rule in permanent
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&permanent.printed_text.additional_battlefield_abilities)
        {
            if !(permanent.abilities.continuous == Some(rule.id())
                || permanent
                    .abilities
                    .additional_battlefield_abilities
                    .contains(&rule.id()))
            {
                continue;
            }
            match rule {
                StaticContinuousAbility::Modifier {
                    rule: StaticModifierRule::AdditionalCreatureDeathTrigger,
                    ..
                } => {
                    if !for_emblem && is_creature_death {
                        total = total.saturating_add(1);
                    }
                }
                StaticContinuousAbility::Modifier {
                    rule: StaticModifierRule::AdditionalTrigger(mult),
                    ..
                } => {
                    if mult.target_owned_emblems != for_emblem {
                        continue;
                    }
                    if let Some(source_id) = source_object
                        && mult.exclude_self
                        && permanent.object == source_id
                    {
                        continue;
                    }
                    if mult.exclude_sacrifice_triggers && is_sacrifice_trigger {
                        continue;
                    }
                    if let Some(sel) = &mult.triggering_source {
                        let Some(source_id) = source_object else {
                            continue;
                        };
                        if !crate::characteristics::selector_matches_permanent(
                            cut.cards,
                            &cut.evaluated,
                            permanent.object,
                            controller,
                            sel,
                            source_id,
                            cut.name_rules,
                        ) {
                            continue;
                        }
                    }
                    if check_ev(
                        &mult.event,
                        &ability.condition.event,
                        Some(permanent.object),
                        controller,
                        causes,
                        before,
                        after,
                        cut,
                    ) {
                        total = total.saturating_add(usize::from(mult.additional));
                    }
                }
                _ => {}
            }
        }
    }
    for (owner, rule) in &cut.evaluated.emblem_rules {
        if *owner != controller {
            continue;
        }
        match rule {
            StaticContinuousAbility::Modifier {
                rule: StaticModifierRule::AdditionalCreatureDeathTrigger,
                ..
            } => {
                if !for_emblem && is_creature_death {
                    total = total.saturating_add(1);
                }
            }
            StaticContinuousAbility::Modifier {
                rule: StaticModifierRule::AdditionalTrigger(mult),
                ..
            } => {
                if mult.target_owned_emblems != for_emblem {
                    continue;
                }
                if mult.exclude_sacrifice_triggers && is_sacrifice_trigger {
                    continue;
                }
                if let Some(sel) = &mult.triggering_source {
                    let Some(source_id) = source_object else {
                        continue;
                    };
                    if !crate::characteristics::selector_matches_permanent(
                        cut.cards,
                        &cut.evaluated,
                        ObjectId::SENTINEL,
                        controller,
                        sel,
                        source_id,
                        cut.name_rules,
                    ) {
                        continue;
                    }
                }
                if check_ev(
                    &mult.event,
                    &ability.condition.event,
                    None,
                    controller,
                    causes,
                    before,
                    after,
                    cut,
                ) {
                    total = total.saturating_add(usize::from(mult.additional));
                }
            }
            _ => {}
        }
    }
    for (target_obj, mult) in &cut.evaluated.temporary_object_trigger_multipliers {
        if mult.target_owned_emblems != for_emblem {
            continue;
        }
        if mult.exclude_sacrifice_triggers && is_sacrifice_trigger {
            continue;
        }
        if source_object == Some(*target_obj)
            && check_ev(
                &mult.event,
                &ability.condition.event,
                None,
                controller,
                causes,
                before,
                after,
                cut,
            )
        {
            total = total.saturating_add(usize::from(mult.additional));
        }
    }
    total
}
