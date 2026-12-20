//! Native game-scoped input boundary over the restricted executor.
//!
//! Candidates are owned values, not durable commits. This module supplies no auth,
//! clocks, wire/checkpoint codec, seat projection, replay or general Magic engine.
#[cfg(test)]
mod cast_reference_tests;
#[cfg(test)]
pub(crate) mod private_qualification;
#[cfg(test)]
mod related_player_fault_qualification;
#[cfg(test)]
mod token_fault_tests;
use crate::checks::{CheckBoundary, CheckDecision, CheckJournal};
#[cfg(test)]
use crate::combat::CombatRules;
use crate::combat::{CombatAssignmentRecord, CombatDecision, CombatDeclarationRecord};
use crate::effects::{ManaActivationResult, RuleResult};
#[cfg(test)]
use crate::mana::ManaAbilityId;
use crate::occurrence::{
    DrawOrigin, OpeningMovePhase, OpeningShufflePhase, RulesJournal, RulesTransition, TriggerOrder,
    TriggerTargetChoice,
};
#[cfg(test)]
use crate::program::{BodyTarget, ExecutableBody, SpellFilter};
use crate::setup::GameSeed;
#[cfg(test)]
mod action_tests;
mod attack_mana;
#[cfg(test)]
mod characteristics_remaining_tests;
#[cfg(test)]
mod characteristics_tests;
#[cfg(test)]
mod cleanup_tests;
#[cfg(test)]
mod commander_identity_tests;
pub use attack_mana::{AttackManaChoice, AttackManaId};
mod conclusion;
mod counter_replacement;
mod facts;
pub use conclusion::{GameConclusion, GameConclusionCause, WinCause};
#[cfg(test)]
mod concession_tests;
#[cfg(test)]
mod lifecycle_tests;
mod opening_flow;
use facts::TransitionFacts;
#[cfg(test)]
mod legend_tests;
#[cfg(test)]
mod permanent_tests;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod shared_damage_tests;
#[cfg(test)]
mod world_history_tests;
use crate::actions::{LandPlayRecord, PermanentEntryRecord, TimingError};
use crate::activated::{AbilityActivationRecord, ActivatedAbilityId};
use crate::{
    damage::{DamageJournal, DamageOrigin},
    draw::{DrawJournal, GameOutcome},
    effects::{
        CopyResolution, DamageDecision, EffectDecision, EffectError, EffectWindow,
        ManaActivationProgress, ManaColorChoice, RuleCompletion, RuleProgress,
    },
    mana::{ManaPayment, ManaPaymentRecord, ManaProductionRecord},
    object_identity::{ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{
        PriorityCompleted, Step, TurnError, TurnPosition, TurnScheduler, TurnStage, TurnStart,
        TurnWork, WorkCompleted,
    },
};
#[cfg(test)]
use crate::{effects::SeedCard, mana::FloatingMana};
use crate::{
    opening::{
        HAND_SIZE, MulliganChoice, OpeningDecision, OpeningError, OpeningStage, OpeningState,
    },
    shuffle::{EntropyError, EntropyTape, ShuffleRecord},
};
use std::collections::{BTreeMap, BTreeSet};

/// Host-supplied identity; numeric object/seat identities remain local to this game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameId(pub u128);

/// Format-specific command-zone parameters (deck size, base starting life, lethal commander damage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandZoneRules {
    pub deck_size: usize,
    pub starting_life: i64,
    pub commander_damage_threshold: Option<i64>,
}

impl CommandZoneRules {
    #[must_use]
    pub const fn commander() -> Self {
        Self {
            deck_size: 100,
            starting_life: 40,
            commander_damage_threshold: Some(21),
        }
    }

    #[must_use]
    pub const fn predh() -> Self {
        Self::commander()
    }

    #[must_use]
    pub const fn pauper_commander() -> Self {
        Self {
            deck_size: 100,
            starting_life: 30,
            commander_damage_threshold: Some(16),
        }
    }

    #[must_use]
    pub const fn oathbreaker() -> Self {
        Self {
            deck_size: 60,
            starting_life: 20,
            commander_damage_threshold: None,
        }
    }

    #[must_use]
    pub const fn duel_commander() -> Self {
        Self {
            deck_size: 100,
            starting_life: 20,
            commander_damage_threshold: None,
        }
    }

    #[must_use]
    pub const fn tiny_leaders_reborn() -> Self {
        Self {
            deck_size: 50,
            starting_life: 25,
            commander_damage_threshold: None,
        }
    }

    #[must_use]
    pub fn for_format_key(key: &str) -> Option<Self> {
        match key {
            "commander" => Some(Self::commander()),
            "predh" => Some(Self::predh()),
            "paupercommander" => Some(Self::pauper_commander()),
            "oathbreaker" => Some(Self::oathbreaker()),
            "duel" => Some(Self::duel_commander()),
            "tlr" => Some(Self::tiny_leaders_reborn()),
            _ => None,
        }
    }

    /// Scale base format starting life for team/asymmetric table variants.
    #[must_use]
    pub const fn variant_starting_life(base: i64, variant: crate::variants::TableVariant) -> i64 {
        use crate::variants::TableVariant;
        match variant {
            TableVariant::TwoHeadedGiant => match base {
                40 => 60,
                30 => 45,
                25 => 40,
                20 => 30,
                other => other + other / 2,
            },
            TableVariant::ThreeHeadedGiant => match base {
                40 => 90,
                30 => 60,
                25 => 55,
                20 => 45,
                other => other * 2,
            },
            TableVariant::Archenemy => match base {
                40 => 60,
                30 => 45,
                25 => 40,
                20 => 40,
                other => other + other / 2,
            },
            _ => base,
        }
    }
}

/// Owned immutable source identities. Constructors validate shape, not source truth
/// or all-card qualification; the enclosing publisher must establish those claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameContext {
    release: String,
    rules: String,
    catalogue: String,
    programs: String,
    profile: String,
    creature_vocabulary: spellwake_contracts::creature_types::CreatureVocabularyId,
    name_rules: spellwake_contracts::names::NameRulesId,
}
impl GameContext {
    pub fn new(
        release: String,
        rules: String,
        catalogue: String,
        programs: String,
        profile: String,
        creature_vocabulary: spellwake_contracts::creature_types::CreatureVocabularyId,
        name_rules: spellwake_contracts::names::NameRulesId,
    ) -> Result<Self, GameError> {
        if [&release, &rules, &catalogue, &programs, &profile]
            .iter()
            .any(|value| value.trim().is_empty() || value.trim() != value.as_str())
        {
            return Err(GameError::InvalidContext);
        }
        Ok(Self {
            release,
            rules,
            catalogue,
            programs,
            profile,
            creature_vocabulary,
            name_rules,
        })
    }
    pub fn release(&self) -> &str {
        &self.release
    }
    pub fn rules(&self) -> &str {
        &self.rules
    }
    pub fn catalogue(&self) -> &str {
        &self.catalogue
    }
    pub fn programs(&self) -> &str {
        &self.programs
    }
    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn creature_vocabulary_id(
        &self,
    ) -> spellwake_contracts::creature_types::CreatureVocabularyId {
        self.creature_vocabulary
    }
    pub fn name_rules_id(&self) -> spellwake_contracts::names::NameRulesId {
        self.name_rules
    }
}

/// Exact expected input basis. External accepted-input revision is distinct from
/// the private executor's counters, which can advance several times per input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameBasis {
    pub game: GameId,
    pub context: GameContext,
    pub epoch: u64,
    pub revision: u64,
}

/// Decision identity local to its complete game/context/epoch/revision basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecisionId(pub u64);

/// One canonical native frame/reply vocabulary shared with the executor.
pub use crate::effects::DecisionReply;
/// Game-level choice vocabulary; mana abilities have no stack-resolution frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleFrame {
    Mutation(crate::effects::MutationFrame),
    CounterReplacement(crate::effects::CounterReplacementChoice),
    CastRecovery(crate::effects::CastRecoveryFrame),
    LinkedAuraChoice(crate::effects::LinkedAuraChoiceFrame),
    LinkedReturnOrder(crate::effects::LinkedReturnOrderFrame),
    EntryChoice(crate::effects::EntryChoiceFrame),
    TokenEntryChoice(crate::token::TokenEntryChoiceFrame),
    TokenAuraChoice(crate::token::TokenAuraChoiceFrame),
    /// Privileged native precommit replacement request.
    ZoneReplacement(crate::effects::ZoneReplacementFrame),
    /// Privileged genuine library partition; not a production seat-safe view.
    LibraryTop(crate::effects::LibraryTopFrame),
    /// The executor's exact affected-player selection, under this root's authority.
    ResolutionSelect(crate::effects::ResolutionSelectionFrame),
    /// The executor's complete physical owner order, after all selections.
    ResolutionGraveyardOrder(crate::effects::ResolutionGraveyardOrderFrame),
    OptionalEffect(crate::effects::OptionalEffectFrame),
    ReplacementChooser(crate::effects::ReplacementChooserFrame),
    ResolutionPayment(crate::effects::ResolutionPaymentFrame),
    MyriadDefender(crate::effects::MyriadDefenderFrame),
    ReselectAttackDefender(crate::effects::AttackDefenderFrame),
    TokenDefender(crate::token::TokenDefenderFrame),
    TransformOrder(crate::day_night::TransformOrder),
    UntapKeepTapped(crate::effects::UntapKeepTappedFrame),
    TimestampOrder(crate::token::TokenTimestampOrder),
    Checks(CheckDecision),
    Triggers(TriggerOrder),
    TriggerTarget(TriggerTargetChoice),
    Opening(OpeningDecision),
    CopyTargets(CopyResolution),
    Damage(DamageDecision),
    ManaColor(ManaColorChoice),
    ResolutionManaColor(crate::effects::ResolutionManaColorChoice),
    OptionIndex(crate::effects::OptionIndexFrame),
    PromptChoice(crate::toolbox::PromptChoiceFrame),
    RevealedPiles(crate::effects::PileChoiceFrame),
    DrawReplacement(crate::effects::DrawReplacementFrame),
    OpponentChoice(crate::effects::OpponentChoiceFrame),
    DamageSourceChoice(crate::effects::DamageSourceChoiceFrame),
    Combat(CombatDecision),
    Proliferate(crate::effects::ProliferateChoice),
    CreatureType(crate::effects::CreatureTypeChoice),
}
impl RuleFrame {
    pub fn chooser(&self) -> SeatId {
        match self {
            Self::CounterReplacement(choice) => choice.chooser(),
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
            Self::MyriadDefender(f) => f.chooser(),
            Self::ReselectAttackDefender(f) => f.chooser(),
            Self::TokenDefender(f) => f.chooser(),
            Self::TransformOrder(f) => f.chooser(),
            Self::UntapKeepTapped(f) => f.chooser(),
            Self::TimestampOrder(f) => f.chooser(),
            Self::Checks(f) => f.chooser(),
            Self::Triggers(f) => f.chooser(),
            Self::TriggerTarget(f) => f.chooser(),
            Self::Opening(f) => f.chooser(),
            Self::CopyTargets(f) => f.chooser(),
            Self::Damage(f) => f.chooser(),
            Self::ManaColor(f) => f.chooser(),
            Self::ResolutionManaColor(f) => f.chooser(),
            Self::OptionIndex(f) => f.chooser(),
            Self::PromptChoice(f) => f.chooser(),
            Self::Mutation(f) => f.chooser(),
            Self::RevealedPiles(f) => f.chooser(),
            Self::DrawReplacement(f) => f.chooser,
            Self::OpponentChoice(f) => f.chooser(),
            Self::DamageSourceChoice(f) => f.chooser(),
            Self::Combat(f) => f.chooser(),
            Self::Proliferate(f) => f.chooser(),
            Self::CreatureType(f) => f.chooser(),
        }
    }
    fn effect_decision(&self) -> Option<EffectDecision> {
        match self {
            Self::CastRecovery(f) => Some(EffectDecision::CastRecovery(f.clone())),
            Self::LinkedAuraChoice(f) => Some(EffectDecision::LinkedAuraChoice(f.clone())),
            Self::LinkedReturnOrder(f) => Some(EffectDecision::LinkedReturnOrder(f.clone())),
            Self::EntryChoice(f) => Some(EffectDecision::EntryChoice(f.clone())),
            Self::TokenEntryChoice(f) => Some(EffectDecision::TokenEntryChoice(f.clone())),
            Self::TokenAuraChoice(f) => Some(EffectDecision::TokenAuraChoice(f.clone())),
            Self::ZoneReplacement(f) => Some(EffectDecision::ZoneReplacement(f.clone())),
            Self::LibraryTop(f) => Some(EffectDecision::LibraryTop(f.clone())),
            Self::ResolutionSelect(f) => Some(EffectDecision::ResolutionSelect(f.clone())),
            Self::ResolutionGraveyardOrder(f) => {
                Some(EffectDecision::ResolutionGraveyardOrder(f.clone()))
            }
            Self::OptionalEffect(f) => Some(EffectDecision::OptionalEffect(f.clone())),
            Self::ReplacementChooser(f) => Some(EffectDecision::ReplacementChooser(f.clone())),
            Self::ResolutionPayment(f) => Some(EffectDecision::ResolutionPayment(f.clone())),
            Self::MyriadDefender(f) => Some(EffectDecision::MyriadDefender(f.clone())),
            Self::ReselectAttackDefender(f) => {
                Some(EffectDecision::ReselectAttackDefender(f.clone()))
            }
            Self::TokenDefender(f) => Some(EffectDecision::TokenDefender(f.clone())),
            Self::TimestampOrder(f) => Some(EffectDecision::TimestampOrder(f.clone())),
            Self::Checks(f) => Some(EffectDecision::Checks(f.clone())),
            Self::Triggers(f) => Some(EffectDecision::Triggers(f.clone())),
            Self::TriggerTarget(f) => Some(EffectDecision::TriggerTarget(f.clone())),
            Self::CopyTargets(f) => Some(EffectDecision::CopyTargets(f.clone())),
            Self::Damage(f) => Some(EffectDecision::Damage(f.clone())),
            Self::Combat(f) => Some(EffectDecision::Combat(f.clone())),
            Self::Proliferate(f) => Some(EffectDecision::Proliferate(f.clone())),
            Self::CreatureType(f) => Some(EffectDecision::CreatureType(f.clone())),
            Self::ResolutionManaColor(f) => Some(EffectDecision::ResolutionManaColor(f.clone())),
            Self::OptionIndex(f) => Some(EffectDecision::OptionIndex(f.clone())),
            Self::PromptChoice(f) => Some(EffectDecision::PromptChoice(f.clone())),
            Self::Mutation(f) => Some(EffectDecision::Mutation(f.clone())),
            Self::RevealedPiles(f) => Some(EffectDecision::RevealedPiles(f.clone())),
            Self::DrawReplacement(f) => Some(EffectDecision::DrawReplacement(f.clone())),
            Self::OpponentChoice(f) => Some(EffectDecision::OpponentChoice(f.clone())),
            Self::DamageSourceChoice(f) => Some(EffectDecision::DamageSourceChoice(f.clone())),
            Self::TransformOrder(f) => Some(EffectDecision::TransformOrder(f.clone())),
            Self::UntapKeepTapped(f) => Some(EffectDecision::UntapKeepTapped(f.clone())),
            Self::Opening(_) | Self::ManaColor(_) | Self::CounterReplacement(_) => None,
        }
    }
}
impl From<EffectDecision> for RuleFrame {
    fn from(frame: EffectDecision) -> Self {
        match frame {
            EffectDecision::ManaColor(f) => Self::ManaColor(f),
            EffectDecision::ResolutionManaColor(f) => Self::ResolutionManaColor(f),
            EffectDecision::OptionIndex(f) => Self::OptionIndex(f),
            EffectDecision::PromptChoice(f) => Self::PromptChoice(f),
            EffectDecision::Mutation(f) => Self::Mutation(f),
            EffectDecision::RevealedPiles(f) => Self::RevealedPiles(f),
            EffectDecision::DrawReplacement(f) => Self::DrawReplacement(f),
            EffectDecision::OpponentChoice(f) => Self::OpponentChoice(f),
            EffectDecision::DamageSourceChoice(f) => Self::DamageSourceChoice(f),
            EffectDecision::CastRecovery(f) => Self::CastRecovery(f),
            EffectDecision::LinkedAuraChoice(f) => Self::LinkedAuraChoice(f),
            EffectDecision::LinkedReturnOrder(f) => Self::LinkedReturnOrder(f),
            EffectDecision::EntryChoice(f) => Self::EntryChoice(f),
            EffectDecision::TokenEntryChoice(f) => Self::TokenEntryChoice(f),
            EffectDecision::TokenAuraChoice(f) => Self::TokenAuraChoice(f),
            EffectDecision::ZoneReplacement(f) => Self::ZoneReplacement(f),
            EffectDecision::LibraryTop(f) => Self::LibraryTop(f),
            EffectDecision::ResolutionSelect(f) => Self::ResolutionSelect(f),
            EffectDecision::ResolutionGraveyardOrder(f) => Self::ResolutionGraveyardOrder(f),
            EffectDecision::OptionalEffect(f) => Self::OptionalEffect(f),
            EffectDecision::ReplacementChooser(f) => Self::ReplacementChooser(f),
            EffectDecision::ResolutionPayment(f) => Self::ResolutionPayment(f),
            EffectDecision::MyriadDefender(f) => Self::MyriadDefender(f),
            EffectDecision::ReselectAttackDefender(f) => Self::ReselectAttackDefender(f),
            EffectDecision::TokenDefender(f) => Self::TokenDefender(f),
            EffectDecision::TimestampOrder(f) => Self::TimestampOrder(f),
            EffectDecision::TransformOrder(f) => Self::TransformOrder(f),
            EffectDecision::UntapKeepTapped(f) => Self::UntapKeepTapped(f),
            EffectDecision::Checks(f) => Self::Checks(f),
            EffectDecision::Triggers(f) => Self::Triggers(f),
            EffectDecision::TriggerTarget(f) => Self::TriggerTarget(f),
            EffectDecision::CopyTargets(f) => Self::CopyTargets(f),
            EffectDecision::Damage(f) => Self::Damage(f),
            EffectDecision::Combat(f) => Self::Combat(f),
            EffectDecision::Proliferate(f) => Self::Proliferate(f),
            EffectDecision::CreatureType(f) => Self::CreatureType(f),
        }
    }
}

/// Privileged native decision record, not a safe public DecisionView.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionState {
    id: DecisionId,
    basis: GameBasis,
    chooser: SeatId,
    frame: RuleFrame,
}
impl DecisionState {
    pub fn id(&self) -> DecisionId {
        self.id
    }
    pub fn basis(&self) -> &GameBasis {
        &self.basis
    }
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn frame(&self) -> &RuleFrame {
        &self.frame
    }
}

/// Only commands supported by the current closed-world executor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameCommand {
    /// Local debug adjustments go through the same priority and state-based checks as play.
    #[cfg(debug_assertions)]
    Developer(crate::effects::developer::DeveloperAction),
    /// Cast a face-down creature using morph/megamorph or disguise for {3}.
    CastFaceDown {
        spell: ObjectId,
        kind: crate::face_down::FaceDownKind,
        payment: Option<ManaPayment>,
    },
    /// Turn this controlled face-down permanent up as a special action.
    TurnFaceUp {
        permanent: ObjectId,
        ability: usize,
        payment: Option<ManaPayment>,
        selected_objects: Vec<ObjectId>,
    },
    /// Immediately concede this originally two-player game as the acting seat.
    Concede,
    /// Cast using explicitly chosen alternative payments for individual mana symbols.
    CastWithResources {
        spell: ObjectId,
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
    },
    CastUntargeted {
        spell: ObjectId,
        payment: Option<ManaPayment>,
    },
    /// Exile a card from hand by paying its plot cost at sorcery timing.
    Plot {
        source: ObjectId,
        payment: Option<ManaPayment>,
    },
    Foretell {
        source: ObjectId,
        payment: Option<ManaPayment>,
    },
    Suspend {
        source: ObjectId,
        payment: Option<ManaPayment>,
    },
    /// Pay the cost of an `IgnorableStatic` ability (e.g. Leonin Arbiter `{2}`) as a special action (CR 116.2e).
    PayToIgnoreStatic {
        source: ObjectId,
        ability: crate::characteristics::StaticAbilityId,
        payment: Option<ManaPayment>,
    },
    RollPlanarDie,
    DiscardSpecialAction {
        source: ObjectId,
    },
    /// CR 103.2b / 702.139a / 727.5: Reveal a companion card whose deckbuilding condition is met.
    RevealCompanion {
        card: ObjectId,
    },
    /// CR 116.2g / 702.139a: Pay {3} at sorcery speed to put a revealed companion into hand.
    CompanionPutIntoHand {
        card: ObjectId,
        payment: Option<ManaPayment>,
    },
    PlayLand {
        land: ObjectId,
    },
    /// Play a land and provide its required as-entry color choice.
    PlayLandWithEntryColor {
        land: ObjectId,
        color: crate::mana::ManaType,
    },
    /// Play a land, either revealing the selected hand card or explicitly declining.
    PlayLandWithEntryReveal {
        land: ObjectId,
        reveal: Option<ObjectId>,
    },
    /// Activate a cycling ability of this exact card in the acting player's hand.
    Cycle {
        source: ObjectId,
        ability: ActivatedAbilityId,
        payment: Option<ManaPayment>,
    },
    /// Activate a cycling ability with `{X}` in its cycling cost (CR 702.29).
    CycleWithX {
        source: ObjectId,
        ability: ActivatedAbilityId,
        chosen_x: spellwake_contracts::RulesInteger,
        payment: Option<ManaPayment>,
    },
    /// Reveal a card from hand and return the selected unblocked attacker.
    Ninjutsu {
        source: ObjectId,
        ability: ActivatedAbilityId,
        attacker: ObjectId,
        payment: Option<ManaPayment>,
    },
    /// Activate a transmute ability from hand at sorcery timing.
    Transmute {
        source: ObjectId,
        ability: ActivatedAbilityId,
        payment: Option<ManaPayment>,
    },
    /// Activate an Unstable Augment card's augment ability from hand onto a Host creature you control.
    Augment {
        source: ObjectId,
        host: ObjectId,
        payment: Option<ManaPayment>,
    },
    /// Activate a nontargeted ability of a permanent on the battlefield.
    ActivateWithCreatures {
        source: ObjectId,
        ability: ActivatedAbilityId,
        creatures: Vec<ObjectId>,
    },
    /// Activate using selected sacrifice/discard cost objects.
    ActivateWithCostObjects {
        source: ObjectId,
        ability: ActivatedAbilityId,
        granting_effect: Option<crate::characteristics::EffectInstanceKey>,
        target: Option<TargetRef>,
        objects: Vec<ObjectId>,
        payment: Option<ManaPayment>,
    },
    /// Activate a nonmana ability using explicitly selected restricted mana.
    ActivateWithRestrictedMana {
        source: ObjectId,
        ability: ActivatedAbilityId,
        granting_effect: Option<crate::characteristics::EffectInstanceKey>,
        origin: crate::activated::ActivationOrigin,
        chosen_x: Option<spellwake_contracts::RulesInteger>,
        payment: Option<ManaPayment>,
        restricted_mana: Vec<crate::mana::RestrictedManaSpend>,
    },
    ActivateUntargetedAbility {
        source: ObjectId,
        ability: ActivatedAbilityId,
        payment: Option<ManaPayment>,
    },
    /// Activate a targeted loyalty ability with a chosen nonnegative X.
    /// Activate the ability currently granted to this exact permanent by the identified continuous effect.
    /// Activate a command-zone emblem by paying mana and sacrificing a controlled creature.
    ActivateEmblem {
        emblem: crate::emblem::EmblemId,
        creature: ObjectId,
        payment: Option<ManaPayment>,
    },
    ActivatePermanentTargets {
        source: ObjectId,
        ability: ActivatedAbilityId,
        targets: Vec<TargetRef>,
        payment: Option<ManaPayment>,
    },
    ActivateSlotTargets {
        source: ObjectId,
        ability: ActivatedAbilityId,
        slot_targets: Vec<Vec<TargetRef>>,
        payment: Option<ManaPayment>,
    },
    ActivateGranted {
        source: ObjectId,
        effect: crate::characteristics::EffectInstanceKey,
        target: Option<TargetRef>,
        payment: Option<ManaPayment>,
    },
    ActivateLoyaltyX {
        source: ObjectId,
        ability: ActivatedAbilityId,
        target: TargetRef,
        chosen_x: spellwake_contracts::RulesInteger,
        payment: Option<ManaPayment>,
    },
    ActivateAbility {
        source: ObjectId,
        ability: ActivatedAbilityId,
        target: TargetRef,
        payment: Option<ManaPayment>,
    },
    ActivateModalAbility {
        source: ObjectId,
        ability: ActivatedAbilityId,
        modes: Vec<crate::mana::CastMode>,
        payment: Option<ManaPayment>,
    },
    ActivateMana {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    },
    /// Activate a mana ability with selected objects sacrificed as its cost.
    ActivateManaWithCostObjects {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        objects: Vec<ObjectId>,
    },
    /// Activate a mana ability whose recipient is chosen by its controller.
    ActivateManaForPlayer {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        recipient: SeatId,
    },
    ActivateManaWithRestrictedPayment {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: ManaPayment,
        restricted_mana: Vec<crate::mana::RestrictedManaSpend>,
        bundle: Option<BTreeMap<crate::mana::ManaType, spellwake_contracts::RulesInteger>>,
    },
    /// Pay a hybrid filter cost and choose its exact two-mana output bundle.
    ActivateHybridMana {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: ManaPayment,
        bundle: BTreeMap<crate::mana::ManaType, spellwake_contracts::RulesInteger>,
    },
    /// Activate a tap mana ability with a chosen multi-color bundle.
    ActivateManaWithBundle {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        bundle: BTreeMap<crate::mana::ManaType, spellwake_contracts::RulesInteger>,
    },
    /// Activate a mana ability and explicitly allocate mana to its cost.
    ActivateManaWithPayment {
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: ManaPayment,
    },
    Cast {
        spell: ObjectId,
        target: TargetRef,
    },
    CastPaid {
        spell: ObjectId,
        target: TargetRef,
        payment: ManaPayment,
    },
    Pass,
    Reply {
        decision: DecisionId,
        choice: DecisionReply,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInput {
    pub basis: GameBasis,
    pub actor: SeatId,
    pub command: GameCommand,
}
/// Prepared ordinary individual-turn opening after commander/companion setup.
/// No seeded mana, hidden-view contract or full deck legality is implied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningSetup {
    pub seed: GameSeed,
    pub entropy: EntropyTape,
}
enum InitialBoundary {
    Interaction,
    Turn(TurnScheduler),
    Opening(EntropyTape),
}

