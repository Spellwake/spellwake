//! One resolution cursor owns all affected-player choices, owner ordering and commit.
//! These native observations are privileged, including hidden hand domains.
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, ZoneReason};
use crate::program::{
    AffectedPlayers, ChosenHandAction, ObjectFilter, PublicZoneDestination, ResolvingPlayer,
};
use crate::stack_window::ResolutionSelectionMove;
use crate::stack_window::StackEntry;
#[cfg(test)]
mod tests;

/// The kind of an executor-issued selected-object decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionSelectionKind {
    Bolster,
    Amass,
    HandToBattlefield,
    Soulbond,
    EquipmentToToken,
    TokenReceivingEquipment,
    FoundSpellToCast,
    /// CR 701.30a Populate: choose one controlled creature token to copy.
    Populate,
    Exile,
    /// A controlled permanent returns to its owner's hand.
    ReturnToHand,
    /// A controlled current permanent moves to its owner's graveyard.
    Sacrifice,
    /// A physical card moves from its owner's hand to that graveyard.
    Discard,
    /// Interactive Blight N: choose one controlled creature to receive N -1/-1 counters.
    BlightCreature,
    /// Interactive Collect Evidence N: choose graveyard cards whose total mana value is at least N.
    CollectEvidence,
}

/// The original operation retained by the sole work owner.
// Held exclusively inside the single active resolution-selection frame.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionSelectionOperation {
    Bolster {
        amount: u16,
        eligible: BTreeSet<ObjectId>,
    },
    Amass {
        amount: u16,
        army: CreatureTypeId,
        subtype: CreatureTypeId,
        eligible: BTreeSet<ObjectId>,
    },
    RevealedHand {
        chooser: SeatId,
        minimum_mana_value: u16,
        nonland_only: bool,
        filter: Option<Box<ObjectFilter>>,
        count: std::num::NonZeroU8,
        action: ChosenHandAction,
    },
    /// CR 701.30a Populate: choose one controlled creature token to copy.
    Populate,
    ReturnSingle {
        object: ObjectId,
    },
    /// A bound target exiled by a duration-bearing instruction.
    ExileSingle {
        object: ObjectId,
        source: Option<ObjectId>,
        monarch_controller: Option<SeatId>,
    },
    ExileAnnouncedTargets {
        objects: BTreeSet<ObjectId>,
    },
    ExileLinkedTargets {
        objects: BTreeSet<ObjectId>,
        source: ObjectId,
    },
    /// Evaluated types filter a separately checked physical permanent domain.
    Sacrifice {
        primary: ObjectFilter,
        secondary: Option<ObjectFilter>,
    },
    /// The domain and commit both require physical-card origin and exact Hand.
    Discard,
    RandomSacrifice {
        object: ObjectId,
    },
    Blight {
        amount: RulesInteger,
    },
    CollectEvidence {
        minimum: RulesInteger,
    },
}
impl ResolutionSelectionOperation {
    fn is_sacrifice(&self) -> bool {
        matches!(self, Self::Sacrifice { .. } | Self::RandomSacrifice { .. })
    }

    /// Observe the operation discriminant without supplying any work authority.
    pub fn kind(&self) -> ResolutionSelectionKind {
        match self {
            Self::RevealedHand {
                action: ChosenHandAction::Discard,
                ..
            } => ResolutionSelectionKind::Discard,
            Self::RevealedHand {
                action: ChosenHandAction::Exile,
                ..
            } => ResolutionSelectionKind::Exile,
            Self::Populate => ResolutionSelectionKind::Populate,
            Self::Bolster { .. } => ResolutionSelectionKind::Bolster,
            Self::Amass { .. } => ResolutionSelectionKind::Amass,
            Self::ReturnSingle { .. } => ResolutionSelectionKind::ReturnToHand,
            Self::ExileAnnouncedTargets { .. }
            | Self::ExileLinkedTargets { .. }
            | Self::ExileSingle { .. } => ResolutionSelectionKind::Exile,
            Self::Sacrifice { .. } | Self::RandomSacrifice { .. } => {
                ResolutionSelectionKind::Sacrifice
            }
            Self::Discard => ResolutionSelectionKind::Discard,
            Self::Blight { .. } => ResolutionSelectionKind::BlightCreature,
            Self::CollectEvidence { .. } => ResolutionSelectionKind::CollectEvidence,
        }
    }
    fn movement(
        &self,
        selected: &ResolutionSelectedObject,
        destination: crate::program::PublicZoneDestination,
    ) -> Result<ResolutionSelectionMove, EffectError> {
        Ok(match self {
            Self::Populate
            | Self::Bolster { .. }
            | Self::Amass { .. }
            | Self::Blight { .. }
            | Self::CollectEvidence { .. } => {
                return Err(EffectError::InconsistentSelectionWork);
            }
            Self::ExileAnnouncedTargets { .. }
            | Self::ExileLinkedTargets { .. }
            | Self::ReturnSingle { .. }
            | Self::ExileSingle { .. } => ResolutionSelectionMove::BattlefieldEffect {
                player: selected.player,
                object: selected.object,
                destination,
            },
            Self::Sacrifice { .. } | Self::RandomSacrifice { .. } => {
                ResolutionSelectionMove::Sacrifice {
                    player: selected.player,
                    object: selected.object,
                    destination,
                }
            }
            Self::RevealedHand { .. } | Self::Discard => ResolutionSelectionMove::FromHand {
                player: selected.player,
                object: selected.object,
                destination,
            },
        })
    }
    pub(super) fn reason(&self, player: SeatId) -> Result<ZoneReason, EffectError> {
        Ok(match self {
            Self::Populate
            | Self::Bolster { .. }
            | Self::Amass { .. }
            | Self::Blight { .. }
            | Self::CollectEvidence { .. } => {
                return Err(EffectError::InconsistentSelectionWork);
            }
            Self::ReturnSingle { .. } => ZoneReason::ReturnToOwnersHand,
            Self::ExileAnnouncedTargets { .. }
            | Self::ExileLinkedTargets { .. }
            | Self::ExileSingle { .. } => ZoneReason::ExiledByEffect,
            Self::Sacrifice { .. } | Self::RandomSacrifice { .. } => {
                ZoneReason::Sacrifice { player }
            }
            Self::RevealedHand {
                action: ChosenHandAction::Exile,
                ..
            } => ZoneReason::ExiledByEffect,
            Self::RevealedHand {
                action: ChosenHandAction::Discard,
                ..
            }
            | Self::Discard => ZoneReason::Discard { player },
        })
    }
}

/// A complete frozen current-incarnation domain, in actual affected-player order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionSelectionRequirement {
    /// Actual participant required to choose this row's objects.
    pub player: SeatId,
    /// Exact current identities frozen before any participant's selection.
    pub domain: Vec<ObjectId>,
    /// Nonnegative authored amount clamped to this domain before conversion.
    pub required: usize,
}
/// One accepted affected-player answer, retained before any physical movement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionAcceptedSelection {
    /// Actual affected chooser, independent of the selected cards' owners.
    pub player: SeatId,
    /// Distinct exact members of that player's frozen requirement.
    pub objects: Vec<ObjectId>,
}
/// Existing resolution-facing name for the neutral physical owner group.
pub type ResolutionGraveyardGroup = ZoneGraveyardGroup;
/// Existing resolution-facing name for a neutral owner permutation.
pub type ResolutionAcceptedGraveyardOrder = ZoneOwnerOrder;
/// A selected exact incarnation and the player performing this operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionSelectedObject {
    /// Player sacrificing or discarding this object, not inferred from owner.
    pub player: SeatId,
    /// Actual before incarnation, never rebound through a later CardId lookup.
    pub object: ObjectId,
}
/// Complete internal batch. Application order differs from logical publication order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionSelectionBatch {
    /// Original affected-player choices, owned here rather than by the generic reducer.
    pub selections: Vec<ResolutionAcceptedSelection>,
    /// Complete settled replacement plan, absent for historical no-replacement work.
    pub replacements: Option<Box<ZoneReplacementBatch>>,
    /// Publication order: owner APNAP, chosen physical order, then token departures.
    pub logical: Vec<ResolutionSelectedObject>,
    /// Physical top-insertion order, reversing each owner's physical entrants.
    pub application: Vec<ResolutionSelectedObject>,
    /// Complete owner permutations, including internally determined singletons.
    pub owner_orders: Vec<ResolutionAcceptedGraveyardOrder>,
    /// Current Battlefield tokens selected for sacrifice; always empty for Discard.
    pub token_departures: Vec<ObjectId>,
}
/// Mutually exclusive owned stages, never a reply-supplied mutation plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionSelectionStage {
    /// Every domain is frozen; accepted rows form the exact consumed APNAP prefix.
    Choosing {
        /// All affected players, including zero-count requirements.
        requirements: Vec<ResolutionSelectionRequirement>,
        /// First unconsumed requirement; equals accepted.len().
        next_player: usize,
        /// Previously accepted selections, including skipped zero-count rows.
        accepted: Vec<ResolutionAcceptedSelection>,
    },
    /// Complete precommit candidate reducer, retaining this owner's sole cursor.
    Replacing {
        /// Original selections retained by this resolution owner.
        selections: Vec<ResolutionAcceptedSelection>,
        /// Sole generic replacement reducer.
        batch: Box<ZoneReplacementBatch>,
    },
    /// All selections are complete before any owner ordering or physical move.
    Ordering {
        /// Complete affected-player selections retained in actual APNAP order.
        selections: Vec<ResolutionAcceptedSelection>,
        /// Settled final destinations/history; sources still belong to the before-world.
        replacements: Option<Box<ZoneReplacementBatch>>,
        /// Nonempty physical-card groups in owner APNAP order.
        groups: Vec<ResolutionGraveyardGroup>,
        /// First unordered owner group; equals orders.len().
        next_owner: usize,
        /// Accepted owner-order prefix, including internal singleton orders.
        orders: Vec<ResolutionAcceptedGraveyardOrder>,
    },
    /// Internal validated-shape batch awaiting one final revalidation and commit.
    Ready(ResolutionSelectionBatch),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolutionSelectionWork {
    pub(super) cursor: ResolutionCursor,
    operation: ResolutionSelectionOperation,
    stage: ResolutionSelectionStage,
}
/// Borrowed complete state of the one owner. This is not a public seat-safe view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolutionSelectionState<'a> {
    /// Complete borrowed cursor, including body-local values.
    pub cursor: ResolutionState<'a>,
    /// The sole owner's original operation and exact filter.
    pub operation: &'a ResolutionSelectionOperation,
    /// Complete current stage and accepted prefixes; hidden data is privileged.
    pub stage: &'a ResolutionSelectionStage,
}

