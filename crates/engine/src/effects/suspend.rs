//! Optional casts during suspend, rebound and madness trigger resolution.
use super::*;

/// Rule granting an optional cast during a trigger's resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExileCastAbility {
    /// The controller of a defeated Siege may cast its reverse face for free.
    Siege,
    Suspend,
    Rebound,
    Madness,
    /// An exact first draw that was revealed and remained in its owner’s hand.
    Miracle,
    Cascade,
    /// A normal-price cast offered by a resolving exile-top effect.
    Impulse,
    /// Cast a card found in any player’s library without paying its mana cost.
    FoundSpell,
    /// Cast a spell from hand matching the counter target's card types.
    MatchingHand,
    /// A designated commander cast from its owner's command zone during resolution.
    Commander,
    /// Cast the revealed top card directly from the library.
    RevealedLibrary,
    /// Resolving permission to cast the targeted instant from its graveyard.
    TargetedGraveyard,
    /// CR 608.2g immediate cast executed by `StackOpKind::ImmediateCast`.
    ImmediateCast,
    /// CR 701.19 cast from own library while searching it (e.g. Panglacial Wurm).
    WhileSearchingLibrary,
}
/// One printed mode and its legal current target domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExileCastMode {
    pub multiple: Option<(usize, usize)>,
    pub index: u8,
    /// None means no target; Some(empty) means no legal target at present.
    pub targets: Option<Vec<TargetRef>>,
}
/// Mode-selection limits retained with a resolving cast offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExileCastModes {
    pub entwine_index: Option<u16>,
    pub entwine_price: Option<ManaCost>,
    pub minimum: u8,
    pub maximum: u8,
    pub allow_repeat: bool,
    pub modes: Vec<ExileCastMode>,
}
/// A nonmodal multiple-permanent target clause offered during an impulse cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExilePermanentTargets {
    pub minimum: usize,
    pub maximum: usize,
    pub targets: Vec<TargetRef>,
    pub division_total: Option<RulesInteger>,
}
/// An exact exiled card that its controller may cast while a trigger resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExileCastOffer {
    /// Whether the normal spell meets this permission and has legal targets.
    pub normal_available: bool,
    /// The independently evaluated Adventure spell, when castable.
    pub adventure: Option<Box<ExileCastOffer>>,
    /// Independently evaluated right half of a split card, if legal from this zone.
    pub split_right: Option<Box<ExileCastOffer>>,
    /// The ability granting this permission.
    pub ability: ExileCastAbility,
    /// The current incarnation in exile.
    pub spell: ObjectId,
    /// Printed madness mana cost when the card is offered for that alternative.
    pub madness_price: Option<ManaCost>,
    /// Effective base cost for an impulse/exile cast, after static cost adjustments.
    pub normal_price: Option<ManaCost>,
    /// Signed offset (`unclamped_generic - normal_price.generic`) capturing generic reductions
    /// clamped at `0` at `X = 0` plus Trinisphere bumps so linear X/twobrid/Entwine stays exact.
    pub generic_offset: RulesInteger,
    /// Active CR 601.2f minimum total mana cost (e.g. Trinisphere = 3), if any.
    pub minimum_total: Option<RulesInteger>,
    /// Signed offset (`unclamped_generic - alternative_price.generic`) for the alternative
    /// (Overload) cost at `X = 0` so Overload X scaling stays exact under reducers & Trinisphere.
    pub alternative_generic_offset: RulesInteger,
    /// Ordered alternative symbols included in the normal price.
    pub hybrid_symbols: Vec<crate::mana::HybridSymbol>,
    /// A multiple-permanent target clause, if present.
    pub permanent_targets: Option<ExilePermanentTargets>,
    /// Ordered legal target domains for independently targeted printed clauses.
    pub fixed_targets: Option<Vec<Vec<TargetRef>>>,
    /// Per-slot legal target domains for `BodyTarget::MultiTarget`.
    pub target_slots: Option<Vec<crate::targets::TargetSlotDomain>>,
    /// Mode choices, when this is a modal impulse cast.
    pub modes: Option<ExileCastModes>,
    /// Number of mana symbols paid per X. Other costs can also require announcing X.
    pub x_mana_symbols: u8,
    /// Whether this offer accepts an announced X.
    pub allows_x: bool,
    /// The current represented face offers an alternative cost.
    pub allows_alternative: bool,
    /// The alternative cost replaces the normal targeted body with a targetless body.
    pub alternative_targetless: bool,
    /// Printed alternative mana price, before reductions, when targetless.
    pub alternative_price: Option<ManaCost>,
    /// X multiplier of the offered overload price, independent of the base spell.
    pub alternative_x_mana_symbols: u8,
    /// None for a spell without targets. A targeted spell offers only legal current choices.
    pub targets: Option<Vec<TargetRef>>,
}
/// Cost and exit overrides carried by `StackOpKind::ImmediateCast` into `cast_in_context`.
#[derive(Debug, Clone)]
pub(super) struct ImmediateCastOverride {
    pub(super) without_paying_mana_cost: bool,
    pub(super) extra_mana_cost: Option<ManaCost>,
    pub(super) cost_reduction: Option<ManaCost>,
    pub(super) pay_life_equal_to_mv: bool,
    pub(super) pay_suspend_cost: bool,
    pub(super) exile_if_would_go_to_graveyard: bool,
    pub(super) bonus_max_modes: u8,
    pub(super) mode_slots: super::modes::AnnouncedSlots,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ResolvingCast<'a> {
    pub(super) parent: StackEntryId,
    pub(super) kind: ExileCastAbility,
    pub(super) mana_abilities: &'a [crate::mana::CastManaActivation],
    pub(super) immediate_override: Option<&'a ImmediateCastOverride>,
    /// CR 723.5: Optional decision-maker controlling the casting player (e.g. Opposition Agent).
    pub(super) chooser_override: Option<SeatId>,
}
impl EffectWindow {
    pub(super) fn activate_cast_mana(
        &mut self,
        cast: ResolvingCast<'_>,
        actor: SeatId,
        append: &mut RulesJournal,
    ) -> Result<Option<(usize, DamageJournal)>, EffectError> {
        for (index, activation) in cast.mana_abilities.iter().enumerate() {
            let (mut next, result, journal) = self
                .begin_mana_with_parent(
                    self.revision,
                    actor,
                    activation.source,
                    activation.ability,
                    Some(ManaParent::Casting(cast.parent)),
                    ManaActivationChoices {
                        payment: activation.payment.as_ref(),
                        bundle: activation.bundle.as_ref(),
                        cost_objects: Some(&activation.cost_objects),
                        recipient: activation.recipient,
                        restricted: Some(&activation.restricted_mana),
                    },
                )?
                .into_parts();
            append.append(journal);
            match (result, activation.color) {
                (ManaActivationResult::PendingRule { .. }, _) => {
                    *self = next;
                    return Ok(Some((index + 1, DamageJournal::default())));
                }
                (ManaActivationResult::Complete { .. }, None) => {}
                (ManaActivationResult::Pending { frame }, None)
                    if frame.chooser() != actor
                        || frame.source() != activation.source
                        || frame.ability() != activation.ability =>
                {
                    *self = next;
                    return Ok(Some((index + 1, DamageJournal::default())));
                }
                (ManaActivationResult::Pending { frame }, Some(color)) => {
                    if frame.source() != activation.source || frame.ability() != activation.ability
                    {
                        return Err(EffectError::WrongManaColorFrame);
                    }
                    let has_damage = matches!(&next.pending_work, Some(PendingWork::ManaColor(work)) if work.controller_damage.is_some());
                    if has_damage {
                        let (chosen, _, journal, produced) =
                            next.stage_mana_color_damage(next.revision, &frame, actor, color)?;
                        next = chosen;
                        append.append(produced);
                        *self = next;
                        return Ok(Some((index + 1, journal)));
                    }
                    let (chosen, _, journal) = next
                        .resume_mana_color(next.revision, &frame, actor, color)?
                        .into_parts();
                    next = chosen;
                    append.append(journal);
                    if next.pending_mana_color().is_some() {
                        *self = next;
                        return Ok(Some((index + 1, DamageJournal::default())));
                    }
                }
                _ => return Err(EffectError::WrongManaColorFrame),
            }
            *self = next;
        }
        Ok(None)
    }

