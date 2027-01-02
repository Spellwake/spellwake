//! Typed references issued within one borrowed native source/viewer scope.
use super::*;
use spellwake_contracts::creature_types::CreatureTypeId;
use spellwake_engine::{
    characteristics::{
        ActivatedAbilityKey, EffectiveAbilityId, EvaluatedCharacteristics, ObjectCharacteristics,
        StaticAbilityId, TriggeredAbilityKey,
    },
    checks::{CheckDecision, LegendConflictId},
    damage::{DamageApplication, DamageAttemptId, DamageSourceId},
    effects::{CopyTargetChoice, DamageDecision, OptionalEffectChoice},
    game::{DecisionId, RuleFrame},
    mana::{ManaAbilityRef, ManaType},
    object_identity::{ObjectId, ObjectZone},
    occurrence::TriggerInstanceId,
    opening::{MulliganChoice, OpeningDecision},
    stack_window::StackEntryId,
    token::TokenBatchMember,
};

/// Trusted native identities/options, not a serializable client grammar.
/// The issuer must choose player-visible/interactable references. Registration
/// proves current presence/frame membership, not disclosure or full legality.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NativeReference {
    Object(ObjectId),
    Zone(ObjectZone),
    Stack(StackEntryId),
    ActivatedAbility {
        source: ObjectId,
        ability: ActivatedAbilityKey,
    },
    ManaAbility {
        source: ObjectId,
        ability: ManaAbilityRef,
    },
    TriggeredAbility {
        source: ObjectId,
        ability: TriggeredAbilityKey,
    },
    ContinuousAbility {
        source: ObjectId,
        ability: StaticAbilityId,
    },
    Decision(DecisionId),
    Legend(LegendConflictId),
    Trigger(TriggerInstanceId),
    TokenMember(TokenBatchMember),
    DamageApplication(DamageApplication),
    DamageAttempt(DamageAttemptId),
    DamageSource(DamageSourceId),
    DrawLandKind(Option<bool>),
    MiracleReveal(bool),
    PlaneswalkerType(spellwake_engine::program::PlaneswalkerSubtype),
    OptionalEffect(OptionalEffectChoice),
    EntryPayLife(bool),
    OptionIndex(u8),
    ZoneReplacement(usize),
    Mulligan(MulliganChoice),
    CopyTargets(CopyTargetChoice),
    ManaColor(ManaType),
    CreatureType(CreatureTypeId),
    CardName(spellwake_engine::land::CardNameIndex),
}
impl NativeScope<'_> {
    pub(super) fn evaluated_source(&self) -> Result<&EvaluatedCharacteristics, NativeBridgeError> {
        if let Some(value) = self.evaluated.get() {
            return Ok(value);
        }
        let value = self
            .source
            .execution()
            .evaluated_characteristics_shared()
            .map_err(|cause| NativeBridgeError::Observation(Box::new(cause)))?;
        Ok(self.evaluated.get_or_init(|| value))
    }

    /// Issue an opaque handle only after current native identity/frame checks.
    /// Repeated issuance of the same typed value in this scope preserves its token.
    /// # Errors
    /// Rejects missing/stale objects/abilities and foreign decision/frame domains;
    /// rejected registration adds no registry entry. Native read errors stay typed.
    pub fn issue(&mut self, reference: NativeReference) -> Result<PlayerHandle, NativeBridgeError> {
        self.validate_reference(reference)?;
        self.register_validated(reference)
    }

    /// Return the already-issued opaque handle for `id` in this scope, if any.
    ///
    /// Never issues a new handle or widens snapshot visibility.
    pub(crate) fn handle_of_object(&self, id: ObjectId) -> Option<PlayerHandle> {
        self.handle_of(NativeReference::Object(id))
    }

    /// Return the already-issued opaque handle for `reference` in this scope, if any.
    /// Never issues a new handle or widens snapshot visibility.
    pub(super) fn handle_of(&self, reference: NativeReference) -> Option<PlayerHandle> {
        self.references
            .iter()
            .find(|(_, value)| *value == reference)
            .map(|(handle, _)| handle.clone())
    }

    /// Return the already-issued opaque handle for a granted activated ability on `source`
    /// produced by `effect`, if any.
    pub(super) fn handle_of_granted_ability(
        &self,
        source: ObjectId,
        effect: spellwake_engine::characteristics::EffectInstanceKey,
    ) -> Option<PlayerHandle> {
        self.references
            .iter()
            .find(|(_, value)| {
                matches!(
                    value,
                    NativeReference::ActivatedAbility {
                        source: s,
                        ability: spellwake_engine::characteristics::ActivatedAbilityKey::Granted {
                            effect: e,
                            ..
                        },
                    } if *s == source && *e == effect
                )
            })
            .map(|(handle, _)| handle.clone())
    }

    /// Map a native `SeatId` back to its application seat UUID within this scope's roster.
    pub(crate) fn app_seat(&self, seat: SeatId) -> Option<Uuid> {
        self.binding
            .seats
            .iter()
            .find(|entry| entry.native_seat == seat)
            .map(|entry| entry.seat_id)
    }

    /// Map a native `TargetRef` to an already-issued viewer-visible `PlayerTarget`.
    pub(crate) fn target_handle(
        &self,
        target: spellwake_engine::targets::TargetRef,
    ) -> Option<crate::player_wire::PlayerTarget> {
        use spellwake_engine::targets::TargetRef;
        match target {
            TargetRef::Object(id) => Some(crate::player_wire::PlayerTarget::Object {
                handle: self.handle_of(NativeReference::Object(id))?,
            }),
            TargetRef::Stack(id) => Some(crate::player_wire::PlayerTarget::Stack {
                handle: self.handle_of(NativeReference::Stack(id))?,
            }),
            TargetRef::Player(seat) => Some(crate::player_wire::PlayerTarget::Seat {
                seat_id: self.app_seat(seat)?,
            }),
        }
    }
    /// The projector owns this fresh evaluated cut for the same immutable source.
    /// No externally supplied or cached evaluation reaches this private method.
    pub(super) fn issue_evaluated(
        &mut self,
        reference: NativeReference,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<PlayerHandle, NativeBridgeError> {
        match reference {
            NativeReference::ActivatedAbility { source, .. }
            | NativeReference::ManaAbility { source, .. }
            | NativeReference::TriggeredAbility { source, .. }
            | NativeReference::ContinuousAbility { source, .. } => {
                if !evaluated
                    .get(source)
                    .is_some_and(|value| ability_matches(reference, value))
                {
                    return Err(NativeBridgeError::InvalidReference);
                }
            }
            _ => self.validate_reference(reference)?,
        }
        self.register_validated(reference)
    }
    fn register_validated(
        &mut self,
        reference: NativeReference,
    ) -> Result<PlayerHandle, NativeBridgeError> {
        if let Some(handle) = self
            .references
            .iter()
            .find(|(_, value)| *value == reference)
            .map(|(handle, _)| handle.clone())
        {
            if let Some(used) = &mut self.used_handles {
                used.insert(handle.clone());
            }
            return Ok(handle);
        }
        loop {
            let text = format!("n1.{}", Uuid::new_v4());
            let handle =
                PlayerHandle::try_from(text).map_err(|_| NativeBridgeError::InvalidReference)?;
            if self
                .references
                .iter()
                .any(|(existing, _)| *existing == handle)
            {
                continue;
            }
            self.references.push((handle.clone(), reference));
            if let Some(used) = &mut self.used_handles {
                used.insert(handle.clone());
            }
            return Ok(handle);
        }
    }
    pub(crate) fn reference(
        &self,
        handle: &PlayerHandle,
    ) -> Result<NativeReference, NativeBridgeError> {
        self.references
            .iter()
            .find(|(issued, _)| issued == handle)
            .map(|(_, value)| *value)
            .ok_or(NativeBridgeError::InvalidReference)
    }
    pub(crate) fn object(&self, handle: &PlayerHandle) -> Result<ObjectId, NativeBridgeError> {
        match self.reference(handle)? {
            NativeReference::Object(id) => Ok(id),
            _ => Err(NativeBridgeError::WrongReferenceKind),
        }
    }
    pub(super) fn stack(&self, handle: &PlayerHandle) -> Result<StackEntryId, NativeBridgeError> {
        match self.reference(handle)? {
            NativeReference::Stack(id) => Ok(id),
            _ => Err(NativeBridgeError::WrongReferenceKind),
        }
    }
    pub(super) fn frame(&self) -> Result<&RuleFrame, NativeBridgeError> {
        let decision = self
            .source
            .pending_decision()
            .ok_or(NativeBridgeError::WrongDecision)?;
        if decision.chooser() != self.binding.actor || decision.basis() != self.source.basis() {
            return Err(NativeBridgeError::WrongDecision);
        }
        Ok(decision.frame())
    }
    fn target_is_current(&self, target: spellwake_engine::targets::TargetRef) -> bool {
        use spellwake_engine::targets::TargetRef;
        match target {
            TargetRef::Object(id) => self.source.execution().window().cards().get(id).is_some(),
            TargetRef::Player(seat) => self
                .source
                .execution()
                .window()
                .participants()
                .contains(&seat),
            TargetRef::Stack(id) => self
                .source
                .execution()
                .window()
                .entries()
                .iter()
                .chain(self.source.execution().window().resolving())
                .any(|entry| entry.id() == id),
        }
    }
    pub(super) fn has_mulligan_exile_hand_draw(&self, player: SeatId) -> bool {
        self.source
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|card| card.zone() == ObjectZone::Hand(player))
            .any(|card| {
                self.source
                    .execution()
                    .copiable_program(card.id())
                    .is_some_and(|program| program.mulligan_exile_hand_draw)
            })
    }
    pub(super) fn validate_reference(
        &self,
        value: NativeReference,
    ) -> Result<(), NativeBridgeError> {
        let valid = match value {
            NativeReference::Object(id) => {
                self.source.execution().window().cards().get(id).is_some()
            }
            NativeReference::Zone(zone) => match zone {
                ObjectZone::Library(seat)
                | ObjectZone::Hand(seat)
                | ObjectZone::Graveyard(seat)
                | ObjectZone::OutsideTheGame(seat) => self
                    .binding
                    .seats
                    .iter()
                    .any(|entry| entry.native_seat == seat),
                ObjectZone::Battlefield
                | ObjectZone::Stack
                | ObjectZone::Exile
                | ObjectZone::Command
                | ObjectZone::Ante
                | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => true,
            },
            NativeReference::Stack(id) => self
                .source
                .execution()
                .window()
                .entries()
                .iter()
                .chain(self.source.execution().window().resolving())
                .any(|entry| entry.id() == id),
            NativeReference::ActivatedAbility { source, .. }
            | NativeReference::ManaAbility { source, .. }
            | NativeReference::TriggeredAbility { source, .. }
            | NativeReference::ContinuousAbility { source, .. } => self
                .evaluated_source()?
                .objects
                .get(&source)
                .is_some_and(|current| ability_matches(value, current)),
            NativeReference::Decision(id) => {
                self.frame()?;
                self.source
                    .pending_decision()
                    .is_some_and(|decision| decision.id() == id)
            }
            NativeReference::Legend(id) => {
                matches!(self.frame()?, RuleFrame::Checks(CheckDecision::Legend(frame)) if frame.conflicts().iter().any(|conflict| conflict.id() == id))
            }
            NativeReference::Trigger(id) => {
                matches!(self.frame()?, RuleFrame::Triggers(frame) if frame.instances().contains(&id))
            }
            NativeReference::TokenMember(member) => {
                matches!(self.frame()?, RuleFrame::TimestampOrder(frame) if frame.members().iter().any(|entry| entry.member == member))
            }
            NativeReference::DamageApplication(application) => {
                matches!(self.frame()?, RuleFrame::Damage(DamageDecision::Order(frame)) if frame.applications().contains(&application))
            }
            NativeReference::DamageSource(source) => {
                matches!(self.frame()?, RuleFrame::DamageSourceChoice(frame) if frame.sources().contains(&source))
            }
            NativeReference::DamageAttempt(attempt) => {
                matches!(self.frame()?, RuleFrame::Damage(DamageDecision::Allocation(frame)) if frame.eligible().iter().any(|domain| domain.attempt() == attempt))
            }
            NativeReference::ZoneReplacement(index) => {
                matches!(self.frame()?,RuleFrame::ZoneReplacement(frame) if frame.reply_at(index).is_some())
            }
            NativeReference::MiracleReveal(_) => {
                matches!(
                    self.frame()?,
                    RuleFrame::DrawReplacement(frame)
                        if matches!(
                            frame.domain,
                            spellwake_engine::effects::DrawReplacementDomain::Miracle { .. }
                                | spellwake_engine::effects::DrawReplacementDomain::RevealOpponentPayLife { .. }
                        )
                )
            }
            NativeReference::DrawLandKind(kind) => {
                matches!(
                    self.frame()?,
                    RuleFrame::DrawReplacement(frame)
                        if matches!(
                            frame.domain,
                            spellwake_engine::effects::DrawReplacementDomain::LandKind
                        ) || (kind.is_none()
                            && matches!(
                                frame.domain,
                                spellwake_engine::effects::DrawReplacementDomain::Dredge(_)
                            ))
                )
            }
            NativeReference::PlaneswalkerType(_) => {
                matches!(
                    self.frame()?,
                    RuleFrame::PromptChoice(frame)
                        if matches!(
                            &frame.domain,
                            spellwake_engine::toolbox::ResolvedPromptDomain::PlaneswalkerType { .. }
                        )
                )
            }
            NativeReference::OptionalEffect(choice) => {
                matches!(self.frame()?, RuleFrame::OptionalEffect(frame) if frame.options().contains(&choice))
            }
            NativeReference::EntryPayLife(_) => {
                matches!(
                    self.frame()?,
                    RuleFrame::EntryChoice(frame) if matches!(frame.rule(), spellwake_engine::land::EntryTap::UnlessPayLife(_))
                ) || matches!(
                    self.frame()?,
                    RuleFrame::TokenEntryChoice(frame) if matches!(frame.rule(), spellwake_engine::land::EntryTap::UnlessPayLife(_))
                )
            }
            NativeReference::OptionIndex(index) => {
                matches!(self.frame()?, RuleFrame::OptionIndex(frame) if index < frame.count())
                    || matches!(self.frame()?, RuleFrame::Checks(CheckDecision::AssignSector(_)) if index < 3)
                    || matches!(self.frame()?, RuleFrame::PromptChoice(frame) if match &frame.domain {
                        spellwake_engine::toolbox::ResolvedPromptDomain::Options { labels, .. } => usize::from(index) < labels.len(),
                        spellwake_engine::toolbox::ResolvedPromptDomain::CardType { allowed } => usize::from(index) < allowed.len(),
                        spellwake_engine::toolbox::ResolvedPromptDomain::BasicLandType { allowed } => usize::from(index) < allowed.len(),
                        _ => false,
                    })
                    || matches!(self.frame()?, RuleFrame::EntryChoice(frame) if frame.rule().option_labels().is_some_and(|labels| usize::from(index) < labels.len()) || (matches!(frame.rule(), spellwake_engine::land::EntryTap::ChooseProgramOptions { .. }) && self.source.execution().copiable_program(frame.object()).or_else(|| self.source.execution().base_program(frame.object())).is_some_and(|p| usize::from(index) < p.entry_choice_labels.len())))
                    || matches!(self.frame()?, RuleFrame::TokenEntryChoice(frame) if frame.rule().option_labels().is_some_and(|labels| usize::from(index) < labels.len()) || (matches!(frame.rule(), spellwake_engine::land::EntryTap::ChooseProgramOptions { .. }) && usize::from(index) < frame.preview().definition.entry_choice_labels.len()))
            }
            NativeReference::Mulligan(choice) => {
                matches!(
                    self.frame()?,
                    RuleFrame::Opening(OpeningDecision::Declare {
                        player,
                        can_mulligan,
                        ..
                    }) if choice == MulliganChoice::Keep
                        || (*can_mulligan
                            && (choice == MulliganChoice::Mulligan
                                || self.has_mulligan_exile_hand_draw(*player)))
                )
            }
            NativeReference::CopyTargets(choice) => {
                matches!(self.frame()?, RuleFrame::CopyTargets(_))
                    && match choice {
                        CopyTargetChoice::Retain => true,
                        CopyTargetChoice::Change(target) => self.target_is_current(target),
                    }
            }
            NativeReference::ManaColor(color) => {
                matches!(self.frame()?, RuleFrame::ManaColor(frame) if frame.colors().contains(&color))
                    || matches!(self.frame()?, RuleFrame::ResolutionManaColor(frame) if frame.colors().contains(&color))
                    || matches!(self.frame()?, RuleFrame::PromptChoice(frame) if matches!(&frame.domain, spellwake_engine::toolbox::ResolvedPromptDomain::Color { allowed } if allowed.contains(&color)))
                    || matches!(self.frame()?, RuleFrame::EntryChoice(frame) if match frame.rule() {
                        spellwake_engine::land::EntryTap::AlwaysChooseColorExcept(excluded)
                        | spellwake_engine::land::EntryTap::ChooseColorExcept(excluded) => color != excluded && color != ManaType::Colourless,
                        spellwake_engine::land::EntryTap::ChooseColor
                        | spellwake_engine::land::EntryTap::AlwaysChooseColor => {
                            color != ManaType::Colourless
                        }
                        _ => false,
                    })
                    || matches!(self.frame()?, RuleFrame::TokenEntryChoice(frame) if match frame.rule() {
                        spellwake_engine::land::EntryTap::AlwaysChooseColorExcept(excluded)
                        | spellwake_engine::land::EntryTap::ChooseColorExcept(excluded) => color != excluded && color != ManaType::Colourless,
                        spellwake_engine::land::EntryTap::ChooseColor
                        | spellwake_engine::land::EntryTap::AlwaysChooseColor => {
                            color != ManaType::Colourless
                        }
                        _ => false,
                    })
            }
            NativeReference::CardName(index) => {
                matches!(self.frame()?, RuleFrame::EntryChoice(frame) if frame.card_names().get(index.0).is_some())
                    || matches!(self.frame()?, RuleFrame::TokenEntryChoice(frame) if frame.card_names().get(index.0).is_some())
            }
            NativeReference::CreatureType(member) => {
                matches!(self.frame()?, RuleFrame::CreatureType(frame) if frame.vocabulary() == member.vocabulary() && !frame.excluding().contains(&member) && self.source.execution().creature_vocabulary().label(member).is_some())
                    || matches!(self.frame()?, RuleFrame::PromptChoice(frame) if matches!(&frame.domain, spellwake_engine::toolbox::ResolvedPromptDomain::CreatureType { allowed } if allowed.contains(&member)))
                    || matches!(self.frame()?, RuleFrame::EntryChoice(frame) if matches!(frame.rule(), spellwake_engine::land::EntryTap::ChooseCreatureType) && self.source.execution().creature_vocabulary().label(member).is_some())
                    || matches!(self.frame()?, RuleFrame::TokenEntryChoice(frame) if matches!(frame.rule(), spellwake_engine::land::EntryTap::ChooseCreatureType) && self.source.execution().creature_vocabulary().label(member).is_some())
            }
        };
        if valid {
            Ok(())
        } else {
            Err(NativeBridgeError::InvalidReference)
        }
    }
}

