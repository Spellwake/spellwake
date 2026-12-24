//! Aura targeting, attachment legality and state-based detachment.
use super::*;
use crate::attachment::{AttachmentKind, EnchantRestriction};
impl EffectWindow {
    /// Compare the copiable host's actual mana symbols. Equal mana value, payment
    /// reductions and additional activation or casting costs are irrelevant here.
    pub(super) fn name_prompt_vocabulary(
        &self,
        source: Option<ObjectId>,
        filter: Option<&crate::toolbox::choice::CardNameFilter>,
        resolve: impl FnOnce(&crate::program::ValueExpr) -> Result<RulesInteger, EffectError>,
    ) -> Result<Option<Arc<crate::toolbox::choice::CardNameVocabulary>>, EffectError> {
        let host = source
            .filter(|_| filter.is_some_and(|f| f.same_cost_as_host))
            .and_then(|id| self.attached_to(id))
            .and_then(|target| match target {
                TargetRef::Object(id) => self.copiable_program(id),
                _ => None,
            });
        crate::toolbox::choice::CardNameVocabulary::for_prompt(
            &self.card_name_vocabulary,
            filter,
            |name| {
                let Some(host) = host else { return false };
                let key = name.trim().to_ascii_lowercase();
                self.conjure_catalog
                    .get(&key)
                    .is_some_and(|candidate| candidate.same_printed_mana_cost(host))
            },
            resolve,
        )
    }

    /// Current host of this exact Aura or Equipment incarnation.
    pub fn attached_to(&self, attachment: ObjectId) -> Option<TargetRef> {
        self.characteristics.attachments.get(&attachment).copied()
    }

    /// Return the captured `ObjectCharacteristics` LKI of `source` from the currently resolving
    /// (or target-checking) stack entry, if any (CR 608.2h).
    pub(super) fn resolving_source_lki(
        &self,
        source: ObjectId,
    ) -> Option<&crate::characteristics::ObjectCharacteristics> {
        let entry = self
            .window
            .resolving()
            .or_else(|| self.window.checking_targets())?;
        let StackPayload::Instructions(payload) = self.payloads.get(&entry.id())? else {
            return None;
        };
        payload
            .source_lki
            .as_deref()
            .filter(|lki| lki.object == source)
    }

    fn departed_attachment_host(&self, source: ObjectId) -> Option<TargetRef> {
        self.growth_last_known
            .get(&source)
            .and_then(|appearance| appearance.attached_to)
            .or_else(|| {
                self.resolving_source_lki(source)
                    .and_then(|lki| lki.attached_to)
            })
            .or_else(|| {
                self.window
                    .resolving()
                    .or_else(|| self.window.checking_targets())
                    .and_then(|entry| self.execution_bindings(entry.id()))
                    .and_then(|bindings| bindings.trigger.as_ref())
                    .filter(|trigger| trigger.source.object.id() == source)
                    .and_then(|trigger| trigger.source.attached_to)
            })
    }

    /// Read the live attachment or the last host of the exact departed source.
    pub(super) fn attachment_host_for_ability(&self, source: ObjectId) -> Option<TargetRef> {
        if self
            .window
            .cards()
            .get(source)
            .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
        {
            self.attached_to(source)
                .or_else(|| self.departed_attachment_host(source))
        } else {
            self.departed_attachment_host(source)
        }
    }

    /// Read all live attachments (including `EnchantRestriction::Multiple` secondary hosts)
    /// or the last host of the exact departed source.
    pub(super) fn attachment_hosts_for_ability(&self, source: ObjectId) -> Vec<TargetRef> {
        if self
            .window
            .cards()
            .get(source)
            .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
        {
            let live = self.characteristics.all_attached_hosts(source);
            if live.is_empty() {
                self.departed_attachment_host(source).into_iter().collect()
            } else {
                live
            }
        } else {
            self.departed_attachment_host(source).into_iter().collect()
        }
    }

