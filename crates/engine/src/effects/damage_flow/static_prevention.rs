//! Static noncombat prevention participates in ordinary replacement ordering.
use super::*;
use crate::damage::DamageAttemptId;

fn roll_static_damage_die(
    revision: u64,
    turn_number: u64,
    extra_ignores: (usize, usize),
    roller: SeatId,
    source_raw: u64,
    salt: u64,
    sides: std::num::NonZeroU8,
) -> (i64, Vec<u16>) {
    let (extra_ignore_lowest, extra_ignore_highest) = extra_ignores;
    let total_rolls = 1usize
        .saturating_add(extra_ignore_lowest)
        .saturating_add(extra_ignore_highest)
        .min(64);
    let side_count = u64::from(sides.get());
    let mut all_rolls = Vec::with_capacity(total_rolls);
    for roll_idx in 0..total_rolls {
        let mut z = revision.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ turn_number.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ source_raw.wrapping_mul(0x94D0_49BB_1331_11EB)
            ^ u64::from(roller.0).wrapping_mul(0xD6E8_FEB8_6659_FD93)
            ^ salt.wrapping_mul(0xA24B_AED4_963E_E407)
            ^ (roll_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let val = u16::try_from((z % side_count) + 1).unwrap_or(u16::from(sides.get()));
        all_rolls.push(val);
    }
    let mut kept = all_rolls.clone();
    for _ in 0..extra_ignore_lowest {
        if kept.len() <= 1 {
            break;
        }
        if let Some((min_idx, _)) = kept.iter().enumerate().min_by_key(|&(_, &v)| v) {
            kept.remove(min_idx);
        }
    }
    for _ in 0..extra_ignore_highest {
        if kept.len() <= 1 {
            break;
        }
        if let Some((max_idx, _)) = kept.iter().enumerate().max_by_key(|&(_, &v)| v) {
            kept.remove(max_idx);
        }
    }
    let delta = i64::from(kept.first().copied().unwrap_or(1));
    (delta, all_rolls)
}

impl EffectWindow {
    pub(super) fn static_prevention_applications(
        &self,
        evaluated: &EvaluatedCharacteristics,
        batch: &ActiveDamageBatch,
    ) -> BTreeMap<DamageApplication, Vec<DamageAttemptId>> {
        let mut out = BTreeMap::<_, Vec<_>>::new();
        for source in evaluated
            .objects
            .values()
            .filter(|source| source.zone == ObjectZone::Battlefield)
        {
            for rule in source
                .printed_text
                .continuous
                .iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
                .filter(|rule| {
                    source.abilities.continuous == Some(rule.id())
                        || source
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&rule.id())
                })
            {
                let Some(controller) = source.controller else {
                    continue;
                };
                let exiles = matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule:
                            crate::characteristics::StaticDamageRule::PreventIncomingCombatAndExile,
                        ..
                    }
                );
                let removes_counter = matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule: crate::characteristics::StaticDamageRule::PreventIncomingRemovePlusOne
                            | crate::characteristics::StaticDamageRule::PreventIncomingRemovePlusOneIfCounter
                            | crate::characteristics::StaticDamageRule::PreventIncomingRemoveNPlusOne,
                        ..
                    }
                );
                let mills = matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule:
                            crate::characteristics::StaticDamageRule::ReplaceSubtypeCombatWithMill(
                                _
                            ),
                        ..
                    }
                );
                for component in batch.components().filter(|component| {
                    component.remaining().is_positive()
                        && (exiles || removes_counter || mills || component.can_prevent_damage())
                }) {
                    let target = component.attempt().target;
                    let protected = match rule {
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::ReplaceSubtypeCombatWithMill(subtype), .. }
                        if batch.kind() == DamageKind::Combat && matches!(target, DamageRecipient::Player(_)) =>
                        matches!(component.attempt().source.id(), crate::damage::DamageSourceId::Object(id)
                            if evaluated.get(id).is_some_and(|dealer|
                                dealer.zone == ObjectZone::Battlefield && dealer.controller == Some(controller)
                                && dealer.current_creature_subtypes.contains(subtype))),
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule:
                            crate::characteristics::StaticDamageRule::PreventIncomingRemovePlusOne
                            | crate::characteristics::StaticDamageRule::PreventIncomingRemoveNPlusOne,
                        ..
                    } => matches!(
                        target,
                        DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id)
                            if id == source.object
                    ),
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule:
                            crate::characteristics::StaticDamageRule::PreventIncomingRemovePlusOneIfCounter,
                        ..
                    } => {
                        self.characteristics.counters(source.object).plus_one.is_positive()
                            && matches!(
                                target,
                                DamageRecipient::Creature(id)
                                    | DamageRecipient::Planeswalker(id)
                                    | DamageRecipient::Battle(id)
                                    if id == source.object
                            )
                    }
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule:
                            crate::characteristics::StaticDamageRule::PreventIncomingCombatToSource,
                        ..
                    } if batch.kind() == DamageKind::Combat => matches!(
                        target,
                        DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id)
                            if id == source.object
                    ),
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::PreventIncomingCombatAndExile, .. } if batch.kind() == DamageKind::Combat =>
                        matches!(target, DamageRecipient::Creature(id) | DamageRecipient::Planeswalker(id) | DamageRecipient::Battle(id) if id == source.object),
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::PreventEnchantedCreature { combat_only: true }, .. } if batch.kind() == DamageKind::Combat =>
                        matches!(source.attached_to, Some(TargetRef::Object(host))
                            if evaluated.get(host).is_some_and(|object| object.zone == ObjectZone::Battlefield && object.is_creature())
                                && (component.attempt().source.id() == crate::damage::DamageSourceId::Object(host)
                                    || target == DamageRecipient::Creature(host))),
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::PreventEnchantedCreature { combat_only: false }, .. } =>
                        matches!(source.attached_to, Some(TargetRef::Object(host))
                            if component.attempt().source.id() == crate::damage::DamageSourceId::Object(host)
                                && evaluated.get(host).is_some_and(|object| object.zone == ObjectZone::Battlefield && object.is_creature())),
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::PreventSourceCombat, .. } if batch.kind() == DamageKind::Combat =>
                        component.attempt().source.id() == crate::damage::DamageSourceId::Object(source.object)
                            || matches!(target, DamageRecipient::Creature(id) | DamageRecipient::Planeswalker(id) | DamageRecipient::Battle(id) if id == source.object),
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::PreventNoncombat, .. } if batch.kind() == DamageKind::Noncombat => match target {
                        DamageRecipient::Player(player) => player == controller,
                        DamageRecipient::Creature(id) | DamageRecipient::Planeswalker(id) | DamageRecipient::Battle(id) => id != source.object
                            && evaluated.get(id).is_some_and(|view| view.zone == ObjectZone::Battlefield && view.controller == Some(controller)),
                    },
                    crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::PreventCombatToAttackingArtifacts, .. } if batch.kind() == DamageKind::Combat =>
                        matches!(target, DamageRecipient::Creature(id) | DamageRecipient::Planeswalker(id) | DamageRecipient::Battle(id) if evaluated.get(id)
                            .is_some_and(|view| view.zone == ObjectZone::Battlefield && view.controller == Some(controller)
                                && view.is_creature() && view.has_type(CardType::Artifact) && view.attacking)),
                    _ => false,
                };
                    if protected {
                        let application = DamageApplication {
                            effect: if mills {
                                DamageEffectId::CombatDamageToMill(source.object, rule.id())
                            } else if exiles {
                                DamageEffectId::StaticPreventionWithExile(source.object, rule.id())
                            } else if removes_counter {
                                DamageEffectId::RemovePlusOneToPreventDamage(
                                    source.object,
                                    rule.id(),
                                )
                            } else {
                                DamageEffectId::StaticPrevention(source.object)
                            },
                            scope: DamageScope::Recipient(target),
                        };
                        if !batch.consumed_shields().contains(&application) {
                            out.entry(application)
                                .or_default()
                                .push(component.attempt().id);
                        }
                    }
                }
            }
        }
        // CR 122.1c: If a permanent with a shield counter on it would be dealt damage,
        // prevent that damage and remove a shield counter from it.
        for component in batch
            .components()
            .filter(|c| c.remaining().is_positive() && c.can_prevent_damage())
        {
            let target = component.attempt().target;
            let (DamageRecipient::Creature(id)
            | DamageRecipient::Planeswalker(id)
            | DamageRecipient::Battle(id)) = target
            else {
                continue;
            };
            if evaluated.get(id).is_some_and(|p| {
                p.zone == ObjectZone::Battlefield
                    && p.is_creature()
                    && p.attacking
                    && p.has_keyword(KeywordAbility::Hope)
            }) {
                let application = DamageApplication {
                    effect: DamageEffectId::StaticPrevention(id),
                    scope: DamageScope::Recipient(target),
                };
                if !batch.consumed_shields().contains(&application) {
                    out.entry(application)
                        .or_default()
                        .push(component.attempt().id);
                }
            }
            if evaluated
                .get(id)
                .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                && self.counters_of_kind(id, CounterKind::Shield).is_positive()
            {
                let application = DamageApplication {
                    effect: DamageEffectId::ShieldCounter(id),
                    scope: DamageScope::Recipient(target),
                };
                if !batch.consumed_shields().contains(&application) {
                    out.entry(application)
                        .or_default()
                        .push(component.attempt().id);
                }
            }
        }
        out
    }

    pub(super) fn emblem_cap_applications(
        &self,
        evaluated: &EvaluatedCharacteristics,
        batch: &ActiveDamageBatch,
    ) -> BTreeMap<DamageApplication, Vec<DamageAttemptId>> {
        let mut groups = BTreeMap::<DamageApplication, Vec<DamageAttemptId>>::new();
        for emblem in self.characteristics.emblems.values().filter(|emblem| {
            matches!(
                emblem.definition,
                crate::emblem::EmblemDefinition::PreventAllButOne
            )
        }) {
            for component in batch
                .components()
                .filter(|component| component.can_prevent_damage())
            {
                let target = component.attempt().target;
                let protected = match target {
                    DamageRecipient::Player(player) => player == emblem.controller,
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => evaluated.get(id).is_some_and(|object| {
                        object.zone == ObjectZone::Battlefield
                            && object.controller == Some(emblem.controller)
                            && object.has_type(CardType::Planeswalker)
                    }),
                };
                if protected {
                    let application = DamageApplication {
                        effect: DamageEffectId::EmblemCap {
                            emblem: emblem.id,
                            source: component.attempt().source.id(),
                        },
                        scope: DamageScope::Recipient(target),
                    };
                    if !batch.consumed_shields().contains(&application) {
                        groups
                            .entry(application)
                            .or_default()
                            .push(component.attempt().id);
                    }
                }
            }
        }
        groups.retain(|_, ids| {
            ids.iter()
                .filter_map(|id| batch.component(*id))
                .fold(RulesInteger::from(0), |sum, component| {
                    sum.plus(component.remaining())
                })
                > 1.into()
        });
        groups
    }
    pub(super) fn apply_emblem_cap(
        &mut self,
        application: DamageApplication,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let (DamageEffectId::EmblemCap { emblem, source }, DamageScope::Recipient(recipient)) =
            (application.effect, application.scope)
        else {
            return Err(EffectError::WrongDamageFrame);
        };
        let before = self.rules_snapshot(None)?;
        let batch = self.pending_damage().ok_or(EffectError::WrongDamageFrame)?;
        let eligible = self
            .emblem_cap_applications(&before.view().evaluated, batch)
            .remove(&application)
            .ok_or(DamageError::InapplicableEffect)?;
        let Some(PendingWork::Damage(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongDamageFrame);
        };
        let allocations = work.batch.prevent_all_but_one(application, eligible)?;
        let prevented = Self::allocations_total(&allocations);
        let batch = work.batch.id();
        let stage = work.batch.stage();
        self.record_resolution_damage_prevented(&prevented);
        self.emit_from(
            EventCause::DamageAdjusted { batch },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::EmblemDamagePrevented {
                    emblem,
                    source,
                    batch,
                    stage,
                    recipient,
                    allocations,
                }])
            },
        )
    }

    pub(super) fn apply_static_prevention(
        &mut self,
        application: DamageApplication,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let source = match application.effect {
            DamageEffectId::StaticPrevention(source)
            | DamageEffectId::StaticPreventionWithExile(source, _)
            | DamageEffectId::CombatDamageToMill(source, _)
            | DamageEffectId::RemovePlusOneToPreventDamage(source, _)
            | DamageEffectId::ShieldCounter(source) => source,
            _ => return Err(EffectError::WrongDamageFrame),
        };
        let DamageScope::Recipient(recipient) = application.scope else {
            return Err(EffectError::WrongDamageFrame);
        };
        let before = self.rules_snapshot(None)?;
        let batch = self.pending_damage().ok_or(EffectError::WrongDamageFrame)?;
        let eligible = self
            .static_prevention_applications(&before.view().evaluated, batch)
            .remove(&application)
            .ok_or(DamageError::InapplicableEffect)?;
        let Some(PendingWork::Damage(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongDamageFrame);
        };
        let allocations = match application.effect {
            DamageEffectId::CombatDamageToMill(..) => {
                let DamageRecipient::Player(player) = recipient else {
                    return Err(EffectError::WrongDamageFrame);
                };
                let allocations = work
                    .batch
                    .replace_damage_with_library_move(recipient, eligible)?;
                let amount = allocations
                    .iter()
                    .fold(0.into(), |total: RulesInteger, row| total.plus(&row.amount));
                work.followups.push_back(DamageFollowup::LibraryTop {
                    player,
                    amount,
                    mill: true,
                });
                let batch = work.batch.id();
                let stage = work.batch.stage();
                return self.emit_from(
                    EventCause::DamageAdjusted { batch },
                    &before,
                    None,
                    append,
                    |_, _, _| {
                        Ok(vec![RulesOccurrence::DamageReplacedWithMill {
                            source,
                            batch,
                            stage,
                            player,
                            allocations,
                        }])
                    },
                );
            }
            DamageEffectId::StaticPreventionWithExile(..) => {
                let player = before
                    .view()
                    .evaluated
                    .get(source)
                    .and_then(|view| view.controller)
                    .ok_or(EffectError::WrongDamageFrame)?;
                let (allocations, amount) = work
                    .batch
                    .prevent_all_with_followup(application, &eligible)?;
                work.followups.push_back(DamageFollowup::LibraryTop {
                    player,
                    amount,
                    mill: false,
                });
                allocations
            }
            DamageEffectId::RemovePlusOneToPreventDamage(_, rule_id) => {
                let (allocations, amount) = work
                    .batch
                    .prevent_all_with_followup(application, &eligible)?;
                let remove_n = before
                    .view()
                    .evaluated
                    .get(source)
                    .is_some_and(|perm| {
                        perm.printed_text
                            .continuous
                            .iter()
                            .chain(&perm.printed_text.additional_battlefield_abilities)
                            .any(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::DamageRule {
                                        id,
                                        rule: crate::characteristics::StaticDamageRule::PreventIncomingRemoveNPlusOne,
                                    } if *id == rule_id
                                )
                            })
                    });
                work.followups
                    .push_back(DamageFollowup::RemovePlusOneCounter {
                        object: source,
                        count: if remove_n { amount } else { 1.into() },
                    });
                allocations
            }
            DamageEffectId::ShieldCounter(..) => {
                let (allocations, _) = work
                    .batch
                    .prevent_all_with_followup(application, &eligible)?;
                work.followups
                    .push_back(DamageFollowup::RemoveShieldCounter(source));
                allocations
            }
            _ => work.batch.prevent_all(recipient, eligible)?,
        };
        let prevented = Self::allocations_total(&allocations);
        let batch = work.batch.id();
        let stage = work.batch.stage();
        self.record_resolution_damage_prevented(&prevented);
        self.emit_from(
            EventCause::DamageAdjusted { batch },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::StaticDamagePrevented {
                    source,
                    batch,
                    stage,
                    recipient,
                    allocations,
                }])
            },
        )
    }
}