/// An exact immutable positive selection request issued by the executor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionSelectionFrame {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    operation: ResolutionSelectionKind,
    domain: Vec<ObjectId>,
    required: usize,
}
impl EffectWindow {
    /// Show only the already chosen battlefield permanents in this mixed-zone choice.
    pub fn prior_public_exile_choices(&self) -> impl Iterator<Item = (SeatId, ObjectId)> + '_ {
        std::iter::empty()
    }

    /// Public selections already made during a vow or life-payment choice.
    pub fn prior_vow_choices(&self) -> Vec<(SeatId, ObjectId)> {
        Vec::new()
    }
}
impl ResolutionSelectionFrame {
    pub(super) fn found_spell(
        revision: u64,
        entry: StackEntryId,
        instruction: usize,
        chooser: SeatId,
        domain: Vec<ObjectId>,
    ) -> Self {
        Self {
            revision,
            entry,
            instruction,
            chooser,
            domain,
            required: 1,
            operation: ResolutionSelectionKind::FoundSpellToCast,
        }
    }
    pub(super) fn equipment(
        revision: u64,
        entry: StackEntryId,
        instruction: usize,
        chooser: SeatId,
        domain: Vec<ObjectId>,
        chosen: bool,
    ) -> Self {
        let operation = if chosen {
            ResolutionSelectionKind::TokenReceivingEquipment
        } else {
            ResolutionSelectionKind::EquipmentToToken
        };
        Self {
            revision,
            entry,
            instruction,
            chooser,
            domain,
            required: 1,
            operation,
        }
    }
    pub(super) fn hand_entry(
        revision: u64,
        entry: StackEntryId,
        instruction: usize,
        chooser: SeatId,
        domain: Vec<ObjectId>,
        maximum: usize,
        operation: ResolutionSelectionKind,
    ) -> Self {
        let required = domain.len().min(maximum);
        Self {
            revision,
            entry,
            instruction,
            chooser,
            operation,
            domain,
            required,
        }
    }
    /// Exact executor revision at which this immutable frame is issued.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Actual resolving entry whose captured body owns this work.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Absolute authored instruction index retained by the sole cursor.
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    /// Affected participant authorized to submit the selection.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Operation kind; replies cannot change it or its retained filter.
    pub fn operation(&self) -> ResolutionSelectionKind {
        self.operation
    }
    /// Exact frozen current-incarnation domain, potentially private hand data.
    pub fn domain(&self) -> &[ObjectId] {
        &self.domain
    }
    /// Required distinct member count, clamped by the executor to domain size.
    pub fn minimum(&self) -> usize {
        if self.operation == ResolutionSelectionKind::CollectEvidence {
            return usize::from(self.required > 0);
        }
        if matches!(
            self.operation,
            ResolutionSelectionKind::FoundSpellToCast
                | ResolutionSelectionKind::EquipmentToToken
                | ResolutionSelectionKind::Soulbond
                | ResolutionSelectionKind::HandToBattlefield
        ) {
            0
        } else {
            self.required
        }
    }
    pub fn required(&self) -> usize {
        self.required
    }
}
/// An exact immutable owner permutation request, distinct from a check decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionGraveyardOrderFrame {
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    domain: Vec<ObjectId>,
    destination: PublicZoneDestination,
}
impl ResolutionGraveyardOrderFrame {
    pub(super) fn for_group(
        revision: u64,
        entry: StackEntryId,
        instruction: usize,
        group: &ResolutionGraveyardGroup,
    ) -> Self {
        Self {
            revision,
            entry,
            instruction,
            chooser: group.owner,
            domain: group.entrants.clone(),
            destination: group.destination,
        }
    }
    /// Exact executor revision required when resuming this owner choice.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Actual resolving entry, not a checks or cleanup authority.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Absolute selected-object instruction retained by the cursor.
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    /// Physical owner authorized to order all of these entrants.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Zone into which the ordered physical cards will arrive.
    pub fn destination(&self) -> PublicZoneDestination {
        self.destination
    }
    /// Complete exact physical group, possibly selected by several controllers.
    pub fn domain(&self) -> &[ObjectId] {
        &self.domain
    }
}
impl ResolutionSelectionWork {
    fn frame(&self, revision: u64) -> Option<EffectDecision> {
        match &self.stage {
            ResolutionSelectionStage::Choosing {
                requirements,
                next_player,
                ..
            } => {
                let requirement = requirements.get(*next_player)?;
                (requirement.required > 0).then(|| {
                    EffectDecision::ResolutionSelect(ResolutionSelectionFrame {
                        revision,
                        entry: self.cursor.entry,
                        instruction: self.cursor.instruction,
                        chooser: match self.operation {
                            ResolutionSelectionOperation::RevealedHand { chooser, .. } => chooser,
                            _ => requirement.player,
                        },
                        operation: self.operation.kind(),
                        domain: requirement.domain.clone(),
                        required: requirement.required,
                    })
                })
            }
            ResolutionSelectionStage::Ordering {
                groups, next_owner, ..
            } => {
                let group = groups.get(*next_owner)?;
                (group.entrants.len() > 1).then(|| {
                    EffectDecision::ResolutionGraveyardOrder(
                        ResolutionGraveyardOrderFrame::for_group(
                            revision,
                            self.cursor.entry,
                            self.cursor.instruction,
                            group,
                        ),
                    )
                })
            }
            ResolutionSelectionStage::Replacing { batch: work, .. } => {
                work.frame(revision).map(EffectDecision::ZoneReplacement)
            }
            ResolutionSelectionStage::Ready(_) => None,
        }
    }
}

impl EffectWindow {
    pub(super) fn selection_players(
        &self,
        players: AffectedPlayers,
        controller: SeatId,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<SeatId>, EffectError> {
        match players {
            AffectedPlayers::BoundSlot(slot) => Ok(cursor
                .map(|c| c.env.players(slot).to_vec())
                .unwrap_or_default()),
            AffectedPlayers::One(role) => Ok(vec![self.resolving_player_at(role, cursor)?]),
            AffectedPlayers::EachPlayer => Ok(self.window.apnap_players()?.collect()),
            AffectedPlayers::EachOtherPlayer => Ok(self
                .window
                .apnap_players()?
                .filter(|seat| *seat != controller)
                .collect()),
            AffectedPlayers::YourTeam => Ok(self
                .window
                .apnap_players()?
                .filter(|&seat| crate::variants::are_teammates(&self.seat_teams, controller, seat))
                .collect()),
            AffectedPlayers::StonedPlayers => Ok(self
                .window
                .apnap_players()?
                .filter(|&seat| self.is_player_stoned(seat))
                .collect()),
            AffectedPlayers::EachOpponent => {
                let opponents = self.opponents_of(controller)?;
                Ok(self
                    .window
                    .apnap_players()?
                    .filter(|p| {
                        opponents.contains(p)
                            && !crate::variants::are_teammates(&self.seat_teams, controller, *p)
                    })
                    .collect())
            }
            AffectedPlayers::OpponentsOf(role) => {
                let base = self.resolving_player_at(role, cursor)?;
                let opponents = self.opponents_of(base)?;
                Ok(self
                    .window
                    .apnap_players()?
                    .filter(|p| {
                        opponents.contains(p)
                            && !crate::variants::are_teammates(&self.seat_teams, base, *p)
                    })
                    .collect())
            }
            AffectedPlayers::EachPlayerExcept(role) => {
                let base = self.resolving_player_at(role, cursor)?;
                Ok(self
                    .window
                    .apnap_players()?
                    .filter(|seat| *seat != base)
                    .collect())
            }
        }
    }

    /// Inspect every live requirement, accepted prefix and order without cloning a game.
    /// Hidden domains remain privileged; this accessor supplies no resume authority.
    pub fn resolution_selection_state(&self) -> Option<ResolutionSelectionState<'_>> {
        match self.pending_work.as_ref() {
            Some(PendingWork::ResolutionSelection(work)) => Some(ResolutionSelectionState {
                cursor: (&work.cursor).into(),
                operation: &work.operation,
                stage: &work.stage,
            }),
            None
            | Some(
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
                | PendingWork::Resolution(_)
                | PendingWork::AsEntersBody(_)
                | PendingWork::ResolutionExit(_)
                | PendingWork::OptionalEffect(_)
                | PendingWork::ResolutionPayment(_)
                | PendingWork::ManaColor(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::Damage(_)
                | PendingWork::Checks(_)
                | PendingWork::Combat(_),
            ) => None,
        }
    }
    fn work_selection_frame(&self, work: &ResolutionSelectionWork) -> Option<EffectDecision> {
        work.frame(self.revision)
    }

    /// Derive only the positive current request from the sole owned stage.
    pub(super) fn selection_frame(&self) -> Option<EffectDecision> {
        match self.pending_work.as_ref() {
            Some(PendingWork::ResolutionSelection(work)) => self.work_selection_frame(work),
            None
            | Some(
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
                | PendingWork::Resolution(_)
                | PendingWork::AsEntersBody(_)
                | PendingWork::ResolutionExit(_)
                | PendingWork::OptionalEffect(_)
                | PendingWork::ResolutionPayment(_)
                | PendingWork::ManaColor(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::Damage(_)
                | PendingWork::Checks(_)
                | PendingWork::Combat(_),
            ) => None,
        }
    }

    pub(super) fn hand_selection_departure_admitted(
        &self,
        issued: Option<&EffectDecision>,
    ) -> bool {
        matches!(&self.pending_work, Some(PendingWork::ResolutionSelection(work))
            if matches!(work.operation, ResolutionSelectionOperation::Discard)
                && matches!(work.stage, ResolutionSelectionStage::Choosing { .. }))
            && issued.is_some()
            && self.selection_frame().as_ref() == issued
    }

    /// Discard cohorts use exact owner hands. A vanished hand retires only its own staged choice.
    pub(super) fn refresh_hand_selection_after_departure(&mut self) -> Result<(), EffectError> {
        let check_rows = {
            let Some(PendingWork::ResolutionSelection(work)) = &self.pending_work else {
                return Err(EffectError::WrongSelectionFrame);
            };
            let ResolutionSelectionStage::Choosing {
                requirements,
                next_player,
                accepted,
            } = &work.stage
            else {
                return Err(EffectError::WrongPhase);
            };
            if *next_player != accepted.len() || *next_player > requirements.len() {
                return Err(EffectError::InconsistentSelectionWork);
            }
            let participants = self.window.participants();
            requirements
                .iter()
                .filter(|r| participants.contains(&r.player))
                .map(|r| (r.player, r.domain.clone()))
                .collect::<Vec<_>>()
        };
        for (player, domain) in &check_rows {
            let hand = self
                .window
                .cards()
                .iter()
                .filter(|object| {
                    object.card_id().is_some() && object.zone() == ObjectZone::Hand(*player)
                })
                .map(GameObject::id);
            if !hand.eq(domain.iter().copied()) {
                return Err(EffectError::WrongPhase);
            }
        }
        let participants = self.window.participants().to_vec();
        let Some(PendingWork::ResolutionSelection(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongSelectionFrame);
        };
        let ResolutionSelectionStage::Choosing {
            requirements,
            next_player,
            accepted,
        } = &mut work.stage
        else {
            return Err(EffectError::WrongPhase);
        };
        requirements.retain(|requirement| participants.contains(&requirement.player));
        accepted.retain(|selection| participants.contains(&selection.player));
        *next_player = accepted.len();
        Ok(())
    }

    /// Freeze every affected domain before transferring the existing cursor.
    ///
    /// # Errors
    /// Rejects missing resolving ownership, an invalid captured player/amount,
    /// inconsistent bounded conversion or a failed characteristic evaluation.
    fn source_sacrifice_player(&self, entry: &StackEntry, instruction: &Instruction) -> SeatId {
        if matches!(
            instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::SacrificeEvoked
                    )
                )
        ) && let StackKind::TriggeredAbility { source } = entry.kind()
            && let Some(player) = self
                .window
                .cards()
                .get(source.id())
                .and_then(GameObject::controller)
        {
            return player;
        }
        entry.controller()
    }
    pub(super) fn opposing_sacrifice_prohibited(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        effect_controller: SeatId,
    ) -> Result<bool, EffectError> {
        Ok(evaluated.ignores_opposing_sacrifices(player)
            && self.opponents_of(player)?.contains(&effect_controller))
    }

    pub(super) fn opposing_discard_prohibited(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        effect_controller: SeatId,
    ) -> Result<bool, EffectError> {
        Ok(evaluated.ignores_opposing_discards(player)
            && self.opponents_of(player)?.contains(&effect_controller))
    }

