//! Creature evasion is checked against the world at the declare-blockers turn action.
use super::*;
use crate::{
    characteristics::{BlockingKeywordIgnore, BlockingRestriction, Color},
    land::{BasicLandType, LandType},
    program::{CardType, Supertype},
};

impl EffectWindow {
    fn attacking_player_chooses_blockers(&self, evaluated: &EvaluatedCharacteristics) -> bool {
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            for ab in perm
                .printed_text
                .continuous
                .iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if active
                    && matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                            rule: crate::characteristics::CombatTargetRule::AttackingPlayerChoosesBlockers,
                            ..
                        }
                    )
                {
                    return true;
                }
            }
        }
        for active in &self.temporary_rules {
            if matches!(
                self.active_temporary_static(active, evaluated),
                Some(
                    crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                        rule:
                            crate::characteristics::CombatTargetRule::AttackingPlayerChoosesBlockers,
                        ..
                    }
                )
            ) {
                return true;
            }
        }
        false
    }

    fn can_block_as_though_untapped(
        &self,
        evaluated: &EvaluatedCharacteristics,
        blocker_id: ObjectId,
    ) -> bool {
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::CanBlockAsThoughUntapped,
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        ctrl,
                        selector,
                        blocker_id,
                        &self.name_rules,
                    )
                {
                    return true;
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule: crate::characteristics::CombatTargetRule::CanBlockAsThoughUntapped,
                ..
            }) = self.active_temporary_static(active, evaluated)
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    blocker_id,
                    &self.name_rules,
                )
            {
                return true;
            }
        }
        false
    }

    fn additional_blockers_from_combat_rules(
        &self,
        evaluated: &EvaluatedCharacteristics,
        blocker_id: ObjectId,
    ) -> usize {
        let mut total = 0usize;
        let eval_expr =
            |src_id: Option<ObjectId>, ctrl: SeatId, expr: &crate::program::ValueExpr| {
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
                    source: src_id.unwrap_or(ObjectId::SENTINEL),
                    controller: ctrl,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: None,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                let val = crate::characteristics::eval_world_value_expr(&ctx, expr);
                if val.is_positive() {
                    val.to_usize().unwrap_or(0)
                } else {
                    0
                }
            };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule: crate::characteristics::CombatTargetRule::CanBlockAdditionalExpr(expr),
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        ctrl,
                        selector,
                        blocker_id,
                        &self.name_rules,
                    )
                {
                    total = total.saturating_add(eval_expr(Some(perm.object), ctrl, expr));
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule: crate::characteristics::CombatTargetRule::CanBlockAdditionalExpr(expr),
                ..
            }) = self.active_temporary_static(active, evaluated)
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    blocker_id,
                    &self.name_rules,
                )
            {
                total =
                    total.saturating_add(eval_expr(active.source_object, active.controller, expr));
            }
        }
        total
    }

    pub(super) fn blocking_domain(&self, actor: SeatId) -> Result<BlockersDecision, EffectError> {
        self.blocking_domain_with_mode(actor, self.turn_randomize_blocker_piles)
    }

    pub(super) fn blocking_domain_strict(
        &self,
        actor: SeatId,
    ) -> Result<BlockersDecision, EffectError> {
        self.blocking_domain_with_mode(actor, false)
    }

    fn blocking_domain_with_mode(
        &self,
        actor: SeatId,
        pile_division_mode: bool,
    ) -> Result<BlockersDecision, EffectError> {
        let combat = self.combat.as_ref().ok_or(CombatError::InvalidContext)?;
        let evaluated = self.evaluated_characteristics()?;
        let max_blockers: Option<usize> = evaluated
            .objects
            .values()
            .filter(|view| view.zone == ObjectZone::Battlefield)
            .filter_map(|view| view.abilities.combat_limits.max_blockers.map(usize::from))
            .min();
        let single_blocker = combat.one_blocker_for.contains(&actor)
            || max_blockers == Some(1)
            || evaluated.objects.values().any(|view| {
                view.zone == ObjectZone::Battlefield && view.abilities.combat_limits.one_blocker
            });
        let defenders_lands = landwalk_abilities(&evaluated, actor);
        let blockers: Vec<_> = self
            .window
            .cards()
            .iter()
            .filter(|card| {
                card.zone() == ObjectZone::Battlefield
                    && card.controller() == Some(actor)
                    && (card.tapped() == Some(false)
                        || self.can_block_as_though_untapped(&evaluated, card.id()))
            })
            .filter_map(|card| evaluated.get(card.id()))
            .filter(|current| {
                current.is_creature()
                    && !current.has_type(CardType::Battle)
                    && !current.has_keyword(KeywordAbility::Decayed)
                    && self.blessing_allows_combat(current, actor)
                    && self.soulbond_allows_combat(current, &evaluated)
            })
            .collect();
        let barred_blocks: BTreeSet<_> = evaluated
            .objects
            .values()
            .filter(|p| {
                p.zone == ObjectZone::Battlefield
                    && p.abilities.all_attack_requirements().any(|r| {
                        r == crate::program::AttackRequirement::EnchantedCannotAttackOrBlockController
                    })
            })
            .filter_map(|p| match p.attached_to {
                Some(TargetRef::Object(host)) => Some((host, p.controller?)),
                _ => None,
            })
            .collect();
        let mut choices: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut attackers = Vec::new();
        let defending_creatures = evaluated
            .objects
            .values()
            .filter(|c| {
                c.zone == ObjectZone::Battlefield && c.controller == Some(actor) && c.is_creature()
            })
            .count();
        let mut minimums = BTreeMap::new();
        let mut require_at_least_one_block = BTreeSet::new();
        let mut at_most_one_blocker = BTreeSet::new();
        for attack in combat
            .attackers()
            .filter(|attack| attack.defender() == actor)
        {
            let id = attack.combatant().object();
            let attacker = evaluated.get(id).ok_or(CombatError::InvalidContext)?;
            attackers.push(id);
            use crate::characteristics::BlockingRestriction;
            let mut minimum = if attacker.has_keyword(KeywordAbility::Menace) {
                2
            } else {
                1
            };
            for restriction in &attacker.blocking_restrictions {
                if let BlockingRestriction::AtLeastBlockers(n) = *restriction {
                    minimum = minimum.max(n as usize);
                }
            }
            if attacker
                .blocking_restrictions
                .contains(&BlockingRestriction::AllDefendingCreaturesMustBlock)
            {
                minimum = minimum.max(defending_creatures);
            }
            let max_one = attacker
                .blocking_restrictions
                .contains(&BlockingRestriction::AtMostOneBlocker)
                || attacker
                    .blocking_restrictions
                    .contains(&BlockingRestriction::CannotBeBlockedByMoreThan(1));
            if max_one {
                at_most_one_blocker.insert(id);
            }
            let mut available = Vec::new();
            for blocker in &blockers {
                if !attacker
                    .controller
                    .is_some_and(|seat| barred_blocks.contains(&(blocker.object, seat)))
                    && self.can_block(&evaluated, attacker, blocker, &defenders_lands)?
                {
                    available.push(blocker.object);
                }
            }
            if minimum > 1 && (single_blocker || max_one || available.len() < minimum) {
                continue;
            }
            if minimum > 1 {
                minimums.insert(id, minimum);
            }
            let must_be_blocked_by_two = attacker
                .blocking_restrictions
                .contains(&BlockingRestriction::MustBeBlockedByTwoOrMore);
            if !available.is_empty()
                && (attacker
                    .blocking_restrictions
                    .contains(&BlockingRestriction::MustBeBlocked)
                    || must_be_blocked_by_two)
            {
                require_at_least_one_block.insert(id);
                if must_be_blocked_by_two && available.len() >= 2 && !single_blocker && !max_one {
                    let entry = minimums.entry(id).or_insert(2);
                    *entry = (*entry).max(2);
                }
            }
            for blocker in available {
                choices.entry(blocker).or_default().push(id);
            }
        }
        let additional = blockers.iter().filter_map(|blocker| {
            let max_blocks = blocker.blocking_restrictions.iter().filter_map(|rule| match rule {
                BlockingRestriction::CannotBlockMoreThan(n) => Some(usize::from(*n)),
                _ => None,
            }).min();
            if let Some(0) = max_blocks {
                return None;
            }
            if blocker.blocking_restrictions.contains(&BlockingRestriction::CanBlockAnyNumber) {
                let raw = attackers.len();
                let capped = max_blocks.map_or(raw, |m| raw.min(m.saturating_sub(1)));
                return (capped > 0).then_some((blocker.object, capped));
            }
            let granted = blocker.blocking_restrictions.iter()
                .filter(|rule| **rule == BlockingRestriction::AdditionalBlock).count();
            let monarch = blocker.controller.is_some() && blocker.controller == self.characteristics.monarch
                && blocker.printed_text.continuous.iter().chain(&blocker.printed_text.additional_battlefield_abilities)
                    .any(|ability| matches!(ability, crate::characteristics::StaticContinuousAbility::Modifier { id, rule: crate::characteristics::StaticModifierRule::AdditionalBlockWhileMonarch }
                        if blocker.abilities.continuous == Some(*id) || blocker.abilities.additional_battlefield_abilities.contains(id)));
            let dynamic_extra = self.additional_blockers_from_combat_rules(&evaluated, blocker.object);
            let raw = granted + usize::from(monarch) + dynamic_extra;
            let count = max_blocks.map_or(raw, |m| raw.min(m.saturating_sub(1)));
            (count > 0).then_some((blocker.object, count))
        }).collect();
        let mut must_block = self.must_block_this_turn.clone();
        let mut must_block_pairs: BTreeMap<(ObjectId, ObjectId), usize> = BTreeMap::new();
        let mut require_at_least_one_filtered_block: Vec<(ObjectId, BTreeSet<ObjectId>)> =
            Vec::new();
        for &attacker_id in &attackers {
            if let Some(attacker) = evaluated.get(attacker_id)
                && let Some(attacker_ctrl) = attacker.controller
            {
                let excluded = BTreeSet::new();
                for rule in &attacker.blocking_restrictions {
                    if let BlockingRestriction::MustBeBlockedByMatching { filter, all } = rule {
                        let mut matching = BTreeSet::new();
                        for blocker in &blockers {
                            if self.matches_object_filter(
                                *filter,
                                blocker,
                                attacker_ctrl,
                                Some(attacker_id),
                                &excluded,
                                &evaluated,
                            ) {
                                if *all {
                                    *must_block_pairs
                                        .entry((blocker.object, attacker_id))
                                        .or_default() += 1;
                                } else {
                                    matching.insert(blocker.object);
                                }
                            }
                        }
                        if !*all && !matching.is_empty() {
                            require_at_least_one_filtered_block.push((attacker_id, matching));
                        }
                    }
                }
            }
        }
        for blocker in &blockers {
            if blocker
                .blocking_restrictions
                .contains(&crate::characteristics::BlockingRestriction::MustBlockEachCombatIfAble)
            {
                *must_block.entry(blocker.object).or_default() += 1;
            }
            for rule in &blocker.blocking_restrictions {
                match rule {
                    crate::characteristics::BlockingRestriction::MustBlockObject(attacker_id)
                        if attackers.contains(attacker_id) =>
                    {
                        *must_block_pairs
                            .entry((blocker.object, *attacker_id))
                            .or_default() += 1;
                    }
                    crate::characteristics::BlockingRestriction::MustBlockAllAttackers => {
                        if let Some(legal_attackers) = choices.get(&blocker.object) {
                            for &attacker_id in legal_attackers {
                                *must_block_pairs
                                    .entry((blocker.object, attacker_id))
                                    .or_default() += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // CR 509.1c: A player is never forced to pay a cost to satisfy a blocking requirement.
        let zero_cost = crate::combat::AttackCost::default();
        let mut must_be_blocked = self.must_be_blocked_this_turn.clone();
        must_block_pairs.retain(|&(blocker_id, attacker_id), _| {
            self.blocker_declaration_cost(
                &[crate::combat::BlockDeclaration {
                    blocker: blocker_id,
                    attacker: attacker_id,
                }],
                &evaluated,
            )
            .is_ok_and(|c| c == zero_cost)
        });
        must_block.retain(|&blocker_id, _| {
            choices.get(&blocker_id).is_some_and(|legal| {
                legal.iter().any(|&attacker_id| {
                    self.blocker_declaration_cost(
                        &[crate::combat::BlockDeclaration {
                            blocker: blocker_id,
                            attacker: attacker_id,
                        }],
                        &evaluated,
                    )
                    .is_ok_and(|c| c == zero_cost)
                })
            })
        });
        must_be_blocked.retain(|&attacker_id, _| {
            blockers.iter().any(|b| {
                choices
                    .get(&b.object)
                    .is_some_and(|legal| legal.contains(&attacker_id))
                    && self
                        .blocker_declaration_cost(
                            &[crate::combat::BlockDeclaration {
                                blocker: b.object,
                                attacker: attacker_id,
                            }],
                            &evaluated,
                        )
                        .is_ok_and(|c| c == zero_cost)
            })
        });
        require_at_least_one_block.retain(|&attacker_id| {
            blockers.iter().any(|b| {
                choices
                    .get(&b.object)
                    .is_some_and(|legal| legal.contains(&attacker_id))
                    && self
                        .blocker_declaration_cost(
                            &[crate::combat::BlockDeclaration {
                                blocker: b.object,
                                attacker: attacker_id,
                            }],
                            &evaluated,
                        )
                        .is_ok_and(|c| c == zero_cost)
            })
        });
        let filtered_block_reqs: Vec<(ObjectId, BTreeSet<ObjectId>)> =
            require_at_least_one_filtered_block
                .into_iter()
                .filter_map(|(attacker_id, matching)| {
                    let free: BTreeSet<ObjectId> = matching
                        .into_iter()
                        .filter(|&b| {
                            choices
                                .get(&b)
                                .is_some_and(|legal| legal.contains(&attacker_id))
                                && self
                                    .blocker_declaration_cost(
                                        &[crate::combat::BlockDeclaration {
                                            blocker: b,
                                            attacker: attacker_id,
                                        }],
                                        &evaluated,
                                    )
                                    .is_ok_and(|c| c == zero_cost)
                        })
                        .collect();
                    (!free.is_empty()).then_some((attacker_id, free))
                })
                .collect();
        if pile_division_mode {
            let mut pile_choices: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
            for blocker in &blockers {
                pile_choices.insert(blocker.object, attackers.clone());
            }
            let pile_minimums: BTreeMap<ObjectId, usize> =
                attackers.iter().map(|&id| (id, 1usize)).collect();
            return Ok(BlockersDecision::new(
                self.revision,
                actor,
                attackers,
                pile_choices,
                pile_minimums,
            )
            .chosen_by(
                combat
                    .blocking_chooser
                    .or(self.turn_blocking_chooser)
                    .or_else(|| {
                        self.attacking_player_chooses_blockers(&evaluated)
                            .then_some(self.window.active_player())
                    })
                    .unwrap_or(actor),
            )
            .with_single_blocker(single_blocker)
            .with_max_blockers(max_blockers)
            .with_additional_blockers(additional));
        }
        Ok(
            BlockersDecision::new(self.revision, actor, attackers, choices, minimums)
                .chosen_by(
                    combat
                        .blocking_chooser
                        .or(self.turn_blocking_chooser)
                        .or_else(|| {
                            self.attacking_player_chooses_blockers(&evaluated)
                                .then_some(self.window.active_player())
                        })
                        .unwrap_or(actor),
                )
                .with_single_blocker(single_blocker)
                .with_max_blockers(max_blockers)
                .with_at_most_one_blocker(at_most_one_blocker)
                .with_additional_blockers(additional)
                .with_block_requirements(&must_block, &must_be_blocked, require_at_least_one_block)
                .with_must_block_pairs(must_block_pairs)
                .with_require_at_least_one_filtered_block(filtered_block_reqs),
        )
    }
}

/// CR 702.14. Use the defending player's current land types and supertypes.
fn landwalk_abilities(
    world: &EvaluatedCharacteristics,
    defender: SeatId,
) -> BTreeSet<KeywordAbility> {
    use KeywordAbility::*;
    let mut evasion = BTreeSet::new();
    for land in world.objects.values().filter(|object| {
        object.zone == ObjectZone::Battlefield
            && object.controller == Some(defender)
            && object.has_type(CardType::Land)
    }) {
        if !land.current_supertypes.contains(&Supertype::Basic) {
            evasion.insert(NonbasicLandwalk);
        }
        if land.current_supertypes.contains(&Supertype::Legendary) {
            evasion.insert(LegendaryLandwalk);
        }
        if land.has_type(CardType::Artifact) {
            evasion.insert(ArtifactLandwalk);
        }
        if land.current_supertypes.contains(&Supertype::Snow) {
            evasion.insert(SnowLandwalk);
            if land.current_land_subtypes.contains(&LandType::Forest) {
                evasion.insert(SnowForestwalk);
            }
            if land.current_land_subtypes.contains(&LandType::Swamp) {
                evasion.insert(SnowSwampwalk);
            }
        }
        for (subtype, ability) in [
            (LandType::Plains, Plainswalk),
            (LandType::Island, Islandwalk),
            (LandType::Swamp, Swampwalk),
            (LandType::Mountain, Mountainwalk),
            (LandType::Forest, Forestwalk),
            (LandType::Desert, Desertwalk),
        ] {
            if land.current_land_subtypes.contains(&subtype) {
                evasion.insert(ability);
            }
        }
    }
    evasion
}

fn blocking_ignore_matches(rule: BlockingKeywordIgnore, target: BlockingKeywordIgnore) -> bool {
    match (rule, target) {
        (BlockingKeywordIgnore::Landwalk(None), BlockingKeywordIgnore::Landwalk(_)) => true,
        (a, b) => a == b,
    }
}

fn keyword_ignored_for_blocking(
    attacker: &ObjectCharacteristics,
    blocker: &ObjectCharacteristics,
    target: BlockingKeywordIgnore,
) -> bool {
    attacker.blocking_restrictions.iter().any(|r| {
        matches!(
            r,
            BlockingRestriction::BeBlockedIgnoringKeyword(rule)
                if blocking_ignore_matches(*rule, target)
        )
    }) || blocker.blocking_restrictions.iter().any(|r| {
        matches!(
            r,
            BlockingRestriction::CanBlockIgnoringKeyword(rule)
                if blocking_ignore_matches(*rule, target)
        )
    })
}

fn landwalk_ignore_target(keyword: KeywordAbility) -> Option<BlockingKeywordIgnore> {
    match keyword {
        KeywordAbility::Plainswalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Plains)))
        }
        KeywordAbility::Islandwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Island)))
        }
        KeywordAbility::Swampwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Swamp)))
        }
        KeywordAbility::Mountainwalk => Some(BlockingKeywordIgnore::Landwalk(Some(
            BasicLandType::Mountain,
        ))),
        KeywordAbility::Forestwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Forest)))
        }
        KeywordAbility::Desertwalk
        | KeywordAbility::NonbasicLandwalk
        | KeywordAbility::LegendaryLandwalk
        | KeywordAbility::SnowLandwalk
        | KeywordAbility::SnowForestwalk
        | KeywordAbility::SnowSwampwalk
        | KeywordAbility::ArtifactLandwalk => Some(BlockingKeywordIgnore::Landwalk(None)),
        _ => None,
    }
}

