//! Native kernel for finite authored definitions and exact-cost ordered bodies.
//! Control, semantic text, types, colors, ability removal/grants, defining
//! characteristics and PT share one pure characteristic evaluator. Resolution
//! captures face-up permanent-copy definitions through the same effect owner.
//! Full card metadata, entry/token/static copies, general linked/granted
//! abilities, replacement language and complete formats remain unimplemented.
//! Mana-only, tap and sacrifice activations share payment, targets and payloads.
//! GameState delegates opening, turns, draw, combat, checks and cleanup here;
//! actual operation cuts publish occurrences before normal check handoffs.
//! This is not the general Magic interpreter or a complete-card qualification.
mod mutate;
pub use mutate::MutationFrame;
mod myriad;
pub use myriad::MyriadDefenderFrame;
pub(crate) mod cast_copies;
pub use cast_copies::CapturedAbilityCopy;
mod attachments;
mod casting_resources;
#[cfg(test)]
mod characteristic_observations;
#[cfg(test)]
pub(crate) mod characteristic_reference_capture;
#[cfg(test)]
mod characteristics_remaining_tests;
#[cfg(test)]
mod characteristics_tests;
mod check_flow;
mod combat_damage;
mod combat_flow;
mod day_night;
mod emblems;
mod end_step_cast;
mod library_rewrite;
mod ninja;
mod speed;
mod splice;
pub(crate) use combat_flow::AttackAllocationCut;
mod ability_activation;
mod apply_instruction;
mod ascend;
mod casting;
mod commanders;
mod control_flow;
mod creature_type_flow;
mod damage_flow;
mod entry_copy;
mod entry_counters;
mod extra_costs;
mod mana_activation;
mod mana_domains;
mod mana_provenance;
mod mana_sacrifice;
mod monarch;
mod pass_c_ops;
mod progress_rules;
mod rule_resume;
mod toolbox_exec;
pub use commanders::CommanderRecord;
mod augment;
mod draw_replacement;
pub(crate) mod event_replacement;
mod face_down;
mod library_access;
mod library_search;
mod library_top;
mod look_top;
mod meld;
mod soulbond;
pub use draw_replacement::{DrawReplacementChoice, DrawReplacementDomain, DrawReplacementFrame};
pub use library_access::LibraryTopAccess;
mod revealed_piles;
pub use revealed_piles::{PileChoice, PileChoiceFrame};
mod cascade;
mod life_flow;
mod plot;
mod suspend;
pub(crate) use plot::ExileHandAction;
use suspend::ResolvingCast;
pub use suspend::{
    ExileCastAbility, ExileCastMode, ExileCastModes, ExileCastOffer, ExilePermanentTargets,
};
/// Original public name for a suspend spell offer.
pub type SuspendedCastOffer = ExileCastOffer;
mod counter_keywords;
mod counter_order;
mod delayed_graveyard;
mod goad;
mod growth;
mod permanent_counters;
mod power_abilities;
mod power_up;
mod source_boost;
pub use counter_order::CounterReplacementChoice;
mod amass;
#[cfg(debug_assertions)]
pub mod developer;
mod proliferate;
pub use proliferate::{CounterKind, CustomCounterKey, ProliferateChoice};
mod activation_cost;
mod as_enters_flow;
mod graveyard_exile;
mod graveyard_shuffle;
mod protection;
mod regeneration;
mod selected_activation_cost;
mod transfers;
mod unearth;
mod upkeep;
mod ward;
use library_top::LibraryTopWork;
pub use library_top::{
    LibraryAction, LibraryActionKind, LibraryChoiceKind, LibraryPublicMove, LibraryTopFrame,
    LibraryTopReply,
};
mod lifecycle_flow;
mod modes;
mod multi_target;
#[cfg(test)]
mod names_snapshot_tests;
mod occurrence_flow;
mod opening_capture;
mod player_departure;
mod resolution_choices;
mod resolution_selection;
mod zone_replacement;
use resolution_choices::{ManaColorWork, ManaParent, OptionalEffectWork, ResolutionPaymentWork};
pub use resolution_choices::{
    OptionalEffectChoice, OptionalEffectFrame, PendingWorkKind, ReplacementChooserFrame,
    ResolutionChoiceState, ResolutionPaymentFrame, ResolutionPaymentOutcome,
    ResolutionPaymentReply,
};
use resolution_selection::ResolutionSelectionWork;
pub use resolution_selection::{
    ResolutionAcceptedGraveyardOrder, ResolutionAcceptedSelection, ResolutionGraveyardGroup,
    ResolutionGraveyardOrderFrame, ResolutionSelectedObject, ResolutionSelectionBatch,
    ResolutionSelectionFrame, ResolutionSelectionKind, ResolutionSelectionOperation,
    ResolutionSelectionRequirement, ResolutionSelectionStage, ResolutionSelectionState,
};
pub use zone_replacement::*;
#[cfg(test)]
pub(crate) mod private_qualification;
#[cfg(test)]
mod supertype_projection_tests;
mod token_entry_flow;
mod token_offers;
#[cfg(test)]
mod transport_tests;
#[cfg(test)]
mod world_history_tests;
use crate::activated::{
    AbilityActivationRecord, AbilityActivationTransition, ActivatedAbilityId, ActivationRequest,
};
#[cfg(test)]
use crate::characteristics::PowerToughness;
use crate::checks::{CheckCompletion, CheckDecision, CheckError, CheckJournal};
use crate::combat::CombatRules;
use crate::combat::{
    AttackDeclaration, BlockDeclaration, CombatAssignmentRecord, CombatCursor,
    CombatDamageAssignment, CombatDecision, CombatDeclarationRecord, CombatError, CombatState,
};
#[cfg(test)]
use crate::mana::ManaAbilityId;
use crate::occurrence::{
    DrawOrigin, ExecutionBindings, RulesJournal, RulesTransition, TriggerInstanceId, TriggerOrder,
    TriggerTargetChoice, WaitingInstance,
};
use crate::setup::GameSeed;
use crate::token::{TokenBatchMember, TokenTimestampOrder};
use crate::{
    TargetId,
    actions::{LandPlayRecord, PermanentEntryRecord, TimingError, validate_main_phase},
    characteristics::{
        CharacteristicInvariantError, CharacteristicState, CharacteristicTimestamp,
        CharacteristicWorld, CharacteristicsError, ContinuousEffectId, EvaluatedCharacteristics,
        KeywordAbility, ObjectCharacteristics, PowerToughnessCounters, PowerToughnessEvaluation,
        ResolvedContinuousEffect, evaluate,
    },
    damage::{
        ActiveDamageBatch, DamageAllocation, DamageApplication, DamageAttemptId, DamageBatchId,
        DamageBatchPhase, DamageEffectCreation, DamageEffectId, DamageEffectTarget, DamageError,
        DamageInput, DamageJournal, DamageKind, DamageMultiplier, DamageMultiplierId, DamageOrigin,
        DamageRecipient, DamageScope, DamageSource, DamageSourceFilter, DamageState,
        PreventionShield, PreventionShieldId,
    },
    draw::{DrawEvent, DrawJournal},
    mana::{
        ManaCost, ManaOutput, ManaPayment, ManaPaymentError, ManaPaymentRecord,
        ManaProductionRecord, ManaSpend, ManaType, prepare_payment,
    },
    object_identity::{CardId, GameObject, GameObjects, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    stack_window::{StackEntryId, StackKind, StackWindow, StackWindowError, WindowPhase},
    targets::{
        ResolutionPermission, TargetCheck, TargetChoice, TargetClause, TargetClauseId, TargetRef,
    },
    turn::{TurnScheduler, TurnWork, WorkCompleted},
};
#[cfg(test)]
use crate::{
    activated::ActivatedAbility,
    mana::{FloatingMana, ManaAbility},
};
use crate::{
    opening::MulliganChoice,
    shuffle::{EntropyTape, ShuffleRecord},
};
use check_flow::CheckProcess;
use damage_flow::DamageProgressStep;
#[cfg(test)]
pub(crate) use damage_flow::n04_player_batch_fixture;
use occurrence_flow::{
    characteristic_appearance_changes, desired_controllers, exit_occurrence_at, zone_occurrence_at,
};
use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary, CreatureVocabularyId},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use token_entry_flow::TokenEntryWork;

use crate::program::{
    AnyTargetKind, CardType, CreatureTypeSlot, EventValueKind, StackTargetKind, TargetZone,
    ValueExpr,
};
pub use crate::program::{
    BodyTarget, ExecutableBody, Instruction, Program, ProgramKind, SpellFilter,
};
/// One trusted resolution-time choice: retaining is distinct from fresh capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyTargetChoice {
    Retain,
    Change(TargetRef),
}
/// Owned post-target-check continuation. Only the executor constructs this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyResolution {
    revision: u64,
    entry: StackEntryId,
    original: StackEntryId,
    target_ordinal: usize,
    chooser: SeatId,
    instruction: usize,
}
impl CopyResolution {
    /// Zero-based target occurrence currently being retained or changed.
    pub fn target_ordinal(&self) -> usize {
        self.target_ordinal
    }

    pub fn instruction_index(&self) -> usize {
        self.instruction
    }
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    pub fn original(&self) -> StackEntryId {
        self.original
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
}
/// Readonly rule-wide application domain into the sole owned batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageOrderChoice {
    revision: u64,
    batch: DamageBatchId,
    stage: u64,
    origin: DamageOrigin,
    chooser: SeatId,
    applications: Vec<DamageApplication>,
}
impl DamageOrderChoice {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn batch(&self) -> DamageBatchId {
        self.batch
    }
    pub fn stage(&self) -> u64 {
        self.stage
    }
    pub fn origin(&self) -> &DamageOrigin {
        &self.origin
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn applications(&self) -> &[DamageApplication] {
        &self.applications
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageAllocationDomain {
    attempt: DamageAttemptId,
    source: DamageSource,
    target: DamageRecipient,
    amount: RulesInteger,
}
impl DamageAllocationDomain {
    /// Actual recipient of this eligible damage component.
    pub fn target(&self) -> DamageRecipient {
        self.target
    }

    pub fn attempt(&self) -> DamageAttemptId {
        self.attempt
    }
    pub fn source(&self) -> &DamageSource {
        &self.source
    }
    pub fn amount(&self) -> &RulesInteger {
        &self.amount
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreventionAllocationChoice {
    revision: u64,
    batch: DamageBatchId,
    stage: u64,
    origin: DamageOrigin,
    chooser: SeatId,
    application: DamageApplication,
    capacity: RulesInteger,
    required: RulesInteger,
    eligible: Vec<DamageAllocationDomain>,
}
impl PreventionAllocationChoice {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn batch(&self) -> DamageBatchId {
        self.batch
    }
    pub fn stage(&self) -> u64 {
        self.stage
    }
    pub fn origin(&self) -> &DamageOrigin {
        &self.origin
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn application(&self) -> DamageApplication {
        self.application
    }
    pub fn capacity(&self) -> &RulesInteger {
        &self.capacity
    }
    pub fn required(&self) -> &RulesInteger {
        &self.required
    }
    pub fn eligible(&self) -> &[DamageAllocationDomain] {
        &self.eligible
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DamageDecision {
    Order(DamageOrderChoice),
    Allocation(PreventionAllocationChoice),
}
impl DamageDecision {
    pub fn revision(&self) -> u64 {
        match self {
            Self::Order(f) => f.revision(),
            Self::Allocation(f) => f.revision(),
        }
    }
    pub fn batch(&self) -> DamageBatchId {
        match self {
            Self::Order(f) => f.batch(),
            Self::Allocation(f) => f.batch(),
        }
    }
    pub fn stage(&self) -> u64 {
        match self {
            Self::Order(f) => f.stage(),
            Self::Allocation(f) => f.stage(),
        }
    }
    pub fn origin(&self) -> &DamageOrigin {
        match self {
            Self::Order(f) => f.origin(),
            Self::Allocation(f) => f.origin(),
        }
    }
    pub fn chooser(&self) -> SeatId {
        match self {
            Self::Order(f) => f.chooser(),
            Self::Allocation(f) => f.chooser(),
        }
    }
}
/// Controller's frozen pre-entry choice for one exact entering incarnation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryChoiceFrame {
    revision: u64,
    chooser: SeatId,
    object: ObjectId,
    rule: crate::land::EntryTap,
    eligible_reveals: Vec<ObjectId>,
    card_names: Option<Arc<crate::land::NonlandCardNames>>,
}
/// Relative timestamp order for one player's simultaneous linked returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedReturnOrderFrame {
    revision: u64,
    chooser: SeatId,
    objects: Vec<ObjectId>,
    destination: crate::program::PublicZoneDestination,
}
/// Legal existing hosts for an Aura returning from linked exile without being cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedAuraChoiceFrame {
    revision: u64,
    chooser: SeatId,
    object: ObjectId,
    domain: Vec<TargetRef>,
}
impl LinkedAuraChoiceFrame {
    /// Executor revision at which this choice was offered.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The controller of the entering Aura.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// The exact pre-entry Aura incarnation.
    pub fn object(&self) -> ObjectId {
        self.object
    }
    /// Existing legal hosts; choosing one does not target it.
    pub fn domain(&self) -> &[TargetRef] {
        &self.domain
    }
}
impl LinkedReturnOrderFrame {
    /// Executor revision at which this order was offered.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Controller assigning the relative timestamps.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Exact exile incarnations entering under that controller.
    pub fn objects(&self) -> &[ObjectId] {
        &self.objects
    }
    /// Battlefield timestamp order or graveyard top-to-bottom order.
    pub fn destination(&self) -> crate::program::PublicZoneDestination {
        self.destination
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkedReturnOrigin {
    Exile,
    ExileWithCounters {
        entry: StackEntryId,
        instruction: usize,
    },
    ChosenExile {
        controller: Option<SeatId>,
        entry: StackEntryId,
        instruction: usize,
        tapped: bool,
    },
    Manifest {
        player: SeatId,
        entry: StackEntryId,
        instruction: usize,
    },
    Hand {
        player: SeatId,
        entry: StackEntryId,
        instruction: usize,
        tapped: bool,
    },

    Graveyard {
        player: Option<SeatId>,
        controller: Option<SeatId>,
        subtype_counters: Option<(CreatureTypeId, u16)>,
        entry_additions: crate::program::EntryAdditions,
        entry: StackEntryId,
        instruction: usize,
        tapped: bool,
        forest: bool,
        corpse: bool,
    },
}
impl LinkedReturnOrigin {
    fn entry_controller(self, card: &GameObject) -> SeatId {
        match self {
            Self::ChosenExile {
                controller: Some(controller),
                ..
            }
            | Self::Graveyard {
                controller: Some(controller),
                ..
            } => controller,
            _ => card.owner(),
        }
    }
    fn accepts(self, card: &GameObject) -> bool {
        card.card_id().is_some()
            && match self {
                Self::Exile | Self::ExileWithCounters { .. } | Self::ChosenExile { .. } => {
                    card.zone() == ObjectZone::Exile
                }
                Self::Hand { player, .. } => card.zone() == ObjectZone::Hand(player),
                Self::Graveyard { player, .. } => {
                    matches!(card.zone(), ObjectZone::Graveyard(owner) if player.is_none_or(|player| player == owner))
                }

                Self::Manifest { player, .. } => card.zone() == ObjectZone::Library(player),
            }
    }
    fn face_down_entry(self) -> Option<crate::face_down::FaceDownKind> {
        match self {
            Self::Manifest { .. } => Some(crate::face_down::FaceDownKind::Manifest),
            Self::Graveyard { forest: true, .. } => Some(crate::face_down::FaceDownKind::Forest),
            _ => None,
        }
    }
    fn reason(self, _from: ObjectZone) -> crate::occurrence::ZoneReason {
        match self {
            Self::Manifest { .. } => crate::occurrence::ZoneReason::Manifest,
            Self::ExileWithCounters { .. } | Self::ChosenExile { .. } => {
                crate::occurrence::ZoneReason::ExileToBattlefield
            }
            Self::Exile => crate::occurrence::ZoneReason::ReturnFromLinkedExile,
            Self::Hand { .. } => crate::occurrence::ZoneReason::HandToBattlefield,
            Self::Graveyard { .. } => {
                crate::occurrence::ZoneReason::ReturnFromGraveyardToBattlefield
            }
        }
    }
    fn cause(self) -> crate::occurrence::EventCause {
        match self {
            Self::Exile => crate::occurrence::EventCause::MechanismUnit,
            Self::ExileWithCounters { entry, instruction }
            | Self::Manifest {
                entry, instruction, ..
            }
            | Self::ChosenExile {
                entry, instruction, ..
            }
            | Self::Hand {
                entry, instruction, ..
            }
            | Self::Graveyard {
                entry, instruction, ..
            } => crate::occurrence::EventCause::Instruction { entry, instruction },
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct LinkedReturnWork {
    origin: LinkedReturnOrigin,
    wake_entry: Option<StackEntryId>,
    objects: Vec<ObjectId>,
    orders: BTreeMap<SeatId, Vec<ObjectId>>,
    graveyard_orders: BTreeMap<SeatId, Vec<ObjectId>>,
    choices: BTreeMap<ObjectId, crate::land::EntryChoice>,
    auras: BTreeMap<ObjectId, TargetRef>,
    replacements: Option<ZoneReplacementBatch>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeferredActivation {
    activation: crate::activated::AbilityActivationRecord,
    receipt: ManaPaymentRecord,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeferredCast {
    library_tops: BTreeMap<SeatId, ObjectId>,
    resources: Vec<crate::mana::CastResource>,
    entry: StackEntryId,
    actor: SeatId,
    receipt: ManaPaymentRecord,
    assist_receipt: Option<ManaPaymentRecord>,
    mana_value: RulesInteger,
    copy_source_needed: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct CastCostReplacementWork {
    batch: ZoneReplacementBatch,
    objects: Vec<ObjectId>,
    graveyard_orders: BTreeMap<SeatId, Vec<ObjectId>>,
}
/// Owned post-announcement data needed to finish a child cast after its mana window.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedCastPayment {
    library_tops: BTreeMap<SeatId, ObjectId>,
    entry: StackEntryId,
    actor: SeatId,
    cost: ManaCost,
    unpaid_mana: ManaCost,
    payment: crate::mana::CastingPayment,
    life_payment: Option<RulesInteger>,
    mana_value: RulesInteger,
    sunburst: bool,
    copy_source_needed: bool,
    original_spell: GameObject,
    graveyard_below: Vec<ObjectId>,
    announcement_event: crate::occurrence::EventId,
    foretold_at: Option<u64>,
    plotted_at: Option<u64>,
    warped_at: Option<u64>,
    time_counters: Option<RulesInteger>,
    assist_payment: Option<(SeatId, crate::mana::ManaPayment)>,
}
/// A child cast interrupted while one of its mana abilities is dealing damage.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeferredManaCast {
    prepared: PreparedCastPayment,
    remaining: Vec<crate::mana::CastManaActivation>,
    parent_entry: StackEntryId,
    kind: ExileCastAbility,
    turn: Option<TurnScheduler>,
    parent_cursor: Option<ResolutionCursor>,
    damage_journal: DamageJournal,
}
/// A child cast whose life payment is temporarily impossible after mana damage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastRecoveryFrame {
    revision: u64,
    chooser: SeatId,
    spell: ObjectId,
    life_cost: RulesInteger,
    mana_cost: ManaCost,
}
impl CastRecoveryFrame {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn spell(&self) -> ObjectId {
        self.spell
    }
    pub fn life_cost(&self) -> &RulesInteger {
        &self.life_cost
    }
    pub fn mana_cost(&self) -> &ManaCost {
        &self.mana_cost
    }
}
/// Retry the remaining payment, or reverse this unfinished child cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CastRecoveryChoice {
    Retry(Option<ManaPayment>),
    RetryRestricted {
        payment: Option<ManaPayment>,
        restricted_mana: Vec<crate::mana::RestrictedManaSpend>,
    },
    Abandon,
}
impl EntryChoiceFrame {
    pub fn card_names(&self) -> &[spellwake_contracts::names::EnglishCardName] {
        self.card_names
            .as_deref()
            .map_or(&[], crate::land::NonlandCardNames::options)
    }

    /// Executor revision that issued this frame.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Player making the entry decision.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Exact object before its change of zone.
    pub fn object(&self) -> ObjectId {
        self.object
    }
    /// Entry rule defining the permissible choice.
    pub fn rule(&self) -> crate::land::EntryTap {
        self.rule
    }
    /// Private eligible hand cards for an optional reveal.
    pub fn eligible_reveals(&self) -> &[ObjectId] {
        &self.eligible_reveals
    }
}
/// General N-way option choice issued during resolution (mana bundles, disjunctive choices, modes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionIndexFrame {
    pub(crate) revision: u64,
    pub(crate) entry: StackEntryId,
    pub(crate) instruction: usize,
    pub(crate) chooser: SeatId,
    pub(crate) count: u8,
    pub(crate) labels: Vec<String>,
}
impl OptionIndexFrame {
    /// Revision at which this choice frame was issued.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Player who must choose an option index in `0..count`.
    #[must_use]
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Number of available options (`0..count`).
    #[must_use]
    pub fn count(&self) -> u8 {
        self.count
    }
    /// Human-readable labels for each offered option (`0..count`).
    #[must_use]
    pub fn labels(&self) -> &[String] {
        &self.labels
    }
}

/// Active player's CR 502.3 choice of tapped permanents with "you may choose not to untap"
/// to keep tapped during their untap step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UntapKeepTappedFrame {
    pub(crate) revision: u64,
    pub(crate) chooser: SeatId,
    pub(crate) objects: Vec<ObjectId>,
    /// Objects with CR 502.3 "you may choose not to untap" that may voluntarily remain tapped.
    pub(crate) optional_objects: BTreeSet<ObjectId>,
    /// Active untap-cap constraints (`(candidates, max_allowed_to_untap)`): for each pair, at most
    /// `max_allowed_to_untap` of `candidates` may be omitted from the kept-tapped selection.
    pub(crate) untap_caps: Vec<(Vec<ObjectId>, usize)>,
    /// Active Storage Matrix-style chosen-type constraints: for each entry `(governed_objects, type_groups)`,
    /// the player must choose one group in `type_groups` such that all untapping objects in `governed_objects`
    /// belong to that group.
    pub(crate) untap_type_choices: Vec<(Vec<ObjectId>, Vec<Vec<ObjectId>>)>,
}

impl UntapKeepTappedFrame {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn objects(&self) -> &[ObjectId] {
        &self.objects
    }
    pub fn untap_caps(&self) -> &[(Vec<ObjectId>, usize)] {
        &self.untap_caps
    }
    pub fn untap_type_choices(&self) -> &[(Vec<ObjectId>, Vec<Vec<ObjectId>>)] {
        &self.untap_type_choices
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectDecision {
    Mutation(MutationFrame),
    ManaColor(ManaColorChoice),
    ResolutionManaColor(ResolutionManaColorChoice),
    OptionIndex(OptionIndexFrame),
    /// Single generic interactive choice packet for the Universal Rules Toolbox.
    PromptChoice(crate::toolbox::PromptChoiceFrame),
    RevealedPiles(PileChoiceFrame),
    MyriadDefender(MyriadDefenderFrame),
    ReselectAttackDefender(AttackDefenderFrame),
    OpponentChoice(OpponentChoiceFrame),
    DamageSourceChoice(DamageSourceChoiceFrame),
    DrawReplacement(DrawReplacementFrame),
    CastRecovery(CastRecoveryFrame),
    LinkedAuraChoice(LinkedAuraChoiceFrame),
    LinkedReturnOrder(LinkedReturnOrderFrame),
    EntryChoice(EntryChoiceFrame),
    TokenEntryChoice(crate::token::TokenEntryChoiceFrame),
    TokenAuraChoice(crate::token::TokenAuraChoiceFrame),
    /// Exact precommit selected-effect replacement request.
    ZoneReplacement(ZoneReplacementFrame),
    LibraryTop(LibraryTopFrame),
    /// Executor-issued exact affected-player selection, potentially hidden.
    ResolutionSelect(ResolutionSelectionFrame),
    /// Executor-issued exact physical owner permutation, after every selection.
    ResolutionGraveyardOrder(ResolutionGraveyardOrderFrame),
    OptionalEffect(OptionalEffectFrame),
    ReplacementChooser(ReplacementChooserFrame),
    ResolutionPayment(ResolutionPaymentFrame),
    TokenDefender(crate::token::TokenDefenderFrame),
    TimestampOrder(TokenTimestampOrder),
    TransformOrder(crate::day_night::TransformOrder),
    UntapKeepTapped(UntapKeepTappedFrame),
    Checks(CheckDecision),
    Triggers(TriggerOrder),
    TriggerTarget(TriggerTargetChoice),
    CopyTargets(CopyResolution),
    Damage(DamageDecision),
    Combat(CombatDecision),
    Proliferate(ProliferateChoice),
    CreatureType(CreatureTypeChoice),
}
impl EffectDecision {
    pub fn chooser(&self) -> SeatId {
        match self {
            Self::ManaColor(f) => f.chooser(),
            Self::ResolutionManaColor(f) => f.chooser,
            Self::OptionIndex(f) => f.chooser,
            Self::PromptChoice(f) => f.chooser,
            Self::Mutation(f) => f.chooser(),
            Self::RevealedPiles(f) => f.chooser,
            Self::MyriadDefender(f) => f.chooser(),
            Self::ReselectAttackDefender(f) => f.chooser(),
            Self::OpponentChoice(f) => f.chooser,
            Self::DamageSourceChoice(f) => f.chooser,
            Self::DrawReplacement(f) => f.chooser,
            Self::CastRecovery(f) => f.chooser(),
            Self::LinkedAuraChoice(f) => f.chooser(),
            Self::LinkedReturnOrder(f) => f.chooser(),
            Self::EntryChoice(f) => f.chooser(),
            Self::TokenEntryChoice(f) => f.chooser(),
            Self::TokenAuraChoice(f) => f.chooser(),
            Self::ZoneReplacement(f) => f.chooser(),
            Self::LibraryTop(f) => f.chooser(),
            Self::ResolutionSelect(f) => f.chooser(),
            Self::ResolutionGraveyardOrder(f) => f.chooser(),
            Self::OptionalEffect(f) => f.chooser(),
            Self::ReplacementChooser(f) => f.chooser(),
            Self::ResolutionPayment(f) => f.chooser(),
            Self::TokenDefender(f) => f.chooser(),
            Self::TimestampOrder(f) => f.chooser(),
            Self::TransformOrder(f) => f.chooser(),
            Self::UntapKeepTapped(f) => f.chooser(),
            Self::Checks(f) => f.chooser(),
            Self::Triggers(f) => f.chooser(),
            Self::TriggerTarget(f) => f.chooser(),
            Self::CopyTargets(f) => f.chooser(),
            Self::Damage(f) => f.chooser(),
            Self::Combat(f) => f.chooser(),
            Self::Proliferate(f) => f.chooser(),
            Self::CreatureType(f) => f.chooser(),
        }
    }
    fn required_choice_error(&self) -> EffectError {
        match self {
            Self::ManaColor(_)
            | Self::ResolutionManaColor(_)
            | Self::OptionIndex(_)
            | Self::PromptChoice(_)
            | Self::DrawReplacement(_)
            | Self::Mutation(_)
            | Self::RevealedPiles(_)
            | Self::MyriadDefender(_)
            | Self::ReselectAttackDefender(_)
            | Self::OpponentChoice(_)
            | Self::UntapKeepTapped(_) => EffectError::SelectionRequired,
            Self::DamageSourceChoice(_) | Self::LinkedAuraChoice(_) => {
                EffectError::SelectionRequired
            }
            Self::LinkedReturnOrder(_) => EffectError::TimestampOrderRequired,
            Self::EntryChoice(_) => EffectError::SelectionRequired,
            Self::TokenEntryChoice(_) | Self::TokenAuraChoice(_) => EffectError::SelectionRequired,
            Self::ZoneReplacement(_) => EffectError::SelectionRequired,
            Self::LibraryTop(_) => EffectError::LibraryTopChoiceRequired,
            Self::ResolutionSelect(_) | Self::ResolutionGraveyardOrder(_) => {
                EffectError::SelectionRequired
            }
            Self::OptionalEffect(_) | Self::ReplacementChooser(_) => {
                EffectError::OptionalEffectChoiceRequired
            }
            Self::ResolutionPayment(_) => EffectError::ResolutionPaymentChoiceRequired,
            Self::TokenDefender(_) => EffectError::TokenDefenderRequired,
            Self::TimestampOrder(_) | Self::TransformOrder(_) => {
                EffectError::TimestampOrderRequired
            }
            Self::CopyTargets(_) => EffectError::CopyChoiceRequired,
            Self::TriggerTarget(_) => EffectError::TriggerTargetChoiceRequired,
            Self::Proliferate(_) => EffectError::SelectionRequired,
            Self::CreatureType(_) => EffectError::CreatureTypeChoiceRequired,
            Self::CastRecovery(_) => EffectError::SelectionRequired,
            Self::Checks(_) | Self::Triggers(_) | Self::Damage(_) | Self::Combat(_) => {
                EffectError::DamageChoiceRequired
            }
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionReply {
    /// Put the mutating spell above its target if true, below it otherwise.
    MutateOnTop(bool),
    CastRecovery(CastRecoveryChoice),
    LinkedAuraChoice(TargetRef),
    LinkedReturnOrder(Vec<ObjectId>),
    EntryChoice(crate::land::EntryChoice),
    TokenEntryChoice(crate::land::EntryChoice),
    TokenAuraChoice(TargetRef),
    /// One answer to the current precommit replacement request.
    ZoneReplacement(ZoneReplacementReply),
    LibraryTop(LibraryTopReply),
    /// Distinct members of the current executor-issued frozen selection domain.
    SelectResolution(Vec<ObjectId>),
    /// Complete top-to-bottom permutation of the current physical owner domain.
    OrderResolutionGraveyard(Vec<ObjectId>),
    OptionalEffect(OptionalEffectChoice),
    /// Pick the current participant who will answer a departed player's choice.
    ReplacementChooser(SeatId),
    CascadeCast {
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
    },
    ImpulseCast {
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        mana_abilities: Vec<crate::mana::CastManaActivation>,
    },
    MadnessCast {
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        mana_abilities: Vec<crate::mana::CastManaActivation>,
    },
    ReboundCast {
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
    },
    SuspendCast {
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
    },
    ResolutionPayment(ResolutionPaymentReply),
    TokenDefender(TargetRef),
    MyriadDefender(Option<TargetRef>),
    ReselectAttackDefender(Option<TargetRef>),
    /// Subset of eligible tapped permanents kept tapped during untap (CR 502.3).
    UntapKeepTapped(Vec<ObjectId>),
    /// Subset of eligible opening-hand cards put onto the battlefield pregame (CR 103.6).
    OpeningBattlefield(Vec<ObjectId>),
    OpponentChoice(SeatId),
    ChooseDamageSource(crate::damage::DamageSourceId),
    DrawReplacement(DrawReplacementChoice),
    ChoosePile(u8),
    OptionIndex(u8),
    /// Single generic reply paired with `EffectDecision::PromptChoice`.
    PromptChoice(crate::toolbox::PromptChoiceReply),
    ChooseLandKind(bool),
    TransformOrder(Vec<ObjectId>),
    TimestampOrder(Vec<TokenBatchMember>),
    Discard(Vec<ObjectId>),
    OrderGraveyard(Vec<ObjectId>),
    /// CR 903.9a. An empty selection leaves all commanders in their current zones.
    ReturnCommanders(Vec<ObjectId>),
    /// Select one offered conflict and one exact member of its frozen domain.
    KeepLegend {
        conflict: crate::checks::LegendConflictId,
        keep: ObjectId,
    },
    OrderTriggers(Vec<TriggerInstanceId>),
    TriggerTarget(TargetRef),
    TriggerModes(Vec<crate::mana::CastMode>),
    ApplyCounterDoublersFirst(usize),
    TriggerPermanentTargets(Vec<TargetRef>),
    TriggerSlotTargets {
        slot_targets: Vec<Vec<TargetRef>>,
        target_division: Vec<u16>,
    },
    /// Pay the declaration's locked mana cost; each selected white Phyrexian symbol costs two life.
    PayAttackCost {
        life_symbols: RulesInteger,
        mana: ManaPayment,
    },
    /// Back up the pending declaration so the active player can submit legal attackers.
    RedeclareAttackers,
    /// Reverse the declaration taps while retaining mana abilities and effects.
    RedeclareKeepingMana,
    /// Reverse these specific mana activations, identified by the current declaration.
    RedeclareReversingMana(Vec<crate::game::AttackManaId>),
    DeclareAttackers(Vec<AttackDeclaration>),
    /// CR 508.1e. Members are exact creatures from the accompanying declarations.
    DeclareBandedAttackers {
        attackers: Vec<AttackDeclaration>,
        bands: Vec<Vec<ObjectId>>,
    },
    DeclareBlockers(Vec<BlockDeclaration>),
    AssignCombatDamage(Vec<CombatDamageAssignment>),
    Mulligan(MulliganChoice),
    Bottom(Vec<ObjectId>),
    CopyTargets(CopyTargetChoice),
    DamageOrder(DamageApplication),
    AllocatePrevention(Vec<DamageAllocation>),
    ManaColor(ManaType),
    /// Quantity of the first offered color. The remainder uses the second color.
    SplitMana(RulesInteger),
    Proliferate(Vec<TargetRef>),
    CreatureType(CreatureTypeId),
}
impl From<CopyTargetChoice> for DecisionReply {
    fn from(choice: CopyTargetChoice) -> Self {
        Self::CopyTargets(choice)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleCompletion {
    LinkedReturn,
    LandPlay,
    ActivationCost,
    Checks(CheckCompletion),
    Resolution,
    GameEnded,
    ManaAbility,
    TurnWork(WorkCompleted),
}
/// Operation diagnostics and continuation status; state/append belong to the envelope.
// Returned by value from rule progression; boxing Complete would allocate on every step.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleResult {
    Complete {
        checks: CheckJournal,
        draws: DrawJournal,
        completion: RuleCompletion,
        journal: DamageJournal,
        declarations: Vec<CombatDeclarationRecord>,
        assignments: Vec<CombatAssignmentRecord>,
        permanent_entry: Option<PermanentEntryRecord>,
    },
    Pending {
        checks: CheckJournal,
        draws: DrawJournal,
        frame: EffectDecision,
        journal: DamageJournal,
        declarations: Vec<CombatDeclarationRecord>,
        assignments: Vec<CombatAssignmentRecord>,
    },
}
/// The root consumes successor, typed result and current append together.
pub type RuleProgress = RulesTransition<EffectWindow, RuleResult>;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedCard {
    pub card: CardId,
    pub owner: SeatId,
    pub destination: ObjectDestination,
    pub program: Program,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectError {
    CounterReplacementRequired(CounterReplacementChoice),
    /// Selected object payments cannot legally pay this spell’s cost.
    InvalidCastResource,
    /// The supplied creatures cannot pay a crew or saddle activation cost.
    InvalidPowerContributors,
    /// This permanent already activated a loyalty ability this turn.
    LoyaltyAlreadyActivated,
    /// Not enough loyalty counters to pay the chosen loyalty cost.
    InsufficientLoyalty,
    /// This instance of the source's exhaust ability has been activated.
    AlreadyExhausted,
    /// The printed battlefield or hand restriction does not hold at announcement.
    ActivationConditionNotMet,
    /// A typed bounded replacement failure.
    ZoneReplacement(ZoneReplacementError),
    LibraryTopChoiceRequired,
    WrongLibraryTopFrame,
    InvalidLibraryPartition,
    InconsistentLibraryTopWork,
    /// A selected-object instruction is suspended at its exact native decision.
    SelectionRequired,
    /// The submitted frame differs from the current sole selection owner.
    WrongSelectionFrame,
    /// A selection does not have the executor's exact bounded cardinality.
    InvalidSelectionCount,
    /// A count-correct selection names the same incarnation more than once.
    DuplicateSelection,
    /// A selected incarnation is absent from the frozen current domain.
    SelectionOutsideDomain,
    /// An owner reply is not a complete distinct permutation of its domain.
    InvalidGraveyardPermutation,
    /// Internal stage, source, operation or complete-batch revalidation failed.
    InconsistentSelectionWork,
    OptionalEffectChoiceRequired,
    ResolutionPaymentChoiceRequired,
    WrongOptionalEffectFrame,
    WrongResolutionPaymentFrame,
    IllegalOptionalEffect,
    InvalidResolvingPlayer,
    TokenDefenderRequired,
    /// Multiple permanents controlled by one player need a simultaneous transform timestamp order.
    TransformTimestampOrderRequired,
    TimestampOrderRequired,
    WrongTimestampOrderFrame,
    IllegalTimestampOrder,
    TokenCapacity,
    Trigger(crate::occurrence::TriggerError),
    Check(CheckError),
    Combat(CombatError),
    PlayerLossPending,
    Window(StackWindowError),
    InvalidSetup,
    UnknownObject,
    /// A `PlayerMutation::ConjureCards` instruction named a card absent from both the
    /// conjure catalog and the game's registered printed programs.
    UnknownConjureCard,
    NotCastableSpell,
    /// A spell with split second is on the stack (CR 702.61).
    SplitSecond,
    OpponentActionProhibited,
    SpellCastLimitReached,
    ChosenNameProhibitsCasting,
    CastingFromZoneProhibited,
    ArtifactActivationProhibited,
    /// CR205.4e: no current controlled legendary creature qualifies this cast.
    /// The not-yet-admitted planeswalker type family must extend this predicate.
    LegendarySpellPrerequisite,
    TargetRequired,
    UnexpectedTarget,
    NotLand,
    Timing(TimingError),
    NotAbilitySource,
    CreatureTapRestricted,
    UnknownActivatedAbility,
    NotManaSource,
    UnknownManaAbility,
    ManaColorChoiceRequired,
    /// Commander identities were not supplied at the trusted opening boundary.
    MissingCommanderColorIdentity,
    /// The chosen hybrid payment is not one of the ability’s two colors.
    IllegalHybridManaPayment,
    /// The chosen production is not one of the ability’s printed bundles.
    IllegalManaBundle,
    /// A mana ability’s printed activation condition is not satisfied.
    ManaActivationConditionNotMet,
    /// A permanent entering the battlefield needs a color chosen before entry.
    EntryColorChoiceRequired,
    /// The supplied pre-entry color is outside that permanent's domain.
    IllegalEntryColor,
    WrongManaColorFrame,
    IllegalManaColor,
    NotOwnHand,
    IllegalTarget,
    InsufficientMana,
    ManaPaymentRequired,
    InvalidManaPayment(ManaPaymentError),
    WrongPhase,
    InconsistentProgram,
    CopyChoiceRequired,
    UnexpectedCopyChoice,
    WrongChooser,
    WrongResolutionFrame,
    WrongDamageFrame,
    Characteristics(CharacteristicsError),
    CharacteristicInvariant(CharacteristicInvariantError),
    Damage(DamageError),
    WrongDecisionKind,
    DamageChoiceRequired,
    TriggerTargetChoiceRequired,
    CreatureTypeChoiceRequired,
    WrongCreatureTypeFrame,
    IllegalCreatureType,
}
impl From<StackWindowError> for EffectError {
    fn from(error: StackWindowError) -> Self {
        Self::Window(error)
    }
}
impl From<TimingError> for EffectError {
    fn from(error: TimingError) -> Self {
        Self::Timing(error)
    }
}
impl From<CharacteristicsError> for EffectError {
    fn from(error: CharacteristicsError) -> Self {
        Self::Characteristics(error)
    }
}
impl From<CharacteristicInvariantError> for EffectError {
    fn from(error: CharacteristicInvariantError) -> Self {
        Self::CharacteristicInvariant(error)
    }
}
impl From<DamageError> for EffectError {
    fn from(error: DamageError) -> Self {
        Self::Damage(error)
    }
}
impl From<CheckError> for EffectError {
    fn from(error: CheckError) -> Self {
        Self::Check(error)
    }
}
impl From<CombatError> for EffectError {
    fn from(error: CombatError) -> Self {
        Self::Combat(error)
    }
}
impl From<crate::occurrence::TriggerError> for EffectError {
    fn from(error: crate::occurrence::TriggerError) -> Self {
        Self::Trigger(error)
    }
}
/// Immutable, canonical native state. This is not a safe network projection and
/// cannot be opened over arbitrary existing games: every object has a closed-world program.
/// Privileged snapshot of the existing owners' checked allocator positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectCounters {
    pub next_event: u64,
    pub next_instance: u64,
    pub next_wave: u64,
    pub next_effect: u64,
    pub next_characteristic_timestamp: u64,
    pub next_world_tenure: u64,
    pub next_shield: u64,
    pub next_multiplier: u64,
    pub next_batch: u64,
    pub next_attempt: u64,
}
/// Permission to play an exact card from a specified zone.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CardPlayPermission {
    zone: CardPlayZone,
    object: ObjectId,
    player: SeatId,
    duration: CardPlayDuration,
    any_color: bool,
    any_type: bool,
    free: bool,
    cast_only: bool,
    one_shot_group: Option<u64>,
    alt_cost: Option<crate::mana::ManaCost>,
    exile_if_would_go_to_graveyard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CardPlayDuration {
    ThroughTurn,
    ThroughNextOwnTurn(SeatId),
    DuringNextTurnWaiting(SeatId),
    DuringNextTurnActive(SeatId),
    UntilNextEndStep(SeatId),
    UntilEndOfNextEndStep(SeatId),
    UntilEndOfNextEndStepSkipCurrent(SeatId),
    UntilNextUpkeep(SeatId),
    UntilControllerNextTurn(SeatId),
    WhileInZone,
    WhileSourceControlled {
        source: ObjectId,
        controller: SeatId,
    },
    WhileSourceOnBattlefield(ObjectId),
    WhileCondition {
        source: Option<ObjectId>,
        condition: Box<crate::toolbox::ConditionExpr>,
    },
}

/// Active requirement forcing specific creatures (or all creatures controlled by specific
/// players) to attack a particular player or planeswalker if able (CR 508.1d).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ForcedAttackTargetRule {
    attackers: BTreeSet<ObjectId>,
    attacker_controllers: BTreeSet<SeatId>,
    defender: TargetRef,
    duration: crate::characteristics::ResolvedDuration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TimedGoad {
    object: ObjectId,
    goader: SeatId,
    controller: SeatId,
    source: Option<ObjectId>,
    duration: crate::characteristics::ResolvedDuration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TimedSkipStep {
    player: SeatId,
    step: crate::turn::Step,
    duration: crate::characteristics::ResolvedDuration,
    /// When true, applies only to the next matching step during `duration`, then removes itself.
    one_shot: bool,
    /// Minimum turn number when this skip becomes active (e.g. `current_turn + 1` for "of their next turn").
    min_turn: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CardPlayZone {
    Exile,
    Graveyard,
    Hand,
}

impl CardPlayZone {
    fn allows(self, zone: ObjectZone) -> bool {
        matches!(
            (self, zone),
            (Self::Exile, ObjectZone::Exile)
                | (Self::Graveyard, ObjectZone::Graveyard(_))
                | (Self::Hand, ObjectZone::Hand(_))
        )
    }
}

/// Active duration-scoped game-rule modification installed by `Instruction::ApplyContinuous` (`ContinuousPayload::TemporaryRule`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActiveTemporaryRule {
    pub(crate) id: u64,
    pub(crate) controller: SeatId,
    pub(crate) source_object: Option<ObjectId>,
    pub(crate) source_damage: Option<crate::damage::DamageSource>,
    pub(crate) source_entry: Option<StackEntryId>,
    pub(crate) rule: crate::program::TemporaryRuleKind,
    pub(crate) duration: crate::characteristics::ResolvedDuration,
    pub(crate) resolved_players: BTreeSet<SeatId>,
    pub(crate) resolved_objects: BTreeSet<ObjectId>,
    pub(crate) target: Option<TargetRef>,
    pub(crate) second_target: Option<TargetRef>,
    pub(crate) consumed: bool,
    pub(crate) spell_cast_baselines: BTreeMap<SeatId, u16>,
    /// Card name chosen during resolution of the spell/ability that installed this temporary rule (CR 400.7).
    pub(crate) chosen_card_name: Option<String>,
    /// Damage source(s) chosen on resolution under CR 609.7a (propagated across stack->battlefield
    /// under CR 400.7c). When `Some`, damage rules apply only to these exact sources.
    pub(crate) chosen_damage_sources: Option<BTreeSet<crate::damage::DamageSourceId>>,
}

/// Resolution facts captured when `Instruction::EmitReflexiveTrigger` fires so the resulting
/// reflexive triggered ability can read values from the parent resolution (CR 603.12).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ReflexiveTriggerContext {
    pub(crate) env: crate::toolbox::ExecEnv,
    last_sacrificed_creature: Option<crate::characteristics::PowerToughness>,
    last_sacrificed_mv: Option<RulesInteger>,
    resolution_x: Option<RulesInteger>,
    discarded_types: BTreeSet<CardType>,
    exiled_target: Option<DepartedTarget>,
    last_moved_objects: Vec<ObjectId>,
    last_moved_controllers: Vec<SeatId>,
    last_action_count: Option<RulesInteger>,
    last_action_lki: Vec<crate::characteristics::ObjectCharacteristics>,
    last_action_snapshots: Vec<crate::toolbox::ObjectSnapshot>,
    last_destroyed_lki: Vec<crate::toolbox::ObjectSnapshot>,
    paid_energy: Option<RulesInteger>,
    parent_trigger_objects: Vec<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingAttachedChoice {
    pub(super) object: ObjectId,
    pub(super) chooser: SeatId,
    pub(super) rule: crate::land::EntryTap,
}

/// One scheme set-in-motion choice (`As you set this scheme in motion, choose ...`) awaiting
/// the archenemy's selection before `RulesOccurrence::SchemeSetInMotion` is emitted (CR 904.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingSchemeChoice {
    pub(super) object: ObjectId,
    pub(super) chooser: SeatId,
    pub(super) rule: crate::land::EntryTap,
    pub(super) ongoing: bool,
    pub(super) position: crate::turn::TurnPosition,
}

/// Captured stack snapshot for a spell exiled with delay counters (e.g. Ertai's Meddling).
#[derive(Debug, Clone, PartialEq, Eq)]
struct DelayedExiledSpell {
    controller: SeatId,
    counter_kind: CounterKind,
    original_entry: Box<crate::stack_window::StackEntry>,
    split_half: Option<crate::program::SplitHalf>,
    siege_back: bool,
    prototype: bool,
    adventure: bool,
    payload: Option<StackPayload>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QueuedExtraTurn {
    pub(crate) seat: SeatId,
    pub(crate) schemes_cant_be_set_in_motion: bool,
}

/// A cross-game delayed step trigger queued for the first matching step of the next game played
/// with `with_player` (`Double Play`, `Double Cross`, `Double Dip`, `Double Deal`, `Double Take`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextGameDelayedTrigger {
    pub appearance: crate::occurrence::SupportedAppearance,
    pub controller: SeatId,
    pub with_player: Option<SeatId>,
    pub step: crate::turn::Step,
    pub body: Box<ExecutableBody>,
}

/// Exact half-unit damage prevention shield (e.g. `Save Life`: "Prevent the next 2½ damage").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HalfDamagePreventionShield {
    pub recipient: DamageRecipient,
    pub remaining_halves: RulesInteger,
    pub combat_only: bool,
    pub duration: crate::characteristics::ResolvedDuration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectWindow {
    revision: u64,
    ending_turn: bool,
    ending_combat_phase: bool,
    current_step: Option<crate::turn::Step>,
    current_turn_number: u64,
    counter_order: counter_order::CounterOrderCursor,
    window: StackWindow,
    programs: Arc<BTreeMap<CardId, Program>>,
    /// Named-card conjure catalog keyed by lowercase canonical card name.
    conjure_catalog: Arc<BTreeMap<String, Program>>,
    /// Chosen card to draw when `StaticDrawRule::DrawFromAnywhereInLibrary` is active (Heart of a Duelist).
    preferred_library_draw: BTreeMap<SeatId, ObjectId>,
    /// Tabletop Honor System daytime override (`Some(true)` = sunrise to sunset, `Some(false)` = sunset to sunrise).
    tabletop_honor_daytime: Option<bool>,
    creature_vocabulary: Arc<CreatureTypeVocabulary>,
    name_rules: Arc<spellwake_contracts::names::NameRules>,
    payloads: BTreeMap<StackEntryId, StackPayload>,
    triggers: Box<crate::occurrence::TriggerState>,
    pending_work: Option<PendingWork>,
    pending_post_resolution_shuffles:
        std::collections::VecDeque<(SeatId, crate::occurrence::EventCause)>,
    /// Players who successfully drew at least one card in the current turn.
    cards_drawn_this_turn: BTreeMap<SeatId, RulesInteger>,
    extra_draws_this_turn: BTreeMap<SeatId, RulesInteger>,
    encore_attack_targets: BTreeMap<ObjectId, SeatId>,
    departed_quest_counts: BTreeMap<ObjectId, RulesInteger>,
    spell_ordinals: Option<BTreeMap<SeatId, RulesInteger>>,
    spell_cast_positions: Option<SpellCastPositions>,
    departed_attack_defenders: Option<BTreeMap<ObjectId, (SeatId, Option<ObjectId>)>>,
    track_artifact_tapped_for_mana: bool,
    next_turn_attack_targets: BTreeMap<SeatId, Vec<ObjectId>>,
    attack_directions: Vec<(SeatId, AttackDirection)>,
    required_planeswalker_attacks: Vec<ObjectId>,
    creatures_died_this_turn: RulesInteger,
    token_creators_this_turn: BTreeSet<SeatId>,
    damage: BTreeMap<ObjectId, RulesInteger>,
    /// Un-set fractional ½-damage remainder marked on battlefield creatures (cleared at cleanup).
    damage_half: BTreeMap<ObjectId, bool>,
    /// Un-set exact `π`-damage units marked on battlefield creatures (cleared at cleanup).
    damage_pi: BTreeMap<ObjectId, u32>,
    /// Un-set exact half-unit damage prevention shields remaining on recipients.
    half_prevention_shields: Vec<HalfDamagePreventionShield>,
    /// Deferred `½`-damage remainders for the currently resolving damage batch (committed only if non-prevented).
    pending_batch_half_remainders: Vec<DamageRecipient>,
    /// Deferred `(π - 3)` excess units for the currently resolving damage batch (committed only if non-prevented).
    pending_batch_pi_excess: Vec<(ObjectId, u32)>,
    /// Whether the active `PendingWork::ManaColor` frame carries exact half-units (`City of Ass`).
    pending_mana_color_half: bool,
    /// Exact battlefield incarnations actually damaged by a temporary exile-if-dies effect.
    damage_exile_until_cleanup: BTreeMap<ObjectId, BTreeSet<(StackEntryId, usize)>>,
    regeneration_shields: BTreeMap<ObjectId, BTreeSet<(StackEntryId, usize)>>,
    // Deathtouch is checked once per dealt event even if destruction is prevented.
    deathtouch_damage: BTreeSet<ObjectId>,
    // Only departed incarnations still referenced by an ability need keyword LKI.
    growth_last_known: BTreeMap<ObjectId, crate::occurrence::SupportedAppearance>,
    extra_turns: Vec<QueuedExtraTurn>,
    /// True during an extra turn whose creating effect forbade setting schemes in motion
    /// (e.g. All in Good Time; reset at the beginning of each new turn).
    schemes_cant_be_set_in_motion_this_turn: bool,
    /// Queued one-shot replacements for the next time a player would set a scheme in motion
    /// (e.g. Plots That Span Centuries: next time you would set a scheme in motion, set 3 instead).
    next_set_scheme_in_motion_count: BTreeMap<SeatId, std::collections::VecDeque<u8>>,
    additional_combats: usize,
    additional_combats_no_main: usize,
    additional_steps: std::collections::VecDeque<crate::turn::Step>,
    additional_step_after_phase: bool,
    additional_step_resume: Option<crate::turn::Step>,
    pending_turn_controls: Vec<(SeatId, SeatId, crate::toolbox::TurnControlScope)>,
    active_turn_controller: Option<(SeatId, SeatId, crate::toolbox::TurnControlScope)>,
    /// Resolution-scoped player controls: `(stack_entry_id, controlled_seat, controller_seat)`
    /// active strictly while `stack_entry_id` is the currently resolving entry (CR 718, Word of Command).
    resolution_player_controls: Vec<(crate::stack_window::StackEntryId, SeatId, SeatId)>,
    planeswalk_count: u32,
    chaos_count: u32,
    planar_bottom_order: Vec<usize>,
    resume_turn_order_at: Option<SeatId>,
    /// Turns remaining to be skipped per living player (CR 614.10).
    skip_turns_remaining: BTreeMap<SeatId, u16>,
    skip_steps_remaining: BTreeMap<(SeatId, crate::turn::Step), u16>,
    /// Departed seats whose turn slots were passed before the upcoming untap.
    skipped_turns: BTreeSet<SeatId>,
    departed_damage_sources: BTreeMap<ObjectId, crate::damage::DepartedDamageSource>,
    departed_reflexive_sources: BTreeMap<ObjectId, crate::occurrence::SupportedAppearance>,
    /// Last copiable values of departed permanents whose pending abilities create token copies.
    departed_copy_sources: BTreeMap<ObjectId, Program>,
    /// Snapshots of spells exiled with delay counters (e.g. Ertai's Meddling), keyed by their
    /// exiled incarnation ID until they leave exile or return to the stack as a copy.
    delayed_exiled_spells: BTreeMap<ObjectId, DelayedExiledSpell>,
    granted_dash_entries: BTreeSet<StackEntryId>,
    granted_blitz_entries: BTreeSet<StackEntryId>,
    departed_saga_sources: Option<BTreeMap<ObjectId, occurrence_flow::SagaSource>>,
    aura_graveyard_returns: BTreeMap<ObjectId, ObjectId>,
    mana: BTreeMap<(SeatId, ManaType), RulesInteger>,
    floating_mana: mana_provenance::ManaProvenance,
    retained_mana: Option<std::collections::VecDeque<ManaProductionRecord>>,
    restricted_mana: BTreeMap<(SeatId, ManaType, crate::mana::ManaRestriction), RulesInteger>,
    // Captured stackless mana triggers waiting for independent color choices.
    triggered_mana_queue: Vec<(
        ObjectId,
        crate::mana::ManaAbilityId,
        SeatId,
        SeatId,
        BTreeSet<ManaType>,
    )>,
    life: crate::life::LifeState,
    // The tracked sets exist only if this game has a program reading them.
    spells_cast_by_player: BTreeMap<SeatId, u8>,
    previous_turn_casts: Option<crate::program::PreviousTurnCastCondition>,
    previous_active_spells: Option<u8>,
    transform_orders: BTreeMap<SeatId, Vec<ObjectId>>,
    untap_preface_done: bool,
    untap_keep_tapped: Option<BTreeSet<ObjectId>>,
    cast_history: Option<CastTurnHistory>,
    recent_graveyard_cards: Option<BTreeSet<ObjectId>>,
    activated_this_turn: BTreeMap<
        (
            ObjectId,
            Option<crate::characteristics::CharacteristicTimestamp>,
            ActivatedAbilityId,
            crate::characteristics::ActivationOriginPath,
        ),
        u8,
    >,
    combat_damaged_players_by_source: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    skip_next_controller_untap: BTreeSet<ObjectId>,
    /// Log of Tabletop Honor System physical/vocal/social actions paid as costs or attested.
    pub(crate) tabletop_honor_actions_paid: Vec<(SeatId, String)>,
    /// Cross-game delayed step triggers queued for the next game with a chosen player
    /// (`Double Play`, `Double Cross`, `Double Dip`, `Double Deal`, `Double Take`).
    pub(crate) pending_next_game_triggers: Vec<NextGameDelayedTrigger>,
    /// Target, source and continuous control epoch for an ongoing untap restriction.
    untap_locks: BTreeSet<(ObjectId, ObjectId, crate::object_identity::ControlEpoch)>,
    /// Exact graveyard incarnations whose granted flashback expires at cleanup.
    granted_flashback: BTreeSet<ObjectId>,
    granted_flashback_costs: BTreeMap<ObjectId, ManaCost>,
    must_block_this_turn: BTreeMap<ObjectId, usize>,
    must_be_blocked_this_turn: BTreeMap<ObjectId, usize>,
    creatures_required_to_attack: BTreeMap<ObjectId, usize>,
    /// Turn-scoped player override for choosing which creatures attack (e.g. Master Warcraft, CR 508.1).
    turn_attacking_chooser: Option<SeatId>,
    /// Turn-scoped player override for choosing which creatures block and how (e.g. Master Warcraft, CR 509.1).
    turn_blocking_chooser: Option<SeatId>,
    /// Turn-scoped blocker-pile random assignment replacement (Camouflage).
    turn_camouflage_blockers: bool,
    /// Opt-in ante rules flag (CR 407). False in deterministic non-ante formats.
    playing_for_ante: bool,
    /// External match-coordinator metadata (`Snap Judgment`): when true, whoever wins this
    /// game also wins the enclosing match. Read via `EffectWindow::match_winner_on_game_win()`.
    pub(crate) match_winner_on_game_win: bool,
    /// Winner(s) of the most recent subgame resolved in this game (CR 725, Shahrazad).
    last_subgame_winners: BTreeSet<SeatId>,
    /// Turn-scoped player override for choosing how each player votes (e.g. Illusion of Choice, CR 705.1).
    turn_vote_chooser: Option<SeatId>,
    flash_through_cleanup: BTreeSet<SeatId>,
    /// `(player, source_object, static_id)` entries for `IgnorableStatic` abilities paid to ignore until cleanup (CR 116.2e).
    ignored_statics_this_turn:
        BTreeSet<(SeatId, ObjectId, crate::characteristics::StaticAbilityId)>,
    ability_resolutions_this_turn:
        BTreeMap<(ObjectId, crate::characteristics::ActivationOriginPath), u16>,
    chosen_modal_modes_turn: BTreeMap<(ObjectId, crate::program::TriggeredAbilityId), BTreeSet<u8>>,
    chosen_modal_modes_ever: BTreeMap<(ObjectId, crate::program::TriggeredAbilityId), BTreeSet<u8>>,
    chosen_activated_modal_modes_turn:
        BTreeMap<(ObjectId, crate::activated::ActivatedAbilityId), BTreeSet<u8>>,
    chosen_activated_modal_modes_ever:
        BTreeMap<(ObjectId, crate::activated::ActivatedAbilityId), BTreeSet<u8>>,
    temporary_rules: Vec<ActiveTemporaryRule>,
    next_temp_rule_id: u64,
    uncounterable_stack_entries: BTreeSet<StackEntryId>,
    uncounterable_by_colors: BTreeMap<StackEntryId, crate::program::ColorMask>,
    pending_reflexive_context: BTreeMap<TriggerInstanceId, ReflexiveTriggerContext>,
    source_cast_uses: BTreeSet<(ObjectId, crate::characteristics::StaticAbilityId)>,
    source_cast_type_uses:
        BTreeMap<(ObjectId, crate::characteristics::StaticAbilityId), BTreeSet<CardType>>,
    source_cast_pending:
        BTreeMap<StackEntryId, Vec<(ObjectId, crate::characteristics::StaticAbilityId)>>,
    track_combat_prices: bool,
    track_discard_prices: bool,
    commanders: BTreeMap<CardId, CommanderRecord>,
    commander_color_identities: Option<BTreeMap<SeatId, BTreeSet<crate::characteristics::Color>>>,
    goaded: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    permanent_goaded: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    timed_goads: Vec<TimedGoad>,
    forced_attack_targets: Vec<ForcedAttackTargetRule>,
    timed_skip_steps: Vec<TimedSkipStep>,
    phased_out_until_source_leaves: BTreeMap<ObjectId, Vec<(ObjectId, bool)>>,
    /// Permanents phased out until `(roller_seat, max_roll)` is rolled while visiting Attractions (Ferris Wheel).
    phased_out_until_attraction_roll: Vec<(ObjectId, SeatId, u8)>,
    /// Permanents phased out until a player planeswalks (CR 702.26 / CR 901.14; e.g. Unyaro).
    phased_out_until_planeswalk: BTreeSet<ObjectId>,
    entry_color_choices: BTreeMap<ObjectId, ManaType>,
    entry_creature_type_choices:
        BTreeMap<ObjectId, spellwake_contracts::creature_types::CreatureTypeId>,
    entry_choices: BTreeMap<ObjectId, crate::land::EntryChoice>,
    pending_attached_choices: VecDeque<PendingAttachedChoice>,
    pending_scheme_choices: VecDeque<PendingSchemeChoice>,
    entry_pay_life_choices: BTreeMap<ObjectId, bool>,
    prospective_entry_controllers: BTreeMap<ObjectId, SeatId>,
    resolution_entry_choices: BTreeMap<ObjectId, crate::land::EntryChoice>,
    prospective_devour_counters: BTreeMap<ObjectId, usize>,
    prospective_amplify_counters: BTreeMap<ObjectId, usize>,
    prospective_as_enters_counters: BTreeMap<ObjectId, Vec<(CounterKind, RulesInteger)>>,
    prospective_entry_copies: BTreeMap<ObjectId, entry_copy::EntryCopyResult>,
    copy_entry_counters: BTreeMap<ObjectId, usize>,
    copy_entry_typed_counters: BTreeMap<ObjectId, Vec<(CounterKind, RulesInteger)>>,
    pending_next_spell_entry_counters: BTreeMap<StackEntryId, Vec<(CounterKind, RulesInteger)>>,
    pending_copy_riders: BTreeMap<ObjectId, (Box<ExecutableBody>, ObjectId)>,
    resolution_aura_choices: BTreeMap<ObjectId, TargetRef>,
    settled_entry_destinations: BTreeMap<ObjectId, crate::program::PublicZoneDestination>,
    pending_entry_reveals: Vec<GameObject>,
    independent_exile_links:
        BTreeMap<(ObjectId, crate::program::LinkedExileGroup), BTreeSet<ObjectId>>,
    linked_search_results: BTreeMap<ObjectId, Vec<ObjectId>>,
    monarch_linked_exiles: Vec<(ObjectId, SeatId)>,
    linked_return_work: Option<LinkedReturnWork>,
    deferred_selected_activation: Option<(
        selected_activation_cost::SelectedActivationOwner,
        ManaPaymentRecord,
    )>,
    deferred_activation: Option<DeferredActivation>,
    deferred_cast: Option<DeferredCast>,
    cast_cost_replacement: Option<CastCostReplacementWork>,
    settled_cast_cost_madness: BTreeSet<ObjectId>,
    settled_cast_cost_destinations: BTreeMap<ObjectId, crate::program::PublicZoneDestination>,
    settled_cast_cost_order: Vec<ObjectId>,
    deferred_mana_cast: Option<DeferredManaCast>,
    completed_deferred_receipts: Option<(
        ManaPaymentRecord,
        Option<crate::activated::AbilityActivationRecord>,
    )>,
    completed_search_shuffle: Option<(EntropyTape, ShuffleRecord)>,
    cost_entropy: Option<EntropyTape>,
    completed_land_play: Option<LandPlayRecord>,
    // Every zone entry allocates a new identity. This also covers tokens, copied permanents,
    // and unusual entry effects, without mistaking a control change for an entry.
    turn_start_incarnation: ObjectId,
    damage_to_players_this_turn: Option<BTreeMap<SeatId, RulesInteger>>,
    table_variant: crate::variants::TableVariant,
    seat_teams: BTreeMap<SeatId, crate::variants::TeamId>,
    range_of_influence: Option<u8>,
    planechase: Option<crate::variants::PlanechaseState>,
    archenemy: Option<crate::variants::ArchenemyState>,
    emperor: Option<crate::variants::EmperorState>,
    kingdoms: Option<crate::variants::KingdomsState>,
    shared_team_turn: Option<crate::variants::SharedTeamTurnState>,
    warped: BTreeMap<ObjectId, u64>,
    plotted: BTreeMap<ObjectId, u64>,
    /// Permission is bound to an exile incarnation and player, and cleared on the next turn.
    free_exiled_cards: BTreeSet<(ObjectId, SeatId)>,
    free_exiled_noncreature_spells: BTreeSet<(ObjectId, SeatId)>,
    typed_exile_cohorts: BTreeMap<StackEntryId, TypedExileCohort>,
    typed_exile_pending: BTreeMap<StackEntryId, (StackEntryId, CardType)>,
    draw_replacement: Option<Box<draw_replacement::DrawReplacement>>,
    pending_life_replacement: Option<Box<event_replacement::PendingLifeReplacement>>,
    pending_token_replacement: Option<Box<event_replacement::PendingTokenReplacement>>,
    pending_entering_attackers: VecDeque<(ObjectId, SeatId)>,
    pending_turn_replacement: Option<Box<event_replacement::PendingTurnReplacement>>,
    deferred_turn_schedule: Option<(crate::turn::TurnScheduler, Option<SeatId>)>,
    active_event_replacements:
        BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
    active_emblem_replacements: BTreeSet<(
        crate::emblem::EmblemId,
        crate::characteristics::StaticAbilityId,
    )>,
    pending_proliferates: Option<u8>,
    adventured: BTreeSet<(ObjectId, SeatId)>,
    card_play_permissions: Vec<CardPlayPermission>,
    next_play_permission_group: u64,
    temporary_any_color_exile_cast: BTreeSet<(ObjectId, SeatId)>,
    any_type_exile_cast: BTreeSet<(ObjectId, SeatId)>,
    exile_play_until_next: BTreeMap<ObjectId, (ObjectId, SeatId)>,
    /// Exile incarnations concealed from everyone except their authorized viewer.
    face_down_exile: BTreeMap<ObjectId, SeatId>,
    token_linked_exiles: BTreeMap<ObjectId, Option<ObjectId>>,
    source_created_tokens: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    poison: BTreeMap<SeatId, RulesInteger>,
    combat_rules: CombatRules,
    combat: Option<CombatState>,
    characteristics: Box<CharacteristicState>,
    damage_state: Box<DamageState>,
    failed_draws: BTreeSet<SeatId>,
    state_based_losses: BTreeSet<SeatId>,
    pub(crate) won_by_effect: Option<(SeatId, ObjectId)>,
    object_tags: crate::toolbox::ObjectTagStore,
    /// Monotonic id generator for non-stack inline executions (starting at `1 << 63` so it never
    /// collides with `StackEntryId::raw()`).
    next_inline_tag_instance_id: u64,
    state_tracks: crate::toolbox::StateTrackStore,
    side_decks: crate::toolbox::SideDeckStore,
    /// Sprocket number (`1..=3`) assigned to each Contraption permanent on the battlefield (CR 701.39).
    contraption_sprockets: BTreeMap<ObjectId, u8>,
    /// Per-player CRANK! counter position (`0` = not yet placed, `1..=3` = active sprocket) (CR 701.39).
    crank_counters: BTreeMap<SeatId, u8>,
    choice_history: Vec<crate::toolbox::ChoiceRecord>,
}
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct SpellCastPositions {
    count: u64,
    positions: BTreeMap<StackEntryId, u64>,
}

/// Events in the current scheduled turn used to determine a conditional casting price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastTurnHistory {
    /// Incarnations created by a discard, retained for the remainder of this turn.
    pub discarded: BTreeMap<ObjectId, SeatId>,
    /// Creature types of sources that dealt combat damage to a player, captured at the damage event.
    pub combat_types: BTreeMap<SeatId, BTreeSet<CreatureTypeId>>,
    /// Controllers of Assassin creatures or commanders that dealt combat damage to a player.
    pub freerunning: BTreeSet<SeatId>,
    pub spells: RulesInteger,
    pub grave_permanents: RulesInteger,
    pub casters: BTreeSet<SeatId>,
    pub lost_life: BTreeSet<SeatId>,
    /// Distinct mana values among spells cast and lands played by each player this turn (Coststorm).
    pub played_mana_values: BTreeMap<SeatId, BTreeSet<RulesInteger>>,
}
impl Default for CastTurnHistory {
    fn default() -> Self {
        Self {
            discarded: BTreeMap::new(),
            combat_types: BTreeMap::new(),
            freerunning: BTreeSet::new(),
            spells: 0.into(),
            grave_permanents: 0.into(),
            casters: BTreeSet::new(),
            lost_life: BTreeSet::new(),
            played_mana_values: BTreeMap::new(),
        }
    }
}
/// The state, payment and current rules append are adopted together.
pub type CastTransition = RulesTransition<EffectWindow, ManaPaymentRecord>;
/// Fixed production transports the same append as its successful state.
pub type ManaActivationTransition = RulesTransition<EffectWindow, ManaProductionRecord>;
/// Immutable executor-issued token for an ability that has already paid its tap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaColorChoice {
    revision: u64,
    source: ObjectId,
    ability: crate::mana::ManaAbilityRef,
    chooser: SeatId,
    amount: RulesInteger,
    colors: BTreeSet<ManaType>,
}
impl ManaColorChoice {
    /// Exact executor revision at which this color choice was issued.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn source(&self) -> ObjectId {
        self.source
    }
    pub fn ability(&self) -> crate::mana::ManaAbilityRef {
        self.ability
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn amount(&self) -> &RulesInteger {
        &self.amount
    }
    pub fn colors(&self) -> &BTreeSet<ManaType> {
        &self.colors
    }
}
/// The legal new defenders for an attacking creature during resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackDefenderFrame {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    attacker: ObjectId,
    defenders: BTreeMap<TargetRef, SeatId>,
}
impl AttackDefenderFrame {
    /// Controller of the resolving ability.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Exact attacking incarnation whose defender may change.
    pub fn attacker(&self) -> ObjectId {
        self.attacker
    }
    /// Seats and planeswalkers this attacker can be redirected to.
    pub fn defenders(&self) -> impl Iterator<Item = TargetRef> + '_ {
        self.defenders.keys().copied()
    }
}
/// Direction around the table starting at the attacking player's seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttackDirection {
    Left,
    Right,
}

/// Public seats eligible for a choice of opponent made as an instruction resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpponentChoiceFrame {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    opponents: Vec<SeatId>,
}
impl OpponentChoiceFrame {
    /// Controller making the choice.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Eligible opponents in turn order.
    pub fn opponents(&self) -> &[SeatId] {
        &self.opponents
    }
}
/// The resolving effect's non-targeted choice of a source of damage (CR 609.7a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageSourceChoiceFrame {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    sources: Vec<crate::damage::DamageSourceId>,
}
impl DamageSourceChoiceFrame {
    /// The controller selecting the damage source.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Exact legal public damage sources available to the resolving instruction.
    pub fn sources(&self) -> &[crate::damage::DamageSourceId] {
        &self.sources
    }
}
/// Choice of a mana color made while an instruction resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionManaColorChoice {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    colors: BTreeSet<ManaType>,
    split: Option<(ManaType, ManaType, RulesInteger)>,
}
impl ResolutionManaColorChoice {
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn colors(&self) -> &BTreeSet<ManaType> {
        &self.colors
    }
    /// The first color, the remainder color and the total when allocating mana.
    pub fn split(&self) -> Option<(ManaType, ManaType, &RulesInteger)> {
        self.split
            .as_ref()
            .map(|(first, second, total)| (*first, *second, total))
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    pub fn instruction(&self) -> usize {
        self.instruction
    }
}
// Short-lived transition return value for mana activation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaActivationResult {
    Complete {
        production: ManaProductionRecord,
    },
    Pending {
        frame: ManaColorChoice,
    },
    /// A cost replacement or related immediate rule requires a decision.
    PendingRule {
        frame: EffectDecision,
    },
}
pub type ManaActivationProgress = RulesTransition<EffectWindow, ManaActivationResult>;
// Short-lived internal dispatch result for mana color resolution.
#[allow(clippy::large_enum_variant)]
pub(crate) enum ManaColorResolution {
    Complete(ManaActivationTransition),
    Pending(ManaActivationProgress),
    Damage {
        production: ManaProductionRecord,
        progress: RuleProgress,
    },
}
#[derive(Default)]
struct ManaActivationChoices<'a> {
    payment: Option<&'a ManaPayment>,
    bundle: Option<&'a BTreeMap<ManaType, RulesInteger>>,
    cost_objects: Option<&'a [ObjectId]>,
    recipient: Option<SeatId>,
    restricted: Option<&'a [crate::mana::RestrictedManaSpend]>,
}
/// Exactly one owned rules process, never parallel mutable continuation fields.
// Sole active work slot on EffectWindow; Damage/Resolution are the hot variants.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingWork {
    ManaSacrifice(Box<ManaSacrificeWork>),
    PermanentEntry(Box<PermanentEntryWork>),
    CastRecovery(Box<CastRecoveryFrame>),
    BattlefieldEntry(Box<BattlefieldEntryWork>),
    SearchEntry(Box<library_search::SearchEntryWork>),
    LandPlay(Box<LandPlayWork>),
    ActivationCost(Box<ActivationCostWork>),
    SelectedActivationCost(Box<selected_activation_cost::SelectedActivationCostWork>),
    GraveyardExile(Box<graveyard_exile::GraveyardExileWork>),
    GraveyardShuffle(Box<graveyard_shuffle::GraveyardShuffleWork>),
    LibraryTop(Box<LibraryTopWork>),
    LookTop(Box<look_top::LookTopWork>),
    ResolutionSelection(Box<ResolutionSelectionWork>),
    OptionalEffect(Box<OptionalEffectWork>),
    ResolutionPayment(Box<ResolutionPaymentWork>),
    TokenEntry(Box<TokenEntryWork>),
    AsEntersBody(Box<as_enters_flow::AsEntersBodyWork>),
    ResolutionExit(Box<ResolutionExitWork>),
    Checks(CheckProcess),
    Combat(CombatCursor),
    Damage(DamageWork),
    Resolution(ResolutionCursor),
    ManaColor(Box<ManaColorWork>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct ManaSacrificeWork {
    source: GameObject,
    sacrificed: GameObject,
    ability: crate::mana::ManaAbilityRef,
    actor: SeatId,
    parent: ManaParent,
    output: ManaOutput,
    source_tap: SacrificedManaSource,
    batch: Option<ZoneReplacementBatch>,
}

/// Last-known type membership after the tap cost and before the source leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SacrificedManaSource {
    tapped: bool,
    was_land: bool,
    was_artifact: bool,
    source_traits: Vec<crate::program::ManaSourceTrait>,
    names: spellwake_contracts::names::ObjectNames,
    spend_effect: Option<crate::mana::ManaSpendEffect>,
    source_appearance: Option<Box<crate::occurrence::SupportedAppearance>>,
}

/// One payload owner for instruction bodies and ordinary original permanent
/// spells. Permanent copies/tokens are not represented by this tag.
#[derive(Debug, Clone, PartialEq, Eq)]
enum StackPayload {
    Instructions(Box<InstructionPayload>),
    Permanent,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct RevealedCostCard {
    object: ObjectId,
    last_power: RulesInteger,
    mana_value: RulesInteger,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct InstructionPayload {
    /// Whether this spell satisfied its printed actual-mana-spent threshold. Copies start false.
    met_mana_threshold: bool,
    /// Chosen player for each target of a for-each-player clause.
    target_controllers: BTreeMap<TargetId, SeatId>,
    /// Last known power of a single creature sacrificed as this ability's cost.
    sacrificed_creature_power: Option<RulesInteger>,
    sacrificed_creature_toughness: Option<RulesInteger>,
    exiled_cost_creature: Option<(ObjectId, RulesInteger)>,
    /// All objects exiled to pay this spell or ability's exile cost (e.g. Coin of Fate, Primordial Mist).
    exiled_cost_objects: Vec<ObjectId>,
    /// Post-move object incarnations of permanents sacrificed to pay this ability's sacrifice cost.
    sacrificed_cost_objects: Vec<ObjectId>,
    /// Last-known names of cards discarded to pay this ability's discard cost (e.g. Urza's Hot Tub).
    discarded_cost_names: Vec<spellwake_contracts::names::ObjectNames>,
    exiled_source_object: Option<ObjectId>,
    /// Cards spliced onto this spell on the stack (CR 702.47), with their last-known names.
    spliced_cards: Vec<(ObjectId, spellwake_contracts::names::ObjectNames)>,
    /// Last-known mana value captured when exiling a creature as an activation cost (e.g. Food Chain).
    exiled_cost_mana_value: Option<RulesInteger>,
    exiled_activation_copy: Option<Box<Program>>,
    granting_damage_source: Option<Box<DamageSource>>,
    sacrificed_creature_subtypes: BTreeSet<CreatureTypeId>,
    sacrificed_lki: Option<Box<crate::characteristics::ObjectCharacteristics>>,
    /// Last-known characteristics of an activated ability's source at activation time (CR 113.7a).
    source_lki: Option<Box<crate::characteristics::ObjectCharacteristics>>,
    /// True when this stack entry is an activated cycling ability (CR 702.29).
    is_cycling_ability: bool,
    /// True when this stack entry is an activated exhaust ability (CR 702.180).
    is_exhaust_ability: bool,
    /// True once a `ReplaceableEvent::CyclingDraw` replacement has replaced this cycling draw (CR 614.5).
    cycling_draw_replaced: bool,
    /// True when this entry is an activated mana ability resolving immediately without the stack (CR 605.1a / 605.3b).
    is_activated_mana_ability: bool,
    /// True when this activated mana ability included `{T}` in its activation cost (CR 106.12a).
    tapped_source_for_mana: bool,
    /// Accumulated mana produced while this activated mana ability resolved (for CR 106.12a / CR 605.1b).
    produced_mana: BTreeMap<ManaType, RulesInteger>,
    paid_creature_taps: usize,
    paid_named_counters: Option<RulesInteger>,
    paid_energy: Option<RulesInteger>,
    cost_die_roll_result: Option<RulesInteger>,
    target_division: BTreeMap<TargetId, u16>,
    activated_ability: Option<crate::characteristics::ActivationOriginPath>,
    myriad: Option<myriad::MyriadChoices>,
    delayed_copy_action: Option<crate::occurrence::DelayedCopyAction>,
    activated_as_loyalty: bool,
    activated_planeswalker_types: BTreeSet<crate::program::PlaneswalkerSubtype>,
    spell_target_mana_value: Option<RulesInteger>,
    copied_mana_value: Option<RulesInteger>,
    departed_source_counters: BTreeMap<CounterKind, RulesInteger>,
    encore_source: Option<Box<crate::occurrence::SupportedAppearance>>,
    source_charge_count: Option<RulesInteger>,
    sacrificed_permanent_mana_value: Option<RulesInteger>,
    revealed_cost_card: Option<RevealedCostCard>,
    discarded_cost_card: Option<(
        RulesInteger,
        Box<crate::characteristics::ObjectCharacteristics>,
    )>,
    splice_target_bodies: BTreeMap<TargetId, ExecutableBody>,
    modes: Vec<modes::SelectedMode>,
    cascade: Option<cascade::CascadeBatch>,
    copy_run: Option<cast_copies::CopyRun>,
    pending_copy_targets: Vec<Option<TargetChoice>>,
    rebound_over_buyback: Option<bool>,
    exile_on_resolve: bool,
    exile_on_resolve_optional: Option<bool>,
    exile_if_graveyard: bool,
    exile_on_resolve_link: Option<ObjectId>,
    slot_bindings: Vec<(TargetClauseId, crate::toolbox::BindingId)>,
    slot_clauses: Vec<multi_target::ExpandedSlotClause>,
    slot_target_lki: BTreeMap<TargetId, multi_target::SlotTargetLki>,
    return_to_hand_on_resolve: bool,
    library_on_resolve: Option<crate::program::LibraryPlacement>,
    shuffle_transformed_on_resolve: bool,
    cannot_be_countered_by_temp: bool,
    reflexive_context: Option<ReflexiveTriggerContext>,
    copiable_traits: Option<CopiableSpellTraits>,
    body: ExecutableBody,
    bindings: ExecutionBindings,
}
/// Instruction spells own their copy values separately from execution bindings.
/// Abilities have no spell traits; Some(empty) remains a nameless ordinary spell.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CopiableSpellTraits {
    cannot_be_countered: bool,
    cannot_be_countered_if: Option<Box<crate::toolbox::ConditionExpr>>,
    colors: BTreeSet<crate::characteristics::Color>,
    keywords: BTreeSet<KeywordAbility>,
    card_types: BTreeSet<CardType>,
    creature_subtypes: BTreeSet<CreatureTypeId>,
    spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
    artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    names: spellwake_contracts::names::ObjectNames,
    supertypes: BTreeSet<crate::program::Supertype>,
    mana_value: RulesInteger,
    triggered: Vec<crate::program::TriggeredAbility>,
}
/// Borrowed projection of the existing original-or-owned trait source.
struct CopiableSpellTraitsRef<'a> {
    cannot_be_countered: bool,
    cannot_be_countered_if: Option<&'a crate::toolbox::ConditionExpr>,
    keywords: &'a BTreeSet<KeywordAbility>,
    names: &'a spellwake_contracts::names::ObjectNames,
    supertypes: &'a BTreeSet<crate::program::Supertype>,
    card_types: &'a BTreeSet<CardType>,
    creature_subtypes: &'a BTreeSet<CreatureTypeId>,
    spell_subtypes: &'a BTreeSet<crate::program::SpellSubtype>,
    artifact_subtypes: &'a BTreeSet<crate::program::ArtifactSubtype>,
    enchantment_subtypes: &'a BTreeSet<crate::program::EnchantmentSubtype>,
    triggered: &'a [crate::program::TriggeredAbility],
}
impl CopiableSpellTraits {
    fn from_program(program: &Program) -> Self {
        Self {
            cannot_be_countered: program.cannot_be_countered,
            cannot_be_countered_if: program.cannot_be_countered_if.clone(),
            colors: if program.printed_keywords.contains(&KeywordAbility::Devoid) {
                BTreeSet::new()
            } else {
                program.defined_colors()
            },
            keywords: program.printed_keywords.clone(),
            card_types: program.card_types.clone(),
            creature_subtypes: program.creature_subtypes.clone(),
            spell_subtypes: program.spell_subtypes.clone(),
            artifact_subtypes: program.artifact_subtypes.clone(),
            enchantment_subtypes: program.enchantment_subtypes.clone(),
            names: program.names.clone(),
            supertypes: program.supertypes.clone(),
            mana_value: program.mana_value(),
            triggered: program.triggered.clone(),
        }
    }
}
impl StackPayload {
    fn from_body(body: ExecutableBody, copiable_traits: Option<CopiableSpellTraits>) -> Self {
        Self::Instructions(Box::new(InstructionPayload {
            met_mana_threshold: false,
            target_controllers: BTreeMap::new(),
            revealed_cost_card: None,
            discarded_cost_card: None,
            sacrificed_permanent_mana_value: None,
            activated_ability: None,
            myriad: None,
            delayed_copy_action: None,
            activated_as_loyalty: false,
            activated_planeswalker_types: BTreeSet::new(),
            spell_target_mana_value: None,
            copied_mana_value: None,
            departed_source_counters: BTreeMap::new(),
            encore_source: None,
            source_charge_count: None,
            sacrificed_creature_power: None,
            sacrificed_creature_toughness: None,
            exiled_cost_creature: None,
            exiled_cost_objects: Vec::new(),
            sacrificed_cost_objects: Vec::new(),
            discarded_cost_names: Vec::new(),
            exiled_source_object: None,
            spliced_cards: Vec::new(),
            exiled_cost_mana_value: None,
            exiled_activation_copy: None,
            granting_damage_source: None,
            sacrificed_creature_subtypes: BTreeSet::new(),
            sacrificed_lki: None,
            source_lki: None,
            is_cycling_ability: false,
            is_exhaust_ability: false,
            cycling_draw_replaced: false,
            is_activated_mana_ability: false,
            tapped_source_for_mana: false,
            produced_mana: BTreeMap::new(),
            paid_creature_taps: 0,
            paid_named_counters: None,
            paid_energy: None,
            cost_die_roll_result: None,
            target_division: BTreeMap::new(),
            splice_target_bodies: BTreeMap::new(),
            modes: Vec::new(),
            rebound_over_buyback: None,
            exile_on_resolve: false,
            exile_on_resolve_optional: None,
            exile_if_graveyard: false,
            exile_on_resolve_link: None,
            slot_bindings: Vec::new(),
            slot_clauses: Vec::new(),
            slot_target_lki: BTreeMap::new(),
            return_to_hand_on_resolve: false,
            library_on_resolve: None,
            shuffle_transformed_on_resolve: false,
            cannot_be_countered_by_temp: false,
            reflexive_context: None,
            cascade: None,
            copy_run: None,
            pending_copy_targets: Vec::new(),
            copiable_traits,
            body,
            bindings: ExecutionBindings::default(),
        }))
    }
    fn body(&self) -> Option<&ExecutableBody> {
        match self {
            Self::Instructions(payload) => Some(&payload.body),
            Self::Permanent => None,
        }
    }
    fn instructions(&self) -> Option<&[Instruction]> {
        match self {
            Self::Instructions(payload) => Some(&payload.body.instructions),
            Self::Permanent => None,
        }
    }
}
/// Privileged borrowed payload inspection, independent of current stack membership.
/// This does not grant mutation, resumption or a safe public projection.
#[derive(Debug, Clone, Copy)]
pub struct RetainedStackPayload<'a> {
    /// Actual entry key under which the payload is retained.
    pub entry: StackEntryId,
    /// Entire body, including instructions not reached by the current cursor.
    pub body: Option<&'a ExecutableBody>,
    /// Complete owned copiable trigger definitions, independent of donor lifetime.
    pub copied_triggered: Option<&'a [crate::program::TriggeredAbility]>,
    /// Printed keywords owned by a copied spell.
    pub copied_keywords: Option<&'a BTreeSet<KeywordAbility>>,
    /// Last-known power of a single creature sacrificed to activate this entry.
    pub sacrificed_creature_power: Option<&'a RulesInteger>,
    pub paid_creature_taps: usize,
    /// Actual retained capture bindings, not reconstructed from current objects.
    pub bindings: Option<&'a ExecutionBindings>,
}
/// CR 608.2h last-known information for a targeted object during resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TargetLki {
    pub(super) owner: SeatId,
    pub(super) controller: Option<SeatId>,
    pub(super) mana_value: RulesInteger,
    pub(super) power: Option<RulesInteger>,
    pub(super) toughness: Option<RulesInteger>,
    pub(super) names: Option<spellwake_contracts::names::ObjectNames>,
    pub(super) has_non_keyword_abilities: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SecretChoiceState {
    choosers: std::collections::VecDeque<SeatId>,
    object_candidates: Vec<ObjectId>,
    recorded_indices: Vec<(SeatId, u8)>,
    recorded_objects: Vec<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LifeBidState {
    bidders: Vec<SeatId>,
    high_bidder: SeatId,
    high_bid: u32,
    needs_initial_choice: bool,
    turn_idx: usize,
    consecutive_passes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClashState {
    chooser: SeatId,
    opponent: SeatId,
    chooser_card: Option<ObjectId>,
    opponent_card: Option<ObjectId>,
    stage: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DiscoverState {
    candidate: Option<ObjectId>,
    exiled: Vec<ObjectId>,
    awaiting_random_bottom: bool,
    bottom_order: Option<Vec<ObjectId>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingImmediateCastState {
    pub(super) card_id: ObjectId,
    pub(super) chosen_modes: Option<Vec<u8>>,
    pub(super) resolved_modes: Vec<crate::mana::CastMode>,
    pub(super) single_target: Option<TargetRef>,
    pub(super) slot_targets: Vec<Vec<TargetRef>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolutionResults {
    target_lki: BTreeMap<ObjectId, TargetLki>,
    sampled_graveyard_cards: Option<BTreeSet<ObjectId>>,
    revealed_top_types: BTreeSet<CardType>,
    revealed_top_card: Option<ObjectId>,
    last_amassed_army: Option<ObjectId>,
    countered_spell_controller: Option<(StackEntryId, SeatId)>,
    countered_spell_spliced_cards: Vec<(ObjectId, spellwake_contracts::names::ObjectNames)>,
    counter_target_types: BTreeSet<CardType>,
    counter_target_entry: Option<StackEntryId>,
    counter_target_card: Option<ObjectId>,
    counter_target_mana_value: Option<RulesInteger>,
    shuffled_source_owner: Option<SeatId>,
    destroyed_target_controller: Option<SeatId>,
    destroyed_cards_to_graveyard: Vec<ObjectId>,
    destruction_target_toughness: Option<RulesInteger>,
    destruction_target_controller: Option<SeatId>,
    power_damage_cohort: Option<(ObjectId, Vec<ObjectId>)>,
    destruction_target_subtypes: BTreeSet<CreatureTypeId>,
    last_sacrifice: bool,
    last_action_succeeded: bool,
    last_action_count: Option<RulesInteger>,
    last_action_lki: Vec<crate::characteristics::ObjectCharacteristics>,
    last_action_snapshots: Vec<crate::toolbox::ObjectSnapshot>,
    last_destroyed_lki: Vec<crate::toolbox::ObjectSnapshot>,
    parent_trigger_objects: Vec<ObjectId>,
    paid_energy: Option<RulesInteger>,
    discarded_types: BTreeSet<CardType>,
    moved_library_types: BTreeSet<CardType>,
    milled_mana_values: Vec<RulesInteger>,
    selected_graveyard_exile_creatures: usize,
    last_sacrificed_creature: Option<crate::characteristics::PowerToughness>,
    last_sacrificed_mv: Option<RulesInteger>,
    returned_target_permanent: Option<ObjectId>,
    last_die_roll: Option<RulesInteger>,
    last_die_rolls: Vec<u16>,
    last_die_roll_history: Vec<(u16, u16)>,
    /// `(destination_object, counter_kind)` recorded by the most recent `CounterOp::Move`
    /// (`Everythingamajig`, `Giant Fan`).
    last_moved_counter: Option<(ObjectId, CounterKind)>,
    die_roll_ready: bool,
    die_roll_ignore_chosen: usize,
    die_roll_reroll_index: Option<usize>,
    die_roll_sum_extra: usize,
    die_roll_mod_done: Vec<(ObjectId, usize)>,
    die_roll_reroll_done: Vec<(crate::characteristics::StaticAbilityId, ObjectId, usize)>,
    last_coin_flips_won: Option<RulesInteger>,
    last_coin_flips_lost: Option<RulesInteger>,
    last_coin_flip_won: Option<bool>,
    last_coin_flip_by_player: BTreeMap<SeatId, bool>,
    discarded_types_by_player: BTreeMap<SeatId, BTreeSet<CardType>>,
    /// Cards most recently revealed during this resolution, keyed by the player who revealed them.
    revealed_by_player: BTreeMap<SeatId, Vec<ObjectId>>,
    coin_flip_ready: bool,
    random_player_ready: bool,
    random_option_ready: bool,
    random_counter_kind: Option<CounterKind>,
    random_counter_ready: bool,
    random_conjure_indices: Vec<usize>,
    random_conjure_ready: bool,
    chosen_card_type: Option<CardType>,
    chosen_basic_land_type: Option<crate::land::LandType>,
    chosen_card_name: Option<String>,
    last_moved_controllers: Vec<SeatId>,
    last_moved_objects: Vec<ObjectId>,
    last_fought_objects: Vec<ObjectId>,
    moved_from_id: BTreeMap<ObjectId, ObjectId>,
    as_enters_target: Option<ObjectId>,
    chosen_number: Option<RulesInteger>,
    chosen_option_index: Option<u8>,
    vote_counts: Vec<u16>,
    vote_cast_order: Vec<(u8, SeatId)>,
    winning_vote_option: Option<u8>,
    vote_object_candidates: Vec<ObjectId>,
    vote_player_candidates: Vec<SeatId>,
    vote_color_candidates: Vec<crate::characteristics::Color>,
    winning_vote_colors: crate::program::ColorMask,
    pending_voters: std::collections::VecDeque<SeatId>,
    voters_initialized: bool,
    pending_option_players: std::collections::VecDeque<SeatId>,
    option_players_initialized: bool,
    last_nonland_discarded: u16,
    clash_state: Option<ClashState>,
    life_bid_state: Option<LifeBidState>,
    pending_immediate_cast: Option<PendingImmediateCastState>,
    pending_immediate_cast_queue: std::collections::VecDeque<ObjectId>,
    pending_immediate_cast_count: usize,
    secret_choice_state: Option<SecretChoiceState>,
    discover_state: Option<DiscoverState>,
    manifest_dread_candidates: Vec<ObjectId>,
    /// Current loop participant bound by `Instruction::ForEachPlayerQuery` / `OfferAnyPlayer`.
    loop_player: Option<SeatId>,
    /// Total damage prevented during this resolution (CR 615.6, e.g. "for each 1 damage prevented this way").
    damage_prevented_this_resolution: RulesInteger,
    /// Total damage actually dealt during this resolution (after prevention/replacement, e.g. "equal to the damage dealt this way").
    damage_dealt_this_resolution: RulesInteger,
    /// Whether any damage was dealt during this resolution (e.g. "if damage is dealt this way").
    dealt_damage_this_resolution: bool,
    players_dealt_damage_this_resolution: Vec<SeatId>,
    /// Total excess damage dealt during this resolution (e.g. "equal to the excess damage dealt this way").
    excess_damage_dealt_this_resolution: RulesInteger,
    /// Per-recipient excess damage dealt during this resolution (CR 120.4a).
    excess_damage_by_recipient: BTreeMap<ObjectId, RulesInteger>,
    /// Spells cast during this resolution (CR 608.2g), in cast order.
    cast_stack_entries_this_resolution: Vec<StackEntryId>,
    copied_stack_entries_this_resolution: Vec<StackEntryId>,
    pub(crate) pending_counter_kinds: Option<Vec<CounterKind>>,
    /// Exact post-replacement counter placements `(object, kind, amount)` from the last counter-add op.
    pub(crate) last_counters_placed: Vec<(ObjectId, CounterKind, RulesInteger)>,
    /// Active tied contenders for `RandomEventOp::BreakDieRollTies` across random-resolution suspensions.
    pub(crate) tiebreak_contenders: Vec<SeatId>,
    /// Collected `(seat, kept_roll)` results for the current tie-break round.
    pub(crate) tiebreak_round_results: Vec<(SeatId, u16)>,
}
impl Default for ResolutionResults {
    fn default() -> Self {
        Self {
            target_lki: BTreeMap::new(),
            sampled_graveyard_cards: None,
            revealed_top_types: BTreeSet::new(),
            revealed_top_card: None,
            last_amassed_army: None,
            countered_spell_controller: None,
            countered_spell_spliced_cards: Vec::new(),
            counter_target_types: BTreeSet::new(),
            counter_target_entry: None,
            counter_target_card: None,
            counter_target_mana_value: None,
            shuffled_source_owner: None,
            destroyed_target_controller: None,
            destroyed_cards_to_graveyard: Vec::new(),
            destruction_target_toughness: None,
            destruction_target_controller: None,
            power_damage_cohort: None,
            destruction_target_subtypes: BTreeSet::new(),
            last_sacrifice: false,
            last_action_succeeded: false,
            last_action_count: None,
            last_action_lki: Vec::new(),
            last_action_snapshots: Vec::new(),
            last_destroyed_lki: Vec::new(),
            parent_trigger_objects: Vec::new(),
            paid_energy: None,
            discarded_types: BTreeSet::new(),
            moved_library_types: BTreeSet::new(),
            milled_mana_values: Vec::new(),
            selected_graveyard_exile_creatures: 0,
            last_sacrificed_creature: None,
            last_sacrificed_mv: None,
            returned_target_permanent: None,
            last_die_roll: None,
            last_die_rolls: Vec::new(),
            last_die_roll_history: Vec::new(),
            last_moved_counter: None,
            die_roll_ready: false,
            die_roll_ignore_chosen: 0,
            die_roll_reroll_index: None,
            die_roll_sum_extra: 0,
            die_roll_mod_done: Vec::new(),
            die_roll_reroll_done: Vec::new(),
            last_coin_flips_won: None,
            last_coin_flips_lost: None,
            last_coin_flip_won: None,
            last_coin_flip_by_player: BTreeMap::new(),
            discarded_types_by_player: BTreeMap::new(),
            revealed_by_player: BTreeMap::new(),
            coin_flip_ready: false,
            random_player_ready: false,
            random_option_ready: false,
            random_counter_kind: None,
            random_counter_ready: false,
            random_conjure_indices: Vec::new(),
            random_conjure_ready: false,
            chosen_card_type: None,
            chosen_basic_land_type: None,
            chosen_card_name: None,
            last_moved_controllers: Vec::new(),
            last_moved_objects: Vec::new(),
            last_fought_objects: Vec::new(),
            moved_from_id: BTreeMap::new(),
            as_enters_target: None,
            chosen_number: None,
            chosen_option_index: None,
            vote_counts: Vec::new(),
            vote_cast_order: Vec::new(),
            winning_vote_option: None,
            vote_object_candidates: Vec::new(),
            vote_player_candidates: Vec::new(),
            vote_color_candidates: Vec::new(),
            winning_vote_colors: crate::program::ColorMask::EMPTY,
            pending_voters: std::collections::VecDeque::new(),
            voters_initialized: false,
            pending_option_players: std::collections::VecDeque::new(),
            option_players_initialized: false,
            last_nonland_discarded: 0,
            clash_state: None,
            life_bid_state: None,
            pending_immediate_cast: None,
            pending_immediate_cast_queue: std::collections::VecDeque::new(),
            pending_immediate_cast_count: 0,
            secret_choice_state: None,
            discover_state: None,
            manifest_dread_candidates: Vec::new(),
            loop_player: None,
            damage_prevented_this_resolution: 0.into(),
            damage_dealt_this_resolution: 0.into(),
            dealt_damage_this_resolution: false,
            players_dealt_damage_this_resolution: Vec::new(),
            excess_damage_dealt_this_resolution: 0.into(),
            excess_damage_by_recipient: BTreeMap::new(),
            cast_stack_entries_this_resolution: Vec::new(),
            copied_stack_entries_this_resolution: Vec::new(),
            pending_counter_kinds: None,
            last_counters_placed: Vec::new(),
            tiebreak_contenders: Vec::new(),
            tiebreak_round_results: Vec::new(),
        }
    }
}
impl ResolutionResults {
    fn reset_die_roll_state(&mut self) {
        self.die_roll_ready = false;
        self.die_roll_ignore_chosen = 0;
        self.die_roll_reroll_index = None;
        self.die_roll_sum_extra = 0;
        self.die_roll_mod_done.clear();
        self.die_roll_reroll_done.clear();
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingZoneOpReplacement {
    pub(crate) batch: zone_replacement::ZoneReplacementBatch,
    pub(crate) to_move: Vec<(ObjectId, ObjectDestination)>,
    pub(crate) awaiting_confirm_optional: Option<zone_replacement::ZoneReplacementFrame>,
}

/// Points into the owned payload. Tokens never own another mutable program counter.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolutionCursor {
    pub(crate) env: crate::toolbox::ExecEnv,
    pub(crate) pending_prompt_frame: Option<crate::toolbox::PromptChoiceFrame>,
    pub(crate) pending_prompt_reply: Option<crate::toolbox::PromptChoiceReply>,
    pub(crate) pending_zone_op_selected: Option<(Vec<ObjectId>, Vec<ObjectId>)>,
    pub(crate) pending_zone_op_batch: Option<Box<PendingZoneOpReplacement>>,
    chosen_opponent: Option<SeatId>,
    chosen_damage_recipient: Option<TargetRef>,
    chosen_damage_source: Option<crate::damage::DamageSourceId>,
    damage_offer_opponents: Option<std::collections::VecDeque<SeatId>>,
    vowed_creatures: BTreeSet<ObjectId>,
    meld_pair: Option<[(ObjectId, Option<CardId>); 2]>,
    manifest_remaining: Option<RulesInteger>,
    random_selection: Option<ObjectId>,
    results: ResolutionResults,
    revealed_piles: Option<Box<revealed_piles::RevealedPiles>>,
    chosen_effect_color: Option<ManaType>,
    chosen_option_index: Option<u8>,
    pub(crate) pending_sticker_kind: Option<crate::toolbox::StickerKind>,
    chosen_distinct_colors: Vec<ManaType>,
    chosen_mana_split: Option<RulesInteger>,
    tempting_token_offer: Option<token_offers::TemptingTokenOffer>,
    destroyed_permanents: Option<usize>,
    chosen_loyalty_removals: Option<Vec<ObjectId>>,
    discarded_nonland_mana_value: Option<RulesInteger>,
    last_created_tokens: Vec<ObjectId>,
    chosen_token_equipment: Option<ObjectId>,
    found_spells: Vec<ObjectId>,
    largest_discard: Option<usize>,
    impulse: ImpulseState,
    exiled_target: Option<DepartedTarget>,
    remembered_permanent: Option<(SeatId, RulesInteger)>,
    entry: StackEntryId,
    instruction: usize,
    values: ResolutionValues,
    chosen_creature_types: BTreeSet<CreatureTypeId>,
    current_loop_creature_type: Option<CreatureTypeId>,
    prompt_chosen_objects: BTreeSet<ObjectId>,
}

impl ResolutionCursor {
    pub(in crate::effects) fn for_loop_player(seat: SeatId) -> Self {
        let mut env = crate::toolbox::ExecEnv::new();
        env.bind(
            crate::toolbox::BindingId::LOOP_PLAYER,
            crate::toolbox::ExecValue::Players(vec![seat]),
        );
        let results = ResolutionResults {
            loop_player: Some(seat),
            ..Default::default()
        };
        Self {
            env,
            pending_prompt_frame: None,
            pending_prompt_reply: None,
            pending_zone_op_selected: None,
            pending_zone_op_batch: None,
            chosen_opponent: None,
            chosen_damage_recipient: None,
            chosen_damage_source: None,
            damage_offer_opponents: None,
            vowed_creatures: BTreeSet::new(),
            meld_pair: None,
            manifest_remaining: None,
            random_selection: None,
            results,
            revealed_piles: None,
            chosen_effect_color: None,
            chosen_option_index: None,
            pending_sticker_kind: None,
            chosen_distinct_colors: Vec::new(),
            chosen_mana_split: None,
            tempting_token_offer: None,
            destroyed_permanents: None,
            chosen_loyalty_removals: None,
            discarded_nonland_mana_value: None,
            last_created_tokens: Vec::new(),
            chosen_token_equipment: None,
            found_spells: Vec::new(),
            largest_discard: None,
            impulse: ImpulseState::default(),
            exiled_target: None,
            remembered_permanent: None,
            entry: StackEntryId::entry_replacement_creator(),
            instruction: 0,
            values: BTreeMap::new(),
            chosen_creature_types: BTreeSet::new(),
            current_loop_creature_type: None,
            prompt_chosen_objects: BTreeSet::new(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct ActivationCostWork {
    batch: ZoneReplacementBatch,
    activation: AbilityActivationRecord,
    movement_before: GameObject,
    receipt: ManaPaymentRecord,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct BattlefieldEntryWork {
    cursor: ResolutionCursor,
    object: ObjectId,
    controller: SeatId,
    reason: crate::occurrence::ZoneReason,
    action: crate::program::ZoneActionKind,
    batch: ZoneReplacementBatch,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct LandPlayWork {
    actor: SeatId,
    land: ObjectId,
    turn: TurnScheduler,
    choice: Option<crate::land::EntryChoice>,
    pay_life_choice: Option<bool>,
    batch: ZoneReplacementBatch,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolutionExitWork {
    entry: crate::stack_window::StackEntry,
    completion: crate::occurrence::EntryCompletion,
    shuffle_transformed_card: Option<(SeatId, CardId)>,
    batch: ZoneReplacementBatch,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct PermanentEntryWork {
    entry: crate::stack_window::StackEntry,
    object: ObjectId,
    batch: ZoneReplacementBatch,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ImpulseState {
    revealed_library_card: Option<ObjectId>,
    contribution_seats: Option<std::collections::VecDeque<SeatId>>,
    contributions: Option<RulesInteger>,
    votes: Vec<(SeatId, ObjectId)>,
    sacrificed_types: Option<BTreeSet<CreatureTypeId>>,
    flickered: Vec<ObjectId>,
    milled: Vec<ObjectId>,
    exiled_milled_power: Option<RulesInteger>,

    exiled: Option<ObjectId>,
    started: bool,
    decided: bool,
    cast: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct TypedExileCohort {
    player: SeatId,
    cards: BTreeSet<ObjectId>,
    used: BTreeSet<CardType>,
}
/// Last known battlefield values captured before this resolution exiled its target.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DepartedTarget {
    controller: SeatId,
    power: Option<RulesInteger>,
}
type ResolutionValues = BTreeMap<CreatureTypeSlot, CreatureTypeId>;

/// Damage temporarily owns the complete paused process, including its local values.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DamageWork {
    batch: ActiveDamageBatch,
    parent: DamageParent,
    original_origin: DamageOrigin,
    reflection: Option<Box<crate::damage::DamageReflection>>,
    followup_tails: Vec<VecDeque<damage_flow::DamageFollowup>>,
    followups: VecDeque<damage_flow::DamageFollowup>,
    results_committed: bool,
    followup_zone: Option<Box<damage_flow::DamageZoneFollowup>>,
    pending_optional_redirect: Option<damage_flow::PendingOptionalRedirect>,
    pending_proliferate: Option<ProliferateChoice>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
enum DamageParent {
    Resolution(ResolutionCursor),
    Combat,
    Mana(ManaParent),
}

/// Borrowed evidence of the sole live resolution cursor; this cannot mutate or resume it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolutionState<'a> {
    entry: StackEntryId,
    instruction: usize,
    locals: &'a ResolutionValues,
}
impl<'a> ResolutionState<'a> {
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    pub fn locals(&self) -> &'a BTreeMap<CreatureTypeSlot, CreatureTypeId> {
        self.locals
    }
}
impl<'a> From<&'a ResolutionCursor> for ResolutionState<'a> {
    fn from(cursor: &'a ResolutionCursor) -> Self {
        Self {
            entry: cursor.entry,
            instruction: cursor.instruction,
            locals: &cursor.values,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageParentView<'a> {
    Resolution(ResolutionState<'a>),
    Combat,
    ManaAbility,
}

/// Executor-issued choice domain; resolution values remain owned by the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatureTypeChoice {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    slot: CreatureTypeSlot,
    chooser: SeatId,
    vocabulary: CreatureVocabularyId,
    excluding: BTreeSet<CreatureTypeId>,
    previously_named: Vec<CreatureTypeId>,
}
impl CreatureTypeChoice {
    /// Previously announced choices in the current multiplayer procedure.
    pub fn previously_named(&self) -> &[CreatureTypeId] {
        &self.previously_named
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    pub fn slot(&self) -> CreatureTypeSlot {
        self.slot
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn vocabulary(&self) -> CreatureVocabularyId {
        self.vocabulary
    }
    pub fn excluding(&self) -> &BTreeSet<CreatureTypeId> {
        &self.excluding
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatureView {
    pub object: ObjectId,
    pub power: RulesInteger,
    pub toughness: RulesInteger,
    pub damage: RulesInteger,
}

impl EffectWindow {
    pub(crate) fn has_pending_cost_or_linked(&self) -> bool {
        self.linked_return_work.is_some() || self.cast_cost_replacement.is_some()
    }
    pub(crate) fn has_deferred_payment(&self) -> bool {
        self.deferred_selected_activation.is_some()
            || self.deferred_activation.is_some()
            || self.deferred_cast.is_some()
            || self.deferred_mana_cast.is_some()
            || matches!(
                self.pending_work,
                Some(PendingWork::ActivationCost(_) | PendingWork::SelectedActivationCost(_))
            )
    }
    /// Cards selected by the searching player whose battlefield entries are
    /// waiting for replacement decisions. This privileged view is private to the
    /// returned chooser and does not authorize disclosure of other library cards.
    pub fn pending_search_entry_subjects(&self) -> Option<(SeatId, Vec<ObjectId>)> {
        if let Some(work) = &self.linked_return_work
            && let LinkedReturnOrigin::Hand { player, .. } = work.origin
        {
            return Some((player, work.objects.clone()));
        }
        if let Some(work) = self
            .resolution_cursor()
            .and_then(|cursor| cursor.revealed_piles.as_ref())
        {
            return Some((self.window.resolving()?.controller(), work.cards.clone()));
        }
        let Some(PendingWork::SearchEntry(work)) = &self.pending_work else {
            return None;
        };
        Some((
            work.actor,
            work.moves
                .iter()
                .filter_map(|(id, destination)| {
                    (matches!(destination, ObjectDestination::Battlefield { .. })
                        || work.action == crate::program::ZoneActionKind::EffectSearchToGraveyard
                            && *destination == ObjectDestination::Graveyard)
                        .then_some(*id)
                })
                .collect(),
        ))
    }
    pub(crate) fn take_completed_land_play(&mut self) -> Option<LandPlayRecord> {
        self.completed_land_play.take()
    }
    pub(crate) fn take_completed_search_shuffle(&mut self) -> Option<(EntropyTape, ShuffleRecord)> {
        self.completed_search_shuffle.take()
    }
    pub(crate) fn set_cost_entropy(&mut self, entropy: Option<EntropyTape>) {
        self.cost_entropy = entropy;
    }
    pub(crate) fn take_cost_entropy(&mut self) -> Option<EntropyTape> {
        self.cost_entropy.take()
    }
    pub(crate) fn take_completed_deferred_receipts(
        &mut self,
    ) -> Option<(
        ManaPaymentRecord,
        Option<crate::activated::AbilityActivationRecord>,
    )> {
        self.completed_deferred_receipts.take()
    }
    /// The next mandatory choice for a linked return, before any further rules work.
    ///
    /// # Errors
    /// Returns an error if the retained batch can no longer be evaluated.
    pub fn pending_linked_return_decision(&self) -> Result<Option<EffectDecision>, EffectError> {
        self.linked_return_decision()
    }

    /// Configured multiplayer table variant for this game.
    #[must_use]
    pub const fn table_variant(&self) -> crate::variants::TableVariant {
        self.table_variant
    }

    /// Team assignments for team-based variants (2HG, Emperor, Archenemy).
    #[must_use]
    pub fn seat_teams(&self) -> &BTreeMap<SeatId, crate::variants::TeamId> {
        &self.seat_teams
    }

    /// Active Range of Influence limit, if any (CR 801).
    #[must_use]
    pub const fn range_of_influence(&self) -> Option<u8> {
        self.range_of_influence
    }

    /// Compute the full set of eliminated seats: previously departed seats plus `raw_losses`.
    pub(crate) fn all_eliminated_with(&self, raw_losses: &BTreeSet<SeatId>) -> BTreeSet<SeatId> {
        let active = self.window.participants();
        let mut eliminated: BTreeSet<SeatId> = self
            .window
            .original_participants()
            .iter()
            .copied()
            .filter(|seat| !active.contains(seat))
            .collect();
        eliminated.extend(raw_losses.iter().copied());
        eliminated
    }

    /// Whether the current SBA `raw_losses` trigger a terminal game-ending condition
    /// under the active [`crate::variants::TableVariant`].
    pub(crate) fn checked_losses_conclude_game(&self, raw_losses: &BTreeSet<SeatId>) -> bool {
        if raw_losses.is_empty() {
            return false;
        }
        let all_eliminated = self.all_eliminated_with(raw_losses);
        match self.table_variant {
            crate::variants::TableVariant::Emperor => self
                .emperor
                .as_ref()
                .is_some_and(|emp| emp.evaluate_outcome(&all_eliminated).is_some()),
            crate::variants::TableVariant::Kingdoms => self
                .kingdoms
                .as_ref()
                .is_some_and(|k| k.evaluate_outcome(&all_eliminated).is_some()),
            crate::variants::TableVariant::TwoHeadedGiant
            | crate::variants::TableVariant::ThreeHeadedGiant
                if !self.seat_teams.is_empty() =>
            {
                let expanded =
                    crate::variants::expand_team_losses(&self.seat_teams, &all_eliminated);
                let surviving_teams: BTreeSet<crate::variants::TeamId> = self
                    .window
                    .original_participants()
                    .iter()
                    .filter(|seat| !expanded.contains(seat))
                    .filter_map(|seat| self.seat_teams.get(seat).copied())
                    .collect();
                surviving_teams.len() <= 1
            }
            crate::variants::TableVariant::Archenemy if !self.seat_teams.is_empty() => {
                // CR 904.4b: losing one ally does not eliminate the remaining allies.
                let surviving_teams: BTreeSet<crate::variants::TeamId> = self
                    .window
                    .original_participants()
                    .iter()
                    .filter(|seat| !all_eliminated.contains(seat))
                    .filter_map(|seat| self.seat_teams.get(seat).copied())
                    .collect();
                surviving_teams.len() <= 1
            }
            crate::variants::TableVariant::StandardFfa
            | crate::variants::TableVariant::TwoHeadedGiant
            | crate::variants::TableVariant::ThreeHeadedGiant
            | crate::variants::TableVariant::Archenemy => {
                self.window
                    .original_participants()
                    .iter()
                    .filter(|seat| !all_eliminated.contains(seat))
                    .count()
                    <= 1
            }
        }
    }

    /// Check whether `target_seat` is within `source_seat`'s Range of Influence (CR 801).
    #[must_use]
    pub fn seats_within_range_of_influence(
        &self,
        source_seat: SeatId,
        target_seat: SeatId,
    ) -> bool {
        crate::variants::seats_within_range_of_influence(
            self.window.participants(),
            self.range_of_influence,
            source_seat,
            target_seat,
        )
    }

    /// Check whether a [`TargetRef`] (player, permanent/object, or stack entry) is within
    /// `actor`'s Range of Influence (CR 801.7–801.10).
    pub(crate) fn target_within_range_of_influence(
        &self,
        actor: SeatId,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if self.range_of_influence.is_none() {
            return true;
        }
        let target_seat = match target {
            TargetRef::Player(seat) => Some(seat),
            TargetRef::Object(object_id) => evaluated
                .get(object_id)
                .and_then(|view| view.controller)
                .or_else(|| {
                    self.window
                        .cards()
                        .get(object_id)
                        .map(|obj| obj.controller().unwrap_or_else(|| obj.owner()))
                }),
            TargetRef::Stack(entry_id) => self
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == entry_id)
                .map(|entry| entry.controller()),
        };
        target_seat.is_some_and(|seat| self.seats_within_range_of_influence(actor, seat))
    }

    /// Planechase state, if enabled for this game (CR 901).
    #[must_use]
    pub fn planechase(&self) -> Option<&crate::variants::PlanechaseState> {
        self.planechase.as_ref()
    }

    /// Mutable Planechase state, if enabled for this game (CR 901).
    pub fn planechase_mut(&mut self) -> Option<&mut crate::variants::PlanechaseState> {
        self.planechase.as_mut()
    }

    /// Current CRANK! counter sprocket (`0` = not yet placed, `1..=3` = active sprocket) for `seat` (CR 701.39).
    #[must_use]
    pub fn crank_counter(&self, seat: SeatId) -> u8 {
        self.crank_counters.get(&seat).copied().unwrap_or(0)
    }

    /// Sprocket number (`1..=3`) assigned to a Contraption on the battlefield, if any (CR 701.39).
    #[must_use]
    pub fn contraption_sprocket(&self, object: ObjectId) -> Option<u8> {
        self.contraption_sprockets.get(&object).copied()
    }

    /// Record Turn 1 as started for `active` when a game begins mid-turn (skipping `record_turn_start`).
    pub(crate) fn seed_initial_turn_started(&mut self, active: SeatId) {
        self.characteristics
            .turns_started_by_seat
            .entry(active)
            .or_insert(1);
    }

    /// Expire all continuous effects, temporary rules, delayed event triggers, and timed combat/step
    /// restrictions whose duration is `UntilAPlayerPlaneswalks` (CR 901.14 / CR 611.2b), and phase
    /// back in any permanents phased out until a player planeswalks (respecting phase-in locks and
    /// restrictions). Returns the list of objects that phased back in.
    pub(crate) fn expire_on_planeswalk(&mut self) -> Vec<ObjectId> {
        let is_until_planeswalk = |d: &crate::characteristics::ResolvedDuration| {
            matches!(
                d,
                crate::characteristics::ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilAPlayerPlaneswalks
                )
            )
        };
        self.characteristics.expire_on_planeswalk();
        self.temporary_rules
            .retain(|rule| !is_until_planeswalk(&rule.duration));
        self.triggers.expire_delayed_event_triggers_on_planeswalk();
        self.timed_skip_steps
            .retain(|rule| !is_until_planeswalk(&rule.duration));
        self.timed_goads
            .retain(|tg| !is_until_planeswalk(&tg.duration));
        self.forced_attack_targets
            .retain(|rule| !is_until_planeswalk(&rule.duration));

        if self.phased_out_until_planeswalk.is_empty() {
            return Vec::new();
        }
        let evaluated = self.evaluated_characteristics().ok();
        let cant_phase_in_global = evaluated.as_ref().is_some_and(|ev| {
            ev.objects.values().any(|o| {
                o.zone == ObjectZone::Battlefield && o.active_battlefield_rules().any(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::UntapRule {
                            rule: crate::characteristics::StaticUntapRule::PermanentsCannotPhaseIn,
                            ..
                        }
                    )
                })
            }) || self.temporary_rules.iter().any(|temp| {
                self.active_temporary_static(temp, ev).is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::UntapRule {
                            rule: crate::characteristics::StaticUntapRule::PermanentsCannotPhaseIn,
                            ..
                        }
                    )
                })
            })
        });
        if cant_phase_in_global {
            return Vec::new();
        }
        let mut locked: BTreeSet<ObjectId> = self
            .phased_out_until_source_leaves
            .values()
            .flat_map(|entries| entries.iter().map(|(id, _)| *id))
            .chain(
                self.phased_out_until_attraction_roll
                    .iter()
                    .map(|(id, _, _)| *id),
            )
            .collect();
        let mut blocked_players: BTreeSet<SeatId> = BTreeSet::new();
        for r in &self.temporary_rules {
            if !r.consumed
                && matches!(
                    r.rule,
                    crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind: crate::program::TempPlayerRestrictionKind::CantPhaseIn,
                        ..
                    }
                )
            {
                blocked_players.extend(r.resolved_players.iter().copied());
                locked.extend(r.resolved_objects.iter().copied());
            }
        }
        let eligible: Vec<ObjectId> = self
            .phased_out_until_planeswalk
            .iter()
            .copied()
            .filter(|id| {
                if locked.contains(id) {
                    return false;
                }
                if !blocked_players.is_empty()
                    && let Some(ctrl) = self.window.cards().get(*id).and_then(|o| o.controller())
                    && blocked_players.contains(&ctrl)
                {
                    return false;
                }
                true
            })
            .collect();
        if eligible.is_empty() {
            return Vec::new();
        }
        let Ok(returned) = self.window.phase_in(&eligible) else {
            return Vec::new();
        };
        for id in &returned {
            self.phased_out_until_planeswalk.remove(id);
        }
        if !returned.is_empty() {
            for set in self.characteristics.phased_out_by_source.values_mut() {
                for id in &returned {
                    set.remove(id);
                }
            }
            self.characteristics
                .phased_out_by_source
                .retain(|_, set| !set.is_empty());
        }
        returned
    }

    /// Archenemy state, if enabled for this game (CR 904).
    #[must_use]
    pub fn archenemy(&self) -> Option<&crate::variants::ArchenemyState> {
        self.archenemy.as_ref()
    }

    /// Mutable Archenemy state, if enabled for this game (CR 904).
    pub fn archenemy_mut(&mut self) -> Option<&mut crate::variants::ArchenemyState> {
        self.archenemy.as_mut()
    }

    /// Returns whether schemes are currently allowed to be set in motion (CR 904.8).
    pub(crate) fn can_set_scheme_in_motion(&self) -> Result<bool, EffectError> {
        if self.schemes_cant_be_set_in_motion_this_turn {
            return Ok(false);
        }
        let evaluated = self.evaluated_characteristics()?;
        let blocked_by_perm = evaluated.objects.values().any(|permanent| {
            permanent.zone == ObjectZone::Battlefield
                && Self::permanent_has_restriction(permanent, |rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticRestriction::SchemesCantBeSetInMotion
                    )
                })
        });
        let blocked_by_temp = self.temporary_rules.iter().any(|active| {
            !active.consumed
                && self
                    .active_temporary_static(active, &evaluated)
                    .is_some_and(|effect| {
                        matches!(
                            effect,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::SchemesCantBeSetInMotion,
                                ..
                            }
                        )
                    })
        });
        Ok(!(blocked_by_perm || blocked_by_temp))
    }

    /// Pops and returns the next one-shot scheme-set-in-motion count override for `seat`,
    /// defaulting to 1 when no replacement is queued (CR 614.1a / Plots That Span Centuries).
    pub(crate) fn consume_next_set_scheme_in_motion_count(&mut self, seat: SeatId) -> u8 {
        if let Some(queue) = self.next_set_scheme_in_motion_count.get_mut(&seat)
            && let Some(count) = queue.pop_front()
        {
            if queue.is_empty() {
                self.next_set_scheme_in_motion_count.remove(&seat);
            }
            return count;
        }
        1
    }

    /// Emperor (3v3) state, if enabled for this game (CR 809).
    #[must_use]
    pub fn emperor(&self) -> Option<&crate::variants::EmperorState> {
        self.emperor.as_ref()
    }

    /// Kingdoms (5–6p) state, if enabled for this game.
    #[must_use]
    pub fn kingdoms(&self) -> Option<&crate::variants::KingdomsState> {
        self.kingdoms.as_ref()
    }

    /// Mutable Kingdoms (5–6p) state, if enabled for this game.
    pub fn kingdoms_mut(&mut self) -> Option<&mut crate::variants::KingdomsState> {
        self.kingdoms.as_mut()
    }

    /// Shared-team turn & priority state for Two-Headed Giant, if enabled (CR 810).
    #[must_use]
    pub fn shared_team_turn(&self) -> Option<&crate::variants::SharedTeamTurnState> {
        self.shared_team_turn.as_ref()
    }

    /// Mutable shared-team turn & priority state for Two-Headed Giant, if enabled (CR 810).
    pub fn shared_team_turn_mut(&mut self) -> Option<&mut crate::variants::SharedTeamTurnState> {
        self.shared_team_turn.as_mut()
    }
    pub fn new(seed: GameSeed) -> Result<Self, EffectError> {
        let GameSeed {
            seats: order,
            active,
            combat_rules,
            cards,
            initial_battlefield_order,
            initial_world_cohorts,
            mana,
            life,
            creature_vocabulary,
            name_rules,
            table_variant,
            mut seat_teams,
            range_of_influence,
            planechase,
            archenemy,
            mut emperor,
            kingdoms,
        } = seed;
        let range_of_influence =
            range_of_influence.or_else(|| table_variant.default_range_of_influence());
        if table_variant == crate::variants::TableVariant::Emperor && emperor.is_none() {
            emperor = Some(
                crate::variants::EmperorState::new(&order)
                    .map_err(|_| EffectError::InvalidSetup)?,
            );
        }
        if let Some(emp) = &emperor
            && seat_teams.is_empty()
        {
            seat_teams = emp.seat_teams();
        }
        if let Some(ae) = &archenemy
            && seat_teams.is_empty()
        {
            seat_teams.insert(ae.archenemy(), crate::variants::TeamId(0));
            for &ally in ae.allies() {
                seat_teams.insert(ally, crate::variants::TeamId(1));
            }
        }
        if !table_variant.is_team_based() && !seat_teams.is_empty() {
            return Err(EffectError::InvalidSetup);
        }
        if !seat_teams.is_empty() {
            let distinct_teams: BTreeSet<crate::variants::TeamId> =
                seat_teams.values().copied().collect();
            if seat_teams.len() != order.len()
                || !order.iter().all(|seat| seat_teams.contains_key(seat))
                || distinct_teams.len() < 2
            {
                return Err(EffectError::InvalidSetup);
            }
        } else if table_variant.uses_shared_team_turns() {
            return Err(EffectError::InvalidSetup);
        }
        let shared_team_turn = if table_variant.uses_shared_team_turns() && !seat_teams.is_empty() {
            let active_team = *seat_teams.get(&active).ok_or(EffectError::InvalidSetup)?;
            Some(
                crate::variants::SharedTeamTurnState::new(&order, seat_teams.clone(), active_team)
                    .map_err(|_| EffectError::InvalidSetup)?,
            )
        } else {
            None
        };
        let mut objects = GameObjects::new(0);
        let mut programs = BTreeMap::new();
        let mut commander_chosen_colors = BTreeMap::new();
        for mut seed in cards {
            seed.program
                .validate(&creature_vocabulary)
                .map_err(|_| EffectError::InvalidSetup)?;
            if matches!(&seed.program.kind, ProgramKind::Spell(_))
                && matches!(seed.destination, ObjectDestination::Battlefield { .. })
                || seed.program.has_type(CardType::Land)
                    && matches!(seed.destination, ObjectDestination::Stack { .. })
                || (seed.program.has_type(CardType::Artifact)
                    || seed.program.has_type(CardType::Enchantment))
                    && matches!(seed.destination, ObjectDestination::Stack { .. })
            {
                return Err(EffectError::InvalidSetup);
            }
            if let Some(chosen) = seed
                .program
                .commander_color_choice_mut()
                .and_then(Option::take)
            {
                if seed.destination != ObjectDestination::Command {
                    return Err(EffectError::InvalidSetup);
                }
                commander_chosen_colors.insert(seed.card, chosen);
            }
            if seed.program.nightbound_back.is_some() {
                objects.daybound_cards.insert(seed.card);
            }
            if programs.insert(seed.card, seed.program).is_some() {
                return Err(EffectError::InvalidSetup);
            }
            objects = objects
                .seed_card(objects.revision(), seed.card, seed.owner, seed.destination)
                .map_err(StackWindowError::from)?
                .next;
        }
        let mut pools = BTreeMap::new();
        for pool in mana {
            if !order.contains(&pool.player)
                || pool.amount < 0.into()
                || pools
                    .insert((pool.player, pool.mana_type), pool.amount)
                    .is_some()
            {
                return Err(EffectError::InvalidSetup);
            }
        }
        let mut characteristics = CharacteristicState::default();
        if programs
            .values()
            .any(entry_counters::needs_creature_damage_pairs)
        {
            characteristics.creature_damage_pairs = Some(BTreeSet::new());
        }
        if programs.values().any(entry_counters::needs_damage_dealt_by) {
            characteristics.track_damage_dealt_by = true;
        }
        characteristics.commander_chosen_colors = commander_chosen_colors;
        for program in programs.values() {
            if program.has_type(CardType::Creature)
                && !program
                    .supertypes
                    .contains(&crate::program::Supertype::Legendary)
            {
                characteristics
                    .nonlegendary_creature_card_names
                    .add(&program.names);
            }
        }
        characteristics.seat_teams = seat_teams.clone();
        if programs.values().any(upkeep::needs_echo_history) {
            characteristics.upkeep_cuts = Some(BTreeMap::new());
        }
        characteristics.starting_player_seat = Some(active);
        for &seat in &order {
            let lib_size = objects
                .iter()
                .filter(|o| o.zone() == ObjectZone::Library(seat))
                .count();
            characteristics
                .starting_library_sizes
                .insert(seat, lib_size);
        }
        characteristics.register_initial_battlefield(&objects, &initial_battlefield_order)?;
        let shared_life_teams = (table_variant.uses_shared_team_turns() && !seat_teams.is_empty())
            .then(|| seat_teams.clone());
        let life = crate::life::LifeState::new_with_shared_teams(&order, life, shared_life_teams)
            .ok_or(EffectError::InvalidSetup)?;
        let evaluated = evaluate(CharacteristicWorld {
            active_player: active,
            active_planes: &[],
            step: None,
            participants: &order,
            life: Some(&life),
            entry_creature_types: &BTreeMap::new(),
            mana: &BTreeMap::new(),
            combat: None,
            cards: &objects,
            programs: &programs,
            state: &characteristics,
            vocabulary: &creature_vocabulary,
            name_rules: &name_rules,
        })?;
        let desired = desired_controllers(&objects, &evaluated)?;
        characteristics.initialize_world_tenures(&objects, &evaluated, &initial_world_cohorts)?;
        if desired
            .values()
            .any(|controller| !order.contains(controller))
        {
            return Err(EffectError::InvalidSetup);
        }
        if !desired.is_empty() {
            objects = objects
                .apply_effective_controllers(objects.revision(), &desired)
                .map_err(StackWindowError::from)?
                .0;
        }
        // Establish the trusted starting world before creating the one initial
        // window. No game transition, stack revision or event is invented here.
        let window = StackWindow::new(order, active, objects)?;
        let mut result = Self {
            turn_start_incarnation: window.cards().next_incarnation(),
            table_variant,
            seat_teams,
            range_of_influence,
            planechase,
            archenemy,
            emperor,
            kingdoms,
            shared_team_turn,
            revision: 0,
            ending_turn: false,
            ending_combat_phase: false,
            current_step: None,
            current_turn_number:1,
            counter_order: counter_order::CounterOrderCursor::default(),
            window,
            commanders: BTreeMap::new(),
            commander_color_identities: None,
            goaded: BTreeMap::new(),
            permanent_goaded: BTreeMap::new(),
            timed_goads: Vec::new(),
            forced_attack_targets: Vec::new(),
            timed_skip_steps: Vec::new(),
            phased_out_until_source_leaves: BTreeMap::new(),
            phased_out_until_attraction_roll: Vec::new(),
            phased_out_until_planeswalk: BTreeSet::new(),
            entry_color_choices: BTreeMap::new(),
            entry_creature_type_choices: BTreeMap::new(),
            entry_choices: BTreeMap::new(),
            pending_attached_choices: VecDeque::new(),
            pending_scheme_choices: VecDeque::new(),
            entry_pay_life_choices: BTreeMap::new(),
            prospective_entry_controllers: BTreeMap::new(),
            resolution_entry_choices: BTreeMap::new(),
            prospective_devour_counters: BTreeMap::new(),
            prospective_amplify_counters: BTreeMap::new(),
            prospective_as_enters_counters: BTreeMap::new(),
            prospective_entry_copies: BTreeMap::new(),
            copy_entry_counters: BTreeMap::new(),
            copy_entry_typed_counters: BTreeMap::new(),
            pending_next_spell_entry_counters: BTreeMap::new(),
            pending_copy_riders: BTreeMap::new(),
            resolution_aura_choices: BTreeMap::new(),
            settled_entry_destinations: BTreeMap::new(),
            pending_entry_reveals: Vec::new(),
            independent_exile_links: BTreeMap::new(),
            linked_search_results:BTreeMap::new(),
            monarch_linked_exiles: Vec::new(),
            linked_return_work: None,
            deferred_selected_activation: None,
            deferred_activation: None,
            deferred_cast: None,
            cast_cost_replacement: None,
            settled_cast_cost_madness:BTreeSet::new(),
            settled_cast_cost_destinations: BTreeMap::new(),
            settled_cast_cost_order: Vec::new(),
            deferred_mana_cast: None,
            completed_deferred_receipts: None,
            completed_search_shuffle: None,
            cost_entropy: None,
            completed_land_play: None,
            damage_to_players_this_turn: programs
                .values()
                .any(entry_counters::needs_damage_history)
                .then(BTreeMap::new),
            track_combat_prices: programs.values().any(|program| matches!(program.conditional_cost, Some(crate::program::ConditionalCastCost::Freerunning { .. } | crate::program::ConditionalCastCost::Prowl(_)))),
            recent_graveyard_cards: programs
                .values()
                .any(|p| {
                    entry_counters::definition_or_token_matches(p, |definition| {
                        definition.triggered.iter().any(|trigger| {
                            matches!(
                                trigger.body.target,
                                BodyTarget::Object {
                                    zone: TargetZone::RecentlyDiscardedOrFromLibrary,
                                    ..
                                }
                            )
                        })
                    })
                })
                .then(BTreeSet::new),
            track_discard_prices: programs.values().any(|program| matches!(program.conditional_cost, Some(crate::program::ConditionalCastCost::Mayhem(_) | crate::program::ConditionalCastCost::MayhemHybrid(_)))),
            spells_cast_by_player: BTreeMap::new(),
            previous_turn_casts: None,
            previous_active_spells: None,
            transform_orders:BTreeMap::new(),
            untap_preface_done: false,
            untap_keep_tapped: None,
            activated_this_turn: BTreeMap::new(),
            combat_damaged_players_by_source:BTreeMap::new(),
            skip_next_controller_untap: BTreeSet::new(),
            tabletop_honor_actions_paid: Vec::new(),
            pending_next_game_triggers: Vec::new(),
            untap_locks: BTreeSet::new(),
            granted_flashback: BTreeSet::new(),
            granted_flashback_costs: BTreeMap::new(),
            must_block_this_turn: BTreeMap::new(),
            must_be_blocked_this_turn: BTreeMap::new(),
            creatures_required_to_attack: BTreeMap::new(),
            turn_attacking_chooser: None,
            turn_blocking_chooser: None,
            turn_camouflage_blockers: false,
            playing_for_ante: false,
            match_winner_on_game_win: false,
            last_subgame_winners: BTreeSet::new(),
            turn_vote_chooser: None,
            flash_through_cleanup: BTreeSet::new(),
            ignored_statics_this_turn: BTreeSet::new(),
            ability_resolutions_this_turn: BTreeMap::new(),
            chosen_modal_modes_turn: BTreeMap::new(),
            chosen_modal_modes_ever: BTreeMap::new(),
            chosen_activated_modal_modes_turn: BTreeMap::new(),
            chosen_activated_modal_modes_ever: BTreeMap::new(),
            temporary_rules: Vec::new(),
            next_temp_rule_id: 1,
            uncounterable_stack_entries: BTreeSet::new(),
            uncounterable_by_colors: BTreeMap::new(),
            pending_reflexive_context: BTreeMap::new(),
            source_cast_uses: BTreeSet::new(),
            source_cast_type_uses: BTreeMap::new(),
            source_cast_pending: BTreeMap::new(),
            cast_history: programs
                .values()
                .any(entry_counters::needs_cast_history)
                .then(CastTurnHistory::default),
            spell_cast_positions: programs.values().any(|program| entry_counters::definition_or_token_matches(program, |p| {
                matches!(&p.kind, ProgramKind::Spell(spell) if matches!(spell.body.target,
                    BodyTarget::Spell { filter, .. } if filter.ordinal_this_turn.is_some()))
            })).then(SpellCastPositions::default),
            spell_ordinals:programs.values().any(|p|entry_counters::definition_or_token_matches(p,|p|
                p.triggered.iter().any(|trigger|trigger.condition.event.any_leaf(&mut |ev| matches!(ev,crate::program::TriggerEvent::SpellCast {filter,..} if filter.ordinal_this_turn.is_some())))
            )).then(BTreeMap::new),
            departed_attack_defenders:programs.values().any(|program| entry_counters::definition_or_token_matches(program,|definition|
                definition.triggered.iter().any(|trigger|trigger.body.instructions.iter().any(|op| matches!(op, Instruction::MutateObject(spec) if matches!(spec.op, crate::toolbox::ObjectMutation::Myriad))) || trigger.condition.event.any_leaf(&mut |ev| matches!(ev,crate::program::TriggerEvent::Attacks { mode: crate::program::AttackTriggerMode::OpponentsAtController { minimum: 2 } | crate::program::AttackTriggerMode::FirstThisTurn { highest_life: true }, .. })))
            )).then(BTreeMap::new),
            track_artifact_tapped_for_mana:programs.values().any(|program|entry_counters::definition_or_token_matches(program,|definition|
                definition.triggered.iter().any(|trigger|trigger.condition.event.any_leaf(&mut |ev| matches!(ev,crate::program::TriggerEvent::PlayerAction { action: crate::program::PlayerTriggerAction::ArtifactTappedForMana | crate::program::PlayerTriggerAction::PermanentTappedForMana(_), .. } | crate::program::TriggerEvent::ScopedPlayerAction { action: crate::program::PlayerTriggerAction::ArtifactTappedForMana | crate::program::PlayerTriggerAction::PermanentTappedForMana(_), .. }))))),
            departed_saga_sources: programs.values().any(|program| entry_counters::definition_or_token_matches(program, |definition| {
                definition.triggered.iter().any(|trigger| trigger.condition.event.any_leaf(&mut |ev| matches!(ev, crate::program::TriggerEvent::PlayerAction { action: crate::program::PlayerTriggerAction::SagaFinalChapterResolved, .. } | crate::program::TriggerEvent::ScopedPlayerAction { action: crate::program::PlayerTriggerAction::SagaFinalChapterResolved, .. })))
            })).then(BTreeMap::new),
            programs: Arc::new(programs),
            conjure_catalog: Arc::new(BTreeMap::new()),
            preferred_library_draw: BTreeMap::new(),
            tabletop_honor_daytime: None,
            creature_vocabulary,
            name_rules,
            payloads: BTreeMap::new(),
            triggers: Box::new(crate::occurrence::TriggerState::default()),
            pending_work: None,
            pending_post_resolution_shuffles: std::collections::VecDeque::new(),
            cards_drawn_this_turn: BTreeMap::new(),
            extra_draws_this_turn: BTreeMap::new(),
            encore_attack_targets:BTreeMap::new(),
            departed_quest_counts:BTreeMap::new(),
            next_turn_attack_targets:BTreeMap::new(),
            attack_directions:vec![],
            required_planeswalker_attacks:vec![],
            creatures_died_this_turn:0.into(),
            token_creators_this_turn:BTreeSet::new(),
            damage: BTreeMap::new(),
            damage_half: BTreeMap::new(),
            damage_pi: BTreeMap::new(),
            half_prevention_shields: Vec::new(),
            pending_batch_half_remainders: Vec::new(),
            pending_batch_pi_excess: Vec::new(),
            pending_mana_color_half: false,
            damage_exile_until_cleanup: BTreeMap::new(),
            regeneration_shields: BTreeMap::new(),
            deathtouch_damage: BTreeSet::new(),
            growth_last_known: BTreeMap::new(),
            extra_turns: Vec::new(),
            schemes_cant_be_set_in_motion_this_turn: false,
            next_set_scheme_in_motion_count: BTreeMap::new(),
            additional_combats: 0,
            additional_combats_no_main: 0,
            additional_steps: std::collections::VecDeque::new(),
            additional_step_after_phase: false,
            additional_step_resume: None,
            pending_turn_controls: Vec::new(),
            active_turn_controller: None,
            resolution_player_controls: Vec::new(),
            planeswalk_count: 0,
            chaos_count: 0,
            planar_bottom_order: Vec::new(),
            resume_turn_order_at: None,
            skip_turns_remaining: BTreeMap::new(),
            skip_steps_remaining: BTreeMap::new(),
            skipped_turns: BTreeSet::new(),
            departed_damage_sources: BTreeMap::new(),
            departed_reflexive_sources: BTreeMap::new(),
            departed_copy_sources: BTreeMap::new(),
            delayed_exiled_spells: BTreeMap::new(),
            granted_dash_entries: BTreeSet::new(),
            granted_blitz_entries: BTreeSet::new(),
            mana: pools,
            floating_mana: mana_provenance::ManaProvenance::default(),
            retained_mana: None,
            restricted_mana: BTreeMap::new(),
            triggered_mana_queue: Vec::new(),
            life,
            combat_rules,
            combat: None,
            characteristics: Box::new(characteristics),
            damage_state: Box::new(DamageState::default()),
            warped:BTreeMap::new(),
            plotted: BTreeMap::new(),
            free_exiled_cards:BTreeSet::new(),
            free_exiled_noncreature_spells:BTreeSet::new(),
            typed_exile_cohorts:BTreeMap::new(),typed_exile_pending:BTreeMap::new(),
            draw_replacement: None,
            pending_life_replacement: None,
            pending_token_replacement: None,
            pending_entering_attackers: VecDeque::new(),
            pending_turn_replacement: None,
            deferred_turn_schedule: None,
            active_event_replacements: BTreeSet::new(),
            active_emblem_replacements: BTreeSet::new(),
            pending_proliferates: None,
            adventured:BTreeSet::new(),
            card_play_permissions: Vec::new(),
            next_play_permission_group: 1,
            temporary_any_color_exile_cast:BTreeSet::new(),
            any_type_exile_cast:BTreeSet::new(),
            exile_play_until_next:BTreeMap::new(),
            face_down_exile: BTreeMap::new(),
            token_linked_exiles: BTreeMap::new(),
            source_created_tokens: BTreeMap::new(),
            aura_graveyard_returns: BTreeMap::new(),
            poison: BTreeMap::new(),
            failed_draws: BTreeSet::new(),
            state_based_losses: BTreeSet::new(),
            won_by_effect: None,
            object_tags: crate::toolbox::ObjectTagStore::default(),
            next_inline_tag_instance_id: 1u64 << 63,
            state_tracks: crate::toolbox::StateTrackStore::default(),
            side_decks: crate::toolbox::SideDeckStore::default(),
            contraption_sprockets: BTreeMap::new(),
            crank_counters: BTreeMap::new(),
            choice_history: Vec::new(),
        };
        result.characteristics.ext.turn_start_snapshot_turn = Some(1);
        result.characteristics.ext.turn_start_card_zones = result
            .window
            .cards()
            .iter()
            .filter_map(|c| c.card_id().map(|cid| (cid, c.zone())))
            .collect();
        result.characteristics.ext.turn_start_life = result
            .window
            .participants()
            .iter()
            .filter_map(|&seat| result.life.get(seat).map(|l| (seat, l.clone())))
            .collect();
        if let Some(ae) = &result.archenemy {
            result.characteristics.active_ongoing_schemes = Some(
                ae.ongoing_schemes()
                    .iter()
                    .map(|scheme| scheme.object_id)
                    .collect(),
            );
        }
        let evaluated = result.evaluated_characteristics()?;
        result.reconcile_day_night(None, &evaluated)?;
        let evaluated = result.evaluated_characteristics()?;
        result.update_city_blessing(&evaluated);
        Ok(result)
    }
    /// Legal opponents of a participant under the current multiplayer rules.
    ///
    /// # Errors
    /// Returns an error if the seat is outside this game.
    pub fn opponents_of(&self, seat: SeatId) -> Result<Vec<SeatId>, CombatError> {
        self.combat_rules
            .opponents(self.window.participants(), seat)
    }
    pub fn window(&self) -> &StackWindow {
        &self.window
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Log of Tabletop Honor System physical/vocal/social actions paid as costs.
    #[must_use]
    pub fn tabletop_honor_actions_paid(&self) -> &[(SeatId, String)] {
        &self.tabletop_honor_actions_paid
    }
    /// Cross-game delayed triggers queued for the next game (`Double Play`/`Cross`/`Dip`/`Deal`/`Take`).
    #[must_use]
    pub fn pending_next_game_triggers(&self) -> &[NextGameDelayedTrigger] {
        &self.pending_next_game_triggers
    }
    /// Import cross-game delayed triggers from a previous game so they fire at the first matching
    /// step of this game.
    pub fn import_next_game_triggers(&mut self, triggers: Vec<NextGameDelayedTrigger>) {
        for trigger in triggers {
            self.triggers.delay_step_body_with_owner(
                trigger.appearance,
                trigger.controller,
                crate::turn::StepTarget::Exact(trigger.step),
                false,
                None,
                None,
                None,
                trigger.body,
            );
        }
    }
    /// Emit a Tabletop Honor System trigger claim for `source` by `claimant` and run trigger detection.
    pub fn claim_tabletop_trigger(
        &mut self,
        source: ObjectId,
        claimant: SeatId,
        prompt: impl Into<String>,
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesJournal, EffectError> {
        let mut append = RulesJournal::default();
        let before = self.rules_snapshot(turn)?;
        let prompt = prompt.into();
        self.emit_from(
            crate::occurrence::EventCause::MechanismUnit,
            &before,
            turn,
            &mut append,
            |_, _, _| {
                Ok(vec![
                    crate::occurrence::RulesOccurrence::ManualTabletopClaim {
                        source,
                        claimant,
                        prompt: prompt.clone(),
                    },
                ])
            },
        )?;
        Ok(append)
    }

    /// Configure the format's minimum deck size (default 60).
    pub fn set_minimum_deck_size(&mut self, min_size: usize) {
        self.characteristics.minimum_deck_size = min_size;
    }

    /// Override the recorded starting library size for `seat`.
    pub fn set_starting_library_size(&mut self, seat: SeatId, size: usize) {
        self.characteristics
            .starting_library_sizes
            .insert(seat, size);
    }

    /// Record how many games `seat` has lost in the current match.
    pub fn set_match_games_lost(&mut self, seat: SeatId, losses: u32) {
        self.characteristics.match_games_lost.insert(seat, losses);
    }

    /// Snapshot any player currently "way behind" into `way_behind_this_turn` so the
    /// "at any point during this turn" condition persists even if the gap later closes.
    pub(super) fn record_way_behind_players(&mut self) {
        let Ok(evaluated) = self.evaluated_characteristics() else {
            return;
        };
        let participants = self.window.participants().to_vec();
        for &seat in &participants {
            if self.characteristics.way_behind_this_turn.contains(&seat) {
                continue;
            }
            if crate::characteristics::world_eval::is_seat_currently_way_behind(
                seat,
                &participants,
                Some(&self.life),
                &evaluated.objects,
                self.window.cards(),
                &self.seat_teams,
            ) {
                self.characteristics.way_behind_this_turn.insert(seat);
            }
        }
    }
    /// Set a preferred card to draw from `player`'s library when
    /// `StaticDrawRule::DrawFromAnywhereInLibrary` is active (Heart of a Duelist).
    pub fn set_preferred_library_draw(&mut self, player: SeatId, card: ObjectId) {
        self.preferred_library_draw.insert(player, card);
    }
    /// Set the Tabletop Honor System time-of-day state (`true` = sunrise to sunset / daytime,
    /// `false` = sunset to sunrise / nighttime) for `ActivationRestriction::TabletopHonorTimeOfDay`.
    pub fn set_tabletop_honor_daytime(&mut self, daytime: bool) {
        self.tabletop_honor_daytime = Some(daytime);
    }
    /// Register a validated card program in this window's named-card conjure catalog under `name`.
    ///
    /// # Errors
    /// Returns [`DefinitionError`] if `name` is blank or `program` fails validation.
    pub fn register_conjure_card(
        &mut self,
        name: impl Into<String>,
        program: Program,
    ) -> Result<(), crate::program::DefinitionError> {
        let key = name.into().trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err(crate::program::DefinitionError::InvalidInstruction);
        }
        program.validate(&self.creature_vocabulary)?;
        Arc::make_mut(&mut self.conjure_catalog).insert(key, program);
        Ok(())
    }
    /// Register a validated card program in this window's named-card conjure catalog under each
    /// printed name carried by `program.names`.
    ///
    /// # Errors
    /// Returns [`crate::program::DefinitionError`] if `program.names` is empty or `program` fails validation.
    pub fn register_conjure_program(
        &mut self,
        program: Program,
    ) -> Result<(), crate::program::DefinitionError> {
        if program.names.is_empty() {
            return Err(crate::program::DefinitionError::InvalidInstruction);
        }
        program.validate(&self.creature_vocabulary)?;
        let catalog = Arc::make_mut(&mut self.conjure_catalog);
        for name in program.names.iter() {
            let key = name.as_str().trim().to_ascii_lowercase();
            if !key.is_empty() {
                catalog.insert(key, program.clone());
            }
        }
        Ok(())
    }
    /// Attach a shared pre-validated named-card conjure catalog to this window.
    pub fn set_conjure_catalog(&mut self, catalog: Arc<BTreeMap<String, Program>>) {
        self.conjure_catalog = catalog;
    }
    /// Whether `name` resolves in this window's conjure catalog or seeded card programs.
    #[must_use]
    pub fn has_conjure_program(&self, name: &str) -> bool {
        self.lookup_conjure_program(name).is_some()
    }
    /// Resolve a card name for `PlayerMutation::ConjureCards`: first consult the explicit
    /// `conjure_catalog`, then fall back to any matching printed `Program` already in the game.
    pub(crate) fn lookup_conjure_program(&self, name: &str) -> Option<Program> {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(program) = self.conjure_catalog.get(&key) {
            return Some(program.clone());
        }
        self.programs
            .values()
            .find(|program| {
                program
                    .names
                    .iter()
                    .any(|n| n.as_str().trim().eq_ignore_ascii_case(&key))
            })
            .cloned()
    }
    /// Immutable authored definitions for physical cards in every zone.
    /// Use `copiable_program` for a selected definition including copy effects.
    pub fn programs(&self) -> impl Iterator<Item = (CardId, &Program)> {
        self.programs.iter().map(|(&card, program)| (card, program))
    }
    pub fn creature_vocabulary(&self) -> &CreatureTypeVocabulary {
        &self.creature_vocabulary
    }
    /// Creature type chosen as this exact permanent entered, when applicable.
    pub fn entry_creature_type(
        &self,
        object: ObjectId,
    ) -> Option<spellwake_contracts::creature_types::CreatureTypeId> {
        self.entry_creature_type_choices.get(&object).copied()
    }
    pub fn name_rules(&self) -> &spellwake_contracts::names::NameRules {
        &self.name_rules
    }
    /// Configure Tabletop Honor System worn clothing colors for `seat` (`Prismatic Wardrobe`).
    pub fn set_tabletop_clothing_colors(
        &mut self,
        seat: SeatId,
        colors: crate::program::ColorMask,
    ) {
        self.characteristics
            .tabletop_player_clothing_colors
            .insert(seat, colors);
    }
    /// Configure Tabletop Honor System worn clothing item count for `(seat, category)` (`Ladies' Knight`).
    pub fn set_tabletop_attire_count(
        &mut self,
        seat: SeatId,
        category: impl Into<String>,
        count: u8,
    ) {
        self.characteristics
            .tabletop_player_attire_counts
            .insert((seat, category.into()), count);
    }
    /// Configure Tabletop Honor System thrown-card touched objects (`Knife and Death`).
    pub fn set_tabletop_thrown_card_touched(&mut self, objects: BTreeSet<ObjectId>) {
        self.characteristics.tabletop_thrown_card_touched = objects;
    }
    /// Configure Tabletop Honor System dropped-card covered objects (`Landfill`).
    pub fn set_tabletop_dropped_card_covered(&mut self, objects: BTreeSet<ObjectId>) {
        self.characteristics.tabletop_dropped_card_covered = objects;
    }
    /// Configure Tabletop Honor System external chooser seat (`PersonOutsideTheGame`).
    pub fn set_tabletop_external_chooser_seat(&mut self, seat: Option<SeatId>) {
        self.characteristics.tabletop_external_chooser_seat = seat;
    }
    /// Configure Tabletop Honor System visible/audible Un-game seats (`UnGamePlayer`).
    pub fn set_tabletop_un_game_seats(&mut self, seats: BTreeSet<SeatId>) {
        self.characteristics.tabletop_un_game_seats = seats;
    }
    /// Record an entry-chosen artist for a source permanent (`Graphic Violence`, `Mana Flair`).
    pub fn set_entry_chosen_artist(&mut self, source: ObjectId, artist: impl Into<String>) {
        self.characteristics
            .entry_chosen_artists
            .insert(source, artist.into());
    }
    /// Record an entry-chosen art tag for a source permanent (`Ignacio of Myra's Marvels`).
    pub fn set_entry_chosen_art_tag(&mut self, source: ObjectId, tag: impl Into<String>) {
        self.characteristics
            .entry_chosen_art_tags
            .insert(source, tag.into());
    }
    /// Record entry-chosen text/word/character/set/keyword for a source object.
    pub fn set_entry_chosen_text(&mut self, source: ObjectId, text: impl Into<String>) {
        self.characteristics
            .ext
            .entry_chosen_text
            .insert(source, text.into());
    }
    /// Record permanents physically touched by a rolled die (`Ol' Buzzbark`, Tabletop Honor System).
    pub fn set_tabletop_physical_die_touched(&mut self, objects: BTreeSet<ObjectId>) {
        self.characteristics.ext.tabletop_physical_die_touched = objects;
    }
    /// Record permanents physically touching `source` (`Cramped Bunker`, Tabletop Honor System).
    pub fn set_tabletop_source_touched(&mut self, source: ObjectId, objects: BTreeSet<ObjectId>) {
        self.characteristics
            .ext
            .tabletop_source_touched
            .insert(source, objects);
    }
    /// Record permanents physically touched by `source` as it entered (`Slaying Mantis`, Tabletop Honor System).
    pub fn set_tabletop_source_touched_as_entered(
        &mut self,
        source: ObjectId,
        objects: BTreeSet<ObjectId>,
    ) {
        self.characteristics
            .ext
            .tabletop_source_touched_as_entered
            .insert(source, objects);
    }
    /// Record creatures hosted at `realm` (`Immersturm Battlefield`).
    pub fn set_hosted_by_realm(&mut self, realm: ObjectId, creatures: BTreeSet<ObjectId>) {
        self.characteristics
            .ext
            .hosted_by_realm
            .insert(realm, creatures);
    }
    /// Record left-to-right creature positioning order for `seat` (`Defender of the Queue`).
    pub fn set_creature_position_order(&mut self, seat: SeatId, order: Vec<ObjectId>) {
        self.characteristics
            .ext
            .creature_position_order
            .insert(seat, order);
    }
    /// Record unmarked card types on a checklist permanent (`Bucket List`).
    pub fn set_checklist_unmarked_types(
        &mut self,
        source: ObjectId,
        types: crate::program::CardTypeMask,
    ) {
        self.characteristics
            .ext
            .checklist_unmarked_types
            .insert(source, types);
    }
    /// Record a deck-construction choice filter for `source` (`Convention Maro`).
    pub fn set_deck_choice_slot_filter(
        &mut self,
        source: ObjectId,
        slot: u8,
        filter: crate::program::ObjectFilter,
    ) {
        self.characteristics
            .ext
            .deck_choice_slot_filters
            .insert((source, slot), filter);
    }
    /// Record a deck-construction choice count expression for `seat` and `slot` (`Convention Maro`).
    pub fn set_deck_choice_slot_value(
        &mut self,
        seat: SeatId,
        slot: u8,
        value: crate::program::ValueExpr,
    ) {
        self.characteristics
            .ext
            .deck_choice_slot_values
            .insert((seat, slot), value);
    }
    /// Effective expansion symbol override currently active on `object` (e.g. Greater Morphling).
    #[must_use]
    pub fn effective_expansion_symbol(&self, object: ObjectId) -> Option<&str> {
        self.characteristics.effective_expansion_symbol(object)
    }
    /// Effective named-card copy override currently active on `object` (e.g. Standard Procedure).
    #[must_use]
    pub fn effective_named_card_copy(&self, object: ObjectId) -> Option<&str> {
        self.characteristics.effective_named_card_copy(object)
    }
    /// Record a noted letter on `source` (`Abstract Iguanart`); returns `true` if newly noted.
    pub fn record_noted_letter(&mut self, source: ObjectId, letter: u8) -> bool {
        self.characteristics
            .ext
            .noted_letters
            .entry(source)
            .or_default()
            .insert(letter.to_ascii_uppercase())
    }
    /// Add a creature type to `seat`'s buddy list (`Champion of the Hareish`).
    pub fn add_buddy_list_type(
        &mut self,
        seat: SeatId,
        creature_type: spellwake_contracts::creature_types::CreatureTypeId,
    ) -> bool {
        self.characteristics
            .ext
            .buddy_list
            .entry(seat)
            .or_default()
            .insert(creature_type)
    }
    /// Whether `creature_type` is on `seat`'s buddy list (`Champion of the Hareish`).
    #[must_use]
    pub fn is_on_buddy_list(
        &self,
        seat: SeatId,
        creature_type: spellwake_contracts::creature_types::CreatureTypeId,
    ) -> bool {
        self.characteristics
            .ext
            .buddy_list
            .get(&seat)
            .is_some_and(|set| set.contains(&creature_type))
    }
    /// Set a player's display name (`Stet, Draconic Proofreader`).
    pub fn set_player_name(&mut self, seat: SeatId, name: impl Into<String>) {
        self.characteristics
            .ext
            .player_names
            .insert(seat, name.into());
    }
    /// Mark an object as hidden from opponents (`Entirely Normal Armchair`, Tabletop Honor System).
    pub fn set_tabletop_hidden(&mut self, object: ObjectId, hidden: bool) {
        if hidden {
            self.characteristics
                .ext
                .tabletop_hidden_objects
                .insert(object);
        } else {
            self.characteristics
                .ext
                .tabletop_hidden_objects
                .remove(&object);
        }
    }
    /// Mark `object` as a combined/augmented permanent (`Grusilda, Monster Masher`).
    pub fn set_combined_permanent(&mut self, object: ObjectId, combined: bool) {
        if combined {
            self.characteristics.combined_permanents.insert(object);
        } else {
            self.characteristics.combined_permanents.remove(&object);
        }
    }
    /// Inspect the side assignment (`false` = left, `true` = right) for `(source, creature)` (`Problematic Volcano`).
    #[must_use]
    pub fn volcano_side_for(&self, source: ObjectId, creature: ObjectId) -> Option<bool> {
        self.characteristics
            .volcano_side_by_source
            .get(&(source, creature))
            .copied()
    }
    /// Inspect the split sub-libraries for `seat` (`Split Screen`).
    #[must_use]
    pub fn split_libraries_for(&self, seat: SeatId) -> Option<&[Vec<ObjectId>]> {
        self.characteristics
            .ext
            .split_libraries
            .get(&seat)
            .map(Vec::as_slice)
    }
    /// Inspect additional simultaneous zones occupied by `object` until end of turn (`Masterful Ninja`).
    #[must_use]
    pub fn simultaneous_zones_for(&self, object: ObjectId) -> &[crate::program::ZoneKind] {
        self.characteristics
            .ext
            .simultaneous_zones
            .get(&object)
            .map_or(&[], Vec::as_slice)
    }
    /// Inspect the number of deleted leading letters for `object` until end of turn (`Stet, Draconic Proofreader`).
    #[must_use]
    pub fn deleted_first_letter_count(&self, object: ObjectId) -> u8 {
        self.characteristics
            .ext
            .deleted_first_letter_counts
            .get(&object)
            .copied()
            .unwrap_or(0)
    }
    /// Inspect the number of deleted leading letters for `seat` until end of turn (`Stet, Draconic Proofreader`).
    #[must_use]
    pub fn player_deleted_first_letter_count(&self, seat: SeatId) -> u8 {
        self.characteristics
            .ext
            .player_deleted_first_letter_counts
            .get(&seat)
            .copied()
            .unwrap_or(0)
    }
    /// Inspect the noted word and guessed letters for `object` (`Hangman`).
    #[must_use]
    pub fn noted_word_for(&self, object: ObjectId) -> Option<(&str, &BTreeSet<char>)> {
        self.characteristics
            .ext
            .noted_words
            .get(&object)
            .map(|(w, g)| (w.as_str(), g))
    }
    /// Inspect active text-number adjustments for `object` (`Truss, Chief Engineer`).
    #[must_use]
    pub fn text_number_adjustments_for(&self, object: ObjectId) -> &[(String, i64, u32)] {
        self.characteristics
            .ext
            .text_number_adjustments
            .get(&object)
            .map_or(&[], Vec::as_slice)
    }
    /// Inspect the most recent die roll result in the game (`Scooch`).
    #[must_use]
    pub fn last_die_roll_result(&self) -> Option<u16> {
        self.characteristics.ext.last_die_roll_result
    }
    /// Whether `card` has been permanently removed from the match (`Jester's Sombrero`).
    #[must_use]
    pub fn is_removed_from_match(&self, card: CardId) -> bool {
        self.characteristics.ext.removed_from_match.contains(&card)
    }
    /// Record that `source` put `object` onto the battlefield this turn (`Ordinary Pony`).
    pub fn record_put_onto_battlefield_by_source_this_turn(
        &mut self,
        source: ObjectId,
        object: ObjectId,
    ) {
        self.characteristics
            .put_onto_battlefield_by_source_this_turn
            .entry(source)
            .or_default()
            .insert(object);
    }
    /// Whether `object` is currently goaded by `player` (CR 701.38).
    #[must_use]
    pub fn is_goaded_by(&self, object: ObjectId, player: SeatId) -> bool {
        self.goaded
            .get(&object)
            .is_some_and(|players| players.contains(&player))
    }
    /// Whether `object` is currently goaded by any player (CR 701.38).
    #[must_use]
    pub fn is_goaded(&self, object: ObjectId) -> bool {
        self.goaded
            .get(&object)
            .is_some_and(|players| !players.is_empty())
    }
    pub fn resolution_state(&self) -> Option<ResolutionState<'_>> {
        match self.pending_work.as_ref() {
            Some(PendingWork::LibraryTop(work)) => Some((&work.cursor).into()),
            Some(PendingWork::ResolutionSelection(work)) => Some((&work.cursor).into()),
            Some(PendingWork::OptionalEffect(work)) => Some((&work.cursor).into()),
            Some(PendingWork::ResolutionPayment(work)) => Some((&work.cursor).into()),
            Some(PendingWork::ManaColor(work)) => match &work.parent {
                ManaParent::Priority
                | ManaParent::CombatPayment(_)
                | ManaParent::Casting(_)
                | ManaParent::Recovery(_, _) => None,
                ManaParent::Payment(parent) => Some((&parent.cursor).into()),
            },
            Some(PendingWork::Resolution(cursor)) => Some(cursor.into()),
            Some(PendingWork::TokenEntry(work)) => Some((&work.cursor).into()),
            Some(PendingWork::Damage(DamageWork {
                parent: DamageParent::Resolution(cursor),
                ..
            })) => Some(cursor.into()),
            _ => None,
        }
    }
    pub fn damage_parent(&self) -> Option<DamageParentView<'_>> {
        match self.pending_work.as_ref() {
            Some(PendingWork::Damage(work)) => Some(match &work.parent {
                DamageParent::Resolution(cursor) => DamageParentView::Resolution(cursor.into()),
                DamageParent::Combat => DamageParentView::Combat,
                DamageParent::Mana(_) => DamageParentView::ManaAbility,
            }),
            _ => None,
        }
    }
    pub fn continuous_effects(&self) -> impl Iterator<Item = &ResolvedContinuousEffect> {
        self.characteristics.effects()
    }
    /// Privileged canonical BF ordering facts; these are not entry-history events.
    pub fn characteristic_timestamps(
        &self,
    ) -> impl Iterator<Item = (ObjectId, CharacteristicTimestamp)> + '_ {
        self.characteristics.object_timestamps()
    }
    /// Canonical uninterrupted World cohorts for exact current battlefield objects.
    /// These are actual history, independent of copiable traits and ordering clocks.
    pub fn world_tenures(
        &self,
    ) -> impl Iterator<Item = (ObjectId, crate::characteristics::WorldTenure)> + '_ {
        self.characteristics.world_tenures()
    }
    /// Read-only operational allocators; these are not allocated semantic identities.
    pub fn operational_counters(&self) -> EffectCounters {
        let (next_event, next_instance, next_wave) = self.triggers.counters();
        let (next_shield, next_multiplier, next_batch, next_attempt) = self.damage_state.counters();
        EffectCounters {
            next_event,
            next_instance,
            next_wave,
            next_effect: self.characteristics.next_effect_sequence(),
            next_characteristic_timestamp: self.characteristics.next_timestamp_sequence(),
            next_world_tenure: self.characteristics.next_world_tenure_sequence(),
            next_shield,
            next_multiplier,
            next_batch,
            next_attempt,
        }
    }
    /// Privileged current captures, not a safe player-facing projection or history.
    pub fn waiting_triggers(&self) -> impl Iterator<Item = &WaitingInstance> {
        self.triggers.waiting().values()
    }
    /// Whether any waiting triggered ability is a CR 605.1b triggered mana ability
    /// that must resolve immediately without using the stack (CR 605.4a).
    #[must_use]
    pub fn has_waiting_triggered_mana_ability(&self) -> bool {
        self.triggers
            .waiting()
            .values()
            .any(|waiting| waiting.is_mana_ability)
    }
    /// Record mana produced during execution of an activated mana ability's body so
    /// completion can emit `PermanentTappedForMana` / `ManaProduced` once (CR 106.12a).
    pub(crate) fn record_entry_produced_mana(
        &mut self,
        entry: StackEntryId,
        produced: &BTreeMap<ManaType, RulesInteger>,
    ) {
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
            && payload.is_activated_mana_ability
        {
            for (&kind, amount) in produced {
                if amount.is_positive() {
                    let slot = payload
                        .produced_mana
                        .entry(kind)
                        .or_insert_with(|| 0.into());
                    *slot = slot.plus(amount);
                }
            }
        }
    }
    /// Pop the next waiting CR 605.1b triggered mana ability and begin resolving it
    /// immediately without placing it onto the stack (CR 605.4a).
    pub(crate) fn begin_next_triggered_mana_ability(
        &self,
        expected: u64,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        let Some(instance_id) = self
            .triggers
            .waiting()
            .iter()
            .find_map(|(&id, waiting)| waiting.is_mana_ability.then_some(id))
        else {
            return Err(EffectError::WrongPhase);
        };
        let mut next = self.clone();
        next.revision = revision;
        let (triggers, mut taken) =
            std::mem::take(&mut next.triggers).take_waiting(&[instance_id])?;
        *next.triggers = triggers;
        let waiting = taken.pop().ok_or(EffectError::InconsistentProgram)?;
        let _ = next.triggers.take_triggering_cause(instance_id);
        let (window, entry_id) = next.window.begin_immediate_mana_trigger(
            next.window.revision(),
            waiting.controller,
            waiting.source.object.clone(),
            waiting.definition,
        )?;
        next.window = window;
        next.install_waiting_payload(entry_id, waiting, None)?;
        Ok(RulesTransition::new(next, (), RulesJournal::default()))
    }
    /// Inspect every retained payload without relying on a live stack entry.
    /// No evaluation, normalization or cloning of owned source snapshots occurs.
    pub fn retained_stack_payloads(&self) -> impl Iterator<Item = RetainedStackPayload<'_>> {
        self.payloads.iter().map(|(&entry, payload)| match payload {
            StackPayload::Instructions(payload) => RetainedStackPayload {
                entry,
                body: Some(&payload.body),
                sacrificed_creature_power: payload.sacrificed_creature_power.as_ref(),
                paid_creature_taps: payload.paid_creature_taps,
                copied_keywords: payload
                    .copiable_traits
                    .as_ref()
                    .map(|traits| &traits.keywords),
                copied_triggered: payload
                    .copiable_traits
                    .as_ref()
                    .map(|traits| traits.triggered.as_slice()),
                bindings: Some(&payload.bindings),
            },
            StackPayload::Permanent => RetainedStackPayload {
                entry,
                body: None,
                sacrificed_creature_power: None,
                paid_creature_taps: 0,
                copied_keywords: None,
                copied_triggered: None,
                bindings: None,
            },
        })
    }
    pub(crate) fn miracle_reveals(&self) -> impl Iterator<Item = &GameObject> {
        let reveal = |body: &ExecutableBody| match body.instructions.as_slice() {
            [Instruction::StackOp(spec)] => match &spec.op {
                crate::toolbox::StackOpKind::MiracleCast(object) => Some(*object),
                _ => None,
            },
            _ => None,
        };
        self.waiting_triggers()
            .filter_map(move |trigger| reveal(&trigger.body))
            .chain(
                self.window
                    .entries()
                    .iter()
                    .chain(self.window.resolving())
                    .filter_map(move |entry| self.stack_body(entry.id()).and_then(reveal)),
            )
            .filter_map(move |id| self.window.cards().get(id))
            .filter(|object| matches!(object.zone(), ObjectZone::Hand(_)))
    }
    pub fn stack_body(&self, entry: StackEntryId) -> Option<&ExecutableBody> {
        self.payloads.get(&entry).and_then(StackPayload::body)
    }
    /// Copiable names on a live spell entry. `Some(empty)` is a nameless spell;
    /// `None` is an ability or missing entry. Noncard copies own captured names,
    /// independent of the original entry's later lifetime. This is not a general
    /// current-characteristic query for noncard stack objects.
    pub fn stack_copiable_names(
        &self,
        entry: StackEntryId,
    ) -> Option<&spellwake_contracts::names::ObjectNames> {
        self.stack_copiable_traits(entry).map(|traits| traits.names)
    }
    /// Copiable supertypes of a live spell, including captured noncard copies.
    /// None denotes an ability or missing entry; Some(empty) is a spell without
    /// supertypes. This does not evaluate current layers on noncard objects.
    pub fn stack_copiable_supertypes(
        &self,
        entry: StackEntryId,
    ) -> Option<&BTreeSet<crate::program::Supertype>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.supertypes)
    }
    /// Represented copiable card types of a live original or owned spell copy.
    /// Abilities and missing entries return None. Current noncard layers are absent.
    pub fn stack_copiable_card_types(&self, entry: StackEntryId) -> Option<&BTreeSet<CardType>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.card_types)
    }
    /// Captured shared creature-family subtypes, independently of donor lifetime.
    pub fn stack_copiable_creature_subtypes(
        &self,
        entry: StackEntryId,
    ) -> Option<&BTreeSet<CreatureTypeId>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.creature_subtypes)
    }
    /// Captured instant/sorcery subtypes of an original spell or owned copy.
    pub fn stack_copiable_spell_subtypes(
        &self,
        entry: StackEntryId,
    ) -> Option<&BTreeSet<crate::program::SpellSubtype>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.spell_subtypes)
    }
    /// Copiable enchantment subtypes of the current stack spell.
    pub fn stack_copiable_artifact_subtypes(
        &self,
        entry: StackEntryId,
    ) -> Option<&BTreeSet<crate::program::ArtifactSubtype>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.artifact_subtypes)
    }
    pub fn stack_copiable_enchantment_subtypes(
        &self,
        entry: StackEntryId,
    ) -> Option<&BTreeSet<crate::program::EnchantmentSubtype>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.enchantment_subtypes)
    }
    /// Admitted copiable trigger definitions from the physical Program or owned copy.
    /// `None` denotes a nonspell/unavailable source; an empty slice is a spell
    /// without triggered definitions. This query does not enable stack discovery.
    pub fn stack_copiable_triggered_abilities(
        &self,
        entry: StackEntryId,
    ) -> Option<&[crate::program::TriggeredAbility]> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.triggered)
    }
    /// Printed keywords of a spell on the stack, including a copy's independent values.
    pub fn stack_copiable_keywords(
        &self,
        entry: StackEntryId,
    ) -> Option<&BTreeSet<KeywordAbility>> {
        self.stack_copiable_traits(entry)
            .map(|traits| traits.keywords)
    }

    fn check_opponents_turn_restriction(
        &self,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
        ability_source: Option<&ObjectCharacteristics>,
    ) -> Result<(), EffectError> {
        let active = self.window.active_player();
        if active == actor
            || ability_source.is_some_and(|source| {
                source.zone != ObjectZone::Battlefield
                    || ![
                        CardType::Artifact,
                        CardType::Creature,
                        CardType::Enchantment,
                    ]
                    .into_iter()
                    .any(|t| source.has_type(t))
            })
        {
            return Ok(());
        }
        if !self
            .combat_rules
            .opponents(self.window.participants(), active)?
            .contains(&actor)
        {
            return Ok(());
        }
        let prohibited = current.objects.values().any(|permanent| {
            permanent.zone == ObjectZone::Battlefield
                && permanent.controller == Some(active)
                && Self::permanent_has_restriction(permanent, |rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticRestriction::RestrictOpponentsDuringOwnTurn
                    )
                })
        }) || self.temporary_rules.iter().any(|rule| {
            rule.controller == active
                && self.active_temporary_static(rule, current).is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::RestrictOpponentsDuringOwnTurn,
                            ..
                        }
                    )
                })
        });
        if prohibited {
            Err(EffectError::OpponentActionProhibited)
        } else {
            Ok(())
        }
    }
    fn check_artifact_activation_restriction(
        evaluated: &EvaluatedCharacteristics,
        source: &ObjectCharacteristics,
    ) -> Result<(), EffectError> {
        if source.zone == ObjectZone::Battlefield
            && source.has_type(CardType::Artifact)
            && evaluated.objects.values().any(|permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && Self::permanent_has_restriction(permanent, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::PreventArtifactActivations
                        )
                    })
            })
        {
            return Err(EffectError::ArtifactActivationProhibited);
        }
        Ok(())
    }

    /// Return the active static ability for a temporary rule if it is an unconditional
    /// `TemporaryStatic` or one whose condition currently holds.
    pub(super) fn active_temporary_static<'a>(
        &self,
        active: &'a ActiveTemporaryRule,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<&'a crate::characteristics::StaticContinuousAbility> {
        if active.consumed {
            return None;
        }
        let duration_live = match &active.duration {
            crate::characteristics::ResolvedDuration::WhileSourceOnBattlefield { source } => self
                .window
                .cards()
                .get(*source)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield),
            crate::characteristics::ResolvedDuration::WhileSourceControlled {
                source,
                controller,
                epoch,
            } => self.window.cards().get(*source).is_some_and(|c| {
                c.zone() == ObjectZone::Battlefield
                    && c.controller() == Some(*controller)
                    && c.control_epoch() == Some(*epoch)
            }),
            crate::characteristics::ResolvedDuration::WhileSourceTapped { source } => {
                self.window.cards().get(*source).is_some_and(|c| {
                    c.zone() == ObjectZone::Battlefield && c.tapped() == Some(true)
                })
            }
            crate::characteristics::ResolvedDuration::WhileSourceControlledAndTapped {
                source,
                controller,
                epoch,
            } => self.window.cards().get(*source).is_some_and(|c| {
                c.zone() == ObjectZone::Battlefield
                    && c.controller() == Some(*controller)
                    && c.control_epoch() == Some(*epoch)
                    && c.tapped() == Some(true)
            }),
            _ => true,
        };
        if !duration_live {
            return None;
        }
        let crate::program::TemporaryRuleKind::TemporaryStatic {
            ability, condition, ..
        } = &active.rule
        else {
            return None;
        };
        match condition {
            None => Some(ability.as_ref()),
            Some(cond) => self
                .eval_static_source_condition_at(
                    evaluated,
                    cond,
                    active.source_object,
                    active.controller,
                    None,
                )
                .then_some(ability.as_ref()),
        }
    }

    /// Check whether a battlefield permanent has a matching restriction either from its active
    /// printed static abilities or from `granted_restrictions` applied in layer 6.
    pub(super) fn permanent_has_restriction(
        permanent: &ObjectCharacteristics,
        mut predicate: impl FnMut(&crate::characteristics::StaticRestriction) -> bool,
    ) -> bool {
        permanent.active_battlefield_rules().any(|ab| {
            matches!(
                ab,
                crate::characteristics::StaticContinuousAbility::Restriction { rule, .. }
                    if predicate(rule)
            )
        }) || permanent.granted_restrictions.iter().any(predicate)
    }

    /// Resolve a card type chosen as `source` entered the battlefield via `ChooseCardType`.
    pub(super) fn entry_chosen_card_type(&self, source: ObjectId) -> Option<CardType> {
        if let Some(ty) = self
            .characteristics
            .entry_chosen_card_types
            .get(&source)
            .copied()
        {
            return Some(ty);
        }
        if let Some(entry_tap) = self
            .copiable_program(source)
            .and_then(Program::permanent)
            .and_then(|perm| perm.entry_tap)
            && entry_tap != crate::land::EntryTap::ChooseCardType
        {
            return None;
        }
        match self
            .characteristics
            .entry_option_choices
            .get(&source)
            .copied()?
        {
            0 => Some(CardType::Artifact),
            1 => Some(CardType::Battle),
            2 => Some(CardType::Creature),
            3 => Some(CardType::Enchantment),
            4 => Some(CardType::Instant),
            5 => Some(CardType::Land),
            6 => Some(CardType::Planeswalker),
            7 => Some(CardType::Sorcery),
            _ => None,
        }
    }

    fn collect_program_card_names(
        program: &Program,
        nonland_only: bool,
        creature_only: bool,
        out: &mut BTreeSet<spellwake_contracts::names::EnglishCardName>,
    ) {
        let include = (!nonland_only || !program.has_type(CardType::Land))
            && (!creature_only || program.has_type(CardType::Creature));
        if include {
            out.extend(program.names.iter().cloned());
        }
        for face in [
            program.nightbound_back.as_deref(),
            program.transform_back.as_deref(),
            program.modal_back.as_deref(),
            program.flip_back.as_deref(),
            program.prototype.as_deref(),
            program.adventure.as_deref(),
            program.prepare_spell.as_deref(),
            program.siege_back.as_deref(),
            program.disturb.as_deref().map(|disturb| &disturb.back),
        ]
        .into_iter()
        .flatten()
        {
            Self::collect_program_card_names(face, nonland_only, creature_only, out);
        }
        if let Some(split) = program.split.as_deref() {
            Self::collect_program_card_names(&split.left, nonland_only, creature_only, out);
            Self::collect_program_card_names(&split.right, nonland_only, creature_only, out);
        }
    }

    /// Resolve the sorted card-name domain for an entering permanent's name-choice rule.
    pub(super) fn entry_card_names_for(
        &self,
        rule: crate::land::EntryTap,
        definition: &Program,
    ) -> Option<Arc<crate::land::NonlandCardNames>> {
        match rule {
            crate::land::EntryTap::ChooseNonlandCardName => {
                if let Some(explicit) = definition.nonland_card_names() {
                    return Some(explicit.clone());
                }
                let mut names = BTreeSet::new();
                Self::collect_program_card_names(definition, true, false, &mut names);
                for program in self.programs.values() {
                    Self::collect_program_card_names(program, true, false, &mut names);
                    if let Some(table) = program.nonland_card_names() {
                        names.extend(table.options().iter().cloned());
                    }
                }
                Some(Arc::new(crate::land::NonlandCardNames::new(names)))
            }
            crate::land::EntryTap::ChooseCardName => {
                let mut names = BTreeSet::new();
                if let Some(explicit) = definition.nonland_card_names() {
                    names.extend(explicit.options().iter().cloned());
                }
                Self::collect_program_card_names(definition, false, false, &mut names);
                for program in self.programs.values() {
                    Self::collect_program_card_names(program, false, false, &mut names);
                    if let Some(table) = program.nonland_card_names() {
                        names.extend(table.options().iter().cloned());
                    }
                }
                Some(Arc::new(crate::land::NonlandCardNames::new(names)))
            }
            crate::land::EntryTap::ChooseCreatureCardName => {
                let mut names = BTreeSet::new();
                Self::collect_program_card_names(definition, false, true, &mut names);
                for program in self.programs.values() {
                    Self::collect_program_card_names(program, false, true, &mut names);
                }
                Some(Arc::new(crate::land::NonlandCardNames::new(names)))
            }
            _ => definition.nonland_card_names().cloned(),
        }
    }

    /// Resolve a stored `CardNameIndex` for an object on or entering the battlefield.
    pub(super) fn resolve_entry_card_name(
        &self,
        object: ObjectId,
        index: crate::land::CardNameIndex,
    ) -> Option<spellwake_contracts::names::EnglishCardName> {
        let definition = self.copiable_program(object)?;
        let rule = definition
            .permanent()
            .and_then(|permanent| permanent.entry_tap)
            .unwrap_or(crate::land::EntryTap::ChooseNonlandCardName);
        self.entry_card_names_for(rule, definition)
            .and_then(|table| table.get(index).cloned())
    }

    /// True if an active temporary rule matches `target` under `filter`, honoring
    /// `active.chosen_card_name` for `ObjectFilterFlags::MATCHES_CHOSEN_NAME` even after
    /// the installing spell leaves the stack (CR 400.7).
    pub(super) fn matches_temp_rule_filter(
        &self,
        active: &ActiveTemporaryRule,
        mut filter: crate::program::ObjectFilter,
        target: &crate::characteristics::ObjectCharacteristics,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let clause_matches = |c: &mut crate::program::ObjectClause| -> bool {
            if c.flags
                .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME)
                && let Some(chosen) = active.chosen_card_name.as_deref()
            {
                let name_ok = spellwake_contracts::names::EnglishCardName::new(chosen.to_owned())
                    .ok()
                    .is_some_and(|card_name| {
                        self.name_rules.has_name(&target.current_names, &card_name)
                    })
                    || target
                        .current_names
                        .iter()
                        .any(|name| name.as_str() == chosen);
                if !name_ok {
                    return false;
                }
                c.flags = c
                    .flags
                    .without(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME);
            }
            true
        };
        let ok = match &mut filter {
            crate::program::ObjectFilter::Clause(c) => clause_matches(c),
            crate::program::ObjectFilter::Either(a, b) => {
                let a_ok = clause_matches(a);
                let b_ok = clause_matches(b);
                a_ok || b_ok
            }
            crate::program::ObjectFilter::AnyOf { clauses, len } => {
                let mut any_ok = false;
                for c in clauses.iter_mut().take(usize::from(*len).min(4)) {
                    if clause_matches(c) {
                        any_ok = true;
                    }
                }
                any_ok
            }
        };
        if !ok {
            return false;
        }
        self.matches_object_filter(
            filter,
            target,
            active.controller,
            active.source_object,
            &BTreeSet::new(),
            evaluated,
        )
    }

    /// True if `actor` has an active temporary rule letting them play lands and cast spells
    /// from other players' graveyards as though those cards were in their own graveyard.
    pub(super) fn treats_other_graveyards_as_own(&self, actor: SeatId) -> bool {
        self.temporary_rules.iter().any(|active| {
            !active.consumed
                && active.resolved_players.contains(&actor)
                && matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind:
                            crate::program::TempPlayerRestrictionKind::PlayFromOtherGraveyardsAsOwn,
                        ..
                    }
                )
        })
    }

    /// True if `zone` is `actor`'s graveyard, or another player's graveyard while `actor`
    /// treats other players' graveyards as their own.
    pub(super) fn in_own_or_shared_graveyard(&self, zone: ObjectZone, actor: SeatId) -> bool {
        zone == ObjectZone::Graveyard(actor)
            || (matches!(zone, ObjectZone::Graveyard(_))
                && self.treats_other_graveyards_as_own(actor))
    }

    /// True if an active filtered `CantPlayLands` (static or temporary) or graveyard land-play
    /// temporary rule prohibits `actor` from playing `land`.
    pub(super) fn land_play_prohibited_by_temp_rule(
        &self,
        evaluated: &EvaluatedCharacteristics,
        land: ObjectId,
        actor: SeatId,
    ) -> bool {
        let Some(target) = evaluated.get(land) else {
            return false;
        };
        let matches_static_filter =
            |filter: &crate::program::ObjectFilter, ctrl: SeatId, source_id: ObjectId| -> bool {
                let matches_clause = |c: &crate::program::ObjectClause| -> bool {
                    let mut clause = *c;
                    if clause
                        .flags
                        .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME)
                    {
                        if !self.object_matches_chosen_name(&target.current_names, Some(source_id))
                        {
                            return false;
                        }
                        clause.flags = clause
                            .flags
                            .without(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME);
                    }
                    self.matches_object_filter(
                        crate::program::ObjectFilter::Clause(clause),
                        target,
                        ctrl,
                        Some(source_id),
                        &BTreeSet::new(),
                        evaluated,
                    )
                };
                match filter {
                    crate::program::ObjectFilter::Clause(c) => matches_clause(c),
                    crate::program::ObjectFilter::Either(a, b) => {
                        matches_clause(a) || matches_clause(b)
                    }
                    crate::program::ObjectFilter::AnyOf { clauses, len } => clauses
                        .iter()
                        .take(usize::from(*len).min(4))
                        .any(matches_clause),
                }
            };
        let static_prohibits = evaluated.objects.values().any(|permanent| {
            if permanent.zone != ObjectZone::Battlefield {
                return false;
            }
            let Some(ctrl) = permanent.controller else {
                return false;
            };
            Self::permanent_has_restriction(permanent, |rule| {
                let crate::characteristics::StaticRestriction::CantPlayLands {
                    player: rel,
                    player_condition,
                    filter: Some(filter),
                } = rule
                else {
                    return false;
                };
                let player_matches = match rel {
                    crate::program::PlayerRelation::Controller => actor == ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .combat_rules
                        .opponents(self.window.participants(), ctrl)
                        .is_ok_and(|opps| opps.contains(&actor)),
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                player_matches
                    && player_condition.as_deref().is_none_or(|cond| {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &evaluated.objects,
                            source: permanent.object,
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: Some(actor),
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_condition(&ctx, cond)
                    })
                    && matches_static_filter(filter, ctrl, permanent.object)
            })
        });
        if static_prohibits {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            if active.consumed || !active.resolved_players.contains(&actor) {
                return false;
            }
            match &active.rule {
                crate::program::TemporaryRuleKind::CantPlayLands {
                    filter: Some(f), ..
                } => self.matches_temp_rule_filter(active, *f, target, evaluated),
                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                    kind: crate::program::TempPlayerRestrictionKind::CantPlayLandsFromGraveyard,
                    ..
                } => target.zone == ObjectZone::Graveyard(actor),
                _ => false,
            }
        })
    }

    /// True if an active `StaticRestriction::CantVentureMoreThanOncePerTurn` prohibits `actor`
    /// from venturing into the dungeon again this turn (CR 101.2 / CR 701.46).
    pub(super) fn player_cant_venture_again_this_turn(
        &self,
        actor: SeatId,
    ) -> Result<bool, EffectError> {
        if self.characteristics.ventures_this_turn(actor) == 0 {
            return Ok(false);
        }
        let current = self.evaluated_characteristics()?;
        let matches_rel = |rel: crate::program::PlayerRelation, ctrl: SeatId| -> bool {
            match rel {
                crate::program::PlayerRelation::Controller => actor == ctrl,
                crate::program::PlayerRelation::Opponent => self
                    .combat_rules
                    .opponents(self.window.participants(), ctrl)
                    .is_ok_and(|opps| opps.contains(&actor)),
                crate::program::PlayerRelation::AnyParticipant => true,
            }
        };
        let static_blocks = current.objects.values().any(|permanent| {
            if permanent.zone != ObjectZone::Battlefield {
                return false;
            }
            let Some(ctrl) = permanent.controller else {
                return false;
            };
            Self::permanent_has_restriction(permanent, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::CantVentureMoreThanOncePerTurn(rel)
                        if matches_rel(*rel, ctrl)
                )
            })
        });
        if static_blocks {
            return Ok(true);
        }
        Ok(self.temporary_rules.iter().any(|active| {
            !active.consumed
                && self.active_temporary_static(active, &current).is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::CantVentureMoreThanOncePerTurn(rel),
                            ..
                        } if matches_rel(*rel, active.controller)
                    )
                })
        }))
    }

    /// True if `names` matches the card name chosen during resolution or as `source` entered.
    pub(super) fn object_matches_chosen_name(
        &self,
        names: &spellwake_contracts::names::ObjectNames,
        source: Option<ObjectId>,
    ) -> bool {
        if let Some(chosen) = self
            .resolution_cursor()
            .and_then(|cursor| cursor.results.chosen_card_name.as_deref())
            && (spellwake_contracts::names::EnglishCardName::new(chosen.to_owned())
                .ok()
                .is_some_and(|card_name| self.name_rules.has_name(names, &card_name))
                || names.iter().any(|name| name.as_str() == chosen))
        {
            return true;
        }
        let Some(src) = source else {
            return false;
        };
        if let Some(chosen) = self.characteristics.named_cards.get(&src)
            && (spellwake_contracts::names::EnglishCardName::new(chosen.clone())
                .ok()
                .is_some_and(|card_name| self.name_rules.has_name(names, &card_name))
                || names.iter().any(|name| name.as_str() == chosen.as_str()))
        {
            return true;
        }
        if let Some(crate::land::EntryChoice::CardName(index)) = self.entry_choices.get(&src)
            && let Some(card_name) = self.resolve_entry_card_name(src, *index)
        {
            return self.name_rules.has_name(names, &card_name);
        }
        false
    }

    fn check_split_second(&self, evaluated: &EvaluatedCharacteristics) -> Result<(), EffectError> {
        let blocks = self
            .window
            .entries()
            .iter()
            .any(|entry| match entry.kind() {
                StackKind::CardSpell(source) => evaluated
                    .get(*source)
                    .is_some_and(|spell| spell.has_keyword(KeywordAbility::SplitSecond)),
                StackKind::SpellCopy { .. } => matches!(self.payloads.get(&entry.id()),
                Some(StackPayload::Instructions(payload)) if payload.copiable_traits.as_ref()
                    .is_some_and(|traits| traits.keywords.contains(&KeywordAbility::SplitSecond))),
                StackKind::Speed
                | StackKind::Monarch
                | StackKind::DelayedCopy { .. }
                | StackKind::Emblem { .. }
                | StackKind::ActivatedAbility { .. }
                | StackKind::TriggeredAbility { .. } => false,
            });
        if blocks {
            Err(EffectError::SplitSecond)
        } else {
            Ok(())
        }
    }

    /// Current prevention of countering applies to both physical spells and spell copies.
    pub(super) fn spell_cannot_be_countered_by(
        &self,
        id: StackEntryId,
        countering: Option<&crate::stack_window::StackEntry>,
    ) -> Result<bool, EffectError> {
        let Some(entry) = self.window.entries().iter().find(|entry| entry.id() == id) else {
            return Ok(false);
        };
        let Some(traits) = self.stack_copiable_traits(id) else {
            let evaluated = self.evaluated_characteristics()?;
            return Ok(evaluated.objects.values().any(|source| {
                source.zone == ObjectZone::Battlefield
                    && source.active_battlefield_rules().any(|ability| {
                        matches!(
                            ability,
                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::AllSpellsAndAbilitiesCannotBeCountered,
                                ..
                            }
                        )
                    })
            }));
        };
        if traits.cannot_be_countered
            || entry.protected_by_spent_mana()
            || matches!(
                self.payloads.get(&id),
                Some(StackPayload::Instructions(p)) if p.cannot_be_countered_by_temp
            )
            || self.uncounterable_stack_entries.contains(&id)
        {
            return Ok(true);
        }
        if let Some(cond) = traits.cannot_be_countered_if
            && self.eval_condition_expr_at(entry.controller(), Some(entry), cond, None)?
        {
            return Ok(true);
        }
        let evaluated = self.evaluated_characteristics()?;
        let counter_colors = countering.map(|c| self.targeting_entry_colors(c, &evaluated));
        if let Some(cols) = counter_colors.as_ref()
            && self
                .uncounterable_by_colors
                .get(&id)
                .is_some_and(|mask| mask.matches_any(cols))
        {
            return Ok(true);
        }
        let types = match entry.kind() {
            StackKind::CardSpell(object) => evaluated
                .get(*object)
                .ok_or(EffectError::InconsistentProgram)?
                .current_types
                .clone(),
            StackKind::SpellCopy { .. } => traits.card_types.clone(),
            _ => return Ok(false),
        };
        let cast_value = match entry.kind() {
            StackKind::CardSpell(object) => Some(self.stack_spell_mana_value(*object)?),
            _ => None,
        };
        if self.temporary_rules.iter().any(|active| {
            if active.consumed {
                return false;
            }
            let crate::program::TemporaryRuleKind::CantBeCountered {
                colors,
                filter,
                controller_only,
                next_only,
                spells_only,
                ..
            } = &active.rule
            else {
                return false;
            };
            if *spells_only
                && !countering.is_some_and(|c| {
                    matches!(
                        c.kind(),
                        StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                    )
                })
            {
                return false;
            }
            if !colors.is_empty()
                && !counter_colors
                    .as_ref()
                    .is_some_and(|cols| colors.matches_any(cols))
            {
                return false;
            }
            if *next_only {
                return false;
            }
            if *controller_only && entry.controller() != active.controller {
                return false;
            }
            match filter {
                None => true,
                Some(f) => match entry.kind() {
                    StackKind::CardSpell(obj) => evaluated.get(*obj).is_some_and(|view| {
                        self.matches_object_filter(
                            *f,
                            view,
                            active.controller,
                            None,
                            &BTreeSet::new(),
                            &evaluated,
                        )
                    }),
                    _ => true,
                },
            }
        }) {
            return Ok(true);
        }
        Ok(evaluated.objects.values().any(|source| {
            if source.zone != ObjectZone::Battlefield {
                return false;
            }
            let same_controller = source.controller == Some(entry.controller());
            source
                .printed_text
                .continuous
                .iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
                .any(|ability| {
                    let active = source.abilities.continuous == Some(ability.id())
                        || source
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if !active {
                        return false;
                    }
                    match ability {
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::ControllerSpellsCannotBeCountered(
                                    matching,
                                ),
                            ..
                        } if same_controller => !matching.is_disjoint(&types),
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(
                                    filter,
                                ),
                            ..
                        } if same_controller => match entry.kind() {
                            StackKind::CardSpell(obj) => {
                                evaluated.get(*obj).is_some_and(|view| {
                                    let aura_or_equip = view.has_type(CardType::Enchantment)
                                        && self
                                            .copiable_program(*obj)
                                            .and_then(Program::permanent)
                                            .is_some_and(|p| {
                                                matches!(
                                                    p.attachment,
                                                    Some(crate::attachment::AttachmentKind::Aura(_))
                                                )
                                            })
                                        || view.has_type(CardType::Artifact)
                                            && self
                                                .copiable_program(*obj)
                                                .and_then(Program::permanent)
                                                .is_some_and(|p| {
                                                    matches!(
                                                        p.attachment,
                                                        Some(
                                                            crate::attachment::AttachmentKind::Equipment
                                                        )
                                                    )
                                                });
                                    filter.matches_characteristics(
                                        view,
                                        aura_or_equip,
                                        source.entry_creature_type,
                                    )
                                })
                            }
                            StackKind::SpellCopy { .. } => filter.matches_card_types(&types),
                            _ => false,
                        },
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::AllSpellsAndAbilitiesCannotBeCountered,
                            ..
                        } => true,
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::AllSpellsCannotBeCounteredFiltered(
                                    filter,
                                ),
                            ..
                        } => match entry.kind() {
                            StackKind::CardSpell(obj) => {
                                evaluated.get(*obj).is_some_and(|view| {
                                    let aura_or_equip = view.has_type(CardType::Enchantment)
                                        && self
                                            .copiable_program(*obj)
                                            .and_then(Program::permanent)
                                            .is_some_and(|p| {
                                                matches!(
                                                    p.attachment,
                                                    Some(crate::attachment::AttachmentKind::Aura(_))
                                                )
                                            })
                                        || view.has_type(CardType::Artifact)
                                            && self
                                                .copiable_program(*obj)
                                                .and_then(Program::permanent)
                                                .is_some_and(|p| {
                                                    matches!(
                                                        p.attachment,
                                                        Some(
                                                            crate::attachment::AttachmentKind::Equipment
                                                        )
                                                    )
                                                });
                                    filter.matches_characteristics(
                                        view,
                                        aura_or_equip,
                                        source.entry_creature_type,
                                    )
                                })
                            }
                            StackKind::SpellCopy { .. } => filter.matches_card_types(&types),
                            _ => false,
                        },
                        crate::characteristics::StaticContinuousAbility::CostModifier {
                            modifier:
                                crate::characteristics::SpellCostModifier::HighManaValueProtected {
                                    minimum,
                                    ..
                                },
                            ..
                        } if same_controller => cast_value
                            .as_ref()
                            .is_some_and(|value| value >= &i64::from(minimum.get()).into()),
                        _ => false,
                    }
                })
        }))
    }

    fn stack_copiable_traits(&self, entry: StackEntryId) -> Option<CopiableSpellTraitsRef<'_>> {
        let entry = self
            .window
            .entries()
            .iter()
            .chain(self.window.resolving())
            .find(|value| value.id() == entry)?;
        if let Some(source) = self.window.spell_object(entry) {
            return self
                .copiable_program(source)
                .map(|program| CopiableSpellTraitsRef {
                    cannot_be_countered: program.cannot_be_countered,
                    cannot_be_countered_if: program.cannot_be_countered_if.as_deref(),
                    keywords: &program.printed_keywords,
                    names: &program.names,
                    supertypes: &program.supertypes,
                    card_types: &program.card_types,
                    creature_subtypes: &program.creature_subtypes,
                    spell_subtypes: &program.spell_subtypes,
                    artifact_subtypes: &program.artifact_subtypes,
                    enchantment_subtypes: &program.enchantment_subtypes,
                    triggered: &program.triggered,
                });
        }
        match entry.kind() {
            StackKind::CardSpell(_) => None,
            StackKind::SpellCopy { .. } => match self.payloads.get(&entry.id())? {
                StackPayload::Instructions(payload) => {
                    payload
                        .copiable_traits
                        .as_ref()
                        .map(|traits| CopiableSpellTraitsRef {
                            cannot_be_countered: traits.cannot_be_countered,
                            cannot_be_countered_if: traits.cannot_be_countered_if.as_deref(),
                            keywords: &traits.keywords,
                            names: &traits.names,
                            supertypes: &traits.supertypes,
                            card_types: &traits.card_types,
                            creature_subtypes: &traits.creature_subtypes,
                            spell_subtypes: &traits.spell_subtypes,
                            artifact_subtypes: &traits.artifact_subtypes,
                            enchantment_subtypes: &traits.enchantment_subtypes,
                            triggered: &traits.triggered,
                        })
                }
                StackPayload::Permanent => None,
            },
            StackKind::Speed
            | StackKind::Monarch
            | StackKind::DelayedCopy { .. }
            | StackKind::Emblem { .. }
            | StackKind::ActivatedAbility { .. }
            | StackKind::TriggeredAbility { .. } => None,
        }
    }
    pub fn execution_bindings(&self, entry: StackEntryId) -> Option<&ExecutionBindings> {
        match self.payloads.get(&entry)? {
            StackPayload::Instructions(payload) => Some(&payload.bindings),
            StackPayload::Permanent => None,
        }
    }
    /// Install only against the sole allocator's actual matching trigger entry.
    fn install_waiting_payload(
        &mut self,
        entry: StackEntryId,
        mut waiting: WaitingInstance,
        selected: Option<(ExecutableBody, Vec<modes::SelectedMode>)>,
    ) -> Result<(), EffectError> {
        let actual = self
            .window
            .entries()
            .iter()
            .find(|value| value.id() == entry)
            .or_else(|| self.window.resolving().filter(|value| value.id() == entry))
            .ok_or(EffectError::InconsistentProgram)?;
        let has_fixed_clauses = waiting
            .body
            .instructions
            .iter()
            .any(|op| matches!(op, Instruction::FixedTargetClause(_)));
        if actual.controller() != waiting.controller
            || !matches!(actual.kind(), StackKind::TriggeredAbility { source } if source == &waiting.source.object)
            || ((waiting.body.triggered_modes().is_some() || has_fixed_clauses)
                != selected.is_some())
            || (selected.is_none()
                && match waiting.body.target {
                    BodyTarget::None => !actual.targets().targets().is_empty(),
                    BodyTarget::MultiTarget(_) => false,
                    _ => {
                        let (minimum, maximum) = waiting
                            .body
                            .permanent_target_bounds()
                            .or_else(|| waiting.body.ordered_any_target_bounds())
                            .unwrap_or((1, 1));
                        !(minimum..=maximum).contains(&actual.targets().targets().len())
                    }
                })
        {
            return Err(EffectError::InconsistentProgram);
        }
        let mut target_controllers = BTreeMap::new();
        if matches!(
            waiting.body.instructions.as_slice(),
            [Instruction::MutatePlayer(spec)]
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
                )
        ) {
            let current = self.evaluated_characteristics()?;
            let mut players = BTreeSet::new();
            for bound in actual.targets().targets() {
                let choice = bound.choice();
                let TargetRef::Object(id) = choice.target else {
                    return Err(EffectError::IllegalTarget);
                };
                let controller = current
                    .get(id)
                    .and_then(|view| view.controller)
                    .ok_or(EffectError::IllegalTarget)?;
                if !players.insert(controller) {
                    return Err(EffectError::IllegalTarget);
                }
                target_controllers.insert(choice.id, controller);
            }
        }
        let chosen_modes = if let Some((body, modes)) = selected {
            waiting.body = body;
            modes
        } else {
            Vec::new()
        };
        self.capture_backup(&mut waiting)?;
        let waiting_id = waiting.id;
        let reflexive_context = self.pending_reflexive_context.remove(&waiting_id);
        let (body, trigger) = waiting.into_payload_parts();
        if let Some(x) = trigger
            .causes
            .members()
            .iter()
            .find_map(|member| match &member.related {
                crate::occurrence::TriggerRelated::ReflexiveTrigger { chosen_x, .. } => {
                    chosen_x.clone()
                }
                // CR 107.3i: If an object's enters-the-battlefield triggered ability refers to X,
                // it uses the value chosen for X when the spell that became that permanent was cast.
                crate::occurrence::TriggerRelated::ZoneChange { before, after }
                    if after.object.id() == trigger.source.object.id() =>
                {
                    before.spell_x.clone().or_else(|| {
                        self.characteristics
                            .cast_summaries
                            .get(&after.object.id())
                            .and_then(|s| s.chosen_x.clone())
                    })
                }
                crate::occurrence::TriggerRelated::TokenCreated { after, .. }
                    if after.object.id() == trigger.source.object.id() =>
                {
                    self.characteristics
                        .cast_summaries
                        .get(&after.object.id())
                        .and_then(|s| s.chosen_x.clone())
                }
                _ => None,
            })
            .or_else(|| {
                reflexive_context
                    .as_ref()
                    .and_then(|ctx| ctx.resolution_x.clone())
            })
            .or_else(|| self.triggers.take_turned_face_up_chosen_x(waiting_id))
        {
            self.window.set_chosen_x(entry, x)?;
        }
        match self.payloads.entry(entry) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(StackPayload::Instructions(Box::new(InstructionPayload {
                    met_mana_threshold: false,
                    target_controllers,
                    revealed_cost_card: None,
                    discarded_cost_card: None,
                    sacrificed_permanent_mana_value: None,
                    activated_ability: None,
                    myriad: None,
                    delayed_copy_action: None,
                    activated_as_loyalty: false,
                    activated_planeswalker_types: BTreeSet::new(),
                    spell_target_mana_value: None,
                    copied_mana_value: None,
                    departed_source_counters: BTreeMap::new(),
                    encore_source: None,
                    source_charge_count: None,
                    sacrificed_creature_power: None,
                    sacrificed_creature_toughness: None,
                    exiled_cost_creature: None,
                    discarded_cost_names: Vec::new(),
                    exiled_cost_objects: Vec::new(),
                    sacrificed_cost_objects: Vec::new(),
                    exiled_source_object: None,
                    spliced_cards: Vec::new(),
                    exiled_cost_mana_value: None,
                    exiled_activation_copy: None,
                    granting_damage_source: None,
                    sacrificed_creature_subtypes: BTreeSet::new(),
                    sacrificed_lki: None,
                    source_lki: None,
                    is_cycling_ability: false,
                    is_exhaust_ability: false,
                    cycling_draw_replaced: false,
                    is_activated_mana_ability: false,
                    tapped_source_for_mana: false,
                    produced_mana: BTreeMap::new(),
                    paid_creature_taps: 0,
                    paid_named_counters: None,
                    paid_energy: None,
                    cost_die_roll_result: trigger.causes.members().iter().find_map(|member| {
                        match &member.related {
                            crate::occurrence::TriggerRelated::DieRollResult(result) => {
                                Some(RulesInteger::from(i64::from(*result)))
                            }
                            _ => None,
                        }
                    }),
                    target_division: BTreeMap::new(),
                    splice_target_bodies: BTreeMap::new(),
                    modes: chosen_modes,
                    rebound_over_buyback: None,
                    exile_on_resolve: false,
                    exile_on_resolve_optional: None,
                    exile_if_graveyard: false,
                    exile_on_resolve_link: None,
                    slot_bindings: Vec::new(),
                    slot_clauses: Vec::new(),
                    slot_target_lki: BTreeMap::new(),
                    return_to_hand_on_resolve: false,
                    library_on_resolve: None,
                    shuffle_transformed_on_resolve: false,
                    cannot_be_countered_by_temp: false,
                    reflexive_context,
                    cascade: None,
                    copy_run: None,
                    pending_copy_targets: Vec::new(),
                    copiable_traits: None,
                    body,
                    bindings: ExecutionBindings {
                        trigger: Some(trigger),
                    },
                })));
                Ok(())
            }
            std::collections::btree_map::Entry::Occupied(_) => {
                Err(EffectError::InconsistentProgram)
            }
        }
    }
    /// Privileged native total; absent players have no inferred balance.
    /// Current-turn event facts for decks with conditional casting costs.
    pub fn cast_turn_history(&self) -> Option<&CastTurnHistory> {
        self.cast_history.as_ref()
    }
    /// Renowned battlefield incarnations (CR 702.112). The designation survives ability and counter removal.
    /// Current age counters by battlefield incarnation, absent at zero.
    pub fn age_counters(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.characteristics.age
    }
    /// The actual previous upkeep cut for each player in games containing echo.
    pub fn upkeep_cuts(&self) -> Option<&BTreeMap<SeatId, crate::object_identity::ControlEpoch>> {
        self.characteristics.upkeep_cuts.as_ref()
    }
    pub fn renowned_objects(&self) -> &BTreeSet<ObjectId> {
        &self.characteristics.renowned
    }

    /// Poison counter totals. An unlisted player has no poison counters.
    pub fn poisoned_players(&self) -> &BTreeMap<SeatId, RulesInteger> {
        &self.poison
    }
    /// A player's current number of poison counters.
    pub fn experience_counters(&self, player: SeatId) -> RulesInteger {
        self.characteristics
            .experience
            .get(&player)
            .cloned()
            .unwrap_or_else(|| 0.into())
    }
    pub fn poison_counters(&self, player: SeatId) -> RulesInteger {
        self.poison
            .get(&player)
            .cloned()
            .unwrap_or_else(|| 0.into())
    }
    /// Update a player's poison counter total and mirror it into `characteristics.player_counters`
    /// so static/world evaluators reading `CounterKind::Poison` stay in sync with `self.poison`.
    pub(super) fn set_poison_counters(&mut self, player: SeatId, after: RulesInteger) {
        if after.is_positive() {
            self.poison.insert(player, after.clone());
            self.characteristics
                .player_counters
                .entry(CounterKind::Poison)
                .or_default()
                .insert(player, after);
        } else {
            self.poison.remove(&player);
            if let Some(map) = self
                .characteristics
                .player_counters
                .get_mut(&CounterKind::Poison)
            {
                map.remove(&player);
            }
        }
    }
    pub(crate) fn take_end_turn_jump(&mut self) -> bool {
        std::mem::take(&mut self.ending_turn)
    }
    pub(crate) fn take_end_combat_phase_jump(&mut self) -> bool {
        std::mem::take(&mut self.ending_combat_phase)
    }
    pub fn life_total(&self, player: SeatId) -> Option<&RulesInteger> {
        self.life.get(player)
    }
    /// Number of currently active temporary rules tracked by this effect window.
    #[must_use]
    pub fn temporary_rules_count(&self) -> usize {
        self.temporary_rules.len()
    }
    /// External match-coordinator metadata: whether winning the current game also wins the match (`Snap Judgment`).
    #[must_use]
    pub fn match_winner_on_game_win(&self) -> bool {
        self.match_winner_on_game_win
    }
    /// Whether an APNAP waiting instance is a delayed sacrifice from a spell copy.
    pub fn waiting_delayed_copy_trigger(
        &self,
        instance: crate::occurrence::TriggerInstanceId,
    ) -> bool {
        self.triggers.delayed_copy_waiting().contains_key(&instance)
    }

    fn delay_spell_return_with_counters(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        objects: Vec<ObjectId>,
    ) -> Result<(), EffectError> {
        match entry.kind() {
            StackKind::CardSpell(id) => {
                let source = self
                    .rules_snapshot(None)?
                    .view()
                    .appearance(*id)
                    .ok_or(EffectError::InconsistentProgram)?;
                self.triggers
                    .delay_return_with_counters(source, entry.controller(), objects);
            }
            StackKind::SpellCopy { .. } => self.triggers.delay_copy_return_with_counters(
                entry.id(),
                entry.controller(),
                objects,
            ),
            _ => return Err(EffectError::InconsistentProgram),
        }
        Ok(())
    }

    /// Capture one next-end-step sacrifice trigger from a resolving physical spell or copy.
    pub(crate) fn delay_spell_sacrifice(
        &mut self,
        entry: StackEntryId,
        controller: SeatId,
        objects: Vec<ObjectId>,
    ) -> Result<(), EffectError> {
        let actual = self
            .window
            .resolving()
            .filter(|actual| actual.id() == entry && actual.controller() == controller)
            .ok_or(EffectError::WrongResolutionFrame)?;
        if objects.iter().copied().collect::<BTreeSet<_>>().len() != objects.len()
            || objects.iter().any(|id| {
                self.window
                    .cards()
                    .get(*id)
                    .is_none_or(|card| card.zone() != ObjectZone::Battlefield)
            })
        {
            return Err(EffectError::InconsistentProgram);
        }
        match actual.kind() {
            StackKind::CardSpell(id) => {
                let source = self
                    .rules_snapshot(None)?
                    .view()
                    .appearance(*id)
                    .ok_or(EffectError::InconsistentProgram)?;
                self.triggers
                    .delay_sacrifice(source, controller, crate::turn::Step::End, objects);
            }
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                let appearance = self
                    .rules_snapshot(None)?
                    .view()
                    .appearance(source.id())
                    .or_else(|| {
                        self.execution_bindings(entry)
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.source.clone())
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                self.triggers.delay_sacrifice(
                    appearance,
                    controller,
                    crate::turn::Step::End,
                    objects,
                );
            }
            StackKind::SpellCopy { .. } => self.triggers.delay_copy_sacrifice(
                entry,
                controller,
                crate::turn::Step::End,
                objects,
            ),
            _ => return Err(EffectError::InconsistentProgram),
        }
        Ok(())
    }

    /// The player entitled to inspect this exact face-down exile incarnation, if any.
    pub fn face_down_exile_viewer(&self, object: ObjectId) -> Option<SeatId> {
        if !self
            .window
            .cards()
            .get(object)
            .is_some_and(|card| card.zone() == ObjectZone::Exile)
        {
            return None;
        }
        if let Some(&viewer) = self.face_down_exile.get(&object) {
            return Some(viewer);
        }
        self.evaluated_characteristics().ok().and_then(|evaluated| {
            evaluated.objects.values().find_map(|source| {
                let linked = self
                    .characteristics
                    .linked_exiles
                    .get(&source.object)
                    .is_some_and(|ids| ids.contains(&object))
                    || source.imprinted_cards.contains(&object);
                (source.zone == ObjectZone::Battlefield
                    && linked
                    && source.has_battlefield_rule(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::LookAtSourceExiledCards,
                                ..
                            }
                        )
                    }))
                    .then(|| {
                        self.characteristics
                            .linked_exile_actors
                            .get(&object)
                            .copied()
                            .or(source.controller)
                    })
                    .flatten()
            })
        })
    }

    /// Mana spending flexibility granted to this player for the exact exiled card.
    /// The returned flag additionally permits paying colorless requirements with colored mana.
    pub fn flexible_exile_mana(&self, object: ObjectId, player: SeatId) -> Option<bool> {
        if self.window.cards().get(object)?.zone() != ObjectZone::Exile {
            return None;
        }
        if self.any_type_exile_cast.contains(&(object, player)) {
            return Some(true);
        }
        let mut found_any_color = false;
        for grant in &self.card_play_permissions {
            if self.card_play_permission_active(grant)
                && grant.zone == CardPlayZone::Exile
                && grant.object == object
                && grant.player == player
            {
                if grant.any_type {
                    return Some(true);
                }
                if grant.any_color {
                    found_any_color = true;
                }
            }
        }
        (found_any_color
            || self
                .temporary_any_color_exile_cast
                .contains(&(object, player)))
        .then_some(false)
    }
    /// Whether this exact card still has the temporary flashback permission.
    /// Timing, chosen cost and target legality are checked during announcement.
    pub fn has_granted_flashback(&self, object: ObjectId, player: SeatId) -> bool {
        (self.granted_flashback.contains(&object)
            || self.granted_flashback_costs.contains_key(&object))
            && self
                .window
                .cards()
                .get(object)
                .is_some_and(|card| card.zone() == ObjectZone::Graveyard(player))
    }

    pub(in crate::effects) fn alloc_play_permission_group(&mut self) -> u64 {
        let id = self.next_play_permission_group;
        self.next_play_permission_group = self.next_play_permission_group.saturating_add(1);
        id
    }

    pub(in crate::effects) fn grant_card_play_permission(&mut self, grant: CardPlayPermission) {
        if !self.card_play_permissions.contains(&grant) {
            self.card_play_permissions.push(grant);
        }
    }

    pub(in crate::effects) fn card_play_permission_active(
        &self,
        grant: &CardPlayPermission,
    ) -> bool {
        match &grant.duration {
            CardPlayDuration::DuringNextTurnWaiting(_) => false,
            CardPlayDuration::WhileCondition { source, condition } => self
                .eval_condition_expr_with_source(grant.player, None, condition, None, *source, None)
                .unwrap_or(false),
            _ => true,
        }
    }

    /// Whether this exact graveyard card has an ordinary-price cast permission for the player.
    pub fn may_cast_from_graveyard_by_permission(&self, object: ObjectId, player: SeatId) -> bool {
        self.window
            .cards()
            .get(object)
            .is_some_and(|card| CardPlayZone::Graveyard.allows(card.zone()))
            && self.card_play_permissions.iter().any(|grant| {
                self.card_play_permission_active(grant)
                    && grant.zone == CardPlayZone::Graveyard
                    && grant.object == object
                    && grant.player == player
            })
    }

    /// Alternative mana cost granted to `player` to cast `object` from exile (e.g. CR 701.66 Airbend).
    pub(super) fn exile_alt_cost_grant(
        &self,
        object: ObjectId,
        player: SeatId,
    ) -> Option<crate::mana::ManaCost> {
        if !self
            .window
            .cards()
            .get(object)
            .is_some_and(|card| card.zone() == ObjectZone::Exile)
        {
            return None;
        }
        self.card_play_permissions.iter().find_map(|grant| {
            (self.card_play_permission_active(grant)
                && grant.zone == CardPlayZone::Exile
                && grant.object == object
                && grant.player == player)
                .then(|| grant.alt_cost.clone())
                .flatten()
        })
    }

    fn graveyard_card_counts_as_named_for_resolving(
        &self,
        candidate: &crate::characteristics::ObjectCharacteristics,
        exact: crate::program::ExactNameKey,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> bool {
        let Some(entry) = self.window.resolving() else {
            return false;
        };
        let StackKind::CardSpell(source) = entry.kind() else {
            return false;
        };
        crate::characteristics::graveyard_card_counts_as_named(
            candidate,
            exact,
            evaluated.get(*source),
            &self.name_rules,
        )
    }

    /// Check active `CardPlayPermission` (non-exile) and `TemporaryRuleKind::ZoneCastPermission`
    /// grants for casting `object`. Returns `(zone_allowed, free, any_color, any_type, exile_on_gy, consumed_rule_idx)`.
    pub(super) fn temporary_zone_cast_grant(
        &self,
        object: ObjectId,
        player: SeatId,
        current: &EvaluatedCharacteristics,
        face: Option<&Program>,
        turn: Option<&TurnScheduler>,
    ) -> (bool, bool, bool, bool, bool, Option<usize>) {
        let Some(card) = self.window.cards().get(object) else {
            return (false, false, false, false, false, None);
        };
        let is_land = face.is_some_and(|p| p.has_type(CardType::Land));
        let mut zone_allowed = false;
        let mut free = false;
        let mut any_color = false;
        let mut any_type = false;
        let mut exile_on_gy = false;
        for grant in &self.card_play_permissions {
            if self.card_play_permission_active(grant)
                && grant.object == object
                && grant.player == player
                && grant.zone.allows(card.zone())
                && !(grant.cast_only && is_land)
            {
                zone_allowed = true;
                free |= grant.free && !is_land;
                any_color |= grant.any_color;
                any_type |= grant.any_type;
                exile_on_gy |= grant.exile_if_would_go_to_graveyard && !is_land;
            }
        }
        let mut consumed_idx = None;
        if let Some(view) = current.get(object) {
            for (idx, active) in self.temporary_rules.iter().enumerate() {
                if active.consumed || !active.resolved_players.contains(&player) {
                    continue;
                }
                let crate::program::TemporaryRuleKind::ZoneCastPermission {
                    zone,
                    filter,
                    cast_only,
                    free: rule_free,
                    any_color: rule_any_color,
                    once,
                    sorcery_only,
                    exile_if_would_go_to_graveyard: rule_exile_on_gy,
                    ..
                } = &active.rule
                else {
                    continue;
                };
                if *cast_only && is_land {
                    continue;
                }
                if *sorcery_only && validate_main_phase(&self.window, turn, player).is_err() {
                    continue;
                }
                let zone_ok = match zone {
                    crate::program::SourceZoneFilter::Hand => {
                        card.zone() == ObjectZone::Hand(player)
                    }
                    crate::program::SourceZoneFilter::Graveyard => {
                        self.in_own_or_shared_graveyard(card.zone(), player)
                    }
                    crate::program::SourceZoneFilter::HandOrGraveyard => {
                        card.zone() == ObjectZone::Hand(player)
                            || self.in_own_or_shared_graveyard(card.zone(), player)
                    }
                    crate::program::SourceZoneFilter::OpponentGraveyard => {
                        matches!(card.zone(), ObjectZone::Graveyard(owner) if owner != player)
                    }
                    crate::program::SourceZoneFilter::AnyGraveyard => {
                        matches!(card.zone(), ObjectZone::Graveyard(_))
                    }
                    crate::program::SourceZoneFilter::Exile => card.zone() == ObjectZone::Exile,
                    crate::program::SourceZoneFilter::Battlefield
                    | crate::program::SourceZoneFilter::AnyBattlefield => {
                        card.zone() == ObjectZone::Battlefield
                    }
                    crate::program::SourceZoneFilter::YourLibrary => {
                        card.zone() == ObjectZone::Library(player)
                    }
                    crate::program::SourceZoneFilter::OpponentExile => {
                        card.zone() == ObjectZone::Exile && card.owner() != player
                    }
                    crate::program::SourceZoneFilter::LinkedExile => {
                        card.zone() == ObjectZone::Exile
                            && active.source_object.is_some_and(|src| {
                                self.characteristics
                                    .linked_exiles
                                    .get(&src)
                                    .is_some_and(|list| list.contains(&object))
                                    || self
                                        .characteristics
                                        .imprinted_cards
                                        .get(&src)
                                        .is_some_and(|list| list.contains(&object))
                            })
                    }
                    crate::program::SourceZoneFilter::LastMoved => {
                        active.resolved_objects.contains(&object)
                            && matches!(
                                card.zone(),
                                ObjectZone::Exile
                                    | ObjectZone::Graveyard(_)
                                    | ObjectZone::Hand(_)
                                    | ObjectZone::Library(_)
                            )
                    }
                    crate::program::SourceZoneFilter::TargetPlayerHand => {
                        matches!(
                            active.target,
                            Some(TargetRef::Player(seat)) if card.zone() == ObjectZone::Hand(seat)
                        ) || self
                            .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                            .is_ok_and(|seat| card.zone() == ObjectZone::Hand(seat))
                    }
                    crate::program::SourceZoneFilter::TargetPlayerGraveyard => {
                        matches!(
                            active.target,
                            Some(TargetRef::Player(seat)) if card.zone() == ObjectZone::Graveyard(seat)
                        ) || self
                            .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                            .is_ok_and(|seat| card.zone() == ObjectZone::Graveyard(seat))
                    }
                    crate::program::SourceZoneFilter::OpponentHand => {
                        matches!(card.zone(), ObjectZone::Hand(owner) if owner != player)
                    }
                    crate::program::SourceZoneFilter::CommandZone => {
                        card.zone() == ObjectZone::Command && card.owner() == player
                    }
                    crate::program::SourceZoneFilter::OutsideTheGame => {
                        card.zone() == ObjectZone::OutsideTheGame(player)
                    }
                };
                if !zone_ok {
                    continue;
                }
                if filter.is_some_and(|f| {
                    !self.matches_object_filter(
                        f,
                        view,
                        active.controller,
                        None,
                        &BTreeSet::new(),
                        current,
                    )
                }) {
                    continue;
                }
                zone_allowed = true;
                free |= *rule_free && !is_land;
                any_color |= *rule_any_color;
                exile_on_gy |= *rule_exile_on_gy && !is_land;
                if *once && consumed_idx.is_none() {
                    consumed_idx = Some(idx);
                }
            }
        }
        (
            zone_allowed,
            free,
            any_color,
            any_type,
            exile_on_gy,
            consumed_idx,
        )
    }

    /// An unexpired free-cast permission constrained by its granting effect.
    pub fn may_cast_free_from_exile(&self, object: ObjectId, player: SeatId) -> bool {
        self.may_cast_free_face(object, player, self.copiable_program(object))
    }
    fn may_cast_free_face(&self, object: ObjectId, player: SeatId, face: Option<&Program>) -> bool {
        let Some(program) = face.filter(|p| !p.has_type(CardType::Land)) else {
            return false;
        };
        self.window
            .cards()
            .get(object)
            .is_some_and(|card| card.zone() == ObjectZone::Exile)
            && (self.free_exiled_cards.contains(&(object, player))
                || self.card_play_permissions.iter().any(|grant| {
                    self.card_play_permission_active(grant)
                        && grant.zone == CardPlayZone::Exile
                        && grant.object == object
                        && grant.player == player
                        && grant.free
                })
                || !self
                    .free_exile_types_for(object, player, Some(program))
                    .is_empty()
                || self
                    .free_exiled_noncreature_spells
                    .contains(&(object, player))
                    && !program.has_type(CardType::Creature))
    }
    /// Unused card types that can pay for an exact exiled spell under its granting effect.
    pub fn free_exile_types(&self, object: ObjectId, player: SeatId) -> Vec<CardType> {
        self.free_exile_types_for(object, player, self.copiable_program(object))
    }
    fn free_exile_types_for(
        &self,
        object: ObjectId,
        player: SeatId,
        face: Option<&Program>,
    ) -> Vec<CardType> {
        if self
            .window
            .cards()
            .get(object)
            .is_none_or(|card| card.zone() != ObjectZone::Exile)
        {
            return Vec::new();
        }
        let Some(program) = face.filter(|p| !p.has_type(CardType::Land)) else {
            return Vec::new();
        };
        let Some(cohort) = self
            .typed_exile_cohorts
            .values()
            .find(|c| c.player == player && c.cards.contains(&object))
        else {
            return Vec::new();
        };
        program
            .card_types
            .iter()
            .copied()
            .filter(|ty| !cohort.used.contains(ty))
            .collect()
    }
    /// Cast permission for an exact card exiled face down by this player.
    pub fn may_cast_from_face_down_exile(&self, object: ObjectId, player: SeatId) -> bool {
        self.face_down_exile_viewer(object) == Some(player)
            && self.may_cast_from_granted_exile(object, player)
    }
    /// Permission to cast a specific exiled spell with flexible mana.
    pub fn may_cast_from_granted_exile(&self, object: ObjectId, player: SeatId) -> bool {
        (self.any_type_exile_cast.contains(&(object, player))
            || self
                .temporary_any_color_exile_cast
                .contains(&(object, player)))
            && self
                .window
                .cards()
                .get(object)
                .is_some_and(|card| card.zone() == ObjectZone::Exile)
            && self
                .copiable_program(object)
                .is_some_and(|program| !program.has_type(CardType::Land))
    }
    /// Whether an exact exiled incarnation has an active play permission.
    pub fn may_play_from_exile(&self, object: ObjectId, player: SeatId) -> bool {
        self.play_exile_permission(object, player, true)
    }
    fn play_exile_permission(&self, object: ObjectId, player: SeatId, normal_face: bool) -> bool {
        let Some(card) = self
            .window
            .cards()
            .get(object)
            .filter(|card| card.zone() == ObjectZone::Exile && card.card_id().is_some())
        else {
            return false;
        };
        (normal_face
            && card.owner() == player
            && card.face_down().is_none()
            && self
                .copiable_program(object)
                .is_some_and(|program| program.cast_from_own_exile))
            || (normal_face && self.adventured.contains(&(object, player))
                || self.card_play_permissions.iter().any(|grant| {
                    self.card_play_permission_active(grant)
                        && grant.zone == CardPlayZone::Exile
                        && grant.object == object
                        && grant.player == player
                })
                || self
                    .exile_play_until_next
                    .values()
                    .any(|granted| *granted == (object, player)))
    }
    /// Metadata-only bookkeeping; this operation emits no gameplay append.
    pub(crate) fn begin_opening(&self, expected: u64) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() || !self.state_based_losses.is_empty() {
            return Err(EffectError::WrongPhase);
        }
        Ok(Self {
            revision,
            window: self.window.begin_opening(self.window.revision())?,
            ..self.clone()
        })
    }
    fn next_revision(&self, expected: u64) -> Result<u64, EffectError> {
        if expected != self.revision {
            return Err(StackWindowError::StaleRevision.into());
        }
        self.revision
            .checked_add(1)
            .ok_or(StackWindowError::RevisionExhausted.into())
    }
    pub fn prevention_shields(&self) -> impl Iterator<Item = &PreventionShield> {
        self.damage_state.shields()
    }
    pub fn prevention_shield(&self, id: PreventionShieldId) -> Option<&PreventionShield> {
        self.damage_state.shield(id)
    }
    pub fn damage_multipliers(&self) -> impl Iterator<Item = &DamageMultiplier> {
        self.damage_state.multipliers()
    }
    pub fn damage_multiplier(&self, id: DamageMultiplierId) -> Option<&DamageMultiplier> {
        self.damage_state.multiplier(id)
    }
    pub fn pending_damage(&self) -> Option<&ActiveDamageBatch> {
        match &self.pending_work {
            Some(PendingWork::Damage(work)) => Some(&work.batch),
            _ => None,
        }
    }
    pub fn mana(&self, player: SeatId, mana_type: ManaType) -> RulesInteger {
        if mana_type == ManaType::Colourless
            && self.floating_mana.infinite_colorless.contains(&player)
        {
            return RulesInteger::from(1_000_000);
        }
        self.mana
            .get(&(player, mana_type))
            .cloned()
            .unwrap_or_else(|| 0.into())
    }
    /// Printed definition of the other physical face, if this is a double-faced card or token.
    pub fn opposite_physical_face(&self, id: ObjectId) -> Option<&Program> {
        let card = self.window.cards().get(id)?;
        let front = card.front_program(&self.programs)?;
        let back = front.back_face()?;
        Some(if card.transformed() { front } else { back })
    }
    /// A transforming card's back face uses its front's mana value, except when copying another permanent.
    /// Modal double-faced back faces use their own face's mana value (CR 712.8f).
    pub fn permanent_mana_value(&self, id: ObjectId) -> Option<RulesInteger> {
        let permanent = self.window.cards().get(id)?;
        if permanent.zone() != ObjectZone::Battlefield {
            return None;
        }
        if permanent.face_down().is_some() {
            return Some(0.into());
        }
        if self.characteristics.copied_definition(id).is_none()
            && let Some(value) = permanent.melded_mana_value(&self.programs)
        {
            return Some(value);
        }
        if permanent.transformed()
            && self.characteristics.copied_definition(id).is_none()
            && let Some(front) = permanent.front_program(&self.programs)
            && front.modal_back.is_none()
        {
            if let Some(back) = front.back_face()
                && back.printed_mana_cost().is_some()
            {
                return Some(back.mana_value());
            }
            return Some(front.mana_value());
        }
        self.copiable_program(id).map(Program::mana_value)
    }

    /// Printed mana cost of a battlefield permanent (CR 702.48a). Face-down permanents
    /// and objects with no printed mana cost (lands, tokens without mana cost) have `{0}`.
    pub(super) fn permanent_mana_cost(&self, id: ObjectId) -> Option<ManaCost> {
        let permanent = self.window.cards().get(id)?;
        if permanent.zone() != ObjectZone::Battlefield {
            return None;
        }
        if permanent.face_down().is_some() {
            return Some(ManaCost::generic(0.into()));
        }
        self.copiable_program(id).map(|program| {
            program
                .printed_mana_cost()
                .cloned()
                .unwrap_or_else(|| ManaCost::generic(0.into()))
        })
    }
    /// The selected face-up copiable definition within the admitted partial
    /// Program language, before text changes and other later-layer effects.
    /// Includes represented printed names and supertypes. Missing physical
    /// incarnations return `None`; faces and other metadata outside Program
    /// remain unrepresented.
    pub fn copiable_program(&self, object: ObjectId) -> Option<&Program> {
        let physical = self.window.cards().get(object)?;
        self.characteristics
            .copiable_definition(physical, &self.programs)
            .map(|(program, _)| program)
    }

    /// Visible source face for a known object, with later copy and merge effects
    /// applied in timestamp order. The caller authorizes visibility independently.
    pub fn display_program(&self, object: ObjectId) -> Option<&Program> {
        let physical = self.window.cards().get(object)?;
        if physical.zone() == ObjectZone::Battlefield
            && physical.face_down().is_none()
            && let Some(face) = self.characteristics.displayed_copy_face(object)
        {
            return Some(face);
        }
        Some(physical.displayed_face(self.copiable_program(object)?))
    }

    /// The two public participant choices made by this permanent’s controller as it entered.
    pub fn chosen_entry_players(&self, source: ObjectId) -> Option<[SeatId; 2]> {
        self.characteristics
            .chosen_entry_players
            .get(&source)
            .copied()
    }

    fn valid_distinct_players(&self, [first, second]: [SeatId; 2]) -> bool {
        first != second
            && self.window.participants().contains(&first)
            && self.window.participants().contains(&second)
    }
    /// Physical face information for the status display of phased-out permanents.
    /// The caller applies viewer permissions to face-down objects before presenting names.
    pub fn phased_permanents(&self) -> impl Iterator<Item = (&GameObject, SeatId, &Program)> {
        let cards = self.window.cards();
        cards.physical_objects().filter_map(move |object| {
            Some((
                object,
                cards.phased_out_under(object.id())?,
                self.characteristics
                    .copiable_definition(object, &self.programs)?
                    .0,
            ))
        })
    }
    /// Printed face for a present or publicly revealed historical incarnation.
    pub fn printed_face<'a>(&'a self, object: &'a GameObject) -> Option<&'a Program> {
        object.base_program(&self.programs)
    }
    /// The origin's baseline definition, independently of battlefield copy effects.
    pub fn base_program(&self, object: ObjectId) -> Option<&Program> {
        self.window
            .cards()
            .get(object)?
            .base_program(&self.programs)
    }
    /// Copiable printed PT, including captured copy exceptions and star formulas,
    /// independently of current numeric values.
    pub fn copiable_power_toughness(
        &self,
        object: ObjectId,
    ) -> Option<crate::characteristics::PrintedPowerToughness> {
        self.copiable_program(object)?
            .permanent()?
            .printed_pt
            .clone()
    }
    /// A fresh, pure result for this exact physical/definition/effect cut.
    /// Batch consumers compute it once and perform lookups in the returned map.
    pub fn evaluated_characteristics(&self) -> Result<EvaluatedCharacteristics, EffectError> {
        self.evaluate_for_participants(self.window.participants())
    }
    /// Stored die roll results `(sides, value)` attached to `object`.
    #[must_use]
    pub fn stored_die_results(&self, object: ObjectId) -> &[(u16, u16)] {
        self.characteristics.stored_die_results(object)
    }
    /// Greatest number of stored die results on `object` sharing the same numeric value (0 if none).
    #[must_use]
    pub fn greatest_stored_die_result_mode(&self, object: ObjectId) -> usize {
        self.characteristics.greatest_stored_die_result_mode(object)
    }
    /// Entry-chosen freeform text (word, artist, watermark, etc.) stored for `object`.
    #[must_use]
    pub fn entry_chosen_text(&self, object: ObjectId) -> Option<&str> {
        self.characteristics.entry_chosen_text(object)
    }
    /// Read-only access to opt-in Tabletop Honor System physical/environmental state.
    #[must_use]
    pub fn tabletop_state(&self) -> &crate::characteristics::TabletopState {
        &self.characteristics.tabletop
    }
    /// Mutable access to opt-in Tabletop Honor System physical/environmental state.
    pub fn tabletop_state_mut(&mut self) -> &mut crate::characteristics::TabletopState {
        &mut self.characteristics.tabletop
    }
    /// Set the number of folds recorded on a folded permanent (e.g. Contortionist / Octo Opus).
    pub fn set_permanent_fold_count(&mut self, object: ObjectId, folds: u32) {
        self.characteristics
            .permanent_fold_counts
            .insert(object, folds);
    }
    /// Mark a mana value (`1..=9`) with a chip counter on a B-I-N-G-O permanent.
    pub fn mark_bingo_mana_value(&mut self, object: ObjectId, mana_value: u8) {
        if (1..=9).contains(&mana_value) {
            let entry = self
                .characteristics
                .bingo_marked_mana_values
                .entry(object)
                .or_insert(0);
            *entry |= 1u16 << (mana_value - 1);
        }
    }
    /// Number of cards revealed by `seat` during the current turn.
    #[must_use]
    pub fn cards_revealed_this_turn(&self, seat: SeatId) -> u32 {
        self.characteristics
            .cards_revealed_this_turn
            .get(&seat)
            .copied()
            .unwrap_or(0)
    }

    /// Snapshot CR 608.2h last-known information for a targeted object before or during resolution.
    pub(super) fn capture_target_lki(
        &self,
        id: ObjectId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<TargetLki> {
        let object = self.window.cards().get(id)?;
        let view = evaluated.get(id);
        let controller = view
            .and_then(|v| v.controller)
            .or_else(|| object.controller());
        let mana_value = self
            .copiable_program(id)
            .map(Program::mana_value)
            .unwrap_or_else(|| 0.into());
        let (power, toughness) = match view.and_then(|v| v.power_toughness.as_ref()) {
            Some(pt) => (
                Some(pt.derived.power.clone()),
                Some(pt.derived.toughness.clone()),
            ),
            None => (None, None),
        };
        let names = view
            .map(|v| v.current_names.clone())
            .or_else(|| self.copiable_program(id).map(|p| p.names.clone()));
        let has_non_keyword_abilities = view
            .is_some_and(crate::characteristics::ObjectCharacteristics::has_non_keyword_abilities);
        Some(TargetLki {
            owner: object.owner(),
            controller,
            mana_value,
            power,
            toughness,
            names,
            has_non_keyword_abilities,
        })
    }

    fn evaluate_for_participants(
        &self,
        participants: &[SeatId],
    ) -> Result<EvaluatedCharacteristics, EffectError> {
        let active_plane_ids: Vec<ObjectId> = self
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        let has_temp_hand_size_rule = self.temporary_rules.iter().any(|active| {
            !active.consumed
                && matches!(
                    &active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic {
                        ability,
                        condition: None,
                        one_shot: false,
                        players: None,
                        choose_damage_source: false,
                    } if matches!(
                        ability.as_ref(),
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize
                                | crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                            ..
                        } | crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::ModifyMaxHandSize { .. },
                            ..
                        }
                    )
                )
        });
        let state_cow: std::borrow::Cow<'_, crate::characteristics::CharacteristicState> =
            if has_temp_hand_size_rule {
                let mut cloned = (*self.characteristics).clone();
                cloned.temp_no_max_hand_size_players.clear();
                cloned.temp_max_hand_size_deltas.clear();
                for active in &self.temporary_rules {
                    if active.consumed {
                        continue;
                    }
                    let duration_live = match active.duration {
                        crate::characteristics::ResolvedDuration::WhileSourceOnBattlefield {
                            source,
                        } => self.window.cards().get(source).is_some_and(|card| {
                            card.zone() == ObjectZone::Battlefield
                                && self.window.cards().phased_out_under(source).is_none()
                        }),
                        crate::characteristics::ResolvedDuration::WhileSourceTapped { source } => {
                            self.window.cards().get(source).is_some_and(|card| {
                                card.zone() == ObjectZone::Battlefield
                                    && self.window.cards().phased_out_under(source).is_none()
                                    && card.tapped() == Some(true)
                            })
                        }
                        crate::characteristics::ResolvedDuration::WhileSourceControlledAndTapped {
                            source,
                            controller,
                            epoch,
                        } => self.window.cards().get(source).is_some_and(|card| {
                            card.zone() == ObjectZone::Battlefield
                                && self.window.cards().phased_out_under(source).is_none()
                                && card.control_epoch() == Some(epoch)
                                && card.controller() == Some(controller)
                                && card.tapped() == Some(true)
                        }),
                        _ => true,
                    };
                    if !duration_live {
                        continue;
                    }
                    if let crate::program::TemporaryRuleKind::TemporaryStatic {
                        ability,
                        condition: None,
                        one_shot: false,
                        players: None,
                        choose_damage_source: false,
                    } = &active.rule
                    {
                        match ability.as_ref() {
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                                ..
                            } => {
                                cloned
                                    .temp_no_max_hand_size_players
                                    .insert(active.controller);
                            }
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule:
                                    crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                                ..
                            } => {
                                cloned
                                    .temp_no_max_hand_size_players
                                    .extend(participants.iter().copied());
                            }
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::ModifyMaxHandSize {
                                        player: rel,
                                        delta,
                                    },
                                ..
                            } => {
                                for &seat in participants {
                                    let applies = match rel {
                                        crate::program::PlayerRelation::Controller => {
                                            seat == active.controller
                                        }
                                        crate::program::PlayerRelation::Opponent => {
                                            seat != active.controller
                                        }
                                        crate::program::PlayerRelation::AnyParticipant => true,
                                    };
                                    if applies {
                                        let entry = cloned
                                            .temp_max_hand_size_deltas
                                            .entry(seat)
                                            .or_insert(0);
                                        *entry = entry.saturating_add(i32::from(*delta));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                std::borrow::Cow::Owned(cloned)
            } else {
                std::borrow::Cow::Borrowed(&self.characteristics)
            };
        let mut evaluated = evaluate(CharacteristicWorld {
            active_player: self.window.active_player(),
            active_planes: &active_plane_ids,
            step: self.current_step,
            participants,
            life: Some(&self.life),
            entry_creature_types: &self.entry_creature_type_choices,
            mana: &self.mana,
            combat: self.combat.as_ref(),
            cards: self.window.cards(),
            programs: &self.programs,
            state: state_cow.as_ref(),
            vocabulary: &self.creature_vocabulary,
            name_rules: &self.name_rules,
        })?;
        for active in &self.temporary_rules {
            if active.consumed {
                continue;
            }
            let duration_live = match active.duration {
                crate::characteristics::ResolvedDuration::WhileSourceOnBattlefield { source } => {
                    self.window.cards().get(source).is_some_and(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && self.window.cards().phased_out_under(source).is_none()
                    })
                }
                crate::characteristics::ResolvedDuration::WhileSourceTapped { source } => {
                    self.window.cards().get(source).is_some_and(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && self.window.cards().phased_out_under(source).is_none()
                            && card.tapped() == Some(true)
                    })
                }
                crate::characteristics::ResolvedDuration::WhileSourceControlledAndTapped {
                    source,
                    controller,
                    epoch,
                } => self.window.cards().get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && self.window.cards().phased_out_under(source).is_none()
                        && card.control_epoch() == Some(epoch)
                        && card.controller() == Some(controller)
                        && card.tapped() == Some(true)
                }),
                _ => true,
            };
            if !duration_live {
                continue;
            }
            if let crate::program::TemporaryRuleKind::TemporaryStatic {
                ability,
                condition: None,
                one_shot: false,
                players: None,
                choose_damage_source: false,
            } = &active.rule
                && let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::AdditionalTrigger(mult),
                    ..
                } = ability.as_ref()
            {
                for &obj_id in &active.resolved_objects {
                    evaluated
                        .temporary_object_trigger_multipliers
                        .push((obj_id, (**mult).clone()));
                }
                continue;
            }
            if let crate::program::TemporaryRuleKind::PlayerGrantKeyword { keywords, .. } =
                &active.rule
            {
                for &player in &active.resolved_players {
                    evaluated
                        .player_granted_keywords
                        .entry(player)
                        .or_default()
                        .extend(keywords.iter().copied());
                }
            } else if let crate::program::TemporaryRuleKind::IgnoreShroudForPlayer {
                hexproof,
                shroud,
                ..
            } = &active.rule
            {
                for &obj_id in &active.resolved_objects {
                    if let Some(obj) = evaluated.objects.get_mut(&obj_id) {
                        for &player in &active.resolved_players {
                            if *shroud {
                                obj.shroud_ignored_by.insert(player);
                            }
                            if *hexproof {
                                obj.hexproof_ignored_by.insert(player);
                            }
                        }
                    }
                }
            }
        }
        Ok(evaluated)
    }
    pub fn current_characteristics(
        &self,
        object: ObjectId,
    ) -> Result<Option<ObjectCharacteristics>, EffectError> {
        let mut evaluated = self.evaluated_characteristics()?;
        Ok(evaluated.objects.remove(&object))
    }
    /// A noncreature permanent has no current PT even when it has a literal pair.
    /// Current numeric PT in any represented zone (CR 208.3).
    ///
    /// # Errors
    /// Propagates an inconsistent supplied-world characteristic failure.
    pub fn power_toughness(
        &self,
        object: ObjectId,
    ) -> Result<Option<PowerToughnessEvaluation>, EffectError> {
        Ok(self
            .current_characteristics(object)?
            .and_then(|value| value.power_toughness))
    }
    /// Whether this exact printed or copied ability instance spent its exhaust activation.
    pub fn ability_exhausted(&self, source: ObjectId, ability: ActivatedAbilityId) -> bool {
        let stamp = self
            .characteristics
            .copied_definition(source)
            .map(|(_, stamp)| stamp);
        self.characteristics.exhausted.contains(&(
            source,
            stamp,
            ability,
            crate::characteristics::ActivationOriginPath::direct(ability, None),
        ))
    }
    /// Whether this inherited instance on the recipient spent its exhaust activation.
    pub fn inherited_ability_exhausted(
        &self,
        source: ObjectId,
        terms: &crate::characteristics::ActivationTerms,
    ) -> bool {
        let stamp = self
            .characteristics
            .copied_definition(source)
            .map(|(_, stamp)| stamp);
        self.characteristics.exhausted.contains(&(
            source,
            stamp,
            ActivatedAbilityId(0),
            terms.origin.clone(),
        ))
    }
    /// Physical counters, independent of derived type or power/toughness.
    pub fn power_toughness_counters(&self, object: ObjectId) -> Option<PowerToughnessCounters> {
        self.window
            .cards()
            .get(object)
            .filter(|card| card.zone() == ObjectZone::Battlefield)?;
        Some(self.characteristics.counters(object))
    }
    /// Physical counter count of any `CounterKind` on `object`.
    pub fn permanent_counter_count(&self, object: ObjectId, kind: CounterKind) -> RulesInteger {
        self.characteristics.permanent_counter_count(object, kind)
    }
    /// Current unlocked Room doors `(left, right)` on a battlefield permanent, if any.
    pub fn room_doors(&self, object: ObjectId) -> Option<(bool, bool)> {
        self.window
            .cards()
            .get(object)
            .filter(|card| card.zone() == ObjectZone::Battlefield)?;
        self.characteristics
            .unlocked_doors
            .get(&object)
            .map(|doors| (doors.left, doors.right))
    }
    /// Seed initial counters on a battlefield permanent before gameplay begins.
    pub(crate) fn seed_permanent_counter(
        &mut self,
        object: ObjectId,
        kind: CounterKind,
        count: RulesInteger,
    ) -> Result<(), EffectError> {
        let Some(card) = self.window.cards().get(object) else {
            return Err(EffectError::UnknownObject);
        };
        if card.zone() != ObjectZone::Battlefield {
            return Err(EffectError::InvalidSetup);
        }
        if !count.is_positive() {
            return Ok(());
        }
        match kind {
            CounterKind::PlusOne => {
                self.characteristics.add_pt_counters(object, true, &count);
            }
            CounterKind::MinusOne => {
                self.characteristics.add_pt_counters(object, false, &count);
            }
            other => {
                let Some(map) = self.characteristics.named_permanent_counters_mut(other) else {
                    return Err(EffectError::InvalidSetup);
                };
                let entry = map.entry(object).or_insert_with(|| RulesInteger::from(0));
                *entry = entry.plus(&count);
                self.characteristics.refresh_keyword_counter_grant(
                    StackEntryId::entry_replacement_creator(),
                    object,
                    other,
                )?;
            }
        }
        Ok(())
    }
    /// Seed initial tapped state on a battlefield permanent before gameplay begins.
    pub(crate) fn seed_permanent_tapped(
        &mut self,
        object: ObjectId,
        tapped: bool,
    ) -> Result<(), EffectError> {
        self.window.seed_tapped(object, tapped)?;
        Ok(())
    }
    /// Seed initial face-down orientation on a permanent before gameplay begins.
    pub(crate) fn seed_permanent_face_down(
        &mut self,
        object: ObjectId,
        kind: Option<crate::face_down::FaceDownKind>,
    ) -> Result<(), EffectError> {
        self.window.seed_face_down(object, kind)?;
        Ok(())
    }
    /// Seed continuous control since turn start for all battlefield permanents controlled by `controller`.
    pub(crate) fn seed_turn_start_control(
        &mut self,
        controller: SeatId,
    ) -> Result<(), EffectError> {
        self.window.seed_turn_start_control(controller)?;
        Ok(())
    }
    /// Creatures dealt positive damage with deathtouch since the last SBA check.
    pub fn deathtouch_damage(&self) -> &BTreeSet<ObjectId> {
        &self.deathtouch_damage
    }
    /// Unused regeneration shields on exact permanent incarnations through this turn's cleanup.
    pub fn regeneration_shields(&self) -> &BTreeMap<ObjectId, BTreeSet<(StackEntryId, usize)>> {
        &self.regeneration_shields
    }
    /// Last battlefield appearances still needed by pending damage abilities.
    pub fn departed_damage_sources(
        &self,
    ) -> &BTreeMap<ObjectId, crate::damage::DepartedDamageSource> {
        &self.departed_damage_sources
    }
    /// Physical marks remain on a permanent through same-incarnation type loss.
    pub fn battlefield_marked_damage(&self, object: ObjectId) -> Option<RulesInteger> {
        self.window
            .cards()
            .get(object)
            .filter(|card| card.zone() == ObjectZone::Battlefield)?;
        Some(
            self.damage
                .get(&object)
                .cloned()
                .unwrap_or_else(|| 0.into()),
        )
    }
    /// Un-set fractional ½-damage remainder marked on a battlefield permanent.
    pub fn battlefield_marked_half_damage(&self, object: ObjectId) -> bool {
        self.damage_half.get(&object).copied().unwrap_or(false)
    }
    /// Un-set exact `π`-damage units marked on a battlefield permanent.
    pub fn battlefield_marked_pi_damage(&self, object: ObjectId) -> u32 {
        self.damage_pi.get(&object).copied().unwrap_or(0)
    }
    /// Mark `source`'s ransom as paid, expiring any `UntilSourceLeavesOrRansomPaid` effect.
    pub fn mark_ransom_paid(&mut self, source: ObjectId) {
        self.characteristics.mark_ransom_paid(source);
    }
    /// Check whether half-damage prevention shields may apply to `recipient` for `kind`.
    pub(crate) fn is_half_damage_preventable(
        &self,
        evaluated: &EvaluatedCharacteristics,
        source: Option<&crate::damage::DamageSource>,
        recipient: DamageRecipient,
        kind: crate::damage::DamageKind,
    ) -> bool {
        if self.damage_state.prevention_disallowed_this_turn {
            return false;
        }
        if let Some(src) = source
            && self
                .damage_source_keywords(evaluated, src)
                .is_some_and(|kw| kw.contains(&KeywordAbility::DamageCannotBePrevented))
        {
            return false;
        }
        let static_no_prevent = evaluated.objects.values().any(|p| {
            p.zone == ObjectZone::Battlefield
                && p.printed_text
                    .continuous
                    .iter()
                    .chain(&p.printed_text.additional_battlefield_abilities)
                    .any(|ab| {
                        (p.abilities.continuous == Some(ab.id())
                            || p.abilities
                                .additional_battlefield_abilities
                                .contains(&ab.id()))
                            && (matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::DamageRule {
                                    rule: crate::characteristics::StaticDamageRule::DamageCannotBePrevented,
                                    ..
                                }
                            ) || (kind == crate::damage::DamageKind::Combat
                                && matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::DamageRule {
                                        rule: crate::characteristics::StaticDamageRule::CombatDamageCannotBePrevented {
                                            controlled_creatures_only: false,
                                        },
                                        ..
                                    }
                                )))
                    })
        });
        if static_no_prevent {
            return false;
        }
        let rec_obj = match recipient {
            DamageRecipient::Creature(id)
            | DamageRecipient::Planeswalker(id)
            | DamageRecipient::Battle(id) => Some(id),
            DamageRecipient::Player(_) => None,
        };
        if let Some(id) = rec_obj
            && self.temporary_rules.iter().any(|active| {
                active.resolved_objects.contains(&id)
                    && matches!(
                        self.active_temporary_static(active, evaluated),
                        Some(crate::characteristics::StaticContinuousAbility::DamageRule {
                            rule: crate::characteristics::StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(_),
                            ..
                        })
                    )
            })
        {
            return false;
        }
        true
    }
    /// Remaining half-unit damage prevention shield on a battlefield permanent.
    pub fn battlefield_half_prevention_shield(&self, object: ObjectId) -> RulesInteger {
        let mut total = RulesInteger::from(0);
        for shield in &self.half_prevention_shields {
            let matches_obj = matches!(
                shield.recipient,
                DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id)
                    if id == object
            );
            if matches_obj && shield.remaining_halves.is_positive() {
                total = total.plus(&shield.remaining_halves);
            }
        }
        total
    }
    /// Deduct active half-unit damage prevention shields for `recipient` & `kind` from `halves`.
    pub(crate) fn apply_half_prevention_shields(
        &mut self,
        recipient: DamageRecipient,
        kind: crate::damage::DamageKind,
        mut halves: RulesInteger,
    ) -> RulesInteger {
        if !halves.is_positive() || self.half_prevention_shields.is_empty() {
            return halves;
        }
        for shield in &mut self.half_prevention_shields {
            if !halves.is_positive() {
                break;
            }
            if shield.recipient != recipient || !shield.remaining_halves.is_positive() {
                continue;
            }
            if shield.combat_only && kind != crate::damage::DamageKind::Combat {
                continue;
            }
            let prevented = halves.clone().min(shield.remaining_halves.clone());
            halves = halves.minus(&prevented);
            shield.remaining_halves = shield.remaining_halves.minus(&prevented);
        }
        self.half_prevention_shields
            .retain(|s| s.remaining_halves.is_positive());
        halves
    }
    /// Apply an exact `½`-damage remainder to `recipient`, combining two halves into `+1` whole damage.
    pub(crate) fn apply_half_damage_remainder(&mut self, recipient: DamageRecipient) {
        match recipient {
            DamageRecipient::Player(p) => {
                self.life.adjust_half_units(p, &(-1).into());
            }
            DamageRecipient::Creature(id) => {
                let cur_whole = self.damage.get(&id).cloned().unwrap_or_else(|| 0.into());
                let cur_half = i64::from(self.damage_half.get(&id).copied().unwrap_or(false));
                let total_halves = cur_whole
                    .times(&2.into())
                    .plus(&cur_half.into())
                    .plus(&1.into());
                let (new_whole, new_half) = total_halves.div_rem_euclid_two();
                self.damage.insert(id, new_whole);
                if new_half {
                    self.damage_half.insert(id, true);
                } else {
                    self.damage_half.remove(&id);
                }
            }
            DamageRecipient::Planeswalker(id) | DamageRecipient::Battle(id) => {
                let already_half = self.damage_half.get(&id).copied().unwrap_or(false);
                if already_half {
                    self.damage_half.remove(&id);
                    let map = if matches!(recipient, DamageRecipient::Planeswalker(_)) {
                        &mut self.characteristics.loyalty
                    } else {
                        &mut self.characteristics.defense
                    };
                    let cur = map.get(&id).cloned().unwrap_or_else(|| 0.into());
                    let next_cnt = cur.minus(&1.into()).max(0.into());
                    if next_cnt.is_positive() {
                        map.insert(id, next_cnt);
                    } else {
                        map.remove(&id);
                    }
                } else {
                    self.damage_half.insert(id, true);
                }
            }
        }
    }
    /// Un-set fractional ½-life remainder for `player`.
    pub fn player_half_life(&self, player: SeatId) -> bool {
        self.life.half_life(player)
    }
    /// Un-set fractional ½-mana remainder of `mana_type` in `player`'s mana pool.
    pub fn player_half_mana(&self, player: SeatId, mana_type: ManaType) -> bool {
        self.floating_mana
            .half_mana
            .get(&(player, mana_type))
            .is_some_and(RulesInteger::is_positive)
    }
    pub fn continuous_effect(&self, id: ContinuousEffectId) -> Option<&ResolvedContinuousEffect> {
        self.characteristics.effect(id)
    }
    /// Current battlefield creature and its physical marked damage.
    ///
    /// # Errors
    /// Propagates an inconsistent supplied-world characteristic failure.
    pub fn creature(&self, object: ObjectId) -> Result<Option<CreatureView>, EffectError> {
        Ok(self
            .current_characteristics(object)?
            .filter(|current| current.zone == ObjectZone::Battlefield && current.is_creature())
            .and_then(|current| current.power_toughness)
            .map(|evaluation| CreatureView {
                object,
                power: evaluation.derived.power,
                toughness: evaluation.derived.toughness,
                damage: self
                    .damage
                    .get(&object)
                    .cloned()
                    .unwrap_or_else(|| 0.into()),
            }))
    }
    /// Used direct-fixture adapter over the shared resumable checks engine.
    /// A genuine owner arrangement requires begin_checks/resume_rule; this
    /// adapter never chooses a graveyard order on a player's behalf.
    /// Receipt-dropping convenience for direct fixtures; root consumes begin_checks instead.
    pub fn settle_checks(&self, expected: u64) -> Result<Self, EffectError> {
        match self.begin_checks(expected)?.into_parts() {
            (state, RuleResult::Complete { .. }, _) => Ok(state),
            (_, RuleResult::Pending { .. }, _) => Err(CheckError::ChoiceRequired.into()),
        }
    }
    /// Adjudicated life and empty-draw losses. Multiplayer departure cleanup is not yet
    /// implemented; callers must stop before granting priority on this boundary.
    pub fn state_based_losses(&self) -> &BTreeSet<SeatId> {
        &self.state_based_losses
    }
    pub(crate) fn draw_cards(
        &self,
        expected: u64,
        player: SeatId,
        amount: RulesInteger,
    ) -> Result<RulesTransition<Self, DrawJournal>, EffectError> {
        let origin = if self.window.phase() == WindowPhase::Opening {
            DrawOrigin::Opening
        } else {
            DrawOrigin::MechanismUnit
        };
        self.draw_cards_with_origin(expected, player, amount, origin)
    }
    pub(crate) fn draw_cards_with_origin(
        &self,
        expected: u64,
        player: SeatId,
        amount: RulesInteger,
        origin: DrawOrigin,
    ) -> Result<RulesTransition<Self, DrawJournal>, EffectError> {
        let (next, outcome, append) = self
            .progress_direct_draw(expected, player, amount, origin)?
            .into_parts();
        Ok(RulesTransition::new(
            next,
            outcome.map_err(|frame| frame.required_choice_error())?,
            append,
        ))
    }
    pub(crate) fn progress_direct_draw(
        &self,
        expected: u64,
        player: SeatId,
        amount: RulesInteger,
        origin: DrawOrigin,
    ) -> Result<RulesTransition<Self, Result<DrawJournal, EffectDecision>>, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        let mut next = Self {
            revision,
            ..self.clone()
        };
        let mut append = RulesJournal::default();
        let journal = next.draw_with_replacements(player, amount, origin, &mut append)?;
        if journal.is_ok() {
            next.draw_replacement = None;
        }
        Ok(RulesTransition::new(next, journal, append))
    }
    /// Native turn lifecycle, never an ordinary player action. Pending work and
    /// open stack/priority rounds cannot be replaced by an arbitrary next step.
    pub(crate) fn enter_turn_step(
        &self,
        expected: u64,
        active: SeatId,
        priority: bool,
        empty_mana: bool,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        let window = self
            .window
            .enter_turn_step(self.window.revision(), active, priority)?;
        let mut next = Self {
            revision,
            window,
            ..self.clone()
        };
        if empty_mana {
            let retained = self.retained_mana_types(&self.evaluated_characteristics()?);
            next.expire_step_mana(&retained);
        }
        Ok(RulesTransition::new(next, (), RulesJournal::default()))
    }
    /// Actual controller-turn start, separately from untapping. The root calls
    /// this only at an established turn start, including the opening handoff.
    /// Synchronize the scheduler-owned step for effects that offer a cast while resolving.
    pub(crate) fn set_calendar_position(&mut self, position: crate::turn::TurnPosition) {
        self.current_step = Some(position.step);
        self.current_turn_number = position.number;
    }

    /// Metadata-only bookkeeping; this operation emits no gameplay append.
    pub(crate) fn record_turn_start(&self, expected: u64) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        let mut next = Self {
            revision,
            window: self.window.record_turn_start(self.window.revision())?,
            ..self.clone()
        };
        let active = next.window.active_player();
        *next
            .characteristics
            .turns_started_by_seat
            .entry(active)
            .or_insert(0) += 1;
        for seat in next.window.participants().iter().copied() {
            if let Some(total) = next.life.get(seat) {
                next.state_tracks.set(
                    crate::toolbox::StateTrackKey::Player(seat, "life_at_turn_start".to_owned()),
                    crate::toolbox::StateTrackValue::Int(total.clone()),
                );
            }
        }
        next.attack_directions.retain(|(controller, _)| {
            *controller != active && !next.skipped_turns.contains(controller)
        });
        next.triggers
            .expire_attack_triggers(active, &next.skipped_turns);
        next.triggers.reset_once_each_turn();
        next.required_planeswalker_attacks = next
            .next_turn_attack_targets
            .remove(&active)
            .unwrap_or_default();
        next.next_turn_attack_targets
            .retain(|player, _| !next.skipped_turns.contains(player));
        next.characteristics.loyalty_used.clear();
        next.characteristics.loyalty_activators.clear();
        next.characteristics.extra_loyalty_activations.clear();
        next.characteristics
            .extra_loyalty_activations_for_object
            .clear();
        next.characteristics.extra_loyalty_used.clear();
        next.cards_drawn_this_turn.clear();
        next.extra_draws_this_turn.clear();
        next.encore_attack_targets.clear();
        next.characteristics.life_lost_this_turn.clear();
        next.characteristics.life_gained_this_turn.clear();
        next.characteristics.spells_cast_this_turn.clear();
        next.characteristics.attacked_this_turn_players.clear();
        next.characteristics.creatures_entered_this_turn.clear();
        next.characteristics
            .permanents_left_battlefield_this_turn
            .clear();
        next.characteristics.cards_discarded_this_turn.clear();
        next.characteristics.cards_cycled_this_turn.clear();
        next.characteristics.permanents_sacrificed_this_turn.clear();
        next.characteristics.cards_drawn_this_turn_counts.clear();
        next.characteristics.descended_this_turn.clear();
        next.characteristics.committed_crime_this_turn.clear();
        next.characteristics.crimes_committed_this_turn.clear();
        next.characteristics.elemental_bends_this_turn.clear();
        next.characteristics.entered_types_this_turn.clear();
        next.characteristics.permanents_entered_this_turn.clear();
        next.characteristics
            .nontoken_permanents_entered_this_turn
            .clear();
        next.characteristics.cast_spell_types_this_turn.clear();
        next.characteristics
            .noncreature_spells_cast_this_turn
            .clear();
        next.characteristics.spells_cast_from_hand_this_turn.clear();
        next.characteristics.lands_played_this_turn.clear();
        next.characteristics.cards_left_graveyard_this_turn.clear();
        next.characteristics
            .cards_left_graveyard_records_this_turn
            .clear();
        next.characteristics
            .nonland_permanents_left_battlefield_this_turn
            .clear();
        next.characteristics.any_spell_warped_this_turn = false;
        next.characteristics.creatures_died_this_turn_count = 0;
        next.characteristics
            .controlled_creatures_died_this_turn
            .clear();
        next.characteristics.tokens_created_this_turn.clear();
        next.characteristics.attacking_creatures_this_turn.clear();
        next.characteristics.attacked_objects_this_turn.clear();
        next.characteristics.exerted_objects_this_turn.clear();
        next.characteristics.blocked_objects_this_turn.clear();
        next.characteristics.entered_objects_this_turn.clear();
        next.characteristics.died_this_turn.clear();
        next.characteristics.put_into_gy_this_turn.clear();
        next.characteristics
            .put_into_gy_from_library_this_turn
            .clear();
        next.characteristics.activated_sources_this_turn.clear();
        next.characteristics
            .ability_resolutions_by_source_this_turn
            .clear();
        next.characteristics.players_dealt_damage_this_turn.clear();
        next.characteristics.eot_chosen_artists.clear();
        next.characteristics.eot_artist_overrides.clear();
        next.characteristics.eot_named_card_copy_overrides.clear();
        next.characteristics.eot_expansion_symbol_overrides.clear();
        next.characteristics.eot_log_groups.clear();
        next.characteristics.floating_tap_symbols.clear();
        next.characteristics.aggressive_only_next_combat = false;
        next.characteristics.current_combat_aggressive_only = false;
        next.characteristics
            .players_dealt_combat_damage_this_turn
            .clear();
        next.characteristics
            .players_dealt_noncombat_damage_this_turn
            .clear();
        next.characteristics.object_damage_taken_this_turn.clear();
        if let Some(pairs) = &mut next.characteristics.creature_damage_pairs {
            pairs.clear();
        }
        // Return any battlefield permanents that were simultaneously in Hand until end of turn
        // (`Masterful Ninja`) back to their owner's hand before clearing turn state.
        let sim_return_to_hand: Vec<(ObjectId, ObjectDestination)> = next
            .characteristics
            .ext
            .simultaneous_zones
            .iter()
            .filter(|(oid, zones)| {
                zones.contains(&crate::program::ZoneKind::Hand)
                    && next
                        .window
                        .cards()
                        .get(**oid)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
            })
            .map(|(oid, _)| (*oid, ObjectDestination::Hand))
            .collect();
        if !sim_return_to_hand.is_empty() {
            let _ = next.move_zone_op_batch(&sim_return_to_hand);
        }
        next.characteristics.clear_extra_turn_history();
        next.window.reset_turn_stack_peak();
        for card in next.window.cards().iter() {
            if card.zone() == ObjectZone::Battlefield && card.tapped() == Some(false) {
                next.characteristics.started_turn_untapped.insert(card.id());
            }
        }
        if let Some(ordinals) = next.spell_ordinals.as_mut() {
            ordinals.clear();
        }
        if let Some(positions) = next.spell_cast_positions.as_mut() {
            *positions = SpellCastPositions::default();
        }
        next.creatures_died_this_turn = 0.into();
        next.additional_combats = 0;
        next.additional_combats_no_main = 0;
        next.additional_steps.clear();
        next.additional_step_after_phase = false;
        next.additional_step_resume = None;
        if let Some(defenders) = next.departed_attack_defenders.as_mut() {
            defenders.clear();
        }
        next.token_creators_this_turn.clear();
        next.free_exiled_cards.clear();
        next.free_exiled_noncreature_spells.clear();
        next.typed_exile_cohorts.clear();
        let active_player = next.window.active_player();
        let mut updated_permissions = Vec::new();
        for mut grant in std::mem::take(&mut next.card_play_permissions) {
            match grant.duration {
                CardPlayDuration::WhileInZone
                | CardPlayDuration::WhileCondition { .. }
                | CardPlayDuration::UntilNextEndStep(_)
                | CardPlayDuration::UntilEndOfNextEndStep(_)
                | CardPlayDuration::UntilNextUpkeep(_) => {
                    updated_permissions.push(grant);
                }
                CardPlayDuration::UntilEndOfNextEndStepSkipCurrent(owner) => {
                    if active_player == owner {
                        grant.duration = CardPlayDuration::UntilEndOfNextEndStep(owner);
                    }
                    updated_permissions.push(grant);
                }
                CardPlayDuration::ThroughNextOwnTurn(owner) => {
                    if active_player == owner {
                        grant.duration = CardPlayDuration::ThroughTurn;
                    }
                    updated_permissions.push(grant);
                }
                CardPlayDuration::DuringNextTurnWaiting(owner) => {
                    if active_player == owner {
                        grant.duration = CardPlayDuration::DuringNextTurnActive(owner);
                    }
                    updated_permissions.push(grant);
                }
                CardPlayDuration::WhileSourceControlled { source, .. }
                | CardPlayDuration::WhileSourceOnBattlefield(source) => {
                    if next
                        .window
                        .cards()
                        .get(source)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    {
                        updated_permissions.push(grant);
                    }
                }
                CardPlayDuration::UntilControllerNextTurn(owner) if active_player != owner => {
                    updated_permissions.push(grant);
                }
                CardPlayDuration::ThroughTurn
                | CardPlayDuration::DuringNextTurnActive(_)
                | CardPlayDuration::UntilControllerNextTurn(_) => {}
            }
        }
        next.card_play_permissions = updated_permissions;
        next.temporary_any_color_exile_cast.clear();
        Ok(next)
    }
    /// Metadata-only bookkeeping; this operation emits no gameplay append.
    fn map_impulse_play_duration(
        &self,
        duration: crate::program::ImpulsePlayDuration,
        grantee: SeatId,
    ) -> CardPlayDuration {
        let source =
            self.window
                .resolving()
                .and_then(|entry| match entry.kind() {
                    StackKind::CardSpell(obj) => Some(*obj),
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                });
        match duration {
            crate::program::ImpulsePlayDuration::ThisTurn => CardPlayDuration::ThroughTurn,
            crate::program::ImpulsePlayDuration::UntilEndOfNextTurn => {
                CardPlayDuration::ThroughNextOwnTurn(grantee)
            }
            crate::program::ImpulsePlayDuration::UntilNextEndStep => {
                CardPlayDuration::UntilNextEndStep(grantee)
            }
            crate::program::ImpulsePlayDuration::UntilEndOfNextEndStep => {
                if self.window.active_player() == grantee
                    && self.current_step == Some(crate::turn::Step::End)
                {
                    CardPlayDuration::UntilEndOfNextEndStepSkipCurrent(grantee)
                } else {
                    CardPlayDuration::UntilEndOfNextEndStep(grantee)
                }
            }
            crate::program::ImpulsePlayDuration::UntilNextUpkeep => {
                CardPlayDuration::UntilNextUpkeep(grantee)
            }
            crate::program::ImpulsePlayDuration::UntilControllerNextTurn => {
                let controller_seat = source
                    .and_then(|src| self.window.cards().get(src))
                    .filter(|card| card.zone() == ObjectZone::Battlefield)
                    .and_then(|card| card.controller())
                    .or_else(|| self.window.resolving().map(|entry| entry.controller()))
                    .unwrap_or(grantee);
                CardPlayDuration::UntilControllerNextTurn(controller_seat)
            }
            crate::program::ImpulsePlayDuration::WhileSourceControlled => match source {
                Some(source) => CardPlayDuration::WhileSourceControlled {
                    source,
                    controller: grantee,
                },
                None => CardPlayDuration::WhileInZone,
            },
            crate::program::ImpulsePlayDuration::WhileSourceOnBattlefield => match source {
                Some(source) => CardPlayDuration::WhileSourceOnBattlefield(source),
                None => CardPlayDuration::WhileInZone,
            },
            crate::program::ImpulsePlayDuration::DuringNextTurn => {
                CardPlayDuration::DuringNextTurnWaiting(grantee)
            }
            crate::program::ImpulsePlayDuration::WhileExiled
            | crate::program::ImpulsePlayDuration::UntilNextFromSource => {
                CardPlayDuration::WhileInZone
            }
            crate::program::ImpulsePlayDuration::WhileCondition(condition) => {
                CardPlayDuration::WhileCondition { source, condition }
            }
        }
    }

    pub fn pass(&self, expected: u64, player: SeatId) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let stack_fifo = self.evaluated_characteristics().ok().is_some_and(|eval| {
            eval.objects.values().any(|p| {
                p.zone == ObjectZone::Battlefield
                    && p.has_battlefield_rule(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::StackIsFifo,
                                ..
                            }
                        )
                    })
            })
        }) || self.characteristics.temporary_statics.values().any(|temp| {
            matches!(
                temp.ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::StackIsFifo,
                    ..
                }
            )
        });
        Ok(Self {
            revision,
            window: self
                .window
                .pass_with_order(self.window.revision(), player, stack_fifo)?,
            ..self.clone()
        })
    }
    fn validate_current_source(actor: SeatId, card: &GameObject) -> Result<(), EffectError> {
        if card.zone() != ObjectZone::Battlefield {
            return Err(StackWindowError::from(
                crate::object_identity::ObjectIdentityError::NotPermanent,
            )
            .into());
        }
        if card.controller() != Some(actor) {
            return Err(StackWindowError::WrongController.into());
        }
        Ok(())
    }
    fn validate_creature_tap_history(
        card: &GameObject,
        current: &ObjectCharacteristics,
    ) -> Result<(), EffectError> {
        if current.is_creature()
            && card.has_continuous_control_since_turn_start() != Some(true)
            && !current.has_keyword(KeywordAbility::Haste)
            && !current.activate_as_though_haste
        {
            return Err(EffectError::CreatureTapRestricted);
        }
        Ok(())
    }
    fn prepare_mana_payment(
        &self,
        cost: &ManaCost,
        selected: Option<&ManaPayment>,
        actor: SeatId,
    ) -> Result<Vec<ManaSpend>, EffectError> {
        prepare_payment(cost, selected, |mana_type| {
            self.unrestricted_mana(actor, mana_type)
        })
        .map_err(|error| match error {
            ManaPaymentError::InsufficientMana => EffectError::InsufficientMana,
            ManaPaymentError::PaymentRequired => EffectError::ManaPaymentRequired,
            other => EffectError::InvalidManaPayment(other),
        })
    }
    /// Mana of this type currently available for an ordinary resolution payment.
    pub fn unrestricted_mana(&self, actor: SeatId, mana_type: ManaType) -> RulesInteger {
        let restricted = self
            .restricted_mana
            .iter()
            .filter(|((player, color, _), _)| *player == actor && *color == mana_type)
            .fold(RulesInteger::from(0), |sum, (_, amount)| sum.plus(amount));
        self.mana(actor, mana_type).minus(&restricted)
    }
    fn prepare_cast_mana_payment(
        &self,
        cost: &ManaCost,
        selected: Option<&ManaPayment>,
        actor: SeatId,
        entry: StackEntryId,
        restricted: &[crate::mana::RestrictedManaSpend],
    ) -> Result<Vec<ManaSpend>, EffectError> {
        let spell = self
            .window
            .entries()
            .iter()
            .find(|candidate| candidate.id() == entry)
            .ok_or(EffectError::WrongResolutionFrame)?;
        let current = self.evaluated_characteristics()?;
        let spell_view = match spell.kind() {
            StackKind::CardSpell(object) => current.get(*object),
            _ => None,
        };
        self.prepare_restricted_mana_payment(cost, selected, actor, restricted, |restriction| match restriction {
                    crate::mana::ManaRestriction::PlaneswalkerSpell => spell_view.is_some_and(|value| value.has_type(CardType::Planeswalker)),
                    crate::mana::ManaRestriction::ColorlessSpell => spell_view.is_some_and(|value| value.current_colors.is_empty()),
                    crate::mana::ManaRestriction::SpellWithFlashbackFromGraveyard => {
                        spell.cast_from_graveyard && (spell.cast_with_flashback()
                            || matches!(spell.kind(), StackKind::CardSpell(object)
                                if self.copiable_program(*object).is_some_and(|program| program.flashback.is_some())))
                    }
                    crate::mana::ManaRestriction::NoncreatureSpell => spell_view.is_some_and(|value| !value.has_type(CardType::Creature)),
                    crate::mana::ManaRestriction::ArtifactSpellOrAbility
                    | crate::mana::ManaRestriction::NotNonartifactSpell => spell_view.is_some_and(|value| value.has_type(CardType::Artifact)),
                    crate::mana::ManaRestriction::CommanderSpell => match spell.kind() {
                        StackKind::CardSpell(object) => self.window.cards().get(*object).is_some_and(|card| card.owner() == actor && card.card_id().is_some_and(|id| self.commanders.contains_key(&id))),
                        _ => false,
                    },
                    crate::mana::ManaRestriction::ColorlessEldraziSpellOrAbility => self.creature_vocabulary.resolve_label("Eldrazi").is_some_and(|kind| spell_view.is_some_and(|value| value.current_colors.is_empty() && value.current_creature_subtypes.contains(&kind))),
                    crate::mana::ManaRestriction::CreatureSpell => spell_view.is_some_and(|value| value.has_type(CardType::Creature)),
                    crate::mana::ManaRestriction::CreatureSpellOfType(kind)
                    | crate::mana::ManaRestriction::CreatureSpellOfTypeUncounterable(kind)
                    | crate::mana::ManaRestriction::CreatureSpellOrAbilityOfType(kind) => kind.is_some_and(|kind| spell_view.is_some_and(|value| value.has_type(CardType::Creature) && value.current_creature_subtypes.contains(&kind))),
                    crate::mana::ManaRestriction::InstantOrSorcerySpell
                    | crate::mana::ManaRestriction::InstantOrSorceryOrForetell => spell_view.is_some_and(|value| value.has_type(CardType::Instant) || value.has_type(CardType::Sorcery)),
                    crate::mana::ManaRestriction::ArtifactSpell
                    | crate::mana::ManaRestriction::ArtifactSpellOrAnyAbility => spell_view.is_some_and(|value| value.has_type(CardType::Artifact)),
                    crate::mana::ManaRestriction::ArtifactAbility
                    | crate::mana::ManaRestriction::ActivatedAbility => false,
                    crate::mana::ManaRestriction::CastSpell => true,
                    crate::mana::ManaRestriction::NotSpellFromHand => !spell.cast_from_hand_of(actor),
                    crate::mana::ManaRestriction::CostContainingX => matches!(spell.kind(), StackKind::CardSpell(object) if self.copiable_program(*object).is_some_and(|p| p.x_mana_symbols > 0)),
                    crate::mana::ManaRestriction::LegendarySpell => spell_view.is_some_and(|value| value.current_supertypes.contains(&crate::program::Supertype::Legendary)),
                    crate::mana::ManaRestriction::MulticoloredSpell => spell_view.is_some_and(|value| value.current_colors.len() >= 2),
                    crate::mana::ManaRestriction::EnchantmentSpell => spell_view.is_some_and(|value| value.has_type(CardType::Enchantment)),
                    crate::mana::ManaRestriction::CreatureSpellOrAbility => spell_view.is_some_and(|value| value.has_type(CardType::Creature)),
                    crate::mana::ManaRestriction::ColoredSpellWithoutX => spell_view.is_some_and(|value| !value.current_colors.is_empty()) && matches!(spell.kind(), StackKind::CardSpell(object) if self.copiable_program(*object).is_some_and(|p| p.x_mana_symbols == 0)),
                    crate::mana::ManaRestriction::SpellWithMinManaValue(min) => match spell.kind() {
                        StackKind::CardSpell(object) => self.stack_spell_mana_value(*object).is_ok_and(|mv| mv >= i64::from(*min).into()),
                        _ => false,
                    },
                    crate::mana::ManaRestriction::CreatureSpellWithMinManaValue(min) => {
                        spell_view.is_some_and(|value| value.has_type(CardType::Creature))
                            && matches!(spell.kind(), StackKind::CardSpell(object) if self.stack_spell_mana_value(*object).is_ok_and(|mv| mv >= i64::from(*min).into()))
                    }
                    crate::mana::ManaRestriction::HistoricSpell => spell_view.is_some_and(|value| {
                        value.has_type(CardType::Artifact)
                            || value.current_supertypes.contains(&crate::program::Supertype::Legendary)
                            || value.current_enchantment_subtypes.contains(&crate::program::EnchantmentSubtype::Saga)
                    }),
                    crate::mana::ManaRestriction::CreatureOrPlaneswalkerSpell => spell_view.is_some_and(|value| {
                        value.has_type(CardType::Creature) || value.has_type(CardType::Planeswalker)
                    }),
                    crate::mana::ManaRestriction::CreatureAbility => false,
                    crate::mana::ManaRestriction::PermanentSpell => spell_view.is_some_and(|value| {
                        value.has_type(CardType::Artifact)
                            || value.has_type(CardType::Battle)
                            || value.has_type(CardType::Creature)
                            || value.has_type(CardType::Enchantment)
                            || value.has_type(CardType::Planeswalker)
                    }),
                    crate::mana::ManaRestriction::SpellFromGraveyardOrExile => {
                        spell.cast_summary().cast_from_graveyard || spell.cast_summary().cast_from_exile
                    }
                    crate::mana::ManaRestriction::EquipmentOrEquipAbility => spell_view.is_some_and(|value| {
                        value.current_artifact_subtypes.contains(&crate::program::ArtifactSubtype::Equipment)
                    }),
                    crate::mana::ManaRestriction::SpellWithMinManaValueOrX(min) => match spell.kind() {
                        StackKind::CardSpell(object) => {
                            self.stack_spell_mana_value(*object).is_ok_and(|mv| mv >= i64::from(*min).into())
                                || self.copiable_program(*object).is_some_and(|p| p.x_mana_symbols > 0)
                        }
                        _ => false,
                    },
                    crate::mana::ManaRestriction::CreatureSpellWithMinManaValueOrX(min) => {
                        spell_view.is_some_and(|value| value.has_type(CardType::Creature))
                            && matches!(spell.kind(), StackKind::CardSpell(object) if self.stack_spell_mana_value(*object).is_ok_and(|mv| mv >= i64::from(*min).into()) || self.copiable_program(*object).is_some_and(|p| p.x_mana_symbols > 0))
                    }
                    crate::mana::ManaRestriction::CreatureOrEnchantmentSpell => spell_view.is_some_and(|value| {
                        value.has_type(CardType::Creature) || value.has_type(CardType::Enchantment)
                    }),
                    crate::mana::ManaRestriction::NthSpellInTurn(n) => {
                        let prior = self
                            .characteristics
                            .spells_cast_this_turn
                            .get(&actor)
                            .copied()
                            .unwrap_or(0);
                        u32::from(prior).saturating_add(1) == *n
                    }
                    crate::mana::ManaRestriction::UnCosts => true,
                    crate::mana::ManaRestriction::SpellWithWatermark => match spell.kind() {
                        StackKind::CardSpell(object) => self
                            .copiable_program(*object)
                            .and_then(|p| p.printing_metadata.as_ref())
                            .and_then(|m| m.watermark.as_deref())
                            .is_some_and(|w| !w.trim().is_empty()),
                        _ => false,
                    },
                    crate::mana::ManaRestriction::SpellSharingWatermarkWithSource => {
                        match spell.kind() {
                            StackKind::CardSpell(object) => self
                                .copiable_program(*object)
                                .and_then(|p| p.printing_metadata.as_ref())
                                .and_then(|m| m.watermark.as_deref())
                                .is_some_and(|w| !w.trim().is_empty()),
                            _ => false,
                        }
                    }
                    crate::mana::ManaRestriction::Predicate(pred) => {
                        self.predicate_allows_spell(pred, spell, spell_view, actor, cost)
                    }
        })
    }
    fn predicate_allows_spell(
        &self,
        pred: &crate::mana::ManaSpendPredicate,
        spell: &crate::stack_window::StackEntry,
        spell_view: Option<&ObjectCharacteristics>,
        actor: SeatId,
        cost: &ManaCost,
    ) -> bool {
        if pred.only_last_exiled_with_source {
            return false;
        }
        if let Some(req_card) = pred.only_specific_card {
            return matches!(
                spell.kind(),
                StackKind::CardSpell(obj)
                    if self.window.cards().get(*obj).and_then(|o| o.card_id()) == Some(req_card)
            );
        }
        if pred.allow_any_spell {
            return true;
        }
        if pred.allow_cost_containing_colorless
            && cost
                .required
                .get(&ManaType::Colourless)
                .is_some_and(RulesInteger::is_positive)
        {
            return true;
        }
        if pred.allow_cost_containing_x
            && matches!(
                spell.kind(),
                StackKind::CardSpell(object)
                    if self.copiable_program(*object).is_some_and(|p| p.x_mana_symbols > 0)
            )
        {
            return true;
        }
        pred.spell_clauses
            .iter()
            .any(|clause| self.spell_matches_mana_clause(clause, spell, spell_view, actor))
    }
    fn spell_matches_mana_clause(
        &self,
        clause: &crate::mana::SpellManaClause,
        spell: &crate::stack_window::StackEntry,
        spell_view: Option<&ObjectCharacteristics>,
        actor: SeatId,
    ) -> bool {
        use crate::mana::{ManaSpellKeyword, SpellCastMode, SpellColorRule};
        if let Some(card_type) = clause.card_type
            && !spell_view.is_some_and(|v| v.has_type(card_type))
        {
            return false;
        }
        if let Some(excluded) = clause.exclude_card_type
            && !spell_view.is_some_and(|v| !v.has_type(excluded))
        {
            return false;
        }
        if let Some(supertype) = clause.supertype
            && !spell_view.is_some_and(|v| v.current_supertypes.contains(&supertype))
        {
            return false;
        }
        if let Some(creature_type) = clause.creature_type
            && !spell_view.is_some_and(|v| v.current_creature_subtypes.contains(&creature_type))
        {
            return false;
        }
        if let Some(excluded_ct) = clause.exclude_creature_type
            && !spell_view.is_some_and(|v| !v.current_creature_subtypes.contains(&excluded_ct))
        {
            return false;
        }
        if let Some(artifact_subtype) = clause.artifact_subtype
            && !spell_view.is_some_and(|v| v.current_artifact_subtypes.contains(&artifact_subtype))
        {
            return false;
        }
        if let Some(enchantment_subtype) = clause.enchantment_subtype
            && !spell_view.is_some_and(|v| {
                v.current_enchantment_subtypes
                    .contains(&enchantment_subtype)
            })
        {
            return false;
        }
        if clause.is_aura
            && !spell_view.is_some_and(|v| {
                matches!(
                    v.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                )
            })
        {
            return false;
        }
        if let Some(spell_subtype) = clause.spell_subtype
            && !spell_view.is_some_and(|v| v.current_spell_subtypes.contains(&spell_subtype))
        {
            return false;
        }
        if let Some(pw_subtype) = clause.planeswalker_subtype
            && !spell_view.is_some_and(|v| v.current_planeswalker_subtypes.contains(&pw_subtype))
        {
            return false;
        }
        if let Some(color_rule) = clause.color_rule {
            let color_ok = spell_view.is_some_and(|v| match color_rule {
                SpellColorRule::Colorless => v.current_colors.is_empty(),
                SpellColorRule::Colored => !v.current_colors.is_empty(),
                SpellColorRule::ExactColor(c) => v.current_colors.contains(&c),
                SpellColorRule::MonocoloredOf(c) => {
                    v.current_colors.len() == 1 && v.current_colors.contains(&c)
                }
                SpellColorRule::Multicolored => v.current_colors.len() >= 2,
                SpellColorRule::ExactColorCount(n) => v.current_colors.len() == usize::from(n),
            });
            if !color_ok {
                return false;
            }
        }
        if let Some(kw) = clause.keyword {
            let kw_ok = match kw {
                ManaSpellKeyword::Devoid => spell_view.is_some_and(|v| {
                    v.keywords.contains(&KeywordAbility::Devoid)
                        || v.printed_text
                            .printed_keywords
                            .contains(&KeywordAbility::Devoid)
                }),
                ManaSpellKeyword::Freerunning => matches!(
                    spell.kind(),
                    StackKind::CardSpell(obj)
                        if self.copiable_program(*obj).is_some_and(|p| {
                            matches!(
                                p.conditional_cost,
                                Some(crate::program::ConditionalCastCost::Freerunning { .. })
                            )
                        })
                ),
                ManaSpellKeyword::Foretell => spell_view.is_some_and(|v| {
                    matches!(
                        v.printed_text.exile_action,
                        Some(crate::program::ExileAction::Foretell { .. })
                    )
                }),
                ManaSpellKeyword::Flashback => matches!(
                    spell.kind(),
                    StackKind::CardSpell(obj)
                        if self.copiable_program(*obj).is_some_and(|p| p.flashback.is_some())
                ),
                ManaSpellKeyword::Disturb => matches!(
                    spell.kind(),
                    StackKind::CardSpell(obj)
                        if self.copiable_program(*obj).is_some_and(|p| p.disturb.is_some())
                ),
            };
            if !kw_ok {
                return false;
            }
        }
        if let Some(mode) = clause.cast_mode {
            let mode_ok = match mode {
                SpellCastMode::FaceDown => matches!(
                    spell.kind(),
                    StackKind::CardSpell(obj)
                        if self.window.cards().get(*obj).is_some_and(|c| c.face_down().is_some())
                ),
                SpellCastMode::Kicked => !spell.kicker_choices().is_empty(),
                SpellCastMode::Disturb => {
                    spell.cast_from_graveyard
                        && spell.cast_summary().paid_alternative
                        && matches!(
                            spell.kind(),
                            StackKind::CardSpell(obj)
                                if self.copiable_program(*obj).is_some_and(|p| p.disturb.is_some())
                        )
                }
                SpellCastMode::FromGraveyard => spell.cast_from_graveyard,
                SpellCastMode::FromExile => spell.cast_summary().cast_from_exile,
                SpellCastMode::NotFromHand => !spell.cast_from_hand_of(actor),
                SpellCastMode::NotOwned => matches!(
                    spell.kind(),
                    StackKind::CardSpell(obj)
                        if self.window.cards().get(*obj).is_some_and(|c| c.owner() != actor)
                ),
                SpellCastMode::SecondSpellThisTurn => {
                    self.characteristics
                        .spells_cast_this_turn
                        .get(&actor)
                        .copied()
                        .unwrap_or(0)
                        == 1
                }
            };
            if !mode_ok {
                return false;
            }
        }
        if clause.no_abilities {
            let has_no_abilities = spell_view.is_some_and(|v| {
                v.keywords.is_empty()
                    && v.abilities.activated.is_empty()
                    && v.abilities.mana.is_empty()
                    && v.abilities.triggered.is_empty()
                    && v.abilities.continuous.is_none()
                    && v.abilities.additional_battlefield_abilities.is_empty()
                    && v.abilities.zone_replacements.is_empty()
                    && v.abilities.attack_requirement.is_none()
                    && v.abilities.additional_attack_requirements.is_empty()
                    && v.abilities.entry_tap.is_none()
                    && !v.abilities.entry_counter_abilities
                    && v.abilities.face_up.is_empty()
            });
            if !has_no_abilities {
                return false;
            }
        }
        if let Some(min_mv) = clause.min_mana_value {
            let mv_ok = matches!(
                spell.kind(),
                StackKind::CardSpell(obj)
                    if self.stack_spell_mana_value(*obj).is_ok_and(|mv| mv >= i64::from(min_mv).into())
            );
            if !mv_ok {
                return false;
            }
        }
        if let Some(max_mv) = clause.max_mana_value {
            let mv_ok = matches!(
                spell.kind(),
                StackKind::CardSpell(obj)
                    if self.stack_spell_mana_value(*obj).is_ok_and(|mv| mv <= i64::from(max_mv).into())
            );
            if !mv_ok {
                return false;
            }
        }
        true
    }
    fn prepare_restricted_mana_payment(
        &self,
        cost: &ManaCost,
        selected: Option<&ManaPayment>,
        actor: SeatId,
        restricted: &[crate::mana::RestrictedManaSpend],
        permits: impl Fn(&crate::mana::ManaRestriction) -> bool,
    ) -> Result<Vec<ManaSpend>, EffectError> {
        let mut chosen = BTreeMap::new();
        for item in restricted {
            if !item.amount.is_positive()
                || chosen
                    .insert(
                        (item.mana_type, item.restriction.clone()),
                        item.amount.clone(),
                    )
                    .is_some()
                || self
                    .restricted_mana
                    .get(&(actor, item.mana_type, item.restriction.clone()))
                    .is_none_or(|available| available < &item.amount)
                || !permits(&item.restriction)
            {
                return Err(EffectError::InvalidManaPayment(
                    ManaPaymentError::MissingRequired,
                ));
            }
        }
        let spend = prepare_payment(cost, selected, |kind| {
            chosen
                .iter()
                .filter(|((color, _), _)| *color == kind)
                .fold(self.unrestricted_mana(actor, kind), |sum, (_, amount)| {
                    sum.plus(amount)
                })
        })
        .map_err(|error| match error {
            ManaPaymentError::InsufficientMana => EffectError::InsufficientMana,
            ManaPaymentError::PaymentRequired => EffectError::ManaPaymentRequired,
            other => EffectError::InvalidManaPayment(other),
        })?;
        for kind in ManaType::ALL {
            let selected = chosen
                .iter()
                .filter(|((color, _), _)| *color == kind)
                .fold(RulesInteger::from(0), |sum, (_, amount)| sum.plus(amount));
            let total = spend
                .iter()
                .find(|row| row.mana_type == kind)
                .map(|row| row.amount.clone())
                .unwrap_or_else(|| 0.into());
            if selected > total {
                return Err(EffectError::InvalidManaPayment(
                    ManaPaymentError::WrongTotal,
                ));
            }
            let no_generic = chosen
                .iter()
                .filter(|((color, rule), _)| *color == kind && rule.disallows_generic())
                .fold(RulesInteger::from(0), |sum, (_, amount)| sum.plus(amount));
            if no_generic.is_positive() {
                let required_of_kind = cost
                    .required
                    .get(&kind)
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                if no_generic > required_of_kind {
                    return Err(EffectError::InvalidManaPayment(
                        ManaPaymentError::WrongTotal,
                    ));
                }
            }
        }
        Ok(spend)
    }
    fn prepare_special_action_mana_payment(
        &self,
        cost: &ManaCost,
        selected: Option<&ManaPayment>,
        actor: SeatId,
        action: crate::mana::ManaSpecialAction,
    ) -> Result<(Vec<ManaSpend>, Vec<crate::mana::RestrictedManaSpend>), EffectError> {
        let mut compatible: BTreeMap<ManaType, Vec<(crate::mana::ManaRestriction, RulesInteger)>> =
            BTreeMap::new();
        for ((seat, kind, rule), amount) in &self.restricted_mana {
            if *seat == actor && amount.is_positive() && rule.permits_special_action(action) {
                compatible
                    .entry(*kind)
                    .or_default()
                    .push((rule.clone(), amount.clone()));
            }
        }
        let spend = prepare_payment(cost, selected, |kind| {
            let extra = compatible.get(&kind).map_or_else(
                || RulesInteger::from(0),
                |rows| {
                    rows.iter()
                        .fold(RulesInteger::from(0), |sum, (_, amt)| sum.plus(amt))
                },
            );
            self.unrestricted_mana(actor, kind).plus(&extra)
        })
        .map_err(|error| match error {
            ManaPaymentError::InsufficientMana => EffectError::InsufficientMana,
            ManaPaymentError::PaymentRequired => EffectError::ManaPaymentRequired,
            other => EffectError::InvalidManaPayment(other),
        })?;
        let mut restricted_used = Vec::new();
        for row in &spend {
            let unrestricted = self.unrestricted_mana(actor, row.mana_type);
            if row.amount > unrestricted {
                let mut deficit = row.amount.minus(&unrestricted);
                let required_of_kind = cost
                    .required
                    .get(&row.mana_type)
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let mut no_generic_used = RulesInteger::from(0);
                if let Some(rows) = compatible.get(&row.mana_type) {
                    for (rule, available) in rows {
                        if !deficit.is_positive() {
                            break;
                        }
                        let cap = if rule.disallows_generic() {
                            let rem_req = required_of_kind.minus(&no_generic_used).max(0.into());
                            available.clone().min(rem_req)
                        } else {
                            available.clone()
                        };
                        let take = deficit.clone().min(cap);
                        if take.is_positive() {
                            if rule.disallows_generic() {
                                no_generic_used = no_generic_used.plus(&take);
                            }
                            deficit = deficit.minus(&take);
                            restricted_used.push(crate::mana::RestrictedManaSpend {
                                mana_type: row.mana_type,
                                restriction: rule.clone(),
                                amount: take,
                            });
                        }
                    }
                }
                if deficit.is_positive() {
                    return Err(EffectError::InsufficientMana);
                }
            }
        }
        Ok((spend, restricted_used))
    }
    fn restriction_allows_ability(
        &self,
        rule: &crate::mana::ManaRestriction,
        source: &ObjectCharacteristics,
        cost: &ManaCost,
        has_x_cost: bool,
        kind: Option<crate::mana::AbilitySpendKind>,
    ) -> bool {
        match rule {
            crate::mana::ManaRestriction::ArtifactSpellOrAbility
            | crate::mana::ManaRestriction::ArtifactAbility => source.has_type(CardType::Artifact),
            crate::mana::ManaRestriction::NotNonartifactSpell
            | crate::mana::ManaRestriction::ArtifactSpellOrAnyAbility
            | crate::mana::ManaRestriction::ActivatedAbility
            | crate::mana::ManaRestriction::NotSpellFromHand => true,
            crate::mana::ManaRestriction::CostContainingX => has_x_cost,
            crate::mana::ManaRestriction::CreatureSpellOrAbility
            | crate::mana::ManaRestriction::CreatureAbility => source.is_creature(),
            crate::mana::ManaRestriction::EquipmentOrEquipAbility => source
                .current_artifact_subtypes
                .contains(&crate::program::ArtifactSubtype::Equipment),
            crate::mana::ManaRestriction::CreatureSpellOrAbilityOfType(Some(ct)) => {
                source.is_creature() && source.current_creature_subtypes.contains(ct)
            }
            crate::mana::ManaRestriction::ColorlessEldraziSpellOrAbility => self
                .creature_vocabulary
                .resolve_label("Eldrazi")
                .is_some_and(|ct| {
                    source.current_colors.is_empty()
                        && source.current_creature_subtypes.contains(&ct)
                }),
            crate::mana::ManaRestriction::Predicate(pred) => {
                if pred.allow_any_ability {
                    return true;
                }
                if pred.allow_cost_containing_colorless
                    && cost
                        .required
                        .get(&ManaType::Colourless)
                        .is_some_and(RulesInteger::is_positive)
                {
                    return true;
                }
                if pred.allow_cost_containing_x && has_x_cost {
                    return true;
                }
                pred.ability_clauses.iter().any(|clause| {
                    if let Some(card_type) = clause.source_card_type
                        && !source.has_type(card_type)
                    {
                        return false;
                    }
                    if let Some(ct) = clause.source_creature_type
                        && !source.current_creature_subtypes.contains(&ct)
                    {
                        return false;
                    }
                    if clause.source_colorless && !source.current_colors.is_empty() {
                        return false;
                    }
                    if let Some(req_kind) = clause.kind
                        && kind != Some(req_kind)
                    {
                        return false;
                    }
                    true
                })
            }
            _ => false,
        }
    }
    /// Floating restricted mana, grouped by player, color and spending rule.
    pub fn restricted_mana(
        &self,
    ) -> &BTreeMap<(SeatId, ManaType, crate::mana::ManaRestriction), RulesInteger> {
        &self.restricted_mana
    }
    fn debit_restricted_mana(
        &mut self,
        actor: SeatId,
        restricted: &[crate::mana::RestrictedManaSpend],
    ) -> Result<(), EffectError> {
        for item in restricted {
            let key = (actor, item.mana_type, item.restriction.clone());
            let amount = self
                .restricted_mana
                .get(&key)
                .cloned()
                .ok_or(EffectError::InsufficientMana)?;
            if amount < item.amount {
                return Err(EffectError::InsufficientMana);
            }
            let remaining = amount.minus(&item.amount);
            if remaining.is_positive() {
                self.restricted_mana.insert(key, remaining);
            } else {
                self.restricted_mana.remove(&key);
            }
        }
        Ok(())
    }
    fn debit_mana(&mut self, actor: SeatId, spend: &[ManaSpend]) {
        for payment in spend {
            if payment.mana_type == ManaType::Colourless
                && self.floating_mana.infinite_colorless.contains(&actor)
            {
                continue;
            }
            self.mana.insert(
                (actor, payment.mana_type),
                self.mana(actor, payment.mana_type).minus(&payment.amount),
            );
        }
    }
    /// Complete this closed activation atomically. Mana already floats; no nested
    /// payment abilities or general activation/reversal protocol here.
    pub fn activate_ability(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: ActivatedAbilityId,
        target: TargetRef,
        payment: Option<ManaPayment>,
    ) -> Result<AbilityActivationTransition, EffectError> {
        self.activate_ability_on_turn(
            expected,
            actor,
            ActivationRequest {
                granting_effect: None,
                chosen_x: None,
                source,
                ability,
                origin: crate::activated::ActivationOrigin::Targeted(target),
            },
            payment,
            None,
        )
    }

    pub(crate) fn activate_ability_on_turn(
        &self,
        expected: u64,
        actor: SeatId,
        request: ActivationRequest,
        payment: Option<ManaPayment>,
        turn: Option<&TurnScheduler>,
    ) -> Result<AbilityActivationTransition, EffectError> {
        self.activate_ability_on_turn_restricted(expected, actor, request, payment, &[], turn)
    }
    /// Synchronous fixed/count/intrinsic-output convenience. A color choice
    /// returns no accepted state.
    ///
    /// # Errors
    /// Returns the same atomic rejections as `begin_mana_activation`, or
    /// `ManaColorChoiceRequired` if the selected ability needs a color choice.
    pub fn activate_mana(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    ) -> Result<ManaActivationTransition, EffectError> {
        let (state, result, append) = self
            .begin_mana_activation(expected, actor, source, ability)?
            .into_parts();
        match result {
            ManaActivationResult::Complete { production } => {
                Ok(ManaActivationTransition::new(state, production, append))
            }
            ManaActivationResult::Pending { .. } => Err(EffectError::ManaColorChoiceRequired),
            ManaActivationResult::PendingRule { .. } => Err(EffectError::SelectionRequired),
        }
    }
    /// Pay the tap cost, then resolve immediately or suspend for an effect-time color.
    /// No stack object, priority, checks or pool credit occurs during the choice.
    ///
    /// # Errors
    /// Rejects stale revisions, incompatible pending work, absent source/current
    /// reference, wrong actor/controller/zone, tapped source or Creature tap-history
    /// restrictions. Any rejection preserves the entire borrowed state.
    pub fn begin_mana_activation(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices::default(),
        )
    }
    /// Activate a mana ability with an explicit mana allocation for its cost.
    ///
    /// # Errors
    /// Rejects illegal source, timing or payment without changing state.
    pub fn begin_mana_activation_with_payment(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: &ManaPayment,
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                payment: Some(payment),
                bundle: None,
                cost_objects: None,
                recipient: None,
                restricted: None,
            },
        )
    }
    /// Activate a hybrid filter with an explicit payment and exact output bundle.
    ///
    /// # Errors
    /// Rejects illegal cost, output, source or timing without changing state.
    pub fn begin_hybrid_mana_activation(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: &ManaPayment,
        bundle: &BTreeMap<ManaType, RulesInteger>,
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                payment: Some(payment),
                bundle: Some(bundle),
                cost_objects: None,
                recipient: None,
                restricted: None,
            },
        )
    }
    /// Activate a tap mana ability and select its exact multi-color output.
    ///
    /// # Errors
    /// Rejects an illegal bundle, source or timing without changing state.
    pub fn begin_mana_activation_with_bundle(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        bundle: &BTreeMap<ManaType, RulesInteger>,
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                payment: None,
                bundle: Some(bundle),
                cost_objects: None,
                recipient: None,
                restricted: None,
            },
        )
    }
    /// Activate a mana ability with explicitly selected non-source cost objects.
    ///
    /// # Errors
    /// Rejects an invalid source, cost selection or activation context without publishing it.
    pub fn begin_mana_activation_with_cost_objects(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        objects: &[ObjectId],
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                payment: None,
                bundle: None,
                cost_objects: Some(objects),
                recipient: None,
                restricted: None,
            },
        )
    }
    /// Activate a paid mana ability with an explicit restricted-pool allocation.
    ///
    /// # Errors
    /// Rejects an unavailable allocation, nonqualifying source, illegal bundle or stale context.
    // Public API entry point kept flat to preserve existing caller signatures.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_mana_activation_with_restricted_payment(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: &ManaPayment,
        restricted: &[crate::mana::RestrictedManaSpend],
        bundle: Option<&BTreeMap<ManaType, RulesInteger>>,
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                payment: Some(payment),
                bundle,
                cost_objects: None,
                recipient: None,
                restricted: Some(restricted),
            },
        )
    }
    /// Activate a mana ability that chooses another player to receive the produced mana.
    pub fn begin_mana_activation_for_player(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        recipient: SeatId,
    ) -> Result<ManaActivationProgress, EffectError> {
        self.begin_mana_with_parent(
            expected,
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                recipient: Some(recipient),
                ..ManaActivationChoices::default()
            },
        )
    }
    fn begin_mana_with_parent(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        authorized_parent: Option<ManaParent>,
        choices: ManaActivationChoices<'_>,
    ) -> Result<ManaActivationProgress, EffectError> {
        let parent = match &authorized_parent {
            Some(parent) => parent.clone(),
            None => self.mana_activation_parent(actor)?,
        };
        let (mut next, result, append) = self
            .begin_mana_with_parent_inner(
                expected,
                actor,
                source,
                ability,
                authorized_parent,
                choices,
            )?
            .into_parts();
        if matches!(result, ManaActivationResult::Complete { .. })
            && let Some(frame) = next.schedule_triggered_mana(parent)
        {
            return Ok(ManaActivationProgress::new(
                next,
                ManaActivationResult::Pending { frame },
                append,
            ));
        }
        Ok(ManaActivationProgress::new(next, result, append))
    }
    fn schedule_triggered_mana(&mut self, parent: ManaParent) -> Option<ManaColorChoice> {
        if self.triggered_mana_queue.is_empty() {
            return None;
        }
        let (source, id, controller, chooser, colors) = self.triggered_mana_queue.remove(0);
        let frame = ManaColorChoice {
            revision: self.revision,
            source,
            ability: crate::mana::ManaAbilityRef::Printed(id),
            chooser,
            amount: 1.into(),
            colors,
        };
        self.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
            frame: frame.clone(),
            parent,
            controller_damage: None,
            triggered: true,
            activation_controller: Some(controller),
            restriction: None,
            sacrificed_source: None,
        })));
        Some(frame)
    }
    pub fn pending_mana_color(&self) -> Option<&ManaColorChoice> {
        match self.pending_work.as_ref() {
            Some(PendingWork::ManaColor(work)) => Some(&work.frame),
            _ => None,
        }
    }
    fn ensure_resolution_or_idle(&self) -> Result<(), EffectError> {
        if self.has_pending_cost_or_linked() {
            return Err(EffectError::SelectionRequired);
        }
        match self.pending_work.as_ref() {
            None | Some(PendingWork::Resolution(_)) => Ok(()),
            Some(
                PendingWork::LibraryTop(_)
                | PendingWork::ManaSacrifice(_)
                | PendingWork::LookTop(_)
                | PendingWork::PermanentEntry(_)
                | PendingWork::CastRecovery(_)
                | PendingWork::BattlefieldEntry(_)
                | PendingWork::SearchEntry(_)
                | PendingWork::LandPlay(_)
                | PendingWork::ActivationCost(_)
                | PendingWork::SelectedActivationCost(_)
                | PendingWork::GraveyardExile(_)
                | PendingWork::GraveyardShuffle(_)
                | PendingWork::ResolutionSelection(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::AsEntersBody(_)
                | PendingWork::ResolutionExit(_)
                | PendingWork::OptionalEffect(_)
                | PendingWork::ResolutionPayment(_)
                | PendingWork::ManaColor(_)
                | PendingWork::Combat(_)
                | PendingWork::Damage(_)
                | PendingWork::Checks(_),
            ) => Err(EffectError::WrongPhase),
        }
    }
    fn resolution_cursor(&self) -> Option<&ResolutionCursor> {
        match self.pending_work.as_ref() {
            Some(PendingWork::BattlefieldEntry(work)) => Some(&work.cursor),
            Some(PendingWork::GraveyardExile(work)) => Some(&work.cursor),
            Some(PendingWork::GraveyardShuffle(work)) => Some(&work.cursor),
            Some(PendingWork::SearchEntry(work)) => Some(&work.cursor),
            Some(PendingWork::LibraryTop(work)) => Some(&work.cursor),
            Some(PendingWork::LookTop(work)) => Some(&work.cursor),
            Some(PendingWork::ResolutionSelection(work)) => Some(&work.cursor),
            Some(PendingWork::Resolution(cursor)) => Some(cursor),
            Some(PendingWork::TokenEntry(work)) => Some(&work.cursor),
            _ => None,
        }
    }
    fn resolution_cursor_mut(&mut self) -> Option<&mut ResolutionCursor> {
        match self.pending_work.as_mut() {
            Some(PendingWork::BattlefieldEntry(work)) => Some(&mut work.cursor),
            Some(PendingWork::LibraryTop(work)) => Some(&mut work.cursor),
            Some(PendingWork::LookTop(work)) => Some(&mut work.cursor),
            Some(PendingWork::ResolutionSelection(work)) => Some(&mut work.cursor),
            Some(PendingWork::Resolution(cursor)) => Some(cursor),
            Some(PendingWork::TokenEntry(work)) => Some(&mut work.cursor),
            _ => None,
        }
    }
    fn credit_mana(
        &mut self,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        players: (SeatId, SeatId),
        produced: BTreeMap<ManaType, RulesInteger>,
        restriction: Option<crate::mana::ManaRestriction>,
    ) -> ManaProductionRecord {
        let (controller, recipient) = players;
        for (mana_type, amount) in &produced {
            self.mana.insert(
                (recipient, *mana_type),
                self.mana(recipient, *mana_type).plus(amount),
            );
            if let Some(ref rule) = restriction {
                let key = (recipient, *mana_type, rule.clone());
                let previous = self
                    .restricted_mana
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                self.restricted_mana.insert(key, previous.plus(amount));
            }
        }
        ManaProductionRecord {
            source,
            ability,
            controller,
            recipient: (recipient != controller).then_some(recipient),
            produced,
            restriction,
        }
    }
    /// Resume only this exact paid-cost choice. Invalid input preserves the tap.
    pub fn resume_mana_color(
        &self,
        expected: u64,
        frame: &ManaColorChoice,
        actor: SeatId,
        color: ManaType,
    ) -> Result<ManaActivationTransition, EffectError> {
        if matches!(&self.pending_work, Some(PendingWork::ManaColor(work)) if work.controller_damage.is_some())
        {
            return Err(EffectError::WrongPhase);
        }
        let revision = self.next_revision(expected)?;
        if self.pending_mana_color() != Some(frame) || frame.revision != self.revision {
            return Err(EffectError::WrongManaColorFrame);
        }
        if frame.chooser != actor {
            return Err(EffectError::WrongChooser);
        }
        if !frame.colors.contains(&color) {
            return Err(EffectError::IllegalManaColor);
        }
        let mut next = self.clone();
        next.revision = revision;
        let Some(PendingWork::ManaColor(work)) = next.pending_work.take() else {
            return Err(EffectError::WrongManaColorFrame);
        };
        let parent = work.parent.clone();
        let triggered = work.triggered;
        let activation_controller = work.activation_controller.unwrap_or(actor);
        let restriction = work.restriction;
        let sacrificed_source = work.sacrificed_source;
        next.pending_work = match work.parent {
            ManaParent::Priority | ManaParent::Casting(_) => None,
            ManaParent::CombatPayment(cursor) => Some(PendingWork::Combat(*cursor)),
            ManaParent::Recovery(frame, _) => Some(PendingWork::CastRecovery(Box::new(frame))),
            ManaParent::Payment(parent) => Some(PendingWork::ResolutionPayment(Box::new(parent))),
        };
        let mut append = RulesJournal::default();
        let credit_amount = if std::mem::take(&mut next.pending_mana_color_half) {
            let cur_half = next
                .floating_mana
                .half_mana
                .get(&(actor, color))
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0));
            let total_halves = frame.amount.plus(&cur_half);
            let (whole, new_half) = total_halves.div_rem_euclid_two();
            if new_half {
                next.floating_mana
                    .half_mana
                    .insert((actor, color), RulesInteger::from(1));
            } else {
                next.floating_mana.half_mana.remove(&(actor, color));
            }
            whole
        } else {
            frame.amount.clone()
        };
        let production = next.credit_mana_at_cut(
            frame.source,
            frame.ability,
            (activation_controller, actor),
            BTreeMap::from([(color, credit_amount)]),
            restriction,
            triggered,
            sacrificed_source,
            &mut append,
        )?;
        next.schedule_triggered_mana(parent);
        Ok(ManaActivationTransition::new(next, production, append))
    }
    pub(crate) fn resume_mana_color_with_rules(
        &self,
        expected: u64,
        frame: &ManaColorChoice,
        actor: SeatId,
        color: ManaType,
    ) -> Result<ManaColorResolution, EffectError> {
        let Some(PendingWork::ManaColor(work)) = self.pending_work.as_ref() else {
            return Err(EffectError::WrongManaColorFrame);
        };
        if work.controller_damage.is_none() {
            let completed = self.resume_mana_color(expected, frame, actor, color)?;
            if let Some(frame) = completed.state().pending_mana_color().cloned() {
                return Ok(ManaColorResolution::Pending(
                    completed.map_result(|_| ManaActivationResult::Pending { frame }),
                ));
            }
            if completed.state().deferred_mana_cast.is_some()
                || completed.state().awaiting_departed_payer()
            {
                let (next, production, append) = completed.into_parts();
                let progress = next.finish_mana_continuation(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )?;
                return Ok(ManaColorResolution::Damage {
                    production,
                    progress,
                });
            }
            return Ok(ManaColorResolution::Complete(completed));
        }
        let (next, production, damage_journal, append) =
            self.stage_mana_color_damage(expected, frame, actor, color)?;
        let progress = next.progress_rules(
            damage_journal,
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )?;
        Ok(ManaColorResolution::Damage {
            production,
            progress,
        })
    }
    fn stage_mana_color_damage(
        &self,
        expected: u64,
        frame: &ManaColorChoice,
        actor: SeatId,
        color: ManaType,
    ) -> Result<(Self, ManaProductionRecord, DamageJournal, RulesJournal), EffectError> {
        let Some(PendingWork::ManaColor(work)) = self.pending_work.as_ref() else {
            return Err(EffectError::WrongManaColorFrame);
        };
        let damage = work
            .controller_damage
            .clone()
            .ok_or(EffectError::WrongManaColorFrame)?;
        let revision = self.next_revision(expected)?;
        if &work.frame != frame || frame.revision != self.revision {
            return Err(EffectError::WrongManaColorFrame);
        }
        if frame.chooser != actor {
            return Err(EffectError::WrongChooser);
        }
        if !frame.colors.contains(&color) {
            return Err(EffectError::IllegalManaColor);
        }
        let mut next = self.clone();
        next.revision = revision;
        let Some(PendingWork::ManaColor(work)) = next.pending_work.take() else {
            return Err(EffectError::WrongManaColorFrame);
        };
        let mut append = RulesJournal::default();
        let production = next.credit_mana_at_cut(
            frame.source,
            frame.ability,
            (actor, actor),
            BTreeMap::from([(color, frame.amount.clone())]),
            None,
            false,
            None,
            &mut append,
        )?;
        let mut damage_journal = DamageJournal::default();
        next.install_mana_damage_batch(
            frame.source,
            frame.ability,
            actor,
            damage,
            work.parent,
            &mut damage_journal,
        )?;
        Ok((next, production, damage_journal, append))
    }
    /// Cast with the unique mandatory payment for a cost containing no generic mana.
    /// Explicit generic allocation uses the same cast_with_payment path.
    /// Receipt-dropping direct-fixture convenience; root consumes cast_on_turn instead.
    pub fn cast(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        target: TargetRef,
    ) -> Result<Self, EffectError> {
        Ok(self
            .cast_with_payment(expected, actor, spell, target, None)?
            .into_state())
    }
    /// Atomically validate the authored cost and exact selected spend, then admit
    /// the supported spell. No general announcement or mana-ability flow is implied.
    pub fn cast_with_payment(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        target: TargetRef,
        selected: Option<ManaPayment>,
    ) -> Result<CastTransition, EffectError> {
        self.cast_on_turn(expected, actor, spell, Some(target), selected, None)
    }
    /// Validate CR205.4e against one exact current world before constructing a
    /// payload, preparing payment, or announcing a physical spell. The current
    /// admitted type family has creatures but no planeswalkers; adding that real
    /// type must extend the qualifying-permanent predicate here.
    fn validate_legendary_spell_cast(
        &self,
        spell: ObjectId,
        actor: SeatId,
        current: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        use crate::program::Supertype;
        let candidate = current.get(spell).ok_or(EffectError::InconsistentProgram)?;
        let restricted = candidate.current_supertypes.contains(&Supertype::Legendary)
            && (candidate.current_types.contains(&CardType::Instant)
                || candidate.current_types.contains(&CardType::Sorcery));
        if restricted
            && !current.objects.values().any(|object| {
                object.zone == ObjectZone::Battlefield
                    && object.controller == Some(actor)
                    && object.current_supertypes.contains(&Supertype::Legendary)
                    && (object.is_creature() || object.has_type(CardType::Planeswalker))
            })
        {
            return Err(EffectError::LegendarySpellPrerequisite);
        }
        Ok(())
    }
    /// Root-owned schedule is borrowed, not accepted from a player command.
    /// Calendar-free direct fixtures support instants only.
    pub(crate) fn cast_on_turn(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        target: Option<TargetRef>,
        selected: Option<ManaPayment>,
        turn: Option<&TurnScheduler>,
    ) -> Result<CastTransition, EffectError> {
        self.cast_with_resources(
            expected,
            actor,
            spell,
            target,
            crate::mana::CastingPayment {
                permanent_targets: Vec::new(),
                slot_targets: Vec::new(),
                target_division: Vec::new(),
                hybrid_choices: Vec::new(),
                fixed_targets: Vec::new(),
                chosen_x: None,
                modes: Vec::new(),
                exile_cast_type: None,
                alternative_cost_source: None,
                graveyard_permission: None,
                adventure: false,
                split_half: None,
                fused: false,
                disturb: false,
                modal_back: false,
                prototype: false,
                prepare: false,
                splice: Vec::new(),
                use_alternative: false,
                use_granted_flashback: false,
                mana: selected,
                restricted_mana: Vec::new(),
                objects: Vec::new(),
                additional: BTreeMap::new(),
                sticker_kicker: false,
                chosen_creature_type: None,
                static_optional_mana: BTreeMap::new(),
                assist_player: None,
                assist_mana: None,
                gift_recipient: None,
            },
            turn,
        )
    }
    pub(crate) fn cast_with_resources(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        turn: Option<&TurnScheduler>,
    ) -> Result<CastTransition, EffectError> {
        self.cast_in_context(expected, actor, spell, target, payment, turn, None)
    }
    fn check_chosen_name_cast_restriction(
        &self,
        spell: &crate::characteristics::ObjectCharacteristics,
        current: &EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        if current.objects.values().any(|permanent| {
            let Some(crate::land::EntryChoice::CardName(index)) =
                self.entry_choices.get(&permanent.object)
            else {
                return false;
            };
            Self::permanent_has_restriction(permanent, |rule| match rule {
                crate::characteristics::StaticRestriction::ProhibitCastingChosenName(names) => {
                    names
                        .get(*index)
                        .is_some_and(|name| self.name_rules.has_name(&spell.current_names, name))
                }
                _ => false,
            })
        }) {
            return Err(EffectError::ChosenNameProhibitsCasting);
        }
        Ok(())
    }

    fn finish_cast_payment(
        mut self,
        prepared: PreparedCastPayment,
        turn: Option<&TurnScheduler>,
        mut append: RulesJournal,
    ) -> Result<CastTransition, EffectError> {
        let PreparedCastPayment {
            library_tops,
            entry,
            actor,
            cost,
            unpaid_mana,
            payment,
            life_payment,
            mana_value: resulting_mana_value,
            sunburst,
            copy_source_needed,
            assist_payment,
            ..
        } = prepared;
        let assist_receipt = if let Some((helper, ref helper_mana)) = assist_payment {
            let helper_total = helper_mana
                .spend
                .iter()
                .fold(RulesInteger::from(0), |acc, u| acc.plus(&u.amount));
            let helper_cost = ManaCost {
                generic: helper_total,
                required: BTreeMap::new(),
            };
            let helper_spend = self.prepare_cast_mana_payment(
                &helper_cost,
                Some(helper_mana),
                helper,
                entry,
                &[],
            )?;
            Some(ManaPaymentRecord {
                from_lots: helper_mana.from_lots.clone(),
                source: entry,
                payer: helper,
                cost: helper_cost,
                spend: helper_spend,
                restricted_mana: Vec::new(),
            })
        } else {
            None
        };
        let spend = self.prepare_cast_mana_payment(
            &unpaid_mana,
            payment.mana.as_ref(),
            actor,
            entry,
            &payment.restricted_mana,
        )?;
        if let Some((x_allowed, x_max_one_per_color, x_symbols, chosen_x)) = self
            .window
            .entries()
            .iter()
            .find(|e| e.id() == entry)
            .and_then(|e| {
                let id = self.window.spell_object(e)?;
                let prog = self.copiable_program(id)?;
                let (allowed, max_one) = match &prog.kind {
                    crate::program::ProgramKind::Spell(spell_def) => (
                        &spell_def.x_mana_allowed_types,
                        spell_def.x_mana_max_one_per_color,
                    ),
                    crate::program::ProgramKind::Permanent(perm_def) => (
                        &perm_def.x_mana_allowed_types,
                        perm_def.x_mana_max_one_per_color,
                    ),
                };
                if allowed.is_empty() && !max_one {
                    return None;
                }
                let mut x_symbols = prog.x_mana_symbols;
                for &idx in e.kicker_choices().keys() {
                    if matches!(
                        prog.additional_cast_costs.get(idx),
                        Some(crate::program::AdditionalCastCost::KickerX(_))
                    ) {
                        x_symbols = x_symbols.saturating_add(1);
                    }
                }
                if x_symbols == 0 {
                    return None;
                }
                let chosen_x = e.chosen_x().cloned().unwrap_or_else(|| 0.into());
                Some((allowed.clone(), max_one, x_symbols, chosen_x))
            })
            && chosen_x.is_positive()
        {
            let x_total = chosen_x.times(&i64::from(x_symbols).into());
            let x_needed = if x_total < unpaid_mana.generic {
                x_total
            } else {
                unpaid_mana.generic.clone()
            };
            let available_for_x = if x_max_one_per_color {
                let types_to_check: Vec<ManaType> = if x_allowed.is_empty() {
                    vec![
                        ManaType::White,
                        ManaType::Blue,
                        ManaType::Black,
                        ManaType::Red,
                        ManaType::Green,
                    ]
                } else {
                    x_allowed.iter().copied().collect()
                };
                let mut cap_sum: RulesInteger = 0.into();
                for mt in types_to_check {
                    let spent_mt = spend
                        .iter()
                        .filter(|u| u.mana_type == mt)
                        .fold(RulesInteger::from(0), |acc, u| acc.plus(&u.amount));
                    let req_mt = unpaid_mana
                        .required
                        .get(&mt)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let excess = spent_mt.minus(&req_mt).max(0.into());
                    if excess.is_positive() {
                        cap_sum = cap_sum.plus(&1.into());
                    }
                }
                cap_sum
            } else {
                let mut spend_allowed: RulesInteger = 0.into();
                for unit in &spend {
                    if x_allowed.contains(&unit.mana_type) {
                        spend_allowed = spend_allowed.plus(&unit.amount);
                    }
                }
                let mut required_allowed: RulesInteger = 0.into();
                for (mt, amt) in &unpaid_mana.required {
                    if x_allowed.contains(mt) {
                        required_allowed = required_allowed.plus(amt);
                    }
                }
                spend_allowed.minus(&required_allowed)
            };
            if available_for_x < x_needed {
                return Err(EffectError::InvalidManaPayment(
                    ManaPaymentError::MissingRequired,
                ));
            }
            if let Some(spell_id) = self
                .window
                .entries()
                .iter()
                .find(|e| e.id() == entry)
                .and_then(|e| self.window.spell_object(e))
            {
                for (mt, tag) in [
                    (ManaType::White, "W"),
                    (ManaType::Blue, "U"),
                    (ManaType::Black, "B"),
                    (ManaType::Red, "R"),
                    (ManaType::Green, "G"),
                ] {
                    let spent_mt = spend
                        .iter()
                        .filter(|u| u.mana_type == mt)
                        .fold(RulesInteger::from(0), |acc, u| acc.plus(&u.amount));
                    let req_mt = unpaid_mana
                        .required
                        .get(&mt)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let excess = spent_mt.minus(&req_mt).max(0.into());
                    let on_x = if excess < x_needed {
                        excess
                    } else {
                        x_needed.clone()
                    };
                    self.state_tracks.set(
                        crate::toolbox::StateTrackKey::Object(
                            spell_id,
                            format!("mana_spent_on_x_{tag}"),
                        ),
                        crate::toolbox::StateTrackValue::Int(on_x),
                    );
                }
            }
        }
        if payment
            .restricted_mana
            .iter()
            .any(|allocation| allocation.restriction.makes_spell_uncounterable())
        {
            self.window.mark_protected_by_spent_mana(entry)?;
        }
        if sunburst {
            self.window.mark_sunburst_colors(entry, &spend)?;
        }
        if let Some(amount) = life_payment {
            self.pay_life_at_cut(
                actor,
                amount,
                crate::occurrence::EventCause::CastLifePayment { entry },
                turn,
                &mut append,
            )?;
        }
        let spell_obj = self
            .window
            .entries()
            .iter()
            .find(|e| e.id() == entry)
            .and_then(|e| self.window.spell_object(e));
        if let Some(ct) = payment.chosen_creature_type {
            if self.creature_vocabulary.label(ct).is_none() {
                return Err(EffectError::InvalidCastResource);
            }
            let src = spell_obj.ok_or(EffectError::InvalidCastResource)?;
            self.entry_creature_type_choices.insert(src, ct);
        }
        let reserved_unrestricted =
            Self::reserved_unrestricted_from_spend(&spend, &payment.restricted_mana);
        let spell_extra_costs: Vec<_> = spell_obj
            .and_then(|id| self.copiable_program(id))
            .map(|p| p.extra_cast_costs.clone())
            .unwrap_or_default();
        if !spell_extra_costs.is_empty() {
            let extra_objects: Vec<ObjectId> = payment
                .objects
                .iter()
                .filter_map(|r| match r {
                    crate::mana::CastResource::ExtraCost(id) => Some(*id),
                    _ => None,
                })
                .collect();
            let chosen_x = self
                .window
                .entries()
                .iter()
                .find(|e| e.id() == entry)
                .and_then(|e| e.chosen_x())
                .cloned();
            self.pay_extra_costs_at_cut(
                actor,
                spell_obj,
                entry,
                crate::occurrence::EventCause::CastLifePayment { entry },
                &spell_extra_costs,
                &extra_objects,
                chosen_x.as_ref(),
                turn,
                &reserved_unrestricted,
                &mut append,
            )?;
        }
        let remaining = self.pay_cast_resources(
            &payment.objects,
            entry,
            turn,
            &reserved_unrestricted,
            &mut append,
        )?;
        let receipt = ManaPaymentRecord {
            from_lots: payment
                .mana
                .as_ref()
                .map_or_else(Default::default, |allocation| allocation.from_lots.clone()),
            source: entry,
            payer: actor,
            cost,
            spend,
            restricted_mana: payment.restricted_mana,
        };
        if self.has_pending_cost_or_linked() {
            self.deferred_cast = Some(DeferredCast {
                library_tops,
                resources: remaining,
                entry,
                actor,
                receipt: receipt.clone(),
                assist_receipt,
                mana_value: resulting_mana_value,
                copy_source_needed,
            });
            return Ok(CastTransition::new(self, receipt, append));
        }
        let (assisted_by, combined_spend) = if let Some(ref helper_receipt) = assist_receipt {
            self.debit_mana_at_cut(helper_receipt, true, turn, &mut append)?;
            let mut total = receipt.spend.clone();
            total.extend(helper_receipt.spend.iter().cloned());
            (Some(helper_receipt.payer), total)
        } else {
            (None, receipt.spend.clone())
        };
        self.debit_mana_at_cut(&receipt, true, turn, &mut append)?;
        let copy_source = if copy_source_needed {
            let prior = self
                .cast_history
                .as_ref()
                .map_or_else(|| 0.into(), |history| history.spells.clone());
            Some(Box::new(self.capture_copy_source(entry, prior)?))
        } else {
            None
        };
        let completed = self.rules_snapshot(turn)?;
        let modal_choice = self.record_modal_choice_if_any(
            entry,
            actor,
            self.window
                .stack_entry_by_id(entry)
                .and_then(|e| self.entry_source_object(Some(e))),
        );
        self.emit_from(
            crate::occurrence::EventCause::CastCompleted { entry },
            &completed,
            turn,
            &mut append,
            |_, current, _| {
                let mut events = vec![crate::occurrence::RulesOccurrence::CastCompleted(Box::new(
                    {
                        let mut cast = current.cast_occurrence(
                            entry,
                            actor,
                            &combined_spend,
                            resulting_mana_value,
                        )?;
                        cast.copy_source = copy_source;
                        cast.assisted_by = assisted_by;
                        cast
                    },
                ))];
                if let Some(choice) = modal_choice {
                    events.push(choice);
                }
                Ok(events)
            },
        )?;
        Ok(CastTransition::new(self, receipt, append))
    }
    /// Recompute the per-player limit against the current battlefield before each land play.
    pub(crate) fn land_play_allowance(&self, actor: SeatId) -> Result<RulesInteger, EffectError> {
        use crate::characteristics::{CastPermissionRule, StaticContinuousAbility};
        let current = self.evaluated_characteristics()?;
        let cant_play_land = current.objects.values().any(|permanent| {
            if permanent.zone != ObjectZone::Battlefield {
                return false;
            }
            let Some(ctrl) = permanent.controller else {
                return false;
            };
            Self::permanent_has_restriction(permanent, |rule| {
                let crate::characteristics::StaticRestriction::CantPlayLands {
                    player: rel,
                    player_condition,
                    filter: None,
                } = rule
                else {
                    return false;
                };
                let player_matches = match rel {
                    crate::program::PlayerRelation::Controller => actor == ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .combat_rules
                        .opponents(self.window.participants(), ctrl)
                        .is_ok_and(|opps| opps.contains(&actor)),
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                player_matches
                    && player_condition.as_deref().is_none_or(|cond| {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: permanent.object,
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: Some(actor),
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_condition(&ctx, cond)
                    })
            })
        }) || self.temporary_rules.iter().any(|active| {
            if active.consumed {
                return false;
            }
            if let crate::program::TemporaryRuleKind::CantPlayLands { filter, .. } = &active.rule {
                return filter.is_none() && active.resolved_players.contains(&actor);
            }
            let Some(ab) = self.active_temporary_static(active, &current) else {
                return false;
            };
            let StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::CantPlayLands {
                        player: rel,
                        player_condition,
                        filter: None,
                    },
                ..
            } = ab
            else {
                return false;
            };
            let player_matches = match rel {
                crate::program::PlayerRelation::Controller => actor == active.controller,
                crate::program::PlayerRelation::Opponent => self
                    .combat_rules
                    .opponents(self.window.participants(), active.controller)
                    .is_ok_and(|opps| opps.contains(&actor)),
                crate::program::PlayerRelation::AnyParticipant => true,
            };
            player_matches
                && player_condition.as_deref().is_none_or(|cond| {
                    let Some(source_obj) = active.source_object else {
                        return false;
                    };
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &current.objects,
                        source: source_obj,
                        controller: active.controller,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: Some(actor),
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    crate::characteristics::eval_world_condition(&ctx, cond)
                })
        });
        if cant_play_land {
            return Ok(0.into());
        }
        let unlimited_land_plays = current.objects.values().any(|permanent| {
            if permanent.zone != ObjectZone::Battlefield {
                return false;
            }
            let Some(ctrl) = permanent.controller else {
                return false;
            };
            permanent
                .printed_text
                .continuous
                .iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
                .any(|ability| {
                    let active = permanent.abilities.continuous == Some(ability.id())
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if !active {
                        return false;
                    }
                    matches!(
                        ability,
                        StaticContinuousAbility::CastPermission {
                            permission: CastPermissionRule::UnlimitedLandPlays { player },
                            ..
                        } if match player {
                            crate::program::PlayerRelation::Controller => ctrl == actor,
                            crate::program::PlayerRelation::Opponent => ctrl != actor,
                            crate::program::PlayerRelation::AnyParticipant => true,
                        }
                    )
                })
        });
        if unlimited_land_plays {
            return Ok(RulesInteger::from(i64::from(u32::MAX)));
        }
        let active_plane_ids: Vec<ObjectId> = self
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        let extra = current.objects.values().flat_map(|permanent| {
            let is_battlefield = permanent.zone == ObjectZone::Battlefield;
            let is_active_plane = permanent.zone == ObjectZone::Command
                && active_plane_ids.contains(&permanent.object);
            let is_actor = permanent.controller == Some(actor);
            let perm_id = permanent.object;
            permanent
                .printed_text
                .continuous
                .iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
                .filter_map(move |ability| {
                    if !is_battlefield && !is_active_plane {
                        return None;
                    }
                    let active = is_active_plane
                        || permanent.abilities.continuous == Some(ability.id())
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if !active {
                        return None;
                    }
                    match ability {
                        StaticContinuousAbility::CastPermission {
                            permission: CastPermissionRule::AdditionalLandPlays(count),
                            ..
                        } if is_actor => Some(count.get()),
                        StaticContinuousAbility::CastPermission {
                            permission: CastPermissionRule::AllPlayersAdditionalLandPlays(count),
                            ..
                        } => Some(count.get()),
                        StaticContinuousAbility::CastPermission {
                            permission:
                                CastPermissionRule::PlayersWithNamedChoiceAdditionalLandPlays {
                                    option,
                                    extra,
                                },
                            ..
                        } if self
                            .characteristics
                            .player_named_choices
                            .get(&(perm_id, actor))
                            .is_some_and(|chosen| chosen.eq_ignore_ascii_case(option)) =>
                        {
                            Some(extra.get())
                        }
                        _ => None,
                    }
                })
        });
        let temp_extra: u32 = self
            .temporary_rules
            .iter()
            .filter_map(|active| match &active.rule {
                crate::program::TemporaryRuleKind::AdditionalLandPlay { count, .. }
                    if active.resolved_players.contains(&actor) =>
                {
                    Some(u32::from(*count))
                }
                _ => None,
            })
            .sum();
        let base = extra.fold(1.into(), |n: RulesInteger, increment| {
            n.plus(&i64::from(increment).into())
        });
        Ok(base.plus(&i64::from(temp_extra).into()))
    }

    /// True if active static or temporary restrictions prevent `player` from losing the game
    /// (or, when `nonpositive_life_only` is true, specifically from losing due to 0 or less life).
    pub(super) fn player_cannot_lose(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        nonpositive_life_only: bool,
    ) -> Result<bool, EffectError> {
        use crate::characteristics::{StaticContinuousAbility, StaticRestriction};
        if !self.window.participants().contains(&player) {
            return Ok(false);
        }
        let opponents = self
            .combat_rules
            .opponents(self.window.participants(), player)?;
        let restriction_prevents = |ctrl: SeatId, rule: &StaticRestriction| -> bool {
            match rule {
                StaticRestriction::ControllerCantLoseOpponentsCantWin
                | StaticRestriction::ControllerCantLoseGame => ctrl == player,
                StaticRestriction::ControllerCantLoseForZeroLife => {
                    nonpositive_life_only && ctrl == player
                }
                StaticRestriction::ControllerCantWinOpponentsCantLose => opponents.contains(&ctrl),
                _ => false,
            }
        };
        if evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.controller.is_some_and(|ctrl| {
                    Self::permanent_has_restriction(perm, |rule| restriction_prevents(ctrl, rule))
                })
        }) || evaluated.emblem_rules.iter().any(|(ctrl, ab)| {
            matches!(
                ab,
                StaticContinuousAbility::Restriction { rule, .. }
                    if restriction_prevents(*ctrl, rule)
            )
        }) {
            return Ok(true);
        }
        Ok(self.temporary_rules.iter().any(|active| {
            (!active.consumed
                && matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind: crate::program::TempPlayerRestrictionKind::CantLoseGame,
                        ..
                    }
                )
                && active.resolved_players.contains(&player))
                || self
                    .active_temporary_static(active, evaluated)
                    .is_some_and(|ab| {
                        matches!(
                            ab,
                            StaticContinuousAbility::Restriction { rule, .. }
                                if restriction_prevents(active.controller, rule)
                        )
                    })
        }))
    }

    /// True if active static or temporary restrictions prevent `player` from winning the game.
    pub(super) fn player_cannot_win(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> Result<bool, EffectError> {
        use crate::characteristics::{StaticContinuousAbility, StaticRestriction};
        if !self.window.participants().contains(&player) {
            return Ok(false);
        }
        let opponents = self
            .combat_rules
            .opponents(self.window.participants(), player)?;
        let restriction_prevents = |ctrl: SeatId, rule: &StaticRestriction| -> bool {
            match rule {
                StaticRestriction::ControllerCantLoseOpponentsCantWin => opponents.contains(&ctrl),
                StaticRestriction::ControllerCantWinOpponentsCantLose => ctrl == player,
                _ => false,
            }
        };
        if evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.controller.is_some_and(|ctrl| {
                    Self::permanent_has_restriction(perm, |rule| restriction_prevents(ctrl, rule))
                })
        }) || evaluated.emblem_rules.iter().any(|(ctrl, ab)| {
            matches!(
                ab,
                StaticContinuousAbility::Restriction { rule, .. }
                    if restriction_prevents(*ctrl, rule)
            )
        }) {
            return Ok(true);
        }
        Ok(self.temporary_rules.iter().any(|active| {
            (!active.consumed
                && matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind: crate::program::TempPlayerRestrictionKind::CantWinGame,
                        ..
                    }
                )
                && active.resolved_players.contains(&player))
                || self
                    .active_temporary_static(active, evaluated)
                    .is_some_and(|ab| {
                        matches!(
                            ab,
                            StaticContinuousAbility::Restriction { rule, .. }
                                if restriction_prevents(active.controller, rule)
                        )
                    })
        }))
    }

    /// True if active static or temporary `PreventCounters` rules forbid placing `kind` counters on `object`.
    pub(super) fn permanent_counter_prevented(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
    ) -> bool {
        self.matches_permanent_counter_rule(evaluated, object, kind, false)
    }

    /// True if active static or temporary `PreventCounters` rules forbid removing `kind` counters from `object`.
    pub(super) fn permanent_counter_removal_prevented(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
    ) -> bool {
        self.matches_permanent_counter_rule(evaluated, object, kind, true)
    }

    /// Maximum allowed count of `kind` counters on `object` from active `PreventCounters { max_counters: Some(n) }` rules.
    pub(super) fn permanent_counter_max_cap(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
    ) -> Option<u16> {
        use crate::characteristics::{StaticContinuousAbility, StaticRestriction};
        let mut cap: Option<u16> = None;
        let mut check_rule =
            |source_id: ObjectId, source_ctrl: SeatId, rule: &StaticRestriction| {
                if let StaticRestriction::PreventCounters {
                    selector: Some(sel),
                    counter_kind,
                    prevent_removal: false,
                    max_counters: Some(max),
                    ..
                } = rule
                    && counter_kind.is_none_or(|k| k == kind)
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        source_id,
                        source_ctrl,
                        sel,
                        object,
                        &self.name_rules,
                    )
                {
                    cap = Some(cap.map_or(*max, |c| c.min(*max)));
                }
            };
        for source in evaluated
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            Self::permanent_has_restriction(source, |rule| {
                check_rule(source.object, source_ctrl, rule);
                false
            });
        }
        for active in &self.temporary_rules {
            if let Some(StaticContinuousAbility::Restriction { rule, .. }) =
                self.active_temporary_static(active, evaluated)
            {
                check_rule(
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    rule,
                );
            }
        }
        cap
    }

    fn matches_permanent_counter_rule(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
        removal: bool,
    ) -> bool {
        use crate::characteristics::{StaticContinuousAbility, StaticRestriction};
        for source in evaluated
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            if Self::permanent_has_restriction(source, |rule| {
                matches!(
                    rule,
                    StaticRestriction::PreventCounters {
                        selector: Some(sel),
                        counter_kind,
                        prevent_removal,
                        max_counters: None,
                        ..
                    } if *prevent_removal == removal
                        && counter_kind.is_none_or(|k| k == kind)
                        && crate::characteristics::selector_matches_permanent(
                            self.window.cards(),
                            evaluated,
                            source.object,
                            source_ctrl,
                            sel,
                            object,
                            &self.name_rules,
                        )
                )
            }) {
                return true;
            }
        }
        for active in &self.temporary_rules {
            if let Some(StaticContinuousAbility::Restriction {
                rule:
                    StaticRestriction::PreventCounters {
                        selector,
                        players,
                        counter_kind,
                        prevent_removal,
                        max_counters: None,
                        ..
                    },
                ..
            }) = self.active_temporary_static(active, evaluated)
                && *prevent_removal == removal
                && counter_kind.is_none_or(|k| k == kind)
            {
                let matched = if let Some(sel) = selector {
                    crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        active.controller,
                        sel,
                        object,
                        &self.name_rules,
                    )
                } else {
                    players.is_none()
                        && !active.resolved_objects.is_empty()
                        && active.resolved_objects.contains(&object)
                };
                if matched {
                    return true;
                }
            }
        }
        false
    }

    /// True if active static or temporary `PreventCounters` rules forbid `player` from getting `kind` counters.
    pub(super) fn player_counter_prevented(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        kind: CounterKind,
    ) -> Result<bool, EffectError> {
        use crate::characteristics::{StaticContinuousAbility, StaticRestriction};
        let matches_player =
            |rel: crate::program::PlayerRelation, ctrl: SeatId| -> Result<bool, EffectError> {
                Ok(match rel {
                    crate::program::PlayerRelation::Controller => player == ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .combat_rules
                        .opponents(self.window.participants(), ctrl)?
                        .contains(&player),
                    crate::program::PlayerRelation::AnyParticipant => true,
                })
            };
        for source in evaluated
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            for rule in source
                .active_battlefield_rules()
                .filter_map(|ab| match ab {
                    StaticContinuousAbility::Restriction { rule, .. } => Some(rule),
                    _ => None,
                })
                .chain(&source.granted_restrictions)
            {
                if let StaticRestriction::PreventCounters {
                    players: Some(rel),
                    counter_kind,
                    ..
                } = rule
                    && counter_kind.is_none_or(|k| k == kind)
                    && matches_player(*rel, source_ctrl)?
                {
                    return Ok(true);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(StaticContinuousAbility::Restriction {
                rule:
                    StaticRestriction::PreventCounters {
                        selector,
                        players,
                        counter_kind,
                        ..
                    },
                ..
            }) = self.active_temporary_static(active, evaluated)
                && counter_kind.is_none_or(|k| k == kind)
            {
                let matched = if let Some(rel) = players {
                    matches_player(*rel, active.controller)?
                } else {
                    selector.is_none()
                        && !active.resolved_players.is_empty()
                        && active.resolved_players.contains(&player)
                };
                if matched {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Resolve authored continuous-effect / temporary-rule durations against the current
    /// resolving entry, turn number, and source control epoch. Returns `Ok(None)` if a
    /// `WhileControllingAbilitySource` source is no longer controlled on the battlefield.
    pub(super) fn resolve_duration(
        &self,
        entry: &crate::stack_window::StackEntry,
        duration: crate::characteristics::ResolvedDuration,
    ) -> Result<Option<crate::characteristics::ResolvedDuration>, EffectError> {
        use crate::characteristics::ResolvedDuration;
        Ok(match duration {
            ResolvedDuration::UntilPlayerSelectorNextTurn(selector) => {
                let player = self
                    .eval_player_selector_at(
                        entry.controller(),
                        Some(entry),
                        &selector,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| entry.controller());
                Some(ResolvedDuration::UntilPlayerNextTurn {
                    player,
                    created_in_turn: self.current_turn_number,
                })
            }
            ResolvedDuration::DuringPlayerSelectorNextTurn(selector) => {
                let player = self
                    .eval_player_selector_at(
                        entry.controller(),
                        Some(entry),
                        &selector,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| entry.controller());
                Some(ResolvedDuration::ThroughNextTurn {
                    player,
                    created_in_turn: self.current_turn_number,
                })
            }
            ResolvedDuration::UntilControllerNextTurn => {
                Some(ResolvedDuration::UntilPlayerNextTurn {
                    player: entry.controller(),
                    created_in_turn: self.current_turn_number,
                })
            }
            ResolvedDuration::WhilePlayerHasCounter {
                player: None,
                counter,
            } => {
                let seat = entry
                    .targets()
                    .targets()
                    .iter()
                    .find_map(|t| match t.choice().target {
                        crate::targets::TargetRef::Player(s) => Some(s),
                        _ => None,
                    })
                    .or_else(|| {
                        self.resolving_player(crate::program::ResolvingPlayer::UniqueRelatedPlayer)
                            .ok()
                    });
                seat.map(|s| ResolvedDuration::WhilePlayerHasCounter {
                    player: Some(s),
                    counter,
                })
            }
            ResolvedDuration::ThroughControllerNextTurn => {
                Some(ResolvedDuration::ThroughNextTurn {
                    player: entry.controller(),
                    created_in_turn: self.current_turn_number,
                })
            }
            ResolvedDuration::UntilControllerNextEndStep => {
                Some(ResolvedDuration::UntilPlayerNextEndStep {
                    player: entry.controller(),
                })
            }
            ResolvedDuration::UntilControllerNextUpkeep => {
                Some(ResolvedDuration::UntilPlayerNextUpkeep {
                    player: entry.controller(),
                })
            }
            ResolvedDuration::UntilEndOfNextUpkeep {
                player: None,
                created_in_turn: None,
            } => Some(ResolvedDuration::UntilEndOfNextUpkeep {
                player: Some(entry.controller()),
                created_in_turn: Some(self.current_turn_number),
            }),
            ResolvedDuration::WhileBound(
                crate::characteristics::ResolvedBoundDuration::WhileSourceAttached { source: None },
            ) => {
                let Some(src) = self.entry_source_object(Some(entry)) else {
                    return Ok(None);
                };
                let evaluated = self.evaluated_characteristics()?;
                let still_attached = evaluated
                    .get(src)
                    .is_some_and(|o| o.zone == ObjectZone::Battlefield && o.attached_to.is_some());
                if !still_attached {
                    return Ok(None);
                }
                Some(ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::WhileSourceAttached {
                        source: Some(src),
                    },
                ))
            }
            ResolvedDuration::WhileBound(
                crate::characteristics::ResolvedBoundDuration::UntilSourceLeavesOrRansomPaid {
                    source: None,
                },
            ) => {
                let Some(src) = self.entry_source_object(Some(entry)) else {
                    return Ok(None);
                };
                let on_bf = self
                    .window
                    .cards()
                    .get(src)
                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield);
                if !on_bf {
                    return Ok(None);
                }
                Some(ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilSourceLeavesOrRansomPaid {
                        source: Some(src),
                    },
                ))
            }
            ResolvedDuration::WhileBound(
                crate::characteristics::ResolvedBoundDuration::WhileAttached { attachment: None },
            ) => {
                let Some(att) = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| {
                        t.causes
                            .members()
                            .iter()
                            .find_map(crate::occurrence::TriggerCauseMember::subject_object_id)
                    })
                else {
                    return Ok(None);
                };
                let evaluated = self.evaluated_characteristics()?;
                let still_attached = evaluated
                    .get(att)
                    .is_some_and(|o| o.zone == ObjectZone::Battlefield && o.attached_to.is_some());
                if !still_attached {
                    return Ok(None);
                }
                Some(ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::WhileAttached {
                        attachment: Some(att),
                    },
                ))
            }
            ResolvedDuration::WhileBound(
                crate::characteristics::ResolvedBoundDuration::WhilePlayerIsMonarch {
                    player: None,
                },
            ) => {
                let seat = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().iter().find_map(|m| m.related_player))
                    .or(self.characteristics.monarch);
                let Some(seat) = seat else {
                    return Ok(None);
                };
                if self.characteristics.monarch != Some(seat) {
                    return Ok(None);
                }
                Some(ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::WhilePlayerIsMonarch {
                        player: Some(seat),
                    },
                ))
            }
            ResolvedDuration::WhileControllingAbilitySource => {
                let (StackKind::ActivatedAbility { source }
                | StackKind::TriggeredAbility { source }) = entry.kind()
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let source = source.id();
                let controller = entry.controller();
                let Some(epoch) = self
                    .window
                    .cards()
                    .get(source)
                    .filter(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && self.window.cards().phased_out_under(source).is_none()
                            && card.controller() == Some(controller)
                    })
                    .and_then(GameObject::control_epoch)
                else {
                    return Ok(None);
                };
                Some(ResolvedDuration::WhileSourceControlled {
                    source,
                    controller,
                    epoch,
                })
            }
            ResolvedDuration::WhileAbilitySourceOnBattlefield => {
                let (StackKind::ActivatedAbility { source }
                | StackKind::TriggeredAbility { source }) = entry.kind()
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let source = source.id();
                if !self.window.cards().get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && self.window.cards().phased_out_under(source).is_none()
                }) {
                    return Ok(None);
                }
                Some(ResolvedDuration::WhileSourceOnBattlefield { source })
            }
            ResolvedDuration::WhileAbilitySourceTapped => {
                let (StackKind::ActivatedAbility { source }
                | StackKind::TriggeredAbility { source }) = entry.kind()
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let source = source.id();
                if !self.window.cards().get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && self.window.cards().phased_out_under(source).is_none()
                        && card.tapped() == Some(true)
                }) {
                    return Ok(None);
                }
                Some(ResolvedDuration::WhileSourceTapped { source })
            }
            ResolvedDuration::WhileControllingTappedAbilitySource => {
                let (StackKind::ActivatedAbility { source }
                | StackKind::TriggeredAbility { source }) = entry.kind()
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let source = source.id();
                let controller = entry.controller();
                let Some(epoch) = self
                    .window
                    .cards()
                    .get(source)
                    .filter(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && self.window.cards().phased_out_under(source).is_none()
                            && card.controller() == Some(controller)
                            && card.tapped() == Some(true)
                    })
                    .and_then(GameObject::control_epoch)
                else {
                    return Ok(None);
                };
                Some(ResolvedDuration::WhileSourceControlledAndTapped {
                    source,
                    controller,
                    epoch,
                })
            }
            other => Some(other),
        })
    }

    /// Ordinary authored land admission; the root owns the per-turn allowance.
    #[cfg(test)]
    pub(crate) fn play_land(
        &self,
        expected: u64,
        actor: SeatId,
        land: ObjectId,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, LandPlayRecord>, EffectError> {
        self.play_land_with_entry_color(expected, actor, land, turn, None)
    }

    #[cfg(test)]
    pub(crate) fn play_land_with_entry_color(
        &self,
        expected: u64,
        actor: SeatId,
        land: ObjectId,
        turn: &TurnScheduler,
        color: Option<ManaType>,
    ) -> Result<RulesTransition<Self, LandPlayRecord>, EffectError> {
        self.play_land_settled(
            expected,
            actor,
            land,
            turn,
            color.map(crate::land::EntryChoice::Color),
            None,
            crate::program::PublicZoneDestination::Battlefield,
        )
    }

    fn current_zone_as_public_destination(
        &self,
        object: ObjectId,
    ) -> crate::program::PublicZoneDestination {
        self.window
            .cards()
            .get(object)
            .map(|obj| match obj.zone() {
                ObjectZone::Hand(_) => crate::program::PublicZoneDestination::Hand,
                ObjectZone::Exile => crate::program::PublicZoneDestination::Exile,
                ObjectZone::Library(_) => crate::program::PublicZoneDestination::Library,
                ObjectZone::Command => crate::program::PublicZoneDestination::Command,
                ObjectZone::Graveyard(_)
                | ObjectZone::Battlefield
                | ObjectZone::Stack
                | ObjectZone::Ante
                | ObjectZone::OutsideTheGame(_)
                | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => {
                    crate::program::PublicZoneDestination::Graveyard
                }
            })
            .unwrap_or(crate::program::PublicZoneDestination::Graveyard)
    }

    fn zone_dest_to_public_destination(
        &self,
        object: ObjectId,
        dest: Option<&crate::toolbox::ZoneDest>,
    ) -> crate::program::PublicZoneDestination {
        match dest {
            Some(crate::toolbox::ZoneDest::Graveyard { .. }) | None => {
                crate::program::PublicZoneDestination::Graveyard
            }
            Some(crate::toolbox::ZoneDest::Exile { .. }) => {
                crate::program::PublicZoneDestination::Exile
            }
            Some(crate::toolbox::ZoneDest::Hand) => crate::program::PublicZoneDestination::Hand,
            Some(
                crate::toolbox::ZoneDest::Command
                | crate::toolbox::ZoneDest::Ante
                | crate::toolbox::ZoneDest::OutsideTheGame
                | crate::toolbox::ZoneDest::AbsolutelyRemovedFromTheFreakingGameForever,
            ) => crate::program::PublicZoneDestination::Command,
            Some(crate::toolbox::ZoneDest::Library { .. }) => {
                crate::program::PublicZoneDestination::Library
            }
            Some(crate::toolbox::ZoneDest::Battlefield { .. }) => {
                crate::program::PublicZoneDestination::Battlefield
            }
            Some(
                crate::toolbox::ZoneDest::None
                | crate::toolbox::ZoneDest::RevealOnly
                | crate::toolbox::ZoneDest::LookOnly { .. }
                | crate::toolbox::ZoneDest::Delayed(_)
                | crate::toolbox::ZoneDest::SwapZones { .. },
            ) => self.current_zone_as_public_destination(object),
        }
    }

    fn matches_prohibit_entering_selector(
        &self,
        evaluated: &EvaluatedCharacteristics,
        rule_source: Option<ObjectId>,
        rule_controller: SeatId,
        selector: &crate::characteristics::PermanentSelector,
        object: ObjectId,
        entering_controller: SeatId,
    ) -> bool {
        use crate::characteristics::{
            ColorFilter, ControllerSelector, OwnerSelector, SelectorSubtype, SelectorZoneScope,
        };
        let Some(card) = self.window.cards().get(object) else {
            return false;
        };
        if card.zone() == ObjectZone::Stack {
            return false;
        }
        let owner = card.owner();
        let matches_seat_selector = |cs: ControllerSelector, seat: SeatId| -> bool {
            match cs {
                ControllerSelector::Any => true,
                ControllerSelector::SourceController
                | ControllerSelector::OwnerIsSourceController => seat == rule_controller,
                ControllerSelector::Opponents | ControllerSelector::OwnerIsOpponent => {
                    seat != rule_controller
                }
                ControllerSelector::SourceItself
                | ControllerSelector::SelfAtMaxSpeed
                | ControllerSelector::SourcePair => rule_source == Some(object),
                ControllerSelector::EnchantedPlayer => rule_source
                    .and_then(|src| evaluated.get(src))
                    .is_some_and(|src| src.attached_to == Some(TargetRef::Player(seat))),
                ControllerSelector::EntryChosenPermanent => {
                    rule_source.and_then(|src| self.characteristics.entry_chosen_permanent(src))
                        == Some(object)
                }
                ControllerSelector::ChosenPlayer => {
                    rule_source.and_then(|src| {
                        self.characteristics.entry_player_choices.get(&src).copied()
                    }) == Some(seat)
                }
                ControllerSelector::ChallengeDeck => {
                    self.characteristics.challenge_deck_seat == Some(seat)
                }
                ControllerSelector::ChallengeHeroes => self
                    .characteristics
                    .challenge_deck_seat
                    .is_some_and(|cd| cd != seat),
            }
        };
        let zone_ok = match selector.zone_scope {
            SelectorZoneScope::Stack(cs) => {
                card.zone() == ObjectZone::Stack && matches_seat_selector(cs, card.owner())
            }
            SelectorZoneScope::NonBattlefield(os) => {
                card.zone() != ObjectZone::Battlefield
                    && match os {
                        OwnerSelector::SourceController => card.owner() == rule_controller,
                        OwnerSelector::Opponents => card.owner() != rule_controller,
                    }
            }
            SelectorZoneScope::MultiZone { zones, owner } => {
                let zone_bit = match card.zone() {
                    ObjectZone::Battlefield => SelectorZoneScope::ZONE_BATTLEFIELD,
                    ObjectZone::Hand(_) => SelectorZoneScope::ZONE_HAND,
                    ObjectZone::Graveyard(_) => SelectorZoneScope::ZONE_GRAVEYARD,
                    ObjectZone::Library(_) => SelectorZoneScope::ZONE_LIBRARY,
                    ObjectZone::Exile => SelectorZoneScope::ZONE_EXILE,
                    ObjectZone::Stack => SelectorZoneScope::ZONE_STACK,
                    ObjectZone::Command => SelectorZoneScope::ZONE_COMMAND,
                    ObjectZone::Ante
                    | ObjectZone::OutsideTheGame(_)
                    | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => 0,
                };
                (zones & zone_bit) != 0 && matches_seat_selector(owner, card.owner())
            }
            SelectorZoneScope::Battlefield => true,
            SelectorZoneScope::Hand(cs) => {
                matches!(card.zone(), ObjectZone::Hand(s) if matches_seat_selector(cs, s))
            }
            SelectorZoneScope::Graveyard(cs) => {
                matches!(card.zone(), ObjectZone::Graveyard(s) if matches_seat_selector(cs, s))
            }
            SelectorZoneScope::Library(cs) => {
                matches!(card.zone(), ObjectZone::Library(s) if matches_seat_selector(cs, s))
            }
            SelectorZoneScope::Exile(cs) => {
                card.zone() == ObjectZone::Exile && matches_seat_selector(cs, owner)
            }
        };
        if !zone_ok {
            return false;
        }
        if let Some(req_token) = selector.token
            && card.is_token() != req_token
        {
            return false;
        }
        let ctrl_ok = match selector.controller {
            ControllerSelector::Any => true,
            ControllerSelector::SourceController => entering_controller == rule_controller,
            ControllerSelector::Opponents => entering_controller != rule_controller,
            ControllerSelector::OwnerIsSourceController => owner == rule_controller,
            ControllerSelector::OwnerIsOpponent => owner != rule_controller,
            ControllerSelector::SourceItself
            | ControllerSelector::SelfAtMaxSpeed
            | ControllerSelector::SourcePair => rule_source == Some(object),
            ControllerSelector::EnchantedPlayer => rule_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|src| src.attached_to == Some(TargetRef::Player(entering_controller))),
            ControllerSelector::EntryChosenPermanent => {
                rule_source.and_then(|src| self.characteristics.entry_chosen_permanent(src))
                    == Some(object)
            }
            ControllerSelector::ChosenPlayer => {
                rule_source
                    .and_then(|src| self.characteristics.entry_player_choices.get(&src).copied())
                    == Some(entering_controller)
            }
            ControllerSelector::ChallengeDeck => {
                self.characteristics.challenge_deck_seat == Some(entering_controller)
            }
            ControllerSelector::ChallengeHeroes => self
                .characteristics
                .challenge_deck_seat
                .is_some_and(|cd| cd != entering_controller),
        };
        if !ctrl_ok {
            return false;
        }
        if let Some(owner_sel) = selector.owner {
            let owner_ok = match owner_sel {
                OwnerSelector::SourceController => owner == rule_controller,
                OwnerSelector::Opponents => owner != rule_controller,
            };
            if !owner_ok {
                return false;
            }
        }
        let (
            types,
            supertypes,
            creatures,
            lands,
            artifacts,
            enchantments,
            planeswalkers,
            spells,
            colors,
            is_aura,
        ) = if let Some(view) = evaluated.get(object) {
            (
                view.current_types.clone(),
                view.current_supertypes.clone(),
                view.current_creature_subtypes.clone(),
                view.current_land_subtypes.clone(),
                view.current_artifact_subtypes.clone(),
                view.current_enchantment_subtypes.clone(),
                view.current_planeswalker_subtypes.clone(),
                view.current_spell_subtypes.clone(),
                view.current_colors.clone(),
                matches!(
                    view.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                ),
            )
        } else if let Some(prog) = self.prospective_definition(object) {
            (
                prog.card_types.clone(),
                prog.supertypes.clone(),
                prog.creature_subtypes.clone(),
                prog.land_subtypes.clone(),
                prog.artifact_subtypes.clone(),
                prog.enchantment_subtypes.clone(),
                prog.planeswalker_subtypes.clone(),
                prog.spell_subtypes.clone(),
                prog.defined_colors(),
                matches!(
                    prog.permanent().and_then(|perm| perm.attachment),
                    Some(crate::attachment::AttachmentKind::Aura(_))
                ),
            )
        } else {
            return false;
        };
        if !selector.required_types.iter().all(|t| types.contains(t))
            || (!selector.any_types.is_empty()
                && !selector.any_types.iter().any(|t| types.contains(t)))
            || selector.forbidden_types.iter().any(|t| types.contains(t))
            || !selector
                .required_supertypes
                .iter()
                .all(|s| supertypes.contains(s))
            || selector
                .forbidden_supertypes
                .iter()
                .any(|s| supertypes.contains(s))
        {
            return false;
        }
        if let Some(st) = selector.creature_subtype
            && !creatures.contains(&st)
        {
            return false;
        }
        if !selector.any_creature_subtypes.is_empty()
            && !selector
                .any_creature_subtypes
                .iter()
                .any(|st| creatures.contains(st))
        {
            return false;
        }
        if let Some(st) = selector.forbidden_creature_subtype
            && creatures.contains(&st)
        {
            return false;
        }
        if let Some(lt) = selector.land_subtype
            && !lands.contains(&lt)
        {
            return false;
        }
        if !selector.any_land_subtypes.is_empty()
            && !selector
                .any_land_subtypes
                .iter()
                .any(|lt| lands.contains(lt))
        {
            return false;
        }
        let has_sel_sub = |sub: SelectorSubtype| -> bool {
            match sub {
                SelectorSubtype::Creature(s) => creatures.contains(&s),
                SelectorSubtype::Land(s) => lands.contains(&s),
                SelectorSubtype::Artifact(s) => artifacts.contains(&s),
                SelectorSubtype::Enchantment(s) => enchantments.contains(&s),
                SelectorSubtype::Planeswalker(s) => planeswalkers.contains(&s),
                SelectorSubtype::Spell(s) => spells.contains(&s),
                SelectorSubtype::Aura => is_aura,
            }
        };
        if !selector.required_subtypes.iter().copied().all(has_sel_sub)
            || (!selector.any_subtypes.is_empty()
                && !selector.any_subtypes.iter().copied().any(has_sel_sub))
            || selector.forbidden_subtypes.iter().copied().any(has_sel_sub)
        {
            return false;
        }
        let color_bit = |c: crate::characteristics::Color| -> u8 {
            match c {
                crate::characteristics::Color::White => 1 << 0,
                crate::characteristics::Color::Blue => 1 << 1,
                crate::characteristics::Color::Black => 1 << 2,
                crate::characteristics::Color::Red => 1 << 3,
                crate::characteristics::Color::Green => 1 << 4,
            }
        };
        match selector.color {
            ColorFilter::Any => true,
            ColorFilter::Has(c) => colors.contains(&c),
            ColorFilter::AnyOf(mask) => colors.iter().any(|c| (color_bit(*c) & mask) != 0),
            ColorFilter::Lacks(c) => !colors.contains(&c),
            ColorFilter::LacksAll(mask) => colors.iter().all(|c| (color_bit(*c) & mask) == 0),
            ColorFilter::Colorless => colors.is_empty(),
            ColorFilter::Colored => !colors.is_empty(),
            ColorFilter::Monocolored => colors.len() == 1,
            ColorFilter::Multicolored => colors.len() >= 2,
        }
    }

    pub(super) fn entry_prohibited_by_static(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        entering_controller: SeatId,
    ) -> bool {
        let static_blocks = evaluated.objects.values().any(|perm| {
            if perm.zone != ObjectZone::Battlefield {
                return false;
            }
            let Some(perm_ctrl) = perm.controller else {
                return false;
            };
            Self::permanent_has_restriction(perm, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::ProhibitEntering(selector)
                        if self.matches_prohibit_entering_selector(
                            evaluated,
                            Some(perm.object),
                            perm_ctrl,
                            selector,
                            object,
                            entering_controller,
                        )
                )
            })
        });
        if static_blocks {
            return true;
        }
        let emblem_blocks = evaluated.emblem_rules.iter().any(|(ctrl, ab)| {
            matches!(
                ab,
                crate::characteristics::StaticContinuousAbility::Restriction {
                    rule: crate::characteristics::StaticRestriction::ProhibitEntering(selector),
                    ..
                } if self.matches_prohibit_entering_selector(
                    evaluated,
                    None,
                    *ctrl,
                    selector,
                    object,
                    entering_controller,
                )
            )
        });
        if emblem_blocks {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            self.active_temporary_static(active, evaluated)
                .is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::ProhibitEntering(
                                selector
                            ),
                            ..
                        } if self.matches_prohibit_entering_selector(
                            evaluated,
                            active.source_object,
                            active.controller,
                            selector,
                            object,
                            entering_controller,
                        )
                    )
                })
        })
    }

    fn apply_as_enters_spec_for(
        &mut self,
        object: ObjectId,
        controller: SeatId,
        entry: Option<&crate::stack_window::StackEntry>,
        spec: &crate::program::AsEntersSpec,
        cause: crate::occurrence::EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<crate::program::PublicZoneDestination>, EffectError> {
        let mut inline_succeeded = false;
        if !spec.body.instructions.is_empty() {
            let rep = event_replacement::EventBodyReplacement {
                source: Some(object),
                ability: crate::characteristics::StaticAbilityId(0),
                controller,
                affected_player: controller,
                optional: false,
                body: (*spec.body).clone(),
            };
            let (redirect, succeeded) =
                self.execute_as_enters_replacement_body(&rep, cause, append)?;
            inline_succeeded = succeeded;
            if let Some(redirect) = redirect {
                return Ok(Some(redirect));
            }
        }
        if let Some(cond) = spec.require_condition.as_deref() {
            let satisfied = if let crate::toolbox::ConditionExpr::Resolution(rc) = cond
                && matches!(
                    rc.left,
                    crate::program::ValueExpr::EventValue(
                        crate::program::EventValueKind::LastActionSucceeded
                    )
                ) {
                let lhs = RulesInteger::from(i64::from(inline_succeeded));
                let rhs = self.resolve_value_expr(controller, &rc.right)?;
                rc.comparison.evaluate(&lhs, &rhs)
            } else {
                self.eval_condition_expr_at(controller, entry, cond, self.resolution_cursor())?
            };
            if !satisfied {
                return Ok(Some(self.zone_dest_to_public_destination(
                    object,
                    spec.fallback_dest.as_ref(),
                )));
            }
        }
        Ok(None)
    }

    fn apply_as_enters_spec(
        &mut self,
        object: ObjectId,
        controller: SeatId,
        entry: Option<&crate::stack_window::StackEntry>,
        cause: crate::occurrence::EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<crate::program::PublicZoneDestination>, EffectError> {
        let Some(spec) = self
            .prospective_definition(object)
            .and_then(Program::permanent)
            .and_then(|permanent| permanent.as_enters_body.as_deref())
            .cloned()
        else {
            return Ok(None);
        };
        self.apply_as_enters_spec_for(object, controller, entry, &spec, cause, append)
    }

    #[allow(clippy::too_many_arguments)]
    fn play_land_settled(
        &self,
        expected: u64,
        actor: SeatId,
        land: ObjectId,
        turn: &TurnScheduler,
        choice: Option<crate::land::EntryChoice>,
        pay_life_choice: Option<bool>,
        destination: crate::program::PublicZoneDestination,
    ) -> Result<RulesTransition<Self, LandPlayRecord>, EffectError> {
        self.play_land_settled_inner(
            expected,
            actor,
            land,
            turn,
            choice,
            pay_life_choice,
            destination,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn play_land_settled_inner(
        &self,
        expected: u64,
        actor: SeatId,
        land: ObjectId,
        turn: &TurnScheduler,
        choice: Option<crate::land::EntryChoice>,
        pay_life_choice: Option<bool>,
        destination: crate::program::PublicZoneDestination,
        skip_as_enters_body: bool,
    ) -> Result<RulesTransition<Self, LandPlayRecord>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let (ext_land_allowed, consumed_land_ext) =
            self.zone_cast_ext_land_play_grant(land, actor)?;
        let permitted_outside_hand = self.may_play_from_exile(land, actor)
            || self.library_play_permitted(land, actor)?
            || ext_land_allowed
            || self.graveyard_land_play_permitted(land, actor)?;
        let flash = self
            .window
            .cards()
            .get(land)
            .filter(|source| source.zone() == ObjectZone::Hand(actor) || permitted_outside_hand)
            .and_then(|source| self.programs.get(&source.card_id()?))
            .and_then(|program| {
                if program.has_type(CardType::Land) {
                    Some(program)
                } else {
                    program
                        .modal_back
                        .as_deref()
                        .filter(|back| back.has_type(CardType::Land))
                }
            })
            .is_some_and(|program| program.printed_keywords.contains(&KeywordAbility::Flash));
        crate::actions::validate_land_timing(&self.window, Some(turn), actor, flash)?;
        let source = self
            .window
            .cards()
            .get(land)
            .ok_or(EffectError::UnknownObject)?;
        if source.zone() != ObjectZone::Hand(actor) && !permitted_outside_hand {
            return Err(EffectError::NotOwnHand);
        }
        if source.zone() == ObjectZone::Hand(actor)
            && self.characteristics.ext.program_hands.contains(&actor)
            && self
                .window
                .cards()
                .iter()
                .find(|c| c.zone() == ObjectZone::Hand(actor))
                .map(GameObject::id)
                != Some(source.id())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let front_program = source
            .card_id()
            .and_then(|card| self.programs.get(&card))
            .ok_or(EffectError::NotLand)?;
        let use_modal_back_land = if front_program.has_type(CardType::Land) {
            false
        } else if front_program
            .modal_back
            .as_deref()
            .is_some_and(|back| back.has_type(CardType::Land))
        {
            true
        } else {
            return Err(EffectError::NotLand);
        };
        let mut destination = destination;
        let mut as_enters_append = RulesJournal::default();
        let mut pre = self.clone();
        if destination == crate::program::PublicZoneDestination::Battlefield {
            let evaluated_before = pre.evaluated_characteristics()?;
            let cant_play_from_hand = source.zone() == ObjectZone::Hand(actor)
                && evaluated_before.objects.values().any(|perm| {
                    perm.zone == ObjectZone::Battlefield && perm.controller.is_some_and(|ctrl| {
                        Self::permanent_has_restriction(perm, |rule| {
                            matches!(
                                rule,
                                crate::characteristics::StaticRestriction::CantPlayFromHand(rel)
                                    if match rel {
                                        crate::program::PlayerRelation::Controller => actor == ctrl,
                                        crate::program::PlayerRelation::Opponent => actor != ctrl,
                                        crate::program::PlayerRelation::AnyParticipant => true,
                                    }
                            )
                        })
                    })
                });
            if cant_play_from_hand
                || pre.entry_prohibited_by_static(&evaluated_before, land, actor)
                || pre.land_play_prohibited_by_temp_rule(&evaluated_before, land, actor)
            {
                return Err(EffectError::CastingFromZoneProhibited);
            }
            let land_face = if use_modal_back_land {
                front_program.modal_back.as_deref().unwrap_or(front_program)
            } else {
                front_program
            };
            let skip_color_as_enters = matches!(choice, Some(crate::land::EntryChoice::Color(_)))
                && Self::definition_chooses_entry_color(land_face);
            if !skip_as_enters_body
                && !skip_color_as_enters
                && let Some(spec) = land_face
                    .permanent()
                    .and_then(|permanent| permanent.as_enters_body.as_deref())
                    .cloned()
                && let Some(redirect) = pre.apply_as_enters_spec_for(
                    land,
                    actor,
                    None,
                    &spec,
                    crate::occurrence::EventCause::LandPlay { actor },
                    &mut as_enters_append,
                )?
            {
                destination = redirect;
            }
        }
        let physical = destination
            .physical(Some(actor))
            .ok_or(EffectError::InconsistentProgram)?;
        let (window, mut record) = pre.window.record_land_play_replaced(
            pre.window.revision(),
            actor,
            land,
            physical,
            permitted_outside_hand,
        )?;
        let before = pre.rules_snapshot(Some(turn))?;
        let mut next = Self {
            revision,
            window,
            ..pre
        };
        if let Some((src_obj, ability_id, per_type)) = consumed_land_ext {
            if per_type {
                next.source_cast_type_uses
                    .entry((src_obj, ability_id))
                    .or_default()
                    .insert(CardType::Land);
            } else {
                next.source_cast_uses.insert((src_obj, ability_id));
            }
        }
        if destination == crate::program::PublicZoneDestination::Battlefield {
            if use_modal_back_land {
                next.window.enter_transformed(record.after.id())?;
            }
            next.stage_resolution_entry_choice(land, record.after.id())?;
            if let Some(pay) = pay_life_choice {
                next.entry_pay_life_choices.insert(record.after.id(), pay);
            }
            next.characteristics
                .transfer_object_state_track_ints(land, record.after.id());
            let play_origin = match source.zone() {
                ObjectZone::Hand(owner) if owner == actor => {
                    Some(crate::program::SourceZoneFilter::Hand)
                }
                ObjectZone::Graveyard(owner) => Some(if owner == actor {
                    crate::program::SourceZoneFilter::Graveyard
                } else {
                    crate::program::SourceZoneFilter::OpponentGraveyard
                }),
                ObjectZone::Exile => Some(crate::program::SourceZoneFilter::Exile),
                ObjectZone::Library(owner) if owner == actor => {
                    Some(crate::program::SourceZoneFilter::YourLibrary)
                }
                _ => None,
            };
            if let Some(origin) = play_origin {
                next.characteristics
                    .played_from_zone
                    .insert(record.after.id(), origin);
            }
            if let Some(ref c @ crate::land::EntryChoice::Chapter(_)) = choice {
                next.entry_choices.insert(record.after.id(), c.clone());
            }
            if let Some(crate::land::EntryChoice::Color(color)) = choice {
                let prog_opt = next.copiable_program(record.after.id());
                let allows_color = matches!(
                    prog_opt
                        .and_then(Program::permanent)
                        .and_then(|permanent| permanent.entry_tap),
                    Some(
                        crate::land::EntryTap::AlwaysChooseColor
                            | crate::land::EntryTap::AlwaysChooseColorExcept(_)
                            | crate::land::EntryTap::ChooseColor
                            | crate::land::EntryTap::ChooseColorExcept(_)
                    )
                ) || prog_opt.is_some_and(Self::definition_chooses_entry_color);
                if !allows_color {
                    return Err(EffectError::IllegalEntryColor);
                }
                next.entry_color_choices.insert(record.after.id(), color);
                if let Some(c) = color.color() {
                    next.characteristics
                        .entry_color_choices
                        .insert(record.after.id(), c);
                }
            }
            if let Some(ref c @ crate::land::EntryChoice::Reveal(_)) = choice {
                if !matches!(
                    next.copiable_program(record.after.id())
                        .and_then(Program::permanent)
                        .and_then(|permanent| permanent.entry_tap),
                    Some(
                        crate::land::EntryTap::UnlessRevealHandLandType(_, _)
                            | crate::land::EntryTap::UnlessRevealHandSubtype { .. },
                    )
                ) {
                    return Err(EffectError::InconsistentProgram);
                }
                next.entry_choices.insert(record.after.id(), c.clone());
            }
            if let Some(crate::land::EntryChoice::CreatureType(kind)) = choice {
                if !matches!(
                    next.copiable_program(record.after.id())
                        .and_then(Program::permanent)
                        .and_then(|permanent| permanent.entry_tap),
                    Some(crate::land::EntryTap::ChooseCreatureType)
                ) || next.creature_vocabulary.label(kind).is_none()
                {
                    return Err(EffectError::IllegalTarget);
                }
                next.entry_creature_type_choices
                    .insert(record.after.id(), kind);
            }
            if let Some(ref c @ crate::land::EntryChoice::PayLife(_)) = choice {
                if !matches!(
                    next.copiable_program(record.after.id())
                        .and_then(Program::permanent)
                        .and_then(|permanent| permanent.entry_tap),
                    Some(crate::land::EntryTap::UnlessPayLife(_))
                ) {
                    return Err(EffectError::InconsistentProgram);
                }
                next.entry_choices.insert(record.after.id(), c.clone());
            }
            if let Some(ref c @ crate::land::EntryChoice::OptionIndex(idx)) = choice {
                if !next
                    .copiable_program(record.after.id())
                    .and_then(Program::permanent)
                    .and_then(|permanent| permanent.entry_tap)
                    .is_some_and(|rule| {
                        rule.option_labels().is_some()
                            || matches!(rule, crate::land::EntryTap::ChooseProgramOptions { .. })
                    })
                {
                    return Err(EffectError::InconsistentProgram);
                }
                next.entry_choices.insert(record.after.id(), c.clone());
                next.characteristics
                    .entry_option_choices
                    .insert(record.after.id(), idx);
            }
            if let Some(ref c @ crate::land::EntryChoice::Opponent(seat)) = choice {
                if !matches!(
                    next.copiable_program(record.after.id())
                        .and_then(Program::permanent)
                        .and_then(|permanent| permanent.entry_tap),
                    Some(
                        crate::land::EntryTap::ChooseOpponent
                            | crate::land::EntryTap::ChoosePlayer
                            | crate::land::EntryTap::SiegeProtector
                            | crate::land::EntryTap::ChosenOpponentControls
                    )
                ) {
                    return Err(EffectError::InconsistentProgram);
                }
                next.entry_choices.insert(record.after.id(), c.clone());
                next.characteristics
                    .entry_player_choices
                    .insert(record.after.id(), seat);
            }
            if let Some(ref c @ crate::land::EntryChoice::CardName(index)) = choice {
                let Some(def) = next.copiable_program(record.after.id()) else {
                    return Err(EffectError::InconsistentProgram);
                };
                let Some(rule) = def
                    .permanent()
                    .and_then(|permanent| permanent.entry_tap)
                    .filter(|rule| {
                        matches!(
                            rule,
                            crate::land::EntryTap::ChooseCardName
                                | crate::land::EntryTap::ChooseNonlandCardName
                                | crate::land::EntryTap::ChooseCreatureCardName
                        )
                    })
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let Some(card_name) = next
                    .entry_card_names_for(rule, def)
                    .and_then(|table| table.get(index).cloned())
                else {
                    return Err(EffectError::IllegalTarget);
                };
                next.entry_choices.insert(record.after.id(), c.clone());
                next.characteristics
                    .named_cards
                    .insert(record.after.id(), card_name.as_str().to_owned());
            }
            if let Some(crate::land::EntryChoice::Text(text)) = choice {
                if text.trim().is_empty() {
                    return Err(EffectError::IllegalTarget);
                }
                next.entry_choices.insert(
                    record.after.id(),
                    crate::land::EntryChoice::Text(text.clone()),
                );
                next.characteristics
                    .record_entry_chosen_text(record.after.id(), text);
            }
            next.characteristics
                .register_battlefield_entry(record.after.id())?;
            if let Some(override_ctrl) = next.entry_controller_override(record.after.id())? {
                next.window
                    .set_entering_controller(record.after.id(), override_ctrl)?;
            }
            next.apply_entry_copy_overrides_for_batch(&[record.after.id()])?;
            next.apply_entry_counters(
                &before,
                record.after.id(),
                PowerToughnessCounters::default(),
                0,
            )?;
            record.after = next
                .window
                .cards()
                .get(record.after.id())
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
        }
        let movement = crate::object_identity::ObjectMovement {
            before: record.before.clone(),
            after: record.after.clone(),
        };
        let mut append = RulesJournal::default();
        if record.before.id() != record.after.id() {
            next.emit_from(
                crate::occurrence::EventCause::LandPlay { actor },
                &before,
                Some(turn),
                &mut append,
                |previous, current, controllers| {
                    Ok(vec![zone_occurrence_at(
                        previous,
                        current,
                        &movement,
                        crate::occurrence::ZoneReason::LandPlay,
                        controllers,
                    )?])
                },
            )?;
        }
        if record.after.zone() == ObjectZone::Battlefield {
            next.apply_entry_excess_sacrifice_replacements(
                &[record.after.id()],
                crate::occurrence::EventCause::LandPlay { actor },
                &mut append,
            )?;
        }
        if let Some(updated) = next.window.cards().get(record.after.id()) {
            record.after = updated.clone();
        }
        Ok(RulesTransition::new(next, record, append))
    }
    fn land_play_entry_frame(
        &self,
        work: &LandPlayWork,
    ) -> Result<Option<EntryChoiceFrame>, EffectError> {
        let chooser = self
            .prospective_entry_controllers
            .get(&work.land)
            .copied()
            .unwrap_or(work.actor);
        let Some(front) = self.prospective_definition(work.land) else {
            return Ok(None);
        };
        let land_face = if front.has_type(CardType::Land) {
            front
        } else if let Some(back) = front
            .modal_back
            .as_deref()
            .filter(|back| back.has_type(CardType::Land))
        {
            back
        } else {
            front
        };
        if work.choice.is_none() {
            if land_face
                .permanent()
                .and_then(|permanent| permanent.entry_tap)
                == Some(crate::land::EntryTap::ChooseModalFace)
            {
                return Ok(Some(EntryChoiceFrame {
                    revision: self.revision,
                    chooser,
                    object: work.land,
                    rule: crate::land::EntryTap::ChooseModalFace,
                    eligible_reveals: Vec::new(),
                    card_names: None,
                }));
            }
            if let Some(frame) =
                self.entry_choice_for_definition(chooser, work.land, land_face, true)?
            {
                return Ok(Some(frame));
            }
        }
        if work.pay_life_choice.is_none()
            && let Some(amount) = land_face
                .permanent()
                .and_then(|permanent| permanent.entry_tap_unless_pay_life)
        {
            return Ok(Some(EntryChoiceFrame {
                revision: self.revision,
                chooser,
                object: work.land,
                rule: crate::land::EntryTap::UnlessPayLife(amount),
                eligible_reveals: Vec::new(),
                card_names: None,
            }));
        }
        Ok(None)
    }
    fn object_entry_choice_frame(
        &self,
        chooser: SeatId,
        object: ObjectId,
    ) -> Result<Option<EntryChoiceFrame>, EffectError> {
        let chooser = self
            .prospective_entry_controllers
            .get(&object)
            .copied()
            .unwrap_or(chooser);
        let Some(definition) = self.prospective_definition(object) else {
            return Ok(None);
        };
        self.entry_choice_for_definition(chooser, object, definition, true)
    }

    fn definition_chooses_entry_color(definition: &Program) -> bool {
        definition.mana.iter().any(|ability| {
            let mut cursor = &ability.output;
            while let crate::mana::ManaOutput::Modified { output, .. } = cursor {
                cursor = output;
            }
            matches!(
                cursor,
                crate::mana::ManaOutput::SpecialColor(
                    crate::mana::SpecialColorYield::EntryChosenColor { .. }
                )
            )
        })
    }

    fn entry_choice_for_definition(
        &self,
        chooser: SeatId,
        object: ObjectId,
        definition: &Program,
        exclude_entering_card: bool,
    ) -> Result<Option<EntryChoiceFrame>, EffectError> {
        use crate::land::EntryTap;
        let Some(rule) = definition
            .permanent()
            .and_then(|permanent| permanent.entry_tap)
            .or_else(|| {
                self.floating_mana
                    .spell_entry_riot
                    .get(&object)
                    .is_some_and(|&count| count > 0)
                    .then_some(EntryTap::Riot)
            })
        else {
            return Ok(None);
        };
        let eligible_reveals = match rule {
            EntryTap::UnlessRevealHandLandType(a, b) => {
                let evaluated = self.evaluated_characteristics()?;
                self.window
                    .cards()
                    .iter()
                    .filter(|card| {
                        (!exclude_entering_card || card.id() != object)
                            && card.zone() == ObjectZone::Hand(chooser)
                            && card.card_id().is_some()
                            && evaluated.get(card.id()).is_some_and(|current| {
                                current.has_type(CardType::Land)
                                    && (current.current_land_subtypes.contains(&a.land_type())
                                        || current.current_land_subtypes.contains(&b.land_type()))
                            })
                    })
                    .map(GameObject::id)
                    .collect()
            }
            EntryTap::UnlessRevealHandSubtype {
                subtype,
                or_control,
            } => {
                let evaluated = self.evaluated_characteristics()?;
                let controls_matching = or_control
                    && evaluated.objects.values().any(|p| {
                        p.zone == ObjectZone::Battlefield
                            && p.controller == Some(chooser)
                            && p.current_creature_subtypes.contains(&subtype)
                    });
                if controls_matching {
                    if Self::definition_chooses_entry_color(definition) {
                        return Ok(Some(EntryChoiceFrame {
                            revision: self.revision,
                            chooser,
                            object,
                            rule: EntryTap::ChooseColor,
                            eligible_reveals: Vec::new(),
                            card_names: None,
                        }));
                    }
                    return Ok(None);
                }
                let reveals: Vec<ObjectId> = self
                    .window
                    .cards()
                    .iter()
                    .filter(|card| {
                        (!exclude_entering_card || card.id() != object)
                            && card.zone() == ObjectZone::Hand(chooser)
                            && card.card_id().is_some()
                            && evaluated.get(card.id()).is_some_and(|current| {
                                current.current_creature_subtypes.contains(&subtype)
                            })
                    })
                    .map(GameObject::id)
                    .collect();
                if reveals.is_empty() && Self::definition_chooses_entry_color(definition) {
                    return Ok(Some(EntryChoiceFrame {
                        revision: self.revision,
                        chooser,
                        object,
                        rule: EntryTap::AlwaysChooseColor,
                        eligible_reveals: Vec::new(),
                        card_names: None,
                    }));
                }
                reveals
            }
            EntryTap::ChoosePermanent { .. } => {
                let evaluated = self.evaluated_characteristics()?;
                let filter = definition.entry_choice_filter.as_deref().copied();
                let excluded = BTreeSet::new();
                let eligible: Vec<ObjectId> = evaluated
                    .objects
                    .values()
                    .filter(|p| {
                        p.zone == ObjectZone::Battlefield
                            && p.object != object
                            && filter.is_none_or(|f| {
                                self.matches_object_filter(
                                    f,
                                    p,
                                    chooser,
                                    Some(object),
                                    &excluded,
                                    &evaluated,
                                )
                            })
                    })
                    .map(|p| p.object)
                    .collect();
                if eligible.is_empty() {
                    return Ok(None);
                }
                eligible
            }
            EntryTap::ReadAhead { .. }
            | EntryTap::AlwaysChooseColor
            | EntryTap::AlwaysChooseColorExcept(_)
            | EntryTap::ChooseColor
            | EntryTap::ChooseColorExcept(_)
            | EntryTap::ChooseCreatureType
            | EntryTap::ChooseCardName
            | EntryTap::ChooseNonlandCardName
            | EntryTap::ChooseCreatureCardName
            | EntryTap::ChooseOpponent
            | EntryTap::ChoosePlayer
            | EntryTap::ChooseTwoPlayers
            | EntryTap::ChooseCardType
            | EntryTap::ChooseBasicLandType
            | EntryTap::ChooseOddOrEven
            | EntryTap::ChooseKhansOrDragons
            | EntryTap::ChooseOptions(_)
            | EntryTap::ChooseProgramOptions { .. }
            | EntryTap::Unleash
            | EntryTap::Riot
            | EntryTap::Tribute(_)
            | EntryTap::SiegeProtector
            | EntryTap::UnlessPayLife(_)
            | EntryTap::MayEnterTapped
            | EntryTap::ChooseText(_) => Vec::new(),
            _ => return Ok(None),
        };
        let chooser = if matches!(rule, EntryTap::Tribute(_)) {
            self.opponents_of(chooser)
                .ok()
                .and_then(|ops| ops.first().copied())
                .unwrap_or(chooser)
        } else {
            chooser
        };
        Ok(Some(EntryChoiceFrame {
            revision: self.revision,
            chooser,
            object,
            rule,
            eligible_reveals,
            card_names: self.entry_card_names_for(rule, definition),
        }))
    }
    fn valid_entry_choice(
        &self,
        frame: &EntryChoiceFrame,
        choice: crate::land::EntryChoice,
    ) -> bool {
        match (frame.rule, choice) {
            (
                crate::land::EntryTap::AlwaysChooseColorExcept(excluded)
                | crate::land::EntryTap::ChooseColorExcept(excluded),
                crate::land::EntryChoice::Color(color),
            ) => color != excluded && color != ManaType::Colourless,
            (
                crate::land::EntryTap::ChooseColor | crate::land::EntryTap::AlwaysChooseColor,
                crate::land::EntryChoice::Color(color),
            ) => color != ManaType::Colourless,
            (
                crate::land::EntryTap::ReadAhead { final_chapter },
                crate::land::EntryChoice::Chapter(n),
            ) => (1..=final_chapter).contains(&n),
            (
                crate::land::EntryTap::ChooseCreatureType,
                crate::land::EntryChoice::CreatureType(kind),
            ) => self.creature_vocabulary.label(kind).is_some(),
            (
                crate::land::EntryTap::ChooseCardName
                | crate::land::EntryTap::ChooseNonlandCardName
                | crate::land::EntryTap::ChooseCreatureCardName,
                crate::land::EntryChoice::CardName(index),
            ) => frame.card_names().get(index.0).is_some(),
            (
                crate::land::EntryTap::SiegeProtector | crate::land::EntryTap::ChooseOpponent,
                crate::land::EntryChoice::Opponent(player),
            ) => self
                .opponents_of(frame.chooser)
                .is_ok_and(|players| players.contains(&player)),
            (crate::land::EntryTap::ChoosePlayer, crate::land::EntryChoice::Opponent(player)) => {
                self.window.participants().contains(&player)
            }
            (rule, crate::land::EntryChoice::OptionIndex(idx))
                if rule.option_labels().is_some() =>
            {
                rule.option_labels()
                    .is_some_and(|labels| usize::from(idx) < labels.len())
            }
            (
                crate::land::EntryTap::ChooseProgramOptions { .. },
                crate::land::EntryChoice::OptionIndex(idx),
            ) => self
                .copiable_program(frame.object)
                .is_some_and(|p| usize::from(idx) < p.entry_choice_labels.len()),
            (
                crate::land::EntryTap::ChooseTwoPlayers,
                crate::land::EntryChoice::Players(players),
            ) => self.valid_distinct_players(players),
            (crate::land::EntryTap::ChooseText(_), crate::land::EntryChoice::Text(ref text)) => {
                !text.trim().is_empty()
            }
            (
                crate::land::EntryTap::ChoosePermanent { optional: true, .. },
                crate::land::EntryChoice::Reveal(None),
            ) => true,
            (
                crate::land::EntryTap::ChoosePermanent { .. }
                | crate::land::EntryTap::ChooseLinkedExileCard { .. },
                crate::land::EntryChoice::Reveal(Some(object)),
            ) => frame.eligible_reveals.contains(&object),
            (
                crate::land::EntryTap::UnlessRevealHandLandType(_, _)
                | crate::land::EntryTap::UnlessRevealHandSubtype { .. },
                crate::land::EntryChoice::Reveal(None),
            ) => true,
            (
                crate::land::EntryTap::UnlessRevealHandLandType(_, _)
                | crate::land::EntryTap::UnlessRevealHandSubtype { .. },
                crate::land::EntryChoice::Reveal(Some(object)),
            ) => frame.eligible_reveals.contains(&object),
            (crate::land::EntryTap::UnlessPayLife(_), crate::land::EntryChoice::PayLife(false)) => {
                true
            }
            (
                crate::land::EntryTap::UnlessPayLife(amount),
                crate::land::EntryChoice::PayLife(true),
            ) => {
                amount > 0
                    && self
                        .life
                        .get(frame.chooser)
                        .is_some_and(|life| *life >= i64::from(amount).into())
            }
            _ => false,
        }
    }
    pub(crate) fn begin_land_play(
        &self,
        expected: u64,
        actor: SeatId,
        land: ObjectId,
        turn: &TurnScheduler,
        choice: Option<crate::land::EntryChoice>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let source = self
            .window
            .cards()
            .get(land)
            .ok_or(EffectError::UnknownObject)?;
        if source.zone() != ObjectZone::Hand(actor)
            && !self.may_play_from_exile(land, actor)
            && !self.library_play_permitted(land, actor)?
            && !self.graveyard_land_play_permitted(land, actor)?
        {
            return Err(EffectError::NotOwnHand);
        }
        if self
            .evaluated_characteristics()
            .is_ok_and(|eval| self.land_play_prohibited_by_temp_rule(&eval, land, actor))
        {
            return Err(EffectError::CastingFromZoneProhibited);
        }
        if source.zone() == ObjectZone::Hand(actor)
            && self.temporary_rules.iter().any(|active| {
                !active.consumed
                    && active.resolved_players.contains(&actor)
                    && (matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                            kind: crate::program::TempPlayerRestrictionKind::CantPlayFromHand,
                            ..
                        }
                    ) || (matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                            kind:
                                crate::program::TempPlayerRestrictionKind::RevealedCardCantBePlayed,
                            ..
                        }
                    ) && active.resolved_objects.contains(&land)))
            })
        {
            return Err(EffectError::CastingFromZoneProhibited);
        }
        let program = source
            .card_id()
            .and_then(|id| self.programs.get(&id))
            .ok_or(EffectError::NotLand)?;
        let land_face = if program.has_type(CardType::Land) {
            program
        } else if let Some(back) = program
            .modal_back
            .as_deref()
            .filter(|back| back.has_type(CardType::Land))
        {
            back
        } else {
            return Err(EffectError::NotLand);
        };
        let flash = land_face.printed_keywords.contains(&KeywordAbility::Flash);
        crate::actions::validate_land_timing(&self.window, Some(turn), actor, flash)?;
        let land_mana_payment = if let Some(cost) = land_face.printed_mana_cost() {
            let mut auto_spend = Vec::new();
            for (&mana_type, required) in &cost.required {
                if required.is_positive() {
                    if self.unrestricted_mana(actor, mana_type) < *required {
                        return Err(EffectError::InsufficientMana);
                    }
                    auto_spend.push(ManaSpend {
                        mana_type,
                        amount: required.clone(),
                    });
                }
            }
            let mut gen_needed = cost.generic.clone();
            for mana_type in ManaType::ALL {
                if !gen_needed.is_positive() {
                    break;
                }
                let already = auto_spend
                    .iter()
                    .find(|s| s.mana_type == mana_type)
                    .map_or_else(|| RulesInteger::from(0), |s| s.amount.clone());
                let avail = self.unrestricted_mana(actor, mana_type).minus(&already);
                if avail.is_positive() {
                    let take = avail.min(gen_needed.clone());
                    gen_needed = gen_needed.minus(&take);
                    if let Some(existing) = auto_spend.iter_mut().find(|s| s.mana_type == mana_type)
                    {
                        existing.amount = existing.amount.plus(&take);
                    } else {
                        auto_spend.push(ManaSpend {
                            mana_type,
                            amount: take,
                        });
                    }
                }
            }
            if gen_needed.is_positive() {
                return Err(EffectError::InsufficientMana);
            }
            let auto_payment = ManaPayment {
                from_lots: Default::default(),
                spend: auto_spend,
            };
            let spend = self.prepare_mana_payment(cost, Some(&auto_payment), actor)?;
            Some(spend)
        } else {
            None
        };
        let batch = self.begin_zone_replacements_with_entry(
            zone_replacement::AuthorizedZoneBatch {
                cause: crate::occurrence::EventCause::LandPlay { actor },
                action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                intents: vec![zone_replacement::ZoneMoveIntent {
                    before: land,
                    reason: crate::occurrence::ZoneReason::LandPlay,
                }],
            },
            Some(&BTreeMap::from([(land, actor)])),
        )?;
        let mut next = self.clone();
        next.revision = revision;
        if let Some(spend) = &land_mana_payment {
            next.spend_mana_lots(actor, spend, &[], None)?;
            next.debit_mana(actor, spend);
        }
        let work = LandPlayWork {
            actor,
            land,
            turn: turn.clone(),
            choice,
            pay_life_choice: None,
            batch,
        };
        if let Some(ref choice) = work.choice {
            let mut probe = work.clone();
            probe.choice = None;
            let frame = next
                .land_play_entry_frame(&probe)?
                .ok_or(EffectError::IllegalTarget)?;
            if !self.valid_entry_choice(&frame, choice.clone()) {
                return Err(EffectError::IllegalTarget);
            }
        }
        next.pending_work = Some(PendingWork::LandPlay(Box::new(work)));
        next.progress_land_play()
    }
    fn progress_land_play(mut self) -> Result<RuleProgress, EffectError> {
        let Some(PendingWork::LandPlay(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if let Some(frame) = work.batch.progress(self.revision)? {
            self.pending_work = Some(PendingWork::LandPlay(work));
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame,
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                RulesJournal::default(),
            ));
        }
        let fresh = self.begin_zone_replacements_with_entry(
            zone_replacement::AuthorizedZoneBatch {
                cause: crate::occurrence::EventCause::LandPlay { actor: work.actor },
                action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                intents: vec![zone_replacement::ZoneMoveIntent {
                    before: work.land,
                    reason: crate::occurrence::ZoneReason::LandPlay,
                }],
            },
            Some(&BTreeMap::from([(work.land, work.actor)])),
        )?;
        work.batch.verify_initial(fresh)?;
        self.prospective_entry_copies
            .extend(work.batch.entry_copies());
        self.prospective_entry_controllers
            .extend(work.batch.entry_controllers());
        let destination = work.batch.destination(work.land)?;
        if destination == crate::program::PublicZoneDestination::Battlefield
            && let Some(frame) = self.land_play_entry_frame(&work)?
        {
            self.pending_work = Some(PendingWork::LandPlay(work));
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame: EffectDecision::EntryChoice(frame),
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                RulesJournal::default(),
            ));
        }
        let mut sacrifices = RulesJournal::default();
        work.batch.commit_devour(&mut self, &mut sacrifices)?;
        if destination == crate::program::PublicZoneDestination::Battlefield
            && let Some(front) = self.prospective_definition(work.land)
        {
            let land_face = if front.has_type(CardType::Land) {
                front
            } else if let Some(back) = front
                .modal_back
                .as_deref()
                .filter(|back| back.has_type(CardType::Land))
            {
                back
            } else {
                front
            };
            let skip_color_as_enters =
                matches!(work.choice, Some(crate::land::EntryChoice::Color(_)))
                    && Self::definition_chooses_entry_color(land_face);
            if !skip_color_as_enters
                && let Some(spec) = land_face
                    .permanent()
                    .and_then(|permanent| permanent.as_enters_body.as_deref())
                    .cloned()
                && as_enters_flow::as_enters_instructions_need_prompt(&spec.body.instructions)
            {
                return self.begin_land_play_as_enters_body_work(
                    work.actor,
                    work.land,
                    work.turn,
                    work.choice,
                    work.pay_life_choice,
                    destination,
                    spec,
                    sacrifices,
                );
            }
        }
        let (mut state, record, append) = self
            .play_land_settled(
                self.revision,
                work.actor,
                work.land,
                &work.turn,
                work.choice,
                work.pay_life_choice,
                destination,
            )?
            .into_parts();
        sacrifices.append(append);
        let append = sacrifices;
        state.completed_land_play = Some(record);
        Ok(RuleProgress::new(
            state,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                completion: RuleCompletion::LandPlay,
                journal: DamageJournal::default(),
                declarations: vec![],
                assignments: vec![],
                permanent_entry: None,
                draws: DrawJournal::default(),
            },
            append,
        ))
    }
    /// Cross-layer overflow fault injection; absent from production builds.
    #[cfg(test)]
    pub(crate) fn set_test_revision(&mut self, revision: u64) {
        self.revision = revision;
    }
    #[cfg(test)]
    pub(crate) fn set_test_characteristic_timestamp(&mut self, next: u64) {
        self.characteristics.qualification_set_next_timestamp(next);
    }
    #[cfg(test)]
    pub(crate) fn set_test_publication_event(&mut self, next: u64) {
        self.triggers.set_test_next_event(next);
    }
    #[cfg(test)]
    pub(crate) fn set_test_publication_instance(&mut self, next: u64) {
        self.triggers.set_test_next_instance(next);
    }
    #[cfg(test)]
    pub(crate) fn set_test_window_revision(&mut self, revision: u64) {
        self.window.set_test_revision(revision);
    }
    #[cfg(test)]
    pub(crate) fn set_test_stack_next_entry(&mut self, next_entry: u64) {
        self.window.set_test_next_entry(next_entry);
    }
    #[cfg(test)]
    pub(crate) fn set_test_object_allocator(&mut self, value: u64, identity: bool) {
        if identity {
            self.window.set_test_next_object_identity(value);
        } else {
            self.window.set_test_object_revision(value);
        }
    }
    #[cfg(test)]
    pub(crate) fn set_test_mana_revision(&mut self, revision: u64) -> ManaColorChoice {
        self.revision = revision;
        let Some(PendingWork::ManaColor(work)) = &mut self.pending_work else {
            panic!("mana fault injection needs a color choice")
        };
        work.frame.revision = revision;
        work.frame.clone()
    }
    #[cfg(test)]
    pub(crate) fn set_test_priority_revision(&mut self, revision: u64) {
        self.window.set_test_priority_revision(revision);
    }
    /// Execute the selected supported stack payload. Identity and creature-type checks
    /// are computed natively, not supplied as caller booleans. Leaves CR 117.5
    /// pending so lethal creatures remain until settle_checks, not mid-resolution.
    /// Receipt-dropping direct-fixture convenience; never used by root adoption.
    pub fn resolve_top(&self, expected: u64) -> Result<Self, EffectError> {
        self.resolve_with_choice(expected, None)
    }
    /// Explicit resolution-time target decision when copying a targeted body.
    /// Receipt-dropping direct-fixture convenience; root uses the preserving continuation.
    ///
    /// # Errors
    /// Returns the underlying resolution/frame/choice error. An unused choice
    /// after automatic completion returns `UnexpectedCopyChoice`; another actual
    /// pending frame returns its required-choice error.
    pub fn resolve_top_with_copy_choice(
        &self,
        expected: u64,
        actor: SeatId,
        choice: CopyTargetChoice,
    ) -> Result<Self, EffectError> {
        self.resolve_with_choice(expected, Some((actor, choice)))
    }
    fn resolve_with_choice(
        &self,
        expected: u64,
        copy_choice: Option<(SeatId, CopyTargetChoice)>,
    ) -> Result<Self, EffectError> {
        let progress = self.begin_resolution(expected)?;
        match progress.into_parts() {
            (state, RuleResult::Complete { .. }, _) => {
                if copy_choice.is_some() {
                    return Err(EffectError::UnexpectedCopyChoice);
                }
                Ok(state)
            }
            (
                state,
                RuleResult::Pending {
                    frame: EffectDecision::CopyTargets(frame),
                    ..
                },
                _,
            ) => {
                let (actor, choice) = copy_choice.ok_or(EffectError::CopyChoiceRequired)?;
                match state
                    .resume_rule(
                        state.revision(),
                        &EffectDecision::CopyTargets(frame),
                        actor,
                        DecisionReply::CopyTargets(choice),
                        None,
                    )?
                    .into_parts()
                {
                    (state, RuleResult::Complete { .. }, _) => Ok(state),
                    (_, RuleResult::Pending { frame, .. }, _) => Err(frame.required_choice_error()),
                }
            }
            (_, RuleResult::Pending { frame, .. }, _) => Err(frame.required_choice_error()),
        }
    }
    /// CR 702.174c: If an instant or sorcery spell with gift had its gift promised,
    /// deliver the gift to the chosen opponent before any other effects of the spell.
    fn prepend_promised_gift_instruction(&mut self, entry: &crate::stack_window::StackEntry) {
        if !entry.cast_summary().gift_promised || entry.cast_summary().gift_recipient.is_none() {
            return;
        }
        let gift_kind = match entry.kind() {
            StackKind::CardSpell(id) => self.copiable_program(*id).and_then(|p| p.gift),
            StackKind::SpellCopy { copied_from, .. } => self
                .window
                .spell_object(entry)
                .and_then(|id| self.copiable_program(id))
                .and_then(|p| p.gift)
                .or_else(|| {
                    self.window
                        .entries()
                        .iter()
                        .find(|e| e.id() == *copied_from)
                        .and_then(|orig| self.window.spell_object(orig))
                        .and_then(|id| self.copiable_program(id))
                        .and_then(|p| p.gift)
                }),
            _ => None,
        };
        let Some(gift_kind) = gift_kind else {
            return;
        };
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry.id()) {
            for instruction in &mut payload.body.instructions {
                instruction.shift_jumps(1, 0);
            }
            payload.body.instructions.insert(
                0,
                Instruction::MutatePlayer(Box::new(
                    crate::toolbox::MutatePlayerSpec::deliver_gift(gift_kind),
                )),
            );
        }
    }

    /// Run the target gate once for instructions, or complete an ordinary
    /// targetless permanent, then return to the shared supported check boundary.
    pub fn begin_resolution(&self, expected: u64) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        if let Some(entry) = self.window.resolving() {
            if self
                .payloads
                .get(&entry.id())
                .and_then(StackPayload::body)
                .is_some_and(|body| {
                    body.target == BodyTarget::None
                        || body.target.is_multi_target()
                        || body
                            .permanent_target_bounds()
                            .or_else(|| body.ordered_any_target_bounds())
                            .is_some_and(|(minimum, _)| minimum == 0)
                })
                && entry.targets().targets().is_empty()
            {
                let mut next = self.clone();
                next.revision = revision;
                if let StackKind::ActivatedAbility { source }
                | StackKind::TriggeredAbility { source } = entry.kind()
                {
                    let count = next
                        .characteristics
                        .ability_resolutions_by_source_this_turn
                        .entry(source.id())
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                let mut results = ResolutionResults::default();
                let mut exiled_target = None;
                let mut env = crate::toolbox::ExecEnv::new();
                if let Some(binding) = next
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                {
                    for (slot, ids) in &binding.bound_env_objects {
                        env.bind(*slot, crate::toolbox::ExecValue::Objects(ids.clone()));
                    }
                }
                if let Some(StackPayload::Instructions(payload)) = next.payloads.get(&entry.id())
                    && (payload.body.target.is_multi_target() || !payload.slot_clauses.is_empty())
                {
                    let current = next.evaluated_characteristics()?;
                    next.bind_multi_target_env(entry, payload, None, &current, &mut env);
                }
                if let Some(StackPayload::Instructions(payload)) = next.payloads.get(&entry.id())
                    && let Some(ctx) = &payload.reflexive_context
                {
                    results.last_sacrificed_creature = ctx.last_sacrificed_creature.clone();
                    results.last_sacrificed_mv = ctx.last_sacrificed_mv.clone();
                    results.discarded_types = ctx.discarded_types.clone();
                    results.last_moved_objects = ctx.last_moved_objects.clone();
                    results.last_moved_controllers = ctx.last_moved_controllers.clone();
                    results.last_action_count = ctx.last_action_count.clone();
                    results.last_action_lki = ctx.last_action_lki.clone();
                    results.last_action_snapshots = ctx.last_action_snapshots.clone();
                    results.last_destroyed_lki = ctx.last_destroyed_lki.clone();
                    results.parent_trigger_objects = ctx.parent_trigger_objects.clone();
                    results.paid_energy = ctx.paid_energy.clone();
                    exiled_target = ctx.exiled_target.clone();
                }
                next.prepend_promised_gift_instruction(entry);
                next.pending_work = Some(PendingWork::Resolution(ResolutionCursor {
                    revealed_piles: None,
                    chosen_opponent: None,
                    chosen_damage_recipient: None,
                    chosen_damage_source: None,
                    damage_offer_opponents: None,
                    vowed_creatures: Default::default(),
                    meld_pair: None,
                    manifest_remaining: None,
                    random_selection: None,
                    results,
                    chosen_effect_color: None,
                    chosen_option_index: None,
                    pending_sticker_kind: None,
                    chosen_distinct_colors: Vec::new(),
                    chosen_mana_split: None,
                    tempting_token_offer: None,
                    destroyed_permanents: None,
                    chosen_loyalty_removals: None,
                    discarded_nonland_mana_value: None,
                    env,
                    pending_prompt_frame: None,
                    pending_prompt_reply: None,
                    pending_zone_op_selected: None,
                    pending_zone_op_batch: None,
                    impulse: ImpulseState::default(),
                    entry: entry.id(),
                    instruction: 0,
                    last_created_tokens: Vec::new(),
                    chosen_token_equipment: None,
                    found_spells: Vec::new(),
                    largest_discard: None,
                    exiled_target,
                    remembered_permanent: None,
                    values: BTreeMap::new(),
                    chosen_creature_types: BTreeSet::new(),
                    current_loop_creature_type: None,
                    prompt_chosen_objects: BTreeSet::new(),
                }));
                return next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                );
            }
            if !matches!(
                self.payloads.get(&entry.id()),
                Some(StackPayload::Permanent)
            ) || !entry.targets().targets().is_empty()
            {
                return Err(EffectError::WrongPhase);
            }
            if self.window.spell_object(entry).is_none() {
                return Err(EffectError::InconsistentProgram);
            }
            let mut next = self.clone();
            next.revision = revision;
            return next.resolve_permanent_entry(entry);
        }
        let entry = self
            .window
            .checking_targets()
            .ok_or(EffectError::WrongPhase)?
            .clone();
        if entry.targets().targets().is_empty() {
            return Err(EffectError::InconsistentProgram);
        }
        let current = self.evaluated_characteristics()?;
        let source = self.spell_or_ability_source(&entry, &current);
        let mut next = self.clone();
        next.revision = revision;
        let mut checks = if let Some(StackPayload::Instructions(payload)) =
            self.payloads.get(&entry.id())
            && (payload.body.target.is_multi_target() || !payload.slot_clauses.is_empty())
        {
            self.check_multi_target_resolution_legality(&entry, payload, &current, &source)?
        } else {
            let mut checks = Vec::with_capacity(entry.targets().targets().len());
            for bound in entry.targets().targets() {
                let choice = bound.choice();
                let legal = self.existing_entry_target_legal(&entry, choice, &current, &source)?;
                checks.push(TargetCheck {
                    target: choice.id,
                    legal,
                });
            }
            checks
        };
        if let Some(body) = self.payloads.get(&entry.id()).and_then(StackPayload::body)
            && body.has_multi_target_constraints()
        {
            let chosen: Vec<TargetRef> = entry
                .targets()
                .targets()
                .iter()
                .map(|bound| bound.choice().target)
                .collect();
            // CR 608.2b: if all targets remain individually legal but their relational
            // constraint (shared card type or differing controllers) is now violated,
            // both targets are illegal so the spell or ability fails to resolve cleanly.
            if chosen.len() >= 2
                && checks.iter().all(|check| check.legal)
                && self
                    .validate_multi_target_constraints(body, &chosen, &current)
                    .is_err()
            {
                for check in &mut checks {
                    check.legal = false;
                }
            }
        }
        next.window =
            next.window
                .check_resolution_targets(next.window.revision(), entry.id(), checks)?;
        if next
            .window
            .target_assessment()
            .ok_or(EffectError::InconsistentProgram)?
            .permission()
            == ResolutionPermission::AllTargetsIllegal
        {
            if next
                .payloads
                .get(&entry.id())
                .and_then(StackPayload::body)
                .is_some_and(|b| b.resolves_if_target_illegal)
            {
                next.window.resolve_despite_illegal_targets(entry.id())?;
            } else {
                if next.mutating_spell(&entry).is_some()
                    || (matches!(entry.kind(), StackKind::CardSpell(object) if next.characteristics.bestowed_spells.remove(object)))
                {
                    next.window.resolve_as_untargeted_permanent(entry.id())?;
                    return next.resolve_permanent_entry(&entry);
                }
                let mut append = RulesJournal::default();
                if let Some(frame) = next.begin_or_complete_resolution_exit(
                    &entry,
                    crate::occurrence::EntryCompletion::AllTargetsIllegal,
                    None,
                    &mut append,
                )? {
                    return Ok(RuleProgress::new(
                        next,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal: DamageJournal::default(),
                            declarations: vec![],
                            assignments: vec![],
                            draws: DrawJournal::default(),
                        },
                        append,
                    ));
                }
                return Ok(RuleProgress::new(
                    next,
                    RuleResult::Complete {
                        checks: CheckJournal::default(),
                        completion: RuleCompletion::Resolution,
                        declarations: vec![],
                        assignments: vec![],
                        journal: DamageJournal::default(),
                        permanent_entry: None,
                        draws: DrawJournal::default(),
                    },
                    append,
                ));
            }
        }
        if let Some(frame) = next.mutation_frame() {
            return Ok(RuleProgress::new(
                next,
                RuleResult::Pending {
                    frame: EffectDecision::Mutation(frame),
                    checks: CheckJournal::default(),
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                RulesJournal::default(),
            ));
        }
        if self.aura_on_stack(&entry).is_some() {
            return next.resolve_permanent_entry(&entry);
        }
        if let StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } =
            entry.kind()
        {
            let count = next
                .characteristics
                .ability_resolutions_by_source_this_turn
                .entry(source.id())
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        let mut results = ResolutionResults::default();
        let mut exiled_target = None;
        if let Some(StackPayload::Instructions(payload)) = next.payloads.get(&entry.id())
            && let Some(ctx) = &payload.reflexive_context
        {
            results.last_sacrificed_creature = ctx.last_sacrificed_creature.clone();
            results.last_sacrificed_mv = ctx.last_sacrificed_mv.clone();
            results.discarded_types = ctx.discarded_types.clone();
            results.last_moved_objects = ctx.last_moved_objects.clone();
            results.last_moved_controllers = ctx.last_moved_controllers.clone();
            results.last_action_count = ctx.last_action_count.clone();
            results.last_action_lki = ctx.last_action_lki.clone();
            results.last_action_snapshots = ctx.last_action_snapshots.clone();
            results.last_destroyed_lki = ctx.last_destroyed_lki.clone();
            results.parent_trigger_objects = ctx.parent_trigger_objects.clone();
            results.paid_energy = ctx.paid_energy.clone();
            exiled_target = ctx.exiled_target.clone();
        }
        for bound in entry.targets().targets() {
            if let TargetRef::Object(id) = bound.choice().target
                && let Some(lki) = next.capture_target_lki(id, &current)
            {
                results.target_lki.insert(id, lki);
            }
        }
        let mut env = next
            .payloads
            .get(&entry.id())
            .and_then(|p| match p {
                StackPayload::Instructions(payload) => payload.reflexive_context.as_ref(),
                _ => None,
            })
            .map_or_else(crate::toolbox::ExecEnv::new, |ctx| ctx.env.clone());
        if let Some(binding) = next
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
        {
            for (slot, ids) in &binding.bound_env_objects {
                env.bind(*slot, crate::toolbox::ExecValue::Objects(ids.clone()));
            }
        }
        if let Some(StackPayload::Instructions(payload)) = next.payloads.get(&entry.id())
            && (payload.body.target.is_multi_target() || !payload.slot_clauses.is_empty())
        {
            let assessment = next.window.target_assessment();
            next.bind_multi_target_env(&entry, payload, assessment, &current, &mut env);
        }
        next.prepend_promised_gift_instruction(&entry);
        next.pending_work = Some(PendingWork::Resolution(ResolutionCursor {
            revealed_piles: None,
            chosen_opponent: None,
            chosen_damage_recipient: None,
            chosen_damage_source: None,
            damage_offer_opponents: None,
            vowed_creatures: Default::default(),
            meld_pair: None,
            manifest_remaining: None,
            random_selection: None,
            results,
            chosen_effect_color: None,
            chosen_option_index: None,
            pending_sticker_kind: None,
            chosen_distinct_colors: Vec::new(),
            chosen_mana_split: None,
            tempting_token_offer: None,
            destroyed_permanents: None,
            chosen_loyalty_removals: None,
            discarded_nonland_mana_value: None,
            env,
            pending_prompt_frame: None,
            pending_prompt_reply: None,
            pending_zone_op_selected: None,
            pending_zone_op_batch: None,
            impulse: ImpulseState::default(),
            entry: entry.id(),
            instruction: 0,
            last_created_tokens: Vec::new(),
            chosen_token_equipment: None,
            found_spells: Vec::new(),
            largest_discard: None,
            exiled_target,
            remembered_permanent: None,
            values: BTreeMap::new(),
            chosen_creature_types: BTreeSet::new(),
            current_loop_creature_type: None,
            prompt_chosen_objects: BTreeSet::new(),
        }));
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            RulesJournal::default(),
        )
    }
    /// Privileged native continuation evidence, not a stepping or wire API.
    pub fn instruction_index(&self) -> Option<usize> {
        self.resolution_state().map(|cursor| cursor.instruction())
    }
    fn resolve_permanent_entry(
        mut self,
        entry: &crate::stack_window::StackEntry,
    ) -> Result<RuleProgress, EffectError> {
        let object = self
            .window
            .spell_object(entry)
            .ok_or(EffectError::InconsistentProgram)?;
        if !self.settled_entry_destinations.contains_key(&object) {
            let batch = self.begin_zone_replacements_with_entry(
                zone_replacement::AuthorizedZoneBatch {
                    cause: crate::occurrence::EventCause::ResolutionCompleted {
                        entry: entry.id(),
                        completion: crate::occurrence::EntryCompletion::Resolved,
                    },
                    action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                    intents: vec![zone_replacement::ZoneMoveIntent {
                        before: object,
                        reason: crate::occurrence::ZoneReason::PermanentResolution,
                    }],
                },
                Some(&BTreeMap::from([(object, entry.controller())])),
            )?;
            self.pending_work = Some(PendingWork::PermanentEntry(Box::new(PermanentEntryWork {
                entry: entry.clone(),
                object,
                batch,
            })));
            return self.progress_permanent_entry();
        }
        let mut destination = self
            .settled_entry_destinations
            .remove(&object)
            .ok_or(EffectError::InconsistentProgram)?;
        if entry.bought_back() && destination == crate::program::PublicZoneDestination::Battlefield
        {
            destination = crate::program::PublicZoneDestination::Hand;
        }
        if destination == crate::program::PublicZoneDestination::Battlefield
            && let Some(frame) = self.copied_spell_aura_frame(entry, object)?
        {
            if frame.domain.is_empty() {
                self.prospective_entry_copies.remove(&object);
                self.prospective_entry_controllers.remove(&object);
                destination = crate::program::PublicZoneDestination::Graveyard;
            } else {
                self.settled_entry_destinations.insert(object, destination);
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::LinkedAuraChoice(frame),
                        declarations: vec![],
                        assignments: vec![],
                        journal: DamageJournal::default(),
                        draws: DrawJournal::default(),
                    },
                    RulesJournal::default(),
                ));
            }
        }
        if destination == crate::program::PublicZoneDestination::Battlefield
            && let Some(frame) = self.entry_choice_frame()?
        {
            self.settled_entry_destinations.insert(object, destination);
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame: EffectDecision::EntryChoice(frame),
                    declarations: vec![],
                    assignments: vec![],
                    journal: DamageJournal::default(),
                    draws: DrawJournal::default(),
                },
                RulesJournal::default(),
            ));
        }
        let mut append = RulesJournal::default();
        if destination == crate::program::PublicZoneDestination::Battlefield
            && let Some(spec) = self
                .prospective_definition(object)
                .and_then(Program::permanent)
                .and_then(|permanent| permanent.as_enters_body.as_deref())
                .cloned()
        {
            if as_enters_flow::as_enters_instructions_need_prompt(&spec.body.instructions) {
                return self.begin_as_enters_body_work(entry, object, destination, spec, append);
            }
            if let Some(redirect) = self.apply_as_enters_spec_for(
                object,
                entry.controller(),
                Some(entry),
                &spec,
                crate::occurrence::EventCause::ResolutionCompleted {
                    entry: entry.id(),
                    completion: crate::occurrence::EntryCompletion::Resolved,
                },
                &mut append,
            )? {
                destination = redirect;
            }
        }
        self.finish_permanent_entry_after_as_enters(entry, object, destination, append)
    }
    pub(super) fn finish_permanent_entry_after_as_enters(
        mut self,
        entry: &crate::stack_window::StackEntry,
        object: ObjectId,
        destination: crate::program::PublicZoneDestination,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        let carried_as_enters_effects =
            if destination == crate::program::PublicZoneDestination::Battlefield {
                self.characteristics
                    .take_resolved_effects_for_object(object)
            } else {
                Vec::new()
            };
        let movement = self
            .complete_at_cut(
                entry,
                crate::occurrence::EntryCompletion::Resolved,
                Some(
                    destination
                        .physical(Some(entry.controller()))
                        .ok_or(EffectError::InconsistentProgram)?,
                ),
                &mut append,
            )?
            .ok_or(EffectError::InconsistentProgram)?;
        let carried_turn_face_up = self
            .characteristics
            .pending_turn_face_up_before_events
            .remove(&entry.id());
        if destination == crate::program::PublicZoneDestination::Battlefield {
            if let Some(flags) = carried_turn_face_up {
                self.characteristics
                    .turn_face_up_before_events
                    .insert(movement.after.id(), flags);
            }
            self.damage_state.propagate_permanent_spell_identity(
                entry.id(),
                movement.before.id(),
                movement.after.id(),
            );
            let before_obj = crate::damage::DamageSourceId::Object(movement.before.id());
            let before_copy = crate::damage::DamageSourceId::SpellCopy(entry.id());
            let after_obj = crate::damage::DamageSourceId::Object(movement.after.id());
            for active in &mut self.temporary_rules {
                if let Some(sources) = &mut active.chosen_damage_sources
                    && (sources.contains(&before_obj) || sources.contains(&before_copy))
                {
                    sources.insert(after_obj);
                }
            }
            self.characteristics
                .transfer_stickers(movement.before.id(), movement.after.id());
            self.characteristics
                .transfer_stored_die_results(movement.before.id(), movement.after.id());
            self.object_tags
                .transfer_sticker_tags(movement.before.id(), movement.after.id());
            for (parts, dur) in carried_as_enters_effects {
                let mut affected = BTreeSet::new();
                affected.insert(movement.after.id());
                self.characteristics
                    .add_effect_for_objects(entry.id(), affected, parts, dur)?;
            }
        }
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                completion: RuleCompletion::Resolution,
                declarations: vec![],
                assignments: vec![],
                permanent_entry: (destination
                    == crate::program::PublicZoneDestination::Battlefield)
                    .then_some(PermanentEntryRecord {
                        entry: entry.id(),
                        before: movement.before,
                        after: movement.after,
                    }),
                journal: DamageJournal::default(),
                draws: DrawJournal::default(),
            },
            append,
        ))
    }
    fn progress_permanent_entry(mut self) -> Result<RuleProgress, EffectError> {
        let Some(PendingWork::PermanentEntry(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if let Some(frame) = work.batch.progress(self.revision)? {
            self.pending_work = Some(PendingWork::PermanentEntry(work));
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame,
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                RulesJournal::default(),
            ));
        }
        let fresh = self.begin_zone_replacements_with_entry(
            zone_replacement::AuthorizedZoneBatch {
                cause: crate::occurrence::EventCause::ResolutionCompleted {
                    entry: work.entry.id(),
                    completion: crate::occurrence::EntryCompletion::Resolved,
                },
                action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                intents: vec![zone_replacement::ZoneMoveIntent {
                    before: work.object,
                    reason: crate::occurrence::ZoneReason::PermanentResolution,
                }],
            },
            Some(&BTreeMap::from([(work.object, work.entry.controller())])),
        )?;
        work.batch.verify_initial(fresh)?;
        self.prospective_entry_copies
            .extend(work.batch.entry_copies());
        self.prospective_entry_controllers
            .extend(work.batch.entry_controllers());
        self.settled_entry_destinations
            .insert(work.object, work.batch.destination(work.object)?);
        let mut append = RulesJournal::default();
        work.batch.commit_devour(&mut self, &mut append)?;
        let (state, result, entry_append) = self.resolve_permanent_entry(&work.entry)?.into_parts();
        append.append(entry_append);
        Ok(RuleProgress::new(state, result, append))
    }
    fn current_instruction(&self) -> Result<&Instruction, EffectError> {
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?;
        if self.window.resolving().map(|entry| entry.id()) != Some(cursor.entry) {
            return Err(EffectError::WrongResolutionFrame);
        }
        self.payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|program| program.get(cursor.instruction))
            .ok_or(EffectError::InconsistentProgram)
    }
    fn keyword_entry_candidate(
        &self,
        instruction: &Instruction,
        entry: &crate::stack_window::StackEntry,
    ) -> Result<Option<(ObjectId, SeatId, crate::occurrence::ZoneReason)>, EffectError> {
        use crate::occurrence::ZoneReason;
        match instruction {
            Instruction::MutateObject(spec) => match &spec.op {
                crate::toolbox::ObjectMutation::Unearth
                | crate::toolbox::ObjectMutation::Ninjutsu => {
                    let (StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source }) = entry.kind()
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let (zone, reason) =
                        if matches!(spec.op, crate::toolbox::ObjectMutation::Unearth) {
                            (
                                ObjectZone::Graveyard(entry.controller()),
                                ZoneReason::UnearthReturn,
                            )
                        } else {
                            (source.zone(), ZoneReason::NinjutsuEntry)
                        };
                    Ok(self
                        .window
                        .cards()
                        .get(source.id())
                        .filter(|object| object.zone() == zone)
                        .map(|_| (source.id(), entry.controller(), reason)))
                }
                crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                    keyword @ (crate::program::CounterKeyword::Persist
                    | crate::program::CounterKeyword::Undying),
                ) => {
                    let Some(binding) = self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                    else {
                        return Ok(None);
                    };
                    let [cause] = binding.causes.members() else {
                        return Ok(None);
                    };
                    let crate::occurrence::TriggerRelated::ZoneChange { before, after } =
                        &cause.related
                    else {
                        return Ok(None);
                    };
                    if !keyword.eligible_at_death(before) {
                        return Ok(None);
                    }
                    let object = after.object.id();
                    let Some(card) = self.window.cards().get(object) else {
                        return Ok(None);
                    };
                    let owner = card.owner();
                    if card.zone() != ObjectZone::Graveyard(owner) || card.card_id().is_none() {
                        return Ok(None);
                    }
                    let reason = if *keyword == crate::program::CounterKeyword::Persist {
                        ZoneReason::PersistReturn
                    } else {
                        ZoneReason::UndyingReturn
                    };
                    Ok(Some((object, owner, reason)))
                }
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }
    fn entry_choice_frame(&self) -> Result<Option<EntryChoiceFrame>, EffectError> {
        let entry = self.window.resolving().ok_or(EffectError::WrongPhase)?;
        let (object, chooser) = if self.resolution_cursor().is_some() {
            match self.current_instruction()? {
                Instruction::MutateObject(spec) => match &spec.op {
                    operation @ (crate::toolbox::ObjectMutation::Unearth
                    | crate::toolbox::ObjectMutation::Ninjutsu) => {
                        let (StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source }) = entry.kind()
                        else {
                            return Ok(None);
                        };
                        let zone = if matches!(operation, crate::toolbox::ObjectMutation::Unearth) {
                            ObjectZone::Graveyard(entry.controller())
                        } else {
                            ObjectZone::Hand(entry.controller())
                        };
                        if self
                            .window
                            .cards()
                            .get(source.id())
                            .is_none_or(|card| card.zone() != zone)
                        {
                            return Ok(None);
                        }
                        (source.id(), entry.controller())
                    }
                    crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                        keyword @ (crate::program::CounterKeyword::Persist
                        | crate::program::CounterKeyword::Undying),
                    ) => {
                        let Some(binding) = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                        else {
                            return Ok(None);
                        };
                        let [cause] = binding.causes.members() else {
                            return Ok(None);
                        };
                        let crate::occurrence::TriggerRelated::ZoneChange { before, after } =
                            &cause.related
                        else {
                            return Ok(None);
                        };
                        if !keyword.eligible_at_death(before) {
                            return Ok(None);
                        }
                        let object = after.object.id();
                        let Some(card) = self.window.cards().get(object) else {
                            return Ok(None);
                        };
                        let owner = card.owner();
                        if card.zone() != ObjectZone::Graveyard(owner) {
                            return Ok(None);
                        }
                        (object, owner)
                    }
                    _ => return Ok(None),
                },
                _ => return Ok(None),
            }
        } else {
            let Some(object) = self.window.spell_object(entry) else {
                return Ok(None);
            };
            (object, entry.controller())
        };
        if self.resolution_entry_choices.contains_key(&object) {
            return Ok(None);
        }
        self.object_entry_choice_frame(chooser, object)
    }

    fn copied_spell_aura_frame(
        &self,
        entry: &crate::stack_window::StackEntry,
        object: ObjectId,
    ) -> Result<Option<LinkedAuraChoiceFrame>, EffectError> {
        if self.resolution_aura_choices.contains_key(&object)
            || !entry.targets().targets().is_empty()
        {
            return Ok(None);
        }
        let Some(copy) = self.prospective_entry_copies.get(&object) else {
            return Ok(None);
        };
        let chooser = self
            .prospective_entry_controllers
            .get(&object)
            .copied()
            .unwrap_or(entry.controller());
        Ok(self
            .token_aura_domain(
                &copy.definition,
                chooser,
                &self.evaluated_characteristics()?,
            )
            .map(|domain| LinkedAuraChoiceFrame {
                revision: self.revision,
                chooser,
                object,
                domain,
            }))
    }
    fn graveyard_aura_entry_frame(&self) -> Result<Option<LinkedAuraChoiceFrame>, EffectError> {
        let cur_op = self.current_instruction()?;
        let is_target_bf_return = matches!(
            cur_op,
            Instruction::ZoneOp(spec)
                if matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
                    && matches!(spec.destination, crate::toolbox::ZoneDest::Battlefield { .. })
        );
        if !is_target_bf_return {
            return Ok(None);
        }
        let entry = self.window.resolving().ok_or(EffectError::WrongPhase)?;
        let TargetRef::Object(object) = self.instruction_target(entry)?.choice().target else {
            return Ok(None);
        };
        if self.resolution_aura_choices.contains_key(&object) {
            return Ok(None);
        }
        let evaluated = self.evaluated_characteristics()?;
        let chooser = self
            .prospective_entry_controllers
            .get(&object)
            .copied()
            .unwrap_or(entry.controller());
        let Some(domain) = self.linked_aura_domain(object, chooser, &evaluated) else {
            return Ok(None);
        };
        Ok(Some(LinkedAuraChoiceFrame {
            revision: self.revision,
            chooser,
            object,
            domain,
        }))
    }
    fn stage_resolution_entry_choice(
        &mut self,
        old: ObjectId,
        new: ObjectId,
    ) -> Result<(), EffectError> {
        if let Some(copy) = self.prospective_entry_copies.remove(&old) {
            self.characteristics
                .entry_copies
                .insert(new, copy.definition);
            if copy.extra_counters > 0 {
                self.copy_entry_counters.insert(new, copy.extra_counters);
            }
            if !copy.extra_typed_counters.is_empty() {
                self.copy_entry_typed_counters
                    .insert(new, copy.extra_typed_counters);
            }
            if let Some(rider) = copy.on_copy_rider {
                self.pending_copy_riders.insert(new, rider);
            }
            if copy.until_end_of_turn {
                self.characteristics.until_eot_entry_copies.insert(new);
            }
            if copy.until_turned_face_down {
                self.characteristics
                    .until_turned_face_down_entry_copies
                    .insert(new);
            }
        }
        if let Some(controller) = self.prospective_entry_controllers.remove(&old) {
            if self
                .copiable_program(new)
                .and_then(Program::permanent)
                .is_some_and(|p| p.entry_tap == Some(crate::land::EntryTap::ChosenOpponentControls))
            {
                self.entry_choices
                    .insert(new, crate::land::EntryChoice::Opponent(controller));
                self.characteristics
                    .entry_player_choices
                    .insert(new, controller);
            } else {
                self.window.set_entering_controller(new, controller)?;
            }
        }
        if let Some(count) = self.prospective_devour_counters.remove(&old) {
            self.prospective_devour_counters.insert(new, count);
        }
        if let Some(count) = self.prospective_amplify_counters.remove(&old) {
            self.prospective_amplify_counters.insert(new, count);
        }
        if let Some(staged) = self.prospective_as_enters_counters.remove(&old) {
            self.prospective_as_enters_counters.insert(new, staged);
        }
        if let Some(num) = self.characteristics.entry_chosen_numbers.remove(&old) {
            self.characteristics.entry_chosen_numbers.insert(new, num);
        }
        self.characteristics
            .transfer_object_state_track_ints(old, new);
        if let Some(name) = self.characteristics.named_cards.remove(&old) {
            self.characteristics.named_cards.insert(new, name);
        }
        if let Some(text) = self.characteristics.entry_chosen_texts.remove(&old) {
            self.characteristics.entry_chosen_texts.insert(new, text);
        }
        if let Some(text) = self.characteristics.ext.entry_chosen_text.remove(&old) {
            self.characteristics.ext.entry_chosen_text.insert(new, text);
        }
        if let Some(ty) = self.characteristics.entry_chosen_card_types.remove(&old) {
            self.characteristics.entry_chosen_card_types.insert(new, ty);
        }
        if let Some(mt) = self.entry_color_choices.remove(&old) {
            self.entry_color_choices.insert(new, mt);
        }
        if let Some(ct) = self.entry_creature_type_choices.remove(&old) {
            self.entry_creature_type_choices.insert(new, ct);
        }
        if let Some(color) = self.characteristics.entry_color_choices.remove(&old) {
            self.characteristics.entry_color_choices.insert(new, color);
            let mt = match color {
                crate::characteristics::Color::White => ManaType::White,
                crate::characteristics::Color::Blue => ManaType::Blue,
                crate::characteristics::Color::Black => ManaType::Black,
                crate::characteristics::Color::Red => ManaType::Red,
                crate::characteristics::Color::Green => ManaType::Green,
            };
            self.entry_color_choices.entry(new).or_insert(mt);
        }
        if let Some(mask) = self.characteristics.entry_color_masks.remove(&old) {
            self.characteristics.entry_color_masks.insert(new, mask);
        }
        if let Some(player) = self.characteristics.entry_player_choices.remove(&old) {
            self.characteristics
                .entry_player_choices
                .insert(new, player);
        }
        if let Some(opt) = self.characteristics.entry_option_choices.remove(&old) {
            self.characteristics.entry_option_choices.insert(new, opt);
        }
        let moved_player_opts: Vec<(SeatId, u8)> = self
            .characteristics
            .entry_player_option_choices
            .range((old, SeatId(0))..=(old, SeatId(u32::MAX)))
            .map(|(&(_, seat), &opt)| (seat, opt))
            .collect();
        for (seat, opt) in moved_player_opts {
            self.characteristics
                .entry_player_option_choices
                .remove(&(old, seat));
            self.characteristics
                .entry_player_option_choices
                .insert((new, seat), opt);
        }
        if let Some(perm) = self.characteristics.entry_chosen_permanents.remove(&old) {
            self.characteristics
                .entry_chosen_permanents
                .insert(new, perm);
        }
        if let Some(snap) = self
            .characteristics
            .entry_chosen_permanent_snapshots
            .remove(&old)
        {
            self.characteristics
                .entry_chosen_permanent_snapshots
                .insert(new, snap);
        }
        if let Some(pw) = self.characteristics.entry_planeswalker_types.remove(&old) {
            self.characteristics
                .entry_planeswalker_types
                .insert(new, pw);
        }
        if let Some(lt) = self.characteristics.entry_land_types.remove(&old) {
            self.characteristics.entry_land_types.insert(new, lt);
        }
        if let Some(choice) = self.resolution_entry_choices.remove(&old) {
            match choice {
                crate::land::EntryChoice::Color(color) => {
                    self.entry_color_choices.insert(new, color);
                    if let Some(c) = color.color() {
                        self.characteristics.entry_color_choices.insert(new, c);
                    }
                }
                reveal @ (crate::land::EntryChoice::Players(_)
                | crate::land::EntryChoice::Opponent(_)
                | crate::land::EntryChoice::Reveal(_)
                | crate::land::EntryChoice::Chapter(_)
                | crate::land::EntryChoice::CardName(_)
                | crate::land::EntryChoice::PayLife(_)
                | crate::land::EntryChoice::OptionIndex(_)) => {
                    if let crate::land::EntryChoice::OptionIndex(idx) = reveal {
                        self.characteristics.entry_option_choices.insert(new, idx);
                        if self
                            .window
                            .cards()
                            .get(new)
                            .and_then(|c| c.card_id())
                            .and_then(|cid| self.programs.get(&cid))
                            .and_then(|p| p.permanent())
                            .and_then(|perm| perm.entry_tap)
                            .is_some_and(|tap| {
                                matches!(
                                    tap,
                                    crate::land::EntryTap::ChooseOptions(opts)
                                        if opts == crate::land::BASIC_LAND_TYPE_PAIR_LABELS.as_slice()
                                )
                            })
                            && let Some((first, _second)) =
                                crate::land::decode_basic_land_type_pair(idx)
                        {
                            self.characteristics.entry_land_types.insert(new, first);
                        }
                    } else if let crate::land::EntryChoice::Opponent(seat) = reveal {
                        self.characteristics.entry_player_choices.insert(new, seat);
                    } else if let crate::land::EntryChoice::CardName(index) = reveal
                        && let Some(card_name) = self.resolve_entry_card_name(new, index)
                    {
                        self.characteristics
                            .named_cards
                            .insert(new, card_name.as_str().to_owned());
                    }
                    self.entry_choices.insert(new, reveal);
                }
                crate::land::EntryChoice::CreatureType(kind) => {
                    self.entry_creature_type_choices.insert(new, kind);
                }
                crate::land::EntryChoice::Text(text) => {
                    self.characteristics
                        .record_entry_chosen_text(new, text.clone());
                    self.entry_choices
                        .insert(new, crate::land::EntryChoice::Text(text));
                }
            }
        }
        Ok(())
    }
    fn begin_battlefield_entry_replacement(
        &mut self,
        object: ObjectId,
        controller: SeatId,
        reason: crate::occurrence::ZoneReason,
    ) -> Result<(), EffectError> {
        // CR 800.4b leaves the object in its current zone before any entry replacements.
        if !self.window.participants().contains(&controller) {
            return self.advance_instruction();
        }
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?
            .clone();
        let batch = self.begin_zone_replacements_with_entry(
            zone_replacement::AuthorizedZoneBatch {
                cause: crate::occurrence::EventCause::Instruction {
                    entry: cursor.entry,
                    instruction: cursor.instruction,
                },
                action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                intents: vec![zone_replacement::ZoneMoveIntent {
                    before: object,
                    reason,
                }],
            },
            Some(&BTreeMap::from([(object, controller)])),
        )?;
        let Some(PendingWork::Resolution(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        self.pending_work = Some(PendingWork::BattlefieldEntry(Box::new(
            BattlefieldEntryWork {
                cursor,
                object,
                controller,
                reason,
                action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                batch,
            },
        )));
        Ok(())
    }
    fn begin_hand_return_replacement(
        &mut self,
        object: ObjectId,
        controller: SeatId,
    ) -> Result<(), EffectError> {
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?
            .clone();
        let action = crate::program::ZoneActionKind::EffectReturnSelected;
        let reason = crate::occurrence::ZoneReason::ReturnToOwnersHand;
        let batch = self.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
            cause: crate::occurrence::EventCause::Instruction {
                entry: cursor.entry,
                instruction: cursor.instruction,
            },
            action,
            intents: vec![zone_replacement::ZoneMoveIntent {
                before: object,
                reason,
            }],
        })?;
        let Some(PendingWork::Resolution(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        self.pending_work = Some(PendingWork::BattlefieldEntry(Box::new(
            BattlefieldEntryWork {
                cursor,
                object,
                controller,
                reason,
                action,
                batch,
            },
        )));
        Ok(())
    }
    fn progress_battlefield_entry(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<Option<EffectDecision>, EffectError> {
        let Some(PendingWork::BattlefieldEntry(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if let Some(frame) = work.batch.progress(self.revision)? {
            self.pending_work = Some(PendingWork::BattlefieldEntry(work));
            return Ok(Some(frame));
        }
        let input = zone_replacement::AuthorizedZoneBatch {
            cause: crate::occurrence::EventCause::Instruction {
                entry: work.cursor.entry,
                instruction: work.cursor.instruction,
            },
            action: work.action,
            intents: vec![zone_replacement::ZoneMoveIntent {
                before: work.object,
                reason: work.reason,
            }],
        };
        let fresh = if work.action == crate::program::ZoneActionKind::EffectEnterBattlefield {
            self.begin_zone_replacements_with_entry(
                input,
                Some(&BTreeMap::from([(work.object, work.controller)])),
            )?
        } else {
            self.begin_zone_replacements(input)?
        };
        work.batch.verify_initial(fresh)?;
        self.prospective_entry_copies
            .extend(work.batch.entry_copies());
        self.prospective_entry_controllers
            .extend(work.batch.entry_controllers());
        let destination = work.batch.destination(work.object)?;
        work.batch.commit_devour(self, append)?;
        self.settled_entry_destinations
            .insert(work.object, destination);
        self.pending_work = Some(PendingWork::Resolution(work.cursor));
        Ok(None)
    }
    fn advance_instruction(&mut self) -> Result<(), EffectError> {
        self.draw_replacement = None;
        let cursor = self
            .resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?;
        cursor.results.sampled_graveyard_cards = None;
        cursor.chosen_damage_recipient = None;
        cursor.instruction = cursor
            .instruction
            .checked_add(1)
            .ok_or(EffectError::InconsistentProgram)?;
        Ok(())
    }
    /// Return the stack entry corresponding to `entry`'s source spell, if it is still on the stack.
    pub(in crate::effects) fn stack_entry_for_source(
        &self,
        entry: &crate::stack_window::StackEntry,
    ) -> Option<StackEntryId> {
        let source_obj = match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            StackKind::CardSpell(id) => Some(*id),
            _ => None,
        }?;
        self.window
            .entries()
            .iter()
            .find(|s| matches!(s.kind(), StackKind::CardSpell(cid) if *cid == source_obj))
            .map(crate::stack_window::StackEntry::id)
    }

    pub(in crate::effects) fn triggering_stack_entry(
        &self,
        entry: StackEntryId,
    ) -> Option<StackEntryId> {
        self.execution_bindings(entry)
            .and_then(|b| b.trigger.as_ref())
            .and_then(|t| t.causes.members().first())
            .and_then(|m| match &m.related {
                crate::occurrence::TriggerRelated::TargetingEntry(id)
                | crate::occurrence::TriggerRelated::SpellCopied { entry: id, .. } => Some(*id),
                crate::occurrence::TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                _ => None,
            })
    }

    pub(in crate::effects) fn copy_resolution_frame(&self) -> Result<CopyResolution, EffectError> {
        let entry = self.window.resolving().ok_or(EffectError::WrongPhase)?;
        let original = if matches!(
            self.current_instruction()?,
            Instruction::StackOp(spec)
                if matches!(spec.op, crate::toolbox::StackOpKind::CopyCapturedAbility)
        ) {
            self.delayed_ability_source(entry.id())?.original()
        } else if matches!(
            self.current_instruction()?,
            Instruction::StackOp(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::CopyOnCast(_)
                        | crate::toolbox::StackOpKind::Copy {
                            interactive_retarget: true,
                            ability_mode: false,
                            ..
                        }
                )
        ) && self.copying_original(entry.id()).is_some()
        {
            self.copying_original(entry.id())
                .ok_or(EffectError::WrongResolutionFrame)?
        } else if let Instruction::StackOp(spec) = self.current_instruction()?
            && spec.is_interactive_copy_or_retarget()
        {
            match spec.target {
                crate::toolbox::StackTargetSelector::Bound(binding) => self
                    .resolution_cursor()
                    .and_then(|c| c.env.target_stack_entries(binding).into_iter().next())
                    .ok_or(EffectError::InconsistentProgram)?,
                crate::toolbox::StackTargetSelector::Source => {
                    self.stack_entry_for_source(entry)
                        .ok_or(EffectError::InconsistentProgram)?
                }
                crate::toolbox::StackTargetSelector::Triggering => self
                    .triggering_stack_entry(entry.id())
                    .ok_or(EffectError::InconsistentProgram)?,
                _ => {
                    let bound = self.instruction_target(entry)?;
                    let TargetRef::Stack(original) = bound.choice().target else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    original
                }
            }
        } else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let bound_retarget_chooser = if let Instruction::StackOp(spec) =
            self.current_instruction()?
            && let crate::toolbox::StackOpKind::Retarget { chooser, .. } = &spec.op
        {
            if let Some(rp) = chooser {
                self.resolving_player_identity_at(*rp, self.resolution_cursor())
                    .ok()
            } else if matches!(spec.target, crate::toolbox::StackTargetSelector::Bound(_)) {
                self.window
                    .entries()
                    .iter()
                    .find(|s| s.id() == original)
                    .map(|s| s.controller())
            } else {
                None
            }
        } else {
            None
        };
        Ok(CopyResolution {
            revision: self.revision,
            entry: entry.id(),
            original,
            target_ordinal: match self.payloads.get(&entry.id()) {
                Some(StackPayload::Instructions(payload)) => self
                    .copy_creature_order_len(entry.id())
                    .unwrap_or(payload.pending_copy_targets.len()),
                _ => return Err(EffectError::WrongResolutionFrame),
            },
            chooser: bound_retarget_chooser
                .or_else(|| self.copy_chooser(entry.id()))
                .unwrap_or(entry.controller()),
            instruction: self
                .instruction_index()
                .ok_or(EffectError::WrongResolutionFrame)?,
        })
    }
    /// Resume the exact current instruction, then continue the rest of its program.
    /// One supplied copy choice; additional choices return an atomic required-input error.
    /// Receipt-dropping direct-fixture convenience; root uses resume_rule.
    pub fn resume_copy_resolution(
        &self,
        expected: u64,
        frame: &CopyResolution,
        actor: SeatId,
        choice: CopyTargetChoice,
    ) -> Result<Self, EffectError> {
        match self
            .resume_rule(
                expected,
                &EffectDecision::CopyTargets(frame.clone()),
                actor,
                DecisionReply::CopyTargets(choice),
                None,
            )?
            .into_parts()
        {
            (state, RuleResult::Complete { .. }, _) => Ok(state),
            (_, RuleResult::Pending { frame, .. }, _) => Err(frame.required_choice_error()),
        }
    }
    fn continue_linked_returns(
        mut self,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let mut append = RulesJournal::default();
        self.finish_linked_return_if_ready(&mut append)?;
        if let Some(frame) = self.linked_return_decision()? {
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame,
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        if let Some(mut cast) = self.deferred_cast.take() {
            let reserved_unrestricted = Self::reserved_unrestricted_from_spend(
                &cast.receipt.spend,
                &cast.receipt.restricted_mana,
            );
            cast.resources = self.pay_cast_resources(
                &cast.resources,
                cast.entry,
                turn,
                &reserved_unrestricted,
                &mut append,
            )?;
            if self.has_pending_cost_or_linked() {
                self.deferred_cast = Some(cast);
                let frame = if let Some(frame) = self.pending_cast_cost_decision() {
                    frame
                } else {
                    self.linked_return_decision()?
                        .ok_or(EffectError::InconsistentProgram)?
                };
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame,
                        journal: DamageJournal::default(),
                        declarations: vec![],
                        assignments: vec![],
                        draws: DrawJournal::default(),
                    },
                    append,
                ));
            }
            let (assisted_by, combined_spend) =
                if let Some(ref helper_receipt) = cast.assist_receipt {
                    self.debit_mana_at_cut(helper_receipt, true, turn, &mut append)?;
                    let mut total = cast.receipt.spend.clone();
                    total.extend(helper_receipt.spend.iter().cloned());
                    (Some(helper_receipt.payer), total)
                } else {
                    (None, cast.receipt.spend.clone())
                };
            self.debit_mana_at_cut(&cast.receipt, true, turn, &mut append)?;
            self.completed_deferred_receipts = Some((cast.receipt.clone(), None));
            let copy_source = if cast.copy_source_needed {
                let prior = self
                    .cast_history
                    .as_ref()
                    .map_or_else(|| 0.into(), |history| history.spells.clone());
                Some(Box::new(self.capture_copy_source(cast.entry, prior)?))
            } else {
                None
            };
            let completed = self.rules_snapshot(turn)?;
            let modal_choice = self.record_modal_choice_if_any(
                cast.entry,
                cast.actor,
                self.window
                    .stack_entry_by_id(cast.entry)
                    .and_then(|e| self.entry_source_object(Some(e))),
            );
            self.emit_from(
                crate::occurrence::EventCause::CastCompleted { entry: cast.entry },
                &completed,
                turn,
                &mut append,
                |_, current, _| {
                    let mut value = current.cast_occurrence(
                        cast.entry,
                        cast.actor,
                        &combined_spend,
                        cast.mana_value,
                    )?;
                    value.copy_source = copy_source;
                    value.assisted_by = assisted_by;
                    let mut events = vec![crate::occurrence::RulesOccurrence::CastCompleted(
                        Box::new(value),
                    )];
                    if let Some(choice) = modal_choice {
                        events.push(choice);
                    }
                    Ok(events)
                },
            )?;
        }
        if let Some((owner, receipt)) = self.deferred_selected_activation.take() {
            self.finish_selected_activation(owner, receipt, &mut append)?;
        }
        if let Some(deferred) = self.deferred_activation.take() {
            self.debit_mana_at_cut(&deferred.receipt, false, None, &mut append)?;
            self.completed_deferred_receipts =
                Some((deferred.receipt.clone(), Some(deferred.activation.clone())));
            let complete = self.rules_snapshot(None)?;
            let activation = deferred.activation;
            let modal_choice = self
                .window
                .stack_entry_by_id(activation.entry)
                .map(|e| e.controller())
                .and_then(|actor| {
                    self.record_modal_choice_if_any(
                        activation.entry,
                        actor,
                        Some(activation.source.id()),
                    )
                });
            let is_mana_ability = matches!(
                self.payloads.get(&activation.entry),
                Some(StackPayload::Instructions(payload)) if payload.is_activated_mana_ability
            );
            let activation_entry = activation.entry;
            let activation_controller = activation.controller;
            self.emit_from(
                crate::occurrence::EventCause::ActivatedAbilityCompleted {
                    entry: activation.entry,
                    ability: activation.ability,
                },
                &complete,
                None,
                &mut append,
                |_, _, _| {
                    let mut events = if is_mana_ability {
                        vec![crate::occurrence::RulesOccurrence::ManaAbility {
                            source: activation.source,
                            ability: crate::mana::ManaAbilityRef::Printed(
                                crate::mana::ManaAbilityId(activation.ability.0),
                            ),
                            controller: activation_controller,
                        }]
                    } else {
                        vec![crate::occurrence::RulesOccurrence::ActivatedAbility {
                            entry: activation.entry,
                            source: activation.source,
                            ability: activation.ability,
                        }]
                    };
                    if let Some(choice) = modal_choice {
                        events.push(choice);
                    }
                    Ok(events)
                },
            )?;
            if is_mana_ability {
                self.window = self.window.promote_top_to_immediate_mana_resolution(
                    self.window.revision(),
                    activation_entry,
                )?;
            }
        }
        if matches!(self.pending_work, Some(PendingWork::Checks(_))) {
            return self.progress_checks(CheckJournal::default(), append, turn);
        }
        if let Some(frame) = self.pending_resolution_decision() {
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame,
                    journal: DamageJournal::default(),
                    declarations: vec![],
                    assignments: vec![],
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        if self.pending_work.is_some() {
            return self.progress_rules(
                DamageJournal::default(),
                vec![],
                vec![],
                DrawJournal::default(),
                append,
            );
        }
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                completion: RuleCompletion::LinkedReturn,
                journal: DamageJournal::default(),
                declarations: vec![],
                assignments: vec![],
                permanent_entry: None,
                draws: DrawJournal::default(),
            },
            append,
        ))
    }
    fn finish_mana_continuation(
        mut self,
        mut journal: DamageJournal,
        declarations: Vec<CombatDeclarationRecord>,
        assignments: Vec<CombatAssignmentRecord>,
        draws: DrawJournal,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        if self.settle_departed_payer(&mut append)? {
            return self.progress_rules(journal, declarations, assignments, draws, append);
        }
        if self.is_paying_attack_cost()
            || matches!(self.pending_work, Some(PendingWork::CastRecovery(_)))
        {
            let frame = self
                .pending_resolution_decision()
                .ok_or(EffectError::InconsistentProgram)?;
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    frame,
                    journal,
                    declarations,
                    assignments,
                    draws,
                },
                append,
            ));
        }
        if let Some(mut deferred) = self.deferred_mana_cast.take() {
            let mut interrupted = None;
            let mut reselect = false;
            while let Some(activation) = deferred.remaining.first().cloned() {
                let mut candidate = self.clone();
                let mut produced = RulesJournal::default();
                let cast = ResolvingCast {
                    parent: deferred.parent_entry,
                    kind: deferred.kind,
                    mana_abilities: std::slice::from_ref(&activation),
                    immediate_override: None,
                };
                match candidate.activate_cast_mana(cast, deferred.prepared.actor, &mut produced) {
                    Ok(damage) => {
                        self = candidate;
                        append.append(produced);
                        deferred.remaining.remove(0);
                        if let Some((_, more_damage)) = damage {
                            interrupted = Some(more_damage);
                            break;
                        }
                    }
                    Err(
                        EffectError::UnknownObject
                        | EffectError::NotManaSource
                        | EffectError::UnknownManaAbility
                        | EffectError::CreatureTapRestricted
                        | EffectError::ManaActivationConditionNotMet
                        | EffectError::IllegalManaColor
                        | EffectError::WrongManaColorFrame
                        | EffectError::IllegalManaBundle
                        | EffectError::IllegalHybridManaPayment
                        | EffectError::InsufficientMana
                        | EffectError::ManaPaymentRequired
                        | EffectError::InvalidManaPayment(_)
                        | EffectError::Window(
                            StackWindowError::SourceTapped | StackWindowError::WrongController,
                        ),
                    ) => {
                        deferred.remaining.clear();
                        reselect = true;
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
            if let Some(more_damage) = interrupted {
                journal.append(more_damage);
                self.deferred_mana_cast = Some(deferred);
                return self.progress_rules(journal, declarations, assignments, draws, append);
            }
            let life_cost = deferred
                .prepared
                .life_payment
                .clone()
                .unwrap_or_else(|| 0.into());
            let life_unpayable = life_cost.is_positive()
                && self
                    .life
                    .get(deferred.prepared.actor)
                    .is_none_or(|total| total < &life_cost);
            let mana_unpayable = match self.prepare_cast_mana_payment(
                &deferred.prepared.unpaid_mana,
                deferred.prepared.payment.mana.as_ref(),
                deferred.prepared.actor,
                deferred.prepared.entry,
                &deferred.prepared.payment.restricted_mana,
            ) {
                Ok(_) => false,
                Err(
                    EffectError::InsufficientMana
                    | EffectError::ManaPaymentRequired
                    | EffectError::InvalidManaPayment(_),
                ) => true,
                Err(error) => return Err(error),
            };
            if reselect || life_unpayable || mana_unpayable {
                let spell = match self
                    .window
                    .entries()
                    .iter()
                    .find(|entry| entry.id() == deferred.prepared.entry)
                    .map(|entry| entry.kind())
                {
                    Some(StackKind::CardSpell(object)) => *object,
                    _ => return Err(EffectError::InconsistentProgram),
                };
                let frame = CastRecoveryFrame {
                    revision: self.revision,
                    chooser: deferred.prepared.actor,
                    spell,
                    life_cost,
                    mana_cost: deferred.prepared.unpaid_mana.clone(),
                };
                self.deferred_mana_cast = Some(deferred);
                self.pending_work = Some(PendingWork::CastRecovery(Box::new(frame.clone())));
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::CastRecovery(frame),
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            let mut cursor = deferred
                .parent_cursor
                .take()
                .ok_or(EffectError::InconsistentProgram)?;
            if matches!(
                deferred.kind,
                ExileCastAbility::RevealedLibrary | ExileCastAbility::Impulse
            ) {
                cursor.impulse.decided = true;
                cursor.impulse.cast = true;
            }
            self.pending_work = Some(PendingWork::Resolution(cursor));
            let (next, receipt, cast_append) = self
                .finish_cast_payment(
                    deferred.prepared,
                    deferred.turn.as_ref(),
                    RulesJournal::default(),
                )?
                .into_parts();
            self = next;
            append.append(cast_append);
            if self.deferred_cast.is_none() {
                self.completed_deferred_receipts = Some((receipt, None));
            }
            return self.progress_rules(journal, declarations, assignments, draws, append);
        }
        Ok(RuleProgress::new(
            self,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                completion: RuleCompletion::ManaAbility,
                journal,
                declarations,
                assignments,
                permanent_entry: None,
                draws,
            },
            append,
        ))
    }
    fn entry_exit(
        &self,
        entry: &crate::stack_window::StackEntry,
        resolved: bool,
    ) -> Option<ObjectDestination> {
        let rebound_selected = matches!(self.payloads.get(&entry.id()),Some(StackPayload::Instructions(payload)) if payload.rebound_over_buyback==Some(true));
        let self_exile = matches!(
            self.payloads.get(&entry.id()),
            Some(StackPayload::Instructions(payload))
                if payload.exile_if_graveyard || (resolved && payload.exile_on_resolve)
        );
        let self_return_to_hand = resolved
            && matches!(self.payloads.get(&entry.id()), Some(StackPayload::Instructions(payload)) if payload.return_to_hand_on_resolve);
        let self_library = if resolved {
            match self.payloads.get(&entry.id()) {
                Some(StackPayload::Instructions(payload)) => payload.library_on_resolve,
                _ => None,
            }
        } else {
            None
        };
        let temp_exile_spell = self.temporary_rules.iter().any(|active| {
            let crate::program::TemporaryRuleKind::ExileReplacement {
                filter,
                trigger: crate::program::TemporaryExileTrigger::SpellResolves,
                ..
            } = &active.rule
            else {
                return false;
            };
            if !active.resolved_players.contains(&entry.controller()) {
                return false;
            }
            match filter {
                None => true,
                Some(f) => match entry.kind() {
                    StackKind::CardSpell(object) => {
                        self.evaluated_characteristics().ok().is_some_and(|eval| {
                            eval.get(*object).is_some_and(|view| {
                                self.matches_object_filter(
                                    *f,
                                    view,
                                    active.controller,
                                    active.source_object,
                                    &BTreeSet::new(),
                                    &eval,
                                )
                            })
                        })
                    }
                    _ => true,
                },
            }
        });
        let destination = if self_exile || temp_exile_spell {
            ObjectDestination::Exile
        } else if let Some(placement) = self_library {
            match placement {
                crate::program::LibraryPlacement::Top => ObjectDestination::LibraryTop,
                crate::program::LibraryPlacement::Bottom
                | crate::program::LibraryPlacement::BottomRandom
                | crate::program::LibraryPlacement::ChoiceTopOrBottom { .. } => {
                    ObjectDestination::LibraryBottom
                }
                crate::program::LibraryPlacement::FromTop(offset) => {
                    ObjectDestination::LibraryFromTop(offset)
                }
            }
        } else if self_return_to_hand || (resolved && entry.bought_back() && !rebound_selected) {
            ObjectDestination::Hand
        } else {
            ObjectDestination::Graveyard
        };
        let destination = if let StackKind::CardSpell(object) = entry.kind()
            && let Some(card_obj) = self.window.cards().get(*object)
            && let Some(pub_dest) = match destination {
                ObjectDestination::Graveyard => {
                    Some(crate::program::PublicZoneDestination::Graveyard)
                }
                ObjectDestination::Exile => Some(crate::program::PublicZoneDestination::Exile),
                _ => None,
            } {
            let evaluated = self.evaluated_characteristics().ok();
            let empty_excluded = BTreeSet::new();
            let mut replaced = destination;
            for active in &self.temporary_rules {
                if active.consumed {
                    continue;
                }
                let crate::program::TemporaryRuleKind::TemporaryZoneReplacement { ability, extra } =
                    &active.rule
                else {
                    continue;
                };
                if ability.destination != pub_dest
                    || ability.choice != crate::program::ZoneReplacementChoice::Mandatory
                    || !matches!(
                        ability.actions,
                        crate::program::ZoneActionPredicate::Any
                            | crate::program::ZoneActionPredicate::AnyExceptCycleDiscard
                    )
                    || !matches!(
                        ability.from_zone,
                        None | Some(crate::program::SourceZoneKind::Stack)
                    )
                    || ability.exclude_from_zone == Some(crate::program::SourceZoneKind::Stack)
                {
                    continue;
                }
                let subject_ok = match &ability.subject {
                    crate::program::ZoneReplacementSubject::AnyObject => true,
                    crate::program::ZoneReplacementSubject::Matching {
                        filter,
                        owner_relation,
                    } => {
                        let owner_ok = match owner_relation {
                            None => true,
                            Some(crate::program::PlayerRelation::Controller) => {
                                card_obj.owner() == active.controller
                            }
                            Some(crate::program::PlayerRelation::Opponent) => {
                                card_obj.owner() != active.controller
                            }
                            Some(crate::program::PlayerRelation::AnyParticipant) => true,
                        };
                        let filter_ok = evaluated.as_ref().is_some_and(|eval| {
                            eval.get(*object).is_some_and(|view| {
                                self.matches_object_filter(
                                    **filter,
                                    view,
                                    active.controller,
                                    active.source_object,
                                    &empty_excluded,
                                    eval,
                                )
                            })
                        });
                        owner_ok && filter_ok
                    }
                    _ => false,
                };
                if subject_ok {
                    replaced = match ability.replace_with {
                        crate::program::PublicZoneDestination::Library => {
                            if extra.as_deref().and_then(|e| e.library_placement)
                                == Some(crate::program::LibraryPlacement::Bottom)
                            {
                                ObjectDestination::LibraryBottom
                            } else {
                                ObjectDestination::LibraryTop
                            }
                        }
                        crate::program::PublicZoneDestination::Exile => ObjectDestination::Exile,
                        crate::program::PublicZoneDestination::Hand => ObjectDestination::Hand,
                        _ => replaced,
                    };
                    break;
                }
            }
            replaced
        } else {
            destination
        };
        match entry.kind() {
            StackKind::CardSpell(object) => self.window.cards().get(*object).map(|_| destination),
            StackKind::SpellCopy { .. } => self
                .window
                .spell_copies()
                .contains_key(&entry.id())
                .then_some(destination),
            StackKind::Speed
            | StackKind::Monarch
            | StackKind::DelayedCopy { .. }
            | StackKind::Emblem { .. }
            | StackKind::ActivatedAbility { .. }
            | StackKind::TriggeredAbility { .. } => None,
        }
    }
    fn existing_entry_target_legal(
        &self,
        entry: &crate::stack_window::StackEntry,
        choice: TargetChoice,
        current: &EvaluatedCharacteristics,
        source: &protection::ProtectionSource,
    ) -> Result<bool, EffectError> {
        self.existing_entry_target_legal_with_primary(entry, choice, current, source, None)
    }

    fn existing_entry_target_legal_with_primary(
        &self,
        entry: &crate::stack_window::StackEntry,
        choice: TargetChoice,
        current: &EvaluatedCharacteristics,
        source: &protection::ProtectionSource,
        primary: Option<TargetRef>,
    ) -> Result<bool, EffectError> {
        let target = choice.target;
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry.id())
            && let Some(required) = &payload.spell_target_mana_value
            && !matches!(target,TargetRef::Stack(id) if self.entry_spell_mana_value(id).as_ref()==Some(required))
        {
            return Ok(false);
        }
        if target == TargetRef::Stack(entry.id()) || Self::protected_target(target, source, current)
        {
            return Ok(false);
        }
        if let Some(dependent) = self
            .stack_body(entry.id())
            .and_then(ExecutableBody::dependent_targets)
            && choice.clause == TargetClauseId(1)
        {
            let primary = primary
                .or_else(|| {
                    entry
                        .targets()
                        .targets()
                        .first()
                        .map(|row| row.choice().target)
                })
                .ok_or(EffectError::InconsistentProgram)?;
            return Ok(self.legal_dependent_target(dependent, primary, target, current));
        }
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry.id())
            && let Some(seat) = payload.target_controllers.get(&choice.id)
            && !matches!(target, TargetRef::Object(id) if current.get(id).and_then(|view| view.controller) == Some(*seat))
        {
            return Ok(false);
        }
        let entry_source = match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            StackKind::CardSpell(id) => Some(*id),
            _ => None,
        };
        let trigger_source_names = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
            .map(|t| &t.source.current_names);
        let source_ctx = TargetSourceContext {
            id: entry_source,
            names: trigger_source_names,
            related_player: None,
        };
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry.id())
            && let Some(body) = payload.splice_target_bodies.get(&choice.id)
        {
            return Ok(self.legal_body_target_in_with_source(
                body,
                target,
                entry.controller(),
                source_ctx,
                current,
            ));
        }
        if let Some(kind) = self.mode_target_contract(entry.id(), choice.id) {
            if matches!(kind, BodyTarget::Object { zone: TargetZone::Battlefield, filter } if filter.excludes_ability_source())
                && entry_source.is_some_and(|src| target == TargetRef::Object(src))
            {
                return Ok(false);
            }
            return Ok(self.legal_target_kind_with_source(
                &kind,
                target,
                entry.controller(),
                source_ctx,
                current,
            ));
        }
        if let Some(spell) = self.mutating_spell(entry) {
            let owner = self
                .window
                .cards()
                .get(spell)
                .ok_or(EffectError::InconsistentProgram)?
                .owner();
            return Ok(self.legal_mutation_target(owner, target, current));
        }
        if let Some(enchant) = self.aura_on_stack(entry) {
            return Ok(self.aura_target_legal(enchant, target, entry.controller(), current));
        }
        let body = self
            .stack_body(entry.id())
            .ok_or(EffectError::InconsistentProgram)?;
        if body.target == same_name_ability_target()
            && !matches!(entry.kind(), StackKind::ActivatedAbility { source }
                if self.target_shares_ability_source_name(source.id(), target, current))
            && !matches!(entry.kind(), StackKind::TriggeredAbility { .. })
        {
            return Ok(false);
        }
        if matches!(body.target, BodyTarget::Object { zone: TargetZone::Battlefield, filter } if filter.excludes_ability_source())
            && matches!((target,entry.kind()),(TargetRef::Object(id), StackKind::ActivatedAbility {source} | StackKind::TriggeredAbility {source}) if source.id() == id)
        {
            return Ok(false);
        }
        let source = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
            .map(|t| &t.source);
        Ok(self.mentor_target(body, target, source, current)
            && self.legal_body_target_in_with_source(
                body,
                target,
                entry.controller(),
                source_ctx,
                current,
            ))
    }
    fn legal_dependent_target(
        &self,
        relation: crate::program::DependentTargets,
        primary: TargetRef,
        candidate: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        let TargetRef::Object(id) = candidate else {
            return false;
        };
        match relation {
            crate::program::DependentTargets::CreatureControlledByPrimary => self
                .related_target_controller(primary, current)
                .is_some_and(|controller| {
                    current.get(id).is_some_and(|creature| {
                        creature.zone == ObjectZone::Battlefield
                            && creature.is_creature()
                            && creature.controller == Some(controller)
                    })
                }),
        }
    }

    fn related_target_controller(
        &self,
        target: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> Option<SeatId> {
        match target {
            TargetRef::Player(player) => Some(player),
            TargetRef::Object(id) => current
                .get(id)
                .filter(|object| object.zone == ObjectZone::Battlefield)
                .and_then(|object| object.controller)
                .or_else(|| {
                    self.growth_last_known
                        .get(&id)
                        .and_then(|object| object.object.controller())
                }),
            TargetRef::Stack(_) => None,
        }
    }

    fn target_shares_ability_source_name(
        &self,
        source: ObjectId,
        target: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        let TargetRef::Object(target) = target else {
            return false;
        };
        let source_names = current
            .get(source)
            .filter(|source| source.zone == ObjectZone::Battlefield)
            .map(|source| &source.current_names)
            .or_else(|| {
                self.growth_last_known
                    .get(&source)
                    .map(|source| &source.current_names)
            });
        source_names.is_some_and(|source_names| {
            current.get(target).is_some_and(|target| {
                self.name_rules
                    .shares_name(source_names, &target.current_names)
            })
        })
    }

    #[cfg(test)]
    fn legal_body_target(
        &self,
        body: &ExecutableBody,
        target: TargetRef,
        controller: SeatId,
    ) -> Result<bool, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        Ok(self.legal_body_target_in(body, target, controller, &evaluated))
    }
    fn stack_entry_targets_controlled_permanent(
        &self,
        target: TargetRef,
        controller: SeatId,
        current: &EvaluatedCharacteristics,
        minimum_power: Option<u8>,
    ) -> bool {
        let TargetRef::Stack(id) = target else {
            return false;
        };
        self.window
            .entries()
            .iter()
            .find(|entry| entry.id() == id)
            .is_some_and(|entry| {
                entry.targets().targets().iter().any(|target| {
                    let TargetRef::Object(object) = target.choice().target else {
                        return false;
                    };
                    current.get(object).is_some_and(|p| {
                        p.zone == ObjectZone::Battlefield
                            && p.controller == Some(controller)
                            && minimum_power.is_none_or(|power| {
                                p.is_creature()
                                    && p.power_toughness.as_ref().is_some_and(|stats| {
                                        stats.derived.power >= i64::from(power).into()
                                    })
                            })
                    })
                })
            })
    }
    fn legal_body_target_in(
        &self,
        body: &ExecutableBody,
        target: TargetRef,
        controller: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        self.legal_body_target_in_with_source(
            body,
            target,
            controller,
            TargetSourceContext::default(),
            evaluated,
        )
    }

    pub(super) fn legal_body_target_in_with_source(
        &self,
        body: &ExecutableBody,
        target: TargetRef,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if let [Instruction::ZoneOp(spec)] = body.instructions.as_slice()
            && let crate::toolbox::ZoneDest::Delayed(
                crate::toolbox::DelayedZoneAction::ReturnGraveyardCreatureWithCorpse(mana_value),
            ) = &spec.destination
            && !matches!(target,TargetRef::Object(id) if self.copiable_program(id).is_some_and(|p|p.mana_value()==*mana_value))
        {
            return false;
        }
        if let [_, Instruction::MutateObject(spec)] = body.instructions.as_slice()
            && let crate::toolbox::ObjectMutation::ResolveTransfer(key) = &spec.op
            && !self.transfer_target(*key, target, evaluated)
        {
            return false;
        }
        if let [Instruction::MutateObject(spec)] = body.instructions.as_slice()
            && let crate::toolbox::ObjectMutation::Attach(crate::toolbox::AttachOp::ToObject {
                ability: Some(ability),
                ..
            }) = &spec.op
            && !matches!(target, TargetRef::Object(id) if evaluated.get(id).is_some_and(|object| object.controller == Some(controller) && object.has_type(ability.host_type())))
        {
            return false;
        }
        if let Some(Instruction::MutatePlayer(spec)) = body.instructions.first()
            && let crate::toolbox::PlayerMutation::BindResolutionX(x_expr) = &spec.op
            && x_expr.is_world_evaluable()
        {
            let needs_x = match &body.target {
                BodyTarget::Object { filter, .. } => {
                    filter.has_mana_value_at_most_x() || filter.has_power_at_most_x()
                }
                BodyTarget::Spell { filter, .. } => {
                    filter.object.has_mana_value_at_most_x() || filter.object.has_power_at_most_x()
                }
                BodyTarget::SpellOrPermanent {
                    spell, permanent, ..
                } => {
                    spell.object.has_mana_value_at_most_x()
                        || spell.object.has_power_at_most_x()
                        || permanent.has_mana_value_at_most_x()
                        || permanent.has_power_at_most_x()
                }
                _ => false,
            };
            if needs_x && let Some(source_id) = source.id {
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: self.window.active_player(),
                    step: self.current_step,
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &evaluated.objects,
                    source: source_id,
                    controller,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: source.related_player,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                let x_val = crate::characteristics::eval_world_value_expr(&ctx, x_expr);
                let x_u32 = u32::try_from(x_val.to_usize().unwrap_or(0)).unwrap_or(u32::MAX);
                let bound_target = body.target.clone().with_chosen_x(x_u32);
                return self.legal_target_kind_with_source(
                    &bound_target,
                    target,
                    controller,
                    source,
                    evaluated,
                );
            }
        }
        self.legal_target_kind_with_source(&body.target, target, controller, source, evaluated)
    }

    fn ability_source_names<'a>(
        &'a self,
        source: ObjectId,
        evaluated: &'a EvaluatedCharacteristics,
    ) -> Option<&'a spellwake_contracts::names::ObjectNames> {
        evaluated
            .get(source)
            .map(|view| &view.current_names)
            .or_else(|| {
                self.growth_last_known
                    .get(&source)
                    .map(|appearance| &appearance.current_names)
            })
            .or_else(|| {
                self.departed_reflexive_sources
                    .get(&source)
                    .map(|appearance| &appearance.current_names)
            })
            .or_else(|| {
                self.window
                    .resolving()
                    .and_then(|entry| self.execution_bindings(entry.id()))
                    .and_then(|bindings| bindings.trigger.as_ref())
                    .filter(|trigger| trigger.source.object.id() == source)
                    .map(|trigger| &trigger.source.current_names)
            })
            .or_else(|| self.copiable_program(source).map(|program| &program.names))
    }

    pub(crate) fn resolve_next_player_in_direction(
        &self,
        controller: SeatId,
        direction_binding: crate::toolbox::BindingId,
    ) -> Option<SeatId> {
        let cur = self.resolution_cursor()?;
        let left = match cur.env.get(direction_binding)? {
            crate::toolbox::ExecValue::OptionIndex(0) => true,
            crate::toolbox::ExecValue::OptionIndex(1) => false,
            _ => return None,
        };
        let base = cur.results.loop_player.unwrap_or(controller);
        self.window.seating_neighbor(base, left)
    }

    pub(crate) fn resolve_loop_player_neighbor(
        &self,
        controller: SeatId,
        left: bool,
    ) -> Option<SeatId> {
        let base = self
            .resolution_cursor()
            .and_then(|cur| cur.results.loop_player)
            .unwrap_or(controller);
        self.window.seating_neighbor(base, left)
    }

    fn matches_object_clause_with_source(
        &self,
        clause: crate::program::ObjectClause,
        p: &ObjectCharacteristics,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        excluded_subtypes: &BTreeSet<CreatureTypeId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::program::{
            CombatFilter, ControllerFilter, ObjectFilterFlags, PowerFilter, SourceRelation,
        };
        let ability_source = source.id;
        let id = p.object;
        let controller_ok = match clause.controller {
            ControllerFilter::Any => true,
            ControllerFilter::You => p.controller == Some(controller),
            ControllerFilter::YourTeam => p.controller.is_some_and(|seat| {
                crate::variants::are_teammates(&self.seat_teams, controller, seat)
            }),
            ControllerFilter::TargetPlayersTeam => self
                .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                .is_ok_and(|target_seat| {
                    p.controller.is_some_and(|seat| {
                        crate::variants::are_teammates(&self.seat_teams, target_seat, seat)
                    })
                }),
            ControllerFilter::Opponent => p.controller.is_some_and(|seat| {
                self.combat_rules
                    .opponents(self.window.participants(), controller)
                    .is_ok_and(|opponents| opponents.contains(&seat))
            }),
            ControllerFilter::NotYou => p.controller != Some(controller),
            ControllerFilter::OwnerYou => self
                .window
                .cards()
                .get(id)
                .is_some_and(|object| object.owner() == controller),
            ControllerFilter::OwnerOpponent => self.window.cards().get(id).is_some_and(|object| {
                self.combat_rules
                    .opponents(self.window.participants(), controller)
                    .is_ok_and(|opponents| opponents.contains(&object.owner()))
            }),
            ControllerFilter::RelatedPlayer => self
                .resolution_cursor()
                .and_then(|c| c.results.loop_player)
                .or_else(|| {
                    self.resolving_player(crate::program::ResolvingPlayer::UniqueRelatedPlayer)
                        .ok()
                })
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::FirstTargetController => self
                .resolving_player(crate::program::ResolvingPlayer::TargetController)
                .is_ok_and(|seat| p.controller == Some(seat)),
            ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent => self
                .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                .is_ok_and(|seat| p.controller == Some(seat)),
            ControllerFilter::ActivePlayer => p.controller == Some(self.window.active_player()),
            ControllerFilter::DefendingPlayer => self
                .resolving_player(crate::program::ResolvingPlayer::DefendingPlayer)
                .ok()
                .map_or_else(
                    || {
                        self.combat.as_ref().is_some_and(|c| {
                            c.attackers().any(|a| p.controller == Some(a.defender()))
                        })
                    },
                    |seat| p.controller == Some(seat),
                ),
            ControllerFilter::EnchantedPlayer => self
                .enchanted_player_of(ability_source)
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::Player(seat) => p.controller == Some(seat),
            ControllerFilter::PlayerToLeft => self
                .window
                .seating_neighbor(controller, true)
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::PlayerToRight => self
                .window
                .seating_neighbor(controller, false)
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::PlayerToLeftOfLoopPlayer => self
                .resolve_loop_player_neighbor(controller, true)
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::PlayerToRightOfLoopPlayer => self
                .resolve_loop_player_neighbor(controller, false)
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::NextPlayerInDirection(slot) => self
                .resolve_next_player_in_direction(controller, slot)
                .is_some_and(|seat| p.controller == Some(seat)),
            ControllerFilter::OpponentOf(seat_opt) => {
                let ref_seat = seat_opt.or_else(|| {
                    self.resolution_cursor()
                        .and_then(|c| c.results.loop_player)
                        .or_else(|| {
                            self.resolving_player(
                                crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                            )
                            .ok()
                        })
                        .or_else(|| {
                            self.resolving_player(
                                crate::program::ResolvingPlayer::TriggerSubjectController,
                            )
                            .ok()
                        })
                });
                ref_seat.is_some_and(|seat| {
                    self.combat_rules
                        .opponents(self.window.participants(), seat)
                        .is_ok_and(|opponents| p.controller.is_some_and(|c| opponents.contains(&c)))
                })
            }
            ControllerFilter::ChallengeDeck => {
                self.characteristics.challenge_deck_seat.is_some()
                    && p.controller == self.characteristics.challenge_deck_seat
            }
            ControllerFilter::ChallengeHeroes => self
                .characteristics
                .challenge_deck_seat
                .is_some_and(|cd| p.controller.is_some_and(|c| c != cd)),
            ControllerFilter::OtherOpponent => {
                let excluded =
                    self.excluded_opponent_for_other_opponent(controller, source, evaluated);
                excluded.is_some_and(|ex| {
                    self.combat_rules
                        .opponents(self.window.participants(), controller)
                        .is_ok_and(|opponents| {
                            p.controller
                                .is_some_and(|seat| seat != ex && opponents.contains(&seat))
                        })
                })
            }
        };
        if !controller_ok {
            return false;
        }
        let owner_ok = match clause.owner {
            ControllerFilter::Any => true,
            ControllerFilter::You | ControllerFilter::OwnerYou => p.owner == controller,
            ControllerFilter::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, controller, p.owner)
            }
            ControllerFilter::TargetPlayersTeam => self
                .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                .is_ok_and(|target_seat| {
                    crate::variants::are_teammates(&self.seat_teams, target_seat, p.owner)
                }),
            ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => self
                .combat_rules
                .opponents(self.window.participants(), controller)
                .is_ok_and(|opponents| opponents.contains(&p.owner)),
            ControllerFilter::NotYou => p.owner != controller,
            ControllerFilter::RelatedPlayer => self
                .resolution_cursor()
                .and_then(|c| c.results.loop_player)
                .or_else(|| {
                    self.resolving_player(crate::program::ResolvingPlayer::UniqueRelatedPlayer)
                        .ok()
                })
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::FirstTargetController => self
                .resolving_player(crate::program::ResolvingPlayer::TargetController)
                .is_ok_and(|seat| p.owner == seat),
            ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent => self
                .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                .is_ok_and(|seat| p.owner == seat),
            ControllerFilter::ActivePlayer => p.owner == self.window.active_player(),
            ControllerFilter::DefendingPlayer => self
                .resolving_player(crate::program::ResolvingPlayer::DefendingPlayer)
                .ok()
                .map_or_else(
                    || {
                        self.combat
                            .as_ref()
                            .is_some_and(|c| c.attackers().any(|a| p.owner == a.defender()))
                    },
                    |seat| p.owner == seat,
                ),
            ControllerFilter::EnchantedPlayer => self
                .enchanted_player_of(ability_source)
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::Player(seat) => p.owner == seat,
            ControllerFilter::PlayerToLeft => self
                .window
                .seating_neighbor(controller, true)
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::PlayerToRight => self
                .window
                .seating_neighbor(controller, false)
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::PlayerToLeftOfLoopPlayer => self
                .resolve_loop_player_neighbor(controller, true)
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::PlayerToRightOfLoopPlayer => self
                .resolve_loop_player_neighbor(controller, false)
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::NextPlayerInDirection(slot) => self
                .resolve_next_player_in_direction(controller, slot)
                .is_some_and(|seat| p.owner == seat),
            ControllerFilter::OpponentOf(seat_opt) => {
                let ref_seat = seat_opt.or_else(|| {
                    self.resolution_cursor()
                        .and_then(|c| c.results.loop_player)
                        .or_else(|| {
                            self.resolving_player(
                                crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                            )
                            .ok()
                        })
                        .or_else(|| {
                            self.resolving_player(
                                crate::program::ResolvingPlayer::TriggerSubjectController,
                            )
                            .ok()
                        })
                });
                ref_seat.is_some_and(|seat| {
                    self.combat_rules
                        .opponents(self.window.participants(), seat)
                        .is_ok_and(|opponents| opponents.contains(&p.owner))
                })
            }
            ControllerFilter::ChallengeDeck => {
                self.characteristics.challenge_deck_seat == Some(p.owner)
            }
            ControllerFilter::ChallengeHeroes => self
                .characteristics
                .challenge_deck_seat
                .is_some_and(|cd| p.owner != cd),
            ControllerFilter::OtherOpponent => {
                let excluded =
                    self.excluded_opponent_for_other_opponent(controller, source, evaluated);
                excluded.is_some_and(|ex| {
                    self.combat_rules
                        .opponents(self.window.participants(), controller)
                        .is_ok_and(|opponents| p.owner != ex && opponents.contains(&p.owner))
                })
            }
        };
        if !owner_ok {
            return false;
        }
        let source_ok = match clause.source_relation {
            SourceRelation::Any => true,
            SourceRelation::MatchesNamedAgendaSlot => ability_source
                .is_some_and(|src| self.object_matches_chosen_name(&p.current_names, Some(src))),
            SourceRelation::SharingNameWithAbilitySource => ability_source
                .and_then(|src| self.ability_source_names(src, evaluated))
                .or(source.names)
                .is_some_and(|src_names| self.name_rules.shares_name(&p.current_names, src_names)),
            SourceRelation::OtherThanAbilitySourceSharingName => {
                ability_source.is_some_and(|src| {
                    id != src
                        && self
                            .ability_source_names(src, evaluated)
                            .or(source.names)
                            .is_some_and(|src_names| {
                                self.name_rules.shares_name(&p.current_names, src_names)
                            })
                })
            }
            SourceRelation::SelfObject => ability_source == Some(id),
            SourceRelation::ChosenBySource => ability_source
                .is_some_and(|src| self.characteristics.entry_chosen_permanent(src) == Some(id)),
            SourceRelation::AttachedToSelf => ability_source.is_some_and(|src| {
                self.attachment_hosts_for_ability(src)
                    .contains(&crate::targets::TargetRef::Object(id))
            }),
            SourceRelation::OtherThanAttachedHost => ability_source.is_none_or(|src| {
                !self
                    .attachment_hosts_for_ability(src)
                    .contains(&crate::targets::TargetRef::Object(id))
            }),
            SourceRelation::OtherThanAbilitySourceAndAttachedHost => {
                ability_source.is_none_or(|src| {
                    id != src
                        && !self
                            .attachment_hosts_for_ability(src)
                            .contains(&crate::targets::TargetRef::Object(id))
                })
            }
            SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource => {
                ability_source.is_none_or(|src| id != src)
            }
            SourceRelation::OtherThanTriggerSubject => {
                self.window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| c.subject_object_id())
                    != Some(id)
            }
            SourceRelation::OtherThanAbilitySourceAndTriggerSubject => {
                ability_source.is_none_or(|src| id != src)
                    && self
                        .window
                        .resolving()
                        .and_then(|e| self.execution_bindings(e.id()))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|c| c.subject_object_id())
                        != Some(id)
            }
            SourceRelation::OtherThanBound(src) => id != src,
            SourceRelation::NotPhasedOutWithSelf => ability_source
                .is_none_or(|src| !self.characteristics.was_phased_out_by_source(src, id)),
            SourceRelation::NotPhasedOutWithBound(src) => {
                !self.characteristics.was_phased_out_by_source(src, id)
            }
        };
        if !source_ok {
            return false;
        }
        let combat_ok = match clause.combat {
            CombatFilter::NotAttackingOrBlocking => self
                .combat
                .as_ref()
                .is_none_or(|c| c.attacker(id).is_none() && c.blocker(id).is_none()),
            CombatFilter::AttackingBattle => self.combat.as_ref().is_some_and(|c| {
                c.attacker(id).is_some_and(|a| {
                    a.defending_planeswalker().is_some_and(|def_id| {
                        evaluated
                            .get(def_id)
                            .is_some_and(|view| view.has_type(CardType::Battle))
                    })
                })
            }),
            CombatFilter::AttackingOwner => {
                let owner_seat = ability_source
                    .and_then(|src| evaluated.get(src))
                    .map_or(p.owner, |src| src.owner);
                self.combat.as_ref().is_some_and(|c| {
                    c.attacker(id).is_some_and(|a| {
                        a.defender() == owner_seat
                            || a.defending_planeswalker().is_some_and(|def_id| {
                                evaluated
                                    .get(def_id)
                                    .is_some_and(|view| view.controller == Some(owner_seat))
                            })
                    })
                })
            }
            CombatFilter::AttackingOpponentOrPermanent => self.combat.as_ref().is_some_and(|c| {
                let opponents = self
                    .combat_rules
                    .opponents(self.window.participants(), controller)
                    .ok();
                c.attacker(id).is_some_and(|a| {
                    let defender_is_opp = opponents
                        .as_ref()
                        .is_some_and(|opps| opps.contains(&a.defender()));
                    let permanent_ctrl_is_opp = a.defending_planeswalker().is_some_and(|def_id| {
                        evaluated.get(def_id).is_some_and(|view| {
                            view.controller.is_some_and(|ctrl| {
                                opponents.as_ref().is_some_and(|opps| opps.contains(&ctrl))
                            })
                        })
                    });
                    defender_is_opp || permanent_ctrl_is_opp
                })
            }),
            CombatFilter::Any => true,
            CombatFilter::Attacking => self
                .combat
                .as_ref()
                .is_some_and(|combat| combat.attacker(id).is_some()),
            CombatFilter::Blocking => self
                .combat
                .as_ref()
                .is_some_and(|combat| combat.blocker(id).is_some()),
            CombatFilter::AttackingOrBlocking => self.combat.as_ref().is_some_and(|combat| {
                combat.attacker(id).is_some() || combat.blocker(id).is_some()
            }),
            CombatFilter::Blocked => self.combat.as_ref().is_some_and(|combat| {
                combat
                    .attacker(id)
                    .is_some_and(|a| a.block_status() == crate::combat::BlockStatus::Blocked)
            }),
            CombatFilter::Unblocked => self.combat.as_ref().is_some_and(|combat| {
                combat
                    .attacker(id)
                    .is_some_and(|a| a.block_status() == crate::combat::BlockStatus::Unblocked)
            }),
            CombatFilter::BlockingSource => ability_source.is_some_and(|src| {
                self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .blocker(id)
                        .is_some_and(|b| b.attackers().contains(&src))
                })
            }),
            CombatFilter::BlockedBySource => ability_source.is_some_and(|src| {
                self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .blocker(src)
                        .is_some_and(|b| b.attackers().contains(&id))
                })
            }),
            CombatFilter::BlockingOrBlockedBySource => ability_source.is_some_and(|src| {
                self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .blocker(id)
                        .is_some_and(|b| b.attackers().contains(&src))
                        || combat
                            .blocker(src)
                            .is_some_and(|b| b.attackers().contains(&id))
                })
            }),
            CombatFilter::NotAttacking => !self
                .combat
                .as_ref()
                .is_some_and(|combat| combat.attacker(id).is_some()),
            CombatFilter::AttackingController => self.combat.as_ref().is_some_and(|combat| {
                combat.attacker(id).is_some_and(|a| {
                    a.defender() == controller && a.defending_planeswalker().is_none()
                })
            }),
            CombatFilter::AttackingControllerOrPlaneswalker => {
                self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .attacker(id)
                        .is_some_and(|a| a.defender() == controller)
                })
            }
            CombatFilter::AttackingOpponent => self.combat.as_ref().is_some_and(|combat| {
                combat.attacker(id).is_some_and(|a| {
                    a.defender() != controller && a.defending_planeswalker().is_none()
                })
            }),
            CombatFilter::AttackingOpponentOrPlaneswalker => {
                self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .attacker(id)
                        .is_some_and(|a| a.defender() != controller)
                })
            }
            CombatFilter::AttackingPlayer => self.combat.as_ref().is_some_and(|combat| {
                combat
                    .attacker(id)
                    .is_some_and(|a| a.defending_planeswalker().is_none())
            }),
            CombatFilter::BlockingAttachedHost => ability_source
                .and_then(|src| {
                    evaluated
                        .get(src)
                        .and_then(|v| v.attached_to)
                        .or_else(|| self.attachment_host_for_ability(src))
                })
                .and_then(|host| match host {
                    TargetRef::Object(host) => Some(host),
                    _ => None,
                })
                .is_some_and(|host| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(id)
                            .is_some_and(|b| b.attackers().contains(&host))
                    })
                }),
            CombatFilter::BlockedByAttachedHost => ability_source
                .and_then(|src| {
                    evaluated
                        .get(src)
                        .and_then(|v| v.attached_to)
                        .or_else(|| self.attachment_host_for_ability(src))
                })
                .and_then(|host| match host {
                    TargetRef::Object(host) => Some(host),
                    _ => None,
                })
                .is_some_and(|host| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(host)
                            .is_some_and(|b| b.attackers().contains(&id))
                    })
                }),
            CombatFilter::BlockingOrBlockedByAttachedHost => ability_source
                .and_then(|src| {
                    evaluated
                        .get(src)
                        .and_then(|v| v.attached_to)
                        .or_else(|| self.attachment_host_for_ability(src))
                })
                .and_then(|host| match host {
                    TargetRef::Object(host) => Some(host),
                    _ => None,
                })
                .is_some_and(|host| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(id)
                            .is_some_and(|b| b.attackers().contains(&host))
                            || combat
                                .blocker(host)
                                .is_some_and(|b| b.attackers().contains(&id))
                    })
                }),
            CombatFilter::BlockingTrigger => self
                .window
                .resolving()
                .and_then(|e| self.execution_bindings(e.id()))
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| {
                    t.causes
                        .members()
                        .iter()
                        .find_map(crate::occurrence::TriggerCauseMember::subject_object_id)
                })
                .is_some_and(|trig| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat.blocker(id).is_some_and(|b| {
                            b.attackers().contains(&trig)
                                || combat.blocker(trig).is_some_and(|tb| {
                                    b.attackers().iter().any(|a| tb.attackers().contains(a))
                                })
                        })
                    })
                }),
            CombatFilter::BlockedByTrigger => self
                .window
                .resolving()
                .and_then(|e| self.execution_bindings(e.id()))
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| {
                    t.causes
                        .members()
                        .iter()
                        .find_map(crate::occurrence::TriggerCauseMember::subject_object_id)
                })
                .is_some_and(|trig| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(trig)
                            .is_some_and(|b| b.attackers().contains(&id))
                    })
                }),
            CombatFilter::BlockingOrBlockedByTrigger => self
                .window
                .resolving()
                .and_then(|e| self.execution_bindings(e.id()))
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| {
                    t.causes
                        .members()
                        .iter()
                        .find_map(crate::occurrence::TriggerCauseMember::subject_object_id)
                })
                .is_some_and(|trig| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(id)
                            .is_some_and(|b| b.attackers().contains(&trig))
                            || combat
                                .blocker(trig)
                                .is_some_and(|b| b.attackers().contains(&id))
                    })
                }),
            CombatFilter::BlockingTarget => self
                .window
                .resolving()
                .and_then(|e| self.instruction_target(e).ok())
                .and_then(|t| match t.choice().target {
                    TargetRef::Object(tid) => Some(tid),
                    _ => None,
                })
                .is_some_and(|tid| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(id)
                            .is_some_and(|b| b.attackers().contains(&tid))
                    })
                }),
            CombatFilter::BlockedByTarget => self
                .window
                .resolving()
                .and_then(|e| self.instruction_target(e).ok())
                .and_then(|t| match t.choice().target {
                    TargetRef::Object(tid) => Some(tid),
                    _ => None,
                })
                .is_some_and(|tid| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(tid)
                            .is_some_and(|b| b.attackers().contains(&id))
                    })
                }),
            CombatFilter::BlockingOrBlockedByTarget => self
                .window
                .resolving()
                .and_then(|e| self.instruction_target(e).ok())
                .and_then(|t| match t.choice().target {
                    TargetRef::Object(tid) => Some(tid),
                    _ => None,
                })
                .is_some_and(|tid| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(id)
                            .is_some_and(|b| b.attackers().contains(&tid))
                            || combat
                                .blocker(tid)
                                .is_some_and(|b| b.attackers().contains(&id))
                    })
                }),
            CombatFilter::AttackingRelatedPlayer => self
                .window
                .resolving()
                .and_then(|e| self.execution_bindings(e.id()))
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| t.causes.members().iter().find_map(|m| m.related_player))
                .is_some_and(|seat| {
                    self.combat.as_ref().is_some_and(|combat| {
                        combat.attacker(id).is_some_and(|a| {
                            a.defender() == seat && a.defending_planeswalker().is_none()
                        })
                    })
                }),
        };
        if !combat_ok {
            return false;
        }
        if let Some(required_tapped) = clause.tapped
            && !self
                .window
                .cards()
                .get(id)
                .is_some_and(|o| o.tapped() == Some(required_tapped))
        {
            return false;
        }
        if let Some(required_token) = clause.token
            && !self
                .window
                .cards()
                .get(id)
                .is_some_and(|o| o.is_token() == required_token)
        {
            return false;
        }
        if let Some(exact) = clause.exact_name()
            && !exact.matches_with_rules(&p.current_names, &self.name_rules)
            && !self.graveyard_card_counts_as_named_for_resolving(p, exact, evaluated)
        {
            return false;
        }
        if let Some(substr) = clause.name_contains
            && !substr.matches_with_rules(&p.current_names, &self.name_rules)
        {
            return false;
        }
        if let Some(kind) = clause.required_counter_kind {
            let min_needed = RulesInteger::from(i64::from(clause.required_counter_min.max(1)));
            if self.characteristics.permanent_counter_count(id, kind) < min_needed {
                return false;
            }
        }
        if let Some(kind) = clause.forbidden_counter_kind
            && self
                .characteristics
                .permanent_counter_count(id, kind)
                .is_positive()
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::WARPED)
            && !(p.zone == ObjectZone::Exile && self.warped.contains_key(&p.object))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS)
            && self
                .characteristics
                .total_permanent_counters(id)
                .is_positive()
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER) && !p.has_any_counter {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER)
            && !p.has_plus_one_counter
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::EQUIPPED)
            && !evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(id))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Equipment)
                    )
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::NOT_EQUIPPED)
            && evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(id))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Equipment)
                    )
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ENCHANTED)
            && !evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(id))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    )
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::NOT_ENCHANTED)
            && evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(id))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    )
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::MODIFIED) {
            let modified = p.has_any_counter
                || evaluated.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to == Some(TargetRef::Object(id))
                        && (matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Equipment)
                        ) || (matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        ) && att.controller == p.controller))
                });
            if !modified {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN)
            && !self
                .battlefield_marked_damage(id)
                .is_some_and(|damage| damage.is_positive())
            && !self
                .characteristics
                .creature_damage_pairs
                .as_ref()
                .is_some_and(|pairs| pairs.iter().any(|&(_, recip)| recip == id))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACKED_THIS_TURN)
            && !self.triggers.attacked_this_turn(id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::BLOCKED_THIS_TURN)
            && !self.characteristics.blocked_objects_this_turn.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::PAIRED_WITH_SELF)
            && !ability_source.is_some_and(|src| {
                self.characteristics.paired_creatures.get(&src) == Some(&id)
                    || self.characteristics.paired_creatures.get(&id) == Some(&src)
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DID_NOT_ATTACK_THIS_TURN)
            && self.triggers.attacked_this_turn(id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::COULD_ATTACK_THIS_TURN)
            && !self.characteristics.could_attack_this_turn.contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::COULD_BE_TARGETED_BY_TRIGGERING_SPELL)
            && !self.could_be_targeted_by_triggering_spell(id, evaluated)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ENTERED_THIS_TURN)
            && id < self.turn_start_incarnation
        {
            return false;
        }
        let is_commander = p.commander_owner.is_some()
            || self
                .window
                .cards()
                .get(id)
                .and_then(GameObject::card_id)
                .is_some_and(|card| self.commanders.contains_key(&card));
        if clause.flags.contains(ObjectFilterFlags::COMMANDER_ONLY) && !is_commander {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::NOT_COMMANDER) && is_commander {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::FACE_DOWN)
            && !self
                .window
                .cards()
                .get(id)
                .is_some_and(|card| card.face_down().is_some())
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::EXILED_WITH_SELF)
            && !ability_source.is_some_and(|src| {
                self.characteristics
                    .imprinted_cards
                    .get(&src)
                    .is_some_and(|list| list.contains(&id))
                    || self
                        .characteristics
                        .ability_donors_in_exile
                        .get(&src)
                        .is_some_and(|list| list.contains(&id))
                    || self
                        .characteristics
                        .linked_exiles
                        .get(&src)
                        .is_some_and(|list| list.contains(&id))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN)
            && !ability_source.is_some_and(|src| {
                self.characteristics
                    .creature_damage_pairs
                    .as_ref()
                    .is_some_and(|pairs| pairs.contains(&(src, id)))
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::DIED_THIS_TURN)
            && !self.characteristics.died_this_turn.contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN)
            && !self.characteristics.put_into_gy_this_turn.contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::PUT_INTO_GY_FROM_LIBRARY_THIS_TURN)
            && !self
                .characteristics
                .put_into_gy_from_library_this_turn
                .contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::KICKED) {
            let is_kicked = self.characteristics.kicked.contains(&id)
                || self
                    .characteristics
                    .kicker_counts
                    .get(&id)
                    .is_some_and(|counts| !counts.is_empty())
                || self.window.entries().iter().any(|entry| {
                    matches!(entry.kind(), StackKind::CardSpell(spell_id) if *spell_id == id)
                        && !entry.kicker_choices().is_empty()
                });
            if !is_kicked {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::RENOWNED)
            && !self.characteristics.renowned.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::SADDLED)
            && !self.characteristics.saddled.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::MONSTROUS)
            && !self.characteristics.monstrous.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::SUSPECTED)
            && !(p.suspected
                || self
                    .characteristics
                    .suspect_counters
                    .get(&id)
                    .is_some_and(RulesInteger::is_positive))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::GOADED)
            && !self
                .goaded
                .get(&id)
                .is_some_and(|goaders| !goaders.is_empty())
            && !self
                .permanent_goaded
                .get(&id)
                .is_some_and(|goaders| !goaders.is_empty())
            && !self
                .timed_goads
                .iter()
                .any(|tg| tg.object == id && self.is_timed_goad_active(tg))
            && !self.characteristics.goaded_objects.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::SOLVED)
            && !self.characteristics.solved_cases.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::PREPARED)
            && !self.characteristics.prepared.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::EXERTED)
            && !self.characteristics.exerted_objects_this_turn.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::HISTORIC)
            || clause.flags.contains(ObjectFilterFlags::NON_HISTORIC)
        {
            let is_historic = p.has_type(CardType::Artifact)
                || p.current_supertypes
                    .contains(&crate::program::Supertype::Legendary)
                || p.current_enchantment_subtypes
                    .contains(&crate::program::EnchantmentSubtype::Saga);
            if clause.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
            && !self.characteristics.counters(id).minus_one.is_positive()
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::HAS_ADVENTURE)
            && !(p.defined.has_adventure
                || self
                    .copiable_program(id)
                    .is_some_and(|prog| prog.adventure.is_some()))
        {
            return false;
        }
        if !p
            .printed_text
            .matches_non_static_keyword_flags(clause.flags)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::HAS_ENCHANT_CREATURE)
            && !matches!(
                p.attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(
                    crate::attachment::EnchantRestriction::Creature
                        | crate::attachment::EnchantRestriction::NonblackCreature
                        | crate::attachment::EnchantRestriction::CreatureYouControl
                        | crate::attachment::EnchantRestriction::CreatureAnOpponentControls
                ))
            )
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_THIS_TURN)
            && !self
                .characteristics
                .objects_that_dealt_damage_this_turn
                .contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN)
            && !self
                .characteristics
                .damage_dealt_to_players_this_turn
                .get(&id)
                .is_some_and(|players| players.contains(&controller))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::MATCHES_CHOSEN_EFFECT_COLOR)
        {
            let chosen = self
                .resolution_cursor()
                .and_then(|c| c.chosen_effect_color)
                .and_then(crate::characteristics::Color::from_mana);
            if !chosen.is_some_and(|color| p.current_colors.contains(&color)) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_LOOP_OBJECT)
        {
            let loop_obj = self
                .resolution_cursor()
                .and_then(|c| c.env.get(crate::toolbox::BindingId::LOOP_OBJECT))
                .and_then(|v| match v {
                    crate::toolbox::ExecValue::Objects(ids) => ids.first().copied(),
                    _ => None,
                });
            if !loop_obj.is_some_and(|target| p.attached_to == Some(TargetRef::Object(target))) {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::HAS_X_IN_COST)
            && !(p.defined.has_x_in_cost
                || self
                    .copiable_program(id)
                    .is_some_and(|prog| prog.x_mana_symbols > 0))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::HAS_TOXIC)
            && !p
                .toxic_value
                .as_ref()
                .is_some_and(RulesInteger::is_positive)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::NO_ABILITIES) && !p.has_no_abilities() {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_OWNED_BY_CONTROLLER)
            && !self
                .window
                .cards()
                .get(id)
                .is_some_and(|obj| p.controller.is_some_and(|ctrl| obj.owner() != ctrl))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::EVEN_MANA_VALUE) {
            let Some(mv) = self
                .permanent_mana_value(id)
                .or_else(|| self.copiable_program(id).map(Program::mana_value))
            else {
                return false;
            };
            if !mv.to_usize().is_some_and(|n| n.is_multiple_of(2)) {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::ODD_MANA_VALUE) {
            let Some(mv) = self
                .permanent_mana_value(id)
                .or_else(|| self.copiable_program(id).map(Program::mana_value))
            else {
                return false;
            };
            if !mv.to_usize().is_some_and(|n| !n.is_multiple_of(2)) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::HAS_BASIC_LAND_TYPE)
            && p.current_land_subtypes.is_empty()
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::SAME_TOTAL_PT)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power == pt.derived.toughness)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.toughness > pt.derived.power)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived.power > pt.derived.toughness)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::HAS_ACTIVATED_ABILITY)
            && !p.has_activated_ability()
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NO_ACTIVATED_ABILITIES)
            && p.has_activated_ability()
        {
            return false;
        }
        let resolving_target_id = || -> Option<ObjectId> {
            self.window
                .resolving()
                .and_then(|e| self.instruction_target(e).ok())
                .and_then(|t| match t.choice().target {
                    TargetRef::Object(tid) => Some(tid),
                    TargetRef::Stack(entry_id) => self
                        .window
                        .entries()
                        .iter()
                        .find(|se| se.id() == entry_id)
                        .and_then(|se| match se.kind() {
                            StackKind::CardSpell(obj_id) => Some(*obj_id),
                            _ => None,
                        }),
                    TargetRef::Player(_) => None,
                })
        };
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE)
            && !ability_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|src_view| {
                    p.current_colors
                        .iter()
                        .any(|c| src_view.current_colors.contains(c))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE)
            && !ability_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|src_view| {
                    p.current_creature_subtypes
                        .iter()
                        .any(|st| src_view.current_creature_subtypes.contains(st))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE)
            && !ability_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|src_view| {
                    p.current_types
                        .iter()
                        .any(|t| src_view.current_types.contains(t))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_TARGET)
            && !resolving_target_id()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    p.current_colors
                        .iter()
                        .any(|c| tv.current_colors.contains(c))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TARGET)
            && !resolving_target_id()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    p.current_creature_subtypes
                        .iter()
                        .any(|st| tv.current_creature_subtypes.contains(st))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TARGET)
            && !resolving_target_id()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| p.current_types.iter().any(|t| tv.current_types.contains(t)))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_SOURCE)
            && !ability_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|src_view| {
                    self.name_rules
                        .shares_name(&p.current_names, &src_view.current_names)
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_TARGET)
            && !resolving_target_id()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    self.name_rules
                        .shares_name(&p.current_names, &tv.current_names)
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DIFFERENT_NAME_FROM_SOURCE)
            && ability_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|src_view| {
                    self.name_rules
                        .shares_name(&p.current_names, &src_view.current_names)
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::UNIQUE_NAME_AMONG_CONTROLLED)
            && evaluated.objects.values().any(|other| {
                other.object != id
                    && other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::IN_LAST_MOVED)
            && !self
                .resolution_cursor()
                .is_some_and(|cursor| cursor.results.last_moved_objects.contains(&id))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::SUSPENDED)
            && !(p.zone == ObjectZone::Exile
                && self
                    .characteristics
                    .permanent_counter_count(id, CounterKind::Time)
                    .is_positive())
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::FACE_UP)
            && (self.face_down_exile.contains_key(&id)
                || !self
                    .window
                    .cards()
                    .get(id)
                    .is_some_and(|obj| obj.face_down().is_none()))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_TARGET)
            && !resolving_target_id()
                .is_some_and(|tid| p.attached_to == Some(TargetRef::Object(tid)))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_SOURCE)
            && !ability_source.is_some_and(|src| p.attached_to == Some(TargetRef::Object(src)))
        {
            return false;
        }
        let resolving_trigger_subject = || -> Option<ObjectId> {
            self.window
                .resolving()
                .and_then(|entry| self.execution_bindings(entry.id()))
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| {
                    t.causes
                        .members()
                        .iter()
                        .find_map(crate::occurrence::TriggerCauseMember::subject_object_id)
                })
        };
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_TRIGGER)
            && !resolving_trigger_subject()
                .is_some_and(|tid| p.attached_to == Some(TargetRef::Object(tid)))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_HOST)
            && !ability_source
                .and_then(|src| {
                    evaluated
                        .get(src)
                        .and_then(|src| src.attached_to)
                        .or_else(|| self.attachment_host_for_ability(src))
                })
                .is_some_and(|host| p.attached_to == Some(host))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_CREATURE)
            && !matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if evaluated
                        .get(host)
                        .is_some_and(|h| h.zone == ObjectZone::Battlefield && h.is_creature())
            )
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_LAND)
            && !matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if evaluated
                        .get(host)
                        .is_some_and(|h| h.zone == ObjectZone::Battlefield && h.has_type(CardType::Land))
            )
        {
            return false;
        }
        let global_stat = clause
            .flags
            .contains(ObjectFilterFlags::GREATEST_STAT_GLOBAL);
        let opponents_stat = clause
            .flags
            .contains(ObjectFilterFlags::GREATEST_STAT_OPPONENTS);
        let in_stat_scope = |o: &crate::characteristics::ObjectCharacteristics| -> bool {
            if global_stat {
                match p.zone {
                    ObjectZone::Graveyard(_) => matches!(o.zone, ObjectZone::Graveyard(_)),
                    _ => o.zone == p.zone,
                }
            } else if opponents_stat {
                o.zone == p.zone && o.controller.is_some_and(|c| c != controller)
            } else {
                o.zone == p.zone && o.controller == p.controller
            }
        };
        if clause.flags.contains(ObjectFilterFlags::GREATEST_POWER) {
            let Some(pt) = p.power_toughness.as_ref() else {
                return false;
            };
            let max_power = evaluated
                .objects
                .values()
                .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
                .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.power))
                .max();
            if max_power != Some(&pt.derived.power) {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::LEAST_POWER) {
            let Some(pt) = p.power_toughness.as_ref() else {
                return false;
            };
            let min_power = evaluated
                .objects
                .values()
                .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
                .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.power))
                .min();
            if min_power != Some(&pt.derived.power) {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::GREATEST_TOUGHNESS) {
            let Some(pt) = p.power_toughness.as_ref() else {
                return false;
            };
            let max_t = evaluated
                .objects
                .values()
                .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
                .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.toughness))
                .max();
            if max_t != Some(&pt.derived.toughness) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::GREATEST_MANA_VALUE)
        {
            let Some(my_mv) = (if p.zone == ObjectZone::Battlefield {
                self.permanent_mana_value(id)
            } else {
                self.copiable_program(id).map(Program::mana_value)
            }) else {
                return false;
            };
            let max_mv = evaluated
                .objects
                .values()
                .filter(|o| {
                    in_stat_scope(o)
                        && clause.any_types.matches_any(&o.current_types)
                        && clause.required_types.matches_all(&o.current_types)
                        && clause.forbidden_types.matches_none(&o.current_types)
                })
                .filter_map(|o| {
                    if o.zone == ObjectZone::Battlefield {
                        self.permanent_mana_value(o.object)
                    } else {
                        self.copiable_program(o.object).map(Program::mana_value)
                    }
                })
                .max();
            if max_mv.as_ref() != Some(&my_mv) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_TRIGGER)
            && !resolving_trigger_subject()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    p.current_colors
                        .iter()
                        .any(|c| tv.current_colors.contains(c))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::COULD_PRODUCE_ANY_MANA_OF_TRIGGER_SUBJECT)
            && !resolving_trigger_subject()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    crate::characteristics::world_eval::objects_share_producible_mana_type(p, tv)
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TRIGGER)
            && !resolving_trigger_subject()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    p.current_creature_subtypes
                        .iter()
                        .any(|st| tv.current_creature_subtypes.contains(st))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TRIGGER)
            && !resolving_trigger_subject()
                .and_then(|tid| evaluated.get(tid))
                .or_else(|| {
                    self.window
                        .resolving()
                        .and_then(|entry| self.payloads.get(&entry.id()))
                        .and_then(|payload| match payload {
                            StackPayload::Instructions(ins) if ins.is_cycling_ability => {
                                ins.source_lki.as_deref()
                            }
                            _ => None,
                        })
                })
                .is_some_and(|tv| p.current_types.iter().any(|t| tv.current_types.contains(t)))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_TRIGGER)
            && !resolving_trigger_subject()
                .and_then(|tid| evaluated.get(tid))
                .is_some_and(|tv| {
                    self.name_rules
                        .shares_name(&p.current_names, &tv.current_names)
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_LAST_SACRIFICED)
            && !self.resolution_cursor().is_some_and(|cursor| {
                cursor.results.last_action_lki.iter().any(|lki| {
                    p.current_colors
                        .iter()
                        .any(|c| lki.current_colors.contains(c))
                }) || cursor
                    .results
                    .last_moved_objects
                    .iter()
                    .filter_map(|oid| evaluated.get(*oid))
                    .any(|mv| {
                        p.current_colors
                            .iter()
                            .any(|c| mv.current_colors.contains(c))
                    })
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_LAST_MOVED)
            && !self.resolution_cursor().is_some_and(|cursor| {
                cursor.results.last_action_lki.iter().any(|lki| {
                    p.current_creature_subtypes
                        .iter()
                        .any(|st| lki.current_creature_subtypes.contains(st))
                }) || cursor
                    .results
                    .last_moved_objects
                    .iter()
                    .filter_map(|oid| evaluated.get(*oid))
                    .any(|mv| {
                        p.current_creature_subtypes
                            .iter()
                            .any(|st| mv.current_creature_subtypes.contains(st))
                    })
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LAST_MOVED)
            && !self.resolution_cursor().is_some_and(|cursor| {
                cursor.results.last_action_lki.iter().any(|lki| {
                    p.current_types
                        .iter()
                        .any(|t| lki.current_types.contains(t))
                }) || cursor
                    .results
                    .last_moved_objects
                    .iter()
                    .filter_map(|oid| evaluated.get(*oid))
                    .any(|mv| p.current_types.iter().any(|t| mv.current_types.contains(t)))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_LAST_MOVED)
            && !self.resolution_cursor().is_some_and(|cursor| {
                cursor.results.last_action_lki.iter().any(|lki| {
                    self.name_rules
                        .shares_name(&p.current_names, &lki.current_names)
                }) || cursor
                    .results
                    .last_moved_objects
                    .iter()
                    .filter_map(|oid| evaluated.get(*oid))
                    .any(|mv| {
                        self.name_rules
                            .shares_name(&p.current_names, &mv.current_names)
                    })
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
            && !ability_source.is_some_and(|src| {
                let mask = self.characteristics.entry_chosen_color_mask(src);
                p.current_colors.iter().any(|c| mask.contains(*c))
            })
            && !self
                .resolution_cursor()
                .and_then(|cur| cur.chosen_effect_color)
                .and_then(crate::mana::ManaType::color)
                .is_some_and(|c| p.current_colors.contains(&c))
        {
            return false;
        }
        let cursor_matches_chosen_type = self.resolution_cursor().is_some_and(|cur| {
            if cur
                .results
                .chosen_basic_land_type
                .is_some_and(|lt| p.current_land_subtypes.contains(&lt))
            {
                return true;
            }
            if let Some(loop_sub) = cur.current_loop_creature_type {
                return p.current_creature_subtypes.contains(&loop_sub);
            }
            cur.chosen_creature_types
                .iter()
                .any(|sub| p.current_creature_subtypes.contains(sub))
                || cur
                    .values
                    .values()
                    .any(|sub| p.current_creature_subtypes.contains(sub))
        });
        if clause
            .flags
            .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
            && !ability_source.is_some_and(|src| {
                self.entry_creature_type_choices
                    .get(&src)
                    .is_some_and(|kind| p.current_creature_subtypes.contains(kind))
                    || self
                        .characteristics
                        .entry_planeswalker_types
                        .get(&src)
                        .is_some_and(|pw| p.current_planeswalker_subtypes.contains(pw))
                    || self
                        .characteristics
                        .entry_land_types
                        .get(&src)
                        .is_some_and(|lt| p.current_land_subtypes.contains(lt))
            })
            && !cursor_matches_chosen_type
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE)
            && (ability_source.is_some_and(|src| {
                self.entry_creature_type_choices
                    .get(&src)
                    .is_some_and(|kind| p.current_creature_subtypes.contains(kind))
                    || self
                        .characteristics
                        .entry_planeswalker_types
                        .get(&src)
                        .is_some_and(|pw| p.current_planeswalker_subtypes.contains(pw))
                    || self
                        .characteristics
                        .entry_land_types
                        .get(&src)
                        .is_some_and(|lt| p.current_land_subtypes.contains(lt))
            }) || cursor_matches_chosen_type)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLER)
            && p.attached_to != Some(TargetRef::Player(controller))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD)
            && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Graveyard(controller)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_OBJECT_CONTROLLER_GRAVEYARD_CARD)
        {
            let seat = p.controller.unwrap_or(p.owner);
            if !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Graveyard(seat)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            }) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_PERMANENT)
            && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT)
            && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && other
                        .current_supertypes
                        .contains(&crate::program::Supertype::Legendary)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_ANY_NONTOKEN_PERMANENT)
            && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && !other.is_token
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE)
            && !ability_source.is_some_and(|src| {
                self.characteristics
                    .linked_exiles
                    .get(&src)
                    .is_some_and(|ids| {
                        ids.iter().filter_map(|oid| evaluated.get(*oid)).any(|ex| {
                            self.name_rules
                                .shares_name(&p.current_names, &ex.current_names)
                        })
                    })
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LINKED_EXILE)
            && !ability_source.is_some_and(|src| {
                self.characteristics
                    .linked_exiles
                    .get(&src)
                    .is_some_and(|ids| {
                        ids.iter()
                            .filter_map(|oid| evaluated.get(*oid))
                            .any(|ex| p.current_types.iter().any(|t| ex.current_types.contains(t)))
                    })
                    || self
                        .characteristics
                        .imprinted_cards
                        .get(&src)
                        .is_some_and(|ids| {
                            ids.iter().filter_map(|oid| evaluated.get(*oid)).any(|ex| {
                                p.current_types.iter().any(|t| ex.current_types.contains(t))
                            })
                        })
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_CONTROLLED_CREATURE)
            && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && other.is_creature()
                    && p.current_creature_subtypes
                        .iter()
                        .any(|st| other.current_creature_subtypes.contains(st))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_HOST)
            && !ability_source
                .and_then(|src| {
                    evaluated
                        .get(src)
                        .and_then(|src| src.attached_to)
                        .or_else(|| self.attachment_host_for_ability(src))
                })
                .and_then(|host| match host {
                    TargetRef::Object(host) => evaluated.get(host),
                    _ => None,
                })
                .is_some_and(|host| {
                    p.current_creature_subtypes
                        .iter()
                        .any(|st| host.current_creature_subtypes.contains(st))
                })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_CONTROLLED_LEGENDARY_CREATURE)
            && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && other.is_creature()
                    && other
                        .current_supertypes
                        .contains(&crate::program::Supertype::Legendary)
                    && p.current_colors
                        .iter()
                        .any(|c| other.current_colors.contains(c))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NO_SHARED_LAND_TYPE_WITH_CONTROLLED_LAND)
            && evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && other.has_type(CardType::Land)
                    && p.current_land_subtypes
                        .iter()
                        .any(|lt| other.current_land_subtypes.contains(lt))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_OTHER_CARD_IN_SAME_ZONE)
            && !evaluated.objects.values().any(|other| {
                other.object != id
                    && other.zone == p.zone
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::MATCHES_CHOSEN_CARD_TYPE)
            && !self
                .resolution_cursor()
                .and_then(|cursor| cursor.results.chosen_card_type)
                .or_else(|| ability_source.and_then(|src| self.entry_chosen_card_type(src)))
                .is_some_and(|kind| p.has_type(kind))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::MATCHES_CHOSEN_NAME)
            && !self.object_matches_chosen_name(&p.current_names, ability_source)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_MATCHES_CHOSEN_NAME)
            && self.object_matches_chosen_name(&p.current_names, ability_source)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::DOUBLE_FACED) {
            let is_dfc = self
                .window
                .cards()
                .get(id)
                .and_then(|o| o.front_program(&self.programs))
                .or_else(|| self.copiable_program(id))
                .is_some_and(|prog| {
                    prog.transform_back.is_some()
                        || prog.nightbound_back.is_some()
                        || prog.modal_back.is_some()
                        || prog.siege_back.is_some()
                        || prog.disturb.is_some()
                        || prog.meld_partner.is_some()
                });
            if !is_dfc {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::FORETOLD)
            && !self.characteristics.foretold.contains_key(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::PLOTTED) && !self.plotted.contains_key(&id) {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::WAS_TURNED_FACE_UP_THIS_TURN)
            && !self.characteristics.turned_face_up_this_turn.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACKING_ALONE)
            && !self.combat.as_ref().is_some_and(|combat| {
                combat.attacker(id).is_some() && combat.attackers().count() == 1
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::CAST_THIS_TURN) {
            let cast_this_turn = (p.zone == ObjectZone::Stack
                && self
                    .window
                    .cards()
                    .get(id)
                    .is_some_and(|obj| !obj.is_spell_copy()))
                || ((self.characteristics.entered_objects_this_turn.contains(&id)
                    || p.entered_this_turn)
                    && (self.characteristics.cast_summaries.contains_key(&id)
                        || self
                            .characteristics
                            .cast_by_controller_objects
                            .contains(&id)
                        || self.characteristics.cast_from_hand_objects.contains(&id)));
            if !cast_this_turn {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_CONTROLLED_CONTINUOUSLY)
        {
            let controlled_since_start = self
                .characteristics
                .controlled_continuously_since_turn_start
                .contains(&id)
                || self
                    .window
                    .cards()
                    .get(id)
                    .and_then(GameObject::has_continuous_control_since_turn_start)
                    == Some(true);
            if controlled_since_start {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CONTROLLED_CONTINUOUSLY_SINCE_TURN_START)
        {
            let controlled_since_start = self
                .characteristics
                .controlled_continuously_since_turn_start
                .contains(&id)
                || self
                    .window
                    .cards()
                    .get(id)
                    .and_then(GameObject::has_continuous_control_since_turn_start)
                    == Some(true);
            if !controlled_since_start {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::WITHOUT_TAP_IN_ACTIVATION_COST)
            && !p
                .printed_text
                .activated
                .iter()
                .any(|a| p.abilities.activated.contains(&a.id) && !a.source_cost.taps_source())
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::WITH_TAP_ACTIVATED_ABILITY)
        {
            let has_tap = p
                .printed_text
                .activated
                .iter()
                .any(|a| p.abilities.activated.contains(&a.id) && a.source_cost.taps_source())
                || !p.intrinsic_mana.is_empty()
                || p.printed_text.mana.iter().any(|m| {
                    p.abilities.mana.contains(&m.id)
                        && !matches!(m.output, crate::mana::ManaOutput::Triggered(_))
                });
            if !has_tap {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ACTIVATED_THIS_TURN)
            && !(self.characteristics.activated_this_turn.contains(&id)
                || self
                    .characteristics
                    .activated_sources_this_turn
                    .get(&id)
                    .is_some_and(|&n| n > 0))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACKED_THIS_COMBAT)
            && !(self
                .combat
                .as_ref()
                .is_some_and(|combat| combat.attacker(id).is_some())
                || p.attacking)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_THIS_TURN)
            && !(self
                .characteristics
                .dealt_combat_damage_this_turn
                .contains(&id)
                || self
                    .characteristics
                    .combat_damage_dealt_to_player_this_turn
                    .contains(&id))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_PLAYER_THIS_COMBAT)
            && !self
                .characteristics
                .dealt_damage_to_any_player_this_combat(id, true)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_TO_PLAYER_THIS_COMBAT)
            && !self
                .characteristics
                .dealt_damage_to_any_player_this_combat(id, false)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::MILLED_THIS_TURN)
            && !self.characteristics.milled_this_turn.contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SURVEILLED_THIS_TURN)
            && !self.characteristics.surveilled_this_turn.contains(&id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::TARGET_OF_SPELL)
            && !self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .any(|entry| {
                    matches!(
                        entry.kind(),
                        StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                    ) && entry
                        .targets()
                        .targets()
                        .iter()
                        .any(|t| t.choice().target == TargetRef::Object(id))
                })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ALREADY_CHOSEN)
            || clause.flags.contains(ObjectFilterFlags::NOT_ALREADY_CHOSEN)
        {
            let is_chosen = self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("already_chosen".to_owned()),
                None,
            ) || self
                .resolution_cursor()
                .is_some_and(|cursor| cursor.prompt_chosen_objects.contains(&id));
            if clause.flags.contains(ObjectFilterFlags::ALREADY_CHOSEN) && !is_chosen {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::NOT_ALREADY_CHOSEN) && is_chosen {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::HAS_MOST_VOTES) {
            let most_votes = self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("most_votes".to_owned()),
                None,
            ) || {
                let votes_key = crate::toolbox::TagKey::Label("votes".to_owned());
                let my_votes = match self.object_tags.get(id, &votes_key) {
                    Some(crate::toolbox::TagValue::Int(n)) if n.is_positive() => Some(n),
                    _ => None,
                };
                my_votes.is_some_and(|mine| {
                    let max_votes = self
                        .object_tags
                        .objects_with_tag(&votes_key, None)
                        .into_iter()
                        .filter_map(|oid| match self.object_tags.get(oid, &votes_key) {
                            Some(crate::toolbox::TagValue::Int(n)) => Some(n),
                            _ => None,
                        })
                        .max();
                    max_votes == Some(mine)
                })
            };
            if !most_votes {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::USED_TO_CRAFT) {
            let crafted = self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("used_to_craft".to_owned()),
                None,
            ) || ability_source.is_some_and(|src| {
                self.characteristics
                    .linked_exiles
                    .get(&src)
                    .is_some_and(|ids| ids.contains(&id))
                    || self
                        .object_tags
                        .has(id, &crate::toolbox::TagKey::LinkedSource(src), None)
            });
            if !crafted {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::CONVOKED_SELF) {
            let convoked = self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("convoked_self".to_owned()),
                None,
            ) || ability_source.is_some_and(|src| {
                self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::LinkedSource(src),
                    Some(&crate::toolbox::TagValue::Text("convoke".to_owned())),
                )
            });
            if !convoked {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SADDLED_SELF_THIS_TURN)
        {
            let saddled_self = match ability_source {
                Some(src) => self
                    .characteristics
                    .saddled_by_this_turn
                    .get(&src)
                    .is_some_and(|creatures| creatures.contains(&id)),
                None => self
                    .characteristics
                    .saddled_by_this_turn
                    .values()
                    .any(|creatures| creatures.contains(&id)),
            };
            if !saddled_self {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::FOUGHT_THIS_TURN)
            && !self.characteristics.fought_this_turn.contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::BLOCKED_BY_ONLY_SELF)
            && !ability_source.is_some_and(|src| {
                self.combat.as_ref().is_some_and(|combat| {
                    let mut blockers = combat
                        .blockers()
                        .filter(|b| b.attackers().contains(&id))
                        .map(|b| b.combatant().object());
                    blockers.next() == Some(src) && blockers.next().is_none()
                })
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::BANDED_WITH_SELF) {
            let banded = self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("banded_with_self".to_owned()),
                None,
            ) || ability_source.is_some_and(|src| {
                src != id
                    && self.combat.as_ref().is_some_and(|combat| {
                        let Some(a_id) = combat.attacker(id) else {
                            return false;
                        };
                        let Some(a_src) = combat.attacker(src) else {
                            return false;
                        };
                        a_id.defender() == a_src.defender()
                            && a_id.defending_planeswalker() == a_src.defending_planeswalker()
                            && (p.has_keyword(KeywordAbility::Banding)
                                || p.keywords
                                    .iter()
                                    .any(|k| matches!(k, KeywordAbility::BandsWithOther(_)))
                                || evaluated.get(src).is_some_and(|sv| {
                                    sv.has_keyword(KeywordAbility::Banding)
                                        || sv
                                            .keywords
                                            .iter()
                                            .any(|k| matches!(k, KeywordAbility::BandsWithOther(_)))
                                }))
                    })
            });
            if !banded {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN)
            && !self
                .characteristics
                .counters_put_on_objects_this_turn
                .contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ENTERED_SINCE_LAST_TURN_ENDED)
            && !(self.characteristics.entered_objects_this_turn.contains(&id)
                || p.entered_this_turn)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::ATTACKED_LAST_TURN)
            && !self
                .characteristics
                .attacked_objects_last_turn
                .contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CAME_UNDER_CONTROL_THIS_TURN)
            && !self
                .characteristics
                .came_under_control_this_turn
                .contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::TAPPED_LAND_FOR_MANA_THIS_TURN)
            && !self
                .characteristics
                .tapped_land_for_mana_this_turn
                .contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::VOTED_SAME_CHOICE_AS_YOU)
            || clause
                .flags
                .contains(ObjectFilterFlags::VOTED_DIFFERENT_CHOICE_FROM_YOU)
        {
            let seat = p.controller.unwrap_or(p.owner);
            let latest_vote_turn = self
                .choice_history
                .iter()
                .rev()
                .find(|r| r.category == crate::toolbox::ChoiceCategory::Vote)
                .map(|r| r.turn);
            let your_vote = latest_vote_turn.and_then(|turn| {
                self.choice_history
                    .iter()
                    .rev()
                    .find(|r| {
                        r.turn == turn
                            && r.category == crate::toolbox::ChoiceCategory::Vote
                            && r.chooser == controller
                    })
                    .map(|r| &r.option_indices)
            });
            let their_vote = latest_vote_turn.and_then(|turn| {
                self.choice_history
                    .iter()
                    .rev()
                    .find(|r| {
                        r.turn == turn
                            && r.category == crate::toolbox::ChoiceCategory::Vote
                            && r.chooser == seat
                    })
                    .map(|r| &r.option_indices)
            });
            if clause
                .flags
                .contains(ObjectFilterFlags::VOTED_SAME_CHOICE_AS_YOU)
            {
                let same = self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::Label("voted_same".to_owned()),
                    None,
                ) || your_vote.is_some_and(|yv| their_vote.is_some_and(|tv| tv == yv));
                if !same {
                    return false;
                }
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::VOTED_DIFFERENT_CHOICE_FROM_YOU)
            {
                let diff = self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::Label("voted_different".to_owned()),
                    None,
                ) || your_vote.is_some_and(|yv| their_vote.is_some_and(|tv| tv != yv));
                if !diff {
                    return false;
                }
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::COLOR_NOT_IN_COMMANDER_IDENTITY)
        {
            let mut identity = BTreeSet::new();
            if let Some(id_colors) = self
                .commander_color_identities
                .as_ref()
                .and_then(|m| m.get(&controller))
            {
                identity.extend(id_colors.iter().copied());
            } else {
                for obj in evaluated.objects.values() {
                    if obj.commander_owner == Some(controller) {
                        identity.extend(obj.current_colors.iter().copied());
                    }
                }
            }
            if !p.current_colors.iter().any(|c| !identity.contains(c)) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::MANA_VALUE_OF_CHOSEN_QUALITY)
            || clause
                .flags
                .contains(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN)
        {
            let mv = if p.zone == ObjectZone::Battlefield {
                self.permanent_mana_value(id)
            } else {
                self.copiable_program(id).map(Program::mana_value)
            }
            .unwrap_or_else(|| p.defined.mana_value.clone());
            let chosen_num = self
                .resolution_cursor()
                .and_then(|c| c.results.chosen_number.clone());
            let chosen_odd_even = ability_source.and_then(|src| {
                let is_odd_even = self
                    .copiable_program(src)
                    .and_then(Program::permanent)
                    .and_then(|perm| perm.entry_tap)
                    == Some(crate::land::EntryTap::ChooseOddOrEven);
                is_odd_even
                    .then(|| self.characteristics.entry_option_choices.get(&src).copied())
                    .flatten()
            });
            let matches_chosen = if let Some(ref num) = chosen_num {
                Some(&mv == num)
            } else if let Some(parity) = chosen_odd_even {
                mv.to_usize().map(|n| {
                    (parity == 0 && !n.is_multiple_of(2)) || (parity == 1 && n.is_multiple_of(2))
                })
            } else {
                None
            };
            if clause
                .flags
                .contains(ObjectFilterFlags::MANA_VALUE_OF_CHOSEN_QUALITY)
                && matches_chosen != Some(true)
            {
                return false;
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN)
                && matches_chosen != Some(false)
            {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_ALL_CARD_TYPES)
        {
            let anchor = ability_source
                .and_then(|src| evaluated.get(src))
                .or_else(|| resolving_trigger_subject().and_then(|tid| evaluated.get(tid)))
                .or_else(|| resolving_target_id().and_then(|tid| evaluated.get(tid)));
            if !anchor
                .is_some_and(|a| !a.current_types.is_empty() && p.current_types == a.current_types)
            {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_MANA_SPENT)
        {
            let spent_colors = ability_source
                .and_then(|src| self.characteristics.cast_summaries.get(&src))
                .or_else(|| {
                    self.window.resolving().and_then(|e| match e.kind() {
                        StackKind::CardSpell(obj) => self.characteristics.cast_summaries.get(obj),
                        _ => None,
                    })
                })
                .map(|summary| &summary.colors_spent);
            if !spent_colors
                .is_some_and(|colors| colors.iter().any(|c| p.current_colors.contains(c)))
            {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_MOST_RECENT_SPELL)
            && !self
                .characteristics
                .most_recent_spell_colors
                .iter()
                .any(|c| p.current_colors.contains(c))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_MANA_PRODUCED)
        {
            let produced_match = self.resolution_cursor().is_some_and(|cursor| {
                cursor
                    .chosen_effect_color
                    .and_then(crate::characteristics::Color::from_mana)
                    .is_some_and(|c| p.current_colors.contains(&c))
                    || cursor.chosen_distinct_colors.iter().any(|mt| {
                        crate::characteristics::Color::from_mana(*mt)
                            .is_some_and(|c| p.current_colors.contains(&c))
                    })
            }) || [
                (ManaType::White, crate::characteristics::Color::White),
                (ManaType::Blue, crate::characteristics::Color::Blue),
                (ManaType::Black, crate::characteristics::Color::Black),
                (ManaType::Red, crate::characteristics::Color::Red),
                (ManaType::Green, crate::characteristics::Color::Green),
            ]
            .into_iter()
            .any(|(mt, c)| {
                p.current_colors.contains(&c) && self.mana(controller, mt).is_positive()
            });
            if !produced_match {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::EXILED_BY_SOURCE_YOU_CONTROLLED)
        {
            let exiled_by_you = p.zone == ObjectZone::Exile
                && (self
                    .characteristics
                    .linked_exiles
                    .iter()
                    .chain(self.characteristics.imprinted_cards.iter())
                    .chain(self.characteristics.ability_donors_in_exile.iter())
                    .any(|(src, ids)| {
                        ids.contains(&id)
                            && evaluated
                                .get(*src)
                                .is_some_and(|sv| sv.controller == Some(controller))
                    })
                    || self.independent_exile_links.iter().any(|((src, _), ids)| {
                        ids.contains(&id)
                            && evaluated
                                .get(*src)
                                .is_some_and(|sv| sv.controller == Some(controller))
                    })
                    || self
                        .exile_play_until_next
                        .get(&id)
                        .is_some_and(|(_, seat)| *seat == controller));
            if !exiled_by_you {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::WAS_BLOCKED_THIS_TURN)
            && !self.characteristics.was_blocked_this_turn.contains(&id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CAME_UNDER_YOUR_CONTROL_THIS_TURN)
            && !(p.controller == Some(controller)
                && self
                    .characteristics
                    .came_under_control_this_turn
                    .contains(&id))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::STAT_DIFFERS_FROM_BASE)
            && !p
                .power_toughness
                .as_ref()
                .is_some_and(|pt| pt.derived != pt.base)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::IS_RING_BEARER)
            && !self
                .characteristics
                .ring_bearer
                .values()
                .any(|&bearer| bearer == id)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::IS_HAUNTED)
            && !self
                .characteristics
                .haunting_target
                .values()
                .any(|&haunted| haunted == id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::STUCK_TOGETHER_FORMING_SOURCE)
            && !source
                .id
                .is_some_and(|src| self.characteristics.is_stuck_together_with(id, src))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::WAS_CAST)
            || clause.flags.contains(ObjectFilterFlags::WAS_NOT_CAST)
        {
            let was_cast = self.characteristics.cast_summaries.contains_key(&id)
                || self
                    .characteristics
                    .cast_by_controller_objects
                    .contains(&id)
                || self.characteristics.cast_from_hand_objects.contains(&id)
                || (p.zone == ObjectZone::Stack
                    && self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|obj| !obj.is_spell_copy()));
            if clause.flags.contains(ObjectFilterFlags::WAS_CAST) && !was_cast {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::WAS_NOT_CAST) && was_cast {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::NOT_IN_LAST_MOVED)
            && self
                .resolution_cursor()
                .is_some_and(|cursor| cursor.results.last_moved_objects.contains(&id))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE)
            && !matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if evaluated.get(host).is_some_and(|h| {
                        h.zone == ObjectZone::Battlefield
                            && h.is_creature()
                            && h.controller == Some(controller)
                    })
            )
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ENCHANTED_BY_CONTROLLER_AURA)
            && !evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.controller == Some(controller)
                    && att.attached_to == Some(TargetRef::Object(id))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    )
            })
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::TRANSFORMED)
            && !self
                .window
                .cards()
                .get(id)
                .is_some_and(GameObject::transformed)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::STICKERED)
            || clause.required_sticker_kind.is_some()
        {
            let kind = clause
                .required_sticker_kind
                .unwrap_or(crate::program::StickerKindFilter::Any);
            let labels: &[&str] = match kind {
                crate::program::StickerKindFilter::Any => &[
                    "STICKERED",
                    "sticker",
                    "sticker_name",
                    "sticker:name",
                    "sticker_art",
                    "sticker:art",
                    "sticker_ability",
                    "sticker:ability",
                    "sticker_pt",
                    "sticker:pt",
                    "sticker:power_toughness",
                ],
                crate::program::StickerKindFilter::Name => &["sticker_name", "sticker:name"],
                crate::program::StickerKindFilter::Art => &["sticker_art", "sticker:art"],
                crate::program::StickerKindFilter::Ability => {
                    &["sticker_ability", "sticker:ability"]
                }
                crate::program::StickerKindFilter::PowerToughness => {
                    &["sticker_pt", "sticker:pt", "sticker:power_toughness"]
                }
            };
            let stickered = labels.iter().any(|label| {
                self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::Label((*label).to_owned()),
                    None,
                )
            });
            if !stickered {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::HAS_NONBASIC_LAND_TYPE)
            && !p.current_land_subtypes.iter().any(|lt| {
                !matches!(
                    lt,
                    crate::land::LandType::Plains
                        | crate::land::LandType::Island
                        | crate::land::LandType::Swamp
                        | crate::land::LandType::Mountain
                        | crate::land::LandType::Forest
                )
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_GAME)
            && !ability_source.is_some_and(|src| {
                self.characteristics
                    .dealt_damage_by_source_this_game
                    .get(&src)
                    .is_some_and(|victims| victims.contains(&id))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CREWED_SOURCE_THIS_TURN)
            && !ability_source.is_some_and(|src| {
                self.characteristics
                    .crewed_by_this_turn
                    .get(&src)
                    .is_some_and(|crewers| crewers.contains(&id))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_LAST_MOVED)
            && !matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if self.resolution_cursor().is_some_and(|cursor| {
                        cursor.results.last_moved_objects.contains(&host)
                            || cursor
                                .results
                                .last_action_snapshots
                                .iter()
                                .any(|snap| snap.object == host)
                    })
            )
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_ENCHANTED_PLAYER)
            && !self
                .enchanted_player_of(ability_source)
                .is_some_and(|seat| p.attached_to == Some(TargetRef::Player(seat)))
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::OTHER_THAN_TARGET) {
            let is_target = resolving_target_id() == Some(id)
                || self.window.resolving().is_some_and(|entry| {
                    entry.targets().targets().iter().any(|t| {
                        match t.choice().target {
                        TargetRef::Object(tid) => tid == id,
                        TargetRef::Stack(entry_id) => self
                            .window
                            .entries()
                            .iter()
                            .find(|se| se.id() == entry_id)
                            .is_some_and(|se| {
                                matches!(se.kind(), StackKind::CardSpell(obj_id) if *obj_id == id)
                            }),
                        TargetRef::Player(_) => false,
                    }
                    })
                });
            if is_target {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::OTHER_THAN_CHOSEN) {
            let is_chosen = self.resolution_cursor().is_some_and(|cursor| {
                cursor.random_selection == Some(id) || cursor.chosen_token_equipment == Some(id)
            }) || ability_source
                .is_some_and(|src| self.characteristics.entry_chosen_permanent(src) == Some(id))
                || self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::Label("chosen".to_owned()),
                    None,
                );
            if is_chosen {
                return false;
            }
        }
        // `ObjectFilterFlags::AT_RANDOM` is selection-mode metadata and does not reject candidates.
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_ENTERED_THIS_TURN)
            && (p.entered_this_turn || self.characteristics.entered_objects_this_turn.contains(&id))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_TO_SOURCE_THIS_TURN)
            && !ability_source
                .is_some_and(|src| self.characteristics.damaged_by_source_this_turn(id, src))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_TARGET_THIS_TURN)
            && !resolving_target_id()
                .is_some_and(|tid| self.characteristics.damaged_by_source_this_turn(tid, id))
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::POWER_OF_CHOSEN_PARITY)
        {
            let chosen_parity = ability_source
                .and_then(|src| {
                    let is_odd_even = self
                        .copiable_program(src)
                        .and_then(Program::permanent)
                        .and_then(|perm| perm.entry_tap)
                        == Some(crate::land::EntryTap::ChooseOddOrEven);
                    is_odd_even
                        .then(|| self.characteristics.entry_option_choices.get(&src).copied())
                        .flatten()
                })
                .or_else(|| {
                    self.resolution_cursor()
                        .and_then(|c| c.results.chosen_option_index.or(c.chosen_option_index))
                });
            let matches_parity = chosen_parity.is_some_and(|parity| {
                p.power_toughness.as_ref().is_some_and(|pt| {
                    let power = &pt.derived.power;
                    let abs_power = if power.is_positive() {
                        power.clone()
                    } else {
                        RulesInteger::from(0).minus(power)
                    };
                    let is_even =
                        abs_power.nonnegative_half_rounded_down().times(&2.into()) == abs_power;
                    (parity == 0 && !is_even) || (parity == 1 && is_even)
                })
            });
            if !matches_parity {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DIDNT_ATTACK_EXCEPT_SUMMONING_SICK)
        {
            let attacked = p.attacked_this_turn
                || self
                    .characteristics
                    .attacked_objects_this_turn
                    .contains(&id);
            let controlled_since_start = self
                .characteristics
                .controlled_continuously_since_turn_start
                .contains(&id)
                || self
                    .window
                    .cards()
                    .get(id)
                    .and_then(GameObject::has_continuous_control_since_turn_start)
                    == Some(true);
            let summoning_sick = !controlled_since_start && !p.has_keyword(KeywordAbility::Haste);
            if attacked || summoning_sick {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER)
        {
            let mv = if p.zone == ObjectZone::Battlefield {
                self.permanent_mana_value(id)
            } else {
                self.copiable_program(id).map(Program::mana_value)
            }
            .unwrap_or_else(|| p.defined.mana_value.clone());
            let chosen_num = self
                .resolution_cursor()
                .and_then(|c| c.results.chosen_number.clone());
            if !chosen_num.is_some_and(|num| mv == num) {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::IS_THE_COPY) {
            let is_copy = self
                .window
                .cards()
                .get(id)
                .is_some_and(GameObject::is_spell_copy)
                || self.characteristics.entry_copies.contains_key(&id)
                || (p.is_token
                    && self
                        .resolution_cursor()
                        .is_some_and(|c| c.last_created_tokens.contains(&id)));
            if !is_copy {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_ATTACHED_HOST_THIS_TURN)
        {
            let host_dealt = ability_source
                .and_then(|src| {
                    evaluated
                        .get(src)
                        .and_then(|v| v.attached_to)
                        .or_else(|| self.attachment_host_for_ability(src))
                })
                .and_then(|host| match host {
                    TargetRef::Object(host_id) => Some(host_id),
                    _ => None,
                })
                .is_some_and(|host_id| {
                    self.characteristics
                        .damaged_by_source_this_turn(host_id, id)
                });
            if !host_dealt {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ENTERED_OR_CAST_FROM_GRAVEYARD)
        {
            let from_gy = self.characteristics.entered_or_cast_from_graveyard(id)
                || self.characteristics.entered_from_graveyard.contains(&id)
                || self.characteristics.entered_from_zone.get(&id)
                    == Some(&crate::program::SourceZoneFilter::Graveyard)
                || self
                    .characteristics
                    .cast_summaries
                    .get(&id)
                    .is_some_and(|s| s.cast_from_graveyard)
                || self.window.entries().iter().any(|entry| {
                    self.window.spell_object(entry) == Some(id)
                        && (entry.cast_from_graveyard || entry.cast_summary().cast_from_graveyard)
                });
            if !from_gy {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ENTERED_OR_CAST_FROM_EXILE)
        {
            let from_exile = self.characteristics.entered_or_cast_from_exile(id)
                || self.characteristics.entered_from_zone.get(&id)
                    == Some(&crate::program::SourceZoneFilter::Exile)
                || self
                    .characteristics
                    .cast_summaries
                    .get(&id)
                    .is_some_and(|s| s.cast_from_exile)
                || self.window.entries().iter().any(|entry| {
                    self.window.spell_object(entry) == Some(id)
                        && entry.cast_summary().cast_from_exile
                });
            if !from_exile {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_ANY_PERMANENT)
            && !matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if evaluated
                        .get(host)
                        .is_some_and(|view| view.zone == ObjectZone::Battlefield)
            )
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::HAS_LEGENDARY_EQUIPMENT_ATTACHED)
        {
            let has_legendary_equipment = evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(id))
                    && att
                        .current_supertypes
                        .contains(&crate::program::Supertype::Legendary)
                    && att
                        .current_artifact_subtypes
                        .contains(&crate::program::ArtifactSubtype::Equipment)
            });
            if !has_legendary_equipment {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA)
            && !Self::object_can_produce_colorless_mana(p)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CYCLED_OR_DISCARDED_THIS_TURN)
        {
            let cycled_or_discarded = self.characteristics.cycled_or_discarded_this_turn(id)
                || self
                    .cast_history
                    .as_ref()
                    .is_some_and(|history| history.discarded.contains_key(&id))
                || self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::Label("cycled_this_turn".to_owned()),
                    None,
                )
                || self.object_tags.has(
                    id,
                    &crate::toolbox::TagKey::Label("discarded_this_turn".to_owned()),
                    None,
                );
            if !cycled_or_discarded {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_CONTROLLED)
        {
            let has_same_name = evaluated.objects.values().any(|other| {
                other.object != id
                    && other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            });
            if !has_same_name {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DIFFERENT_NAME_FROM_EACH_CONTROLLED)
        {
            let shares_with_controlled = evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            });
            if shares_with_controlled {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NO_SHARED_CREATURE_TYPE_WITH_CONTROLLED_OR_GY)
        {
            let p_changeling =
                p.carries_creature_subtypes() && p.has_keyword(KeywordAbility::Changeling);
            let p_has_any_subtype = p_changeling || !p.current_creature_subtypes.is_empty();
            let shares_type = p_has_any_subtype
                && evaluated.objects.values().any(|other| {
                    if other.object == id {
                        return false;
                    }
                    let in_scope = (other.zone == ObjectZone::Battlefield
                        && other.controller == Some(controller)
                        && other.is_creature())
                        || (other.zone == ObjectZone::Graveyard(controller)
                            && other.has_type(CardType::Creature));
                    if !in_scope {
                        return false;
                    }
                    let other_changeling = other.carries_creature_subtypes()
                        && other.has_keyword(KeywordAbility::Changeling);
                    if p_changeling {
                        other_changeling || !other.current_creature_subtypes.is_empty()
                    } else if other_changeling {
                        !p.current_creature_subtypes.is_empty()
                    } else {
                        !p.current_creature_subtypes
                            .is_disjoint(&other.current_creature_subtypes)
                    }
                });
            if shares_type {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_CHOSEN_THIS_WAY)
        {
            let chosen_this_way = self.resolution_cursor().is_some_and(|cursor| {
                cursor.results.last_moved_objects.contains(&id)
                    || cursor.random_selection == Some(id)
                    || cursor.chosen_token_equipment == Some(id)
                    || cursor.env.iter().any(|(slot, val)| {
                        slot != crate::toolbox::BindingId::LOOP_OBJECT
                            && match val {
                                crate::toolbox::ExecValue::Objects(ids) => ids.contains(&id),
                                crate::toolbox::ExecValue::Targets(ts) => {
                                    ts.contains(&TargetRef::Object(id))
                                }
                                _ => false,
                            }
                    })
            }) || self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("chosen".to_owned()),
                None,
            ) || self.object_tags.has(
                id,
                &crate::toolbox::TagKey::Label("already_chosen".to_owned()),
                None,
            );
            if chosen_this_way {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CONTROLLER_DEALT_COMBAT_DAMAGE_BY_SOURCE)
        {
            let seat = p.controller.unwrap_or(p.owner);
            let dealt_combat = ability_source.is_some_and(|src| {
                self.combat_damaged_players_by_source
                    .get(&src)
                    .is_some_and(|players| players.contains(&seat))
            });
            if !dealt_combat {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CAN_BE_ENCHANTED_BY_SOURCE)
        {
            let can_be_enchanted = ability_source
                .and_then(|src| evaluated.get(src))
                .is_some_and(|aura| {
                    self.aura_can_enchant_object(
                        aura,
                        id,
                        aura.controller.unwrap_or(controller),
                        evaluated,
                    )
                });
            if !can_be_enchanted {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::COIN_FLIP_TAILS_THIS_WAY)
        {
            let tails_key = crate::toolbox::TagKey::Label("coin_flip_tails".to_owned());
            let heads_key = crate::toolbox::TagKey::Label("coin_flip_heads".to_owned());
            let has_per_object_tags = !self
                .object_tags
                .objects_with_tag(&tails_key, None)
                .is_empty()
                || !self
                    .object_tags
                    .objects_with_tag(&heads_key, None)
                    .is_empty();
            let came_up_tails = if has_per_object_tags {
                self.object_tags.has(id, &tails_key, None)
            } else {
                self.characteristics.last_coin_flip_results.last() == Some(&false)
                    || self
                        .resolution_cursor()
                        .and_then(|c| c.results.last_coin_flip_won)
                        == Some(false)
            };
            if !came_up_tails {
                return false;
            }
        }
        if clause.flags.contains(ObjectFilterFlags::CAN_ENCHANT_SOURCE) {
            let can_enchant = ability_source.is_some_and(|src| {
                self.aura_can_enchant_object(p, src, p.controller.unwrap_or(controller), evaluated)
            });
            if !can_enchant {
                return false;
            }
        }
        if !crate::characteristics::world_eval::matches_object_filter_state_flags(
            clause.flags,
            clause.turn_history,
            clause.graveyard_position,
            id,
            p,
            controller,
            Some(&self.characteristics),
            self.combat.as_ref(),
            Some(self.window.cards()),
            Some(&evaluated.objects),
        ) {
            return false;
        }
        if matches!(
            clause.turn_history,
            Some(
                crate::program::ObjectTurnHistory::CrewedSourceThisTurn
                    | crate::program::ObjectTurnHistory::TappedForSourceAbilitiesThisTurn
            )
        ) && !ability_source.is_some_and(|src| {
            self.characteristics
                .crewed_by_this_turn
                .get(&src)
                .is_some_and(|set| set.contains(&id))
        }) {
            return false;
        }
        if matches!(
            clause.turn_history,
            Some(crate::program::ObjectTurnHistory::AttackedLoopPlayer)
        ) {
            let loop_player = self.resolution_cursor().and_then(|c| {
                c.env
                    .players(crate::toolbox::BindingId::LOOP_PLAYER)
                    .first()
                    .copied()
                    .or(c.results.loop_player)
            });
            let attacked_loop = loop_player.is_some_and(|seat| {
                self.characteristics
                    .attacked_by_objects_this_turn
                    .get(&seat)
                    .is_some_and(|ids| ids.contains(&id))
                    || self.combat.as_ref().is_some_and(|c| {
                        c.attacker(id).is_some_and(|a| {
                            a.defending_planeswalker().is_none() && a.defender() == seat
                        })
                    })
            });
            if !attacked_loop {
                return false;
            }
        }
        if matches!(
            clause.turn_history,
            Some(crate::program::ObjectTurnHistory::AttackingMostLifePlayer)
        ) {
            let ok = self.combat.as_ref().is_some_and(|combat| {
                combat.attacker(id).is_some_and(|a| {
                    if a.defending_planeswalker().is_some() {
                        return false;
                    }
                    let def = a.defender();
                    let Some(def_life) = self.life.get(def) else {
                        return false;
                    };
                    self.window
                        .participants()
                        .iter()
                        .copied()
                        .filter(|&other| other != def)
                        .all(|other| self.life.get(other).is_none_or(|ol| def_life >= ol))
                })
            });
            if !ok {
                return false;
            }
        }
        if let Some(crate::program::ObjectTurnHistory::NthSpellCastThisTurn {
            ordinal,
            card_types,
            subtype,
        }) = clause.turn_history
        {
            let target_ord = usize::from(ordinal);
            let obj_card = self.window.cards().get(id).and_then(|c| c.card_id());
            let ok = target_ord > 0
                && p.controller
                    .and_then(|ctrl| self.characteristics.cast_spells_this_turn.get(&ctrl))
                    .is_some_and(|records| {
                        let mut matched_idx = 0usize;
                        for rec in records {
                            if !card_types.is_empty()
                                && (rec.types.bits() & card_types.bits()) != card_types.bits()
                            {
                                continue;
                            }
                            if let Some(sub) = subtype
                                && !rec.subtypes.contains(&sub)
                            {
                                continue;
                            }
                            matched_idx = matched_idx.saturating_add(1);
                            if rec.object == id || (obj_card.is_some() && obj_card == rec.card) {
                                return matched_idx == target_ord;
                            }
                        }
                        false
                    });
            if !ok {
                return false;
            }
        }
        if matches!(
            clause.turn_history,
            Some(crate::program::ObjectTurnHistory::BlockedOrBlockedByTargetThisTurn)
        ) {
            let target_obj = self
                .window
                .resolving()
                .and_then(|e| self.instruction_target(e).ok())
                .and_then(|t| match t.choice().target {
                    TargetRef::Object(tid) => Some(tid),
                    _ => None,
                });
            let blocked_rel = target_obj.is_some_and(|tid| {
                self.characteristics.turn_block_records.iter().any(|rec| {
                    (rec.blocker == id && rec.attacker == tid)
                        || (rec.attacker == id && rec.blocker == tid)
                })
            });
            if !blocked_rel {
                return false;
            }
        }
        if let Some(binding) = clause.bound_color_filter {
            let color_ok = self
                .resolution_cursor()
                .and_then(|c| c.env.colors(binding))
                .is_some_and(|mask| mask.matches_any(&p.current_colors));
            if !color_ok {
                return false;
            }
        }
        if let Some(name_rule) = clause.name_rule
            && name_rule.needs_runtime_context()
        {
            if matches!(
                name_rule,
                crate::program::NameRuleFilter::SharesCompleteWordWithDiscardedCost
            ) {
                let matched = self
                    .window
                    .resolving()
                    .and_then(|res| self.payloads.get(&res.id()))
                    .and_then(|payload| match payload {
                        StackPayload::Instructions(p) => Some(&p.discarded_cost_names),
                        _ => None,
                    })
                    .is_some_and(|names_list| {
                        names_list.iter().any(|discarded_names| {
                            crate::program::names_share_complete_word(
                                &p.current_names,
                                discarded_names,
                            )
                        })
                    });
                if !matched {
                    return false;
                }
            } else if let crate::program::NameRuleFilter::WordCountEqualsChosenNumber {
                slot, ..
            } = name_rule
            {
                let chosen_num: Option<i64> = match slot {
                    Some(s) => self
                        .resolution_cursor()
                        .and_then(|c| c.env.int(s))
                        .and_then(RulesInteger::to_usize)
                        .and_then(|u| i64::try_from(u).ok()),
                    None => ability_source
                        .and_then(|src| self.characteristics.entry_chosen_number(src))
                        .map(i64::from),
                };
                if !chosen_num
                    .is_some_and(|n| name_rule.matches_with_chosen_number(&p.current_names, n))
                {
                    return false;
                }
            } else if let crate::program::NameRuleFilter::StartsWithEitherChosenLetter(s1, s2) =
                name_rule
            {
                let decode_slot = |slot: Option<crate::toolbox::BindingId>| {
                    slot.and_then(|s| self.resolution_cursor().and_then(|c| c.env.int(s)))
                        .and_then(RulesInteger::to_usize)
                        .and_then(crate::program::decode_chosen_letter)
                };
                let c1 = decode_slot(s1);
                let c2 = decode_slot(s2);
                let ok = c1.is_some_and(|ch| name_rule.matches_with_letter(&p.current_names, ch))
                    || c2.is_some_and(|ch| name_rule.matches_with_letter(&p.current_names, ch));
                if !ok {
                    return false;
                }
            } else if let crate::program::NameRuleFilter::StartsWithLetterInChosenRange(slot) =
                name_rule
            {
                let range_idx = slot
                    .and_then(|s| self.resolution_cursor().and_then(|c| c.env.int(s)))
                    .and_then(RulesInteger::to_usize)
                    .or_else(|| {
                        ability_source.and_then(|src| {
                            self.characteristics
                                .entry_option_choices
                                .get(&src)
                                .map(|&v| usize::from(v))
                        })
                    });
                if !range_idx
                    .is_some_and(|idx| name_rule.matches_with_letter_range(&p.current_names, idx))
                {
                    return false;
                }
            } else if let crate::program::NameRuleFilter::StartsWithSameLetterAsBound(slot) =
                name_rule
            {
                let ref_letter = slot
                    .and_then(|s| self.resolution_cursor().map(|c| c.env.objects(s).to_vec()))
                    .or_else(|| {
                        self.resolution_cursor()
                            .map(|c| c.results.last_moved_objects.clone())
                    })
                    .and_then(|ids| {
                        ids.into_iter().find_map(|ref_id| {
                            evaluated
                                .get(ref_id)
                                .and_then(|o| {
                                    crate::program::first_letter_of_names(&o.current_names)
                                })
                                .or_else(|| {
                                    self.copiable_program(ref_id).and_then(|prog| {
                                        crate::program::first_letter_of_names(&prog.names)
                                    })
                                })
                        })
                    });
                if !ref_letter.is_some_and(|ch| {
                    crate::program::first_letter_of_names(&p.current_names) == Some(ch)
                }) {
                    return false;
                }
            } else if let crate::program::NameRuleFilter::LetterCountCompareSource(op) = name_rule {
                let ok = ability_source
                    .and_then(|src| evaluated.get(src))
                    .is_some_and(|src| {
                        op.evaluate(
                            &RulesInteger::from_usize(crate::program::count_letters_in_names(
                                &p.current_names,
                            )),
                            &RulesInteger::from_usize(crate::program::count_letters_in_names(
                                &src.current_names,
                            )),
                        )
                    });
                if !ok {
                    return false;
                }
            } else {
                let letter_val = name_rule
                    .letter_binding()
                    .and_then(|slot| self.resolution_cursor().and_then(|c| c.env.int(slot)))
                    .or_else(|| {
                        ability_source.and_then(|src| {
                            self.characteristics
                                .object_state_track_ints
                                .get(&(src, "chosen_letter".to_string()))
                        })
                    })
                    .and_then(RulesInteger::to_usize)
                    .and_then(crate::program::decode_chosen_letter);
                if !letter_val.is_some_and(|ch| name_rule.matches_with_letter(&p.current_names, ch))
                {
                    return false;
                }
            }
        }
        if (clause.printing.is_some()
            || clause.tabletop.is_some()
            || !clause.extra_flags.is_empty())
            && !self.matches_extended_clause_predicates(
                clause,
                p,
                controller,
                source,
                excluded_subtypes,
                evaluated,
            )
        {
            return false;
        }
        if let Some(rel) = clause.bound_relation {
            let bound_ids: Vec<ObjectId> = self
                .resolution_cursor()
                .map(|c| c.env.objects(rel.binding).to_vec())
                .unwrap_or_default();
            let rel_ok = !bound_ids.is_empty()
                && bound_ids.iter().any(|&ref_id| {
                    let ref_proj = evaluated.get(ref_id);
                    match rel.relation {
                        crate::program::ObjectRelation::NotSameObject => id != ref_id,
                        crate::program::ObjectRelation::AttachedTo => {
                            p.attached_to == Some(TargetRef::Object(ref_id))
                        }
                        crate::program::ObjectRelation::SameController => {
                            let ref_ctrl = ref_proj.and_then(|r| r.controller);
                            p.controller.is_some() && p.controller == ref_ctrl
                        }
                        crate::program::ObjectRelation::SharesColor => ref_proj.is_some_and(|r| {
                            p.current_colors
                                .iter()
                                .any(|c| r.current_colors.contains(c))
                        }),
                        crate::program::ObjectRelation::SharesCardType => {
                            ref_proj.is_some_and(|r| {
                                p.current_types.iter().any(|t| r.current_types.contains(t))
                            })
                        }
                        crate::program::ObjectRelation::SharesCreatureType => {
                            ref_proj.is_some_and(|r| {
                                p.current_creature_subtypes
                                    .iter()
                                    .any(|t| r.current_creature_subtypes.contains(t))
                            })
                        }
                        crate::program::ObjectRelation::SameName => ref_proj.is_some_and(|r| {
                            !p.current_names.is_empty()
                                && p.current_names
                                    .iter()
                                    .any(|n| r.current_names.iter().any(|m| m == n))
                        }),
                        crate::program::ObjectRelation::DifferentName => ref_proj.is_none_or(|r| {
                            !p.current_names
                                .iter()
                                .any(|n| r.current_names.iter().any(|m| m == n))
                        }),
                        crate::program::ObjectRelation::PowerCompare(cmp) => {
                            match (
                                p.power_toughness.as_ref(),
                                ref_proj.and_then(|r| r.power_toughness.as_ref()),
                            ) {
                                (Some(a), Some(b)) => {
                                    cmp.evaluate(&a.derived.power, &b.derived.power)
                                }
                                _ => false,
                            }
                        }
                        crate::program::ObjectRelation::ToughnessCompare(cmp) => {
                            match (
                                p.power_toughness.as_ref(),
                                ref_proj.and_then(|r| r.power_toughness.as_ref()),
                            ) {
                                (Some(a), Some(b)) => {
                                    cmp.evaluate(&a.derived.toughness, &b.derived.toughness)
                                }
                                _ => false,
                            }
                        }
                        crate::program::ObjectRelation::ManaValueCompare(cmp) => ref_proj
                            .is_some_and(|r| {
                                cmp.evaluate(&p.defined.mana_value, &r.defined.mana_value)
                            }),
                    }
                });
            if !rel_ok {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN)
        {
            let dealt_combat = self.characteristics.has_dealt_combat_damage_this_turn(id)
                && self
                    .characteristics
                    .players_dealt_combat_damage_this_turn
                    .contains(&controller);
            if !dealt_combat {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CAST_FROM_OUTSIDE_HAND)
        {
            let from_outside_hand =
                self.characteristics
                    .cast_summaries
                    .get(&id)
                    .is_some_and(|summary| {
                        summary.cast_from_outside_hand
                            || summary.cast_from_graveyard
                            || summary.cast_from_exile
                    });
            if !from_outside_hand {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_PERMANENT)
        {
            let attached_controlled = matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if evaluated.get(host).is_some_and(|h| {
                        h.zone == ObjectZone::Battlefield && h.controller == Some(controller)
                    })
            );
            if !attached_controlled {
                return false;
            }
        }
        if let Some(kind) = clause.counter_put_not_removed_by_source {
            let Some(src) = source.id else {
                return false;
            };
            if !self
                .characteristics
                .has_counter_put_not_removed_by_source(src, kind, p.object)
            {
                return false;
            }
        }
        if clause.mana_cost_payable_by_spent_x
            && !self.object_mana_cost_payable_by_spent_x(p.object)
        {
            return false;
        }
        if let Some(host_filter) = clause.attached_host {
            let host_clause = host_filter.to_clause();
            let attached_ok = match host_filter.direction {
                crate::program::AttachmentDirection::AttachedToHost => matches!(
                    p.attached_to,
                    Some(TargetRef::Object(host))
                        if evaluated.get(host).is_some_and(|h| {
                            h.zone == ObjectZone::Battlefield
                                && self.matches_object_clause_with_source(
                                    host_clause,
                                    h,
                                    controller,
                                    source,
                                    excluded_subtypes,
                                    evaluated,
                                )
                        })
                ),
                crate::program::AttachmentDirection::HasAttached => {
                    evaluated.objects.values().any(|att| {
                        att.zone == ObjectZone::Battlefield
                            && att.attached_to == Some(TargetRef::Object(p.object))
                            && self.matches_object_clause_with_source(
                                host_clause,
                                att,
                                controller,
                                source,
                                excluded_subtypes,
                                evaluated,
                            )
                    })
                }
            };
            if !attached_ok {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::HAS_AT_LEAST_ONE_TARGET)
        {
            let has_target = self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .find(|entry| self.window.spell_object(entry) == Some(id))
                .is_some_and(|entry| !entry.targets().targets().is_empty());
            if !has_target {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CONTROLLED_BY_CHOSEN_PLAYER)
        {
            let chosen_player = ability_source
                .and_then(|src| self.characteristics.entry_player_choices.get(&src).copied())
                .or_else(|| self.resolution_cursor().and_then(|c| c.chosen_opponent));
            if !chosen_player.is_some_and(|seat| p.controller == Some(seat)) {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SINGLE_TARGET_SPELL)
        {
            let has_single_target = self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .find(|entry| self.window.spell_object(entry) == Some(id))
                .is_some_and(|entry| entry.targets().targets().len() == 1);
            if !has_single_target {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACKED_CONTROLLER_THIS_TURN)
        {
            let attacked_controller = self
                .characteristics
                .attacked_by_objects_this_turn
                .get(&controller)
                .is_some_and(|ids| ids.contains(&id))
                || self.combat.as_ref().is_some_and(|c| {
                    c.attacker(id).is_some_and(|a| {
                        a.defender() == controller
                            || a.defending_planeswalker().is_some_and(|def_id| {
                                evaluated
                                    .get(def_id)
                                    .is_some_and(|view| view.controller == Some(controller))
                            })
                    })
                });
            if !attacked_controller {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACKED_OPPONENT_THIS_TURN)
        {
            let opponents = self
                .combat_rules
                .opponents(self.window.participants(), controller)
                .ok();
            let attacked_opponent = opponents.as_ref().is_some_and(|opps| {
                opps.iter().any(|opp| {
                    self.characteristics
                        .attacked_by_objects_this_turn
                        .get(opp)
                        .is_some_and(|ids| ids.contains(&id))
                }) || self.combat.as_ref().is_some_and(|c| {
                    c.attacker(id).is_some_and(|a| {
                        opps.contains(&a.defender())
                            || a.defending_planeswalker().is_some_and(|def_id| {
                                evaluated.get(def_id).is_some_and(|view| {
                                    view.controller.is_some_and(|ctrl| opps.contains(&ctrl))
                                })
                            })
                    })
                })
            });
            if !attacked_opponent {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::BLOCKED_BY_SOURCE_THIS_COMBAT)
        {
            let blocked_by_source = ability_source.is_some_and(|src| {
                self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .blocker(src)
                        .is_some_and(|b| b.attackers().contains(&id))
                        || self.characteristics.was_blocked_by_this_turn(id, src)
                })
            });
            if !blocked_by_source {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN)
        {
            let mut target_ids: Vec<ObjectId> = resolving_target_id()
                .into_iter()
                .chain(self.window.resolving().into_iter().flat_map(|entry| {
                    entry
                        .targets()
                        .targets()
                        .iter()
                        .filter_map(|t| match t.choice().target {
                            TargetRef::Object(tid) => Some(tid),
                            _ => None,
                        })
                }))
                .collect();
            if target_ids.is_empty() {
                target_ids.extend(self.object_tags.objects_with_label_prefix("v2:delayed:"));
            }
            let blocked_by_target = target_ids.iter().any(|&tid| {
                self.characteristics.was_blocked_by_this_turn(id, tid)
                    || self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(tid)
                            .is_some_and(|b| b.attackers().contains(&id))
                    })
            });
            if !blocked_by_target {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::BLOCKED_OR_BLOCKED_BY_TARGET_THIS_TURN)
        {
            let mut target_ids: Vec<ObjectId> = resolving_target_id()
                .into_iter()
                .chain(self.window.resolving().into_iter().flat_map(|entry| {
                    entry
                        .targets()
                        .targets()
                        .iter()
                        .filter_map(|t| match t.choice().target {
                            TargetRef::Object(tid) => Some(tid),
                            _ => None,
                        })
                }))
                .collect();
            if target_ids.is_empty() {
                target_ids.extend(self.object_tags.objects_with_label_prefix("v2:delayed:"));
            }
            let interacted = target_ids.iter().any(|&tid| {
                self.characteristics.was_blocked_by_this_turn(id, tid)
                    || self.characteristics.was_blocked_by_this_turn(tid, id)
                    || self.combat.as_ref().is_some_and(|combat| {
                        combat
                            .blocker(tid)
                            .is_some_and(|b| b.attackers().contains(&id))
                            || combat
                                .blocker(id)
                                .is_some_and(|b| b.attackers().contains(&tid))
                    })
            });
            if !interacted {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::TARGETS_CONTROLLED_PERMANENT)
        {
            let targets_controlled = self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .find(|entry| self.window.spell_object(entry) == Some(id))
                .is_some_and(|entry| {
                    entry.targets().targets().iter().any(|t| {
                        matches!(
                            t.choice().target,
                            TargetRef::Object(obj_id)
                                if evaluated.get(obj_id).is_some_and(|view| {
                                    view.zone == ObjectZone::Battlefield
                                        && view.controller == Some(controller)
                                })
                        )
                    })
                });
            if !targets_controlled {
                return false;
            }
        }
        if let Some(req) = clause.target_requirement {
            let matches_req = self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .find(|entry| self.window.spell_object(entry) == Some(id))
                .is_some_and(|entry| {
                    self.stack_entry_matches_target_requirement(entry, req, controller, evaluated)
                });
            if !matches_req {
                return false;
            }
        }
        if let Some(tb) = clause.targeted_by
            && !self.object_matches_targeted_by_filter(id, tb, ability_source, evaluated)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::TARGETS_SOURCE) {
            let targets_source = ability_source.is_some_and(|src| {
                self.window
                    .entries()
                    .iter()
                    .chain(self.window.resolving())
                    .find(|entry| self.window.spell_object(entry) == Some(id))
                    .is_some_and(|entry| {
                        entry
                            .targets()
                            .targets()
                            .iter()
                            .any(|t| t.choice().target == TargetRef::Object(src))
                    })
            });
            if !targets_source {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CONTROLLED_BY_ACTIVE_PLAYER)
            && p.controller != Some(self.window.active_player())
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::NOT_PUT_INTO_GY_THIS_COMBAT)
            && self.characteristics.was_put_into_gy_this_combat(id)
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACKING_OWNER_OR_OWNED_PERMANENT)
        {
            let owner_seat = p.owner;
            let attacking_owner = self.combat.as_ref().is_some_and(|c| {
                c.attacker(id).is_some_and(|a| {
                    a.defender() == owner_seat
                        || a.defending_planeswalker().is_some_and(|def_id| {
                            evaluated
                                .get(def_id)
                                .is_some_and(|view| view.controller == Some(owner_seat))
                        })
                })
            });
            if !attacking_owner {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::ATTACKING_LOOP_PLAYER)
        {
            let loop_player = self.resolution_cursor().and_then(|c| {
                c.env
                    .players(crate::toolbox::BindingId::LOOP_PLAYER)
                    .first()
                    .copied()
                    .or(c.results.loop_player)
            });
            let attacking_loop = loop_player.is_some_and(|seat| {
                self.combat.as_ref().is_some_and(|c| {
                    c.attacker(id).is_some_and(|a| {
                        a.defender() == seat
                            || a.defending_planeswalker().is_some_and(|def_id| {
                                evaluated
                                    .get(def_id)
                                    .is_some_and(|view| view.controller == Some(seat))
                            })
                    })
                })
            });
            if !attacking_loop {
                return false;
            }
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_BATTLEFIELD)
        {
            let has_same_name = evaluated.objects.values().any(|other| {
                other.object != id
                    && other.zone == ObjectZone::Battlefield
                    && self
                        .name_rules
                        .shares_name(&p.current_names, &other.current_names)
            });
            if !has_same_name {
                return false;
            }
        }
        if let Some(land_type) = clause.controller_controls_land_type {
            let controls_land = p.controller.is_some_and(|seat| {
                evaluated.objects.values().any(|other| {
                    other.zone == ObjectZone::Battlefield
                        && other.controller == Some(seat)
                        && other.has_type(CardType::Land)
                        && other.current_land_subtypes.contains(&land_type)
                })
            });
            if !controls_land {
                return false;
            }
        }
        let resolving_payload = self.window.resolving().and_then(|e| {
            let StackPayload::Instructions(p) = self.payloads.get(&e.id())? else {
                return None;
            };
            Some(p)
        });
        let eval_anchor = |anchor: crate::program::DynamicStatAnchor| -> Option<RulesInteger> {
            use crate::program::DynamicStatAnchor as A;
            match anchor {
                A::ChosenX => self.window.resolving().and_then(|e| e.chosen_x().cloned()),
                A::SourcePower => ability_source
                    .and_then(|src| {
                        evaluated
                            .get(src)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .or_else(|| {
                                resolving_payload
                                    .and_then(|p| p.source_lki.as_deref())
                                    .filter(|lki| lki.object == src)
                            })
                            .or_else(|| evaluated.get(src))
                    })
                    .and_then(|o| {
                        o.power_toughness
                            .as_ref()
                            .map(|pt| pt.derived.power.clone())
                    }),
                A::SourceToughness => ability_source
                    .and_then(|src| {
                        evaluated
                            .get(src)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .or_else(|| {
                                resolving_payload
                                    .and_then(|p| p.source_lki.as_deref())
                                    .filter(|lki| lki.object == src)
                            })
                            .or_else(|| evaluated.get(src))
                    })
                    .and_then(|o| {
                        o.power_toughness
                            .as_ref()
                            .map(|pt| pt.derived.toughness.clone())
                    }),
                A::SourceManaValue => ability_source.and_then(|src| self.permanent_mana_value(src)),
                A::SourceCounters(kind) => ability_source.map(|src| {
                    if let Some(payload) = resolving_payload
                        && !payload.departed_source_counters.is_empty()
                        && !self.window.cards().get(src).is_some_and(|c| {
                            matches!(c.zone(), ObjectZone::Battlefield | ObjectZone::Command)
                        })
                    {
                        payload
                            .departed_source_counters
                            .get(&kind)
                            .cloned()
                            .unwrap_or_else(|| 0.into())
                    } else {
                        self.characteristics.permanent_counter_count(src, kind)
                    }
                }),
                A::ControllerLife => self.life.get(controller).cloned(),
                A::ControllerHandSize => Some(RulesInteger::from_usize(
                    self.window
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Hand(controller))
                        .count(),
                )),
                A::ControllerGraveyardCount => Some(RulesInteger::from_usize(
                    self.window.cards().graveyard(controller).len(),
                )),
                A::ControllerControlledCount(ct) => Some(RulesInteger::from_usize(
                    evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && o.has_type(ct)
                        })
                        .count(),
                )),
                A::ControllerSubtypeCount(sub) => Some(RulesInteger::from_usize(
                    evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && o.current_creature_subtypes.contains(&sub)
                        })
                        .count(),
                )),
                A::TriggerSubjectPower => self
                    .window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| match &c.related {
                        crate::occurrence::TriggerRelated::ZoneChange { before, after }
                            if before.object.zone() == ObjectZone::Battlefield
                                && after.object.zone() != ObjectZone::Battlefield =>
                        {
                            before
                                .current_power_toughness
                                .as_ref()
                                .map(|pt| pt.power.clone())
                        }
                        _ => c
                            .subject_object_id()
                            .and_then(|tid| evaluated.get(tid))
                            .and_then(|o| {
                                o.power_toughness
                                    .as_ref()
                                    .map(|pt| pt.derived.power.clone())
                            }),
                    }),
                A::TriggerSubjectManaValue => self
                    .window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| c.subject_object_id())
                    .and_then(|tid| self.permanent_mana_value(tid)),
                A::TargetPower => self
                    .window
                    .resolving()
                    .and_then(|e| self.instruction_target(e).ok())
                    .and_then(|t| match t.choice().target {
                        TargetRef::Object(tid) => evaluated
                            .get(tid)
                            .and_then(|o| o.power_toughness.as_ref())
                            .map(|pt| pt.derived.power.clone())
                            .or_else(|| {
                                self.resolution_cursor()
                                    .and_then(|c| c.results.target_lki.get(&tid))
                                    .and_then(|lki| lki.power.clone())
                            }),
                        _ => None,
                    }),
                A::TargetToughness => self
                    .window
                    .resolving()
                    .and_then(|e| self.instruction_target(e).ok())
                    .and_then(|t| match t.choice().target {
                        TargetRef::Object(tid) => evaluated
                            .get(tid)
                            .and_then(|o| o.power_toughness.as_ref())
                            .map(|pt| pt.derived.toughness.clone())
                            .or_else(|| {
                                self.resolution_cursor()
                                    .and_then(|c| c.results.target_lki.get(&tid))
                                    .and_then(|lki| lki.toughness.clone())
                            }),
                        _ => None,
                    }),
                A::TargetManaValue => self
                    .window
                    .resolving()
                    .and_then(|e| self.instruction_target(e).ok())
                    .and_then(|t| match t.choice().target {
                        TargetRef::Object(tid) => self.permanent_mana_value(tid).or_else(|| {
                            self.resolution_cursor()
                                .and_then(|c| c.results.target_lki.get(&tid))
                                .map(|lki| lki.mana_value.clone())
                        }),
                        _ => None,
                    }),
                A::TriggerSubjectToughness => self
                    .window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| match &c.related {
                        crate::occurrence::TriggerRelated::ZoneChange { before, after }
                            if before.object.zone() == ObjectZone::Battlefield
                                && after.object.zone() != ObjectZone::Battlefield =>
                        {
                            before
                                .current_power_toughness
                                .as_ref()
                                .map(|pt| pt.toughness.clone())
                        }
                        _ => c
                            .subject_object_id()
                            .and_then(|tid| evaluated.get(tid))
                            .and_then(|o| {
                                o.power_toughness
                                    .as_ref()
                                    .map(|pt| pt.derived.toughness.clone())
                            }),
                    }),
                A::LastSacrificedPower => self
                    .resolution_cursor()
                    .and_then(|c| c.results.last_sacrificed_creature.as_ref())
                    .map(|pt| pt.power.clone()),
                A::LastSacrificedToughness => self
                    .resolution_cursor()
                    .and_then(|c| c.results.last_sacrificed_creature.as_ref())
                    .map(|pt| pt.toughness.clone()),
                A::LastSacrificedManaValue => self
                    .resolution_cursor()
                    .and_then(|c| c.results.last_sacrificed_mv.clone()),
                A::LastMovedCount => self
                    .resolution_cursor()
                    .map(|c| RulesInteger::from_usize(c.results.last_moved_objects.len())),
                A::ObjectControllerGraveyardCount => {
                    let seat = p.controller.unwrap_or(p.owner);
                    Some(RulesInteger::from_usize(
                        self.window.cards().graveyard(seat).len(),
                    ))
                }
                A::TriggeringDamage => self
                    .window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| {
                        let mut total = RulesInteger::from(0);
                        let mut found = false;
                        for member in t.causes.members() {
                            match &member.related {
                                crate::occurrence::TriggerRelated::CombatDamageToPlayer {
                                    amount,
                                    ..
                                }
                                | crate::occurrence::TriggerRelated::DamageToOpponent {
                                    amount,
                                    ..
                                }
                                | crate::occurrence::TriggerRelated::CombatDamageToPlaneswalker {
                                    amount,
                                    ..
                                }
                                | crate::occurrence::TriggerRelated::SubtypeCombatDamage {
                                    amount,
                                    ..
                                }
                                | crate::occurrence::TriggerRelated::DamageDealtToPermanent {
                                    amount,
                                    ..
                                }
                                | crate::occurrence::TriggerRelated::DamageReceived {
                                    amount,
                                    ..
                                } => {
                                    total = total.plus(amount);
                                    found = true;
                                }
                                _ => {}
                            }
                        }
                        found.then_some(total)
                    }),
                A::LastActionCount => self
                    .resolution_cursor()
                    .and_then(|c| c.results.last_action_count.clone()),
                A::ControllerGreatestCreaturePower => Some(
                    evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && o.has_type(CardType::Creature)
                        })
                        .filter_map(|o| {
                            o.power_toughness
                                .as_ref()
                                .map(|pt| pt.derived.power.clone())
                        })
                        .max()
                        .unwrap_or_else(|| 0.into()),
                ),
                A::ControllerGraveyardTypeCount(ct) => Some(RulesInteger::from_usize(
                    self.window
                        .cards()
                        .graveyard(controller)
                        .iter()
                        .filter(|&&gid| evaluated.get(gid).is_some_and(|o| o.has_type(ct)))
                        .count(),
                )),
                A::LastSacrificedManaValuePlusOne => self
                    .resolution_cursor()
                    .and_then(|c| c.results.last_sacrificed_mv.as_ref())
                    .map(|mv| mv.plus(&1.into())),
                A::ControllerGreatestAttackingPower => Some(
                    evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && o.has_type(CardType::Creature)
                                && self
                                    .combat
                                    .as_ref()
                                    .is_some_and(|c| c.attacker(o.object).is_some())
                        })
                        .filter_map(|o| {
                            o.power_toughness
                                .as_ref()
                                .map(|pt| pt.derived.power.clone())
                        })
                        .max()
                        .unwrap_or_else(|| 0.into()),
                ),
                A::AttachedEquipmentGreatestManaValue => ability_source.map(|src| {
                    evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.attached_to == Some(TargetRef::Object(src))
                                && o.current_artifact_subtypes
                                    .contains(&crate::program::ArtifactSubtype::Equipment)
                        })
                        .filter_map(|o| self.permanent_mana_value(o.object))
                        .max()
                        .unwrap_or_else(|| 0.into())
                }),
                A::ControllerTotalCounters => {
                    let mut total = RulesInteger::from(0);
                    for o in evaluated.objects.values() {
                        if o.zone == ObjectZone::Battlefield && o.controller == Some(controller) {
                            total = total
                                .plus(&self.characteristics.total_permanent_counters(o.object));
                        }
                    }
                    Some(total)
                }
                A::ControllerLandSubtypeCount(lt) => Some(RulesInteger::from_usize(
                    evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && o.current_land_subtypes.contains(&lt)
                        })
                        .count(),
                )),
                A::ColorsSpentToCast => {
                    let summary = self
                        .window
                        .resolving()
                        .and_then(|entry| match entry.kind() {
                            StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                                Some(entry.cast_summary())
                            }
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => {
                                self.characteristics.cast_summaries.get(&source.id())
                            }
                            _ => None,
                        });
                    Some(summary.map_or_else(
                        || 0.into(),
                        |s| RulesInteger::from_usize(s.colors_spent.len()),
                    ))
                }
                A::ControllerLifeGainedThisTurn => Some(
                    self.characteristics
                        .life_gained_this_turn
                        .get(&controller)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                ),
                A::ControllerLifeLostThisTurn => Some(
                    self.characteristics
                        .life_lost_this_turn
                        .get(&controller)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                ),
                A::ControllerPlayerCounters(kind) => Some(match kind {
                    CounterKind::Experience => self
                        .characteristics
                        .experience
                        .get(&controller)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                    _ => self
                        .characteristics
                        .player_counters
                        .get(&kind)
                        .and_then(|m| m.get(&controller))
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                }),
                A::TriggerSubjectTotalCounters => self
                    .window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| match &c.related {
                        crate::occurrence::TriggerRelated::ZoneChange { before, .. } => {
                            before.battlefield_total_counters.clone()
                        }
                        _ => c
                            .subject_object_id()
                            .map(|tid| self.characteristics.total_permanent_counters(tid)),
                    }),
                A::RevealedCostCardManaValue => self
                    .window
                    .resolving()
                    .and_then(|entry| self.payloads.get(&entry.id()))
                    .and_then(|payload| match payload {
                        StackPayload::Instructions(p) => {
                            p.revealed_cost_card.as_ref().map(|c| c.mana_value.clone())
                        }
                        _ => None,
                    }),
                A::LastMovedManaValue => self.resolution_cursor().and_then(|c| {
                    c.results
                        .last_action_lki
                        .last()
                        .map(|lki| lki.defined.mana_value.clone())
                        .or_else(|| {
                            c.results.last_moved_objects.last().and_then(|oid| {
                                self.copiable_program(*oid).map(Program::mana_value)
                            })
                        })
                }),
                A::ControllerGreatestOtherManaValuePlusOne => {
                    let max_mv = evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && Some(o.object) != ability_source
                        })
                        .filter_map(|o| self.permanent_mana_value(o.object))
                        .max()
                        .unwrap_or_else(|| 0.into());
                    Some(max_mv.plus(&1.into()))
                }
                A::ObjectControllerControlledCount(ct) => {
                    let seat = p.controller.unwrap_or(p.owner);
                    Some(RulesInteger::from_usize(
                        evaluated
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(seat)
                                    && o.has_type(ct)
                            })
                            .count(),
                    ))
                }
                A::ChosenXPlusOne => self
                    .window
                    .resolving()
                    .and_then(|e| e.chosen_x().cloned())
                    .map(|x| x.plus(&1.into())),
            }
        };
        if let PowerFilter::CompareAnchor { op, anchor } = clause.power
            && !p
                .power_toughness
                .as_ref()
                .zip(eval_anchor(anchor))
                .is_some_and(|(stats, bound)| op.evaluate(&stats.derived.power, &bound))
        {
            return false;
        }
        if let crate::program::ToughnessFilter::CompareAnchor { op, anchor } = clause.toughness
            && !p
                .power_toughness
                .as_ref()
                .zip(eval_anchor(anchor))
                .is_some_and(|(stats, bound)| op.evaluate(&stats.derived.toughness, &bound))
        {
            return false;
        }
        if let crate::program::ManaValueFilter::ExactGenericOnly { min, max } = clause.mana_value
            && !self
                .copiable_program(id)
                .is_some_and(|prog| prog.has_exact_generic_mana_cost_in(min, max))
        {
            return false;
        }
        if let crate::program::ManaValueFilter::CompareAnchor { op, anchor } = clause.mana_value {
            let mv = if p.zone == ObjectZone::Battlefield {
                self.permanent_mana_value(id)
            } else {
                self.copiable_program(id).map(Program::mana_value)
            };
            if !mv
                .zip(eval_anchor(anchor))
                .is_some_and(|(value, bound)| op.evaluate(&value, &bound))
            {
                return false;
            }
        }
        if matches!(clause.power, PowerFilter::AtMostControlledCreatureCount)
            && !p.power_toughness.as_ref().is_some_and(|stats| {
                let count = evaluated
                    .objects
                    .values()
                    .filter(|creature| {
                        creature.zone == ObjectZone::Battlefield
                            && creature.is_creature()
                            && creature.controller == Some(controller)
                    })
                    .count();
                stats.derived.power <= RulesInteger::from_usize(count)
            })
        {
            return false;
        }
        if let Some(bound) = clause.dynamic_stat_bound {
            use crate::characteristics::world_eval::{
                eval_object_stat, program_color_mana_symbols,
            };
            use crate::program::DynamicBoundValue;
            let obj_mv = |oid: ObjectId, proj: &crate::characteristics::ObjectCharacteristics| {
                if proj.zone == ObjectZone::Battlefield {
                    self.permanent_mana_value(oid)
                } else {
                    self.copiable_program(oid).map(Program::mana_value)
                }
            };
            let cand_val = match bound.stat {
                crate::program::FilterStatKind::IsModal => {
                    let is_modal = self
                        .copiable_program(p.object)
                        .is_some_and(Program::is_modal_spell);
                    Some(RulesInteger::from(i64::from(is_modal)))
                }
                crate::program::FilterStatKind::ObjectControllerGraveyardSize => {
                    let seat = p.controller.unwrap_or(p.owner);
                    Some(RulesInteger::from_usize(
                        self.window.cards().graveyard(seat).len(),
                    ))
                }
                crate::program::FilterStatKind::ObjectControllerLandCount => {
                    let seat = p.controller.unwrap_or(p.owner);
                    let count = evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(seat)
                                && o.has_type(CardType::Land)
                        })
                        .count();
                    Some(RulesInteger::from_usize(count))
                }
                crate::program::FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(
                    ct,
                ) => {
                    let seat = p.controller.unwrap_or(p.owner);
                    let sources: BTreeSet<ObjectId> = self
                        .characteristics
                        .turn_damage_records
                        .iter()
                        .filter(|rec| {
                            rec.combat
                                && rec.amount > 0
                                && rec.target_player == Some(seat)
                                && rec.source_subtypes.contains(&ct)
                        })
                        .map(|rec| rec.source)
                        .collect();
                    Some(RulesInteger::from_usize(sources.len()))
                }
                crate::program::FilterStatKind::Loyalty => {
                    if p.zone == ObjectZone::Battlefield {
                        let has_printed_loyalty = self
                            .copiable_program(p.object)
                            .is_some_and(|prog| prog.printed_loyalty.is_some());
                        if p.has_type(CardType::Planeswalker) || has_printed_loyalty {
                            Some(self.characteristics.permanent_counter_count(
                                p.object,
                                crate::effects::CounterKind::Loyalty,
                            ))
                        } else {
                            None
                        }
                    } else {
                        self.copiable_program(p.object)
                            .and_then(|prog| prog.printed_loyalty.clone())
                    }
                }
                stat => eval_object_stat(p, stat, || obj_mv(id, p)),
            };
            let rhs_val: Option<RulesInteger> = match bound.value {
                DynamicBoundValue::Const(n) => Some(RulesInteger::from(i64::from(n))),
                DynamicBoundValue::Devotion(colors) => {
                    let mut total: usize = 0;
                    for (oid, o) in &evaluated.objects {
                        if o.zone != ObjectZone::Battlefield || o.controller != Some(controller) {
                            continue;
                        }
                        if let Some(prog) = self.copiable_program(*oid) {
                            total = total.saturating_add(program_color_mana_symbols(prog, colors));
                        }
                    }
                    if !colors.is_empty() {
                        total = total.saturating_add(crate::characteristics::devotion_bonus_for(
                            controller,
                            &evaluated.objects,
                        ));
                    }
                    Some(RulesInteger::from_usize(total))
                }
                DynamicBoundValue::ControllerDomain => {
                    let mut basic_types = BTreeSet::new();
                    for o in evaluated.objects.values() {
                        if o.zone == ObjectZone::Battlefield
                            && o.controller == Some(controller)
                            && o.has_type(CardType::Land)
                        {
                            for sub in &o.current_land_subtypes {
                                if let Some(basic) = sub.basic() {
                                    basic_types.insert(basic);
                                }
                            }
                        }
                    }
                    Some(RulesInteger::from_usize(basic_types.len()))
                }
                DynamicBoundValue::ObjectControllerHandSize => {
                    let owner_or_ctrl = p.controller.unwrap_or(p.owner);
                    Some(RulesInteger::from_usize(
                        self.window
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(owner_or_ctrl))
                            .count(),
                    ))
                }
                DynamicBoundValue::CandidateCounters(kind) => {
                    Some(self.characteristics.permanent_counter_count(id, kind))
                }
                DynamicBoundValue::OpponentsLifeLostThisTurn => {
                    let mut total: RulesInteger = 0.into();
                    for (seat, amount) in &self.characteristics.life_lost_this_turn {
                        if *seat != controller {
                            total = total.plus(amount);
                        }
                    }
                    Some(total)
                }
                DynamicBoundValue::AttachedHostStat(stat) => ability_source
                    .and_then(|src| {
                        evaluated
                            .get(src)
                            .and_then(|s| s.attached_to)
                            .or_else(|| self.attachment_host_for_ability(src))
                    })
                    .and_then(|host| match host {
                        TargetRef::Object(host_id) => evaluated.get(host_id).map(|h| (host_id, h)),
                        _ => None,
                    })
                    .and_then(|(hid, host)| eval_object_stat(host, stat, || obj_mv(hid, host))),
                DynamicBoundValue::ControllerSubtypeUnionCount(first, second) => {
                    let count = evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(controller)
                                && (o.current_creature_subtypes.contains(&first)
                                    || second
                                        .is_some_and(|s| o.current_creature_subtypes.contains(&s)))
                        })
                        .count();
                    Some(RulesInteger::from_usize(count))
                }
                DynamicBoundValue::LastMovedStatOffset { stat, offset } => {
                    let base = self
                        .resolution_cursor()
                        .and_then(|c| c.results.last_action_lki.last())
                        .or_else(|| {
                            self.window
                                .resolving()
                                .and_then(|e| self.payloads.get(&e.id()))
                                .and_then(|p| match p {
                                    StackPayload::Instructions(payload) => {
                                        payload.sacrificed_lki.as_deref()
                                    }
                                    _ => None,
                                })
                        })
                        .and_then(|lki| {
                            eval_object_stat(lki, stat, || Some(lki.defined.mana_value.clone()))
                        });
                    base.map(|v| v.plus(&RulesInteger::from(i64::from(offset))))
                }
                DynamicBoundValue::TriggerSubjectStat(stat) => self
                    .window
                    .resolving()
                    .and_then(|e| self.execution_bindings(e.id()))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|c| {
                        if let crate::occurrence::TriggerRelated::ZoneChange { before, after } =
                            &c.related
                            && before.object.zone() == ObjectZone::Battlefield
                            && after.object.zone() != ObjectZone::Battlefield
                        {
                            match stat {
                                crate::program::FilterStatKind::Power => {
                                    return before
                                        .current_power_toughness
                                        .as_ref()
                                        .map(|pt| pt.power.clone());
                                }
                                crate::program::FilterStatKind::Toughness => {
                                    return before
                                        .current_power_toughness
                                        .as_ref()
                                        .map(|pt| pt.toughness.clone());
                                }
                                crate::program::FilterStatKind::TotalPowerAndToughness => {
                                    return before
                                        .current_power_toughness
                                        .as_ref()
                                        .map(|pt| pt.power.plus(&pt.toughness));
                                }
                                crate::program::FilterStatKind::ColorCount => {
                                    return Some(RulesInteger::from_usize(before.colors.len()));
                                }
                                _ => {}
                            }
                        }
                        c.subject_object_id().and_then(|tid| {
                            evaluated
                                .get(tid)
                                .and_then(|to| eval_object_stat(to, stat, || obj_mv(tid, to)))
                        })
                    }),
                DynamicBoundValue::CandidateColorManaSymbols(colors) => self
                    .copiable_program(id)
                    .map(|prog| RulesInteger::from_usize(program_color_mana_symbols(prog, colors))),
                DynamicBoundValue::CoinFlipsWon => Some(
                    self.resolution_cursor()
                        .and_then(|c| c.results.last_coin_flips_won.clone())
                        .unwrap_or_else(|| 0.into()),
                ),
                DynamicBoundValue::CoinFlipsLost => Some(
                    self.resolution_cursor()
                        .and_then(|c| c.results.last_coin_flips_lost.clone())
                        .unwrap_or_else(|| 0.into()),
                ),
                DynamicBoundValue::SourceDraftNotedMaxNumber => {
                    let max_val = ability_source
                        .and_then(|src| evaluated.get(src))
                        .map(|src_obj| {
                            src_obj
                                .current_names
                                .iter()
                                .map(|n| {
                                    self.characteristics
                                        .draft_notes
                                        .highest_noted_number(controller, n.as_str())
                                })
                                .max()
                                .unwrap_or(0)
                        })
                        .unwrap_or(0);
                    Some(i64::from(max_val).into())
                }
                DynamicBoundValue::EntryChosenNumber(slot) => match slot {
                    Some(s) => self.resolution_cursor().and_then(|c| c.env.int(s).cloned()),
                    None => ability_source
                        .and_then(|src| self.characteristics.entry_chosen_number(src))
                        .map(|n| RulesInteger::from(i64::from(n))),
                },
                DynamicBoundValue::ObjectControllerGraveyardTypeCount(card_type) => {
                    let seat = p.controller.unwrap_or(p.owner);
                    let count = self
                        .window
                        .cards()
                        .graveyard(seat)
                        .iter()
                        .filter(|&&oid| {
                            evaluated.get(oid).map_or_else(
                                || {
                                    self.copiable_program(oid)
                                        .is_some_and(|prog| prog.has_type(card_type))
                                },
                                |view| view.has_type(card_type),
                            )
                        })
                        .count();
                    Some(RulesInteger::from_usize(count))
                }
            };
            if !cand_val
                .zip(rhs_val)
                .is_some_and(|(lhs, rhs)| bound.op.evaluate(&lhs, &rhs))
            {
                return false;
            }
        }
        if let Some(da) = clause.draft_or_agenda() {
            use crate::program::DraftOrAgendaFilter;
            let matched = match da {
                DraftOrAgendaFilter::NotedCardName(key) => {
                    let card_name = key.as_str();
                    evaluated.get(id).is_some_and(|obj| {
                        obj.current_names.iter().any(|n| {
                            self.characteristics.draft_notes.has_noted_card_name(
                                controller,
                                card_name,
                                n.as_str(),
                            )
                        })
                    })
                }
                DraftOrAgendaFilter::NotedCreatureType(key) => {
                    let card_name = key.as_str();
                    evaluated.get(id).is_some_and(|obj| {
                        self.characteristics.draft_notes.has_noted_creature_type(
                            controller,
                            card_name,
                            &obj.current_creature_subtypes,
                        )
                    })
                }
                DraftOrAgendaFilter::DraftColors(key) => {
                    let mask = self
                        .characteristics
                        .draft_notes
                        .noted_colors(controller, key.as_str());
                    evaluated
                        .get(id)
                        .is_some_and(|obj| obj.current_colors.iter().any(|c| mask.contains(*c)))
                }
                DraftOrAgendaFilter::ExiledWithCardsNamed(key) => self
                    .characteristics
                    .draft_notes
                    .is_exiled_with_named(controller, key.as_str(), id),
                DraftOrAgendaFilter::SourceDoubleAgendaAnyName => {
                    ability_source.is_some_and(|src| {
                        let first = self.characteristics.named_cards.get(&src);
                        let second = self.characteristics.second_named_cards.get(&src);
                        evaluated.get(id).is_some_and(|obj| {
                            first.is_some_and(|n| {
                                obj.current_names
                                    .iter()
                                    .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                            }) || second.is_some_and(|n| {
                                obj.current_names
                                    .iter()
                                    .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                            })
                        })
                    })
                }
                DraftOrAgendaFilter::SourceDoubleAgendaOtherName => {
                    ability_source.is_some_and(|src| {
                        let Some(first) = self.characteristics.named_cards.get(&src) else {
                            return false;
                        };
                        let Some(second) = self.characteristics.second_named_cards.get(&src) else {
                            return false;
                        };
                        let trig_obj = self
                            .window
                            .resolving()
                            .and_then(|e| self.execution_bindings(e.id()))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|c| c.subject_object_id())
                            .and_then(|tid| evaluated.get(tid));
                        let trig_is_first = trig_obj.is_some_and(|to| {
                            to.current_names
                                .iter()
                                .any(|cn| cn.as_str().eq_ignore_ascii_case(first))
                        });
                        let trig_is_second = trig_obj.is_some_and(|to| {
                            to.current_names
                                .iter()
                                .any(|cn| cn.as_str().eq_ignore_ascii_case(second))
                        });
                        evaluated.get(id).is_some_and(|obj| {
                            let matches_first = obj
                                .current_names
                                .iter()
                                .any(|cn| cn.as_str().eq_ignore_ascii_case(first));
                            let matches_second = obj
                                .current_names
                                .iter()
                                .any(|cn| cn.as_str().eq_ignore_ascii_case(second));
                            if trig_is_first && !trig_is_second {
                                matches_second
                            } else if trig_is_second && !trig_is_first {
                                matches_first
                            } else {
                                matches_first || matches_second
                            }
                        })
                    })
                }
                DraftOrAgendaFilter::TouchedBySourceFlip => ability_source.is_some_and(|src| {
                    self.characteristics
                        .last_physical_flip_touched
                        .get(&src)
                        .is_some_and(|touched| touched.contains(&id))
                }),
                DraftOrAgendaFilter::MatchesDeckChoiceSlot(slot) => ability_source
                    .and_then(|src| {
                        self.characteristics
                            .ext
                            .deck_choice_slot_filters
                            .get(&(src, slot))
                            .copied()
                    })
                    .is_some_and(|chosen_filter| {
                        self.matches_object_filter_with_source(
                            chosen_filter,
                            p,
                            controller,
                            source,
                            excluded_subtypes,
                            evaluated,
                        )
                    }),
                DraftOrAgendaFilter::InChosenSector(slot) => {
                    let chosen_sector = slot.and_then(|s| {
                        self.resolution_cursor().and_then(|c| {
                            c.env
                                .int(s)
                                .and_then(RulesInteger::to_usize)
                                .and_then(|n| i64::try_from(n).ok())
                                .or_else(|| c.env.option_index(s).map(i64::from))
                        })
                    });
                    self.characteristics.matches_extended_draft_filter(
                        DraftOrAgendaFilter::InChosenSector(slot),
                        p,
                        ability_source,
                        chosen_sector,
                        Some(&self.object_tags),
                    )
                }
                other => self.characteristics.matches_extended_draft_filter(
                    other,
                    p,
                    ability_source,
                    None,
                    Some(&self.object_tags),
                ),
            };
            if !matched {
                return false;
            }
        }
        if let Some(rel_pred) = clause.relation_predicate {
            use crate::characteristics::world_eval::eval_relation_predicate;
            use crate::program::RelationReference;
            let mut refs: Vec<&crate::characteristics::ObjectCharacteristics> = Vec::new();
            match rel_pred.reference {
                RelationReference::Source => {
                    if let Some(o) = ability_source.and_then(|src| evaluated.get(src)) {
                        refs.push(o);
                    }
                }
                RelationReference::TriggerSubject => {
                    if let Some(o) = self
                        .window
                        .resolving()
                        .and_then(|e| self.execution_bindings(e.id()))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|c| c.subject_object_id())
                        .and_then(|tid| evaluated.get(tid))
                    {
                        refs.push(o);
                    }
                }
                RelationReference::Target => {
                    if let Some(assessment) = self.window.target_assessment() {
                        for row in assessment.results() {
                            if row.legality == crate::targets::TargetLegality::Legal
                                && let TargetRef::Object(tid) = row.choice.target
                                && let Some(o) = evaluated.get(tid)
                            {
                                refs.push(o);
                            }
                        }
                    }
                    if refs.is_empty()
                        && let Some(o) = self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Object(tid) => evaluated.get(tid),
                                _ => None,
                            })
                    {
                        refs.push(o);
                    }
                }
                RelationReference::AttachedHost => {
                    if let Some(o) = ability_source
                        .and_then(|src| {
                            evaluated
                                .get(src)
                                .and_then(|s| s.attached_to)
                                .or_else(|| self.attachment_host_for_ability(src))
                        })
                        .and_then(|host| match host {
                            TargetRef::Object(host_id) => evaluated.get(host_id),
                            _ => None,
                        })
                    {
                        refs.push(o);
                    }
                }
                RelationReference::LastMoved => {
                    if let Some(cursor) = self.resolution_cursor() {
                        if !cursor.results.last_action_lki.is_empty() {
                            for lki in &cursor.results.last_action_lki {
                                refs.push(lki);
                            }
                        } else {
                            for &mid in &cursor.results.last_moved_objects {
                                if let Some(o) = evaluated.get(mid) {
                                    refs.push(o);
                                }
                            }
                        }
                    }
                }
                RelationReference::Bound(bid) => {
                    if let Some(cursor) = self.resolution_cursor() {
                        for &bid_obj in cursor.env.objects(bid) {
                            if let Some(o) = evaluated.get(bid_obj) {
                                refs.push(o);
                            }
                        }
                    }
                }
                RelationReference::BattlefieldMatching {
                    card_type,
                    controller: ref_ctrl,
                    exclude_self,
                } => {
                    for (oid, o) in &evaluated.objects {
                        if o.zone != ObjectZone::Battlefield || (exclude_self && *oid == id) {
                            continue;
                        }
                        if let Some(ct) = card_type
                            && !o.current_types.contains(&ct)
                        {
                            continue;
                        }
                        let ctrl_ok = match ref_ctrl {
                            crate::program::ControllerFilter::Any => true,
                            crate::program::ControllerFilter::You => {
                                o.controller == Some(controller)
                            }
                            crate::program::ControllerFilter::Opponent => {
                                o.controller.is_some_and(|c| c != controller)
                            }
                            crate::program::ControllerFilter::Player(seat) => {
                                o.controller == Some(seat)
                            }
                            _ => false,
                        };
                        if ctrl_ok {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::GraveyardMatching {
                    card_type,
                    owner: ref_owner,
                } => {
                    for o in evaluated.objects.values() {
                        let ObjectZone::Graveyard(gy_owner) = o.zone else {
                            continue;
                        };
                        if let Some(ct) = card_type
                            && !o.current_types.contains(&ct)
                        {
                            continue;
                        }
                        let owner_ok = match ref_owner {
                            crate::program::ControllerFilter::Any => true,
                            crate::program::ControllerFilter::You => gy_owner == controller,
                            crate::program::ControllerFilter::Opponent => gy_owner != controller,
                            crate::program::ControllerFilter::Player(seat) => gy_owner == seat,
                            _ => false,
                        };
                        if owner_ok {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::AnotherBattlefieldPermanent => {
                    for (oid, o) in &evaluated.objects {
                        if *oid != id && o.zone == ObjectZone::Battlefield {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::AnotherSameControllerPermanent => {
                    for (oid, o) in &evaluated.objects {
                        if *oid != id
                            && o.zone == ObjectZone::Battlefield
                            && p.controller.is_some()
                            && o.controller == p.controller
                        {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::ControllerTopLibraryCard => {
                    if let Some(top_id) = self.window.cards().library(controller).first().copied()
                        && let Some(o) = evaluated.get(top_id)
                    {
                        refs.push(o);
                    }
                }
                RelationReference::AnyTopLibraryCard => {
                    for top_id in self.window.cards().top_library_cards() {
                        if let Some(o) = evaluated.get(top_id) {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::AnotherInLastMoved => {
                    if let Some(cursor) = self.resolution_cursor() {
                        for &mid in &cursor.results.last_moved_objects {
                            if mid != id
                                && let Some(o) = evaluated.get(mid)
                            {
                                refs.push(o);
                            }
                        }
                    }
                }
                RelationReference::AnotherInBound(bid) => {
                    if let Some(cursor) = self.resolution_cursor() {
                        for &bid_obj in cursor.env.objects(bid) {
                            if bid_obj != id
                                && let Some(o) = evaluated.get(bid_obj)
                            {
                                refs.push(o);
                            }
                        }
                    }
                }
                RelationReference::ExiledWithSource => {
                    if let Some(src) = ability_source {
                        for list in [
                            self.characteristics.imprinted_cards.get(&src),
                            self.characteristics.ability_donors_in_exile.get(&src),
                            self.characteristics.linked_exiles.get(&src),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            for &eid in list {
                                if let Some(o) = evaluated.get(eid)
                                    && o.zone == ObjectZone::Exile
                                {
                                    refs.push(o);
                                }
                            }
                        }
                    }
                }
                RelationReference::ConvokedSource => {
                    for o in evaluated.objects.values() {
                        let convoked = self.object_tags.has(
                            o.object,
                            &crate::toolbox::TagKey::Label("convoked_self".to_owned()),
                            None,
                        ) || ability_source.is_some_and(|src| {
                            self.object_tags.has(
                                o.object,
                                &crate::toolbox::TagKey::LinkedSource(src),
                                Some(&crate::toolbox::TagValue::Text("convoke".to_owned())),
                            )
                        });
                        if convoked {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::SpellCastThisTurn => {
                    use crate::program::SharedObjectProperty;
                    let records: Vec<_> = self
                        .characteristics
                        .cast_spells_this_turn
                        .values()
                        .flatten()
                        .collect();
                    let matches_rec = |rec: &&crate::characteristics::CastSpellTurnRecord| {
                        match rel_pred.property {
                            SharedObjectProperty::Name => rec.name.is_some_and(|key| {
                                p.current_names.iter().any(|n| {
                                    crate::program::ExactNameKey::from_name(n.as_str()) == Some(key)
                                })
                            }),
                            SharedObjectProperty::CardType => {
                                p.current_types.iter().any(|ct| rec.types.contains(*ct))
                            }
                            SharedObjectProperty::Color => {
                                p.current_colors.iter().any(|c| rec.colors.contains(*c))
                            }
                            SharedObjectProperty::CreatureType => p
                                .defined
                                .creature_subtypes
                                .iter()
                                .any(|sub| rec.subtypes.contains(sub)),
                            _ => false,
                        }
                    };
                    let ok = if rel_pred.match_all {
                        !records.is_empty() && records.iter().all(matches_rec)
                    } else {
                        records.iter().any(matches_rec)
                    };
                    if if rel_pred.negated { ok } else { !ok } {
                        return false;
                    }
                }
                RelationReference::SplicedOntoTargetSpell => {
                    use crate::program::SharedObjectProperty;
                    let spliced: Vec<(ObjectId, spellwake_contracts::names::ObjectNames)> = self
                        .resolution_cursor()
                        .filter(|c| !c.results.countered_spell_spliced_cards.is_empty())
                        .map(|c| c.results.countered_spell_spliced_cards.clone())
                        .or_else(|| {
                            let cursor = self.resolution_cursor()?;
                            let entry = self
                                .window
                                .entries()
                                .iter()
                                .find(|e| e.id() == cursor.entry)?;
                            for bound in entry.targets().targets() {
                                if let TargetRef::Stack(sid) = bound.choice().target
                                    && let Some(StackPayload::Instructions(payload)) =
                                        self.payloads.get(&sid)
                                {
                                    return Some(payload.spliced_cards.clone());
                                }
                            }
                            None
                        })
                        .unwrap_or_default();
                    if rel_pred.property == SharedObjectProperty::Name {
                        let matches_rec =
                            |(_id, names): &(ObjectId, spellwake_contracts::names::ObjectNames)| {
                                self.name_rules.shares_name(&p.current_names, names)
                            };
                        let ok = if rel_pred.match_all {
                            !spliced.is_empty() && spliced.iter().all(matches_rec)
                        } else {
                            spliced.iter().any(matches_rec)
                        };
                        if if rel_pred.negated { ok } else { !ok } {
                            return false;
                        }
                    } else {
                        for (id, _) in &spliced {
                            if let Some(o) = evaluated.get(*id) {
                                refs.push(o);
                            }
                        }
                    }
                }
            }
            if rel_pred.reference != RelationReference::SpellCastThisTurn
                && !(rel_pred.reference == RelationReference::SplicedOntoTargetSpell
                    && rel_pred.property == crate::program::SharedObjectProperty::Name)
                && !eval_relation_predicate(
                    p,
                    &refs,
                    rel_pred,
                    &self.name_rules,
                    controller,
                    self.combat.as_ref(),
                    Some(&self.characteristics),
                )
            {
                return false;
            }
        }
        // Exact-name matching already ran above with NameRules (interchangeable names).
        let mut static_clause = clause;
        if let crate::program::ObjectColorFilter::ControllerChosenColor {
            only_that_color,
            exclude_colorless,
            negated,
        } = static_clause.color
        {
            let matches_color = if exclude_colorless && p.current_colors.is_empty() {
                false
            } else {
                let chosen_bits = p.controller.and_then(|seat| {
                    let bits = self
                        .state_tracks
                        .int_or_zero(&crate::toolbox::StateTrackKey::Player(
                            seat,
                            "last_chosen_color_mask".to_owned(),
                        ))
                        .to_usize()
                        .and_then(|v| u8::try_from(v).ok())?;
                    (bits != 0).then_some(bits)
                });
                let is_match = chosen_bits.is_some_and(|bits| {
                    let has_color = |c: crate::characteristics::Color| {
                        (bits & crate::program::ColorMask::from_color(c).bits()) != 0
                    };
                    if only_that_color {
                        p.current_colors.len() == 1
                            && p.current_colors.iter().copied().all(has_color)
                    } else {
                        p.current_colors.iter().copied().any(has_color)
                    }
                });
                if negated { !is_match } else { is_match }
            };
            if !matches_color {
                return false;
            }
            static_clause.color = crate::program::ObjectColorFilter::Any;
        }
        static_clause.clear_exact_name();
        static_clause.name_contains = None;
        if static_clause
            .name_rule
            .is_some_and(crate::program::NameRuleFilter::needs_runtime_context)
        {
            static_clause.name_rule = None;
        }
        static_clause.printing = None;
        static_clause.tabletop = None;
        static_clause.extra_flags = crate::program::ExtraObjectFlags::EMPTY;
        static_clause.matches_static_characteristics(p, excluded_subtypes, || {
            if p.zone == ObjectZone::Battlefield {
                self.permanent_mana_value(id)
            } else {
                self.copiable_program(id).map(Program::mana_value)
            }
        })
    }

    #[inline(never)]
    fn matches_extended_clause_predicates(
        &self,
        clause: crate::program::ObjectClause,
        p: &ObjectCharacteristics,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        excluded_subtypes: &BTreeSet<CreatureTypeId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let ability_source = source.id;
        let id = p.object;
        if let Some(pf) = clause.printing {
            let ok = if let Some(res) = self.characteristics.matches_printing_metadata_with_source(
                pf,
                p.printing_metadata.as_deref(),
                p.extended_printing_metadata.as_deref(),
                Some(id),
                ability_source,
            ) {
                res
            } else {
                match pf {
                    crate::program::PrintingFilter::FlavorTextLinesChosenNumber(Some(slot)) => {
                        let chosen = self
                            .resolution_cursor()
                            .and_then(|c| c.env.int(slot))
                            .and_then(RulesInteger::to_usize);
                        chosen.is_some_and(|n| {
                            p.extended_printing_metadata
                                .as_deref()
                                .is_some_and(|e| usize::from(e.flavor_text_lines) == n)
                        })
                    }
                    crate::program::PrintingFilter::ArtistChosen(Some(slot)) => {
                        let chosen = self.resolution_cursor().and_then(|c| c.env.text(slot));
                        chosen.is_some_and(|artist| {
                            p.printing_metadata
                                .as_deref()
                                .and_then(|m| m.artist.as_deref())
                                .is_some_and(|a| a.trim().eq_ignore_ascii_case(artist.trim()))
                        })
                    }
                    crate::program::PrintingFilter::HasChosenWordInText {
                        slot: Some(slot),
                        scope,
                    } => {
                        let chosen = self.resolution_cursor().and_then(|c| c.env.text(slot));
                        chosen.is_some_and(|word| {
                            crate::characteristics::CharacteristicState::text_matches_chosen_word(
                                word,
                                scope,
                                Some(p),
                                None,
                                p.printing_metadata.as_deref(),
                                p.extended_printing_metadata.as_deref(),
                            )
                        })
                    }
                    crate::program::PrintingFilter::HasChosenSetExpansionSymbol(Some(slot)) => {
                        let chosen = self.resolution_cursor().and_then(|c| c.env.text(slot));
                        chosen.is_some_and(|set_choice| {
                            let cand_set = self
                                .characteristics
                                .effective_expansion_symbol(p.object)
                                .or_else(|| {
                                    p.printing_metadata
                                        .as_deref()
                                        .and_then(|m| m.set_code.as_deref())
                                })
                                .or_else(|| {
                                    p.extended_printing_metadata
                                        .as_deref()
                                        .and_then(|e| e.set_code.as_deref())
                                });
                            cand_set
                                .is_some_and(|s| s.trim().eq_ignore_ascii_case(set_choice.trim()))
                        })
                    }
                    crate::program::PrintingFilter::SharesArtistInGroup => {
                        let cand_artist = p
                            .printing_metadata
                            .as_deref()
                            .and_then(|m| m.artist.as_deref())
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        if let Some(artist) = cand_artist {
                            let mut base_clause = clause;
                            base_clause.printing = None;
                            evaluated.objects.values().any(|other| {
                                other.object != id
                                    && other.zone == p.zone
                                    && other
                                        .printing_metadata
                                        .as_deref()
                                        .and_then(|m| m.artist.as_deref())
                                        .is_some_and(|oa| oa.trim().eq_ignore_ascii_case(artist))
                                    && self.matches_object_clause_with_source(
                                        base_clause,
                                        other,
                                        controller,
                                        source,
                                        excluded_subtypes,
                                        evaluated,
                                    )
                            })
                        } else {
                            false
                        }
                    }
                    crate::program::PrintingFilter::MostLinesInTextBox => {
                        let cand_lines =
                            p.extended_printing_metadata.as_deref().map_or(0u16, |e| {
                                u16::from(e.rules_text_lines) + u16::from(e.flavor_text_lines)
                            });
                        let mut base_clause = clause;
                        base_clause.printing = None;
                        let max_lines = evaluated
                            .objects
                            .values()
                            .filter(|other| {
                                other.zone == p.zone
                                    && self.matches_object_clause_with_source(
                                        base_clause,
                                        other,
                                        controller,
                                        source,
                                        excluded_subtypes,
                                        evaluated,
                                    )
                            })
                            .map(|other| {
                                other
                                    .extended_printing_metadata
                                    .as_deref()
                                    .map_or(0u16, |e| {
                                        u16::from(e.rules_text_lines)
                                            + u16::from(e.flavor_text_lines)
                                    })
                            })
                            .max();
                        max_lines == Some(cand_lines)
                    }
                    crate::program::PrintingFilter::LowestCollectorNumber => {
                        let cand_cn = p
                            .printing_metadata
                            .as_deref()
                            .and_then(crate::program::PrintingMetadata::collector_number_value);
                        let mut base_clause = clause;
                        base_clause.printing = None;
                        let min_cn = evaluated
                            .objects
                            .values()
                            .filter(|other| {
                                other.zone == p.zone
                                    && self.matches_object_clause_with_source(
                                        base_clause,
                                        other,
                                        controller,
                                        source,
                                        excluded_subtypes,
                                        evaluated,
                                    )
                            })
                            .filter_map(|other| {
                                other.printing_metadata.as_deref().and_then(
                                    crate::program::PrintingMetadata::collector_number_value,
                                )
                            })
                            .min();
                        cand_cn.is_some() && cand_cn == min_cn
                    }
                    crate::program::PrintingFilter::DoesNotShareArtWithControlledPermanent => {
                        let cand_art = p
                            .extended_printing_metadata
                            .as_deref()
                            .and_then(|e| e.illustration_id.as_deref())
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        !evaluated.objects.values().any(|other| {
                            other.zone == ObjectZone::Battlefield
                                && other.controller == Some(controller)
                                && match cand_art {
                                    Some(art) => other
                                        .extended_printing_metadata
                                        .as_deref()
                                        .and_then(|e| e.illustration_id.as_deref())
                                        .is_some_and(|oa| oa.trim().eq_ignore_ascii_case(art)),
                                    None => other.current_names == p.current_names,
                                }
                        })
                    }
                    _ => false,
                }
            };
            if !ok {
                return false;
            }
        }
        if let Some(tf) = clause.tabletop
            && !self.characteristics.matches_tabletop_filter_with_source(
                tf,
                Some(id),
                p.controller.or(Some(p.owner)),
                &p.current_colors,
                ability_source,
            )
        {
            return false;
        }
        if clause.extra_flags.contains(
            crate::program::ExtraObjectFlags::NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN,
        ) && ability_source.is_some_and(|src| {
            self.characteristics
                .put_onto_battlefield_by_source_this_turn
                .get(&src)
                .is_some_and(|set| set.contains(&id))
        }) {
            return false;
        }
        if clause
            .extra_flags
            .contains(crate::program::ExtraObjectFlags::IS_COMBINED)
            && !p.is_combined
        {
            return false;
        }
        true
    }

    fn mana_output_can_produce_colorless(output: &crate::mana::ManaOutput) -> bool {
        use crate::mana::{CounterManaYield, DynamicManaYield, ManaOutput, SpecialColorYield};
        match output {
            ManaOutput::Fixed(map) => map
                .get(&ManaType::Colourless)
                .is_some_and(RulesInteger::is_positive),
            ManaOutput::ChooseColor { colors, .. } | ManaOutput::ChooseColorHalf { colors, .. } => {
                colors.contains(&ManaType::Colourless)
            }
            ManaOutput::Modified { output, .. } => Self::mana_output_can_produce_colorless(output),
            ManaOutput::Counted { mana_type, .. } => *mana_type == Some(ManaType::Colourless),
            ManaOutput::CounterBased(
                CounterManaYield::SourceChargeCounters | CounterManaYield::RemoveStorageCounters,
            ) => true,
            ManaOutput::SpecialColor(SpecialColorYield::EntryChosenColor { fixed }) => {
                *fixed == Some(ManaType::Colourless)
            }
            ManaOutput::SpecialColor(SpecialColorYield::ColorCombination { colors, .. }) => {
                colors.contains(&ManaType::Colourless)
            }
            ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { colors }) => {
                colors.contains(&ManaType::Colourless)
            }
            ManaOutput::Dynamic(DynamicManaYield::ConditionalControlledLandTypes {
                normal,
                fulfilled,
                ..
            }) => {
                normal
                    .get(&ManaType::Colourless)
                    .is_some_and(RulesInteger::is_positive)
                    || fulfilled
                        .get(&ManaType::Colourless)
                        .is_some_and(RulesInteger::is_positive)
            }
            ManaOutput::CounterBased(CounterManaYield::RemoveCounter { mana_type, .. }) => {
                *mana_type == ManaType::Colourless
            }
            ManaOutput::Triggered(_)
            | ManaOutput::TwoColors { .. }
            | ManaOutput::CounterBased(
                CounterManaYield::RemoveChargeForColor
                | CounterManaYield::SourceCountersChosenColor(_),
            )
            | ManaOutput::SpecialColor(
                SpecialColorYield::CommanderColorIdentity
                | SpecialColorYield::OpponentsLandColors
                | SpecialColorYield::ColorsAmong(_)
                | SpecialColorYield::ExiledWithSource
                | SpecialColorYield::DraftColorsForCardsNamed(_)
                | SpecialColorYield::SourceCircledColors
                | SpecialColorYield::ChosenPlayerColor
                | SpecialColorYield::EntryChosenColorOnly { .. }
                | SpecialColorYield::SacrificedPermanentProducible
                | SpecialColorYield::ProducibleByFilter { .. }
                | SpecialColorYield::ColorsAmongZone { .. },
            )
            | ManaOutput::Dynamic(
                DynamicManaYield::GreatestCreaturePower
                | DynamicManaYield::ControlledCreaturePowerColor { .. }
                | DynamicManaYield::ScaledExpr { .. }
                | DynamicManaYield::ConditionalBundle { .. }
                | DynamicManaYield::ConditionalAnyColor { .. }
                | DynamicManaYield::DoubleUnspentMana
                | DynamicManaYield::ChosenColorScaledExpr(_),
            ) => false,
        }
    }

    fn object_can_produce_colorless_mana(p: &ObjectCharacteristics) -> bool {
        use crate::mana::ManaAbilityRef;
        p.mana_abilities()
            .into_iter()
            .any(|ability_ref| match ability_ref {
                ManaAbilityRef::Printed(id) => p
                    .printed_text
                    .mana
                    .iter()
                    .find(|ability| ability.id == id)
                    .is_some_and(|ability| {
                        Self::mana_output_can_produce_colorless(&ability.output)
                    }),
                ManaAbilityRef::Inherited(key) => p
                    .inherited_mana
                    .get(&key)
                    .is_some_and(Self::mana_output_can_produce_colorless),
                ManaAbilityRef::GrantedFixedColor(_, mana_type) => {
                    mana_type == ManaType::Colourless
                }
                ManaAbilityRef::GrantedAnyColor(_)
                | ManaAbilityRef::BasicLand(_)
                | ManaAbilityRef::PayLifeRule(_)
                | ManaAbilityRef::Emblem(_, _) => false,
            })
    }

    /// Look up the triggering spell's stack entry while resolving a spell-cast or targeting trigger.
    fn triggering_spell_stack_entry(&self) -> Option<&crate::stack_window::StackEntry> {
        let resolving = self.window.resolving()?;
        let trigger = self.execution_bindings(resolving.id())?.trigger.as_ref()?;
        let entry_id =
            trigger
                .causes
                .members()
                .iter()
                .find_map(|member| match &member.related {
                    crate::occurrence::TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                    crate::occurrence::TriggerRelated::TargetingEntry(id)
                    | crate::occurrence::TriggerRelated::SpellCopied { entry: id, .. } => Some(*id),
                    _ => None,
                })?;
        self.window.entries().iter().find(|e| e.id() == entry_id)
    }

    /// Opponent excluded by `ControllerFilter::OtherOpponent`: the opponent who controls the
    /// triggering spell's target permanent (or the targeted/related opponent).
    fn excluded_opponent_for_other_opponent(
        &self,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<SeatId> {
        let is_opp = |seat: SeatId| {
            self.combat_rules
                .opponents(self.window.participants(), controller)
                .is_ok_and(|opps| opps.contains(&seat))
        };
        if let Some(spell_entry) = self.triggering_spell_stack_entry() {
            for target in spell_entry.targets().targets() {
                match target.choice().target {
                    TargetRef::Object(obj_id) => {
                        if let Some(ctrl) = evaluated.get(obj_id).and_then(|o| o.controller)
                            && is_opp(ctrl)
                        {
                            return Some(ctrl);
                        }
                    }
                    TargetRef::Player(seat) if is_opp(seat) => return Some(seat),
                    _ => {}
                }
            }
        }
        source.related_player.filter(|&s| is_opp(s)).or_else(|| {
            self.resolving_player(crate::program::ResolvingPlayer::UniqueRelatedPlayer)
                .ok()
                .filter(|&s| is_opp(s))
        })
    }

    /// True if `candidate` could legally be targeted by the triggering spell on the stack.
    fn could_be_targeted_by_triggering_spell(
        &self,
        candidate: ObjectId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let Some(spell_entry) = self.triggering_spell_stack_entry() else {
            return false;
        };
        let Some(StackPayload::Instructions(payload)) = self.payloads.get(&spell_entry.id()) else {
            return false;
        };
        let Some(first_target) = spell_entry.targets().targets().first() else {
            return false;
        };
        let mut choice = first_target.choice();
        choice.target = TargetRef::Object(candidate);
        let prot = self.spell_or_ability_source(spell_entry, evaluated);
        self.ability_copy_target_legal(spell_entry, payload, choice, evaluated, &prot)
    }

    pub(super) fn matches_object_filter(
        &self,
        filter: crate::program::ObjectFilter,
        p: &ObjectCharacteristics,
        controller: SeatId,
        ability_source: Option<ObjectId>,
        excluded_subtypes: &BTreeSet<CreatureTypeId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        self.matches_object_filter_with_source(
            filter,
            p,
            controller,
            TargetSourceContext {
                id: ability_source,
                names: None,
                related_player: None,
            },
            excluded_subtypes,
            evaluated,
        )
    }

    fn matches_object_filter_with_source(
        &self,
        filter: crate::program::ObjectFilter,
        p: &ObjectCharacteristics,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        excluded_subtypes: &BTreeSet<CreatureTypeId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        filter.any_clause(|&clause| {
            self.matches_object_clause_with_source(
                clause,
                p,
                controller,
                source,
                excluded_subtypes,
                evaluated,
            )
        })
    }

    fn matches_graveyard_card(
        &self,
        filter: crate::program::ObjectFilter,
        p: &ObjectCharacteristics,
    ) -> bool {
        let excluded = BTreeSet::new();
        let mv = || self.copiable_program(p.object).map(Program::mana_value);
        filter.any_clause(|&clause| {
            if clause
                .flags
                .contains(crate::program::ObjectFilterFlags::NOT_PUT_INTO_GY_THIS_COMBAT)
                && self.characteristics.was_put_into_gy_this_combat(p.object)
            {
                return false;
            }
            if clause
                .flags
                .contains(crate::program::ObjectFilterFlags::DIED_THIS_TURN)
                && !self.characteristics.died_this_turn.contains(&p.object)
            {
                return false;
            }
            if let crate::program::ManaValueFilter::ExactGenericOnly { min, max } =
                clause.mana_value
                && !self
                    .copiable_program(p.object)
                    .is_some_and(|prog| prog.has_exact_generic_mana_cost_in(min, max))
            {
                return false;
            }
            clause.matches_static_characteristics(p, &excluded, mv)
        })
    }

    fn stack_entry_matches_target_requirement(
        &self,
        entry: &crate::stack_window::StackEntry,
        req: crate::program::SpellTargetRequirement,
        controller: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::program::ControllerFilter;
        let seat_matches = |seat: SeatId, cf: ControllerFilter| -> bool {
            match cf {
                ControllerFilter::Any => true,
                ControllerFilter::You => seat == controller,
                ControllerFilter::Opponent => self
                    .combat_rules
                    .opponents(self.window.participants(), controller)
                    .is_ok_and(|opps| opps.contains(&seat)),
                _ => false,
            }
        };
        entry
            .targets()
            .targets()
            .iter()
            .any(|t| match t.choice().target {
                TargetRef::Player(seat) => req.player.is_some_and(|cf| seat_matches(seat, cf)),
                TargetRef::Object(obj_id) => {
                    if !req.any_permanent && req.object_types.is_empty() {
                        return false;
                    }
                    evaluated.get(obj_id).is_some_and(|view| {
                        view.zone == ObjectZone::Battlefield
                            && (req.any_permanent
                                || req.object_types.matches_any(&view.defined.types))
                            && view
                                .controller
                                .is_some_and(|ctrl| seat_matches(ctrl, req.object_controller))
                            && req.min_power.is_none_or(|min_p| {
                                view.power_toughness.as_ref().is_some_and(|stats| {
                                    stats.derived.power >= i64::from(min_p).into()
                                })
                            })
                    })
                }
                TargetRef::Stack(_) => false,
            })
    }

    fn object_matches_targeted_by_filter(
        &self,
        id: ObjectId,
        filter: crate::program::StackTargetedByFilter,
        ability_source: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let matching_entry_id = self
            .window
            .entries()
            .iter()
            .chain(self.window.resolving())
            .find(|entry| self.window.spell_object(entry) == Some(id))
            .map(crate::stack_window::StackEntry::id);
        self.stack_entry_matches_targeted_by_filter(
            matching_entry_id,
            Some(id),
            filter,
            ability_source,
            evaluated,
        )
    }

    fn stack_entry_matches_targeted_by_filter(
        &self,
        entry_id: Option<crate::stack_window::StackEntryId>,
        object_id: Option<ObjectId>,
        filter: crate::program::StackTargetedByFilter,
        ability_source: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::program::SourceRelation;
        let is_targeted = self.window.entries().iter().any(|other| {
            let targets_candidate = other.targets().targets().iter().any(|t| {
                object_id.is_some_and(|id| t.choice().target == TargetRef::Object(id))
                    || entry_id.is_some_and(|eid| t.choice().target == TargetRef::Stack(eid))
            });
            if !targets_candidate {
                return false;
            }
            let (is_ability, src_id) = match other.kind() {
                crate::stack_window::StackKind::ActivatedAbility { source }
                | crate::stack_window::StackKind::TriggeredAbility { source } => {
                    (true, Some(source.id()))
                }
                crate::stack_window::StackKind::CardSpell(spell_id) => (false, Some(*spell_id)),
                _ => (false, None),
            };
            if filter.ability_only && !is_ability {
                return false;
            }
            let Some(src_id) = src_id else {
                return false;
            };
            match filter.source_relation {
                SourceRelation::Any => {}
                SourceRelation::SelfObject => {
                    if Some(src_id) != ability_source {
                        return false;
                    }
                }
                SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource => {
                    if Some(src_id) == ability_source {
                        return false;
                    }
                }
                _ => return false,
            }
            if !filter.source_any_types.is_empty() || filter.source_exact_name.is_some() {
                let Some(view) = evaluated.get(src_id) else {
                    return false;
                };
                if !filter.source_any_types.is_empty()
                    && !filter.source_any_types.matches_any(&view.current_types)
                {
                    return false;
                }
                if let Some(exact) = filter.source_exact_name
                    && !exact.matches_with_rules(&view.current_names, &self.name_rules)
                {
                    return false;
                }
            }
            true
        });
        if filter.negated {
            !is_targeted
        } else {
            is_targeted
        }
    }

    #[allow(dead_code)]
    fn stack_entry_matches_clause_flags(
        &self,
        entry: &crate::stack_window::StackEntry,
        clause: crate::program::ObjectClause,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::program::ObjectFilterFlags;
        if clause
            .flags
            .contains(ObjectFilterFlags::SINGLE_TARGET_SPELL)
            && entry.targets().targets().len() != 1
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::TARGETS_CONTROLLED_PERMANENT)
            && !entry.targets().targets().iter().any(|t| {
                matches!(
                    t.choice().target,
                    TargetRef::Object(obj_id)
                        if evaluated.get(obj_id).is_some_and(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(controller)
                        })
                )
            })
        {
            return false;
        }
        if let Some(req) = clause.target_requirement
            && !self.stack_entry_matches_target_requirement(entry, req, controller, evaluated)
        {
            return false;
        }
        if let Some(tb) = clause.targeted_by
            && let Some(spell_id) = self.window.spell_object(entry)
            && !self.object_matches_targeted_by_filter(spell_id, tb, source.id, evaluated)
        {
            return false;
        }
        if clause.flags.contains(ObjectFilterFlags::TARGETS_SOURCE)
            && !source.id.is_some_and(|src| {
                entry
                    .targets()
                    .targets()
                    .iter()
                    .any(|t| t.choice().target == TargetRef::Object(src))
            })
        {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::CONTROLLED_BY_ACTIVE_PLAYER)
            && entry.controller() != self.window.active_player()
        {
            return false;
        }
        if (clause.flags.contains(ObjectFilterFlags::OTHER_THAN_TARGET)
            || clause.flags.contains(ObjectFilterFlags::EXCLUDE_TARGET))
            && self.window.resolving().is_some_and(|resolving| {
                resolving.targets().targets().iter().any(|t| {
                    t.choice().target == TargetRef::Stack(entry.id())
                        || self
                            .window
                            .spell_object(entry)
                            .is_some_and(|obj_id| t.choice().target == TargetRef::Object(obj_id))
                })
            })
        {
            return false;
        }
        true
    }

    fn legal_target_kind_in(
        &self,
        kind: &BodyTarget,
        target: TargetRef,
        controller: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        self.legal_target_kind_with_source(
            kind,
            target,
            controller,
            TargetSourceContext::default(),
            evaluated,
        )
    }

    fn legal_target_kind_with_source(
        &self,
        kind: &BodyTarget,
        target: TargetRef,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if let TargetRef::Player(player) = target {
            let has_shroud = evaluated.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && perm.controller == Some(player)
                    && Self::permanent_has_restriction(perm, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::ControllerHasShroud
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                active.controller == player
                    && self.active_temporary_static(active, evaluated).is_some_and(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::ControllerHasShroud,
                                ..
                            }
                        )
                    })
            }) || evaluated
                .player_granted_keywords
                .get(&player)
                .is_some_and(|kws| kws.contains(&KeywordAbility::Shroud));
            if has_shroud {
                return false;
            }
            if self
                .combat_rules
                .opponents(self.window.participants(), controller)
                .is_ok_and(|opponents| opponents.contains(&player))
                && !evaluated.objects.values().any(|perm| {
                    perm.zone == ObjectZone::Battlefield
                        && perm.controller == Some(controller)
                        && perm.active_battlefield_rules().any(|ab| {
                            matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::IgnoreOpponentsPlayerHexproof { .. }
                                | crate::characteristics::StaticContinuousAbility::ManaSpendConversion { .. }
                                | crate::characteristics::StaticContinuousAbility::IgnorableStatic { .. }
                            )
                        })
                })
                && !self.temporary_rules.iter().any(|active| {
                    active.controller == controller
                        && self.active_temporary_static(active, evaluated).is_some_and(|ab| {
                            matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::IgnoreOpponentsPlayerHexproof { .. }
                                | crate::characteristics::StaticContinuousAbility::ManaSpendConversion { .. }
                                | crate::characteristics::StaticContinuousAbility::IgnorableStatic { .. }
                            )
                        })
                })
                && (evaluated.objects.values().any(|perm| {
                    perm.zone == ObjectZone::Battlefield
                        && perm.controller == Some(player)
                        && Self::permanent_has_restriction(perm, |rule| {
                            matches!(
                                rule,
                                crate::characteristics::StaticRestriction::ControllerHasHexproof
                            )
                        })
                }) || evaluated
                    .player_granted_keywords
                    .get(&player)
                    .is_some_and(|kws| kws.contains(&KeywordAbility::Hexproof))
                    || self.temporary_rules.iter().any(|active| {
                        active.controller == player
                            && self.active_temporary_static(active, evaluated).is_some_and(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::Restriction {
                                        rule: crate::characteristics::StaticRestriction::ControllerHasHexproof,
                                        ..
                                    }
                                )
                            })
                    }))
            {
                return false;
            }
        }
        if let TargetRef::Object(id) = target
            && let Some(permanent) = evaluated.get(id)
            && permanent.zone == ObjectZone::Battlefield
            && ((permanent.has_keyword(KeywordAbility::Shroud)
                && !permanent.shroud_ignored_by.contains(&controller))
                || (permanent.has_keyword(KeywordAbility::Hexproof)
                    && !permanent.hexproof_ignored_by.contains(&controller)
                    && permanent
                        .controller
                        .is_some_and(|owner| owner != controller)))
        {
            // Every other player is an opponent in the admitted free-for-all policy.
            return false;
        }
        if let TargetRef::Object(id) = target
            && self
                .window
                .cards()
                .get(id)
                .is_some_and(|object| matches!(object.zone(), ObjectZone::Graveyard(_)))
            && (evaluated.objects.values().any(|permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && Self::permanent_has_restriction(permanent, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::PreventGraveyardTargeting
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                self.active_temporary_static(active, evaluated).is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::PreventGraveyardTargeting,
                            ..
                        }
                    )
                })
            }))
        {
            return false;
        }
        let Some(single) = crate::program::SingleTargetKind::from_body_target(kind) else {
            return false;
        };
        self.legal_single_target_kind_with_source(single, target, controller, source, evaluated)
    }

    pub(super) fn legal_single_target_kind_with_source(
        &self,
        single: crate::program::SingleTargetKind,
        target: TargetRef,
        controller: SeatId,
        source: TargetSourceContext<'_>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if !self.target_within_range_of_influence(controller, target, evaluated) {
            return false;
        }
        use crate::program::SingleTargetKind;
        match single {
            SingleTargetKind::PlayerFiltered(_) => matches!(target, TargetRef::Player(_)),
            SingleTargetKind::Object { zone, filter } => match zone {
                TargetZone::Battlefield => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    let Some(p) = evaluated
                        .get(id)
                        .filter(|p| p.zone == ObjectZone::Battlefield)
                    else {
                        return false;
                    };
                    let excluded = BTreeSet::new();
                    if source.id.is_some() || source.names.is_some() {
                        self.matches_object_filter_with_source(
                            filter, p, controller, source, &excluded, evaluated,
                        )
                    } else if BodyTarget::filtered_permanent(filter) == same_name_ability_target() {
                        // Legacy callers such as ability activation check target_shares_ability_source_name
                        // before delegating to legal_body_target_in without a source context.
                        self.matches_object_filter(
                            crate::program::ObjectFilter::creature(),
                            p,
                            controller,
                            None,
                            &excluded,
                            evaluated,
                        )
                    } else {
                        self.matches_object_filter(
                            filter, p, controller, None, &excluded, evaluated,
                        )
                    }
                }
                TargetZone::OwnGraveyard => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    if !self.window.cards().get(id).is_some_and(|o| {
                        o.zone() == ObjectZone::Graveyard(controller) && o.card_id().is_some()
                    }) {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    self.matches_graveyard_card(filter, p)
                }
                TargetZone::AnyGraveyard { opponents_only, .. } => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    let Some(card) = self.window.cards().get(id) else {
                        return false;
                    };
                    let ObjectZone::Graveyard(owner) = card.zone() else {
                        return false;
                    };
                    if card.card_id().is_none() {
                        return false;
                    }
                    if opponents_only
                        && !self
                            .combat_rules
                            .opponents(self.window.participants(), controller)
                            .is_ok_and(|opponents| opponents.contains(&owner))
                    {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    let clause_owner_ok = |owner_filter: crate::program::ControllerFilter| -> bool {
                        use crate::program::ControllerFilter;
                        match owner_filter {
                            ControllerFilter::Any => true,
                            ControllerFilter::You | ControllerFilter::OwnerYou => {
                                owner == controller
                            }
                            ControllerFilter::YourTeam => {
                                crate::variants::are_teammates(&self.seat_teams, controller, owner)
                            }
                            ControllerFilter::TargetPlayersTeam => self
                                .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                                .is_ok_and(|target_seat| {
                                    crate::variants::are_teammates(
                                        &self.seat_teams,
                                        target_seat,
                                        owner,
                                    )
                                }),
                            ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => self
                                .combat_rules
                                .opponents(self.window.participants(), controller)
                                .is_ok_and(|opponents| opponents.contains(&owner)),
                            ControllerFilter::NotYou => owner != controller,
                            ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent => {
                                self.resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                                    .is_ok_and(|seat| owner == seat)
                            }
                            ControllerFilter::RelatedPlayer => self
                                .resolving_player(
                                    crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                                )
                                .is_ok_and(|seat| owner == seat),
                            ControllerFilter::ActivePlayer => owner == self.window.active_player(),
                            ControllerFilter::DefendingPlayer => self
                                .resolving_player(crate::program::ResolvingPlayer::DefendingPlayer)
                                .ok()
                                .map_or_else(
                                    || {
                                        self.combat.as_ref().is_some_and(|c| {
                                            c.attackers().any(|a| owner == a.defender())
                                        })
                                    },
                                    |seat| owner == seat,
                                ),
                            ControllerFilter::FirstTargetController => false,
                            ControllerFilter::EnchantedPlayer => self
                                .enchanted_player_of(source.id)
                                .is_some_and(|seat| owner == seat),
                            ControllerFilter::Player(seat) => owner == seat,
                            ControllerFilter::PlayerToLeft => self
                                .window
                                .seating_neighbor(controller, true)
                                .is_some_and(|seat| owner == seat),
                            ControllerFilter::PlayerToRight => self
                                .window
                                .seating_neighbor(controller, false)
                                .is_some_and(|seat| owner == seat),
                            ControllerFilter::PlayerToLeftOfLoopPlayer => self
                                .resolve_loop_player_neighbor(controller, true)
                                .is_some_and(|seat| owner == seat),
                            ControllerFilter::PlayerToRightOfLoopPlayer => self
                                .resolve_loop_player_neighbor(controller, false)
                                .is_some_and(|seat| owner == seat),
                            ControllerFilter::NextPlayerInDirection(slot) => self
                                .resolve_next_player_in_direction(controller, slot)
                                .is_some_and(|seat| owner == seat),
                            ControllerFilter::OpponentOf(seat_opt) => {
                                let ref_seat = seat_opt.or_else(|| {
                                    self.resolving_player(
                                        crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                                    )
                                    .ok()
                                    .or_else(|| {
                                        self.resolving_player(
                                            crate::program::ResolvingPlayer::TriggerSubjectController,
                                        )
                                        .ok()
                                    })
                                });
                                ref_seat.is_some_and(|seat| {
                                    self.combat_rules
                                        .opponents(self.window.participants(), seat)
                                        .is_ok_and(|opponents| opponents.contains(&owner))
                                })
                            }
                            ControllerFilter::OtherOpponent => false,
                            ControllerFilter::ChallengeDeck => {
                                self.characteristics.challenge_deck_seat == Some(owner)
                            }
                            ControllerFilter::ChallengeHeroes => self
                                .characteristics
                                .challenge_deck_seat
                                .is_some_and(|cd| cd != owner),
                        }
                    };
                    let owner_matches = filter.any_clause(|c| clause_owner_ok(c.owner));
                    if !owner_matches {
                        return false;
                    }
                    self.matches_graveyard_card(filter, p)
                }
                TargetZone::Ante => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    if !self.playing_for_ante {
                        return false;
                    }
                    if !self.window.cards().get(id).is_some_and(|card| {
                        card.card_id().is_some() && card.zone() == ObjectZone::Ante
                    }) {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    let excluded = BTreeSet::new();
                    self.matches_object_filter_with_source(
                        filter, p, controller, source, &excluded, evaluated,
                    )
                }
                TargetZone::Stack => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    if !self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Stack)
                    {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    let excluded = BTreeSet::new();
                    self.matches_object_filter_with_source(
                        filter, p, controller, source, &excluded, evaluated,
                    )
                }
                TargetZone::Hand { own_only } => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    let Some(card) = self.window.cards().get(id) else {
                        return false;
                    };
                    let ObjectZone::Hand(owner) = card.zone() else {
                        return false;
                    };
                    if own_only && owner != controller {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    let excluded = BTreeSet::new();
                    self.matches_object_filter_with_source(
                        filter, p, controller, source, &excluded, evaluated,
                    )
                }
                TargetZone::Exile {
                    owned_flashback_only,
                } => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    if !self.window.cards().get(id).is_some_and(|card| {
                        card.card_id().is_some()
                            && card.zone() == ObjectZone::Exile
                            && (!owned_flashback_only || card.owner() == controller)
                    }) {
                        return false;
                    }
                    if owned_flashback_only {
                        if self.face_down_exile_viewer(id).is_some()
                            || !self
                                .copiable_program(id)
                                .is_some_and(|program| program.flashback.is_some())
                        {
                            return false;
                        }
                        if filter == crate::program::ObjectFilter::any() {
                            return true;
                        }
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    let excluded = BTreeSet::new();
                    self.matches_object_filter_with_source(
                        filter, p, controller, source, &excluded, evaluated,
                    )
                }
                TargetZone::BattlefieldOrAnyGraveyard => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    let Some(card) = self.window.cards().get(id) else {
                        return false;
                    };
                    if card.zone() != ObjectZone::Battlefield
                        && !matches!(card.zone(), ObjectZone::Graveyard(_))
                    {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    let excluded = BTreeSet::new();
                    self.matches_object_filter_with_source(
                        filter, p, controller, source, &excluded, evaluated,
                    )
                }
                TargetZone::RecentlyDiscardedOrFromLibrary => {
                    let TargetRef::Object(id) = target else {
                        return false;
                    };
                    if !(self
                        .recent_graveyard_cards
                        .as_ref()
                        .is_some_and(|cards| cards.contains(&id))
                        && self.window.cards().get(id).is_some_and(|card| {
                            card.card_id().is_some()
                                && matches!(card.zone(), ObjectZone::Graveyard(_))
                        }))
                    {
                        return false;
                    }
                    if filter == crate::program::ObjectFilter::any() {
                        return true;
                    }
                    let Some(p) = evaluated.get(id) else {
                        return false;
                    };
                    self.matches_graveyard_card(filter, p)
                }
            },
            SingleTargetKind::Player { opponents_only } => match target {
                TargetRef::Player(seat) if opponents_only => self
                    .combat_rules
                    .opponents(self.window.participants(), controller)
                    .is_ok_and(|opponents| opponents.contains(&seat)),
                TargetRef::Player(player) => self.window.participants().contains(&player),
                _ => false,
            },
            SingleTargetKind::AnyTarget(any_kind) => match any_kind {
                AnyTargetKind::Any => match target {
                    TargetRef::Player(player) => self.window.participants().contains(&player),
                    TargetRef::Object(id) => evaluated
                        .get(id)
                        .and_then(ObjectCharacteristics::damage_recipient)
                        .is_some(),
                    TargetRef::Stack(_) => false,
                },
                AnyTargetKind::AnyOther => match target {
                    TargetRef::Player(player) => self.window.participants().contains(&player),
                    TargetRef::Object(id) => {
                        source.id != Some(id)
                            && evaluated
                                .get(id)
                                .and_then(ObjectCharacteristics::damage_recipient)
                                .is_some()
                    }
                    TargetRef::Stack(_) => false,
                },
                AnyTargetKind::PermanentOrPlayer => match target {
                    TargetRef::Player(player) => self.window.participants().contains(&player),
                    TargetRef::Object(id) => self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield),
                    TargetRef::Stack(_) => false,
                },
                AnyTargetKind::CreatureOrPlayer => match target {
                    TargetRef::Player(player) => self.window.participants().contains(&player),
                    TargetRef::Object(id) => {
                        self.window
                            .cards()
                            .get(id)
                            .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                            && evaluated
                                .get(id)
                                .is_some_and(ObjectCharacteristics::is_creature)
                    }
                    TargetRef::Stack(_) => false,
                },
                AnyTargetKind::PlayerOrPlaneswalker => match target {
                    TargetRef::Player(player) => self.window.participants().contains(&player),
                    TargetRef::Object(id) => {
                        self.window
                            .cards()
                            .get(id)
                            .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                            && evaluated
                                .get(id)
                                .is_some_and(|view| view.has_type(CardType::Planeswalker))
                    }
                    TargetRef::Stack(_) => false,
                },
                AnyTargetKind::OpponentOrPlaneswalker
                | AnyTargetKind::OpponentOrPlaneswalkerThenCreature => match target {
                    TargetRef::Player(player) => self
                        .combat_rules
                        .opponents(self.window.participants(), controller)
                        .is_ok_and(|opponents| opponents.contains(&player)),
                    TargetRef::Object(id) => evaluated.get(id).is_some_and(|object| {
                        object.zone == ObjectZone::Battlefield
                            && object.has_type(CardType::Planeswalker)
                    }),
                    TargetRef::Stack(_) => false,
                },
            },
            SingleTargetKind::StackEntry(stack_kind) => match stack_kind {
                StackTargetKind::ControlledAbility { colorless_source } => {
                    matches!(target, TargetRef::Stack(id) if self.window.entries().iter().any(|ability| {
                        ability.id() == id
                            && ability.controller() == controller
                            && !matches!(
                                ability.kind(),
                                StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                            )
                            && (!colorless_source
                                || self.targeting_entry_colors(ability, evaluated).is_empty())
                    }))
                }
                StackTargetKind::FilteredAbility {
                    activated_only,
                    triggered_only,
                    controller: ctrl_filter,
                    source_filter,
                    single_target_only,
                } => {
                    matches!(target, TargetRef::Stack(id) if self.window.entries().iter().any(|ability| {
                        if ability.id() != id {
                            return false;
                        }
                        let source_obj = match ability.kind() {
                            StackKind::ActivatedAbility { source } if !triggered_only => source,
                            StackKind::TriggeredAbility { source } if !activated_only => source,
                            _ => return false,
                        };
                        let source_id = source_obj.id();
                        if single_target_only && ability.targets().targets().len() != 1 {
                            return false;
                        }
                        let ctrl_ok = match ctrl_filter {
                            crate::program::ControllerFilter::Any => true,
                            crate::program::ControllerFilter::You => {
                                ability.controller() == controller
                            }
                            crate::program::ControllerFilter::Opponent
                            | crate::program::ControllerFilter::NotYou => {
                                ability.controller() != controller
                            }
                            crate::program::ControllerFilter::EnchantedPlayer => self
                                .enchanted_player_of(source.id)
                                .is_some_and(|seat| ability.controller() == seat),
                            _ => false,
                        };
                        if !ctrl_ok {
                            return false;
                        }
                        if let Some(src_filter) = source_filter {
                            let excluded = BTreeSet::new();
                            // CR 113.7a / CR 400.7: if the ability's source already left its zone
                            // (e.g. sacrificed as activation cost or destroyed in response), match
                            // against last-known information instead of failing.
                            let source_matches = if let Some(obj) = evaluated.get(source_id) {
                                self.matches_object_filter_with_source(
                                    src_filter, obj, controller, source, &excluded, evaluated,
                                )
                            } else if let Some(appearance) = self
                                .departed_reflexive_sources
                                .get(&source_id)
                                .or_else(|| {
                                    self.execution_bindings(ability.id())
                                        .and_then(|b| b.trigger.as_ref())
                                        .map(|t| &t.source)
                                })
                            {
                                let snap = self.snapshot_from_appearance(appearance);
                                self.snapshot_matches_filter(&snap, src_filter, controller, source.id)
                            } else if let Some(StackPayload::Instructions(payload)) =
                                self.payloads.get(&ability.id())
                                && let Some(lki) = payload.source_lki.as_deref()
                            {
                                self.matches_object_filter_with_source(
                                    src_filter, lki, controller, source, &excluded, evaluated,
                                )
                            } else if let Some(program) = source_obj
                                .card_id()
                                .and_then(|cid| self.programs.get(&cid))
                            {
                                let snap = Self::snapshot_from_program(source_obj, program);
                                self.snapshot_matches_filter(
                                    &snap, src_filter, controller, source.id,
                                )
                            } else {
                                false
                            };
                            if !source_matches {
                                return false;
                            }
                        }
                        true
                    }))
                }
                StackTargetKind::LoyaltyAbility { source_filter } => {
                    matches!(target, TargetRef::Stack(id) if self.window.entries().iter().any(|ability| {
                        if ability.id() != id {
                            return false;
                        }
                        let StackKind::ActivatedAbility { source: source_obj } = ability.kind() else {
                            return false;
                        };
                        let is_loyalty = matches!(
                            self.payloads.get(&id),
                            Some(StackPayload::Instructions(payload)) if payload.activated_as_loyalty
                        );
                        if !is_loyalty {
                            return false;
                        }
                        if let Some(src_filter) = source_filter {
                            let source_id = source_obj.id();
                            let excluded = BTreeSet::new();
                            if let Some(obj) = evaluated.get(source_id) {
                                self.matches_object_filter_with_source(
                                    src_filter, obj, controller, source, &excluded, evaluated,
                                )
                            } else if let Some(StackPayload::Instructions(payload)) =
                                self.payloads.get(&ability.id())
                                && let Some(lki) = payload.source_lki.as_deref()
                            {
                                self.matches_object_filter_with_source(
                                    src_filter, lki, controller, source, &excluded, evaluated,
                                )
                            } else {
                                false
                            }
                        } else {
                            true
                        }
                    }))
                }
                StackTargetKind::TargetingControlledPermanent => self
                    .stack_entry_targets_controlled_permanent(target, controller, evaluated, None),
                StackTargetKind::AnyEntry => {
                    matches!(target, TargetRef::Stack(id) if self.window.entries().iter().chain(self.window.resolving()).any(|entry| entry.id() == id))
                }
            },
            SingleTargetKind::Spell {
                filter,
                include_abilities,
            } => match target {
                TargetRef::Stack(id) => self
                    .window
                    .entries()
                    .iter()
                    .chain(self.window.resolving())
                    .find(|entry| entry.id() == id)
                    .is_some_and(|entry| {
                        if include_abilities
                            && matches!(
                                entry.kind(),
                                StackKind::ActivatedAbility { .. }
                                    | StackKind::TriggeredAbility { .. }
                            )
                        {
                            let target_ok = match filter.target_shape {
                                crate::program::SpellTargetShape::Any => true,
                                crate::program::SpellTargetShape::SingleTarget => {
                                    entry.targets().targets().len() == 1
                                }
                                crate::program::SpellTargetShape::TargetingPlayer => entry
                                    .targets()
                                    .targets()
                                    .iter()
                                    .any(|t| matches!(t.choice().target, TargetRef::Player(_))),
                                crate::program::SpellTargetShape::TargetingOnlyPlayer => {
                                    let targets = entry.targets().targets();
                                    targets.len() == 1
                                        && matches!(
                                            targets[0].choice().target,
                                            TargetRef::Player(_)
                                        )
                                }
                                crate::program::SpellTargetShape::TargetingOnlySource
                                | crate::program::SpellTargetShape::TargetingEnchantedPlayer => {
                                    false
                                }
                                crate::program::SpellTargetShape::TargetingOnlyObject(
                                    obj_filter,
                                ) => {
                                    let excluded = BTreeSet::new();
                                    let full_filter = obj_filter.to_object_filter();
                                    let targets = entry.targets().targets();
                                    !targets.is_empty()
                                        && targets.iter().all(|t| {
                                            matches!(
                                                t.choice().target,
                                                TargetRef::Object(obj_id)
                                                    if evaluated.get(obj_id).is_some_and(|p| {
                                                        self.matches_object_filter_with_source(
                                                            full_filter,
                                                            p,
                                                            controller,
                                                            source,
                                                            &excluded,
                                                            evaluated,
                                                        )
                                                    })
                                            )
                                        })
                                }
                                crate::program::SpellTargetShape::TargetingPlayerOrObject {
                                    player,
                                    object,
                                    single_target_only,
                                } => {
                                    let excluded = BTreeSet::new();
                                    let full_filter = object.to_object_filter();
                                    let targets = entry.targets().targets();
                                    !targets.is_empty()
                                        && (!single_target_only || targets.len() == 1)
                                        && targets.iter().any(|t| match t.choice().target {
                                            TargetRef::Player(seat) => match player {
                                                crate::program::PlayerRelation::Controller => {
                                                    seat == controller
                                                }
                                                crate::program::PlayerRelation::Opponent => {
                                                    seat != controller
                                                }
                                                crate::program::PlayerRelation::AnyParticipant => {
                                                    true
                                                }
                                            },
                                            TargetRef::Object(obj_id) => {
                                                evaluated.get(obj_id).is_some_and(|p| {
                                                    self.matches_object_filter_with_source(
                                                        full_filter,
                                                        p,
                                                        controller,
                                                        source,
                                                        &excluded,
                                                        evaluated,
                                                    )
                                                })
                                            }
                                            TargetRef::Stack(_) => false,
                                        })
                                }
                                crate::program::SpellTargetShape::TargetingObject(obj_filter) => {
                                    let excluded = BTreeSet::new();
                                    let full_filter = obj_filter.to_object_filter();
                                    entry.targets().targets().iter().any(|t| {
                                        matches!(
                                            t.choice().target,
                                            TargetRef::Object(obj_id)
                                                if evaluated.get(obj_id).is_some_and(|p| {
                                                    self.matches_object_filter_with_source(
                                                        full_filter,
                                                        p,
                                                        controller,
                                                        source,
                                                        &excluded,
                                                        evaluated,
                                                    )
                                                })
                                        )
                                    })
                                }
                            };
                            let controller_ok = match filter.object {
                                crate::program::ObjectFilter::Clause(c) => match c.controller {
                                    crate::program::ControllerFilter::Any => true,
                                    crate::program::ControllerFilter::You => {
                                        entry.controller() == controller
                                    }
                                    crate::program::ControllerFilter::Opponent
                                    | crate::program::ControllerFilter::NotYou => {
                                        entry.controller() != controller
                                    }
                                    crate::program::ControllerFilter::EnchantedPlayer => self
                                        .enchanted_player_of(source.id)
                                        .is_some_and(|seat| entry.controller() == seat),
                                    crate::program::ControllerFilter::Player(seat) => {
                                        entry.controller() == seat
                                    }
                                    _ => true,
                                },
                                crate::program::ObjectFilter::Either(_, _)
                                | crate::program::ObjectFilter::AnyOf { .. } => true,
                            };
                            return target_ok && controller_ok;
                        }
                        let from_owners_hand = match entry.kind() {
                            StackKind::CardSpell(object) => self
                                .window
                                .cards()
                                .get(*object)
                                .is_some_and(|card| entry.cast_from_hand_of(card.owner())),
                            StackKind::SpellCopy { .. } => false,
                            _ => return false,
                        };
                        let zone_ok = match filter.cast_zone {
                            crate::program::SpellCastZoneFilter::Any => true,
                            crate::program::SpellCastZoneFilter::NotOwnersHand => !from_owners_hand,
                            crate::program::SpellCastZoneFilter::Exile => {
                                entry.cast_summary().cast_from_exile
                            }
                            crate::program::SpellCastZoneFilter::Hand => entry.cast_from_any_hand(),
                            crate::program::SpellCastZoneFilter::Graveyard => {
                                entry.cast_from_graveyard
                            }
                            crate::program::SpellCastZoneFilter::OwnLibrary => {
                                entry.cast_from_library == Some(controller)
                            }
                            crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                                crate::program::SpellCastZoneFilter::matches_zone_mask(
                                    mask,
                                    entry.cast_from_any_hand(),
                                    entry.cast_from_graveyard,
                                    entry.cast_summary().cast_from_exile,
                                    entry.cast_from_library.is_some(),
                                    entry.cast_from_command,
                                )
                            }
                            crate::program::SpellCastZoneFilter::LinkedExile => {
                                entry.cast_summary().cast_from_exile
                                    && source.id.is_some_and(|src| {
                                        entry.cast_original_object.is_some_and(|orig| {
                                            self.characteristics
                                                .linked_exiles
                                                .get(&src)
                                                .is_some_and(|list| list.contains(&orig))
                                                || self
                                                    .characteristics
                                                    .imprinted_cards
                                                    .get(&src)
                                                    .is_some_and(|list| list.contains(&orig))
                                                || self
                                                    .characteristics
                                                    .ability_donors_in_exile
                                                    .get(&src)
                                                    .is_some_and(|list| list.contains(&orig))
                                                || self.independent_exile_links.iter().any(
                                                    |((s, _), ids)| {
                                                        *s == src && ids.contains(&orig)
                                                    },
                                                )
                                        })
                                    })
                            }
                        };
                        if !zone_ok {
                            return false;
                        }
                        let target_ok = match filter.target_shape {
                            crate::program::SpellTargetShape::Any => true,
                            crate::program::SpellTargetShape::SingleTarget => {
                                entry.targets().targets().len() == 1
                            }
                            crate::program::SpellTargetShape::TargetingPlayer => {
                                entry.targets().targets().iter().any(|target| {
                                    matches!(target.choice().target, TargetRef::Player(_))
                                })
                            }
                            crate::program::SpellTargetShape::TargetingOnlyPlayer => {
                                let targets = entry.targets().targets();
                                targets.len() == 1
                                    && matches!(targets[0].choice().target, TargetRef::Player(_))
                            }
                            crate::program::SpellTargetShape::TargetingOnlySource
                            | crate::program::SpellTargetShape::TargetingEnchantedPlayer => false,
                            crate::program::SpellTargetShape::TargetingOnlyObject(obj_filter) => {
                                let excluded = BTreeSet::new();
                                let full_filter = obj_filter.to_object_filter();
                                let targets = entry.targets().targets();
                                !targets.is_empty()
                                    && targets.iter().all(|target| {
                                        matches!(
                                            target.choice().target,
                                            TargetRef::Object(obj_id)
                                                if evaluated.get(obj_id).is_some_and(|p| {
                                                    self.matches_object_filter_with_source(
                                                        full_filter,
                                                        p,
                                                        controller,
                                                        source,
                                                        &excluded,
                                                        evaluated,
                                                    )
                                                })
                                        )
                                    })
                            }
                            crate::program::SpellTargetShape::TargetingPlayerOrObject {
                                player,
                                object,
                                single_target_only,
                            } => {
                                let excluded = BTreeSet::new();
                                let full_filter = object.to_object_filter();
                                let targets = entry.targets().targets();
                                !targets.is_empty()
                                    && (!single_target_only || targets.len() == 1)
                                    && targets.iter().any(|target| match target.choice().target {
                                        TargetRef::Player(seat) => match player {
                                            crate::program::PlayerRelation::Controller => {
                                                seat == controller
                                            }
                                            crate::program::PlayerRelation::Opponent => {
                                                seat != controller
                                            }
                                            crate::program::PlayerRelation::AnyParticipant => true,
                                        },
                                        TargetRef::Object(obj_id) => {
                                            evaluated.get(obj_id).is_some_and(|p| {
                                                self.matches_object_filter_with_source(
                                                    full_filter,
                                                    p,
                                                    controller,
                                                    source,
                                                    &excluded,
                                                    evaluated,
                                                )
                                            })
                                        }
                                        TargetRef::Stack(_) => false,
                                    })
                            }
                            crate::program::SpellTargetShape::TargetingObject(obj_filter) => {
                                let excluded = BTreeSet::new();
                                let full_filter = obj_filter.to_object_filter();
                                entry.targets().targets().iter().any(|target| {
                                    matches!(
                                        target.choice().target,
                                        TargetRef::Object(obj_id)
                                            if evaluated.get(obj_id).is_some_and(|p| {
                                                self.matches_object_filter_with_source(
                                                    full_filter,
                                                    p,
                                                    controller,
                                                    source,
                                                    &excluded,
                                                    evaluated,
                                                )
                                            })
                                    )
                                })
                            }
                        };
                        if !target_ok {
                            return false;
                        }
                        if let Some(number) = filter.ordinal_this_turn
                            && self
                                .spell_cast_positions
                                .as_ref()
                                .and_then(|history| history.positions.get(&entry.id()))
                                != Some(&u64::from(number.get()))
                        {
                            return false;
                        }
                        if matches!(
                            filter.special,
                            crate::program::SpellSpecialFilter::CopyableInstruction
                        ) && !self.copyable_payload(id)
                        {
                            return false;
                        }
                        if filter.object == crate::program::ObjectFilter::any() {
                            return true;
                        }
                        let controller_ok = match filter.object {
                            crate::program::ObjectFilter::Clause(c) => match c.controller {
                                crate::program::ControllerFilter::Any => true,
                                crate::program::ControllerFilter::You => {
                                    entry.controller() == controller
                                }
                                crate::program::ControllerFilter::YourTeam => {
                                    crate::variants::are_teammates(
                                        &self.seat_teams,
                                        controller,
                                        entry.controller(),
                                    )
                                }
                                crate::program::ControllerFilter::TargetPlayersTeam => self
                                    .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                                    .is_ok_and(|target_seat| {
                                        crate::variants::are_teammates(
                                            &self.seat_teams,
                                            target_seat,
                                            entry.controller(),
                                        )
                                    }),
                                crate::program::ControllerFilter::Opponent
                                | crate::program::ControllerFilter::NotYou => {
                                    entry.controller() != controller
                                }
                                crate::program::ControllerFilter::Player(seat) => {
                                    entry.controller() == seat
                                }
                                crate::program::ControllerFilter::ActivePlayer => {
                                    entry.controller() == self.window.active_player()
                                }
                                crate::program::ControllerFilter::PlayerToLeft => self
                                    .window
                                    .seating_neighbor(controller, true)
                                    .is_some_and(|seat| entry.controller() == seat),
                                crate::program::ControllerFilter::PlayerToRight => self
                                    .window
                                    .seating_neighbor(controller, false)
                                    .is_some_and(|seat| entry.controller() == seat),
                                crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer => self
                                    .resolve_loop_player_neighbor(controller, true)
                                    .is_some_and(|seat| entry.controller() == seat),
                                crate::program::ControllerFilter::PlayerToRightOfLoopPlayer => self
                                    .resolve_loop_player_neighbor(controller, false)
                                    .is_some_and(|seat| entry.controller() == seat),
                                crate::program::ControllerFilter::NextPlayerInDirection(slot) => {
                                    self.resolve_next_player_in_direction(controller, slot)
                                        .is_some_and(|seat| entry.controller() == seat)
                                }
                                crate::program::ControllerFilter::EnchantedPlayer => self
                                    .enchanted_player_of(source.id)
                                    .is_some_and(|seat| entry.controller() == seat),
                                crate::program::ControllerFilter::OpponentOf(Some(seat)) => self
                                    .combat_rules
                                    .opponents(self.window.participants(), seat)
                                    .is_ok_and(|opponents| opponents.contains(&entry.controller())),
                                crate::program::ControllerFilter::OwnerYou
                                | crate::program::ControllerFilter::OwnerOpponent
                                | crate::program::ControllerFilter::RelatedPlayer
                                | crate::program::ControllerFilter::OpponentOf(None)
                                | crate::program::ControllerFilter::OtherOpponent
                                | crate::program::ControllerFilter::ChallengeDeck
                                | crate::program::ControllerFilter::ChallengeHeroes
                                | crate::program::ControllerFilter::TargetPlayer
                                | crate::program::ControllerFilter::TargetOpponent
                                | crate::program::ControllerFilter::DefendingPlayer
                                | crate::program::ControllerFilter::FirstTargetController => false,
                            },
                            crate::program::ObjectFilter::Either(_, _)
                            | crate::program::ObjectFilter::AnyOf { .. } => true,
                        };
                        if !controller_ok {
                            return false;
                        }
                        if !filter.object.any_clause(|clause| {
                            clause.targeted_by.is_none_or(|tb| {
                                self.stack_entry_matches_targeted_by_filter(
                                    Some(id),
                                    self.window.spell_object(entry),
                                    tb,
                                    source.id,
                                    evaluated,
                                )
                            })
                        }) {
                            return false;
                        }
                        match entry.kind() {
                            StackKind::CardSpell(object) => {
                                evaluated.get(*object).is_some_and(|card| {
                                    filter.object.matches_static_characteristics(
                                        card,
                                        &BTreeSet::new(),
                                        || Some(card.defined.mana_value.clone()),
                                    )
                                })
                            }
                            StackKind::SpellCopy { .. } => {
                                self.stack_copiable_card_types(id).is_some_and(|types| {
                                    let copy_colors =
                                        self.payloads.get(&id).and_then(|p| match p {
                                            StackPayload::Instructions(ip) => {
                                                ip.copiable_traits.as_ref().map(|t| &t.colors)
                                            }
                                            _ => None,
                                        });
                                    filter.object.any_clause(|clause| {
                                        let type_ok = (clause.any_types.is_empty()
                                            || types.iter().any(|t| clause.any_types.contains(*t)))
                                            && clause.required_types.matches_all(types)
                                            && clause.forbidden_types.matches_none(types);
                                        let color_ok = match copy_colors {
                                            Some(colors) => clause.color.matches(colors),
                                            None => {
                                                clause.color
                                                    == crate::program::ObjectColorFilter::Any
                                            }
                                        };
                                        type_ok && color_ok
                                    })
                                })
                            }
                            _ => false,
                        }
                    }),
                _ => false,
            },
            SingleTargetKind::SpellOrPermanent { spell, permanent } => match target {
                TargetRef::Stack(_) => self.legal_single_target_kind_with_source(
                    SingleTargetKind::Spell {
                        filter: spell,
                        include_abilities: false,
                    },
                    target,
                    controller,
                    source,
                    evaluated,
                ),
                TargetRef::Object(_) => self.legal_single_target_kind_with_source(
                    SingleTargetKind::Object {
                        zone: TargetZone::Battlefield,
                        filter: permanent,
                    },
                    target,
                    controller,
                    source,
                    evaluated,
                ),
                TargetRef::Player(_) => false,
            },
            SingleTargetKind::PermanentOrPlayer {
                permanent,
                opponents_only,
            } => match target {
                TargetRef::Object(_) => self.legal_single_target_kind_with_source(
                    SingleTargetKind::Object {
                        zone: TargetZone::Battlefield,
                        filter: permanent,
                    },
                    target,
                    controller,
                    source,
                    evaluated,
                ),
                TargetRef::Player(_) => self.legal_single_target_kind_with_source(
                    SingleTargetKind::Player { opponents_only },
                    target,
                    controller,
                    source,
                    evaluated,
                ),
                TargetRef::Stack(_) => false,
            },
        }
    }
    pub(super) fn validate_multi_target_constraints(
        &self,
        body: &ExecutableBody,
        targets: &[TargetRef],
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        if !body.has_multi_target_constraints() {
            return Ok(());
        }
        if targets.len() < 2 {
            return Ok(());
        }
        if body.targets_must_share_graveyard() {
            let mut required_owner: Option<SeatId> = None;
            for target in targets {
                let TargetRef::Object(id) = target else {
                    return Err(EffectError::IllegalTarget);
                };
                let Some(ObjectZone::Graveyard(owner)) =
                    self.window.cards().get(*id).map(GameObject::zone)
                else {
                    return Err(EffectError::IllegalTarget);
                };
                match required_owner {
                    None => required_owner = Some(owner),
                    Some(prev) if prev == owner => {}
                    Some(_) => return Err(EffectError::IllegalTarget),
                }
            }
        }
        if body.targets_must_differ_in_controller {
            let mut seen_controllers = BTreeSet::new();
            for target in targets {
                let TargetRef::Object(id) = target else {
                    return Err(EffectError::IllegalTarget);
                };
                let Some(ctrl) = evaluated.get(*id).and_then(|o| o.controller) else {
                    return Err(EffectError::IllegalTarget);
                };
                if !seen_controllers.insert(ctrl) {
                    return Err(EffectError::IllegalTarget);
                }
            }
        }
        if body.targets_must_share_card_type {
            let mut shared: Option<BTreeSet<CardType>> = None;
            for target in targets {
                let TargetRef::Object(id) = target else {
                    return Err(EffectError::IllegalTarget);
                };
                let Some(obj) = evaluated.get(*id) else {
                    return Err(EffectError::IllegalTarget);
                };
                let perm_types: BTreeSet<CardType> = obj
                    .current_types
                    .iter()
                    .copied()
                    .filter(|t| {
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
                    .collect();
                shared = Some(match shared {
                    None => perm_types,
                    Some(prev) => prev.intersection(&perm_types).copied().collect(),
                });
            }
            if shared.is_none_or(|s| s.is_empty()) {
                return Err(EffectError::IllegalTarget);
            }
        }
        Ok(())
    }
    /// Enumerate once against the same current view and predicate as normal targets.
    fn trigger_target_domain(
        &self,
        body: &ExecutableBody,
        controller: SeatId,
        source: Option<&crate::occurrence::SupportedAppearance>,
    ) -> Result<Vec<TargetRef>, EffectError> {
        self.trigger_target_domain_excluding(body, controller, source, None)
    }
    /// Enumerate legal targets for a triggered ability, excluding `excluding_entry` (CR 115.5).
    fn trigger_target_domain_excluding(
        &self,
        body: &ExecutableBody,
        controller: SeatId,
        source: Option<&crate::occurrence::SupportedAppearance>,
        excluding_entry: Option<StackEntryId>,
    ) -> Result<Vec<TargetRef>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let protection_source = source
            .map(|s| self.waiting_protection_source(s, &evaluated))
            .unwrap_or_default();
        let source_ctx = TargetSourceContext {
            id: source.map(|s| s.object.id()),
            names: source.map(|s| &s.current_names),
            related_player: None,
        };
        let candidates = self
            .window
            .cards()
            .iter()
            .map(|card| TargetRef::Object(card.id()))
            .chain(
                self.window
                    .participants()
                    .iter()
                    .copied()
                    .map(TargetRef::Player),
            )
            .chain(
                self.window
                    .entries()
                    .iter()
                    .filter(move |entry| Some(entry.id()) != excluding_entry)
                    .map(|entry| TargetRef::Stack(entry.id())),
            );
        Ok(candidates
            .filter(|target| {
                self.mentor_target(body, *target, source, &evaluated)
                    && !Self::protected_target(*target, &protection_source, &evaluated)
                    && self.legal_body_target_in_with_source(
                        body, *target, controller, source_ctx, &evaluated,
                    )
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect())
    }
    fn copyable_payload(&self, id: StackEntryId) -> bool {
        self.payloads
            .get(&id)
            .and_then(StackPayload::body)
            .is_some()
    }
    /// An instruction uses its already bound exact incarnation; this is not
    /// another check of the body's original target restriction.
    fn operation_available(
        &self,
        instruction: &Instruction,
        target: TargetRef,
    ) -> Result<bool, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        Ok(match instruction {
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Populate
                            | crate::toolbox::PlayerKeywordAction::Bolster(_)
                            | crate::toolbox::PlayerKeywordAction::Amass { .. }
                    ) | crate::toolbox::PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
                        | crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                ) =>
            {
                return Err(EffectError::InconsistentProgram);
            }
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnGraveyardToHand(_)
                    )
                ) || spec.as_group_sacrifice().is_some()
                    || spec.as_group_discard().is_some() =>
            {
                return Err(EffectError::InconsistentProgram);
            }
            Instruction::StackOp(spec) => {
                if spec.is_keyword_cast_or_copy_op() {
                    false
                } else if !spec.requires_stack_target() {
                    true
                } else {
                    match &spec.op {
                        crate::toolbox::StackOpKind::Copy {
                            ability_mode: true, ..
                        } => matches!(
                            target,
                            TargetRef::Stack(id) if self.window.entries().iter().any(|s| {
                                s.id() == id
                                    && !matches!(
                                        s.kind(),
                                        StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                                    )
                            })
                        ),
                        crate::toolbox::StackOpKind::Copy {
                            ability_mode: false,
                            ..
                        } => match target {
                            TargetRef::Stack(id) => {
                                self.copyable_payload(id)
                                    && self.window.entries().iter().any(|entry| {
                                        entry.id() == id
                                            && matches!(
                                                entry.kind(),
                                                StackKind::CardSpell(_)
                                                    | StackKind::SpellCopy { .. }
                                            )
                                    })
                            }
                            TargetRef::Object(_) | TargetRef::Player(_) => false,
                        },
                        crate::toolbox::StackOpKind::Counter { .. }
                        | crate::toolbox::StackOpKind::Retarget { .. }
                        | crate::toolbox::StackOpKind::RetargetAtRandom { .. }
                        | crate::toolbox::StackOpKind::GainControl => matches!(
                            target,
                            TargetRef::Stack(id) if self.window.entries().iter().any(|entry| entry.id() == id)
                        ),
                        _ => false,
                    }
                }
            }
            Instruction::ApplyContinuous(spec) => match &spec.payload {
                crate::toolbox::ContinuousPayload::DamageMultiplier { .. } => match target {
                    TargetRef::Object(card) => self
                        .window
                        .cards()
                        .get(card)
                        .is_some_and(|value| value.zone() == ObjectZone::Battlefield),
                    TargetRef::Player(_) | TargetRef::Stack(_) => false,
                },
                _ => false,
            },
            Instruction::MutateObject(spec) => match &spec.op {
                crate::toolbox::ObjectMutation::Earthbend { .. } => match target {
                    TargetRef::Object(card) => self
                        .window
                        .cards()
                        .get(card)
                        .is_some_and(|value| value.zone() == ObjectZone::Battlefield),
                    TargetRef::Player(_) | TargetRef::Stack(_) => false,
                },
                crate::toolbox::ObjectMutation::Attach(crate::toolbox::AttachOp::ToObject {
                    ability: Some(_),
                    ..
                }) => true,
                _ => false,
            },
            Instruction::DealDamage(spec) => match &spec.recipients {
                crate::toolbox::DamageTargetQuery::FromGrantingPermanent => {
                    return Err(EffectError::InconsistentProgram);
                }
                crate::toolbox::DamageTargetQuery::TargetControllersCreatures { .. } => {
                    match target {
                        TargetRef::Player(player) => self.window.participants().contains(&player),
                        TargetRef::Object(id) => self
                            .window
                            .cards()
                            .get(id)
                            .is_some_and(|o| o.zone() == ObjectZone::Battlefield),
                        TargetRef::Stack(_) => false,
                    }
                }
                crate::toolbox::DamageTargetQuery::FromPower(_) => match target {
                    TargetRef::Player(player) => self.window.participants().contains(&player),
                    TargetRef::Object(card) => evaluated
                        .get(card)
                        .and_then(ObjectCharacteristics::damage_recipient)
                        .is_some(),
                    TargetRef::Stack(_) => false,
                },
                crate::toolbox::DamageTargetQuery::CreaturePowerToOther { .. } => match target {
                    TargetRef::Object(card) => self
                        .window
                        .cards()
                        .get(card)
                        .is_some_and(|value| value.zone() == ObjectZone::Battlefield),
                    TargetRef::Player(_) | TargetRef::Stack(_) => false,
                },
                _ => false,
            },
            // The iterative driver owns these paths before target availability.
            Instruction::OptionalSequence { .. }
            | Instruction::Jump { .. }
            | Instruction::ZoneOp(_)
            | Instruction::AdjustLife(_)
            | Instruction::MutatePlayer(_)
            | Instruction::PromptChoice(_)
            | Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::RepeatLoop(_)
            | Instruction::CreateTokens { .. }
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::FixedTargetClause(_)
            | Instruction::SearchLibrary { .. }
            | Instruction::DrawCards(_) => false,
        })
    }

    fn prune_payloads(&mut self) {
        let live: BTreeSet<_> = self
            .window
            .entries()
            .iter()
            .chain(self.window.resolving())
            .map(|entry| entry.id())
            .collect();
        self.payloads.retain(|id, _| live.contains(id));
        self.uncounterable_by_colors
            .retain(|id, _| live.contains(id));
        self.update_growth_last_known(&[]);
        self.prune_aura_graveyard_returns();
    }
    fn prune_non_battlefield_state(&mut self) {
        let current: BTreeSet<_> = self
            .window
            .cards()
            .physical_objects()
            .filter(|card| card.zone() == ObjectZone::Battlefield)
            .map(|card| card.id())
            .collect();
        self.encore_attack_targets
            .retain(|object, _| current.contains(object));
        self.damage.retain(|object, _| current.contains(object));
        self.damage_half
            .retain(|object, _| current.contains(object));
        self.damage_pi.retain(|object, _| current.contains(object));
        self.half_prevention_shields
            .retain(|shield| match shield.recipient {
                DamageRecipient::Player(_) => true,
                DamageRecipient::Creature(id)
                | DamageRecipient::Planeswalker(id)
                | DamageRecipient::Battle(id) => current.contains(&id),
            });
        self.characteristics
            .ransom_paid_sources
            .retain(|id| current.contains(id));
        self.deathtouch_damage
            .retain(|object| current.contains(object));
        self.characteristics.time_counters.retain(|id, _| {
            self.window.cards().phased_out_under(*id).is_some()
                || self.window.cards().get(*id).is_some_and(|o| {
                    matches!(o.zone(), ObjectZone::Battlefield | ObjectZone::Exile)
                })
        });
        self.entry_color_choices
            .retain(|object, _| current.contains(object));
        // An ability can still refer to the entry choice of its departed source.
        // Retain that incarnation only while a waiting or stacked ability can use it.
        let waiting = self
            .triggers
            .waiting()
            .values()
            .map(|ability| ability.source.object.id());
        let stacked =
            self.window
                .entries()
                .iter()
                .filter_map(|entry| match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                });
        let referenced: BTreeSet<_> = waiting.chain(stacked).collect();
        let mut linked_counter_sources = BTreeSet::new();
        for card in self.window.cards().physical_objects() {
            if self.program_retains_counters_on_zone_change(card.id(), card.zone()) {
                linked_counter_sources.insert(card.id());
            }
        }
        if !self.characteristics.named_counters.is_empty() {
            linked_counter_sources.extend(referenced.iter().copied());
            for card in self.window.cards().physical_objects() {
                if card.zone() == ObjectZone::Exile {
                    linked_counter_sources.insert(card.id());
                }
                let Some(Program {
                    continuous:
                        Some(crate::characteristics::StaticContinuousAbility::CharacteristicDefining {
                            parts,
                            ..
                        }),
                    ..
                }) = self.copiable_program(card.id())
                else {
                    continue;
                };
                for part in &parts.0 {
                    if let crate::characteristics::DefiningPart::PowerToughness {
                        power,
                        toughness,
                    } = part
                    {
                        for expression in
                            [power, toughness].into_iter().filter_map(Option::as_deref)
                        {
                            if let crate::characteristics::NumericExpression::Counters {
                                source: Some(source),
                                ..
                            } = expression
                            {
                                linked_counter_sources.insert(*source);
                            }
                        }
                    }
                }
            }
        }
        self.characteristics.retain_battlefield(
            &current,
            &linked_counter_sources,
            self.window.cards(),
        );
        self.entry_creature_type_choices.retain(|object, _| {
            current.contains(object)
                || referenced.contains(object)
                || self
                    .window
                    .cards()
                    .get(*object)
                    .is_some_and(|c| c.zone() == ObjectZone::Stack)
        });
        self.damage_state.retain_recipients(&current);
    }

    pub(super) fn program_retains_counters_on_zone_change(
        &self,
        id: ObjectId,
        dest_zone: ObjectZone,
    ) -> bool {
        let Some(program) = self.copiable_program(id) else {
            return false;
        };
        program
            .continuous
            .iter()
            .chain(&program.additional_battlefield_abilities)
            .any(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::CountersRemainOnZoneChange {
                        exclude_hand_and_library,
                        ..
                    } if !*exclude_hand_and_library
                        || !matches!(dest_zone, ObjectZone::Hand(_) | ObjectZone::Library(_))
                )
            })
    }

    pub(super) fn cost_sacrifice_prohibited(
        &self,
        evaluated: &EvaluatedCharacteristics,
        id: ObjectId,
    ) -> bool {
        let Some(target_view) = evaluated.get(id) else {
            return false;
        };
        let excluded = BTreeSet::new();
        evaluated
            .objects
            .values()
            .filter(|o| o.zone == ObjectZone::Battlefield)
            .any(|perm| {
                let Some(perm_controller) = perm.controller else {
                    return false;
                };
                perm.printed_text
                    .continuous
                    .iter()
                    .chain(&perm.printed_text.additional_battlefield_abilities)
                    .any(|rule| {
                        if !(perm.abilities.continuous == Some(rule.id())
                            || perm
                                .abilities
                                .additional_battlefield_abilities
                                .contains(&rule.id()))
                        {
                            return false;
                        }
                        let crate::characteristics::StaticContinuousAbility::CostSacrificeRestriction {
                            filter,
                            ..
                        } = rule
                        else {
                            return false;
                        };
                        self.matches_object_filter(
                            **filter,
                            target_view,
                            perm_controller,
                            Some(perm.object),
                            &excluded,
                            evaluated,
                        )
                    })
            })
    }
}

#[cfg(test)]
mod revision_tests {
    use super::*;
    use crate::activated::SourceCost;
    #[test]
    fn failed_sba_work_never_publishes_a_loss_or_discards_its_pending_history() {
        let a = SeatId(0);
        let mut state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, SeatId(1)],
            a,
            vec![SeedCard {
                card: CardId(200),
                owner: a,
                destination: ObjectDestination::Battlefield { controller: a },
                program: Program::creature(
                    None,
                    1.into(),
                    0.into(),
                    std::collections::BTreeSet::new(),
                ),
            }],
            vec![CardId(200)],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        state = state
            .enter_turn_step(state.revision(), a, false, false)
            .unwrap()
            .into_state();
        state = state
            .draw_cards(state.revision(), a, 1.into())
            .unwrap()
            .into_state();
        state = state
            .enter_turn_step(state.revision(), a, true, false)
            .unwrap()
            .into_state();
        state.window.set_test_next_object_identity(u64::MAX);
        let before = state.clone();
        assert!(state.settle_checks(state.revision()).is_err());
        assert_eq!(state, before);
        assert!(state.failed_draws.contains(&a));
        assert!(state.state_based_losses.is_empty());
    }

    #[test]
    fn failed_draw_survives_refill_and_waits_until_resolution_finishes() {
        let a = SeatId(0);
        let b = SeatId(1);
        let mut effect = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, b],
            a,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: a,
                    destination: ObjectDestination::Hand,
                    program: Program::instant(
                        ManaCost::free(),
                        ExecutableBody::new(
                            BodyTarget::SINGLE_CREATURE,
                            vec![Instruction::DealDamage(Box::new(
                                crate::toolbox::DealDamageSpec {
                                    source: crate::toolbox::DamageSourceQuery::EntrySource,
                                    recipients: crate::toolbox::DamageTargetQuery::Targets,
                                    amount: crate::program::DamageAmountSpec::Expr(
                                        crate::program::ValueExpr::Literal(1.into()),
                                    ),
                                    exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                },
                            ))],
                        ),
                    ),
                },
                SeedCard {
                    card: CardId(2),
                    owner: a,
                    destination: ObjectDestination::Hand,
                    program: Program::creature(
                        None,
                        1.into(),
                        1.into(),
                        std::collections::BTreeSet::new(),
                    ),
                },
            ],
            vec![],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        effect = effect.settle_checks(effect.revision()).unwrap();
        let source = effect.window.cards().current_identity(CardId(1)).unwrap();
        effect.window = effect
            .window
            .record_card_spell(effect.window.revision(), a, source)
            .unwrap();
        effect.window = effect
            .window
            .finish_checks(effect.window.revision())
            .unwrap();
        effect.window = effect.window.pass(effect.window.revision(), a).unwrap();
        effect.window = effect
            .window
            .finish_checks(effect.window.revision())
            .unwrap();
        effect.window = effect.window.pass(effect.window.revision(), b).unwrap();
        let (mut drawn, journal, _) = effect
            .draw_cards(effect.revision(), a, 1.into())
            .unwrap()
            .into_parts();
        assert!(matches!(
            journal.events.as_slice(),
            [DrawEvent::EmptyLibrary { .. }]
        ));
        assert!(drawn.state_based_losses.is_empty());
        assert!(drawn.failed_draws.contains(&a));
        let refill = drawn.window.cards().current_identity(CardId(2)).unwrap();
        drawn.window = drawn
            .window
            .record_resolution_move(
                drawn.window.revision(),
                refill,
                ObjectDestination::LibraryTop,
            )
            .unwrap();
        assert_eq!(drawn.window.cards().library(a).len(), 1);
        assert!(drawn.state_based_losses.is_empty());
        let copy = drawn.clone();
        assert!(copy.failed_draws.contains(&a));
        let entry = drawn.window.resolving().unwrap().id();
        drawn.window = drawn
            .window
            .finish_resolution(
                drawn.window.revision(),
                entry,
                Some(ObjectDestination::Graveyard),
            )
            .unwrap();
        let checked = drawn.settle_checks(drawn.revision()).unwrap();
        assert!(checked.failed_draws.is_empty());
        assert!(checked.state_based_losses.contains(&a));
        assert!(!matches!(
            checked.window.phase(),
            WindowPhase::Priority(PriorityPhase::Ready { .. })
        ));
    }

    #[test]
    fn pending_choice_rejects_drawing_and_keeps_paid_state() {
        let state = color_window();
        let source = state.window.cards().current_identity(CardId(1)).unwrap();
        let (state, ManaActivationResult::Pending { .. }, _) = state
            .begin_mana_activation(
                state.revision(),
                SeatId(0),
                source,
                crate::mana::ManaAbilityRef::Printed(ManaAbilityId(7)),
            )
            .unwrap()
            .into_parts()
        else {
            panic!("expected actual color choice");
        };
        let before = state.clone();
        assert_eq!(
            state.draw_cards(state.revision(), SeatId(0), 1.into()),
            Err(EffectError::WrongPhase)
        );
        assert_eq!(state, before);
    }

    #[test]
    fn untap_work_defers_supported_state_checks_until_upkeep_priority() {
        let a = SeatId(0);
        let zero = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, SeatId(1)],
            a,
            vec![SeedCard {
                card: CardId(777),
                owner: a,
                destination: ObjectDestination::Battlefield { controller: a },
                program: Program::creature(
                    None,
                    1.into(),
                    0.into(),
                    std::collections::BTreeSet::new(),
                ),
            }],
            vec![CardId(777)],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        let work = zero
            .enter_turn_step(zero.revision(), a, false, false)
            .unwrap()
            .into_state();
        let original = work.window.cards().current_identity(CardId(777)).unwrap();
        assert_eq!(
            work.window.cards().get(original).unwrap().zone(),
            ObjectZone::Battlefield
        );
        assert!(matches!(
            work.settle_checks(work.revision()),
            Err(EffectError::WrongPhase)
        ));
        let untapped = work.untap_turn(work.revision()).unwrap().into_state();
        assert_eq!(
            untapped.window.cards().current_identity(CardId(777)),
            Some(original)
        );
        assert_eq!(untapped.window.phase(), WindowPhase::TurnWork);
        let upkeep = untapped
            .enter_turn_step(untapped.revision(), a, true, true)
            .unwrap()
            .into_state();
        let checked = upkeep.settle_checks(upkeep.revision()).unwrap();
        assert_eq!(checked.window.cards().get(original), None);
        let current = checked
            .window
            .cards()
            .current_identity(CardId(777))
            .unwrap();
        assert_eq!(
            checked.window.cards().get(current).unwrap().zone(),
            ObjectZone::Graveyard(a)
        );
    }

    #[test]
    fn lifecycle_cannot_bypass_a_paid_mana_choice() {
        let state = color_window();
        let source = state.window.cards().current_identity(CardId(1)).unwrap();
        let (pending, ManaActivationResult::Pending { .. }, _) = state
            .begin_mana_activation(
                state.revision(),
                SeatId(0),
                source,
                crate::mana::ManaAbilityRef::Printed(ManaAbilityId(7)),
            )
            .unwrap()
            .into_parts()
        else {
            panic!("expected owned color work");
        };
        let before = pending.clone();
        assert_eq!(
            pending.enter_turn_step(pending.revision(), SeatId(1), true, true),
            Err(EffectError::WrongPhase)
        );
        assert_eq!(
            pending.untap_turn(pending.revision()),
            Err(EffectError::WrongPhase)
        );
        assert_eq!(
            pending.begin_cleanup(
                pending.revision(),
                &TurnScheduler::new(
                    crate::turn::TurnStart {
                        number: 1,
                        step: crate::turn::Step::Cleanup
                    },
                    false
                )
                .unwrap()
            ),
            Err(EffectError::WrongPhase)
        );
        assert_eq!(pending, before);
    }
    fn activation_window(source_cost: SourceCost) -> EffectWindow {
        let a = SeatId(0);
        let b = SeatId(1);
        let state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, b],
            a,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: b,
                    destination: ObjectDestination::Battlefield { controller: a },
                    program: Program::artifact(
                        None,
                        vec![ActivatedAbility {
                            id: ActivatedAbilityId(7),
                            mana_cost: ManaCost::one(ManaType::Red),
                            source_cost,
                            body: ExecutableBody::new(
                                BodyTarget::SINGLE_CREATURE,
                                vec![Instruction::DealDamage(Box::new(
                                    crate::toolbox::DealDamageSpec {
                                        source: crate::toolbox::DamageSourceQuery::EntrySource,
                                        recipients: crate::toolbox::DamageTargetQuery::Targets,
                                        amount: crate::program::DamageAmountSpec::Expr(
                                            crate::program::ValueExpr::Literal(1.into()),
                                        ),
                                        exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                    },
                                ))],
                            ),
                        }],
                    ),
                },
                SeedCard {
                    card: CardId(2),
                    owner: b,
                    destination: ObjectDestination::Battlefield { controller: b },
                    program: Program::creature(
                        None,
                        3.into(),
                        5.into(),
                        std::collections::BTreeSet::new(),
                    ),
                },
            ],
            vec![CardId(1), CardId(2)],
            vec![
                FloatingMana {
                    player: a,
                    mana_type: ManaType::Red,
                    amount: 7.into(),
                },
                FloatingMana {
                    player: b,
                    mana_type: ManaType::Blue,
                    amount: 11.into(),
                },
            ],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        state.settle_checks(state.revision()).unwrap()
    }
    #[test]
    fn activated_cost_failures_preserve_nonzero_resources_and_no_entry_or_snapshot_escapes() {
        for cost in [SourceCost::Tap, SourceCost::Sacrifice] {
            for fault in 0..6 {
                let mut state = activation_window(cost);
                let source = state.window.cards().current_identity(CardId(1)).unwrap();
                let target =
                    TargetRef::Object(state.window.cards().current_identity(CardId(2)).unwrap());
                let error = match fault {
                    0 => {
                        state.revision = u64::MAX;
                        StackWindowError::RevisionExhausted
                    }
                    1 => {
                        state.window.set_test_revision(u64::MAX);
                        StackWindowError::RevisionExhausted
                    }
                    2 => {
                        state.window.set_test_priority_revision(u64::MAX);
                        StackWindowError::Priority(
                            crate::priority::PriorityError::RevisionExhausted,
                        )
                    }
                    3 => {
                        state.window.set_test_object_revision(u64::MAX);
                        StackWindowError::Objects(
                            crate::object_identity::ObjectIdentityError::RevisionExhausted,
                        )
                    }
                    4 => {
                        state.window.set_test_next_entry(u64::MAX);
                        StackWindowError::EntryIdentityExhausted
                    }
                    _ => {
                        state.window.set_test_next_object_identity(u64::MAX);
                        StackWindowError::Objects(
                            crate::object_identity::ObjectIdentityError::IdentityExhausted,
                        )
                    }
                };
                let before = state.clone();
                let result = state.activate_ability(
                    state.revision(),
                    SeatId(0),
                    source,
                    ActivatedAbilityId(7),
                    target,
                    None,
                );
                if fault == 5 && cost == SourceCost::Tap {
                    let accepted = result.unwrap();
                    assert_eq!(accepted.result().activation.resulting_source, source);
                    assert_eq!(accepted.state().mana(SeatId(0), ManaType::Red), 6.into());
                } else {
                    assert_eq!(result, Err(EffectError::Window(error)));
                }
                assert_eq!(state, before);
                assert_eq!(
                    state.window.cards().get(source).unwrap().tapped(),
                    Some(false)
                );
                assert!(state.payloads.is_empty());
                assert!(state.window.entries().is_empty());
                assert_eq!(state.mana(SeatId(0), ManaType::Red), 7.into());
                assert_eq!(state.mana(SeatId(1), ManaType::Blue), 11.into());
            }
        }
    }
    #[test]
    fn activated_target_capture_failure_keeps_source_and_resources() {
        for cost in [SourceCost::Tap, SourceCost::Sacrifice] {
            let state = activation_window(cost);
            let source = state.window.cards().current_identity(CardId(1)).unwrap();
            let target =
                TargetRef::Object(state.window.cards().current_identity(CardId(2)).unwrap());
            let before = state.clone();
            let result = state.window.record_paid_targeted_activation(
                state.window.revision(),
                SeatId(0),
                source,
                cost,
                vec![TargetClause {
                    id: TargetClauseId(0),
                    minimum: 1,
                    maximum: 1,
                }],
                vec![TargetChoice {
                    id: TargetId(0),
                    clause: TargetClauseId(1),
                    target,
                }],
            );
            assert!(matches!(result, Err(StackWindowError::Targets(_))));
            assert_eq!(state, before);
            assert_eq!(
                state.window.cards().get(source).unwrap().tapped(),
                Some(false)
            );
            assert!(state.payloads.is_empty());
            assert_eq!(state.mana(SeatId(0), ManaType::Red), 7.into());
            assert_eq!(state.mana(SeatId(1), ManaType::Blue), 11.into());
        }
    }
    fn color_window() -> EffectWindow {
        let a = SeatId(0);
        let b = SeatId(1);
        let ability = ManaAbility {
            id: ManaAbilityId(7),
            output: ManaOutput::ChooseColor {
                amount: 3.into(),
                colors: BTreeSet::from([ManaType::Red, ManaType::Green]),
            },
        };
        let state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, b],
            a,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: b,
                    destination: ObjectDestination::Battlefield { controller: a },
                    program: Program::land(
                        std::collections::BTreeSet::new(),
                        vec![ability.clone()],
                    ),
                },
                SeedCard {
                    card: CardId(2),
                    owner: a,
                    destination: ObjectDestination::Battlefield { controller: b },
                    program: Program::land(std::collections::BTreeSet::new(), vec![ability]),
                },
            ],
            vec![CardId(1), CardId(2)],
            vec![
                FloatingMana {
                    player: a,
                    mana_type: ManaType::Red,
                    amount: 5.into(),
                },
                FloatingMana {
                    player: b,
                    mana_type: ManaType::Blue,
                    amount: 11.into(),
                },
            ],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        state.settle_checks(state.revision()).unwrap()
    }
    fn paid_color() -> (EffectWindow, ManaColorChoice) {
        let initial = color_window();
        let source = initial.window.cards().current_identity(CardId(1)).unwrap();
        let (state, ManaActivationResult::Pending { frame }, _) = initial
            .begin_mana_activation(
                initial.revision(),
                SeatId(0),
                source,
                crate::mana::ManaAbilityRef::Printed(ManaAbilityId(7)),
            )
            .unwrap()
            .into_parts()
        else {
            panic!("expected color choice")
        };
        (state, frame)
    }
    #[test]
    fn color_begin_revision_failures_preserve_unpaid_nonzero_state() {
        for fault in 0..4 {
            let mut state = color_window();
            let source = state.window.cards().current_identity(CardId(1)).unwrap();
            let error = match fault {
                0 => {
                    state.revision = u64::MAX;
                    StackWindowError::RevisionExhausted
                }
                1 => {
                    state.window.set_test_revision(u64::MAX);
                    StackWindowError::RevisionExhausted
                }
                2 => {
                    state.window.set_test_priority_revision(u64::MAX);
                    StackWindowError::Priority(crate::priority::PriorityError::RevisionExhausted)
                }
                _ => {
                    state.window.set_test_object_revision(u64::MAX);
                    StackWindowError::Objects(
                        crate::object_identity::ObjectIdentityError::RevisionExhausted,
                    )
                }
            };
            let before = state.clone();
            assert_eq!(
                state.begin_mana_activation(
                    state.revision(),
                    SeatId(0),
                    source,
                    crate::mana::ManaAbilityRef::Printed(ManaAbilityId(7))
                ),
                Err(EffectError::Window(error))
            );
            assert_eq!(state, before);
            assert_eq!(
                state.window.cards().get(source).unwrap().tapped(),
                Some(false)
            );
            assert_eq!(state.mana(SeatId(0), ManaType::Red), 5.into());
            assert_eq!(state.mana(SeatId(1), ManaType::Blue), 11.into());
        }
    }
    #[test]
    fn color_begin_and_reply_require_no_card_or_stack_identity_allocation() {
        let mut state = color_window();
        let source = state.window.cards().current_identity(CardId(1)).unwrap();
        state.window.set_test_next_entry(u64::MAX);
        state.window.set_test_next_object_identity(u64::MAX);
        let before = state.clone();
        let (paid, ManaActivationResult::Pending { frame }, _) = state
            .begin_mana_activation(
                state.revision(),
                SeatId(0),
                source,
                crate::mana::ManaAbilityRef::Printed(ManaAbilityId(7)),
            )
            .unwrap()
            .into_parts()
        else {
            panic!("expected choice")
        };
        assert_eq!(state, before);
        assert_eq!(paid.mana(SeatId(0), ManaType::Green), 0.into());
        assert_eq!(
            paid.window.cards().get(source).unwrap().tapped(),
            Some(true)
        );
        assert!(paid.window.entries().is_empty());
        let complete = paid
            .resume_mana_color(paid.revision(), &frame, SeatId(0), ManaType::Green)
            .unwrap();
        assert_eq!(complete.result().source, source);
        assert_eq!(complete.state().mana(SeatId(0), ManaType::Green), 3.into());
        assert_eq!(complete.state().mana(SeatId(1), ManaType::Blue), 11.into());
        assert!(complete.state().window.entries().is_empty());
    }
    #[test]
    fn color_token_mutations_cannot_replace_paid_work_or_credit() {
        let (state, frame) = paid_color();
        let other = state.window.cards().current_identity(CardId(2)).unwrap();
        for field in 0..6 {
            let mut changed = frame.clone();
            match field {
                0 => changed.revision += 1,
                1 => changed.source = other,
                2 => changed.ability = crate::mana::ManaAbilityRef::Printed(ManaAbilityId(8)),
                3 => changed.chooser = SeatId(1),
                4 => changed.amount = 4.into(),
                _ => changed.colors.clear(),
            }
            let before = state.clone();
            assert_eq!(
                state.resume_mana_color(state.revision(), &changed, SeatId(0), ManaType::Red),
                Err(EffectError::WrongManaColorFrame)
            );
            assert_eq!(state, before);
            assert_eq!(
                state.window.cards().get(frame.source()).unwrap().tapped(),
                Some(true)
            );
            assert_eq!(state.mana(SeatId(0), ManaType::Red), 5.into());
            assert_eq!(state.mana(SeatId(1), ManaType::Blue), 11.into());
        }
    }
    #[test]
    fn color_resume_revision_exhaustion_preserves_paid_nonzero_state() {
        let (mut state, _) = paid_color();
        let frame = state.set_test_mana_revision(u64::MAX);
        let before = state.clone();
        assert_eq!(
            state.resume_mana_color(u64::MAX, &frame, SeatId(0), ManaType::Red),
            Err(EffectError::Window(StackWindowError::RevisionExhausted))
        );
        assert_eq!(state, before);
        assert_eq!(
            state.window.cards().get(frame.source()).unwrap().tapped(),
            Some(true)
        );
        assert_eq!(state.mana(SeatId(0), ManaType::Red), 5.into());
        assert_eq!(state.mana(SeatId(1), ManaType::Blue), 11.into());
    }
    #[test]
    fn mana_activation_operational_failures_and_no_stack_allocation() {
        let a = SeatId(0);
        let b = SeatId(1);
        let initial = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, b],
            a,
            vec![SeedCard {
                card: CardId(1),
                owner: b,
                destination: ObjectDestination::Battlefield { controller: a },
                program: Program::land(
                    std::collections::BTreeSet::new(),
                    vec![ManaAbility {
                        id: ManaAbilityId(4),
                        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 3.into())])),
                    }],
                ),
            }],
            vec![CardId(1)],
            vec![
                FloatingMana {
                    player: a,
                    mana_type: ManaType::Green,
                    amount: 7.into(),
                },
                FloatingMana {
                    player: b,
                    mana_type: ManaType::Blue,
                    amount: 11.into(),
                },
            ],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        let initial = initial.settle_checks(initial.revision()).unwrap();
        let source = initial.window.cards().current_identity(CardId(1)).unwrap();
        for fault in 0..4 {
            let mut state = initial.clone();
            let expected = match fault {
                0 => {
                    state.revision = u64::MAX;
                    EffectError::Window(StackWindowError::RevisionExhausted)
                }
                1 => {
                    state.window.set_test_revision(u64::MAX);
                    EffectError::Window(StackWindowError::RevisionExhausted)
                }
                2 => {
                    state.window.set_test_object_revision(u64::MAX);
                    EffectError::Window(StackWindowError::Objects(
                        crate::object_identity::ObjectIdentityError::RevisionExhausted,
                    ))
                }
                _ => {
                    state.window.set_test_priority_revision(u64::MAX);
                    EffectError::Window(StackWindowError::Priority(
                        crate::priority::PriorityError::RevisionExhausted,
                    ))
                }
            };
            let before = state.clone();
            assert_eq!(
                state.activate_mana(
                    state.revision(),
                    a,
                    source,
                    crate::mana::ManaAbilityRef::Printed(ManaAbilityId(4))
                ),
                Err(expected)
            );
            assert_eq!(state, before);
            assert_eq!(state.mana(a, ManaType::Green), 7.into());
            assert_eq!(state.mana(b, ManaType::Blue), 11.into());
            assert_eq!(
                state.window.cards().get(source).unwrap().tapped(),
                Some(false)
            );
        }
        let mut state = initial;
        state.window.set_test_next_entry(u64::MAX);
        let activated = state
            .activate_mana(
                state.revision(),
                a,
                source,
                crate::mana::ManaAbilityRef::Printed(ManaAbilityId(4)),
            )
            .unwrap();
        assert_eq!(activated.state().mana(a, ManaType::Green), 10.into());
        assert_eq!(
            activated
                .state()
                .window
                .cards()
                .get(source)
                .unwrap()
                .tapped(),
            Some(true)
        );
        assert_eq!(activated.result().source, source);
        assert!(activated.state().window.entries().is_empty());
        assert_eq!(state.mana(a, ManaType::Green), 7.into());
    }
    #[test]
    fn paid_cast_operational_failures_preserve_nonzero_pools_and_source() {
        let a = SeatId(0);
        let b = SeatId(1);
        let mut state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, b],
            a,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: a,
                    destination: ObjectDestination::Hand,
                    program: Program::instant(
                        ManaCost::one(ManaType::Red),
                        ExecutableBody::new(
                            BodyTarget::SINGLE_CREATURE,
                            vec![Instruction::DealDamage(Box::new(
                                crate::toolbox::DealDamageSpec {
                                    source: crate::toolbox::DamageSourceQuery::EntrySource,
                                    recipients: crate::toolbox::DamageTargetQuery::Targets,
                                    amount: crate::program::DamageAmountSpec::Expr(
                                        crate::program::ValueExpr::Literal(1.into()),
                                    ),
                                    exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                },
                            ))],
                        ),
                    ),
                },
                SeedCard {
                    card: CardId(2),
                    owner: b,
                    destination: ObjectDestination::Battlefield { controller: b },
                    program: Program::creature(
                        None,
                        1.into(),
                        10.into(),
                        std::collections::BTreeSet::new(),
                    ),
                },
            ],
            vec![CardId(2)],
            vec![
                FloatingMana {
                    player: a,
                    mana_type: ManaType::Red,
                    amount: 2.into(),
                },
                FloatingMana {
                    player: b,
                    mana_type: ManaType::Red,
                    amount: 99.into(),
                },
            ],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        state = state.settle_checks(state.revision()).unwrap();
        let spell = state.window.cards().current_identity(CardId(1)).unwrap();
        let target = TargetRef::Object(state.window.cards().current_identity(CardId(2)).unwrap());
        state.revision = u64::MAX;
        let saved = state.clone();
        assert_eq!(
            state.cast_with_payment(state.revision(), a, spell, target, None),
            Err(EffectError::Window(StackWindowError::RevisionExhausted))
        );
        assert_eq!(state, saved);
        state.revision = 1;
        state.window.set_test_revision(u64::MAX);
        let saved = state.clone();
        // Exact payment validates before the child window fails to allocate its successor.
        assert_eq!(
            state.cast_with_payment(state.revision(), a, spell, target, None),
            Err(EffectError::Window(StackWindowError::RevisionExhausted))
        );
        assert_eq!(state, saved);
        assert_eq!(state.mana(a, ManaType::Red), 2.into());
        assert_eq!(state.mana(b, ManaType::Red), 99.into());
        state.window.set_test_revision(1);
        state.window.set_test_next_entry(u64::MAX);
        let saved = state.clone();
        assert_eq!(
            state.cast_with_payment(state.revision(), a, spell, target, None),
            Err(EffectError::Window(
                StackWindowError::EntryIdentityExhausted
            ))
        );
        assert_eq!(state, saved);
        assert_eq!(state.mana(a, ManaType::Red), 2.into());
        assert_eq!(
            state.window.cards().get(spell).unwrap().zone(),
            ObjectZone::Hand(a)
        );
    }
    #[test]
    fn instruction_index_alone_cannot_redirect_a_copy_continuation() {
        use crate::game::{GameCommand, GameContext, GameId, GameInput, GameState};
        let a = SeatId(0);
        let b = SeatId(1);
        let instant = |card, owner, instructions, body_target| SeedCard {
            card: CardId(card),
            owner,
            destination: ObjectDestination::Hand,
            program: Program::instant(
                ManaCost::one(ManaType::Blue),
                ExecutableBody::new(body_target, instructions),
            ),
        };
        let mut game = GameState::initialize(
            GameId(30),
            GameContext::new(
                "test".into(),
                "qualification-synthetic".into(),
                "cards".into(),
                "programs".into(),
                "profile".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            GameSeed::with_uniform_life(
                vec![a, b],
                a,
                vec![
                    instant(
                        1,
                        a,
                        vec![Instruction::DealDamage(Box::new(
                            crate::toolbox::DealDamageSpec {
                                source: crate::toolbox::DamageSourceQuery::EntrySource,
                                recipients: crate::toolbox::DamageTargetQuery::Targets,
                                amount: crate::program::DamageAmountSpec::Expr(
                                    crate::program::ValueExpr::Literal(1.into()),
                                ),
                                exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                            },
                        ))],
                        BodyTarget::SINGLE_CREATURE,
                    ),
                    instant(
                        2,
                        b,
                        vec![
                            Instruction::StackOp(Box::new(
                                crate::toolbox::StackOpSpec::copy_targeted_spell(),
                            )),
                            Instruction::StackOp(Box::new(
                                crate::toolbox::StackOpSpec::copy_targeted_spell(),
                            )),
                        ],
                        BodyTarget::single_spell(SpellFilter::copyable_instruction()),
                    ),
                    SeedCard {
                        card: CardId(3),
                        owner: b,
                        destination: ObjectDestination::Battlefield { controller: b },
                        program: Program::creature(
                            None,
                            1.into(),
                            10.into(),
                            std::collections::BTreeSet::new(),
                        ),
                    },
                ],
                vec![CardId(3)],
                vec![
                    FloatingMana {
                        player: a,
                        mana_type: ManaType::Blue,
                        amount: 1.into(),
                    },
                    FloatingMana {
                        player: b,
                        mana_type: ManaType::Blue,
                        amount: 1.into(),
                    },
                ],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            ),
        )
        .unwrap()
        .into_state();
        let target = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(3))
            .unwrap();
        let spell = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .unwrap();
        for (actor, command) in [
            (
                a,
                GameCommand::Cast {
                    spell,
                    target: TargetRef::Object(target),
                },
            ),
            (a, GameCommand::Pass),
        ] {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command,
                })
                .unwrap()
                .into_state();
        }
        let original = game.execution().window().entries()[0].id();
        let spell = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(2))
            .unwrap();
        for (actor, command) in [
            (
                b,
                GameCommand::Cast {
                    spell,
                    target: TargetRef::Stack(original),
                },
            ),
            (b, GameCommand::Pass),
            (a, GameCommand::Pass),
        ] {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command,
                })
                .unwrap()
                .into_state();
        }
        let crate::game::RuleFrame::CopyTargets(frame) = game.pending_decision().unwrap().frame()
        else {
            panic!("copy choice required");
        };
        let mut wrong = frame.clone();
        wrong.instruction = 1;
        let state = game.execution();
        let saved = state.clone();
        assert_eq!(
            state.resume_rule(
                state.revision(),
                &EffectDecision::CopyTargets(wrong),
                b,
                DecisionReply::CopyTargets(CopyTargetChoice::Retain),
                None,
            ),
            Err(EffectError::WrongResolutionFrame)
        );
        assert_eq!(state, &saved);
        assert_eq!(frame.instruction_index(), 0);
    }
    #[test]
    fn executor_revision_exhaustion_is_checked_without_mutating_child_or_resources() {
        let a = SeatId(0);
        let mut state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, SeatId(1)],
            a,
            vec![],
            vec![],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        state = state.settle_checks(state.revision()).unwrap();
        state.revision = u64::MAX;
        let saved = state.clone();
        assert_eq!(
            state.pass(u64::MAX, a),
            Err(EffectError::Window(StackWindowError::RevisionExhausted))
        );
        assert_eq!(state, saved);
        assert_eq!(
            state.pass(0, a),
            Err(EffectError::Window(StackWindowError::StaleRevision))
        );
        assert_eq!(state, saved);
    }
}

#[cfg(test)]
mod setup_life_tests {
    use super::*;
    use crate::object_identity::ObjectIdentityError;

    #[test]
    fn late_creature_check_failure_does_not_publish_collected_life_losses() {
        let a = SeatId(0);
        let mut state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, SeatId(1)],
            a,
            vec![SeedCard {
                card: CardId(901),
                owner: a,
                destination: ObjectDestination::Battlefield { controller: a },
                program: Program::creature(
                    None,
                    1.into(),
                    0.into(),
                    std::collections::BTreeSet::new(),
                ),
            }],
            vec![CardId(901)],
            vec![],
            0.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        for identity in [false, true] {
            if identity {
                state.window.set_test_next_object_identity(u64::MAX);
            } else {
                state.window.set_test_object_revision(u64::MAX);
            }
            let before = state.clone();
            assert_eq!(
                state.settle_checks(state.revision()),
                Err(EffectError::Window(StackWindowError::Objects(
                    if identity {
                        ObjectIdentityError::IdentityExhausted
                    } else {
                        ObjectIdentityError::RevisionExhausted
                    }
                )))
            );
            assert_eq!(state, before);
            assert!(state.state_based_losses().is_empty());
            state.window.set_test_object_revision(1);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct TargetSourceContext<'a> {
    pub(super) id: Option<ObjectId>,
    pub(super) names: Option<&'a spellwake_contracts::names::ObjectNames>,
    pub(super) related_player: Option<SeatId>,
}

const fn same_name_ability_target() -> BodyTarget {
    BodyTarget::filtered_permanent(
        crate::program::ObjectFilter::creature().sharing_name_with_source(),
    )
}