/// Initialization does not pretend that a previous accepted state existed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateBase {
    Initialize { game: GameId, context: GameContext },
    Advance(GameBasis),
}
/// The caller must still serialize and atomically accept this native candidate.
/// It is not a complete event/replay journal or an authorization receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCandidate {
    base: CandidateBase,
    next: GameState,
    facts: TransitionFacts,
}
/// Current-candidate step boundaries, not an archival or seat-safe replay journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnTransition {
    pub from: Option<TurnPosition>,
    pub to: TurnPosition,
    pub active_before: SeatId,
    pub active_after: SeatId,
}
impl NativeCandidate {
    /// Current accepted check choices and physical discard/SBA moves only.
    pub fn check_journal(&self) -> &CheckJournal {
        &self.facts.check_journal
    }
    /// Declaration facts produced only by this successful candidate.
    pub fn combat_declarations(&self) -> &[CombatDeclarationRecord] {
        &self.facts.combat_declarations
    }
    /// Assignment facts produced only by this successful candidate.
    pub fn combat_assignments(&self) -> &[CombatAssignmentRecord] {
        &self.facts.combat_assignments
    }
    pub fn permanent_entry(&self) -> Option<&PermanentEntryRecord> {
        self.facts.permanent_entry.as_ref()
    }
    pub fn land_play(&self) -> Option<&LandPlayRecord> {
        self.facts.land_play.as_ref()
    }
    pub fn shuffle_journal(&self) -> &[ShuffleRecord] {
        &self.facts.shuffle_journal
    }
    pub fn rules_journal(&self) -> &RulesJournal {
        &self.facts.rules_journal
    }
    pub fn draw_journal(&self) -> &DrawJournal {
        &self.facts.draw_journal
    }
    pub fn turn_transitions(&self) -> &[TurnTransition] {
        &self.facts.turn_transitions
    }
    pub fn ability_activation(&self) -> Option<&AbilityActivationRecord> {
        self.facts.ability_activation.as_ref()
    }
    pub fn mana_production(&self) -> Option<&ManaProductionRecord> {
        self.facts.mana_production.as_ref()
    }
    pub fn mana_payment(&self) -> Option<&ManaPaymentRecord> {
        self.facts.mana_payment.as_ref()
    }
    pub fn base(&self) -> &CandidateBase {
        &self.base
    }
    pub fn damage_journal(&self) -> &DamageJournal {
        &self.facts.damage_journal
    }
    pub fn state(&self) -> &GameState {
        &self.next
    }
    /// Adopt for native execution only; this method performs no durable acceptance.
    pub fn into_state(self) -> GameState {
        self.next
    }
    /// Register a validated card program in this candidate's named-card conjure catalog.
    ///
    /// # Errors
    /// Returns [`crate::program::DefinitionError`] if `program.names` is empty or `program` fails validation.
    pub fn register_conjure_program(
        &mut self,
        program: crate::program::Program,
    ) -> Result<(), crate::program::DefinitionError> {
        self.next.register_conjure_program(program)
    }
    /// Attach a shared pre-validated named-card conjure catalog to this opening candidate.
    pub fn set_conjure_catalog(
        &mut self,
        catalog: std::sync::Arc<BTreeMap<String, std::sync::Arc<crate::program::Program>>>,
    ) {
        self.next.set_conjure_catalog(catalog);
    }
    /// Configure whether CR 407 ante rules are enabled on this opening candidate.
    pub fn set_playing_for_ante(&mut self, enabled: bool) {
        self.next.set_playing_for_ante(enabled);
    }
}

/// One root owns one executor and its accepted boundary/continuation metadata.
/// Objects, stack, payloads and resources are never duplicated in another store.
/// Tracks CR 104.4b / 732.4 mandatory infinite trigger loops across both:
/// - **Mode 1 (Cycling):** repeating `(CanonicalTriggerKey, canonical_board_hash)` across CR 400.7
///   zone changes (state triggers, 3x Oblivion Ring, solo Worldgorger Dragon + Animate Dead).
/// - **Mode 2 (Growing):** repeating trigger-key period `P in 1..=6` with non-draining stack and
///   zero monotonic termination progress (Polyraptor + Marauding Raptor, Sporemound + Life and Limb,
///   Dack Fayden + Venser token loops, Exquisite Blood + Sanguine Bond + Platinum Angel).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct MandatoryEventLoopTracker {
    last_recorded_entry: Option<crate::stack_window::StackEntryId>,
    cycle_counts: BTreeMap<(crate::effects::CanonicalTriggerKey, u64), u16>,
    /// `(entry_id, trigger_key, pre_resolution_snap, executed_progress_guards)`.
    history: Vec<(
        crate::stack_window::StackEntryId,
        crate::effects::CanonicalTriggerKey,
        crate::effects::TerminationProgressSnapshot,
        Vec<crate::effects::ObservedProgressGuard>,
    )>,
}

impl MandatoryEventLoopTracker {
    fn reset(&mut self) {
        self.last_recorded_entry = None;
        self.cycle_counts.clear();
        self.history.clear();
    }

    fn record_resolution_start(
        &mut self,
        entry_id: crate::stack_window::StackEntryId,
        key: crate::effects::CanonicalTriggerKey,
        board_hash: u64,
        snap: crate::effects::TerminationProgressSnapshot,
        intervening_progress_guard: Option<crate::effects::ObservedProgressGuard>,
    ) -> bool {
        if self.last_recorded_entry == Some(entry_id) {
            return false;
        }
        self.last_recorded_entry = Some(entry_id);

        // Mode 1: Cycling mandatory trigger loop (ObjectId-independent board hash).
        let cycle_threshold = if key.is_state_trigger { 4 } else { 3 };
        let count = self.cycle_counts.entry((key, board_hash)).or_insert(0);
        *count = count.saturating_add(1);
        if *count >= cycle_threshold {
            return true;
        }

        // Record for Mode 2; actual executed `BranchCondition` / `AdjustLife` / `DealDamage`
        // empirical progress guards are merged via `merge_executed_life_stops` and checked by
        // `check_growing_loop_draw`.
        let mut guards = Vec::new();
        if let Some(g) = intervening_progress_guard {
            guards.push(g);
        }
        self.history.push((entry_id, key, snap, guards));
        if self.history.len() > 64 {
            let excess = self.history.len() - 64;
            self.history.drain(0..excess);
        }
        false
    }

    fn merge_executed_life_stops(
        &mut self,
        stops: BTreeMap<
            crate::stack_window::StackEntryId,
            Vec<crate::effects::ObservedProgressGuard>,
        >,
    ) {
        for (eid, guards) in stops {
            if let Some(entry) = self.history.iter_mut().rev().find(|h| h.0 == eid) {
                entry.3.extend(guards);
            }
        }
    }

    fn check_growing_loop_draw(&self, has_pending_sba_loss: bool) -> bool {
        if has_pending_sba_loss {
            return false;
        }
        let zero = spellwake_contracts::RulesInteger::from(0);
        let ten = spellwake_contracts::RulesInteger::from(10);
        for period in 1..=6usize {
            let reps = if period == 1 { 8 } else { 6 };
            let needed = period * reps;
            if self.history.len() < needed {
                continue;
            }
            let window = &self.history[self.history.len() - needed..];
            if !(0..needed).all(|i| window[i].1 == window[i % period].1) {
                continue;
            }
            // Never trigger Mode 2 if any trigger in the repeating period has a per-turn/once cap.
            if (0..period).any(|i| window[i].1.has_frequency_cap) {
                continue;
            }
            // Invariant 1: Stack + waiting triggers must not be draining across periods.
            let non_draining = (1..reps)
                .all(|r| window[r * period].2.stack_len >= window[(r - 1) * period].2.stack_len)
                && window[needed - 1].2.stack_len >= window[0].2.stack_len
                && window[needed - 1].2.stack_len > 0;
            if !non_draining {
                continue;
            }
            // Invariant 2: Zero monotonic termination progress from start to end of window.
            let first = &window[0].2;
            let last = &window[needed - 1].2;
            let life_progress = first.life.iter().any(|(seat, before)| {
                *before > zero
                    && last
                        .life
                        .iter()
                        .find(|(s, _)| s == seat)
                        .is_some_and(|(_, after)| after < before)
            });
            if life_progress {
                continue;
            }
            // Invariant 2b: Inspect runtime-observed progress guards across ALL `reps` occurrences
            // of each phase in the repeating period. If execution structure changed or ANY guard
            // shows empirical progress (or involves a nonlinear expression with changing atoms /
            // non-constant step), this loop cannot be soundly certified as infinite.
            let has_guard_progress = (0..period).any(|p| {
                let first_len = window[p].3.len();
                if (1..reps).any(|r| window[r * period + p].3.len() != first_len) {
                    return true;
                }
                (0..first_len).any(|idx| {
                    let series: Vec<&crate::effects::ObservedProgressGuard> =
                        (0..reps).map(|r| &window[r * period + p].3[idx]).collect();
                    crate::effects::ObservedProgressGuard::series_made_progress(&series)
                })
            });
            if has_guard_progress {
                continue;
            }
            let poison_progress = first.poison.iter().any(|(seat, before)| {
                *before < ten
                    && last
                        .poison
                        .iter()
                        .find(|(s, _)| s == seat)
                        .is_some_and(|(_, after)| after > before)
            });
            if poison_progress {
                continue;
            }
            if last.player_counters_hash != first.player_counters_hash {
                continue;
            }
            let lib_progress = first.library_lens.iter().any(|(seat, before)| {
                *before > 0
                    && last
                        .library_lens
                        .iter()
                        .find(|(s, _)| s == seat)
                        .is_some_and(|(_, after)| after < before)
            });
            if lib_progress {
                continue;
            }
            let hand_progress = first.hand_lens.iter().any(|(seat, before)| {
                *before > 0
                    && last
                        .hand_lens
                        .iter()
                        .find(|(s, _)| s == seat)
                        .is_some_and(|(_, after)| after < before)
            });
            if hand_progress {
                continue;
            }
            if last.nontoken_permanent_count < first.nontoken_permanent_count {
                continue;
            }
            // Any change (increase OR decrease) in nontoken counters may reach a finite threshold
            // (e.g. a creature gaining counters up to 20, or losing counters to 0).
            if last.nontoken_counter_totals != first.nontoken_counter_totals {
                continue;
            }
            if last.token_counter_total < first.token_counter_total {
                continue;
            }
            let damage_progress = last.nontoken_damage_totals.iter().any(|(cid, after)| {
                first
                    .nontoken_damage_totals
                    .iter()
                    .find(|(c, _)| c == cid)
                    .is_some_and(|(_, before)| after > before)
            });
            if damage_progress {
                continue;
            }
            if last.trigger_cap_counts_total > first.trigger_cap_counts_total {
                continue;
            }
            return true;
        }
        false
    }
}

/// Owns `EffectWindow` inside `GameState`, unsealing its characteristic cache on any mutable
/// borrow so stale cached evaluations are impossible across mutations.
#[derive(Debug, PartialEq, Eq)]
struct SealedExecution(Box<EffectWindow>);

impl SealedExecution {
    fn from_box(mut inner: Box<EffectWindow>) -> Self {
        inner.unseal_evaluated_cache();
        Self(inner)
    }

    fn from_window(mut inner: EffectWindow) -> Self {
        inner.unseal_evaluated_cache();
        Self(Box::new(inner))
    }

    fn seal(&mut self) {
        self.0.seal_evaluated_cache();
    }

    fn clone_window(&self) -> EffectWindow {
        (*self.0).clone()
    }
}

impl Clone for SealedExecution {
    fn clone(&self) -> Self {
        Self(Box::new(self.0.clone_for_game_state()))
    }
}

