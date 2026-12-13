//! Effect-time choices retain the one resolution cursor and the actual quote.
use super::*;
use crate::{
    occurrence::{EventCause, RulesOccurrence},
    program::ResolvingPlayer,
};
mod chooser_replacement;
pub use chooser_replacement::ReplacementChooserFrame;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CounterPlacement {
    Ordinary,
    Renown,
    Evolve,
    Training,
    Mentor(ObjectId),
    Modular,
}
#[cfg(test)]
mod tests;

/// The selected outcome of one optional primitive, not trigger placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OptionalEffectChoice {
    Take,
    Decline,
    PermanentTypeOrder([CardType; 3]),
    PermanentType(CardType),
}

/// Resolution payment supplies only an allocation, never its payer or cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionPaymentReply {
    Pay(ManaPayment),
    Decline,
}

/// Explicit cost truth. A zero payment has a record even without a debit event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionPaymentOutcome {
    Paid(ManaPaymentRecord),
    Declined,
    /// CR 800.4f prevents the departed player from paying the quote.
    UnpaidDeparted,
}

/// Immutable executor-issued view of an optional primitive's actual domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalEffectFrame {
    rebound_or_buyback: bool,
    cast: Option<ExileCastOffer>,
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    chooser: SeatId,
    options: BTreeSet<OptionalEffectChoice>,
    token_offer: Option<super::token_offers::TemptingTokenOffer>,
}
impl OptionalEffectFrame {
    /// Optional event-replacement prompt (CR 614.1, e.g. `StaticReplacementAction::ReplaceWithBody`).
    pub(super) fn event_replacement(revision: u64, chooser: SeatId) -> Self {
        Self {
            rebound_or_buyback: false,
            cast: None,
            revision,
            entry: StackEntryId::entry_replacement_creator(),
            instruction: 0,
            chooser,
            options: BTreeSet::from([OptionalEffectChoice::Take, OptionalEffectChoice::Decline]),
            token_offer: None,
        }
    }

    /// The card owner is choosing between two replacements of the same spell exit.
    pub fn rebound_or_buyback(&self) -> bool {
        self.rebound_or_buyback
    }

    /// Spell offered by a resolving suspend trigger, including its legal target choices.
    pub fn suspended_cast(&self) -> Option<&SuspendedCastOffer> {
        self.cast
            .as_ref()
            .filter(|offer| offer.ability == ExileCastAbility::Suspend)
    }
    /// The spell and legal targets offered by a suspend or rebound trigger.
    pub fn exile_cast(&self) -> Option<&ExileCastOffer> {
        self.cast.as_ref()
    }
    /// Executor revision at which this domain was issued.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Actual resolving stack entry.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Absolute index of the optional wrapper in that entry's body.
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    /// Player derived by the owned instruction context.
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    /// Offered choices after checking the next primitive's current availability.
    pub fn options(&self) -> &BTreeSet<OptionalEffectChoice> {
        &self.options
    }
    /// Quantity offered to this opponent and the earlier public responses in order.
    pub fn token_offer(&self) -> Option<(&RulesInteger, &[(SeatId, bool)])> {
        self.token_offer
            .as_ref()
            .map(|offer| (&offer.amount, offer.replies.as_slice()))
    }
}

/// Immutable current-revision quote. The owned work retains its continuation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionPaymentFrame {
    variable: bool,
    restricted_colors: Option<[ManaType; 2]>,
    revision: u64,
    entry: StackEntryId,
    instruction: usize,
    payer: SeatId,
    cost: ManaCost,
}
impl ResolutionPaymentFrame {
    /// Latest executor revision, including accepted mana-ability prefixes.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Resolving offer entry, independently of its targeted spell or source card.
    pub fn entry(&self) -> StackEntryId {
        self.entry
    }
    /// Absolute index of the payment instruction in its owned body.
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    /// The payer is also the only player authorized to answer this quote.
    pub fn chooser(&self) -> SeatId {
        self.payer
    }
    /// Player derived from the resolving instruction's actual context.
    pub fn payer(&self) -> SeatId {
        self.payer
    }
    /// The payer can choose any affordable generic amount including zero.
    pub fn variable(&self) -> bool {
        self.variable
    }
    /// The permissible mana types for a single hybrid payment, when restricted.
    pub fn restricted_colors(&self) -> Option<[ManaType; 2]> {
        self.restricted_colors
    }
    /// Fixed requirements and total quantity retained by the owned payment work.
    pub fn cost(&self) -> &ManaCost {
        &self.cost
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OptionalEffectWork {
    pub(super) rebound_or_buyback: bool,
    pub(super) cast: Option<ExileCastOffer>,
    pub(super) cursor: ResolutionCursor,
    pub(super) chooser: SeatId,
    pub(super) options: BTreeSet<OptionalEffectChoice>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolutionPaymentWork {
    variable: bool,
    defines_x: bool,
    x_factor: RulesInteger,
    record_last_action: bool,
    restricted_colors: Option<[ManaType; 2]>,
    snow_required: RulesInteger,
    pub(super) cursor: ResolutionCursor,
    pub(super) payer: SeatId,
    cost: ManaCost,
    paid_destination: usize,
    declined_destination: usize,
}
impl ResolutionPaymentWork {
    fn frame(&self, revision: u64) -> ResolutionPaymentFrame {
        ResolutionPaymentFrame {
            variable: self.variable,
            restricted_colors: self.restricted_colors,
            revision,
            entry: self.cursor.entry,
            instruction: self.cursor.instruction,
            payer: self.payer,
            cost: self.cost.clone(),
        }
    }
}

/// Private parent ownership never travels in the public ManaColorChoice token.
// Ephemeral mana-parent continuation stored only while a single color choice is pending.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ManaParent {
    CombatPayment(Box<crate::combat::CombatCursor>),
    Casting(StackEntryId),
    Recovery(CastRecoveryFrame, Option<StackEntryId>),
    /// CR 602.2b / 601.2g: Mana ability activated inline during activated ability activation,
    /// before costs are paid and without transitioning priority to `ChecksRequired`.
    AbilityActivation,
    Priority,
    Payment(ResolutionPaymentWork),
    LibraryTop(Box<LibraryTopWork>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ManaColorWork {
    pub(super) frame: ManaColorChoice,
    pub(super) parent: ManaParent,
    pub(super) controller_damage: Option<RulesInteger>,
    pub(super) triggered: bool,
    pub(super) activation_controller: Option<SeatId>,
    pub(super) restriction: Option<crate::mana::ManaRestriction>,
    /// Whether a sacrificed-cost ability tapped a land; None uses its live source.
    pub(super) sacrificed_source: Option<SacrificedManaSource>,
}

/// Privileged borrowed continuation evidence; this cannot resume an instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionChoiceState<'a> {
    Optional {
        cursor: ResolutionState<'a>,
        chooser: SeatId,
        options: &'a BTreeSet<OptionalEffectChoice>,
    },
    Payment {
        cursor: ResolutionState<'a>,
        payer: SeatId,
        cost: &'a ManaCost,
        restricted_colors: Option<[ManaType; 2]>,
        paid_destination: usize,
        declined_destination: usize,
        suspended_for_mana_color: bool,
    },
}

/// Discriminant of the sole owned process; payload inspection stays borrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingWorkKind {
    PermanentEntry,
    CastRecovery,
    BattlefieldEntry,
    SearchEntry,
    /// A targeted return is waiting for replacement choices.
    ZoneMove,
    LandPlay,
    ActivationCost,
    LibraryTop,
    LookTop,
    /// One cursor owns frozen choices, owner orders and a resolving batch.
    ResolutionSelection,
    Resolution,
    OptionalEffect,
    ResolutionPayment,
    ManaColor,
    TokenEntry,
    Damage,
    Checks,
    Combat,
}

impl EffectWindow {
    /// Observe which mutually exclusive process actually owns pending work.
    pub fn pending_work_kind(&self) -> Option<PendingWorkKind> {
        self.pending_work.as_ref().map(|work| match work {
            PendingWork::PermanentEntry(_) => PendingWorkKind::PermanentEntry,
            PendingWork::CastRecovery(_) => PendingWorkKind::CastRecovery,
            PendingWork::BattlefieldEntry(work) => {
                if work.action == crate::program::ZoneActionKind::EffectEnterBattlefield {
                    PendingWorkKind::BattlefieldEntry
                } else {
                    PendingWorkKind::ZoneMove
                }
            }
            PendingWork::SearchEntry(_) => PendingWorkKind::SearchEntry,
            PendingWork::LandPlay(_) => PendingWorkKind::LandPlay,
            PendingWork::ManaSacrifice(_)
            | PendingWork::ActivationCost(_)
            | PendingWork::SelectedActivationCost(_)
            | PendingWork::GraveyardExile(_)
            | PendingWork::GraveyardShuffle(_) => PendingWorkKind::ActivationCost,
            PendingWork::LibraryTop(_) => PendingWorkKind::LibraryTop,
            PendingWork::LookTop(_) => PendingWorkKind::LookTop,
            PendingWork::ResolutionSelection(_) => PendingWorkKind::ResolutionSelection,
            PendingWork::Resolution(_)
            | PendingWork::AsEntersBody(_)
            | PendingWork::ResolutionExit(_) => PendingWorkKind::Resolution,
            PendingWork::OptionalEffect(_) => PendingWorkKind::OptionalEffect,
            PendingWork::ResolutionPayment(_) => PendingWorkKind::ResolutionPayment,
            PendingWork::ManaColor(_) => PendingWorkKind::ManaColor,
            PendingWork::TokenEntry(_) => PendingWorkKind::TokenEntry,
            PendingWork::Damage(_) => PendingWorkKind::Damage,
            PendingWork::Checks(_) => PendingWorkKind::Checks,
            PendingWork::Combat(_) => PendingWorkKind::Combat,
        })
    }
    /// Current actual effect-time choice, derived at the latest executor revision.
    /// A color child exposes its own decision until its mana ability completes.
    pub fn pending_resolution_decision(&self) -> Option<EffectDecision> {
        if let Some(frame) = self.pending_turn_replacement_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_life_replacement_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_token_replacement_decision() {
            return Some(frame);
        }
        if let Some(frame) = self.pending_entering_attacker_decision() {
            return Some(frame);
        }
        match self.pending_work.as_ref() {
            Some(PendingWork::Combat(cursor))
                if cursor.attack_payment.is_some()
                    || matches!(cursor.frame, CombatDecision::Attackers(_)) =>
            {
                match &cursor.frame {
                    CombatDecision::Attackers(frame) => Some(EffectDecision::Combat(
                        CombatDecision::Attackers(frame.at_revision(self.revision)),
                    )),
                    _ => None,
                }
            }
            Some(PendingWork::Combat(cursor)) if cursor.block_payment.is_some() => {
                match &cursor.frame {
                    CombatDecision::Blockers(frame) => Some(EffectDecision::Combat(
                        CombatDecision::Blockers(frame.at_revision(self.revision)),
                    )),
                    _ => None,
                }
            }
            Some(PendingWork::ManaSacrifice(work)) => work
                .batch
                .as_ref()
                .and_then(|batch| batch.frame(self.revision))
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::GraveyardExile(work)) => work
                .batch
                .frame(self.revision)
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::GraveyardShuffle(work)) => self.graveyard_shuffle_frame(work),
            Some(PendingWork::ActivationCost(work)) => work
                .batch
                .frame(self.revision)
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::SelectedActivationCost(work)) => {
                self.selected_activation_cost_frame(work).ok().flatten()
            }
            Some(PendingWork::CastRecovery(frame)) => {
                let mut frame = frame.as_ref().clone();
                frame.revision = self.revision;
                Some(EffectDecision::CastRecovery(frame))
            }
            Some(PendingWork::LibraryTop(_)) => self.library_top_frame(),
            Some(PendingWork::LookTop(_)) => self.look_top_frame(),
            Some(PendingWork::ResolutionSelection(_)) => self.selection_frame(),
            Some(PendingWork::OptionalEffect(work)) => {
                if let Some(frame) = self.replacement_chooser_frame(work) {
                    return Some(EffectDecision::ReplacementChooser(frame));
                }
                Some(EffectDecision::OptionalEffect(OptionalEffectFrame {
                    rebound_or_buyback: work.rebound_or_buyback,
                    cast: work.cast.clone(),
                    revision: self.revision,
                    entry: work.cursor.entry,
                    instruction: work.cursor.instruction,
                    chooser: work.chooser,
                    options: work.options.clone(),
                    token_offer: work.cursor.tempting_token_offer.clone(),
                }))
            }
            Some(PendingWork::AsEntersBody(work)) => {
                work.pending_prompt.clone().map(|mut frame| {
                    frame.revision = self.revision;
                    EffectDecision::PromptChoice(frame)
                })
            }
            Some(PendingWork::ResolutionExit(work)) => work
                .batch
                .frame(self.revision)
                .map(EffectDecision::ZoneReplacement),
            Some(PendingWork::ResolutionPayment(work)) => {
                Some(EffectDecision::ResolutionPayment(work.frame(self.revision)))
            }
            None
            | Some(
                PendingWork::Resolution(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::PermanentEntry(_)
                | PendingWork::BattlefieldEntry(_)
                | PendingWork::SearchEntry(_)
                | PendingWork::LandPlay(_)
                | PendingWork::Checks(_)
                | PendingWork::Combat(_)
                | PendingWork::ManaColor(_),
            ) => None,
            Some(PendingWork::Damage(work)) => work.pending_optional_redirect.as_ref().map(|p| {
                EffectDecision::OptionalEffect(OptionalEffectFrame::event_replacement(
                    self.revision,
                    p.chooser,
                ))
            }),
        }
    }