    /// Attach a multi-host Aura (`EnchantRestriction::Multiple`, e.g. Soulmates) to multiple hosts.
    pub fn attach_multiple(&mut self, attachment: ObjectId, hosts: Vec<TargetRef>) {
        if let Some((&first, rest)) = hosts.split_first() {
            self.characteristics.attachments.insert(attachment, first);
            if rest.is_empty() {
                self.characteristics
                    .secondary_attachments
                    .remove(&attachment);
            } else {
                self.characteristics
                    .secondary_attachments
                    .insert(attachment, rest.to_vec());
            }
        }
    }

    /// Stick two permanents together into a single combined creature (e.g. `S.N.O.T.`).
    pub fn stick_objects_together(&mut self, a: ObjectId, b: ObjectId) {
        self.characteristics.stick_objects_together(a, b);
    }

    /// Resolve the player currently enchanted by `source` (or its last known enchanted player if departed).
    /// Returns `None` when `source` is absent or not attached to a player.
    pub(super) fn enchanted_player_of(&self, source: Option<ObjectId>) -> Option<SeatId> {
        let src = source?;
        let host = self.attachment_host_for_ability(src).or_else(|| {
            let on_battlefield = self
                .window
                .cards()
                .get(src)
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield);
            if on_battlefield {
                return None;
            }
            self.window
                .resolving()
                .and_then(|entry| self.execution_bindings(entry.id()))
                .and_then(|bindings| bindings.trigger.as_ref())
                .filter(|trigger| trigger.source.object.id() == src)
                .and_then(|trigger| trigger.source.attached_to)
        });
        match host {
            Some(TargetRef::Player(seat)) => Some(seat),
            _ => None,
        }
    }

    pub(super) fn validate_attach_activation(
        &self,
        body: &ExecutableBody,
        source: ObjectId,
        actor: SeatId,
        turn: Option<&TurnScheduler>,
        target: Option<TargetRef>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        if let [Instruction::MutateObject(spec)] = body.instructions.as_slice() {
            match &spec.op {
                crate::toolbox::ObjectMutation::Attach(crate::toolbox::AttachOp::ToObject {
                    ability: Some(kind),
                    ..
                }) => {
                    validate_main_phase(&self.window, turn, actor)?;
                    if *kind == crate::attachment::AttachAbility::Reconfigure
                        && target == Some(TargetRef::Object(source))
                    {
                        return Err(EffectError::IllegalTarget);
                    }
                }
                crate::toolbox::ObjectMutation::Attach(crate::toolbox::AttachOp::Unattach)
                    if matches!(spec.source, crate::toolbox::ObjectQuery::Source) =>
                {
                    validate_main_phase(&self.window, turn, actor)?;
                    if !matches!(self.attached_to(source),Some(TargetRef::Object(host)) if evaluated.get(host).is_some_and(|v| v.zone==ObjectZone::Battlefield && v.is_creature()))
                    {
                        return Err(EffectError::NotAbilitySource);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn has_reconfigure(source: &ObjectCharacteristics) -> bool {
        source
            .printed_text
            .activated
            .iter()
            .filter(|a| source.abilities.activated.contains(&a.id))
            .chain(source.granted_activated.values())
            .any(|ability| {
                matches!(
                    ability.body.instructions.as_slice(),
                    [Instruction::MutateObject(spec)]
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::Attach(
                                crate::toolbox::AttachOp::ToObject {
                                    ability: Some(crate::attachment::AttachAbility::Reconfigure),
                                    ..
                                }
                            )
                        )
                )
            })
    }

    /// Whether this exact spell or battlefield incarnation is currently bestowed.
    pub fn is_bestowed(&self, object: ObjectId) -> bool {
        self.characteristics.bestowed_spells.contains(&object)
            || self.characteristics.bestowed_auras.contains_key(&object)
    }
    pub(super) fn attachment_kind(&self, object: ObjectId) -> Option<AttachmentKind> {
        if self.is_bestowed(object) {
            return Some(AttachmentKind::aura(EnchantRestriction::Creature));
        }
        self.copiable_program(object)?
            .permanent()?
            .attachment
            .clone()
    }
    pub(super) fn aura_on_stack(
        &self,
        entry: &crate::stack_window::StackEntry,
    ) -> Option<EnchantRestriction> {
        let object = self.window.spell_object(entry)?;
        match self.attachment_kind(object) {
            Some(AttachmentKind::Aura(enchant)) => Some(*enchant),
            _ => None,
        }
    }
    pub(super) fn enchant_permits(
        &self,
        enchant: EnchantRestriction,
        host: TargetRef,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if !self.target_within_range_of_influence(actor, host, evaluated) {
            return false;
        }
        match host {
            TargetRef::Player(player) => {
                if !self.window.participants().contains(&player) {
                    return false;
                }
                match enchant {
                    EnchantRestriction::Player | EnchantRestriction::AnyZone => true,
                    EnchantRestriction::Zone { owner, .. } => match owner {
                        crate::program::ControllerFilter::You
                        | crate::program::ControllerFilter::OwnerYou => player == actor,
                        crate::program::ControllerFilter::Opponent
                        | crate::program::ControllerFilter::OwnerOpponent => {
                            player != actor
                                && !crate::variants::are_teammates(&self.seat_teams, actor, player)
                        }
                        crate::program::ControllerFilter::NotYou => player != actor,
                        crate::program::ControllerFilter::Any => true,
                        _ => false,
                    },
                    _ => false,
                }
            }
            TargetRef::Object(host) => evaluated
                .get(host)
                .is_some_and(|view| enchant.permits(view, actor, Some(&self.seat_teams))),
            TargetRef::Stack(_) => false,
        }
    }
    pub(super) fn aura_target_legal(
        &self,
        enchant: EnchantRestriction,
        host: TargetRef,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        self.enchant_permits(enchant, host, actor, evaluated)
            && self.legal_target_kind_in(&enchant.target(), host, actor, evaluated)
    }
    pub(super) fn attach_if_legal(
        &mut self,
        entry: StackEntryId,
        source: ObjectId,
        target: TargetRef,
    ) -> Result<Option<crate::occurrence::RulesOccurrence>, EffectError> {
        let current = self.evaluated_characteristics()?;
        self.attach_at_cut(entry, source, target, &current)
    }

    pub(super) fn attach_at_cut(
        &mut self,
        entry: StackEntryId,
        source: ObjectId,
        target: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> Result<Option<crate::occurrence::RulesOccurrence>, EffectError> {
        let before = self.attached_to(source);
        if before == Some(target) {
            return Ok(None);
        }
        if !current.get(source).is_some_and(|view| {
            view.zone == ObjectZone::Battlefield
                && self.attachment_permitted(view, Some(target), current)
        }) {
            return Ok(None);
        }
        let reconfigure = current.get(source).is_some_and(Self::has_reconfigure)
            && current
                .get(source)
                .and_then(|v| v.attachment_kind.clone())
                .or_else(|| self.attachment_kind(source))
                == Some(AttachmentKind::Equipment);
        if !self.characteristics.bestowed_auras.contains_key(&source) {
            self.characteristics.detach(source);
        }
        self.characteristics.attach(source, target, false)?;
        self.queue_as_becomes_attached_choices(source, current);
        if reconfigure {
            self.characteristics
                .stop_being_creature_while_attached(entry, source)?;
        }
        Ok(Some(
            crate::occurrence::RulesOccurrence::AttachmentChanged {
                source,
                before,
                after: Some(target),
            },
        ))
    }

    /// Queue any active `AsBecomesAttachedChoice` decisions for `source` when it becomes
    /// attached to a permanent or player (CR 701.3a / 701.3c).
    pub(super) fn queue_as_becomes_attached_choices(
        &mut self,
        source: ObjectId,
        current: &EvaluatedCharacteristics,
    ) {
        if let Some(view) = current.get(source)
            && let Some(chooser) = view.controller
        {
            for ability in view.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::AsBecomesAttachedChoice {
                    choices,
                    ..
                } = ability
                {
                    for &rule in choices {
                        self.pending_attached_choices
                            .push_back(PendingAttachedChoice {
                                object: source,
                                chooser,
                                rule,
                            });
                    }
                }
            }
        }
    }

    /// Evaluate characteristics and queue `AsBecomesAttachedChoice` decisions for `source`
    /// when it enters the battlefield attached (CR 701.3c).
    pub(super) fn queue_as_becomes_attached_choices_now(&mut self, source: ObjectId) {
        if let Ok(current) = self.evaluated_characteristics() {
            self.queue_as_becomes_attached_choices(source, &current);
        }
    }

    pub(super) fn linked_exile_choice_candidates(
        &self,
        source: ObjectId,
        creature_only: bool,
    ) -> Vec<ObjectId> {
        let mut out = Vec::new();
        let iter = self
            .characteristics
            .linked_exiles
            .get(&source)
            .into_iter()
            .flatten()
            .chain(
                self.independent_exile_links
                    .get(&(source, crate::program::LinkedExileGroup::SourceLinked))
                    .into_iter()
                    .flatten(),
            );
        for &id in iter {
            if out.contains(&id) {
                continue;
            }
            let Some(card) = self.window.cards().get(id) else {
                continue;
            };
            if card.zone() != ObjectZone::Exile {
                continue;
            }
            if creature_only {
                let Some(prog) = card.base_program(&self.programs) else {
                    continue;
                };
                if !prog
                    .card_types
                    .contains(&crate::program::CardType::Creature)
                {
                    continue;
                }
            }
            out.push(id);
        }
        out
    }

    pub(super) fn pending_scheme_choice_decision(
        &self,
    ) -> Result<Option<EntryChoiceFrame>, EffectError> {
        let Some(pending) = self.pending_scheme_choices.front() else {
            return Ok(None);
        };
        Ok(Some(EntryChoiceFrame {
            revision: self.revision,
            chooser: pending.chooser,
            object: pending.object,
            rule: pending.rule,
            eligible_reveals: Vec::new(),
            card_names: None,
        }))
    }

    pub(super) fn apply_scheme_choice(
        &mut self,
        pending: PendingSchemeChoice,
        choice: crate::land::EntryChoice,
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesJournal, EffectError> {
        let crate::land::EntryChoice::Opponent(seat) = choice else {
            return Err(EffectError::WrongDecisionKind);
        };
        let before = self.rules_snapshot(turn)?;
        self.characteristics
            .entry_player_choices
            .insert(pending.object, seat);
        if pending.ongoing {
            self.characteristics.activate_scheme(pending.object);
        }
        let mut append = RulesJournal::default();
        self.emit_from(
            crate::occurrence::EventCause::StepBegan {
                position: pending.position,
            },
            &before,
            turn,
            &mut append,
            |_, _, _| {
                Ok(vec![
                    crate::occurrence::RulesOccurrence::SchemeSetInMotion {
                        scheme: pending.object,
                        archenemy: pending.chooser,
                    },
                ])
            },
        )?;
        Ok(append)
    }

    pub(super) fn pending_attached_choice_decision(
        &self,
    ) -> Result<Option<EntryChoiceFrame>, EffectError> {
        for pending in &self.pending_attached_choices {
            let Some(card) = self.window.cards().get(pending.object) else {
                continue;
            };
            if card.zone() != ObjectZone::Battlefield {
                continue;
            }
            let Some(definition) = self.copiable_program(pending.object) else {
                continue;
            };
            let card_names = self.entry_card_names_for(pending.rule, definition);
            if matches!(
                pending.rule,
                crate::land::EntryTap::ChooseCardName
                    | crate::land::EntryTap::ChooseNonlandCardName
                    | crate::land::EntryTap::ChooseCreatureCardName
            ) && card_names
                .as_ref()
                .is_none_or(|table| table.options().is_empty())
            {
                continue;
            }
            let eligible_reveals = match pending.rule {
                crate::land::EntryTap::ChooseLinkedExileCard { creature_only } => {
                    let candidates =
                        self.linked_exile_choice_candidates(pending.object, creature_only);
                    if candidates.is_empty() {
                        continue;
                    }
                    candidates
                }
                _ => Vec::new(),
            };
            return Ok(Some(EntryChoiceFrame {
                revision: self.revision,
                chooser: pending.chooser,
                object: pending.object,
                rule: pending.rule,
                eligible_reveals,
                card_names,
            }));
        }
        Ok(None)
    }

    pub(super) fn prune_stale_attached_choices(&mut self) {
        while let Some(front) = self.pending_attached_choices.front() {
            let valid_object = self
                .window
                .cards()
                .get(front.object)
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                && self.copiable_program(front.object).is_some();
            if !valid_object {
                self.pending_attached_choices.pop_front();
                continue;
            }
            if matches!(
                front.rule,
                crate::land::EntryTap::ChooseCardName
                    | crate::land::EntryTap::ChooseNonlandCardName
                    | crate::land::EntryTap::ChooseCreatureCardName
            ) && let Some(def) = self.copiable_program(front.object)
                && self
                    .entry_card_names_for(front.rule, def)
                    .is_none_or(|table| table.options().is_empty())
            {
                self.pending_attached_choices.pop_front();
                continue;
            }
            if let crate::land::EntryTap::ChooseLinkedExileCard { creature_only } = front.rule
                && self
                    .linked_exile_choice_candidates(front.object, creature_only)
                    .is_empty()
            {
                self.pending_attached_choices.pop_front();
                continue;
            }
            break;
        }
    }

    pub(super) fn apply_attached_choice(
        &mut self,
        pending: PendingAttachedChoice,
        choice: crate::land::EntryChoice,
        bound: &EntryChoiceFrame,
    ) -> Result<(), EffectError> {
        match (pending.rule, choice) {
            (
                crate::land::EntryTap::ChooseColor | crate::land::EntryTap::ChooseColorExcept(_),
                crate::land::EntryChoice::Color(mana),
            ) => {
                self.entry_color_choices.insert(pending.object, mana);
                if let Some(color) = mana.color() {
                    self.characteristics
                        .entry_color_choices
                        .insert(pending.object, color);
                }
            }
            (
                crate::land::EntryTap::ChooseCreatureType,
                crate::land::EntryChoice::CreatureType(kind),
            ) => {
                self.entry_creature_type_choices
                    .insert(pending.object, kind);
            }
            (
                crate::land::EntryTap::ChooseCardName
                | crate::land::EntryTap::ChooseNonlandCardName
                | crate::land::EntryTap::ChooseCreatureCardName,
                crate::land::EntryChoice::CardName(index),
            ) => {
                let Some(card_name) = bound.card_names().get(index.0) else {
                    return Err(EffectError::IllegalTarget);
                };
                self.characteristics
                    .named_cards
                    .insert(pending.object, card_name.as_str().to_owned());
            }
            (
                crate::land::EntryTap::ChooseCardType | crate::land::EntryTap::ChooseBasicLandType,
                crate::land::EntryChoice::OptionIndex(idx),
            ) => {
                self.characteristics
                    .entry_option_choices
                    .insert(pending.object, idx);
            }
            (
                crate::land::EntryTap::ChooseLinkedExileCard { .. },
                crate::land::EntryChoice::Reveal(Some(card_id)),
            ) => {
                if !bound.eligible_reveals.contains(&card_id) {
                    return Err(EffectError::IllegalTarget);
                }
                let Some(donor_card) = self.window.cards().get(card_id) else {
                    return Err(EffectError::IllegalTarget);
                };
                let Some(donor_program) = donor_card.base_program(&self.programs).cloned() else {
                    return Err(EffectError::InconsistentProgram);
                };
                self.characteristics
                    .record_entry_chosen_permanent(pending.object, card_id);
                self.characteristics
                    .record_entry_chosen_permanent_snapshot(pending.object, donor_program);
            }
            _ => return Err(EffectError::IllegalTarget),
        }
        Ok(())
    }
    pub(super) fn token_equipment_selection(
        &self,
    ) -> Result<Option<ResolutionSelectionFrame>, EffectError> {
        if !matches!(
            self.current_instruction()?,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateAndAttach { .. }
                    )
                )
        ) {
            return Err(EffectError::InconsistentProgram);
        }
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let controller = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?
            .controller();
        let current = self.evaluated_characteristics()?;
        let can_attach = |equipment: &ObjectCharacteristics, token: ObjectId| {
            current
                .get(token)
                .is_some_and(|card| card.zone == ObjectZone::Battlefield)
                && self.attachment_permitted(equipment, Some(TargetRef::Object(token)), &current)
        };
        let domain = if let Some(equipment) = cursor.chosen_token_equipment {
            let Some(equipment) = current.get(equipment) else {
                return Ok(None);
            };
            cursor
                .last_created_tokens
                .iter()
                .copied()
                .filter(|token| can_attach(equipment, *token))
                .collect::<Vec<_>>()
        } else {
            current
                .objects
                .values()
                .filter(|equipment| {
                    equipment.zone == ObjectZone::Battlefield
                        && equipment.controller == Some(controller)
                        && self.attachment_kind(equipment.object) == Some(AttachmentKind::Equipment)
                        && cursor
                            .last_created_tokens
                            .iter()
                            .any(|token| can_attach(equipment, *token))
                })
                .map(|equipment| equipment.object)
                .collect()
        };
        Ok((!domain.is_empty()).then(|| {
            ResolutionSelectionFrame::equipment(
                self.revision,
                cursor.entry,
                cursor.instruction,
                controller,
                domain,
                cursor.chosen_token_equipment.is_some(),
            )
        }))
    }
    pub(super) fn resume_token_equipment(
        &self,
        expected: u64,
        frame: &ResolutionSelectionFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.token_equipment_selection()?.as_ref() != Some(frame) {
            return Err(EffectError::WrongResolutionFrame);
        }
        if frame.chooser() != actor {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::SelectResolution(objects) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        if objects.len() < frame.minimum()
            || objects.len() > 1
            || objects
                .iter()
                .any(|object| !frame.domain().contains(object))
        {
            return Err(EffectError::IllegalTarget);
        }
        let mut next = self.clone();
        let mut journal = RulesJournal::default();
        if let Some(equipment) = next
            .resolution_cursor()
            .and_then(|cursor| cursor.chosen_token_equipment)
        {
            let old = next.rules_snapshot(None)?;
            if let Some(change) = next.attach_at_cut(
                frame.entry(),
                equipment,
                TargetRef::Object(objects[0]),
                &old.view().evaluated,
            )? {
                next.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: frame.entry(),
                        instruction: frame.instruction(),
                    },
                    &old,
                    None,
                    &mut journal,
                    |_, _, _| Ok(vec![change]),
                )?;
            }
            let cursor = next
                .resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?;
            cursor.chosen_token_equipment = None;
            cursor.last_created_tokens.clear();
            next.advance_instruction()?;
        } else if let Some(equipment) = objects.first() {
            next.resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?
                .chosen_token_equipment = Some(*equipment);
        } else {
            next.advance_instruction()?;
        }
        next.revision = revision;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            journal,
        )
    }

    pub(super) fn attachment_permitted(
        &self,
        attachment: &ObjectCharacteristics,
        host: Option<TargetRef>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let Some(host) = host else { return false };
        let is_already_attached =
            self.characteristics.attachments.get(&attachment.object) == Some(&host);
        let attachment_kind = self.attachment_kind(attachment.object);
        let (retained_protection, retained_cant_be_enchanted) = match (is_already_attached, host) {
            (true, TargetRef::Object(host_id)) => {
                evaluated.get(host_id).map_or((false, false), |view| {
                    let mut prot = false;
                    let mut cant_ench = false;
                    for rule in &view.retained_attachment_rules {
                        if rule
                            .controller
                            .is_some_and(|c| attachment.controller != Some(c))
                        {
                            continue;
                        }
                        match attachment_kind {
                            Some(AttachmentKind::Aura(_)) => {
                                if rule.exempt_protection {
                                    prot = true;
                                }
                                if rule.exempt_cant_be_enchanted {
                                    cant_ench = true;
                                }
                            }
                            Some(AttachmentKind::Equipment)
                                if rule.include_equipment && rule.exempt_protection =>
                            {
                                prot = true;
                            }
                            _ => {}
                        }
                    }
                    (prot, cant_ench)
                })
            }
            _ => (false, false),
        };
        let exempt_from_protection = retained_protection
            || matches!(
                host,
                TargetRef::Object(host_id)
                    if evaluated
                        .get(host_id)
                        .is_some_and(|view| view.protection_exempt_attachments.contains(&attachment.object))
            );
        let blocked_other_aura = match attachment_kind {
            Some(AttachmentKind::Aura(_)) => matches!(
                host,
                TargetRef::Object(host_id)
                    if evaluated.get(host_id).is_some_and(|view| {
                        (view.cannot_be_enchanted && !retained_cant_be_enchanted)
                            || view
                                .cannot_be_enchanted_by_other_auras
                                .iter()
                                .any(|&exempt_src| exempt_src != attachment.object)
                    })
            ),
            Some(AttachmentKind::Equipment) => matches!(
                host,
                TargetRef::Object(host_id)
                    if evaluated
                        .get(host_id)
                        .is_some_and(|view| view.cannot_be_equipped)
            ),
            _ => false,
        };
        if attachment.has_type(CardType::Battle)
            || blocked_other_aura
            || (!exempt_from_protection
                && self.protected_from_attachment(
                    host,
                    &super::protection::ProtectionSource::from(attachment),
                    evaluated,
                ))
        {
            return false;
        }
        if host == TargetRef::Object(attachment.object)
            || (attachment.is_creature()
                && !(self.attachment_kind(attachment.object) == Some(AttachmentKind::Equipment)
                    && Self::has_reconfigure(attachment)))
        {
            return false;
        }
        match attachment
            .attachment_kind
            .clone()
            .or_else(|| self.attachment_kind(attachment.object))
        {
            Some(AttachmentKind::Aura(enchant)) if attachment.has_type(CardType::Enchantment) => {
                let enchant = *enchant;
                if enchant == EnchantRestriction::CreaturePutOntoBattlefieldBySource {
                    let TargetRef::Object(host_id) = host else {
                        return false;
                    };
                    if self
                        .characteristics
                        .source_returned_permanent
                        .get(&attachment.object)
                        != Some(&host_id)
                    {
                        return false;
                    }
                }
                attachment
                    .controller
                    .is_some_and(|actor| self.enchant_permits(enchant, host, actor, evaluated))
            }
            Some(kind @ (AttachmentKind::Equipment | AttachmentKind::Fortification))
                if attachment.has_type(CardType::Artifact) =>
            {
                if !attachment.controller.is_some_and(|actor| {
                    self.target_within_range_of_influence(actor, host, evaluated)
                }) {
                    return false;
                }
                let target = if kind == AttachmentKind::Equipment {
                    CardType::Creature
                } else {
                    CardType::Land
                };
                let TargetRef::Object(object) = host else {
                    return false;
                };
                let Some(view) = evaluated.get(object) else {
                    return false;
                };
                let host_type_ok = view.has_type(target)
                    || (kind == AttachmentKind::Equipment
                        && !is_already_attached
                        && view.has_type(CardType::Planeswalker)
                        && attachment.printed_text.activated.iter().any(|ab| {
                            attachment.abilities.activated.contains(&ab.id)
                                && ab.body.instructions.iter().any(|op| {
                                    matches!(
                                        op,
                                        crate::program::Instruction::MutateObject(spec)
                                            if matches!(
                                                spec.op,
                                                crate::toolbox::ObjectMutation::Attach(
                                                    crate::toolbox::AttachOp::ToObject {
                                                        ability: Some(crate::attachment::AttachAbility::Equip),
                                                        ..
                                                    }
                                                )
                                            )
                                    )
                                })
                                && matches!(*ab.body.target,
                                    crate::program::BodyTarget::Object { filter, .. }
                                        if attachment.controller.is_some_and(|ctrl| {
                                            self.matches_object_filter(
                                                filter,
                                                view,
                                                ctrl,
                                                Some(attachment.object),
                                                &BTreeSet::new(),
                                                evaluated,
                                            )
                                        })
                                )
                        }));
                if view.zone != ObjectZone::Battlefield || !host_type_ok {
                    return false;
                }
                let excluded = BTreeSet::new();
                for rule in attachment.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::AttachmentRestriction(filter),
                        ..
                    } = rule
                    {
                        let Some(actor) = attachment.controller else {
                            return false;
                        };
                        if !self.matches_object_filter(
                            **filter,
                            view,
                            actor,
                            Some(attachment.object),
                            &excluded,
                            evaluated,
                        ) {
                            return false;
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }
}