impl EffectWindow {
    fn can_block(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: &ObjectCharacteristics,
        blocker: &ObjectCharacteristics,
        defenders_lands: &BTreeSet<KeywordAbility>,
    ) -> Result<bool, CombatError> {
        use KeywordAbility::*;
        let virtual_keywords = self.block_as_though_keywords(evaluated, attacker, blocker);
        let blocker_has =
            |kw: KeywordAbility| blocker.has_keyword(kw) || virtual_keywords.contains(&kw);
        if blocker
            .blocking_restrictions
            .iter()
            .any(|restriction| match restriction {
                BlockingRestriction::CannotBlock | BlockingRestriction::CannotAttackOrBlock => true,
                BlockingRestriction::CannotBlockObject(id) => attacker.object == *id,
                BlockingRestriction::CanBlockOnlyFlying => !attacker.has_keyword(Flying),
                BlockingRestriction::CannotBlockSubtype(kind) => {
                    attacker.current_creature_subtypes.contains(kind)
                }
                BlockingRestriction::CannotBlockMatching(filter, anchor) => {
                    let excluded = BTreeSet::new();
                    anchor.or(blocker.controller).is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            attacker,
                            ctrl,
                            Some(blocker.object),
                            &excluded,
                            evaluated,
                        )
                    })
                }
                BlockingRestriction::CanBlockOnlyMatching(filter) => {
                    let excluded = BTreeSet::new();
                    !blocker.controller.is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            attacker,
                            ctrl,
                            Some(blocker.object),
                            &excluded,
                            evaluated,
                        )
                    })
                }
                _ => false,
            })
        {
            return Ok(false);
        }
        if attacker.granted_unblockable {
            return Ok(false);
        }
        if !self.partition_blocking_allows(evaluated, attacker, blocker, blocker_has(Flying)) {
            return Ok(false);
        }
        for restriction in &attacker.blocking_restrictions {
            match restriction {
                BlockingRestriction::CannotBeBlockedByObject(id) if blocker.object == *id => {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByToughnessAtLeast(minimum)
                    if blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?
                        .derived
                        .toughness
                        >= i64::from(*minimum).into() =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByPowerAtMost(maximum)
                    if blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?
                        .derived
                        .power
                        <= i64::from(*maximum).into() =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByPowerAtLeast(minimum)
                    if blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?
                        .derived
                        .power
                        >= i64::from(*minimum).into() =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByColor(color)
                    if blocker.current_colors.contains(color) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByColor(color)
                    if !blocker.current_colors.contains(color) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByColorOrArtifact(color)
                    if !blocker.current_colors.contains(color)
                        && !blocker.has_type(CardType::Artifact) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByTokens if blocker.is_token => {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByArtifact
                    if !blocker.has_type(CardType::Artifact) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByNonArtifact
                    if !blocker.has_type(CardType::Artifact) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::OnlyBlockedByFlyingOrReach
                    if !blocker_has(Flying) && !blocker_has(Reach) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedBySubtype(kind)
                    if blocker.current_creature_subtypes.contains(kind) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedByFlying if blocker.has_keyword(Flying) => {
                    return Ok(false);
                }
                BlockingRestriction::BlockerPowerAtLeastPowerOf(source) => {
                    if let Some(source_pt) = evaluated
                        .get(*source)
                        .and_then(|p| p.power_toughness.as_ref())
                        && blocker
                            .power_toughness
                            .as_ref()
                            .ok_or(CombatError::InvalidContext)?
                            .derived
                            .power
                            < source_pt.derived.power
                    {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlocked => return Ok(false),
                BlockingRestriction::OnlyBlockedBySubtype(kind)
                    if !blocker.current_creature_subtypes.contains(kind) =>
                {
                    return Ok(false);
                }
                BlockingRestriction::CannotBeBlockedIfPowerOrToughnessAtMostOne => {
                    let pt = attacker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?;
                    if pt.derived.power <= 1.into() || pt.derived.toughness <= 1.into() {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlockedByMatching(filter) => {
                    let excluded = BTreeSet::new();
                    if attacker.controller.is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            blocker,
                            ctrl,
                            Some(attacker.object),
                            &excluded,
                            evaluated,
                        )
                    }) {
                        return Ok(false);
                    }
                }
                BlockingRestriction::OnlyBlockedByMatching(filter) => {
                    let excluded = BTreeSet::new();
                    if !attacker.controller.is_some_and(|ctrl| {
                        self.matches_object_filter(
                            *filter,
                            blocker,
                            ctrl,
                            Some(attacker.object),
                            &excluded,
                            evaluated,
                        )
                    }) {
                        return Ok(false);
                    }
                }
                BlockingRestriction::CannotBeBlockedByGreaterPower => {
                    let blocker_pt = blocker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?;
                    let attacker_pt = attacker
                        .power_toughness
                        .as_ref()
                        .ok_or(CombatError::InvalidContext)?;
                    if blocker_pt.derived.power > attacker_pt.derived.power {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        if attacker.protected_from_source(
            &blocker.current_colors,
            &blocker.current_types,
            &blocker.current_creature_subtypes,
            &blocker.current_supertypes,
            Some(&blocker.defined.mana_value),
            blocker.is_creature(),
            blocker.controller,
        ) {
            return Ok(false);
        }
        if attacker.keywords.iter().any(|kw| match kw {
            KeywordAbility::ProtectionFrom(
                crate::characteristics::ProtectionFromQuality::Clause(clause),
            ) => {
                let prot_source = crate::effects::protection::ProtectionSource::from(blocker);
                Self::protection_clause_matches(
                    clause,
                    &prot_source,
                    attacker.controller,
                    Some(attacker),
                    evaluated,
                    Some(self),
                )
            }
            KeywordAbility::ProtectionFrom(
                crate::characteristics::ProtectionFromQuality::WithCounter(_),
            ) => blocker.has_any_counter,
            KeywordAbility::ProtectionFrom(
                crate::characteristics::ProtectionFromQuality::Dynamic(dq),
            ) => {
                let prot_source = crate::effects::protection::ProtectionSource::from(blocker);
                Self::dynamic_protection_matches(
                    *dq,
                    &prot_source,
                    attacker.controller,
                    Some(attacker),
                    evaluated,
                    Some(self),
                )
            }
            _ => false,
        }) {
            return Ok(false);
        }
        if attacker.keywords.intersection(defenders_lands).any(|&kw| {
            landwalk_ignore_target(kw)
                .is_none_or(|target| !keyword_ignored_for_blocking(attacker, blocker, target))
        }) {
            return Ok(false);
        }
        let flying_blocked = attacker.has_keyword(Flying)
            && !keyword_ignored_for_blocking(attacker, blocker, BlockingKeywordIgnore::Flying)
            && !(blocker_has(Flying) || blocker_has(Reach));
        let shadow_blocked =
            if keyword_ignored_for_blocking(attacker, blocker, BlockingKeywordIgnore::Shadow) {
                !attacker.has_keyword(Shadow) && blocker.has_keyword(Shadow)
            } else if attacker.has_keyword(Shadow) {
                !blocker_has(Shadow)
            } else {
                blocker.has_keyword(Shadow)
            };
        let horsemanship_blocked = attacker.has_keyword(Horsemanship)
            && !keyword_ignored_for_blocking(
                attacker,
                blocker,
                BlockingKeywordIgnore::Horsemanship,
            )
            && !blocker_has(Horsemanship);
        if flying_blocked || shadow_blocked || horsemanship_blocked {
            return Ok(false);
        }
        if !blocker.has_type(CardType::Artifact)
            && (attacker.has_keyword(Fear)
                && !keyword_ignored_for_blocking(attacker, blocker, BlockingKeywordIgnore::Fear)
                && !blocker.current_colors.contains(&Color::Black)
                || attacker.has_keyword(Intimidate)
                    && !keyword_ignored_for_blocking(
                        attacker,
                        blocker,
                        BlockingKeywordIgnore::Intimidate,
                    )
                    && attacker.current_colors.is_disjoint(&blocker.current_colors))
        {
            return Ok(false);
        }
        if attacker.has_keyword(Skulk) {
            let blocker_pt = blocker
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            let attacker_pt = attacker
                .power_toughness
                .as_ref()
                .ok_or(CombatError::InvalidContext)?;
            return Ok(blocker_pt.derived.power <= attacker_pt.derived.power);
        }
        Ok(true)
    }
}

impl EffectWindow {
    /// Collect keywords `blocker` is treated as having when blocking `attacker` via
    /// `CombatTargetRule::CanBlockAsThoughKeyword` (CR 509.1a, e.g. Dragon Hunter).
    fn block_as_though_keywords(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: &ObjectCharacteristics,
        blocker: &ObjectCharacteristics,
    ) -> BTreeSet<KeywordAbility> {
        let mut keywords = BTreeSet::new();
        let excluded = BTreeSet::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                    selector,
                    rule:
                        crate::characteristics::CombatTargetRule::CanBlockAsThoughKeyword {
                            filter,
                            keyword,
                        },
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        perm_ctrl,
                        selector,
                        blocker.object,
                        &self.name_rules,
                    )
                    && self.matches_object_filter(
                        **filter,
                        attacker,
                        perm_ctrl,
                        Some(perm.object),
                        &excluded,
                        evaluated,
                    )
                {
                    keywords.insert(*keyword);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule:
                    crate::characteristics::CombatTargetRule::CanBlockAsThoughKeyword {
                        filter,
                        keyword,
                    },
                ..
            }) = self.active_temporary_static(active, evaluated)
                && crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    evaluated,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    selector,
                    blocker.object,
                    &self.name_rules,
                )
                && self.matches_object_filter(
                    **filter,
                    attacker,
                    active.controller,
                    active.source_object,
                    &excluded,
                    evaluated,
                )
            {
                keywords.insert(*keyword);
            }
        }
        keywords
    }

    /// Maximum number of attacking creatures `blocker` can simultaneously block.
    fn max_simultaneous_blocks(
        &self,
        evaluated: &EvaluatedCharacteristics,
        blocker: &ObjectCharacteristics,
    ) -> usize {
        use crate::characteristics::BlockingRestriction;
        let max_cap = blocker
            .blocking_restrictions
            .iter()
            .filter_map(|rule| match rule {
                BlockingRestriction::CannotBlockMoreThan(n) => Some(usize::from(*n)),
                _ => None,
            })
            .min();
        if max_cap == Some(0) {
            return 0;
        }
        if blocker
            .blocking_restrictions
            .contains(&BlockingRestriction::CanBlockAnyNumber)
        {
            return max_cap.unwrap_or(usize::MAX);
        }
        let granted = blocker
            .blocking_restrictions
            .iter()
            .filter(|rule| **rule == BlockingRestriction::AdditionalBlock)
            .count();
        let monarch = blocker.controller.is_some()
            && blocker.controller == self.characteristics.monarch
            && blocker
                .printed_text
                .continuous
                .iter()
                .chain(&blocker.printed_text.additional_battlefield_abilities)
                .any(|ability| {
                    matches!(
                        ability,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            id,
                            rule: crate::characteristics::StaticModifierRule::AdditionalBlockWhileMonarch,
                        } if blocker.abilities.continuous == Some(*id)
                            || blocker.abilities.additional_battlefield_abilities.contains(id)
                    )
                });
        let dynamic_extra = self.additional_blockers_from_combat_rules(evaluated, blocker.object);
        let raw = 1usize
            .saturating_add(granted)
            .saturating_add(usize::from(monarch))
            .saturating_add(dynamic_extra);
        max_cap.map_or(raw, |m| raw.min(m))
    }

    /// Check whether `attacker` can legally be blocked by the exact set `blockers` under
    /// current blocking restrictions and evasion rules.
    fn attacker_could_be_blocked_by_all(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker_id: ObjectId,
        defender: SeatId,
        blockers: &BTreeSet<ObjectId>,
    ) -> Result<bool, EffectError> {
        use crate::characteristics::BlockingRestriction;
        let Some(attacker) = evaluated.get(attacker_id) else {
            return Ok(false);
        };
        if !attacker.is_creature() {
            return Ok(false);
        }
        let mut min_blockers = if attacker.has_keyword(KeywordAbility::Menace) {
            2usize
        } else {
            1usize
        };
        let mut max_blockers: Option<usize> = None;
        for restriction in &attacker.blocking_restrictions {
            match *restriction {
                BlockingRestriction::AtLeastBlockers(n) => {
                    min_blockers = min_blockers.max(n as usize);
                }
                BlockingRestriction::AtMostOneBlocker => {
                    max_blockers = Some(max_blockers.map_or(1, |m| m.min(1)));
                }
                BlockingRestriction::CannotBeBlockedByMoreThan(n) => {
                    let cap = usize::from(n);
                    max_blockers = Some(max_blockers.map_or(cap, |m| m.min(cap)));
                }
                _ => {}
            }
        }
        if !blockers.is_empty() && blockers.len() < min_blockers {
            return Ok(false);
        }
        if max_blockers.is_some_and(|cap| blockers.len() > cap) {
            return Ok(false);
        }
        let defenders_lands = landwalk_abilities(evaluated, defender);
        for &blocker_id in blockers {
            let Some(blocker) = evaluated.get(blocker_id) else {
                return Ok(false);
            };
            if blocker.zone != ObjectZone::Battlefield
                || blocker.controller != Some(defender)
                || !blocker.is_creature()
                || blocker.has_type(CardType::Battle)
            {
                return Ok(false);
            }
            if !self.can_block(evaluated, attacker, blocker, &defenders_lands)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Exchange blocking assignments between two combat creatures if legal (CR 509.1,
    /// e.g. Sorrow's Path with `as_attackers: false`, General Jarkeld with `as_attackers: true`).
    pub(crate) fn exchange_blocking(
        &mut self,
        first: ObjectId,
        second: ObjectId,
        as_attackers: bool,
    ) -> Result<bool, EffectError> {
        if first == second {
            return Ok(false);
        }
        let evaluated = self.evaluated_characteristics()?;
        if !as_attackers {
            let Some(combat) = self.combat.as_ref() else {
                return Ok(false);
            };
            let (Some(b1), Some(b2)) = (combat.blocker(first), combat.blocker(second)) else {
                return Ok(false);
            };
            let atk1 = b1.attackers().clone();
            let atk2 = b2.attackers().clone();
            if atk1.is_empty() || atk2.is_empty() {
                return Ok(false);
            }
            let c1_combatant = b1.combatant();
            let c2_combatant = b2.combatant();
            let (Some(c1), Some(c2)) = (evaluated.get(first), evaluated.get(second)) else {
                return Ok(false);
            };
            let (Some(ctrl1), Some(ctrl2)) = (c1.controller, c2.controller) else {
                return Ok(false);
            };
            if self.max_simultaneous_blocks(&evaluated, c1) < atk2.len()
                || self.max_simultaneous_blocks(&evaluated, c2) < atk1.len()
            {
                return Ok(false);
            }
            let lands1 = landwalk_abilities(&evaluated, ctrl1);
            let lands2 = landwalk_abilities(&evaluated, ctrl2);
            for &atk_id in &atk2 {
                let Some(atk_entry) = combat.attacker(atk_id) else {
                    return Ok(false);
                };
                let Some(atk_chars) = evaluated.get(atk_id) else {
                    return Ok(false);
                };
                if atk_entry.defender() != ctrl1
                    || !self.can_block(&evaluated, atk_chars, c1, &lands1)?
                {
                    return Ok(false);
                }
            }
            for &atk_id in &atk1 {
                let Some(atk_entry) = combat.attacker(atk_id) else {
                    return Ok(false);
                };
                let Some(atk_chars) = evaluated.get(atk_id) else {
                    return Ok(false);
                };
                if atk_entry.defender() != ctrl2
                    || !self.can_block(&evaluated, atk_chars, c2, &lands2)?
                {
                    return Ok(false);
                }
            }
            let Some(combat) = self.combat.as_mut() else {
                return Ok(false);
            };
            combat.remove_blocker(first);
            combat.remove_blocker(second);
            for atk_id in atk2 {
                combat.enter_blocking(c1_combatant, atk_id);
            }
            for atk_id in atk1 {
                combat.enter_blocking(c2_combatant, atk_id);
            }
            return Ok(true);
        }

        let Some(combat) = self.combat.as_ref() else {
            return Ok(false);
        };
        let (Some(a1), Some(a2)) = (combat.attacker(first), combat.attacker(second)) else {
            return Ok(false);
        };
        if a1.block_status() != crate::combat::BlockStatus::Blocked
            || a2.block_status() != crate::combat::BlockStatus::Blocked
        {
            return Ok(false);
        }
        let def1 = a1.defender();
        let def2 = a2.defender();
        let mut blockers1 = BTreeSet::new();
        let mut blockers2 = BTreeSet::new();
        for blocker in combat.blockers() {
            let bid = blocker.combatant().object();
            if blocker.attackers().contains(&first) {
                blockers1.insert(bid);
            }
            if blocker.attackers().contains(&second) {
                blockers2.insert(bid);
            }
        }
        if !self.attacker_could_be_blocked_by_all(&evaluated, first, def1, &blockers2)?
            || !self.attacker_could_be_blocked_by_all(&evaluated, second, def2, &blockers1)?
        {
            return Ok(false);
        }
        let only1: Vec<ObjectId> = blockers1.difference(&blockers2).copied().collect();
        let only2: Vec<ObjectId> = blockers2.difference(&blockers1).copied().collect();
        let Some(combat) = self.combat.as_mut() else {
            return Ok(false);
        };
        for bid in only1 {
            combat.reassign_blocker_attacker(bid, first, second);
        }
        for bid in only2 {
            combat.reassign_blocker_attacker(bid, second, first);
        }
        Ok(true)
    }
}

impl EffectWindow {
    fn partition_blocking_allows(
        &self,
        evaluated: &EvaluatedCharacteristics,
        attacker: &ObjectCharacteristics,
        blocker: &ObjectCharacteristics,
        blocker_has_flying: bool,
    ) -> bool {
        let check_rule = |ability: &crate::characteristics::StaticContinuousAbility,
                          rule_ctrl: SeatId,
                          rule_src: Option<ObjectId>|
         -> bool {
            let crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                selector,
                rule,
                ..
            } = ability
            else {
                return true;
            };
            let (partition, allow_flying) = match rule {
                crate::characteristics::CombatTargetRule::BlockedOnlyBySamePartition {
                    partition,
                } => (*partition, false),
                crate::characteristics::CombatTargetRule::CantBeBlockedExceptByFlyingAndPartition {
                    partition,
                } => (*partition, true),
                _ => return true,
            };
            if allow_flying && blocker_has_flying {
                return true;
            }
            let src_id = rule_src.unwrap_or(attacker.object);
            if !crate::characteristics::selector_matches_permanent(
                self.window.cards(),
                evaluated,
                src_id,
                rule_ctrl,
                selector,
                attacker.object,
                &self.name_rules,
            ) {
                return true;
            }
            let key = crate::toolbox::TagKey::Partition(partition);
            let Some(att_tag) = self.object_tags.get(attacker.object, &key) else {
                return true;
            };
            self.object_tags.get(blocker.object, &key) == Some(att_tag)
        };

        for permanent in evaluated.objects.values() {
            if permanent.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(ctrl) = permanent.controller else {
                continue;
            };
            for ability in permanent
                .printed_text
                .continuous
                .iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                if !check_rule(ability, ctrl, Some(permanent.object)) {
                    return false;
                }
            }
        }
        for active in &self.temporary_rules {
            if !active.resolved_objects.is_empty()
                && !active.resolved_objects.contains(&attacker.object)
            {
                continue;
            }
            if let Some(ability) = self.active_temporary_static(active, evaluated)
                && !check_rule(ability, active.controller, active.source_object)
            {
                return false;
            }
        }
        true
    }
}