struct PreventFollowupContext {
    batch: crate::damage::DamageBatchId,
    source_object: Option<ObjectId>,
    source_damage: Option<crate::damage::DamageSource>,
    source_entry: Option<StackEntryId>,
    ability_id: crate::characteristics::StaticAbilityId,
    rule_controller: SeatId,
    target_recipient: DamageRecipient,
    damage_source_object: Option<ObjectId>,
    damage_source_controller: SeatId,
    bound_target: Option<TargetRef>,
    prevented: RulesInteger,
    attempted: RulesInteger,
}

impl EffectWindow {
    fn allocations_total(allocations: &[DamageAllocation]) -> RulesInteger {
        allocations
            .iter()
            .fold(RulesInteger::from(0), |sum, row| sum.plus(&row.amount))
    }

    fn pending_removed_counters(
        followups: &VecDeque<DamageFollowup>,
        object: ObjectId,
        kind: CounterKind,
    ) -> RulesInteger {
        followups
            .iter()
            .fold(RulesInteger::from(0), |sum, followup| match followup {
                DamageFollowup::RemoveCounters {
                    object: target,
                    kind: k,
                    count,
                } if *target == object && *k == kind => sum.plus(count),
                DamageFollowup::RemovePlusOneCounter {
                    object: target,
                    count,
                } if *target == object && kind == CounterKind::PlusOne => sum.plus(count),
                DamageFollowup::RemoveShieldCounter(target)
                    if *target == object && kind == CounterKind::Shield =>
                {
                    sum.plus(&1.into())
                }
                _ => sum,
            })
    }

    fn queue_damage_prevent_followup(
        cards: &GameObjects,
        programs: &BTreeMap<CardId, Program>,
        evaluated: &EvaluatedCharacteristics,
        followups: &mut VecDeque<DamageFollowup>,
        followup: crate::characteristics::DamagePreventFollowup,
        ctx: PreventFollowupContext,
    ) {
        let runs_on_unpreventable = followup.applies_when_unpreventable();
        if !ctx.prevented.is_positive() && !(runs_on_unpreventable && ctx.attempted.is_positive()) {
            return;
        }
        match followup {
            crate::characteristics::DamagePreventFollowup::PutCountersOnRecipient {
                kind,
                per_prevented,
                use_attempted,
            } => {
                let count = if !per_prevented {
                    1.into()
                } else if use_attempted {
                    ctx.attempted
                } else {
                    ctx.prevented
                };
                followups.push_back(DamageFollowup::PutCounters {
                    target: ctx.target_recipient,
                    kind,
                    count,
                });
            }
            crate::characteristics::DamagePreventFollowup::RemoveCountersFromSource {
                kind,
                per_prevented,
                use_attempted,
            } => {
                if let Some(object) = ctx.source_object {
                    let count = if !per_prevented {
                        1.into()
                    } else if use_attempted {
                        ctx.attempted
                    } else {
                        ctx.prevented
                    };
                    followups.push_back(DamageFollowup::RemoveCounters {
                        object,
                        kind,
                        count,
                    });
                }
            }
            crate::characteristics::DamagePreventFollowup::InlineBody(body) => {
                let subject = if ctx.source_object.is_some()
                    && ctx.damage_source_object == ctx.source_object
                {
                    match ctx.target_recipient {
                        crate::damage::DamageRecipient::Creature(id)
                        | crate::damage::DamageRecipient::Planeswalker(id)
                        | crate::damage::DamageRecipient::Battle(id) => Some(id),
                        crate::damage::DamageRecipient::Player(_) => ctx.damage_source_object,
                    }
                } else {
                    ctx.damage_source_object
                };
                // When the dealer itself grants prevention, its controller
                // and the recipient are separate participants in the event.
                let related = match ctx.target_recipient {
                    DamageRecipient::Player(recipient)
                        if ctx.source_object.is_some()
                            && ctx.source_object == ctx.damage_source_object =>
                    {
                        recipient
                    }
                    _ => ctx.damage_source_controller,
                };
                followups.push_back(DamageFollowup::InlineBody {
                    replacement: Box::new(
                        crate::effects::event_replacement::EventBodyReplacement {
                            source: ctx.source_object,
                            ability: ctx.ability_id,
                            controller: ctx.rule_controller,
                            affected_player: related,
                            optional: false,
                            body: *body,
                        },
                    ),
                    subject,
                    target: ctx.bound_target,
                    prevented: ctx.prevented,
                    attempted: Some(ctx.attempted),
                });
            }
            crate::characteristics::DamagePreventFollowup::DealPreventedToSourceController => {
                let damage_source = ctx.source_damage.or_else(|| {
                    ctx.source_object.and_then(|id| {
                        cards
                            .get(id)
                            .map(|card| crate::damage::DamageSource::Object {
                                object: card.clone(),
                                controller: ctx.rule_controller,
                            })
                    })
                });
                let Some(source) = damage_source else {
                    return;
                };
                let obj_id = match &source {
                    crate::damage::DamageSource::Object { object, .. } => Some(object.id()),
                    _ => ctx.source_object,
                };
                let (colors, keywords, creature_types, card_types, is_creature) =
                    if let Some(view) = obj_id.and_then(|id| evaluated.get(id)) {
                        (
                            view.current_colors.clone(),
                            view.keywords.clone(),
                            view.current_creature_subtypes.clone(),
                            view.current_types.clone(),
                            view.is_creature(),
                        )
                    } else if let Some(program) = obj_id
                        .and_then(|id| cards.get(id))
                        .and_then(GameObject::card_id)
                        .and_then(|cid| programs.get(&cid))
                    {
                        let card_types = program.card_types.clone();
                        (
                            program.defined_colors(),
                            program.printed_keywords.clone(),
                            program.creature_subtypes.clone(),
                            card_types.clone(),
                            card_types.contains(&CardType::Creature),
                        )
                    } else {
                        (
                            BTreeSet::new(),
                            BTreeSet::new(),
                            BTreeSet::new(),
                            BTreeSet::new(),
                            false,
                        )
                    };
                let reflection = crate::damage::DamageReflection {
                    source,
                    colors,
                    keywords,
                    creature_types,
                    card_types,
                    is_creature,
                    target: TargetRef::Player(ctx.damage_source_controller),
                };
                followups.push_back(DamageFollowup::DealDamage {
                    batch: ctx.batch,
                    creator: ctx
                        .source_entry
                        .unwrap_or_else(StackEntryId::entry_replacement_creator),
                    amount: ctx.prevented,
                    reflection: Box::new(reflection),
                });
            }
        }
    }

