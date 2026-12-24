//! An entry-copy choice precedes general entry replacements and uses the unchanged donor world.
use super::*;
use crate::program::{EntryCopyRule, Supertype};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EntryCopyResult {
    pub(super) definition: Arc<Program>,
    pub(super) extra_counters: usize,
    /// Non-copiable typed entry counters granted by the copy replacement itself (CR 614.1c / 707.2,
    /// e.g. `Dominion Saboteur`), kept off `definition.entry_counter_abilities` so later clones do not inherit them.
    pub(super) extra_typed_counters: Vec<(CounterKind, RulesInteger)>,
    pub(super) on_copy_rider: Option<(Box<ExecutableBody>, ObjectId)>,
    pub(super) until_end_of_turn: bool,
    pub(super) until_turned_face_down: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CopyWorldSnapshot {
    active_player: SeatId,
    active_planes: Vec<ObjectId>,
    step: Option<crate::turn::Step>,
    participants: Vec<SeatId>,
    life: crate::life::LifeState,
    entry_creature_types: BTreeMap<ObjectId, CreatureTypeId>,
    mana: BTreeMap<(SeatId, crate::mana::ManaType), RulesInteger>,
    combat: Option<crate::combat::CombatState>,
    cards: GameObjects,
    programs: Arc<BTreeMap<CardId, Program>>,
    state: CharacteristicState,
    vocabulary: Arc<CreatureTypeVocabulary>,
    objects: BTreeMap<ObjectId, ObjectCharacteristics>,
    name_rules: Arc<spellwake_contracts::names::NameRules>,
    has_all_ability_removal: bool,
    temp_ability_removals: Vec<(
        Option<ObjectId>,
        SeatId,
        crate::characteristics::PermanentSelector,
    )>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct EntryCopyPool {
    programs: BTreeMap<ObjectId, Arc<Program>>,
    snapshots: BTreeMap<ObjectId, ObjectCharacteristics>,
    entrant_names: BTreeMap<ObjectId, spellwake_contracts::names::ObjectNames>,
    entrant_programs: BTreeMap<ObjectId, Arc<Program>>,
    entrant_prototype: BTreeSet<ObjectId>,
    world: Option<Arc<CopyWorldSnapshot>>,
    all_battlefield: Vec<ObjectId>,
    all_graveyard: Vec<ObjectId>,
    all_exile: Vec<ObjectId>,
    graves: Vec<ObjectId>,
    creatures: Vec<ObjectId>,
    controlled_creatures: BTreeMap<SeatId, Vec<ObjectId>>,
    artifacts: Vec<ObjectId>,
    enchantments: Vec<ObjectId>,
    controlled: BTreeMap<SeatId, Vec<ObjectId>>,
    battlefield_replacements: BTreeMap<SeatId, Vec<(ObjectId, ObjectId)>>,
    token_replacements: BTreeMap<SeatId, Vec<(ObjectId, ObjectId)>>,
}

impl EntryCopyPool {
    pub(super) fn has_battlefield_copy_rules(
        current: &EvaluatedCharacteristics,
        for_tokens: bool,
    ) -> bool {
        use crate::characteristics::{StaticContinuousAbility as Ability, StaticModifierRule};
        current.objects.values().any(|source| {
            source.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    Ability::Modifier {
                        rule: StaticModifierRule::EnterControlledCreaturesAsSourceCopy,
                        ..
                    }
                )
            }) || (!for_tokens
                && source.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        Ability::Modifier {
                            rule: StaticModifierRule::EnterControlledCreaturesAsEnchantedCopy,
                            ..
                        }
                    )
                }))
        })
    }

    pub(super) fn capture(
        window: &EffectWindow,
        current: &EvaluatedCharacteristics,
    ) -> Result<Self, EffectError> {
        let mut pool = Self::default();
        for object in window.window.cards().iter() {
            if let Some(face) = window.prospective_entry_face(object.id()) {
                pool.entrant_names.insert(object.id(), face.names.clone());
                pool.entrant_programs
                    .insert(object.id(), Arc::new(face.clone()));
            }
            if object.prototype() {
                pool.entrant_prototype.insert(object.id());
            }
            let Some(card) = current.get(object.id()) else {
                continue;
            };
            match card.zone {
                ObjectZone::Graveyard(_) if object.card_id().is_some() => {
                    pool.all_graveyard.push(object.id());
                    if card.is_creature() {
                        pool.graves.push(object.id());
                    }
                }
                ObjectZone::Exile if object.card_id().is_some() => {
                    pool.all_exile.push(object.id());
                }
                ObjectZone::Battlefield => {
                    pool.all_battlefield.push(object.id());
                    if card.is_creature()
                        || card.has_type(CardType::Planeswalker)
                        || card.has_type(CardType::Artifact)
                        || card.has_type(CardType::Enchantment)
                    {
                        let controller = card.controller.ok_or(EffectError::InconsistentProgram)?;
                        if card.is_creature() {
                            pool.creatures.push(object.id());
                            pool.controlled_creatures
                                .entry(controller)
                                .or_default()
                                .push(object.id());
                        }
                        if card.has_type(CardType::Artifact) {
                            pool.artifacts.push(object.id());
                        }
                        if card.has_type(CardType::Enchantment) {
                            pool.enchantments.push(object.id());
                        }
                        if card.is_creature() || card.has_type(CardType::Planeswalker) {
                            pool.controlled
                                .entry(controller)
                                .or_default()
                                .push(object.id());
                        }
                    }
                }
                _ => continue,
            }
            let donor = window
                .copiable_program(object.id())
                .ok_or(EffectError::InconsistentProgram)?;
            pool.programs.insert(object.id(), Arc::new(donor.clone()));
            pool.snapshots.insert(object.id(), card.clone());
        }
        for aura in current.objects.values().filter(|view| view.has_battlefield_rule(|rule| matches!(rule,
            crate::characteristics::StaticContinuousAbility::Modifier { rule: crate::characteristics::StaticModifierRule::EnterControlledCreaturesAsEnchantedCopy, .. }
        ))) {
            let (Some(TargetRef::Object(host)), Some(player)) = (aura.attached_to, aura.controller) else { continue; };
            if current.get(host).is_none_or(|view| view.zone != ObjectZone::Battlefield || !view.is_creature()) {
                continue;
            }
            pool.battlefield_replacements.entry(player).or_default().push((aura.object, host));
        }
        for source in current.objects.values().filter(|view| view.has_battlefield_rule(|rule| matches!(rule,
            crate::characteristics::StaticContinuousAbility::Modifier { rule: crate::characteristics::StaticModifierRule::EnterControlledCreaturesAsSourceCopy, .. }
        ))) {
            let player = source.controller.ok_or(EffectError::InconsistentProgram)?;
            if let std::collections::btree_map::Entry::Vacant(entry) = pool.programs.entry(source.object) {
                let program = window.copiable_program(source.object).ok_or(EffectError::InconsistentProgram)?;
                entry.insert(Arc::new(program.clone()));
            }
            pool.battlefield_replacements.entry(player).or_default().push((source.object, source.object));
            pool.token_replacements.entry(player).or_default().push((source.object, source.object));
        }
        let active_planes: Vec<ObjectId> = window
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        let has_all_ability_removal = window.has_active_all_ability_removal(current);
        let temp_ability_removals: Vec<_> = if has_all_ability_removal {
            window
                .temporary_rules
                .iter()
                .filter_map(|active| {
                    if active.consumed {
                        return None;
                    }
                    if let Some(crate::characteristics::StaticContinuousAbility::Battlefield {
                        selector,
                        parts,
                        ..
                    }) = window.active_temporary_static(active, current)
                        && EffectWindow::static_parts_remove_all_abilities(parts)
                    {
                        return Some((active.source_object, active.controller, selector.clone()));
                    }
                    None
                })
                .collect()
        } else {
            Vec::new()
        };
        pool.world = Some(Arc::new(CopyWorldSnapshot {
            active_player: window.window.active_player(),
            active_planes,
            step: window.current_step,
            participants: window.window.participants().to_vec(),
            life: window.life.clone(),
            entry_creature_types: window.entry_creature_type_choices.clone(),
            mana: window.mana.clone(),
            combat: window.combat.clone(),
            cards: window.window.cards().clone(),
            programs: Arc::clone(&window.programs),
            state: (*window.characteristics).clone(),
            vocabulary: Arc::clone(&window.creature_vocabulary),
            objects: current.objects.clone(),
            name_rules: Arc::clone(&window.name_rules),
            has_all_ability_removal,
            temp_ability_removals,
        }));
        Ok(pool)
    }
    /// CR 614.12: Re-evaluate whether `object` entering as `copied_def` under `controller`
    /// loses all abilities due to continuous effects already on the battlefield (e.g.
    /// `March of the Machines` + `Dress Down` or `Humility`).
    pub(super) fn prospective_copy_loses_all_abilities(
        &self,
        object: ObjectId,
        controller: SeatId,
        copied_def: &Program,
    ) -> bool {
        let Some(world) = &self.world else {
            return false;
        };
        if !world.has_all_ability_removal {
            return false;
        }
        let Some(prospective_cards) =
            world
                .cards
                .with_prospective_battlefield_entrant(object, controller, Some(copied_def))
        else {
            return false;
        };
        let mut prospective_state = world.state.clone();
        prospective_state.ensure_prospective_battlefield_timestamp(object);
        let programs_cow: std::borrow::Cow<'_, BTreeMap<CardId, Program>> =
            if let Some(card_id) = prospective_cards.get(object).and_then(GameObject::card_id) {
                let mut cloned = (*world.programs).clone();
                cloned.insert(card_id, copied_def.clone());
                std::borrow::Cow::Owned(cloned)
            } else {
                std::borrow::Cow::Borrowed(&world.programs)
            };
        let Ok(prospective_eval) = evaluate(CharacteristicWorld {
            active_player: world.active_player,
            active_planes: &world.active_planes,
            step: world.step,
            participants: &world.participants,
            life: Some(&world.life),
            entry_creature_types: &world.entry_creature_types,
            mana: &world.mana,
            combat: world.combat.as_ref(),
            cards: &prospective_cards,
            programs: programs_cow.as_ref(),
            state: &prospective_state,
            vocabulary: &world.vocabulary,
            name_rules: &world.name_rules,
        }) else {
            return false;
        };
        if prospective_eval
            .get(object)
            .is_some_and(|view| view.abilities.layer6_all_removed)
        {
            return true;
        }
        for (src_opt, ctrl, selector) in &world.temp_ability_removals {
            let src = src_opt.unwrap_or(ObjectId::SENTINEL);
            if crate::characteristics::selector_matches_prospective_permanent_with_state(
                &prospective_cards,
                &prospective_eval,
                src,
                *ctrl,
                selector,
                object,
                &world.name_rules,
                Some(&prospective_state),
            ) {
                return true;
            }
        }
        false
    }
    pub(super) fn battlefield_donors(&self, controller: SeatId) -> &[(ObjectId, ObjectId)] {
        self.battlefield_replacements
            .get(&controller)
            .map_or(&[], Vec::as_slice)
    }
    pub(super) fn token_donors(&self, controller: SeatId) -> &[(ObjectId, ObjectId)] {
        self.token_replacements
            .get(&controller)
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn battlefield_copy(
        &self,
        donor: ObjectId,
        previous: Option<&EntryCopyResult>,
    ) -> Result<EntryCopyResult, EffectError> {
        let definition = self
            .programs
            .get(&donor)
            .ok_or(EffectError::InconsistentProgram)?
            .clone();
        Ok(EntryCopyResult {
            definition,
            extra_counters: previous.map_or(0, |copy| copy.extra_counters),
            extra_typed_counters: previous
                .map(|copy| copy.extra_typed_counters.clone())
                .unwrap_or_default(),
            on_copy_rider: previous.and_then(|copy| copy.on_copy_rider.clone()),
            until_end_of_turn: previous.is_some_and(|copy| copy.until_end_of_turn),
            until_turned_face_down: previous.is_some_and(|copy| copy.until_turned_face_down),
        })
    }

    fn matching_domain(
        &self,
        zone: crate::program::EntryCopyZone,
        filter: crate::program::ObjectFilter,
        controller: SeatId,
    ) -> Vec<ObjectId> {
        let candidates = match zone {
            crate::program::EntryCopyZone::Battlefield => &self.all_battlefield,
            crate::program::EntryCopyZone::OwnGraveyard
            | crate::program::EntryCopyZone::AnyGraveyard
            | crate::program::EntryCopyZone::OpponentGraveyard => &self.all_graveyard,
            crate::program::EntryCopyZone::OwnExile
            | crate::program::EntryCopyZone::AnyExile
            | crate::program::EntryCopyZone::OpponentExile => &self.all_exile,
        };
        let excluded = BTreeSet::new();
        let is_opponent = |a: SeatId, b: SeatId| {
            self.world
                .as_ref()
                .map_or(a != b, |w| w.state.is_opponent_of(&w.participants, a, b))
        };
        let matches_clause = |clause: crate::program::ObjectClause,
                              snap: &ObjectCharacteristics| {
            let ctrl_ok = match clause.controller {
                crate::program::ControllerFilter::Any => true,
                crate::program::ControllerFilter::You => snap.controller == Some(controller),
                crate::program::ControllerFilter::Opponent => {
                    snap.controller.is_some_and(|s| is_opponent(controller, s))
                }
                crate::program::ControllerFilter::NotYou => {
                    snap.controller.is_some_and(|s| s != controller)
                }
                crate::program::ControllerFilter::OwnerYou => snap.owner == controller,
                crate::program::ControllerFilter::OwnerOpponent => {
                    is_opponent(controller, snap.owner)
                }
                crate::program::ControllerFilter::Player(s) => snap.controller == Some(s),
                crate::program::ControllerFilter::OpponentOf(Some(s)) => {
                    snap.controller.is_some_and(|c| is_opponent(s, c))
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
                | crate::program::ControllerFilter::EnchantedPlayer
                | crate::program::ControllerFilter::PlayerToLeft
                | crate::program::ControllerFilter::PlayerToRight
                | crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer
                | crate::program::ControllerFilter::PlayerToRightOfLoopPlayer
                | crate::program::ControllerFilter::NextPlayerInDirection(_)
                | crate::program::ControllerFilter::TargetPlayersTeam => false,
                crate::program::ControllerFilter::YourTeam => snap.controller.is_some_and(|s| {
                    self.world.as_ref().map_or(s == controller, |w| {
                        crate::variants::are_teammates(&w.state.seat_teams, controller, s)
                    })
                }),
            };
            if !ctrl_ok {
                return false;
            }
            if let Some(tok) = clause.token
                && snap.is_token != tok
            {
                return false;
            }
            clause.matches_static_characteristics(snap, &excluded, || {
                Some(snap.defined.mana_value.clone())
            })
        };
        candidates
            .iter()
            .copied()
            .filter(|id| {
                let Some(snap) = self.snapshots.get(id) else {
                    return false;
                };
                if zone == crate::program::EntryCopyZone::OwnGraveyard
                    && snap.zone != ObjectZone::Graveyard(controller)
                {
                    return false;
                }
                if zone == crate::program::EntryCopyZone::OpponentGraveyard
                    && !matches!(snap.zone, ObjectZone::Graveyard(owner) if is_opponent(controller, owner))
                {
                    return false;
                }
                if zone == crate::program::EntryCopyZone::OwnExile && snap.owner != controller {
                    return false;
                }
                if zone == crate::program::EntryCopyZone::OpponentExile
                    && !is_opponent(controller, snap.owner)
                {
                    return false;
                }
                filter.any_clause(|&clause| matches_clause(clause, snap))
            })
            .collect()
    }

    pub(super) fn domain(&self, rule: &EntryCopyRule, controller: SeatId) -> Vec<ObjectId> {
        match rule {
            EntryCopyRule::GraveyardCreature => self.graves.clone(),
            EntryCopyRule::BattlefieldCreature
            | EntryCopyRule::BattlefieldCreatureWithAbility(_) => self.creatures.clone(),
            EntryCopyRule::ControlledCreature => self
                .controlled_creatures
                .get(&controller)
                .cloned()
                .unwrap_or_default(),
            EntryCopyRule::BattlefieldArtifact => self.artifacts.clone(),
            EntryCopyRule::BattlefieldEnchantment => self.enchantments.clone(),
            EntryCopyRule::ControlledCreatureOrPlaneswalker => self
                .controlled
                .get(&controller)
                .cloned()
                .unwrap_or_default(),
            EntryCopyRule::Matching(spec) => {
                self.matching_domain(spec.zone, spec.filter, controller)
            }
            EntryCopyRule::MatchingExt(spec) => {
                if let Some(cond) = &spec.condition {
                    let Some(world) = &self.world else {
                        return Vec::new();
                    };
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: world.active_player,
                        step: world.step,
                        participants: &world.participants,
                        life: Some(&world.life),
                        combat: world.combat.as_ref(),
                        cards: &world.cards,
                        programs: &world.programs,
                        state: &world.state,
                        objects: &world.objects,
                        source: ObjectId::SENTINEL,
                        controller,
                        name_rules: &world.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: None,
                    };
                    if !crate::characteristics::eval_world_condition(&ctx, cond) {
                        return Vec::new();
                    }
                }
                self.matching_domain(spec.zone, spec.filter, controller)
            }
        }
    }

    pub(super) fn select_for_token(
        &self,
        rule: &EntryCopyRule,
        controller: SeatId,
        donor: ObjectId,
        previous: Option<&EntryCopyResult>,
        token_program: &Program,
        was_embalmed: bool,
    ) -> Result<EntryCopyResult, EffectError> {
        self.select_inner(
            rule,
            controller,
            donor,
            previous,
            None,
            Some(token_program),
            was_embalmed,
        )
    }

    pub(super) fn select_for_entrant(
        &self,
        rule: &EntryCopyRule,
        controller: SeatId,
        donor: ObjectId,
        previous: Option<&EntryCopyResult>,
        entrant: Option<ObjectId>,
    ) -> Result<EntryCopyResult, EffectError> {
        self.select_inner(rule, controller, donor, previous, entrant, None, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn select_inner(
        &self,
        rule: &EntryCopyRule,
        controller: SeatId,
        donor: ObjectId,
        previous: Option<&EntryCopyResult>,
        entrant: Option<ObjectId>,
        token_program: Option<&Program>,
        was_embalmed: bool,
    ) -> Result<EntryCopyResult, EffectError> {
        if !self.domain(rule, controller).contains(&donor) {
            return Err(EffectError::IllegalTarget);
        }
        let mut definition = self
            .programs
            .get(&donor)
            .ok_or(EffectError::InconsistentProgram)?
            .clone();
        let mut extra_counters = previous.map_or(0, |copy| copy.extra_counters);
        let mut extra_typed_counters = previous
            .map(|copy| copy.extra_typed_counters.clone())
            .unwrap_or_default();
        if *rule == EntryCopyRule::ControlledCreatureOrPlaneswalker {
            Arc::make_mut(&mut definition)
                .supertypes
                .remove(&Supertype::Legendary);
            extra_counters = extra_counters
                .checked_add(1)
                .ok_or(EffectError::InconsistentProgram)?;
        }
        if let EntryCopyRule::BattlefieldCreatureWithAbility(ability) = rule {
            let definition = Arc::make_mut(&mut definition);
            let mut ability = (**ability).clone();
            let next = definition
                .activated
                .iter()
                .try_fold(0_u64, |candidate, ability| {
                    ability.id.0.checked_add(1).map(|next| next.max(candidate))
                })
                .ok_or(EffectError::InconsistentProgram)?;
            ability.id = crate::activated::ActivatedAbilityId(next);
            definition.activated.push(ability);
        }
        if let EntryCopyRule::Matching(spec) = rule {
            let def = Arc::make_mut(&mut definition);
            if spec.nonlegendary {
                def.supertypes.remove(&Supertype::Legendary);
            }
            def.card_types.extend(spec.extra_types.iter().copied());
            def.creature_subtypes
                .extend(spec.extra_creature_subtypes.iter().copied());
            def.printed_keywords
                .extend(spec.extra_keywords.iter().copied());
            if let Some((kind, count)) = spec.extra_counters
                && count > 0
            {
                def.entry_counter_abilities
                    .push(fixed_entry_counter(kind, count));
            }
            if let Some(extra_act) = &spec.extra_activated {
                let mut ability = (**extra_act).clone();
                let next = def
                    .activated
                    .iter()
                    .try_fold(0_u64, |candidate, a| {
                        a.id.0.checked_add(1).map(|n| n.max(candidate))
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                ability.id = crate::activated::ActivatedAbilityId(next);
                def.activated.push(ability);
            }
            if let Some(extra_trig) = &spec.extra_triggered {
                let mut trigger = (**extra_trig).clone();
                let next = def
                    .triggered
                    .iter()
                    .try_fold(0_u64, |candidate, t| {
                        t.id.0.checked_add(1).map(|n| n.max(candidate))
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                trigger.id = crate::program::TriggeredAbilityId(next);
                def.triggered.push(trigger);
            }
        }
        if let EntryCopyRule::MatchingExt(spec) = rule {
            let def = Arc::make_mut(&mut definition);
            if spec.nonlegendary {
                def.supertypes.remove(&Supertype::Legendary);
            }
            def.supertypes.extend(spec.extra_supertypes.iter().copied());
            if let Some(types) = &spec.override_types {
                def.card_types = types.clone();
                if !def.card_types.contains(&CardType::Creature)
                    && !def.card_types.contains(&CardType::Kindred)
                {
                    def.creature_subtypes.clear();
                }
                if !def.card_types.contains(&CardType::Artifact) {
                    def.artifact_subtypes.clear();
                }
                if !def.card_types.contains(&CardType::Enchantment) {
                    def.enchantment_subtypes.clear();
                }
                if !def.card_types.contains(&CardType::Land) {
                    def.land_subtypes.clear();
                }
                if !def.card_types.contains(&CardType::Planeswalker) {
                    def.planeswalker_subtypes.clear();
                    def.printed_loyalty = None;
                    def.loyalty_is_x = false;
                    def.loyalty_is_star = false;
                }
                if !def.card_types.contains(&CardType::Instant)
                    && !def.card_types.contains(&CardType::Sorcery)
                {
                    def.spell_subtypes.clear();
                }
            }
            def.card_types.extend(spec.extra_types.iter().copied());
            def.creature_subtypes
                .extend(spec.extra_creature_subtypes.iter().copied());
            def.artifact_subtypes
                .extend(spec.extra_artifact_subtypes.iter().copied());
            def.enchantment_subtypes
                .extend(spec.extra_enchantment_subtypes.iter().copied());
            def.land_subtypes
                .extend(spec.extra_land_subtypes.iter().copied());
            if spec.override_types.is_some()
                && spec.override_pt.is_none()
                && !def.card_types.contains(&crate::program::CardType::Creature)
                && !def
                    .artifact_subtypes
                    .contains(&crate::program::ArtifactSubtype::Vehicle)
                && let crate::program::ProgramKind::Permanent(permanent) = &mut def.kind
            {
                permanent.printed_pt = None;
                let is_pt_cda = |ab: &crate::characteristics::StaticContinuousAbility| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::CharacteristicDefining {
                            parts,
                            ..
                        } if parts.0.iter().any(|part| {
                            matches!(
                                part,
                                crate::characteristics::DefiningPart::PowerToughness { .. }
                            )
                        })
                    )
                };
                if def.continuous.as_deref().is_some_and(is_pt_cda) {
                    def.continuous = None;
                }
                def.additional_battlefield_abilities
                    .retain(|ab| !is_pt_cda(ab));
            }
            def.printed_keywords
                .extend(spec.extra_keywords.iter().copied());
            let own_program = token_program
                .or_else(|| entrant.and_then(|id| self.entrant_programs.get(&id).map(Arc::as_ref)));
            if spec.keep_own_colors
                && spec.override_colors.is_none()
                && let Some(own) = own_program
            {
                let own_colors = own.defined_colors();
                def.color_indicator = if own_colors.is_empty() {
                    None
                } else {
                    Some(own_colors.clone())
                };
                def.effect_defined_colors = Some(own_colors);
            }
            if let Some(colors) = &spec.override_colors {
                def.color_indicator = Some(colors.clone());
                def.effect_defined_colors = Some(colors.clone());
            } else if !spec.extra_colors.is_empty() {
                let mut colors = def.defined_colors();
                colors.extend(spec.extra_colors.iter().copied());
                def.effect_defined_colors = Some(colors);
            }
            if spec.no_mana_cost {
                if let crate::program::ProgramKind::Permanent(permanent) = &mut def.kind {
                    permanent.casting_cost = None;
                }
                def.x_mana_symbols = 0;
                def.hybrid_symbols.clear();
            }
            let effective_override_pt = if let Some((power, toughness)) = &spec.override_pt {
                Some(
                    crate::characteristics::PowerToughness {
                        power: power.clone(),
                        toughness: toughness.clone(),
                    }
                    .into(),
                )
            } else if spec.keep_own_pt
                && let Some(own) = own_program
            {
                let is_proto = entrant.is_some_and(|id| self.entrant_prototype.contains(&id));
                if is_proto {
                    own.prototype
                        .as_deref()
                        .and_then(|proto| proto.permanent())
                        .and_then(|p| p.printed_pt.clone())
                        .or_else(|| own.permanent().and_then(|p| p.printed_pt.clone()))
                } else {
                    own.permanent().and_then(|p| p.printed_pt.clone())
                }
            } else {
                None
            };
            if let Some(printed_pt) = effective_override_pt
                && let crate::program::ProgramKind::Permanent(permanent) = &mut def.kind
            {
                permanent.printed_pt = Some(printed_pt);
                let is_pt_cda = |ab: &crate::characteristics::StaticContinuousAbility| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::CharacteristicDefining {
                            parts,
                            ..
                        } if parts.0.iter().any(|part| {
                            matches!(
                                part,
                                crate::characteristics::DefiningPart::PowerToughness { .. }
                            )
                        })
                    )
                };
                if def.continuous.as_deref().is_some_and(is_pt_cda) {
                    def.continuous = None;
                }
                def.additional_battlefield_abilities
                    .retain(|ab| !is_pt_cda(ab));
            }
            if spec.keep_name
                && let Some(original_names) = previous
                    .map(|copy| &copy.definition.names)
                    .or_else(|| entrant.and_then(|id| self.entrant_names.get(&id)))
            {
                def.names = original_names.clone();
            }
            if spec.enters_tapped
                && let crate::program::ProgramKind::Permanent(permanent) = &mut def.kind
            {
                permanent.entry_tap = Some(crate::land::EntryTap::Always);
            }
            for extra_act in &spec.extra_activated {
                let mut ability = extra_act.clone();
                let next = def
                    .activated
                    .iter()
                    .try_fold(0_u64, |candidate, a| {
                        a.id.0.checked_add(1).map(|n| n.max(candidate))
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                ability.id = crate::activated::ActivatedAbilityId(next);
                def.activated.push(ability);
            }
            for extra_mana in &spec.extra_mana {
                let mut mana_ability = extra_mana.clone();
                let next = def
                    .mana
                    .iter()
                    .try_fold(0_u64, |candidate, m| {
                        m.id.0.checked_add(1).map(|n| n.max(candidate))
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                mana_ability.id = crate::mana::ManaAbilityId(next);
                def.mana.push(mana_ability);
            }
            for extra_trig in &spec.extra_triggered {
                let mut trigger = extra_trig.clone();
                let next = def
                    .triggered
                    .iter()
                    .try_fold(0_u64, |candidate, t| {
                        t.id.0.checked_add(1).map(|n| n.max(candidate))
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                trigger.id = crate::program::TriggeredAbilityId(next);
                def.triggered.push(trigger);
            }
            for extra_stat in &spec.extra_static {
                let next = def
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&def.additional_battlefield_abilities)
                    .try_fold(0_u64, |candidate, ab| {
                        ab.id().0.checked_add(1).map(|n| n.max(candidate))
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                def.additional_battlefield_abilities.push(
                    extra_stat
                        .clone()
                        .with_component_id(crate::characteristics::StaticAbilityId(next)),
                );
            }
            if spec.keep_own_other_abilities
                && let Some(own) = entrant.and_then(|id| self.entrant_programs.get(&id))
            {
                def.printed_keywords
                    .extend(own.printed_keywords.iter().copied());
                for own_act in &own.activated {
                    let next = def
                        .activated
                        .iter()
                        .try_fold(0_u64, |candidate, a| {
                            a.id.0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    let mut ability = own_act.clone();
                    ability.id = crate::activated::ActivatedAbilityId(next);
                    def.activated.push(ability);
                }
                for own_mana in &own.mana {
                    let next = def
                        .mana
                        .iter()
                        .try_fold(0_u64, |candidate, m| {
                            m.id.0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    let mut mana_ability = own_mana.clone();
                    mana_ability.id = crate::mana::ManaAbilityId(next);
                    def.mana.push(mana_ability);
                }
                for own_trig in &own.triggered {
                    let next = def
                        .triggered
                        .iter()
                        .try_fold(0_u64, |candidate, t| {
                            t.id.0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    let mut trigger = own_trig.clone();
                    trigger.id = crate::program::TriggeredAbilityId(next);
                    def.triggered.push(trigger);
                }
                for own_stat in own
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&own.additional_battlefield_abilities)
                {
                    let next = def
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&def.additional_battlefield_abilities)
                        .try_fold(0_u64, |candidate, ab| {
                            ab.id().0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    let new_id = crate::characteristics::StaticAbilityId(next);
                    let cloned = own_stat.clone().with_component_id(new_id);
                    if let Some(cond) = own.static_conditions.get(&own_stat.id()) {
                        def.static_conditions.insert(new_id, cond.clone());
                    }
                    if def.continuous.is_none() {
                        def.continuous = Some(Box::new(cloned));
                    } else if cloned.allowed_as_additional() {
                        def.additional_battlefield_abilities.push(cloned);
                    }
                }
            }
            for &(kind, count) in &spec.extra_counters {
                if count > 0 {
                    def.entry_counter_abilities
                        .push(fixed_entry_counter(kind, count));
                }
            }
            for ability in &spec.extra_counter_abilities {
                def.entry_counter_abilities.push(ability.clone());
            }
            if let Some(world) = &self.world {
                if spec.copy_counters_from_copied {
                    for (kind, count) in world.state.all_permanent_counters(donor) {
                        if count.is_positive() {
                            extra_typed_counters.push((kind, count));
                        }
                    }
                }
                let donor_controller = self.snapshots.get(&donor).and_then(|snap| snap.controller);
                for (cond, kind, count) in &spec.conditional_counters {
                    if *count == 0 {
                        continue;
                    }
                    let eval_source = if condition_uses_entrant_source(cond) {
                        entrant.unwrap_or(donor)
                    } else {
                        donor
                    };
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: world.active_player,
                        step: world.step,
                        participants: &world.participants,
                        life: Some(&world.life),
                        combat: world.combat.as_ref(),
                        cards: &world.cards,
                        programs: &world.programs,
                        state: &world.state,
                        objects: &world.objects,
                        source: eval_source,
                        controller,
                        name_rules: &world.name_rules,
                        trigger_subject: Some(donor),
                        related_player: donor_controller,
                        defending_player: None,
                        mana: None,
                    };
                    if crate::characteristics::eval_world_condition(&ctx, cond) {
                        def.entry_counter_abilities
                            .push(fixed_entry_counter(*kind, *count));
                    }
                }
                for grant in &spec.conditional_grants {
                    let eval_source = if condition_uses_entrant_source(&grant.condition) {
                        entrant.unwrap_or(donor)
                    } else {
                        donor
                    };
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: world.active_player,
                        step: world.step,
                        participants: &world.participants,
                        life: Some(&world.life),
                        combat: world.combat.as_ref(),
                        cards: &world.cards,
                        programs: &world.programs,
                        state: &world.state,
                        objects: &world.objects,
                        source: eval_source,
                        controller,
                        name_rules: &world.name_rules,
                        trigger_subject: Some(donor),
                        related_player: donor_controller,
                        defending_player: None,
                        mana: None,
                    };
                    if crate::characteristics::eval_world_condition(&ctx, &grant.condition) {
                        def.printed_keywords.extend(grant.keywords.iter().copied());
                        for extra_act in &grant.activated {
                            let mut ability = extra_act.clone();
                            let next = def
                                .activated
                                .iter()
                                .try_fold(0_u64, |candidate, a| {
                                    a.id.0.checked_add(1).map(|n| n.max(candidate))
                                })
                                .ok_or(EffectError::InconsistentProgram)?;
                            ability.id = crate::activated::ActivatedAbilityId(next);
                            def.activated.push(ability);
                        }
                        for extra_trig in &grant.triggered {
                            let mut trigger = extra_trig.clone();
                            let next = def
                                .triggered
                                .iter()
                                .try_fold(0_u64, |candidate, t| {
                                    t.id.0.checked_add(1).map(|n| n.max(candidate))
                                })
                                .ok_or(EffectError::InconsistentProgram)?;
                            trigger.id = crate::program::TriggeredAbilityId(next);
                            def.triggered.push(trigger);
                        }
                    }
                }
            }
            for cond_mod in &spec.conditional_exceptions {
                let embalm_ok = !cond_mod.require_embalmed || was_embalmed;
                if !embalm_ok {
                    continue;
                }
                let world_ok = match &cond_mod.condition {
                    None => true,
                    Some(cond) => self.world.as_ref().is_some_and(|world| {
                        let donor_controller =
                            self.snapshots.get(&donor).and_then(|snap| snap.controller);
                        let eval_source = if condition_uses_entrant_source(cond) {
                            entrant.unwrap_or(donor)
                        } else {
                            donor
                        };
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: world.active_player,
                            step: world.step,
                            participants: &world.participants,
                            life: Some(&world.life),
                            combat: world.combat.as_ref(),
                            cards: &world.cards,
                            programs: &world.programs,
                            state: &world.state,
                            objects: &world.objects,
                            source: eval_source,
                            controller,
                            name_rules: &world.name_rules,
                            trigger_subject: Some(donor),
                            related_player: donor_controller,
                            defending_player: None,
                            mana: None,
                        };
                        crate::characteristics::eval_world_condition(&ctx, cond)
                    }),
                };
                if !world_ok {
                    continue;
                }
                if cond_mod.no_mana_cost {
                    if let crate::program::ProgramKind::Permanent(permanent) = &mut def.kind {
                        permanent.casting_cost = None;
                    }
                    def.x_mana_symbols = 0;
                    def.hybrid_symbols.clear();
                }
                if let Some(colors) = &cond_mod.override_colors {
                    def.color_indicator = if colors.is_empty() {
                        None
                    } else {
                        Some(colors.clone())
                    };
                    def.effect_defined_colors = Some(colors.clone());
                } else if !cond_mod.extra_colors.is_empty() {
                    let mut colors = def.defined_colors();
                    colors.extend(cond_mod.extra_colors.iter().copied());
                    def.effect_defined_colors = Some(colors);
                }
                def.supertypes
                    .extend(cond_mod.extra_supertypes.iter().copied());
                def.card_types.extend(cond_mod.extra_types.iter().copied());
                def.creature_subtypes
                    .extend(cond_mod.extra_creature_subtypes.iter().copied());
                if let Some((power, toughness)) = &cond_mod.override_pt
                    && let crate::program::ProgramKind::Permanent(permanent) = &mut def.kind
                {
                    permanent.printed_pt = Some(
                        crate::characteristics::PowerToughness {
                            power: power.clone(),
                            toughness: toughness.clone(),
                        }
                        .into(),
                    );
                }
            }
        }
        let on_copy_rider = match rule {
            EntryCopyRule::MatchingExt(spec) => spec
                .on_copy_rider
                .as_ref()
                .map(|body| (body.clone(), donor)),
            _ => previous.and_then(|copy| copy.on_copy_rider.clone()),
        };
        let until_end_of_turn = match rule {
            EntryCopyRule::MatchingExt(spec) => spec.until_end_of_turn,
            _ => previous.is_some_and(|copy| copy.until_end_of_turn),
        };
        let until_turned_face_down = match rule {
            EntryCopyRule::MatchingExt(spec) => spec.until_turned_face_down,
            _ => previous.is_some_and(|copy| copy.until_turned_face_down),
        };
        Ok(EntryCopyResult {
            definition,
            extra_counters,
            extra_typed_counters,
            on_copy_rider,
            until_end_of_turn,
            until_turned_face_down,
        })
    }
}

pub(super) fn fixed_entry_counter(
    kind: CounterKind,
    count: u8,
) -> crate::program::EntryCounterAbility {
    match kind {
        CounterKind::PlusOne => {
            crate::program::EntryCounterAbility::FixedPlusOne(i64::from(count).into())
        }
        CounterKind::MinusOne => {
            crate::program::EntryCounterAbility::FixedMinusOne(i64::from(count).into())
        }
        CounterKind::Charge => {
            crate::program::EntryCounterAbility::FixedCharge(i64::from(count).into())
        }
        CounterKind::Loyalty => {
            crate::program::EntryCounterAbility::FixedLoyalty(i64::from(count).into())
        }
        other => crate::program::EntryCounterAbility::FixedNamed {
            kind: other,
            amount: i64::from(count).into(),
        },
    }
}

fn expr_uses_entrant_source(expr: &crate::program::ValueExpr) -> bool {
    use crate::program::{EventValueKind, SourceStateExpr, ValueExpr};
    match expr {
        ValueExpr::SourceState(kind) => matches!(
            kind,
            SourceStateExpr::ManaSpentToCast
                | SourceStateExpr::ColorsSpentToCast
                | SourceStateExpr::ManaTypeSpentToCast(_)
                | SourceStateExpr::ManaSpentFromTrait(_)
                | SourceStateExpr::CastFromOutsideHand
                | SourceStateExpr::CastFromExile
                | SourceStateExpr::CastFromGraveyard
                | SourceStateExpr::CastDuringMainPhase
                | SourceStateExpr::Bargained
                | SourceStateExpr::PaidEmergeCost
                | SourceStateExpr::EscapeExiledCreatureHadKeyword(_)
                | SourceStateExpr::GiftPromised
                | SourceStateExpr::Cleaved
                | SourceStateExpr::EvidenceCollected
                | SourceStateExpr::EnteredFromGraveyard
                | SourceStateExpr::PaidAlternative
                | SourceStateExpr::ImpendingPaid
                | SourceStateExpr::WasCast { .. }
                | SourceStateExpr::EnteredFromZone(_)
                | SourceStateExpr::PlayedFromZone(_)
                | SourceStateExpr::KickedIndex(_)
        ),
        ValueExpr::EventValue(kind) => matches!(
            kind,
            EventValueKind::KickerCount(_)
                | EventValueKind::PaidAlternative
                | EventValueKind::Escaped
                | EventValueKind::Bargained
                | EventValueKind::CastDuringOwnMain
                | EventValueKind::CastFromGraveyard
                | EventValueKind::ManaSpentToCast
                | EventValueKind::ColorsSpentToCast
                | EventValueKind::ManaTypeSpentToCast(_)
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: false,
                    ..
                }
                | EventValueKind::CastFromOutsideHand
                | EventValueKind::CastFromExile
                | EventValueKind::GiftPromised
                | EventValueKind::Cleaved
                | EventValueKind::EvidenceCollected
                | EventValueKind::AdditionalCostPaid
        ),
        ValueExpr::Scale { expr, .. } | ValueExpr::UnaryMath { expr, .. } => {
            expr_uses_entrant_source(expr)
        }
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            expr_uses_entrant_source(a) || expr_uses_entrant_source(b)
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            expr_uses_entrant_source(left)
                || expr_uses_entrant_source(right)
                || expr_uses_entrant_source(then_value)
                || expr_uses_entrant_source(else_value)
        }
        _ => false,
    }
}

fn condition_uses_entrant_source(cond: &crate::program::ResolutionCondition) -> bool {
    expr_uses_entrant_source(&cond.left) || expr_uses_entrant_source(&cond.right)
}

impl EffectWindow {
    pub(super) fn prospective_entry_face(&self, object: ObjectId) -> Option<&Program> {
        let program = self.copiable_program(object)?;
        if self
            .linked_return_work
            .as_ref()
            .is_some_and(|work| false && work.objects.contains(&object))
        {
            return program.transform_back.as_deref();
        }
        // CR 614.12: When evaluating which ETB replacement effects apply to an entering permanent,
        // take into account its own continuous full-text static ability (e.g. Volrath's
        // Shapeshifter with Clone on top of its entering controller's graveyard).
        for ab in program
            .continuous
            .as_deref()
            .into_iter()
            .chain(&program.additional_battlefield_abilities)
        {
            if let crate::characteristics::StaticContinuousAbility::DynamicCardCopy {
                source:
                    crate::characteristics::DynamicCardCopySource::TopOfControllerGraveyardCreature,
                mode: crate::characteristics::DynamicCardCopyMode::FullText { .. },
                ..
            } = ab
            {
                let ctrl = self
                    .prospective_entry_controllers
                    .get(&object)
                    .copied()
                    .or_else(|| {
                        self.window
                            .cards()
                            .get(object)
                            .map(|c| c.controller().unwrap_or_else(|| c.owner()))
                    });
                if let Some(ctrl) = ctrl
                    && let Some(top_id) = self.window.cards().graveyard(ctrl).first().copied()
                    && let Some(top_card) = self.window.cards().get(top_id)
                    && let Some(donor) = top_card.base_program(&self.programs)
                    && donor.card_types.contains(&CardType::Creature)
                {
                    return Some(donor);
                }
                break;
            }
        }
        Some(program)
    }

    pub(super) fn prospective_definition(&self, object: ObjectId) -> Option<&Program> {
        self.prospective_entry_copies
            .get(&object)
            .map(|copy| copy.definition.as_ref())
            .or_else(|| self.prospective_entry_face(object))
    }
}
