use super::*;
use crate::{
    life::LifeAdjustment,
    occurrence::{EventCause, RulesOccurrence},
};

#[derive(Debug, Clone)]
enum LifeReplacementKind {
    Skip,
    Modify {
        add: i64,
        multiply: u8,
        lose_instead: bool,
    },
    InvertToLifeLoss,
    ReplaceWithBody {
        optional: bool,
        rep: Box<super::event_replacement::EventBodyReplacement>,
    },
}

#[derive(Debug, Clone)]
struct ApplicableLifeReplacement {
    key: (Option<ObjectId>, crate::characteristics::StaticAbilityId),
    label: String,
    kind: LifeReplacementKind,
}

impl EffectWindow {
    /// CR 810.9g–h: Under shared team life totals (2HG/3HG), any restriction saying a player can't
    /// gain life, can't lose life, or their life total can't change applies to their entire team.
    fn expand_shared_life_team(&self, mut seats: BTreeSet<SeatId>) -> BTreeSet<SeatId> {
        let uses_shared_life = !self.seat_teams.is_empty()
            && match self.table_variant {
                crate::variants::TableVariant::TwoHeadedGiant
                | crate::variants::TableVariant::ThreeHeadedGiant => true,
                crate::variants::TableVariant::Archenemy => self
                    .archenemy
                    .as_ref()
                    .is_some_and(crate::variants::ArchenemyState::shared_life),
                _ => false,
            };
        if uses_shared_life {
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
    fn life_replacement_source_label(
        current: &crate::characteristics::EvaluatedCharacteristics,
        source: Option<ObjectId>,
    ) -> String {
        source
            .and_then(|id| current.get(id))
            .and_then(|o| o.current_names.iter().next())
            .map(|n| n.as_str().to_owned())
            .unwrap_or_else(|| "Life replacement".to_owned())
    }

    fn collect_life_replacements_for_player(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        player: SeatId,
        is_gain: bool,
        is_loss: bool,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        spell_or_ability_controller: Option<SeatId>,
    ) -> Result<Vec<ApplicableLifeReplacement>, EffectError> {
        let mut out = Vec::new();
        for active in &self.temporary_rules {
            let Some(ability) = self.active_temporary_static(active, current) else {
                continue;
            };
            match ability {
                crate::characteristics::StaticContinuousAbility::Modifier {
                    id,
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyLifeGain {
                            player: relation,
                            add,
                            multiply,
                            lose_instead: invert,
                        },
                    ..
                } if is_gain => {
                    let key = (active.source_object, *id);
                    if declined.contains(&key) {
                        continue;
                    }
                    let applies = match relation {
                        crate::program::PlayerRelation::Controller => player == active.controller,
                        crate::program::PlayerRelation::Opponent => {
                            self.opponents_of(active.controller)?.contains(&player)
                        }
                        crate::program::PlayerRelation::OtherPlayer => player != active.controller,
                        crate::program::PlayerRelation::AnyParticipant => {
                            self.seats_within_range_of_influence(active.controller, player)
                        }
                    };
                    if applies {
                        let label =
                            Self::life_replacement_source_label(current, active.source_object);
                        let kind = if *multiply == 0 {
                            LifeReplacementKind::Skip
                        } else if *invert && *add == 0 && *multiply <= 1 {
                            LifeReplacementKind::InvertToLifeLoss
                        } else {
                            LifeReplacementKind::Modify {
                                add: i64::from(*add),
                                multiply: *multiply,
                                lose_instead: *invert,
                            }
                        };
                        out.push(ApplicableLifeReplacement { key, label, kind });
                    }
                }
                crate::characteristics::StaticContinuousAbility::EventReplacement {
                    id,
                    event,
                    condition,
                    action,
                } => {
                    let rel_opt = match event {
                        crate::characteristics::ReplaceableEvent::LifeGain { player: rel }
                            if is_gain =>
                        {
                            Some(rel)
                        }
                        crate::characteristics::ReplaceableEvent::LifeLoss { player: rel }
                            if is_loss =>
                        {
                            Some(rel)
                        }
                        _ => None,
                    };
                    let key = (active.source_object, *id);
                    if declined.contains(&key) || self.active_event_replacements.contains(&key) {
                        continue;
                    }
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
                            let label =
                                Self::life_replacement_source_label(current, active.source_object);
                            match action {
                                crate::characteristics::StaticReplacementAction::ModifyAmount {
                                    add,
                                    multiply,
                                } => {
                                    let add_i64 = if let crate::program::ValueExpr::Literal(v) =
                                        add.as_ref()
                                        && let Some(u) = v.to_usize()
                                    {
                                        i64::try_from(u).unwrap_or(i64::MAX)
                                    } else {
                                        0
                                    };
                                    if add_i64 != 0 || *multiply > 1 {
                                        out.push(ApplicableLifeReplacement {
                                            key,
                                            label,
                                            kind: LifeReplacementKind::Modify {
                                                add: add_i64,
                                                multiply: *multiply,
                                                lose_instead: false,
                                            },
                                        });
                                    }
                                }
                                crate::characteristics::StaticReplacementAction::InvertToLifeLoss {
                                    spell_or_ability_controller_only,
                                } if is_gain
                                    && (!*spell_or_ability_controller_only
                                        || spell_or_ability_controller == Some(player)) =>
                                {
                                    out.push(ApplicableLifeReplacement {
                                        key,
                                        label,
                                        kind: LifeReplacementKind::InvertToLifeLoss,
                                    });
                                }
                                crate::characteristics::StaticReplacementAction::Skip => {
                                    out.push(ApplicableLifeReplacement {
                                        key,
                                        label,
                                        kind: LifeReplacementKind::Skip,
                                    });
                                }
                                crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                    optional,
                                    body,
                                } => {
                                    let rep = super::event_replacement::EventBodyReplacement {
                                        source: active.source_object,
                                        ability: *id,
                                        controller: active.controller,
                                        affected_player: player,
                                        optional: *optional,
                                        body: (**body).clone(),
                                    };
                                    out.push(ApplicableLifeReplacement {
                                        key,
                                        label,
                                        kind: LifeReplacementKind::ReplaceWithBody {
                                            optional: *optional,
                                            rep: Box::new(rep),
                                        },
                                    });
                                }
                                _ => {}
                            }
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
            let label = Self::life_replacement_source_label(current, Some(source.object));
            for ability in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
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
                        id,
                        rule:
                            crate::characteristics::StaticModifierRule::ModifyLifeGain {
                                player: relation,
                                add,
                                multiply,
                                lose_instead: invert,
                            },
                        ..
                    } if is_gain => {
                        let key = (Some(source.object), *id);
                        if declined.contains(&key) {
                            continue;
                        }
                        let applies = match relation {
                            crate::program::PlayerRelation::Controller => player == source_ctrl,
                            crate::program::PlayerRelation::Opponent => {
                                self.opponents_of(source_ctrl)?.contains(&player)
                            }
                            crate::program::PlayerRelation::OtherPlayer => player != source_ctrl,
                            crate::program::PlayerRelation::AnyParticipant => {
                                self.seats_within_range_of_influence(source_ctrl, player)
                            }
                        };
                        if applies {
                            let kind = if *multiply == 0 {
                                LifeReplacementKind::Skip
                            } else if *invert && *add == 0 && *multiply <= 1 {
                                LifeReplacementKind::InvertToLifeLoss
                            } else {
                                LifeReplacementKind::Modify {
                                    add: i64::from(*add),
                                    multiply: *multiply,
                                    lose_instead: *invert,
                                }
                            };
                            out.push(ApplicableLifeReplacement {
                                key,
                                label: label.clone(),
                                kind,
                            });
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        id,
                        rule:
                            crate::characteristics::StaticModifierRule::ConditionalModifyLifeGain {
                                condition,
                                player: relation,
                                add,
                                multiply,
                            },
                        ..
                    } if is_gain => {
                        let key = (Some(source.object), *id);
                        if declined.contains(&key) {
                            continue;
                        }
                        let applies = match relation {
                            crate::program::PlayerRelation::Controller => player == source_ctrl,
                            crate::program::PlayerRelation::Opponent => {
                                self.opponents_of(source_ctrl)?.contains(&player)
                            }
                            crate::program::PlayerRelation::OtherPlayer => player != source_ctrl,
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
                                out.push(ApplicableLifeReplacement {
                                    key,
                                    label: label.clone(),
                                    kind: LifeReplacementKind::Modify {
                                        add: i64::from(*add),
                                        multiply: *multiply,
                                        lose_instead: false,
                                    },
                                });
                            }
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::EventReplacement {
                        id,
                        event,
                        condition,
                        action,
                    } => {
                        let rel_opt =
                            match event {
                                crate::characteristics::ReplaceableEvent::LifeGain {
                                    player: rel,
                                } if is_gain => Some(rel),
                                crate::characteristics::ReplaceableEvent::LifeLoss {
                                    player: rel,
                                } if is_loss => Some(rel),
                                _ => None,
                            };
                        let key = (Some(source.object), *id);
                        if declined.contains(&key) || self.active_event_replacements.contains(&key)
                        {
                            continue;
                        }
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
                                        let add_i64 = if val.is_positive()
                                            && let Some(u) = val.to_usize()
                                        {
                                            i64::try_from(u).unwrap_or(i64::MAX)
                                        } else {
                                            0
                                        };
                                        if add_i64 != 0 || *multiply > 1 {
                                            out.push(ApplicableLifeReplacement {
                                                key,
                                                label: label.clone(),
                                                kind: LifeReplacementKind::Modify {
                                                    add: add_i64,
                                                    multiply: *multiply,
                                                    lose_instead: false,
                                                },
                                            });
                                        }
                                    }
                                    crate::characteristics::StaticReplacementAction::InvertToLifeLoss {
                                        spell_or_ability_controller_only,
                                    } if is_gain
                                        && (!*spell_or_ability_controller_only
                                            || spell_or_ability_controller == Some(player)) =>
                                    {
                                        out.push(ApplicableLifeReplacement {
                                            key,
                                            label: label.clone(),
                                            kind: LifeReplacementKind::InvertToLifeLoss,
                                        });
                                    }
                                    crate::characteristics::StaticReplacementAction::Skip => {
                                        out.push(ApplicableLifeReplacement {
                                            key,
                                            label: label.clone(),
                                            kind: LifeReplacementKind::Skip,
                                        });
                                    }
                                    crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                        optional,
                                        body,
                                    } => {
                                        let rep = super::event_replacement::EventBodyReplacement {
                                            source: Some(source.object),
                                            ability: *id,
                                            controller: source_ctrl,
                                            affected_player: player,
                                            optional: *optional,
                                            body: (**body).clone(),
                                        };
                                        out.push(ApplicableLifeReplacement {
                                            key,
                                            label: label.clone(),
                                            kind: LifeReplacementKind::ReplaceWithBody {
                                                optional: *optional,
                                                rep: Box::new(rep),
                                            },
                                        });
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    pub(super) fn apply_forced_life_replacement_choice(
        &mut self,
        work: super::event_replacement::PendingLifeReplacement,
        chosen_key: (Option<ObjectId>, crate::characteristics::StaticAbilityId),
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let current = self.evaluated_characteristics()?;
        let is_gain = matches!(work.adjustment, LifeAdjustment::Gain(_));
        let is_loss = matches!(work.adjustment, LifeAdjustment::Lose(_));
        let source_controller = Some(work.player);
        let cands = self.collect_life_replacements_for_player(
            &current,
            work.player,
            is_gain,
            is_loss,
            &work.declined,
            source_controller,
        )?;
        let Some(chosen) = cands.into_iter().find(|c| c.key == chosen_key) else {
            return Err(EffectError::IllegalTarget);
        };
        let mut remaining = work.remaining;
        let queued_events = work.queued_events;
        let mut declined = work.declined;
        let cause = work.cause;
        declined.insert(chosen_key);
        let raw_amount = match &work.adjustment {
            LifeAdjustment::Gain(a) | LifeAdjustment::Lose(a) => a.clone(),
            LifeAdjustment::Set(_) => 0.into(),
        };
        match chosen.kind {
            LifeReplacementKind::Skip => {}
            LifeReplacementKind::Modify {
                add,
                multiply,
                lose_instead,
            } => {
                let mut amt = raw_amount;
                if add != 0 {
                    amt = amt.plus(&RulesInteger::from(add)).max(0.into());
                }
                if multiply > 1 {
                    let double_doublers = self.count_double_doubling_effects(&current);
                    let eff = Self::adjust_doubling_factor(usize::from(multiply), double_doublers);
                    amt = amt.times(&RulesInteger::from(i64::try_from(eff).unwrap_or(i64::MAX)));
                }
                if amt.is_positive() {
                    let next_adj = if is_gain && lose_instead {
                        LifeAdjustment::Lose(amt)
                    } else if is_gain {
                        LifeAdjustment::Gain(amt)
                    } else {
                        LifeAdjustment::Lose(amt)
                    };
                    remaining.insert(work.player, next_adj);
                }
            }
            LifeReplacementKind::InvertToLifeLoss => {
                if raw_amount.is_positive() {
                    remaining.insert(work.player, LifeAdjustment::Lose(raw_amount));
                }
            }
            LifeReplacementKind::ReplaceWithBody { optional, rep } => {
                if optional {
                    self.pending_life_replacement =
                        Some(Box::new(super::event_replacement::PendingLifeReplacement {
                            cause,
                            player: work.player,
                            adjustment: work.adjustment,
                            event_amount: Some(raw_amount),
                            candidate: Some(*rep),
                            order_candidates: Vec::new(),
                            remaining,
                            queued_events,
                            declined,
                            entry_object: work.entry_object,
                        }));
                    return Ok(());
                }
                self.execute_inline_replacement_body_with_amount(
                    &rep,
                    Some(raw_amount),
                    cause.clone(),
                    append,
                )?;
            }
        }
        if !remaining.is_empty() {
            match cause.clone() {
                EventCause::Instruction { entry, instruction } => {
                    self.adjust_players_at_cut_with_declined(
                        entry,
                        instruction,
                        remaining,
                        declined,
                        append,
                    )?;
                }
                other_cause => {
                    self.adjust_players_with_cause_and_declined(
                        other_cause,
                        remaining,
                        declined,
                        append,
                    )?;
                }
            }
        }
        self.drain_queued_life_events(cause, queued_events, append)?;
        Ok(())
    }

    pub(super) fn drain_queued_life_events(
        &mut self,
        cause: EventCause,
        queued_events: Vec<(SeatId, LifeAdjustment)>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if queued_events.is_empty() {
            return Ok(());
        }
        if let Some(pending) = self.pending_life_replacement.as_deref_mut() {
            pending.queued_events.extend(queued_events);
            return Ok(());
        }
        let mut iter = queued_events.into_iter();
        while let Some((player, adjustment)) = iter.next() {
            let map = BTreeMap::from([(player, adjustment)]);
            match cause.clone() {
                EventCause::Instruction { entry, instruction } => {
                    self.adjust_players_at_cut_with_declined(
                        entry,
                        instruction,
                        map,
                        BTreeSet::new(),
                        append,
                    )?;
                }
                other_cause => {
                    self.adjust_players_with_cause_and_declined(
                        other_cause,
                        map,
                        BTreeSet::new(),
                        append,
                    )?;
                }
            }
            if let Some(pending) = self.pending_life_replacement.as_deref_mut() {
                pending.queued_events.extend(iter);
                break;
            }
        }
        Ok(())
    }

    pub(super) fn adjust_lifelink_life_gain(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        player: SeatId,
        raw: RulesInteger,
        spell_or_ability_controller: Option<SeatId>,
        allow_interactive: bool,
    ) -> Result<
        (
            Option<crate::life::LifeAdjustment>,
            super::event_replacement::LifeReplacementOutcome,
        ),
        EffectError,
    > {
        if !raw.is_positive() {
            return Ok((
                None,
                super::event_replacement::LifeReplacementOutcome::default(),
            ));
        }
        let mut single = BTreeMap::from([(player, crate::life::LifeAdjustment::Gain(raw))]);
        let outcome = self.restrict_life_gains_inner(
            current,
            &mut single,
            &BTreeSet::new(),
            spell_or_ability_controller,
            allow_interactive,
            false,
        )?;
        let adjusted = single.remove(&player).and_then(|adj| match adj {
            crate::life::LifeAdjustment::Gain(a) if a.is_positive() => {
                Some(crate::life::LifeAdjustment::Gain(a))
            }
            crate::life::LifeAdjustment::Lose(a)
                if a.is_positive() && !self.life_loss_prohibitions().contains(&player) =>
            {
                Some(crate::life::LifeAdjustment::Lose(a))
            }
            _ => None,
        });
        Ok((adjusted, outcome))
    }

    pub(super) fn restrict_life_gains(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        adjustments: &mut BTreeMap<SeatId, LifeAdjustment>,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        spell_or_ability_controller: Option<SeatId>,
    ) -> Result<super::event_replacement::LifeReplacementOutcome, EffectError> {
        self.restrict_life_gains_with_mode(
            current,
            adjustments,
            declined,
            spell_or_ability_controller,
            true,
        )
    }

    pub(super) fn restrict_life_gains_with_mode(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        adjustments: &mut BTreeMap<SeatId, LifeAdjustment>,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        spell_or_ability_controller: Option<SeatId>,
        allow_interactive: bool,
    ) -> Result<super::event_replacement::LifeReplacementOutcome, EffectError> {
        self.restrict_life_gains_inner(
            current,
            adjustments,
            declined,
            spell_or_ability_controller,
            allow_interactive,
            true,
        )
    }

    fn restrict_life_gains_inner(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        adjustments: &mut BTreeMap<SeatId, LifeAdjustment>,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        spell_or_ability_controller: Option<SeatId>,
        allow_interactive: bool,
        apply_max_life_cap: bool,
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
        self.life.coalesce_shared_sets(adjustments);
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
            let cands = self.collect_life_replacements_for_player(
                current,
                player,
                is_gain,
                is_loss,
                declined,
                spell_or_ability_controller,
            )?;
            if cands
                .iter()
                .any(|c| matches!(c.kind, LifeReplacementKind::Skip))
            {
                *amount = 0.into();
                continue;
            }
            // CR 616.1: When multiple non-commuting replacement effects apply to this life event,
            // the affected player chooses which one applies first, then remaining effects are
            // re-evaluated against the modified event.
            let has_add = cands
                .iter()
                .any(|c| matches!(c.kind, LifeReplacementKind::Modify { add, .. } if add != 0));
            let has_mul = cands.iter().any(
                |c| matches!(c.kind, LifeReplacementKind::Modify { multiply, .. } if multiply > 1),
            );
            let has_mod = has_add || has_mul;
            let has_invert = cands.iter().any(|c| {
                matches!(
                    c.kind,
                    LifeReplacementKind::InvertToLifeLoss
                        | LifeReplacementKind::Modify {
                            lose_instead: true,
                            ..
                        }
                )
            });
            let body_cands: Vec<&super::event_replacement::EventBodyReplacement> = cands
                .iter()
                .filter_map(|c| match &c.kind {
                    LifeReplacementKind::ReplaceWithBody { rep, .. }
                        if allow_interactive || !rep.optional =>
                    {
                        Some(rep.as_ref())
                    }
                    _ => None,
                })
                .collect();
            let has_distinct_bodies = body_cands.len() >= 2
                && body_cands
                    .iter()
                    .skip(1)
                    .any(|b| b.optional != body_cands[0].optional || b.body != body_cands[0].body);
            let needs_order_choice = (has_add && has_mul)
                || (has_mod && (has_invert || !body_cands.is_empty()))
                || (has_invert && !body_cands.is_empty())
                || has_distinct_bodies;
            if allow_interactive && needs_order_choice && outcome.order_choice.is_none() {
                let order_candidates: Vec<super::event_replacement::LifeReplacementOrderCandidate> =
                    cands
                        .iter()
                        .filter(|c| {
                            !matches!(
                                c.kind,
                                LifeReplacementKind::ReplaceWithBody { optional: true, .. }
                            ) || allow_interactive
                        })
                        .map(
                            |c| super::event_replacement::LifeReplacementOrderCandidate {
                                key: c.key,
                                label: c.label.clone(),
                            },
                        )
                        .collect();
                outcome.order_choice =
                    Some((player, original_adjustment.clone(), order_candidates));
                *amount = 0.into();
                continue;
            }
            let mut total_add = 0i64;
            let mut factors: Vec<u8> = Vec::new();
            let mut lose_instead = false;
            let mut optional_body: Option<super::event_replacement::EventBodyReplacement> = None;
            let mut mandatory_body: Option<super::event_replacement::EventBodyReplacement> = None;
            for cand in cands {
                match cand.kind {
                    LifeReplacementKind::Skip => {}
                    LifeReplacementKind::Modify {
                        add,
                        multiply,
                        lose_instead: inv,
                    } => {
                        total_add = total_add.saturating_add(add);
                        if multiply > 1 {
                            factors.push(multiply);
                        }
                        if inv {
                            lose_instead = true;
                        }
                    }
                    LifeReplacementKind::InvertToLifeLoss => {
                        lose_instead = true;
                    }
                    LifeReplacementKind::ReplaceWithBody { optional, rep } => {
                        if optional {
                            if allow_interactive && optional_body.is_none() {
                                optional_body = Some(*rep);
                            }
                        } else if mandatory_body.is_none() {
                            mandatory_body = Some(*rep);
                        }
                    }
                }
            }
            if total_add != 0 {
                *amount = amount.plus(&RulesInteger::from(total_add)).max(0.into());
            }
            let double_doublers = self.count_double_doubling_effects(current);
            for factor in factors {
                let eff = Self::adjust_doubling_factor(usize::from(factor), double_doublers);
                *amount = amount.times(&RulesInteger::from(i64::try_from(eff).unwrap_or(i64::MAX)));
            }
            if !amount.is_positive() {
                *amount = 0.into();
                continue;
            }
            if allow_interactive
                && let Some(rep) = optional_body
                && outcome.optional.is_none()
            {
                outcome.optional_event_amount = Some(amount.clone());
                outcome.optional = Some((player, original_adjustment.clone(), rep));
                *amount = 0.into();
                continue;
            }
            if let Some(rep) = mandatory_body {
                outcome.mandatory.push((rep, Some(amount.clone())));
                *amount = 0.into();
                continue;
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
                    if allow_interactive && outcome.optional.is_none() {
                        outcome.optional = Some((player, adjustment.clone(), rep));
                        replaced_zero_players.insert(player);
                    }
                } else {
                    let loss_amt = match adjustment {
                        LifeAdjustment::Lose(a) => Some(a.clone()),
                        _ => None,
                    };
                    outcome.mandatory.push((rep, loss_amt));
                    replaced_zero_players.insert(player);
                }
            }
        }
        let mut suppressed_set_players = BTreeSet::new();
        if apply_max_life_cap {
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
                crate::program::PlayerRelation::OtherPlayer => player != source_ctrl,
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
        let allow_interactive = matches!(cause, EventCause::Instruction { .. })
            && self.pending_work.is_some()
            && self.pending_life_replacement.is_none();
        let outcome = self.restrict_life_gains_with_mode(
            &before.view().evaluated,
            &mut adjustments,
            &BTreeSet::new(),
            source_controller,
            allow_interactive,
        )?;
        let pending_order = if allow_interactive
            && let Some((opt_player, opt_adj, order_candidates)) = outcome.order_choice
            && let EventCause::Instruction { entry, instruction } = cause
        {
            Some((entry, instruction, opt_player, opt_adj, order_candidates))
        } else {
            None
        };
        let pending_opt = if pending_order.is_none()
            && allow_interactive
            && let Some((opt_player, opt_adj, candidate)) = outcome.optional
            && let EventCause::Instruction { entry, instruction } = cause
        {
            Some((entry, instruction, opt_player, opt_adj, candidate))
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
        for (rep, event_amount) in outcome.mandatory {
            self.execute_inline_replacement_body_with_amount(
                &rep,
                event_amount,
                cause.clone(),
                append,
            )?;
        }
        if let Some((entry, instruction, opt_player, opt_adj, order_candidates)) = pending_order {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause: EventCause::Instruction { entry, instruction },
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: None,
                    candidate: None,
                    order_candidates,
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
                    declined: BTreeSet::new(),
                    entry_object: None,
                }));
        } else if let Some((entry, instruction, opt_player, opt_adj, candidate)) = pending_opt {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause: EventCause::Instruction { entry, instruction },
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: outcome.optional_event_amount,
                    candidate: Some(candidate),
                    order_candidates: Vec::new(),
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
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
        let allow_interactive = self.pending_life_replacement.is_none();
        let outcome = self.restrict_life_gains_with_mode(
            &before.view().evaluated,
            &mut adjustments,
            &BTreeSet::new(),
            source_controller,
            allow_interactive,
        )?;
        let cause = EventCause::ManaAbilityActivated { source, ability };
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
        for (rep, event_amount) in outcome.mandatory {
            self.execute_inline_replacement_body_with_amount(
                &rep,
                event_amount,
                cause.clone(),
                append,
            )?;
        }
        if let Some((opt_player, opt_adj, order_candidates)) = outcome.order_choice {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause,
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: None,
                    candidate: None,
                    order_candidates,
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
                    declined: BTreeSet::new(),
                    entry_object: None,
                }));
        } else if let Some((opt_player, opt_adj, candidate)) = outcome.optional {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause,
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: outcome.optional_event_amount,
                    candidate: Some(candidate),
                    order_candidates: Vec::new(),
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
                    declined: BTreeSet::new(),
                    entry_object: None,
                }));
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
        let allow_interactive =
            self.pending_work.is_some() && self.pending_life_replacement.is_none();
        let outcome = self.restrict_life_gains_with_mode(
            &before.view().evaluated,
            &mut adjustments,
            &declined,
            source_controller,
            allow_interactive,
        )?;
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
        for (rep, event_amount) in outcome.mandatory {
            self.execute_inline_replacement_body_with_amount(
                &rep,
                event_amount,
                EventCause::Instruction { entry, instruction },
                append,
            )?;
        }
        if allow_interactive
            && let Some((opt_player, opt_adj, order_candidates)) = outcome.order_choice
        {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause: EventCause::Instruction { entry, instruction },
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: None,
                    candidate: None,
                    order_candidates,
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
                    declined,
                    entry_object: None,
                }));
        } else if allow_interactive && let Some((opt_player, opt_adj, candidate)) = outcome.optional
        {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause: EventCause::Instruction { entry, instruction },
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: outcome.optional_event_amount,
                    candidate: Some(candidate),
                    order_candidates: Vec::new(),
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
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
        let allow_interactive = self.pending_life_replacement.is_none();
        let outcome = self.restrict_life_gains_with_mode(
            &before.view().evaluated,
            &mut adjustments,
            &declined,
            source_controller,
            allow_interactive,
        )?;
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
        for (rep, event_amount) in outcome.mandatory {
            self.execute_inline_replacement_body_with_amount(
                &rep,
                event_amount,
                cause.clone(),
                append,
            )?;
        }
        if allow_interactive
            && let Some((opt_player, opt_adj, order_candidates)) = outcome.order_choice
        {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause,
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: None,
                    candidate: None,
                    order_candidates,
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
                    declined,
                    entry_object: None,
                }));
        } else if allow_interactive && let Some((opt_player, opt_adj, candidate)) = outcome.optional
        {
            self.pending_life_replacement =
                Some(Box::new(super::event_replacement::PendingLifeReplacement {
                    cause,
                    player: opt_player,
                    adjustment: opt_adj,
                    event_amount: outcome.optional_event_amount,
                    candidate: Some(candidate),
                    order_candidates: Vec::new(),
                    remaining: BTreeMap::new(),
                    queued_events: Vec::new(),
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
        let outcome = self.restrict_life_gains_with_mode(
            &before.view().evaluated,
            &mut probe_adjustments,
            &BTreeSet::new(),
            source_controller,
            false,
        )?;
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
        for (rep, event_amount) in outcome.mandatory {
            self.execute_inline_replacement_body_with_amount(
                &rep,
                event_amount,
                EventCause::Instruction { entry, instruction },
                append,
            )?;
        }
        Ok(halves.times(&RulesInteger::from_usize(affected_count)))
    }
}
