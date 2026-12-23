//! Goad designations and the attack declarations satisfying the most requirements.
use super::*;
use crate::{combat::AttackersDecision, program::AttackRequirement};

impl AttackersDecision {
    /// A creature unable to attack alone needs a different free attacker.
    /// Count choices by row and destination to avoid enumerating pairs.
    fn retain_free_attack_pairs(
        &self,
        free: &mut BTreeSet<(ObjectId, TargetRef)>,
        current: &EvaluatedCharacteristics,
    ) {
        use crate::characteristics::BlockingRestriction::{CanOnlyAttackAlone, CannotAttackAlone};
        let has = |id, rule| {
            current
                .get(id)
                .is_some_and(|v| v.blocking_restrictions.contains(&rule))
        };
        if !free.iter().any(|&(id, _)| has(id, CannotAttackAlone)) {
            return;
        }
        let mut choices = 0usize;
        let mut by_attacker = BTreeMap::new();
        let mut by_target = BTreeMap::new();
        for &(id, target) in free.iter() {
            if !has(id, CanOnlyAttackAlone) {
                choices += 1;
                *by_attacker.entry(id).or_insert(0usize) += 1;
                *by_target.entry(target).or_insert(0usize) += 1;
            }
        }
        free.retain(|&(id, target)| {
            if !has(id, CannotAttackAlone) {
                return true;
            }
            if has(id, CanOnlyAttackAlone) || self.single_attacker() {
                return false;
            }
            // At a one-attacker destination exclude the other choices in
            // its column as well as every choice belonging to this attacker.
            let capped = matches!(target, TargetRef::Player(p) if self.capped_defenders.contains(&p))
                || self.defender_target_caps.get(&target) == Some(&1);
            let unavailable = by_attacker[&id] + if capped { by_target[&target] - 1 } else { 0 };
            choices > unavailable
        });
    }
}