impl NativeReference {
    /// Build a `NativeReference` from a unified engine `EffectiveAbilityId`.
    #[must_use]
    pub const fn from_effective_ability(source: ObjectId, id: EffectiveAbilityId) -> Self {
        match id {
            EffectiveAbilityId::Mana(ability) => Self::ManaAbility { source, ability },
            EffectiveAbilityId::Activated(ability) => Self::ActivatedAbility { source, ability },
            EffectiveAbilityId::Triggered(ability) => Self::TriggeredAbility { source, ability },
            EffectiveAbilityId::Continuous(ability) => Self::ContinuousAbility { source, ability },
        }
    }

    /// Extract `(source, EffectiveAbilityId)` when this reference names an effective ability.
    #[must_use]
    pub const fn as_effective_ability(self) -> Option<(ObjectId, EffectiveAbilityId)> {
        match self {
            Self::ManaAbility { source, ability } => {
                Some((source, EffectiveAbilityId::Mana(ability)))
            }
            Self::ActivatedAbility { source, ability } => {
                Some((source, EffectiveAbilityId::Activated(ability)))
            }
            Self::TriggeredAbility { source, ability } => {
                Some((source, EffectiveAbilityId::Triggered(ability)))
            }
            Self::ContinuousAbility { source, ability } => {
                Some((source, EffectiveAbilityId::Continuous(ability)))
            }
            _ => None,
        }
    }
}

fn ability_matches(reference: NativeReference, current: &ObjectCharacteristics) -> bool {
    reference
        .as_effective_ability()
        .is_some_and(|(source, id)| current.object == source && current.has_effective_ability(id))
}