    /// Inspect the complete sole choice owner, including a suspended color parent.
    pub fn resolution_choice_state(&self) -> Option<ResolutionChoiceState<'_>> {
        let (work, suspended_for_mana_color) = match self.pending_work.as_ref() {
            Some(PendingWork::OptionalEffect(work)) => {
                return Some(ResolutionChoiceState::Optional {
                    cursor: (&work.cursor).into(),
                    chooser: work.chooser,
                    options: &work.options,
                });
            }
            Some(PendingWork::ResolutionPayment(work)) => (work.as_ref(), false),
            Some(PendingWork::ManaColor(work)) => match &work.parent {
                ManaParent::Payment(parent) => (parent, true),
                ManaParent::Priority
                | ManaParent::AbilityActivation
                | ManaParent::CombatPayment(_)
                | ManaParent::Casting(_)
                | ManaParent::Recovery(_, _)
                | ManaParent::LibraryTop(_) => return None,
            },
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
                | PendingWork::ResolutionSelection(_)
                | PendingWork::TokenEntry(_)
                | PendingWork::Checks(_)
                | PendingWork::Combat(_)
                | PendingWork::Damage(_)
                | PendingWork::AsEntersBody(_)
                | PendingWork::ResolutionExit(_)
                | PendingWork::Resolution(_),
            ) => return None,
        };
        Some(ResolutionChoiceState::Payment {
            cursor: (&work.cursor).into(),
            payer: work.payer,
            cost: &work.cost,
            restricted_colors: work.restricted_colors,
            paid_destination: work.paid_destination,
            declined_destination: work.declined_destination,
            suspended_for_mana_color,
        })
    }

    pub(super) fn highest_entrant_controller(&self) -> Result<Option<SeatId>, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let trigger = self
            .execution_bindings(entry.id())
            .and_then(|binding| binding.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let [cause] = trigger.causes.members() else {
            return Err(EffectError::InconsistentProgram);
        };
        let (crate::occurrence::TriggerRelated::ZoneChange { after, .. }
        | crate::occurrence::TriggerRelated::TokenCreated { after, .. }) = &cause.related
        else {
            return Err(EffectError::InconsistentProgram);
        };
        let entrant = after.object.id();
        let view = self.evaluated_characteristics()?;
        let (power, controller) = if let Some(object) = view.get(entrant) {
            (
                object.power_toughness.as_ref().map(|pt| &pt.derived.power),
                object.controller,
            )
        } else if let Some(last) = self.departed_damage_sources.get(&entrant) {
            (last.power.as_ref(), last.object.controller())
        } else {
            return Ok(None);
        };
        let Some(power) = power else {
            return Ok(None);
        };
        let highest = view
            .objects
            .values()
            .filter(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.is_creature()
                    && other.object != entrant
            })
            .all(|other| {
                other
                    .power_toughness
                    .as_ref()
                    .is_some_and(|pt| pt.derived.power < *power)
            });
        Ok(controller.filter(|seat| highest && self.window.participants().contains(seat)))
    }

    pub(super) fn combat_damage_source_controller(&self) -> Result<Option<SeatId>, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let members = self
            .execution_bindings(entry.id())
            .and_then(|binding| binding.trigger.as_ref())
            .ok_or(EffectError::InvalidResolvingPlayer)?
            .causes
            .members();
        let [member] = members else {
            return Err(EffectError::InvalidResolvingPlayer);
        };
        let crate::occurrence::TriggerRelated::SubtypeCombatDamage { creature, .. } =
            member.related
        else {
            return Err(EffectError::InvalidResolvingPlayer);
        };
        let controller = self
            .current_characteristics(creature)?
            .and_then(|view| view.controller)
            .or_else(|| {
                self.departed_damage_sources
                    .get(&creature)
                    .and_then(|source| source.object.controller())
            });
        Ok(controller.filter(|seat| self.window.participants().contains(seat)))
    }

    pub(super) fn captured_related_player(&self) -> Result<SeatId, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        let binding = self
            .execution_bindings(entry.id())
            .and_then(|bindings| bindings.trigger.as_ref())
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        if !matches!(entry.kind(), StackKind::TriggeredAbility { source } if source == &binding.source.object)
        {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        let (first, rest) = binding
            .causes
            .members()
            .split_first()
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        let player = first
            .related_player
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        // Setup gives every admitted seat one life total. An invented seat cannot
        // become a legitimate former participant when checking a later payment.
        if self.life_total(player).is_none()
            || rest
                .iter()
                .any(|cause| cause.related_player != Some(player))
            || matches!(binding.causes.key(), crate::occurrence::TriggerCauseKey::Player(seat) if seat != player)
        {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        Ok(player)
    }

    fn triggering_attacker_controller(&self) -> Result<SeatId, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let binding = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let [member] = binding.causes.members() else {
            return Err(EffectError::InconsistentProgram);
        };
        let crate::occurrence::TriggerRelated::Combatant(attacker) = member.related else {
            return Err(EffectError::InconsistentProgram);
        };
        self.current_characteristics(attacker)?
            .filter(|p| p.zone == ObjectZone::Battlefield)
            .and_then(|p| p.controller)
            .or_else(|| {
                self.departed_damage_sources
                    .get(&attacker)
                    .and_then(|last| last.object.controller())
            })
            .ok_or(EffectError::InvalidResolvingPlayer)
    }

    pub(super) fn resolving_player(&self, role: ResolvingPlayer) -> Result<SeatId, EffectError> {
        self.resolving_player_at(role, None)
    }

    pub(super) fn resolving_player_at(
        &self,
        role: ResolvingPlayer,
        selection_cursor: Option<&ResolutionCursor>,
    ) -> Result<SeatId, EffectError> {
        let player = self.resolving_player_identity_at(role, selection_cursor)?;
        if !self.window.participants().contains(&player) {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        Ok(player)
    }

    /// Resolve the original subject independently of whether they can act now.
    pub(super) fn resolving_player_identity_at(
        &self,
        role: ResolvingPlayer,
        selection_cursor: Option<&ResolutionCursor>,
    ) -> Result<SeatId, EffectError> {
        if role == ResolvingPlayer::LoopPlayer
            && let Some(seat) = selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.results.loop_player)
        {
            return Ok(seat);
        }
        let index = selection_cursor
            .map(|cursor| cursor.instruction)
            .or_else(|| self.instruction_index());
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::InvalidResolvingPlayer)?;
        let player = match role {
            ResolvingPlayer::Controller => entry.controller(),
            ResolvingPlayer::DestructionTargetController => selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.results.destruction_target_controller)
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::ExiledTargetController => {
                selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .and_then(|cursor| cursor.exiled_target.as_ref())
                    .ok_or(EffectError::InvalidResolvingPlayer)?
                    .controller
            }
            ResolvingPlayer::TargetPlayer => {
                let bound = self.instruction_target_at(entry, index)?;
                let TargetRef::Player(player) = bound.choice().target else {
                    return Err(EffectError::InvalidResolvingPlayer);
                };
                player
            }
            ResolvingPlayer::UniqueRelatedPlayer => self.captured_related_player()?,
            ResolvingPlayer::TriggeringAttackerController => {
                self.triggering_attacker_controller()?
            }
            ResolvingPlayer::HighestEntrantController => self
                .highest_entrant_controller()?
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::CombatDamageSourceController => self
                .combat_damage_source_controller()?
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::TargetSpellController => {
                let bound = self.instruction_target_at(entry, index)?;
                let TargetRef::Stack(target) = bound.choice().target else {
                    return Err(EffectError::InvalidResolvingPlayer);
                };
                self.window
                    .entries()
                    .iter()
                    .find(|candidate| candidate.id() == target)
                    .map(crate::stack_window::StackEntry::controller)
                    .or_else(|| {
                        selection_cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|cursor| cursor.results.countered_spell_controller)
                            .filter(|(id, _)| *id == target)
                            .map(|(_, controller)| controller)
                    })
                    .ok_or(EffectError::InvalidResolvingPlayer)?
            }
            ResolvingPlayer::TargetController => {
                let bound = self.instruction_target_at(entry, index)?;
                match bound.choice().target {
                    TargetRef::Player(player) => player,
                    TargetRef::Object(id) => {
                        self.evaluated_characteristics()?
                            .get(id)
                            .and_then(|view| view.controller)
                            .or_else(|| {
                                selection_cursor
                                    .or_else(|| self.resolution_cursor())
                                    .and_then(|cursor| {
                                        cursor
                                            .results
                                            .destruction_target_controller
                                            .or_else(|| {
                                                cursor.exiled_target.as_ref().map(|t| t.controller)
                                            })
                                            .or_else(|| {
                                                cursor.results.target_lki.get(&id).and_then(|lki| {
                                                    lki.controller.or(Some(lki.owner))
                                                })
                                            })
                                    })
                            })
                            .or_else(|| self.window.cards().get(id).map(GameObject::owner))
                            .ok_or(EffectError::InvalidResolvingPlayer)?
                    }
                    TargetRef::Stack(target) => self
                        .window
                        .entries()
                        .iter()
                        .find(|candidate| candidate.id() == target)
                        .map(crate::stack_window::StackEntry::controller)
                        .or_else(|| {
                            selection_cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|cursor| cursor.results.countered_spell_controller)
                                .filter(|(id, _)| *id == target)
                                .map(|(_, controller)| controller)
                        })
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                }
            }
            ResolvingPlayer::TargetOwner => {
                let bound = self.instruction_target_at(entry, index)?;
                match bound.choice().target {
                    TargetRef::Object(id) => self
                        .window
                        .cards()
                        .get(id)
                        .map(GameObject::owner)
                        .or_else(|| {
                            selection_cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|cursor| cursor.results.target_lki.get(&id))
                                .map(|lki| lki.owner)
                        })
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    TargetRef::Stack(target) => self
                        .window
                        .entries()
                        .iter()
                        .find(|candidate| candidate.id() == target)
                        .map(crate::stack_window::StackEntry::controller)
                        .or_else(|| {
                            selection_cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|cursor| cursor.results.countered_spell_controller)
                                .filter(|(id, _)| *id == target)
                                .map(|(_, controller)| controller)
                        })
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    TargetRef::Player(player) => player,
                }
            }
            ResolvingPlayer::ActivePlayer => self.window.active_player(),
            ResolvingPlayer::ChallengeDeck => self
                .characteristics
                .challenge_deck_seat
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::PersonOutsideTheGame => self
                .characteristics
                .tabletop_external_chooser_seat
                .unwrap_or_else(|| entry.controller()),
            ResolvingPlayer::GiftRecipient => entry
                .cast_summary()
                .gift_recipient
                .or_else(|| {
                    let src = match entry.kind() {
                        StackKind::CardSpell(id) => Some(*id),
                        StackKind::TriggeredAbility { source }
                        | StackKind::ActivatedAbility { source } => Some(source.id()),
                        StackKind::SpellCopy { .. } => self.window.spell_object(entry),
                        _ => None,
                    }?;
                    self.characteristics
                        .cast_summaries
                        .get(&src)
                        .and_then(|s| s.gift_recipient)
                })
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::EnchantedPlayer | ResolvingPlayer::AttachedHostController => {
                let src = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source, .. } => source.id(),
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                };
                match self.attachment_host_for_ability(src) {
                    Some(TargetRef::Player(seat)) => seat,
                    Some(TargetRef::Object(host)) => self
                        .evaluated_characteristics()?
                        .get(host)
                        .and_then(|view| view.controller)
                        .or_else(|| self.window.cards().get(host).map(GameObject::owner))
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    _ => {
                        // Fall back to captured trigger attachment LKI when source left battlefield.
                        let lki_host = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.source.attached_to);
                        match lki_host {
                            Some(TargetRef::Player(seat)) => seat,
                            Some(TargetRef::Object(host)) => self
                                .evaluated_characteristics()?
                                .get(host)
                                .and_then(|view| view.controller)
                                .or_else(|| self.window.cards().get(host).map(GameObject::owner))
                                .ok_or(EffectError::InvalidResolvingPlayer)?,
                            _ => return Err(EffectError::InvalidResolvingPlayer),
                        }
                    }
                }
            }
            ResolvingPlayer::TriggerSubjectController => {
                let binding = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let member = binding
                    .causes
                    .members()
                    .first()
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let from_related = match &member.related {
                    crate::occurrence::TriggerRelated::ZoneChange { before, after } => {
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
                    crate::occurrence::TriggerRelated::StatusChange(sc) => {
                        sc.after.controller().or_else(|| sc.before.controller())
                    }
                    crate::occurrence::TriggerRelated::TokenCreated { creator, after } => {
                        after.object.controller().or(Some(*creator))
                    }
                    crate::occurrence::TriggerRelated::Discard { player, .. } => Some(*player),
                    crate::occurrence::TriggerRelated::SpellCast(cast) => Some(cast.controller()),
                    crate::occurrence::TriggerRelated::CardDrawn { player, .. }
                    | crate::occurrence::TriggerRelated::PlayerLost(player) => Some(*player),
                    _ => None,
                };
                if let Some(seat) = from_related {
                    seat
                } else if let Some(subject_id) = member.subject_object_id() {
                    self.evaluated_characteristics()?
                        .get(subject_id)
                        .and_then(|view| view.controller)
                        .or_else(|| self.window.cards().get(subject_id).map(GameObject::owner))
                        .or(member.related_player)
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                } else {
                    member
                        .related_player
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                }
            }
            ResolvingPlayer::TriggerSubjectOwner => {
                let binding = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let member = binding
                    .causes
                    .members()
                    .first()
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                let from_related = match &member.related {
                    crate::occurrence::TriggerRelated::ZoneChange { before, .. } => {
                        Some(before.object.owner())
                    }
                    crate::occurrence::TriggerRelated::StatusChange(sc) => Some(sc.after.owner()),
                    crate::occurrence::TriggerRelated::TokenCreated { after, .. } => {
                        Some(after.object.owner())
                    }
                    crate::occurrence::TriggerRelated::Discard { before, .. } => {
                        Some(before.object.owner())
                    }
                    crate::occurrence::TriggerRelated::SpellCast(cast) => {
                        Some(cast.spell().object.owner())
                    }
                    _ => None,
                };
                if let Some(seat) = from_related {
                    seat
                } else if let Some(subject_id) = member.subject_object_id() {
                    self.window
                        .cards()
                        .get(subject_id)
                        .map(GameObject::owner)
                        .or(member.related_player)
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                } else {
                    member
                        .related_player
                        .ok_or(EffectError::InvalidResolvingPlayer)?
                }
            }
            ResolvingPlayer::SourceChosenPlayer => {
                let src = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source, .. } => source.id(),
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                };
                self.characteristics
                    .entry_player_choices
                    .get(&src)
                    .copied()
                    .or_else(|| match self.entry_choices.get(&src) {
                        Some(crate::land::EntryChoice::Opponent(seat)) => Some(*seat),
                        _ => None,
                    })
                    .ok_or(EffectError::InvalidResolvingPlayer)?
            }
            ResolvingPlayer::DefendingPlayer => {
                let src_opt = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source, .. } => Some(source.id()),
                    _ => None,
                };
                if let Some(combat) = self.combat.as_ref()
                    && let Some(defender) = src_opt
                        .and_then(|src| combat.attacker(src).map(|a| a.defender()))
                        .or_else(|| combat.attackers().next().map(|a| a.defender()))
                {
                    defender
                } else {
                    self.resolving_player_identity_at(
                        ResolvingPlayer::UniqueRelatedPlayer,
                        selection_cursor,
                    )?
                }
            }
            ResolvingPlayer::ChosenPlayer => selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.chosen_opponent)
                .or_else(|| {
                    let src = match entry.kind() {
                        StackKind::ActivatedAbility { source, .. }
                        | StackKind::TriggeredAbility { source, .. } => source.id(),
                        _ => return None,
                    };
                    self.characteristics.entry_player_choices.get(&src).copied()
                })
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::LoopPlayer => selection_cursor
                .or_else(|| self.resolution_cursor())
                .and_then(|cursor| cursor.results.loop_player)
                .ok_or(EffectError::InvalidResolvingPlayer)?,
            ResolvingPlayer::RandomOpponent => {
                let opponents = self
                    .combat_rules
                    .opponents(self.window.participants(), entry.controller())?;
                if opponents.is_empty() {
                    return Err(EffectError::InvalidResolvingPlayer);
                }
                let pick = if opponents.len() == 1 {
                    0
                } else {
                    let mut h = self.revision
                        ^ u64::from(entry.controller().0).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ u64::try_from(self.window.entries().len())
                            .unwrap_or(0)
                            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
                        ^ u64::try_from(index.unwrap_or(0))
                            .unwrap_or(0)
                            .wrapping_mul(0x94D0_49BB_1331_11EB);
                    h ^= h >> 30;
                    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    h ^= h >> 27;
                    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
                    h ^= h >> 31;
                    let denom = u64::try_from(opponents.len()).unwrap_or(1);
                    usize::try_from(h % denom).unwrap_or(0)
                };
                opponents[pick]
            }
            ResolvingPlayer::SourceOwner => match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    source.owner()
                }
                StackKind::CardSpell(id) => self
                    .window
                    .cards()
                    .get(*id)
                    .map(GameObject::owner)
                    .unwrap_or_else(|| entry.controller()),
                _ => self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .map(|t| t.source.object.owner())
                    .unwrap_or_else(|| entry.controller()),
            },
            ResolvingPlayer::SourceController => match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    self.evaluated_characteristics()?
                        .get(source.id())
                        .and_then(|v| v.controller)
                        .unwrap_or_else(|| entry.controller())
                }
                _ => entry.controller(),
            },
            ResolvingPlayer::BoundObjectOwner(binding) => {
                let env = selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .map(|cursor| &cursor.env)
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                match env.get(binding) {
                    Some(crate::toolbox::ExecValue::Objects(ids)) => ids
                        .first()
                        .and_then(|id| self.window.cards().get(*id).map(GameObject::owner))
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    Some(crate::toolbox::ExecValue::ObjectSnapshots(snaps)) => snaps
                        .first()
                        .map(|s| s.owner)
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                }
            }
            ResolvingPlayer::BoundObjectController(binding) => {
                let env = selection_cursor
                    .or_else(|| self.resolution_cursor())
                    .map(|cursor| &cursor.env)
                    .ok_or(EffectError::InvalidResolvingPlayer)?;
                match env.get(binding) {
                    Some(crate::toolbox::ExecValue::Objects(ids)) => {
                        let id = *ids.first().ok_or(EffectError::InvalidResolvingPlayer)?;
                        let eval = self.evaluated_characteristics()?;
                        eval.get(id)
                            .and_then(|c| c.controller)
                            .or_else(|| self.window.cards().get(id).map(GameObject::owner))
                            .ok_or(EffectError::InvalidResolvingPlayer)?
                    }
                    Some(crate::toolbox::ExecValue::ObjectSnapshots(snaps)) => snaps
                        .first()
                        .map(|s| s.controller)
                        .ok_or(EffectError::InvalidResolvingPlayer)?,
                    _ => return Err(EffectError::InvalidResolvingPlayer),
                }
            }
        };
        if !self.window.original_participants().contains(&player) {
            return Err(EffectError::InvalidResolvingPlayer);
        }
        Ok(player)
    }

    fn optional_instruction(&self, cursor: &ResolutionCursor) -> Result<&Instruction, EffectError> {
        self.payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|body| body.get(cursor.instruction))
            .ok_or(EffectError::InconsistentProgram)
    }

    fn optional_following_instruction(
        &self,
        cursor: &ResolutionCursor,
    ) -> Result<&Instruction, EffectError> {
        let body = self
            .payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .ok_or(EffectError::InconsistentProgram)?;
        let start = cursor
            .instruction
            .checked_add(1)
            .ok_or(EffectError::InconsistentProgram)?;
        let count = match body.get(cursor.instruction) {
            Some(Instruction::OptionalSequence { instructions, .. }) => *instructions,
            _ => 1,
        };
        let end = start
            .checked_add(count)
            .ok_or(EffectError::InconsistentProgram)?;
        let window = body
            .get(start..end)
            .ok_or(EffectError::InconsistentProgram)?;
        // Skip leading setup BindEnv instructions (e.g. ok = false before Cost::Or / Forage)
        // so availability checks inspect the actual optional action.
        window
            .iter()
            .find(|op| !matches!(op, Instruction::BindEnv { .. }))
            .or_else(|| window.first())
            .ok_or(EffectError::InconsistentProgram)
    }

    fn skip_unpayable_optional_after_departure(&mut self) -> Result<(), EffectError> {
        let Some(PendingWork::OptionalEffect(work)) = &self.pending_work else {
            return Ok(());
        };
        if self.window.participants().contains(&work.chooser) {
            return Ok(());
        }
        let count = match self.optional_instruction(&work.cursor)? {
            Instruction::OptionalSequence { instructions, .. } => *instructions,
            _ => return Err(EffectError::WrongPhase),
        };
        if work.options.contains(&OptionalEffectChoice::Take) {
            let controller = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .controller();
            let next_instr = self.optional_following_instruction(&work.cursor)?;
            let is_payment = matches!(
                next_instr,
                Instruction::AdjustLife(spec) if matches!(spec.op, crate::toolbox::LifeOp::Pay(_))
            ) || matches!(
                next_instr,
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::PlayerMutation::Counter { pay: true, .. }
                    )
            );
            let unpaid_cost = is_payment && !self.window.participants().contains(&controller);
            if !unpaid_cost {
                return Ok(());
            }
        }
        let Some(PendingWork::OptionalEffect(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        work.cursor.results.last_action_succeeded = false;
        work.cursor.results.last_action_count = Some(0.into());
        let destination = work
            .cursor
            .instruction
            .checked_add(1)
            .and_then(|next| next.checked_add(count))
            .ok_or(EffectError::InconsistentProgram)?;
        self.pending_work = Some(PendingWork::Resolution(work.cursor));
        self.set_instruction(destination)?;
        Ok(())
    }

    fn start_resolution_payment(
        &mut self,
        work: ResolutionPaymentWork,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if self.window.participants().contains(&work.payer) {
            self.pending_work = Some(PendingWork::ResolutionPayment(Box::new(work)));
            Ok(())
        } else {
            self.finish_resolution_payment(work, ResolutionPaymentOutcome::UnpaidDeparted, append)
        }
    }

    pub(super) fn awaiting_departed_payer(&self) -> bool {
        matches!(&self.pending_work, Some(PendingWork::ResolutionPayment(work))
            if !self.window.participants().contains(&work.payer))
    }

    pub(super) fn settle_departed_payer(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        if !self.awaiting_departed_payer() {
            return Ok(false);
        }
        let Some(PendingWork::ResolutionPayment(work)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionPaymentFrame);
        };
        self.finish_resolution_payment(*work, ResolutionPaymentOutcome::UnpaidDeparted, append)?;
        Ok(true)
    }

    /// Keep the original cursor and accepted prefix while rebinding a pending choice.
    pub(super) fn refresh_resolution_choices_after_departure(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if let Some(PendingWork::OptionalEffect(work)) = &self.pending_work {
            if self.window.resolving().map(|entry| entry.id()) != Some(work.cursor.entry) {
                self.pending_work = None;
                return Ok(());
            }
            let general = matches!(
                self.optional_instruction(&work.cursor)?,
                Instruction::OptionalSequence { .. }
            );
            if !general && self.window.participants().contains(&work.chooser) {
                return Ok(());
            }
            if !general {
                return Err(EffectError::WrongPhase);
            }
            let is_sequence = matches!(
                self.optional_instruction(&work.cursor)?,
                Instruction::OptionalSequence { instructions, .. } if *instructions > 1
            );
            let available = self.optional_effect_available(
                self.optional_following_instruction(&work.cursor)?,
                is_sequence,
            )?;
            let Some(PendingWork::OptionalEffect(work)) = &mut self.pending_work else {
                return Err(EffectError::WrongOptionalEffectFrame);
            };
            work.options = [OptionalEffectChoice::Decline].into();
            if available {
                work.options.insert(OptionalEffectChoice::Take);
            }
            self.skip_unpayable_optional_after_departure()?;
            return Ok(());
        }
        if let Some(PendingWork::ManaColor(work)) = &mut self.pending_work {
            work.frame.revision = self.revision;
            let chooser_alive = self.window.participants().contains(&work.frame.chooser);
            if let ManaParent::Payment(parent) = &work.parent {
                let payment_survives =
                    self.window.resolving().map(|entry| entry.id()) == Some(parent.cursor.entry);
                if !chooser_alive {
                    self.pending_work = payment_survives
                        .then(|| PendingWork::ResolutionPayment(Box::new(parent.clone())));
                } else if !payment_survives {
                    work.parent = ManaParent::Priority;
                }
            } else if !chooser_alive && matches!(work.parent, ManaParent::Priority) {
                self.pending_work = None;
            } else if !chooser_alive {
                return Err(EffectError::WrongPhase);
            }
        }
        if matches!(&self.pending_work, Some(PendingWork::ResolutionPayment(work))
            if self.window.resolving().map(|entry| entry.id()) != Some(work.cursor.entry))
        {
            self.pending_work = None;
        }
        self.settle_departed_payer(append)?;
        Ok(())
    }

    fn optional_query_has_required_count(
        &self,
        controller: SeatId,
        entry: &crate::stack_window::StackEntry,
        query: &crate::toolbox::ObjectQuery,
    ) -> Result<bool, EffectError> {
        match query {
            crate::toolbox::ObjectQuery::Take { source, count } => {
                let requested = self.resolve_value_expr(controller, count)?;
                if !requested.is_positive() {
                    return Ok(true);
                }
                let candidates = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    source,
                    self.resolution_cursor(),
                )?;
                Ok(RulesInteger::from_usize(candidates.len()) >= requested)
            }
            crate::toolbox::ObjectQuery::Union(parts) => {
                for part in parts {
                    if !self.optional_query_has_required_count(controller, entry, part)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(true),
        }
    }

    /// Availability is distinct from the driver's targeted-operation dispatch.
    fn optional_effect_available(
        &self,
        instruction: &Instruction,
        is_sequence: bool,
    ) -> Result<bool, EffectError> {
        let allowed_sequence_head = matches!(
            instruction,
            Instruction::PromptChoice(spec) if spec.as_mana_payment().is_some()
        ) || (is_sequence
            && matches!(
                instruction,
                Instruction::BranchCondition { .. } | Instruction::Jump { .. }
            ));
        if !instruction.is_optional_primitive() && !allowed_sequence_head {
            return Err(EffectError::InconsistentProgram);
        }
        match instruction {
            Instruction::AdjustLife(spec) => {
                if let crate::toolbox::LifeOp::Pay(amount) = &spec.op {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let evaluated = self.evaluated_characteristics()?;
                    let cost = self.resolve_value_expr(controller, amount)?.max(0.into());
                    if !cost.is_positive() {
                        return Ok(true);
                    }
                    if evaluated.life_and_creature_costs_prohibited() {
                        return Ok(false);
                    }
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        &spec.players,
                        self.resolution_cursor(),
                    )?;
                    Ok(!seats.is_empty()
                        && seats
                            .iter()
                            .all(|s| self.can_pay_life_at(&evaluated, *s, &cost)))
                } else if spec.players.uses_target() {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        &spec.players,
                        self.resolution_cursor(),
                    )?;
                    Ok(seats.iter().any(|s| self.window.participants().contains(s)))
                } else if matches!(
                    spec.players,
                    crate::toolbox::PlayerSelector::Resolving(
                        crate::program::ResolvingPlayer::UniqueRelatedPlayer
                    ) | crate::toolbox::PlayerSelector::Group(
                        crate::program::AffectedPlayers::One(
                            crate::program::ResolvingPlayer::UniqueRelatedPlayer
                        )
                    )
                ) {
                    Ok(self
                        .window
                        .participants()
                        .contains(&self.captured_related_player()?))
                } else {
                    Ok(true)
                }
            }
            Instruction::MutatePlayer(spec) => match &spec.op {
                crate::toolbox::PlayerMutation::Counter {
                    kind,
                    amount,
                    pay: true,
                } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let cost = self.resolve_value_expr(controller, amount)?.max(0.into());
                    if !cost.is_positive() {
                        return Ok(true);
                    }
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        &spec.players,
                        self.resolution_cursor(),
                    )?;
                    Ok(!seats.is_empty()
                        && seats
                            .iter()
                            .all(|s| self.player_counters_of_kind(*s, *kind) >= cost))
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::CollectEvidence { minimum },
                ) => {
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let player = spec
                        .resolving_player()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let actor = self.resolving_player_identity_at(player, None)?;
                    let needed = self.resolve_value_expr(controller, minimum)?.max(0.into());
                    let total_mv = self
                        .window
                        .cards()
                        .iter()
                        .filter(|c| {
                            c.zone() == ObjectZone::Graveyard(actor) && c.card_id().is_some()
                        })
                        .fold(RulesInteger::from(0), |acc, c| {
                            acc.plus(
                                &self
                                    .permanent_mana_value(c.id())
                                    .unwrap_or_else(|| 0.into()),
                            )
                        });
                    Ok(total_mv >= needed)
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::Blight { .. },
                ) => {
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let players = match &spec.players {
                        crate::toolbox::PlayerSelector::Resolving(p) => {
                            crate::program::AffectedPlayers::One(*p)
                        }
                        crate::toolbox::PlayerSelector::Group(group) => *group,
                        crate::toolbox::PlayerSelector::Bound(slot) => {
                            crate::program::AffectedPlayers::BoundSlot(*slot)
                        }
                        _ => return Err(EffectError::InconsistentProgram),
                    };
                    let actors =
                        self.selection_players(players, controller, self.resolution_cursor())?;
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(actors.into_iter().any(|actor| {
                        evaluated.objects.values().any(|v| {
                            v.zone == ObjectZone::Battlefield
                                && v.controller == Some(actor)
                                && v.is_creature()
                                && self.window.cards().phased_out_under(v.object).is_none()
                        })
                    }))
                }
                crate::toolbox::PlayerMutation::LibraryTop(
                    crate::toolbox::LibraryTopAction::Mill(amount),
                ) => {
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let requested = self.resolve_value_expr(controller, amount)?;
                    let player = spec
                        .resolving_player()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let player = self.resolving_player_identity_at(player, None)?;
                    Ok(self.window.participants().contains(&player)
                        && (!requested.is_positive()
                            || !self.window.cards().library(player).is_empty()))
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::Populate,
                )
                | crate::toolbox::PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
                | crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                | crate::toolbox::PlayerMutation::OfferSourceCounters { .. } => {
                    Err(EffectError::InconsistentProgram)
                }
                crate::toolbox::PlayerMutation::LibraryTop(
                    crate::toolbox::LibraryTopAction::MayRevealTop,
                )
                | crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::ExtortDrain,
                )
                | crate::toolbox::PlayerMutation::ChooseRevealedHandCard { .. } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
                _ => Ok(true),
            },
            Instruction::FixedTargetClause(_) => Ok(true),
            Instruction::PromptChoice(spec) => match &spec.domain {
                crate::toolbox::PromptDomain::Subtype {
                    kind: crate::toolbox::SubtypeChoiceKind::Creature,
                    excluding,
                    ..
                } => Ok(excluding.len() < self.creature_vocabulary.len()),
                crate::toolbox::PromptDomain::Options { min, .. }
                    if *min > 0 && !spec.option_branches.is_empty() =>
                {
                    for branch in &spec.option_branches {
                        let first_op = branch
                            .instructions
                            .iter()
                            .find(|op| !matches!(op, Instruction::BindEnv { .. }));
                        let Some(op) = first_op else {
                            return Ok(true);
                        };
                        let branch_is_seq = branch.instructions.len() > 1;
                        let checkable = op.is_optional_primitive()
                            || matches!(
                                op,
                                Instruction::PromptChoice(inner) if inner.as_mana_payment().is_some()
                            )
                            || (branch_is_seq
                                && matches!(
                                    op,
                                    Instruction::BranchCondition { .. } | Instruction::Jump { .. }
                                ));
                        if !checkable || self.optional_effect_available(op, branch_is_seq)? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                _ => Ok(true),
            },
            Instruction::DrawCards(spec) => {
                let Some(entry) = self.window.resolving() else {
                    return Ok(true);
                };
                let players = self.eval_player_selector_at(
                    entry.controller(),
                    Some(entry),
                    &spec.players,
                    self.resolution_cursor(),
                )?;
                if players.is_empty() {
                    return Ok(true);
                }
                for player in players {
                    let (_, _, prohibited) = self.draw_replacers(player, &1.into())?;
                    if prohibited {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::RepeatLoop(_) => Ok(true),
            Instruction::ApplyContinuous(spec) => match &spec.payload {
                crate::toolbox::ContinuousPayload::DamageMultiplier { .. } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
                crate::toolbox::ContinuousPayload::ModifyAnyNumber { .. } => {
                    Ok(self.window.target_assessment().is_some()
                        && !self.legal_permanent_targets()?.is_empty())
                }
                crate::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                    let receiver_is_source = matches!(
                        spec.selector.as_ref(),
                        Some(crate::toolbox::ObjectQuery::Source)
                    ) || matches!(
                        spec.selector.as_ref(),
                        Some(crate::toolbox::ObjectQuery::EffectSubject(s))
                            if **s == crate::program::EffectSubject::AbilitySource
                    );
                    if receiver_is_source && **donor == crate::toolbox::ObjectQuery::Targets {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::InconsistentProgram)?;
                        let source_live = match entry.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => self
                                .window
                                .cards()
                                .get(source.id())
                                .is_some_and(|card| card.zone() == ObjectZone::Battlefield),
                            _ => false,
                        };
                        if !source_live {
                            return Ok(false);
                        }
                        let bound = self.instruction_target(entry)?;
                        let TargetRef::Object(donor_id) = bound.choice().target else {
                            return Ok(false);
                        };
                        return Ok(self
                            .window
                            .cards()
                            .get(donor_id)
                            .is_some_and(|card| card.zone() == ObjectZone::Battlefield));
                    }
                    Ok(true)
                }
                _ => Ok(true),
            },
            Instruction::StackOp(spec) => {
                if matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::ChooseFoundSpell
                        | crate::toolbox::StackOpKind::Encore
                        | crate::toolbox::StackOpKind::CastFoundSpell(_)
                ) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                } else if !spec.requires_stack_target()
                    || matches!(
                        spec.op,
                        crate::toolbox::StackOpKind::Retarget {
                            single_target_only: false,
                            ..
                        }
                    )
                {
                    Ok(true)
                } else {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
            }
            Instruction::ZoneOp(spec) => {
                if let Some((players, amount)) = spec.as_group_discard() {
                    let crate::program::AffectedPlayers::One(role) = players else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let player = self.resolving_player_identity_at(role, None)?;
                    let requested = self.resolve_value_expr(controller, amount)?;
                    let hand_count = self
                        .window
                        .cards()
                        .iter()
                        .filter(|card| {
                            card.zone() == ObjectZone::Hand(player) && card.card_id().is_some()
                        })
                        .count();
                    return Ok(!requested.is_positive()
                        || RulesInteger::from_usize(hand_count) >= requested);
                }
                if let Some((players, amount, primary, secondary)) = spec.as_group_sacrifice() {
                    let crate::program::AffectedPlayers::One(role) = players else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let controller = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .controller();
                    let player = self.resolving_player_identity_at(role, None)?;
                    let requested = self.resolve_value_expr(controller, amount)?;
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let matching_count = evaluated
                        .objects
                        .values()
                        .filter(|view| {
                            view.zone == ObjectZone::Battlefield
                                && view.controller == Some(player)
                                && self.window.cards().phased_out_under(view.object).is_none()
                                && primary.matches_static_characteristics(view, &excluded, || {
                                    self.permanent_mana_value(view.object)
                                })
                                && secondary.as_ref().is_none_or(|f| {
                                    f.matches_static_characteristics(view, &excluded, || {
                                        self.permanent_mana_value(view.object)
                                    })
                                })
                        })
                        .count();
                    return Ok(!requested.is_positive()
                        || RulesInteger::from_usize(matching_count) >= requested);
                }
                if let crate::toolbox::ZoneDest::Delayed(action) = &spec.destination {
                    return match action {
                        crate::toolbox::DelayedZoneAction::ReturnGraveyardToHand(_)
                        | crate::toolbox::DelayedZoneAction::ExileObjects(_)
                        | crate::toolbox::DelayedZoneAction::ReturnGraveyardCreatureWithCorpse(_)
                        | crate::toolbox::DelayedZoneAction::ReturnExiledTargetCohort { .. } => {
                            Err(EffectError::InconsistentProgram)
                        }
                        crate::toolbox::DelayedZoneAction::ReturnGraveyardCard(object) => {
                            Ok(self.delayed_graveyard_return_player(*object).is_some())
                        }
                        crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures => {
                            let entry = self
                                .window
                                .resolving()
                                .ok_or(EffectError::InconsistentProgram)?;
                            let bound = self.instruction_target(entry)?;
                            self.operation_available(instruction, bound.choice().target)
                        }
                        crate::toolbox::DelayedZoneAction::PutHandPermanentsOntoBattlefield {
                            ..
                        }
                        | crate::toolbox::DelayedZoneAction::SacrificeObjects(_)
                        | crate::toolbox::DelayedZoneAction::ReturnPermanentToHand(_)
                        | crate::toolbox::DelayedZoneAction::ReturnExileWithCounters(_)
                        | crate::toolbox::DelayedZoneAction::ReturnExile(_) => Ok(true),
                    };
                }
                if matches!(spec.source, crate::toolbox::ObjectQuery::DestroyedThisWay) {
                    return Err(EffectError::InconsistentProgram);
                }
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Graveyard {
                        semantics: crate::toolbox::GraveyardSemantics::Sacrifice
                    }
                ) && let crate::toolbox::ObjectQuery::ZoneScan {
                    zone: crate::toolbox::QueryZone::BattlefieldControlledBy(player_sel),
                    filter,
                    ..
                } = &spec.source
                    && let crate::toolbox::ZoneSelection::Prompt { min, .. } = &spec.selection
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr(controller, min)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        player_sel,
                        self.resolution_cursor(),
                    )?;
                    let source = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        _ => None,
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    Ok(!seats.is_empty()
                        && seats.iter().all(|player| {
                            let matching_count = evaluated
                                .objects
                                .values()
                                .filter(|permanent| {
                                    permanent.zone == ObjectZone::Battlefield
                                        && permanent.controller == Some(*player)
                                        && self
                                            .window
                                            .cards()
                                            .phased_out_under(permanent.object)
                                            .is_none()
                                        && self.matches_object_filter(
                                            **filter, permanent, controller, source, &excluded,
                                            &evaluated,
                                        )
                                        && !evaluated.sacrifice_prohibited(permanent.object)
                                })
                                .count();
                            RulesInteger::from_usize(matching_count) >= requested
                        }))
                } else if let crate::toolbox::ObjectQuery::ZoneScan {
                    zone: crate::toolbox::QueryZone::Hand(player_sel),
                    ..
                } = &spec.source
                    && let crate::toolbox::ZoneSelection::Prompt { min, .. } = &spec.selection
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr(controller, min)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        player_sel,
                        self.resolution_cursor(),
                    )?;
                    Ok(!seats.is_empty()
                        && seats.iter().all(|player| {
                            let hand_count = self
                                .window
                                .cards()
                                .iter()
                                .filter(|card| {
                                    card.zone() == ObjectZone::Hand(*player)
                                        && card.card_id().is_some()
                                })
                                .count();
                            RulesInteger::from_usize(hand_count) >= requested
                        }))
                } else if let crate::toolbox::ZoneSelection::Prompt { min, .. } = &spec.selection
                    && !matches!(
                        &spec.source,
                        crate::toolbox::ObjectQuery::ZoneScan {
                            zone: crate::toolbox::QueryZone::OutsideTheGame(_),
                            ..
                        }
                    )
                {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let controller = entry.controller();
                    let requested = self.resolve_value_expr(controller, min)?;
                    if !requested.is_positive() {
                        return Ok(true);
                    }
                    let mut candidates = self.eval_object_query_at(
                        controller,
                        Some(entry),
                        &spec.source,
                        self.resolution_cursor(),
                    )?;
                    if matches!(
                        spec.destination,
                        crate::toolbox::ZoneDest::Graveyard {
                            semantics: crate::toolbox::GraveyardSemantics::Sacrifice
                        }
                    ) {
                        let evaluated = self.evaluated_characteristics()?;
                        candidates.retain(|id| !evaluated.sacrifice_prohibited(*id));
                    }
                    Ok(RulesInteger::from_usize(candidates.len()) >= requested)
                } else {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    self.optional_query_has_required_count(entry.controller(), entry, &spec.source)
                }
            }
            Instruction::DealDamage(spec) => match &spec.recipients {
                crate::toolbox::DamageTargetQuery::FromGrantingPermanent => {
                    Err(EffectError::InconsistentProgram)
                }
                crate::toolbox::DamageTargetQuery::Targets => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(match self.instruction_target(entry)?.choice().target {
                        TargetRef::Player(player) => self.window.participants().contains(&player),
                        TargetRef::Object(card) => evaluated
                            .get(card)
                            .and_then(ObjectCharacteristics::damage_recipient)
                            .is_some(),
                        TargetRef::Stack(_) => false,
                    })
                }
                crate::toolbox::DamageTargetQuery::Relative(rel) => match rel.as_ref() {
                    crate::program::DamageRecipientsRef::Group(group) => {
                        let controller = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .controller();
                        Ok(!self.group_damage_recipients(*group, controller)?.is_empty())
                    }
                    _ => Ok(true),
                },
                crate::toolbox::DamageTargetQuery::TargetControllersCreatures { .. }
                | crate::toolbox::DamageTargetQuery::FromPower(_)
                | crate::toolbox::DamageTargetQuery::CreaturePowerToOther { .. }
                | crate::toolbox::DamageTargetQuery::DivideThree
                | crate::toolbox::DamageTargetQuery::OrderedTargets { .. } => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                }
                _ => Ok(true),
            },
            Instruction::MutateObject(spec) => {
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::ReturnEarthbentCard
                    )
                ) {
                    Err(EffectError::InconsistentProgram)
                } else if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::Earthbend { .. }
                        | crate::toolbox::ObjectMutation::Combat(
                            crate::toolbox::ObjectCombatOp::SoulbondPair { .. }
                        )
                        | crate::toolbox::ObjectMutation::StateMarker(
                            crate::toolbox::ObjectStateMarkerOp::RememberPermanentTarget
                        )
                        | crate::toolbox::ObjectMutation::KeywordZoneAction(
                            crate::toolbox::KeywordZoneOp::ExileDefeatedSiege
                                | crate::toolbox::KeywordZoneOp::SacrificeEvoked
                        )
                        | crate::toolbox::ObjectMutation::ResolveGrowth(_)
                        | crate::toolbox::ObjectMutation::ResolveCounterKeyword(_)
                        | crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToObject {
                                ability: Some(_),
                                ..
                            }
                        )
                ) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let bound = self.instruction_target(entry)?;
                    self.operation_available(instruction, bound.choice().target)
                } else if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::StateMarker(
                        crate::toolbox::ObjectStateMarkerOp::AdvanceClassLevel(_)
                            | crate::toolbox::ObjectStateMarkerOp::SolveCase
                            | crate::toolbox::ObjectStateMarkerOp::SetPrepared
                            | crate::toolbox::ObjectStateMarkerOp::Harness
                            | crate::toolbox::ObjectStateMarkerOp::Motivate
                            | crate::toolbox::ObjectStateMarkerOp::BecomeMonstrous { .. }
                            | crate::toolbox::ObjectStateMarkerOp::UnlockDoor { .. }
                            | crate::toolbox::ObjectStateMarkerOp::PutSticker { .. }
                    ) | crate::toolbox::ObjectMutation::Counters(
                        crate::toolbox::CounterOp::Distribute { .. }
                    ) | crate::toolbox::ObjectMutation::Combat(
                        crate::toolbox::ObjectCombatOp::Enlist
                            | crate::toolbox::ObjectCombatOp::ReselectAttackDefender
                    ) | crate::toolbox::ObjectMutation::Explore
                        | crate::toolbox::ObjectMutation::Connive { .. }
                        | crate::toolbox::ObjectMutation::TokenAttach(_)
                        | crate::toolbox::ObjectMutation::ResolveKeywordTrigger(_)
                        | crate::toolbox::ObjectMutation::Ninjutsu
                        | crate::toolbox::ObjectMutation::Unearth
                        | crate::toolbox::ObjectMutation::Myriad
                        | crate::toolbox::ObjectMutation::KeywordZoneAction(
                            crate::toolbox::KeywordZoneOp::ScheduleArtifactReturn(_)
                                | crate::toolbox::KeywordZoneOp::ExileUnearthed(_)
                                | crate::toolbox::KeywordZoneOp::SacrificeStateTriggerSource
                                | crate::toolbox::KeywordZoneOp::ExileHauntingTarget
                                | crate::toolbox::KeywordZoneOp::AuraSwap
                        )
                        | crate::toolbox::ObjectMutation::ResolveTransfer(_)
                        | crate::toolbox::ObjectMutation::ResolvePowerAbility(_)
                ) {
                    Ok(true)
                } else if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let targets = self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        &spec.source,
                        self.resolution_cursor(),
                    )?;
                    if targets.is_empty() {
                        return Ok(entry
                            .targets()
                            .targets()
                            .iter()
                            .any(|b| !matches!(b.choice().target, TargetRef::Object(_))));
                    }
                    let mut any_work = false;
                    for card in targets {
                        let card_ok = if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::Combat(
                                crate::toolbox::ObjectCombatOp::RemoveFromCombat
                            )
                        ) {
                            self.combat.as_ref().is_some_and(|combat| {
                                combat.attacker(card).is_some() || combat.blocker(card).is_some()
                            })
                        } else if let crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Remove {
                                kind: Some(kind),
                                amount,
                            }
                            | crate::toolbox::CounterOp::RemoveExact {
                                kind: Some(kind),
                                amount,
                            },
                        ) = &spec.op
                        {
                            let needed = self
                                .resolve_value_expr(entry.controller(), amount)?
                                .max(0.into());
                            self.window
                                .cards()
                                .get(card)
                                .is_some_and(|v| v.zone() == ObjectZone::Battlefield)
                                && (!needed.is_positive()
                                    || self.counters_of_kind(card, *kind) >= needed)
                        } else {
                            self.window
                                .cards()
                                .get(card)
                                .is_some_and(|v| v.zone() == ObjectZone::Battlefield)
                        };
                        if card_ok {
                            any_work = true;
                            break;
                        }
                    }
                    Ok(any_work)
                } else if matches!(spec.source, crate::toolbox::ObjectQuery::Source) {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    Ok(matches!(
                        entry.kind(),
                        StackKind::TriggeredAbility { source }
                            | StackKind::ActivatedAbility { source }
                            if self
                                .window
                                .cards()
                                .get(source.id())
                                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    ))
                } else {
                    Ok(true)
                }
            }
            Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::CreateTokens { .. } => Ok(true),
            Instruction::SearchLibrary { filter } => {
                if let Some(host) = filter.curse_host() {
                    Ok(self.searched_curse_host(host)?.is_some())
                } else if let crate::program::SearchSource::MultiZone { owner, .. } = filter.source
                {
                    Ok(self.resolving_player(filter.searcher).is_ok()
                        && self.resolving_player(owner).is_ok())
                } else {
                    Ok(self.resolving_player(filter.searcher).is_ok())
                }
            }
            Instruction::OptionalSequence { .. } => Err(EffectError::InconsistentProgram),
            Instruction::Jump { .. } => {
                if is_sequence {
                    Ok(true)
                } else {
                    Err(EffectError::InconsistentProgram)
                }
            }
        }
    }

    pub(super) fn begin_rebound_buyback_choice(
        &mut self,
        entry: &crate::stack_window::StackEntry,
    ) -> Result<Option<EffectDecision>, EffectError> {
        let StackKind::CardSpell(object) = entry.kind() else {
            return Ok(None);
        };
        if matches!(
            self.payloads.get(&entry.id()),
            Some(StackPayload::Instructions(payload))
                if payload.exile_on_resolve_optional == Some(false)
        ) {
            let cursor = self
                .resolution_cursor()
                .ok_or(EffectError::WrongResolutionFrame)?
                .clone();
            self.pending_work = Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
                rebound_or_buyback: false,
                cast: None,
                cursor,
                chooser: entry.controller(),
                options: BTreeSet::from([
                    OptionalEffectChoice::Take,
                    OptionalEffectChoice::Decline,
                ]),
            })));
            return Ok(self.pending_resolution_decision());
        }
        let payload_exile_if_gy = matches!(
            self.payloads.get(&entry.id()),
            Some(StackPayload::Instructions(p)) if p.exile_if_graveyard
        );
        let via_flashback = entry.cast_with_flashback()
            || entry.exiles_if_put_into_graveyard()
            || payload_exile_if_gy;
        let flashback_vs_adventure = via_flashback
            && self
                .stack_copiable_spell_subtypes(entry.id())
                .is_some_and(|types| types.contains(&crate::program::SpellSubtype::Adventure));
        // CR 702.34a: Flashback's "exile instead of putting anywhere else" always overrides Buyback
        // (unlike Buyback + Rebound or Buyback + non-Flashback graveyard-exile permissions).
        let buyback_competes = entry.bought_back() && !entry.cast_with_flashback();
        if (!buyback_competes && !flashback_vs_adventure)
            || (!via_flashback && !entry.cast_from_controllers_hand())
            || !matches!(
                self.payloads.get(&entry.id()),
                Some(StackPayload::Instructions(payload))
                    if payload.rebound_over_buyback.is_none()
                        && (!payload.exile_on_resolve || flashback_vs_adventure)
            )
            || (!via_flashback && {
                let eval = self.evaluated_characteristics()?;
                !eval.get(*object).is_some_and(|c| {
                    c.has_keyword(KeywordAbility::Rebound)
                        || self.spell_has_granted_keyword(
                            &eval,
                            c,
                            entry.controller(),
                            KeywordAbility::Rebound,
                        )
                })
            })
        {
            return Ok(None);
        }
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?
            .clone();
        self.pending_work = Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
            rebound_or_buyback: true,
            cast: None,
            cursor,
            chooser: entry.controller(),
            options: BTreeSet::from([OptionalEffectChoice::Take, OptionalEffectChoice::Decline]),
        })));
        Ok(self.pending_resolution_decision())
    }
    pub(super) fn begin_resolution_choice(
        &mut self,
        instruction: &Instruction,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        match instruction {
            op if matches!(op, Instruction::OptionalSequence { .. })
                || matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                                crate::program::CounterKeyword::SuspendLastCounter
                            )
                        )
                )
                || matches!(
                    op,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::Cascade
                                | crate::toolbox::StackOpKind::CascadeBottom
                                | crate::toolbox::StackOpKind::MadnessCast
                                | crate::toolbox::StackOpKind::MiracleCast(_)
                                | crate::toolbox::StackOpKind::CastFoundSpell(_)
                                | crate::toolbox::StackOpKind::CastDefeatedSiege
                                | crate::toolbox::StackOpKind::ReboundCast(_)
                        )
                )
                || matches!(
                    op,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::PlayerMutation::OfferSourceCounters { .. }
                        )
                ) =>
            {
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .clone();
                let (chooser, available, cast) = match instruction {
                    Instruction::OptionalSequence {
                        chooser,
                        instructions,
                    } => {
                        if (*chooser == ResolvingPlayer::CombatDamageSourceController
                            && self.combat_damage_source_controller()?.is_none())
                            || (*chooser == ResolvingPlayer::HighestEntrantController
                                && self.highest_entrant_controller()?.is_none())
                        {
                            let next = cursor
                                .instruction
                                .checked_add(1)
                                .and_then(|n| n.checked_add(*instructions))
                                .ok_or(EffectError::InconsistentProgram)?;
                            self.resolution_cursor_mut()
                                .ok_or(EffectError::WrongResolutionFrame)?
                                .instruction = next;
                            return Ok(true);
                        }

                        let player = self.resolving_player_identity_at(*chooser, Some(&cursor))?;
                        let is_sequence = *instructions > 1;
                        let operation = self.optional_following_instruction(&cursor)?;
                        let available = self.optional_effect_available(operation, is_sequence)?;
                        (player, available, None)
                    }
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::PlayerMutation::OfferSourceCounters { .. }
                        ) =>
                    {
                        let source = self.trigger_source_for_counters()?;
                        let available = self
                            .window
                            .cards()
                            .get(source)
                            .is_some_and(|o| o.zone() == ObjectZone::Battlefield);
                        (
                            self.resolving_player(ResolvingPlayer::Controller)?,
                            available,
                            None,
                        )
                    }
                    _ => {
                        if matches!(
                            instruction,
                            Instruction::StackOp(spec)
                                if matches!(spec.op, crate::toolbox::StackOpKind::CascadeBottom)
                        ) {
                            let ids = self.cascade_remaining(cursor.entry)?;
                            if ids.len() <= 1 {
                                self.return_cascade_cards(&cursor, &ids, append)?;
                            } else {
                                let chooser = self.resolving_player(ResolvingPlayer::Controller)?;
                                self.pending_work = Some(PendingWork::OptionalEffect(Box::new(
                                    OptionalEffectWork {
                                        rebound_or_buyback: false,
                                        cast: None,
                                        cursor,
                                        chooser,
                                        options: BTreeSet::new(),
                                    },
                                )));
                            }
                            return Ok(true);
                        }
                        if matches!(
                            instruction,
                            Instruction::StackOp(spec)
                                if matches!(spec.op, crate::toolbox::StackOpKind::Cascade)
                        ) {
                            if self.cascade_batch(cursor.entry).is_none() {
                                self.exile_for_cascade(&cursor, append)?;
                            }
                            let actor = self.resolving_player(ResolvingPlayer::Controller)?;
                            if let Some(as_you_cascade_ops) =
                                self.next_as_you_cascade_body(cursor.entry, actor)?
                            {
                                let remaining = self.cascade_remaining(cursor.entry)?;
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_moved_objects = remaining;
                                }
                                self.splice_before_current(
                                    cursor.entry,
                                    cursor.instruction,
                                    &as_you_cascade_ops,
                                )?;
                                return Ok(true);
                            }
                        }
                        let Some(cast) = self.exiled_cast_offer(instruction)? else {
                            if matches!(
                                instruction,
                                Instruction::StackOp(spec)
                                    if matches!(spec.op, crate::toolbox::StackOpKind::MadnessCast)
                            ) {
                                self.finish_declined_madness(&cursor, append)?;
                            }
                            self.advance_instruction()?;
                            return Ok(true);
                        };
                        (self.resolving_cast_actor(instruction)?, true, Some(cast))
                    }
                };
                let mut options = BTreeSet::from([OptionalEffectChoice::Decline]);
                if available {
                    options.insert(OptionalEffectChoice::Take);
                }
                self.pending_work =
                    Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
                        rebound_or_buyback: false,
                        cast,
                        cursor,
                        chooser,
                        options,
                    })));
                self.skip_unpayable_optional_after_departure()?;
            }
            Instruction::PromptChoice(spec) if spec.as_mana_payment().is_some() => {
                let Some((payer, fixed, extra_generic, paid_destination, declined_destination)) =
                    spec.as_mana_payment()
                else {
                    unreachable!();
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .clone();
                let resolving = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let controller = resolving.controller();
                let x_already_bound = resolving.chosen_x().is_some();
                let (defines_x, x_factor) =
                    if !x_already_bound && *extra_generic == ValueExpr::chosen_x() {
                        (true, RulesInteger::from(1))
                    } else if !x_already_bound
                        && let ValueExpr::Scale { expr, factor } = extra_generic
                        && **expr == ValueExpr::chosen_x()
                        && factor.is_positive()
                    {
                        (true, factor.clone())
                    } else {
                        (false, RulesInteger::from(1))
                    };
                let mut cost = fixed.clone();
                if !defines_x {
                    let extra = self
                        .resolve_value_expr(controller, extra_generic)?
                        .max(0.into());
                    cost.generic = cost.generic.plus(&extra);
                }
                let snow_required = if let Some(snow_expr) = spec.mana_payment_snow_required() {
                    let snow = self
                        .resolve_value_expr(controller, snow_expr)?
                        .max(0.into());
                    cost.generic = cost.generic.plus(&snow);
                    snow
                } else {
                    RulesInteger::from(0)
                };
                let payer = self.resolving_player_identity_at(payer, Some(&cursor))?;
                let restricted_colors = self
                    .payloads
                    .get(&cursor.entry)
                    .and_then(StackPayload::instructions)
                    .and_then(|ops| ops.get(cursor.instruction + 1))
                    .is_some_and(|op| {
                        matches!(
                            op,
                            Instruction::MutatePlayer(spec)
                                if matches!(
                                    spec.op,
                                    crate::toolbox::PlayerMutation::KeywordAction(
                                        crate::toolbox::PlayerKeywordAction::ExtortDrain
                                    )
                                )
                        )
                    })
                    .then_some([ManaType::White, ManaType::Black]);
                self.start_resolution_payment(
                    ResolutionPaymentWork {
                        variable: defines_x,
                        defines_x,
                        x_factor,
                        record_last_action: true,
                        restricted_colors,
                        snow_required,
                        cursor,
                        payer,
                        cost,
                        paid_destination,
                        declined_destination,
                    },
                    append,
                )?;
            }
            Instruction::Jump { .. }
            | Instruction::ZoneOp(_)
            | Instruction::DrawCards(_)
            | Instruction::MutateObject(_)
            | Instruction::AdjustLife(_)
            | Instruction::DealDamage(_)
            | Instruction::MutatePlayer(_)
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
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::SearchLibrary { .. }
            | Instruction::OptionalSequence { .. } => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn mana_activation_parent(&self, actor: SeatId) -> Result<ManaParent, EffectError> {
        if let Some(PendingWork::Combat(cursor)) = &self.pending_work
            && (cursor.attack_payment.is_some()
                || cursor.block_payment.is_some()
                || matches!(cursor.frame, crate::combat::CombatDecision::Attackers(_)))
        {
            if cursor.frame.chooser() != actor {
                return Err(EffectError::WrongChooser);
            }
            return Ok(ManaParent::CombatPayment(Box::new(cursor.clone())));
        }
        if let Some(PendingWork::LibraryTop(work)) = &self.pending_work {
            if !work.allows_mana_actor(actor, self.revision) {
                return Err(EffectError::WrongChooser);
            }
            return Ok(ManaParent::LibraryTop(work.clone()));
        }

        if let Some(PendingWork::CastRecovery(frame)) = &self.pending_work {
            if frame.caster() != actor {
                return Err(EffectError::WrongChooser);
            }
            let parent = self
                .deferred_mana_cast
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?
                .parent_entry;
            return Ok(ManaParent::Recovery(frame.as_ref().clone(), parent));
        }
        if let Some(PendingWork::ResolutionPayment(work)) = &self.pending_work {
            if self.window.resolving().map(|entry| entry.id()) != Some(work.cursor.entry) {
                return Err(EffectError::WrongResolutionPaymentFrame);
            }
            if work.payer != actor {
                return Err(EffectError::WrongChooser);
            }
            return Ok(ManaParent::Payment(work.as_ref().clone()));
        }
        self.ensure_resolution_or_idle()?;
        self.window.validate_action_actor(actor)?;
        Ok(ManaParent::Priority)
    }

    fn trigger_source_for_counters(&self) -> Result<ObjectId, EffectError> {
        match self.window.resolving().map(|entry| entry.kind()) {
            Some(StackKind::TriggeredAbility { source }) => Ok(source.id()),
            _ => Err(EffectError::InconsistentProgram),
        }
    }
    pub(super) fn add_source_counters(
        &mut self,
        source: ObjectId,
        entry: StackEntryId,
        instruction: usize,
        amount: RulesInteger,
        placement: CounterPlacement,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        let added = PowerToughnessCounters {
            plus_one: amount,
            minus_one: 0.into(),
        };
        let mut added = self.adjusted_pt_counters(&before.view().evaluated, source, added, None)?;
        if added.plus_one.is_positive() {
            let affected_player = before
                .view()
                .evaluated
                .get(source)
                .and_then(|p| p.controller)
                .or_else(|| self.window.cards().get(source).map(|c| c.owner()))
                .ok_or(EffectError::InconsistentProgram)?;
            let replaced = self.apply_put_counters_event_replacement_with_origin(
                &before.view().evaluated,
                Some(source),
                affected_player,
                CounterKind::PlusOne,
                &added.plus_one,
                placement == CounterPlacement::Modular,
                EventCause::Instruction { entry, instruction },
                append,
            )?;
            added.plus_one = replaced.unwrap_or_else(|| 0.into());
        }
        if added.plus_one.is_positive() {
            self.characteristics.place_counters(source, &added)?;
        }
        if placement == CounterPlacement::Renown {
            self.characteristics.renowned.insert(source);
        }
        self.emit_from(
            EventCause::Instruction { entry, instruction },
            &before,
            None,
            append,
            |old, new, _| {
                let mut changes = Vec::new();
                match placement {
                    CounterPlacement::Renown => {
                        changes.push(RulesOccurrence::BecameRenowned { object: source })
                    }
                    CounterPlacement::Evolve if added.plus_one.is_positive() => {
                        changes.push(RulesOccurrence::CreatureEvolved { object: source })
                    }
                    CounterPlacement::Training if added.plus_one.is_positive() => {
                        let ctrl = new
                            .evaluated
                            .get(source)
                            .and_then(|v| v.controller)
                            .or_else(|| new.window.cards().get(source).map(|c| c.owner()));
                        if let Some(controller) = ctrl {
                            changes.push(RulesOccurrence::CreatureTrained {
                                object: source,
                                controller,
                            });
                            changes.push(RulesOccurrence::KeywordActionPerformed {
                                player: controller,
                                action: crate::program::PlayerTriggerAction::Trained,
                            });
                        }
                    }
                    CounterPlacement::Mentor(mentor) => {
                        changes.push(RulesOccurrence::CreatureMentored {
                            source: mentor,
                            target: source,
                        })
                    }
                    _ => {}
                }
                if added.plus_one.is_positive() {
                    changes.push(RulesOccurrence::CountersPlaced {
                        object: source,
                        before: old.characteristics.counters(source),
                        after: new.characteristics.counters(source),
                        added,
                        before_appearance: Box::new(
                            old.appearance(source)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                        after_appearance: Box::new(
                            new.appearance(source)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                    });
                }
                Ok(changes)
            },
        )
    }
    pub(super) fn resume_optional_effect(
        &self,
        expected: u64,
        frame: &OptionalEffectFrame,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_resolution_decision() != Some(EffectDecision::OptionalEffect(frame.clone()))
        {
            return Err(EffectError::WrongOptionalEffectFrame);
        }
        if actor != frame.chooser {
            return Err(EffectError::WrongChooser);
        }
        let mut mana_abilities = vec![];
        let (choice, cast_payment) = match reply {
            DecisionReply::ImpulseCast {
                target,
                payment,
                mana_abilities: planned,
            } if frame.cast.as_ref().is_some_and(|offer| {
                matches!(
                    offer.ability,
                    ExileCastAbility::Miracle
                        | ExileCastAbility::Impulse
                        | ExileCastAbility::RevealedLibrary
                        | ExileCastAbility::Commander
                        | ExileCastAbility::FoundSpell
                        | ExileCastAbility::MatchingHand
                        | ExileCastAbility::Siege
                        | ExileCastAbility::TargetedGraveyard
                )
            }) =>
            {
                mana_abilities = planned;
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::CascadeCast { target, payment }
                if frame
                    .cast
                    .as_ref()
                    .is_some_and(|offer| offer.ability == ExileCastAbility::Cascade) =>
            {
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::MadnessCast {
                target,
                payment,
                mana_abilities: planned,
            } if frame
                .cast
                .as_ref()
                .is_some_and(|offer| offer.ability == ExileCastAbility::Madness) =>
            {
                mana_abilities = planned;
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::OptionalEffect(value) => (value, None),
            DecisionReply::ReboundCast { target, payment }
                if frame
                    .cast
                    .as_ref()
                    .is_some_and(|offer| offer.ability == ExileCastAbility::Rebound) =>
            {
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            DecisionReply::SuspendCast { target, payment } if frame.suspended_cast().is_some() => {
                (OptionalEffectChoice::Take, Some((target, payment)))
            }
            _ => return Err(EffectError::WrongDecisionKind),
        };
        if !frame.options.contains(&choice) {
            return Err(EffectError::IllegalOptionalEffect);
        }
        let mut next = self.clone();
        let Some(PendingWork::OptionalEffect(mut work)) = next.pending_work.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        let mut append = RulesJournal::default();
        let mut continue_current_instruction = false;
        let destination = if frame.rebound_or_buyback {
            let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&frame.entry)
            else {
                return Err(EffectError::InconsistentProgram);
            };
            payload.rebound_over_buyback = Some(choice == OptionalEffectChoice::Take);
            frame.instruction
        } else if matches!(
            next.payloads.get(&frame.entry),
            Some(StackPayload::Instructions(payload))
                if payload.exile_on_resolve_optional == Some(false)
                    && frame.instruction == payload.body.instructions.len()
        ) {
            let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&frame.entry)
            else {
                return Err(EffectError::InconsistentProgram);
            };
            payload.exile_on_resolve_optional = Some(true);
            payload.exile_on_resolve = choice == OptionalEffectChoice::Take;
            continue_current_instruction = true;
            frame.instruction
        } else {
            let instruction = next
                .payloads
                .get(&frame.entry)
                .and_then(StackPayload::instructions)
                .and_then(|program| program.get(frame.instruction))
                .ok_or(EffectError::InconsistentProgram)?;
            let is_madness = matches!(
                instruction,
                Instruction::StackOp(spec)
                    if matches!(spec.op, crate::toolbox::StackOpKind::MadnessCast)
            );
            match instruction {
                op if matches!(
                    op,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::Cascade
                                | crate::toolbox::StackOpKind::MadnessCast
                                | crate::toolbox::StackOpKind::MiracleCast(_)
                                | crate::toolbox::StackOpKind::CastFoundSpell(_)
                                | crate::toolbox::StackOpKind::CastDefeatedSiege
                                | crate::toolbox::StackOpKind::ReboundCast(_)
                        )
                ) || matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                                crate::program::CounterKeyword::SuspendLastCounter
                            )
                        )
                ) =>
                {
                    if choice == OptionalEffectChoice::Take {
                        let offer = frame
                            .cast
                            .as_ref()
                            .ok_or(EffectError::IllegalOptionalEffect)?;
                        let (target, payment) = cast_payment.unwrap_or_default();
                        let offer = if payment.split_half == Some(crate::program::SplitHalf::Right)
                        {
                            offer.split_right.as_deref()
                        } else if payment.adventure {
                            offer.adventure.as_deref()
                        } else {
                            offer.normal_available.then_some(offer)
                        }
                        .ok_or(EffectError::IllegalOptionalEffect)?;
                        if !(if payment.use_alternative && offer.alternative_targetless {
                            target.is_none()
                                && payment.modes.is_empty()
                                && payment.permanent_targets.is_empty()
                                && payment.fixed_targets.is_empty()
                        } else {
                            match (&offer.targets, target) {
                                (None, None) => true,
                                (Some(choices), Some(target)) => choices.contains(&target),
                                _ => false,
                            }
                        }) {
                            return Err(EffectError::IllegalTarget);
                        }
                        let play_suspended_land = offer.ability
                            == crate::effects::ExileCastAbility::Suspend
                            && next.copiable_program(offer.spell).is_some_and(|program| {
                                program.has_type(CardType::Land)
                                    || (payment.modal_back
                                        && program
                                            .modal_back
                                            .as_deref()
                                            .is_some_and(|b| b.has_type(CardType::Land)))
                            });
                        if play_suspended_land {
                            // CR 702.62a / CR 305.2 / CR 305.3 / CR 305.9 / CR 712.12:
                            // A suspended land (or MDFC land back face) is played as a land
                            // during resolution of the suspend trigger, consuming a land play
                            // for the turn and never gaining suspend's haste.
                            if actor != next.window.active_player() {
                                return Err(EffectError::IllegalOptionalEffect);
                            }
                            let allowance = next.land_play_allowance(actor)?;
                            if let Some(t) = turn {
                                t.record_land_play(&allowance)
                                    .map_err(|_| EffectError::IllegalOptionalEffect)?;
                            } else {
                                let played = next
                                    .characteristics
                                    .lands_played_this_turn
                                    .get(&actor)
                                    .copied()
                                    .unwrap_or(0);
                                if RulesInteger::from(i64::from(played)) >= allowance {
                                    return Err(EffectError::IllegalOptionalEffect);
                                }
                            }
                            let before_land = next.rules_snapshot(turn)?;
                            let (window, mut record) =
                                next.window.record_land_play_during_resolution(
                                    next.window.revision(),
                                    actor,
                                    offer.spell,
                                    ObjectDestination::Battlefield { controller: actor },
                                )?;
                            next.window = window;
                            let is_mdfc_land_back = payment.modal_back
                                && next.copiable_program(record.after.id()).is_some_and(|p| {
                                    p.modal_back
                                        .as_deref()
                                        .is_some_and(|b| b.has_type(CardType::Land))
                                });
                            if is_mdfc_land_back {
                                let _ =
                                    next.window.set_transformed_in_zone(record.after.id(), true);
                                if let Some(updated) =
                                    next.window.cards().get(record.after.id()).cloned()
                                {
                                    record.after = updated;
                                }
                            }
                            let count = next
                                .characteristics
                                .lands_played_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                            next.resolution_land_plays_consumed.push(actor);
                            let movement = crate::object_identity::ObjectMovement {
                                before: record.before.clone(),
                                after: record.after.clone(),
                            };
                            next.characteristics
                                .register_battlefield_entry(record.after.id())?;
                            next.emit_from(
                                crate::occurrence::EventCause::Instruction {
                                    entry: frame.entry,
                                    instruction: frame.instruction,
                                },
                                &before_land,
                                turn,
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
                        } else {
                            let (cast, _, journal) = next
                                .cast_in_context(
                                    next.revision,
                                    actor,
                                    offer.spell,
                                    target,
                                    payment,
                                    turn,
                                    Some(ResolvingCast {
                                        parent: frame.entry,
                                        kind: offer.ability,
                                        mana_abilities: &mana_abilities,
                                        immediate_override: None,
                                        chooser_override: None,
                                    }),
                                )?
                                .into_parts();
                            let cast_entry_id = cast.window.entries().last().map(|e| e.id());
                            next = cast;
                            if let Some(cast_entry_id) = cast_entry_id {
                                work.cursor
                                    .results
                                    .cast_stack_entries_this_resolution
                                    .push(cast_entry_id);
                            }
                            append.append(journal);
                        }
                    } else if is_madness {
                        next.finish_declined_madness(&work.cursor, &mut append)?;
                    }
                    frame
                        .instruction
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?
                }
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::PlayerMutation::OfferSourceCounters { .. }
                    ) =>
                {
                    let crate::toolbox::PlayerMutation::OfferSourceCounters {
                        amount,
                        placed_destination,
                        declined_destination,
                    } = &spec.op
                    else {
                        unreachable!();
                    };
                    let destination = if choice == OptionalEffectChoice::Take {
                        *placed_destination
                    } else {
                        *declined_destination
                    };
                    let amount = amount.clone();
                    if choice == OptionalEffectChoice::Take && amount.is_positive() {
                        next.add_source_counters(
                            next.trigger_source_for_counters()?,
                            frame.entry,
                            frame.instruction,
                            amount,
                            CounterPlacement::Ordinary,
                            &mut append,
                        )?;
                    }
                    destination
                }
                Instruction::StackOp(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::StackOpKind::CopyOnCast(
                            crate::program::CastCopyKeyword::OfferCopyToOtherPlayers
                        )
                    ) =>
                {
                    next.accept_copy_offer(
                        frame.entry,
                        actor,
                        choice == OptionalEffectChoice::Take,
                    )?;
                    continue_current_instruction = true;
                    frame.instruction
                }
                Instruction::OptionalSequence { instructions, .. } => {
                    let next = work
                        .cursor
                        .instruction
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                    if choice == OptionalEffectChoice::Take {
                        next
                    } else {
                        work.cursor.results.last_action_succeeded = false;
                        work.cursor.results.last_action_count = Some(0.into());
                        next.checked_add(*instructions)
                            .ok_or(EffectError::InconsistentProgram)?
                    }
                }
                _ => return Err(EffectError::InconsistentProgram),
            }
        };
        next.revision = revision;
        if next.deferred_mana_cast.is_some() {
            if !frame.rebound_or_buyback {
                work.cursor.instruction = destination;
            }
            let deferred = next
                .deferred_mana_cast
                .as_mut()
                .ok_or(EffectError::InconsistentProgram)?;
            if deferred.kind == ExileCastAbility::Impulse {
                work.cursor.impulse.decided = false;
                work.cursor.impulse.cast = false;
            }
            deferred.parent_cursor = Some(work.cursor);
            let damage = std::mem::take(&mut deferred.damage_journal);
            append.records.insert(
                0,
                crate::occurrence::RulesRecord::OptionalEffectOutcome {
                    entry: frame.entry,
                    instruction: frame.instruction,
                    chooser: actor,
                    outcome: choice,
                    next: destination,
                },
            );
            return next.progress_rules(damage, vec![], vec![], DrawJournal::default(), append);
        }
        next.pending_work = Some(PendingWork::Resolution(work.cursor));
        if !frame.rebound_or_buyback && !continue_current_instruction {
            next.set_instruction(destination)?;
        }
        append.records.insert(
            0,
            crate::occurrence::RulesRecord::OptionalEffectOutcome {
                entry: frame.entry,
                instruction: frame.instruction,
                chooser: actor,
                outcome: choice,
                next: destination,
            },
        );
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )
    }

    pub(super) fn resume_resolution_payment(
        &self,
        expected: u64,
        frame: &ResolutionPaymentFrame,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_resolution_decision()
            != Some(EffectDecision::ResolutionPayment(frame.clone()))
        {
            return Err(EffectError::WrongResolutionPaymentFrame);
        }
        if actor != frame.payer {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::ResolutionPayment(reply) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        let mut next = self.clone();
        let Some(PendingWork::ResolutionPayment(mut work)) = next.pending_work.take() else {
            return Err(EffectError::WrongResolutionPaymentFrame);
        };
        let mut append = RulesJournal::default();
        let outcome = match reply {
            ResolutionPaymentReply::Pay(allocation) => {
                if work.restricted_colors.is_some_and(|colors| {
                    allocation
                        .spend
                        .iter()
                        .any(|spend| !colors.contains(&spend.mana_type))
                }) {
                    return Err(EffectError::InvalidManaPayment(
                        crate::mana::ManaPaymentError::MissingRequired,
                    ));
                }
                let mut paid_x: Option<RulesInteger> = None;
                if work.defines_x {
                    let amount = allocation
                        .spend
                        .iter()
                        .fold(RulesInteger::from(0), |total, row| total.plus(&row.amount));
                    let fixed_total = work.cost.total();
                    if amount < fixed_total {
                        return Err(EffectError::InvalidManaPayment(
                            crate::mana::ManaPaymentError::WrongTotal,
                        ));
                    }
                    let extra = amount.minus(&fixed_total);
                    let x = if work.x_factor > 1.into() {
                        let factor =
                            work.x_factor
                                .to_usize()
                                .ok_or(EffectError::InvalidManaPayment(
                                    crate::mana::ManaPaymentError::WrongTotal,
                                ))?;
                        let extra_u = extra.to_usize().ok_or(EffectError::InvalidManaPayment(
                            crate::mana::ManaPaymentError::WrongTotal,
                        ))?;
                        if factor == 0 || extra_u % factor != 0 {
                            return Err(EffectError::InvalidManaPayment(
                                crate::mana::ManaPaymentError::WrongTotal,
                            ));
                        }
                        RulesInteger::from_usize(extra_u / factor)
                    } else {
                        extra.clone()
                    };
                    work.cost.generic = work.cost.generic.plus(&extra);
                    if work.record_last_action {
                        work.cursor.results.last_action_count = Some(x.clone());
                        work.cursor.results.last_action_succeeded = x.is_positive();
                    }
                    paid_x = Some(x);
                } else if work.variable {
                    let amount = allocation
                        .spend
                        .iter()
                        .fold(RulesInteger::from(0), |total, row| total.plus(&row.amount));
                    work.cost = ManaCost::generic(amount.clone());
                    work.cursor.impulse.contributions = Some(
                        work.cursor
                            .impulse
                            .contributions
                            .as_ref()
                            .map_or(amount.clone(), |total| total.plus(&amount)),
                    );
                } else if work.record_last_action {
                    work.cursor.results.last_action_count = Some(work.cost.total());
                    work.cursor.results.last_action_succeeded = true;
                }
                let spend = prepare_payment(&work.cost, Some(&allocation), |kind| {
                    self.unrestricted_mana(work.payer, kind)
                })
                .map_err(EffectError::InvalidManaPayment)?;
                if work.snow_required.is_positive() {
                    let mut snow_covered = RulesInteger::from(0);
                    for row in &spend {
                        let snow_avail = self
                            .floating_mana
                            .source_traits
                            .get(&(work.payer, row.mana_type))
                            .and_then(|traits| {
                                traits.counts.get(&crate::program::ManaSourceTrait::Snow)
                            })
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        snow_covered = snow_covered.plus(&row.amount.clone().min(snow_avail));
                    }
                    if snow_covered < work.snow_required {
                        return Err(EffectError::InvalidManaPayment(
                            crate::mana::ManaPaymentError::MissingRequired,
                        ));
                    }
                }
                let payment = ManaPaymentRecord {
                    from_lots: allocation.from_lots,
                    source: work.cursor.entry,
                    payer: work.payer,
                    cost: work.cost.clone(),
                    spend,
                    restricted_mana: Vec::new(),
                };
                next.debit_mana_at_cut(&payment, false, turn, &mut append)?;
                if let Some(x) = paid_x {
                    next.window.set_chosen_x(work.cursor.entry, x)?;
                }
                ResolutionPaymentOutcome::Paid(payment)
            }
            ResolutionPaymentReply::Decline => {
                if work.record_last_action {
                    work.cursor.results.last_action_count = Some(0.into());
                    work.cursor.results.last_action_succeeded = false;
                }
                ResolutionPaymentOutcome::Declined
            }
        };
        next.revision = revision;
        next.finish_resolution_payment(*work, outcome, &mut append)?;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )
    }

    fn finish_resolution_payment(
        &mut self,
        mut work: ResolutionPaymentWork,
        outcome: ResolutionPaymentOutcome,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let frame = work.frame(self.revision);
        if work.record_last_action && matches!(outcome, ResolutionPaymentOutcome::UnpaidDeparted) {
            work.cursor.results.last_action_count = Some(0.into());
            work.cursor.results.last_action_succeeded = false;
        }
        let mut destination = match outcome {
            ResolutionPaymentOutcome::Paid(_) => work.paid_destination,
            ResolutionPaymentOutcome::Declined | ResolutionPaymentOutcome::UnpaidDeparted => {
                work.declined_destination
            }
        };
        if work.variable && !work.defines_x {
            let seats = work
                .cursor
                .impulse
                .contribution_seats
                .as_mut()
                .ok_or(EffectError::WrongResolutionFrame)?;
            if seats.pop_front() != Some(work.payer) {
                return Err(EffectError::WrongResolutionFrame);
            }
            if !seats.is_empty() {
                destination = frame.instruction;
            }
        }
        self.pending_work = Some(PendingWork::Resolution(work.cursor));
        if destination != frame.instruction {
            self.set_instruction(destination)?;
        }
        let upkeep_info = self
            .execution_bindings(frame.entry)
            .and_then(|b| b.trigger.as_ref())
            .and_then(|t| t.upkeep_keyword.map(|kw| (t.source.object.id(), kw)));
        let paid_outcome = matches!(outcome, ResolutionPaymentOutcome::Paid(_));
        let body_len = self
            .payloads
            .get(&frame.entry)
            .and_then(StackPayload::body)
            .map_or(0, |b| b.instructions.len());
        if let Some((source, kw)) = upkeep_info
            && matches!(
                kw,
                crate::program::UpkeepKeyword::Echo
                    | crate::program::UpkeepKeyword::CumulativeUpkeep
            )
            && let ResolutionPaymentOutcome::Paid(ref payment) = outcome
        {
            let mut counts: [RulesInteger; 5] = [0.into(), 0.into(), 0.into(), 0.into(), 0.into()];
            let mut tally = |mt: ManaType, amt: &RulesInteger| match mt {
                ManaType::White => counts[0] = counts[0].plus(amt),
                ManaType::Blue => counts[1] = counts[1].plus(amt),
                ManaType::Black => counts[2] = counts[2].plus(amt),
                ManaType::Red => counts[3] = counts[3].plus(amt),
                ManaType::Green => counts[4] = counts[4].plus(amt),
                ManaType::Colourless => {}
            };
            for s in &payment.spend {
                tally(s.mana_type, &s.amount);
            }
            for s in &payment.restricted_mana {
                tally(s.mana_type, &s.amount);
            }
            const NAMES: [&str; 5] = [
                "upkeep_mana_W",
                "upkeep_mana_U",
                "upkeep_mana_B",
                "upkeep_mana_R",
                "upkeep_mana_G",
            ];
            for (name, count) in NAMES.iter().zip(counts) {
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Object(source, (*name).to_owned()),
                    crate::toolbox::StateTrackValue::Int(count),
                );
            }
        }
        append
            .records
            .push(crate::occurrence::RulesRecord::ResolutionPaymentOutcome {
                entry: frame.entry,
                instruction: frame.instruction,
                payer: frame.payer,
                cost: work.cost,
                restricted_colors: frame.restricted_colors,
                outcome,
                next: destination,
            });
        if let Some((source_id, keyword)) = upkeep_info
            && matches!(
                keyword,
                crate::program::UpkeepKeyword::Echo
                    | crate::program::UpkeepKeyword::CumulativeUpkeep
            )
            && (!paid_outcome || destination >= body_len)
        {
            let snapshot = self.rules_snapshot(None)?;
            self.emit_from(
                crate::occurrence::EventCause::Instruction {
                    entry: frame.entry,
                    instruction: frame.instruction,
                },
                &snapshot,
                None,
                append,
                |_, _, _| {
                    Ok(vec![
                        crate::occurrence::RulesOccurrence::UpkeepKeywordOutcome {
                            object: source_id,
                            player: frame.payer,
                            keyword,
                            paid: paid_outcome,
                        },
                    ])
                },
            )?;
        }
        Ok(())
    }
}
