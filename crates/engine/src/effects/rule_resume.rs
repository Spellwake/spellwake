//! Resuming pending rule decisions across casting, combat, and resolution.
use super::*;

impl EffectWindow {
    /// Resume the exact current owned rules process. A calendar is borrowed only
    /// from the native root; player replies supply no work-completion authority.
    #[inline(never)]
    pub fn resume_rule(
        &self,
        expected: u64,
        frame: &EffectDecision,
        actor: SeatId,
        reply: DecisionReply,
        turn: Option<&TurnScheduler>,
    ) -> Result<RuleProgress, EffectError> {
        match frame {
            EffectDecision::ManaColor(_) => Err(EffectError::WrongDecisionKind),
            EffectDecision::EntryChoice(frame)
                if self
                    .resolution_cursor()
                    .is_some_and(|cursor| cursor.revealed_piles.is_some()) =>
            {
                self.resume_pile_entry(expected, frame, actor, reply)
            }
            EffectDecision::ResolutionSelect(frame)
                if frame.operation() == ResolutionSelectionKind::FoundSpellToCast =>
            {
                self.resume_found_spell(expected, frame, actor, reply)
            }
            EffectDecision::ResolutionSelect(frame)
                if matches!(
                    frame.operation(),
                    ResolutionSelectionKind::EquipmentToToken
                        | ResolutionSelectionKind::TokenReceivingEquipment
                ) =>
            {
                self.resume_token_equipment(expected, frame, actor, reply)
            }
            EffectDecision::ResolutionSelect(frame)
                if frame.operation() == ResolutionSelectionKind::Soulbond =>
            {
                self.resume_soulbond(expected, frame, actor, reply)
            }
            EffectDecision::ResolutionSelect(frame)
                if matches!(
                    frame.operation(),
                    ResolutionSelectionKind::HandToBattlefield
                ) =>
            {
                self.resume_hand_entry(expected, frame, actor, reply)
            }
            EffectDecision::Mutation(frame) => self.resume_mutation(expected, frame, actor, reply),
            EffectDecision::RevealedPiles(frame)
                if matches!(self.pending_work, Some(PendingWork::Damage(_))) =>
            {
                self.resume_damage_graveyard_order(expected, frame, actor, reply)
            }
            EffectDecision::RevealedPiles(frame) => {
                self.resume_pile_choice(expected, frame, actor, reply)
            }
            EffectDecision::ZoneReplacement(frame)
                if matches!(self.pending_work, Some(PendingWork::Damage(_))) =>
            {
                self.resume_damage_zone_followup(expected, frame, actor, reply)
            }
            EffectDecision::ZoneReplacement(frame)
                if self
                    .resolution_cursor()
                    .is_some_and(|cursor| cursor.revealed_piles.is_some()) =>
            {
                self.resume_pile_replacement(expected, frame, actor, reply)
            }
            EffectDecision::ZoneReplacement(frame)
                if self.resolution_cursor().is_some_and(|cursor| {
                    cursor
                        .pending_zone_op_batch
                        .as_ref()
                        .is_some_and(|pending| pending.awaiting_confirm_optional.is_none())
                }) =>
            {
                self.resume_zone_op_replacement(expected, frame, actor, reply)
            }
            EffectDecision::MyriadDefender(frame) => {
                let DecisionReply::MyriadDefender(defender) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                self.resume_myriad(expected, frame, actor, defender)
            }
            EffectDecision::ReselectAttackDefender(bound) => {
                let DecisionReply::ReselectAttackDefender(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                self.resume_attack_defender(expected, bound, actor, choice)
            }
            actual @ (EffectDecision::DrawReplacement(_)
            | EffectDecision::ZoneReplacement(_)
            | EffectDecision::OptionalEffect(_))
                if self.draw_decision().as_ref() == Some(actual) =>
            {
                let mut next = self.clone();
                next.accept_draw_decision(expected, actual, actor, reply)?;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::DrawReplacement(_) => Err(EffectError::WrongResolutionFrame),
            EffectDecision::OpponentChoice(bound) => {
                let revision = self.next_revision(expected)?;
                let DecisionReply::OpponentChoice(player) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if actor != bound.chooser || actor != entry.controller() {
                    return Err(EffectError::WrongChooser);
                }
                let current_instruction = self.current_instruction()?;
                if bound.revision != self.revision
                    || bound.entry != entry.id()
                    || bound.instruction != cursor.instruction
                    || cursor.chosen_opponent.is_some()
                    || !(matches!(
                        current_instruction,
                        Instruction::PromptChoice(spec)
                            if matches!(
                                spec.domain,
                                crate::toolbox::PromptDomain::Players { .. }
                            )
                    ) || matches!(current_instruction, Instruction::MutatePlayer(_)))
                    || self.opponents_of(actor)? != bound.opponents
                    || !bound.opponents.contains(&player)
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                let mut next = self.clone();
                next.revision = revision;
                next.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_opponent = Some(player);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::DamageSourceChoice(bound) => {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ChooseDamageSource(source) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if bound.revision != expected
                    || bound.chooser != actor
                    || entry.controller() != actor
                    || bound.entry != cursor.entry
                    || bound.instruction != cursor.instruction
                    || cursor.chosen_damage_source.is_some()
                    || !bound.sources.contains(&source)
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                let mut next = self.clone();
                next.revision = revision;
                next.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_damage_source = Some(source);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ResolutionManaColor(bound) => {
                let revision = self.next_revision(expected)?;
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let actual = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let current = self.current_instruction()?;
                let expected_chooser = match current {
                    Instruction::MutatePlayer(spec)
                        if matches!(spec.op, crate::toolbox::PlayerMutation::AddMana(_)) =>
                    {
                        if let Some(player) = spec.resolving_player() {
                            self.resolving_player_identity_at(player, Some(cursor))?
                        } else {
                            actual.controller()
                        }
                    }
                    _ => actual.controller(),
                };
                if bound.revision != self.revision
                    || bound.entry != cursor.entry
                    || bound.instruction != cursor.instruction
                    || bound.chooser != actor
                    || expected_chooser != actor
                    || cursor.chosen_effect_color.is_some()
                    || cursor.chosen_mana_split.is_some()
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                let mut next = self.clone();
                next.revision = revision;
                let cursor = next
                    .resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let effective_mana_yield = match current {
                    Instruction::MutatePlayer(spec) => match &spec.op {
                        crate::toolbox::PlayerMutation::AddMana(yield_kind) => match yield_kind {
                            crate::program::EffectManaYield::RetainedUntilCleanup(inner) => {
                                Some(inner.as_ref())
                            }
                            inner => Some(inner),
                        },
                        _ => None,
                    },
                    _ => None,
                };
                match (current, effective_mana_yield, reply) {
                    (
                        _,
                        Some(crate::program::EffectManaYield::Split {
                            first,
                            second,
                            amount,
                        }),
                        DecisionReply::SplitMana(portion),
                    ) => {
                        let total = self.resolve_value_expr(actual.controller(), amount)?;
                        if !total.is_positive()
                            || portion < 0.into()
                            || portion > total
                            || bound.split() != Some((*first, *second, &total))
                        {
                            return Err(EffectError::WrongResolutionFrame);
                        }
                        cursor.chosen_mana_split = Some(portion);
                    }
                    (
                        _,
                        Some(crate::program::EffectManaYield::AnyCombination {
                            colors,
                            amount,
                            ..
                        }),
                        DecisionReply::SplitMana(portion),
                    ) if colors.len() == 2 => {
                        let mut iter = colors.iter().copied();
                        let (Some(first), Some(second)) = (iter.next(), iter.next()) else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let total = self.resolve_value_expr(actual.controller(), amount)?;
                        if !total.is_positive()
                            || portion < 0.into()
                            || portion > total
                            || bound.split() != Some((first, second, &total))
                        {
                            return Err(EffectError::WrongResolutionFrame);
                        }
                        cursor.chosen_mana_split = Some(portion);
                    }
                    (instruction, effective_mana_yield, DecisionReply::ManaColor(color)) => {
                        if bound.split().is_some()
                            || !bound.colors.contains(&color)
                            || !match (instruction, effective_mana_yield) {
                                (
                                    _,
                                    Some(
                                        crate::program::EffectManaYield::RestrictedChoice {
                                            colors,
                                            ..
                                        }
                                        | crate::program::EffectManaYield::Choice { colors, .. },
                                    ),
                                ) => colors == &bound.colors,
                                (
                                    _,
                                    Some(
                                        crate::program::EffectManaYield::LandProducible { .. }
                                        | crate::program::EffectManaYield::CommanderIdentity {
                                            ..
                                        }
                                        | crate::program::EffectManaYield::DraftColorsForCardsNamed {
                                            ..
                                        }
                                        | crate::program::EffectManaYield::SourceCircledColors {
                                            ..
                                        }
                                        | crate::program::EffectManaYield::DistinctColors { .. }
                                        | crate::program::EffectManaYield::DistinctColorsEach {
                                            ..
                                        }
                                        | crate::program::EffectManaYield::AnyCombinationOfLastMovedColors {
                                            ..
                                        }
                                        | crate::program::EffectManaYield::FilterProducible {
                                            ..
                                        }
                                        | crate::program::EffectManaYield::ColorAmong { .. }
                                        | crate::program::EffectManaYield::TriggerProducedMana {
                                            ..
                                        },
                                    ),
                                ) => !bound.colors.is_empty(),
                                (Instruction::ApplyContinuous(spec), _)
                                    if matches!(
                                        &spec.payload,
                                        crate::toolbox::ContinuousPayload::ChosenColorProtection { .. }
                                    ) =>
                                {
                                    bound.colors == mana_domains::colored_mana()
                                }
                                (Instruction::ApplyContinuous(spec), _)
                                    if matches!(
                                        &spec.payload,
                                        crate::toolbox::ContinuousPayload::PreventDamage(prev)
                                            if matches!(
                                                prev.source,
                                                crate::damage::PreventionSourceSpec::ChosenColor
                                            )
                                    ) =>
                                {
                                    bound.colors == mana_domains::colored_mana()
                                }
                                _ => false,
                            }
                        {
                            return Err(EffectError::WrongResolutionFrame);
                        }
                        cursor.chosen_effect_color = Some(color);
                    }
                    _ => return Err(EffectError::WrongDecisionKind),
                }
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::PromptChoice(bound)
                if self.pending_mana_conversion_decision().as_ref() == Some(frame) =>
            {
                self.resume_mana_conversion(expected, bound, actor, reply)
            }
            EffectDecision::PromptChoice(bound)
                if self.pending_life_replacement_decision().as_ref() == Some(frame) =>
            {
                self.resume_life_replacement_order(expected, bound, actor, reply)
            }
            EffectDecision::PromptChoice(bound)
                if self.pending_token_replacement_decision().as_ref() == Some(frame) =>
            {
                self.resume_token_replacement_order(expected, bound, actor, reply)
            }
            EffectDecision::PromptChoice(bound)
                if matches!(self.pending_work, Some(PendingWork::AsEntersBody(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::PromptChoice(prompt_reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let Some(PendingWork::AsEntersBody(work)) = &self.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                if bound.revision != self.revision
                    || bound.entry != work.entry_id()
                    || bound.chooser != actor
                    || work.pending_prompt.as_ref() != Some(bound)
                    || work.pending_reply.is_some()
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                crate::toolbox::validate_prompt_reply(bound, &prompt_reply)?;
                let mut next = self.clone();
                next.revision = revision;
                let Some(PendingWork::AsEntersBody(next_work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                next_work.pending_prompt = None;
                next_work.pending_reply = Some(prompt_reply);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::PromptChoice(bound)
                if self
                    .resolution_cursor()
                    .and_then(|c| c.pending_active_player_choice.as_ref())
                    == Some(bound) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::PromptChoice(prompt_reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if bound.revision != self.revision
                    || bound.entry != cursor.entry
                    || bound.instruction != cursor.instruction
                    || bound.chooser != actor
                    || cursor.chosen_active_player.is_some()
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                crate::toolbox::validate_prompt_reply(bound, &prompt_reply)?;
                let crate::toolbox::PromptChoiceReply::Players(seats) = prompt_reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let Some(&seat) = seats.first() else {
                    return Err(EffectError::IllegalTarget);
                };
                let mut next = self.clone();
                next.revision = revision;
                let next_cursor = next
                    .resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                next_cursor.pending_active_player_choice = None;
                next_cursor.chosen_active_player = Some(seat);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::PromptChoice(bound)
                if self
                    .resolution_cursor()
                    .and_then(|c| c.pending_defending_player_choice.as_ref())
                    == Some(bound) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::PromptChoice(prompt_reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if bound.revision != self.revision
                    || bound.entry != cursor.entry
                    || bound.instruction != cursor.instruction
                    || bound.chooser != actor
                    || cursor.chosen_defending_player.is_some()
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                crate::toolbox::validate_prompt_reply(bound, &prompt_reply)?;
                let crate::toolbox::PromptChoiceReply::Players(seats) = prompt_reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let Some(&seat) = seats.first() else {
                    return Err(EffectError::IllegalTarget);
                };
                let mut next = self.clone();
                next.revision = revision;
                let next_cursor = next
                    .resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                next_cursor.pending_defending_player_choice = None;
                next_cursor.chosen_defending_player = Some(seat);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::PromptChoice(bound) => {
                let revision = self.next_revision(expected)?;
                let DecisionReply::PromptChoice(prompt_reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if bound.revision != self.revision
                    || bound.entry != cursor.entry
                    || bound.instruction != cursor.instruction
                    || bound.chooser != actor
                    || cursor.pending_prompt_frame.as_ref() != Some(bound)
                    || cursor.pending_prompt_reply.is_some()
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                crate::toolbox::validate_prompt_reply(bound, &prompt_reply)?;
                let mut next = self.clone();
                next.revision = revision;
                let next_cursor = next
                    .resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                next_cursor.pending_prompt_frame = None;
                next_cursor.results.immediate_cast_offer = None;
                next_cursor.pending_prompt_reply = Some(prompt_reply);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::OptionIndex(bound) => {
                let revision = self.next_revision(expected)?;
                let DecisionReply::OptionIndex(chosen) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if bound.revision != self.revision
                    || bound.origin
                        != (OptionOrigin::Resolution {
                            entry: cursor.entry,
                            instruction: cursor.instruction,
                        })
                    || bound.chooser != actor
                    || chosen >= bound.count
                    || cursor.chosen_option_index.is_some()
                {
                    return Err(EffectError::WrongResolutionFrame);
                }
                let mut next = self.clone();
                next.revision = revision;
                next.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_option_index = Some(chosen);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }

            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::TokenEntry(_))) =>
            {
                self.resume_token_copy(expected, bound, actor, reply)
            }
            EffectDecision::ZoneReplacement(bound) if matches!(&self.pending_work, Some(PendingWork::ManaSacrifice(work)) if work.batch.is_some()) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::ManaSacrifice(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongPhase);
                };
                work.batch.as_mut().ok_or(EffectError::WrongPhase)?.accept(
                    self.revision,
                    bound,
                    actor,
                    reply,
                )?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::PermanentEntry(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::PermanentEntry(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_permanent_entry()
            }
            EffectDecision::ZoneReplacement(bound) if self.cast_cost_replacement.is_some() => {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let mut work = next
                    .cast_cost_replacement
                    .take()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                if let Some(frame) = work.batch.progress(revision)? {
                    next.cast_cost_replacement = Some(work);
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
                        RulesJournal::default(),
                    ));
                }
                next.cast_cost_replacement = Some(work);
                if let Some(frame) = next.pending_cast_cost_decision() {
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
                        RulesJournal::default(),
                    ));
                }
                next.finish_cast_cost_replacement()?;
                next.continue_linked_returns(turn)
            }
            EffectDecision::CastRecovery(bound) => {
                let revision = self.next_revision(expected)?;
                if self.pending_resolution_decision().as_ref() != Some(frame) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let DecisionReply::CastRecovery(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                next.revision = revision;
                let mut deferred = next
                    .deferred_mana_cast
                    .take()
                    .ok_or(EffectError::InconsistentProgram)?;
                let mut append = RulesJournal::default();
                if bound.assisting {
                    // Only this chooser may authorize the contribution. Reserve it
                    // until both payments can be applied in a single transition.
                    let offered = match choice {
                        CastRecoveryChoice::Abandon => None,
                        CastRecoveryChoice::Retry(payment) => payment,
                        CastRecoveryChoice::RetryRestricted {
                            payment,
                            restricted_mana,
                        } => {
                            if !restricted_mana.is_empty() {
                                return Err(EffectError::InvalidCastResource);
                            }
                            payment
                        }
                    };
                    let prepared = &mut deferred.prepared;
                    if let Some(mana) = offered {
                        let total = mana
                            .spend
                            .iter()
                            .fold(RulesInteger::from(0), |sum, item| sum.plus(&item.amount));
                        if total > prepared.unpaid_mana.generic {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let cost = ManaCost {
                            generic: total.clone(),
                            required: BTreeMap::new(),
                        };
                        next.prepare_cast_mana_payment(
                            &cost,
                            Some(&mana),
                            actor,
                            prepared.entry,
                            &[],
                        )?;
                        prepared.unpaid_mana.generic = prepared.unpaid_mana.generic.minus(&total);
                        prepared.payment.assist_mana = Some(mana.clone());
                        prepared.assist_payment = Some((actor, mana));
                    }
                    let frame = CastRecoveryFrame {
                        revision,
                        assisting: false,
                        chooser: deferred.chooser_override.unwrap_or(prepared.actor),
                        caster: prepared.actor,
                        spell: bound.spell,
                        life_cost: prepared.life_payment.clone().unwrap_or_else(|| 0.into()),
                        mana_cost: prepared.unpaid_mana.clone(),
                        mana_spend_policy: prepared.mana_spend_policy.clone(),
                    };
                    next.deferred_mana_cast = Some(deferred);
                    next.pending_work = Some(PendingWork::CastRecovery(Box::new(frame.clone())));
                    return Ok(RuleProgress::new(
                        next,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame: EffectDecision::CastRecovery(frame),
                            journal: DamageJournal::default(),
                            declarations: vec![],
                            assignments: vec![],
                            draws: DrawJournal::default(),
                        },
                        append,
                    ));
                }
                let mut cursor = deferred.parent_cursor.take();
                match choice {
                    CastRecoveryChoice::Retry(payment) => {
                        deferred.prepared.payment.mana = payment;
                        deferred.prepared.payment.restricted_mana.clear();
                        if let Some(ref mut c) = cursor {
                            if matches!(
                                deferred.kind,
                                ExileCastAbility::RevealedLibrary | ExileCastAbility::Impulse
                            ) {
                                c.impulse.decided = true;
                                c.impulse.cast = true;
                            }
                            next.pending_work = Some(PendingWork::Resolution(c.clone()));
                        } else {
                            next.pending_work = None;
                        }
                        let (state, receipt, cast_append) = next
                            .finish_cast_payment(
                                deferred.prepared,
                                deferred.turn.as_ref(),
                                RulesJournal::default(),
                            )?
                            .into_parts();
                        next = state;
                        append.append(cast_append);
                        if next.deferred_cast.is_none() {
                            next.completed_deferred_receipts = Some((receipt, None));
                        }
                    }
                    CastRecoveryChoice::RetryRestricted {
                        payment,
                        restricted_mana,
                    } => {
                        deferred.prepared.payment.mana = payment;
                        deferred.prepared.payment.restricted_mana = restricted_mana;
                        if let Some(ref mut c) = cursor {
                            if matches!(
                                deferred.kind,
                                ExileCastAbility::RevealedLibrary | ExileCastAbility::Impulse
                            ) {
                                c.impulse.decided = true;
                                c.impulse.cast = true;
                            }
                            next.pending_work = Some(PendingWork::Resolution(c.clone()));
                        } else {
                            next.pending_work = None;
                        }
                        let (state, receipt, cast_append) = next
                            .finish_cast_payment(
                                deferred.prepared,
                                deferred.turn.as_ref(),
                                RulesJournal::default(),
                            )?
                            .into_parts();
                        next = state;
                        append.append(cast_append);
                        if next.deferred_cast.is_none() {
                            next.completed_deferred_receipts = Some((receipt, None));
                        }
                    }
                    CastRecoveryChoice::Abandon => {
                        if !deferred.library_moved_non_stack
                            && let Some(mut restored) = deferred.pre_cast_snapshot.take()
                        {
                            // CR 733.1 full reversal: no card moved from a library to a
                            // non-stack zone during CR 601.2g, so restore the exact pre-cast state.
                            restored.revision = revision;
                            if restored.pending_work.is_some() {
                                return restored.progress_rules(
                                    DamageJournal::default(),
                                    vec![],
                                    vec![],
                                    DrawJournal::default(),
                                    append,
                                );
                            }
                            return Ok(RuleProgress::new(
                                *restored,
                                RuleResult::Complete {
                                    checks: CheckJournal::default(),
                                    completion: RuleCompletion::ManaAbility,
                                    journal: DamageJournal::default(),
                                    declarations: vec![],
                                    assignments: vec![],
                                    permanent_entry: None,
                                    draws: DrawJournal::default(),
                                },
                                append,
                            ));
                        }
                        let original = deferred.prepared.original_spell;
                        next.window = if let Some(parent) = deferred.parent_entry {
                            next.window.reverse_child_cast(
                                parent,
                                deferred.prepared.entry,
                                &original,
                                &deferred.prepared.graveyard_below,
                            )?
                        } else {
                            next.window.reverse_top_cast(
                                deferred.prepared.entry,
                                &original,
                                &deferred.prepared.graveyard_below,
                            )?
                        };
                        next.payloads.remove(&deferred.prepared.entry);
                        next.typed_exile_pending.remove(&deferred.prepared.entry);
                        next.characteristics.suspend_haste.remove(&bound.spell);
                        next.characteristics.bestowed_spells.remove(&bound.spell);
                        next.characteristics
                            .flash_sac_cleanup_spells
                            .remove(&bound.spell);
                        if let Some(value) = deferred.prepared.foretold_at {
                            next.characteristics.foretold.insert(original.id(), value);
                        }
                        if let Some(value) = deferred.prepared.plotted_at {
                            next.plotted.insert(original.id(), value);
                        }
                        if let Some(value) = deferred.prepared.warped_at {
                            next.warped.insert(original.id(), value);
                        }
                        if let Some(value) = deferred.prepared.time_counters {
                            next.characteristics
                                .time_counters
                                .insert(original.id(), value);
                        }
                        next.triggers
                            .reverse_cast_announcement(deferred.prepared.announcement_event);
                        append.records.push(
                            crate::occurrence::RulesRecord::CastAnnouncementReversed {
                                entry: deferred.prepared.entry,
                                stack_object: bound.spell,
                                restored: original.id(),
                            },
                        );
                        if let Some(mut c) = cursor {
                            if matches!(
                                deferred.kind,
                                ExileCastAbility::RevealedLibrary | ExileCastAbility::Impulse
                            ) {
                                c.impulse.decided = true;
                                c.impulse.cast = false;
                            }
                            if deferred.kind == ExileCastAbility::Madness {
                                next.finish_declined_madness(&c, &mut append)?;
                            }
                            next.pending_work = Some(PendingWork::Resolution(c));
                        } else {
                            next.pending_work = None;
                        }
                    }
                }
                if next.pending_work.is_none() {
                    return Ok(RuleProgress::new(
                        next,
                        RuleResult::Complete {
                            checks: CheckJournal::default(),
                            completion: RuleCompletion::ManaAbility,
                            journal: DamageJournal::default(),
                            declarations: vec![],
                            assignments: vec![],
                            permanent_entry: None,
                            draws: DrawJournal::default(),
                        },
                        append,
                    ));
                }
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )
            }
            EffectDecision::ZoneReplacement(bound) if self.linked_return_work.is_some() => {
                let revision = self.next_revision(expected)?;
                if self.linked_return_decision()?.as_ref() != Some(frame) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let batch = next
                    .linked_return_work
                    .as_mut()
                    .and_then(|work| work.replacements.as_mut())
                    .ok_or(EffectError::WrongResolutionFrame)?;
                batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.continue_linked_returns(turn)
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::LookTop(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::LookTop(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.replacement
                    .as_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_look_top(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::ActivationCost(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::ActivationCost(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_activation_cost(turn)
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::GraveyardShuffle(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::GraveyardShuffle(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::ResolutionExit(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::ResolutionExit(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::GraveyardExile(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::GraveyardExile(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(
                    self.pending_work,
                    Some(PendingWork::SelectedActivationCost(_))
                ) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::SelectedActivationCost(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_selected_activation_cost(turn)
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::LandPlay(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::LandPlay(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_land_play()
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::SearchEntry(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::SearchEntry(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(bound)
                if matches!(self.pending_work, Some(PendingWork::BattlefieldEntry(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let DecisionReply::ZoneReplacement(reply) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut next = self.clone();
                let Some(PendingWork::BattlefieldEntry(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                work.batch.accept(self.revision, bound, actor, reply)?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::LinkedAuraChoice(bound) => {
                let revision = self.next_revision(expected)?;
                let linked = self.linked_return_work.is_some();
                if linked {
                    if self.linked_return_decision()?.as_ref() != Some(frame) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                } else if let Some(work) = self
                    .resolution_cursor()
                    .and_then(|cursor| cursor.revealed_piles.as_ref())
                {
                    if work.aura_offer.as_ref() != Some(bound) || bound.revision() != expected {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                } else if let Some(PendingWork::SearchEntry(work)) = &self.pending_work {
                    if self.search_aura_frame(work)?.as_ref() != Some(bound) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                } else if let Some(entry) = self
                    .window
                    .resolving()
                    .filter(|entry| self.window.spell_object(entry) == Some(bound.object))
                {
                    if self.copied_spell_aura_frame(entry, bound.object)?.as_ref() != Some(bound) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                } else if self.graveyard_aura_entry_frame()?.as_ref() != Some(bound) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let DecisionReply::LinkedAuraChoice(host) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if !bound.domain.contains(&host) {
                    return Err(EffectError::IllegalTarget);
                }
                let mut next = self.clone();
                next.revision = revision;
                if linked {
                    next.linked_return_work
                        .as_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .auras
                        .insert(bound.object, host);
                    next.continue_linked_returns(turn)
                } else {
                    if let Some(work) = next
                        .resolution_cursor_mut()
                        .and_then(|cursor| cursor.revealed_piles.as_mut())
                    {
                        work.aura_offer = None;
                    }
                    next.resolution_aura_choices.insert(bound.object, host);
                    if let Some(entry) = next
                        .window
                        .resolving()
                        .filter(|entry| next.window.spell_object(entry) == Some(bound.object))
                        .cloned()
                    {
                        return next.resolve_permanent_entry(&entry);
                    }
                    next.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    )
                }
            }
            EffectDecision::LinkedReturnOrder(bound)
                if matches!(self.pending_work, Some(PendingWork::LookTop(_))) =>
            {
                self.resume_looked_order(expected, bound, actor, reply)
            }
            EffectDecision::LinkedReturnOrder(bound) => {
                let revision = self.next_revision(expected)?;
                if let Some(PendingWork::SelectedActivationCost(work)) = &self.pending_work {
                    if self.selected_activation_cost_frame(work)?.as_ref() != Some(frame) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                    if actor != bound.chooser {
                        return Err(EffectError::WrongChooser);
                    }
                    let DecisionReply::LinkedReturnOrder(order) = reply else {
                        return Err(EffectError::WrongDecisionKind);
                    };
                    if order.len() != bound.objects.len()
                        || order.iter().copied().collect::<BTreeSet<_>>()
                            != bound.objects.iter().copied().collect()
                    {
                        return Err(EffectError::IllegalTimestampOrder);
                    }
                    let mut next = self.clone();
                    next.revision = revision;
                    let Some(PendingWork::SelectedActivationCost(work)) = &mut next.pending_work
                    else {
                        return Err(EffectError::WrongResolutionFrame);
                    };
                    work.graveyard_orders.insert(actor, order);
                    return next.progress_selected_activation_cost(turn);
                }
                if matches!(self.pending_work, Some(PendingWork::SearchEntry(_))) {
                    let DecisionReply::LinkedReturnOrder(order) = reply else {
                        return Err(EffectError::WrongDecisionKind);
                    };
                    if actor != bound.chooser {
                        return Err(EffectError::WrongChooser);
                    }
                    if order.len() != bound.objects.len()
                        || order.iter().copied().collect::<BTreeSet<_>>()
                            != bound.objects.iter().copied().collect()
                    {
                        return Err(EffectError::IllegalTimestampOrder);
                    }
                    let mut next = self.clone();
                    let Some(PendingWork::SearchEntry(work)) = &mut next.pending_work else {
                        return Err(EffectError::WrongResolutionFrame);
                    };
                    if work.graveyard_frame(self.revision, &self.window)? != Some(bound.clone()) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                    work.graveyard_order = Some(order);
                    next.revision = revision;
                    return next.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    );
                }
                if self.cast_cost_replacement.is_some() {
                    if self.pending_cast_cost_decision().as_ref() != Some(frame) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                    if actor != bound.chooser {
                        return Err(EffectError::WrongChooser);
                    }
                    let DecisionReply::LinkedReturnOrder(order) = reply else {
                        return Err(EffectError::WrongDecisionKind);
                    };
                    if order.len() != bound.objects.len()
                        || order.iter().copied().collect::<BTreeSet<_>>()
                            != bound.objects.iter().copied().collect()
                    {
                        return Err(EffectError::IllegalTimestampOrder);
                    }
                    let mut next = self.clone();
                    next.revision = revision;
                    next.cast_cost_replacement
                        .as_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .graveyard_orders
                        .insert(actor, order);
                    if let Some(frame) = next.pending_cast_cost_decision() {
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
                            RulesJournal::default(),
                        ));
                    }
                    next.finish_cast_cost_replacement()?;
                    return next.continue_linked_returns(turn);
                }
                if self.linked_return_decision()?.as_ref() != Some(frame) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let DecisionReply::LinkedReturnOrder(order) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if order.len() != bound.objects.len()
                    || order.iter().copied().collect::<BTreeSet<_>>()
                        != bound.objects.iter().copied().collect()
                {
                    return Err(EffectError::IllegalTimestampOrder);
                }
                let mut next = self.clone();
                next.revision = revision;
                let work = next
                    .linked_return_work
                    .as_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                if bound.destination == crate::program::PublicZoneDestination::Graveyard {
                    work.graveyard_orders.insert(actor, order);
                } else {
                    work.orders.insert(actor, order);
                }
                next.continue_linked_returns(turn)
            }
            EffectDecision::TokenAuraChoice(bound) => {
                let DecisionReply::TokenAuraChoice(host) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                self.accept_token_aura(expected, bound, actor, host)?
                    .progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    )
            }
            EffectDecision::TokenEntryChoice(bound) => {
                let DecisionReply::TokenEntryChoice(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                self.accept_token_entry_choice(expected, bound, actor, choice)?
                    .progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    )
            }
            EffectDecision::EntryChoice(bound)
                if matches!(self.pending_work, Some(PendingWork::SearchEntry(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let Some(PendingWork::SearchEntry(work)) = &self.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                if self.search_entry_choice_frame(work)?.as_ref() != Some(bound) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let DecisionReply::EntryChoice(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if !self.valid_entry_choice(bound, choice.clone()) {
                    return Err(EffectError::IllegalTarget);
                }
                let mut next = self.clone();
                next.revision = revision;
                let Some(PendingWork::SearchEntry(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                match choice {
                    crate::land::EntryChoice::Players(_)
                    | crate::land::EntryChoice::CardName(_)
                    | crate::land::EntryChoice::PayLife(_)
                    | crate::land::EntryChoice::OptionIndex(_)
                    | crate::land::EntryChoice::Text(_) => {
                        next.resolution_entry_choices.insert(bound.object, choice);
                    }
                    crate::land::EntryChoice::Opponent(_) => {
                        if matches!(
                            bound.rule,
                            crate::land::EntryTap::ChooseOpponent
                                | crate::land::EntryTap::ChoosePlayer
                        ) {
                            next.resolution_entry_choices.insert(bound.object, choice);
                        } else {
                            return Err(EffectError::WrongDecisionKind);
                        }
                    }
                    crate::land::EntryChoice::Color(color) => {
                        work.colors.push((bound.object, color))
                    }
                    crate::land::EntryChoice::Reveal(object) => {
                        work.reveals.push((bound.object, object))
                    }
                    crate::land::EntryChoice::Chapter(n) => work.chapters.push((bound.object, n)),
                    crate::land::EntryChoice::CreatureType(kind) => {
                        work.creature_types.push((bound.object, kind))
                    }
                }
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::EntryChoice(bound)
                if matches!(self.pending_work, Some(PendingWork::LandPlay(_))) =>
            {
                let revision = self.next_revision(expected)?;
                let Some(PendingWork::LandPlay(work)) = &self.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                if self.land_play_entry_frame(work)?.as_ref() != Some(bound) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let DecisionReply::EntryChoice(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if !self.valid_entry_choice(bound, choice.clone()) {
                    return Err(EffectError::IllegalTarget);
                }
                let mut next = self.clone();
                next.revision = revision;
                let primary_is_pay_life = match &next.pending_work {
                    Some(PendingWork::LandPlay(w)) => next
                        .prospective_definition(w.land)
                        .map(|front| {
                            if front.has_type(CardType::Land) {
                                front
                            } else if let Some(back) = front
                                .modal_back
                                .as_deref()
                                .filter(|back| back.has_type(CardType::Land))
                            {
                                back
                            } else {
                                front
                            }
                        })
                        .and_then(Program::permanent)
                        .and_then(|p| p.entry_tap)
                        .is_some_and(|t| matches!(t, crate::land::EntryTap::UnlessPayLife(_))),
                    _ => false,
                };
                let Some(PendingWork::LandPlay(work)) = &mut next.pending_work else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                if let crate::land::EntryChoice::PayLife(pay) = choice
                    && (work.choice.is_some() || !primary_is_pay_life)
                {
                    work.pay_life_choice = Some(pay);
                } else {
                    work.choice = Some(choice);
                }
                next.progress_land_play()
            }
            EffectDecision::EntryChoice(bound) => {
                let revision = self.next_revision(expected)?;
                let scheme_choice = self.pending_scheme_choice_decision()?.as_ref() == Some(bound);
                let attached_choice = !scheme_choice
                    && self.pending_attached_choice_decision()?.as_ref() == Some(bound);
                let linked =
                    !scheme_choice && !attached_choice && self.linked_return_work.is_some();
                let zone_op_entry = !scheme_choice
                    && !attached_choice
                    && !linked
                    && self
                        .resolution_cursor()
                        .and_then(|c| c.pending_zone_op_entry_frame.as_ref())
                        == Some(bound);
                if scheme_choice || attached_choice || zone_op_entry {
                    // Validated by equality against pending scheme / attached / zone_op frame.
                } else if linked {
                    if self.linked_return_decision()?.as_ref() != Some(frame) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                } else if self.entry_choice_frame()?.as_ref() != Some(bound) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let DecisionReply::EntryChoice(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if !self.valid_entry_choice(bound, choice.clone()) {
                    return Err(EffectError::IllegalTarget);
                }
                let mut next = self.clone();
                next.revision = revision;
                if scheme_choice {
                    let pending = next
                        .pending_scheme_choices
                        .pop_front()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let append = next.apply_scheme_choice(pending, choice, turn)?;
                    if matches!(next.pending_work, Some(PendingWork::Checks(_))) {
                        return next.progress_checks(CheckJournal::default(), append, turn);
                    }
                    return next.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        append,
                    );
                }
                if attached_choice {
                    next.prune_stale_attached_choices();
                    let pending = next
                        .pending_attached_choices
                        .pop_front()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    next.apply_attached_choice(pending, choice, bound)?;
                    return next.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    );
                }
                if linked {
                    next.linked_return_work
                        .as_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .choices
                        .insert(bound.object, choice);
                    return next.continue_linked_returns(turn);
                }
                if zone_op_entry && let Some(cur) = next.resolution_cursor_mut() {
                    cur.pending_zone_op_entry_frame = None;
                }
                next.resolution_entry_choices.insert(bound.object, choice);
                if next.resolution_cursor().is_none() {
                    let entry = next
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongPhase)?
                        .clone();
                    return next.resolve_permanent_entry(&entry);
                }
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::ZoneReplacement(frame)
                if matches!(self.pending_work, Some(PendingWork::Checks(_))) =>
            {
                self.resume_check_replacement(expected, frame, actor, reply, turn)
            }
            EffectDecision::LibraryTop(_) => self.resume_library_top(expected, frame, actor, reply),
            EffectDecision::ResolutionGraveyardOrder(_)
                if matches!(self.pending_work, Some(PendingWork::LibraryTop(_))) =>
            {
                self.resume_library_top(expected, frame, actor, reply)
            }
            EffectDecision::ZoneReplacement(_)
                if matches!(self.pending_work, Some(PendingWork::LibraryTop(_))) =>
            {
                self.resume_library_top(expected, frame, actor, reply)
            }
            EffectDecision::ZoneReplacement(_)
            | EffectDecision::ResolutionSelect(_)
            | EffectDecision::ResolutionGraveyardOrder(_) => {
                self.resume_resolution_selection(expected, frame, actor, reply)
            }
            EffectDecision::OptionalEffect(bound)
                if self.pending_turn_replacement_decision().as_ref() == Some(frame) =>
            {
                self.resume_turn_replacement(expected, bound, actor, reply)
            }
            EffectDecision::OptionalEffect(bound)
                if self.pending_life_replacement_decision().as_ref() == Some(frame) =>
            {
                self.resume_life_replacement(expected, bound, actor, reply)
            }
            EffectDecision::OptionalEffect(bound)
                if self.pending_token_replacement_decision().as_ref() == Some(frame) =>
            {
                self.resume_token_replacement(expected, bound, actor, reply)
            }
            EffectDecision::OptionalEffect(bound)
                if self.pending_optional_damage_redirect().is_some() =>
            {
                self.resume_optional_damage_redirect(expected, bound, actor, reply)
            }
            EffectDecision::OptionalEffect(_)
                if matches!(self.pending_work, Some(PendingWork::LibraryTop(_))) =>
            {
                self.resume_library_top(expected, frame, actor, reply)
            }
            EffectDecision::OptionalEffect(bound) => {
                self.resume_optional_effect(expected, bound, actor, reply, turn)
            }
            EffectDecision::ReplacementChooser(bound) => {
                self.resume_replacement_chooser(expected, bound, actor, reply)
            }
            EffectDecision::ResolutionPayment(bound) => {
                self.resume_resolution_payment(expected, bound, actor, reply, turn)
            }
            EffectDecision::TokenDefender(bound) => {
                let DecisionReply::TokenDefender(defender) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                self.accept_token_defender(expected, bound, actor, defender)?
                    .progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    )
            }
            EffectDecision::TransformOrder(bound) => {
                let DecisionReply::TransformOrder(order) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let revision = self.next_revision(expected)?;
                if actor != bound.chooser() {
                    return Err(EffectError::WrongChooser);
                }
                let mut next = self.clone();
                next.choose_resolution_transform_order(bound, order)?;
                next.revision = revision;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::UntapKeepTapped(_) => Err(EffectError::WrongPhase),
            EffectDecision::TimestampOrder(bound) => {
                let DecisionReply::TimestampOrder(order) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let next = self.accept_token_timestamp_order(expected, bound, actor, order)?;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
            EffectDecision::Proliferate(bound) => {
                let DecisionReply::Proliferate(selected) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if matches!(
                    &self.pending_work,
                    Some(PendingWork::Damage(work)) if work.pending_proliferate.as_ref() == Some(bound)
                ) {
                    let revision = self.next_revision(expected)?;
                    if actor != bound.chooser() {
                        return Err(EffectError::WrongChooser);
                    }
                    let mut next = self.clone();
                    next.revision = revision;
                    if let Some(PendingWork::Damage(work)) = &mut next.pending_work {
                        work.pending_proliferate = None;
                    }
                    let mut append = RulesJournal::default();
                    next.proliferate_damage_followup(bound, selected, &mut append)?;
                    return next.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        append,
                    );
                }
                let revision = self.next_revision(expected)?;
                if self.proliferate_choice()? != *bound {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser() {
                    return Err(EffectError::WrongChooser);
                }
                let mut next = self.clone();
                next.revision = revision;
                let mut append = RulesJournal::default();
                next.proliferate(bound, selected, &mut append)?;
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )
            }
            EffectDecision::CreatureType(_) => Err(EffectError::WrongResolutionFrame),
            EffectDecision::Checks(checks) => {
                self.resume_checks(expected, checks, actor, reply, turn)
            }
            EffectDecision::Triggers(order) => {
                self.resume_trigger_order(expected, order, actor, reply, turn)
            }
            EffectDecision::TriggerTarget(frame) => {
                self.resume_trigger_target(expected, frame, actor, reply, turn)
            }
            EffectDecision::Combat(combat) => {
                let turn = turn.ok_or(EffectError::WrongPhase)?;
                match (combat, reply) {
                    (
                        CombatDecision::DamageAssignments(bound),
                        DecisionReply::AssignCombatDamage(rows),
                    ) => self.resume_combat_damage_assignments(expected, bound, actor, rows, turn),
                    (CombatDecision::DamageAssignments(_), _) => {
                        Err(EffectError::WrongDecisionKind)
                    }
                    (_, other) => self.resume_combat(expected, combat, actor, other, turn),
                }
            }
            EffectDecision::Damage(damage) => {
                self.resume_damage(expected, damage, actor, reply, turn)
            }
            EffectDecision::CopyTargets(bound) => {
                self.ensure_resolution_or_idle()?;
                let DecisionReply::CopyTargets(choice) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let revision = self.next_revision(expected)?;
                if &self.copy_resolution_frame()? != bound {
                    return Err(EffectError::WrongResolutionFrame);
                }
                if actor != bound.chooser {
                    return Err(EffectError::WrongChooser);
                }
                let entry = self
                    .window
                    .resolving()
                    .ok_or(EffectError::WrongPhase)?
                    .clone();
                let mut next = self.clone();
                next.revision = revision;
                let mut journal = DamageJournal::default();
                let mut append = RulesJournal::default();
                if matches!(
                    next.current_instruction()?,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::CopyOnCast(_)
                                | crate::toolbox::StackOpKind::Copy {
                                    interactive_retarget: true,
                                    ..
                                }
                        )
                ) && next.copying_original(entry.id()).is_some()
                {
                    next.add_copy_choice(entry.id(), actor, choice)?;
                    return next.progress_rules(
                        journal,
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        append,
                    );
                }
                let instruction = next.current_instruction()?.clone();
                if matches!(
                    &instruction,
                    Instruction::StackOp(spec)
                        if matches!(spec.op, crate::toolbox::StackOpKind::CopyCapturedAbility)
                ) {
                    let source = next.delayed_ability_source(entry.id())?;
                    if let Some(changes) =
                        next.collect_delayed_target(entry.id(), &source, choice)?
                    {
                        next.finish_delayed_ability_copy(&entry, &source, changes, &mut append)?;
                    }
                    return next.progress_rules(
                        journal,
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        append,
                    );
                }
                let is_copy_ability = matches!(
                    &instruction,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::Copy {
                                interactive_retarget: true,
                                ability_mode: true,
                                ..
                            }
                        )
                );
                let is_retarget = matches!(
                    &instruction,
                    Instruction::StackOp(spec)
                        if matches!(spec.op, crate::toolbox::StackOpKind::Retarget { .. })
                );
                let is_change_only = matches!(
                    &instruction,
                    Instruction::StackOp(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::StackOpKind::Retarget {
                                single_target_only: true,
                                ..
                            }
                        )
                );
                let required_filter = match &instruction {
                    Instruction::StackOp(spec) => spec.interactive_retarget_filter(),
                    _ => None,
                };
                let player_only = match &instruction {
                    Instruction::StackOp(spec) => spec.interactive_retarget_player_only(),
                    _ => false,
                };
                let selected = if is_copy_ability {
                    let source =
                        next.capture_ability(bound.original, &next.evaluated_characteristics()?)?;
                    next.collect_delayed_target(entry.id(), &source, choice)?
                } else if is_retarget {
                    next.collect_existing_target(
                        entry.id(),
                        bound.original,
                        choice,
                        is_change_only,
                        required_filter,
                        player_only,
                    )?
                } else {
                    let source = next.capture_copy_source(bound.original, 0.into())?;
                    next.collect_copy_target(entry.id(), &source, actor, choice)?
                };
                let Some(changes) = selected else {
                    return next.progress_rules(
                        journal,
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        append,
                    );
                };
                next.apply_instruction(
                    entry,
                    instruction,
                    Some((actor, changes)),
                    &mut journal,
                    &mut append,
                )?;
                next.advance_instruction()?;
                next.progress_rules(journal, vec![], vec![], DrawJournal::default(), append)
            }
        }
    }

    pub(super) fn resume_zone_op_replacement(
        &self,
        expected: u64,
        frame: &ZoneReplacementFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        let DecisionReply::ZoneReplacement(reply) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        let mut next = self.clone();
        let pending = next
            .resolution_cursor_mut()
            .and_then(|cursor| cursor.pending_zone_op_batch.as_mut())
            .filter(|pending| pending.awaiting_confirm_optional.is_none())
            .ok_or(EffectError::WrongResolutionFrame)?;
        pending.batch.accept(expected, frame, actor, reply)?;
        next.revision = revision;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            RulesJournal::default(),
        )
    }
}
