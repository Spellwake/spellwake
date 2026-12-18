use super::*;
use crate::{
    life::LifeAdjustment,
    occurrence::{EventCause, RulesOccurrence},
};

impl EffectWindow {
    /// CR 810.9g–h: Under shared team life totals (2HG/3HG), any restriction saying a player can't
    /// gain life, can't lose life, or their life total can't change applies to their entire team.
    fn expand_shared_life_team(&self, mut seats: BTreeSet<SeatId>) -> BTreeSet<SeatId> {
        if self.table_variant.uses_shared_team_turns() && !self.seat_teams.is_empty() {
            let expanded: Vec<SeatId> = seats
                .iter()
                .copied()
                .flat_map(|seat| self.team_seats_for(seat))
                .collect();
            seats.extend(expanded);
        }
        seats
    }

    /// Resolve whether a life-gain or life-loss replacement rule whose affected-player selector is
    /// `relation` applies to `player`, respecting CR 801.10 Range of Influence and preserving every
    /// `AffectedPlayers` selector distinctly (never collapsing `One`/`OpponentsOf`/`EachPlayerExcept`).
    #[allow(clippy::too_many_arguments)]
    fn life_replacement_applies_to(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        relation: crate::program::AffectedPlayers,
        source_object: Option<ObjectId>,
        source_ctrl: SeatId,
        active_target: Option<TargetRef>,
        resolved_players: Option<&BTreeSet<SeatId>>,
        player: SeatId,
    ) -> Result<bool, EffectError> {
        if !self.seats_within_range_of_influence(source_ctrl, player) {
            return Ok(false);
        }
        let has_resolved = resolved_players.is_some_and(|s| !s.is_empty());
        let resolved_contains = |seat: SeatId| resolved_players.is_some_and(|s| s.contains(&seat));
        let first_resolved = resolved_players.and_then(|s| s.iter().next().copied());
        let resolve_rp = |rp: crate::program::ResolvingPlayer| -> Option<SeatId> {
            match rp {
                crate::program::ResolvingPlayer::Controller => Some(source_ctrl),
                crate::program::ResolvingPlayer::TargetPlayer => {
                    if let Some(first) = first_resolved {
                        Some(first)
                    } else if let Some(TargetRef::Player(tp)) = active_target {
                        Some(tp)
                    } else {
                        None
                    }
                }
                crate::program::ResolvingPlayer::TargetController => {
                    if let Some(first) = first_resolved {
                        Some(first)
                    } else {
                        match active_target {
                            Some(TargetRef::Player(tp)) => Some(tp),
                            Some(TargetRef::Object(obj)) => {
                                current.get(obj).and_then(|v| v.controller)
                            }
                            _ => None,
                        }
                    }
                }
                crate::program::ResolvingPlayer::EnchantedPlayer => source_object
                    .and_then(|src| current.get(src))
                    .and_then(|v| v.attached_to)
                    .and_then(|host| match host {
                        TargetRef::Player(ep) => Some(ep),
                        _ => None,
                    }),
                crate::program::ResolvingPlayer::SourceOwner => source_object
                    .and_then(|src| self.window.cards().get(src))
                    .map(|o| o.owner()),
                other => {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &current.objects,
                        source: source_object.unwrap_or(ObjectId::SENTINEL),
                        controller: source_ctrl,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    crate::characteristics::world_eval::resolve_world_player(&ctx, other)
                }
            }
        };
        Ok(match relation {
            crate::program::AffectedPlayers::BoundSlot(_) => false,
            crate::program::AffectedPlayers::EachPlayer => true,
            crate::program::AffectedPlayers::EachOtherPlayer => player != source_ctrl,
            crate::program::AffectedPlayers::EachOpponent => {
                self.opponents_of(source_ctrl)?.contains(&player)
            }
            crate::program::AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, source_ctrl, player)
            }
            crate::program::AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
            crate::program::AffectedPlayers::One(rp) => match rp {
                crate::program::ResolvingPlayer::Controller => player == source_ctrl,
                crate::program::ResolvingPlayer::TargetPlayer
                | crate::program::ResolvingPlayer::TargetController
                    if has_resolved =>
                {
                    resolved_contains(player)
                }
                crate::program::ResolvingPlayer::ActivePlayer => {
                    self.window.is_active_seat(player) || player == self.window.active_player()
                }
                _ => {
                    if has_resolved {
                        resolved_contains(player)
                    } else {
                        resolve_rp(rp) == Some(player)
                    }
                }
            },
            crate::program::AffectedPlayers::OpponentsOf(rp) => {
                resolve_rp(rp).is_some_and(|base| {
                    self.opponents_of(base)
                        .is_ok_and(|opps| opps.contains(&player))
                })
            }
            crate::program::AffectedPlayers::EachPlayerExcept(rp) => {
                resolve_rp(rp).is_some_and(|excluded| player != excluded)
            }
        })
    }

    pub(super) fn life_gain_prohibitions(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Result<BTreeSet<SeatId>, EffectError> {
        let mut prohibited = BTreeSet::new();
        for active in &self.temporary_rules {
            if let crate::program::TemporaryRuleKind::PlayerCantGainLife { .. } = &active.rule {
                prohibited.extend(active.resolved_players.iter().copied());
            } else if let Some(ability) = self.active_temporary_static(active, current) {
                match ability {
                    crate::characteristics::StaticContinuousAbility::Restriction {
                        rule: crate::characteristics::StaticRestriction::PlayersCannotGainLife,
                        ..
                    } => {
                        prohibited.extend(self.window.participants().iter().copied().filter(
                            |&seat| self.seats_within_range_of_influence(active.controller, seat),
                        ));
                    }
                    crate::characteristics::StaticContinuousAbility::Restriction {
                        rule: crate::characteristics::StaticRestriction::OpponentsCannotGainLife,
                        ..
                    } => {
                        prohibited.extend(self.opponents_of(active.controller)?);
                    }
                    _ => {}
                }
            }
        }
        for source in current
            .objects
            .values()
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
        {
            let forbids_all = Self::permanent_has_restriction(source, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::PlayersCannotGainLife
                )
            });
            if forbids_all && let Some(controller) = source.controller {
                prohibited.extend(
                    self.window
                        .participants()
                        .iter()
                        .copied()
                        .filter(|&seat| self.seats_within_range_of_influence(controller, seat)),
                );
            }
            let forbids_gain = Self::permanent_has_restriction(source, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::OpponentsCannotGainLife
                )
            });
            if forbids_gain && let Some(controller) = source.controller {
                prohibited.extend(self.opponents_of(controller)?);
            }
            let forbids_enchanted = Self::permanent_has_restriction(source, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::EnchantedPlayerCannotGainLife
                )
            });
            if forbids_enchanted && let Some(TargetRef::Player(seat)) = source.attached_to {
                prohibited.insert(seat);
            }
        }
        Ok(self.expand_shared_life_team(prohibited))
    }

    /// Players whose life total currently can't change (CR 119.7-119.8: Platinum Emperion, Teferi's Protection).
    pub(super) fn life_total_cant_change_players(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
    ) -> BTreeSet<SeatId> {
        self.life_change_restricted_players(current, false)
    }

    /// Players who currently can't lose life (CR 119.7: Everybody Lives!, Courageous Resolve).
    pub(super) fn life_loss_prohibitions(&self) -> BTreeSet<SeatId> {
        let mut prohibited = BTreeSet::new();
        for active in &self.temporary_rules {
            if !active.consumed
                && matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind: crate::program::TempPlayerRestrictionKind::CantLoseLife,
                        ..
                    }
                )
            {
                prohibited.extend(active.resolved_players.iter().copied());
            }
        }
        self.expand_shared_life_team(prohibited)
    }

    /// Players for whom damage currently doesn't cause life loss (Archon of Coronation, Platinum Emperion).
    pub(super) fn damage_doesnt_cause_life_loss_players(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
    ) -> BTreeSet<SeatId> {
        let mut players = self.life_change_restricted_players(current, true);
        players.extend(self.life_loss_prohibitions());
        players
    }

    fn life_change_restricted_players(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        include_damage_only: bool,
    ) -> BTreeSet<SeatId> {
        // CR 810.9h: Effects saying a player's life total can't change (`damage_only: false`, e.g.
        // Platinum Emperion, Teferi's Protection) apply to that player's entire team under shared
        // life. Damage-only protections (`damage_only: true`, e.g. Archon of Coronation) apply
        // individually to damage dealt to that specific player per CR 810.9.
        let mut team_wide = BTreeSet::new();
        let mut damage_only_individual = BTreeSet::new();
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::ControllerLifeTotalCantChange {
                        damage_only,
                    },
                ..
            }) = self.active_temporary_static(active, current)
                && (include_damage_only || !*damage_only)
            {
                let target_set = if *damage_only {
                    &mut damage_only_individual
                } else {
                    &mut team_wide
                };
                if active.resolved_players.is_empty() {
                    target_set.insert(active.controller);
                } else {
                    target_set.extend(active.resolved_players.iter().copied());
                }
            }
        }
        for source in current
            .objects
            .values()
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
        {
            if let Some(controller) = source.controller {
                let has_full = Self::permanent_has_restriction(source, |rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticRestriction::ControllerLifeTotalCantChange {
                            damage_only: false,
                        }
                    )
                });
                if has_full {
                    team_wide.insert(controller);
                } else if include_damage_only
                    && Self::permanent_has_restriction(source, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::ControllerLifeTotalCantChange {
                                damage_only: true,
                            }
                        )
                    })
                {
                    damage_only_individual.insert(controller);
                }
            }
        }
        let mut frozen = self.expand_shared_life_team(team_wide);
        frozen.extend(damage_only_individual);
        frozen
    }

    /// Apply non-body static/temporary life-gain modifiers (`ModifyLifeGain`,
    /// `ConditionalModifyLifeGain`, `InvertToLifeLoss`, and life-gain prohibitions) to a
    /// single lifelink gain without clamping against pre-loss `max_life_caps` or silently
    /// swallowing optional/mandatory body replacements.
    pub(super) fn adjust_lifelink_life_gain(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        player: SeatId,
        raw: RulesInteger,
        spell_or_ability_controller: Option<SeatId>,
    ) -> Result<Option<crate::life::LifeAdjustment>, EffectError> {
        if !raw.is_positive() {
            return Ok(None);
        }
        if self
            .life_total_cant_change_players(current)
            .contains(&player)
            || self.life_gain_prohibitions(current)?.contains(&player)
        {
            return Ok(None);
        }
        let mut total_add = 0i64;
        let mut factors: Vec<u8> = Vec::new();
        let mut lose_instead = false;
        let mut skip_event = false;

        for active in &self.temporary_rules {
            let Some(ability) = self.active_temporary_static(active, current) else {
                continue;
            };
            match ability {
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyLifeGain {
                            player: relation,
                            add,
                            multiply,
                            lose_instead: invert,
                        },
                    ..
                } => {
                    let applies = match relation {
                        crate::program::PlayerRelation::Controller => player == active.controller,
                        crate::program::PlayerRelation::Opponent => {
                            self.opponents_of(active.controller)?.contains(&player)
                        }
                        crate::program::PlayerRelation::AnyParticipant => {
                            self.seats_within_range_of_influence(active.controller, player)
                        }
                    };
                    if applies {
                        if *multiply == 0 {
                            skip_event = true;
                        } else {
                            total_add = total_add.saturating_add(i64::from(*add));
                            if *multiply > 1 {
                                factors.push(*multiply);
                            }
                            if *invert {
                                lose_instead = true;
                            }
                        }
                    }
                }
                crate::characteristics::StaticContinuousAbility::EventReplacement {
                    event: crate::characteristics::ReplaceableEvent::LifeGain { player: relation },
                    condition,
                    action,
                    ..
                } => {
                    let applies = self.life_replacement_applies_to(
                        current,
                        *relation,
                        active.source_object,
                        active.controller,
                        active.target,
                        Some(&active.resolved_players),
                        player,
                    )?;
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            current,
                            cond,
                            active.source_object,
                            active.controller,
                            Some(player),
                        )
                    });
                    if applies && cond_ok {
                        match action {
                            crate::characteristics::StaticReplacementAction::ModifyAmount {
                                add,
                                multiply,
                            } => {
                                if let crate::program::ValueExpr::Literal(v) = add.as_ref()
                                    && let Some(u) = v.to_usize()
                                {
                                    total_add = total_add
                                        .saturating_add(i64::try_from(u).unwrap_or(i64::MAX));
                                }
                                if *multiply > 1 {
                                    factors.push(*multiply);
                                }
                            }
                            crate::characteristics::StaticReplacementAction::Skip => {
                                skip_event = true;
                            }
                            crate::characteristics::StaticReplacementAction::InvertToLifeLoss {
                                spell_or_ability_controller_only,
                            } if !*spell_or_ability_controller_only
                                || spell_or_ability_controller == Some(player) =>
                            {
                                lose_instead = true;
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }

        for source in current
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            for ability in source
                .printed_text
                .continuous
                .iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                let active = source.abilities.continuous == Some(ability.id())
                    || source
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !active {
                    continue;
                }
                match ability {
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::ModifyLifeGain {
                                player: relation,
                                add,
                                multiply,
                                lose_instead: invert,
                            },
                        ..
                    } => {
                        let applies = match relation {
                            crate::program::PlayerRelation::Controller => player == source_ctrl,
                            crate::program::PlayerRelation::Opponent => {
                                self.opponents_of(source_ctrl)?.contains(&player)
                            }
                            crate::program::PlayerRelation::AnyParticipant => {
                                self.seats_within_range_of_influence(source_ctrl, player)
                            }
                        };
                        if applies {
                            if *multiply == 0 {
                                skip_event = true;
                            } else {
                                total_add = total_add.saturating_add(i64::from(*add));
                                if *multiply > 1 {
                                    factors.push(*multiply);
                                }
                                if *invert {
                                    lose_instead = true;
                                }
                            }
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::ConditionalModifyLifeGain {
                                condition,
                                player: relation,
                                add,
                                multiply,
                            },
                        ..
                    } => {
                        let applies = match relation {
                            crate::program::PlayerRelation::Controller => player == source_ctrl,
                            crate::program::PlayerRelation::Opponent => {
                                self.opponents_of(source_ctrl)?.contains(&player)
                            }
                            crate::program::PlayerRelation::AnyParticipant => {
                                self.seats_within_range_of_influence(source_ctrl, player)
                            }
                        };
                        if applies {
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: self.window.active_player(),
                                step: self.current_step,
                                participants: self.window.participants(),
                                life: Some(&self.life),
                                combat: self.combat.as_ref(),
                                cards: self.window.cards(),
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &current.objects,
                                source: source.object,
                                controller: source_ctrl,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            if crate::characteristics::eval_world_condition(&ctx, condition) {
                                total_add = total_add.saturating_add(i64::from(*add));
                                if *multiply > 1 {
                                    factors.push(*multiply);
                                }
                            }
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::EventReplacement {
                        event: crate::characteristics::ReplaceableEvent::LifeGain { player: rel },
                        condition,
                        action,
                        ..
                    } => {
                        let applies = self.life_replacement_applies_to(
                            current,
                            *rel,
                            Some(source.object),
                            source_ctrl,
                            None,
                            None,
                            player,
                        )?;
                        let cond_ok = condition.as_deref().is_none_or(|cond| {
                            self.eval_static_source_condition_at(
                                current,
                                cond,
                                Some(source.object),
                                source_ctrl,
                                Some(player),
                            )
                        });
                        if applies && cond_ok {
                            match action {
                                crate::characteristics::StaticReplacementAction::ModifyAmount {
                                    add,
                                    multiply,
                                } => {
                                    if let crate::program::ValueExpr::Literal(v) = add.as_ref()
                                        && let Some(u) = v.to_usize()
                                    {
                                        total_add = total_add
                                            .saturating_add(i64::try_from(u).unwrap_or(i64::MAX));
                                    }
                                    if *multiply > 1 {
                                        factors.push(*multiply);
                                    }
                                }
                                crate::characteristics::StaticReplacementAction::Skip => {
                                    skip_event = true;
                                }
                                crate::characteristics::StaticReplacementAction::InvertToLifeLoss {
                                    spell_or_ability_controller_only,
                                } if !*spell_or_ability_controller_only
                                    || spell_or_ability_controller == Some(player) =>
                                {
                                    lose_instead = true;
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if skip_event {
            return Ok(None);
        }
        let mut amount = raw;
        if total_add != 0 {
            amount = amount.plus(&RulesInteger::from(total_add)).max(0.into());
        }
        let double_doublers = self.count_double_doubling_effects(current);
        for factor in factors {
            let eff = Self::adjust_doubling_factor(usize::from(factor), double_doublers);
            amount = amount.times(&RulesInteger::from(i64::try_from(eff).unwrap_or(i64::MAX)));
        }
        if !amount.is_positive() {
            return Ok(None);
        }
        if lose_instead {
            if self.life_loss_prohibitions().contains(&player) {
                return Ok(None);
            }
            Ok(Some(crate::life::LifeAdjustment::Lose(amount)))
        } else {
            Ok(Some(crate::life::LifeAdjustment::Gain(amount)))
        }
    }

    pub(super) fn restrict_life_gains(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        adjustments: &mut BTreeMap<SeatId, LifeAdjustment>,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        spell_or_ability_controller: Option<SeatId>,
    ) -> Result<super::event_replacement::LifeReplacementOutcome, EffectError> {
        let mut outcome = super::event_replacement::LifeReplacementOutcome::default();
        let frozen = self.life_total_cant_change_players(current);
        adjustments.retain(|player, _| !frozen.contains(player));
        let cant_lose_life = self.life_loss_prohibitions();
        adjustments.retain(|player, adjustment| {
            !cant_lose_life.contains(player)
                || match adjustment {
                    LifeAdjustment::Lose(amount) => !amount.is_positive(),
                    LifeAdjustment::Set(total) => self
                        .life
                        .get(*player)
                        .is_none_or(|before| *total >= *before),
                    LifeAdjustment::Gain(_) => true,
                }
        });
        let prohibited = self.life_gain_prohibitions(current)?;
        adjustments.retain(|player, adjustment| {
            !prohibited.contains(player)
                || match adjustment {
                    LifeAdjustment::Gain(amount) => !amount.is_positive(),
                    LifeAdjustment::Set(total) => self
                        .life
                        .get(*player)
                        .is_none_or(|before| *total <= *before),
                    LifeAdjustment::Lose(_) => true,
                }
        });
        // CR 119.5: Setting a player's life total to a specific number means that player
        // gains or loses the necessary amount of life to end up with the new total, so
        // life-gain / life-loss replacement effects (e.g. Sulfuric Vortex, Tainted Remedy,
        // Boon Reflection) apply to that delta.
        adjustments.retain(|player, adjustment| {
            if let LifeAdjustment::Set(target) = adjustment
                && let Some(cur) = self.life.get(*player)
            {
                if &*target > cur {
                    *adjustment = LifeAdjustment::Gain(target.minus(cur));
                } else if &*target < cur {
                    *adjustment = LifeAdjustment::Lose(cur.minus(target));
                } else {
                    return false;
                }
            }
            true
        });
        for (&player, adjustment) in adjustments.iter_mut() {
            let is_gain = matches!(adjustment, LifeAdjustment::Gain(_));
            let is_loss = matches!(adjustment, LifeAdjustment::Lose(_));
            if !is_gain && !is_loss {
                continue;
            }
            let original_adjustment = adjustment.clone();
            let amount = match adjustment {
                LifeAdjustment::Gain(a) | LifeAdjustment::Lose(a) => a,
                LifeAdjustment::Set(_) => continue,
            };
            if !amount.is_positive() {
                continue;
            }
            let mut total_add = 0i64;
            let mut factors: Vec<u8> = Vec::new();
            let mut lose_instead = false;
            let mut skip_event = false;
            for active in &self.temporary_rules {
                if let Some(ability) = self.active_temporary_static(active, current) {
                    match ability {
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::ModifyLifeGain {
                                    player: relation,
                                    add,
                                    multiply,
                                    lose_instead: invert,
                                },
                            ..
                        } if is_gain => {
                            let applies = match relation {
                                crate::program::PlayerRelation::Controller => {
                                    player == active.controller
                                }
                                crate::program::PlayerRelation::Opponent => {
                                    self.opponents_of(active.controller)?.contains(&player)
                                }
                                crate::program::PlayerRelation::AnyParticipant => {
                                    self.seats_within_range_of_influence(active.controller, player)
                                }
                            };
                            if applies {
                                if *multiply == 0 {
                                    skip_event = true;
                                } else {
                                    total_add = total_add.saturating_add(i64::from(*add));
                                    if *multiply > 1 {
                                        factors.push(*multiply);
                                    }
                                    if *invert {
                                        lose_instead = true;
                                    }
                                }
                            }
                        }
                        crate::characteristics::StaticContinuousAbility::EventReplacement {
                            id,
                            event,
                            condition,
                            action,
                        } => {
                            let rel_opt = match event {
                                crate::characteristics::ReplaceableEvent::LifeGain {
                                    player: rel,
                                } if is_gain => Some(rel),
                                crate::characteristics::ReplaceableEvent::LifeLoss {
                                    player: rel,
                                } if is_loss => Some(rel),
                                _ => None,
                            };
                            if let Some(relation) = rel_opt {
                                let applies = self.life_replacement_applies_to(
                                    current,
                                    *relation,
                                    active.source_object,
                                    active.controller,
                                    active.target,
                                    Some(&active.resolved_players),
                                    player,
                                )?;
                                let cond_ok = condition.as_deref().is_none_or(|cond| {
                                    self.eval_static_source_condition_at(
                                        current,
                                        cond,
                                        active.source_object,
                                        active.controller,
                                        Some(player),
                                    )
                                });
                                if applies && cond_ok {
                                    match action {
                                        crate::characteristics::StaticReplacementAction::ModifyAmount {
                                            add,
                                            multiply,
                                        } => {
                                            if let crate::program::ValueExpr::Literal(v) = add.as_ref()
                                                && let Some(u) = v.to_usize()
                                            {
                                                total_add = total_add.saturating_add(
                                                    i64::try_from(u).unwrap_or(i64::MAX),
                                                );
                                            }
                                            if *multiply > 1 {
                                                factors.push(*multiply);
                                            }
                                        }
                                        crate::characteristics::StaticReplacementAction::ReplaceTokensWith { .. }
                                        | crate::characteristics::StaticReplacementAction::ReplaceTokensWithCopyOf { .. }
                                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreLowest
                                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreHighest
                                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreChosen
                        | crate::characteristics::StaticReplacementAction::PlaneswalkLookReorder { .. }
                        | crate::characteristics::StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                        | crate::characteristics::StaticReplacementAction::ModifyDieRollResult { .. }
                        | crate::characteristics::StaticReplacementAction::RerollDieResult { .. }
                        | crate::characteristics::StaticReplacementAction::RollMultipleDiceTakeTotal {
                            ..
                        }
                                        | crate::characteristics::StaticReplacementAction::EnterUnderRuleController
                                        | crate::characteristics::StaticReplacementAction::EnterThenSacrificeExcess { .. }
                                        | crate::characteristics::StaticReplacementAction::RemoveAllMarkedDamage
                                        | crate::characteristics::StaticReplacementAction::ExileAndPlayWithoutPaying
                                        | crate::characteristics::StaticReplacementAction::FlipTwoCoinsIgnoreOne
                                        | crate::characteristics::StaticReplacementAction::ForceCoinFlipWin { .. }
                        | crate::characteristics::StaticReplacementAction::CapPerTurn { .. }
                        | crate::characteristics::StaticReplacementAction::ExileTopInstead
                        | crate::characteristics::StaticReplacementAction::SearchTopN(_)
                        | crate::characteristics::StaticReplacementAction::ControlSearch
                        | crate::characteristics::StaticReplacementAction::NoteStatOnZoneChange { .. }
                        | crate::characteristics::StaticReplacementAction::ExileSearchedCards { .. }
                        | crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(_)
                        | crate::characteristics::StaticReplacementAction::PutCountersInstead { .. } => {}
                                        crate::characteristics::StaticReplacementAction::InvertToLifeLoss {
                                            spell_or_ability_controller_only,
                                        } => {
                                            if is_gain
                                                && (!*spell_or_ability_controller_only
                                                    || spell_or_ability_controller == Some(player))
                                            {
                                                lose_instead = true;
                                            }
                                        }
                                        crate::characteristics::StaticReplacementAction::Skip => {
                                            skip_event = true;
                                        }
                                        crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                            optional,
                                            body,
                                        } => {
                                            let key = (active.source_object, *id);
                                            if !self.active_event_replacements.contains(&key)
                                                && !declined.contains(&key)
                                            {
                                                let rep = super::event_replacement::EventBodyReplacement {
                                                    source: active.source_object,
                                                    ability: *id,
                                                    controller: active.controller,
                                                    affected_player: player,
                                                    optional: *optional,
                                                    body: (**body).clone(),
                                                };
                                                if *optional {
                                                    if outcome.optional.is_none() {
                                                        outcome.optional = Some((
                                                            player,
                                                            original_adjustment.clone(),
                                                            rep,
                                                        ));
                                                        skip_event = true;
                                                    }
                                                } else {
                                                    outcome.mandatory.push(rep);
                                                    skip_event = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            for source in current
                .objects
                .values()
                .filter(|perm| perm.zone == ObjectZone::Battlefield)
            {
                let Some(source_ctrl) = source.controller else {
                    continue;
                };
                for ability in source
                    .printed_text
                    .continuous
                    .iter()
                    .chain(&source.printed_text.additional_battlefield_abilities)
                {
                    let active = source.abilities.continuous == Some(ability.id())
                        || source
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if !active {
                        continue;
                    }
                    match ability {
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::ModifyLifeGain {
                                    player: relation,
                                    add,
                                    multiply,
                                    lose_instead: invert,
                                },
                            ..
                        } if is_gain => {
                            let applies = match relation {
                                crate::program::PlayerRelation::Controller => player == source_ctrl,
                                crate::program::PlayerRelation::Opponent => {
                                    self.opponents_of(source_ctrl)?.contains(&player)
                                }
                                crate::program::PlayerRelation::AnyParticipant => {
                                    self.seats_within_range_of_influence(source_ctrl, player)
                                }
                            };
                            if applies {
                                if *multiply == 0 {
                                    skip_event = true;
                                } else {
                                    total_add = total_add.saturating_add(i64::from(*add));
                                    if *multiply > 1 {
                                        factors.push(*multiply);
                                    }
                                    if *invert {
                                        lose_instead = true;
                                    }
                                }
                            }
                        }
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::ConditionalModifyLifeGain {
                                    condition,
                                    player: relation,
                                    add,
                                    multiply,
                                },
                            ..
                        } if is_gain => {
                            let applies = match relation {
                                crate::program::PlayerRelation::Controller => player == source_ctrl,
                                crate::program::PlayerRelation::Opponent => {
                                    self.opponents_of(source_ctrl)?.contains(&player)
                                }
                                crate::program::PlayerRelation::AnyParticipant => {
                                    self.seats_within_range_of_influence(source_ctrl, player)
                                }
                            };
                            if applies {
                                let ctx = crate::characteristics::WorldEvalCtx {
                                    active_player: self.window.active_player(),
                                    step: self.current_step,
                                    participants: self.window.participants(),
                                    life: Some(&self.life),
                                    combat: self.combat.as_ref(),
                                    cards: self.window.cards(),
                                    programs: &self.programs,
                                    state: &self.characteristics,
                                    objects: &current.objects,
                                    source: source.object,
                                    controller: source_ctrl,
                                    name_rules: &self.name_rules,
                                    trigger_subject: None,
                                    related_player: None,
                                    defending_player: None,
                                    mana: Some(&self.mana),
                                };
                                if crate::characteristics::eval_world_condition(&ctx, condition) {
                                    total_add = total_add.saturating_add(i64::from(*add));
                                    if *multiply > 1 {
                                        factors.push(*multiply);
                                    }
                                }
                            }
                        }
                        crate::characteristics::StaticContinuousAbility::EventReplacement {
                            id,
                            event,
                            condition,
                            action,
                        } => {
                            let rel_opt = match event {
                                crate::characteristics::ReplaceableEvent::LifeGain {
                                    player: rel,
                                } if is_gain => Some(rel),
                                crate::characteristics::ReplaceableEvent::LifeLoss {
                                    player: rel,
                                } if is_loss => Some(rel),
                                _ => None,
                            };
                            if let Some(relation) = rel_opt {
                                let applies = self.life_replacement_applies_to(
                                    current,
                                    *relation,
                                    Some(source.object),
                                    source_ctrl,
                                    None,
                                    None,
                                    player,
                                )?;
                                let ctx = crate::characteristics::WorldEvalCtx {
                                    active_player: self.window.active_player(),
                                    step: self.current_step,
                                    participants: self.window.participants(),
                                    life: Some(&self.life),
                                    combat: self.combat.as_ref(),
                                    cards: self.window.cards(),
                                    programs: &self.programs,
                                    state: &self.characteristics,
                                    objects: &current.objects,
                                    source: source.object,
                                    controller: source_ctrl,
                                    name_rules: &self.name_rules,
                                    trigger_subject: None,
                                    related_player: Some(player),
                                    defending_player: None,
                                    mana: Some(&self.mana),
                                };
                                let cond_ok = condition.as_deref().is_none_or(|cond| {
                                    self.eval_static_source_condition_at(
                                        current,
                                        cond,
                                        Some(source.object),
                                        source_ctrl,
                                        Some(player),
                                    )
                                });
                                if applies && cond_ok {
                                    match action {
                                        crate::characteristics::StaticReplacementAction::ModifyAmount {
                                            add,
                                            multiply,
                                        } => {
                                            let val = crate::characteristics::eval_world_value_expr(
                                                &ctx, add,
                                            );
                                            if val.is_positive()
                                                && let Some(u) = val.to_usize()
                                            {
                                                total_add = total_add.saturating_add(
                                                    i64::try_from(u).unwrap_or(i64::MAX),
                                                );
                                            }
                                            if *multiply > 1 {
                                                factors.push(*multiply);
                                            }
                                        }
                                        crate::characteristics::StaticReplacementAction::ReplaceTokensWith { .. }
                                        | crate::characteristics::StaticReplacementAction::ReplaceTokensWithCopyOf { .. }
                                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreLowest
                                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreHighest
                                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreChosen
                        | crate::characteristics::StaticReplacementAction::PlaneswalkLookReorder { .. }
                        | crate::characteristics::StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                        | crate::characteristics::StaticReplacementAction::ModifyDieRollResult { .. }
                        | crate::characteristics::StaticReplacementAction::RerollDieResult { .. }
                        | crate::characteristics::StaticReplacementAction::RollMultipleDiceTakeTotal {
                            ..
                        }
                                        | crate::characteristics::StaticReplacementAction::EnterUnderRuleController
                                        | crate::characteristics::StaticReplacementAction::EnterThenSacrificeExcess { .. }
                                        | crate::characteristics::StaticReplacementAction::RemoveAllMarkedDamage
                                        | crate::characteristics::StaticReplacementAction::ExileAndPlayWithoutPaying
                                        | crate::characteristics::StaticReplacementAction::FlipTwoCoinsIgnoreOne
                                        | crate::characteristics::StaticReplacementAction::ForceCoinFlipWin { .. }
                        | crate::characteristics::StaticReplacementAction::CapPerTurn { .. }
                        | crate::characteristics::StaticReplacementAction::ExileTopInstead
                        | crate::characteristics::StaticReplacementAction::SearchTopN(_)
                        | crate::characteristics::StaticReplacementAction::ControlSearch
                        | crate::characteristics::StaticReplacementAction::NoteStatOnZoneChange { .. }
                        | crate::characteristics::StaticReplacementAction::ExileSearchedCards { .. }
                        | crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(_)
                        | crate::characteristics::StaticReplacementAction::PutCountersInstead { .. } => {}
                                        crate::characteristics::StaticReplacementAction::InvertToLifeLoss {
                                            spell_or_ability_controller_only,
                                        } => {
                                            if is_gain
                                                && (!*spell_or_ability_controller_only
                                                    || spell_or_ability_controller == Some(player))
                                            {
                                                lose_instead = true;
                                            }
                                        }
                                        crate::characteristics::StaticReplacementAction::Skip => {
                                            skip_event = true;
                                        }
                                        crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                            optional,
                                            body,
                                        } => {
                                            let key = (Some(source.object), *id);
                                            if !self.active_event_replacements.contains(&key)
                                                && !declined.contains(&key)
                                            {
                                                let rep = super::event_replacement::EventBodyReplacement {
                                                    source: Some(source.object),
                                                    ability: *id,
                                                    controller: source_ctrl,
                                                    affected_player: player,
                                                    optional: *optional,
                                                    body: (**body).clone(),
                                                };
                                                if *optional {
                                                    if outcome.optional.is_none() {
                                                        outcome.optional = Some((
                                                            player,
                                                            original_adjustment.clone(),
                                                            rep,
                                                        ));
                                                        skip_event = true;
                                                    }
                                                } else {
                                                    outcome.mandatory.push(rep);
                                                    skip_event = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if skip_event {
                *amount = 0.into();
                continue;
            }
            if total_add != 0 {
                *amount = amount.plus(&RulesInteger::from(total_add)).max(0.into());
            }
            let double_doublers = self.count_double_doubling_effects(current);
            for factor in factors {
                let eff = Self::adjust_doubling_factor(usize::from(factor), double_doublers);
                *amount = amount.times(&RulesInteger::from(i64::try_from(eff).unwrap_or(i64::MAX)));
            }
            if is_gain && lose_instead {
                *adjustment = LifeAdjustment::Lose(amount.clone());
            }
        }
        let mut replaced_zero_players = BTreeSet::new();
        for (&player, adjustment) in adjustments.iter() {
            let reduces_to_zero = match adjustment {
                LifeAdjustment::Lose(a) if a.is_positive() => self
                    .life
                    .get(player)
                    .is_some_and(|cur| cur.minus(a) <= 0.into()),
                LifeAdjustment::Set(target) => {
                    *target <= 0.into() && self.life.get(player).is_some_and(|cur| target < cur)
                }
                _ => false,
            };
            if reduces_to_zero
                && let Some(rep) = self.find_life_to_zero_replacement(current, player, declined)?
            {
                if rep.optional {
                    if outcome.optional.is_none() {
                        outcome.optional = Some((player, adjustment.clone(), rep));
                        replaced_zero_players.insert(player);
                    }
                } else {
                    outcome.mandatory.push(rep);
                    replaced_zero_players.insert(player);
                }
            }
        }
        let mut suppressed_set_players = BTreeSet::new();
        for (&player, adjustment) in adjustments.iter_mut() {
            if let Some(max_life) = self.player_maximum_life_total(current, player)? {
                match adjustment {
                    LifeAdjustment::Gain(amount) if amount.is_positive() => {
                        if let Some(cur) = self.life.get(player) {
                            if *cur >= max_life {
                                *amount = 0.into();
                            } else {
                                let room = max_life.minus(cur);
                                if *amount > room {
                                    *amount = room;
                                }
                            }
                        }
                    }
                    LifeAdjustment::Set(target) => {
                        if let Some(cur) = self.life.get(player)
                            && *target > *cur
                        {
                            if *cur >= max_life {
                                suppressed_set_players.insert(player);
                            } else if *target > max_life {
                                *target = max_life;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        adjustments.retain(|player, adjustment| {
            !replaced_zero_players.contains(player)
                && !suppressed_set_players.contains(player)
                && match adjustment {
                    LifeAdjustment::Gain(a) | LifeAdjustment::Lose(a) => a.is_positive(),
                    LifeAdjustment::Set(_) => true,
                }
        });
        Ok(outcome)
    }

    /// Return the strictest active `StaticModifierRule::MaximumLifeTotal` cap for `player`, if any.
    pub(super) fn player_maximum_life_total(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        player: SeatId,
    ) -> Result<Option<RulesInteger>, EffectError> {
        let mut cap: Option<RulesInteger> = None;
        let mut apply_rule = |relation: crate::program::PlayerRelation,
                              source_ctrl: SeatId,
                              max: i32|
         -> Result<(), EffectError> {
            let applies = match relation {
                crate::program::PlayerRelation::Controller => player == source_ctrl,
                crate::program::PlayerRelation::Opponent => {
                    self.opponents_of(source_ctrl)?.contains(&player)
                }
                crate::program::PlayerRelation::AnyParticipant => {
                    self.seats_within_range_of_influence(source_ctrl, player)
                }
            };
            if applies {
                let candidate = RulesInteger::from(i64::from(max));
                if cap.as_ref().is_none_or(|cur| candidate < *cur) {
                    cap = Some(candidate);
                }
            }
            Ok(())
        };
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::MaximumLifeTotal {
                        player: relation,
                        max,
                    },
                ..
            }) = self.active_temporary_static(active, current)
            {
                apply_rule(*relation, active.controller, *max)?;
            }
        }
        for (source_ctrl, ability) in &current.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::MaximumLifeTotal {
                        player: relation,
                        max,
                    },
                ..
            } = ability
            {
                apply_rule(*relation, *source_ctrl, *max)?;
            }
        }
        for source in current
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            for ability in source.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::MaximumLifeTotal {
                            player: relation,
                            max,
                        },
                    ..
                } = ability
                {
                    apply_rule(*relation, source_ctrl, *max)?;
                }
            }
        }
        Ok(cap)
    }

    /// Each opponent loses life simultaneously. The controller gains the total actually lost.
    pub(super) fn drain_opponents(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        controller: SeatId,
        amount: &RulesInteger,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        let cant_change = self.life_total_cant_change_players(&before.view().evaluated);
        let cant_lose = self.life_loss_prohibitions();
        let losses: BTreeMap<SeatId, LifeAdjustment> = self
            .opponents_of(controller)?
            .into_iter()
            .filter(|player| !cant_change.contains(player) && !cant_lose.contains(player))
            .map(|player| (player, LifeAdjustment::Lose(amount.clone())))
            .collect();
        if losses.is_empty() {
            return Ok(());
        }
        let changed = self
            .life
            .apply_adjustments(&losses)
            .map_err(|_| EffectError::InconsistentProgram)?;
        let gained = changed
            .iter()
            .filter(|change| change.kind == crate::life::LifeChangeKind::Loss)
            .fold(RulesInteger::from(0), |total, change| {
                total.plus(&change.amount)
            });
        if !changed.is_empty() {
            self.emit_from(
                EventCause::Instruction { entry, instruction },
                &before,
                None,
                append,
                |_, _, _| {
                    Ok(changed
                        .into_iter()
                        .map(RulesOccurrence::LifeChanged)
                        .collect())
                },
            )?;
        }
        if gained.is_positive() {
            self.adjust_life_at_cut(
                entry,
                instruction,
                controller,
                &LifeAdjustment::Gain(gained),
                append,
            )?;
        }
        Ok(())
    }

    /// Whether an active `ReplaceableEvent::PayLife` + `StaticReplacementAction::ExileTopInstead`
    /// replacement applies to `player` paying `amount` life (CR 119.4 / 614.1a, e.g. Ashiok,
    /// Wicked Manipulator), requiring `player`'s library to have at least `amount` cards.
    pub(super) fn pay_life_exile_top_active(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        amount: &RulesInteger,
    ) -> bool {
        let Some(needed) = amount.to_usize() else {
            return false;
        };
        if needed == 0 || self.window.cards().library(player).len() < needed {
            return false;
        }
        let matches_rule = |src: Option<ObjectId>,
                            ctrl: SeatId,
                            ab: &crate::characteristics::StaticContinuousAbility|
         -> bool {
            let crate::characteristics::StaticContinuousAbility::EventReplacement {
                event: crate::characteristics::ReplaceableEvent::PayLife { player: rel },
                condition,
                action: crate::characteristics::StaticReplacementAction::ExileTopInstead,
                ..
            } = ab
            else {
                return false;
            };
            let player_ok = self.affected_players_matches(rel, ctrl, src, player);
            if !player_ok {
                return false;
            }
            condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(evaluated, cond, src, ctrl, Some(player))
            })
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller
                && perm
                    .active_battlefield_rules()
                    .any(|ab| matches_rule(Some(perm.object), ctrl, ab))
            {
                return true;
            }
        }
        for active in &self.temporary_rules {
            if !active.consumed
                && let Some(ab) = self.active_temporary_static(active, evaluated)
                && matches_rule(active.source_object, active.controller, ab)
            {
                return true;
            }
        }
        false
    }

    /// Whether `player` can currently pay `amount` life (CR 119.4 / 119.8).
    /// Replacement effects such as Ashiok, Wicked Manipulator do not allow paying
    /// more life than the player's life total or paying while life loss / life-total
    /// change is prohibited.
    pub(super) fn can_pay_life_at(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        amount: &RulesInteger,
    ) -> bool {
        if !amount.is_positive() {
            return true;
        }
        if !self.window.participants().contains(&player) {
            return false;
        }
        if self
            .life_total_cant_change_players(evaluated)
            .contains(&player)
            || self.life_loss_prohibitions().contains(&player)
        {
            return false;
        }
        self.life.get(player).is_some_and(|total| total >= amount)
    }

    pub(super) fn pay_life_at_cut(
        &mut self,
        player: SeatId,
        amount: RulesInteger,
        cause: EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if amount == 0.into() {
            return Ok(());
        }
        if !amount.is_positive() || !self.window.participants().contains(&player) {
            return Err(EffectError::InvalidCastResource);
        }
        let before = self.rules_snapshot(turn)?;
        let prohibited_by_cost_scope = match cause {
            EventCause::ActivatedAbilityCost { .. } | EventCause::CastLifePayment { .. } => {
                before.view().evaluated.life_and_creature_costs_prohibited()
            }
            EventCause::ManaAbilityCost { .. } => {
                before.view().evaluated.mana_ability_life_costs_prohibited()
            }
            _ => false,
        };
        if prohibited_by_cost_scope {
            return Err(EffectError::InvalidCastResource);
        }
        if self.life.get(player).is_none_or(|total| total < &amount)
            || self
                .life_total_cant_change_players(&before.view().evaluated)
                .contains(&player)
            || self.life_loss_prohibitions().contains(&player)
        {
            return Err(EffectError::InvalidCastResource);
        }
        if self.pay_life_exile_top_active(&before.view().evaluated, player, &amount)
            && let Some(needed) = amount.to_usize()
        {
            let top_ids: Vec<ObjectId> = self
                .window
                .cards()
                .library(player)
                .iter()
                .take(needed)
                .copied()
                .collect();
            if top_ids.len() == needed {
                let (next_window, movements) =
                    self.window.exile_library_cards_for_replacement(&top_ids)?;
                self.window = next_window;
                return self.emit_from(cause, &before, turn, append, |old, new, controllers| {
                    let mut occs = Vec::with_capacity(movements.len());
                    for movement in &movements {
                        occs.push(zone_occurrence_at(
                            old,
                            new,
                            movement,
                            crate::occurrence::ZoneReason::ExiledByEffect,
                            controllers,
                        )?);
                    }
                    Ok(occs)
                });
            }
        }
        let mut adjustments = BTreeMap::from([(player, LifeAdjustment::Lose(amount))]);
        let source_controller = match &cause {
            EventCause::Instruction { entry, .. } => self
                .window
                .resolving()
                .filter(|e| e.id() == *entry)
                .map(crate::stack_window::StackEntry::controller)
                .or_else(|| {
                    self.window
                        .entries()
                        .iter()
                        .find(|e| e.id() == *entry)
                        .map(crate::stack_window::StackEntry::controller)
                }),
            _ => Some(player),
        };
        let outcome = self.restrict_life_gains(
            &before.view().evaluated,
            &mut adjustments,
            &BTreeSet::new(),
            source_controller,
        )?;
        let pending_opt = if let Some((opt_player, opt_adj, candidate)) = outcome.optional {
            if let EventCause::Instruction { entry, instruction } = cause
                && self.pending_work.is_some()
                && self.pending_life_replacement.is_none()
            {
                Some((entry, instruction, opt_player, opt_adj, candidate))
            } else {
                adjustments.insert(opt_player, opt_adj);
                None
            }
        } else {
            None
        };
        let changes = self
            .life
            .apply_adjustments(&adjustments)
            .map_err(|_| EffectError::InconsistentProgram)?;
        if !changes.is_empty() {
            self.emit_from(cause.clone(), &before, turn, append, |_, _, _| {
                Ok(changes
                    .into_iter()
                    .map(RulesOccurrence::LifeChanged)
                    .collect())
            })?;
        }
        for rep in outcome.mandatory {
            self.execute_inline_replacement_body(&rep, cause.clone(), append)?;
        }
        if let Some((entry, instruction, opt_player, opt_adj, candidate)) = pending_opt {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause: EventCause::Instruction { entry, instruction },
                    player: opt_player,
                    adjustment: opt_adj,
                    candidate,
                    remaining: BTreeMap::new(),
                    declined: BTreeSet::new(),
                    entry_object: None,
                }));
        }
        Ok(())
    }

    /// Resolve life gain belonging to a mana ability, with no fabricated stack entry.
    pub(super) fn gain_life_from_mana(
        &mut self,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        player: SeatId,
        amount: &RulesInteger,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        let mut adjustments = BTreeMap::from([(player, LifeAdjustment::Gain(amount.clone()))]);
        let source_controller = before
            .view()
            .evaluated
            .get(source)
            .and_then(|o| o.controller);
        let outcome = self.restrict_life_gains(
            &before.view().evaluated,
            &mut adjustments,
            &BTreeSet::new(),
            source_controller,
        )?;
        if let Some((opt_player, opt_adj, _)) = outcome.optional {
            adjustments.insert(opt_player, opt_adj);
        }
        let changes = self
            .life
            .apply_adjustments(&adjustments)
            .map_err(|_| EffectError::InconsistentProgram)?;
        if !changes.is_empty() {
            self.emit_from(
                EventCause::ManaAbilityActivated { source, ability },
                &before,
                None,
                append,
                |_, _, _| {
                    Ok(changes
                        .into_iter()
                        .map(RulesOccurrence::LifeChanged)
                        .collect())
                },
            )?;
        }
        for rep in outcome.mandatory {
            self.execute_inline_replacement_body(
                &rep,
                EventCause::ManaAbilityActivated { source, ability },
                append,
            )?;
        }
        Ok(())
    }
    pub(super) fn adjust_life_at_cut(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        player: SeatId,
        adjustment: &LifeAdjustment,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.adjust_players_at_cut(
            entry,
            instruction,
            BTreeMap::from([(player, adjustment.clone())]),
            append,
        )
    }

    pub(super) fn adjust_players_at_cut(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        adjustments: BTreeMap<SeatId, LifeAdjustment>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.adjust_players_at_cut_with_declined(
            entry,
            instruction,
            adjustments,
            BTreeSet::new(),
            append,
        )
    }

    pub(super) fn adjust_players_at_cut_with_declined(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        mut adjustments: BTreeMap<SeatId, LifeAdjustment>,
        declined: BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        adjustments.retain(|player, _| self.window.participants().contains(player));
        if adjustments.is_empty() {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let source_controller = self
            .window
            .resolving()
            .filter(|e| e.id() == entry)
            .map(crate::stack_window::StackEntry::controller)
            .or_else(|| {
                self.window
                    .entries()
                    .iter()
                    .find(|e| e.id() == entry)
                    .map(crate::stack_window::StackEntry::controller)
            });
        let outcome = self.restrict_life_gains(
            &before.view().evaluated,
            &mut adjustments,
            &declined,
            source_controller,
        )?;
        let pending_opt = if let Some((opt_player, opt_adj, candidate)) = outcome.optional {
            if self.pending_work.is_some() && self.pending_life_replacement.is_none() {
                Some((opt_player, opt_adj, candidate))
            } else {
                adjustments.insert(opt_player, opt_adj);
                None
            }
        } else {
            None
        };
        let changes = self
            .life
            .apply_adjustments(&adjustments)
            .map_err(|_| EffectError::InconsistentProgram)?;
        if !changes.is_empty() {
            self.emit_from(
                EventCause::Instruction { entry, instruction },
                &before,
                None,
                append,
                |_, _, _| {
                    Ok(changes
                        .into_iter()
                        .map(RulesOccurrence::LifeChanged)
                        .collect())
                },
            )?;
        }
        for rep in outcome.mandatory {
            self.execute_inline_replacement_body(
                &rep,
                EventCause::Instruction { entry, instruction },
                append,
            )?;
        }
        if let Some((opt_player, opt_adj, candidate)) = pending_opt {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause: EventCause::Instruction { entry, instruction },
                    player: opt_player,
                    adjustment: opt_adj,
                    candidate,
                    remaining: BTreeMap::new(),
                    declined,
                    entry_object: None,
                }));
        }
        Ok(())
    }

    pub(super) fn adjust_players_with_cause_and_declined(
        &mut self,
        cause: EventCause,
        mut adjustments: BTreeMap<SeatId, LifeAdjustment>,
        declined: BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        adjustments.retain(|player, _| self.window.participants().contains(player));
        if adjustments.is_empty() {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let source_controller = adjustments.keys().next().copied();
        let outcome = self.restrict_life_gains(
            &before.view().evaluated,
            &mut adjustments,
            &declined,
            source_controller,
        )?;
        let pending_opt = if let Some((opt_player, opt_adj, candidate)) = outcome.optional {
            if self.pending_life_replacement.is_none() {
                Some((opt_player, opt_adj, candidate))
            } else {
                adjustments.insert(opt_player, opt_adj);
                None
            }
        } else {
            None
        };
        let changes = self
            .life
            .apply_adjustments(&adjustments)
            .map_err(|_| EffectError::InconsistentProgram)?;
        if !changes.is_empty() {
            self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                Ok(changes
                    .into_iter()
                    .map(RulesOccurrence::LifeChanged)
                    .collect())
            })?;
        }
        for rep in outcome.mandatory {
            self.execute_inline_replacement_body(&rep, cause.clone(), append)?;
        }
        if let Some((opt_player, opt_adj, candidate)) = pending_opt {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause,
                    player: opt_player,
                    adjustment: opt_adj,
                    candidate,
                    remaining: BTreeMap::new(),
                    declined,
                    entry_object: None,
                }));
        }
        Ok(())
    }

    /// Pay an exact half-unit life cost (`1` = `½` life), enforcing life-cost prohibitions,
    /// life-total-can't-change, life-loss prohibitions, and emitting `RulesOccurrence::LifeChanged`.
    pub(super) fn pay_half_life_at_cut(
        &mut self,
        player: SeatId,
        halves: RulesInteger,
        cause: EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !halves.is_positive() {
            return Ok(());
        }
        if !self.window.participants().contains(&player) {
            return Err(EffectError::InvalidCastResource);
        }
        let before = self.rules_snapshot(turn)?;
        let prohibited_by_cost_scope = match cause {
            EventCause::ActivatedAbilityCost { .. } | EventCause::CastLifePayment { .. } => {
                before.view().evaluated.life_and_creature_costs_prohibited()
            }
            EventCause::ManaAbilityCost { .. } => {
                before.view().evaluated.mana_ability_life_costs_prohibited()
            }
            _ => false,
        };
        if prohibited_by_cost_scope {
            return Err(EffectError::InvalidCastResource);
        }
        if self
            .life_total_cant_change_players(&before.view().evaluated)
            .contains(&player)
            || self.life_loss_prohibitions().contains(&player)
        {
            return Err(EffectError::InvalidCastResource);
        }
        let cur_whole = self
            .life
            .get(player)
            .cloned()
            .ok_or(EffectError::InvalidCastResource)?;
        let cur_halves = cur_whole
            .times(&2.into())
            .plus(&i64::from(self.life.half_life(player)).into());
        if cur_halves < halves {
            return Err(EffectError::InvalidCastResource);
        }
        let delta = RulesInteger::from(0).minus(&halves);
        self.life.adjust_half_units(player, &delta);
        let after_whole = self
            .life
            .get(player)
            .cloned()
            .unwrap_or_else(|| cur_whole.clone());
        let whole_loss = cur_whole.minus(&after_whole).max(0.into());
        let change = crate::life::LifeChange {
            player,
            kind: crate::life::LifeChangeKind::Loss,
            lifelink: None,
            amount: whole_loss,
            before: cur_whole,
            after: after_whole,
        };
        self.emit_from(cause, &before, turn, append, |_, _, _| {
            Ok(vec![RulesOccurrence::LifeChanged(change)])
        })
    }

    /// Gain or lose exact half-unit life (`1` = `½` life) for `seats`, enforcing life-gain/loss
    /// restrictions and replacements via `restrict_life_gains`, updating turn trackers, and
    /// emitting `RulesOccurrence::LifeChanged` so life triggers fire faithfully.
    pub(super) fn adjust_players_half_units_at_cut(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        seats: &[SeatId],
        halves: &RulesInteger,
        is_gain: bool,
        append: &mut RulesJournal,
    ) -> Result<RulesInteger, EffectError> {
        if !halves.is_positive() {
            return Ok(0.into());
        }
        let active_seats: Vec<SeatId> = seats
            .iter()
            .copied()
            .filter(|p| self.window.participants().contains(p))
            .collect();
        if active_seats.is_empty() {
            return Ok(0.into());
        }
        let before = self.rules_snapshot(None)?;
        let source_controller = self
            .window
            .resolving()
            .filter(|e| e.id() == entry)
            .map(crate::stack_window::StackEntry::controller)
            .or_else(|| {
                self.window
                    .entries()
                    .iter()
                    .find(|e| e.id() == entry)
                    .map(crate::stack_window::StackEntry::controller)
            });
        let (probe_whole, _) = halves.div_rem_euclid_two();
        let probe_amt = if probe_whole.is_positive() {
            probe_whole
        } else {
            1.into()
        };
        let mut probe_adjustments: BTreeMap<SeatId, LifeAdjustment> = active_seats
            .iter()
            .copied()
            .map(|p| {
                let adj = if is_gain {
                    LifeAdjustment::Gain(probe_amt.clone())
                } else {
                    LifeAdjustment::Lose(probe_amt.clone())
                };
                (p, adj)
            })
            .collect();
        let outcome = self.restrict_life_gains(
            &before.view().evaluated,
            &mut probe_adjustments,
            &BTreeSet::new(),
            source_controller,
        )?;
        if let Some((opt_player, opt_adj, _)) = outcome.optional {
            probe_adjustments.insert(opt_player, opt_adj);
        }
        let mut changes = Vec::new();
        let mut affected_count: usize = 0;
        for (p, survived_adj) in probe_adjustments {
            let signed_halves = match survived_adj {
                LifeAdjustment::Gain(_) => halves.clone(),
                LifeAdjustment::Lose(_) => RulesInteger::from(0).minus(halves),
                LifeAdjustment::Set(_) => continue,
            };
            let Some(cur_whole) = self.life.get(p).cloned() else {
                continue;
            };
            self.life.adjust_half_units(p, &signed_halves);
            let after_whole = self
                .life
                .get(p)
                .cloned()
                .unwrap_or_else(|| cur_whole.clone());
            affected_count += 1;
            let (kind, amount) = if signed_halves.is_positive() {
                (
                    crate::life::LifeChangeKind::Gain,
                    after_whole.minus(&cur_whole).max(0.into()),
                )
            } else {
                (
                    crate::life::LifeChangeKind::Loss,
                    cur_whole.minus(&after_whole).max(0.into()),
                )
            };
            changes.push(crate::life::LifeChange {
                player: p,
                kind,
                lifelink: None,
                amount,
                before: cur_whole,
                after: after_whole,
            });
        }
        if !changes.is_empty() {
            self.emit_from(
                EventCause::Instruction { entry, instruction },
                &before,
                None,
                append,
                |_, _, _| {
                    Ok(changes
                        .into_iter()
                        .map(RulesOccurrence::LifeChanged)
                        .collect())
                },
            )?;
        }
        for rep in outcome.mandatory {
            self.execute_inline_replacement_body(
                &rep,
                EventCause::Instruction { entry, instruction },
                append,
            )?;
        }
        Ok(halves.times(&RulesInteger::from_usize(affected_count)))
    }
}