    pub(super) fn finish_declined_madness(
        &mut self,
        cursor: &ResolutionCursor,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let StackKind::TriggeredAbility { source } = entry.kind() else {
            return Err(EffectError::InconsistentProgram);
        };
        let object = source.id();
        if !self
            .window
            .cards()
            .get(object)
            .is_some_and(|card| card.zone() == ObjectZone::Exile)
        {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let (window, exit) = self.window.resolution_move_with_exit(
            self.window.revision(),
            object,
            ObjectDestination::Graveyard,
        )?;
        self.window = window;
        self.emit_from(
            crate::occurrence::EventCause::Instruction {
                entry: cursor.entry,
                instruction: cursor.instruction,
            },
            &before,
            None,
            append,
            |previous, current, controllers| {
                Ok(vec![occurrence_flow::exit_occurrence_at(
                    previous,
                    current,
                    exit,
                    crate::occurrence::ZoneReason::MadnessDeclined,
                    controllers,
                )?])
            },
        )
    }

    pub(super) fn found_spell_selection(
        &self,
    ) -> Result<Option<ResolutionSelectionFrame>, EffectError> {
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let mut domain = Vec::new();
        for &spell in &cursor.found_spells {
            if self
                .exiled_cast_offer(&Instruction::StackOp(Box::new(
                    crate::toolbox::StackOpSpec::cast_found_spell(spell),
                )))?
                .is_some()
            {
                domain.push(spell);
            }
        }
        Ok((!domain.is_empty()).then(|| {
            ResolutionSelectionFrame::found_spell(
                self.revision,
                entry.id(),
                cursor.instruction,
                entry.controller(),
                domain,
            )
        }))
    }
    pub(super) fn resume_found_spell(
        &self,
        expected: u64,
        frame: &ResolutionSelectionFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if !matches!(
            self.current_instruction()?,
            Instruction::StackOp(spec)
                if matches!(spec.op, crate::toolbox::StackOpKind::ChooseFoundSpell)
        ) || self.found_spell_selection()?.as_ref() != Some(frame)
        {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::SelectResolution(selected) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        if selected.len() > 1
            || selected
                .first()
                .is_some_and(|id| !frame.domain().contains(id))
        {
            return Err(EffectError::IllegalTarget);
        }
        let mut next = self.clone();
        let cursor = next
            .resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?;
        if let Some(&spell) = selected.first() {
            cursor.found_spells.retain(|id| *id != spell);
            let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&frame.entry())
            else {
                return Err(EffectError::InconsistentProgram);
            };
            payload.snapshot_body_before_splice();
            payload.body.instructions[frame.instruction()] = Instruction::StackOp(Box::new(
                crate::toolbox::StackOpSpec::cast_found_spell(spell),
            ));
        } else {
            cursor.found_spells.clear();
            next.advance_instruction()?;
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
    pub(super) fn exiled_cast_offer(
        &self,
        instruction: &Instruction,
    ) -> Result<Option<ExileCastOffer>, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let caster = self.resolving_cast_actor(instruction)?;
        let source = match entry.kind() {
            StackKind::TriggeredAbility { source } => Some(source),
            _ => None,
        };
        let (ability, spell) = match instruction {
            Instruction::StackOp(spec) => match &spec.op {
                crate::toolbox::StackOpKind::CastDefeatedSiege => {
                    let Some(id) = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.impulse.exiled)
                    else {
                        return Ok(None);
                    };
                    (ExileCastAbility::Siege, id)
                }
                crate::toolbox::StackOpKind::Cascade => {
                    let Some(id) = self
                        .cascade_batch(entry.id())
                        .and_then(|batch| batch.candidate)
                    else {
                        return Ok(None);
                    };
                    (ExileCastAbility::Cascade, id)
                }
                crate::toolbox::StackOpKind::CastFoundSpell(object) => {
                    let card = self.window.cards().get(*object);
                    let ability = if card
                        .is_some_and(|card| self.commander_in_command(card, caster).is_some())
                    {
                        ExileCastAbility::Commander
                    } else if card.is_some_and(|card| card.zone() == ObjectZone::Hand(caster)) {
                        ExileCastAbility::MatchingHand
                    } else {
                        ExileCastAbility::FoundSpell
                    };
                    (ability, *object)
                }
                crate::toolbox::StackOpKind::MiracleCast(object) => {
                    (ExileCastAbility::Miracle, *object)
                }
                crate::toolbox::StackOpKind::ReboundCast(object) => {
                    (ExileCastAbility::Rebound, *object)
                }
                crate::toolbox::StackOpKind::MadnessCast => (
                    ExileCastAbility::Madness,
                    source.ok_or(EffectError::InconsistentProgram)?.id(),
                ),
                _ => return Err(EffectError::InconsistentProgram),
            },
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                        crate::program::CounterKeyword::SuspendLastCounter
                    )
                ) =>
            {
                (
                    ExileCastAbility::Suspend,
                    source.ok_or(EffectError::InconsistentProgram)?.id(),
                )
            }
            _ => return Err(EffectError::InconsistentProgram),
        };
        let Some(card) = self.window.cards().get(spell).filter(|c| {
            if ability == ExileCastAbility::Commander {
                self.commander_in_command(c, caster).is_some()
            } else if ability == ExileCastAbility::Miracle {
                c.zone() == ObjectZone::Hand(c.owner())
            } else if ability == ExileCastAbility::MatchingHand {
                c.zone() == ObjectZone::Hand(caster)
            } else if ability == ExileCastAbility::TargetedGraveyard {
                c.zone() == ObjectZone::Graveyard(caster)
            } else if ability == ExileCastAbility::RevealedLibrary {
                c.zone() == ObjectZone::Library(caster)
                    && self.window.cards().library(caster).first() == Some(&spell)
            } else {
                c.zone() == ObjectZone::Exile
            }
        }) else {
            return Ok(None);
        };
        if ability == ExileCastAbility::Siege {
            if self
                .copiable_program(spell)
                .is_none_or(|front| front.siege_back.is_none())
            {
                return Ok(None);
            }
            let mut prospective = self.clone();
            prospective.window.select_siege_back(spell)?;
            let face = prospective
                .window
                .cards()
                .get(spell)
                .ok_or(EffectError::InconsistentProgram)?;
            return prospective.cast_offer_for_face(ability, caster, face, entry.id());
        }
        if let Some(split) = self
            .copiable_program(spell)
            .and_then(|program| program.split.as_ref())
        {
            use crate::program::SplitHalf;
            let for_half = |half| -> Result<_, EffectError> {
                let mut prospective = self.clone();
                prospective.window.select_split_half(spell, half)?;
                let face = prospective
                    .window
                    .cards()
                    .get(spell)
                    .ok_or(EffectError::InconsistentProgram)?;
                prospective.cast_offer_for_face(ability, caster, face, entry.id())
            };
            let left = for_half(SplitHalf::Left)?;
            let right = if split.aftermath && !matches!(card.zone(), ObjectZone::Graveyard(_)) {
                None
            } else {
                for_half(SplitHalf::Right)?
            };
            return Ok(match (left, right) {
                (left, None) => left,
                (left, Some(right)) => {
                    let mut combined = left.unwrap_or_else(|| ExileCastOffer {
                        normal_available: false,
                        ..right.clone()
                    });
                    combined.split_right = Some(Box::new(right));
                    Some(combined)
                }
            });
        }
        let normal = self.cast_offer_for_face(ability, caster, card, entry.id())?;
        if self
            .copiable_program(spell)
            .is_none_or(|program| program.adventure.is_none())
        {
            return Ok(normal);
        }
        // A proposed Adventurer spell has only the characteristics of its chosen face.
        let mut prospective = self.clone();
        prospective.window.preview_adventure(spell)?;
        let alternate = prospective
            .window
            .cards()
            .get(spell)
            .ok_or(EffectError::InconsistentProgram)?;
        let adventure = prospective.cast_offer_for_face(ability, caster, alternate, entry.id())?;
        match (normal, adventure) {
            (normal, None) => Ok(normal),
            (normal, Some(adventure)) => {
                let mut combined = normal.unwrap_or_else(|| ExileCastOffer {
                    normal_available: false,
                    ..adventure.clone()
                });
                combined.adventure = Some(Box::new(adventure));
                Ok(Some(combined))
            }
        }
    }

    fn cast_offer_for_face(
        &self,
        ability: ExileCastAbility,
        caster: SeatId,
        card: &GameObject,
        entry: StackEntryId,
    ) -> Result<Option<ExileCastOffer>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let prospective = evaluated
            .get(card.id())
            .ok_or(EffectError::InconsistentProgram)?;
        let program = self
            .copiable_program(card.id())
            .ok_or(EffectError::InconsistentProgram)?;
        let aura_or_equipment = (matches!(
            program.permanent().and_then(|p| p.attachment.as_ref()),
            Some(crate::attachment::AttachmentKind::Aura(_))
        ) && prospective.has_type(CardType::Enchantment))
            || (prospective.has_type(CardType::Artifact)
                && program.permanent().and_then(|p| p.attachment.as_ref())
                    == Some(&crate::attachment::AttachmentKind::Equipment));
        let cast_program = if card.face_down().is_some() {
            None
        } else {
            Some(program)
        };
        match self.check_spell_cast_prohibitions(
            card.id(),
            card,
            caster,
            program,
            cast_program,
            prospective,
            aura_or_equipment,
            &evaluated,
            None,
        ) {
            Ok(()) => {}
            Err(
                EffectError::CastingFromZoneProhibited
                | EffectError::SplitSecond
                | EffectError::OpponentActionProhibited
                | EffectError::SpellCastLimitReached
                | EffectError::LegendarySpellPrerequisite
                | EffectError::ChosenNameProhibitsCasting,
            ) => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
        if ability == ExileCastAbility::MatchingHand
            && self.resolution_cursor().is_none_or(|cursor| {
                cursor
                    .results
                    .counter_target_types
                    .is_disjoint(&program.card_types)
            })
        {
            return Ok(None);
        }
        if ability == ExileCastAbility::Cascade
            && self
                .cascade_batch(entry)
                .is_none_or(|batch| !batch.allows_result(card.id(), &program.mana_value()))
        {
            return Ok(None);
        }
        if program.cast_during_own_combat
            && (!self.is_active_seat(caster)
                || self
                    .current_step
                    .is_none_or(|s| s.phase() != crate::turn::Phase::Combat))
        {
            return Ok(None);
        }
        if let Some(timing) = &program.cast_timing
            && !self.cast_timing_satisfied(timing, card.id(), caster, None)?
        {
            return Ok(None);
        }
        if matches!(
            &program.kind,
            ProgramKind::Spell(spell)
                if matches!(
                    spell.body.instructions.as_slice(),
                    [Instruction::ZoneOp(spec)]
                        if matches!(
                            spec.destination,
                            crate::toolbox::ZoneDest::Delayed(
                                crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures
                            )
                        )
                )
        ) && (!self
            .opponents_of(caster)?
            .iter()
            .any(|s| self.is_active_seat(*s))
            || self
                .current_step
                .is_none_or(|step| step.phase() != crate::turn::Phase::Combat))
        {
            return Ok(None);
        }
        let full_announcement = matches!(
            ability,
            ExileCastAbility::Miracle
                | ExileCastAbility::Impulse
                | ExileCastAbility::RevealedLibrary
                | ExileCastAbility::Commander
                | ExileCastAbility::FoundSpell
                | ExileCastAbility::MatchingHand
                | ExileCastAbility::Siege
                | ExileCastAbility::TargetedGraveyard
        );
        if full_announcement && program.has_type(CardType::Land) {
            return Ok(None);
        }
        let normal_price = if ability == ExileCastAbility::Commander {
            let tax = card
                .card_id()
                .and_then(|id| self.commander_record(id))
                .ok_or(EffectError::InconsistentProgram)?
                .command_zone_casts()
                .times(&2.into());
            Some(ManaCost::generic(tax))
        } else if ability == ExileCastAbility::Miracle {
            let ev = self.evaluated_characteristics()?;
            Some(
                self.miracle_cost_for_card(card.owner(), card.id(), &ev)
                    .ok_or(EffectError::InconsistentProgram)?,
            )
        } else if matches!(
            ability,
            ExileCastAbility::Siege
                | ExileCastAbility::TargetedGraveyard
                | ExileCastAbility::FoundSpell
                | ExileCastAbility::MatchingHand
                | ExileCastAbility::RevealedLibrary
        ) {
            Some(ManaCost::free())
        } else if ability == ExileCastAbility::Impulse {
            match &program.kind {
                ProgramKind::Spell(spell) => Some(spell.cost.clone()),
                ProgramKind::Permanent(permanent) => permanent.casting_cost.clone(),
            }
        } else {
            None
        };
        if ability == ExileCastAbility::Impulse && normal_price.is_none() {
            return Ok(None);
        }
        let modes = if full_announcement {
            if let ProgramKind::Spell(spell) = &program.kind
                && let Some(spec) = &spell.modes
            {
                let source = self
                    .rules_snapshot(None)?
                    .view()
                    .appearance(card.id())
                    .ok_or(EffectError::InconsistentProgram)?;
                let mut modes = Vec::new();
                for (index, body) in std::iter::once(&spell.body)
                    .chain(spec.additional.iter())
                    .enumerate()
                {
                    let targets = if *body.target == BodyTarget::None {
                        None
                    } else {
                        Some(self.trigger_target_domain(body, caster, Some(&source))?)
                    };
                    let multiple = body
                        .permanent_target_bounds()
                        .map(|(min, max)| (min, max.min(targets.as_ref().map_or(0, Vec::len))));
                    modes.push(ExileCastMode {
                        multiple,
                        index: u8::try_from(index).map_err(|_| EffectError::InconsistentProgram)?,
                        targets,
                    });
                }
                let (entwine_index, entwine_price) = program
                    .additional_cast_costs
                    .iter()
                    .enumerate()
                    .find_map(|(index, cost)| match cost {
                        crate::program::AdditionalCastCost::Entwine(price) => {
                            Some((index, price.clone()))
                        }
                        _ => None,
                    })
                    .map(|(index, price)| {
                        Ok::<_, EffectError>((
                            u16::try_from(index).map_err(|_| EffectError::InconsistentProgram)?,
                            price,
                        ))
                    })
                    .transpose()?
                    .map_or((None, None), |(index, price)| (Some(index), Some(price)));
                Some(ExileCastModes {
                    entwine_index,
                    entwine_price,
                    minimum: spec.minimum,
                    maximum: spec.maximum,
                    allow_repeat: spec.allow_repeat,
                    modes,
                })
            } else {
                None
            }
        } else {
            None
        };
        let permanent_targets = if ability != ExileCastAbility::Impulse
            && matches!(
                &program.kind,
                ProgramKind::Spell(spell)
                    if matches!(
                        spell.body.instructions.as_slice(),
                        [Instruction::ZoneOp(spec)]
                            if matches!(
                                spec.destination,
                                crate::toolbox::ZoneDest::Delayed(
                                    crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures
                                )
                            )
                    ) || spell.body.has_x_target_count()
                        || spell.body.has_up_to_x_target_count()
            ) {
            // Without paying its mana cost X must be zero, so the spell has no targets.
            Some(ExilePermanentTargets {
                minimum: 0,
                maximum: 0,
                targets: vec![],
                division_total: None,
            })
        } else if full_announcement {
            if let ProgramKind::Spell(spell) = &program.kind
                && spell.modes.is_none()
                && let Some((minimum, maximum)) = spell.body.permanent_target_bounds()
            {
                let source = self
                    .rules_snapshot(None)?
                    .view()
                    .appearance(card.id())
                    .ok_or(EffectError::InconsistentProgram)?;
                let targets = self.trigger_target_domain(&spell.body, caster, Some(&source))?;
                let maximum = maximum.min(targets.len());
                Some(ExilePermanentTargets {
                    minimum,
                    maximum,
                    targets,
                    division_total: spell.body.target_division_total(),
                })
            } else {
                None
            }
        } else {
            None
        };
        let fixed_targets = if full_announcement {
            if let ProgramKind::Spell(spell) = &program.kind {
                let clauses = spell
                    .body
                    .instructions
                    .iter()
                    .filter_map(|op| match op {
                        Instruction::FixedTargetClause(body) => Some(body.as_ref()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if clauses.is_empty() {
                    None
                } else {
                    let source = self
                        .rules_snapshot(None)?
                        .view()
                        .appearance(card.id())
                        .ok_or(EffectError::InconsistentProgram)?;
                    Some(
                        clauses
                            .into_iter()
                            .map(|body| self.trigger_target_domain(body, caster, Some(&source)))
                            .collect::<Result<Vec<_>, _>>()?,
                    )
                }
            } else {
                None
            }
        } else {
            None
        };
        if matches!(
            ability,
            ExileCastAbility::Miracle
                | ExileCastAbility::Commander
                | ExileCastAbility::Siege
                | ExileCastAbility::TargetedGraveyard
                | ExileCastAbility::FoundSpell
                | ExileCastAbility::MatchingHand
                | ExileCastAbility::RevealedLibrary
        ) {
            let legal_modes = modes.as_ref().is_none_or(|spec| {
                let available = spec
                    .modes
                    .iter()
                    .filter(|mode| match mode.multiple {
                        Some((minimum, maximum)) => minimum <= maximum,
                        None => mode
                            .targets
                            .as_ref()
                            .is_none_or(|targets| !targets.is_empty()),
                    })
                    .count();
                if spec.allow_repeat && available > 0 {
                    true
                } else {
                    available >= usize::from(spec.minimum)
                }
            });
            if !legal_modes
                || permanent_targets
                    .as_ref()
                    .is_some_and(|spec| spec.minimum > spec.maximum)
                || fixed_targets
                    .as_ref()
                    .is_some_and(|clauses| clauses.iter().any(Vec::is_empty))
            {
                return Ok(None);
            }
        }
        let overload = match &program.conditional_cost {
            Some(crate::program::ConditionalCastCost::Overload {
                mana, x_symbols, ..
            }) if ability == ExileCastAbility::Impulse => Some((mana, *x_symbols)),
            _ => None,
        };
        let alternative_targetless = overload.is_some();
        let target = match &program.kind {
            ProgramKind::Spell(spell) => spell.body.target.as_ref().clone(),
            ProgramKind::Permanent(p) => match &p.attachment {
                Some(crate::attachment::AttachmentKind::Aura(quality)) => quality.target(),
                _ => BodyTarget::None,
            },
        };
        let target_slots = if modes.is_none()
            && permanent_targets.is_none()
            && let BodyTarget::MultiTarget(multi_spec) = &target
        {
            let current_spell = evaluated
                .get(card.id())
                .ok_or(EffectError::InconsistentProgram)?;
            let protection =
                protection::ProtectionSource::from(current_spell).with_controller(caster);
            let source_ctx = TargetSourceContext {
                id: Some(card.id()),
                names: Some(&current_spell.current_names),
                related_player: None,
            };
            let empty_kicker_counts = BTreeMap::new();
            let domains = self.multi_target_slot_domains(
                multi_spec,
                caster,
                source_ctx,
                &protection,
                None,
                0,
                &empty_kicker_counts,
                &evaluated,
                None,
            )?;
            if domains.is_none() && !alternative_targetless {
                return Ok(None);
            }
            domains
        } else {
            None
        };
        let targets = if modes.is_some()
            || permanent_targets.is_some()
            || target_slots.is_some()
            || target == BodyTarget::None
        {
            None
        } else {
            let source = self
                .rules_snapshot(None)?
                .view()
                .appearance(card.id())
                .ok_or(EffectError::InconsistentProgram)?;
            let body = match &program.kind {
                ProgramKind::Spell(spell) => spell.body.clone(),
                _ => ExecutableBody::new(target, vec![]),
            };
            let mut options = self.trigger_target_domain(&body, caster, Some(&source))?;
            if let Some(crate::attachment::AttachmentKind::Aura(quality)) =
                program.permanent().and_then(|p| p.attachment.as_ref())
            {
                options.retain(|&t| self.aura_target_legal(**quality, t, caster, &evaluated));
            }
            if options.is_empty() && !alternative_targetless {
                return Ok(None);
            }
            Some(options)
        };
        let x_mana_symbols = match ability {
            ExileCastAbility::Miracle => program.miracle.as_ref().map_or(0, |p| p.x_symbols),
            ExileCastAbility::Madness => program.madness.as_ref().map_or(0, |p| p.x_symbols),
            ExileCastAbility::Impulse => program.x_mana_symbols,
            _ => 0,
        };
        let allows_x = x_mana_symbols != 0
            || overload.is_some_and(|(_, count)| count != 0)
            || (ability == ExileCastAbility::Madness
                && program.madness.as_ref().is_some_and(|price| {
                    price
                        .extra_costs
                        .iter()
                        .any(crate::activated::ExtraActivationCost::uses_chosen_x)
                }))
            || program.x_mana_symbols == 0
                && (program
                    .additional_life_cost
                    .as_ref()
                    .is_some_and(crate::program::ValueExpr::is_chosen_x)
                    || program.additional_cast_costs.iter().any(|cost| {
                        matches!(cost, crate::program::AdditionalCastCost::KickerX(_))
                    }));
        let sample_target = targets.as_ref().and_then(|v| v.first().copied());
        let sample_payment = crate::mana::CastingPayment {
            chosen_x: allows_x.then_some(0.into()),
            fixed_targets: fixed_targets
                .as_ref()
                .map(|slots| {
                    slots
                        .iter()
                        .filter_map(|slot| slot.first().copied())
                        .collect()
                })
                .unwrap_or_default(),
            permanent_targets: permanent_targets
                .as_ref()
                .map(|spec| spec.targets.iter().take(spec.minimum).copied().collect())
                .unwrap_or_default(),
            slot_targets: target_slots
                .as_ref()
                .map(|slots| {
                    slots
                        .iter()
                        .map(|slot| slot.targets.iter().take(slot.minimum).copied().collect())
                        .collect()
                })
                .unwrap_or_default(),
            modes: modes
                .as_ref()
                .map(|spec| {
                    spec.modes
                        .iter()
                        .filter(|m| m.targets.as_ref().is_none_or(|t| !t.is_empty()))
                        .take(usize::from(spec.minimum))
                        .map(|m| crate::mana::CastMode {
                            mode: m.index,
                            target: m
                                .targets
                                .as_ref()
                                .filter(|_| m.multiple.is_none())
                                .and_then(|t| t.first().copied()),
                            targets: m
                                .multiple
                                .map(|(min, _)| {
                                    m.targets
                                        .as_deref()
                                        .unwrap_or(&[])
                                        .iter()
                                        .take(min)
                                        .copied()
                                        .collect()
                                })
                                .unwrap_or_default(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            ..crate::mana::CastingPayment::default()
        };
        let mut generic_offset: RulesInteger = 0.into();
        let mut minimum_total: Option<RulesInteger> = None;
        let projects_as_impulse = matches!(
            ability,
            ExileCastAbility::Impulse
                | ExileCastAbility::Miracle
                | ExileCastAbility::RevealedLibrary
                | ExileCastAbility::TargetedGraveyard
                | ExileCastAbility::Commander
                | ExileCastAbility::Siege
                | ExileCastAbility::FoundSpell
                | ExileCastAbility::MatchingHand
        );
        let normal_price = if projects_as_impulse {
            normal_price.map(|raw| {
                if let Some((quoted, offset, min_total)) = self.quote_exile_cast_mana_cost(
                    entry,
                    caster,
                    card.id(),
                    ability,
                    sample_target,
                    sample_payment.clone(),
                ) {
                    generic_offset = offset;
                    minimum_total = min_total;
                    quoted
                } else {
                    raw
                }
            })
        } else {
            normal_price
        };
        let madness_price = if ability == ExileCastAbility::Madness {
            let raw = program
                .madness
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?
                .mana
                .clone();
            Some(
                if let Some((quoted, offset, min_total)) = self.quote_exile_cast_mana_cost(
                    entry,
                    caster,
                    card.id(),
                    ability,
                    sample_target,
                    sample_payment.clone(),
                ) {
                    generic_offset = offset;
                    minimum_total = min_total;
                    quoted
                } else {
                    raw
                },
            )
        } else {
            None
        };
        let mut alternative_generic_offset = RulesInteger::from(0);
        let alternative_price = overload.map(|(price, _)| {
            let mut alt_payment = sample_payment.clone();
            alt_payment.use_alternative = true;
            if alternative_targetless {
                alt_payment.permanent_targets.clear();
                alt_payment.fixed_targets.clear();
                alt_payment.slot_targets.clear();
            }
            if let Some((quoted, alt_off, alt_min)) = self.quote_exile_cast_mana_cost(
                entry,
                caster,
                card.id(),
                ability,
                if alternative_targetless {
                    None
                } else {
                    sample_target
                },
                alt_payment,
            ) {
                alternative_generic_offset = alt_off;
                if minimum_total.is_none() {
                    minimum_total = alt_min;
                }
                quoted
            } else {
                price.clone()
            }
        });
        Ok(Some(ExileCastOffer {
            normal_available: true,
            adventure: None,
            split_right: None,
            ability,
            spell: card.id(),
            madness_price,
            hybrid_symbols: if ability == ExileCastAbility::Impulse {
                program.hybrid_symbols.clone()
            } else {
                Vec::new()
            },
            normal_price,
            generic_offset,
            minimum_total,
            alternative_generic_offset,
            x_mana_symbols,
            allows_x,
            allows_alternative: ability == ExileCastAbility::Impulse
                && program.conditional_cost.is_some(),
            alternative_targetless,
            alternative_price,
            alternative_x_mana_symbols: overload.map_or(0, |(_, count)| count),
            modes,
            permanent_targets,
            fixed_targets,
            target_slots,
            targets,
        }))
    }
}