    pub(super) fn static_damage_modifications(
        &self,
        evaluated: &EvaluatedCharacteristics,
        batch: &ActiveDamageBatch,
    ) -> Result<BTreeMap<DamageApplication, Vec<DamageAttemptId>>, EffectError> {
        let mut applications = BTreeMap::<_, Vec<_>>::new();
        for permanent in evaluated.objects.values() {
            let Some(controller) = permanent.controller else {
                continue;
            };
            let doubles = permanent.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule: crate::characteristics::StaticDamageRule::DoubleToOpponents,
                        ..
                    }
                )
            });
            let halves = permanent.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule: crate::characteristics::StaticDamageRule::PreventHalfIncoming,
                        ..
                    }
                )
            });
            let enchanted = match permanent.attached_to {
                Some(TargetRef::Player(player)) if permanent.has_battlefield_rule(|rule| {
                    matches!(rule, crate::characteristics::StaticContinuousAbility::DamageRule { rule: crate::characteristics::StaticDamageRule::DoubleToEnchantedPlayer, .. })
                }) => Some(player),
                _ => None,
            };
            if batch.kind() == DamageKind::Combat
                && permanent.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::DamageRule {
                            rule: crate::characteristics::StaticDamageRule::DoubleEquippedCombat,
                            ..
                        }
                    )
                })
                && let Some(TargetRef::Object(host)) = permanent.attached_to
                && evaluated
                    .get(host)
                    .is_some_and(|card| card.zone == ObjectZone::Battlefield && card.is_creature())
            {
                use crate::damage::DamageSourceId;
                for component in batch
                    .components()
                    .filter(|component| component.remaining().is_positive())
                {
                    let attempt = component.attempt();
                    let outgoing = attempt.source.id() == DamageSourceId::Object(host);
                    let incoming = matches!(attempt.source.id(), DamageSourceId::Object(source) if source != host)
                        && matches!(attempt.target, DamageRecipient::Creature(id) | DamageRecipient::Planeswalker(id) | DamageRecipient::Battle(id) if id == host);
                    for (matches, effect) in [
                        (
                            outgoing,
                            DamageEffectId::DoubleDamageFromEquippedCreature(permanent.object),
                        ),
                        (
                            incoming,
                            DamageEffectId::DoubleDamageToEquippedCreature(permanent.object),
                        ),
                    ] {
                        let application = DamageApplication {
                            effect,
                            scope: DamageScope::Component(attempt.id),
                        };
                        if matches && !batch.consumed_shields().contains(&application) {
                            applications
                                .entry(application)
                                .or_default()
                                .push(attempt.id);
                        }
                    }
                }
            }
            for ability in permanent
                .printed_text
                .continuous
                .iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                let active = permanent.abilities.continuous == Some(ability.id())
                    || permanent
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !active {
                    continue;
                }
                match ability {
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        id: rule_id,
                        rule:
                            crate::characteristics::StaticDamageRule::RedirectPlayerDamageToSource {
                                include_other_permanents,
                            },
                    } => {
                        let dest_ok = permanent.is_creature()
                            || permanent.has_type(CardType::Planeswalker)
                            || permanent.has_type(CardType::Battle);
                        if !dest_ok {
                            continue;
                        }
                        for component in batch
                            .components()
                            .filter(|component| component.remaining().is_positive())
                        {
                            let attempt = component.attempt();
                            let matches_target = match attempt.target {
                                DamageRecipient::Player(p) => p == controller,
                                DamageRecipient::Creature(id)
                                | DamageRecipient::Planeswalker(id)
                                | DamageRecipient::Battle(id) => {
                                    *include_other_permanents
                                        && id != permanent.object
                                        && evaluated.get(id).is_some_and(|v| {
                                            v.zone == ObjectZone::Battlefield
                                                && v.controller == Some(controller)
                                        })
                                }
                            };
                            if !matches_target {
                                continue;
                            }
                            let application = DamageApplication {
                                effect: DamageEffectId::StaticModify(permanent.object, *rule_id),
                                scope: DamageScope::Component(attempt.id),
                            };
                            if !batch.consumed_shields().contains(&application) {
                                applications
                                    .entry(application)
                                    .or_default()
                                    .push(attempt.id);
                            }
                        }
                        continue;
                    }
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        id: rule_id,
                        rule:
                            crate::characteristics::StaticDamageRule::RedirectPlayerDamageToEnchanted,
                    } => {
                        let Some(TargetRef::Object(host)) = permanent.attached_to else {
                            continue;
                        };
                        if !evaluated
                            .get(host)
                            .is_some_and(|v| v.zone == ObjectZone::Battlefield && v.is_creature())
                        {
                            continue;
                        }
                        for component in batch
                            .components()
                            .filter(|component| component.remaining().is_positive())
                        {
                            let attempt = component.attempt();
                            if attempt.target != DamageRecipient::Player(controller) {
                                continue;
                            }
                            let application = DamageApplication {
                                effect: DamageEffectId::StaticModify(permanent.object, *rule_id),
                                scope: DamageScope::Component(attempt.id),
                            };
                            if !batch.consumed_shields().contains(&application) {
                                applications
                                    .entry(application)
                                    .or_default()
                                    .push(attempt.id);
                            }
                        }
                        continue;
                    }
                    crate::characteristics::StaticContinuousAbility::DamageRule {
                        id: rule_id,
                        rule:
                            crate::characteristics::StaticDamageRule::RedirectDamage {
                                source: source_filter,
                                from,
                                to,
                                combat_only,
                                ..
                            },
                    } => {
                        if *combat_only && batch.kind() != DamageKind::Combat {
                            continue;
                        }
                        let opponents = self.opponents_of(controller)?;
                        let excluded = BTreeSet::new();
                        for component in batch
                            .components()
                            .filter(|component| component.remaining().is_positive())
                        {
                            let attempt = component.attempt();
                            if let Some(filter) = source_filter {
                                let source_ok = match &attempt.source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        evaluated.get(object.id()).is_some_and(|view| {
                                            self.matches_object_filter(
                                                *filter,
                                                view,
                                                controller,
                                                Some(permanent.object),
                                                &excluded,
                                                evaluated,
                                            )
                                        })
                                    }
                                    _ => false,
                                };
                                if !source_ok {
                                    continue;
                                }
                            }
                            let affected =
                                self.damage_recipient_controller_at(evaluated, attempt.target)?;
                            let from_ok = self.damage_recipient_matches_static(
                                *from,
                                attempt.target,
                                affected,
                                controller,
                                Some(permanent.object),
                                None,
                                Some(attempt.source.controller()),
                                &opponents,
                                evaluated,
                            );
                            if !from_ok {
                                continue;
                            }
                            let Some(dest) = Self::resolve_redirect_target(
                                *to,
                                controller,
                                Some(permanent.object),
                                None,
                                None,
                                attempt.source.controller(),
                                evaluated,
                            ) else {
                                continue;
                            };
                            if dest == attempt.target {
                                continue;
                            }
                            let application = DamageApplication {
                                effect: DamageEffectId::StaticModify(permanent.object, *rule_id),
                                scope: DamageScope::Component(attempt.id),
                            };
                            if !batch.consumed_shields().contains(&application) {
                                applications
                                    .entry(application)
                                    .or_default()
                                    .push(attempt.id);
                            }
                        }
                        continue;
                    }
                    _ => {}
                }
                let (rule_id, condition, source_filter, source_controller, recipient, kind, op) =
                    match ability {
                        crate::characteristics::StaticContinuousAbility::DamageRule {
                            id: rule_id,
                            rule:
                                crate::characteristics::StaticDamageRule::ModifyDamage {
                                    source: source_filter,
                                    source_controller,
                                    recipient,
                                    kind,
                                    op,
                                },
                        } => (
                            rule_id,
                            None,
                            source_filter,
                            source_controller,
                            recipient,
                            kind,
                            op,
                        ),
                        crate::characteristics::StaticContinuousAbility::DamageRule {
                            id: rule_id,
                            rule:
                                crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                    condition,
                                    source: source_filter,
                                    source_controller,
                                    recipient,
                                    kind,
                                    op,
                                },
                        } => (
                            rule_id,
                            Some(condition.as_ref()),
                            source_filter,
                            source_controller,
                            recipient,
                            kind,
                            op,
                        ),
                        _ => continue,
                    };
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        Some(permanent.object),
                        controller,
                        None,
                    )
                {
                    continue;
                }
                let kind_matches = match kind {
                    crate::characteristics::StaticDamageKind::Any
                    | crate::characteristics::StaticDamageKind::OtherPermanentSharingColor => true,
                    crate::characteristics::StaticDamageKind::CombatOnly => {
                        batch.kind() == DamageKind::Combat
                    }
                    crate::characteristics::StaticDamageKind::NoncombatOnly => {
                        batch.kind() == DamageKind::Noncombat
                    }
                };
                if !kind_matches {
                    continue;
                }
                match op {
                    crate::characteristics::StaticDamageOp::PreventUpToExpr(expr) => {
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
                            controller,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        if !crate::characteristics::eval_world_value_expr(&ctx, expr).is_positive()
                        {
                            continue;
                        }
                    }
                    crate::characteristics::StaticDamageOp::PreventAndFollowup { mode, .. } => {
                        match mode {
                            crate::characteristics::DamagePreventMode::UpTo(0) => continue,
                            crate::characteristics::DamagePreventMode::UpToSourceCounters(
                                counter_kind,
                            ) => {
                                let pending_removed = match &self.pending_work {
                                    Some(PendingWork::Damage(work)) => {
                                        Self::pending_removed_counters(
                                            &work.followups,
                                            permanent.object,
                                            *counter_kind,
                                        )
                                    }
                                    _ => 0.into(),
                                };
                                let available = self
                                    .characteristics
                                    .permanent_counter_count(permanent.object, *counter_kind)
                                    .minus(&pending_removed);
                                if !available.is_positive() {
                                    continue;
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                let opponents = self.opponents_of(controller)?;
                let excluded = BTreeSet::new();
                for component in batch
                    .components()
                    .filter(|component| component.remaining().is_positive())
                {
                    if matches!(
                        op,
                        crate::characteristics::StaticDamageOp::PreventAll
                            | crate::characteristics::StaticDamageOp::PreventUpTo(_)
                            | crate::characteristics::StaticDamageOp::PreventUpToExpr(_)
                            | crate::characteristics::StaticDamageOp::PreventAndFollowup { .. }
                            | crate::characteristics::StaticDamageOp::PreventAtMost(_)
                            | crate::characteristics::StaticDamageOp::PreventAllBut(_)
                            | crate::characteristics::StaticDamageOp::PreventHalf { .. }
                    ) && !matches!(
                        op,
                        crate::characteristics::StaticDamageOp::PreventAndFollowup {
                            mode: crate::characteristics::DamagePreventMode::NoneReflect,
                            ..
                        }
                    ) && !matches!(
                        op,
                        crate::characteristics::StaticDamageOp::PreventAndFollowup { followup, .. }
                            if followup.applies_when_unpreventable()
                    ) && !component.can_prevent_damage()
                    {
                        continue;
                    }
                    if matches!(
                        op,
                        crate::characteristics::StaticDamageOp::PreventHalf { round_up: false }
                            | crate::characteristics::StaticDamageOp::PreventAndFollowup {
                                mode: crate::characteristics::DamagePreventMode::Half {
                                    round_up: false,
                                },
                                ..
                            }
                    ) && !component
                        .remaining()
                        .nonnegative_half_rounded_down()
                        .is_positive()
                    {
                        continue;
                    }
                    if let crate::characteristics::StaticDamageOp::PreventAtMost(max) = op
                        && component.remaining() > &RulesInteger::from(i64::from(*max))
                    {
                        continue;
                    }
                    if let crate::characteristics::StaticDamageOp::PreventAllBut(remaining) = op
                        && component.remaining() <= &RulesInteger::from(i64::from(*remaining))
                    {
                        continue;
                    }
                    if let crate::characteristics::StaticDamageOp::FloorToExpr(expr) = op {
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
                            controller,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let floor = crate::characteristics::eval_world_value_expr(&ctx, expr);
                        if !floor.is_positive() || component.remaining() >= &floor {
                            continue;
                        }
                    }
                    let attempt = component.attempt();
                    if matches!(op, crate::characteristics::StaticDamageOp::LeaveOneLoyalty) {
                        let DamageRecipient::Planeswalker(pw_id) = attempt.target else {
                            continue;
                        };
                        let loyalty = self
                            .characteristics
                            .loyalty
                            .get(&pw_id)
                            .cloned()
                            .unwrap_or_else(|| RulesInteger::from(0));
                        if !loyalty.is_positive() || component.remaining() < &loyalty {
                            continue;
                        }
                    }
                    if matches!(
                        kind,
                        crate::characteristics::StaticDamageKind::OtherPermanentSharingColor
                    ) && !Self::damage_attempt_other_permanent_shares_color(attempt, evaluated)
                    {
                        continue;
                    }
                    if matches!(
                        op,
                        crate::characteristics::StaticDamageOp::HealPreviousDamage
                    ) {
                        continue;
                    }
                    if matches!(
                        op,
                        crate::characteristics::StaticDamageOp::ReplaceWithMinusOneCounters
                    ) && !matches!(attempt.target, DamageRecipient::Creature(_))
                    {
                        continue;
                    }
                    let src_ctrl = attempt.source.controller();
                    let src_ctrl_ok = match source_controller {
                        crate::program::PlayerRelation::Controller => src_ctrl == controller,
                        crate::program::PlayerRelation::Opponent => opponents.contains(&src_ctrl),
                        crate::program::PlayerRelation::AnyParticipant => true,
                    };
                    if !src_ctrl_ok {
                        continue;
                    }
                    if let Some(filter) = source_filter
                        && !self.damage_source_matches_object_filter(
                            &attempt.source,
                            *filter,
                            controller,
                            Some(permanent.object),
                            &excluded,
                            evaluated,
                        )
                    {
                        continue;
                    }
                    let affected =
                        self.damage_recipient_controller_at(evaluated, attempt.target)?;
                    let recipient_ok = self.damage_recipient_matches_static(
                        *recipient,
                        attempt.target,
                        affected,
                        controller,
                        Some(permanent.object),
                        None,
                        Some(attempt.source.controller()),
                        &opponents,
                        evaluated,
                    );
                    if !recipient_ok {
                        continue;
                    }
                    let application = DamageApplication {
                        effect: DamageEffectId::StaticModify(permanent.object, *rule_id),
                        scope: DamageScope::Component(attempt.id),
                    };
                    if !batch.consumed_shields().contains(&application) {
                        applications
                            .entry(application)
                            .or_default()
                            .push(attempt.id);
                    }
                }
            }
            if !doubles && !halves && enchanted.is_none() {
                continue;
            }
            let opponents = self.opponents_of(controller)?;
            for component in batch
                .components()
                .filter(|component| component.remaining().is_positive())
            {
                let attempt = component.attempt();
                let affected = self.damage_recipient_controller_at(evaluated, attempt.target)?;
                let doubles_to_player = enchanted
                    .is_some_and(|player| attempt.target == DamageRecipient::Player(player));
                let application = if doubles_to_player || (doubles && opponents.contains(&affected))
                {
                    DamageApplication {
                        effect: DamageEffectId::StaticDouble(permanent.object),
                        scope: DamageScope::Component(attempt.id),
                    }
                } else if halves && affected == controller && component.can_prevent_damage() {
                    DamageApplication {
                        effect: DamageEffectId::StaticHalfPrevention {
                            permanent: permanent.object,
                            source: attempt.source.id(),
                        },
                        scope: DamageScope::Recipient(attempt.target),
                    }
                } else {
                    continue;
                };
                if !batch.consumed_shields().contains(&application) {
                    applications
                        .entry(application)
                        .or_default()
                        .push(attempt.id);
                }
            }
        }
        for active in &self.temporary_rules {
            if active.consumed {
                continue;
            }
            let controller = active.controller;
            let excluded = BTreeSet::new();
            match &active.rule {
                crate::program::TemporaryRuleKind::TemporaryStatic { .. } => {
                    let Some(ability) = self.active_temporary_static(active, evaluated) else {
                        continue;
                    };
                    if let crate::characteristics::StaticContinuousAbility::DamageRule {
                        rule:
                            crate::characteristics::StaticDamageRule::RedirectDamage {
                                source: source_filter,
                                from,
                                to,
                                combat_only,
                                ..
                            },
                        ..
                    } = ability
                    {
                        if *combat_only && batch.kind() != DamageKind::Combat {
                            continue;
                        }
                        let opponents = self.opponents_of(controller)?;
                        let excluded = BTreeSet::new();
                        for component in batch
                            .components()
                            .filter(|component| component.remaining().is_positive())
                        {
                            let attempt = component.attempt();
                            if let Some(chosen_sources) = &active.chosen_damage_sources {
                                if !chosen_sources.contains(&attempt.source.id()) {
                                    continue;
                                }
                            } else if let Some(filter) = source_filter
                                && !self.damage_source_matches_object_filter(
                                    &attempt.source,
                                    *filter,
                                    controller,
                                    active.source_object,
                                    &excluded,
                                    evaluated,
                                )
                            {
                                continue;
                            }
                            let affected =
                                self.damage_recipient_controller_at(evaluated, attempt.target)?;
                            let from_ok = self.damage_recipient_matches_static(
                                *from,
                                attempt.target,
                                affected,
                                controller,
                                active.source_object,
                                active.target,
                                Some(attempt.source.controller()),
                                &opponents,
                                evaluated,
                            );
                            if !from_ok {
                                continue;
                            }
                            let Some(dest) = Self::resolve_redirect_target(
                                *to,
                                controller,
                                active.source_object,
                                active.target,
                                active.second_target,
                                attempt.source.controller(),
                                evaluated,
                            ) else {
                                continue;
                            };
                            if dest == attempt.target {
                                continue;
                            }
                            let application = DamageApplication {
                                effect: DamageEffectId::TemporaryStaticModify(active.id),
                                scope: DamageScope::Component(attempt.id),
                            };
                            if !batch.consumed_shields().contains(&application) {
                                applications
                                    .entry(application)
                                    .or_default()
                                    .push(attempt.id);
                            }
                        }
                        continue;
                    }
                    let (condition, source_filter, source_controller, recipient, kind, op) =
                        match ability {
                            crate::characteristics::StaticContinuousAbility::DamageRule {
                                rule:
                                    crate::characteristics::StaticDamageRule::ModifyDamage {
                                        source: source_filter,
                                        source_controller,
                                        recipient,
                                        kind,
                                        op,
                                    },
                                ..
                            } => (None, source_filter, source_controller, recipient, kind, op),
                            crate::characteristics::StaticContinuousAbility::DamageRule {
                                rule:
                                    crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                        condition,
                                        source: source_filter,
                                        source_controller,
                                        recipient,
                                        kind,
                                        op,
                                    },
                                ..
                            } => (
                                Some(condition.as_ref()),
                                source_filter,
                                source_controller,
                                recipient,
                                kind,
                                op,
                            ),
                            _ => continue,
                        };
                    if let Some(cond) = condition
                        && !self.eval_static_source_condition_at(
                            evaluated,
                            cond,
                            active.source_object,
                            controller,
                            None,
                        )
                    {
                        continue;
                    }
                    let kind_matches = match kind {
                        crate::characteristics::StaticDamageKind::Any
                        | crate::characteristics::StaticDamageKind::OtherPermanentSharingColor => {
                            true
                        }
                        crate::characteristics::StaticDamageKind::CombatOnly => {
                            batch.kind() == DamageKind::Combat
                        }
                        crate::characteristics::StaticDamageKind::NoncombatOnly => {
                            batch.kind() == DamageKind::Noncombat
                        }
                    };
                    if !kind_matches {
                        continue;
                    }
                    match op {
                        crate::characteristics::StaticDamageOp::PreventUpToExpr(expr) => {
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
                                source: active.source_object.unwrap_or(ObjectId::SENTINEL),
                                controller,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            if !crate::characteristics::eval_world_value_expr(&ctx, expr)
                                .is_positive()
                            {
                                continue;
                            }
                        }
                        crate::characteristics::StaticDamageOp::PreventAndFollowup {
                            mode, ..
                        } => match mode {
                            crate::characteristics::DamagePreventMode::UpTo(0) => continue,
                            crate::characteristics::DamagePreventMode::UpToSourceCounters(
                                counter_kind,
                            ) => {
                                let Some(src) = active.source_object else {
                                    continue;
                                };
                                let pending_removed = match &self.pending_work {
                                    Some(PendingWork::Damage(work)) => {
                                        Self::pending_removed_counters(
                                            &work.followups,
                                            src,
                                            *counter_kind,
                                        )
                                    }
                                    _ => 0.into(),
                                };
                                let available = self
                                    .characteristics
                                    .permanent_counter_count(src, *counter_kind)
                                    .minus(&pending_removed);
                                if !available.is_positive() {
                                    continue;
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    let opponents = self.opponents_of(controller)?;
                    for component in batch
                        .components()
                        .filter(|component| component.remaining().is_positive())
                    {
                        if matches!(
                            op,
                            crate::characteristics::StaticDamageOp::PreventAll
                                | crate::characteristics::StaticDamageOp::PreventUpTo(_)
                                | crate::characteristics::StaticDamageOp::PreventUpToExpr(_)
                                | crate::characteristics::StaticDamageOp::PreventAndFollowup { .. }
                                | crate::characteristics::StaticDamageOp::PreventAtMost(_)
                                | crate::characteristics::StaticDamageOp::PreventAllBut(_)
                                | crate::characteristics::StaticDamageOp::PreventHalf { .. }
                        ) && !matches!(
                            op,
                            crate::characteristics::StaticDamageOp::PreventAndFollowup {
                                mode: crate::characteristics::DamagePreventMode::NoneReflect,
                                ..
                            }
                        ) && !matches!(
                            op,
                            crate::characteristics::StaticDamageOp::PreventAndFollowup { followup, .. }
                                if followup.applies_when_unpreventable()
                        ) && !component.can_prevent_damage()
                        {
                            continue;
                        }
                        if matches!(
                            op,
                            crate::characteristics::StaticDamageOp::PreventHalf { round_up: false }
                                | crate::characteristics::StaticDamageOp::PreventAndFollowup {
                                    mode: crate::characteristics::DamagePreventMode::Half {
                                        round_up: false,
                                    },
                                    ..
                                }
                        ) && !component
                            .remaining()
                            .nonnegative_half_rounded_down()
                            .is_positive()
                        {
                            continue;
                        }
                        if let crate::characteristics::StaticDamageOp::PreventAtMost(max) = op
                            && component.remaining() > &RulesInteger::from(i64::from(*max))
                        {
                            continue;
                        }
                        if let crate::characteristics::StaticDamageOp::PreventAllBut(remaining) = op
                            && component.remaining() <= &RulesInteger::from(i64::from(*remaining))
                        {
                            continue;
                        }
                        if let crate::characteristics::StaticDamageOp::FloorToExpr(expr) = op {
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
                                source: active.source_object.unwrap_or(ObjectId::SENTINEL),
                                controller,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            let floor = crate::characteristics::eval_world_value_expr(&ctx, expr);
                            if !floor.is_positive() || component.remaining() >= &floor {
                                continue;
                            }
                        }
                        let attempt = component.attempt();
                        if matches!(op, crate::characteristics::StaticDamageOp::LeaveOneLoyalty) {
                            let DamageRecipient::Planeswalker(pw_id) = attempt.target else {
                                continue;
                            };
                            let loyalty = self
                                .characteristics
                                .loyalty
                                .get(&pw_id)
                                .cloned()
                                .unwrap_or_else(|| RulesInteger::from(0));
                            if !loyalty.is_positive() || component.remaining() < &loyalty {
                                continue;
                            }
                        }
                        if matches!(
                            kind,
                            crate::characteristics::StaticDamageKind::OtherPermanentSharingColor
                        ) && !Self::damage_attempt_other_permanent_shares_color(
                            attempt, evaluated,
                        ) {
                            continue;
                        }
                        if matches!(
                            op,
                            crate::characteristics::StaticDamageOp::HealPreviousDamage
                        ) {
                            continue;
                        }
                        if matches!(
                            op,
                            crate::characteristics::StaticDamageOp::ReplaceWithMinusOneCounters
                        ) && !matches!(attempt.target, DamageRecipient::Creature(_))
                        {
                            continue;
                        }
                        let src_ctrl = attempt.source.controller();
                        let src_ctrl_ok = match source_controller {
                            crate::program::PlayerRelation::Controller => src_ctrl == controller,
                            crate::program::PlayerRelation::Opponent => {
                                opponents.contains(&src_ctrl)
                            }
                            crate::program::PlayerRelation::AnyParticipant => true,
                        };
                        if !src_ctrl_ok {
                            continue;
                        }
                        if let Some(chosen_sources) = &active.chosen_damage_sources {
                            if !chosen_sources.contains(&attempt.source.id()) {
                                continue;
                            }
                        } else {
                            if !active.resolved_objects.is_empty() {
                                let in_resolved = match &attempt.source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        active.resolved_objects.contains(&object.id())
                                    }
                                    _ => false,
                                };
                                if !in_resolved {
                                    continue;
                                }
                            }
                            if let Some(filter) = source_filter
                                && !self.damage_source_matches_object_filter(
                                    &attempt.source,
                                    *filter,
                                    controller,
                                    active.source_object,
                                    &excluded,
                                    evaluated,
                                )
                            {
                                continue;
                            }
                        }
                        let affected =
                            self.damage_recipient_controller_at(evaluated, attempt.target)?;
                        let recipient_ok = self.damage_recipient_matches_static(
                            *recipient,
                            attempt.target,
                            affected,
                            controller,
                            active.source_object,
                            active.target,
                            Some(attempt.source.controller()),
                            &opponents,
                            evaluated,
                        );
                        if !recipient_ok {
                            continue;
                        }
                        let application = DamageApplication {
                            effect: DamageEffectId::TemporaryStaticModify(active.id),
                            scope: DamageScope::Component(attempt.id),
                        };
                        if !batch.consumed_shields().contains(&application) {
                            applications
                                .entry(application)
                                .or_default()
                                .push(attempt.id);
                        }
                    }
                }
                crate::program::TemporaryRuleKind::PreventDamageShield {
                    amount,
                    source: source_filter,
                    source_chosen_color,
                    source_chosen_type,
                    source_chosen_object,
                    source_is_target,
                    half_round_down,
                    recipient,
                    combat_only,
                    followup,
                    ..
                } => {
                    let has_unpreventable_followup = followup.as_deref().is_some_and(
                        crate::characteristics::DamagePreventFollowup::applies_when_unpreventable,
                    );
                    if (self.damage_state.prevention_disallowed_this_turn
                        && !has_unpreventable_followup)
                        || (*combat_only && batch.kind() != DamageKind::Combat)
                        || amount.as_ref().is_some_and(|expr| {
                            !matches!(
                                expr.as_ref(),
                                crate::program::ValueExpr::Literal(a) if a.is_positive()
                            )
                        })
                    {
                        continue;
                    }
                    let chosen_color = if *source_chosen_color {
                        let Some(c) = active
                            .source_object
                            .and_then(|src| self.entry_color_choices.get(&src).copied())
                            .and_then(|m| match m {
                                crate::mana::ManaType::White => {
                                    Some(crate::characteristics::Color::White)
                                }
                                crate::mana::ManaType::Blue => {
                                    Some(crate::characteristics::Color::Blue)
                                }
                                crate::mana::ManaType::Black => {
                                    Some(crate::characteristics::Color::Black)
                                }
                                crate::mana::ManaType::Red => {
                                    Some(crate::characteristics::Color::Red)
                                }
                                crate::mana::ManaType::Green => {
                                    Some(crate::characteristics::Color::Green)
                                }
                                crate::mana::ManaType::Colourless => None,
                            })
                        else {
                            continue;
                        };
                        Some(c)
                    } else {
                        None
                    };
                    let chosen_type = if *source_chosen_type {
                        let Some(ct) = active
                            .source_object
                            .and_then(|src| self.entry_creature_type_choices.get(&src).copied())
                        else {
                            continue;
                        };
                        Some(ct)
                    } else {
                        None
                    };
                    let opponents = self.opponents_of(controller)?;
                    for component in batch
                        .components()
                        .filter(|component| component.remaining().is_positive())
                    {
                        if !component.can_prevent_damage() && !has_unpreventable_followup {
                            continue;
                        }
                        if *half_round_down
                            && !component
                                .remaining()
                                .nonnegative_half_rounded_down()
                                .is_positive()
                        {
                            continue;
                        }
                        let attempt = component.attempt();
                        if *source_is_target {
                            let target_match = match (&attempt.source, active.target) {
                                (crate::damage::DamageSource::Object { object, .. }, _)
                                    if !active.resolved_objects.is_empty() =>
                                {
                                    active.resolved_objects.contains(&object.id())
                                }
                                (
                                    crate::damage::DamageSource::Object { object, .. },
                                    Some(TargetRef::Object(tid)),
                                ) => object.id() == tid,
                                (
                                    crate::damage::DamageSource::Object { object, .. },
                                    Some(TargetRef::Stack(entry_id)),
                                ) => self
                                    .window
                                    .entries()
                                    .iter()
                                    .chain(self.window.resolving())
                                    .find(|e| e.id() == entry_id)
                                    .is_some_and(|e| {
                                        self.window.spell_object(e) == Some(object.id())
                                    }),
                                (
                                    crate::damage::DamageSource::SpellCopy {
                                        entry: src_entry, ..
                                    },
                                    Some(TargetRef::Stack(entry_id)),
                                ) => *src_entry == entry_id,
                                _ => false,
                            };
                            if !target_match {
                                continue;
                            }
                        }
                        if *source_chosen_object {
                            let chosen_match = active
                                .chosen_damage_sources
                                .as_ref()
                                .is_some_and(|sources| sources.contains(&attempt.source.id()))
                                || match &attempt.source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        active.resolved_objects.contains(&object.id())
                                    }
                                    _ => false,
                                };
                            if !chosen_match {
                                continue;
                            }
                        }
                        if let Some(color) = chosen_color {
                            let color_ok = match &attempt.source {
                                crate::damage::DamageSource::Object { object, .. } => evaluated
                                    .get(object.id())
                                    .is_some_and(|view| view.current_colors.contains(&color)),
                                _ => false,
                            };
                            if !color_ok {
                                continue;
                            }
                        }
                        if let Some(ct) = chosen_type {
                            let type_ok = match &attempt.source {
                                crate::damage::DamageSource::Object { object, .. } => {
                                    evaluated.get(object.id()).is_some_and(|view| {
                                        view.current_creature_subtypes.contains(&ct)
                                    })
                                }
                                _ => false,
                            };
                            if !type_ok {
                                continue;
                            }
                        }
                        if let Some(filter) = source_filter
                            && !self.damage_source_matches_object_filter(
                                &attempt.source,
                                *filter,
                                controller,
                                active.source_object,
                                &excluded,
                                evaluated,
                            )
                        {
                            continue;
                        }
                        let affected =
                            self.damage_recipient_controller_at(evaluated, attempt.target)?;
                        let recipient_ok = self.damage_recipient_matches_static(
                            *recipient,
                            attempt.target,
                            affected,
                            controller,
                            active.source_object,
                            active.target,
                            Some(attempt.source.controller()),
                            &opponents,
                            evaluated,
                        );
                        if !recipient_ok {
                            continue;
                        }
                        let application = DamageApplication {
                            effect: DamageEffectId::TemporaryPrevention(active.id),
                            scope: DamageScope::Component(attempt.id),
                        };
                        if !batch.consumed_shields().contains(&application) {
                            applications
                                .entry(application)
                                .or_default()
                                .push(attempt.id);
                        }
                    }
                }
                crate::program::TemporaryRuleKind::RedirectNextDamage {
                    source: source_filter,
                    source_is_target,
                    from,
                    to,
                    combat_only,
                    amount,
                    ..
                } => {
                    if amount.as_ref().is_some_and(|expr| {
                        !matches!(
                            expr.as_ref(),
                            crate::program::ValueExpr::Literal(a) if a.is_positive()
                        )
                    }) || (*combat_only && batch.kind() != DamageKind::Combat)
                    {
                        continue;
                    }
                    let opponents = self.opponents_of(controller)?;
                    for component in batch
                        .components()
                        .filter(|component| component.remaining().is_positive())
                    {
                        let attempt = component.attempt();
                        if *source_is_target {
                            let target_match = match (&attempt.source, active.target) {
                                (
                                    crate::damage::DamageSource::Object { object, .. },
                                    Some(TargetRef::Object(tid)),
                                ) => object.id() == tid,
                                (
                                    crate::damage::DamageSource::Object { object, .. },
                                    Some(TargetRef::Stack(entry_id)),
                                ) => self
                                    .window
                                    .entries()
                                    .iter()
                                    .chain(self.window.resolving())
                                    .find(|e| e.id() == entry_id)
                                    .is_some_and(|e| {
                                        self.window.spell_object(e) == Some(object.id())
                                    }),
                                (
                                    crate::damage::DamageSource::SpellCopy {
                                        entry: src_entry, ..
                                    },
                                    Some(TargetRef::Stack(entry_id)),
                                ) => *src_entry == entry_id,
                                _ => false,
                            };
                            if !target_match {
                                continue;
                            }
                        }
                        if let Some(filter) = source_filter
                            && !self.damage_source_matches_object_filter(
                                &attempt.source,
                                *filter,
                                controller,
                                active.source_object,
                                &excluded,
                                evaluated,
                            )
                        {
                            continue;
                        }
                        let affected =
                            self.damage_recipient_controller_at(evaluated, attempt.target)?;
                        let from_ok = self.damage_recipient_matches_static(
                            *from,
                            attempt.target,
                            affected,
                            controller,
                            active.source_object,
                            active.target,
                            Some(attempt.source.controller()),
                            &opponents,
                            evaluated,
                        );
                        if !from_ok {
                            continue;
                        }
                        let Some(dest) = Self::resolve_redirect_target(
                            *to,
                            controller,
                            active.source_object,
                            active.target,
                            active.second_target,
                            attempt.source.controller(),
                            evaluated,
                        ) else {
                            continue;
                        };
                        if dest == attempt.target {
                            continue;
                        }
                        let application = DamageApplication {
                            effect: DamageEffectId::TemporaryStaticModify(active.id),
                            scope: DamageScope::Component(attempt.id),
                        };
                        if !batch.consumed_shields().contains(&application) {
                            applications
                                .entry(application)
                                .or_default()
                                .push(attempt.id);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(applications)
    }

    #[allow(clippy::too_many_arguments)]
    fn damage_recipient_matches_static(
        &self,
        recipient: crate::characteristics::StaticDamageRecipient,
        target: DamageRecipient,
        affected: SeatId,
        controller: SeatId,
        source_object: Option<ObjectId>,
        bound_target: Option<TargetRef>,
        damage_source_controller: Option<SeatId>,
        opponents: &[SeatId],
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let excluded = BTreeSet::new();
        match recipient {
            crate::characteristics::StaticDamageRecipient::Any => true,
            crate::characteristics::StaticDamageRecipient::Opponents => {
                matches!(target, DamageRecipient::Player(p) if opponents.contains(&p))
            }
            crate::characteristics::StaticDamageRecipient::OpponentOrOpponentPermanent => {
                opponents.contains(&affected)
            }
            crate::characteristics::StaticDamageRecipient::Controller => {
                target == DamageRecipient::Player(controller)
            }
            crate::characteristics::StaticDamageRecipient::ControllerOrControlledPermanent => {
                affected == controller
            }
            crate::characteristics::StaticDamageRecipient::ControllerOrControlledCreatures => {
                target == DamageRecipient::Player(controller)
                    || (matches!(target, DamageRecipient::Creature(_)) && affected == controller)
            }
            crate::characteristics::StaticDamageRecipient::ControlledCreatures => {
                matches!(target, DamageRecipient::Creature(_)) && affected == controller
            }
            crate::characteristics::StaticDamageRecipient::Creatures => {
                matches!(target, DamageRecipient::Creature(_))
            }
            crate::characteristics::StaticDamageRecipient::OpponentCreatures => {
                matches!(target, DamageRecipient::Creature(_)) && opponents.contains(&affected)
            }
            crate::characteristics::StaticDamageRecipient::Players => {
                matches!(target, DamageRecipient::Player(_))
            }
            crate::characteristics::StaticDamageRecipient::SubgameNonWinners => {
                matches!(target, DamageRecipient::Player(p) if !self.last_subgame_winners.contains(&p))
            }
            crate::characteristics::StaticDamageRecipient::SelfObject => {
                source_object.is_some_and(|src| {
                    matches!(
                        target,
                        DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id)
                            if id == src
                    )
                })
            }
            crate::characteristics::StaticDamageRecipient::PlayerOrSelf(rel) => {
                let is_self = source_object.is_some_and(|src| {
                    matches!(
                        target,
                        DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id)
                            if id == src
                    )
                });
                let is_player = matches!(target, DamageRecipient::Player(_))
                    && match rel {
                        crate::program::PlayerRelation::Controller => affected == controller,
                        crate::program::PlayerRelation::Opponent => opponents.contains(&affected),
                        crate::program::PlayerRelation::AnyParticipant => true,
                    };
                is_self || is_player
            }
            crate::characteristics::StaticDamageRecipient::TargetObject => match bound_target {
                Some(TargetRef::Object(tid)) => matches!(
                    target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if id == tid
                ),
                _ => false,
            },
            crate::characteristics::StaticDamageRecipient::TargetAny
            | crate::characteristics::StaticDamageRecipient::BoundTarget(_) => match bound_target {
                Some(TargetRef::Object(tid)) => matches!(
                    target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if id == tid
                ),
                Some(TargetRef::Player(seat)) => target == DamageRecipient::Player(seat),
                _ => false,
            },
            crate::characteristics::StaticDamageRecipient::AttachedHost => source_object
                .and_then(|src| evaluated.get(src))
                .and_then(|perm| perm.attached_to)
                .is_some_and(|att| match (att, target) {
                    (
                        TargetRef::Object(host),
                        DamageRecipient::Creature(obj)
                        | DamageRecipient::Planeswalker(obj)
                        | DamageRecipient::Battle(obj),
                    ) => host == obj,
                    (TargetRef::Player(host), DamageRecipient::Player(seat)) => host == seat,
                    _ => false,
                }),
            crate::characteristics::StaticDamageRecipient::MatchingPermanent(filter) => {
                let target_obj = match target {
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => Some(id),
                    DamageRecipient::Player(_) => None,
                };
                target_obj
                    .and_then(|obj| evaluated.get(obj))
                    .is_some_and(|view| {
                        self.matches_object_filter(
                            filter,
                            view,
                            controller,
                            source_object,
                            &excluded,
                            evaluated,
                        )
                    })
            }
            crate::characteristics::StaticDamageRecipient::MatchingPermanentOrPlayer {
                permanent,
                players,
            } => match target {
                DamageRecipient::Player(seat) => match players {
                    crate::program::PlayerRelation::Controller => seat == controller,
                    crate::program::PlayerRelation::Opponent => seat != controller,
                    crate::program::PlayerRelation::AnyParticipant => true,
                },
                DamageRecipient::Creature(id)
                | DamageRecipient::Planeswalker(id)
                | DamageRecipient::Battle(id) => evaluated.get(id).is_some_and(|view| {
                    self.matches_object_filter(
                        permanent,
                        view,
                        controller,
                        source_object,
                        &excluded,
                        evaluated,
                    )
                }),
            },
            crate::characteristics::StaticDamageRecipient::ChosenPlayerOrPermanent => {
                let Some(chosen) = source_object
                    .and_then(|src| self.characteristics.entry_player_choices.get(&src).copied())
                else {
                    return false;
                };
                match target {
                    DamageRecipient::Player(seat) => seat == chosen,
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => evaluated
                        .get(id)
                        .is_some_and(|view| view.controller == Some(chosen)),
                }
            }
            crate::characteristics::StaticDamageRecipient::TargetPlayerOrPermanent => {
                let Some(TargetRef::Player(seat)) = bound_target else {
                    return false;
                };
                match target {
                    DamageRecipient::Player(target_seat) => target_seat == seat,
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => evaluated
                        .get(id)
                        .is_some_and(|view| view.controller == Some(seat)),
                }
            }
            crate::characteristics::StaticDamageRecipient::OtherChosenPlayerOrPermanent => {
                let Some([p1, p2]) = source_object
                    .and_then(|src| self.characteristics.chosen_entry_players.get(&src).copied())
                else {
                    return false;
                };
                let other = match damage_source_controller {
                    Some(src) if src == p1 => p2,
                    Some(src) if src == p2 => p1,
                    _ => return false,
                };
                match target {
                    DamageRecipient::Player(target_seat) => target_seat == other,
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => evaluated
                        .get(id)
                        .is_some_and(|view| view.controller == Some(other)),
                }
            }
        }
    }

    fn resolve_redirect_target(
        to: crate::characteristics::DamageRedirectTarget,
        controller: SeatId,
        source_object: Option<ObjectId>,
        target: Option<TargetRef>,
        second_target: Option<TargetRef>,
        damage_source_controller: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<DamageRecipient> {
        let obj_recipient = |id: ObjectId| -> Option<DamageRecipient> {
            let perm = evaluated.get(id)?;
            if perm.zone != ObjectZone::Battlefield {
                return None;
            }
            if perm.is_creature() {
                Some(DamageRecipient::Creature(id))
            } else if perm.has_type(CardType::Planeswalker) {
                Some(DamageRecipient::Planeswalker(id))
            } else if perm.has_type(CardType::Battle) {
                Some(DamageRecipient::Battle(id))
            } else {
                None
            }
        };
        let target_recipient = |t: TargetRef| -> Option<DamageRecipient> {
            match t {
                TargetRef::Object(id) => obj_recipient(id),
                TargetRef::Player(p) => Some(DamageRecipient::Player(p)),
                TargetRef::Stack(_) => None,
            }
        };
        match to {
            crate::characteristics::DamageRedirectTarget::AbilitySource => {
                source_object.and_then(obj_recipient)
            }
            crate::characteristics::DamageRedirectTarget::AbilitySourceOwner => source_object
                .and_then(|src| evaluated.get(src))
                .map(|perm| DamageRecipient::Player(perm.owner)),
            crate::characteristics::DamageRedirectTarget::AttachedHost => source_object
                .and_then(|src| evaluated.get(src))
                .and_then(|perm| perm.attached_to)
                .and_then(target_recipient),
            crate::characteristics::DamageRedirectTarget::Controller => {
                Some(DamageRecipient::Player(controller))
            }
            crate::characteristics::DamageRedirectTarget::TargetObject => match target {
                Some(TargetRef::Object(id)) => obj_recipient(id),
                _ => None,
            },
            crate::characteristics::DamageRedirectTarget::TargetAny => {
                target.and_then(target_recipient)
            }
            crate::characteristics::DamageRedirectTarget::SecondTargetObject
            | crate::characteristics::DamageRedirectTarget::BoundTarget(_) => {
                second_target.and_then(target_recipient)
            }
            crate::characteristics::DamageRedirectTarget::DamageSourceController => {
                Some(DamageRecipient::Player(damage_source_controller))
            }
        }
    }

    pub(super) fn optional_redirect_prompt_for(
        &self,
        application: DamageApplication,
    ) -> Result<Option<super::PendingOptionalRedirect>, EffectError> {
        match application.effect {
            DamageEffectId::StaticModify(source, rule_id) => {
                let evaluated = self.evaluated_characteristics()?;
                let Some(perm) = evaluated
                    .get(source)
                    .filter(|p| p.zone == ObjectZone::Battlefield)
                else {
                    return Ok(None);
                };
                let Some(ctrl) = perm.controller else {
                    return Ok(None);
                };
                let is_optional = perm.active_battlefield_rules().any(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::DamageRule {
                            id,
                            rule: crate::characteristics::StaticDamageRule::RedirectDamage {
                                optional: true,
                                ..
                            },
                        } if *id == rule_id
                    )
                });
                Ok(is_optional.then_some(super::PendingOptionalRedirect {
                    application,
                    chooser: ctrl,
                }))
            }
            DamageEffectId::TemporaryStaticModify(rule_id) => {
                let Some(active) = self
                    .temporary_rules
                    .iter()
                    .find(|a| a.id == rule_id && !a.consumed)
                else {
                    return Ok(None);
                };
                let is_optional = matches!(
                    &active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. }
                        if matches!(
                            ability.as_ref(),
                            crate::characteristics::StaticContinuousAbility::DamageRule {
                                rule: crate::characteristics::StaticDamageRule::RedirectDamage {
                                    optional: true,
                                    ..
                                },
                                ..
                            }
                        )
                );
                Ok(is_optional.then_some(super::PendingOptionalRedirect {
                    application,
                    chooser: active.controller,
                }))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn apply_static_damage_modification(
        &mut self,
        application: DamageApplication,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        let pending = self.pending_damage().ok_or(EffectError::WrongDamageFrame)?;
        let eligible = self
            .static_damage_modifications(&before.view().evaluated, pending)?
            .remove(&application)
            .ok_or(DamageError::InapplicableEffect)?;
        let add_die_roll_replacements: Option<(usize, usize)> = match application.effect {
            DamageEffectId::StaticModify(source, rule_id) => {
                let eval = &before.view().evaluated;
                let is_die = eval.get(source).is_some_and(|perm| {
                    perm.active_battlefield_rules().any(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::DamageRule {
                                id,
                                rule:
                                    crate::characteristics::StaticDamageRule::ModifyDamage {
                                        op: crate::characteristics::StaticDamageOp::AddDieRoll { .. },
                                        ..
                                    }
                                    | crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                        op: crate::characteristics::StaticDamageOp::AddDieRoll { .. },
                                        ..
                                    },
                            } if *id == rule_id
                        )
                    })
                });
                if is_die {
                    let ctrl = eval
                        .get(source)
                        .and_then(|p| p.controller)
                        .ok_or(DamageError::InapplicableEffect)?;
                    let (il, ih, _) = self.count_roll_dice_replacements(eval, ctrl, false);
                    Some((il, ih))
                } else {
                    None
                }
            }
            DamageEffectId::TemporaryStaticModify(rule_id) => {
                let roller = self
                    .temporary_rules
                    .iter()
                    .find(|a| a.id == rule_id && !a.consumed)
                    .and_then(|active| match &active.rule {
                        crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. }
                            if matches!(
                                ability.as_ref(),
                                crate::characteristics::StaticContinuousAbility::DamageRule {
                                    rule:
                                        crate::characteristics::StaticDamageRule::ModifyDamage {
                                            op:
                                                crate::characteristics::StaticDamageOp::AddDieRoll {
                                                    ..
                                                },
                                            ..
                                        }
                                        | crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                            op:
                                                crate::characteristics::StaticDamageOp::AddDieRoll {
                                                    ..
                                                },
                                            ..
                                        },
                                    ..
                                }
                            ) =>
                        {
                            Some(active.controller)
                        }
                        _ => None,
                    });
                roller.map(|ctrl| {
                    let (il, ih, _) =
                        self.count_roll_dice_replacements(&before.view().evaluated, ctrl, false);
                    (il, ih)
                })
            }
            _ => None,
        };
        let damage_double_doublers = self.count_double_doubling_effects(&before.view().evaluated);
        let Some(PendingWork::Damage(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongDamageFrame);
        };
        let batch = work.batch.id();
        let mut prevented_total = RulesInteger::from(0);
        let mut extra_occurrences: Vec<RulesOccurrence> = Vec::new();
        let result = match (application.effect, application.scope) {
            (
                DamageEffectId::StaticDouble(source)
                | DamageEffectId::DoubleDamageFromEquippedCreature(source)
                | DamageEffectId::DoubleDamageToEquippedCreature(source),
                DamageScope::Component(attempt),
            ) => {
                let (before, after) = if damage_double_doublers > 0 {
                    let eff = Self::adjust_doubling_factor(2, damage_double_doublers);
                    work.batch.modify_static_component(
                        application,
                        0,
                        i64::try_from(eff).unwrap_or(i64::MAX),
                    )?
                } else {
                    work.batch.double_static_component(application)?
                };
                Some(RulesOccurrence::StaticDamageMultiplied {
                    source,
                    batch,
                    attempt,
                    stage: work.batch.stage(),
                    before,
                    after,
                })
            }
            (DamageEffectId::StaticModify(source, rule_id), DamageScope::Component(attempt)) => {
                let damage_rule = before
                    .view()
                    .evaluated
                    .get(source)
                    .and_then(|perm| {
                        perm.printed_text
                            .continuous
                            .iter()
                            .chain(&perm.printed_text.additional_battlefield_abilities)
                            .find_map(|ab| match ab {
                                crate::characteristics::StaticContinuousAbility::DamageRule {
                                    id,
                                    rule,
                                } if *id == rule_id => Some(rule.clone()),
                                _ => None,
                            })
                    })
                    .ok_or(DamageError::InapplicableEffect)?;
                if let crate::characteristics::StaticDamageRule::RedirectDamage { to, .. } =
                    &damage_rule
                {
                    let view = before.view();
                    let source_ctrl = view
                        .evaluated
                        .get(source)
                        .and_then(|p| p.controller)
                        .ok_or(DamageError::InapplicableEffect)?;
                    let src_ctrl = work
                        .batch
                        .component(attempt)
                        .ok_or(DamageError::InapplicableEffect)?
                        .attempt()
                        .source
                        .controller();
                    let new_target = Self::resolve_redirect_target(
                        *to,
                        source_ctrl,
                        Some(source),
                        None,
                        None,
                        src_ctrl,
                        &view.evaluated,
                    )
                    .ok_or(DamageError::InapplicableEffect)?;
                    work.batch
                        .redirect_static_component(application, new_target)?;
                    return Ok(());
                }
                if let crate::characteristics::StaticDamageRule::RedirectPlayerDamageToSource {
                    ..
                } = damage_rule
                {
                    let view = before.view();
                    let perm = view
                        .evaluated
                        .get(source)
                        .ok_or(DamageError::InapplicableEffect)?;
                    let new_target = if perm.is_creature() {
                        DamageRecipient::Creature(source)
                    } else if perm.has_type(CardType::Planeswalker) {
                        DamageRecipient::Planeswalker(source)
                    } else {
                        DamageRecipient::Battle(source)
                    };
                    work.batch
                        .redirect_static_component(application, new_target)?;
                    return Ok(());
                }
                if let crate::characteristics::StaticDamageRule::RedirectPlayerDamageToEnchanted =
                    damage_rule
                {
                    let Some(TargetRef::Object(host)) = before
                        .view()
                        .evaluated
                        .get(source)
                        .and_then(|perm| perm.attached_to)
                    else {
                        return Err(DamageError::InapplicableEffect.into());
                    };
                    work.batch
                        .redirect_static_component(application, DamageRecipient::Creature(host))?;
                    return Ok(());
                }
                let (crate::characteristics::StaticDamageRule::ModifyDamage { op, .. }
                | crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                    op, ..
                }) = damage_rule
                else {
                    return Err(DamageError::InapplicableEffect.into());
                };
                let target_recipient = work
                    .batch
                    .component(attempt)
                    .ok_or(DamageError::InapplicableEffect)?
                    .attempt()
                    .target;
                match op {
                    crate::characteristics::StaticDamageOp::Add(delta) => {
                        let (before_amt, after_amt) =
                            work.batch
                                .modify_static_component(application, i64::from(delta), 1)?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::AddExpr(expr) => {
                        let view = before.view();
                        let ctrl = view
                            .evaluated
                            .get(source)
                            .and_then(|p| p.controller)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &view.evaluated.objects,
                            source,
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let val = crate::characteristics::eval_world_value_expr(&ctx, &expr);
                        let delta = if val.is_positive() {
                            i64::try_from(val.to_usize().unwrap_or(usize::MAX)).unwrap_or(i64::MAX)
                        } else {
                            0
                        };
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::AddDieRoll { sides } => {
                        let view = before.view();
                        let ctrl = view
                            .evaluated
                            .get(source)
                            .and_then(|p| p.controller)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let extra_ignores = add_die_roll_replacements.unwrap_or((0, 0));
                        let (delta, rolled) = roll_static_damage_die(
                            self.revision,
                            self.current_turn_number,
                            extra_ignores,
                            ctrl,
                            source.raw(),
                            attempt.raw(),
                            sides,
                        );
                        for result in rolled {
                            extra_occurrences.push(RulesOccurrence::DieRolled {
                                player: ctrl,
                                sides: u16::from(sides.get()),
                                result,
                            });
                        }
                        extra_occurrences.push(RulesOccurrence::KeywordActionPerformed {
                            player: ctrl,
                            action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                        });
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::Subtract(delta) => {
                        let (before_amt, after_amt) = work.batch.modify_static_component(
                            application,
                            -i64::from(delta),
                            1,
                        )?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::CapAt(cap) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let cap_ri = RulesInteger::from(i64::from(cap));
                        let diff = if rem > cap_ri {
                            rem.minus(&cap_ri).to_usize().unwrap_or(usize::MAX)
                        } else {
                            0
                        };
                        let delta = -i64::try_from(diff).unwrap_or(i64::MAX);
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::SetTo(target_amt) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        if rem.is_positive() {
                            let target_ri = RulesInteger::from(i64::from(target_amt));
                            let delta = if target_ri >= rem {
                                i64::try_from(
                                    target_ri.minus(&rem).to_usize().unwrap_or(usize::MAX),
                                )
                                .unwrap_or(i64::MAX)
                            } else {
                                -i64::try_from(
                                    rem.minus(&target_ri).to_usize().unwrap_or(usize::MAX),
                                )
                                .unwrap_or(i64::MAX)
                            };
                            let (before_amt, after_amt) =
                                work.batch.modify_static_component(application, delta, 1)?;
                            Some(RulesOccurrence::StaticDamageMultiplied {
                                source,
                                batch,
                                attempt,
                                stage: work.batch.stage(),
                                before: before_amt,
                                after: after_amt,
                            })
                        } else {
                            None
                        }
                    }
                    crate::characteristics::StaticDamageOp::FloorToExpr(expr) => {
                        let view = before.view();
                        let ctrl = view
                            .evaluated
                            .get(source)
                            .and_then(|p| p.controller)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &view.evaluated.objects,
                            source,
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let floor = crate::characteristics::eval_world_value_expr(&ctx, &expr);
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let delta = if rem.is_positive() && floor > rem {
                            i64::try_from(floor.minus(&rem).to_usize().unwrap_or(usize::MAX))
                                .unwrap_or(i64::MAX)
                        } else {
                            0
                        };
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::Multiply(factor) => {
                        let eff = Self::adjust_doubling_factor(
                            usize::from(factor),
                            damage_double_doublers,
                        );
                        let (before_amt, after_amt) = work.batch.modify_static_component(
                            application,
                            0,
                            i64::try_from(eff).unwrap_or(i64::MAX),
                        )?;
                        Some(RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventAll => {
                        let allocations =
                            work.batch.limit_damage(application, eligible, 0.into())?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventUpTo(delta) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let leave = rem
                            .minus(&RulesInteger::from(i64::from(delta)))
                            .max(0.into());
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventUpToExpr(expr) => {
                        let view = before.view();
                        let ctrl = view
                            .evaluated
                            .get(source)
                            .and_then(|p| p.controller)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &view.evaluated.objects,
                            source,
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let cap = crate::characteristics::eval_world_value_expr(&ctx, &expr)
                            .max(0.into());
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let leave = rem.minus(&cap).max(0.into());
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventAndFollowup {
                        mode,
                        followup,
                    } => {
                        let view = before.view();
                        let rule_ctrl = view
                            .evaluated
                            .get(source)
                            .and_then(|p| p.controller)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let component = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let damage_source_ctrl = component.attempt().source.controller();
                        let rem = component.remaining().clone();
                        let leave = match mode {
                            crate::characteristics::DamagePreventMode::All => 0.into(),
                            crate::characteristics::DamagePreventMode::UpTo(delta) => rem
                                .minus(&RulesInteger::from(i64::from(delta)))
                                .max(0.into()),
                            crate::characteristics::DamagePreventMode::Half { round_up } => {
                                let half_down = rem.nonnegative_half_rounded_down();
                                if round_up {
                                    half_down
                                } else {
                                    rem.minus(&half_down)
                                }
                            }
                            crate::characteristics::DamagePreventMode::UpToSourceCounters(
                                counter_kind,
                            ) => {
                                let pending_removed = Self::pending_removed_counters(
                                    &work.followups,
                                    source,
                                    counter_kind,
                                );
                                let available = self
                                    .characteristics
                                    .permanent_counter_count(source, counter_kind)
                                    .minus(&pending_removed)
                                    .max(0.into());
                                rem.minus(&available).max(0.into())
                            }
                            crate::characteristics::DamagePreventMode::NoneReflect => rem.clone(),
                        };
                        let is_none_reflect =
                            matches!(mode, crate::characteristics::DamagePreventMode::NoneReflect);
                        // CR 615.12: When damage cannot be prevented, the prevention effect still
                        // applies with 0 damage prevented so its additional effect (e.g. mill) happens.
                        let unpreventable_followup = !component.can_prevent_damage();
                        let allocations = if is_none_reflect || unpreventable_followup {
                            work.batch
                                .consume_non_preventing_application(application, &eligible)?;
                            Vec::new()
                        } else {
                            work.batch.limit_damage(application, eligible, leave)?
                        };
                        let actual_prevented = Self::allocations_total(&allocations);
                        prevented_total = prevented_total.plus(&actual_prevented);
                        // CR 615.12: When damage can't be prevented, 0 damage is actually prevented.
                        let prevented = if is_none_reflect {
                            rem.clone()
                        } else {
                            actual_prevented
                        };
                        let damage_source_object =
                            work.batch
                                .component(attempt)
                                .and_then(|c| match &c.attempt().source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        Some(object.id())
                                    }
                                    _ => None,
                                });
                        Self::queue_damage_prevent_followup(
                            self.window.cards(),
                            &self.programs,
                            &view.evaluated,
                            &mut work.followups,
                            followup,
                            PreventFollowupContext {
                                batch,
                                source_object: Some(source),
                                source_damage: None,
                                source_entry: None,
                                ability_id: rule_id,
                                rule_controller: rule_ctrl,
                                target_recipient,
                                damage_source_object,
                                damage_source_controller: damage_source_ctrl,
                                bound_target: None,
                                prevented,
                                attempted: rem,
                            },
                        );
                        if is_none_reflect {
                            None
                        } else {
                            Some(RulesOccurrence::StaticDamagePrevented {
                                source,
                                batch,
                                recipient: target_recipient,
                                stage: work.batch.stage(),
                                allocations,
                            })
                        }
                    }
                    crate::characteristics::StaticDamageOp::PreventAtMost(max) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let leave = if rem <= RulesInteger::from(i64::from(max)) {
                            0.into()
                        } else {
                            rem
                        };
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::LeaveOneLoyalty => {
                        let DamageRecipient::Planeswalker(pw_id) = target_recipient else {
                            return Err(DamageError::InapplicableEffect.into());
                        };
                        let loyalty = self
                            .characteristics
                            .loyalty
                            .get(&pw_id)
                            .cloned()
                            .unwrap_or_else(|| RulesInteger::from(0));
                        let leave = if loyalty > RulesInteger::from(1) {
                            loyalty.minus(&RulesInteger::from(1))
                        } else {
                            RulesInteger::from(0)
                        };
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventAllBut(remaining) => {
                        let leave = RulesInteger::from(i64::from(remaining));
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventHalf { round_up } => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let half_down = rem.nonnegative_half_rounded_down();
                        let leave = if round_up {
                            half_down
                        } else {
                            rem.minus(&half_down)
                        };
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        Some(RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::HealPreviousDamage => None,
                    crate::characteristics::StaticDamageOp::ReplaceWithMinusOneCounters => {
                        let DamageRecipient::Creature(creature_id) = target_recipient else {
                            return Err(DamageError::InapplicableEffect.into());
                        };
                        let replaced = work.batch.replace_static_component_all(application)?;
                        let raw = crate::characteristics::PowerToughnessCounters {
                            plus_one: 0.into(),
                            minus_one: replaced,
                        };
                        let added = self.adjusted_pt_counters(
                            &before.view().evaluated,
                            creature_id,
                            raw,
                            None,
                        )?;
                        if !added.valid_placement() {
                            return Ok(());
                        }
                        let prev = self.characteristics.counters(creature_id);
                        self.characteristics.place_counters(creature_id, &added)?;
                        let after_c = self.characteristics.counters(creature_id);
                        return self.emit_from(
                            EventCause::DamageAdjusted { batch },
                            &before,
                            None,
                            append,
                            |old, new, _| {
                                Ok(vec![RulesOccurrence::CountersPlaced {
                                    object: creature_id,
                                    before_appearance: Box::new(
                                        old.appearance(creature_id)
                                            .ok_or(EffectError::InconsistentProgram)?,
                                    ),
                                    after_appearance: Box::new(
                                        new.appearance(creature_id)
                                            .ok_or(EffectError::InconsistentProgram)?,
                                    ),
                                    before: prev.clone(),
                                    added: added.clone(),
                                    after: after_c.clone(),
                                }])
                            },
                        );
                    }
                    crate::characteristics::StaticDamageOp::ReplaceWithBody(body) => {
                        let dmg_src_ctrl = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .attempt()
                            .source
                            .controller();
                        let replaced = work.batch.replace_static_component_all(application)?;
                        let rule_ctrl = before
                            .view()
                            .evaluated
                            .get(source)
                            .and_then(|p| p.controller)
                            .unwrap_or(dmg_src_ctrl);
                        let affected_player = match target_recipient {
                            DamageRecipient::Player(p) => p,
                            _ => dmg_src_ctrl,
                        };
                        let damage_source_object =
                            work.batch
                                .component(attempt)
                                .and_then(|c| match &c.attempt().source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        Some(object.id())
                                    }
                                    _ => None,
                                });
                        work.followups.push_back(DamageFollowup::InlineBody {
                            replacement: Box::new(
                                crate::effects::event_replacement::EventBodyReplacement {
                                    source: Some(source),
                                    ability: rule_id,
                                    controller: rule_ctrl,
                                    affected_player,
                                    optional: false,
                                    body: *body,
                                },
                            ),
                            subject: damage_source_object,
                            target: None,
                            prevented: replaced,
                            attempted: None,
                        });
                        None
                    }
                }
            }
            (
                DamageEffectId::StaticHalfPrevention { permanent, .. },
                DamageScope::Recipient(recipient),
            ) => {
                let total = eligible
                    .iter()
                    .filter_map(|id| work.batch.component(*id))
                    .fold(RulesInteger::from(0), |sum, component| {
                        sum.plus(component.remaining())
                    });
                let allocations = work.batch.limit_damage(
                    application,
                    eligible,
                    total.nonnegative_half_rounded_down(),
                )?;
                prevented_total = prevented_total.plus(&Self::allocations_total(&allocations));
                Some(RulesOccurrence::StaticDamagePrevented {
                    source: permanent,
                    batch,
                    recipient,
                    stage: work.batch.stage(),
                    allocations,
                })
            }
            (DamageEffectId::TemporaryStaticModify(rule_id), DamageScope::Component(attempt)) => {
                enum TempDamageAction {
                    Modify(
                        Option<ObjectId>,
                        Option<crate::damage::DamageSource>,
                        Option<StackEntryId>,
                        SeatId,
                        crate::characteristics::StaticAbilityId,
                        crate::characteristics::StaticDamageOp,
                        bool,
                    ),
                    Redirect {
                        controller: SeatId,
                        source_object: Option<ObjectId>,
                        target: Option<TargetRef>,
                        second_target: Option<TargetRef>,
                        to: crate::characteristics::DamageRedirectTarget,
                        amount: Option<RulesInteger>,
                        one_shot: bool,
                    },
                }
                let before_eval = before.view().evaluated;
                let action = self
                    .temporary_rules
                    .iter()
                    .find_map(|active| {
                        if active.id != rule_id || active.consumed {
                            return None;
                        }
                        match &active.rule {
                            crate::program::TemporaryRuleKind::TemporaryStatic {
                                ability,
                                one_shot,
                                ..
                            } => {
                                match ability.as_ref() {
                                    crate::characteristics::StaticContinuousAbility::DamageRule {
                                        id: ab_id,
                                        rule:
                                            crate::characteristics::StaticDamageRule::ModifyDamage {
                                                op,
                                                ..
                                            }
                                            | crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                                op,
                                                ..
                                            },
                                    } => Some(TempDamageAction::Modify(
                                        active.source_object,
                                        active.source_damage.clone(),
                                        active.source_entry,
                                        active.controller,
                                        *ab_id,
                                        op.clone(),
                                        *one_shot,
                                    )),
                                    crate::characteristics::StaticContinuousAbility::DamageRule {
                                        rule:
                                            crate::characteristics::StaticDamageRule::RedirectDamage {
                                                to,
                                                ..
                                            },
                                        ..
                                    } => Some(TempDamageAction::Redirect {
                                        controller: active.controller,
                                        source_object: active.source_object,
                                        target: active.target,
                                        second_target: active.second_target,
                                        to: *to,
                                        amount: None,
                                        one_shot: *one_shot,
                                    }),
                                    _ => None,
                                }
                            }
                            crate::program::TemporaryRuleKind::RedirectNextDamage {
                                to,
                                amount,
                                one_shot,
                                ..
                            } => {
                                let resolved_amount = match amount.as_deref() {
                                    Some(crate::program::ValueExpr::Literal(a)) => Some(a.clone()),
                                    Some(_) => return None,
                                    None => None,
                                };
                                Some(TempDamageAction::Redirect {
                                    controller: active.controller,
                                    source_object: active.source_object,
                                    target: active.target,
                                    second_target: active.second_target,
                                    to: *to,
                                    amount: resolved_amount,
                                    one_shot: *one_shot,
                                })
                            }
                            _ => None,
                        }
                    })
                    .ok_or(DamageError::InapplicableEffect)?;
                let (source_obj, source_damage, source_entry, rule_ctrl, ability_id, op, one_shot) =
                    match action {
                        TempDamageAction::Redirect {
                            controller: r_ctrl,
                            source_object,
                            target,
                            second_target,
                            to,
                            amount,
                            one_shot,
                        } => {
                            let view = before.view();
                            let src_ctrl = work
                                .batch
                                .component(attempt)
                                .ok_or(DamageError::InapplicableEffect)?
                                .attempt()
                                .source
                                .controller();
                            let new_target = Self::resolve_redirect_target(
                                to,
                                r_ctrl,
                                source_object,
                                target,
                                second_target,
                                src_ctrl,
                                &view.evaluated,
                            )
                            .ok_or(DamageError::InapplicableEffect)?;
                            if let Some(rem) = amount {
                                let split_id = self.damage_state.alloc_attempt_id()?;
                                let moved = work.batch.redirect_partial_component(
                                    application,
                                    new_target,
                                    rem,
                                    split_id,
                                )?;
                                if let Some(active) =
                                    self.temporary_rules.iter_mut().find(|a| a.id == rule_id)
                                {
                                    if let crate::program::TemporaryRuleKind::RedirectNextDamage {
                                        amount: Some(expr),
                                        ..
                                    } = &mut active.rule
                                        && let crate::program::ValueExpr::Literal(cur) =
                                            expr.as_mut()
                                    {
                                        *cur = cur.minus(&moved);
                                        if !cur.is_positive() {
                                            active.consumed = true;
                                        }
                                    }
                                    if one_shot {
                                        active.consumed = true;
                                    }
                                }
                            } else {
                                work.batch
                                    .redirect_static_component(application, new_target)?;
                                if one_shot
                                    && let Some(active) =
                                        self.temporary_rules.iter_mut().find(|a| a.id == rule_id)
                                {
                                    active.consumed = true;
                                }
                            }
                            return Ok(());
                        }
                        TempDamageAction::Modify(s, sd, se, c, ab_id, op, os) => {
                            (s, sd, se, c, ab_id, op, os)
                        }
                    };
                if one_shot
                    && let Some(active) = self.temporary_rules.iter_mut().find(|a| a.id == rule_id)
                {
                    active.consumed = true;
                }
                let target_recipient = work
                    .batch
                    .component(attempt)
                    .ok_or(DamageError::InapplicableEffect)?
                    .attempt()
                    .target;
                match op {
                    crate::characteristics::StaticDamageOp::Add(delta) => {
                        let (before_amt, after_amt) =
                            work.batch
                                .modify_static_component(application, i64::from(delta), 1)?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::AddExpr(expr) => {
                        let view = before.view();
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &view.evaluated.objects,
                            source: source_obj.unwrap_or(ObjectId::SENTINEL),
                            controller: rule_ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let val = crate::characteristics::eval_world_value_expr(&ctx, &expr);
                        let delta = if val.is_positive() {
                            i64::try_from(val.to_usize().unwrap_or(usize::MAX)).unwrap_or(i64::MAX)
                        } else {
                            0
                        };
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::AddDieRoll { sides } => {
                        let extra_ignores = add_die_roll_replacements.unwrap_or((0, 0));
                        let (delta, rolled) = roll_static_damage_die(
                            self.revision,
                            self.current_turn_number,
                            extra_ignores,
                            rule_ctrl,
                            source_obj.map_or(0, ObjectId::raw),
                            attempt.raw(),
                            sides,
                        );
                        for result in rolled {
                            extra_occurrences.push(RulesOccurrence::DieRolled {
                                player: rule_ctrl,
                                sides: u16::from(sides.get()),
                                result,
                            });
                        }
                        extra_occurrences.push(RulesOccurrence::KeywordActionPerformed {
                            player: rule_ctrl,
                            action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                        });
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::Subtract(delta) => {
                        let (before_amt, after_amt) = work.batch.modify_static_component(
                            application,
                            -i64::from(delta),
                            1,
                        )?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::CapAt(cap) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let cap_ri = RulesInteger::from(i64::from(cap));
                        let diff = if rem > cap_ri {
                            rem.minus(&cap_ri).to_usize().unwrap_or(usize::MAX)
                        } else {
                            0
                        };
                        let delta = -i64::try_from(diff).unwrap_or(i64::MAX);
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::SetTo(target_amt) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        if rem.is_positive() {
                            let target_ri = RulesInteger::from(i64::from(target_amt));
                            let delta = if target_ri >= rem {
                                i64::try_from(
                                    target_ri.minus(&rem).to_usize().unwrap_or(usize::MAX),
                                )
                                .unwrap_or(i64::MAX)
                            } else {
                                -i64::try_from(
                                    rem.minus(&target_ri).to_usize().unwrap_or(usize::MAX),
                                )
                                .unwrap_or(i64::MAX)
                            };
                            let (before_amt, after_amt) =
                                work.batch.modify_static_component(application, delta, 1)?;
                            source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                                source,
                                batch,
                                attempt,
                                stage: work.batch.stage(),
                                before: before_amt,
                                after: after_amt,
                            })
                        } else {
                            None
                        }
                    }
                    crate::characteristics::StaticDamageOp::FloorToExpr(expr) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let floor = if let Some(src) = source_obj {
                            let view = before.view();
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: self.window.active_player(),
                                step: self.current_step,
                                participants: self.window.participants(),
                                life: Some(&self.life),
                                combat: self.combat.as_ref(),
                                cards: self.window.cards(),
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &view.evaluated.objects,
                                source: src,
                                controller: rule_ctrl,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            crate::characteristics::eval_world_value_expr(&ctx, &expr)
                        } else {
                            0.into()
                        };
                        let delta = if rem.is_positive() && floor > rem {
                            i64::try_from(floor.minus(&rem).to_usize().unwrap_or(usize::MAX))
                                .unwrap_or(i64::MAX)
                        } else {
                            0
                        };
                        let (before_amt, after_amt) =
                            work.batch.modify_static_component(application, delta, 1)?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::Multiply(factor) => {
                        let eff = Self::adjust_doubling_factor(
                            usize::from(factor),
                            damage_double_doublers,
                        );
                        let (before_amt, after_amt) = work.batch.modify_static_component(
                            application,
                            0,
                            i64::try_from(eff).unwrap_or(i64::MAX),
                        )?;
                        source_obj.map(|source| RulesOccurrence::StaticDamageMultiplied {
                            source,
                            batch,
                            attempt,
                            stage: work.batch.stage(),
                            before: before_amt,
                            after: after_amt,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventAll => {
                        let allocations =
                            work.batch.limit_damage(application, eligible, 0.into())?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventUpTo(delta) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let leave = rem
                            .minus(&RulesInteger::from(i64::from(delta)))
                            .max(0.into());
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventUpToExpr(expr) => {
                        let view = before.view();
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &view.evaluated.objects,
                            source: source_obj.unwrap_or(ObjectId::SENTINEL),
                            controller: rule_ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let cap = crate::characteristics::eval_world_value_expr(&ctx, &expr)
                            .max(0.into());
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let leave = rem.minus(&cap).max(0.into());
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventAndFollowup {
                        mode,
                        followup,
                    } => {
                        let component = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?;
                        let damage_source_ctrl = component.attempt().source.controller();
                        let rem = component.remaining().clone();
                        let leave = match mode {
                            crate::characteristics::DamagePreventMode::All => 0.into(),
                            crate::characteristics::DamagePreventMode::UpTo(delta) => rem
                                .minus(&RulesInteger::from(i64::from(delta)))
                                .max(0.into()),
                            crate::characteristics::DamagePreventMode::Half { round_up } => {
                                let half_down = rem.nonnegative_half_rounded_down();
                                if round_up {
                                    half_down
                                } else {
                                    rem.minus(&half_down)
                                }
                            }
                            crate::characteristics::DamagePreventMode::UpToSourceCounters(
                                counter_kind,
                            ) => {
                                let available = source_obj.map_or_else(
                                    || 0.into(),
                                    |src| {
                                        let pending_removed = Self::pending_removed_counters(
                                            &work.followups,
                                            src,
                                            counter_kind,
                                        );
                                        self.characteristics
                                            .permanent_counter_count(src, counter_kind)
                                            .minus(&pending_removed)
                                            .max(0.into())
                                    },
                                );
                                rem.minus(&available).max(0.into())
                            }
                            crate::characteristics::DamagePreventMode::NoneReflect => rem.clone(),
                        };
                        let is_none_reflect =
                            matches!(mode, crate::characteristics::DamagePreventMode::NoneReflect);
                        // CR 615.12: When damage cannot be prevented, the prevention effect still
                        // applies with 0 damage prevented so its additional effect (e.g. mill) happens.
                        let unpreventable_followup = !component.can_prevent_damage();
                        let allocations = if is_none_reflect || unpreventable_followup {
                            work.batch
                                .consume_non_preventing_application(application, &eligible)?;
                            Vec::new()
                        } else {
                            work.batch.limit_damage(application, eligible, leave)?
                        };
                        let actual_prevented = Self::allocations_total(&allocations);
                        prevented_total = prevented_total.plus(&actual_prevented);
                        // CR 615.12: When damage can't be prevented, 0 damage is actually prevented.
                        let prevented = if is_none_reflect {
                            rem.clone()
                        } else {
                            actual_prevented
                        };
                        let damage_source_object =
                            work.batch
                                .component(attempt)
                                .and_then(|c| match &c.attempt().source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        Some(object.id())
                                    }
                                    _ => None,
                                });
                        Self::queue_damage_prevent_followup(
                            self.window.cards(),
                            &self.programs,
                            &before_eval,
                            &mut work.followups,
                            followup,
                            PreventFollowupContext {
                                batch,
                                source_object: source_obj,
                                source_damage,
                                source_entry,
                                ability_id,
                                rule_controller: rule_ctrl,
                                target_recipient,
                                damage_source_object,
                                damage_source_controller: damage_source_ctrl,
                                bound_target: None,
                                prevented,
                                attempted: rem,
                            },
                        );
                        if is_none_reflect {
                            None
                        } else {
                            source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                                source,
                                batch,
                                recipient: target_recipient,
                                stage: work.batch.stage(),
                                allocations,
                            })
                        }
                    }
                    crate::characteristics::StaticDamageOp::PreventAtMost(max) => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let leave = if rem <= RulesInteger::from(i64::from(max)) {
                            0.into()
                        } else {
                            rem
                        };
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::LeaveOneLoyalty => {
                        let DamageRecipient::Planeswalker(pw_id) = target_recipient else {
                            return Err(DamageError::InapplicableEffect.into());
                        };
                        let loyalty = self
                            .characteristics
                            .loyalty
                            .get(&pw_id)
                            .cloned()
                            .unwrap_or_else(|| RulesInteger::from(0));
                        let leave = if loyalty > RulesInteger::from(1) {
                            loyalty.minus(&RulesInteger::from(1))
                        } else {
                            RulesInteger::from(0)
                        };
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventAllBut(remaining) => {
                        let leave = RulesInteger::from(i64::from(remaining));
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::PreventHalf { round_up } => {
                        let rem = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .remaining()
                            .clone();
                        let half_down = rem.nonnegative_half_rounded_down();
                        let leave = if round_up {
                            half_down
                        } else {
                            rem.minus(&half_down)
                        };
                        let allocations = work.batch.limit_damage(application, eligible, leave)?;
                        prevented_total =
                            prevented_total.plus(&Self::allocations_total(&allocations));
                        source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                            source,
                            batch,
                            recipient: target_recipient,
                            stage: work.batch.stage(),
                            allocations,
                        })
                    }
                    crate::characteristics::StaticDamageOp::HealPreviousDamage => None,
                    crate::characteristics::StaticDamageOp::ReplaceWithMinusOneCounters => {
                        let DamageRecipient::Creature(creature_id) = target_recipient else {
                            return Err(DamageError::InapplicableEffect.into());
                        };
                        let replaced = work.batch.replace_static_component_all(application)?;
                        let raw = crate::characteristics::PowerToughnessCounters {
                            plus_one: 0.into(),
                            minus_one: replaced,
                        };
                        let added = self.adjusted_pt_counters(
                            &before.view().evaluated,
                            creature_id,
                            raw,
                            None,
                        )?;
                        if !added.valid_placement() {
                            return Ok(());
                        }
                        let prev = self.characteristics.counters(creature_id);
                        self.characteristics.place_counters(creature_id, &added)?;
                        let after_c = self.characteristics.counters(creature_id);
                        return self.emit_from(
                            EventCause::DamageAdjusted { batch },
                            &before,
                            None,
                            append,
                            |old, new, _| {
                                Ok(vec![RulesOccurrence::CountersPlaced {
                                    object: creature_id,
                                    before_appearance: Box::new(
                                        old.appearance(creature_id)
                                            .ok_or(EffectError::InconsistentProgram)?,
                                    ),
                                    after_appearance: Box::new(
                                        new.appearance(creature_id)
                                            .ok_or(EffectError::InconsistentProgram)?,
                                    ),
                                    before: prev.clone(),
                                    added: added.clone(),
                                    after: after_c.clone(),
                                }])
                            },
                        );
                    }
                    crate::characteristics::StaticDamageOp::ReplaceWithBody(body) => {
                        let dmg_src_ctrl = work
                            .batch
                            .component(attempt)
                            .ok_or(DamageError::InapplicableEffect)?
                            .attempt()
                            .source
                            .controller();
                        let replaced = work.batch.replace_static_component_all(application)?;
                        let affected_player = match target_recipient {
                            DamageRecipient::Player(p) => p,
                            _ => dmg_src_ctrl,
                        };
                        let damage_source_object =
                            work.batch
                                .component(attempt)
                                .and_then(|c| match &c.attempt().source {
                                    crate::damage::DamageSource::Object { object, .. } => {
                                        Some(object.id())
                                    }
                                    _ => None,
                                });
                        work.followups.push_back(DamageFollowup::InlineBody {
                            replacement: Box::new(
                                crate::effects::event_replacement::EventBodyReplacement {
                                    source: source_obj,
                                    ability: ability_id,
                                    controller: rule_ctrl,
                                    affected_player,
                                    optional: false,
                                    body: *body,
                                },
                            ),
                            subject: damage_source_object,
                            target: None,
                            prevented: replaced,
                            attempted: None,
                        });
                        None
                    }
                }
            }
            (DamageEffectId::TemporaryPrevention(rule_id), DamageScope::Component(attempt)) => {
                let target_recipient = work
                    .batch
                    .component(attempt)
                    .ok_or(DamageError::InapplicableEffect)?
                    .attempt()
                    .target;
                let rem = work
                    .batch
                    .component(attempt)
                    .ok_or(DamageError::InapplicableEffect)?
                    .remaining()
                    .clone();
                let damage_source_ctrl = work
                    .batch
                    .component(attempt)
                    .ok_or(DamageError::InapplicableEffect)?
                    .attempt()
                    .source
                    .controller();
                let (
                    source_obj,
                    source_damage,
                    source_entry,
                    rule_ctrl,
                    bound_target,
                    shield_amount,
                    half_round_down,
                    followup,
                ) = self
                    .temporary_rules
                    .iter()
                    .find_map(|active| {
                        if active.id != rule_id || active.consumed {
                            return None;
                        }
                        let crate::program::TemporaryRuleKind::PreventDamageShield {
                            amount,
                            half_round_down,
                            followup,
                            ..
                        } = &active.rule
                        else {
                            return None;
                        };
                        let resolved = match amount.as_deref() {
                            Some(crate::program::ValueExpr::Literal(a)) if a.is_positive() => {
                                Some(a.clone())
                            }
                            Some(_) => return None,
                            None => None,
                        };
                        Some((
                            active.source_object,
                            active.source_damage.clone(),
                            active.source_entry,
                            active.controller,
                            active.target,
                            resolved,
                            *half_round_down,
                            followup.as_deref().cloned(),
                        ))
                    })
                    .ok_or(DamageError::InapplicableEffect)?;
                let can_prevent = work
                    .batch
                    .component(attempt)
                    .is_some_and(crate::damage::DamageComponent::can_prevent_damage);
                let prevented = match shield_amount {
                    Some(cap) => rem.clone().min(cap),
                    None if half_round_down => rem.nonnegative_half_rounded_down(),
                    None => rem.clone(),
                };
                let leave = rem.minus(&prevented);
                let allocations = if !can_prevent {
                    work.batch
                        .consume_non_preventing_application(application, &eligible)?;
                    Vec::new()
                } else {
                    work.batch.limit_damage(application, eligible, leave)?
                };
                let actual_prevented = Self::allocations_total(&allocations);
                prevented_total = prevented_total.plus(&actual_prevented);
                let stage = work.batch.stage();
                if let Some(f) = followup
                    && (actual_prevented.is_positive()
                        || (f.applies_when_unpreventable() && prevented.is_positive()))
                {
                    let damage_source_object = work.batch.component(attempt).and_then(|c| match &c
                        .attempt()
                        .source
                    {
                        crate::damage::DamageSource::Object { object, .. } => Some(object.id()),
                        _ => None,
                    });
                    Self::queue_damage_prevent_followup(
                        self.window.cards(),
                        &self.programs,
                        &before.view().evaluated,
                        &mut work.followups,
                        f,
                        PreventFollowupContext {
                            batch,
                            source_object: source_obj,
                            source_damage,
                            source_entry,
                            ability_id: crate::characteristics::StaticAbilityId(rule_id),
                            rule_controller: rule_ctrl,
                            target_recipient,
                            damage_source_object,
                            damage_source_controller: damage_source_ctrl,
                            bound_target,
                            attempted: prevented.clone(),
                            prevented: actual_prevented,
                        },
                    );
                }
                if let Some(active) = self
                    .temporary_rules
                    .iter_mut()
                    .find(|active| active.id == rule_id)
                    && let crate::program::TemporaryRuleKind::PreventDamageShield {
                        amount,
                        one_shot,
                        ..
                    } = &mut active.rule
                {
                    if let Some(expr) = amount
                        && let crate::program::ValueExpr::Literal(cur) = expr.as_mut()
                    {
                        *cur = cur.minus(&prevented).max(0.into());
                        if !cur.is_positive() {
                            active.consumed = true;
                        }
                    }
                    if *one_shot {
                        active.consumed = true;
                    }
                }
                source_obj.map(|source| RulesOccurrence::StaticDamagePrevented {
                    source,
                    batch,
                    recipient: target_recipient,
                    stage,
                    allocations,
                })
            }
            _ => return Err(EffectError::WrongDamageFrame),
        };
        self.record_resolution_damage_prevented(&prevented_total);
        if let Some(result) = result {
            extra_occurrences.push(result);
        }
        if extra_occurrences.is_empty() {
            return Ok(());
        }
        self.emit_from(
            EventCause::DamageAdjusted { batch },
            &before,
            None,
            append,
            |_, _, _| Ok(extra_occurrences.clone()),
        )
    }

    fn damage_attempt_other_permanent_shares_color(
        attempt: &crate::damage::DamageAttempt,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let crate::damage::DamageSource::Object { object, .. } = &attempt.source else {
            return false;
        };
        let rec_id = match attempt.target {
            DamageRecipient::Creature(id)
            | DamageRecipient::Planeswalker(id)
            | DamageRecipient::Battle(id) => id,
            DamageRecipient::Player(_) => return false,
        };
        if object.id() == rec_id {
            return false;
        }
        evaluated
            .get(object.id())
            .zip(evaluated.get(rec_id))
            .is_some_and(|(src, rec)| {
                src.defined
                    .colors
                    .iter()
                    .any(|c| rec.defined.colors.contains(c))
            })
    }

    /// Match a [`DamageSource`] against an [`ObjectFilter`], falling back to the source's
    /// printed/stack `Program` snapshot when the source is not currently a battlefield permanent
    /// (e.g. a resolving Instant or Sorcery spell on the stack, or a departed permanent).
    fn damage_source_matches_object_filter(
        &self,
        source: &DamageSource,
        filter: crate::program::ObjectFilter,
        controller: SeatId,
        rule_source: Option<ObjectId>,
        excluded: &BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        match source {
            DamageSource::Object {
                object,
                controller: src_ctrl,
            } => {
                if let Some(view) = evaluated.get(object.id()) {
                    return self.matches_object_filter(
                        filter,
                        view,
                        controller,
                        rule_source,
                        excluded,
                        evaluated,
                    );
                }
                if let Some(program) = self
                    .copiable_program(object.id())
                    .or_else(|| object.base_program(&self.programs))
                {
                    let mut snap = Self::snapshot_from_program(object, program);
                    snap.controller = *src_ctrl;
                    return self.snapshot_matches_filter(&snap, filter, controller, rule_source);
                }
                false
            }
            DamageSource::SpellCopy { .. } | DamageSource::Emblem { .. } => false,
        }
    }
}