impl EffectWindow {
    pub(super) fn defender_attack_cost(
        &self,
        target: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> Result<crate::combat::AttackCost, EffectError> {
        let player = match target {
            TargetRef::Player(player) => player,
            TargetRef::Object(id) => {
                let permanent = current.get(id).ok_or(CombatError::IllegalDefender)?;
                if !permanent.has_type(CardType::Planeswalker) {
                    return Ok(crate::combat::AttackCost::default());
                }
                permanent.controller.ok_or(CombatError::IllegalDefender)?
            }
            TargetRef::Stack(_) => return Err(CombatError::IllegalDefender.into()),
        };
        let mut cost = crate::combat::AttackCost::default();
        for object in current.objects.values().filter(|object| {
            object.zone == ObjectZone::Battlefield && object.controller == Some(player)
        }) {
            for req in object.abilities.all_attack_requirements() {
                if let AttackRequirement::PayPerAttacker {
                    protect_player,
                    protect_planeswalkers,
                    symbol,
                } = req
                    && match target {
                        TargetRef::Player(_) => protect_player,
                        TargetRef::Object(_) => protect_planeswalkers,
                        TargetRef::Stack(_) => false,
                    }
                {
                    match symbol {
                        crate::program::AttackCostSymbol::OneGeneric => {
                            cost.generic = cost.generic.plus(&1.into())
                        }
                        crate::program::AttackCostSymbol::Generic(n) => {
                            cost.generic = cost.generic.plus(&i64::from(n).into())
                        }
                        crate::program::AttackCostSymbol::WhitePhyrexian => {
                            cost.white_phyrexian = cost.white_phyrexian.plus(&1.into())
                        }
                        crate::program::AttackCostSymbol::EnchantmentsControlled => {
                            let ench = current
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Battlefield
                                        && o.controller == Some(player)
                                        && o.has_type(CardType::Enchantment)
                                })
                                .count();
                            cost.generic = cost.generic.plus(&RulesInteger::from_usize(ench));
                        }
                        crate::program::AttackCostSymbol::DomainCount => {
                            let mut basics = BTreeSet::new();
                            for o in current.objects.values() {
                                if o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(player)
                                    && o.has_type(CardType::Land)
                                {
                                    for lt in &o.current_land_subtypes {
                                        if matches!(
                                            lt,
                                            crate::land::LandType::Plains
                                                | crate::land::LandType::Island
                                                | crate::land::LandType::Swamp
                                                | crate::land::LandType::Mountain
                                                | crate::land::LandType::Forest
                                        ) {
                                            basics.insert(*lt);
                                        }
                                    }
                                }
                            }
                            cost.generic =
                                cost.generic.plus(&RulesInteger::from_usize(basics.len()));
                        }
                        crate::program::AttackCostSymbol::CountersOnAttacker => {
                            // Per-attacker counter tax is evaluated in `attacker_declaration_cost`.
                        }
                    }
                }
            }
        }
        Ok(cost)
    }

    /// Evaluate a single Layer 6 `CombatDeclarationTax` against the current battlefield.
    pub(super) fn evaluate_combat_declaration_tax(
        &self,
        tax: &crate::characteristics::CombatDeclarationTax,
        carrier_id: ObjectId,
        current: &EvaluatedCharacteristics,
    ) -> Result<crate::combat::AttackCost, EffectError> {
        let controller = tax
            .tax_controller
            .or_else(|| current.get(carrier_id).and_then(|o| o.controller))
            .unwrap_or_else(|| self.window.active_player());
        let source = tax.tax_source.unwrap_or(carrier_id);
        // Static prices are world expressions. Use the same cut as the
        // restriction and object filters, including while the cache is open.
        let amount_at_cut = |expr: &crate::program::ValueExpr| {
            if let crate::program::ValueExpr::Literal(n) = expr {
                return Ok(n.clone());
            }
            if !expr.is_world_evaluable() {
                return self.resolve_value_expr_with_source(controller, expr, None, Some(source));
            }
            let context = crate::characteristics::WorldEvalCtx {
                active_player: self.window.active_player(),
                step: self.current_step,
                participants: self.window.participants(),
                life: Some(&self.life),
                combat: self.combat.as_ref(),
                cards: self.window.cards(),
                programs: &self.programs,
                state: &self.characteristics,
                objects: &current.objects,
                source,
                controller,
                name_rules: &self.name_rules,
                trigger_subject: None,
                related_player: None,
                defending_player: None,
                mana: Some(&self.mana),
            };
            Ok(crate::characteristics::eval_world_value_expr(
                &context, expr,
            ))
        };
        let mut cost = crate::combat::AttackCost::default();
        if let Some(expr) = tax.generic_mana.as_ref() {
            let amount = amount_at_cut(expr)?;
            if amount.is_positive() {
                cost.generic = cost.generic.plus(&amount);
            }
        }
        if let Some(expr) = tax.life.as_ref() {
            let amount = amount_at_cut(expr)?;
            if amount.is_positive() {
                cost.life = cost.life.plus(&amount);
            }
        }
        if let Some(extra) = tax.extra_cost.as_ref() {
            cost.extra_costs.push((**extra).clone());
        }
        Ok(cost)
    }

    /// Per-attacker combat declaration cost from Layer 6 `CombatDeclarationTax` entries (CR 508.1d/508.1h).
    pub(super) fn attacker_declaration_cost(
        &self,
        attacker_id: ObjectId,
        target: TargetRef,
        current: &EvaluatedCharacteristics,
    ) -> Result<crate::combat::AttackCost, EffectError> {
        let mut cost = crate::combat::AttackCost::default();
        let Some(attacker) = current.get(attacker_id) else {
            return Ok(cost);
        };
        for tax in &attacker.combat_declaration_taxes {
            if !tax.applies_to_attack || tax.taxes_blockers_of_self {
                continue;
            }
            let target_matches = match tax.defender_scope {
                crate::characteristics::CombatTaxDefenderScope::Any => true,
                crate::characteristics::CombatTaxDefenderScope::TaxControllerOnly => tax
                    .tax_controller
                    .is_some_and(|c| target == TargetRef::Player(c)),
                crate::characteristics::CombatTaxDefenderScope::TaxControllerOrPlaneswalkers => {
                    tax.tax_controller.is_some_and(|c| match target {
                        TargetRef::Player(p) => p == c,
                        TargetRef::Object(id) => current.get(id).is_some_and(|o| {
                            o.has_type(CardType::Planeswalker) && o.controller == Some(c)
                        }),
                        TargetRef::Stack(_) => false,
                    })
                }
            };
            if target_matches {
                cost.add(&self.evaluate_combat_declaration_tax(tax, attacker_id, current)?);
            }
        }
        let defender_player = match target {
            TargetRef::Player(player) => Some(player),
            TargetRef::Object(id) => current
                .get(id)
                .filter(|p| p.has_type(CardType::Planeswalker))
                .and_then(|p| p.controller),
            TargetRef::Stack(_) => None,
        };
        if let Some(player) = defender_player {
            let total_counters = self.characteristics.total_permanent_counters(attacker_id);
            if total_counters.is_positive() {
                for object in current.objects.values().filter(|object| {
                    object.zone == ObjectZone::Battlefield && object.controller == Some(player)
                }) {
                    for req in object.abilities.all_attack_requirements() {
                        if let AttackRequirement::PayPerAttacker {
                            protect_player,
                            protect_planeswalkers,
                            symbol: crate::program::AttackCostSymbol::CountersOnAttacker,
                        } = req
                            && match target {
                                TargetRef::Player(_) => protect_player,
                                TargetRef::Object(_) => protect_planeswalkers,
                                TargetRef::Stack(_) => false,
                            }
                        {
                            cost.generic = cost.generic.plus(&total_counters);
                        }
                    }
                }
            }
        }
        Ok(cost)
    }

    /// Total blocking declaration cost for a proposed set of blocks (CR 509.1c/509.1f).
    pub(super) fn blocker_declaration_cost(
        &self,
        selected: &[crate::combat::BlockDeclaration],
        current: &EvaluatedCharacteristics,
    ) -> Result<crate::combat::AttackCost, EffectError> {
        let mut cost = crate::combat::AttackCost::default();
        let excluded = BTreeSet::new();
        let mut blockers_to_attackers: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
        for decl in selected {
            blockers_to_attackers
                .entry(decl.blocker)
                .or_default()
                .push(decl.attacker);
        }
        // Per-blocker taxes (paid once per distinct blocking creature).
        for (&blocker_id, blocked_attackers) in &blockers_to_attackers {
            let Some(blocker) = current.get(blocker_id) else {
                continue;
            };
            for tax in &blocker.combat_declaration_taxes {
                if !tax.applies_to_block || tax.taxes_blockers_of_self {
                    continue;
                }
                let matches = match tax.opposing_filter.as_deref() {
                    None => true,
                    Some(filter) => {
                        let controller = tax
                            .tax_controller
                            .or(blocker.controller)
                            .unwrap_or_else(|| self.window.active_player());
                        let source_id = tax.tax_source.or(Some(blocker_id));
                        blocked_attackers.iter().any(|&attacker_id| {
                            current.get(attacker_id).is_some_and(|attacker| {
                                self.matches_object_filter(
                                    *filter, attacker, controller, source_id, &excluded, current,
                                )
                            })
                        })
                    }
                };
                if matches {
                    cost.add(&self.evaluate_combat_declaration_tax(tax, blocker_id, current)?);
                }
            }
        }
        // Per-blocking-creature taxes carried by blocked attackers (e.g. Awesome Presence).
        for decl in selected {
            let Some(attacker) = current.get(decl.attacker) else {
                continue;
            };
            let Some(blocker) = current.get(decl.blocker) else {
                continue;
            };
            for tax in &attacker.combat_declaration_taxes {
                if !tax.applies_to_block || !tax.taxes_blockers_of_self {
                    continue;
                }
                let matches = match tax.opposing_filter.as_deref() {
                    None => true,
                    Some(filter) => {
                        let controller = tax
                            .tax_controller
                            .or(attacker.controller)
                            .unwrap_or_else(|| self.window.active_player());
                        let source_id = tax.tax_source.or(Some(decl.attacker));
                        self.matches_object_filter(
                            *filter, blocker, controller, source_id, &excluded, current,
                        )
                    }
                };
                if matches {
                    cost.add(&self.evaluate_combat_declaration_tax(tax, decl.attacker, current)?);
                }
            }
        }
        Ok(cost)
    }

    /// Whether a duration-scoped goad entry is currently active.
    pub(super) fn is_timed_goad_active(&self, tg: &super::TimedGoad) -> bool {
        let Some(target) = self.window.cards().get(tg.object) else {
            return false;
        };
        if target.zone() != ObjectZone::Battlefield {
            return false;
        }
        match &tg.duration {
            crate::characteristics::ResolvedDuration::WhileSourceOnBattlefield { source } => self
                .window
                .cards()
                .get(*source)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield),
            crate::characteristics::ResolvedDuration::WhileSourceControlled {
                source,
                controller,
                epoch,
            } => self.window.cards().get(*source).is_some_and(|c| {
                c.zone() == ObjectZone::Battlefield
                    && c.controller() == Some(*controller)
                    && c.control_epoch() == Some(*epoch)
            }),
            crate::characteristics::ResolvedDuration::WhileSourceTapped { source } => {
                self.window.cards().get(*source).is_some_and(|c| {
                    c.zone() == ObjectZone::Battlefield && c.tapped() == Some(true)
                })
            }
            crate::characteristics::ResolvedDuration::WhileSourceControlledAndTapped {
                source,
                controller,
                epoch,
            } => self.window.cards().get(*source).is_some_and(|c| {
                c.zone() == ObjectZone::Battlefield
                    && c.controller() == Some(*controller)
                    && c.control_epoch() == Some(*epoch)
                    && c.tapped() == Some(true)
            }),
            crate::characteristics::ResolvedDuration::WhileTargetHasCounter(kind) => {
                self.characteristics
                    .permanent_counter_count(tg.object, *kind)
                    > 0.into()
            }
            crate::characteristics::ResolvedDuration::WhilePlayerHasCounter { player, counter } => {
                player.is_some_and(|seat| {
                    self.characteristics
                        .player_counter_count(seat, counter)
                        .is_positive()
                })
            }
            crate::characteristics::ResolvedDuration::WhileTargetEnchanted => self
                .characteristics
                .attachments
                .values()
                .any(|host| *host == TargetRef::Object(tg.object)),
            crate::characteristics::ResolvedDuration::WhileTargetHaunted => self
                .characteristics
                .haunting_target
                .values()
                .any(|&haunted| haunted == tg.object),
            crate::characteristics::ResolvedDuration::WhileTargetTapped => {
                target.tapped() == Some(true)
            }
            crate::characteristics::ResolvedDuration::WhileObjectInZone { zone, watched } => {
                let id = watched.or(tg.source).unwrap_or(tg.object);
                self.window.cards().get(id).is_some_and(|c| match zone {
                    crate::program::SourceZoneFilter::Battlefield
                    | crate::program::SourceZoneFilter::AnyBattlefield => {
                        c.zone() == ObjectZone::Battlefield
                    }
                    crate::program::SourceZoneFilter::Graveyard
                    | crate::program::SourceZoneFilter::OpponentGraveyard
                    | crate::program::SourceZoneFilter::AnyGraveyard
                    | crate::program::SourceZoneFilter::TargetPlayerGraveyard => {
                        matches!(c.zone(), ObjectZone::Graveyard(_))
                    }
                    crate::program::SourceZoneFilter::Exile
                    | crate::program::SourceZoneFilter::OpponentExile
                    | crate::program::SourceZoneFilter::LinkedExile => {
                        c.zone() == ObjectZone::Exile
                    }
                    crate::program::SourceZoneFilter::Hand
                    | crate::program::SourceZoneFilter::OpponentHand
                    | crate::program::SourceZoneFilter::TargetPlayerHand => {
                        matches!(c.zone(), ObjectZone::Hand(_))
                    }
                    crate::program::SourceZoneFilter::HandOrGraveyard => {
                        matches!(c.zone(), ObjectZone::Hand(_) | ObjectZone::Graveyard(_))
                    }
                    crate::program::SourceZoneFilter::YourLibrary => {
                        matches!(c.zone(), ObjectZone::Library(_))
                    }
                    crate::program::SourceZoneFilter::CommandZone => {
                        c.zone() == ObjectZone::Command
                    }
                    crate::program::SourceZoneFilter::OutsideTheGame => {
                        matches!(c.zone(), ObjectZone::OutsideTheGame(_))
                    }
                    crate::program::SourceZoneFilter::LastMoved => true,
                })
            }
            _ => true,
        }
    }

    /// Each goading player creates one requirement to attack and one to attack a different player.
    /// Attacking a planeswalker fulfills only the first requirement.
    pub(super) fn apply_attack_requirements(
        &self,
        frame: &mut AttackersDecision,
        current: &EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        self.apply_attack_requirements_inner(frame, current, None)?;
        // Compare interacting restrictions over the whole team. Only the
        // acting seat's own candidates belong in the public decision.
        if self.table_variant.uses_shared_team_turns() && !frame.scores_with_caps.is_empty() {
            for seat in self.active_team_seats() {
                if seat == frame.attacking_player() {
                    continue;
                }
                let mut other = self.build_raw_attacker_decision(seat, current)?;
                self.apply_attack_requirements_inner(&mut other, current, Some(0))?;
                frame
                    .team_controllers
                    .extend(other.scores_with_caps.keys().map(|&id| (id, seat)));
                frame
                    .must_attack_with_at_least_one
                    .extend(other.must_attack_with_at_least_one);
                frame.attack_resources.extend(other.attack_resources);
                frame.attack_slots.extend(other.attack_slots);
                if let Some(odd) = other.forbid_attacker_count_parity {
                    frame.team_parity.insert(seat, odd);
                }
                frame.scores_with_caps.extend(other.scores_with_caps);
                frame.free_attacks.extend(other.free_attacks);
            }
        }
        Ok(())
    }

    fn apply_attack_requirements_inner(
        &self,
        frame: &mut AttackersDecision,
        current: &EvaluatedCharacteristics,
        team_floor_override: Option<usize>,
    ) -> Result<usize, EffectError> {
        let mut goaders = self.goaded.clone();
        for p in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield && !p.static_goad_sources.is_empty())
        {
            for &src_id in &p.static_goad_sources {
                if let Some(ctrl) = current.objects.get(&src_id).and_then(|s| s.controller) {
                    goaders.entry(p.object).or_default().insert(ctrl);
                }
            }
        }
        for tg in &self.timed_goads {
            if self.is_timed_goad_active(tg) {
                goaders.entry(tg.object).or_default().insert(tg.goader);
            }
        }
        let mut protected_from_flying = BTreeSet::new();
        let mut protected_from_enchanted = BTreeSet::new();
        let mut everyone_attacks = 0usize;
        let mut attached_attack_requirements = self.creatures_required_to_attack.clone();
        let mut single_attacker = false;
        let mut scores = BTreeMap::new();
        let mut free = BTreeSet::new();
        for p in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield || p.is_active_command_conspiracy())
        {
            single_attacker |= p.abilities.combat_limits.one_attacker;
            if let Some(cap) = p.abilities.combat_limits.max_attackers {
                if cap <= 1 {
                    single_attacker = true;
                } else {
                    let cap_usize = usize::from(cap);
                    frame.max_attackers = Some(
                        frame
                            .max_attackers
                            .map_or(cap_usize, |prev| prev.min(cap_usize)),
                    );
                }
            }
            if let Some(cap) = p.abilities.combat_limits.max_attackers_at_controller
                && let Some(controller) = p.controller
                && frame.defenders().contains(&controller)
            {
                if cap == 1 {
                    frame.capped_defenders.insert(controller);
                }
                let key = crate::targets::TargetRef::Player(controller);
                let cap_usize = usize::from(cap);
                frame
                    .defender_target_caps
                    .entry(key)
                    .and_modify(|prev| *prev = (*prev).min(cap_usize))
                    .or_insert(cap_usize);
            }
            if let Some(cap) = p.abilities.combat_limits.max_attackers_at_self
                && frame.planeswalkers().contains(&p.object)
            {
                let key = crate::targets::TargetRef::Object(p.object);
                let cap_usize = usize::from(cap);
                frame
                    .defender_target_caps
                    .entry(key)
                    .and_modify(|prev| *prev = (*prev).min(cap_usize))
                    .or_insert(cap_usize);
            }
            for req in p.abilities.all_attack_requirements() {
                match req {
                    AttackRequirement::LimitAttacksAtTappedController
                        if self
                            .window
                            .cards()
                            .get(p.object)
                            .and_then(GameObject::tapped)
                            == Some(true) =>
                    {
                        if let Some(controller) = p.controller
                            && frame.defenders().contains(&controller)
                        {
                            frame.capped_defenders.insert(controller);
                        }
                    }

                    AttackRequirement::FlyingCannotAttackController => {
                        if let Some(seat) = p.controller {
                            protected_from_flying.insert(seat);
                        }
                    }
                    AttackRequirement::EnchantedCannotAttackOrBlockController
                    | AttackRequirement::EquippedCannotAttackControllerOrBeSacrificed
                    | AttackRequirement::AttachedCannotAttackController => {
                        if let (Some(seat), Some(TargetRef::Object(host))) =
                            (p.controller, p.attached_to)
                        {
                            protected_from_enchanted.insert((host, seat));
                        }
                    }
                    AttackRequirement::SourceCannotAttackController => {
                        if let Some(seat) = p.controller {
                            protected_from_enchanted.insert((p.object, seat));
                        }
                    }
                    AttackRequirement::AllCreaturesAttack => everyone_attacks += 1,
                    AttackRequirement::EnchantedPlayerCreaturesAttack
                        if p.attached_to == Some(TargetRef::Player(frame.attacking_player())) =>
                    {
                        everyone_attacks += 1;
                    }

                    AttackRequirement::AttachedCreatureAttacks => {
                        if let Some(TargetRef::Object(host)) = p.attached_to {
                            *attached_attack_requirements.entry(host).or_insert(0usize) += 1;
                        }
                    }
                    AttackRequirement::EnchantedCreatureIsGoaded => {
                        if let (Some(TargetRef::Object(host)), Some(controller)) =
                            (p.attached_to, p.controller)
                        {
                            goaders.entry(host).or_default().insert(controller);
                        }
                    }
                    AttackRequirement::EachOpponentMustAttackWithAtLeastOne {
                        must_attack_controller,
                    } => {
                        if let Some(controller) = p.controller
                            && self
                                .opponents_of(controller)
                                .is_ok_and(|opps| opps.contains(&frame.attacking_player()))
                        {
                            frame.must_attack_with_at_least_one.push((
                                frame.attacking_player(),
                                must_attack_controller.then_some(controller),
                            ));
                        }
                    }
                    AttackRequirement::CantAttackWithCreatureCountParity { odd, player } => {
                        let active = frame.attacking_player();
                        let applies = match player {
                            crate::program::PlayerRelation::Controller => {
                                p.active_rule_controller() == Some(active)
                            }
                            crate::program::PlayerRelation::Opponent => {
                                p.active_rule_controller().is_some_and(|c| {
                                    self.opponents_of(c)
                                        .is_ok_and(|opps| opps.contains(&active))
                                })
                            }
                            crate::program::PlayerRelation::OtherPlayer => {
                                p.active_rule_controller().is_some_and(|c| c != active)
                            }
                            crate::program::PlayerRelation::AnyParticipant => {
                                p.active_rule_controller().is_some()
                            }
                        };
                        if applies {
                            if frame.forbid_attacker_count_parity == Some(!odd) {
                                // The restrictions together prohibit every
                                // nonempty attack by this particular seat.
                                for id in frame.eligible_attackers().to_vec() {
                                    frame.exclude_attacker(id);
                                }
                                return Ok(0);
                            }
                            frame.forbid_attacker_count_parity = Some(odd);
                        }
                    }
                    _ => {}
                }
            }
        }
        let targets: Vec<_> = frame
            .defenders()
            .iter()
            .copied()
            .map(TargetRef::Player)
            .chain(
                frame
                    .planeswalkers()
                    .iter()
                    .chain(frame.battles())
                    .copied()
                    .map(TargetRef::Object),
            )
            .collect();
        for &target in &targets {
            let cost = self.defender_attack_cost(target, current)?;
            if cost != crate::combat::AttackCost::default() {
                frame.defender_costs.insert(target, cost);
            }
        }
        let seats = self.window.participants();
        let mut allowed_directional_defenders: BTreeSet<_> =
            frame.defenders().iter().copied().collect();
        let mut active_directions: Vec<AttackDirection> =
            self.attack_directions.iter().map(|(_, d)| *d).collect();
        let active_seat = frame.attacking_player();
        for rule in &self.temporary_rules {
            if !rule.consumed
                && rule.resolved_players.contains(&active_seat)
                && let crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                    kind:
                        crate::program::TempPlayerRestrictionKind::AttackOnlyChosenDirection {
                            resolved_direction: Some(dir),
                            ..
                        },
                    ..
                } = rule.rule
            {
                active_directions.push(dir);
            }
        }
        for p in current
            .objects
            .values()
            .filter(|o| o.zone == ObjectZone::Battlefield)
        {
            if p.abilities
                .all_attack_requirements()
                .any(|r| matches!(r, AttackRequirement::AttackOnlyChosenDirection))
            {
                let choice_idx = p
                    .controller
                    .and_then(|c| {
                        self.characteristics
                            .entry_player_option_choices
                            .get(&(p.object, c))
                            .copied()
                    })
                    .or_else(|| {
                        self.characteristics
                            .entry_player_option_choices
                            .iter()
                            .find_map(|(&(obj, _), &idx)| (obj == p.object).then_some(idx))
                    });
                match choice_idx {
                    Some(0) => active_directions.push(AttackDirection::Left),
                    Some(1) => active_directions.push(AttackDirection::Right),
                    _ => {}
                }
            }
        }
        if !active_directions.is_empty() {
            let at = seats
                .iter()
                .position(|player| *player == frame.attacking_player())
                .ok_or(EffectError::InconsistentProgram)?;
            for direction in &active_directions {
                let nearest = (1..seats.len())
                    .map(|offset| match direction {
                        AttackDirection::Left => seats[(at + offset) % seats.len()],
                        AttackDirection::Right => seats[(at + seats.len() - offset) % seats.len()],
                    })
                    .find(|player| frame.defenders().contains(player));
                allowed_directional_defenders.retain(|player| Some(*player) == nearest);
            }
        }
        for attacker in frame.eligible_attackers().to_vec() {
            let own_rules: Vec<AttackRequirement> = current
                .get(attacker)
                .ok_or(EffectError::InconsistentProgram)?
                .abilities
                .all_attack_requirements()
                .collect();
            let own_rule = own_rules
                .iter()
                .copied()
                .find(|r| {
                    matches!(
                        r,
                        AttackRequirement::SourceAttacks
                            | AttackRequirement::SourceAttacksExceptOwner
                    )
                })
                .or_else(|| own_rules.first().copied());
            let owner = self
                .window
                .cards()
                .get(attacker)
                .ok_or(EffectError::InconsistentProgram)?
                .owner();
            let goaders = goaders.get(&attacker);
            let attack_score = everyone_attacks
                + attached_attack_requirements
                    .get(&attacker)
                    .copied()
                    .unwrap_or_default()
                + goaders.map_or(0, BTreeSet::len)
                + usize::from(matches!(
                    own_rule,
                    Some(
                        AttackRequirement::SourceAttacks
                            | AttackRequirement::SourceAttacksExceptOwner
                    )
                ))
                + current.get(attacker).map_or(0, |p| {
                    p.blocking_restrictions
                        .iter()
                        .filter(|r| {
                            matches!(
                            r,
                            crate::characteristics::BlockingRestriction::MustAttackEachCombatIfAble
                        )
                        })
                        .count()
                });
            let flying = current
                .get(attacker)
                .is_some_and(|p| p.has_keyword(KeywordAbility::Flying));
            let mut scored = Vec::new();
            let mut needs_resource = self.table_variant.uses_shared_team_turns();
            let mut resources = BTreeSet::new();
            for &target in &targets {
                let defending_player = match target {
                    TargetRef::Player(player) => player,
                    TargetRef::Object(object) => current
                        .get(object)
                        .and_then(|p| self.permanent_defender(p))
                        .ok_or(EffectError::InconsistentProgram)?,
                    TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                };
                let vow_protects_defender = self
                    .characteristics
                    .vow_protected_players
                    .get(&attacker)
                    .is_some_and(|seats| seats.contains(&defending_player));
                let missing_required_defender_permanent = current.get(attacker).is_some_and(|att| {
                    let excluded = BTreeSet::new();
                    att.blocking_restrictions.iter().any(|rule| match rule {
                        crate::characteristics::BlockingRestriction::CannotAttackPlayer(
                            protected_seat,
                        ) => *protected_seat == defending_player,
                        crate::characteristics::BlockingRestriction::CannotAttackRestricted {
                            owner: block_owner,
                            during_extra_turns,
                            already_attacked_this_turn,
                        } => {
                            (*block_owner && defending_player == owner)
                                || (*during_extra_turns && self.resume_turn_order_at.is_some())
                                || (*already_attacked_this_turn
                                    && self
                                        .characteristics
                                        .attacked_by_objects_this_turn
                                        .get(&defending_player)
                                        .is_some_and(|set| set.contains(&attacker)))
                        }
                        crate::characteristics::BlockingRestriction::CannotAttackUnlessDefenderActiveOwnLastTurn {
                            nontoken_only,
                        } => {
                            if *nontoken_only {
                                !self
                                    .characteristics
                                    .cast_spell_or_nontoken_permanent_own_last_turn
                                    .contains(&defending_player)
                            } else {
                                !self
                                    .characteristics
                                    .cast_spell_or_permanent_own_last_turn
                                    .contains(&defending_player)
                            }
                        }
                        crate::characteristics::BlockingRestriction::CannotAttackUnlessDefenderControls(
                            filter,
                        ) => !current.objects.values().any(|perm| {
                            perm.zone == ObjectZone::Battlefield
                                && perm.controller == Some(defending_player)
                                && self.matches_object_filter(
                                    *filter,
                                    perm,
                                    defending_player,
                                    Some(attacker),
                                    &excluded,
                                    current,
                                )
                        }),
                        _ => false,
                    })
                });
                let attacker_ctrl = current.get(attacker).and_then(|p| p.controller);
                let target_cannot_be_attacked = match target {
                    TargetRef::Object(pw_id) => {
                        current.objects.values().any(|rule_perm| {
                            rule_perm.zone == ObjectZone::Battlefield
                                && rule_perm.controller.is_some_and(|rule_ctrl| {
                                    rule_perm.active_battlefield_rules().any(|ab| {
                                        matches!(
                                            ab,
                                            crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                                selector,
                                                rule: crate::characteristics::CombatTargetRule::CannotBeAttacked,
                                                ..
                                            } if crate::characteristics::selector_matches_permanent(
                                                self.window.cards(),
                                                current,
                                                rule_perm.object,
                                                rule_ctrl,
                                                selector,
                                                pw_id,
                                                &self.name_rules,
                                            )
                                        )
                                    })
                                })
                        }) || self.temporary_rules.iter().any(|active| {
                            (active.resolved_players.is_empty()
                                || attacker_ctrl
                                    .is_some_and(|ctrl| active.resolved_players.contains(&ctrl)))
                                && matches!(
                                    self.active_temporary_static(active, current),
                                    Some(
                                        crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                            selector,
                                            rule: crate::characteristics::CombatTargetRule::CannotBeAttacked,
                                            ..
                                        }
                                    ) if crate::characteristics::selector_matches_permanent(
                                        self.window.cards(),
                                        current,
                                        active.source_object.unwrap_or(pw_id),
                                        active.controller,
                                        selector,
                                        pw_id,
                                        &self.name_rules,
                                    )
                                )
                        })
                    }
                    TargetRef::Player(player) => {
                        let Some(attacker_view) = current.get(attacker) else {
                            return Err(EffectError::UnknownObject);
                        };
                        let empty_excluded = BTreeSet::new();
                        let bf_blocks = current.objects.values().any(|rule_perm| {
                            rule_perm.zone == ObjectZone::Battlefield
                                && rule_perm.controller == Some(player)
                                && rule_perm.active_battlefield_rules().any(|ab| {
                                    matches!(
                                        ab,
                                        crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                            rule: crate::characteristics::CombatTargetRule::ControllerCantBeAttacked,
                                            ..
                                        }
                                    ) || matches!(
                                        ab,
                                        crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                            rule: crate::characteristics::CombatTargetRule::ControllerCantBeAttackedExceptBy {
                                                filter,
                                            },
                                            ..
                                        } if !self.matches_object_filter(
                                            **filter,
                                            attacker_view,
                                            player,
                                            Some(rule_perm.object),
                                            &empty_excluded,
                                            current,
                                        )
                                    )
                                })
                        });
                        let temp_blocks = self.temporary_rules.iter().any(|active| {
                            let applies_to_player = if active.resolved_players.is_empty() {
                                active.controller == player
                            } else {
                                active.resolved_players.contains(&player)
                            };
                            applies_to_player
                                && (matches!(
                                    self.active_temporary_static(active, current),
                                    Some(
                                        crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                            rule: crate::characteristics::CombatTargetRule::ControllerCantBeAttacked,
                                            ..
                                        }
                                    )
                                ) || matches!(
                                    self.active_temporary_static(active, current),
                                    Some(
                                        crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                            rule: crate::characteristics::CombatTargetRule::ControllerCantBeAttackedExceptBy {
                                                filter,
                                            },
                                            ..
                                        }
                                    ) if !self.matches_object_filter(
                                        **filter,
                                        attacker_view,
                                        active.controller,
                                        active.source_object,
                                        &empty_excluded,
                                        current,
                                    )
                                ))
                        });
                        bf_blocks || temp_blocks
                    }
                    _ => false,
                };
                let blocked_by_temp_rule = current
                    .get(attacker)
                    .and_then(|p| p.controller)
                    .is_some_and(|ctrl| {
                        self.temporary_rules.iter().any(|active| {
                            (matches!(
                                active.rule,
                                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                                    kind: crate::program::TempPlayerRestrictionKind::CantAttack,
                                    ..
                                }
                            ) && self.temporary_rule_applies_to_player(active, ctrl))
                                || (active.controller == ctrl
                                    && matches!(
                                        target,
                                        TargetRef::Player(player)
                                            if matches!(
                                                active.rule,
                                                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                                                    kind: crate::program::TempPlayerRestrictionKind::CantBeAttackedByController,
                                                    ..
                                                }
                                            ) && active.resolved_players.contains(&player)
                                    ))
                        })
                    });
                let blocked_by_defender_target = current.get(attacker).is_some_and(|view| {
                    view.has_keyword(KeywordAbility::Defender)
                        && !view.blocking_restrictions.contains(
                            &crate::characteristics::BlockingRestriction::CanAttackAsThoughNoDefender,
                        )
                }) && !self.can_attack_target_as_though_no_defender(current, attacker, target);
                let blocked_by_summoning_sickness_target =
                    self.window.cards().get(attacker).is_some_and(|card| {
                        card.has_continuous_control_since_turn_start() != Some(true)
                    }) && !current.get(attacker).is_some_and(|view| {
                        view.has_keyword(KeywordAbility::Haste)
                            || view.has_keyword(KeywordAbility::SuperHaste)
                    }) && !self.can_attack_target_as_though_haste(current, attacker, target);
                if vow_protects_defender
                    || target_cannot_be_attacked
                    || missing_required_defender_permanent
                    || !allowed_directional_defenders.contains(&defending_player)
                    || (own_rule == Some(AttackRequirement::SourceAttacksExceptOwner)
                        && defending_player == owner)
                    || (flying && protected_from_flying.contains(&defending_player))
                    || protected_from_enchanted.contains(&(attacker, defending_player))
                    || blocked_by_temp_rule
                    || blocked_by_defender_target
                    || blocked_by_summoning_sickness_target
                {
                    frame.forbid_defender(attacker, target);
                    continue;
                }
                // Do not let a missing sacrifice, helper or bounce candidate
                // stand in for a teammate's legal completion. Full declarations
                // are checked again together after declaration taps.
                let mut cost = self.attacker_declaration_cost(attacker, target, current)?;
                if team_floor_override.is_none() && cost != crate::combat::AttackCost::default() {
                    frame
                        .attacker_costs
                        .insert((attacker, target), cost.clone());
                }
                if let Some(defender) = frame.defender_costs.get(&target) {
                    cost.add(defender);
                }
                let slots = if !cost.extra_costs.is_empty() {
                    match self.prepare_combat_objects(
                        active_seat,
                        &mut cost,
                        BTreeSet::from([attacker]),
                        true,
                        current,
                    ) {
                        Ok(ids) => ids,
                        Err(EffectError::InvalidCastResource) => {
                            frame.missing_attack_payment = true;
                            frame.forbid_defender(attacker, target);
                            continue;
                        }
                        Err(error) => return Err(error),
                    }
                } else {
                    if cost == crate::combat::AttackCost::default()
                        && frame.defender_target_caps.get(&target) != Some(&0)
                    {
                        free.insert((attacker, target));
                    }
                    Vec::new()
                };
                if self.table_variant.uses_shared_team_turns() {
                    if let Some(first) = slots.first() {
                        // The first slot constrains the flow cheaply. Retain
                        // every slot per destination for joint validation.
                        resources.extend(first.candidates.iter().copied());
                        frame.attack_slots.insert((attacker, target), slots);
                    } else {
                        needs_resource = false;
                    }
                }
                let score = match (target, goaders) {
                    (TargetRef::Player(player), Some(controllers)) => {
                        controllers.iter().filter(|seat| **seat != player).count()
                    }
                    _ => 0,
                };
                let walker_score = self
                    .required_planeswalker_attacks
                    .iter()
                    .filter(|id| target == TargetRef::Object(**id))
                    .count();
                let encore_score = usize::from(
                    self.encore_attack_targets
                        .get(&attacker)
                        .is_some_and(|player| target == TargetRef::Player(*player)),
                );
                let forced_target_score = self
                    .forced_attack_targets
                    .iter()
                    .filter(|rule| {
                        rule.defender == target
                            && (rule.attackers.contains(&attacker)
                                || (!rule.attacker_controllers.is_empty()
                                    && current
                                        .get(attacker)
                                        .and_then(|p| p.controller)
                                        .is_some_and(|ctrl| {
                                            rule.attacker_controllers.contains(&ctrl)
                                        })))
                    })
                    .count();
                let static_must_attack_score = current.get(attacker).map_or(0, |att_view| {
                    let att_ctrl = att_view.controller;
                    current
                        .objects
                        .values()
                        .filter(|rule_perm| rule_perm.zone == ObjectZone::Battlefield)
                        .flat_map(|rule_perm| {
                            let rule_ctrl = rule_perm.controller;
                            rule_perm.active_battlefield_rules().filter_map(move |ab| match ab {
                                crate::characteristics::StaticContinuousAbility::CombatTargetRule {
                                    selector,
                                    rule:
                                        crate::characteristics::CombatTargetRule::MustAttackPlayer(
                                            target_kind,
                                        ),
                                    ..
                                } if rule_ctrl.is_some_and(|rc| {
                                    crate::characteristics::selector_matches_permanent(
                                        self.window.cards(),
                                        current,
                                        rule_perm.object,
                                        rc,
                                        selector,
                                        attacker,
                                        &self.name_rules,
                                    )
                                }) =>
                                {
                                    Some((rule_perm, *target_kind))
                                }
                                _ => None,
                            })
                        })
                        .filter(|(rule_perm, target_kind)| match target_kind {
                            crate::characteristics::MustAttackPlayerTarget::OpponentWithMostLife => {
                                let TargetRef::Player(player) = target else {
                                    return false;
                                };
                                let Some(ctrl) = att_ctrl else {
                                    return false;
                                };
                                let Ok(opponents) = self.opponents_of(ctrl) else {
                                    return false;
                                };
                                if !opponents.contains(&player) {
                                    return false;
                                }
                                let max_life = opponents
                                    .iter()
                                    .filter_map(|seat| self.life.get(*seat))
                                    .max();
                                max_life.is_some() && self.life.get(player) == max_life
                            }
                            crate::characteristics::MustAttackPlayerTarget::AttachedController => {
                                let host_ctrl = match rule_perm.attached_to {
                                    Some(TargetRef::Object(host)) => {
                                        current.get(host).and_then(|h| h.controller)
                                    }
                                    Some(TargetRef::Player(seat)) => Some(seat),
                                    _ => None,
                                };
                                host_ctrl.is_some_and(|seat| target == TargetRef::Player(seat))
                            }
                            crate::characteristics::MustAttackPlayerTarget::DraftNotedPlayer => {
                                let TargetRef::Player(player) = target else {
                                    return false;
                                };
                                let Some(ctrl) = att_ctrl else {
                                    return false;
                                };
                                rule_perm.current_names.iter().any(|name| {
                                    self.characteristics
                                        .draft_notes
                                        .noted_players(ctrl, name.as_str())
                                        .is_some_and(|noted| noted.contains(&player))
                                })
                            }
                        })
                        .count()
                });
                scored.push((
                    target,
                    attack_score
                        + score
                        + walker_score
                        + encore_score
                        + forced_target_score
                        + static_must_attack_score,
                ));
            }
            if scored.is_empty() {
                frame.exclude_attacker(attacker);
            } else {
                if needs_resource {
                    frame
                        .attack_resources
                        .insert(attacker, resources.into_iter().collect());
                }
                scores.insert(attacker, scored);
            }
        }

        // CR 508.1c–d: Under `single_attacker` (e.g. Silent Arbiter), a creature that
        // `CannotAttackAlone` can never legally attack at all — regardless of whether defender
        // caps (e.g. Mirri) or player-level requirements also exist. Exclude infeasible attackers
        // up front before either scoring branch so neither branch deadlocks.
        if single_attacker {
            let infeasible: Vec<_> = scores
                .keys()
                .copied()
                .filter(|&id| {
                    frame.forbid_attacker_count_parity == Some(true)
                        || current.get(id).is_some_and(|v| {
                            v.blocking_restrictions.contains(
                                &crate::characteristics::BlockingRestriction::CannotAttackAlone,
                            )
                        })
                })
                .collect();
            for id in infeasible {
                scores.remove(&id);
                frame.exclude_attacker(id);
            }
        }

        // With a table-wide limit of one, every applicable reward belongs
        // to that single edge. Compare it with every teammate's best edge,
        // including players whose creatures can only attack alone.
        if single_attacker {
            for options in scores.values_mut() {
                for (target, score) in options {
                    let owner = match *target {
                        TargetRef::Player(seat) => Some(seat),
                        TargetRef::Object(id) if frame.planeswalkers().contains(&id) => {
                            current.get(id).and_then(|v| v.controller)
                        }
                        _ => None,
                    };
                    *score += frame
                        .must_attack_with_at_least_one
                        .iter()
                        .filter(|(_, required)| required.is_none() || *required == owner)
                        .count();
                }
            }
        }
        // CR 508.1d: use the same free alternatives for every requirement scorer.
        // Keep paid destinations in scores so voluntary attacks can still satisfy a rule.
        free.retain(|(id, _)| scores.contains_key(id));
        // Shared declarations may get their partner from another attacking seat.
        if !self.table_variant.uses_shared_team_turns() {
            frame.retain_free_attack_pairs(&mut free, current);
        }
        // Independent per-creature maxima are only sound when taking one
        // attack cannot exclude another. Keep all legal destinations in the
        // coupled case and compare the complete declaration in one place.
        let coupled = !frame.capped_defenders.is_empty()
            || !frame.defender_target_caps.is_empty()
            || frame.max_attackers.is_some()
            || frame.forbid_attacker_count_parity.is_some()
            || scores.keys().any(|&id| {
                current.get(id).is_some_and(|v| {
                    use crate::characteristics::BlockingRestriction::{
                        CanOnlyAttackAlone, CannotAttackAlone,
                    };
                    v.blocking_restrictions.contains(&CanOnlyAttackAlone)
                        || v.blocking_restrictions.contains(&CannotAttackAlone)
                })
            });
        let team_restriction = self.table_variant.uses_shared_team_turns()
            && (coupled
                || current.objects.values().any(|v| {
                    v.zone == ObjectZone::Battlefield
                        && v.abilities.all_attack_requirements().any(|req| {
                            matches!(
                                req,
                                AttackRequirement::CantAttackWithCreatureCountParity { .. }
                            )
                        })
                })
                || current.objects.values().any(|v| {
                    v.zone == ObjectZone::Battlefield
                        && v.controller
                            .is_some_and(|seat| self.active_team_seats().contains(&seat))
                        && v.blocking_restrictions.iter().any(|rule| {
                            matches!(rule,
                    crate::characteristics::BlockingRestriction::CannotAttackAlone |
                    crate::characteristics::BlockingRestriction::CanOnlyAttackAlone)
                        })
                }));
        if !single_attacker
            && (team_restriction
                || !frame.must_attack_with_at_least_one.is_empty()
                || (coupled && scores.values().flatten().any(|(_, score)| *score > 0)))
        {
            frame.scores_with_caps = scores;
            frame.free_attacks = free;
            return Ok(0);
        }
        // Independent requirements still need a verified unpaid witness
        // when more than one defender meets the same obligation.
        frame.free_attacks = free;
        let mut free_scores = BTreeMap::new();
        for (&id, options) in &scores {
            let mut best = 0;
            for (target, score) in options {
                if frame.free_attacks.contains(&(id, *target)) {
                    best = best.max(*score);
                }
            }
            free_scores.insert(id, best);
        }
        let own_best = free_scores.values().copied().max().unwrap_or(0);
        // CR 508.1d + CR 805.10b: Under `single_attacker` (e.g. Silent Arbiter) in shared-team
        // turns, maximize attack requirements across the ENTIRE active team so one teammate cannot
        // declare an unrestricted creature while another teammate has a mandatory attacker.
        let table_best = if let Some(floor) = team_floor_override {
            own_best.max(floor)
        } else if single_attacker && self.table_variant.uses_shared_team_turns() {
            let mut team_best = own_best;
            for mate in self.active_team_seats() {
                if mate == frame.attacking_player() {
                    continue;
                }
                let mut mate_frame = self.build_raw_attacker_decision(mate, current)?;
                let mate_best =
                    self.apply_attack_requirements_inner(&mut mate_frame, current, Some(0))?;
                team_best = team_best.max(mate_best);
            }
            team_best
        } else {
            own_best
        };
        let mut single_candidates = BTreeSet::new();
        for (attacker, destinations) in scores {
            let minimum = if single_attacker {
                table_best
            } else {
                free_scores[&attacker]
            };
            let mut valid = BTreeSet::new();
            for (target, score) in destinations {
                if score >= minimum {
                    valid.insert(target);
                } else {
                    frame.forbid_defender(attacker, target);
                }
            }
            if !valid.is_empty() {
                single_candidates.insert(attacker);
                if minimum > 0 {
                    frame.require_attack(attacker, valid);
                }
            } else if single_attacker && minimum > 0 {
                frame.exclude_attacker(attacker);
            }
        }
        if single_attacker {
            frame.limit_to_one_attacker(&single_candidates);
        }
        Ok(own_best)
    }
}