impl std::ops::Deref for SealedExecution {
    type Target = EffectWindow;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SealedExecution {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.unseal_evaluated_cache();
        &mut self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameState {
    basis: GameBasis,
    execution: SealedExecution,
    attack_mana: Option<std::sync::Arc<attack_mana::AttackManaHistory>>,
    pending: Option<Box<DecisionState>>,
    pending_turn_draw_queue: Option<std::collections::VecDeque<(SeatId, usize)>>,
    counter_replacement: Option<Box<counter_replacement::SuspendedCounterPlacement>>,
    next_decision: u64,
    turn: Option<TurnScheduler>,
    opening: Option<OpeningState>,
    random: Option<EntropyTape>,
    search_reveal: Option<(u64, Vec<crate::object_identity::GameObject>)>,
    face_down_reveals: Vec<crate::object_identity::GameObject>,
    /// Public library disclosures retained while their resolving entry is pending.
    library_reveals: Vec<(
        crate::stack_window::StackEntryId,
        crate::object_identity::GameObject,
    )>,
    cascade_reveals: Vec<crate::object_identity::GameObject>,
    /// Tracks CR 104.4b / 732.4 mandatory infinite trigger loops (state, cycling, and growing).
    mandatory_event_loop: MandatoryEventLoopTracker,
    /// Tracks intra-step optional activated-ability choices for CR 732.3 fragmented loop
    /// detection: `(actor, pre_action_fingerprint, source, ability, origin)`.
    fragmented_loop_history: Vec<(
        SeatId,
        u64,
        ObjectId,
        crate::activated::ActivatedAbilityId,
        crate::activated::ActivationOrigin,
    )>,
    conclusion: Option<GameConclusion>,
    #[cfg(debug_assertions)]
    developer_adjusted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameError {
    Opening(OpeningError),
    Entropy(EntropyError),
    GameEnded,
    /// The suspended game process cannot yet be safely continued after departure.
    UnsupportedConcessionScope,
    PlayerEliminationRequired,
    TurnWorkRequired(TurnWork),
    Turn(TurnError),
    InvalidContext,
    WrongGame,
    WrongContext,
    WrongEpoch,
    StaleRevision,
    UnknownActor,
    DecisionRequired,
    NoDecision,
    WrongDecision,
    WrongChooser,
    RevisionExhausted,
    DecisionIdentityExhausted,
    UnexpectedKernelPhase,
    /// CR 732.3: Active player must deviate from an intra-step multi-player fragmented loop.
    FragmentedLoopMustDeviate,
    Effect(EffectError),
}
impl From<OpeningError> for GameError {
    fn from(value: OpeningError) -> Self {
        Self::Opening(value)
    }
}
impl From<EntropyError> for GameError {
    fn from(value: EntropyError) -> Self {
        Self::Entropy(value)
    }
}
impl From<TurnError> for GameError {
    fn from(value: TurnError) -> Self {
        Self::Turn(value)
    }
}
impl From<EffectError> for GameError {
    fn from(value: EffectError) -> Self {
        Self::Effect(value)
    }
}

impl GameState {
    /// Whether a local developer command has changed this game, including on replay.
    #[cfg(debug_assertions)]
    #[must_use]
    pub fn developer_adjusted(&self) -> bool {
        self.developer_adjusted
    }

    /// Root counter fault injection, absent from production builds.
    #[cfg(test)]
    pub(crate) fn set_test_input_revision(&mut self, revision: u64) {
        self.basis.revision = revision;
        if let Some(pending) = &mut self.pending {
            pending.basis = self.basis.clone();
        }
    }

    /// Decision allocator fault injection, absent from production builds.
    #[cfg(test)]
    pub(crate) fn set_test_next_decision(&mut self, sequence: u64) {
        self.next_decision = sequence;
    }

    /// Private operational counter fork of an actually reached check cut.
    #[cfg(test)]
    pub(crate) fn set_test_check_effect_fault(
        &mut self,
        fault: crate::effects::private_qualification::QualificationFault,
    ) {
        self.execution.qualification_set_fault(fault);
    }

    /// Privileged current allocator counter; actual decisions come from bound receipts.
    pub fn next_decision_sequence(&self) -> u64 {
        self.next_decision
    }

    /// Configured multiplayer table variant for this game.
    #[must_use]
    pub fn table_variant(&self) -> crate::variants::TableVariant {
        self.execution.table_variant()
    }

    /// Read-only access to opt-in Tabletop Honor System physical/environmental state.
    #[must_use]
    pub fn tabletop_state(&self) -> &crate::characteristics::TabletopState {
        self.execution.tabletop_state()
    }

    /// Set a preferred card to draw from `player`'s library when
    /// `StaticDrawRule::DrawFromAnywhereInLibrary` is active (Heart of a Duelist).
    pub fn set_preferred_library_draw(&mut self, player: SeatId, card: ObjectId) {
        self.execution.set_preferred_library_draw(player, card);
    }

    /// Set the Tabletop Honor System time-of-day state (`true` = sunrise to sunset / daytime,
    /// `false` = sunset to sunrise / nighttime) for `ActivationRestriction::TabletopHonorTimeOfDay`.
    pub fn set_tabletop_honor_daytime(&mut self, daytime: bool) {
        self.execution.set_tabletop_honor_daytime(daytime);
    }

    /// Mutable access to opt-in Tabletop Honor System physical/environmental state.
    pub fn tabletop_state_mut(&mut self) -> &mut crate::characteristics::TabletopState {
        self.execution.tabletop_state_mut()
    }

    /// Entry-chosen freeform text (word, artist, watermark, etc.) stored for `object`.
    #[must_use]
    pub fn entry_chosen_text(&self, object: ObjectId) -> Option<&str> {
        self.execution.entry_chosen_text(object)
    }

    /// Set the number of folds recorded on a folded permanent (e.g. Contortionist / Octo Opus).
    pub fn set_permanent_fold_count(&mut self, object: ObjectId, folds: u32) {
        self.execution.set_permanent_fold_count(object, folds);
    }

    /// Mark a mana value (`1..=9`) with a chip counter on a B-I-N-G-O permanent.
    pub fn mark_bingo_mana_value(&mut self, object: ObjectId, mana_value: u8) {
        self.execution.mark_bingo_mana_value(object, mana_value);
    }

    /// Number of cards revealed by `seat` during the current turn.
    #[must_use]
    pub fn cards_revealed_this_turn(&self, seat: SeatId) -> u32 {
        self.execution.cards_revealed_this_turn(seat)
    }

    /// Register a validated card program in this game's named-card conjure catalog under `name`.
    ///
    /// # Errors
    /// Returns [`crate::program::DefinitionError`] if `name` is blank or `program` fails validation.
    pub fn register_conjure_card(
        &mut self,
        name: impl Into<String>,
        program: crate::program::Program,
    ) -> Result<(), crate::program::DefinitionError> {
        // Conjure catalog entries do not affect layer characteristic evaluation;
        // mutate the inner EffectWindow directly to preserve the sealed cache.
        self.execution.0.register_conjure_card(name, program)
    }

    /// Register a validated card program in this game's named-card conjure catalog under each
    /// printed name carried by `program.names`.
    ///
    /// # Errors
    /// Returns [`crate::program::DefinitionError`] if `program.names` is empty or `program` fails validation.
    pub fn register_conjure_program(
        &mut self,
        program: crate::program::Program,
    ) -> Result<(), crate::program::DefinitionError> {
        self.execution.0.register_conjure_program(program)
    }

    /// Attach a shared pre-validated named-card conjure catalog to this game.
    pub fn set_conjure_catalog(
        &mut self,
        catalog: std::sync::Arc<BTreeMap<String, std::sync::Arc<crate::program::Program>>>,
    ) {
        self.execution.0.set_conjure_catalog(catalog);
    }

    /// Whether `name` resolves in this game's conjure catalog or seeded card programs.
    #[must_use]
    pub fn has_conjure_program(&self, name: &str) -> bool {
        self.execution.has_conjure_program(name)
    }

    /// Seat-to-team mapping for team-based variants.
    #[must_use]
    pub fn seat_teams(&self) -> &BTreeMap<SeatId, crate::variants::TeamId> {
        self.execution.seat_teams()
    }

    /// Active Range of Influence limit, if any (CR 801).
    #[must_use]
    pub fn range_of_influence(&self) -> Option<u8> {
        self.execution.range_of_influence()
    }

    /// Check whether `target_seat` is within `source_seat`'s Range of Influence (CR 801).
    #[must_use]
    pub fn seats_within_range_of_influence(
        &self,
        source_seat: SeatId,
        target_seat: SeatId,
    ) -> bool {
        self.execution
            .seats_within_range_of_influence(source_seat, target_seat)
    }

    /// Planechase state, if enabled for this game (CR 901).
    #[must_use]
    pub fn planechase(&self) -> Option<&crate::variants::PlanechaseState> {
        self.execution.planechase()
    }

    /// Current CRANK! counter sprocket (`0` = not yet placed, `1..=3` = active sprocket) for `seat` (CR 701.39).
    #[must_use]
    pub fn crank_counter(&self, seat: SeatId) -> u8 {
        self.execution.crank_counter(seat)
    }

    /// Sprocket number (`1..=3`) assigned to a Contraption on the battlefield, if any (CR 701.39).
    #[must_use]
    pub fn contraption_sprocket(&self, object: ObjectId) -> Option<u8> {
        self.execution.contraption_sprocket(object)
    }

    /// Archenemy state, if enabled for this game (CR 904).
    #[must_use]
    pub fn archenemy(&self) -> Option<&crate::variants::ArchenemyState> {
        self.execution.archenemy()
    }

    /// Designated PvE Challenge Deck seat, if configured for this match.
    #[must_use]
    pub fn challenge_deck_seat(&self) -> Option<SeatId> {
        self.execution.challenge_deck_seat()
    }

    /// Configure the designated PvE Challenge Deck seat for this match.
    pub fn set_challenge_deck_seat(&mut self, seat: Option<SeatId>) {
        self.execution.set_challenge_deck_seat(seat);
    }

    /// Configure the format's minimum deck size (default 60; e.g. 40 for Limited, 100 for Commander).
    pub fn set_minimum_deck_size(&mut self, min_size: usize) {
        self.execution.set_minimum_deck_size(min_size);
    }

    /// Override the recorded starting library size for `seat` (e.g. for tests or custom setups).
    pub fn set_starting_library_size(&mut self, seat: SeatId, size: usize) {
        self.execution.set_starting_library_size(seat, size);
    }

    /// Record how many games `seat` has lost in the current match (e.g. Ruff, Underdog Champ).
    pub fn set_match_games_lost(&mut self, seat: SeatId, losses: u32) {
        self.execution.set_match_games_lost(seat, losses);
    }

    /// Emperor (3v3) state, if enabled for this game (CR 809).
    #[must_use]
    pub fn emperor(&self) -> Option<&crate::variants::EmperorState> {
        self.execution.emperor()
    }

    /// Kingdoms (5–6p) state, if enabled for this game.
    #[must_use]
    pub fn kingdoms(&self) -> Option<&crate::variants::KingdomsState> {
        self.execution.kingdoms()
    }

    /// Shared-team turn and priority state derived live from authoritative `StackWindow` state (CR 805 / 810).
    #[must_use]
    pub fn shared_team_turn(&self) -> Option<crate::variants::SharedTeamTurnState> {
        self.execution.shared_team_turn()
    }

    pub fn initialize(
        game: GameId,
        context: GameContext,
        seed: GameSeed,
    ) -> Result<NativeCandidate, GameError> {
        Self::initialize_boundary(game, context, seed, InitialBoundary::Interaction)
    }
    /// Prepared native turn fixture. Executes supported turn work; missing combat
    /// history suspends. Ordinary cleanup uses exact native decisions. This is not
    /// opening setup or restored state.
    pub fn initialize_scheduled(
        game: GameId,
        context: GameContext,
        seed: GameSeed,
        start: TurnStart,
    ) -> Result<NativeCandidate, GameError> {
        let skip_first_draw = seed.seats.len() == 2
            || (seed.table_variant.uses_shared_team_turns()
                && seed.table_variant != crate::variants::TableVariant::Archenemy);
        let scheduler = TurnScheduler::new(start, skip_first_draw)?;
        Self::initialize_boundary(game, context, seed, InitialBoundary::Turn(scheduler))
    }
    /// Initialize a scheduled game and run `setup` on the pre-drive state (to attach initial
    /// Auras/Equipment, seed initial counters/tapped/face-down state, and mark continuous control)
    /// before the initial state-based-action and trigger drive executes.
    pub fn initialize_scheduled_with_setup<F>(
        game: GameId,
        context: GameContext,
        seed: GameSeed,
        start: TurnStart,
        setup: F,
    ) -> Result<NativeCandidate, GameError>
    where
        F: FnOnce(&mut Self) -> Result<(), GameError>,
    {
        let skip_first_draw = seed.seats.len() == 2
            || (seed.table_variant.uses_shared_team_turns()
                && seed.table_variant != crate::variants::TableVariant::Archenemy);
        let scheduler = TurnScheduler::new(start, skip_first_draw)?;
        Self::initialize_boundary_with_setup(
            game,
            context,
            seed,
            InitialBoundary::Turn(scheduler),
            setup,
        )
    }

    /// Initialize a scheduled game entering `start` directly at priority (skipping that step's
    /// initial turn-based action, e.g. seeding `Step::Draw` right before `PrecombatMain` without
    /// drawing a spurious extra card).
    pub fn initialize_scheduled_at_priority_with_setup<F>(
        game: GameId,
        context: GameContext,
        seed: GameSeed,
        start: TurnStart,
        setup: F,
    ) -> Result<NativeCandidate, GameError>
    where
        F: FnOnce(&mut Self) -> Result<(), GameError>,
    {
        let skip_first_draw = seed.seats.len() == 2
            || (seed.table_variant.uses_shared_team_turns()
                && seed.table_variant != crate::variants::TableVariant::Archenemy);
        let mut scheduler = TurnScheduler::new(start, skip_first_draw)?;
        scheduler.skip_current_step_work();
        Self::initialize_boundary_with_setup(
            game,
            context,
            seed,
            InitialBoundary::Turn(scheduler),
            setup,
        )
    }
    /// Skip the initial turn-based work of the seeded starting step (entering directly at
    /// priority) so tests seeding just before a step boundary (e.g. `Step::Draw` -> `PrecombatMain`)
    /// do not trigger a spurious extra draw.
    pub fn seed_skip_step_work(&mut self) {
        if let Some(turn) = &mut self.turn {
            turn.skip_current_step_work();
        }
    }

    /// Attach an explicit deterministic [`EntropyTape`] to a scheduled [`GameState`] for
    /// tests and scenarios exercising die rolls, coin flips, random picks, or library shuffles.
    #[must_use]
    pub fn with_entropy(mut self, entropy: EntropyTape) -> Self {
        self.random = Some(entropy);
        self
    }

    /// Install an explicit deterministic [`EntropyTape`] inside a pre-drive setup callback
    /// for scheduled games that need live shuffle/randomness support without opening setup.
    pub fn seed_entropy(&mut self, entropy: EntropyTape) {
        self.random = Some(entropy);
    }

    /// Seed a supplemental side deck (e.g., Attraction, Sticker, Planar, Contraption) for `owner`.
    #[must_use]
    pub fn with_side_deck(
        mut self,
        owner: Option<SeatId>,
        kind: crate::toolbox::SideDeckKind,
        cards: Vec<crate::object_identity::CardId>,
    ) -> Self {
        self.execution
            .side_decks_mut()
            .get_mut_or_default(owner, kind)
            .cards = cards;
        self
    }

    /// CR 702.106a: Configure a Conspiracy with Hidden Agenda face down in the command zone
    /// with its secretly chosen card name before the game begins.
    ///
    /// # Errors
    /// Returns an error if `object` is not a Hidden Agenda Conspiracy in the command zone.
    pub fn with_hidden_agenda(
        mut self,
        object: ObjectId,
        chosen_name: impl Into<String>,
    ) -> Result<Self, GameError> {
        self.execution
            .configure_hidden_agenda(object, chosen_name)?;
        Ok(self)
    }
    /// Place a Double Agenda Conspiracy face down in the command zone with two distinct secretly
    /// chosen card names before the game begins (CR 702.105b).
    ///
    /// # Errors
    /// Returns an error if `object` is not a Double Agenda Conspiracy in the command zone or if
    /// the two names are identical/empty.
    pub fn with_double_agenda(
        mut self,
        object: ObjectId,
        first_name: impl Into<String>,
        second_name: impl Into<String>,
    ) -> Result<Self, GameError> {
        self.execution
            .setup_double_agenda(object, first_name, second_name)?;
        Ok(self)
    }
    /// Mark this game as using Commander format rules (CR 903).
    pub fn set_commander_format(&mut self, enabled: bool) {
        self.execution.set_commander_format(enabled);
    }

    /// Register additional Oracle creature card names selectable under CR 201.4.
    pub fn register_known_creature_card_names(
        &mut self,
        names: impl IntoIterator<Item = spellwake_contracts::names::EnglishCardName>,
    ) {
        self.execution.register_known_creature_card_names(names);
    }

    /// Borrow the game's draft-phase and pre-game note store.
    #[must_use]
    pub fn draft_notes(&self) -> &crate::draft_notes::DraftNoteStore {
        self.execution.draft_notes()
    }
    /// Mutably borrow the game's draft-phase and pre-game note store.
    pub fn draft_notes_mut(&mut self) -> &mut crate::draft_notes::DraftNoteStore {
        self.execution.draft_notes_mut()
    }
    /// Record a pre-game number choice for a Conspiracy with `BeforeOpeningHandNumberChoice`
    /// (e.g. Emissary's Ploy).
    ///
    /// # Errors
    /// Returns an error if the value is not in the Conspiracy's allowed choices.
    pub fn choose_pregame_number(&mut self, object: ObjectId, value: u8) -> Result<(), GameError> {
        self.execution.choose_pregame_number(object, value)?;
        Ok(())
    }
    /// Opt this game into CR 407 ante rules.
    pub fn enable_ante(&mut self) {
        self.execution.set_playing_for_ante(true);
    }
    /// Configure whether CR 407 ante rules are enabled for this game.
    pub fn set_playing_for_ante(&mut self, enabled: bool) {
        self.execution.0.set_playing_for_ante(enabled);
    }
    /// Whether CR 407 ante rules are enabled for this game.
    #[must_use]
    pub fn is_playing_for_ante(&self) -> bool {
        self.execution.is_playing_for_ante()
    }
    /// Whether Camouflage's turn-scoped random blocker-pile replacement is active.
    #[must_use]
    pub fn camouflage_blockers_active(&self) -> bool {
        self.execution.camouflage_blockers_active()
    }
    /// Resolve Camouflage's blocker-pile random assignment for `defender`.
    ///
    /// # Errors
    /// Returns an error if Camouflage is not active, pile count mismatches attackers,
    /// or a creature appears in more piles than it can block.
    pub fn resolve_camouflage_blocker_piles(
        &self,
        defender: SeatId,
        piles: &[Vec<ObjectId>],
        seed: u64,
    ) -> Result<Vec<(ObjectId, ObjectId)>, GameError> {
        Ok(self
            .execution
            .resolve_camouflage_blocker_piles(defender, piles, seed)?)
    }
    /// Net minimum deck size delta for `seat` from face-up Conspiracies in the command zone.
    #[must_use]
    pub fn minimum_deck_size_delta(&self, seat: SeatId) -> i16 {
        self.execution.minimum_deck_size_delta(seat)
    }
    /// Starting hand size override for `seat` from face-up Conspiracies in the command zone.
    #[must_use]
    pub fn starting_hand_size_override(&self, seat: SeatId) -> Option<u8> {
        self.execution.starting_hand_size_override(seat)
    }
    /// Additional opening hands granted to `seat` by face-up Conspiracies in the command zone.
    #[must_use]
    pub fn additional_opening_hands(&self, seat: SeatId) -> Vec<u8> {
        self.execution.additional_opening_hands(seat)
    }
    /// Seats owning a face-up `Power Play` (`YouAreStartingPlayer`) Conspiracy in the command zone.
    #[must_use]
    pub fn starting_player_conspiracy_seats(&self) -> Vec<SeatId> {
        self.execution.starting_player_conspiracy_seats()
    }
    /// Start a constructed Commander game with the declared command cards face up.
    /// Rules parameters for command-zone openings (Commander, PreDH, PDH, Oathbreaker, Duel, TLR).
    pub fn initialize_command_zone_opening(
        game: GameId,
        context: GameContext,
        mut setup: OpeningSetup,
        rules: CommandZoneRules,
    ) -> Result<NativeCandidate, GameError> {
        let mut designated = BTreeSet::new();
        for &seat in &setup.seed.seats {
            let mut personal = 0;
            let mut commanders = 0;
            for card in setup
                .seed
                .cards
                .iter_mut()
                .filter(|card| card.owner == seat)
            {
                if setup.seed.archenemy.is_some()
                    && card.destination == crate::object_identity::ObjectDestination::Command
                    && card.program.has_type(crate::program::CardType::Scheme)
                {
                    continue;
                }
                if setup.seed.planechase.is_some()
                    && card.destination == crate::object_identity::ObjectDestination::Command
                    && (card.program.has_type(crate::program::CardType::Plane)
                        || card.program.has_type(crate::program::CardType::Phenomenon))
                {
                    continue;
                }
                if card.destination == crate::object_identity::ObjectDestination::OutsideTheGame {
                    continue;
                }
                personal += 1;
                if card.destination == crate::object_identity::ObjectDestination::Command {
                    if card
                        .program
                        .commander_color_choice_mut()
                        .is_some_and(|choice| choice.is_none())
                    {
                        return Err(OpeningError::InvalidSetup.into());
                    }
                    commanders += 1;
                    designated.insert(card.card);
                }
            }
            let expected_life: spellwake_contracts::RulesInteger =
                if setup.seed.table_variant == crate::variants::TableVariant::Kingdoms {
                    setup
                        .seed
                        .kingdoms
                        .as_ref()
                        .ok_or(OpeningError::InvalidSetup)?
                        .starting_life_for(seat, rules.starting_life.into())
                } else {
                    CommandZoneRules::variant_starting_life(
                        rules.starting_life,
                        setup.seed.table_variant,
                    )
                    .into()
                };
            if personal != rules.deck_size
                || !(1..=2).contains(&commanders)
                || !setup
                    .seed
                    .life
                    .iter()
                    .any(|life| life.player == seat && life.total == expected_life)
            {
                return Err(OpeningError::InvalidSetup.into());
            }
        }
        let mut opening =
            Self::initialize_opening_with_commanders(game, context, setup, designated)?;
        opening
            .next
            .execution
            .set_commander_damage_threshold(rules.commander_damage_threshold.map(Into::into));
        Ok(opening)
    }

    /// Start a command-zone opening with trusted, deck-admitted color identities and format rules.
    ///
    /// # Errors
    /// Rejects missing, extra or duplicate-seat identity coverage and invalid command-zone setups.
    pub fn initialize_command_zone_opening_with_identities(
        game: GameId,
        context: GameContext,
        setup: OpeningSetup,
        identities: BTreeMap<SeatId, BTreeSet<crate::characteristics::Color>>,
        rules: CommandZoneRules,
    ) -> Result<NativeCandidate, GameError> {
        let seats: BTreeSet<_> = setup.seed.seats.iter().copied().collect();
        if identities.keys().copied().collect::<BTreeSet<_>>() != seats
            || seats.len() != setup.seed.seats.len()
        {
            return Err(OpeningError::InvalidSetup.into());
        }
        let mut opening = Self::initialize_command_zone_opening(game, context, setup, rules)?;
        for card in opening.next.execution.window().cards().iter() {
            if let Some(chosen) = card
                .card_id()
                .and_then(|id| opening.next.execution.commander_chosen_color(id))
                && identities
                    .get(&card.owner())
                    .is_none_or(|colors| !colors.contains(&chosen))
            {
                return Err(OpeningError::InvalidSetup.into());
            }
        }
        opening
            .next
            .execution
            .set_commander_color_identities(identities);
        Ok(opening)
    }

    /// Card and partner eligibility is determined by the catalogue's pregame deck admission.
    ///
    /// # Errors
    /// Requires 100 cards, one or two command cards and 40 starting life per participant
    /// (50 for the King in Kingdoms, 60 in 2HG/Archenemy, 90 in 3HG),
    /// in addition to the ordinary opening requirements.
    pub fn initialize_commander_opening(
        game: GameId,
        context: GameContext,
        setup: OpeningSetup,
    ) -> Result<NativeCandidate, GameError> {
        Self::initialize_command_zone_opening(game, context, setup, CommandZoneRules::commander())
    }
    /// Start a Commander opening with the trusted, deck-admitted combined identity for each player.
    /// Partner and pregame color choices must already be included in each set.
    ///
    /// # Errors
    /// Rejects missing, extra or duplicate-seat identity coverage and all invalid Commander setups.
    pub fn initialize_commander_opening_with_identities(
        game: GameId,
        context: GameContext,
        setup: OpeningSetup,
        identities: BTreeMap<SeatId, BTreeSet<crate::characteristics::Color>>,
    ) -> Result<NativeCandidate, GameError> {
        Self::initialize_command_zone_opening_with_identities(
            game,
            context,
            setup,
            identities,
            CommandZoneRules::commander(),
        )
    }
    pub fn initialize_opening(
        game: GameId,
        context: GameContext,
        setup: OpeningSetup,
    ) -> Result<NativeCandidate, GameError> {
        Self::initialize_opening_with_commanders(game, context, setup, BTreeSet::new())
    }

    fn initialize_opening_with_commanders(
        game: GameId,
        context: GameContext,
        setup: OpeningSetup,
        designated: BTreeSet<crate::object_identity::CardId>,
    ) -> Result<NativeCandidate, GameError> {
        let unique: BTreeSet<_> = setup.seed.seats.iter().copied().collect();
        if !setup.seed.mana.is_empty()
            || !(2..=6).contains(&setup.seed.seats.len())
            || unique.len() != setup.seed.seats.len()
            || !unique.contains(&setup.seed.active)
        {
            return Err(OpeningError::InvalidSetup.into());
        }
        let mut counts = BTreeMap::<SeatId, usize>::new();
        for card in &setup.seed.cards {
            if !unique.contains(&card.owner) {
                return Err(OpeningError::InvalidSetup.into());
            }
            match card.destination {
                crate::object_identity::ObjectDestination::LibraryTop
                | crate::object_identity::ObjectDestination::LibraryBottom => {
                    *counts.entry(card.owner).or_default() += 1
                }
                crate::object_identity::ObjectDestination::Command
                | crate::object_identity::ObjectDestination::OutsideTheGame => {}
                _ => return Err(OpeningError::InvalidSetup.into()),
            }
        }
        if setup
            .seed
            .seats
            .iter()
            .any(|seat| counts.get(seat).copied().unwrap_or(0) < HAND_SIZE)
        {
            return Err(OpeningError::InvalidSetup.into());
        }
        Self::initialize_boundary_with_setup(
            game,
            context,
            setup.seed,
            InitialBoundary::Opening(setup.entropy),
            |state| {
                if !designated.is_empty() {
                    state.execution.designate_commanders(designated);
                }
                Ok(())
            },
        )
    }
    fn initialize_boundary(
        game: GameId,
        context: GameContext,
        seed: GameSeed,
        boundary: InitialBoundary,
    ) -> Result<NativeCandidate, GameError> {
        Self::initialize_boundary_with_setup(game, context, seed, boundary, |_| Ok(()))
    }
    fn initialize_boundary_with_setup<F>(
        game: GameId,
        context: GameContext,
        seed: GameSeed,
        boundary: InitialBoundary,
        setup: F,
    ) -> Result<NativeCandidate, GameError>
    where
        F: FnOnce(&mut Self) -> Result<(), GameError>,
    {
        if context.creature_vocabulary != seed.creature_vocabulary.id()
            || context.rules != seed.creature_vocabulary.rules_revision()
            || context.name_rules != seed.name_rules.id()
        {
            return Err(GameError::InvalidContext);
        }
        let base = CandidateBase::Initialize {
            game,
            context: context.clone(),
        };
        let mut facts = TransitionFacts::default();
        let mut seed = seed;
        let multiplayer = seed.seats.len() > 2;
        let (turn, opening, mut random) = match boundary {
            InitialBoundary::Interaction => (None, None, None),
            InitialBoundary::Turn(turn) => (Some(turn), None, None),
            InitialBoundary::Opening(random) => {
                (None, Some(OpeningState::new(multiplayer)), Some(random))
            }
        };
        // Conspiracy (`Power Play`): face-up command-zone conspiracies with
        // `StaticModifierRule::YouAreStartingPlayer` override the starting player;
        // if multiple players have one, choose one among them at random.
        let starting_claimants: Vec<SeatId> = seed
            .seats
            .iter()
            .copied()
            .filter(|&seat| {
                seed.cards.iter().any(|card| {
                    card.owner == seat
                        && card.destination == crate::object_identity::ObjectDestination::Command
                        && card
                            .program
                            .continuous
                            .iter()
                            .chain(&card.program.additional_battlefield_abilities)
                            .any(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::Modifier {
                                        rule: crate::characteristics::StaticModifierRule::YouAreStartingPlayer,
                                        ..
                                    }
                                )
                            })
                })
            })
            .collect();
        if starting_claimants.len() == 1 {
            seed.active = starting_claimants[0];
        } else if starting_claimants.len() > 1 {
            let idx = if let Some(tape) = random.take() {
                let (picked, next_tape) = tape.uniform_index(starting_claimants.len())?;
                random = Some(next_tape);
                picked
            } else {
                usize::try_from(game.0 % (starting_claimants.len() as u128)).unwrap_or(0)
            };
            seed.active = starting_claimants[idx];
        }
        let active = seed.active;
        let mut execution = EffectWindow::new(seed)?;
        if opening.is_some() {
            execution = execution.begin_opening(execution.revision())?;
        } else if let Some(schedule) = &turn {
            execution.enter_speed_turn(schedule.position().number, active);
            let transition = execution.enter_turn_step(
                execution.revision(),
                active,
                schedule.stage() == TurnStage::Priority,
                false,
            )?;
            let (state, (), append) = transition.into_parts();
            facts.rules_journal.append(append);
            execution = state;
            execution.set_calendar_position(schedule.position());
            if schedule.position().step == Step::Untap {
                execution = execution.record_turn_start(execution.revision())?;
            } else {
                execution.seed_initial_turn_started(active);
            }
            execution.seed_initial_upkeep_cuts(
                active,
                schedule.position().number,
                schedule.position().step,
            );
            facts.turn_transitions.push(TurnTransition {
                from: None,
                to: schedule.position(),
                active_before: active,
                active_after: active,
            });
        }
        let mut next = Self {
            basis: GameBasis {
                game,
                context,
                epoch: 0,
                revision: 0,
            },
            execution: SealedExecution::from_window(execution),
            search_reveal: None,
            face_down_reveals: Vec::new(),
            library_reveals: Vec::new(),
            cascade_reveals: Vec::new(),
            pending: None,
            pending_turn_draw_queue: None,
            counter_replacement: None,
            next_decision: 1,
            turn,
            opening,
            random,
            attack_mana: None,
            mandatory_event_loop: MandatoryEventLoopTracker::default(),
            fragmented_loop_history: Vec::new(),
            conclusion: None,
            #[cfg(debug_assertions)]
            developer_adjusted: false,
        };
        setup(&mut next)?;
        if next.opening.is_none() {
            next.execution.close_initial_companion_choices();
        }
        let mut next = next.drive(&mut facts)?;
        next.capture_face_down_reveals(&facts.rules_journal);
        next.finalize_checked_losses();
        next.execution.seal();
        Ok(NativeCandidate { base, next, facts })
    }
    pub fn basis(&self) -> &GameBasis {
        &self.basis
    }
    /// The first card publicly revealed by a library search at this revision.
    /// Its original incarnation discloses no handle in its new hidden zone.
    pub fn search_reveal(
        &self,
    ) -> Option<(
        &crate::object_identity::GameObject,
        &crate::program::Program,
    )> {
        self.search_reveals().into_iter().next()
    }
    /// Every card publicly revealed by the most recent search at this revision.
    pub fn search_reveals(
        &self,
    ) -> Vec<(
        &crate::object_identity::GameObject,
        &crate::program::Program,
    )> {
        let Some((revision, cards)) = self.search_reveal.as_ref() else {
            return Vec::new();
        };
        if *revision != self.basis.revision {
            return Vec::new();
        }
        cards
            .iter()
            .filter_map(|card| {
                let id = card.card_id()?;
                self.execution
                    .programs()
                    .find(|(key, _)| *key == id)
                    .map(|(_, program)| (card, program))
            })
            .collect()
    }
    fn capture_face_down_reveals(&mut self, journal: &RulesJournal) {
        self.face_down_reveals.clear();
        self.cascade_reveals.clear();
        let resolving = self.execution.window().resolving().map(|entry| entry.id());
        self.library_reveals
            .retain(|(entry, _)| Some(*entry) == resolving);
        for record in &journal.records {
            if let crate::occurrence::RulesRecord::Event(event) = record {
                if let crate::occurrence::EventCause::Instruction { entry, .. } = &event.cause {
                    for row in &event.occurrences {
                        if let crate::occurrence::RulesOccurrence::LibraryCardRevealed { object } =
                            &row.value
                            && !self.library_reveals.iter().any(|(known_entry, known)| {
                                known_entry == entry && known.id() == object.id()
                            })
                        {
                            self.library_reveals.push((*entry, object.clone()));
                        }
                    }
                }
                self.cascade_reveals
                    .extend(event.occurrences.iter().filter_map(|row| match &row.value {
                        crate::occurrence::RulesOccurrence::ZoneChange(moved)
                            if moved.reason == crate::occurrence::ZoneReason::CascadeExile =>
                        {
                            Some(moved.after.object.clone())
                        }
                        _ => None,
                    }));
                self.face_down_reveals
                    .extend(event.occurrences.iter().filter_map(|row| match &row.value {
                        crate::occurrence::RulesOccurrence::LibraryCardRevealed { object }
                            if matches!(
                                event.cause,
                                crate::occurrence::EventCause::Draw { .. }
                            ) =>
                        {
                            Some(object.clone())
                        }
                        crate::occurrence::RulesOccurrence::FaceDownRevealed { object }
                        | crate::occurrence::RulesOccurrence::HandCardRevealed { object } => {
                            Some(object.clone())
                        }
                        _ => None,
                    }));
            }
        }
        for card in self.execution.miracle_reveals() {
            if !self
                .face_down_reveals
                .iter()
                .any(|known| known.id() == card.id())
            {
                self.face_down_reveals.push(card.clone());
            }
        }
        for card in self.execution.revealed_cast_cost_cards() {
            if !self
                .face_down_reveals
                .iter()
                .any(|known| known.id() == card.id())
            {
                self.face_down_reveals.push(card.clone());
            }
        }
        self.face_down_reveals.extend(
            self.library_reveals
                .iter()
                .map(|(_, object)| object.clone()),
        );
    }

    /// Faces publicly exiled by cascade in the most recently accepted operation, in actual reveal order.
    /// Historical exile incarnations never supply a handle into the player's library.
    pub fn cascade_reveals(
        &self,
    ) -> impl Iterator<
        Item = (
            &crate::object_identity::GameObject,
            &crate::program::Program,
        ),
    > {
        self.cascade_reveals
            .iter()
            .filter_map(|o| self.execution.printed_face(o).map(|p| (o, p)))
    }
    /// Previously hidden cards disclosed at this cut, paired with their printed face.
    /// The revealed incarnation carries no public handle into its destination zone.
    pub fn face_down_reveals(
        &self,
    ) -> impl Iterator<
        Item = (
            &crate::object_identity::GameObject,
            &crate::program::Program,
        ),
    > {
        self.face_down_reveals
            .iter()
            .chain(
                self.conclusion
                    .iter()
                    .flat_map(|result| result.face_down_reveals()),
            )
            .filter_map(|object| {
                self.execution
                    .printed_face(object)
                    .map(|face| (object, face))
            })
    }
    /// Current active choice; terminal roots retain only inactive evidence.
    pub fn pending_decision(&self) -> Option<&DecisionState> {
        if self.conclusion.is_some() {
            None
        } else {
            self.pending.as_deref()
        }
    }
    /// Original inactive decision retained after game end; never rebound as a capability.
    pub fn retained_terminal_decision(&self) -> Option<&DecisionState> {
        self.conclusion.as_ref().and(self.pending.as_deref())
    }
    /// Exact root-owned result/cause, available only after actual game conclusion.
    pub fn conclusion(&self) -> Option<&GameConclusion> {
        self.conclusion.as_ref()
    }
    /// Restore an already revealed companion in a midgame seed. A partial deck
    /// cannot establish what was in the starting deck at the time of reveal.
    ///
    /// # Errors
    /// Rejects a missing or ineligible card or a second companion for a seat.
    pub fn seed_revealed_companion(
        &mut self,
        card: crate::object_identity::CardId,
    ) -> Result<(), GameError> {
        self.execution.seed_revealed_companion(card)?;
        Ok(())
    }

    /// Designate physical cards as commanders in a seeded game state.
    pub fn designate_commanders(&mut self, designated: BTreeSet<crate::object_identity::CardId>) {
        self.execution.designate_commanders(designated);
        self.execution.close_initial_companion_choices();
    }
    /// Set each seat's commander color identity (CR 903.4) for Commander-format mana abilities
    /// (e.g. Command Tower, Arcane Signet, Exotic Orchard resolving against opponent Command Tower).
    pub fn set_commander_color_identities(
        &mut self,
        identities: BTreeMap<SeatId, BTreeSet<crate::characteristics::Color>>,
    ) {
        self.execution.set_commander_color_identities(identities);
    }
    /// Record creatures hosted at `realm` (`Immersturm Battlefield`).
    pub fn set_hosted_by_realm(
        &mut self,
        realm: crate::object_identity::ObjectId,
        creatures: BTreeSet<crate::object_identity::ObjectId>,
    ) {
        self.execution.set_hosted_by_realm(realm, creatures);
    }
    /// Record left-to-right creature positioning order for `seat` (`Defender of the Queue`).
    pub fn set_creature_position_order(
        &mut self,
        seat: SeatId,
        order: Vec<crate::object_identity::ObjectId>,
    ) {
        self.execution.set_creature_position_order(seat, order);
    }
    /// Record an entry-chosen artist for a source permanent (`Drawn Together`).
    pub fn set_entry_chosen_artist(
        &mut self,
        source: crate::object_identity::ObjectId,
        artist: impl Into<String>,
    ) {
        self.execution.set_entry_chosen_artist(source, artist);
    }
    /// Record entry-chosen text/word/character/set/keyword for a source object.
    pub fn set_entry_chosen_text(
        &mut self,
        source: crate::object_identity::ObjectId,
        text: impl Into<String>,
    ) {
        self.execution.set_entry_chosen_text(source, text);
    }
    /// Record a deck-construction choice filter for `source` (`Convention Maro`).
    pub fn set_deck_choice_slot_filter(
        &mut self,
        source: crate::object_identity::ObjectId,
        slot: u8,
        filter: crate::program::ObjectFilter,
    ) {
        self.execution
            .set_deck_choice_slot_filter(source, slot, filter);
    }
    /// Record a deck-construction choice count expression for `seat` and `slot` (`Convention Maro`).
    pub fn set_deck_choice_slot_value(
        &mut self,
        seat: SeatId,
        slot: u8,
        value: crate::program::ValueExpr,
    ) {
        self.execution.set_deck_choice_slot_value(seat, slot, value);
    }
    /// Record a noted letter on `source` (`Abstract Iguanart`); returns `true` if newly noted.
    pub fn record_noted_letter(
        &mut self,
        source: crate::object_identity::ObjectId,
        letter: u8,
    ) -> bool {
        self.execution.record_noted_letter(source, letter)
    }
    /// Add a creature type to `seat`'s buddy list (`Champion of the Hareish`).
    pub fn add_buddy_list_type(
        &mut self,
        seat: SeatId,
        creature_type: spellwake_contracts::creature_types::CreatureTypeId,
    ) -> bool {
        self.execution.add_buddy_list_type(seat, creature_type)
    }
    /// Privileged native observation, not a seat-safe projection or mutable handle.
    pub fn execution(&self) -> &EffectWindow {
        &self.execution
    }
    /// Stick two permanents together into a single combined creature (e.g. `S.N.O.T.`).
    pub fn stick_objects_together(&mut self, a: ObjectId, b: ObjectId) {
        self.execution.stick_objects_together(a, b);
    }
    /// Attach a multi-host Aura (`EnchantRestriction::Multiple`, e.g. `Soulmates`) to multiple hosts.
    pub fn attach_multiple(&mut self, attachment: ObjectId, hosts: Vec<crate::targets::TargetRef>) {
        self.execution.attach_multiple(attachment, hosts);
    }
    /// Seed initial counters on a permanent in a constructed starting game state.
    pub fn seed_permanent_counter(
        &mut self,
        object: ObjectId,
        kind: crate::effects::CounterKind,
        count: spellwake_contracts::RulesInteger,
    ) -> Result<(), GameError> {
        self.execution
            .seed_permanent_counter(object, kind, count)
            .map_err(GameError::Effect)
    }
    /// Seed initial tapped status on a battlefield permanent in a constructed starting game state.
    pub fn seed_permanent_tapped(
        &mut self,
        object: ObjectId,
        tapped: bool,
    ) -> Result<(), GameError> {
        self.execution
            .seed_permanent_tapped(object, tapped)
            .map_err(GameError::Effect)
    }
    /// Seed the protector of a battlefield Siege/Battle permanent in a constructed starting game state.
    pub fn seed_battle_protector(
        &mut self,
        battle: ObjectId,
        protector: SeatId,
    ) -> Result<(), GameError> {
        self.execution
            .seed_battle_protector(battle, protector)
            .map_err(GameError::Effect)
    }
    /// Seed a player's starting speed (0..=4) in a constructed starting game state (CR 702.179).
    pub fn seed_player_speed(&mut self, seat: SeatId, speed: u8) {
        self.execution.seed_player_speed(seat, speed);
    }
    /// Seed a player's current life total in a constructed mid-game snapshot without changing starting life.
    pub fn seed_player_life(&mut self, seat: SeatId, total: spellwake_contracts::RulesInteger) {
        self.execution.seed_player_life(seat, total);
    }
    /// Seed a permanent's chosen entry color in a constructed mid-game snapshot (e.g. Swirl the Mists).
    pub fn seed_permanent_entry_color(
        &mut self,
        object: ObjectId,
        color: crate::characteristics::Color,
    ) {
        self.execution.seed_permanent_entry_color(object, color);
    }
    /// Seed a permanent's chosen entry creature type in a constructed mid-game snapshot (e.g. Arcane Adaptation).
    pub fn seed_permanent_entry_creature_type(
        &mut self,
        object: ObjectId,
        creature_type: spellwake_contracts::creature_types::CreatureTypeId,
    ) {
        self.execution
            .seed_permanent_entry_creature_type(object, creature_type);
    }
    /// Seed a battlefield permanent as a bestowed Aura (CR 702.103b) in a constructed starting state.
    pub fn seed_bestowed_aura(&mut self, object: ObjectId) -> Result<(), GameError> {
        self.execution
            .seed_bestowed_aura(object)
            .map_err(GameError::Effect)
    }
    /// Seed an already-resolved continuous effect on a battlefield permanent in a constructed
    /// starting game state (e.g. resolved Saga chapter grants).
    pub fn seed_continuous_effect(
        &mut self,
        object: ObjectId,
        controller: SeatId,
        parts: crate::characteristics::ResolvedParts,
        duration: crate::characteristics::ResolvedDuration,
    ) -> Result<(), GameError> {
        self.execution
            .seed_continuous_effect(object, controller, parts, duration)
            .map_err(GameError::Effect)
    }

    /// Record a pre-existing CR 607.2a linked-exile association when initializing a mid-game state.
    pub fn seed_linked_exile(&mut self, source: ObjectId, exiled: ObjectId) {
        self.execution.seed_linked_exile(source, exiled);
    }
    /// Seed a player's active dungeon room and optional initiative holder in a mid-game snapshot.
    pub fn seed_dungeon_state(
        &mut self,
        seat: SeatId,
        dungeon: crate::characteristics::DungeonId,
        room: u8,
        has_initiative: bool,
    ) {
        self.execution
            .seed_dungeon_state(seat, dungeon, room, has_initiative);
    }
    /// Seed initial face-down orientation on a permanent in a constructed starting game state.
    pub fn seed_permanent_face_down(
        &mut self,
        object: ObjectId,
        kind: Option<crate::face_down::FaceDownKind>,
    ) -> Result<(), GameError> {
        self.execution
            .seed_permanent_face_down(object, kind)
            .map_err(GameError::Effect)
    }
    /// Seed initial transformed (back-face-up) orientation on a transforming double-faced
    /// permanent in a constructed starting game state.
    pub fn seed_permanent_transformed(&mut self, object: ObjectId) -> Result<(), GameError> {
        self.execution
            .seed_permanent_transformed(object)
            .map_err(GameError::Effect)
    }
    /// Mark all currently controlled battlefield permanents of `controller` as controlled since turn start.
    pub fn seed_turn_start_control(&mut self, controller: SeatId) -> Result<(), GameError> {
        self.execution
            .seed_turn_start_control(controller)
            .map_err(GameError::Effect)
    }
    /// Seed floating mana into a player's mana pool in a constructed game setup.
    pub fn seed_floating_mana(
        &mut self,
        player: SeatId,
        mana_type: crate::mana::ManaType,
        amount: spellwake_contracts::RulesInteger,
    ) -> Result<(), GameError> {
        self.execution
            .seed_floating_mana(player, mana_type, amount)
            .map_err(GameError::Effect)
    }
    /// Seed a card (including an instant or sorcery) onto the battlefield face down.
    pub fn seed_card_face_down_on_battlefield(
        &mut self,
        card: crate::object_identity::CardId,
        controller: SeatId,
        kind: crate::face_down::FaceDownKind,
    ) -> Result<ObjectId, GameError> {
        self.execution
            .seed_card_face_down_on_battlefield(card, controller, kind)
            .map_err(GameError::Effect)
    }
    /// Seed a card onto the stack with a tracked `StackEntry` and `StackPayload`.
    pub fn seed_stack_spell(
        &mut self,
        card: crate::object_identity::CardId,
        controller: SeatId,
    ) -> Result<crate::stack_window::StackEntryId, GameError> {
        self.execution
            .seed_stack_spell(card, controller)
            .map_err(GameError::Effect)
    }
    pub fn turn(&self) -> Option<&TurnScheduler> {
        self.turn.as_ref()
    }
    pub fn opening(&self) -> Option<&OpeningState> {
        self.opening.as_ref()
    }
    pub fn entropy(&self) -> Option<&EntropyTape> {
        self.random.as_ref()
    }
    /// Active scheduler work; inspect the retained turn for historical terminal work.
    pub fn pending_turn_work(&self) -> Option<TurnWork> {
        if self.conclusion.is_some() {
            return None;
        }
        match self.turn.as_ref().map(TurnScheduler::stage) {
            Some(TurnStage::Work(work)) => Some(work),
            _ => None,
        }
    }
    /// Winner or draw from the common root conclusion.
    pub fn outcome(&self) -> Option<GameOutcome> {
        self.conclusion.as_ref().map(GameConclusion::outcome)
    }
    /// Checked losses still awaiting a departure or a root conclusion.
    pub fn pending_eliminations(&self) -> Vec<SeatId> {
        if self.conclusion.is_none() {
            self.execution
                .state_based_losses()
                .iter()
                .copied()
                .collect()
        } else {
            vec![]
        }
    }

    /// Tentatively apply one input, preserving the accepted root on rejection.
    ///
    /// # Errors
    /// Validates basis, actor and terminal status before command-specific work.
    /// Concession additionally rejects root revision exhaustion and unsupported
    /// suspended continuations.
    pub fn advance(&self, input: GameInput) -> Result<NativeCandidate, GameError> {
        self.advance_with_attack_mana(input)
    }

    fn advance_inner(&self, input: GameInput) -> Result<NativeCandidate, GameError> {
        self.validate_basis(&input.basis)?;
        if !self
            .execution
            .window()
            .participants()
            .contains(&input.actor)
        {
            return Err(GameError::UnknownActor);
        }
        if self.outcome().is_some() {
            return Err(GameError::GameEnded);
        }
        if matches!(input.command, GameCommand::Concede) {
            return self.concede(input.actor);
        }
        if !self.execution.state_based_losses().is_empty() {
            return Err(GameError::PlayerEliminationRequired);
        }
        let revision = self
            .basis
            .revision
            .checked_add(1)
            .ok_or(GameError::RevisionExhausted)?;
        if let Some(work) = self.pending_turn_work() {
            let work_reply = matches!(&input.command, GameCommand::Reply { .. })
                && self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| self.frame_matches_turn_work(&pending.frame, work));
            let attack_mana = work == TurnWork::DeclareAttackers
                && matches!(
                    input.command,
                    GameCommand::ActivateMana { .. }
                        | GameCommand::ActivateHybridMana { .. }
                        | GameCommand::ActivateManaWithBundle { .. }
                        | GameCommand::ActivateManaWithCostObjects { .. }
                        | GameCommand::ActivateManaForPlayer { .. }
                        | GameCommand::ActivateManaWithRestrictedPayment { .. }
                        | GameCommand::ActivateManaWithPayment { .. }
                );
            if !work_reply && !attack_mana {
                return Err(GameError::TurnWorkRequired(work));
            }
        }
        let mut next = self.clone();
        // CR 104.4b / 732.4: Any optional/non-pass player action or non-forced decision breaks
        // mandatory-loop continuity so player-controlled loops never false-draw.
        match (&self.pending, &input.command) {
            (_, GameCommand::Pass) => {}
            (Some(pending), GameCommand::Reply { .. })
                if self.is_forced_or_isomorphic_decision(&pending.frame) => {}
            _ => {
                next.mandatory_event_loop.reset();
            }
        }
        let close_companion_choice = self.pending.is_none()
            && self.execution.has_companion_choices()
            && !matches!(&input.command, GameCommand::RevealCompanion { .. });
        let mut facts = TransitionFacts::default();
        let mut mana_progress = None;
        let mut planar_choice = None;
        let progress = match (&self.pending, input.command) {
            (Some(pending), GameCommand::Reply { decision, choice }) => {
                if decision != pending.id {
                    return Err(GameError::WrongDecision);
                }
                if input.actor != pending.chooser {
                    return Err(GameError::WrongChooser);
                }
                if self.pending_turn_work() == Some(TurnWork::Draw)
                    && let Some(frame) = pending.frame.effect_decision()
                    && self.execution.draw_decision() == Some(frame.clone())
                {
                    next.execution.accept_draw_decision(
                        self.execution.revision(),
                        &frame,
                        input.actor,
                        choice,
                    )?;
                    next.pending = None;
                    None
                } else if let RuleFrame::OptionIndex(frame) = &pending.frame
                    && frame.is_planar()
                {
                    let DecisionReply::OptionIndex(index) = choice else {
                        return Err(EffectError::WrongDecisionKind.into());
                    };
                    let turn = self
                        .turn
                        .as_ref()
                        .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                    let transition =
                        self.execution
                            .resume_planar_roll(input.actor, turn, frame, index)?;
                    next.pending = None;
                    planar_choice = next.accept_execution(transition, &mut facts);
                    None
                } else if let RuleFrame::TransformOrder(frame) = &pending.frame
                    && self.pending_turn_work() == Some(TurnWork::Untap)
                {
                    let DecisionReply::TransformOrder(objects) = choice else {
                        return Err(EffectError::WrongDecisionKind.into());
                    };
                    next.execution.choose_transform_order(frame, objects)?;
                    next.pending = None;
                    None
                } else if let RuleFrame::UntapKeepTapped(frame) = &pending.frame
                    && self.pending_turn_work() == Some(TurnWork::Untap)
                {
                    let DecisionReply::UntapKeepTapped(objects) = choice else {
                        return Err(EffectError::WrongDecisionKind.into());
                    };
                    next.execution.choose_untap_keep_tapped(frame, objects)?;
                    next.pending = None;
                    None
                } else if let RuleFrame::Opening(frame) = &pending.frame {
                    next.reply_opening(frame, choice, &mut facts)?;
                    next.pending = None;
                    None
                } else if let RuleFrame::LibraryTop(frame) = &pending.frame
                    && frame.is_look_top()
                {
                    let selected = match choice {
                        DecisionReply::LibraryTop(crate::effects::LibraryTopReply::Search {
                            selected,
                        }) => selected.into_iter().collect(),
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchBattlefield {
                                selected_in_timestamp_order,
                            },
                        ) if frame.is_battlefield_batch_search() => selected_in_timestamp_order,
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchWithEntryColors {
                                selected,
                                colors,
                            },
                        ) if colors.is_empty() => selected,
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchWithEntryChoices {
                                selected,
                                choices,
                            },
                        ) if choices.is_empty() => selected,
                        _ => return Err(EffectError::WrongDecisionKind.into()),
                    };
                    let revealed = if frame.looked_card_is_revealed() && !selected.is_empty() {
                        Some(
                            selected
                                .iter()
                                .map(|id| {
                                    self.execution
                                        .window()
                                        .cards()
                                        .get(*id)
                                        .cloned()
                                        .ok_or(EffectError::UnknownObject)
                                })
                                .collect::<Result<Vec<_>, _>>()?,
                        )
                    } else {
                        None
                    };
                    let empty = EntropyTape::new(vec![]);
                    let (progress, entropy) = self.execution.resume_look_top(
                        self.execution.revision(),
                        frame,
                        input.actor,
                        selected,
                        self.random.as_ref().unwrap_or(&empty),
                    )?;
                    next.search_reveal = revealed.map(|cards| (revision, cards));
                    next.random = Some(entropy);
                    Some(progress)
                } else if let RuleFrame::LibraryTop(frame) = &pending.frame
                    && frame.kind() == crate::effects::LibraryChoiceKind::Search
                {
                    let empty = EntropyTape::new(vec![]);
                    let tape = self.random.as_ref().unwrap_or(&empty);
                    let (progress, shuffled, selected) = match choice {
                        DecisionReply::LibraryTop(crate::effects::LibraryTopReply::Search {
                            selected,
                        }) => {
                            let (progress, shuffled) = self.execution.resume_search(
                                self.execution.revision(),
                                frame,
                                input.actor,
                                selected,
                                &[],
                                &[],
                                tape,
                            )?;
                            (progress, shuffled, selected.into_iter().collect::<Vec<_>>())
                        }
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchHandGraveyard {
                                hand,
                                graveyard,
                            },
                        ) => {
                            let (progress, shuffled) =
                                self.execution.resume_hand_graveyard_search(
                                    self.execution.revision(),
                                    frame,
                                    input.actor,
                                    hand,
                                    graveyard,
                                    tape,
                                )?;
                            (
                                progress,
                                shuffled,
                                hand.into_iter().chain(graveyard).collect(),
                            )
                        }
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchSplit { battlefield, hand },
                        ) => {
                            let (progress, shuffled) = self.execution.resume_split_search(
                                self.execution.revision(),
                                frame,
                                input.actor,
                                (battlefield, hand),
                                &[],
                                &[],
                                tape,
                            )?;
                            (
                                progress,
                                shuffled,
                                battlefield.into_iter().chain(hand).collect(),
                            )
                        }
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchBattlefield {
                                selected_in_timestamp_order,
                            },
                        ) => {
                            let (progress, shuffled) = self.execution.resume_battlefield_search(
                                self.execution.revision(),
                                frame,
                                input.actor,
                                selected_in_timestamp_order.clone(),
                                &[],
                                &[],
                                tape,
                            )?;
                            (progress, shuffled, selected_in_timestamp_order)
                        }
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchWithEntryColors {
                                selected,
                                colors,
                            },
                        ) => {
                            let (progress, shuffled) =
                                if frame.is_bounded_batch_search() && colors.is_empty() {
                                    self.execution.resume_bounded_batch_search(
                                        self.execution.revision(),
                                        frame,
                                        input.actor,
                                        selected.clone(),
                                        tape,
                                    )?
                                } else if frame.is_split_search() && selected.len() <= 2 {
                                    self.execution.resume_split_search(
                                        self.execution.revision(),
                                        frame,
                                        input.actor,
                                        (selected.first().copied(), selected.get(1).copied()),
                                        &colors,
                                        &[],
                                        tape,
                                    )?
                                } else if frame.is_battlefield_batch_search() {
                                    self.execution.resume_battlefield_search(
                                        self.execution.revision(),
                                        frame,
                                        input.actor,
                                        selected.clone(),
                                        &colors,
                                        &[],
                                        tape,
                                    )?
                                } else if selected.len() <= 1 {
                                    self.execution.resume_search(
                                        self.execution.revision(),
                                        frame,
                                        input.actor,
                                        selected.first().copied(),
                                        &colors,
                                        &[],
                                        tape,
                                    )?
                                } else {
                                    return Err(EffectError::WrongDecisionKind.into());
                                };
                            (progress, shuffled, selected)
                        }
                        DecisionReply::LibraryTop(
                            crate::effects::LibraryTopReply::SearchWithEntryChoices {
                                selected,
                                choices,
                            },
                        ) => {
                            let mut colors = Vec::new();
                            let mut reveals = Vec::new();
                            for (object, choice) in choices {
                                match choice {
                                    crate::land::EntryChoice::Color(color) => {
                                        colors.push((object, color))
                                    }
                                    crate::land::EntryChoice::Reveal(card) => {
                                        reveals.push((object, card))
                                    }
                                    crate::land::EntryChoice::Opponent(_)
                                    | crate::land::EntryChoice::Players(_)
                                    | crate::land::EntryChoice::Chapter(_)
                                    | crate::land::EntryChoice::CreatureType(_)
                                    | crate::land::EntryChoice::CardName(_)
                                    | crate::land::EntryChoice::PayLife(_)
                                    | crate::land::EntryChoice::OptionIndex(_)
                                    | crate::land::EntryChoice::Text(_) => {
                                        return Err(EffectError::WrongDecisionKind.into());
                                    }
                                }
                            }
                            let (progress, shuffled) = if frame.is_bounded_batch_search()
                                && colors.is_empty()
                                && reveals.is_empty()
                            {
                                self.execution.resume_bounded_batch_search(
                                    self.execution.revision(),
                                    frame,
                                    input.actor,
                                    selected.clone(),
                                    tape,
                                )?
                            } else if frame.is_split_search() && selected.len() <= 2 {
                                self.execution.resume_split_search(
                                    self.execution.revision(),
                                    frame,
                                    input.actor,
                                    (selected.first().copied(), selected.get(1).copied()),
                                    &colors,
                                    &reveals,
                                    tape,
                                )?
                            } else if frame.is_battlefield_batch_search() {
                                self.execution.resume_battlefield_search(
                                    self.execution.revision(),
                                    frame,
                                    input.actor,
                                    selected.clone(),
                                    &colors,
                                    &reveals,
                                    tape,
                                )?
                            } else if selected.len() <= 1 {
                                self.execution.resume_search(
                                    self.execution.revision(),
                                    frame,
                                    input.actor,
                                    selected.first().copied(),
                                    &colors,
                                    &reveals,
                                    tape,
                                )?
                            } else {
                                return Err(EffectError::WrongDecisionKind.into());
                            };
                            (progress, shuffled, selected)
                        }
                        _ => return Err(EffectError::WrongDecisionKind.into()),
                    };
                    let reveal_selected = self.execution.search_reveals_selected()?;
                    let revealed = if reveal_selected {
                        selected
                            .into_iter()
                            .map(|id| {
                                self.execution
                                    .window()
                                    .cards()
                                    .get(id)
                                    .cloned()
                                    .ok_or(EffectError::UnknownObject)
                            })
                            .collect::<Result<Vec<_>, _>>()?
                    } else {
                        Vec::new()
                    };
                    next.search_reveal = (!revealed.is_empty()).then_some((revision, revealed));
                    if let Some((entropy, shuffle)) = shuffled {
                        next.random = Some(entropy);
                        facts.shuffle_journal.push(shuffle);
                    }
                    Some(progress)
                } else if let RuleFrame::ManaColor(frame) = &pending.frame {
                    let DecisionReply::ManaColor(color) = choice else {
                        return Err(EffectError::WrongDecisionKind.into());
                    };
                    next.execution.set_cost_entropy(next.random.clone());
                    let completed = next.execution.resume_mana_color_with_rules(
                        next.execution.revision(),
                        frame,
                        input.actor,
                        color,
                    )?;
                    match completed {
                        crate::effects::ManaColorResolution::Complete(completed) => {
                            mana_progress = Some(completed.map_result(|production| {
                                ManaActivationResult::Complete { production }
                            }));
                            None
                        }
                        crate::effects::ManaColorResolution::Pending(progress) => {
                            mana_progress = Some(progress);
                            None
                        }
                        crate::effects::ManaColorResolution::Damage {
                            production,
                            progress,
                        } => {
                            facts.mana_production = Some(production);
                            Some(progress)
                        }
                    }
                } else {
                    next.execution.set_cost_entropy(next.random.clone());
                    Some(
                        next.execution.resume_rule(
                            next.execution.revision(),
                            &pending
                                .frame
                                .effect_decision()
                                .ok_or(EffectError::WrongDecisionKind)?,
                            input.actor,
                            choice,
                            self.turn.as_ref(),
                        )?,
                    )
                }
            }
            (Some(pending), GameCommand::ActivateMana { source, ability })
                if self.execution.is_paying_attack_cost()
                    || matches!(
                        pending.frame,
                        RuleFrame::ResolutionPayment(_)
                            | RuleFrame::CastRecovery(_)
                            | RuleFrame::Combat(crate::combat::CombatDecision::Attackers(_))
                            | RuleFrame::LibraryTop(_)
                    ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                let mana_actor = match &pending.frame {
                    RuleFrame::LibraryTop(frame) => frame.searched_library_owner(),
                    RuleFrame::CastRecovery(frame) => frame.payer(),
                    _ => input.actor,
                };
                mana_progress = Some(self.execution.begin_mana_activation(
                    self.execution.revision(),
                    mana_actor,
                    source,
                    ability,
                )?);
                None
            }
            (
                Some(pending),
                GameCommand::ActivateManaWithCostObjects {
                    source,
                    ability,
                    objects,
                },
            ) if self.execution.is_paying_attack_cost()
                || matches!(
                    pending.frame,
                    RuleFrame::ResolutionPayment(_)
                        | RuleFrame::CastRecovery(_)
                        | RuleFrame::Combat(crate::combat::CombatDecision::Attackers(_))
                        | RuleFrame::LibraryTop(_)
                ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                let mana_actor = match &pending.frame {
                    RuleFrame::LibraryTop(frame) => frame.searched_library_owner(),
                    RuleFrame::CastRecovery(frame) => frame.payer(),
                    _ => input.actor,
                };
                mana_progress = Some(self.execution.begin_mana_activation_with_cost_objects(
                    self.execution.revision(),
                    mana_actor,
                    source,
                    ability,
                    &objects,
                )?);
                None
            }
            (
                Some(pending),
                GameCommand::ActivateManaForPlayer {
                    source,
                    ability,
                    recipient,
                },
            ) if self.execution.is_paying_attack_cost()
                || matches!(
                    pending.frame,
                    RuleFrame::ResolutionPayment(_) | RuleFrame::CastRecovery(_)
                ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                mana_progress = Some(self.execution.begin_mana_activation_for_player(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    recipient,
                )?);
                None
            }
            (
                Some(pending),
                GameCommand::ActivateManaWithRestrictedPayment {
                    source,
                    ability,
                    payment,
                    restricted_mana,
                    bundle,
                },
            ) if self.execution.is_paying_attack_cost()
                || matches!(
                    pending.frame,
                    RuleFrame::ResolutionPayment(_) | RuleFrame::CastRecovery(_)
                ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                mana_progress = Some(
                    self.execution
                        .begin_mana_activation_with_restricted_payment(
                            self.execution.revision(),
                            input.actor,
                            source,
                            ability,
                            &payment,
                            &restricted_mana,
                            bundle.as_ref(),
                        )?,
                );
                None
            }
            (None, GameCommand::Concede) => return Err(GameError::UnexpectedKernelPhase),
            (
                Some(pending),
                GameCommand::ActivateManaWithPayment {
                    source,
                    ability,
                    payment,
                },
            ) if self.execution.is_paying_attack_cost()
                || matches!(
                    pending.frame,
                    RuleFrame::ResolutionPayment(_) | RuleFrame::CastRecovery(_)
                ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                mana_progress = Some(self.execution.begin_mana_activation_with_payment(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &payment,
                )?);
                None
            }
            (
                Some(pending),
                GameCommand::ActivateHybridMana {
                    source,
                    ability,
                    payment,
                    bundle,
                },
            ) if self.execution.is_paying_attack_cost()
                || matches!(
                    pending.frame,
                    RuleFrame::ResolutionPayment(_) | RuleFrame::CastRecovery(_)
                ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                mana_progress = Some(self.execution.begin_hybrid_mana_activation(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &payment,
                    &bundle,
                )?);
                None
            }
            (
                Some(pending),
                GameCommand::ActivateManaWithBundle {
                    source,
                    ability,
                    bundle,
                },
            ) if self.execution.is_paying_attack_cost()
                || matches!(
                    pending.frame,
                    RuleFrame::ResolutionPayment(_) | RuleFrame::CastRecovery(_)
                ) =>
            {
                if !self
                    .execution
                    .can_activate_mana_for_pending(input.actor, pending.chooser)
                {
                    return Err(GameError::WrongChooser);
                }
                mana_progress = Some(self.execution.begin_mana_activation_with_bundle(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &bundle,
                )?);
                None
            }
            (
                Some(pending),
                command @ (GameCommand::CastWithResources { .. }
                | GameCommand::Cast { .. }
                | GameCommand::CastPaid { .. }
                | GameCommand::CastUntargeted { .. }),
            ) if matches!(&pending.frame, RuleFrame::LibraryTop(frame) if frame.is_active_library_search(input.actor)) =>
            {
                let RuleFrame::LibraryTop(frame) = &pending.frame else {
                    return Err(GameError::UnexpectedKernelPhase);
                };
                next.cast_while_searching_in_advance(
                    &self.execution,
                    self.turn.as_ref(),
                    revision,
                    input.actor,
                    command,
                    frame,
                    &mut facts,
                )?;
                None
            }
            (Some(_), _) => return Err(GameError::DecisionRequired),
            (None, GameCommand::Reply { .. }) => return Err(GameError::NoDecision),
            #[cfg(debug_assertions)]
            (None, GameCommand::Developer(change)) => {
                next.execution.apply_developer(input.actor, change)?;
                next.developer_adjusted = true;
                None
            }
            (None, GameCommand::Pass) => {
                next.execution = SealedExecution::from_window(
                    self.execution
                        .pass(self.execution.revision(), input.actor)?,
                );
                None
            }
            (
                None,
                GameCommand::PayToIgnoreStatic {
                    source,
                    ability,
                    payment,
                },
            ) => {
                let turn = self.turn.as_ref();
                let transition = self.execution.pay_to_ignore_static(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    payment.as_ref(),
                    turn,
                )?;
                next.accept_execution(transition, &mut facts);
                None
            }
            (
                None,
                command @ (GameCommand::Plot { .. }
                | GameCommand::Foretell { .. }
                | GameCommand::Suspend { .. }),
            ) => {
                let (action, source, payment) = match command {
                    GameCommand::Plot { source, payment } => {
                        (crate::effects::ExileHandAction::Plot, source, payment)
                    }
                    GameCommand::Foretell { source, payment } => {
                        (crate::effects::ExileHandAction::Foretell, source, payment)
                    }
                    GameCommand::Suspend { source, payment } => {
                        (crate::effects::ExileHandAction::Suspend, source, payment)
                    }
                    _ => return Err(GameError::UnexpectedKernelPhase),
                };
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let transition = self.execution.exile_from_hand(
                    action,
                    self.execution.revision(),
                    input.actor,
                    source,
                    payment.as_ref(),
                    turn,
                )?;
                next.accept_execution(transition, &mut facts);
                None
            }
            (None, GameCommand::RollPlanarDie) => {
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let (faces, entropy) = next.execution.planar_die_faces(
                    input.actor,
                    self.random.as_ref().ok_or(EntropyError::Exhausted)?,
                )?;
                let transition = next
                    .execution
                    .roll_planar_die_action(input.actor, turn, faces)?;
                next.random = Some(entropy);
                planar_choice = next.accept_execution(transition, &mut facts);
                None
            }
            (None, GameCommand::DiscardSpecialAction { source }) => {
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let transition = self.execution.discard_from_hand_special_action(
                    self.execution.revision(),
                    input.actor,
                    source,
                    turn,
                )?;
                next.accept_execution(transition, &mut facts);
                None
            }
            (None, GameCommand::RevealCompanion { card }) => {
                let transition = self.execution.reveal_companion(
                    self.execution.revision(),
                    input.actor,
                    card,
                )?;
                next.accept_execution(transition, &mut facts);
                None
            }
            (None, GameCommand::CompanionPutIntoHand { card, payment }) => {
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let transition = self.execution.companion_put_into_hand(
                    self.execution.revision(),
                    input.actor,
                    card,
                    payment.as_ref(),
                    turn,
                )?;
                next.accept_execution(transition, &mut facts);
                None
            }
            (
                None,
                GameCommand::Ninjutsu {
                    source,
                    ability,
                    attacker,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        source,
                        ability,
                        chosen_x: None,
                        origin: crate::activated::ActivationOrigin::Ninjutsu(attacker),
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::Augment {
                    source,
                    host,
                    payment,
                },
            ) => {
                let augmented = self.execution.activate_augment(
                    self.execution.revision(),
                    input.actor,
                    source,
                    host,
                    payment.as_ref(),
                    self.turn.as_ref(),
                )?;
                let receipt = next.accept_execution(augmented, &mut facts);
                facts.mana_payment = Some(receipt);
                None
            }
            (None, GameCommand::PlayLand { land }) => {
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let schedule = turn.record_land_play_for(
                    input.actor,
                    &self.execution.land_play_allowance(input.actor)?,
                )?;
                let progress = self.execution.begin_land_play(
                    self.execution.revision(),
                    input.actor,
                    land,
                    turn,
                    None,
                )?;
                next.turn = Some(schedule);
                Some(progress)
            }
            (None, GameCommand::PlayLandWithEntryColor { land, color }) => {
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let schedule = turn.record_land_play_for(
                    input.actor,
                    &self.execution.land_play_allowance(input.actor)?,
                )?;
                let progress = self.execution.begin_land_play(
                    self.execution.revision(),
                    input.actor,
                    land,
                    turn,
                    Some(crate::land::EntryChoice::Color(color)),
                )?;
                next.turn = Some(schedule);
                Some(progress)
            }
            (None, GameCommand::PlayLandWithEntryReveal { land, reveal }) => {
                let turn = self
                    .turn
                    .as_ref()
                    .ok_or(EffectError::Timing(TimingError::TurnRequired))?;
                let schedule = turn.record_land_play_for(
                    input.actor,
                    &self.execution.land_play_allowance(input.actor)?,
                )?;
                let progress = self.execution.begin_land_play(
                    self.execution.revision(),
                    input.actor,
                    land,
                    turn,
                    Some(crate::land::EntryChoice::Reveal(reveal)),
                )?;
                next.turn = Some(schedule);
                Some(progress)
            }
            (
                None,
                GameCommand::ActivateEmblem {
                    emblem,
                    creature,
                    payment,
                },
            ) => Some(next.execution.activate_sacrifice_emblem(
                input.actor,
                emblem,
                creature,
                payment.as_ref(),
                next.turn.as_ref(),
            )?),
            (
                None,
                GameCommand::ActivatePermanentTargets {
                    source,
                    ability,
                    targets,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        source,
                        ability,
                        chosen_x: None,
                        granting_effect: None,
                        origin: crate::activated::ActivationOrigin::PermanentTargets(targets),
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateSlotTargets {
                    source,
                    ability,
                    slot_targets,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        source,
                        ability,
                        chosen_x: None,
                        granting_effect: None,
                        origin: crate::activated::ActivationOrigin::slot_targets(slot_targets),
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateWithRestrictedMana {
                    source,
                    ability,
                    granting_effect,
                    origin,
                    chosen_x,
                    payment,
                    restricted_mana,
                },
            ) => {
                next.activate_for_input_restricted(
                    input.actor,
                    crate::activated::ActivationRequest {
                        source,
                        ability,
                        granting_effect,
                        chosen_x,
                        origin,
                    },
                    payment,
                    &restricted_mana,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateWithCostObjects {
                    source,
                    ability,
                    granting_effect,
                    target,
                    objects,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect,
                        source,
                        ability,
                        chosen_x: None,
                        origin: crate::activated::ActivationOrigin::SelectedCost {
                            target,
                            objects,
                        },
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateGranted {
                    source,
                    effect,
                    target,
                    payment,
                },
            ) => {
                let origin = target.map_or(
                    crate::activated::ActivationOrigin::Untargeted,
                    crate::activated::ActivationOrigin::Targeted,
                );
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        source,
                        ability: ActivatedAbilityId(0),
                        chosen_x: None,
                        granting_effect: Some(effect),
                        origin,
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateLoyaltyX {
                    source,
                    ability,
                    target,
                    chosen_x,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Targeted(target),
                        chosen_x: Some(chosen_x),
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateAbility {
                    source,
                    ability,
                    target,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Targeted(target),
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateModalAbility {
                    source,
                    ability,
                    modes,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Modal(modes),
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateUntargetedAbility {
                    source,
                    ability,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Untargeted,
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::Cycle {
                    source,
                    ability,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Cycling,
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::CycleWithX {
                    source,
                    ability,
                    chosen_x,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: Some(chosen_x),
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Cycling,
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::Transmute {
                    source,
                    ability,
                    payment,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Transmute,
                    },
                    payment,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateWithCreatures {
                    source,
                    ability,
                    creatures,
                },
            ) => {
                next.activate_for_input(
                    input.actor,
                    crate::activated::ActivationRequest {
                        granting_effect: None,
                        chosen_x: None,
                        source,
                        ability,
                        origin: crate::activated::ActivationOrigin::Contributors(creatures),
                    },
                    None,
                    &mut facts,
                )?;
                None
            }
            (
                None,
                GameCommand::ActivateManaWithBundle {
                    source,
                    ability,
                    bundle,
                },
            ) => {
                mana_progress = Some(self.execution.begin_mana_activation_with_bundle(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &bundle,
                )?);
                None
            }
            (
                None,
                GameCommand::ActivateHybridMana {
                    source,
                    ability,
                    payment,
                    bundle,
                },
            ) => {
                mana_progress = Some(self.execution.begin_hybrid_mana_activation(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &payment,
                    &bundle,
                )?);
                None
            }
            (
                None,
                GameCommand::ActivateManaWithPayment {
                    source,
                    ability,
                    payment,
                },
            ) => {
                mana_progress = Some(self.execution.begin_mana_activation_with_payment(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &payment,
                )?);
                None
            }
            (None, GameCommand::ActivateMana { source, ability }) => {
                mana_progress = Some(self.execution.begin_mana_activation(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                )?);
                None
            }
            (
                None,
                GameCommand::ActivateManaWithCostObjects {
                    source,
                    ability,
                    objects,
                },
            ) => {
                mana_progress = Some(self.execution.begin_mana_activation_with_cost_objects(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    &objects,
                )?);
                None
            }
            (
                None,
                GameCommand::ActivateManaForPlayer {
                    source,
                    ability,
                    recipient,
                },
            ) => {
                mana_progress = Some(self.execution.begin_mana_activation_for_player(
                    self.execution.revision(),
                    input.actor,
                    source,
                    ability,
                    recipient,
                )?);
                None
            }
            (
                None,
                GameCommand::ActivateManaWithRestrictedPayment {
                    source,
                    ability,
                    payment,
                    restricted_mana,
                    bundle,
                },
            ) => {
                mana_progress = Some(
                    self.execution
                        .begin_mana_activation_with_restricted_payment(
                            self.execution.revision(),
                            input.actor,
                            source,
                            ability,
                            &payment,
                            &restricted_mana,
                            bundle.as_ref(),
                        )?,
                );
                None
            }
            (
                None,
                GameCommand::CastWithResources {
                    spell,
                    target,
                    payment,
                },
            ) => {
                next.execution.set_cost_entropy(next.random.clone());
                let cast = next.execution.cast_with_resources(
                    next.execution.revision(),
                    input.actor,
                    spell,
                    target,
                    payment,
                    self.turn.as_ref(),
                )?;
                let payment = next.accept_execution(cast, &mut facts);
                if !next.execution.has_deferred_payment() {
                    facts.mana_payment = Some(payment);
                }
                None
            }
            (
                None,
                GameCommand::CastFaceDown {
                    spell,
                    kind,
                    payment,
                },
            ) => {
                next.execution.set_cost_entropy(next.random.clone());
                let cast = next.execution.cast_face_down(
                    next.execution.revision(),
                    input.actor,
                    spell,
                    kind,
                    payment,
                    self.turn.as_ref(),
                )?;
                let payment = next.accept_execution(cast, &mut facts);
                if !next.execution.has_deferred_payment() {
                    facts.mana_payment = Some(payment);
                }
                None
            }
            (
                None,
                GameCommand::TurnFaceUp {
                    permanent,
                    ability,
                    payment,
                    selected_objects,
                },
            ) => {
                let action = self.execution.turn_face_up_with_objects(
                    self.execution.revision(),
                    input.actor,
                    permanent,
                    ability,
                    payment.as_ref(),
                    &selected_objects,
                    self.turn.as_ref(),
                )?;
                next.accept_execution(action, &mut facts);
                None
            }
            (None, GameCommand::Cast { spell, target }) => {
                next.execution.set_cost_entropy(next.random.clone());
                let cast = next.execution.cast_on_turn(
                    next.execution.revision(),
                    input.actor,
                    spell,
                    Some(target),
                    None,
                    self.turn.as_ref(),
                )?;
                let payment = next.accept_execution(cast, &mut facts);
                if !next.execution.has_deferred_payment() {
                    facts.mana_payment = Some(payment);
                }
                None
            }
            (
                None,
                GameCommand::CastPaid {
                    spell,
                    target,
                    payment,
                },
            ) => {
                next.execution.set_cost_entropy(next.random.clone());
                let cast = next.execution.cast_on_turn(
                    next.execution.revision(),
                    input.actor,
                    spell,
                    Some(target),
                    Some(payment),
                    self.turn.as_ref(),
                )?;
                let payment = next.accept_execution(cast, &mut facts);
                if !next.execution.has_deferred_payment() {
                    facts.mana_payment = Some(payment);
                }
                None
            }
            (None, GameCommand::CastUntargeted { spell, payment }) => {
                next.execution.set_cost_entropy(next.random.clone());
                let cast = next.execution.cast_on_turn(
                    next.execution.revision(),
                    input.actor,
                    spell,
                    None,
                    payment,
                    self.turn.as_ref(),
                )?;
                let payment = next.accept_execution(cast, &mut facts);
                if !next.execution.has_deferred_payment() {
                    facts.mana_payment = Some(payment);
                }
                None
            }
        };
        next.basis.revision = revision;
        if let Some(frame) = planar_choice {
            next.bind_decision(RuleFrame::OptionIndex(frame))?;
        }
        if let Some(progress) = progress {
            next.accept_rule_progress(progress, &mut facts)?;
        }
        if let Some(progress) = mana_progress {
            next.accept_mana_progress(progress, &mut facts)?;
        }
        // A seat cannot defer its choice after using or passing its first priority.
        if close_companion_choice {
            next.execution.close_companion_choice(input.actor);
        }
        let mut next = next.drive(&mut facts)?;
        next.capture_face_down_reveals(&facts.rules_journal);
        next.finalize_checked_losses();
        next.execution.seal();
        Ok(NativeCandidate {
            base: CandidateBase::Advance(self.basis.clone()),
            next,
            facts,
        })
    }
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn cast_while_searching_in_advance(
        &mut self,
        source_exec: &EffectWindow,
        turn: Option<&TurnScheduler>,
        revision: u64,
        actor: SeatId,
        command: GameCommand,
        frame: &crate::effects::LibraryTopFrame,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let (spell, target, payment) = match command {
            GameCommand::CastWithResources {
                spell,
                target,
                payment,
            } => (spell, target, payment),
            GameCommand::Cast { spell, target } => {
                (spell, Some(target), crate::mana::CastingPayment::default())
            }
            GameCommand::CastPaid {
                spell,
                target,
                payment,
            } => (
                spell,
                Some(target),
                crate::mana::CastingPayment {
                    mana: Some(payment),
                    ..crate::mana::CastingPayment::default()
                },
            ),
            GameCommand::CastUntargeted { spell, payment } => (
                spell,
                None,
                crate::mana::CastingPayment {
                    mana: payment,
                    ..crate::mana::CastingPayment::default()
                },
            ),
            _ => return Err(GameError::UnexpectedKernelPhase),
        };
        let mut source_exec_with_entropy = source_exec.clone();
        source_exec_with_entropy.set_cost_entropy(self.random.clone());
        let (cast, updated_frame) = source_exec_with_entropy.cast_while_searching_library(
            source_exec_with_entropy.revision(),
            actor,
            spell,
            target,
            payment,
            turn,
            frame,
        )?;
        let payment = self.accept_execution(cast, facts);
        if !self.execution.has_deferred_payment() {
            facts.mana_payment = Some(payment);
        }
        self.basis.revision = revision;
        if let Some(frame) = self.execution.pending_resolution_decision() {
            self.bind_decision(frame.into())?;
        } else {
            self.bind_decision(RuleFrame::LibraryTop(updated_frame))?;
        }
        Ok(())
    }

    fn validate_basis(&self, basis: &GameBasis) -> Result<(), GameError> {
        if basis.game != self.basis.game {
            return Err(GameError::WrongGame);
        }
        if basis.context != self.basis.context {
            return Err(GameError::WrongContext);
        }
        if basis.epoch != self.basis.epoch {
            return Err(GameError::WrongEpoch);
        }
        if basis.revision != self.basis.revision {
            return Err(GameError::StaleRevision);
        }
        Ok(())
    }
    fn frame_matches_turn_work(&self, frame: &RuleFrame, work: TurnWork) -> bool {
        if work == TurnWork::DeclareAttackers
            && self.execution.has_attack_mana_child()
            && matches!(
                frame,
                RuleFrame::ManaColor(_) | RuleFrame::Damage(_) | RuleFrame::ZoneReplacement(_)
            )
        {
            return true;
        }
        match (frame, work) {
            (
                RuleFrame::DrawReplacement(_)
                | RuleFrame::ZoneReplacement(_)
                | RuleFrame::OptionalEffect(_),
                TurnWork::Draw,
            ) => self.execution.draw_decision() == frame.effect_decision(),
            (RuleFrame::TransformOrder(_) | RuleFrame::UntapKeepTapped(_), TurnWork::Untap) => true,
            (
                RuleFrame::EntryChoice(_)
                | RuleFrame::LinkedReturnOrder(_)
                | RuleFrame::LinkedAuraChoice(_),
                _,
            ) => self.execution.has_pending_cost_or_linked(),
            (RuleFrame::ZoneReplacement(_), _) if self.execution.has_pending_cost_or_linked() => {
                true
            }
            (RuleFrame::PromptChoice(_), _) if self.execution.has_pending_mana_conversion() => true,
            (RuleFrame::OptionalEffect(_), TurnWork::Cleanup)
                if self.execution.has_pending_turn_replacement() =>
            {
                true
            }
            (RuleFrame::ZoneReplacement(frame), TurnWork::Cleanup)
                if self.execution.has_check_replacement_work() =>
            {
                matches!(frame.cause(),crate::occurrence::EventCause::CleanupDiscard {boundary:CheckBoundary::Cleanup(position),..}|crate::occurrence::EventCause::StateBasedActions {boundary:CheckBoundary::Cleanup(position),..} if self.turn.as_ref().is_some_and(|turn|turn.position()==*position))
            }
            (RuleFrame::Checks(frame), TurnWork::Cleanup) => {
                matches!(frame.boundary(), CheckBoundary::Cleanup(position)
                    if self.turn.as_ref().is_some_and(|turn| turn.position() == position))
            }
            (RuleFrame::Combat(CombatDecision::Attackers(_)), TurnWork::DeclareAttackers)
            | (RuleFrame::Combat(CombatDecision::Blockers(_)), TurnWork::DeclareBlockers) => true,
            (
                RuleFrame::Combat(CombatDecision::DamageAssignments(frame)),
                TurnWork::CombatDamage { additional },
            ) => self.turn.as_ref().is_some_and(|turn| {
                frame.position() == turn.position()
                    && frame.position().additional_damage == additional
            }),
            (
                RuleFrame::Damage(_)
                | RuleFrame::ZoneReplacement(_)
                | RuleFrame::RevealedPiles(_)
                | RuleFrame::Proliferate(_),
                TurnWork::CombatDamage { additional },
            ) => {
                matches!(self.execution.original_damage_origin(), Some(DamageOrigin::Combat { position })
                    if self.turn.as_ref().is_some_and(|turn| position == turn.position() && position.additional_damage == additional))
            }
            _ => false,
        }
    }
    /// Adopt every child append before the next owning operation or scheduler work.
    fn activate_for_input(
        &mut self,
        actor: SeatId,
        request: crate::activated::ActivationRequest,
        payment: Option<ManaPayment>,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        self.activate_for_input_restricted(actor, request, payment, &[], facts)
    }
    fn activate_for_input_restricted(
        &mut self,
        actor: SeatId,
        request: crate::activated::ActivationRequest,
        payment: Option<ManaPayment>,
        restricted: &[crate::mana::RestrictedManaSpend],
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let loop_fp = self.execution.fragmented_loop_fingerprint();
        let loop_key = (request.source, request.ability, request.origin.clone());
        if self.execution.window().entries().is_empty()
            && self.execution.is_active_seat(actor)
            && let Some(prev_idx) =
                self.fragmented_loop_history
                    .iter()
                    .position(|(seat, fp, src, ab, orig)| {
                        *seat == actor
                            && *fp == loop_fp
                            && *src == loop_key.0
                            && *ab == loop_key.1
                            && *orig == loop_key.2
                    })
            && self.fragmented_loop_history[(prev_idx + 1)..]
                .iter()
                .any(|(seat, ..)| *seat != actor)
        {
            return Err(GameError::FragmentedLoopMustDeviate);
        }
        self.execution.set_cost_entropy(self.random.clone());
        let activated = self.execution.activate_ability_on_turn_restricted(
            self.execution.revision(),
            actor,
            request,
            payment,
            restricted,
            self.turn.as_ref(),
        )?;
        let result = self.accept_execution(activated, facts);
        if self.execution.window().entries().len() == 1 {
            self.fragmented_loop_history
                .push((actor, loop_fp, loop_key.0, loop_key.1, loop_key.2));
        }
        if !self.execution.has_deferred_payment() {
            facts.mana_payment = Some(result.payment);
            facts.ability_activation = Some(result.activation);
        }
        Ok(())
    }
    fn accept_execution<R>(
        &mut self,
        transition: RulesTransition<EffectWindow, R>,
        facts: &mut TransitionFacts,
    ) -> R {
        let (mut state, result, append) = transition.into_boxed_parts();
        facts.rules_journal.append(append);
        let executed_stops = state.take_executed_life_stops();
        if !executed_stops.is_empty() {
            self.mandatory_event_loop
                .merge_executed_life_stops(executed_stops);
        }
        if let Some(entropy) = state.take_cost_entropy() {
            self.random = Some(entropy);
        }
        self.execution = SealedExecution::from_box(state);
        result
    }
    fn accept_rule_progress(
        &mut self,
        progress: RuleProgress,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let (mut state, result, append) = progress.into_boxed_parts();
        facts.rules_journal.append(append);
        let executed_stops = state.take_executed_life_stops();
        if !executed_stops.is_empty() {
            self.mandatory_event_loop
                .merge_executed_life_stops(executed_stops);
        }
        if let Some(entropy) = state.take_cost_entropy() {
            self.random = Some(entropy);
        }
        if let Some(record) = state.take_completed_land_play() {
            facts.land_play = Some(record);
        }
        for seat in state.take_resolution_land_plays_consumed() {
            if let Some(turn) = self.turn.as_ref()
                && let Ok(allowance) = state.land_play_allowance(seat)
                && let Ok(updated) = turn.record_land_play_for(seat, &allowance)
            {
                self.turn = Some(updated);
            }
        }
        if let Some((entropy, shuffle)) = state.take_completed_search_shuffle() {
            self.random = Some(entropy);
            facts.shuffle_journal.push(shuffle);
        }
        if let Some((payment, activation)) = state.take_completed_deferred_receipts() {
            facts.mana_payment = Some(payment);
            facts.ability_activation = activation;
        }
        match result {
            RuleResult::Complete {
                completion,
                checks,
                draws,
                journal,
                declarations,
                assignments,
                permanent_entry: entry,
            } => {
                facts.check_journal.append(checks);
                facts.draw_journal.append(draws);
                facts
                    .draw_journal
                    .events
                    .extend(state.take_inline_replacement_draw_events());
                facts.damage_journal.append(journal);
                facts.combat_declarations.extend(declarations);
                facts.combat_assignments.extend(assignments);
                let schedule = match completion {
                    RuleCompletion::Checks(completed) => {
                        if entry.is_some() {
                            return Err(GameError::UnexpectedKernelPhase);
                        }
                        match completed.boundary() {
                            CheckBoundary::Priority
                                if state.take_end_turn_jump()
                                    && state.state_based_losses().is_empty() =>
                            {
                                Some(
                                    self.turn
                                        .as_ref()
                                        .ok_or(GameError::UnexpectedKernelPhase)?
                                        .jump_to_cleanup()?,
                                )
                            }
                            CheckBoundary::Priority
                                if state.take_end_combat_phase_jump()
                                    && state.state_based_losses().is_empty() =>
                            {
                                Some(
                                    self.turn
                                        .as_ref()
                                        .ok_or(GameError::UnexpectedKernelPhase)?
                                        .jump_to_postcombat_main(),
                                )
                            }
                            CheckBoundary::Priority => None,
                            CheckBoundary::Cleanup(position) => {
                                let turn =
                                    self.turn.as_ref().ok_or(GameError::UnexpectedKernelPhase)?;
                                if turn.position() != position
                                    || turn.stage() != TurnStage::Work(TurnWork::Cleanup)
                                {
                                    return Err(GameError::UnexpectedKernelPhase);
                                }
                                if state.state_based_losses().is_empty() {
                                    let reverse_phases = state.has_static_modifier(|rule| {
                                        matches!(
                                            rule,
                                            crate::characteristics::StaticModifierRule::ReverseTurnPhases
                                        )
                                    });
                                    Some(turn.complete_work_with_reverse(
                                        WorkCompleted::Cleanup {
                                            priority_required: completed.performed()
                                                || completed.waiting_triggers(),
                                        },
                                        reverse_phases,
                                    )?)
                                } else {
                                    None
                                }
                            }
                        }
                    }
                    RuleCompletion::Resolution | RuleCompletion::GameEnded => None,
                    RuleCompletion::ManaAbility
                    | RuleCompletion::LinkedReturn
                    | RuleCompletion::LandPlay
                    | RuleCompletion::ActivationCost => None,
                    RuleCompletion::TurnWork(work) => {
                        if entry.is_some() {
                            return Err(GameError::UnexpectedKernelPhase);
                        }
                        let reverse_phases = state.has_static_modifier(|rule| {
                            matches!(
                                rule,
                                crate::characteristics::StaticModifierRule::ReverseTurnPhases
                            )
                        });
                        Some(
                            self.turn
                                .as_ref()
                                .ok_or(GameError::UnexpectedKernelPhase)?
                                .complete_work_with_reverse(work, reverse_phases)?,
                        )
                    }
                };
                if entry.is_some() {
                    if facts.permanent_entry.is_some() {
                        return Err(GameError::UnexpectedKernelPhase);
                    }
                    facts.permanent_entry = entry;
                }
                if state.post_resolution_shuffle_pending() {
                    let empty = EntropyTape::new(vec![]);
                    state.preflight_post_resolution_shuffle(
                        self.random.as_ref().unwrap_or(&empty),
                    )?;
                    let (next, entropy, shuffle) = state
                        .finish_post_resolution_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                    self.random = Some(entropy);
                    facts.shuffle_journal.push(shuffle);
                    return self.accept_rule_progress(next, facts);
                }
                self.execution = SealedExecution::from_box(state);
                self.pending = None;
                if let Some((deferred_schedule, preselected_active)) =
                    self.execution.take_deferred_turn_schedule()
                {
                    self.accept_schedule_with_active(deferred_schedule, preselected_active, facts)?;
                } else if let Some(schedule) = schedule {
                    self.accept_schedule(schedule, facts)?;
                }
            }
            RuleResult::Pending {
                frame,
                checks,
                draws,
                journal,
                declarations,
                assignments,
            } => {
                facts.check_journal.append(checks);
                facts.draw_journal.append(draws);
                facts
                    .draw_journal
                    .events
                    .extend(state.take_inline_replacement_draw_events());
                facts.damage_journal.append(journal);
                facts.combat_declarations.extend(declarations);
                facts.combat_assignments.extend(assignments);
                if state.graveyard_shuffle_pending() {
                    let empty = EntropyTape::new(vec![]);
                    state.preflight_graveyard_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                    if state.graveyard_shuffle_ready() {
                        let (next, entropy, shuffle) = state
                            .finish_graveyard_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                        self.random = Some(entropy);
                        facts.shuffle_journal.push(shuffle);
                        return self.accept_rule_progress(next, facts);
                    }
                }
                if state.random_resolution_pending() {
                    let empty = EntropyTape::new(vec![]);
                    let (next, entropy) =
                        state.finish_random_resolution(self.random.as_ref().unwrap_or(&empty))?;
                    self.random = Some(entropy);
                    return self.accept_rule_progress(next, facts);
                }
                self.bind_decision(frame.into())?;
                self.execution = SealedExecution::from_box(state);
            }
        }
        Ok(())
    }
    fn bind_decision(&mut self, frame: RuleFrame) -> Result<(), GameError> {
        if self.conclusion.is_some() {
            return Err(GameError::GameEnded);
        }
        let id = DecisionId(self.next_decision);
        self.next_decision = self
            .next_decision
            .checked_add(1)
            .ok_or(GameError::DecisionIdentityExhausted)?;
        self.pending = Some(Box::new(DecisionState {
            id,
            basis: self.basis.clone(),
            chooser: frame.chooser(),
            frame,
        }));
        Ok(())
    }
    fn accept_mana_progress(
        &mut self,
        progress: ManaActivationProgress,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let (mut state, result, append) = progress.into_boxed_parts();
        facts.rules_journal.append(append);
        facts
            .draw_journal
            .events
            .extend(state.take_inline_replacement_draw_events());
        let executed_stops = state.take_executed_life_stops();
        if !executed_stops.is_empty() {
            self.mandatory_event_loop
                .merge_executed_life_stops(executed_stops);
        }
        if let Some(entropy) = state.take_cost_entropy() {
            self.random = Some(entropy);
        }
        match result {
            ManaActivationResult::Complete { production } => {
                self.execution = SealedExecution::from_box(state);
                self.pending = None;
                facts.mana_production = Some(production);
            }
            ManaActivationResult::Pending { frame } => {
                self.bind_decision(RuleFrame::ManaColor(frame))?;
                self.execution = SealedExecution::from_box(state);
            }
            ManaActivationResult::PendingRule { frame } => {
                self.bind_decision(frame.into())?;
                self.execution = SealedExecution::from_box(state);
            }
        }
        Ok(())
    }
    /// Returns `true` when answering `frame` has zero semantic degrees of freedom: either a
    /// single legal option exists, or every offered option is canonically isomorphic (e.g.
    /// Legend Rule between identical fresh tokens, or ordering identical simultaneous triggers).
    /// Used by CR 104.4b / 732.4 mandatory loop detection so optional player choices always reset.
    fn is_forced_or_isomorphic_decision(&self, frame: &RuleFrame) -> bool {
        match frame {
            RuleFrame::TriggerTarget(f) => {
                if let Some(modal) = f.modal() {
                    if modal.optional || modal.minimum != modal.maximum {
                        return false;
                    }
                    let legal_modes: Vec<_> = modal
                        .modes
                        .iter()
                        .filter(|mo| {
                            if let Some((min, _)) = mo.multiple {
                                mo.targets.len() >= min
                            } else {
                                !mo.target_required || !mo.targets.is_empty()
                            }
                        })
                        .collect();
                    let forced_mode_count = if modal.allow_repeat {
                        modal.minimum == 0 || legal_modes.len() == 1
                    } else {
                        legal_modes.len() == usize::from(modal.minimum)
                    };
                    if !forced_mode_count {
                        return false;
                    }
                    legal_modes.iter().all(|mo| {
                        if let Some((min, max)) = mo.multiple {
                            min == max && mo.targets.len() == min
                        } else {
                            !mo.target_required || mo.targets.len() == 1
                        }
                    })
                } else if let Some(slots) = f.target_slots() {
                    slots.iter().all(|s| {
                        s.division_total.is_none()
                            && s.minimum == s.maximum
                            && s.targets.len() == s.minimum
                    })
                } else {
                    if f.secondary_targets().is_some() || f.divides_three_damage() {
                        return false;
                    }
                    let (min, max) = f
                        .permanent_target_bounds()
                        .or_else(|| f.ordered_any_target_bounds())
                        .unwrap_or((1, 1));
                    min == max && f.domain.len() == min
                }
            }
            RuleFrame::Triggers(f) => {
                if f.instances.len() <= 1 {
                    return true;
                }
                let mut first_key = None;
                for &inst in &f.instances {
                    let Some(k) = self.execution.waiting_trigger_key(inst) else {
                        return false;
                    };
                    match first_key {
                        None => first_key = Some(k),
                        Some(prev) if prev == k => {}
                        Some(_) => return false,
                    }
                }
                first_key.is_some()
            }
            RuleFrame::Checks(crate::checks::CheckDecision::Legend(f)) => {
                !f.conflicts().is_empty()
                    && f.conflicts().iter().all(|conflict| {
                        let mut first_hash = None;
                        for &obj_id in conflict.domain() {
                            let Some(h) = self.execution.canonical_permanent_tuple_hash(obj_id)
                            else {
                                return false;
                            };
                            match first_hash {
                                None => first_hash = Some(h),
                                Some(prev) if prev == h => {}
                                Some(_) => return false,
                            }
                        }
                        first_hash.is_some()
                    })
            }
            RuleFrame::TimestampOrder(f) => {
                let members = f.members();
                members.len() <= 1
                    || members.first().is_some_and(|first| {
                        members.iter().all(|m| {
                            m.creator == first.creator
                                && m.enters_tapped == first.enters_tapped
                                && m.definition == first.definition
                        })
                    })
            }
            RuleFrame::LinkedAuraChoice(f) => f.domain().len() == 1,
            RuleFrame::OptionIndex(f) => f.count() <= 1,
            RuleFrame::PromptChoice(f) => match &f.domain {
                crate::toolbox::ResolvedPromptDomain::Objects {
                    candidates,
                    min,
                    max,
                    ..
                } => min == max && candidates.len() == *min,
                crate::toolbox::ResolvedPromptDomain::Players {
                    candidates,
                    min,
                    max,
                } => min == max && candidates.len() == usize::from(*min),
                crate::toolbox::ResolvedPromptDomain::Options {
                    labels,
                    min,
                    max,
                    allow_repeat,
                } => {
                    *max == 0
                        || (min == max
                            && (labels.len() == 1
                                || (!*allow_repeat && labels.len() == usize::from(*min))))
                }
                crate::toolbox::ResolvedPromptDomain::Number { min, max } => min == max,
                crate::toolbox::ResolvedPromptDomain::Color { allowed } => allowed.len() <= 1,
                _ => false,
            },
            _ => false,
        }
    }
    fn drive(mut self, facts: &mut TransitionFacts) -> Result<Self, GameError> {
        if self.conclusion.is_some() {
            return Err(GameError::GameEnded);
        }
        loop {
            if self.execution.triggered_mana_loop_draw {
                self.finalize_mandatory_loop_draw(facts);
                return Ok(self);
            }
            if self.finalize_effect_win(facts) {
                return Ok(self);
            }
            if self.pending.is_some() || !self.execution.state_based_losses().is_empty() {
                self.finalize_checked_losses();
                return Ok(self);
            }
            if let Some(frame) = self.execution.linked_return_decision()? {
                self.bind_decision(frame.into())?;
                return Ok(self);
            }
            if let Some(frame) = self.execution.pending_cast_cost_decision() {
                self.bind_decision(frame.into())?;
                return Ok(self);
            }
            if self.execution.post_resolution_shuffle_pending() {
                let empty = EntropyTape::new(vec![]);
                self.execution
                    .preflight_post_resolution_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                let (next, entropy, shuffle) = self
                    .execution
                    .clone_window()
                    .finish_post_resolution_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                self.random = Some(entropy);
                facts.shuffle_journal.push(shuffle);
                self.accept_rule_progress(next, facts)?;
                continue;
            }
            if let Some(frame) = self.execution.pending_resolution_decision() {
                if self.execution.graveyard_shuffle_pending() {
                    let empty = EntropyTape::new(vec![]);
                    self.execution
                        .preflight_graveyard_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                    if self.execution.graveyard_shuffle_ready() {
                        let (next, entropy, shuffle) = self
                            .execution
                            .clone_window()
                            .finish_graveyard_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                        self.random = Some(entropy);
                        facts.shuffle_journal.push(shuffle);
                        self.accept_rule_progress(next, facts)?;
                        continue;
                    }
                }
                if self.execution.post_resolution_shuffle_pending() {
                    let empty = EntropyTape::new(vec![]);
                    self.execution.preflight_post_resolution_shuffle(
                        self.random.as_ref().unwrap_or(&empty),
                    )?;
                    let (next, entropy, shuffle) = self
                        .execution
                        .clone_window()
                        .finish_post_resolution_shuffle(self.random.as_ref().unwrap_or(&empty))?;
                    self.random = Some(entropy);
                    facts.shuffle_journal.push(shuffle);
                    self.accept_rule_progress(next, facts)?;
                    continue;
                }
                if self.execution.random_resolution_pending() {
                    let empty = EntropyTape::new(vec![]);
                    let (next, entropy) = self
                        .execution
                        .clone_window()
                        .finish_random_resolution(self.random.as_ref().unwrap_or(&empty))?;
                    self.random = Some(entropy);
                    self.accept_rule_progress(next, facts)?;
                    continue;
                }
                self.bind_decision(frame.into())?;
                return Ok(self);
            }
            if self
                .opening
                .as_ref()
                .is_some_and(|opening| !opening.complete())
            {
                self.drive_opening(facts)?;
                continue;
            }
            if matches!(self.execution.window().phase(), WindowPhase::Priority(_))
                && self.execution.has_waiting_triggered_mana_ability()
            {
                let transition = self
                    .execution
                    .begin_next_triggered_mana_ability(self.execution.revision())?;
                self.accept_execution(transition, facts);
                continue;
            }
            match self.execution.window().phase() {
                WindowPhase::Priority(PriorityPhase::RequiresChecks { .. }) => {
                    let progress = self.execution.begin_checks(self.execution.revision())?;
                    self.accept_rule_progress(progress, facts)?;
                }
                WindowPhase::CheckingTargets(_) | WindowPhase::Resolving(_) => {
                    // Record on BOTH `CheckingTargets` and `Resolving` (deduplicated per
                    // `StackEntryId` inside `record_resolution_start`) so targeted mandatory
                    // trigger loops that execute immediately after target checks are captured.
                    let mut recorded_trigger = false;
                    if let Some((entry_id, trig_key, intervening_stop)) =
                        self.execution.top_trigger_key()
                    {
                        recorded_trigger = true;
                        let board_hash = self.execution.canonical_board_hash();
                        let snap = self.execution.termination_progress_snapshot();
                        if self.mandatory_event_loop.record_resolution_start(
                            entry_id,
                            trig_key,
                            board_hash,
                            snap,
                            intervening_stop,
                        ) {
                            self.finalize_mandatory_loop_draw(facts);
                            return Ok(self);
                        }
                    } else {
                        self.mandatory_event_loop.reset();
                    }
                    self.execution.set_cost_entropy(self.random.clone());
                    let progress = self.execution.begin_resolution(self.execution.revision())?;
                    self.accept_rule_progress(progress, facts)?;
                    // Check Mode 2 after resolution completes so all runtime-executed
                    // `BranchCondition` / `AdjustLife` stop flags are merged from the real live
                    // `ResolutionCursor` and post-mutation life totals.
                    if recorded_trigger && self.execution.window().resolving().is_none() {
                        let has_sba_loss = !self.execution.state_based_losses().is_empty();
                        if self
                            .mandatory_event_loop
                            .check_growing_loop_draw(has_sba_loss)
                        {
                            self.finalize_mandatory_loop_draw(facts);
                            return Ok(self);
                        }
                    }
                }
                WindowPhase::StepEnded if self.turn.is_some() => {
                    let turn = self.turn.as_ref().ok_or(GameError::UnexpectedKernelPhase)?;
                    let completed = if turn.position().step == Step::DeclareAttackers {
                        let combat = self
                            .execution
                            .combat()
                            .ok_or(GameError::UnexpectedKernelPhase)?;
                        PriorityCompleted::Attackers {
                            declared_or_put_attacking: combat.had_attackers(),
                        }
                    } else {
                        PriorityCompleted::Ordinary
                    };
                    let active_player = self.execution.window().active_player();
                    let active_team = self.execution.active_team_seats();
                    // CR 805.8: If an effect causes a player to skip a step or phase, that effect
                    // applies to that player's team instead in a shared-team-turns game.
                    let effect_skip_draw = turn.position().step == Step::Upkeep
                        && active_team.iter().try_fold(false, |any_skip, &seat| {
                            Ok::<bool, crate::effects::EffectError>(
                                any_skip || self.execution.should_skip_step(seat, Step::Draw)?,
                            )
                        })?;
                    let team_first_draw_skip = turn.position().step == Step::Upkeep
                        && self.execution.is_starting_team_first_turn(active_player);
                    let skip_draw = effect_skip_draw || team_first_draw_skip;
                    let mut skip_err: Option<crate::effects::EffectError> = None;
                    let mut consumed_skips: Vec<Step> = Vec::new();
                    if effect_skip_draw {
                        consumed_skips.push(Step::Draw);
                    }
                    let reverse_phases = self.execution.has_static_modifier(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticModifierRule::ReverseTurnPhases
                        )
                    });
                    let mut next = turn.complete_priority_with_step_skip_and_reverse(
                        completed,
                        skip_draw,
                        reverse_phases,
                        |candidate| {
                            let mut skip_any = false;
                            for &seat in &active_team {
                                match self.execution.should_skip_step(seat, candidate) {
                                    Ok(skip) => {
                                        if skip {
                                            skip_any = true;
                                        }
                                    }
                                    Err(err) => {
                                        if skip_err.is_none() {
                                            skip_err = Some(err);
                                        }
                                    }
                                }
                            }
                            if skip_any {
                                consumed_skips.push(candidate);
                            }
                            skip_any
                        },
                    )?;
                    if let Some(err) = skip_err {
                        return Err(err.into());
                    }
                    for skipped in consumed_skips {
                        // CR 805.8 + CR 614.10a: Consume only ONE pending skip effect for the
                        // skipped step so independent skip effects on teammates are preserved.
                        for &seat in &active_team {
                            if self.execution.should_skip_step(seat, skipped)? {
                                self.execution.consume_skipped_step(seat, skipped)?;
                                break;
                            }
                        }
                    }
                    if matches!(turn.position().step, Step::EndCombat | Step::PostcombatMain)
                        && self.execution.take_additional_combat(turn.position().step)
                    {
                        next = next.begin_additional_combat();
                    } else if let Some(extra_step) = self
                        .execution
                        .take_additional_step(turn.position().step, next.position().step)
                    {
                        next = next.begin_additional_step(extra_step);
                    }

                    self.accept_schedule(next, facts)?;
                }
                WindowPhase::TurnWork => {
                    let Some(work) = self.pending_turn_work() else {
                        return Err(GameError::UnexpectedKernelPhase);
                    };
                    let result = match work {
                        TurnWork::Untap => {
                            if let Some(frame) = self.execution.next_transform_order()? {
                                self.bind_decision(RuleFrame::TransformOrder(frame))?;
                                return Ok(self);
                            }
                            let turn =
                                self.turn.as_ref().ok_or(GameError::UnexpectedKernelPhase)?;
                            let transition = self
                                .execution
                                .untap_on_turn_with_choice(self.execution.revision(), turn)?;
                            if let Some(frame) = self.accept_execution(transition, facts) {
                                self.bind_decision(RuleFrame::UntapKeepTapped(frame))?;
                                return Ok(self);
                            }
                            WorkCompleted::Untap
                        }
                        TurnWork::Draw if self.execution.active_team_seats().is_empty() => {
                            WorkCompleted::Draw
                        }
                        TurnWork::Draw => {
                            let turn_position = self
                                .turn
                                .as_ref()
                                .ok_or(GameError::UnexpectedKernelPhase)?
                                .position();
                            if self.pending_turn_draw_queue.is_none() {
                                let active_team = self.execution.active_team_seats();
                                let evaluated = self.execution.evaluated_characteristics()?;
                                let mut queue = std::collections::VecDeque::new();
                                // CR 805.4d: In shared-team variants, every active teammate draws
                                // a card during their team's draw step unless individually skipping it.
                                for &seat in &active_team {
                                    if self.execution.should_skip_step(seat, Step::Draw)? {
                                        self.execution.consume_skipped_step(seat, Step::Draw)?;
                                    } else {
                                        queue.push_back((seat, 1));
                                    }
                                }
                                for seat in self
                                    .execution
                                    .window()
                                    .apnap_players()
                                    .map_err(EffectError::from)?
                                    .filter(|seat| !active_team.contains(seat))
                                {
                                    if self.execution.window().is_active(seat) {
                                        queue.push_back((seat, 1));
                                        continue;
                                    }
                                    let count = evaluated.controlled_rules(seat, |rule| {
                                        matches!(
                                            rule,
                                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                                rule: crate::characteristics::StaticDrawRule::DrawDuringOpponentsDrawStep,
                                                ..
                                            }
                                        )
                                    });
                                    if count > 0 {
                                        queue.push_back((seat, count));
                                    }
                                }
                                self.pending_turn_draw_queue = Some(queue);
                            }
                            while let Some((seat, count)) = self
                                .pending_turn_draw_queue
                                .as_ref()
                                .and_then(|q| q.front().copied())
                            {
                                let amount = i64::try_from(count).unwrap_or(i64::MAX);
                                let transition = self.execution.progress_direct_draw(
                                    self.execution.revision(),
                                    seat,
                                    amount.into(),
                                    DrawOrigin::Turn {
                                        position: turn_position,
                                    },
                                )?;
                                match self.accept_execution(transition, facts) {
                                    Ok(journal) => {
                                        if let Some(q) = self.pending_turn_draw_queue.as_mut() {
                                            q.pop_front();
                                        }
                                        facts.draw_journal.append(journal);
                                    }
                                    Err(frame) => {
                                        facts
                                            .draw_journal
                                            .append(self.execution.take_draw_receipts());
                                        self.bind_decision(frame.into())?;
                                        return Ok(self);
                                    }
                                }
                                if self.execution.won_by_effect.is_some() {
                                    self.pending_turn_draw_queue = None;
                                    break;
                                }
                            }
                            if self.execution.won_by_effect.is_some() {
                                continue;
                            }
                            self.pending_turn_draw_queue = None;
                            WorkCompleted::Draw
                        }
                        TurnWork::Cleanup => {
                            let turn =
                                self.turn.as_ref().ok_or(GameError::UnexpectedKernelPhase)?;
                            let progress = self
                                .execution
                                .begin_cleanup(self.execution.revision(), turn)?;
                            self.accept_rule_progress(progress, facts)?;
                            continue;
                        }
                        TurnWork::DeclareAttackers | TurnWork::DeclareBlockers => {
                            let turn =
                                self.turn.as_ref().ok_or(GameError::UnexpectedKernelPhase)?;
                            let progress = if work == TurnWork::DeclareAttackers {
                                self.execution
                                    .begin_declare_attackers(self.execution.revision(), turn)?
                            } else {
                                if self.execution.combat().is_none() {
                                    return Ok(self);
                                }
                                self.execution
                                    .begin_declare_blockers(self.execution.revision(), turn)?
                            };
                            self.accept_rule_progress(progress, facts)?;
                            continue;
                        }
                        TurnWork::CombatDamage { .. } => {
                            if self.execution.combat().is_none() {
                                return Ok(self);
                            }
                            let turn =
                                self.turn.as_ref().ok_or(GameError::UnexpectedKernelPhase)?;
                            let progress = self
                                .execution
                                .begin_combat_damage(self.execution.revision(), turn)?;
                            self.accept_rule_progress(progress, facts)?;
                            continue;
                        }
                    };
                    let reverse_phases = self.execution.has_static_modifier(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticModifierRule::ReverseTurnPhases
                        )
                    });
                    let next = self
                        .turn
                        .as_ref()
                        .ok_or(GameError::UnexpectedKernelPhase)?
                        .complete_work_with_reverse(result, reverse_phases)?;
                    self.accept_schedule(next, facts)?;
                }
                WindowPhase::Priority(PriorityPhase::Ready { holder })
                    if self.execution.window().entries().is_empty()
                        && self.execution.waiting_triggers().next().is_none()
                        && self.planechase().is_some_and(|pc| pc.encounter_complete()) =>
                {
                    let transition = self
                        .execution
                        .finish_planar_encounter(holder, self.turn.as_ref())?;
                    self.accept_execution(transition, facts);
                }
                WindowPhase::Priority(PriorityPhase::Ready { .. }) | WindowPhase::StepEnded => {
                    if self
                        .archenemy()
                        .is_some_and(|ae| ae.last_set_in_motion().is_some())
                    {
                        let pending =
                            self.execution.window().entries().iter().any(|entry| {
                                let crate::stack_window::StackKind::TriggeredAbility { source } =
                                    entry.kind()
                                else {
                                    return false;
                                };
                                self.execution.copiable_program(source.id()).is_some_and(
                                    |program| program.has_type(crate::program::CardType::Scheme),
                                )
                            });
                        if !pending && let Some(ae) = self.execution.archenemy_mut() {
                            ae.finish_reveal();
                        }
                    }
                    return Ok(self);
                }
                _ => return Err(GameError::UnexpectedKernelPhase),
            }
        }
    }
    fn accept_schedule(
        &mut self,
        next: TurnScheduler,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        self.accept_schedule_with_active(next, None, facts)
    }
    fn accept_schedule_with_active(
        &mut self,
        next: TurnScheduler,
        preselected_active: Option<SeatId>,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let previous_turn = self
            .turn
            .as_ref()
            .ok_or(GameError::UnexpectedKernelPhase)?
            .clone();
        self.fragmented_loop_history.clear();
        self.mandatory_event_loop.reset();
        let previous = previous_turn.position();
        let position = next.position();
        if previous != position
            && self.execution.maybe_suspend_step_mana_conversion(
                &previous_turn,
                &next,
                preselected_active,
            )?
        {
            return Ok(());
        }
        let before = self.execution.window().active_player();
        let after = if previous.number != position.number {
            let next_active = if let Some(seat) = preselected_active {
                seat
            } else {
                let max_skips = self.execution.window().participants().len().max(1) * 8;
                let mut chosen = None;
                for _ in 0..max_skips {
                    let candidate = self.execution.take_next_active_player()?;
                    if let Some(rep) = self
                        .execution
                        .find_begin_turn_replacement(candidate, &BTreeSet::new())?
                    {
                        if rep.optional {
                            self.execution.suspend_begin_turn_replacement(
                                next,
                                candidate,
                                rep,
                                BTreeSet::new(),
                            );
                            return Ok(());
                        }
                        let append = self
                            .execution
                            .execute_begin_turn_replacement_now(&rep, position)?;
                        facts.rules_journal.append(append);
                        self.execution.advance_turn_order_after_skip(candidate)?;
                        continue;
                    }
                    chosen = Some(candidate);
                    break;
                }
                match chosen {
                    Some(seat) => seat,
                    None => self.execution.take_next_active_player()?,
                }
            };
            self.execution.activate_turn_control_for_turn(next_active);
            next_active
        } else {
            before
        };
        if previous.step.phase() != position.step.phase() {
            self.execution.update_turn_control_for_phase(
                after,
                previous.step.phase(),
                position.step.phase(),
            );
        }
        if (previous.step == Step::EndCombat
            || previous.step.phase() == crate::turn::Phase::Combat
                && position.step.phase() != crate::turn::Phase::Combat)
            && previous != position
        {
            let transition = self
                .execution
                .finish_combat_on_turn(self.execution.revision(), &previous_turn)?;
            self.accept_execution(transition, facts);
        }
        let transition = self.execution.enter_calendar(
            self.execution.revision(),
            Some(&previous_turn),
            &next,
            after,
        )?;
        self.accept_execution(transition, facts);
        if previous != position {
            facts.turn_transitions.push(TurnTransition {
                from: Some(previous),
                to: position,
                active_before: before,
                active_after: after,
            });
        }
        self.turn = Some(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activated::{ActivatedAbility, SourceCost};
    #[test]
    fn draw_failures_after_step_or_card_work_preserve_the_entire_accepted_input() {
        for fault in 0..5 {
            let mut state = GameState::initialize_scheduled(
                GameId(990),
                GameContext::new(
                    "r".into(),
                    "qualification-synthetic".into(),
                    "c".into(),
                    "p".into(),
                    "draw".into(),
                    crate::test_support::creature_types::synthetic_vocabulary().id(),
                    spellwake_contracts::names::NameRules::literal_names().id(),
                )
                .unwrap(),
                GameSeed::with_uniform_life(
                    vec![SeatId(0), SeatId(1)],
                    SeatId(0),
                    vec![SeedCard {
                        card: crate::object_identity::CardId(700),
                        owner: SeatId(0),
                        destination: crate::object_identity::ObjectDestination::LibraryBottom,
                        program: crate::effects::Program::creature(
                            None,
                            1.into(),
                            1.into(),
                            std::collections::BTreeSet::new(),
                        ),
                    }],
                    vec![],
                    vec![FloatingMana {
                        player: SeatId(0),
                        mana_type: crate::mana::ManaType::Blue,
                        amount: 4.into(),
                    }],
                    20.into(),
                    CombatRules::UnrestrictedFreeForAll,
                    crate::test_support::creature_types::synthetic_vocabulary(),
                    std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
                ),
                TurnStart {
                    number: 2,
                    step: crate::turn::Step::Upkeep,
                },
            )
            .unwrap()
            .into_state();
            state = state
                .advance(GameInput {
                    basis: state.basis.clone(),
                    actor: SeatId(0),
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
            match fault {
                0 => state.basis.revision = u64::MAX,
                1 => state.execution.set_test_revision(u64::MAX - 3),
                2 => state.execution.set_test_window_revision(u64::MAX - 3),
                3 => state.execution.set_test_object_allocator(u64::MAX, false),
                _ => state.execution.set_test_object_allocator(u64::MAX, true),
            }
            let before = state.clone();
            assert!(
                state
                    .advance(GameInput {
                        basis: state.basis.clone(),
                        actor: SeatId(1),
                        command: GameCommand::Pass
                    })
                    .is_err()
            );
            assert_eq!(state, before);
            assert_eq!(state.execution.window().cards().library(SeatId(0)).len(), 1);
            assert_eq!(
                state.execution.mana(SeatId(0), crate::mana::ManaType::Blue),
                4.into()
            );
        }
    }
    fn failed_draw_fixture(both: bool, cleanup: bool) -> GameState {
        let a = SeatId(0);
        let b = SeatId(1);
        let mut execution = EffectWindow::new(GameSeed::with_uniform_life(
            vec![a, b],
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
        execution = execution
            .enter_turn_step(execution.revision(), a, false, false)
            .unwrap()
            .into_state();
        execution = execution
            .draw_cards(execution.revision(), a, 1.into())
            .unwrap()
            .into_state();
        if both {
            execution = execution
                .draw_cards(execution.revision(), b, 1.into())
                .unwrap()
                .into_state();
        }
        if !cleanup {
            execution = execution
                .enter_turn_step(execution.revision(), a, true, false)
                .unwrap()
                .into_state();
        }
        GameState {
            basis: GameBasis {
                game: GameId(991),
                context: GameContext::new(
                    "r".into(),
                    "qualification-synthetic".into(),
                    "c".into(),
                    "p".into(),
                    "draw".into(),
                    crate::test_support::creature_types::synthetic_vocabulary().id(),
                    spellwake_contracts::names::NameRules::literal_names().id(),
                )
                .unwrap(),
                epoch: 0,
                revision: 0,
            },
            execution: SealedExecution::from_window(execution),
            search_reveal: None,
            face_down_reveals: Vec::new(),
            library_reveals: Vec::new(),
            cascade_reveals: Vec::new(),
            pending: None,
            pending_turn_draw_queue: None,
            counter_replacement: None,
            next_decision: 1,
            opening: None,
            random: None,
            attack_mana: None,
            mandatory_event_loop: MandatoryEventLoopTracker::default(),
            fragmented_loop_history: Vec::new(),
            conclusion: None,
            #[cfg(debug_assertions)]
            developer_adjusted: false,
            turn: if cleanup {
                Some(
                    TurnScheduler::new(
                        TurnStart {
                            number: 3,
                            step: crate::turn::Step::Cleanup,
                        },
                        true,
                    )
                    .unwrap(),
                )
            } else {
                None
            },
        }
    }
    #[test]
    fn simultaneous_empty_draw_losses_make_a_two_player_draw() {
        let state = failed_draw_fixture(true, false)
            .drive(&mut TransitionFacts::default())
            .unwrap();
        assert_eq!(state.outcome(), Some(GameOutcome::Draw));
        assert_eq!(state.execution.state_based_losses().len(), 2);
    }
    #[test]
    fn cleanup_loss_stops_before_turn_rotation_or_priority() {
        let mut facts = TransitionFacts::default();
        let state = failed_draw_fixture(false, true).drive(&mut facts).unwrap();
        assert_eq!(state.outcome(), Some(GameOutcome::Winner(SeatId(1))));
        assert_eq!(
            state.turn().unwrap().position().step,
            crate::turn::Step::Cleanup
        );
        assert!(facts.turn_transitions.is_empty());
        assert_eq!(state.execution.window().active_player(), SeatId(0));
        assert_eq!(state.execution.window().phase(), WindowPhase::TurnWork);
    }

    fn scheduled_end(number: u64) -> GameState {
        GameState::initialize_scheduled(
            GameId(700),
            GameContext::new(
                "r".into(),
                "qualification-synthetic".into(),
                "c".into(),
                "p".into(),
                "turn".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            GameSeed::with_uniform_life(
                vec![SeatId(0), SeatId(1)],
                SeatId(0),
                vec![],
                vec![],
                vec![FloatingMana {
                    player: SeatId(0),
                    mana_type: crate::mana::ManaType::Blue,
                    amount: 2.into(),
                }],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            ),
            TurnStart {
                number,
                step: crate::turn::Step::End,
            },
        )
        .unwrap()
        .into_state()
    }

    #[test]
    fn late_step_failure_preserves_accepted_pass_state_and_nonzero_pools() {
        let initial = scheduled_end(2);
        let mut state = initial
            .advance(GameInput {
                basis: initial.basis.clone(),
                actor: SeatId(0),
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        state.execution.set_test_revision(u64::MAX - 1);
        let before = state.clone();
        assert!(
            state
                .advance(GameInput {
                    basis: state.basis.clone(),
                    actor: SeatId(1),
                    command: GameCommand::Pass
                })
                .is_err()
        );
        assert_eq!(state, before);
        assert_eq!(
            state.execution.mana(SeatId(0), crate::mana::ManaType::Blue),
            2.into()
        );
    }

    #[test]
    fn late_turn_exhaustion_rolls_back_cleanup_and_mana_emptying() {
        let initial = scheduled_end(u64::MAX);
        let state = initial
            .advance(GameInput {
                basis: initial.basis.clone(),
                actor: SeatId(0),
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        let before = state.clone();
        assert_eq!(
            state.advance(GameInput {
                basis: state.basis.clone(),
                actor: SeatId(1),
                command: GameCommand::Pass
            }),
            Err(GameError::Turn(TurnError::TurnExhausted))
        );
        assert_eq!(state, before);
        assert_eq!(
            state.execution.mana(SeatId(0), crate::mana::ManaType::Blue),
            2.into()
        );
    }
    fn activation_game(source_cost: SourceCost) -> GameState {
        use crate::mana::ManaType;
        let a = SeatId(0);
        let b = SeatId(1);
        GameState::initialize(
            GameId(63),
            GameContext::new(
                "r".into(),
                "qualification-synthetic".into(),
                "cards".into(),
                "programs".into(),
                "activation".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            GameSeed::with_uniform_life(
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
                                mana_cost: crate::mana::ManaCost::one(ManaType::Red),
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
            ),
        )
        .unwrap()
        .into_state()
    }
    fn activation_input(state: &GameState) -> GameInput {
        GameInput {
            basis: state.basis.clone(),
            actor: SeatId(0),
            command: GameCommand::ActivateAbility {
                source: state
                    .execution
                    .window()
                    .cards()
                    .current_identity(CardId(1))
                    .unwrap(),
                ability: ActivatedAbilityId(7),
                target: TargetRef::Object(
                    state
                        .execution
                        .window()
                        .cards()
                        .current_identity(CardId(2))
                        .unwrap(),
                ),
                payment: None,
            },
        }
    }
    #[test]
    fn activated_admission_late_failures_accept_no_cost_payment_or_entry() {
        use crate::mana::ManaType;
        use crate::stack_window::StackWindowError;
        for cost in [SourceCost::Tap, SourceCost::Sacrifice] {
            for fault in 0..5 {
                let mut state = activation_game(cost);
                let source = state
                    .execution
                    .window()
                    .cards()
                    .current_identity(CardId(1))
                    .unwrap();
                let error = match fault {
                    0 => {
                        state.basis.revision = u64::MAX;
                        GameError::RevisionExhausted
                    }
                    1 => {
                        state.execution.set_test_revision(u64::MAX);
                        GameError::Effect(EffectError::Window(StackWindowError::RevisionExhausted))
                    }
                    2 => {
                        state.execution.set_test_revision(u64::MAX - 1);
                        GameError::Effect(EffectError::Window(StackWindowError::RevisionExhausted))
                    }
                    3 => {
                        state.execution.set_test_window_revision(u64::MAX - 1);
                        GameError::Effect(EffectError::Window(StackWindowError::RevisionExhausted))
                    }
                    _ => {
                        state.execution.set_test_priority_revision(u64::MAX - 1);
                        GameError::Effect(EffectError::Window(StackWindowError::Priority(
                            crate::priority::PriorityError::RevisionExhausted,
                        )))
                    }
                };
                let before = state.clone();
                assert_eq!(state.advance(activation_input(&state)), Err(error));
                assert_eq!(state, before);
                assert_eq!(
                    state
                        .execution
                        .window()
                        .cards()
                        .get(source)
                        .unwrap()
                        .tapped(),
                    Some(false)
                );
                assert!(state.execution.window().entries().is_empty());
                assert_eq!(state.execution.mana(SeatId(0), ManaType::Red), 7.into());
                assert_eq!(state.execution.mana(SeatId(1), ManaType::Blue), 11.into());
            }
        }
    }
    #[test]
    fn activated_resolution_failure_keeps_previously_paid_sacrifice_and_stack() {
        use crate::mana::ManaType;
        let initial = activation_game(SourceCost::Sacrifice);
        let paid = initial
            .advance(activation_input(&initial))
            .unwrap()
            .into_state();
        let paid = paid
            .advance(GameInput {
                basis: paid.basis.clone(),
                actor: SeatId(0),
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        for remaining in [1, 2] {
            let mut state = paid.clone();
            state.execution.set_test_revision(u64::MAX - remaining);
            let before = state.clone();
            let source = state
                .execution
                .window()
                .cards()
                .current_identity(CardId(1))
                .unwrap();
            let target = state
                .execution
                .window()
                .cards()
                .current_identity(CardId(2))
                .unwrap();
            assert_eq!(
                state.advance(GameInput {
                    basis: state.basis.clone(),
                    actor: SeatId(1),
                    command: GameCommand::Pass
                }),
                Err(GameError::Effect(EffectError::Window(
                    crate::stack_window::StackWindowError::RevisionExhausted
                )))
            );
            assert_eq!(state, before);
            assert_eq!(
                state.execution.window().cards().get(source).unwrap().zone(),
                crate::object_identity::ObjectZone::Graveyard(SeatId(1))
            );
            assert_eq!(
                state.execution.creature(target).unwrap().unwrap().damage,
                0.into()
            );
            assert_eq!(state.execution.window().entries().len(), 1);
            assert_eq!(state.execution.mana(SeatId(0), ManaType::Red), 6.into());
            assert_eq!(state.execution.mana(SeatId(1), ManaType::Blue), 11.into());
        }
    }
    fn color_game() -> GameState {
        use crate::mana::{ManaAbility, ManaAbilityId, ManaOutput, ManaType};
        use std::collections::BTreeSet;
        let a = SeatId(0);
        let b = SeatId(1);
        GameState::initialize(
            GameId(62),
            GameContext::new(
                "r".into(),
                "qualification-synthetic".into(),
                "cards".into(),
                "programs".into(),
                "color".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            GameSeed::with_uniform_life(
                vec![a, b],
                a,
                vec![SeedCard {
                    card: CardId(1),
                    owner: b,
                    destination: ObjectDestination::Battlefield { controller: a },
                    program: Program::land(
                        std::collections::BTreeSet::new(),
                        vec![ManaAbility {
                            id: ManaAbilityId(7),
                            output: ManaOutput::ChooseColor {
                                amount: 3.into(),
                                colors: BTreeSet::from([ManaType::Red, ManaType::Green]),
                            },
                        }],
                    ),
                }],
                vec![CardId(1)],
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
            ),
        )
        .unwrap()
        .into_state()
    }
    fn activate_color_input(state: &GameState) -> GameInput {
        GameInput {
            basis: state.basis.clone(),
            actor: SeatId(0),
            command: GameCommand::ActivateMana {
                source: state
                    .execution
                    .window()
                    .cards()
                    .current_identity(CardId(1))
                    .unwrap(),
                ability: crate::mana::ManaAbilityRef::Printed(ManaAbilityId(7)),
            },
        }
    }
    #[test]
    fn color_pending_admission_exhaustion_preserves_unpaid_state_and_basis() {
        use crate::mana::ManaType;
        for fault in 0..3 {
            let mut state = color_game();
            let source = state
                .execution
                .window()
                .cards()
                .current_identity(CardId(1))
                .unwrap();
            let error = match fault {
                0 => {
                    state.basis.revision = u64::MAX;
                    GameError::RevisionExhausted
                }
                1 => {
                    state.execution.set_test_revision(u64::MAX);
                    GameError::Effect(EffectError::Window(
                        crate::stack_window::StackWindowError::RevisionExhausted,
                    ))
                }
                _ => {
                    state.next_decision = u64::MAX;
                    GameError::DecisionIdentityExhausted
                }
            };
            let before = state.clone();
            assert_eq!(state.advance(activate_color_input(&state)), Err(error));
            assert_eq!(state, before);
            assert_eq!(
                state
                    .execution
                    .window()
                    .cards()
                    .get(source)
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            assert_eq!(state.execution.mana(SeatId(0), ManaType::Red), 5.into());
            assert_eq!(state.execution.mana(SeatId(1), ManaType::Blue), 11.into());
        }
        let mut state = color_game();
        state.next_decision = u64::MAX - 1;
        let candidate = state.advance(activate_color_input(&state)).unwrap();
        assert!(candidate.mana_production().is_none());
        assert!(candidate.mana_payment().is_none());
        let paid = candidate.into_state();
        let decision = paid.pending_decision().unwrap();
        assert_eq!(decision.id(), DecisionId(u64::MAX - 1));
        assert_eq!(decision.basis(), paid.basis());
        let complete = paid
            .advance(GameInput {
                basis: paid.basis.clone(),
                actor: SeatId(0),
                command: GameCommand::Reply {
                    decision: decision.id(),
                    choice: DecisionReply::ManaColor(ManaType::Green),
                },
            })
            .unwrap();
        assert!(complete.state().pending_decision().is_none());
        assert_eq!(
            complete
                .mana_production()
                .unwrap()
                .produced
                .get(&ManaType::Green),
            Some(&3.into())
        );
    }
    #[test]
    fn color_final_reply_failures_preserve_committed_tap_without_credit_or_record() {
        use crate::mana::ManaType;
        use crate::stack_window::StackWindowError;
        let initial = color_game();
        let initial = initial
            .advance(activate_color_input(&initial))
            .unwrap()
            .into_state();
        for fault in 0..5 {
            let mut state = initial.clone();
            let error = match fault {
                0 => {
                    state.basis.revision = u64::MAX;
                    GameError::RevisionExhausted
                }
                1 | 2 => {
                    let revision = if fault == 1 { u64::MAX } else { u64::MAX - 1 };
                    let frame = state.execution.set_test_mana_revision(revision);
                    state.pending.as_mut().unwrap().frame = RuleFrame::ManaColor(frame);
                    GameError::Effect(EffectError::Window(StackWindowError::RevisionExhausted))
                }
                3 => {
                    state.execution.set_test_window_revision(u64::MAX);
                    GameError::Effect(EffectError::Window(StackWindowError::RevisionExhausted))
                }
                _ => {
                    state.execution.set_test_priority_revision(u64::MAX);
                    GameError::Effect(EffectError::Window(StackWindowError::Priority(
                        crate::priority::PriorityError::RevisionExhausted,
                    )))
                }
            };
            let source = state
                .execution
                .window()
                .cards()
                .current_identity(CardId(1))
                .unwrap();
            let before = state.clone();
            let decision = state.pending_decision().unwrap().id();
            assert_eq!(
                state.advance(GameInput {
                    basis: state.basis.clone(),
                    actor: SeatId(0),
                    command: GameCommand::Reply {
                        decision,
                        choice: DecisionReply::ManaColor(ManaType::Red)
                    }
                }),
                Err(error)
            );
            assert_eq!(state, before);
            assert_eq!(
                state
                    .execution
                    .window()
                    .cards()
                    .get(source)
                    .unwrap()
                    .tapped(),
                Some(true)
            );
            assert_eq!(state.execution.mana(SeatId(0), ManaType::Red), 5.into());
            assert_eq!(state.execution.mana(SeatId(1), ManaType::Blue), 11.into());
        }
    }
    #[test]
    fn mana_activation_late_drive_failure_accepts_no_tap_credit_or_record() {
        use crate::mana::{ManaAbility, ManaAbilityId, ManaOutput, ManaType};
        use std::collections::BTreeMap;
        let a = SeatId(0);
        let b = SeatId(1);
        let initial = GameState::initialize(
            GameId(60),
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
                vec![SeedCard {
                    card: CardId(1),
                    owner: a,
                    destination: ObjectDestination::Battlefield { controller: a },
                    program: Program::land(
                        std::collections::BTreeSet::new(),
                        vec![ManaAbility {
                            id: ManaAbilityId(1),
                            output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Red, 2.into())])),
                        }],
                    ),
                }],
                vec![CardId(1)],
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
            ),
        )
        .unwrap()
        .into_state();
        let source = initial
            .execution
            .window()
            .cards()
            .current_identity(CardId(1))
            .unwrap();
        for fault in 0..4 {
            let mut state = initial.clone();
            let expected = if fault == 0 {
                state.basis.revision = u64::MAX;
                GameError::RevisionExhausted
            } else {
                match fault {
                    1 => state.execution.set_test_revision(u64::MAX),
                    2 => state.execution.set_test_revision(u64::MAX - 1),
                    _ => state.execution.set_test_window_revision(u64::MAX - 1),
                }
                GameError::Effect(EffectError::Window(
                    crate::stack_window::StackWindowError::RevisionExhausted,
                ))
            };
            let before = state.clone();
            assert_eq!(
                state.advance(GameInput {
                    basis: state.basis.clone(),
                    actor: a,
                    command: GameCommand::ActivateMana {
                        source,
                        ability: crate::mana::ManaAbilityRef::Printed(ManaAbilityId(1))
                    }
                }),
                Err(expected)
            );
            assert_eq!(state, before);
            assert_eq!(state.execution.mana(a, ManaType::Red), 5.into());
            assert_eq!(state.execution.mana(b, ManaType::Blue), 11.into());
            assert_eq!(
                state
                    .execution
                    .window()
                    .cards()
                    .get(source)
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            assert!(state.execution.window().entries().is_empty());
        }
    }
    use crate::{
        effects::{Instruction, Program},
        mana::{ManaCost, ManaType},
        object_identity::{CardId, ObjectDestination},
    };
    #[test]
    fn paid_cast_outer_and_post_cast_drive_overflow_accept_no_receipt_or_debit() {
        let a = SeatId(0);
        let b = SeatId(1);
        let mut state = GameState::initialize(
            GameId(50),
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
                vec![FloatingMana {
                    player: a,
                    mana_type: ManaType::Red,
                    amount: 2.into(),
                }],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            ),
        )
        .unwrap()
        .into_state();
        let spell = state
            .execution
            .window()
            .cards()
            .current_identity(CardId(1))
            .unwrap();
        let target = TargetRef::Object(
            state
                .execution
                .window()
                .cards()
                .current_identity(CardId(2))
                .unwrap(),
        );
        state.basis.revision = u64::MAX;
        let saved = state.clone();
        assert_eq!(
            state.advance(GameInput {
                basis: state.basis.clone(),
                actor: a,
                command: GameCommand::Cast { spell, target }
            }),
            Err(GameError::RevisionExhausted)
        );
        assert_eq!(state, saved);
        state.basis.revision = 0;
        for revision in [u64::MAX, u64::MAX - 1] {
            state.execution.set_test_revision(revision);
            let saved = state.clone();
            assert_eq!(
                state.advance(GameInput {
                    basis: state.basis.clone(),
                    actor: a,
                    command: GameCommand::Cast { spell, target }
                }),
                Err(GameError::Effect(EffectError::Window(
                    crate::stack_window::StackWindowError::RevisionExhausted
                )))
            );
            assert_eq!(state, saved);
            assert_eq!(state.execution.mana(a, ManaType::Red), 2.into());
            assert!(state.execution.window().entries().is_empty());
        }
    }
    #[test]
    fn initial_program_allocation_failure_discards_all_prior_instructions() {
        let a = SeatId(0);
        let b = SeatId(1);
        let mut state = GameState::initialize(
            GameId(40),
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
                    SeedCard {
                        card: CardId(1),
                        owner: a,
                        destination: ObjectDestination::Hand,
                        program: Program::instant(
                            ManaCost::one(ManaType::Red),
                            ExecutableBody::new(
                                BodyTarget::SINGLE_CREATURE,
                                vec![
                                    Instruction::DealDamage(Box::new(
                                        crate::toolbox::DealDamageSpec {
                                            source: crate::toolbox::DamageSourceQuery::EntrySource,
                                            recipients: crate::toolbox::DamageTargetQuery::Targets,
                                            amount: crate::program::DamageAmountSpec::Expr(
                                                crate::program::ValueExpr::Literal(2.into()),
                                            ),
                                            exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                        },
                                    )),
                                    Instruction::ApplyContinuous(Box::new(crate::toolbox::ApplyContinuousSpec {
    selector: None,
    payload: crate::toolbox::ContinuousPayload::TargetPreventionShield { amount: 3.into() },
    duration: crate::characteristics::ResolvedDuration::UntilEndOfTurn,
    condition: None,
    one_shot: true,
    as_emblem: None,
    emblem_label: None, record_chosen_player: None,
})),
                                    Instruction::ApplyContinuous(Box::new(crate::toolbox::ApplyContinuousSpec {
    selector: None,
    payload: crate::toolbox::ContinuousPayload::TargetPreventionShield { amount: 4.into() },
    duration: crate::characteristics::ResolvedDuration::UntilEndOfTurn,
    condition: None,
    one_shot: true,
    as_emblem: None,
    emblem_label: None, record_chosen_player: None,
})),
                                    Instruction::DealDamage(Box::new(
                                        crate::toolbox::DealDamageSpec {
                                            source: crate::toolbox::DamageSourceQuery::EntrySource,
                                            recipients: crate::toolbox::DamageTargetQuery::Targets,
                                            amount: crate::program::DamageAmountSpec::Expr(
                                                crate::program::ValueExpr::Literal(5.into()),
                                            ),
                                            exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                                        },
                                    )),
                                ],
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
                            100.into(),
                            std::collections::BTreeSet::new(),
                        ),
                    },
                ],
                vec![CardId(2)],
                vec![FloatingMana {
                    player: a,
                    mana_type: ManaType::Red,
                    amount: 1.into(),
                }],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            ),
        )
        .unwrap()
        .into_state();
        let target = state
            .execution
            .window()
            .cards()
            .current_identity(CardId(2))
            .unwrap();
        let spell = state
            .execution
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
            state = state
                .advance(GameInput {
                    basis: state.basis.clone(),
                    actor,
                    command,
                })
                .unwrap()
                .into_state();
        }
        state.next_decision = u64::MAX;
        let saved = state.clone();
        assert_eq!(
            state.advance(GameInput {
                basis: state.basis.clone(),
                actor: b,
                command: GameCommand::Pass
            }),
            Err(GameError::DecisionIdentityExhausted)
        );
        assert_eq!(state, saved);
        assert_eq!(
            state.execution.creature(target).unwrap().unwrap().damage,
            0.into()
        );
        assert!(state.execution.prevention_shields().next().is_none());
        assert_eq!(state.execution.instruction_index(), None);
        assert!(state.pending.is_none());
    }
    #[test]
    fn allocation_failure_after_a_mixed_reply_preserves_accepted_suspension() {
        let a = SeatId(0);
        let b = SeatId(1);
        let instructions = [
            Instruction::ApplyContinuous(Box::new(crate::toolbox::ApplyContinuousSpec {
                selector: None,
                payload: crate::toolbox::ContinuousPayload::TargetPreventionShield {
                    amount: 1.into(),
                },
                duration: crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                condition: None,
                one_shot: true,
                as_emblem: None,
                emblem_label: None,
                record_chosen_player: None,
            })),
            Instruction::ApplyContinuous(Box::new(
                crate::toolbox::ApplyContinuousSpec::damage_multiplier(2.into()),
            )),
            Instruction::ApplyContinuous(Box::new(
                crate::toolbox::ApplyContinuousSpec::damage_multiplier(3.into()),
            )),
            Instruction::DealDamage(Box::new(crate::toolbox::DealDamageSpec {
                source: crate::toolbox::DamageSourceQuery::EntrySource,
                recipients: crate::toolbox::DamageTargetQuery::Targets,
                amount: crate::program::DamageAmountSpec::Expr(crate::program::ValueExpr::Literal(
                    5.into(),
                )),
                exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
            })),
        ];
        let mut cards: Vec<_> = instructions
            .into_iter()
            .enumerate()
            .map(|(index, instruction)| SeedCard {
                card: CardId(index as u64 + 1),
                owner: a,
                destination: ObjectDestination::Hand,
                program: Program::instant(
                    ManaCost::one(ManaType::Red),
                    ExecutableBody::new(BodyTarget::SINGLE_CREATURE, vec![instruction]),
                ),
            })
            .collect();
        cards.push(SeedCard {
            card: CardId(10),
            owner: b,
            destination: ObjectDestination::Battlefield { controller: b },
            program: Program::creature(
                None,
                1.into(),
                100.into(),
                std::collections::BTreeSet::new(),
            ),
        });
        let context = GameContext::new(
            "test".into(),
            "qualification-synthetic".into(),
            "cards".into(),
            "programs".into(),
            "profile".into(),
            crate::test_support::creature_types::synthetic_vocabulary().id(),
            spellwake_contracts::names::NameRules::literal_names().id(),
        )
        .unwrap();
        let mut state = GameState::initialize(GameId(20), context, {
            // Fixture premise: seeded BF timestamps follow this authored card sequence.
            let initial_battlefield_order = cards
                .iter()
                .filter(|card| {
                    matches!(
                        card.destination,
                        crate::object_identity::ObjectDestination::Battlefield { .. }
                    )
                })
                .map(|card| card.card)
                .collect();
            GameSeed::with_uniform_life(
                vec![a, b],
                a,
                cards,
                initial_battlefield_order,
                vec![FloatingMana {
                    player: a,
                    mana_type: ManaType::Red,
                    amount: 4.into(),
                }],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            )
        })
        .unwrap()
        .into_state();
        for card in 1..=4 {
            let target = state
                .execution
                .window()
                .cards()
                .current_identity(CardId(10))
                .unwrap();
            let spell = state
                .execution
                .window()
                .cards()
                .current_identity(CardId(card))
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
                (b, GameCommand::Pass),
            ] {
                state = state
                    .advance(GameInput {
                        basis: state.basis.clone(),
                        actor,
                        command,
                    })
                    .unwrap()
                    .into_state();
            }
        }
        assert!(state.pending.is_some());
        state.next_decision = u64::MAX;
        let saved = state.clone();
        let shield = state.execution.prevention_shields().next().unwrap().id;
        let pending = state.pending.as_ref().unwrap();
        let RuleFrame::Damage(DamageDecision::Order(frame)) = pending.frame() else {
            panic!("damage ordering expected")
        };
        let application = frame
            .applications()
            .iter()
            .find(|application| application.effect == shield.into())
            .copied()
            .unwrap();
        assert_eq!(
            state.advance(GameInput {
                basis: state.basis.clone(),
                actor: b,
                command: GameCommand::Reply {
                    decision: pending.id,
                    choice: DecisionReply::DamageOrder(application)
                }
            }),
            Err(GameError::DecisionIdentityExhausted)
        );
        assert_eq!(state, saved);
        assert_eq!(
            state
                .execution
                .pending_damage()
                .unwrap()
                .components()
                .next()
                .unwrap()
                .remaining(),
            &5.into()
        );
        assert_eq!(
            state.execution.prevention_shield(shield).unwrap().remaining,
            1.into()
        );
        assert_eq!(state.execution.pending_damage().unwrap().stage(), 0);
    }
    #[test]
    fn context_rejects_missing_or_noncanonical_identity_components() {
        for index in 0..5 {
            for invalid in ["", "   ", " release", "release "] {
                let mut labels =
                    ["release", "rules", "catalogue", "programs", "profile"].map(String::from);
                labels[index] = invalid.into();
                let [release, rules, catalogue, programs, profile] = labels;
                assert_eq!(
                    GameContext::new(
                        release,
                        rules,
                        catalogue,
                        programs,
                        profile,
                        crate::test_support::creature_types::synthetic_vocabulary().id(),
                        spellwake_contracts::names::NameRules::literal_names().id(),
                    ),
                    Err(GameError::InvalidContext)
                );
            }
        }
    }
    #[test]
    fn revision_exhaustion_preserves_private_state_without_forging_a_public_constructor() {
        let context = GameContext::new(
            "r".into(),
            "qualification-synthetic".into(),
            "cards".into(),
            "programs".into(),
            "profile".into(),
            crate::test_support::creature_types::synthetic_vocabulary().id(),
            spellwake_contracts::names::NameRules::literal_names().id(),
        )
        .unwrap();
        let mut game = GameState::initialize(
            GameId(1),
            context,
            GameSeed::with_uniform_life(
                vec![SeatId(0), SeatId(1)],
                SeatId(0),
                vec![],
                vec![],
                vec![],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary(),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            ),
        )
        .unwrap()
        .into_state();
        game.basis.revision = u64::MAX;
        let saved = game.clone();
        assert_eq!(
            game.advance(GameInput {
                basis: game.basis.clone(),
                actor: SeatId(0),
                command: GameCommand::Pass
            }),
            Err(GameError::RevisionExhausted)
        );
        assert_eq!(game, saved);
    }

    #[test]
    fn decision_identity_exhaustion_rejects_the_last_pass_without_partial_resolution() {
        let a = SeatId(0);
        let b = SeatId(1);
        let context = GameContext::new(
            "native-test".into(),
            "qualification-synthetic".into(),
            "cards".into(),
            "programs".into(),
            "profile".into(),
            crate::test_support::creature_types::synthetic_vocabulary().id(),
            spellwake_contracts::names::NameRules::literal_names().id(),
        )
        .unwrap();
        let instant = |card, owner, colour, instructions, body_target| SeedCard {
            card: CardId(card),
            owner,
            destination: ObjectDestination::Hand,
            program: Program::instant(
                ManaCost::one(colour),
                ExecutableBody::new(body_target, instructions),
            ),
        };
        let mut game = GameState::initialize(
            GameId(1),
            context,
            GameSeed::with_uniform_life(
                vec![a, b],
                a,
                vec![
                    instant(
                        1,
                        a,
                        ManaType::Red,
                        vec![Instruction::DealDamage(Box::new(
                            crate::toolbox::DealDamageSpec {
                                source: crate::toolbox::DamageSourceQuery::EntrySource,
                                recipients: crate::toolbox::DamageTargetQuery::Targets,
                                amount: crate::program::DamageAmountSpec::Expr(
                                    crate::program::ValueExpr::Literal(3.into()),
                                ),
                                exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                            },
                        ))],
                        BodyTarget::SINGLE_CREATURE,
                    ),
                    instant(
                        2,
                        b,
                        ManaType::Blue,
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
                            2.into(),
                            2.into(),
                            std::collections::BTreeSet::new(),
                        ),
                    },
                ],
                vec![CardId(3)],
                vec![
                    FloatingMana {
                        player: a,
                        mana_type: ManaType::Red,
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
        let object = |game: &GameState, card| {
            game.execution
                .window()
                .cards()
                .current_identity(CardId(card))
                .unwrap()
        };
        let command = GameCommand::Cast {
            spell: object(&game, 1),
            target: TargetRef::Object(object(&game, 3)),
        };
        game = game
            .advance(GameInput {
                basis: game.basis.clone(),
                actor: a,
                command,
            })
            .unwrap()
            .into_state();
        game = game
            .advance(GameInput {
                basis: game.basis.clone(),
                actor: a,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        let original = game.execution.window().entries()[0].id();
        let command = GameCommand::Cast {
            spell: object(&game, 2),
            target: TargetRef::Stack(original),
        };
        game = game
            .advance(GameInput {
                basis: game.basis.clone(),
                actor: b,
                command,
            })
            .unwrap()
            .into_state();
        game = game
            .advance(GameInput {
                basis: game.basis.clone(),
                actor: b,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        game.next_decision = u64::MAX;
        let saved = game.clone();
        assert_eq!(
            game.advance(GameInput {
                basis: game.basis.clone(),
                actor: a,
                command: GameCommand::Pass
            }),
            Err(GameError::DecisionIdentityExhausted)
        );
        assert_eq!(game, saved);
        assert!(game.pending_decision().is_none());
        assert!(game.execution.window().spell_copies().is_empty());
        assert!(
            matches!(game.execution.window().phase(), WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == a)
        );
        // Accept the first suspension, then fail only after its valid reply creates
        // a copy and the next instruction needs another decision identity.
        game.next_decision = 1;
        let mut pending = game
            .advance(GameInput {
                basis: game.basis.clone(),
                actor: a,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        pending.next_decision = u64::MAX;
        let saved = pending.clone();
        let decision = pending.pending.as_ref().unwrap();
        assert_eq!(
            pending.advance(GameInput {
                basis: pending.basis.clone(),
                actor: b,
                command: GameCommand::Reply {
                    decision: decision.id,
                    choice: DecisionReply::CopyTargets(crate::effects::CopyTargetChoice::Retain)
                }
            }),
            Err(GameError::DecisionIdentityExhausted)
        );
        assert_eq!(pending, saved);
        assert!(pending.execution.window().spell_copies().is_empty());
        assert_eq!(pending.execution.instruction_index(), Some(0));
    }
}

#[cfg(test)]
mod combat_tests {
    use super::*;
    use crate::{
        combat::{AttackDeclaration, BlockDeclaration, BlockStatus},
        effects::{Instruction, Program},
        mana::ManaCost,
        object_identity::{CardId, ObjectDestination},
    };
    const A: SeatId = SeatId(17);
    const B: SeatId = SeatId(4);
    const C: SeatId = SeatId(90);
    const D: SeatId = SeatId(2);

    #[test]
    fn emperor_deployment_requires_a_teammate_taps_and_resolves_on_the_stack() {
        use crate::variants::{DEPLOY_CREATURE, TableVariant};
        let vocabulary = crate::test_support::creature_types::synthetic_vocabulary();
        let names = std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names());
        let context = GameContext::new(
            "r".into(),
            "qualification-synthetic".into(),
            "c".into(),
            "p".into(),
            "emperor".into(),
            vocabulary.id(),
            names.id(),
        )
        .unwrap();
        let mut seed = GameSeed::with_uniform_life(
            (0..6).map(SeatId).collect(),
            SeatId(1),
            vec![SeedCard {
                card: CardId(1),
                owner: SeatId(1),
                destination: ObjectDestination::Battlefield {
                    controller: SeatId(1),
                },
                program: Program::creature(
                    None,
                    2.into(),
                    4.into(),
                    std::collections::BTreeSet::new(),
                )
                .with_printed_keywords([crate::characteristics::KeywordAbility::Haste]),
            }],
            vec![CardId(1)],
            vec![],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocabulary,
            names,
        );
        seed.table_variant = TableVariant::Emperor;
        let game = GameState::initialize_scheduled(
            GameId(809),
            context,
            seed,
            TurnStart {
                number: 2,
                step: Step::PrecombatMain,
            },
        )
        .unwrap()
        .into_state();
        assert!(game.seats_within_range_of_influence(SeatId(1), SeatId(3)));
        assert!(!game.seats_within_range_of_influence(SeatId(3), SeatId(1)));
        assert!(!game.seats_within_range_of_influence(SeatId(1), SeatId(4)));
        let source = object(&game, 1);
        let deploy = |id| {
            command(
                &game,
                SeatId(1),
                GameCommand::ActivateAbility {
                    source,
                    ability: DEPLOY_CREATURE,
                    target: TargetRef::Player(SeatId(id)),
                    payment: None,
                },
            )
        };
        let before = game.clone();
        for id in [1, 3, 4, 5] {
            assert!(game.advance(deploy(id)).is_err());
            assert_eq!(game, before);
        }
        let pending = game.advance(deploy(2)).unwrap().into_state();
        let card = pending.execution.window().cards().get(source).unwrap();
        assert_eq!(card.tapped(), Some(true));
        assert_eq!(card.controller(), Some(SeatId(1)));
        let resolved = round(&pending);
        let card = resolved.execution.window().cards().get(source).unwrap();
        assert_eq!(card.controller(), Some(SeatId(2)));
        assert_eq!(card.owner(), SeatId(1));
        assert_eq!(card.tapped(), Some(true));
    }

    fn fixture(multiplayer: bool) -> GameState {
        let mut cards = vec![];
        for (id, player) in [(1, A), (2, A), (3, B), (4, B), (5, C), (6, D), (7, A)] {
            if !multiplayer && [C, D].contains(&player) {
                continue;
            }
            cards.push(SeedCard {
                card: CardId(id),
                owner: player,
                destination: ObjectDestination::Battlefield { controller: player },
                program: Program::creature(
                    None,
                    2.into(),
                    4.into(),
                    std::collections::BTreeSet::new(),
                ),
            });
        }
        cards.push(SeedCard {
            card: CardId(30),
            owner: A,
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
        });
        cards.push(SeedCard {
            card: CardId(100),
            owner: A,
            destination: ObjectDestination::LibraryBottom,
            program: Program::creature(None, 2.into(), 4.into(), std::collections::BTreeSet::new()),
        });
        let game = GameState::initialize_scheduled(
            GameId(1510),
            GameContext::new(
                "r".into(),
                "qualification-synthetic".into(),
                "c".into(),
                "p".into(),
                "combat-fault".into(),
                crate::test_support::creature_types::synthetic_vocabulary().id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            {
                // Fixture premise: seeded BF timestamps follow this authored card sequence.
                let initial_battlefield_order = cards
                    .iter()
                    .filter(|card| {
                        matches!(
                            card.destination,
                            crate::object_identity::ObjectDestination::Battlefield { .. }
                        )
                    })
                    .map(|card| card.card)
                    .collect();
                GameSeed::with_uniform_life(
                    if multiplayer {
                        vec![B, C, A, D]
                    } else {
                        vec![A, B]
                    },
                    A,
                    cards,
                    initial_battlefield_order,
                    vec![],
                    20.into(),
                    CombatRules::UnrestrictedFreeForAll,
                    crate::test_support::creature_types::synthetic_vocabulary(),
                    std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
                )
            },
            TurnStart::default(),
        )
        .unwrap()
        .into_state();
        let mut next = game;
        while next.turn().unwrap().position().step != Step::BeginningCombat {
            next = round(&next);
        }
        next
    }
    fn object(game: &GameState, id: u64) -> ObjectId {
        game.execution
            .window()
            .cards()
            .current_identity(CardId(id))
            .unwrap()
    }
    fn holder(game: &GameState) -> SeatId {
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution.window().phase()
        else {
            panic!("priority expected")
        };
        holder
    }
    fn command(game: &GameState, actor: SeatId, command: GameCommand) -> GameInput {
        GameInput {
            basis: game.basis.clone(),
            actor,
            command,
        }
    }
    fn pass(game: &GameState) -> GameState {
        game.advance(command(game, holder(game), GameCommand::Pass))
            .unwrap()
            .into_state()
    }
    fn round(game: &GameState) -> GameState {
        let mut next = game.clone();
        for _ in game.execution.window().participants() {
            next = pass(&next);
        }
        next
    }
    fn reply(game: &GameState, choice: DecisionReply) -> GameInput {
        let pending = game.pending.as_ref().unwrap();
        command(
            game,
            pending.chooser(),
            GameCommand::Reply {
                decision: pending.id(),
                choice,
            },
        )
    }
    fn attack(game: &GameState, selected: &[(u64, SeatId)]) -> GameState {
        game.advance(reply(
            game,
            DecisionReply::DeclareAttackers(
                selected
                    .iter()
                    .map(|&(id, defender)| AttackDeclaration {
                        attacker: object(game, id),
                        defender,
                        defending_planeswalker: None,
                    })
                    .collect(),
            ),
        ))
        .unwrap()
        .into_state()
    }
    fn block(game: &GameState, blocker: u64, attacker: u64) -> GameState {
        game.advance(reply(
            game,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: object(game, blocker),
                attacker: object(game, attacker),
            }]),
        ))
        .unwrap()
        .into_state()
    }

    fn pending_damage_assignments() -> GameState {
        let ready = round(&fixture(false));
        let attacking = attack(&ready, &[(1, B), (2, B)]);
        let blocking = round(&attacking);
        let blocked = blocking
            .advance(reply(
                &blocking,
                DecisionReply::DeclareBlockers(vec![
                    BlockDeclaration {
                        blocker: object(&blocking, 3),
                        attacker: object(&blocking, 1),
                    },
                    BlockDeclaration {
                        blocker: object(&blocking, 4),
                        attacker: object(&blocking, 1),
                    },
                ]),
            ))
            .unwrap()
            .into_state();
        let pending = round(&blocked);
        assert!(matches!(
            pending.pending.as_ref().unwrap().frame(),
            RuleFrame::Combat(CombatDecision::DamageAssignments(_))
        ));
        pending
    }

    fn whole_actor_assignments(game: &GameState) -> Vec<crate::combat::CombatDamageAssignment> {
        use crate::{combat::CombatDamageAssignment, damage::DamageRecipient};
        vec![
            CombatDamageAssignment {
                source: object(game, 1),
                target: DamageRecipient::Creature(object(game, 3)),
                amount: 1.into(),
            },
            CombatDamageAssignment {
                source: object(game, 1),
                target: DamageRecipient::Creature(object(game, 4)),
                amount: 1.into(),
            },
            CombatDamageAssignment {
                source: object(game, 2),
                target: DamageRecipient::Player(B),
                amount: 2.into(),
            },
        ]
    }

    #[test]
    fn damage_assignment_reply_covers_forced_sources_and_commits_one_simultaneous_batch() {
        use crate::combat::{AssignmentOrigin, CombatError};
        let game = pending_damage_assignments();
        let saved = game.clone();
        let mut missing_forced = whole_actor_assignments(&game);
        missing_forced.pop();
        assert_eq!(
            game.advance(reply(
                &game,
                DecisionReply::AssignCombatDamage(missing_forced)
            )),
            Err(GameError::Effect(EffectError::Combat(
                CombatError::IncorrectDamageTotal
            )))
        );
        assert_eq!(game, saved);
        assert_eq!(game.execution.life_total(B), Some(&20.into()));
        assert!(game.execution.pending_damage().is_none());
        for id in [1, 2, 3, 4] {
            assert_eq!(
                game.execution
                    .creature(object(&game, id))
                    .unwrap()
                    .unwrap()
                    .damage,
                0.into()
            );
        }
        assert_eq!(
            game.advance(command(&game, A, GameCommand::Pass)),
            Err(GameError::TurnWorkRequired(TurnWork::CombatDamage {
                additional: false
            }))
        );
        let completed = game
            .advance(reply(
                &game,
                DecisionReply::AssignCombatDamage(whole_actor_assignments(&game)),
            ))
            .unwrap();
        assert_eq!(game, saved);
        assert_eq!(completed.damage_journal().batches.len(), 1);
        assert_eq!(completed.damage_journal().attempts.len(), 5);
        assert_eq!(completed.damage_journal().applied.len(), 5);
        assert_eq!(completed.combat_assignments().len(), 2);
        assert_eq!(completed.combat_assignments()[0].player, A);
        assert_eq!(
            completed.combat_assignments()[0].origin,
            AssignmentOrigin::PlayerReply
        );
        assert_eq!(completed.combat_assignments()[0].assignments.len(), 3);
        assert_eq!(completed.combat_assignments()[1].player, B);
        assert_eq!(
            completed.combat_assignments()[1].origin,
            AssignmentOrigin::Forced
        );
        let state = completed.state();
        assert_eq!(state.execution.life_total(B), Some(&18.into()));
        assert!(
            state
                .execution
                .creature(object(&game, 1))
                .unwrap()
                .is_none()
        );
        for id in [3, 4] {
            assert_eq!(
                state
                    .execution
                    .creature(object(state, id))
                    .unwrap()
                    .unwrap()
                    .damage,
                1.into()
            );
        }
        assert_eq!(state.turn().unwrap().position().step, Step::CombatDamage);
        assert_eq!(state.turn().unwrap().stage(), TurnStage::Priority);
        assert_eq!(holder(state), A);
        let passed = pass(state);
        assert_eq!(passed.turn().unwrap().position().step, Step::CombatDamage);
    }

    #[test]
    fn late_damage_schedule_or_check_failure_preserves_the_entire_pending_actor() {
        for revision in [u64::MAX, u64::MAX - 1] {
            let mut game = pending_damage_assignments();
            game.execution.set_test_window_revision(revision);
            let saved = game.clone();
            assert!(
                game.advance(reply(
                    &game,
                    DecisionReply::AssignCombatDamage(whole_actor_assignments(&game)),
                ))
                .is_err()
            );
            assert_eq!(game, saved);
            assert_eq!(game.execution.life_total(B), Some(&20.into()));
            assert!(game.execution.pending_damage().is_none());
            assert!(game.pending.is_some());
        }
    }

    #[test]
    fn late_attack_card_schedule_and_check_failures_preserve_pending_choice_and_all_cards() {
        for fault in 0..3 {
            let mut game = round(&fixture(false));
            match fault {
                0 => game
                    .execution
                    .set_test_object_allocator(u64::MAX - 1, false),
                1 => game.execution.set_test_window_revision(u64::MAX - 1),
                _ => game.execution.set_test_window_revision(u64::MAX - 2),
            }
            let incoming = reply(
                &game,
                DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: object(&game, 1),
                        defender: B,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: object(&game, 2),
                        defender: B,
                        defending_planeswalker: None,
                    },
                ]),
            );
            let saved = game.clone();
            assert!(game.advance(incoming).is_err(), "fault {fault}");
            assert_eq!(game, saved);
            assert!(game.pending.is_some());
            assert!(game.execution.combat().is_none());
            for id in [1, 2] {
                assert_eq!(
                    game.execution
                        .window()
                        .cards()
                        .get(object(&game, id))
                        .unwrap()
                        .tapped(),
                    Some(false)
                );
            }
        }
    }

    #[test]
    fn failure_to_bind_the_new_attacker_decision_preserves_the_last_priority_pass() {
        for token in [false, true] {
            let mut game = pass(&fixture(false));
            if token {
                game.next_decision = u64::MAX;
            } else {
                game.execution.set_test_revision(u64::MAX - 1);
            }
            let saved = game.clone();
            assert!(game.advance(command(&game, B, GameCommand::Pass)).is_err());
            assert_eq!(game, saved);
            assert_eq!(game.turn().unwrap().position().step, Step::BeginningCombat);
            assert_eq!(holder(&game), B);
            assert!(game.pending.is_none());
            assert!(game.execution.combat().is_none());
        }
    }

    #[test]
    fn later_blocker_cursor_allocation_failure_keeps_earlier_accepted_defender() {
        let ready = round(&fixture(true));
        let attacking = attack(&ready, &[(1, D), (2, B), (7, C)]);
        let first = round(&attacking);
        assert_eq!(first.pending.as_ref().unwrap().chooser(), D);
        let mut next = block(&first, 6, 1);
        assert_eq!(next.pending.as_ref().unwrap().chooser(), B);
        next.next_decision = u64::MAX;
        let saved = next.clone();
        assert_eq!(
            next.advance(reply(
                &next,
                DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: object(&next, 3),
                    attacker: object(&next, 2)
                }])
            )),
            Err(GameError::DecisionIdentityExhausted)
        );
        assert_eq!(next, saved);
        let combat = next.execution.combat().unwrap();
        assert!(combat.blocker(object(&next, 6)).is_some());
        assert!(combat.blocker(object(&next, 3)).is_none());
        assert_eq!(
            combat.attacker(object(&next, 1)).unwrap().block_status(),
            BlockStatus::Blocked
        );
        assert_eq!(
            combat.attacker(object(&next, 2)).unwrap().block_status(),
            BlockStatus::NotDeclared
        );
    }

    fn nonempty_end_combat() -> GameState {
        let ready = round(&fixture(false));
        let attacking = attack(&ready, &[(1, B)]);
        let blocking = round(&attacking);
        let blocked = block(&blocking, 3, 1);
        let damage = round(&blocked);
        assert_eq!(damage.turn().unwrap().position().step, Step::CombatDamage);
        assert_eq!(damage.turn().unwrap().stage(), TurnStage::Priority);
        assert_eq!(
            damage
                .execution
                .creature(object(&damage, 1))
                .unwrap()
                .unwrap()
                .damage,
            2.into()
        );
        assert_eq!(
            damage
                .execution
                .creature(object(&damage, 3))
                .unwrap()
                .unwrap()
                .damage,
            2.into()
        );
        let end = round(&damage);
        assert_eq!(end.turn().unwrap().position().step, Step::EndCombat);
        end
    }

    #[test]
    fn private_nonempty_context_clears_only_after_actual_end_combat_priority_exit() {
        let initial = nonempty_end_combat();
        let combat = initial.execution.combat().unwrap().clone();
        assert_eq!(combat.attackers().count(), 1);
        assert_eq!(combat.blockers().count(), 1);
        let cast = initial
            .advance(command(
                &initial,
                A,
                GameCommand::Cast {
                    spell: object(&initial, 30),
                    target: TargetRef::Object(object(&initial, 4)),
                },
            ))
            .unwrap()
            .into_state();
        let resolved = round(&cast);
        assert_eq!(resolved.turn().unwrap().position().step, Step::EndCombat);
        assert_eq!(resolved.execution.combat(), Some(&combat));
        let before = resolved.execution.window().cards().clone();
        let first_pass = pass(&resolved);
        assert_eq!(first_pass.execution.combat(), Some(&combat));
        let exited = pass(&first_pass);
        assert_eq!(exited.turn().unwrap().position().step, Step::PostcombatMain);
        assert!(exited.execution.combat().is_none());
        assert_eq!(exited.execution.window().cards(), &before);
        assert_eq!(
            exited
                .execution
                .window()
                .cards()
                .get(object(&exited, 1))
                .unwrap()
                .tapped(),
            Some(true)
        );
    }

    #[test]
    fn private_nonempty_exit_failure_does_not_publish_metadata_clearing() {
        let mut game = pass(&nonempty_end_combat());
        game.execution.set_test_revision(u64::MAX - 1);
        let saved = game.clone();
        assert!(game.advance(command(&game, B, GameCommand::Pass)).is_err());
        assert_eq!(game, saved);
        assert_eq!(game.execution.combat().unwrap().blockers().count(), 1);
        assert_eq!(game.turn().unwrap().position().step, Step::EndCombat);
    }
}

#[cfg(test)]
mod targeted_trigger_tests;

#[cfg(test)]
mod reference_trace;
#[cfg(test)]
mod targeted_reference_tests;

#[cfg(test)]
mod conditional_reference_tests;

#[cfg(test)]
mod conditional_history_tests;