    /// True if the currently resolving stack entry is a triggered ability controlled by a player
    /// protected by `StaticRestriction::TriggeredAbilitiesCantCauseSacrificeOrExile` for `object`
    /// (CR 101.2, e.g. The Master, Multiplied).
    pub(super) fn triggered_ability_prohibits_zone_action(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        is_exile: bool,
    ) -> bool {
        let Some(entry) = self.window.resolving() else {
            return false;
        };
        let ctrl = entry.controller();
        if evaluated.get(object).is_some_and(|obj| {
            obj.controller_effects_cant_affect.get(&ctrl).is_some_and(
                |&(_destroy, exile, _target, sacrifice)| {
                    if is_exile { exile } else { sacrifice }
                },
            )
        }) {
            return true;
        }
        if !matches!(entry.kind(), StackKind::TriggeredAbility { .. }) {
            return false;
        }
        evaluated.get(object).is_some_and(|obj| {
            obj.triggered_abilities_cant_cause_sacrifice_or_exile
                .get(&ctrl)
                .is_some_and(|&include_exile| !is_exile || include_exile)
        })
    }

    /// Send an already-chosen group through ordinary sacrifice replacement and ordering.
    pub(super) fn begin_fixed_sacrifice(
        &mut self,
        controller: SeatId,
        player: SeatId,
        subjects: &[ObjectId],
    ) -> Result<(), EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let protected = self.opposing_sacrifice_prohibited(&evaluated, player, controller)?;
        let objects: Vec<_> = subjects
            .iter()
            .copied()
            .filter(|_| !protected)
            .filter(|id| {
                !evaluated.sacrifice_prohibited(*id)
                    && !self.triggered_ability_prohibits_zone_action(&evaluated, *id, false)
                    && evaluated.get(*id).is_some_and(|o| {
                        o.zone == ObjectZone::Battlefield && o.controller == Some(player)
                    })
            })
            .collect();
        let Some(PendingWork::Resolution(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        self.pending_work = Some(PendingWork::ResolutionSelection(Box::new(
            ResolutionSelectionWork {
                cursor,
                operation: ResolutionSelectionOperation::Sacrifice {
                    primary: ObjectFilter::any(),
                    secondary: None,
                },
                stage: ResolutionSelectionStage::Choosing {
                    requirements: vec![ResolutionSelectionRequirement {
                        player,
                        required: objects.len(),
                        domain: objects.clone(),
                    }],
                    next_player: 1,
                    accepted: vec![ResolutionAcceptedSelection { player, objects }],
                },
            },
        )));
        Ok(())
    }

    pub(super) fn begin_resolution_selection(
        &mut self,
        instruction: &Instruction,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        if self.requires_source_sacrifice(instruction)? {
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?;
            let source_id = match entry.kind() {
                StackKind::TriggeredAbility { source } | StackKind::ActivatedAbility { source } => {
                    Some(source.id())
                }
                StackKind::DelayedCopy { .. }
                    if matches!(
                        instruction,
                        Instruction::ZoneOp(spec)
                            if matches!(
                                spec.destination,
                                crate::toolbox::ZoneDest::Delayed(
                                    crate::toolbox::DelayedZoneAction::SacrificeObjects(_)
                                )
                            )
                    ) =>
                {
                    None
                }
                _ => return Err(EffectError::InconsistentProgram),
            };
            let subjects = match instruction {
                Instruction::ZoneOp(spec)
                    if matches!(
                        spec.destination,
                        crate::toolbox::ZoneDest::Delayed(
                            crate::toolbox::DelayedZoneAction::SacrificeObjects(_)
                        )
                    ) =>
                {
                    let crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::SacrificeObjects(ids),
                    ) = &spec.destination
                    else {
                        unreachable!();
                    };
                    ids.as_slice()
                }
                Instruction::StackOp(spec)
                    if matches!(spec.op, crate::toolbox::StackOpKind::EndStepCast { .. }) =>
                {
                    let crate::toolbox::StackOpKind::EndStepCast { permanent, .. } = &spec.op
                    else {
                        unreachable!();
                    };
                    std::slice::from_ref(permanent)
                }
                _ => std::slice::from_ref(
                    source_id.as_ref().ok_or(EffectError::InconsistentProgram)?,
                ),
            };
            let player = self.source_sacrifice_player(entry, instruction);
            self.begin_fixed_sacrifice(entry.controller(), player, subjects)?;
            return Ok(true);
        }
        // A mass destruction effect chooses no objects. Feed its full cohort into
        // the same replacement, physical-owner ordering and simultaneous commit.
        let all;
        let (players, amount, operation) = match instruction {
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::ChooseRevealedHandCard { .. }
                ) =>
            {
                let crate::toolbox::PlayerMutation::ChooseRevealedHandCard {
                    minimum_mana_value,
                    nonland_only,
                    filter,
                    count,
                    action,
                } = &spec.op
                else {
                    unreachable!();
                };
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let target = self.resolving_player(ResolvingPlayer::TargetPlayer)?;
                let hand: Vec<_> = self
                    .window
                    .cards()
                    .iter()
                    .filter(|object| object.zone() == ObjectZone::Hand(target))
                    .cloned()
                    .map(|object| RulesOccurrence::HandCardRevealed { object })
                    .collect();
                let chooser = entry.controller();
                let cause = EventCause::Instruction {
                    entry: entry.id(),
                    instruction: self
                        .resolution_cursor()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .instruction,
                };
                if !hand.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    self.emit_from(cause, &before, None, append, |_, _, _| Ok(hand))?;
                }
                all = ValueExpr::Literal(i64::from(count.get()).into());
                (
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer),
                    &all,
                    ResolutionSelectionOperation::RevealedHand {
                        chooser,
                        minimum_mana_value: *minimum_mana_value,
                        nonland_only: *nonland_only,
                        filter: filter.clone(),
                        count: *count,
                        action: *action,
                    },
                )
            }
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnPermanentToHand(_)
                    )
                ) =>
            {
                let crate::toolbox::ZoneDest::Delayed(
                    crate::toolbox::DelayedZoneAction::ReturnPermanentToHand(object),
                ) = spec.destination
                else {
                    unreachable!();
                };
                all = ValueExpr::Literal(1.into());
                (
                    AffectedPlayers::EachPlayer,
                    &all,
                    ResolutionSelectionOperation::ReturnSingle { object },
                )
            }
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::ExileDefeatedSiege
                    )
                ) =>
            {
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let (StackKind::TriggeredAbility { source }
                | StackKind::ActivatedAbility { source }) = entry.kind()
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                all = ValueExpr::Literal(1.into());
                (
                    AffectedPlayers::EachPlayer,
                    &all,
                    ResolutionSelectionOperation::ExileSingle {
                        object: source.id(),
                        source: None,
                        monarch_controller: None,
                    },
                )
            }
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ExileObjects(_)
                    )
                ) =>
            {
                let crate::toolbox::ZoneDest::Delayed(
                    crate::toolbox::DelayedZoneAction::ExileObjects(ids),
                ) = &spec.destination
                else {
                    unreachable!();
                };
                let objects: BTreeSet<_> = ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.window
                            .cards()
                            .get(*id)
                            .is_some_and(|p| p.zone() == ObjectZone::Battlefield)
                    })
                    .collect();
                all = ValueExpr::Literal(RulesInteger::from_usize(objects.len()));
                (
                    AffectedPlayers::EachPlayer,
                    &all,
                    ResolutionSelectionOperation::ExileAnnouncedTargets { objects },
                )
            }
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
                ) =>
            {
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let source = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .ok_or(EffectError::InconsistentProgram)?
                    .source
                    .object
                    .id();
                if self
                    .window
                    .cards()
                    .get(source)
                    .is_none_or(|p| p.zone() != ObjectZone::Battlefield)
                {
                    self.advance_instruction()?;
                    return Ok(true);
                }
                let objects = self.legal_permanent_targets()?;
                all = ValueExpr::Literal(RulesInteger::from_usize(objects.len()));
                (
                    AffectedPlayers::EachPlayer,
                    &all,
                    ResolutionSelectionOperation::ExileLinkedTargets { objects, source },
                )
            }
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Populate
                            | crate::toolbox::PlayerKeywordAction::Amass { .. }
                            | crate::toolbox::PlayerKeywordAction::Bolster(_)
                            | crate::toolbox::PlayerKeywordAction::Blight { .. }
                            | crate::toolbox::PlayerKeywordAction::CollectEvidence { .. }
                    )
                ) =>
            {
                match &spec.op {
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Populate,
                    ) => {
                        all = ValueExpr::Literal(1.into());
                        (
                            AffectedPlayers::One(crate::program::ResolvingPlayer::Controller),
                            &all,
                            ResolutionSelectionOperation::Populate,
                        )
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Amass {
                            army,
                            subtype,
                            amount,
                        },
                    ) => {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let resolved_amt = self
                            .resolve_value_expr(entry.controller(), amount)?
                            .to_usize()
                            .map_or(0u16, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        let amass_player = match &spec.players {
                            crate::toolbox::PlayerSelector::Resolving(role) => *role,
                            crate::toolbox::PlayerSelector::Group(AffectedPlayers::One(role)) => {
                                *role
                            }
                            _ => crate::program::ResolvingPlayer::Controller,
                        };
                        let amass_seat = self
                            .resolving_player(amass_player)
                            .unwrap_or_else(|_| entry.controller());
                        let eligible = self.controlled_armies(amass_seat, *army)?;
                        all = ValueExpr::Literal(1.into());
                        (
                            AffectedPlayers::One(amass_player),
                            &all,
                            ResolutionSelectionOperation::Amass {
                                amount: resolved_amt,
                                army: *army,
                                subtype: *subtype,
                                eligible,
                            },
                        )
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Bolster(amount),
                    ) => {
                        let current = self.evaluated_characteristics()?;
                        let controller = self.resolving_player(ResolvingPlayer::Controller)?;
                        let controlled = current.objects.values().filter(|p| {
                            p.zone == ObjectZone::Battlefield
                                && p.controller == Some(controller)
                                && p.is_creature()
                        });
                        let min = controlled
                            .clone()
                            .filter_map(|p| {
                                p.power_toughness.as_ref().map(|pt| &pt.derived.toughness)
                            })
                            .min();
                        let eligible = controlled
                            .filter(|p| {
                                p.power_toughness
                                    .as_ref()
                                    .is_some_and(|pt| Some(&pt.derived.toughness) == min)
                            })
                            .map(|p| p.object)
                            .collect();
                        all = ValueExpr::Literal(1.into());
                        (
                            AffectedPlayers::One(crate::program::ResolvingPlayer::Controller),
                            &all,
                            ResolutionSelectionOperation::Bolster {
                                amount: *amount,
                                eligible,
                            },
                        )
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::Blight { amount },
                    ) => {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let players = match &spec.players {
                            crate::toolbox::PlayerSelector::Resolving(p) => {
                                AffectedPlayers::One(*p)
                            }
                            crate::toolbox::PlayerSelector::Group(group) => *group,
                            crate::toolbox::PlayerSelector::Bound(slot) => {
                                AffectedPlayers::BoundSlot(*slot)
                            }
                            _ => return Err(EffectError::InconsistentProgram),
                        };
                        let count = self
                            .resolve_value_expr(entry.controller(), amount)?
                            .max(0.into());
                        all = ValueExpr::Literal(1.into());
                        (
                            players,
                            &all,
                            ResolutionSelectionOperation::Blight { amount: count },
                        )
                    }
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::CollectEvidence { minimum },
                    ) => {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let player = spec
                            .resolving_player()
                            .ok_or(EffectError::InconsistentProgram)?;
                        let needed = self
                            .resolve_value_expr(entry.controller(), minimum)?
                            .max(0.into());
                        all = ValueExpr::Literal(RulesInteger::from_usize(
                            self.window.cards().iter().count(),
                        ));
                        (
                            AffectedPlayers::One(player),
                            &all,
                            ResolutionSelectionOperation::CollectEvidence { minimum: needed },
                        )
                    }
                    _ => unreachable!(),
                }
            }
            Instruction::ZoneOp(spec) if spec.as_group_sacrifice().is_some() => {
                let Some((players, amount, primary, secondary)) = spec.as_group_sacrifice() else {
                    return Err(EffectError::InconsistentSelectionWork);
                };
                (
                    players,
                    amount,
                    ResolutionSelectionOperation::Sacrifice { primary, secondary },
                )
            }
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                ) =>
            {
                let object = self
                    .resolution_cursor()
                    .and_then(|cursor| cursor.random_selection)
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let (role, operation) = (
                    ResolvingPlayer::TargetPlayer,
                    ResolutionSelectionOperation::RandomSacrifice { object },
                );
                all = ValueExpr::Literal(1.into());
                (AffectedPlayers::One(role), &all, operation)
            }
            Instruction::ZoneOp(spec) if spec.as_group_discard().is_some() => {
                let Some((players, amount)) = spec.as_group_discard() else {
                    return Err(EffectError::InconsistentSelectionWork);
                };
                (players, amount, ResolutionSelectionOperation::Discard)
            }
            Instruction::Jump { .. }
            | Instruction::OptionalSequence { .. }
            | Instruction::ZoneOp(_)
            | Instruction::ApplyContinuous(_)
            | Instruction::PromptChoice(_)
            | Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::StackOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::RepeatLoop(_)
            | Instruction::CreateTokens { .. }
            | Instruction::FixedTargetClause(_)
            | Instruction::SearchLibrary { .. }
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::DrawCards(_)
            | Instruction::MutateObject(_)
            | Instruction::AdjustLife(_)
            | Instruction::DealDamage(_)
            | Instruction::MutatePlayer(_) => return Ok(false),
        };
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let amount = self.resolve_value_expr(entry.controller(), amount)?;
        if amount < 0.into() {
            return Err(EffectError::InconsistentSelectionWork);
        }
        let players = self.selection_players(players, entry.controller(), None)?;
        let evaluated = self.evaluated_characteristics()?;
        let mut requirements = Vec::with_capacity(players.len());
        for player in players {
            let protected = operation.is_sacrifice()
                && self.opposing_sacrifice_prohibited(&evaluated, player, entry.controller())?;
            let domain: Vec<_> = self
                .window
                .cards()
                .iter()
                .filter(|_| !protected)
                .filter(|object| self.selection_eligible(&operation, player, object, &evaluated))
                .map(GameObject::id)
                .collect();
            let bound = RulesInteger::from_usize(domain.len());
            let mut required = std::cmp::min(&amount, &bound)
                .to_usize()
                .ok_or(EffectError::InconsistentSelectionWork)?;
            if let ResolutionSelectionOperation::CollectEvidence { minimum } = &operation {
                let total_mv = domain.iter().fold(RulesInteger::from(0), |acc, id| {
                    acc.plus(&self.object_mana_value(*id))
                });
                if !minimum.is_positive() || total_mv < *minimum {
                    required = 0;
                }
            }
            requirements.push(ResolutionSelectionRequirement {
                player,
                domain,
                required,
            });
        }
        let Some(PendingWork::Resolution(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        self.pending_work = Some(PendingWork::ResolutionSelection(Box::new(
            ResolutionSelectionWork {
                cursor,
                operation,
                stage: ResolutionSelectionStage::Choosing {
                    requirements,
                    next_player: 0,
                    accepted: vec![],
                },
            },
        )));
        Ok(true)
    }

    /// Move resolved `objects` to a concrete `SubjectDestination` (used by both `MoveSubject`
    /// and `SelectZoneCardsToZone`). Caller must resolve `ChoiceTopOrBottom` beforehand.
    pub(super) fn move_objects_to_subject_destination(
        &mut self,
        entry: &StackEntry,
        instruction: usize,
        actor: SeatId,
        objects: &[ObjectId],
        destination: crate::program::SubjectDestination,
        append: &mut RulesJournal,
    ) -> Result<usize, EffectError> {
        Ok(self
            .move_objects_to_subject_destination_ids(
                entry,
                instruction,
                actor,
                objects,
                destination,
                append,
            )?
            .len())
    }

    /// Move resolved `objects` to `destination` and return the post-move `ObjectId`s
    /// (CR 400.7) so subsequent `LastMoved` instructions resolve the new incarnations.
    pub(super) fn move_objects_to_subject_destination_ids(
        &mut self,
        entry: &StackEntry,
        instruction: usize,
        actor: SeatId,
        objects: &[ObjectId],
        destination: crate::program::SubjectDestination,
        append: &mut RulesJournal,
    ) -> Result<Vec<ObjectId>, EffectError> {
        use crate::program::{DelayedReturnTiming, LibraryPlacement, SubjectDestination};
        let mut live: Vec<ObjectId> = objects
            .iter()
            .copied()
            .filter(|id| self.window.cards().get(*id).is_some())
            .collect();
        if matches!(
            destination,
            SubjectDestination::Library(LibraryPlacement::BottomRandom)
        ) {
            let mut seen = BTreeSet::new();
            live.retain(|id| seen.insert(*id));
        } else {
            live.sort();
            live.dedup();
        }
        if live.is_empty() {
            return Ok(Vec::new());
        }
        let source_id = match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            StackKind::CardSpell(id) => Some(*id),
            _ => None,
        };
        if matches!(
            destination,
            SubjectDestination::Exile {
                delayed_return: Some(DelayedReturnTiming::UntilSourceLeaves),
            }
        ) && !source_id.is_some_and(|src| {
            self.window
                .cards()
                .get(src)
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
        }) {
            return Ok(Vec::new());
        }
        let (mut moves, reason): (Vec<(ObjectId, ObjectDestination)>, ZoneReason) =
            match destination {
                SubjectDestination::Battlefield {
                    under_owner_control,
                    ..
                } => {
                    let mut m = Vec::with_capacity(live.len());
                    for id in &live {
                        let owner = self
                            .window
                            .cards()
                            .get(*id)
                            .ok_or(EffectError::UnknownObject)?
                            .owner();
                        let controller = if under_owner_control { owner } else { actor };
                        m.push((*id, ObjectDestination::Battlefield { controller }));
                    }
                    (m, ZoneReason::ReturnFromGraveyardToBattlefield)
                }
                SubjectDestination::Hand => (
                    live.iter()
                        .map(|id| (*id, ObjectDestination::Hand))
                        .collect(),
                    ZoneReason::ReturnToOwnersHand,
                ),
                SubjectDestination::Graveyard => (
                    live.iter()
                        .map(|id| (*id, ObjectDestination::Graveyard))
                        .collect(),
                    ZoneReason::PutLibraryCohortIntoGraveyard,
                ),
                SubjectDestination::Exile { .. } => (
                    live.iter()
                        .map(|id| (*id, ObjectDestination::Exile))
                        .collect(),
                    ZoneReason::ExiledByEffect,
                ),
                SubjectDestination::Library(placement) => {
                    let (dest, to_top, nth_offset) = match placement {
                        LibraryPlacement::Top => (ObjectDestination::LibraryTop, true, None),
                        LibraryPlacement::Bottom | LibraryPlacement::BottomRandom => {
                            (ObjectDestination::LibraryBottom, false, None)
                        }
                        LibraryPlacement::FromTop(offset) => (
                            ObjectDestination::LibraryFromTop(offset),
                            true,
                            Some(usize::from(offset).saturating_add(1)),
                        ),
                        LibraryPlacement::ChoiceTopOrBottom { .. } => {
                            return Err(EffectError::InconsistentProgram);
                        }
                    };
                    let mut same_zone_by_owner: BTreeMap<SeatId, Vec<ObjectId>> = BTreeMap::new();
                    let mut reordered_ids = Vec::new();
                    let mut cross_zone = Vec::new();
                    for &id in &live {
                        if let Some(card) = self.window.cards().get(id)
                            && card.zone() == ObjectZone::Library(card.owner())
                        {
                            same_zone_by_owner.entry(card.owner()).or_default().push(id);
                            reordered_ids.push(id);
                        } else {
                            cross_zone.push((id, dest));
                        }
                    }
                    for (owner, ids) in same_zone_by_owner {
                        self.reorder_library_cards(owner, entry.id(), &ids, to_top, nth_offset)?;
                    }
                    if cross_zone.is_empty() {
                        return Ok(reordered_ids);
                    }
                    (cross_zone, ZoneReason::PutIntoOwnersLibrary(placement))
                }
            };
        for (obj_id, dest) in &mut moves {
            if !matches!(dest, ObjectDestination::Exile)
                && self
                    .window
                    .cards()
                    .get(*obj_id)
                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                && self.temporary_rules.iter().any(|active| {
                    matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::ExileReplacement {
                            trigger: crate::program::TemporaryExileTrigger::LeavesBattlefield,
                            ..
                        }
                    ) && active.resolved_objects.contains(obj_id)
                })
            {
                *dest = ObjectDestination::Exile;
            }
        }
        let mut replacement_batch = None;
        if matches!(destination, SubjectDestination::Battlefield { .. }) {
            let mut entering_controllers = BTreeMap::new();
            let mut intents = Vec::new();
            for &(obj_id, dest) in &moves {
                if let ObjectDestination::Battlefield { controller } = dest {
                    entering_controllers.insert(obj_id, controller);
                    intents.push(zone_replacement::ZoneMoveIntent {
                        before: obj_id,
                        reason,
                    });
                }
            }
            if !intents.is_empty() {
                let mut batch = self.begin_zone_replacements_with_entry(
                    zone_replacement::AuthorizedZoneBatch {
                        cause: EventCause::Instruction {
                            entry: entry.id(),
                            instruction,
                        },
                        action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                        intents,
                    },
                    Some(&entering_controllers),
                )?;
                if batch.progress(self.revision)?.is_none() {
                    for (obj_id, dest) in &mut moves {
                        if let Ok(replaced) = batch.destination(*obj_id) {
                            match replaced {
                                PublicZoneDestination::Battlefield
                                | PublicZoneDestination::Command => {}
                                PublicZoneDestination::Exile => *dest = ObjectDestination::Exile,
                                PublicZoneDestination::Graveyard => {
                                    *dest = ObjectDestination::Graveyard;
                                }
                                PublicZoneDestination::Hand => *dest = ObjectDestination::Hand,
                                PublicZoneDestination::Library => {
                                    *dest = ObjectDestination::LibraryTop;
                                }
                            }
                        }
                    }
                    replacement_batch = Some(batch);
                }
            }
        }
        let before = self.rules_snapshot(None)?;
        let (window, mut movements) = self.window.record_linked_return_moves(&moves)?;
        self.window = window;
        let new_ids: Vec<ObjectId> = movements.iter().map(|m| m.after.id()).collect();
        if let SubjectDestination::Battlefield {
            tapped,
            attacking,
            transformed,
            with_counter,
            attach_to_self,
            ..
        } = destination
        {
            for m in &mut movements {
                if m.after.zone() != ObjectZone::Battlefield {
                    continue;
                }
                let new_id = m.after.id();
                self.characteristics.register_battlefield_entry(new_id)?;
                if tapped && let Ok(updated) = self.window.enter_tapped(new_id) {
                    m.after = updated;
                }
                if transformed
                    && self.window.transform(new_id).is_ok()
                    && let Some(updated) = self.window.cards().get(new_id).cloned()
                {
                    m.after = updated;
                }
                if let Some((ck, cnt)) = with_counter
                    && cnt > 0
                {
                    let amount = RulesInteger::from_usize(usize::from(cnt));
                    match ck {
                        CounterKind::PlusOne => {
                            let _ = self.characteristics.place_counters(
                                new_id,
                                &crate::characteristics::PowerToughnessCounters {
                                    plus_one: amount,
                                    minus_one: 0.into(),
                                },
                            );
                        }
                        CounterKind::MinusOne => {
                            let _ = self.characteristics.place_counters(
                                new_id,
                                &crate::characteristics::PowerToughnessCounters {
                                    plus_one: 0.into(),
                                    minus_one: amount,
                                },
                            );
                        }
                        other => {
                            if let Some(map) =
                                self.characteristics.named_permanent_counters_mut(other)
                            {
                                let cur = map.get(&new_id).cloned().unwrap_or_else(|| 0.into());
                                map.insert(new_id, cur.plus(&amount));
                                if other.keyword_counter_ability().is_some() {
                                    let _ = self.characteristics.refresh_keyword_counter_grant(
                                        entry.id(),
                                        new_id,
                                        other,
                                    );
                                }
                            }
                        }
                    }
                }
                if attach_to_self
                    && let Some(src) = source_id
                    && self
                        .window
                        .cards()
                        .get(src)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    && self
                        .characteristics
                        .attach(new_id, TargetRef::Object(src), false)
                        .is_ok()
                {
                    self.queue_as_becomes_attached_choices_now(new_id);
                }
                if attacking
                    && self.combat.is_some()
                    && let Some(ctrl) = self
                        .window
                        .cards()
                        .get(new_id)
                        .and_then(GameObject::controller)
                        .filter(|&ctrl| self.is_active_seat(ctrl))
                    && let Ok(current_eval) = self.evaluated_characteristics()
                    && let Ok(defenders) = self.attack_destinations(ctrl, &current_eval)
                    && let Some((&target, &seat)) = defenders.first_key_value()
                {
                    let _ = self.put_attacking_at(new_id, seat, target);
                }
            }
        } else {
            let newly_entered_battlefield: Vec<ObjectId> = movements
                .iter()
                .filter(|m| {
                    m.after.zone() == ObjectZone::Battlefield
                        && m.before.zone() != ObjectZone::Battlefield
                })
                .map(|m| m.after.id())
                .collect();
            if !newly_entered_battlefield.is_empty() {
                self.characteristics
                    .register_battlefield_entries(&newly_entered_battlefield)?;
            }
        }
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction,
            },
            &before,
            None,
            append,
            |previous, current, controllers| {
                movements
                    .iter()
                    .map(|m| {
                        zone_occurrence_at(previous, current, m, reason, controllers).map(|value| {
                            occurrence_flow::madness_replaced(
                                value,
                                replacement_batch
                                    .as_ref()
                                    .is_some_and(|b| b.used_madness(m.before.id())),
                            )
                        })
                    })
                    .collect()
            },
        )?;
        if let Some(batch) = replacement_batch.as_ref() {
            self.apply_zone_replacement_extras_from_movements(
                Some(batch),
                &movements,
                EventCause::Instruction {
                    entry: entry.id(),
                    instruction,
                },
                append,
            )?;
        }
        if let SubjectDestination::Exile {
            delayed_return: Some(timing),
        } = destination
            && !new_ids.is_empty()
        {
            match timing {
                DelayedReturnTiming::Immediately => {
                    self.begin_linked_cohort_return(
                        LinkedReturnOrigin::ChosenExile {
                            controller: None,
                            tapped: false,
                            entry: entry.id(),
                            instruction,
                        },
                        new_ids.clone(),
                        append,
                    )?;
                }
                DelayedReturnTiming::NextEndStep => {
                    let snapshot = self.rules_snapshot(None)?;
                    let appearance = source_id
                        .and_then(|sid| {
                            snapshot
                                .view()
                                .appearance(sid)
                                .or_else(|| self.departed_reflexive_sources.get(&sid).cloned())
                        })
                        .or_else(|| {
                            self.execution_bindings(entry.id())
                                .and_then(|b| b.trigger.as_ref())
                                .map(|t| t.source.clone())
                        });
                    if let Some(app) = appearance {
                        self.triggers.delay_step_body(
                            app,
                            entry.controller(),
                            crate::turn::Step::End,
                            false,
                            Box::new(ExecutableBody::new(
                                BodyTarget::None,
                                vec![Instruction::ZoneOp(Box::new(
                                    crate::toolbox::ZoneOpSpec::return_delayed_exile(
                                        new_ids.clone(),
                                    ),
                                ))],
                            )),
                        );
                    }
                }
                DelayedReturnTiming::UntilSourceLeaves => {
                    if let Some(src) = source_id {
                        self.characteristics
                            .linked_exiles
                            .entry(src)
                            .or_default()
                            .extend(new_ids.iter().copied());
                    }
                }
                DelayedReturnTiming::UntilOpponentBecomesMonarch => {
                    for &exiled_id in &new_ids {
                        self.monarch_linked_exiles
                            .push((exiled_id, entry.controller()));
                    }
                }
                DelayedReturnTiming::LinkedGroup(group) => {
                    if let Some(src) = source_id {
                        self.independent_exile_links
                            .entry((src, group))
                            .or_default()
                            .extend(new_ids.iter().copied());
                    }
                }
            }
        }
        Ok(new_ids)
    }
    /// Advance only this instruction's owned stages. No player choice changes cards.
    ///
    /// # Errors
    /// Rejects an absent/inconsistent owner or stage and propagates final batch,
    /// physical movement, publisher and cursor failures. Call only on an owned
    /// tentative successor; no failed prefix is an adoptable game result.
    pub(super) fn progress_resolution_selection(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<Option<EffectDecision>, EffectError> {
        let Some(PendingWork::ResolutionSelection(work)) = self.pending_work.take() else {
            return Err(EffectError::WrongSelectionFrame);
        };
        let ResolutionSelectionWork {
            mut cursor,
            operation,
            mut stage,
        } = *work;
        let discard_entire_hand = self
            .payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(cursor.instruction))
            .is_some_and(|op| {
                matches!(
                    op,
                    Instruction::ZoneOp(spec)
                        if matches!(
                            spec.as_group_discard(),
                            Some((
                                _,
                                ValueExpr::PlayerStat(
                                    crate::program::PlayerStatExpr::LargestHandSize
                                )
                            ))
                        )
                )
            });
        loop {
            stage = match stage {
                ResolutionSelectionStage::Choosing {
                    requirements,
                    mut next_player,
                    mut accepted,
                } => {
                    if accepted.len() != next_player || next_player > requirements.len() {
                        return Err(EffectError::InconsistentSelectionWork);
                    }
                    while let Some(requirement) = requirements.get(next_player) {
                        let forced_army = matches!(
                            operation,
                            ResolutionSelectionOperation::Amass { .. }
                                | ResolutionSelectionOperation::Blight { .. }
                                | ResolutionSelectionOperation::Populate
                        ) && requirement.domain.len() == 1;
                        if discard_entire_hand
                            || forced_army
                            || matches!(
                                operation,
                                ResolutionSelectionOperation::RandomSacrifice { .. }
                                    | ResolutionSelectionOperation::ExileAnnouncedTargets { .. }
                                    | ResolutionSelectionOperation::ExileLinkedTargets { .. }
                                    | ResolutionSelectionOperation::ReturnSingle { .. }
                                    | ResolutionSelectionOperation::ExileSingle { .. }
                            )
                        {
                            accepted.push(ResolutionAcceptedSelection {
                                player: requirement.player,
                                objects: requirement.domain.clone(),
                            });
                            next_player += 1;
                            continue;
                        }
                        if requirement.required > 0 {
                            break;
                        }
                        accepted.push(ResolutionAcceptedSelection {
                            player: requirement.player,
                            objects: vec![],
                        });
                        next_player += 1;
                    }
                    if next_player < requirements.len() {
                        let work = ResolutionSelectionWork {
                            cursor,
                            operation,
                            stage: ResolutionSelectionStage::Choosing {
                                requirements,
                                next_player,
                                accepted,
                            },
                        };
                        let frame = self
                            .work_selection_frame(&work)
                            .ok_or(EffectError::InconsistentSelectionWork)?;
                        self.pending_work = Some(PendingWork::ResolutionSelection(Box::new(work)));
                        return Ok(Some(frame));
                    }
                    if operation == ResolutionSelectionOperation::Populate {
                        let [selection] = accepted.as_slice() else {
                            return Err(EffectError::InconsistentSelectionWork);
                        };
                        let groups = selection
                            .objects
                            .iter()
                            .map(|id| {
                                let program = self
                                    .copiable_program(*id)
                                    .ok_or(EffectError::InconsistentSelectionWork)?;
                                Ok((selection.player, 1, program.clone(), false))
                            })
                            .collect::<Result<Vec<_>, EffectError>>()?;
                        self.pending_work = Some(PendingWork::Resolution(cursor));
                        self.begin_materialized_token_entries(groups, None, false)?;
                        return Ok(None);
                    }
                    if let ResolutionSelectionOperation::Amass {
                        amount,
                        army,
                        subtype,
                        ref eligible,
                    } = operation
                    {
                        let [selection] = accepted.as_slice() else {
                            return Err(EffectError::InconsistentSelectionWork);
                        };
                        if selection.objects.len() != usize::from(!eligible.is_empty()) {
                            return Err(EffectError::InconsistentSelectionWork);
                        }
                        if let [object] = selection.objects.as_slice() {
                            self.grow_army(
                                &cursor,
                                selection.player,
                                *object,
                                [army, subtype],
                                amount,
                                append,
                            )?;
                            cursor.results.last_amassed_army = Some(*object);
                            cursor.last_created_tokens = vec![*object];
                            self.pending_work = Some(PendingWork::Resolution(cursor));
                            self.advance_instruction()?;
                            return Ok(None);
                        }
                        // CR 701.44a: Controller controls no Army creature -> create a 0/0 black
                        // <subtype> Army creature token first, then place mount +1/+1 counters
                        // on it in inish_token_entry.
                        let army_program = self.build_amass_army_token_program(army, subtype)?;
                        self.pending_work = Some(PendingWork::Resolution(cursor));
                        self.begin_materialized_token_entries(
                            vec![(selection.player, 1, army_program, false)],
                            None,
                            false,
                        )?;
                        return Ok(None);
                    }
                    if let ResolutionSelectionOperation::Bolster {
                        amount,
                        ref eligible,
                    } = operation
                    {
                        let [selection] = accepted.as_slice() else {
                            return Err(EffectError::InconsistentSelectionWork);
                        };
                        if selection.objects.len() != usize::from(!eligible.is_empty())
                            || selection.objects.iter().any(|id| !eligible.contains(id))
                        {
                            return Err(EffectError::InconsistentSelectionWork);
                        }
                        self.place_plus_one_counter_amount(
                            selection.objects.to_vec(),
                            i64::from(amount).into(),
                            EventCause::Instruction {
                                entry: cursor.entry,
                                instruction: cursor.instruction,
                            },
                            append,
                        )?;
                        cursor.results.last_moved_objects = selection.objects.to_vec();
                        self.pending_work = Some(PendingWork::Resolution(cursor));
                        self.advance_instruction()?;
                        return Ok(None);
                    }

                    if let ResolutionSelectionOperation::Blight { amount } = operation {
                        let targets: Vec<ObjectId> = accepted
                            .iter()
                            .filter_map(|selection| selection.objects.first().copied())
                            .collect();
                        if !targets.is_empty() {
                            if amount.is_positive() {
                                let before_snapshot = self.rules_snapshot(None)?;
                                let delta = crate::characteristics::PowerToughnessCounters {
                                    plus_one: 0.into(),
                                    minus_one: amount,
                                };
                                let mut placed = Vec::with_capacity(targets.len());
                                for &target_id in &targets {
                                    let before = self.characteristics.counters(target_id);
                                    self.characteristics.place_counters(target_id, &delta)?;
                                    let after = self.characteristics.counters(target_id);
                                    placed.push((target_id, before, after));
                                }
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: cursor.entry,
                                        instruction: cursor.instruction,
                                    },
                                    &before_snapshot,
                                    None,
                                    append,
                                    |previous, current, _| {
                                        let mut occs = Vec::with_capacity(placed.len());
                                        for (target_id, before, after) in &placed {
                                            occs.push(RulesOccurrence::CountersPlaced {
                                                object: *target_id,
                                                before: before.clone(),
                                                added: delta.clone(),
                                                after: after.clone(),
                                                before_appearance: Box::new(
                                                    previous
                                                        .appearance(*target_id)
                                                        .ok_or(EffectError::InconsistentProgram)?,
                                                ),
                                                after_appearance: Box::new(
                                                    current
                                                        .appearance(*target_id)
                                                        .ok_or(EffectError::InconsistentProgram)?,
                                                ),
                                            });
                                        }
                                        Ok(occs)
                                    },
                                )?;
                            }
                            let count = RulesInteger::from_usize(targets.len());
                            cursor.results.last_moved_objects = targets;
                            cursor.results.last_action_succeeded = true;
                            cursor.results.last_action_count = Some(count);
                        } else {
                            cursor.results.last_moved_objects.clear();
                            cursor.results.last_action_succeeded = false;
                            cursor.results.last_action_count = Some(0.into());
                        }
                        self.pending_work = Some(PendingWork::Resolution(cursor));
                        self.advance_instruction()?;
                        return Ok(None);
                    }
                    if let ResolutionSelectionOperation::CollectEvidence { minimum } = operation {
                        let [selection] = accepted.as_slice() else {
                            return Err(EffectError::InconsistentSelectionWork);
                        };
                        let succeeded = if !minimum.is_positive() {
                            true
                        } else if selection.objects.is_empty() {
                            false
                        } else {
                            let before = self.rules_snapshot(None)?;
                            let moves: Vec<_> = selection
                                .objects
                                .iter()
                                .map(|id| ResolutionSelectionMove::GraveyardReturn {
                                    player: selection.player,
                                    object: *id,
                                    destination: PublicZoneDestination::Exile,
                                })
                                .collect();
                            let (window, movements) =
                                self.window.record_resolution_selection_moves(
                                    self.window.revision(),
                                    cursor.entry,
                                    moves,
                                )?;
                            self.window = window;
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: cursor.entry,
                                    instruction: cursor.instruction,
                                },
                                &before,
                                None,
                                append,
                                |previous, current, controllers| {
                                    let mut events = movements
                                        .iter()
                                        .map(|m| {
                                            zone_occurrence_at(
                                                previous,
                                                current,
                                                m,
                                                ZoneReason::ExiledByEffect,
                                                controllers,
                                            )
                                        })
                                        .collect::<Result<Vec<_>, _>>()?;
                                    events.push(
                                        crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                                            player: selection.player,
                                            action: crate::program::PlayerTriggerAction::CollectedEvidence,
                                        },
                                    );
                                    Ok(events)
                                },
                            )?;
                            true
                        };
                        cursor.results.last_action_succeeded = succeeded;
                        cursor.results.last_action_count =
                            Some(RulesInteger::from_usize(selection.objects.len()));
                        self.pending_work = Some(PendingWork::Resolution(cursor));
                        self.advance_instruction()?;
                        return Ok(None);
                    }
                    let replacements =
                        self.begin_selection_replacements(&cursor, &operation, accepted.clone())?;
                    if (!replacements.sources().is_empty()
                        || matches!(
                            operation,
                            ResolutionSelectionOperation::RevealedHand { .. }
                                | ResolutionSelectionOperation::ExileAnnouncedTargets { .. }
                                | ResolutionSelectionOperation::ExileLinkedTargets { .. }
                                | ResolutionSelectionOperation::ReturnSingle { .. }
                                | ResolutionSelectionOperation::ExileSingle { .. }
                        ))
                        && !replacements.candidates().is_empty()
                    {
                        ResolutionSelectionStage::Replacing {
                            selections: accepted,
                            batch: Box::new(replacements),
                        }
                    } else {
                        let groups = self.selection_arrival_groups(&accepted, None)?;
                        ResolutionSelectionStage::Ordering {
                            replacements: None,
                            selections: accepted,
                            groups,
                            next_owner: 0,
                            orders: vec![],
                        }
                    }
                }
                ResolutionSelectionStage::Replacing {
                    selections,
                    batch: mut replacements,
                } => {
                    if let Some(frame) = replacements.progress(self.revision)? {
                        self.pending_work = Some(PendingWork::ResolutionSelection(Box::new(
                            ResolutionSelectionWork {
                                cursor,
                                operation,
                                stage: ResolutionSelectionStage::Replacing {
                                    selections,
                                    batch: replacements,
                                },
                            },
                        )));
                        return Ok(Some(frame));
                    }
                    let groups = self.selection_arrival_groups(&selections, Some(&replacements))?;
                    ResolutionSelectionStage::Ordering {
                        selections,
                        replacements: Some(replacements),
                        groups,
                        next_owner: 0,
                        orders: vec![],
                    }
                }
                ResolutionSelectionStage::Ordering {
                    replacements,
                    selections,
                    groups,
                    mut next_owner,
                    mut orders,
                } => {
                    if orders.len() != next_owner || next_owner > groups.len() {
                        return Err(EffectError::InconsistentSelectionWork);
                    }
                    next_graveyard_group(&groups, &mut orders)?;
                    next_owner = orders.len();
                    if next_owner < groups.len() {
                        let work = ResolutionSelectionWork {
                            cursor,
                            operation,
                            stage: ResolutionSelectionStage::Ordering {
                                replacements,
                                selections,
                                groups,
                                next_owner,
                                orders,
                            },
                        };
                        let frame = self
                            .work_selection_frame(&work)
                            .ok_or(EffectError::InconsistentSelectionWork)?;
                        self.pending_work = Some(PendingWork::ResolutionSelection(Box::new(work)));
                        return Ok(Some(frame));
                    }
                    ResolutionSelectionStage::Ready(self.selection_batch_replaced(
                        &selections,
                        orders,
                        replacements,
                    )?)
                }
                ResolutionSelectionStage::Ready(batch) => {
                    if matches!(operation, ResolutionSelectionOperation::Discard) {
                        cursor.results.discarded_types.clear();
                        cursor.results.discarded_types_by_player.clear();
                        cursor.results.last_nonland_discarded = 0;
                        cursor.discarded_nonland_mana_value = None;
                        if !batch.logical.is_empty() {
                            let current = self.evaluated_characteristics()?;
                            let nonland_count = batch
                                .logical
                                .iter()
                                .filter(|selection| {
                                    current
                                        .get(selection.object)
                                        .is_some_and(|card| !card.has_type(CardType::Land))
                                })
                                .count();
                            cursor.results.last_nonland_discarded =
                                u16::try_from(nonland_count).unwrap_or(u16::MAX);
                            cursor.results.discarded_types = batch
                                .logical
                                .iter()
                                .filter_map(|selection| current.get(selection.object))
                                .flat_map(|card| card.current_types.iter().copied())
                                .collect();
                            for selection in &batch.logical {
                                if let Some(card) = current.get(selection.object) {
                                    cursor
                                        .results
                                        .discarded_types_by_player
                                        .entry(card.owner)
                                        .or_default()
                                        .extend(card.current_types.iter().copied());
                                }
                            }
                        }
                        if batch.logical.len() == 1 {
                            let object = batch.logical[0].object;
                            let current = self.evaluated_characteristics()?;
                            if current
                                .get(object)
                                .is_some_and(|value| !value.has_type(CardType::Land))
                            {
                                cursor.discarded_nonland_mana_value =
                                    self.copiable_program(object).map(Program::mana_value);
                            }
                        }
                    }

                    let repeat_random_sacrifice = matches!(
                        operation,
                        ResolutionSelectionOperation::RandomSacrifice { .. }
                    ) && if let Some(row) = batch.logical.first() {
                        self.evaluated_characteristics()?
                            .get(row.object)
                            .is_some_and(|permanent| !permanent.has_type(CardType::Land))
                    } else {
                        false
                    };
                    if operation.is_sacrifice() {
                        cursor.results.last_sacrifice = !batch.logical.is_empty();
                        let evaluated = self.evaluated_characteristics()?;
                        cursor.results.last_sacrificed_creature = batch
                            .logical
                            .first()
                            .and_then(|row| evaluated.get(row.object))
                            .filter(|permanent| permanent.is_creature())
                            .and_then(|permanent| permanent.power_toughness.as_ref())
                            .map(|stats| stats.derived.clone());
                        cursor.results.last_sacrificed_mv = batch
                            .logical
                            .first()
                            .and_then(|row| self.permanent_mana_value(row.object));
                    }

                    let eval_lki = self.evaluated_characteristics()?;
                    cursor.results.last_action_lki = batch
                        .logical
                        .iter()
                        .filter_map(|row| eval_lki.get(row.object).cloned())
                        .collect();
                    cursor.results.last_action_succeeded = !batch.logical.is_empty();
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(batch.logical.len()));
                    self.commit_resolution_selection(&mut cursor, &operation, &batch, append)?;
                    cursor.revealed_piles = None;
                    cursor.results.sampled_graveyard_cards = None;
                    if matches!(
                        operation,
                        ResolutionSelectionOperation::RandomSacrifice { .. }
                    ) {
                        cursor.random_selection = None;
                    }
                    if repeat_random_sacrifice {
                        self.pending_work = Some(PendingWork::Resolution(cursor));
                        return Ok(None);
                    }
                    if matches!(operation, ResolutionSelectionOperation::Discard) {
                        let mut discarded = BTreeMap::new();
                        for row in &batch.logical {
                            *discarded.entry(row.player).or_insert(0usize) += 1;
                        }
                        cursor.largest_discard = Some(discarded.into_values().max().unwrap_or(0));
                    }
                    #[cfg(test)]
                    let observed = (cursor.entry, cursor.instruction);
                    self.pending_work = Some(PendingWork::Resolution(cursor));
                    self.advance_instruction()?;
                    #[cfg(test)]
                    super::characteristic_observations::instruction(
                        self,
                        "Completed",
                        observed.0,
                        observed.1,
                        None,
                    );
                    return Ok(None);
                }
            };
        }
    }
    /// Accept one exact executor frame on a tentative clone of this accepted state.
    ///
    /// # Errors
    /// Rejects stale/exhausted revisions, wrong frames/actors/reply kinds,
    /// incorrect cardinality, duplicate/outside members and incomplete owner
    /// permutations. Propagates later stage/commit failures without mutating self.
    pub(super) fn resume_resolution_selection(
        &self,
        expected: u64,
        frame: &EffectDecision,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.selection_frame().as_ref() != Some(frame) {
            return Err(EffectError::WrongSelectionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let mut next = self.clone();
        let Some(PendingWork::ResolutionSelection(work)) = next.pending_work.as_mut() else {
            return Err(EffectError::WrongSelectionFrame);
        };
        match (&mut work.stage, reply) {
            (
                ResolutionSelectionStage::Replacing {
                    batch: replacements,
                    ..
                },
                DecisionReply::ZoneReplacement(reply),
            ) => {
                let EffectDecision::ZoneReplacement(bound) = frame else {
                    return Err(ZoneReplacementError::WrongFrame.into());
                };
                replacements.accept(self.revision, bound, actor, reply)?;
            }
            (
                ResolutionSelectionStage::Choosing {
                    requirements,
                    next_player,
                    accepted,
                },
                DecisionReply::SelectResolution(objects),
            ) => {
                let requirement = requirements
                    .get(*next_player)
                    .ok_or(EffectError::InconsistentSelectionWork)?;
                if accepted.len() != *next_player {
                    return Err(EffectError::InconsistentSelectionWork);
                }
                if objects.len() > requirement.required {
                    return Err(EffectError::InvalidSelectionCount);
                }
                if let ResolutionSelectionOperation::CollectEvidence { minimum } = &work.operation {
                    let chosen_mv = objects.iter().fold(RulesInteger::from(0), |acc, id| {
                        acc.plus(&self.object_mana_value(*id))
                    });
                    if objects.is_empty() || chosen_mv < *minimum {
                        return Err(EffectError::InvalidSelectionCount);
                    }
                    if let Some(entry) = self.window.resolving() {
                        let remaining_steps = self.remaining_compound_cost_steps(
                            entry,
                            Some(&work.cursor),
                            work.cursor.instruction,
                            None,
                        )?;
                        if !remaining_steps.is_empty() {
                            let chosen_set: BTreeSet<ObjectId> = objects.iter().copied().collect();
                            if !self.can_complete_compound_steps(&remaining_steps, &chosen_set, &[])
                            {
                                return Err(EffectError::SelectionOutsideDomain);
                            }
                        }
                    }
                } else if objects.len() != requirement.required {
                    return Err(EffectError::InvalidSelectionCount);
                }
                let unique: BTreeSet<_> = objects.iter().copied().collect();
                if unique.len() != objects.len() {
                    return Err(EffectError::DuplicateSelection);
                }
                if !objects
                    .iter()
                    .all(|object| requirement.domain.contains(object))
                {
                    return Err(EffectError::SelectionOutsideDomain);
                }

                accepted.push(ResolutionAcceptedSelection {
                    player: requirement.player,
                    objects,
                });
                *next_player = next_player
                    .checked_add(1)
                    .ok_or(EffectError::InconsistentSelectionWork)?;
            }
            (
                ResolutionSelectionStage::Ordering {
                    groups,
                    next_owner,
                    orders,
                    ..
                },
                DecisionReply::OrderResolutionGraveyard(top_to_bottom),
            ) => {
                let group = groups
                    .get(*next_owner)
                    .ok_or(EffectError::InconsistentSelectionWork)?;
                if orders.len() != *next_owner {
                    return Err(EffectError::InconsistentSelectionWork);
                }
                validate_graveyard_order(group, &top_to_bottom)?;
                orders.push(ResolutionAcceptedGraveyardOrder {
                    owner: actor,
                    top_to_bottom,
                });
                *next_owner = next_owner
                    .checked_add(1)
                    .ok_or(EffectError::InconsistentSelectionWork)?;
            }
            (_, _) => return Err(EffectError::WrongDecisionKind),
        }
        next.revision = revision;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            RulesJournal::default(),
        )
    }
    pub(super) fn selection_arrival_groups(
        &self,
        selections: &[ResolutionAcceptedSelection],
        replacements: Option<&ZoneReplacementBatch>,
    ) -> Result<Vec<ResolutionGraveyardGroup>, EffectError> {
        self.zone_arrival_groups(
            &selections
                .iter()
                .flat_map(|s| s.objects.iter().copied())
                .collect::<Vec<_>>(),
            replacements,
        )
    }
    pub(super) fn selection_batch_replaced(
        &self,
        selections: &[ResolutionAcceptedSelection],
        orders: Vec<ResolutionAcceptedGraveyardOrder>,
        replacements: Option<Box<ZoneReplacementBatch>>,
    ) -> Result<ResolutionSelectionBatch, EffectError> {
        let mut players = BTreeMap::new();
        let mut objects = vec![];
        for selection in selections {
            for &id in &selection.objects {
                if players.insert(id, selection.player).is_some() {
                    return Err(EffectError::InconsistentSelectionWork);
                }
                objects.push(id);
            }
        }
        let plan = self.zone_move_plan(&objects, &orders, replacements.as_deref())?;
        let rows = |ids: &[ObjectId]| {
            ids.iter()
                .map(|id| {
                    Ok(ResolutionSelectedObject {
                        object: *id,
                        player: *players
                            .get(id)
                            .ok_or(EffectError::InconsistentSelectionWork)?,
                    })
                })
                .collect::<Result<Vec<_>, EffectError>>()
        };
        Ok(ResolutionSelectionBatch {
            selections: selections.to_vec(),
            logical: rows(&plan.logical)?,
            application: rows(
                &plan
                    .application
                    .iter()
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>(),
            )?,
            owner_orders: orders,
            token_departures: plan.token_departures,
            replacements,
        })
    }

    fn commit_resolution_selection(
        &mut self,
        cursor: &mut ResolutionCursor,
        operation: &ResolutionSelectionOperation,
        batch: &ResolutionSelectionBatch,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        if entry.id() != cursor.entry {
            return Err(EffectError::WrongResolutionFrame);
        }
        let actual = self
            .payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|body| body.get(cursor.instruction))
            .ok_or(EffectError::InconsistentSelectionWork)?;
        let exile_siege = matches!(
            actual,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::ExileDefeatedSiege
                    )
                )
        );
        let players = match (operation, actual) {
            (
                ResolutionSelectionOperation::RevealedHand {
                    chooser,
                    minimum_mana_value,
                    nonland_only,
                    filter,
                    count,
                    action,
                },
                Instruction::MutatePlayer(spec),
            ) if matches!(
                &spec.op,
                crate::toolbox::PlayerMutation::ChooseRevealedHandCard {
                    minimum_mana_value: minimum,
                    nonland_only: nonland,
                    filter: expected_filter,
                    count: required,
                    action: expected,
                } if *chooser == entry.controller()
                    && minimum_mana_value == minimum
                    && nonland_only == nonland
                    && filter == expected_filter
                    && count == required
                    && action == expected
            ) =>
            {
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
            }
            (
                ResolutionSelectionOperation::ExileLinkedTargets { objects, source },
                Instruction::MutatePlayer(spec),
            ) if matches!(
                spec.op,
                crate::toolbox::PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
            ) && *objects == self.legal_permanent_targets()?
                && self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .is_some_and(|t| t.source.object.id() == *source) =>
            {
                AffectedPlayers::EachPlayer
            }
            (
                ResolutionSelectionOperation::ExileAnnouncedTargets { objects },
                Instruction::ZoneOp(spec),
            ) if matches!(
                &spec.destination,
                crate::toolbox::ZoneDest::Delayed(
                    crate::toolbox::DelayedZoneAction::ExileObjects(ids)
                ) if *objects
                    == ids
                        .iter()
                        .copied()
                        .filter(|id| {
                            self.window
                                .cards()
                                .get(*id)
                                .is_some_and(|p| p.zone() == ObjectZone::Battlefield)
                        })
                        .collect()
            ) =>
            {
                AffectedPlayers::EachPlayer
            }
            (ResolutionSelectionOperation::ReturnSingle { object }, Instruction::ZoneOp(spec))
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnPermanentToHand(expected)
                    ) if *object == expected
                ) =>
            {
                AffectedPlayers::EachPlayer
            }
            (
                ResolutionSelectionOperation::Sacrifice { primary, secondary },
                Instruction::ZoneOp(spec),
            ) if *primary == ObjectFilter::any()
                && secondary.is_none()
                && matches!(
                    &spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::SacrificeObjects(objects)
                    ) if batch
                        .logical
                        .iter()
                        .all(|selection| objects.contains(&selection.object))
                ) =>
            {
                AffectedPlayers::One(crate::program::ResolvingPlayer::Controller)
            }
            (
                ResolutionSelectionOperation::Sacrifice { primary, secondary },
                Instruction::StackOp(spec),
            ) if *primary == ObjectFilter::any()
                && secondary.is_none()
                && matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::EndStepCast {
                        kind: crate::program::EndStepCast::Blitz,
                        permanent,
                        ..
                    } if matches!(
                        entry.kind(),
                        StackKind::TriggeredAbility { .. } | StackKind::ActivatedAbility { .. }
                    ) && batch
                        .logical
                        .iter()
                        .all(|selection| selection.object == permanent)
                ) =>
            {
                AffectedPlayers::One(crate::program::ResolvingPlayer::Controller)
            }
            (
                ResolutionSelectionOperation::Sacrifice { primary, secondary },
                Instruction::MutateObject(spec),
            ) if *primary == ObjectFilter::any()
                && secondary.is_none()
                && matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::SacrificeEvoked
                            | crate::toolbox::KeywordZoneOp::SacrificeStateTriggerSource
                    ) | crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                        crate::program::CounterKeyword::Fading(_)
                            | crate::program::CounterKeyword::VanishingLastCounter
                    )
                )
                && matches!(
                    entry.kind(),
                    StackKind::TriggeredAbility { source }
                        | StackKind::ActivatedAbility { source }
                        if batch
                            .logical
                            .iter()
                            .all(|selection| selection.object == source.id())
                ) =>
            {
                AffectedPlayers::One(crate::program::ResolvingPlayer::Controller)
            }
            (
                ResolutionSelectionOperation::RandomSacrifice { object },
                Instruction::MutatePlayer(spec),
            ) if matches!(
                spec.op,
                crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
            ) && cursor.random_selection == Some(*object) =>
            {
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
            }
            (ResolutionSelectionOperation::Discard, Instruction::ZoneOp(spec))
                if spec.as_group_discard().is_some() =>
            {
                let Some((players, _)) = spec.as_group_discard() else {
                    return Err(EffectError::InconsistentSelectionWork);
                };
                players
            }
            (
                ResolutionSelectionOperation::ExileSingle {
                    object,
                    source: None,
                    monarch_controller: None,
                },
                Instruction::MutateObject(spec),
            ) if matches!(
                spec.op,
                crate::toolbox::ObjectMutation::KeywordZoneAction(
                    crate::toolbox::KeywordZoneOp::ExileDefeatedSiege
                )
            ) && matches!(
                entry.kind(),
                StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source }
                    if *object == source.id()
            ) =>
            {
                AffectedPlayers::EachPlayer
            }
            (
                ResolutionSelectionOperation::Sacrifice { primary, secondary },
                Instruction::ZoneOp(spec),
            ) if spec.as_group_sacrifice().is_some_and(
                |(_, _, actual_primary, actual_secondary)| {
                    *primary == actual_primary && *secondary == actual_secondary
                },
            ) =>
            {
                let Some((players, _, _, _)) = spec.as_group_sacrifice() else {
                    return Err(EffectError::InconsistentSelectionWork);
                };
                players
            }
            _ => return Err(EffectError::InconsistentSelectionWork),
        };
        let players: BTreeSet<_> = match players {
            AffectedPlayers::One(_)
                if matches!(
                    actual,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::KeywordZoneAction(
                                crate::toolbox::KeywordZoneOp::SacrificeEvoked
                            )
                        )
                ) =>
            {
                [self.source_sacrifice_player(entry, actual)].into()
            }
            players => self
                .selection_players(players, entry.controller(), Some(cursor))?
                .into_iter()
                .collect(),
        };
        let evaluated = self.evaluated_characteristics()?;
        let mut unique = BTreeSet::new();
        for selected in &batch.logical {
            let object = self
                .window
                .cards()
                .get(selected.object)
                .ok_or(EffectError::InconsistentSelectionWork)?;
            if !unique.insert(selected.object)
                || !players.contains(&selected.player)
                || (operation.is_sacrifice()
                    && self.opposing_sacrifice_prohibited(
                        &evaluated,
                        selected.player,
                        entry.controller(),
                    )?)
                || !self.selection_eligible(operation, selected.player, object, &evaluated)
            {
                return Err(EffectError::InconsistentSelectionWork);
            }
        }
        let application: BTreeMap<_, _> = batch
            .application
            .iter()
            .map(|row| (row.object, row.player))
            .collect();
        let logical: BTreeMap<_, _> = batch
            .logical
            .iter()
            .map(|row| (row.object, row.player))
            .collect();
        if application != logical || application.len() != batch.application.len() {
            return Err(EffectError::InconsistentSelectionWork);
        }
        let mut selections = BTreeMap::<SeatId, Vec<ObjectId>>::new();
        for row in &batch.logical {
            selections.entry(row.player).or_default().push(row.object);
        }
        let selections: Vec<_> = selections
            .into_iter()
            .map(|(player, objects)| ResolutionAcceptedSelection { player, objects })
            .collect();
        if matches!(
            operation,
            ResolutionSelectionOperation::RevealedHand { .. }
                | ResolutionSelectionOperation::ExileAnnouncedTargets { .. }
                | ResolutionSelectionOperation::ExileLinkedTargets { .. }
                | ResolutionSelectionOperation::ReturnSingle { .. }
        ) && !batch.logical.is_empty()
            && batch.replacements.is_none()
        {
            return Err(EffectError::InconsistentSelectionWork);
        }
        if let Some(replacements) = &batch.replacements {
            replacements.verify(self, cursor, operation, batch.selections.clone())?;
        }
        let expected_groups =
            self.selection_arrival_groups(&selections, batch.replacements.as_deref())?;
        if expected_groups.len() != batch.owner_orders.len() {
            return Err(EffectError::InconsistentSelectionWork);
        }
        for (group, order) in expected_groups.iter().zip(&batch.owner_orders) {
            if group.owner != order.owner
                || group.entrants.len() != order.top_to_bottom.len()
                || group.entrants.iter().copied().collect::<BTreeSet<_>>()
                    != order.top_to_bottom.iter().copied().collect::<BTreeSet<_>>()
            {
                return Err(EffectError::InconsistentSelectionWork);
            }
        }
        let rebuilt = self.selection_batch_replaced(
            &batch.selections,
            batch.owner_orders.clone(),
            batch.replacements.clone(),
        )?;
        if rebuilt != *batch
            || matches!(operation, ResolutionSelectionOperation::Discard)
                && !batch.token_departures.is_empty()
        {
            return Err(EffectError::InconsistentSelectionWork);
        }
        if batch.logical.is_empty()
            && !batch
                .replacements
                .as_ref()
                .is_some_and(|b| b.has_destruction_saves())
        {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let mut regenerated = self.apply_regenerations(batch.replacements.as_deref())?;
        if batch.logical.is_empty() {
            return self.emit_from(
                EventCause::Instruction {
                    entry: cursor.entry,
                    instruction: cursor.instruction,
                },
                &before,
                None,
                append,
                |_, _, _| Ok(regenerated),
            );
        }
        let (window, movements) = self.window.record_resolution_selection_moves(
            self.window.revision(),
            cursor.entry,
            batch
                .application
                .iter()
                .map(|row| {
                    operation.movement(
                        row,
                        batch.replacements.as_ref().map_or(
                            Ok(crate::program::PublicZoneDestination::Graveyard),
                            |work| work.destination(row.object),
                        )?,
                    )
                })
                .collect::<Result<Vec<_>, EffectError>>()?,
        )?;
        let mut movements: BTreeMap<_, _> = movements
            .into_iter()
            .map(|movement| (movement.before.id(), movement))
            .collect();
        let mut ordered = Vec::with_capacity(batch.logical.len());
        for row in &batch.logical {
            ordered.push((
                movements
                    .remove(&row.object)
                    .ok_or(EffectError::InconsistentSelectionWork)?,
                operation.reason(row.player)?,
            ));
        }
        if !movements.is_empty() {
            return Err(EffectError::InconsistentSelectionWork);
        }
        self.window = window;
        let newly_entered_battlefield: Vec<ObjectId> = ordered
            .iter()
            .filter(|(movement, _)| {
                movement.after.zone() == ObjectZone::Battlefield
                    && movement.before.zone() != ObjectZone::Battlefield
            })
            .map(|(movement, _)| movement.after.id())
            .collect();
        if !newly_entered_battlefield.is_empty() {
            self.characteristics
                .register_battlefield_entries(&newly_entered_battlefield)?;
        }
        cursor.results.last_moved_objects = ordered
            .iter()
            .flat_map(|(movement, _)| movement.arrivals())
            .collect();

        if exile_siege {
            cursor.impulse.exiled = ordered.first().and_then(|(movement, _)| {
                (movement.after.zone() == ObjectZone::Exile && movement.after.card_id().is_some())
                    .then_some(movement.after.id())
            });
        }
        if matches!(
            operation,
            ResolutionSelectionOperation::ExileAnnouncedTargets { .. }
        ) && matches!(
            self.payloads
                .get(&cursor.entry)
                .and_then(StackPayload::instructions)
                .and_then(|ops| ops.get(cursor.instruction + 1)),
            Some(Instruction::ZoneOp(spec))
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnExiledTargetCohort { .. }
                    )
                )
        ) {
            cursor.impulse.flickered = ordered
                .iter()
                .filter(|(movement, _)| movement.after.zone() == ObjectZone::Exile)
                .flat_map(|(movement, _)| movement.arrivals())
                .filter(|id| {
                    self.window
                        .cards()
                        .get(*id)
                        .is_some_and(|object| object.card_id().is_some())
                })
                .collect();
        }
        if let ResolutionSelectionOperation::ExileLinkedTargets { source, .. } = operation {
            for (movement, _) in &ordered {
                if movement.after.zone() == ObjectZone::Exile {
                    self.characteristics
                        .linked_exiles
                        .entry(*source)
                        .or_default()
                        .extend(movement.arrivals());
                }
            }
        }

        self.emit_from(
            EventCause::Instruction {
                entry: cursor.entry,
                instruction: cursor.instruction,
            },
            &before,
            None,
            append,
            |previous, current, controllers| {
                let moves = ordered
                    .iter()
                    .map(|(movement, reason)| {
                        zone_occurrence_at(previous, current, movement, *reason, controllers).map(
                            |value| {
                                occurrence_flow::madness_replaced(
                                    value,
                                    batch
                                        .replacements
                                        .as_ref()
                                        .is_some_and(|b| b.used_madness(movement.before.id())),
                                )
                            },
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                regenerated.extend(moves);
                Ok(regenerated)
            },
        )?;
        let committed_movements: Vec<_> = ordered.iter().map(|(m, _)| m.clone()).collect();
        self.apply_zone_replacement_extras_from_movements(
            batch.replacements.as_deref(),
            &committed_movements,
            EventCause::Instruction {
                entry: cursor.entry,
                instruction: cursor.instruction,
            },
            append,
        )?;

        Ok(())
    }
    fn selection_eligible(
        &self,
        operation: &ResolutionSelectionOperation,
        player: SeatId,
        object: &GameObject,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let mana_value = || {
            if matches!(operation, ResolutionSelectionOperation::RevealedHand { .. }) {
                self.copiable_program(object.id()).map(Program::mana_value)
            } else {
                self.permanent_mana_value(object.id())
            }
        };
        if operation.is_sacrifice()
            && (evaluated.sacrifice_prohibited(object.id())
                || self.triggered_ability_prohibits_zone_action(evaluated, object.id(), false))
        {
            return false;
        }
        match operation {
            ResolutionSelectionOperation::RevealedHand {
                minimum_mana_value,
                nonland_only,
                filter,
                ..
            } => {
                if object.zone() != ObjectZone::Hand(player) || object.card_id().is_none() {
                    false
                } else {
                    let mv = mana_value();
                    (!nonland_only
                        || evaluated
                            .get(object.id())
                            .is_some_and(|card| !card.has_type(CardType::Land)))
                        && filter.as_deref().is_none_or(|f| {
                            evaluated.get(object.id()).is_some_and(|card| {
                                f.matches_static_characteristics(card, &BTreeSet::new(), || {
                                    mv.clone()
                                })
                            })
                        })
                        && mv.is_some_and(|value| {
                            value >= RulesInteger::from_usize(usize::from(*minimum_mana_value))
                        })
                }
            }
            ResolutionSelectionOperation::ExileAnnouncedTargets { objects }
            | ResolutionSelectionOperation::ExileLinkedTargets { objects, .. } => {
                objects.contains(&object.id())
                    && object.zone() == ObjectZone::Battlefield
                    && evaluated
                        .get(object.id())
                        .is_some_and(|p| p.controller == Some(player))
            }
            ResolutionSelectionOperation::ReturnSingle { object: bound } => {
                object.id() == *bound
                    && object.zone() == ObjectZone::Battlefield
                    && evaluated
                        .get(*bound)
                        .is_some_and(|p| p.controller == Some(player))
            }
            ResolutionSelectionOperation::ExileSingle { object: bound, .. } => {
                object.id() == *bound
                    && object.zone() == ObjectZone::Battlefield
                    && evaluated
                        .get(*bound)
                        .is_some_and(|p| p.controller == Some(player))
            }
            ResolutionSelectionOperation::Populate => {
                object.zone() == ObjectZone::Battlefield
                    && object.is_token()
                    && evaluated
                        .get(object.id())
                        .is_some_and(|view| view.controller == Some(player) && view.is_creature())
            }
            ResolutionSelectionOperation::Bolster { eligible, .. }
            | ResolutionSelectionOperation::Amass { eligible, .. } => {
                eligible.contains(&object.id())
            }
            ResolutionSelectionOperation::Blight { .. } => {
                object.zone() == ObjectZone::Battlefield
                    && evaluated
                        .get(object.id())
                        .is_some_and(|card| card.controller == Some(player) && card.is_creature())
            }
            ResolutionSelectionOperation::CollectEvidence { .. } => {
                object.card_id().is_some() && object.zone() == ObjectZone::Graveyard(player)
            }
            ResolutionSelectionOperation::Sacrifice { primary, secondary } => {
                let empty_excluded = BTreeSet::new();
                object.zone() == ObjectZone::Battlefield
                    && evaluated.get(object.id()).is_some_and(|value| {
                        value.controller == Some(player)
                            && primary.matches_static_characteristics(
                                value,
                                &empty_excluded,
                                mana_value,
                            )
                            && secondary.as_ref().is_none_or(|f| {
                                f.matches_static_characteristics(value, &empty_excluded, || {
                                    mana_value()
                                })
                            })
                    })
            }
            ResolutionSelectionOperation::RandomSacrifice { object: chosen } => {
                object.id() == *chosen
                    && object.zone() == ObjectZone::Battlefield
                    && evaluated
                        .get(object.id())
                        .is_some_and(|sheet| sheet.controller == Some(player))
            }
            ResolutionSelectionOperation::Discard => {
                object.card_id().is_some() && object.zone() == ObjectZone::Hand(player)
            }
        }
    }
}

/// One owner of singleton elision and the next physical graveyard permutation.
pub(super) fn next_graveyard_group(
    groups: &[ResolutionGraveyardGroup],
    orders: &mut Vec<ResolutionAcceptedGraveyardOrder>,
) -> Result<Option<ResolutionGraveyardGroup>, EffectError> {
    if orders.len() > groups.len() {
        return Err(EffectError::InconsistentSelectionWork);
    }
    while let Some(group) = groups.get(orders.len()) {
        if group.entrants.len() > 1 {
            return Ok(Some(group.clone()));
        }
        orders.push(ResolutionAcceptedGraveyardOrder {
            owner: group.owner,
            top_to_bottom: group.entrants.clone(),
        });
    }
    Ok(None)
}
pub(super) fn validate_graveyard_order(
    group: &ResolutionGraveyardGroup,
    order: &[ObjectId],
) -> Result<(), EffectError> {
    let actual: BTreeSet<_> = order.iter().copied().collect();
    let expected: BTreeSet<_> = group.entrants.iter().copied().collect();
    if order.len() != group.entrants.len() || actual.len() != order.len() || actual != expected {
        return Err(EffectError::InvalidGraveyardPermutation);
    }
    Ok(())
}
