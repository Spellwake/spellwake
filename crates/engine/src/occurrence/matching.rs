//! Composable trigger-event and intervening-if matcher over transition occurrences.
use super::*;
use crate::program::{
    ActivatedAbilityKindFilter, AttackTriggerMode, BlockTriggerKind, CastEntryKind,
    CounterTriggerKind, DamageTriggerRecipient, DiesTriggerMode, ObjectFilterFlags,
    PlayerTriggerAction, SpellCastZoneFilter, SpellSpecialFilter, SpellTargetShape,
    StateThresholdKind, StatusTriggerKind, SubtypeFilter, TargetSourceKind, TriggerEvent,
    TriggerFromZone, TriggerKeywordEvent, TriggerPlayerScope,
};

pub(super) fn player_matches(
    relation: PlayerRelation,
    controller: SeatId,
    player: SeatId,
    view: &RulesView<'_>,
) -> bool {
    view.window.participants().contains(&player)
        && view.seats_within_roi(controller, player)
        && match relation {
            PlayerRelation::Controller => player == controller,
            PlayerRelation::Opponent => {
                player != controller
                    && !crate::variants::are_teammates(view.teams, controller, player)
            }
            PlayerRelation::OtherPlayer => player != controller,
            PlayerRelation::AnyParticipant => true,
        }
}

fn player_scope_matches(
    scope: TriggerPlayerScope,
    source: &SupportedAppearance,
    controller: SeatId,
    player: SeatId,
    after: &RulesView<'_>,
) -> bool {
    match scope {
        TriggerPlayerScope::Relation(rel) => player_matches(rel, controller, player, after),
        TriggerPlayerScope::EnchantedPlayer => {
            source.attached_to == Some(crate::targets::TargetRef::Player(player))
                || after.characteristics.attachments.get(&source.object.id())
                    == Some(&crate::targets::TargetRef::Player(player))
        }
        TriggerPlayerScope::AttachedHostController => {
            let host_ref = source.attached_to.or_else(|| {
                after
                    .characteristics
                    .attachments
                    .get(&source.object.id())
                    .copied()
            });
            matches!(
                host_ref,
                Some(crate::targets::TargetRef::Object(host))
                    if after.evaluated.get(host).and_then(|v| v.controller) == Some(player)
                        || after
                            .cards
                            .get(host)
                            .and_then(GameObject::controller)
                            == Some(player)
            )
        }
        TriggerPlayerScope::Monarch => after.characteristics.monarch == Some(player),
        TriggerPlayerScope::ChallengeDeck => {
            after.characteristics.challenge_deck_seat == Some(player)
        }
        TriggerPlayerScope::ChosenPlayer => {
            after
                .characteristics
                .entry_player_choices
                .get(&source.object.id())
                == Some(&player)
        }
        TriggerPlayerScope::Specific(seat) => seat == Some(player),
        TriggerPlayerScope::ExiledCardOwner => after
            .characteristics
            .linked_exiles
            .get(&source.object.id())
            .is_some_and(|exiled| {
                exiled.iter().any(|&id| {
                    after
                        .cards
                        .get(id)
                        .is_some_and(|card| card.owner() == player)
                })
            }),
        TriggerPlayerScope::OpponentsTeam => {
            player_matches(PlayerRelation::Opponent, controller, player, after)
        }
    }
}

fn damage_cause(damage: &AppliedDamage, player: SeatId) -> TriggerRelated {
    match damage.source.id() {
        crate::damage::DamageSourceId::Object(source) => TriggerRelated::CombatDamageToPlayer {
            source,
            player,
            amount: damage.amount.clone(),
            attempt: damage.attempt,
        },
        source => TriggerRelated::NonObjectDamage {
            source,
            amount: damage.amount.clone(),
            attempt: damage.attempt,
        },
    }
}

fn damage_source_stack_entry<'a>(
    damage: &crate::damage::AppliedDamage,
    after: &'a RulesView<'_>,
) -> Option<&'a crate::stack_window::StackEntry> {
    after
        .window
        .entries()
        .iter()
        .chain(after.window.resolving())
        .find(|entry| match damage.source.id() {
            crate::damage::DamageSourceId::Object(oid) => {
                after.window.spell_object(entry) == Some(oid)
            }
            crate::damage::DamageSourceId::SpellCopy(eid) => entry.id() == eid,
            crate::damage::DamageSourceId::Emblem(_) => false,
        })
}

fn stack_entry_matches_spell_target_req(
    entry: &crate::stack_window::StackEntry,
    req: crate::program::SpellTargetRequirement,
    controller: SeatId,
    after: &RulesView<'_>,
) -> bool {
    use crate::program::ControllerFilter;
    let seat_ok = |seat: SeatId, cf: ControllerFilter| match cf {
        ControllerFilter::Any => true,
        ControllerFilter::You => seat == controller,
        ControllerFilter::Opponent => {
            player_matches(PlayerRelation::Opponent, controller, seat, after)
        }
        _ => false,
    };
    entry
        .targets()
        .targets()
        .iter()
        .any(|t| match t.choice().target {
            crate::targets::TargetRef::Player(seat) => {
                req.player.is_some_and(|cf| seat_ok(seat, cf))
            }
            crate::targets::TargetRef::Object(obj_id) => {
                if !req.any_permanent && req.object_types.is_empty() {
                    return false;
                }
                after.evaluated.get(obj_id).is_some_and(|view| {
                    view.zone == ObjectZone::Battlefield
                        && (req.any_permanent
                            || view
                                .current_types
                                .iter()
                                .any(|ct| req.object_types.contains(*ct)))
                        && view
                            .controller
                            .is_some_and(|c| seat_ok(c, req.object_controller))
                        && req.min_power.is_none_or(|min_p| {
                            view.power_toughness
                                .as_ref()
                                .is_some_and(|pt| pt.derived.power >= i64::from(min_p).into())
                        })
                })
            }
            _ => false,
        })
}

fn damage_recipient_is_target_of_source(
    damage: &crate::damage::AppliedDamage,
    after: &RulesView<'_>,
) -> bool {
    let Some(entry) = damage_source_stack_entry(damage, after) else {
        return false;
    };
    let expected = match damage.target {
        DamageRecipient::Player(p) => crate::targets::TargetRef::Player(p),
        DamageRecipient::Creature(id)
        | DamageRecipient::Planeswalker(id)
        | DamageRecipient::Battle(id) => crate::targets::TargetRef::Object(id),
    };
    entry
        .targets()
        .targets()
        .iter()
        .any(|t| t.choice().target == expected)
}

fn damage_source_matches_object_filter(
    source_filter: ObjectFilter,
    dealer: ObjectId,
    damage: &crate::damage::AppliedDamage,
    source: &SupportedAppearance,
    controller: SeatId,
    after: &RulesView<'_>,
) -> bool {
    if let ObjectFilter::Clause(mut c) = source_filter
        && (c.flags.contains(ObjectFilterFlags::SINGLE_TARGET_SPELL)
            || c.target_requirement.is_some())
    {
        let Some(entry) = damage_source_stack_entry(damage, after) else {
            return false;
        };
        if c.flags.contains(ObjectFilterFlags::SINGLE_TARGET_SPELL)
            && entry.targets().targets().len() != 1
        {
            return false;
        }
        if let Some(req) = c.target_requirement
            && !stack_entry_matches_spell_target_req(entry, req, controller, after)
        {
            return false;
        }
        c.flags = c.flags.difference(ObjectFilterFlags::SINGLE_TARGET_SPELL);
        c.target_requirement = None;
        return after.evaluated.get(dealer).is_some_and(|view| {
            matches_evaluated_permanent(ObjectFilter::Clause(c), source, controller, view, after)
        });
    }
    after.evaluated.get(dealer).is_some_and(|view| {
        matches_evaluated_permanent(source_filter, source, controller, view, after)
    })
}

#[allow(clippy::too_many_arguments)]
fn target_source_matches(
    source_kind: TargetSourceKind,
    source_filter: Option<ObjectFilter>,
    only_target: bool,
    target_id: ObjectId,
    entry: StackEntryId,
    instant_or_sorcery: bool,
    source: &SupportedAppearance,
    controller: SeatId,
    after: &RulesView<'_>,
) -> bool {
    let stack_entry = after
        .window
        .entries()
        .iter()
        .chain(after.window.resolving())
        .find(|item| item.id() == entry);
    let kind_ok = match source_kind {
        TargetSourceKind::Any => true,
        TargetSourceKind::InstantOrSorcery => instant_or_sorcery,
        TargetSourceKind::SpellOnly => stack_entry.is_some_and(|item| {
            matches!(
                item.kind(),
                crate::stack_window::StackKind::CardSpell(_)
                    | crate::stack_window::StackKind::SpellCopy { .. }
            )
        }),
        TargetSourceKind::AbilityOnly => stack_entry.is_some_and(|item| {
            matches!(
                item.kind(),
                crate::stack_window::StackKind::ActivatedAbility { .. }
                    | crate::stack_window::StackKind::TriggeredAbility { .. }
                    | crate::stack_window::StackKind::Emblem { .. }
                    | crate::stack_window::StackKind::DelayedCopy { .. }
            )
        }),
        TargetSourceKind::AuraSpell => stack_entry.is_some_and(|item| {
            matches!(
                item.kind(),
                crate::stack_window::StackKind::CardSpell(oid)
                    if after.appearance(*oid).is_some_and(|app| {
                        ObjectFilter::any().aura()
                            .matches_appearance_with_names(source, controller, &app, after)
                    })
            )
        }),
        TargetSourceKind::BackupAbility => stack_entry.is_some_and(|item| {
            let crate::stack_window::StackKind::TriggeredAbility { source: src } = item.kind()
            else {
                return false;
            };
            let Some(trig_id) = item.triggered_ability_id() else {
                return false;
            };
            let is_backup_body = |body: &crate::program::ExecutableBody| {
                body.instructions.iter().any(|ins| {
                    matches!(
                        ins,
                        crate::effects::Instruction::MutateObject(m)
                            if matches!(
                                m.op,
                                crate::toolbox::ObjectMutation::ResolveGrowth(
                                    crate::program::GrowthKeyword::Backup { .. }
                                )
                            )
                    )
                })
            };
            src.card_id()
                .and_then(|cid| after.programs.get(&cid))
                .and_then(|p| p.triggered.iter().find(|t| t.id == trig_id))
                .is_some_and(|t| is_backup_body(&t.body))
                || after.evaluated.get(src.id()).is_some_and(|view| {
                    view.granted_triggers
                        .values()
                        .flatten()
                        .any(|t| t.id == trig_id && is_backup_body(&t.body))
                })
        }),
    };
    if !kind_ok {
        return false;
    }
    if only_target {
        let Some(item) = stack_entry else {
            return false;
        };
        let targets = item.targets().targets();
        // CR 115.9c: "targets only [X]" checks the number of different objects/players chosen
        // as targets (one, even if targeted multiple times by separate target instances).
        if targets.is_empty()
            || !targets
                .iter()
                .all(|t| t.choice().target == crate::targets::TargetRef::Object(target_id))
        {
            return false;
        }
    }
    if let Some(sf) = source_filter {
        let Some(item) = stack_entry else {
            return false;
        };
        let src_obj_id = match item.kind() {
            crate::stack_window::StackKind::CardSpell(oid) => Some(*oid),
            crate::stack_window::StackKind::ActivatedAbility { source: src }
            | crate::stack_window::StackKind::TriggeredAbility { source: src } => Some(src.id()),
            _ => None,
        };
        let Some(src_obj_id) = src_obj_id else {
            return false;
        };
        let matched =
            after.evaluated.get(src_obj_id).is_some_and(|view| {
                matches_evaluated_permanent(sf, source, controller, view, after)
            }) || after.appearance(src_obj_id).is_some_and(|app| {
                sf.matches_appearance_with_names(source, controller, &app, after)
            });
        if !matched {
            return false;
        }
    }
    true
}

fn activated_ability_matches_kind(
    kind: ActivatedAbilityKindFilter,
    act_src: &GameObject,
    ability: crate::activated::ActivatedAbilityId,
    after: &RulesView<'_>,
) -> bool {
    if kind == ActivatedAbilityKindFilter::Any {
        return true;
    }
    let eval_view = after.evaluated.get(act_src.id());
    let fallback_prog = act_src.card_id().and_then(|cid| after.programs.get(&cid));
    let tables = eval_view
        .map(|v| &v.printed_text.activation_tables)
        .or_else(|| fallback_prog.map(|p| &p.activation_tables));
    let activated_ab = eval_view
        .and_then(|v| {
            v.printed_text
                .activated
                .iter()
                .find(|a| a.id == ability)
                .or_else(|| v.granted_activated.values().find(|a| a.id == ability))
        })
        .or_else(|| fallback_prog.and_then(|p| p.activated.iter().find(|a| a.id == ability)));

    match kind {
        ActivatedAbilityKindFilter::Any => true,
        ActivatedAbilityKindFilter::Loyalty => {
            tables.is_some_and(|t| {
                t.loyalty_costs.contains_key(&ability)
                    || t.variable_loyalty_costs.contains(&ability)
            }) || eval_view.is_some_and(|v| {
                v.granted_activated.values().any(|a| {
                    a.id == ability
                        && matches!(
                            a.source_cost,
                            crate::activated::SourceCost::Counter {
                                kind: crate::effects::CounterKind::Loyalty,
                                ..
                            }
                        )
                })
            })
        }
        ActivatedAbilityKindFilter::WithoutTapCost => {
            activated_ab.is_some_and(|ab| !ab.source_cost.taps_source())
        }
        ActivatedAbilityKindFilter::WithTapCost { .. } => {
            activated_ab.is_some_and(|ab| ab.source_cost.taps_source())
        }
        ActivatedAbilityKindFilter::Boast => tables.is_some_and(|t| {
            t.restrictions
                .get(&ability)
                .is_some_and(crate::activated::ActivationRestriction::is_boast)
        }),
        ActivatedAbilityKindFilter::PowerUp => tables.is_some_and(|t| {
            t.restrictions
                .get(&ability)
                .is_some_and(crate::activated::ActivationRestriction::has_power_up)
        }),
        ActivatedAbilityKindFilter::Exhaust => {
            tables.is_some_and(|t| {
                t.restrictions
                    .get(&ability)
                    .is_some_and(crate::activated::ActivationRestriction::is_exhaust_keyword)
            }) || eval_view.is_some_and(|v| {
                v.inherited_activation_terms.iter().any(|(k, terms)| {
                    v.granted_activated.get(k).is_some_and(|a| a.id == ability)
                        && terms.restriction.as_ref().is_some_and(
                            crate::activated::ActivationRestriction::is_exhaust_keyword,
                        )
                })
            })
        }
        ActivatedAbilityKindFilter::Ninjutsu => activated_ab.is_some_and(|ab| {
            matches!(
                ab.source_cost,
                crate::activated::SourceCost::Ninjutsu { .. }
            )
        }),
        ActivatedAbilityKindFilter::Unearth => activated_ab.is_some_and(|ab| {
            matches!(
                ab.source_cost,
                crate::activated::SourceCost::GraveyardSelf { unearth: true }
            )
        }),
        ActivatedAbilityKindFilter::EternalizeOrEmbalm => activated_ab.is_some_and(|ab| {
            matches!(
                ab.source_cost,
                crate::activated::SourceCost::Exile {
                    from_graveyard: true,
                    ..
                }
            ) && tables.is_some_and(|t| {
                t.restrictions
                    .get(&ability)
                    .is_some_and(|r| matches!(r, crate::activated::ActivationRestriction::Sorcery))
            })
        }),
        ActivatedAbilityKindFilter::Equip => {
            eval_view.is_some_and(|v| {
                v.attachment_kind == Some(crate::attachment::AttachmentKind::Equipment)
            }) && tables.is_some_and(|t| {
                t.restrictions
                    .get(&ability)
                    .is_some_and(|r| matches!(r, crate::activated::ActivationRestriction::Sorcery))
            })
        }
        ActivatedAbilityKindFilter::Encore => activated_ab.is_some_and(|ab| {
            matches!(
                ab.source_cost,
                crate::activated::SourceCost::Exile {
                    from_graveyard: true,
                    ..
                }
            )
        }),
        ActivatedAbilityKindFilter::Outlast => activated_ab.is_some_and(|ab| {
            ab.source_cost == crate::activated::SourceCost::Tap
                && tables.is_some_and(|t| {
                    t.restrictions.get(&ability).is_some_and(|r| {
                        matches!(r, crate::activated::ActivationRestriction::Sorcery)
                    })
                })
        }),
        ActivatedAbilityKindFilter::ManaAbility => false,
        ActivatedAbilityKindFilter::HasXManaInCost => {
            tables.is_some_and(|t| t.x_mana_symbols.get(&ability).is_some_and(|&n| n > 0))
                || activated_ab.is_some_and(|ab| ab.source_cost.generic_x_symbols().is_some())
        }
        ActivatedAbilityKindFilter::HasXInCost => {
            tables.is_some_and(|t| {
                t.x_mana_symbols.get(&ability).is_some_and(|&n| n > 0)
                    || t.variable_loyalty_costs.contains(&ability)
                    || t.extra_costs.get(&ability).is_some_and(|cs| {
                        cs.iter()
                            .any(crate::activated::ExtraActivationCost::uses_chosen_x)
                    })
            }) || activated_ab.is_some_and(|ab| {
                ab.source_cost.generic_x_symbols().is_some()
                    || matches!(
                        ab.source_cost,
                        crate::activated::SourceCost::Counter {
                            delta: crate::activated::CounterCostDelta::RemoveX,
                            ..
                        }
                    )
            })
        }
    }
}

fn damage_recipient_matches_object(
    target: crate::damage::DamageRecipient,
    filter: ObjectFilter,
    source: &SupportedAppearance,
    controller: SeatId,
    after: &RulesView<'_>,
) -> Option<ObjectId> {
    let id = match target {
        DamageRecipient::Creature(id)
        | DamageRecipient::Planeswalker(id)
        | DamageRecipient::Battle(id) => id,
        DamageRecipient::Player(_) => return None,
    };
    let ok = after
        .evaluated
        .get(id)
        .is_some_and(|view| matches_evaluated_permanent(filter, source, controller, view, after));
    ok.then_some(id)
}

fn damage_source_owner(
    damage: &crate::damage::AppliedDamage,
    after: &RulesView<'_>,
) -> Option<SeatId> {
    match damage.source.id() {
        crate::damage::DamageSourceId::Object(id) => after.cards.get(id).map(GameObject::owner),
        _ => None,
    }
}

fn value_expr_needs_trigger_subject(expr: &crate::program::ValueExpr) -> bool {
    use crate::program::{CombatFilter, MatchObjectRef, SourceRelation, ValueExpr, ValueObjectRef};
    match expr {
        ValueExpr::Count { filter, .. } => filter.any_clause(|c| {
            matches!(
                c.combat,
                CombatFilter::BlockingTrigger
                    | CombatFilter::BlockedByTrigger
                    | CombatFilter::BlockingOrBlockedByTrigger
                    | CombatFilter::AttackingRelatedPlayer
            ) || matches!(
                c.source_relation,
                SourceRelation::OtherThanTriggerSubject
                    | SourceRelation::OtherThanAbilitySourceAndTriggerSubject
            )
        }),
        ValueExpr::ObjectMatches {
            subject:
                MatchObjectRef::AttachedHost
                | MatchObjectRef::TriggerSubject
                | MatchObjectRef::DyingCreature
                | MatchObjectRef::AbilitySource,
            ..
        }
        | ValueExpr::ObjectStat {
            subject:
                ValueObjectRef::AttachedHost
                | ValueObjectRef::TriggerSubject
                | ValueObjectRef::AbilitySource,
            ..
        }
        | ValueExpr::CounterCount {
            subject:
                crate::program::CounterSubjectRef::TriggerSubject
                | crate::program::CounterSubjectRef::AbilitySource
                | crate::program::CounterSubjectRef::GrantingSource
                | crate::program::CounterSubjectRef::TriggerSource
                | crate::program::CounterSubjectRef::AttachedHost,
            ..
        } => true,
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            value_expr_needs_trigger_subject(left)
                || value_expr_needs_trigger_subject(right)
                || value_expr_needs_trigger_subject(then_value)
                || value_expr_needs_trigger_subject(else_value)
        }
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            value_expr_needs_trigger_subject(a) || value_expr_needs_trigger_subject(b)
        }
        ValueExpr::PlayerStat(
            crate::program::PlayerStatExpr::SharesManaValueWithUncrossedDigit,
        ) => true,
        _ => false,
    }
}

fn trigger_condition_needs_event_context(cond: &crate::toolbox::ConditionExpr) -> bool {
    if !cond.is_world_evaluable() {
        return true;
    }
    match cond {
        crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
            value_expr_needs_trigger_subject(left) || value_expr_needs_trigger_subject(right)
        }
        crate::toolbox::ConditionExpr::Resolution(rc) => {
            value_expr_needs_trigger_subject(&rc.left)
                || value_expr_needs_trigger_subject(&rc.right)
        }
        crate::toolbox::ConditionExpr::Not(inner) => trigger_condition_needs_event_context(inner),
        crate::toolbox::ConditionExpr::And(parts) | crate::toolbox::ConditionExpr::Or(parts) => {
            parts.iter().any(trigger_condition_needs_event_context)
        }
        crate::toolbox::ConditionExpr::AttachedHostMatches(_) => true,
        _ => false,
    }
}

fn is_step_resolving_player(role: crate::program::ResolvingPlayer) -> bool {
    role == crate::program::ResolvingPlayer::UniqueRelatedPlayer
}

fn is_step_controller_filter(filter: crate::program::ControllerFilter) -> bool {
    filter == crate::program::ControllerFilter::RelatedPlayer
}

fn filter_refers_to_step_player(filter: crate::program::ObjectFilter) -> bool {
    filter.any_clause(|clause| {
        is_step_controller_filter(clause.controller) || is_step_controller_filter(clause.owner)
    })
}

fn affected_players_refers_to_step_player(players: crate::program::AffectedPlayers) -> bool {
    use crate::program::AffectedPlayers;
    match players {
        AffectedPlayers::One(rp)
        | AffectedPlayers::OpponentsOf(rp)
        | AffectedPlayers::EachPlayerExcept(rp) => is_step_resolving_player(rp),
        _ => false,
    }
}

fn player_selector_refers_to_step_player(sel: &crate::toolbox::PlayerSelector) -> bool {
    use crate::toolbox::PlayerSelector;
    match sel {
        PlayerSelector::Resolving(rp) => is_step_resolving_player(*rp),
        PlayerSelector::Group(group) => affected_players_refers_to_step_player(*group),
        PlayerSelector::ControllersOf(q) | PlayerSelector::OwnersOf(q) => {
            object_query_refers_to_step_player(q)
        }
        _ => false,
    }
}

fn object_query_refers_to_step_player(q: &crate::toolbox::ObjectQuery) -> bool {
    use crate::toolbox::{ObjectQuery, QueryZone};
    match q {
        ObjectQuery::ZoneScan { zone, filter, .. } => {
            matches!(
                zone,
                QueryZone::Hand(p) | QueryZone::Graveyard(p) | QueryZone::Library(p)
                    if player_selector_refers_to_step_player(p)
            ) || filter_refers_to_step_player(**filter)
        }
        ObjectQuery::Filtered { source, filter } => {
            object_query_refers_to_step_player(source) || filter_refers_to_step_player(**filter)
        }
        ObjectQuery::Union(parts) => parts.iter().any(object_query_refers_to_step_player),
        _ => false,
    }
}

fn value_expr_refers_to_step_player(expr: &crate::program::ValueExpr) -> bool {
    use crate::program::{CounterSubjectRef, MatchObjectRef, PlayerStatExpr, ValueExpr, ValueZone};
    let zone_uses_step = |zone: &ValueZone| {
        matches!(
            zone,
            ValueZone::Hand(rp)
                | ValueZone::Graveyard(rp)
                | ValueZone::Library(rp)
                | ValueZone::Exile(Some(rp))
                | ValueZone::Command(Some(rp))
                if is_step_resolving_player(*rp)
        )
    };
    match expr {
        ValueExpr::Count {
            zone,
            filter,
            controller_scope,
            ..
        } => {
            controller_scope.is_some_and(is_step_resolving_player)
                || zone_uses_step(zone)
                || filter_refers_to_step_player(**filter)
        }
        ValueExpr::ZoneAggregate { zone, filter, .. } => {
            zone_uses_step(zone) || filter_refers_to_step_player(**filter)
        }
        ValueExpr::CommanderStat { player, .. } => is_step_resolving_player(*player),
        ValueExpr::PlayerStat(stat) => match stat {
            PlayerStatExpr::PlayerIsActivePlayer(rp)
            | PlayerStatExpr::LastCoinFlipOutcome(rp)
            | PlayerStatExpr::DiscardedSharedCardTypeWithController(rp)
            | PlayerStatExpr::AttackedBySourceLastCombat(rp)
            | PlayerStatExpr::PlayerLife(rp)
            | PlayerStatExpr::CrimesCommittedThisTurn(rp)
            | PlayerStatExpr::LandsCanProduceColor { player: rp, .. }
            | PlayerStatExpr::StartingLife(rp)
            | PlayerStatExpr::TrackedStat(rp, _)
            | PlayerStatExpr::PlayerHandSize(rp)
            | PlayerStatExpr::PlayerLibrarySize(rp)
            | PlayerStatExpr::PlayerGraveyardSize(rp)
            | PlayerStatExpr::LandsEnteredThisTurn(rp)
            | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(rp)
            | PlayerStatExpr::PlayerLifeLostLastTurn(rp)
            | PlayerStatExpr::CardsDrawnLastTurn(rp)
            | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(rp)
            | PlayerStatExpr::PlaneswalkedToSourceThisTurn(rp)
            | PlayerStatExpr::ControlledDistinctCreaturePowers(rp)
            | PlayerStatExpr::PlayerCardsDrawnThisTurn(rp)
            | PlayerStatExpr::CommanderCastCount(rp)
            | PlayerStatExpr::PlayerHasMostLife { player: rp, .. }
            | PlayerStatExpr::EmblemCount(rp)
            | PlayerStatExpr::HasMaxHandSizeOtherThan { player: rp, .. }
            | PlayerStatExpr::ControlsAllAlphabetLetters(rp)
            | PlayerStatExpr::IsStartingPlayer(rp)
            | PlayerStatExpr::DraftNotedMaxNumber { player: rp, .. }
            | PlayerStatExpr::DraftRemovedCardCount { player: rp, .. }
            | PlayerStatExpr::DraftGuessedCorrectly { player: rp, .. }
            | PlayerStatExpr::DraftRemovedWithKeyword { player: rp, .. }
            | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(rp)
            | PlayerStatExpr::StartingLibraryOverMinimum { player: rp, .. }
            | PlayerStatExpr::HasLostGameThisMatch(rp)
            | PlayerStatExpr::IsWayBehind(rp)
            | PlayerStatExpr::CardsRevealedThisTurn(rp)
            | PlayerStatExpr::TappedPermanentThisTurn { player: rp, .. }
            | PlayerStatExpr::TabletopPlayerCount { player: rp, .. }
            | PlayerStatExpr::ControlDistinctCreatureTypesFromList { player: rp, .. } => {
                is_step_resolving_player(*rp)
            }
            PlayerStatExpr::ControlsGreatestStat {
                player: rp, filter, ..
            }
            | PlayerStatExpr::ControlledDistinctNames { player: rp, filter }
            | PlayerStatExpr::FilteredEnteredThisTurn { player: rp, filter } => {
                is_step_resolving_player(*rp) || filter_refers_to_step_player(**filter)
            }
            PlayerStatExpr::PlayerControlsMost {
                player: rp,
                zone,
                filter,
                ..
            } => {
                is_step_resolving_player(*rp)
                    || zone_uses_step(zone)
                    || filter_refers_to_step_player(**filter)
            }
            PlayerStatExpr::PlayerSpeed(ap)
            | PlayerStatExpr::GraveyardDistinctCardTypes(ap)
            | PlayerStatExpr::TurnsTakenThisGame(ap) => affected_players_refers_to_step_player(*ap),
            PlayerStatExpr::IsInStep { player, .. } | PlayerStatExpr::IsInPhase { player, .. } => {
                player.is_some_and(is_step_resolving_player)
            }
            PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => zone_uses_step(zone),
            PlayerStatExpr::DistinctManaValuesMatching { zone, filter }
            | PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                zone_uses_step(zone) || filter_refers_to_step_player(**filter)
            }
            PlayerStatExpr::FilteredCounterTotal { filter, .. } => {
                filter_refers_to_step_player(**filter)
            }
            PlayerStatExpr::TabletopPlayerFlag { player, .. } => {
                player.is_some_and(is_step_resolving_player)
            }
            PlayerStatExpr::TabletopPlayerHeightComparison { player, other, .. } => {
                is_step_resolving_player(*player) || other.is_some_and(is_step_resolving_player)
            }
            PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                is_step_resolving_player(*viewer) || is_step_resolving_player(*target)
            }
            PlayerStatExpr::IsAfraidOf {
                player,
                source_player,
            } => is_step_resolving_player(*player) || is_step_resolving_player(*source_player),
            PlayerStatExpr::SpellsCastMatchingThisTurn {
                players, filter, ..
            }
            | PlayerStatExpr::SacrificedMatchingThisTurn { players, filter }
            | PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                affected_players_refers_to_step_player(*players)
                    || filter_refers_to_step_player(**filter)
            }
            PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                controller, filter, ..
            } => {
                controller.is_some_and(is_step_resolving_player)
                    || filter_refers_to_step_player(**filter)
            }
            _ => false,
        },
        ValueExpr::CounterCount {
            subject: CounterSubjectRef::PlayerCounter(rp, _),
            ..
        }
        | ValueExpr::ObjectMatches {
            subject: MatchObjectRef::LibraryTop(rp) | MatchObjectRef::GraveyardTop(rp),
            ..
        } => is_step_resolving_player(*rp),
        ValueExpr::ObjectMatches { filter, .. } => filter_refers_to_step_player(**filter),
        ValueExpr::Scale { expr, .. } | ValueExpr::UnaryMath { expr, .. } => {
            value_expr_refers_to_step_player(expr)
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            value_expr_refers_to_step_player(left)
                || value_expr_refers_to_step_player(right)
                || value_expr_refers_to_step_player(then_value)
                || value_expr_refers_to_step_player(else_value)
        }
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            value_expr_refers_to_step_player(a) || value_expr_refers_to_step_player(b)
        }
        ValueExpr::BoundCount { filter, .. } | ValueExpr::LastCountersPlaced { filter, .. } => {
            filter
                .as_ref()
                .is_some_and(|f| filter_refers_to_step_player(**f))
        }
        ValueExpr::QueryCount(q) | ValueExpr::QueryAggregate { query: q, .. } => {
            object_query_refers_to_step_player(q)
        }
        ValueExpr::StateTrackInt(spec) => match spec.scope.unwrap_inner() {
            crate::toolbox::StateTrackScope::Global
            | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => false,
            crate::toolbox::StateTrackScope::Player(p) => player_selector_refers_to_step_player(p),
            crate::toolbox::StateTrackScope::Object(q) => object_query_refers_to_step_player(q),
        },
        ValueExpr::ChoiceHistoryCount { chooser, .. } => chooser
            .as_ref()
            .is_some_and(|c| player_selector_refers_to_step_player(c)),
        ValueExpr::TurnEvent(q) => affected_players_refers_to_step_player(q.players),
        _ => false,
    }
}

fn condition_expr_refers_to_step_player(cond: &crate::toolbox::ConditionExpr) -> bool {
    use crate::toolbox::ConditionExpr;
    match cond {
        ConditionExpr::Compare { left, right, .. } => {
            value_expr_refers_to_step_player(left) || value_expr_refers_to_step_player(right)
        }
        ConditionExpr::Resolution(rc) => {
            value_expr_refers_to_step_player(&rc.left)
                || value_expr_refers_to_step_player(&rc.right)
        }
        ConditionExpr::Not(inner) => condition_expr_refers_to_step_player(inner),
        ConditionExpr::And(parts) | ConditionExpr::Or(parts) => {
            parts.iter().any(condition_expr_refers_to_step_player)
        }
        ConditionExpr::NonEmpty(q) => object_query_refers_to_step_player(q),
        ConditionExpr::AllMatch { query, filter, .. }
        | ConditionExpr::AnyMatch { query, filter } => {
            object_query_refers_to_step_player(query) || filter_refers_to_step_player(**filter)
        }
        _ => false,
    }
}

fn step_trigger_instruction_refers_to_step_player(inst: &crate::program::Instruction) -> bool {
    use crate::program::Instruction;
    match inst {
        Instruction::AdjustLife(spec) => {
            player_selector_refers_to_step_player(&spec.players)
                || match &spec.op {
                    crate::toolbox::LifeOp::Gain(e)
                    | crate::toolbox::LifeOp::Lose(e)
                    | crate::toolbox::LifeOp::GainHalfUnits(e)
                    | crate::toolbox::LifeOp::LoseHalfUnits(e)
                    | crate::toolbox::LifeOp::Set(e)
                    | crate::toolbox::LifeOp::Pay(e) => value_expr_refers_to_step_player(e),
                    crate::toolbox::LifeOp::Drain {
                        amount, gain_to, ..
                    } => {
                        value_expr_refers_to_step_player(amount)
                            || player_selector_refers_to_step_player(gain_to)
                    }
                    crate::toolbox::LifeOp::ExchangeTotals { other } => {
                        player_selector_refers_to_step_player(other)
                    }
                    crate::toolbox::LifeOp::ExchangeWithStat { object, .. } => {
                        object_query_refers_to_step_player(object)
                    }
                    _ => false,
                }
        }
        Instruction::DrawCards(spec) => {
            player_selector_refers_to_step_player(&spec.players)
                || value_expr_refers_to_step_player(&spec.amount)
                || spec
                    .library_owner
                    .as_ref()
                    .is_some_and(player_selector_refers_to_step_player)
        }
        Instruction::DealDamage(spec) => {
            matches!(
                &spec.amount,
                crate::program::DamageAmountSpec::Expr(e)
                    | crate::program::DamageAmountSpec::HalfUnits(e)
                    | crate::program::DamageAmountSpec::PiUnits(e)
                    if value_expr_refers_to_step_player(e)
            ) || match &spec.recipients {
                crate::toolbox::DamageTargetQuery::Objects(q) => {
                    object_query_refers_to_step_player(q)
                }
                crate::toolbox::DamageTargetQuery::Players(p) => {
                    player_selector_refers_to_step_player(p)
                }
                crate::toolbox::DamageTargetQuery::Both { objects, players } => {
                    object_query_refers_to_step_player(objects)
                        || player_selector_refers_to_step_player(players)
                }
                crate::toolbox::DamageTargetQuery::Relative(rel) => match rel.as_ref() {
                    crate::program::DamageRecipientsRef::Group(
                        crate::program::DamageGroup::AffectedPlayers(ap),
                    ) => affected_players_refers_to_step_player(*ap),
                    crate::program::DamageRecipientsRef::Group(
                        crate::program::DamageGroup::Filtered(f),
                    ) => filter_refers_to_step_player(*f),
                    crate::program::DamageRecipientsRef::Group(
                        crate::program::DamageGroup::FilteredAndPlayers { filter, players },
                    ) => {
                        filter_refers_to_step_player(*filter)
                            || affected_players_refers_to_step_player(*players)
                    }
                    _ => false,
                },
                _ => false,
            }
        }
        Instruction::ZoneOp(spec) => {
            object_query_refers_to_step_player(&spec.source)
                || match &spec.selection {
                    crate::toolbox::ZoneSelection::Prompt {
                        chooser, min, max, ..
                    } => {
                        player_selector_refers_to_step_player(chooser)
                            || value_expr_refers_to_step_player(min)
                            || value_expr_refers_to_step_player(max)
                    }
                    crate::toolbox::ZoneSelection::Random { count, chooser } => {
                        value_expr_refers_to_step_player(count)
                            || player_selector_refers_to_step_player(chooser)
                    }
                    crate::toolbox::ZoneSelection::All => false,
                }
                || match &spec.destination {
                    crate::toolbox::ZoneDest::Battlefield { controller, .. } => matches!(
                        controller,
                        crate::toolbox::ZoneController::Player(p)
                            if player_selector_refers_to_step_player(p)
                    ),
                    crate::toolbox::ZoneDest::Exile { viewer, .. } => viewer
                        .as_ref()
                        .is_some_and(player_selector_refers_to_step_player),
                    crate::toolbox::ZoneDest::LookOnly { viewer } => {
                        player_selector_refers_to_step_player(viewer)
                    }
                    _ => false,
                }
        }
        Instruction::MutateObject(spec) => {
            object_query_refers_to_step_player(&spec.source)
                || match &spec.selection {
                    crate::toolbox::ZoneSelection::Prompt { chooser, .. } => {
                        player_selector_refers_to_step_player(chooser)
                    }
                    _ => false,
                }
        }
        Instruction::MutatePlayer(spec) => player_selector_refers_to_step_player(&spec.players),
        Instruction::OptionalSequence { chooser, .. } => is_step_resolving_player(*chooser),
        Instruction::BranchCondition { condition, .. } => {
            condition_expr_refers_to_step_player(condition)
        }
        Instruction::ForEach { query, body, .. } => {
            object_query_refers_to_step_player(query)
                || step_trigger_body_refers_to_step_player(body)
        }
        Instruction::RepeatLoop(spec) => {
            step_trigger_body_refers_to_step_player(&spec.body)
                || spec
                    .continue_if
                    .as_ref()
                    .is_some_and(condition_expr_refers_to_step_player)
                || spec
                    .optional_repeat_by
                    .as_ref()
                    .is_some_and(player_selector_refers_to_step_player)
        }
        Instruction::FixedTargetClause(inner) | Instruction::EmitReflexiveTrigger { body: inner } => {
            step_trigger_body_refers_to_step_player(inner)
        }
        Instruction::PromptChoice(spec) => {
            player_selector_refers_to_step_player(&spec.chooser)
                || match &spec.domain {
                    crate::toolbox::PromptDomain::Objects { query, .. }
                    | crate::toolbox::PromptDomain::Partition { query, .. }
                    | crate::toolbox::PromptDomain::CounterKindOn { query } => {
                        object_query_refers_to_step_player(query)
                    }
                    crate::toolbox::PromptDomain::Players { selector, .. } => {
                        player_selector_refers_to_step_player(selector)
                    }
                    _ => false,
                }
        }
        Instruction::SearchLibrary { filter } => is_step_resolving_player(filter.searcher),
        Instruction::CreateTokens { creations } => creations.iter().any(|c| {
            matches!(c.recipients, crate::token::TokenRecipients::Player(rp) if is_step_resolving_player(rp))
                || value_expr_refers_to_step_player(&c.amount)
        }),
        Instruction::ApplyContinuous(spec) => {
            spec.selector
                .as_ref()
                .is_some_and(object_query_refers_to_step_player)
                || spec
                    .condition
                    .as_ref()
                    .is_some_and(condition_expr_refers_to_step_player)
                || spec
                    .as_emblem
                    .as_ref()
                    .is_some_and(player_selector_refers_to_step_player)
                || spec
                    .record_chosen_player
                    .as_ref()
                    .is_some_and(player_selector_refers_to_step_player)
                || match &spec.payload {
                    crate::toolbox::ContinuousPayload::SkipTurns { player, count } => {
                        player_selector_refers_to_step_player(player)
                            || value_expr_refers_to_step_player(count)
                    }
                    crate::toolbox::ContinuousPayload::SkipStep { player, .. }
                    | crate::toolbox::ContinuousPayload::PlayPermission { player, .. } => {
                        player_selector_refers_to_step_player(player)
                    }
                    crate::toolbox::ContinuousPayload::TemporaryRule(rule) => rule
                        .references_resolving_player(
                            crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                        ),
                    _ => false,
                }
        }
        _ => false,
    }
}

fn step_trigger_body_refers_to_step_player(body: &ExecutableBody) -> bool {
    body.instructions
        .iter()
        .any(step_trigger_instruction_refers_to_step_player)
        || body.triggered_modes.as_ref().is_some_and(|modes| {
            modes
                .options
                .iter()
                .any(step_trigger_body_refers_to_step_player)
        })
}

fn check_intervening_if(
    condition: Option<&crate::toolbox::ConditionExpr>,
    ability: &TriggeredAbility,
    source: &SupportedAppearance,
    controller: SeatId,
    occurrence_value: &RulesOccurrence,
    after: &RulesView<'_>,
) -> bool {
    check_intervening_if_with_ctx(
        condition,
        ability,
        source,
        controller,
        occurrence_value,
        after,
        (None, None, None),
    )
}

fn member_event_context(
    member: &TriggerCauseMember,
    after: &RulesView<'_>,
) -> (Option<ObjectId>, Option<SeatId>, Option<SeatId>) {
    let trigger_subject = match &member.related {
        TriggerRelated::ZoneChange { after: app, .. }
        | TriggerRelated::Discard { after: app, .. }
        | TriggerRelated::TokenCreated { after: app, .. } => Some(app.object.id()),
        TriggerRelated::CardDrawn { card, .. } => Some(*card),
        TriggerRelated::Combatant(id)
        | TriggerRelated::AttackedAlone(id)
        | TriggerRelated::TargetedPermanent(id)
        | TriggerRelated::CounterSource(id)
        | TriggerRelated::CounterDelta { object: id, .. }
        | TriggerRelated::StateTriggerSource(id)
        | TriggerRelated::Phased(id)
        | TriggerRelated::Mutated(id)
        | TriggerRelated::ManaSource(id)
        | TriggerRelated::MiracleRevealed(id)
        | TriggerRelated::LeftGame(id)
        | TriggerRelated::FinalSagaChapter { saga: id, .. }
        | TriggerRelated::SubtypeCombatDamage { creature: id, .. }
        | TriggerRelated::AttachedCreatureDamaged { creature: id, .. }
        | TriggerRelated::DamageDealtToPermanent { recipient: id, .. }
        | TriggerRelated::CombatDamageToPlaneswalker {
            planeswalker: id, ..
        }
        | TriggerRelated::CombatDamageToPlayer { source: id, .. } => Some(*id),
        TriggerRelated::SpellCast(cast) => Some(cast.spell().object.id()),
        TriggerRelated::StatusChange(ch) => Some(ch.after.id()),
        TriggerRelated::AttackGroup { creatures, .. } if creatures.len() == 1 => {
            creatures.first().copied()
        }
        _ => None,
    };
    let defending_player = match &member.related {
        TriggerRelated::AttackGroup {
            attacked,
            creatures,
        } => creatures
            .iter()
            .find_map(|id| after.combat.and_then(|c| c.last_known_defender(*id)))
            .or_else(|| match attacked {
                crate::targets::TargetRef::Player(seat) => Some(*seat),
                crate::targets::TargetRef::Object(obj) => after
                    .characteristics
                    .battle_protectors
                    .get(obj)
                    .copied()
                    .or_else(|| after.evaluated.get(*obj).and_then(|p| p.controller)),
                crate::targets::TargetRef::Stack(_) => None,
            }),
        TriggerRelated::Combatant(id) | TriggerRelated::AttackedAlone(id) => {
            after.combat.and_then(|c| c.last_known_defender(*id))
        }
        _ => None,
    };
    (trigger_subject, member.related_player, defending_player)
}

fn check_intervening_if_with_ctx(
    condition: Option<&crate::toolbox::ConditionExpr>,
    _ability: &TriggeredAbility,
    source: &SupportedAppearance,
    controller: SeatId,
    occurrence_value: &RulesOccurrence,
    after: &RulesView<'_>,
    event_ctx: (Option<ObjectId>, Option<SeatId>, Option<SeatId>),
) -> bool {
    let Some(cond) = condition else {
        return true;
    };
    let (trigger_subject, related_player, defending_player) = event_ctx;
    // CR 603.10a / 122.8: Leaves-the-battlefield intervening-if conditions like The Ozolith's
    // "if it had counters on it" must observe the departing permanent's pre-departure counters
    // before `retain_live` clears battlefield counter maps.
    let lki_state = match occurrence_value {
        RulesOccurrence::ZoneChange(change)
            if trigger_subject == Some(change.before.object.id())
                || trigger_subject == Some(change.after.object.id()) =>
        {
            change
                .before
                .battlefield_all_counters
                .as_ref()
                .filter(|m| !m.is_empty())
                .map(|counters| {
                    let mut st = after.characteristics.clone();
                    st.last_departed_counters
                        .insert(change.before.object.id(), counters.clone());
                    st.last_departed_counters
                        .insert(change.after.object.id(), counters.clone());
                    st
                })
        }
        _ => None,
    };
    let ctx = crate::characteristics::WorldEvalCtx {
        active_player: after.window.active_player(),
        step: after.step,
        participants: after.window.participants(),
        life: Some(after.life),
        combat: after.combat,
        cards: after.cards,
        programs: after.programs,
        state: lki_state.as_ref().unwrap_or(after.characteristics),
        objects: &after.evaluated.objects,
        source: source.object.id(),
        controller,
        name_rules: after.name_rules,
        trigger_subject,
        related_player,
        defending_player: defending_player.or_else(|| {
            after.combat.and_then(|c| {
                c.attacker(source.object.id())
                    .or_else(|| match source.attached_to {
                        Some(crate::targets::TargetRef::Object(host)) => c.attacker(host),
                        _ => None,
                    })
                    .map(crate::combat::AttackingCreature::defender)
            })
        }),
        mana: None,
    };
    let overlay = crate::characteristics::TriggerEvalOverlay {
        previous_turn_casts: after.previous_turn_casts,
        triggering_ability_is_mana: Some(matches!(
            occurrence_value,
            RulesOccurrence::ManaAbility { .. }
                | RulesOccurrence::ManaProduced { .. }
                | RulesOccurrence::ArtifactTappedForMana { .. }
                | RulesOccurrence::PermanentTappedForMana { .. }
        )),
        entered_spell_x: match occurrence_value {
            RulesOccurrence::ZoneChange(change) => Some(
                change
                    .before
                    .spell_x
                    .as_ref()
                    .and_then(|v| v.to_usize())
                    .and_then(|u| i64::try_from(u).ok())
                    .unwrap_or(0),
            ),
            _ => None,
        },
        die_roll_result: match occurrence_value {
            RulesOccurrence::DieRolled { result, .. }
            | RulesOccurrence::RolledToVisitAttractions { result, .. } => Some(*result),
            _ => None,
        },
    };
    crate::characteristics::eval_world_condition_expr_with_overlay(&ctx, cond, overlay)
}

pub(super) fn matches_evaluated_permanent(
    filter: ObjectFilter,
    source: &SupportedAppearance,
    controller: SeatId,
    candidate: &crate::characteristics::ObjectCharacteristics,
    after: &RulesView<'_>,
) -> bool {
    let clause_ok = |c: crate::program::ObjectClause| -> bool {
        let same = candidate.object == source.object.id();
        let source_ok = match c.source_relation {
            crate::program::SourceRelation::Any => true,
            crate::program::SourceRelation::SelfObject => same,
            crate::program::SourceRelation::AttachedToSelf => {
                source.attached_to == Some(crate::targets::TargetRef::Object(candidate.object))
            }
            crate::program::SourceRelation::OtherThanAttachedHost => {
                source.attached_to != Some(crate::targets::TargetRef::Object(candidate.object))
            }
            crate::program::SourceRelation::OtherThanAbilitySourceAndAttachedHost => {
                !same
                    && source.attached_to
                        != Some(crate::targets::TargetRef::Object(candidate.object))
            }
            crate::program::SourceRelation::OtherThanAbilitySource
            | crate::program::SourceRelation::OtherThanTriggerSource => !same,
            crate::program::SourceRelation::OtherThanBound(id) => candidate.object != id,
            crate::program::SourceRelation::SharingNameWithAbilitySource => after
                .name_rules
                .shares_name(&candidate.current_names, &source.current_names),
            crate::program::SourceRelation::OtherThanAbilitySourceSharingName => {
                !same
                    && after
                        .name_rules
                        .shares_name(&candidate.current_names, &source.current_names)
            }
            crate::program::SourceRelation::ChosenBySource => {
                after
                    .characteristics
                    .entry_chosen_permanent(source.object.id())
                    == Some(candidate.object)
            }
            crate::program::SourceRelation::NotPhasedOutWithSelf => !after
                .characteristics
                .was_phased_out_by_source(source.object.id(), candidate.object),
            crate::program::SourceRelation::NotPhasedOutWithBound(src) => !after
                .characteristics
                .was_phased_out_by_source(src, candidate.object),
            crate::program::SourceRelation::MatchesNamedAgendaSlot => after
                .characteristics
                .named_cards
                .get(&source.object.id())
                .and_then(|name| {
                    spellwake_contracts::names::EnglishCardName::new(name.clone()).ok()
                })
                .is_some_and(|card_name| {
                    after
                        .name_rules
                        .has_name(&candidate.current_names, &card_name)
                }),
            crate::program::SourceRelation::OtherThanTriggerSubject
            | crate::program::SourceRelation::OtherThanAbilitySourceAndTriggerSubject => false,
        };
        if !source_ok {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::OTHER_THAN_CHOSEN)
            && after
                .characteristics
                .entry_chosen_permanent(source.object.id())
                == Some(candidate.object)
        {
            return false;
        }
        let enchanted_player = match after
            .characteristics
            .attachments
            .get(&source.object.id())
            .copied()
            .or(source.attached_to)
        {
            Some(crate::targets::TargetRef::Player(seat)) => Some(seat),
            _ => None,
        };
        let controller_ok = match c.controller {
            crate::program::ControllerFilter::Any => true,
            crate::program::ControllerFilter::You => candidate.controller == Some(controller),
            crate::program::ControllerFilter::YourTeam => candidate
                .controller
                .is_some_and(|seat| crate::variants::are_teammates(after.teams, controller, seat)),
            crate::program::ControllerFilter::Opponent => {
                candidate.controller.is_some_and(|seat| {
                    player_matches(PlayerRelation::Opponent, controller, seat, after)
                })
            }
            crate::program::ControllerFilter::NotYou => candidate
                .controller
                .is_some_and(|seat| seat != controller && after.seats_within_roi(controller, seat)),
            crate::program::ControllerFilter::OwnerYou => candidate.owner == controller,
            crate::program::ControllerFilter::OwnerOpponent => {
                player_matches(PlayerRelation::Opponent, controller, candidate.owner, after)
            }
            crate::program::ControllerFilter::RelatedPlayer
            | crate::program::ControllerFilter::TargetPlayer
            | crate::program::ControllerFilter::TargetOpponent
            | crate::program::ControllerFilter::TargetPlayersTeam
            | crate::program::ControllerFilter::ActivePlayer
            | crate::program::ControllerFilter::DefendingPlayer
            | crate::program::ControllerFilter::FirstTargetController
            | crate::program::ControllerFilter::PlayerToLeft
            | crate::program::ControllerFilter::PlayerToRight
            | crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer
            | crate::program::ControllerFilter::PlayerToRightOfLoopPlayer
            | crate::program::ControllerFilter::NextPlayerInDirection(_) => false,
            crate::program::ControllerFilter::EnchantedPlayer => {
                enchanted_player.is_some_and(|seat| candidate.controller == Some(seat))
            }
            crate::program::ControllerFilter::Player(seat) => candidate.controller == Some(seat),
            crate::program::ControllerFilter::OpponentOf(Some(seat)) => candidate
                .controller
                .is_some_and(|cand| player_matches(PlayerRelation::Opponent, seat, cand, after)),
            crate::program::ControllerFilter::OpponentOf(None)
            | crate::program::ControllerFilter::OtherOpponent => false,
            crate::program::ControllerFilter::ChallengeDeck => {
                after.characteristics.challenge_deck_seat.is_some()
                    && candidate.controller == after.characteristics.challenge_deck_seat
            }
            crate::program::ControllerFilter::ChallengeHeroes => after
                .characteristics
                .challenge_deck_seat
                .is_some_and(|cd| candidate.controller.is_some_and(|c| c != cd)),
        };
        if !controller_ok {
            return false;
        }
        let owner_ok = match c.owner {
            crate::program::ControllerFilter::Any => true,
            crate::program::ControllerFilter::You | crate::program::ControllerFilter::OwnerYou => {
                candidate.owner == controller
            }
            crate::program::ControllerFilter::YourTeam => {
                crate::variants::are_teammates(after.teams, controller, candidate.owner)
            }
            crate::program::ControllerFilter::Opponent
            | crate::program::ControllerFilter::OwnerOpponent => {
                player_matches(PlayerRelation::Opponent, controller, candidate.owner, after)
            }
            crate::program::ControllerFilter::NotYou => candidate.owner != controller,
            crate::program::ControllerFilter::RelatedPlayer
            | crate::program::ControllerFilter::TargetPlayer
            | crate::program::ControllerFilter::TargetOpponent
            | crate::program::ControllerFilter::TargetPlayersTeam
            | crate::program::ControllerFilter::ActivePlayer
            | crate::program::ControllerFilter::DefendingPlayer
            | crate::program::ControllerFilter::FirstTargetController
            | crate::program::ControllerFilter::PlayerToLeft
            | crate::program::ControllerFilter::PlayerToRight
            | crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer
            | crate::program::ControllerFilter::PlayerToRightOfLoopPlayer
            | crate::program::ControllerFilter::NextPlayerInDirection(_) => false,
            crate::program::ControllerFilter::EnchantedPlayer => {
                enchanted_player == Some(candidate.owner)
            }
            crate::program::ControllerFilter::Player(seat) => candidate.owner == seat,
            crate::program::ControllerFilter::OpponentOf(Some(seat)) => {
                player_matches(PlayerRelation::Opponent, seat, candidate.owner, after)
            }
            crate::program::ControllerFilter::OpponentOf(None)
            | crate::program::ControllerFilter::OtherOpponent => false,
            crate::program::ControllerFilter::ChallengeDeck => {
                after.characteristics.challenge_deck_seat == Some(candidate.owner)
            }
            crate::program::ControllerFilter::ChallengeHeroes => after
                .characteristics
                .challenge_deck_seat
                .is_some_and(|cd| candidate.owner != cd),
        };
        if !owner_ok {
            return false;
        }
        if let Some(expected_token) = c.token
            && candidate.is_token != expected_token
        {
            return false;
        }
        if let Some(expected_tapped) = c.tapped
            && after
                .cards
                .get(candidate.object)
                .and_then(GameObject::tapped)
                != Some(expected_tapped)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::COMMANDER_ONLY)
            && candidate.commander_owner.is_none()
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::NOT_COMMANDER) && candidate.commander_owner.is_some()
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::DID_NOT_ATTACK_THIS_TURN)
            && after
                .characteristics
                .attacked_objects_this_turn
                .contains(&candidate.object)
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
            && !matches_source_entry_color(source.object.id(), &candidate.current_colors, after)
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
            && !matches_source_entry_type(
                source.object.id(),
                &candidate.current_creature_subtypes,
                &candidate.current_planeswalker_subtypes,
                &candidate.current_land_subtypes,
                after,
            )
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE)
            && matches_source_entry_type(
                source.object.id(),
                &candidate.current_creature_subtypes,
                &candidate.current_planeswalker_subtypes,
                &candidate.current_land_subtypes,
                after,
            )
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::MATCHES_CHOSEN_CARD_TYPE)
        {
            let chosen_type = match after
                .characteristics
                .entry_option_choices
                .get(&source.object.id())
                .copied()
            {
                Some(0) => Some(CardType::Artifact),
                Some(1) => Some(CardType::Battle),
                Some(2) => Some(CardType::Creature),
                Some(3) => Some(CardType::Enchantment),
                Some(4) => Some(CardType::Instant),
                Some(5) => Some(CardType::Land),
                Some(6) => Some(CardType::Planeswalker),
                Some(7) => Some(CardType::Sorcery),
                _ => None,
            };
            if !chosen_type.is_some_and(|ct| candidate.has_type(ct)) {
                return false;
            }
        }
        if c.flags.contains(ObjectFilterFlags::MATCHES_CHOSEN_NAME)
            && !after
                .characteristics
                .named_cards
                .get(&source.object.id())
                .is_some_and(|name| {
                    candidate.has_all_card_names
                        || spellwake_contracts::names::EnglishCardName::new(name.clone())
                            .ok()
                            .is_some_and(|card_name| {
                                after
                                    .name_rules
                                    .has_name(&candidate.current_names, &card_name)
                            })
                })
        {
            return false;
        }
        if let Some(exact) = c.exact_name()
            && !candidate.has_all_card_names
            && !exact.matches_with_rules(&candidate.current_names, after.name_rules)
        {
            return false;
        }
        if let Some(substr) = c.name_contains
            && !candidate.has_all_card_names
            && !substr.matches_with_rules(&candidate.current_names, after.name_rules)
        {
            return false;
        }
        if let Some(expansion) = c.originally_printed_in_expansion
            && !expansion.matches_object_names(&candidate.current_names)
        {
            return false;
        }
        if let Some(da) = c.draft_or_agenda() {
            use crate::program::DraftOrAgendaFilter;
            let src_id = source.object.id();
            let matched = match da {
                DraftOrAgendaFilter::NotedCardName(key) => {
                    candidate.current_names.iter().any(|n| {
                        after.characteristics.draft_notes.has_noted_card_name(
                            controller,
                            key.as_str(),
                            n.as_str(),
                        )
                    })
                }
                DraftOrAgendaFilter::NotedCreatureType(key) => {
                    after.characteristics.draft_notes.has_noted_creature_type(
                        controller,
                        key.as_str(),
                        &candidate.current_creature_subtypes,
                    )
                }
                DraftOrAgendaFilter::DraftColors(key) => {
                    let mask = after
                        .characteristics
                        .draft_notes
                        .noted_colors(controller, key.as_str());
                    candidate.current_colors.iter().any(|c| mask.contains(*c))
                }
                DraftOrAgendaFilter::ExiledWithCardsNamed(key) => after
                    .characteristics
                    .draft_notes
                    .is_exiled_with_named(controller, key.as_str(), candidate.object),
                DraftOrAgendaFilter::SourceDoubleAgendaAnyName
                | DraftOrAgendaFilter::SourceDoubleAgendaOtherName => {
                    let first = after.characteristics.named_cards.get(&src_id);
                    let second = after.characteristics.second_named_cards.get(&src_id);
                    first.is_some_and(|n| {
                        candidate
                            .current_names
                            .iter()
                            .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                    }) || second.is_some_and(|n| {
                        candidate
                            .current_names
                            .iter()
                            .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                    })
                }
                DraftOrAgendaFilter::TouchedBySourceFlip => after
                    .characteristics
                    .last_physical_flip_touched
                    .get(&src_id)
                    .is_some_and(|touched| touched.contains(&candidate.object)),
                other => after.characteristics.matches_extended_draft_filter(
                    other,
                    candidate,
                    Some(src_id),
                    None,
                    None,
                ),
            };
            if !matched {
                return false;
            }
        }
        if let Some(name_rule) = c.name_rule {
            let matched = if let Some(static_ok) =
                name_rule.matches_static(&candidate.current_names)
            {
                static_ok
            } else if matches!(
                name_rule,
                crate::program::NameRuleFilter::WordCountEqualsChosenNumber { slot: None, .. }
            ) {
                after
                    .characteristics
                    .entry_chosen_number(source.object.id())
                    .is_some_and(|chosen| {
                        name_rule
                            .matches_with_chosen_number(&candidate.current_names, i64::from(chosen))
                    })
            } else if name_rule.needs_chosen_letter() && name_rule.letter_binding().is_none() {
                after
                    .characteristics
                    .object_state_track_ints
                    .get(&(source.object.id(), "chosen_letter".to_string()))
                    .and_then(RulesInteger::to_usize)
                    .and_then(crate::program::decode_chosen_letter)
                    .is_some_and(|ch| name_rule.matches_with_letter(&candidate.current_names, ch))
            } else if let crate::program::NameRuleFilter::LetterCountCompareSource(op) = name_rule {
                after.evaluated.get(source.object.id()).is_some_and(|src| {
                    op.evaluate(
                        &RulesInteger::from_usize(crate::program::count_letters_in_names(
                            &candidate.current_names,
                        )),
                        &RulesInteger::from_usize(crate::program::count_letters_in_names(
                            &src.current_names,
                        )),
                    )
                })
            } else {
                false
            };
            if !matched {
                return false;
            }
        }
        if let Some(size) = c.creature_size {
            let Some(pt) = candidate.power_toughness.as_ref() else {
                return false;
            };
            if !size.matches_pt(&pt.derived.power, &pt.derived.toughness) {
                return false;
            }
        }
        if let Some(pf) = c.printing {
            let ok = after
                .characteristics
                .matches_printing_metadata_with_source(
                    pf,
                    candidate.printing_metadata.as_deref(),
                    candidate.extended_printing_metadata.as_deref(),
                    Some(candidate.object),
                    Some(source.object.id()),
                )
                .unwrap_or(false);
            if !ok {
                return false;
            }
        }
        if let Some(tf) = c.tabletop
            && !after.characteristics.matches_tabletop_filter(
                tf,
                Some(candidate.object),
                candidate.controller.or(Some(candidate.owner)),
                &candidate.current_colors,
            )
        {
            return false;
        }
        if c.extra_flags.contains(
            crate::program::ExtraObjectFlags::NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN,
        ) && after
            .characteristics
            .put_onto_battlefield_by_source_this_turn
            .get(&source.object.id())
            .is_some_and(|set| set.contains(&candidate.object))
        {
            return false;
        }
        if c.extra_flags
            .contains(crate::program::ExtraObjectFlags::IS_COMBINED)
            && !candidate.is_combined
        {
            return false;
        }
        if let Some(kind) = c.required_counter_kind
            && !after
                .characteristics
                .permanent_counter_count(candidate.object, kind)
                .is_positive()
        {
            return false;
        }
        if let Some(kind) = c.forbidden_counter_kind
            && after
                .characteristics
                .permanent_counter_count(candidate.object, kind)
                .is_positive()
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER)
            && !after
                .characteristics
                .counters(candidate.object)
                .plus_one
                .is_positive()
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER) && !candidate.has_any_counter {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS) && candidate.has_any_counter {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::DIED_THIS_TURN)
            && !after
                .characteristics
                .died_this_turn
                .contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN)
            && !after
                .characteristics
                .put_into_gy_this_turn
                .contains(&candidate.object)
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::PUT_INTO_GY_FROM_LIBRARY_THIS_TURN)
            && !after
                .characteristics
                .put_into_gy_from_library_this_turn
                .contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::KICKED)
            && !(after.characteristics.kicked.contains(&candidate.object)
                || after
                    .characteristics
                    .kicker_counts
                    .get(&candidate.object)
                    .is_some_and(|counts| !counts.is_empty()))
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::RENOWNED)
            && !after.characteristics.renowned.contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::SADDLED)
            && !after.characteristics.saddled.contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::MONSTROUS)
            && !after.characteristics.monstrous.contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::SUSPECTED)
            && !(candidate.suspected
                || after
                    .characteristics
                    .suspect_counters
                    .get(&candidate.object)
                    .is_some_and(RulesInteger::is_positive))
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::GOADED) {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::SOLVED)
            && !after
                .characteristics
                .solved_cases
                .contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::PREPARED)
            && !after.characteristics.prepared.contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::EXERTED)
            && !after
                .characteristics
                .exerted_objects_this_turn
                .contains(&candidate.object)
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::ENCHANTED)
            && !after.evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(crate::targets::TargetRef::Object(candidate.object))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    )
            })
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::NOT_ENCHANTED)
            && after.evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(crate::targets::TargetRef::Object(candidate.object))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    )
            })
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::EQUIPPED)
            && !after.evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(crate::targets::TargetRef::Object(candidate.object))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Equipment)
                    )
            })
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::NOT_EQUIPPED)
            && after.evaluated.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(crate::targets::TargetRef::Object(candidate.object))
                    && matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Equipment)
                    )
            })
        {
            return false;
        }
        if c.flags.contains(ObjectFilterFlags::MODIFIED) {
            let modified = candidate.has_any_counter
                || after.evaluated.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to
                            == Some(crate::targets::TargetRef::Object(candidate.object))
                        && (matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Equipment)
                        ) || (matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        ) && att.controller == candidate.controller))
                });
            if !modified {
                return false;
            }
        }
        c.matches_static_characteristics(candidate, &BTreeSet::new(), || {
            Some(candidate.defined.mana_value.clone())
        })
    };
    filter.any_clause(|&clause| clause_ok(clause))
}

trait AppearanceFilterExt {
    fn matches_appearance_with_names(
        self,
        source: &SupportedAppearance,
        controller: SeatId,
        object: &SupportedAppearance,
        after: &RulesView<'_>,
    ) -> bool;

    fn matches_appearance_with_views(
        self,
        source: &SupportedAppearance,
        controller: SeatId,
        object: &SupportedAppearance,
        after: &RulesView<'_>,
        stat_view: &RulesView<'_>,
    ) -> bool;
}

fn matches_source_entry_color(
    source_id: ObjectId,
    colors: &BTreeSet<crate::characteristics::Color>,
    view: &RulesView<'_>,
) -> bool {
    let chosen_mask = view.characteristics.entry_chosen_color_mask(source_id);
    if !chosen_mask.is_empty() {
        colors.iter().any(|color| chosen_mask.contains(*color))
    } else {
        view.evaluated
            .get(source_id)
            .and_then(|src| src.entry_color)
            .is_some_and(|color| colors.contains(&color))
    }
}

fn matches_source_entry_type(
    source_id: ObjectId,
    creature_subtypes: &BTreeSet<CreatureTypeId>,
    planeswalker_subtypes: &BTreeSet<crate::program::PlaneswalkerSubtype>,
    land_subtypes: &BTreeSet<crate::land::LandType>,
    view: &RulesView<'_>,
) -> bool {
    view.evaluated
        .get(source_id)
        .and_then(|src| src.entry_creature_type)
        .is_some_and(|kind| creature_subtypes.contains(&kind))
        || view
            .characteristics
            .entry_planeswalker_types
            .get(&source_id)
            .is_some_and(|pw| planeswalker_subtypes.contains(pw))
        || view
            .characteristics
            .entry_land_types
            .get(&source_id)
            .is_some_and(|lt| land_subtypes.contains(lt))
}

impl AppearanceFilterExt for ObjectFilter {
    fn matches_appearance_with_names(
        self,
        source: &SupportedAppearance,
        controller: SeatId,
        object: &SupportedAppearance,
        after: &RulesView<'_>,
    ) -> bool {
        self.matches_appearance_with_views(source, controller, object, after, after)
    }

    fn matches_appearance_with_views(
        self,
        source: &SupportedAppearance,
        controller: SeatId,
        object: &SupportedAppearance,
        after: &RulesView<'_>,
        stat_view: &RulesView<'_>,
    ) -> bool {
        // CR 801.7a / CR 801.2d: A trigger controlled by `controller` cannot observe an event
        // involving an object outside `controller`'s range of influence (evaluated on the
        // pre-event or post-event `stat_view`, including Battle protector exceptions).
        if !stat_view.characteristics.object_within_roi(
            stat_view.window.participants(),
            controller,
            object.object.id(),
            object.object.controller(),
            object.object.owner(),
        ) {
            return false;
        }
        let clause_ok = |mut clause: crate::program::ObjectClause| -> bool {
            let global_stat = clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_GLOBAL);
            let opponents_stat = clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_OPPONENTS);
            let cand_zone = object.object.zone();
            let cand_ctrl = object.object.controller();
            let in_stat_scope = |o: &crate::characteristics::ObjectCharacteristics| -> bool {
                if !stat_view.characteristics.object_within_roi(
                    stat_view.window.participants(),
                    controller,
                    o.object,
                    o.controller,
                    o.owner,
                ) {
                    return false;
                }
                if global_stat {
                    match cand_zone {
                        ObjectZone::Graveyard(_) => matches!(o.zone, ObjectZone::Graveyard(_)),
                        _ => o.zone == cand_zone,
                    }
                } else if opponents_stat {
                    o.zone == cand_zone
                        && o.controller.is_some_and(|c| {
                            stat_view.characteristics.is_opponent_of(
                                stat_view.window.participants(),
                                controller,
                                c,
                            )
                        })
                } else {
                    o.zone == cand_zone && o.controller == cand_ctrl
                }
            };
            if clause.flags.contains(ObjectFilterFlags::ENCHANTED)
                && !stat_view.evaluated.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to
                            == Some(crate::targets::TargetRef::Object(object.object.id()))
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        )
                })
            {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::NOT_ENCHANTED)
                && stat_view.evaluated.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to
                            == Some(crate::targets::TargetRef::Object(object.object.id()))
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        )
                })
            {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::EQUIPPED)
                && !stat_view.evaluated.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to
                            == Some(crate::targets::TargetRef::Object(object.object.id()))
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Equipment)
                        )
                })
            {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::NOT_EQUIPPED)
                && stat_view.evaluated.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to
                            == Some(crate::targets::TargetRef::Object(object.object.id()))
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Equipment)
                        )
                })
            {
                return false;
            }
            if clause.flags.contains(ObjectFilterFlags::MODIFIED) {
                let has_counter = stat_view
                    .evaluated
                    .objects
                    .get(&object.object.id())
                    .is_some_and(|v| v.has_any_counter);
                let modified = has_counter
                    || stat_view.evaluated.objects.values().any(|att| {
                        att.zone == ObjectZone::Battlefield
                            && att.attached_to
                                == Some(crate::targets::TargetRef::Object(object.object.id()))
                            && (matches!(
                                att.attachment_kind,
                                Some(crate::attachment::AttachmentKind::Equipment)
                            ) || (matches!(
                                att.attachment_kind,
                                Some(crate::attachment::AttachmentKind::Aura(_))
                            ) && att.controller == object.object.controller()))
                    });
                if !modified {
                    return false;
                }
            }
            if clause.flags.contains(ObjectFilterFlags::GREATEST_POWER) {
                let Some(pt) = object.current_power_toughness.as_ref() else {
                    return false;
                };
                let max_power = stat_view
                    .evaluated
                    .objects
                    .values()
                    .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
                    .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.power))
                    .max();
                if max_power != Some(&pt.power) {
                    return false;
                }
            }
            if clause.flags.contains(ObjectFilterFlags::LEAST_POWER) {
                let Some(pt) = object.current_power_toughness.as_ref() else {
                    return false;
                };
                let min_power = stat_view
                    .evaluated
                    .objects
                    .values()
                    .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
                    .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.power))
                    .min();
                if min_power != Some(&pt.power) {
                    return false;
                }
            }
            if clause.flags.contains(ObjectFilterFlags::GREATEST_TOUGHNESS) {
                let Some(pt) = object.current_power_toughness.as_ref() else {
                    return false;
                };
                let max_toughness = stat_view
                    .evaluated
                    .objects
                    .values()
                    .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
                    .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.toughness))
                    .max();
                if max_toughness != Some(&pt.toughness) {
                    return false;
                }
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_MANA_VALUE)
            {
                let Some(my_mv) = stat_view
                    .evaluated
                    .get(object.object.id())
                    .map(|c| &c.defined.mana_value)
                else {
                    return false;
                };
                let max_mv = stat_view
                    .evaluated
                    .objects
                    .values()
                    .filter(|o| {
                        in_stat_scope(o)
                            && clause.any_types.matches_any(&o.current_types)
                            && clause.required_types.matches_all(&o.current_types)
                            && clause.forbidden_types.matches_none(&o.current_types)
                    })
                    .map(|o| &o.defined.mana_value)
                    .max();
                if max_mv != Some(my_mv) {
                    return false;
                }
            }
            if clause.flags.contains(ObjectFilterFlags::DIED_THIS_TURN)
                && !after
                    .characteristics
                    .died_this_turn
                    .contains(&object.object.id())
            {
                return false;
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN)
                && !after
                    .characteristics
                    .put_into_gy_this_turn
                    .contains(&object.object.id())
            {
                return false;
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::PUT_INTO_GY_FROM_LIBRARY_THIS_TURN)
                && !after
                    .characteristics
                    .put_into_gy_from_library_this_turn
                    .contains(&object.object.id())
            {
                return false;
            }
            if let Some(exact) = clause.exact_name() {
                if !exact.matches_with_rules(&object.current_names, after.name_rules) {
                    return false;
                }
                clause.clear_exact_name();
            }
            if let Some(substr) = clause.name_contains {
                if !substr.matches_with_rules(&object.current_names, after.name_rules) {
                    return false;
                }
                clause.name_contains = None;
            }
            if let Some(kind) = clause.required_counter_kind
                && !matches!(
                    kind,
                    crate::effects::CounterKind::PlusOne | crate::effects::CounterKind::MinusOne
                )
            {
                let live_bf = after
                    .cards
                    .get(object.object.id())
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield);
                let has_counter = if live_bf {
                    after
                        .characteristics
                        .permanent_counter_count(object.object.id(), kind)
                        .is_positive()
                } else if object.object.zone() == ObjectZone::Battlefield {
                    // CR 603.10a: leaves-the-battlefield triggers inspect pre-event counters.
                    stat_view
                        .characteristics
                        .permanent_counter_count(object.object.id(), kind)
                        .is_positive()
                } else {
                    false
                };
                if !has_counter {
                    return false;
                }
                clause.required_counter_kind = None;
            }
            if let Some(kind) = clause.forbidden_counter_kind
                && !matches!(
                    kind,
                    crate::effects::CounterKind::PlusOne | crate::effects::CounterKind::MinusOne
                )
            {
                let live_bf = after
                    .cards
                    .get(object.object.id())
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield);
                let has_counter = if live_bf {
                    after
                        .characteristics
                        .permanent_counter_count(object.object.id(), kind)
                        .is_positive()
                } else if object.object.zone() == ObjectZone::Battlefield {
                    stat_view
                        .characteristics
                        .permanent_counter_count(object.object.id(), kind)
                        .is_positive()
                } else {
                    return false;
                };
                if has_counter {
                    return false;
                }
                clause.forbidden_counter_kind = None;
            }
            if matches!(
                clause.source_relation,
                crate::program::SourceRelation::SharingNameWithAbilitySource
                    | crate::program::SourceRelation::OtherThanAbilitySourceSharingName
            ) {
                if !after
                    .name_rules
                    .shares_name(&source.current_names, &object.current_names)
                {
                    return false;
                }
                clause.source_relation = if clause.source_relation
                    == crate::program::SourceRelation::OtherThanAbilitySourceSharingName
                {
                    crate::program::SourceRelation::OtherThanAbilitySource
                } else {
                    crate::program::SourceRelation::Any
                };
            }
            if clause.source_relation == crate::program::SourceRelation::ChosenBySource {
                if stat_view
                    .characteristics
                    .entry_chosen_permanent(source.object.id())
                    != Some(object.object.id())
                {
                    return false;
                }
                clause.source_relation = crate::program::SourceRelation::Any;
            }
            if clause.source_relation == crate::program::SourceRelation::NotPhasedOutWithSelf {
                if stat_view
                    .characteristics
                    .was_phased_out_by_source(source.object.id(), object.object.id())
                {
                    return false;
                }
                clause.source_relation = crate::program::SourceRelation::Any;
            }
            if let crate::program::SourceRelation::NotPhasedOutWithBound(src) =
                clause.source_relation
            {
                if stat_view
                    .characteristics
                    .was_phased_out_by_source(src, object.object.id())
                {
                    return false;
                }
                clause.source_relation = crate::program::SourceRelation::Any;
            }
            if clause.flags.contains(ObjectFilterFlags::OTHER_THAN_CHOSEN) {
                if stat_view
                    .characteristics
                    .entry_chosen_permanent(source.object.id())
                    == Some(object.object.id())
                {
                    return false;
                }
                clause.flags = clause.flags.without(ObjectFilterFlags::OTHER_THAN_CHOSEN);
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
            {
                if !matches_source_entry_color(source.object.id(), &object.colors, stat_view) {
                    return false;
                }
                clause.flags = clause
                    .flags
                    .without(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR);
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
            {
                if !matches_source_entry_type(
                    source.object.id(),
                    &object.creature_subtypes,
                    &object.planeswalker_subtypes,
                    &object.land_subtypes,
                    stat_view,
                ) {
                    return false;
                }
                clause.flags = clause
                    .flags
                    .without(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE);
            }
            if clause
                .flags
                .contains(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE)
            {
                if matches_source_entry_type(
                    source.object.id(),
                    &object.creature_subtypes,
                    &object.planeswalker_subtypes,
                    &object.land_subtypes,
                    stat_view,
                ) {
                    return false;
                }
                clause.flags = clause
                    .flags
                    .without(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE);
            }
            if let crate::program::ManaValueFilter::ExactGenericOnly { min, max } =
                clause.mana_value
            {
                let ok = stat_view
                    .cards
                    .get(object.object.id())
                    .and_then(|phys| {
                        stat_view.characteristics.copiable_definition_in_world(
                            phys,
                            stat_view.cards,
                            stat_view.programs,
                        )
                    })
                    .is_some_and(|(prog, _)| prog.has_exact_generic_mana_cost_in(min, max));
                if !ok {
                    return false;
                }
                clause.mana_value = crate::program::ManaValueFilter::Any;
            }
            ObjectFilter::Clause(clause).matches_appearance_with_teams(
                source,
                controller,
                object,
                stat_view.teams,
            )
        };
        self.any_clause(|&clause| clause_ok(clause))
    }
}

/// Match a trigger event against a single occurrence.
///
/// `TriggerEvent::AnyOf` is expanded iteratively in this tiny wrapper so the large
/// `match_single_trigger_event` body never recurses on itself and never stacks multiple
/// giant frames on `AnyOf` ETB/dies/step triggers.
#[allow(clippy::too_many_arguments)]
pub(super) fn match_trigger_event(
    event: &TriggerEvent,
    intervening_if: Option<&crate::toolbox::ConditionExpr>,
    ability: &TriggeredAbility,
    source: &SupportedAppearance,
    controller: SeatId,
    occurrence: &EventOccurrence,
    event_occurrences: &[EventOccurrence],
    event_cause: &EventCause,
    object: ObjectId,
    ability_id: TriggeredAbilityId,
    granting_effect: Option<crate::characteristics::EffectInstanceKey>,
    before: &RulesView<'_>,
    after: &RulesView<'_>,
    members: &mut Vec<TriggerCauseMember>,
) -> Result<(), TriggerError> {
    if let TriggerEvent::AnyOf(sub_events) = event {
        let start_len = members.len();
        let mut stack: Vec<&TriggerEvent> = sub_events.iter().rev().collect();
        while let Some(sub) = stack.pop() {
            if let TriggerEvent::AnyOf(nested) = sub {
                stack.extend(nested.iter().rev());
                continue;
            }
            match_single_trigger_event(
                sub,
                intervening_if,
                ability,
                source,
                controller,
                occurrence,
                event_occurrences,
                event_cause,
                object,
                ability_id,
                granting_effect,
                before,
                after,
                members,
            )?;
            if members.len() > start_len {
                break;
            }
        }
        return Ok(());
    }
    match_single_trigger_event(
        event,
        intervening_if,
        ability,
        source,
        controller,
        occurrence,
        event_occurrences,
        event_cause,
        object,
        ability_id,
        granting_effect,
        before,
        after,
        members,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn match_single_trigger_event(
    event: &TriggerEvent,
    intervening_if: Option<&crate::toolbox::ConditionExpr>,
    ability: &TriggeredAbility,
    source: &SupportedAppearance,
    controller: SeatId,
    occurrence: &EventOccurrence,
    event_occurrences: &[EventOccurrence],
    event_cause: &EventCause,
    object: ObjectId,
    ability_id: TriggeredAbilityId,
    granting_effect: Option<crate::characteristics::EffectInstanceKey>,
    before: &RulesView<'_>,
    after: &RulesView<'_>,
    members: &mut Vec<TriggerCauseMember>,
) -> Result<(), TriggerError> {
    let value = &occurrence.value;
    if let Some(crate::program::CastCopyKeyword::Replicate(i)) = ability.cast_copy_keyword()
        && let RulesOccurrence::CastCompleted(cast) = value
        && !cast
            .copy_source
            .as_ref()
            .is_some_and(|s| s.replicated(i).is_positive())
    {
        return Ok(());
    }
    let deferred_if = intervening_if.is_some_and(trigger_condition_needs_event_context);
    if !deferred_if
        && !check_intervening_if(intervening_if, ability, source, controller, value, after)
    {
        return Ok(());
    }
    let start_len = members.len();

    match event {
        TriggerEvent::AttractionVisited => {
            if let RulesOccurrence::AttractionVisited { player, attraction } = value
                && *player == controller
                && *attraction == source.object.id()
                && source.object.zone() == ObjectZone::Battlefield
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*player),
                    related: TriggerRelated::StateTriggerSource(source.object.id()),
                });
            }
        }
        TriggerEvent::ContraptionCranked => {
            if let RulesOccurrence::ContraptionCranked {
                player,
                contraption,
            } = value
                && *player == controller
                && *contraption == source.object.id()
                && source.object.zone() == ObjectZone::Battlefield
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*player),
                    related: TriggerRelated::StateTriggerSource(source.object.id()),
                });
            }
        }
        TriggerEvent::PutSticker {
            player,
            kind,
            subject,
        } => {
            if let RulesOccurrence::StickerPut {
                player: actor,
                object: target,
                kind: placed_kind,
            } = value
                && player_matches(*player, controller, *actor, after)
                && kind.matches(*placed_kind)
                && let Some(app) = after.appearance(*target)
                && subject.matches_appearance_with_names(source, controller, &app, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*actor),
                    related: TriggerRelated::ManaSource(*target),
                });
            }
        }
        TriggerEvent::EnchantedZoneChanged {
            enter,
            leave,
            subject,
        } => {
            if let RulesOccurrence::ZoneChange(change) = value
                && !change.before.object.is_token()
                && !change.after.object.is_token()
                && change.before.object.zone() != change.after.object.zone()
            {
                let zone_owner = match source.attached_to {
                    Some(crate::targets::TargetRef::Player(seat)) => seat,
                    _ => controller,
                };
                let zone_matches = |z: ObjectZone| -> bool {
                    if let Some(tag) = after
                        .characteristics
                        .entry_option_choices
                        .get(&source.object.id())
                        .copied()
                    {
                        match tag {
                            0 => z == ObjectZone::Battlefield,
                            1 => z == ObjectZone::Command,
                            2 => z == ObjectZone::Exile,
                            3 => z == ObjectZone::Stack,
                            4 => z == ObjectZone::Graveyard(zone_owner),
                            5 => z == ObjectZone::Hand(zone_owner),
                            6 => z == ObjectZone::Library(zone_owner),
                            _ => false,
                        }
                    } else {
                        false
                    }
                };
                let entered = *enter && zone_matches(change.after.object.zone());
                let left = *leave && zone_matches(change.before.object.zone());
                if (entered || left)
                    && subject.matches_appearance_with_names(
                        source,
                        controller,
                        &change.after,
                        after,
                    )
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(change.after.object.owner()),
                        related: TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        },
                    });
                }
            }
        }
        TriggerEvent::PlayerCountersChanged {
            player,
            kind,
            added,
        } => {
            let matched = match value {
                RulesOccurrence::PlayerCounterChanged {
                    player: actor,
                    kind: seen_kind,
                    before: old_cnt,
                    after: new_cnt,
                } => Some((*actor, *seen_kind, old_cnt, new_cnt)),
                RulesOccurrence::ExperienceCountersChanged {
                    player: actor,
                    before: old_cnt,
                    after: new_cnt,
                } => Some((
                    *actor,
                    crate::effects::CounterKind::Experience,
                    old_cnt,
                    new_cnt,
                )),
                RulesOccurrence::PlayerPoisoned {
                    player: actor,
                    before: old_cnt,
                    after: new_cnt,
                    ..
                } => Some((
                    *actor,
                    crate::effects::CounterKind::Poison,
                    old_cnt,
                    new_cnt,
                )),
                _ => None,
            };
            if let Some((actor, seen_kind, old_cnt, new_cnt)) = matched
                && kind.is_none_or(|want| want == seen_kind)
                && if *added {
                    new_cnt > old_cnt
                } else {
                    new_cnt < old_cnt
                }
                && player_scope_matches(*player, source, controller, actor, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(actor),
                    related: TriggerRelated::StateTriggerSource(source.object.id()),
                });
            }
        }
        TriggerEvent::DealsExcessDamage {
            source: source_filter,
            recipient,
            combat_only,
        } => {
            let RulesOccurrence::DamageDealt {
                damage,
                kind,
                source_subtypes,
                ..
            } = value
            else {
                return Ok(());
            };
            match combat_only {
                Some(true) if *kind != DamageKind::Combat => return Ok(()),
                Some(false) if *kind != DamageKind::Noncombat => return Ok(()),
                _ => {}
            }
            let has_excess = match damage.target {
                DamageRecipient::Player(_) => false,
                DamageRecipient::Creature(id) => {
                    let deathtouch = match damage.source.id() {
                        crate::damage::DamageSourceId::Object(dealer) => {
                            before.evaluated.get(dealer).is_some_and(|s| {
                                s.has_keyword(crate::characteristics::KeywordAbility::Deathtouch)
                            })
                        }
                        _ => false,
                    };
                    let before_marks = before.marks.get(&id).cloned().unwrap_or_else(|| 0.into());
                    let excess = if deathtouch {
                        if before_marks.is_positive() {
                            damage.amount.clone()
                        } else {
                            damage.amount.minus(&1.into()).max(0.into())
                        }
                    } else {
                        before
                            .evaluated
                            .get(id)
                            .and_then(|o| o.power_toughness.as_ref())
                            .map_or_else(
                                || 0.into(),
                                |pt| {
                                    let lethal =
                                        pt.derived.toughness.minus(&before_marks).max(0.into());
                                    damage.amount.minus(&lethal).max(0.into())
                                },
                            )
                    };
                    excess.is_positive()
                        || after
                            .characteristics
                            .excess_damage_received_this_turn
                            .contains_key(&id)
                }
                DamageRecipient::Planeswalker(id) => {
                    let before_loyalty = before
                        .characteristics
                        .loyalty
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    damage.amount.minus(&before_loyalty).is_positive()
                        || after
                            .characteristics
                            .excess_damage_received_this_turn
                            .contains_key(&id)
                }
                DamageRecipient::Battle(id) => {
                    let before_defense = before
                        .characteristics
                        .defense
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    damage.amount.minus(&before_defense).is_positive()
                        || after
                            .characteristics
                            .excess_damage_received_this_turn
                            .contains_key(&id)
                }
            };
            if !has_excess {
                return Ok(());
            }
            let source_ok = match damage.source.id() {
                crate::damage::DamageSourceId::Object(dealer) => {
                    if *source_filter == ObjectFilter::self_object() {
                        dealer == source.object.id()
                    } else if *source_filter == ObjectFilter::any().attached_to_self() {
                        source.attached_to == Some(crate::targets::TargetRef::Object(dealer))
                    } else if *source_filter == ObjectFilter::any() {
                        true
                    } else if *source_filter == ObjectFilter::any().controlled() {
                        damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else if let Some(view) = after.evaluated.get(dealer) {
                        matches_evaluated_permanent(*source_filter, source, controller, view, after)
                    } else if let Some(view) = before.evaluated.get(dealer) {
                        matches_evaluated_permanent(
                            *source_filter,
                            source,
                            controller,
                            view,
                            before,
                        )
                    } else {
                        damage_source_matches_object_filter(
                            *source_filter,
                            dealer,
                            damage,
                            source,
                            controller,
                            after,
                        )
                    }
                }
                _ => {
                    if *source_filter == ObjectFilter::any() {
                        true
                    } else if *source_filter == ObjectFilter::any().controlled() {
                        damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else {
                        *recipient == DamageTriggerRecipient::Controller
                            && match source_filter {
                                ObjectFilter::Clause(c) => match c.subtypes {
                                    SubtypeFilter::Has(k) => source_subtypes.contains(&k),
                                    SubtypeFilter::Lacks(k) => !source_subtypes.contains(&k),
                                    SubtypeFilter::AnyOf(ks) => {
                                        ks.iter().any(|k| source_subtypes.contains(k))
                                    }
                                    SubtypeFilter::NoneOf(ks) => {
                                        ks.iter().all(|k| !source_subtypes.contains(k))
                                    }
                                    SubtypeFilter::Any => true,
                                    _ => false,
                                },
                                ObjectFilter::Either(_, _) | ObjectFilter::AnyOf { .. } => false,
                            }
                    }
                }
            };
            if !source_ok {
                return Ok(());
            }
            let rec_ok = match *recipient {
                DamageTriggerRecipient::Any => true,
                DamageTriggerRecipient::Creature => {
                    matches!(damage.target, DamageRecipient::Creature(_))
                }
                DamageTriggerRecipient::Planeswalker => {
                    matches!(damage.target, DamageRecipient::Planeswalker(_))
                }
                DamageTriggerRecipient::Battle => {
                    matches!(damage.target, DamageRecipient::Battle(_))
                }
                DamageTriggerRecipient::PlayerOrPlaneswalker => {
                    matches!(damage.target, DamageRecipient::Planeswalker(_))
                }
                DamageTriggerRecipient::PlayerOrBattle
                | DamageTriggerRecipient::OpponentOrBattle => {
                    matches!(damage.target, DamageRecipient::Battle(_))
                }
                DamageTriggerRecipient::PlaneswalkerOrBattle
                | DamageTriggerRecipient::PlayerPlaneswalkerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Planeswalker(_) | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::OpponentOrPlaneswalker => matches!(
                    damage.target,
                    DamageRecipient::Planeswalker(id)
                        if after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .is_some_and(|c| player_matches(
                                PlayerRelation::Opponent,
                                controller,
                                c,
                                after
                            ))
                ),
                DamageTriggerRecipient::ControllerOrPlaneswalker => matches!(
                    damage.target,
                    DamageRecipient::Planeswalker(id)
                        if after.evaluated.get(id).and_then(|p| p.controller) == Some(controller)
                ),
                DamageTriggerRecipient::SelfObject => matches!(
                    damage.target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if id == source.object.id()
                ),
                DamageTriggerRecipient::MatchingObject(filter) => damage_recipient_matches_object(
                    damage.target,
                    filter,
                    source,
                    controller,
                    after,
                )
                .is_some(),
                DamageTriggerRecipient::ControllerOrMatchingPermanent(filter) => {
                    damage.target == DamageRecipient::Player(controller)
                        || damage_recipient_matches_object(
                            damage.target,
                            filter,
                            source,
                            controller,
                            after,
                        )
                        .is_some()
                }
                DamageTriggerRecipient::SourceOwner => matches!(
                    damage.target,
                    DamageRecipient::Player(p) if damage_source_owner(damage, after) == Some(p)
                ),
                DamageTriggerRecipient::Grantor(seat) => matches!(
                    damage.target,
                    DamageRecipient::Player(p) if seat == Some(p)
                ),
                DamageTriggerRecipient::TargetOfSource => {
                    damage_recipient_is_target_of_source(damage, after)
                }
                DamageTriggerRecipient::AttachedPermanent => matches!(
                    damage.target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if source.attached_to == Some(crate::targets::TargetRef::Object(id))
                ),
                DamageTriggerRecipient::AnyPlayer
                | DamageTriggerRecipient::Opponent
                | DamageTriggerRecipient::OtherPlayer
                | DamageTriggerRecipient::Controller
                | DamageTriggerRecipient::EnchantedPlayer
                | DamageTriggerRecipient::ChallengeDeck
                | DamageTriggerRecipient::ChallengeHeroes => false,
            };
            if rec_ok
                && let DamageRecipient::Creature(id)
                | DamageRecipient::Planeswalker(id)
                | DamageRecipient::Battle(id) = damage.target
            {
                let (related_player, related) =
                    if *recipient == DamageTriggerRecipient::AttachedPermanent {
                        let src_ctrl = damage.source.controller();
                        (Some(src_ctrl), damage_cause(damage, src_ctrl))
                    } else {
                        (
                            after
                                .evaluated
                                .get(id)
                                .and_then(|p| p.controller)
                                .or(Some(controller)),
                            TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        )
                    };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player,
                    related,
                });
            }
        }
        TriggerEvent::PlayerTapsPermanent { actor, subject } => {
            if let RulesOccurrence::StatusChange { change, .. } = value
                && change.before.zone() == ObjectZone::Battlefield
                && change.after.zone() == ObjectZone::Battlefield
                && change.before.id() == change.after.id()
                && change.before.tapped() == Some(false)
                && change.after.tapped() == Some(true)
            {
                let obj = after
                    .appearance(change.after.id())
                    .ok_or(TriggerError::InvalidWorld)?;
                let tap_actor = match event_cause {
                    EventCause::Instruction { entry, .. }
                    | EventCause::ActivatedAbilityCost { entry, .. }
                    | EventCause::ActivatedAbilityCompleted { entry, .. }
                    | EventCause::CastObjectPayment { entry, .. }
                    | EventCause::CastAnnouncement { entry }
                    | EventCause::CastCompleted { entry } => after
                        .window
                        .entries()
                        .iter()
                        .chain(after.window.resolving())
                        .chain(before.window.entries().iter())
                        .chain(before.window.resolving())
                        .find(|item| item.id() == *entry)
                        .map(crate::stack_window::StackEntry::controller)
                        .or_else(|| obj.object.controller())
                        .unwrap_or_else(|| obj.object.owner()),
                    EventCause::LandPlay { actor: seat }
                    | EventCause::TurnFaceUp { actor: seat, .. }
                    | EventCause::Foretell { actor: seat, .. }
                    | EventCause::Suspend { actor: seat, .. }
                    | EventCause::EncounterEnded { actor: seat }
                    | EventCause::RollPlanarDie { actor: seat }
                    | EventCause::DiscardSpecialAction { actor: seat, .. }
                    | EventCause::Plot { actor: seat, .. } => *seat,
                    EventCause::ManaAbilityCost { source: src_id, .. }
                    | EventCause::ManaAbilityActivated { source: src_id, .. } => after
                        .evaluated
                        .get(*src_id)
                        .and_then(|v| v.controller)
                        .or_else(|| obj.object.controller())
                        .unwrap_or_else(|| obj.object.owner()),
                    _ => obj
                        .object
                        .controller()
                        .unwrap_or_else(|| obj.object.owner()),
                };
                if player_scope_matches(*actor, source, controller, tap_actor, after)
                    && subject.matches_appearance_with_names(source, controller, &obj, after)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(tap_actor),
                        related: TriggerRelated::StatusChange(change.clone()),
                    });
                }
            }
        }
        TriggerEvent::StateThreshold(threshold) => {
            if matches!(
                value,
                RulesOccurrence::CounterThresholdMet {
                    object: found,
                    definition,
                    grant,
                    ..
                } | RulesOccurrence::SubtypeThresholdMet {
                    object: found,
                    definition,
                    grant,
                } | RulesOccurrence::StateConditionMet {
                    object: found,
                    definition,
                    grant,
                } if *found == object && *definition == ability_id && *grant == granting_effect
            ) {
                let related = match threshold {
                    StateThresholdKind::SourceCounters { .. } => {
                        TriggerRelated::CounterSource(object)
                    }
                    StateThresholdKind::ControlledSubtype { .. }
                    | StateThresholdKind::Eval(_)
                    | StateThresholdKind::SharedStartingLetter { .. } => {
                        TriggerRelated::StateTriggerSource(object)
                    }
                };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(controller),
                    related,
                });
            }
        }
        TriggerEvent::CountersChanged { subject, kind } => match kind {
            CounterTriggerKind::NthCounterPlaced {
                kind: req_kind,
                threshold,
            } => {
                let target_threshold = RulesInteger::from(i64::from(*threshold));
                let transition: Option<(ObjectId, &RulesInteger, &RulesInteger)> = match value {
                    RulesOccurrence::CountersPlaced {
                        object,
                        before: old_pt,
                        after: new_pt,
                        ..
                    } => match req_kind {
                        crate::effects::CounterKind::PlusOne => {
                            Some((*object, &old_pt.plus_one, &new_pt.plus_one))
                        }
                        crate::effects::CounterKind::MinusOne => {
                            Some((*object, &old_pt.minus_one, &new_pt.minus_one))
                        }
                        _ => None,
                    },
                    RulesOccurrence::PermanentCounterChanged {
                        object,
                        kind: occ_kind,
                        before: old_cnt,
                        after: new_cnt,
                    } if occ_kind == req_kind => Some((*object, old_cnt, new_cnt)),
                    RulesOccurrence::LoreCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                        ..
                    } if *req_kind == crate::effects::CounterKind::Lore => {
                        Some((*object, old_cnt, new_cnt))
                    }
                    RulesOccurrence::ChargeCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if *req_kind == crate::effects::CounterKind::Charge => {
                        Some((*object, old_cnt, new_cnt))
                    }
                    RulesOccurrence::StorageCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if *req_kind == crate::effects::CounterKind::Storage => {
                        Some((*object, old_cnt, new_cnt))
                    }
                    RulesOccurrence::LoyaltyCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if *req_kind == crate::effects::CounterKind::Loyalty => {
                        Some((*object, old_cnt, new_cnt))
                    }
                    _ => None,
                };
                if let Some((object_id, old_cnt, new_cnt)) = transition
                    && *old_cnt < target_threshold
                    && *new_cnt >= target_threshold
                    && let Some(appearance) = after.appearance(object_id)
                    && subject.matches_appearance_with_names(source, controller, &appearance, after)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: appearance.object.controller().or(Some(controller)),
                        related: TriggerRelated::CounterSource(object_id),
                    });
                }
            }
            CounterTriggerKind::SagaChapter(number) => {
                let chapter = RulesInteger::from(i64::from(*number));
                if let RulesOccurrence::LoreCountersChanged {
                    object: target,
                    before,
                    after: count,
                    exact_chapter_only,
                } = value
                    && *target == source.object.id()
                    && *before < chapter
                    && *count >= chapter
                    && (!exact_chapter_only || *count == chapter)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::SagaChapter { number: *number },
                    });
                }
            }
            CounterTriggerKind::LastDefenseRemoved => {
                if let RulesOccurrence::PermanentCounterChanged {
                    object: target,
                    kind: crate::effects::CounterKind::Defense,
                    before,
                    after: count,
                } = value
                    && *target == source.object.id()
                    && before.is_positive()
                    && !count.is_positive()
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::CounterSource(*target),
                    });
                }
            }
            CounterTriggerKind::LastCounterRemoved(req_kind) => {
                let removed_last: Option<ObjectId> = match value {
                    RulesOccurrence::PermanentCounterChanged {
                        object,
                        kind: occ_kind,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind.is_none_or(|want| want == *occ_kind)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    RulesOccurrence::PowerToughnessCountersRemoved {
                        object,
                        before: old_pt,
                        after: new_pt,
                    } => {
                        let hit = match req_kind {
                            None => {
                                (old_pt.plus_one.is_positive() && !new_pt.plus_one.is_positive())
                                    || (old_pt.minus_one.is_positive()
                                        && !new_pt.minus_one.is_positive())
                            }
                            Some(crate::effects::CounterKind::PlusOne) => {
                                old_pt.plus_one.is_positive() && !new_pt.plus_one.is_positive()
                            }
                            Some(crate::effects::CounterKind::MinusOne) => {
                                old_pt.minus_one.is_positive() && !new_pt.minus_one.is_positive()
                            }
                            Some(_) => false,
                        };
                        hit.then_some(*object)
                    }
                    RulesOccurrence::LoreCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                        ..
                    } if req_kind.is_none_or(|want| want == crate::effects::CounterKind::Lore)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    RulesOccurrence::ChargeCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind
                        .is_none_or(|want| want == crate::effects::CounterKind::Charge)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    RulesOccurrence::StorageCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind
                        .is_none_or(|want| want == crate::effects::CounterKind::Storage)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    RulesOccurrence::LoyaltyCountersChanged {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind
                        .is_none_or(|want| want == crate::effects::CounterKind::Loyalty)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    RulesOccurrence::TimeCounterRemoved {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind.is_none_or(|want| want == crate::effects::CounterKind::Time)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    RulesOccurrence::FadeCounterRemoved {
                        object,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind.is_none_or(|want| want == crate::effects::CounterKind::Fade)
                        && old_cnt.is_positive()
                        && !new_cnt.is_positive() =>
                    {
                        Some(*object)
                    }
                    _ => None,
                };
                if let Some(target_id) = removed_last
                    && after
                        .appearance(target_id)
                        .or_else(|| before.appearance(target_id))
                        .is_some_and(|app| {
                            subject.matches_appearance_with_names(source, controller, &app, after)
                        })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::CounterSource(target_id),
                    });
                }
            }
            CounterTriggerKind::CounterChanged {
                kind: req_kind,
                added: req_added,
                by_controller_only,
            } => {
                let actor_matches = |before_zone: ObjectZone, after_ctrl: Option<SeatId>| -> bool {
                    if !*by_controller_only {
                        return true;
                    }
                    let actor = if before_zone != ObjectZone::Battlefield {
                        after_ctrl
                    } else {
                        match event_cause {
                            EventCause::TurnFaceUp { actor, .. } => Some(*actor),
                            EventCause::Instruction { entry, .. }
                            | EventCause::ActivatedAbilityCost { entry, .. } => after
                                .window
                                .entries()
                                .iter()
                                .chain(after.window.resolving())
                                .find(|item| item.id() == *entry)
                                .map(|item| item.controller()),
                            _ => None,
                        }
                    };
                    actor == Some(controller)
                };
                match value {
                    RulesOccurrence::CountersPlaced {
                        object: recipient,
                        before_appearance,
                        after_appearance,
                        added,
                        ..
                    } if *req_added
                        && match req_kind {
                            None => added.plus_one.is_positive() || added.minus_one.is_positive(),
                            Some(crate::effects::CounterKind::PlusOne) => {
                                added.plus_one.is_positive()
                            }
                            Some(crate::effects::CounterKind::MinusOne) => {
                                added.minus_one.is_positive()
                            }
                            Some(_) => false,
                        }
                        && subject.matches_appearance_with_names(
                            source,
                            controller,
                            after_appearance,
                            after,
                        )
                        && actor_matches(
                            before_appearance.object.zone(),
                            after_appearance.object.controller(),
                        ) =>
                    {
                        let delta = match req_kind {
                            None => added.plus_one.plus(&added.minus_one),
                            Some(crate::effects::CounterKind::PlusOne) => added.plus_one.clone(),
                            Some(crate::effects::CounterKind::MinusOne) => added.minus_one.clone(),
                            Some(_) => 0.into(),
                        };
                        let placed_kind = match req_kind {
                            Some(k) => Some(*k),
                            None if added.plus_one.is_positive()
                                && !added.minus_one.is_positive() =>
                            {
                                Some(crate::effects::CounterKind::PlusOne)
                            }
                            None if added.minus_one.is_positive()
                                && !added.plus_one.is_positive() =>
                            {
                                Some(crate::effects::CounterKind::MinusOne)
                            }
                            None => None,
                        };
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta,
                                kind: placed_kind,
                            },
                        });
                    }
                    RulesOccurrence::PowerToughnessCountersRemoved {
                        object: recipient,
                        before: old_pt,
                        after: new_pt,
                    } if !*req_added
                        && after
                            .appearance(*recipient)
                            .or_else(|| before.appearance(*recipient))
                            .is_some_and(|app| {
                                subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                    && actor_matches(app.object.zone(), app.object.controller())
                            }) =>
                    {
                        let removed_plus = old_pt.plus_one.minus(&new_pt.plus_one).max(0.into());
                        let removed_minus = old_pt.minus_one.minus(&new_pt.minus_one).max(0.into());
                        let delta = match req_kind {
                            None => removed_plus.plus(&removed_minus),
                            Some(crate::effects::CounterKind::PlusOne) => removed_plus,
                            Some(crate::effects::CounterKind::MinusOne) => removed_minus,
                            Some(_) => 0.into(),
                        };
                        if delta.is_positive() {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(controller),
                                related: TriggerRelated::CounterDelta {
                                    object: *recipient,
                                    delta,
                                    kind: *req_kind,
                                },
                            });
                        }
                    }
                    RulesOccurrence::PermanentCounterChanged {
                        object: recipient,
                        kind,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind.is_none_or(|k| k == *kind)
                        && (if *req_added {
                            new_cnt > old_cnt
                        } else {
                            new_cnt < old_cnt
                        })
                        && after
                            .appearance(*recipient)
                            .or_else(|| before.appearance(*recipient))
                            .is_some_and(|app| {
                                subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                    && actor_matches(app.object.zone(), app.object.controller())
                            }) =>
                    {
                        let delta = if *req_added {
                            new_cnt.minus(old_cnt)
                        } else {
                            old_cnt.minus(new_cnt)
                        };
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta,
                                kind: Some(*kind),
                            },
                        });
                    }
                    RulesOccurrence::ChargeCountersChanged {
                        object: recipient,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind.is_none_or(|k| k == crate::effects::CounterKind::Charge)
                        && (if *req_added {
                            new_cnt > old_cnt
                        } else {
                            new_cnt < old_cnt
                        })
                        && after
                            .appearance(*recipient)
                            .or_else(|| before.appearance(*recipient))
                            .is_some_and(|app| {
                                subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                    && actor_matches(app.object.zone(), app.object.controller())
                            }) =>
                    {
                        let delta = if *req_added {
                            new_cnt.minus(old_cnt)
                        } else {
                            old_cnt.minus(new_cnt)
                        };
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta,
                                kind: Some(crate::effects::CounterKind::Charge),
                            },
                        });
                    }
                    RulesOccurrence::LoyaltyCountersChanged {
                        object: recipient,
                        before: old_cnt,
                        after: new_cnt,
                    } if req_kind.is_none_or(|k| k == crate::effects::CounterKind::Loyalty)
                        && (if *req_added {
                            new_cnt > old_cnt
                        } else {
                            new_cnt < old_cnt
                        })
                        && after
                            .appearance(*recipient)
                            .or_else(|| before.appearance(*recipient))
                            .is_some_and(|app| {
                                subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                    && actor_matches(app.object.zone(), app.object.controller())
                            }) =>
                    {
                        let delta = if *req_added {
                            new_cnt.minus(old_cnt)
                        } else {
                            old_cnt.minus(new_cnt)
                        };
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta,
                                kind: Some(crate::effects::CounterKind::Loyalty),
                            },
                        });
                    }
                    RulesOccurrence::TimeCounterRemoved {
                        object: recipient,
                        before: old_cnt,
                        after: new_cnt,
                    } if !*req_added
                        && req_kind.is_none_or(|k| k == crate::effects::CounterKind::Time)
                        && new_cnt < old_cnt
                        && after
                            .appearance(*recipient)
                            .or_else(|| before.appearance(*recipient))
                            .is_some_and(|app| {
                                subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                    && actor_matches(app.object.zone(), app.object.controller())
                            }) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta: old_cnt.minus(new_cnt),
                                kind: Some(crate::effects::CounterKind::Time),
                            },
                        });
                    }
                    RulesOccurrence::FadeCounterRemoved {
                        object: recipient,
                        before: old_cnt,
                        after: new_cnt,
                    } if !*req_added
                        && req_kind.is_none_or(|k| k == crate::effects::CounterKind::Fade)
                        && new_cnt < old_cnt
                        && after
                            .appearance(*recipient)
                            .or_else(|| before.appearance(*recipient))
                            .is_some_and(|app| {
                                subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                    && actor_matches(app.object.zone(), app.object.controller())
                            }) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta: old_cnt.minus(new_cnt),
                                kind: Some(crate::effects::CounterKind::Fade),
                            },
                        });
                    }
                    _ => {}
                }
            }
            CounterTriggerKind::PlusOnePlaced { by_controller_only } => match value {
                RulesOccurrence::CountersPlaced {
                    object: recipient,
                    before_appearance,
                    after_appearance,
                    added,
                    ..
                } if added.plus_one.is_positive()
                    && subject.matches_appearance_with_names(
                        source,
                        controller,
                        after_appearance,
                        after,
                    ) =>
                {
                    let actor_ok = if *by_controller_only {
                        let actor = if before_appearance.object.zone() != ObjectZone::Battlefield {
                            after_appearance.object.controller()
                        } else {
                            match event_cause {
                                EventCause::TurnFaceUp { actor, .. } => Some(*actor),
                                EventCause::Instruction { entry, .. }
                                | EventCause::ActivatedAbilityCost { entry, .. } => after
                                    .window
                                    .entries()
                                    .iter()
                                    .chain(after.window.resolving())
                                    .find(|item| item.id() == *entry)
                                    .map(|item| item.controller()),
                                _ => None,
                            }
                        };
                        actor == Some(controller)
                    } else {
                        true
                    };
                    if actor_ok {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CounterDelta {
                                object: *recipient,
                                delta: added.plus_one.clone(),
                                kind: Some(crate::effects::CounterKind::PlusOne),
                            },
                        });
                    }
                }
                RulesOccurrence::TokenCreated { after: created, .. }
                    if !*by_controller_only
                        && *subject == ObjectFilter::self_object()
                        && created.object.id() == source.object.id()
                        && created
                            .battlefield_counters
                            .as_ref()
                            .is_some_and(|counters| counters.plus_one.is_positive()) =>
                {
                    let delta = created
                        .battlefield_counters
                        .as_ref()
                        .map_or_else(|| 1.into(), |c| c.plus_one.clone());
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::CounterDelta {
                            object: created.object.id(),
                            delta,
                            kind: Some(crate::effects::CounterKind::PlusOne),
                        },
                    });
                }
                _ => {}
            },
        },
        TriggerEvent::Attacks { subject, mode } => {
            let RulesOccurrence::AttackersDeclared {
                selected,
                membership,
                ..
            } = value
            else {
                return Ok(());
            };
            match *mode {
                AttackTriggerMode::Band { min_count } => {
                    let threshold = usize::from(min_count);
                    if let Some(combat) = after.combat {
                        for band in combat.attacking_bands() {
                            let mut matching_members = Vec::new();
                            for &member in band {
                                let Some(app) = after.appearance(member) else {
                                    continue;
                                };
                                if subject
                                    .matches_appearance_with_names(source, controller, &app, after)
                                {
                                    matching_members.push(member);
                                }
                            }
                            if matching_members.len() >= threshold {
                                let attacked = selected
                                    .iter()
                                    .find(|row| row.attacker == matching_members[0])
                                    .map(|row| {
                                        row.defending_planeswalker.map_or(
                                            crate::targets::TargetRef::Player(row.defender),
                                            crate::targets::TargetRef::Object,
                                        )
                                    })
                                    .unwrap_or(crate::targets::TargetRef::Player(
                                        after.window.active_player(),
                                    ));
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: Some(after.window.active_player()),
                                    related: TriggerRelated::AttackGroup {
                                        attacked,
                                        creatures: matching_members,
                                    },
                                });
                            }
                        }
                    }
                }
                AttackTriggerMode::GroupSubtype(subtype) => {
                    let group = selected
                        .iter()
                        .map(|attack| attack.attacker)
                        .filter(|&attacker| {
                            after.evaluated.get(attacker).is_some_and(|p| {
                                p.controller == Some(controller)
                                    && p.current_creature_subtypes.contains(&subtype)
                            })
                        })
                        .collect::<Vec<_>>();
                    if !group.is_empty() {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::DeclaredSubtypeAttackers(group),
                        });
                    }
                }
                AttackTriggerMode::GroupTotalPowerAtLeast(minimum) => {
                    if after.window.is_active_seat(controller) && !selected.is_empty() {
                        let total = selected
                            .iter()
                            .filter_map(|attack| {
                                let perm = after.evaluated.get(attack.attacker)?;
                                (perm.controller == Some(controller))
                                    .then_some(perm.power_toughness.as_ref())?
                            })
                            .fold(RulesInteger::from(0), |total, pt| {
                                total.plus(&pt.derived.power)
                            });
                        if total >= i64::from(minimum).into() {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(controller),
                                related: TriggerRelated::AttackedWithTotalPower(total),
                            });
                        }
                    }
                }
                AttackTriggerMode::OpponentsAtController {
                    minimum,
                    include_planeswalkers,
                } => {
                    let min = usize::from(minimum);
                    let matching_attackers: Vec<ObjectId> = selected
                        .iter()
                        .filter(|attack| {
                            attack.defender == controller
                                && match attack.defending_planeswalker {
                                    None => true,
                                    Some(pw) => {
                                        include_planeswalkers
                                            && after
                                                .evaluated
                                                .get(pw)
                                                .is_some_and(|p| p.has_type(CardType::Planeswalker))
                                    }
                                }
                        })
                        .map(|row| row.attacker)
                        .collect();
                    if player_matches(
                        PlayerRelation::Opponent,
                        controller,
                        after.window.active_player(),
                        after,
                    ) && matching_attackers.len() >= min
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(after.window.active_player()),
                            related: TriggerRelated::AttackGroup {
                                attacked: crate::targets::TargetRef::Player(controller),
                                creatures: matching_attackers,
                            },
                        });
                    }
                }
                AttackTriggerMode::EquippedAtPlayer => {
                    if after.window.is_active_seat(controller) {
                        let mut groups = BTreeMap::<SeatId, Vec<ObjectId>>::new();
                        for attack in selected.iter().filter(|attack| {
                            attack.defending_planeswalker.is_none()
                                && after
                                    .evaluated
                                    .get(attack.attacker)
                                    .is_some_and(|p| p.controller == Some(controller))
                        }) {
                            if after
                                .evaluated
                                .equipment_attached_to(attack.attacker)
                                .is_positive()
                            {
                                groups
                                    .entry(attack.defender)
                                    .or_default()
                                    .push(attack.attacker);
                            }
                        }
                        members.extend(groups.into_iter().map(|(player, creatures)| {
                            TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(player),
                                related: TriggerRelated::AttackGroup {
                                    attacked: crate::targets::TargetRef::Player(player),
                                    creatures,
                                },
                            }
                        }));
                    }
                }
                AttackTriggerMode::AtOpponentOrPlaneswalker => {
                    use crate::targets::TargetRef;
                    let subject_ok = |attacker_id: ObjectId| -> bool {
                        if *subject == ObjectFilter::self_object() {
                            attacker_id == source.object.id()
                        } else if *subject == ObjectFilter::any() {
                            true
                        } else {
                            after.evaluated.get(attacker_id).is_some_and(|p| {
                                matches_evaluated_permanent(*subject, source, controller, p, after)
                            })
                        }
                    };
                    let mut cohorts: BTreeMap<TargetRef, (SeatId, Vec<ObjectId>)> = BTreeMap::new();
                    for attack in selected.iter().filter(|attack| {
                        subject_ok(attack.attacker)
                            && player_matches(
                                PlayerRelation::Opponent,
                                controller,
                                attack.defender,
                                after,
                            )
                            && attack.defending_planeswalker.is_none_or(|id| {
                                after
                                    .evaluated
                                    .get(id)
                                    .is_some_and(|v| v.has_type(CardType::Planeswalker))
                            })
                    }) {
                        let attacked = attack
                            .defending_planeswalker
                            .map_or(TargetRef::Player(attack.defender), TargetRef::Object);
                        let (_, group) = cohorts
                            .entry(attacked)
                            .or_insert_with(|| (attack.defender, Vec::new()));
                        group.push(attack.attacker);
                    }
                    members.extend(
                        cohorts
                            .into_iter()
                            .map(|(attacked, (defender, creatures))| TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(defender),
                                related: TriggerRelated::AttackGroup {
                                    attacked,
                                    creatures,
                                },
                            }),
                    );
                }
                AttackTriggerMode::AtControllerOrPlaneswalker => {
                    for attack in selected {
                        let attacker = after
                            .evaluated
                            .get(attack.attacker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        let subject_ok = if *subject == ObjectFilter::self_object() {
                            attack.attacker == source.object.id()
                        } else if *subject == ObjectFilter::any() {
                            true
                        } else {
                            matches_evaluated_permanent(
                                *subject, source, controller, attacker, after,
                            )
                        };
                        if attack.defender == controller
                            && attacker.is_creature()
                            && subject_ok
                            && attack.defending_planeswalker.is_none_or(|id| {
                                after
                                    .evaluated
                                    .get(id)
                                    .is_some_and(|p| p.has_type(CardType::Planeswalker))
                            })
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(attack.defender),
                                related: TriggerRelated::Combatant(attacker.object),
                            });
                        }
                    }
                }
                AttackTriggerMode::Alone => {
                    if let ([attack], [member]) = (selected.as_slice(), membership.as_slice())
                        && member.combatant().object() == attack.attacker
                    {
                        let subject_ok = if *subject == ObjectFilter::any() {
                            member.combatant().controller() == controller
                        } else if *subject == ObjectFilter::self_object() {
                            attack.attacker == source.object.id()
                        } else {
                            after.evaluated.get(attack.attacker).is_some_and(|p| {
                                matches_evaluated_permanent(*subject, source, controller, p, after)
                            })
                        };
                        if subject_ok {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(member.combatant().controller()),
                                related: TriggerRelated::AttackedAlone(attack.attacker),
                            });
                        }
                    }
                }
                AttackTriggerMode::AloneAtPlayer => {
                    if let ([attack], [member]) = (selected.as_slice(), membership.as_slice())
                        && member.combatant().object() == attack.attacker
                        && attack.defending_planeswalker.is_none()
                    {
                        let subject_ok = if *subject == ObjectFilter::any() {
                            member.combatant().controller() == controller
                        } else if *subject == ObjectFilter::self_object() {
                            attack.attacker == source.object.id()
                        } else {
                            after.evaluated.get(attack.attacker).is_some_and(|p| {
                                matches_evaluated_permanent(*subject, source, controller, p, after)
                            })
                        };
                        if subject_ok {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(attack.defender),
                                related: TriggerRelated::AttackedAlone(attack.attacker),
                            });
                        }
                    }
                }
                AttackTriggerMode::WithAtLeastOthers(minimum) => {
                    if selected.len() > usize::from(minimum)
                        && selected
                            .iter()
                            .any(|attack| attack.attacker == source.object.id())
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::Combatant(source.object.id()),
                        });
                    }
                }
                AttackTriggerMode::WithOthersTargetRelation {
                    min_others,
                    same_target,
                    other_filter,
                } => {
                    let other_obj_filter = other_filter.to_object_filter();
                    for attack in selected {
                        if attack.defending_planeswalker.is_some() {
                            continue;
                        }
                        let subject_matches = if *subject == ObjectFilter::self_object() {
                            attack.attacker == source.object.id()
                        } else {
                            after.evaluated.get(attack.attacker).is_some_and(|p| {
                                matches_evaluated_permanent(*subject, source, controller, p, after)
                            })
                        };
                        if !subject_matches {
                            continue;
                        }
                        let mut matching_others = 0usize;
                        for other in selected {
                            if other.attacker == attack.attacker
                                || other.defending_planeswalker.is_some()
                            {
                                continue;
                            }
                            if (other.defender == attack.defender) != same_target {
                                continue;
                            }
                            if after.evaluated.get(other.attacker).is_some_and(|p| {
                                matches_evaluated_permanent(
                                    other_obj_filter,
                                    source,
                                    controller,
                                    p,
                                    after,
                                )
                            }) {
                                matching_others += 1;
                            }
                        }
                        if matching_others >= usize::from(min_others) {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(attack.defender),
                                related: TriggerRelated::Combatant(attack.attacker),
                            });
                        }
                    }
                }
                AttackTriggerMode::FirstThisTurn { highest_life } => {
                    let Some(attack) = selected
                        .iter()
                        .find(|row| row.attacker == source.object.id())
                    else {
                        return Ok(());
                    };
                    let qualifies = if highest_life {
                        if attack.defending_planeswalker.is_some() {
                            false
                        } else {
                            let defending = after
                                .life
                                .get(attack.defender)
                                .ok_or(TriggerError::InvalidWorld)?;
                            after.window.participants().iter().all(|&seat| {
                                after.life.get(seat).is_some_and(|life| life <= defending)
                            })
                        }
                    } else {
                        true
                    };
                    if qualifies {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::Combatant(attack.attacker),
                        });
                    }
                }
                AttackTriggerMode::HighestLifeDefender => {
                    for attack in selected {
                        if attack.defending_planeswalker.is_some() {
                            continue;
                        }
                        let subject_ok = if *subject == ObjectFilter::self_object() {
                            attack.attacker == source.object.id()
                        } else if *subject == ObjectFilter::any() {
                            true
                        } else {
                            after.evaluated.get(attack.attacker).is_some_and(|p| {
                                matches_evaluated_permanent(*subject, source, controller, p, after)
                            })
                        };
                        if !subject_ok {
                            continue;
                        }
                        let defending = after
                            .life
                            .get(attack.defender)
                            .ok_or(TriggerError::InvalidWorld)?;
                        if after
                            .window
                            .participants()
                            .iter()
                            .all(|&seat| after.life.get(seat).is_some_and(|life| life <= defending))
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(attack.defender),
                                related: TriggerRelated::Combatant(attack.attacker),
                            });
                        }
                    }
                }
                AttackTriggerMode::WithStrongerCreature => {
                    let Some(attack) = selected
                        .iter()
                        .find(|row| row.attacker == source.object.id())
                    else {
                        return Ok(());
                    };
                    let qualifies = source.current_power_toughness.as_ref().is_some_and(|pt| {
                        selected
                            .iter()
                            .filter(|other| other.attacker != attack.attacker)
                            .any(|other| {
                                after.evaluated.get(other.attacker).is_some_and(|view| {
                                    view.controller == Some(controller)
                                        && view
                                            .power_toughness
                                            .as_ref()
                                            .is_some_and(|stats| stats.derived.power > pt.power)
                                })
                            })
                    });
                    if qualifies {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::Combatant(attack.attacker),
                        });
                    }
                }
                AttackTriggerMode::Individual { capture_defender } => {
                    if *subject == ObjectFilter::self_object() {
                        if let Some(attack) = selected
                            .iter()
                            .find(|row| row.attacker == source.object.id())
                        {
                            let related = if capture_defender {
                                let attacked = attack.defending_planeswalker.map_or(
                                    crate::targets::TargetRef::Player(attack.defender),
                                    crate::targets::TargetRef::Object,
                                );
                                TriggerRelated::AttackGroup {
                                    attacked,
                                    creatures: vec![attack.attacker],
                                }
                            } else {
                                TriggerRelated::Combatant(attack.attacker)
                            };
                            let player = if capture_defender {
                                attack.defender
                            } else {
                                controller
                            };
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(player),
                                related,
                            });
                        }
                    } else if *subject == ObjectFilter::any().attached_to_self() {
                        if let Some(attack) = selected.iter().find(|attack| {
                            source.attached_to
                                == Some(crate::targets::TargetRef::Object(attack.attacker))
                        }) {
                            let related = if capture_defender {
                                let attacked = attack.defending_planeswalker.map_or(
                                    crate::targets::TargetRef::Player(attack.defender),
                                    crate::targets::TargetRef::Object,
                                );
                                TriggerRelated::AttackGroup {
                                    attacked,
                                    creatures: vec![attack.attacker],
                                }
                            } else {
                                TriggerRelated::Combatant(attack.attacker)
                            };
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(attack.defender),
                                related,
                            });
                        }
                    } else {
                        for attack in selected {
                            let attacker = after
                                .evaluated
                                .get(attack.attacker)
                                .ok_or(TriggerError::InvalidWorld)?;
                            if matches_evaluated_permanent(
                                *subject, source, controller, attacker, after,
                            ) {
                                let related = if capture_defender {
                                    let attacked = attack.defending_planeswalker.map_or(
                                        crate::targets::TargetRef::Player(attack.defender),
                                        crate::targets::TargetRef::Object,
                                    );
                                    TriggerRelated::AttackGroup {
                                        attacked,
                                        creatures: vec![attack.attacker],
                                    }
                                } else {
                                    TriggerRelated::Combatant(attacker.object)
                                };
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: Some(attack.defender),
                                    related,
                                });
                            }
                        }
                    }
                }
                AttackTriggerMode::AtController
                | AttackTriggerMode::AtOpponent
                | AttackTriggerMode::AtOtherPlayer
                | AttackTriggerMode::AtPlayer
                | AttackTriggerMode::AtPlaneswalker
                | AttackTriggerMode::AtEnchantedPlayer
                | AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker
                | AttackTriggerMode::AtMonarch
                | AttackTriggerMode::AtInitiative
                | AttackTriggerMode::AtChosenPlayer => {
                    let enchanted_player = match source.attached_to {
                        Some(crate::targets::TargetRef::Player(seat)) => Some(seat),
                        _ => None,
                    };
                    for attack in selected {
                        let defender_ok = match *mode {
                            AttackTriggerMode::AtController => {
                                attack.defender == controller
                                    && attack.defending_planeswalker.is_none()
                            }
                            AttackTriggerMode::AtOpponent => {
                                player_matches(
                                    PlayerRelation::Opponent,
                                    controller,
                                    attack.defender,
                                    after,
                                ) && attack.defending_planeswalker.is_none()
                            }
                            AttackTriggerMode::AtOtherPlayer => {
                                player_matches(
                                    PlayerRelation::OtherPlayer,
                                    controller,
                                    attack.defender,
                                    after,
                                ) && attack.defending_planeswalker.is_none()
                            }
                            AttackTriggerMode::AtPlayer => attack.defending_planeswalker.is_none(),
                            AttackTriggerMode::AtPlaneswalker => {
                                attack.defending_planeswalker.is_some()
                            }
                            AttackTriggerMode::AtEnchantedPlayer => {
                                enchanted_player == Some(attack.defender)
                                    && attack.defending_planeswalker.is_none()
                            }
                            AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker => {
                                enchanted_player == Some(attack.defender)
                            }
                            AttackTriggerMode::AtMonarch => {
                                after.characteristics.monarch == Some(attack.defender)
                                    && attack.defending_planeswalker.is_none()
                            }
                            AttackTriggerMode::AtInitiative => {
                                after.characteristics.initiative == Some(attack.defender)
                                    && attack.defending_planeswalker.is_none()
                            }
                            AttackTriggerMode::AtChosenPlayer => {
                                after
                                    .characteristics
                                    .entry_player_choices
                                    .get(&source.object.id())
                                    .copied()
                                    == Some(attack.defender)
                                    && attack.defending_planeswalker.is_none()
                            }
                            _ => false,
                        };
                        if !defender_ok {
                            continue;
                        }
                        let attacker = after
                            .evaluated
                            .get(attack.attacker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        let subj_ok = if *subject == ObjectFilter::self_object() {
                            attack.attacker == source.object.id()
                        } else if *subject == ObjectFilter::any().attached_to_self() {
                            source.attached_to
                                == Some(crate::targets::TargetRef::Object(attack.attacker))
                        } else {
                            matches_evaluated_permanent(
                                *subject, source, controller, attacker, after,
                            )
                        };
                        if subj_ok {
                            let related_player = match mode {
                                AttackTriggerMode::AtEnchantedPlayer
                                | AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker => {
                                    attacker.controller
                                }
                                _ => Some(attack.defender),
                            };
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player,
                                related: TriggerRelated::Combatant(attacker.object),
                            });
                        }
                    }
                }
                AttackTriggerMode::GroupAtLeast(minimum) => {
                    let mut matching = Vec::new();
                    for attack in selected {
                        let attacker = after
                            .evaluated
                            .get(attack.attacker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        if matches_evaluated_permanent(
                            *subject, source, controller, attacker, after,
                        ) {
                            matching.push(attack.attacker);
                        }
                    }
                    if matching.len() >= usize::from(minimum) {
                        let attacking_player = matching
                            .first()
                            .and_then(|&id| after.evaluated.get(id))
                            .and_then(|o| o.controller)
                            .unwrap_or(controller);
                        let attacked_refs: Vec<crate::targets::TargetRef> = matching
                            .iter()
                            .filter_map(|&id| selected.iter().find(|row| row.attacker == id))
                            .map(|row| {
                                row.defending_planeswalker.map_or(
                                    crate::targets::TargetRef::Player(row.defender),
                                    crate::targets::TargetRef::Object,
                                )
                            })
                            .collect();
                        let unique_attacked = attacked_refs
                            .first()
                            .copied()
                            .filter(|first| attacked_refs.iter().all(|other| other == first));
                        let defender_seats: Vec<SeatId> = matching
                            .iter()
                            .filter_map(|&id| selected.iter().find(|row| row.attacker == id))
                            .map(|row| row.defender)
                            .collect();
                        let attacked = unique_attacked.unwrap_or_else(|| {
                            let seat = after
                                .window
                                .apnap_players()
                                .ok()
                                .and_then(|apnap| {
                                    apnap.into_iter().find(|seat| defender_seats.contains(seat))
                                })
                                .or_else(|| defender_seats.first().copied())
                                .unwrap_or(controller);
                            crate::targets::TargetRef::Player(seat)
                        });
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(attacking_player),
                            related: TriggerRelated::AttackGroup {
                                attacked,
                                creatures: matching,
                            },
                        });
                    }
                }
                AttackTriggerMode::GroupAtLeastAtPlayer(minimum) => {
                    let mut by_player: BTreeMap<SeatId, Vec<ObjectId>> = BTreeMap::new();
                    for attack in selected {
                        if attack.defending_planeswalker.is_some() {
                            continue;
                        }
                        let defender = attack.defender;
                        let attacker = after
                            .evaluated
                            .get(attack.attacker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        if matches_evaluated_permanent(
                            *subject, source, controller, attacker, after,
                        ) {
                            by_player.entry(defender).or_default().push(attack.attacker);
                        }
                    }
                    for (defender, matching) in by_player {
                        if matching.len() >= usize::from(minimum) {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(defender),
                                related: TriggerRelated::AttackGroup {
                                    attacked: crate::targets::TargetRef::Player(defender),
                                    creatures: matching,
                                },
                            });
                        }
                    }
                }
                AttackTriggerMode::GroupAtLeastAtController(minimum) => {
                    let mut matching = Vec::new();
                    for attack in selected {
                        if attack.defending_planeswalker.is_some() || attack.defender != controller
                        {
                            continue;
                        }
                        let attacker = after
                            .evaluated
                            .get(attack.attacker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        if matches_evaluated_permanent(
                            *subject, source, controller, attacker, after,
                        ) {
                            matching.push(attack.attacker);
                        }
                    }
                    if matching.len() >= usize::from(minimum) {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::AttackGroup {
                                attacked: crate::targets::TargetRef::Player(controller),
                                creatures: matching,
                            },
                        });
                    }
                }
            }
        }
        TriggerEvent::BlocksOrBlocked { subject, kind } => {
            let RulesOccurrence::BlockersDeclared {
                selected, statuses, ..
            } = value
            else {
                return Ok(());
            };
            let subject_matches = |candidate_id: ObjectId| -> Result<bool, TriggerError> {
                if *subject == ObjectFilter::self_object() {
                    Ok(candidate_id == source.object.id())
                } else if *subject == ObjectFilter::any().attached_to_self() {
                    Ok(source.attached_to == Some(crate::targets::TargetRef::Object(candidate_id)))
                } else {
                    let candidate = after
                        .evaluated
                        .get(candidate_id)
                        .ok_or(TriggerError::InvalidWorld)?;
                    Ok(matches_evaluated_permanent(
                        *subject, source, controller, candidate, after,
                    ))
                }
            };
            match kind {
                BlockTriggerKind::BlocksOrBlockedByEach { required_subtype } => {
                    for pair in selected {
                        if subject_matches(pair.blocker)? {
                            let combatant = after
                                .evaluated
                                .get(pair.attacker)
                                .ok_or(TriggerError::InvalidWorld)?;
                            if required_subtype
                                .is_none_or(|k| combatant.current_creature_subtypes.contains(&k))
                            {
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: combatant.controller,
                                    related: TriggerRelated::Combatant(pair.attacker),
                                });
                            }
                        }
                        if subject_matches(pair.attacker)? {
                            let combatant = after
                                .evaluated
                                .get(pair.blocker)
                                .ok_or(TriggerError::InvalidWorld)?;
                            if required_subtype
                                .is_none_or(|k| combatant.current_creature_subtypes.contains(&k))
                            {
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: combatant.controller,
                                    related: TriggerRelated::Combatant(pair.blocker),
                                });
                            }
                        }
                    }
                }
                BlockTriggerKind::BlockedByEach {
                    without_flanking_only,
                } => {
                    for pair in selected {
                        if !subject_matches(pair.attacker)? {
                            continue;
                        }
                        let blocker = after
                            .evaluated
                            .get(pair.blocker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        let has_flanking = blocker.combat_trigger_keywords().any(|keyword| {
                            matches!(keyword, crate::program::CombatTriggerKeyword::Flanking)
                        });
                        if !*without_flanking_only || !has_flanking {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: blocker.controller,
                                related: TriggerRelated::Combatant(pair.blocker),
                            });
                        }
                    }
                }
                BlockTriggerKind::BecomesBlocked { capture_defender } => {
                    for &(attacker_id, before, after_status) in statuses {
                        if before == BlockStatus::NotDeclared
                            && after_status == BlockStatus::Blocked
                            && subject_matches(attacker_id)?
                        {
                            let player = if *capture_defender {
                                after
                                    .combat
                                    .and_then(|combat| combat.attacker(attacker_id))
                                    .ok_or(TriggerError::InvalidWorld)?
                                    .defender()
                            } else {
                                controller
                            };
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(player),
                                related: TriggerRelated::Combatant(attacker_id),
                            });
                        }
                    }
                }
                BlockTriggerKind::Unblocked => {
                    for &(attacker_id, before, after_status) in statuses {
                        if before == BlockStatus::NotDeclared
                            && after_status == BlockStatus::Unblocked
                            && subject_matches(attacker_id)?
                        {
                            let defender = after
                                .combat
                                .and_then(|combat| combat.attacker(attacker_id))
                                .map(|attacker| attacker.defender())
                                .unwrap_or(controller);
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(defender),
                                related: TriggerRelated::Combatant(attacker_id),
                            });
                        }
                    }
                }
                BlockTriggerKind::Blocks => {
                    let mut seen = BTreeSet::new();
                    for pair in selected {
                        if seen.insert(pair.blocker) && subject_matches(pair.blocker)? {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(controller),
                                related: TriggerRelated::Combatant(pair.blocker),
                            });
                        }
                    }
                }
                BlockTriggerKind::BlocksOrBecomesBlocked => {
                    let mut seen = BTreeSet::new();
                    for pair in selected {
                        if seen.insert(pair.blocker) && subject_matches(pair.blocker)? {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(controller),
                                related: TriggerRelated::Combatant(pair.blocker),
                            });
                        }
                    }
                    for &(attacker_id, before, after_status) in statuses {
                        if before != BlockStatus::Blocked
                            && after_status == BlockStatus::Blocked
                            && seen.insert(attacker_id)
                            && subject_matches(attacker_id)?
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(controller),
                                related: TriggerRelated::Combatant(attacker_id),
                            });
                        }
                    }
                }
                BlockTriggerKind::BlockedByMatching(blocker_filter) => {
                    for pair in selected {
                        if !subject_matches(pair.attacker)? {
                            continue;
                        }
                        let blocker = after
                            .evaluated
                            .get(pair.blocker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        if matches_evaluated_permanent(
                            **blocker_filter,
                            source,
                            controller,
                            blocker,
                            after,
                        ) {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: blocker.controller,
                                related: TriggerRelated::Combatant(pair.blocker),
                            });
                        }
                    }
                }
                BlockTriggerKind::BlocksMatching(attacker_filter) => {
                    for pair in selected {
                        if !subject_matches(pair.blocker)? {
                            continue;
                        }
                        let attacker = after
                            .evaluated
                            .get(pair.attacker)
                            .ok_or(TriggerError::InvalidWorld)?;
                        if matches_evaluated_permanent(
                            **attacker_filter,
                            source,
                            controller,
                            attacker,
                            after,
                        ) {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: attacker.controller,
                                related: TriggerRelated::Combatant(pair.attacker),
                            });
                        }
                    }
                }
                BlockTriggerKind::BlocksAtLeast {
                    min_count,
                    attacker_filter,
                } => {
                    let min = usize::from(*min_count);
                    let mut counts: BTreeMap<ObjectId, usize> = BTreeMap::new();
                    for pair in selected {
                        if !subject_matches(pair.blocker)? {
                            continue;
                        }
                        if let Some(filter) = attacker_filter.as_deref() {
                            let attacker = after
                                .evaluated
                                .get(pair.attacker)
                                .ok_or(TriggerError::InvalidWorld)?;
                            if !matches_evaluated_permanent(
                                *filter, source, controller, attacker, after,
                            ) {
                                continue;
                            }
                        }
                        *counts.entry(pair.blocker).or_insert(0) += 1;
                    }
                    for (blocker_id, count) in counts {
                        if count >= min {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: after
                                    .evaluated
                                    .get(blocker_id)
                                    .and_then(|v| v.controller)
                                    .or(Some(controller)),
                                related: TriggerRelated::Combatant(blocker_id),
                            });
                        }
                    }
                }
                BlockTriggerKind::BlockedByAtLeast {
                    min_count,
                    blocker_filter,
                } => {
                    let min = usize::from(*min_count);
                    for &(attacker_id, before, after_status) in statuses {
                        if before == BlockStatus::Blocked
                            || after_status != BlockStatus::Blocked
                            || !subject_matches(attacker_id)?
                        {
                            continue;
                        }
                        let mut matching_blockers = 0usize;
                        for pair in selected.iter().filter(|pair| pair.attacker == attacker_id) {
                            let ok = match blocker_filter.as_deref() {
                                None => true,
                                Some(filter) => {
                                    let blocker = after
                                        .evaluated
                                        .get(pair.blocker)
                                        .ok_or(TriggerError::InvalidWorld)?;
                                    matches_evaluated_permanent(
                                        *filter, source, controller, blocker, after,
                                    )
                                }
                            };
                            if ok {
                                matching_blockers += 1;
                            }
                        }
                        if matching_blockers >= min {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(controller),
                                related: TriggerRelated::Combatant(attacker_id),
                            });
                        }
                    }
                }
                BlockTriggerKind::BlocksOrBlockedByMatching(other_filter) => {
                    for pair in selected {
                        if subject_matches(pair.blocker)? {
                            let attacker = after
                                .evaluated
                                .get(pair.attacker)
                                .ok_or(TriggerError::InvalidWorld)?;
                            if matches_evaluated_permanent(
                                **other_filter,
                                source,
                                controller,
                                attacker,
                                after,
                            ) {
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: attacker.controller,
                                    related: TriggerRelated::Combatant(pair.attacker),
                                });
                            }
                        }
                        if subject_matches(pair.attacker)? {
                            let blocker = after
                                .evaluated
                                .get(pair.blocker)
                                .ok_or(TriggerError::InvalidWorld)?;
                            if matches_evaluated_permanent(
                                **other_filter,
                                source,
                                controller,
                                blocker,
                                after,
                            ) {
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: blocker.controller,
                                    related: TriggerRelated::Combatant(pair.blocker),
                                });
                            }
                        }
                    }
                }
            }
        }
        TriggerEvent::Keyword(kw) => match *kw {
            TriggerKeywordEvent::Soulbond { entrant_only } => {
                let unpaired = |id| {
                    after.evaluated.get(id).is_some_and(|view| {
                        view.zone == ObjectZone::Battlefield
                            && view.is_creature()
                            && view.controller == Some(controller)
                            && !after.characteristics.paired_creatures.contains_key(&id)
                    })
                };
                let src = source.object.id();
                if !unpaired(src) {
                    return Ok(());
                }
                let (entrant, related) = match value {
                    RulesOccurrence::ZoneChange(change)
                        if change.before.object.zone() != ObjectZone::Battlefield
                            && change.after.object.zone() == ObjectZone::Battlefield =>
                    {
                        (
                            change.after.object.id(),
                            TriggerRelated::ZoneChange {
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        )
                    }
                    RulesOccurrence::TokenCreated { creator, after } => (
                        after.object.id(),
                        TriggerRelated::TokenCreated {
                            creator: *creator,
                            after: after.as_ref().clone(),
                        },
                    ),
                    _ => return Ok(()),
                };
                let eligible = if entrant_only {
                    entrant != src && unpaired(entrant)
                } else {
                    entrant == src
                        && after
                            .evaluated
                            .objects
                            .keys()
                            .copied()
                            .any(|id| id != src && unpaired(id))
                };
                if eligible {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related,
                    });
                }
            }
            TriggerKeywordEvent::Counter(keyword) => {
                use crate::program::CounterKeyword as K;
                let relation = match (keyword, value) {
                    (K::SuspendUpkeep, RulesOccurrence::StepBegan { position, active })
                        if position.step == crate::turn::Step::Upkeep
                            && after.characteristics.is_active_seat(*active, controller)
                            && source.time_counters.is_some() =>
                    {
                        Some(TriggerRelated::Step {
                            position: *position,
                            active: controller,
                        })
                    }
                    (
                        K::SuspendLastCounter,
                        RulesOccurrence::TimeCounterRemoved {
                            object: target,
                            after: remaining,
                            ..
                        },
                    ) if *target == source.object.id() && !remaining.is_positive() => {
                        Some(TriggerRelated::CounterSource(*target))
                    }
                    (
                        K::Fading(_) | K::Vanishing(_),
                        RulesOccurrence::StepBegan { position, active },
                    ) if position.step == crate::turn::Step::Upkeep
                        && after.characteristics.is_active_seat(*active, controller)
                        && (!matches!(keyword, K::Vanishing(_))
                            || source.time_counters.is_some()) =>
                    {
                        Some(TriggerRelated::Step {
                            position: *position,
                            active: controller,
                        })
                    }
                    (
                        K::VanishingLastCounter,
                        RulesOccurrence::TimeCounterRemoved {
                            object: target,
                            after: remaining,
                            ..
                        },
                    ) if *target == source.object.id() && !remaining.is_positive() => {
                        Some(TriggerRelated::CounterSource(*target))
                    }
                    (K::Persist | K::Undying, RulesOccurrence::ZoneChange(change))
                        if change.before.object.id() == source.object.id()
                            && change.before.object.zone() == ObjectZone::Battlefield
                            && matches!(change.after.object.zone(), ObjectZone::Graveyard(_))
                            && keyword.eligible_at_death(&change.before) =>
                    {
                        Some(TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        })
                    }
                    _ => None,
                };
                if let Some(related) = relation {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related,
                    });
                }
            }
            TriggerKeywordEvent::Upkeep(keyword) => {
                if let RulesOccurrence::StepBegan { position, active } = value
                    && position.step == crate::turn::Step::Upkeep
                    && after.characteristics.is_active_seat(*active, controller)
                    && (keyword != crate::program::UpkeepKeyword::Echo || source.echo_condition())
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::Step {
                            position: *position,
                            active: controller,
                        },
                    });
                }
            }
            TriggerKeywordEvent::UpkeepOutcome { keyword, paid } => {
                if let RulesOccurrence::UpkeepKeywordOutcome {
                    object,
                    player,
                    keyword: occ_kw,
                    paid: occ_paid,
                } = value
                    && *object == source.object.id()
                    && *occ_kw == keyword
                    && *occ_paid == paid
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*player),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            TriggerKeywordEvent::TriggeredAbilityCausedBy {
                cause,
                permanent_filter,
                self_ability_only,
            } => {
                if let RulesOccurrence::TriggeredAbilityPlaced {
                    entry,
                    ability_source,
                    ability_controller,
                    cause: occ_cause,
                    causing_permanent,
                } = value
                    && *occ_cause == cause
                    && (!self_ability_only || *ability_source == *causing_permanent)
                {
                    let perm_ok = if permanent_filter == ObjectFilter::any() {
                        true
                    } else if let Some(view) = after.evaluated.get(*causing_permanent) {
                        matches_evaluated_permanent(
                            permanent_filter,
                            source,
                            controller,
                            view,
                            after,
                        )
                    } else if let Some(app) = after.appearance(*causing_permanent) {
                        permanent_filter
                            .matches_appearance_with_names(source, controller, &app, after)
                    } else {
                        false
                    };
                    if perm_ok {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*ability_controller),
                            related: TriggerRelated::TargetingEntry(*entry),
                        });
                    }
                }
            }
            TriggerKeywordEvent::HauntSpellResolved => {
                if let RulesOccurrence::ZoneChange(change) = value
                    && change.reason == ZoneReason::ResolutionExit
                    && change.before.object.zone() == ObjectZone::Stack
                    && matches!(change.after.object.zone(), ObjectZone::Graveyard(_))
                    && change.after.object.id() == source.object.id()
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        },
                    });
                }
            }
            TriggerKeywordEvent::KeywordCostOutcome { keyword, paid } => {
                if let RulesOccurrence::KeywordCostResolved {
                    object,
                    player,
                    keyword: occ_kw,
                    paid: occ_paid,
                } = value
                    && *object == source.object.id()
                    && *occ_kw == keyword
                    && *occ_paid == paid
                    && (keyword != crate::program::KeywordCostKind::Craft || *player == controller)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*player),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            TriggerKeywordEvent::DamagePrevented { target } => {
                let prevented = match value {
                    RulesOccurrence::DamagePrevented { application, .. }
                        if application.amount.is_positive() =>
                    {
                        application
                            .allocations
                            .first()
                            .map(|a| (application.target, a.attempt, application.amount.clone()))
                    }
                    RulesOccurrence::TurnDamagePrevented {
                        recipient,
                        allocations,
                        ..
                    }
                    | RulesOccurrence::StaticDamagePrevented {
                        recipient,
                        allocations,
                        ..
                    }
                    | RulesOccurrence::EmblemDamagePrevented {
                        recipient,
                        allocations,
                        ..
                    } => {
                        let total = allocations
                            .iter()
                            .fold(RulesInteger::from(0), |acc, a| acc.plus(&a.amount));
                        if total.is_positive() {
                            allocations.first().map(|a| (*recipient, a.attempt, total))
                        } else {
                            None
                        }
                    }
                    RulesOccurrence::ProtectionPrevented(prot) => {
                        let total = prot
                            .allocations
                            .iter()
                            .fold(RulesInteger::from(0), |acc, a| acc.plus(&a.amount));
                        if total.is_positive() {
                            prot.allocations
                                .first()
                                .map(|a| (prot.recipient, a.attempt, total))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some((crate::damage::DamageRecipient::Player(player), attempt, amount)) =
                    prevented
                    && player_matches(target, controller, player, after)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(player),
                        related: TriggerRelated::DamageReceived {
                            attempt,
                            amount,
                            permanent: None,
                        },
                    });
                }
            }
            TriggerKeywordEvent::Increment => {
                if let RulesOccurrence::CastCompleted(cast) = value {
                    if !after.window.participants().contains(&cast.controller()) {
                        return Err(TriggerError::InvalidWorld);
                    }
                    if controller == cast.controller()
                        && source.is_creature()
                        && cast
                            .spent_for_increment()
                            .zip(source.current_power_toughness.as_ref())
                            .is_some_and(|(paid, stats)| {
                                paid > &stats.power || paid > &stats.toughness
                            })
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(cast.controller()),
                            related: TriggerRelated::SpellCast(cast.clone()),
                        });
                    }
                }
            }
            TriggerKeywordEvent::Evolve | TriggerKeywordEvent::Graft => {
                let relation = if kw == &TriggerKeywordEvent::Graft {
                    if !source
                        .battlefield_counters
                        .as_ref()
                        .is_some_and(|c| c.plus_one.is_positive())
                    {
                        return Ok(());
                    }
                    ObjectFilter::creature().other_than_ability_source()
                } else {
                    ObjectFilter::creature().controlled()
                };
                let entering = match value {
                    RulesOccurrence::ZoneChange(change)
                        if change.after.object.zone() == ObjectZone::Battlefield
                            && change.before.object.zone() != ObjectZone::Battlefield =>
                    {
                        &change.after
                    }
                    RulesOccurrence::TokenCreated { after: created, .. } => created.as_ref(),
                    _ => return Ok(()),
                };
                if kw == &TriggerKeywordEvent::Evolve
                    && (!source.is_creature()
                        || !entering
                            .current_power_toughness
                            .as_ref()
                            .zip(source.current_power_toughness.as_ref())
                            .is_some_and(|(e, cur)| {
                                e.power > cur.power || e.toughness > cur.toughness
                            }))
                {
                    return Ok(());
                }
                if !relation.matches_appearance_with_names(source, controller, entering, after) {
                    return Ok(());
                }
                let player = entering
                    .object
                    .controller()
                    .ok_or(TriggerError::InvalidWorld)?;
                let related = match value {
                    RulesOccurrence::ZoneChange(change) => TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                    RulesOccurrence::TokenCreated { creator, after } => {
                        TriggerRelated::TokenCreated {
                            creator: *creator,
                            after: after.as_ref().clone(),
                        }
                    }
                    _ => return Ok(()),
                };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(player),
                    related,
                });
            }
        },
        TriggerEvent::Targeted { .. } | TriggerEvent::TargetedByController { .. } => {
            let (subject, by_opponent, by_controller, source_kind, source_filter, only_target) =
                if let TriggerEvent::Targeted {
                    subject,
                    by_opponent,
                    source_kind,
                    source_filter,
                    only_target,
                } = event
                {
                    (
                        *subject,
                        *by_opponent,
                        false,
                        *source_kind,
                        *source_filter,
                        *only_target,
                    )
                } else if let TriggerEvent::TargetedByController {
                    subject,
                    source_kind,
                    source_filter,
                    only_target,
                } = event
                {
                    (
                        *subject,
                        false,
                        true,
                        *source_kind,
                        *source_filter,
                        *only_target,
                    )
                } else {
                    return Ok(());
                };
            let RulesOccurrence::PermanentTargeted {
                object: target,
                entry,
                controller: targeter,
                instant_or_sorcery,
            } = value
            else {
                return Ok(());
            };
            // `TriggerEvent::Targeted` watches permanents on the battlefield only;
            // non-battlefield `PermanentTargeted` events (graveyard/stack) exist for CR 700.13.
            if !after
                .evaluated
                .get(*target)
                .is_some_and(|o| o.zone == ObjectZone::Battlefield)
            {
                return Ok(());
            }
            if by_opponent && *targeter == controller {
                return Ok(());
            }
            if by_controller && *targeter != controller {
                return Ok(());
            }
            if !target_source_matches(
                source_kind,
                source_filter,
                only_target,
                *target,
                *entry,
                *instant_or_sorcery,
                source,
                controller,
                after,
            ) {
                return Ok(());
            }
            let watched = if subject == ObjectFilter::self_object() {
                *target == source.object.id()
            } else if subject == ObjectFilter::any().attached_to_self() {
                after.evaluated.get(source.object.id()).is_some_and(|aura| {
                    aura.attached_to == Some(crate::targets::TargetRef::Object(*target))
                })
            } else {
                after.evaluated.get(*target).is_some_and(|candidate| {
                    matches_evaluated_permanent(subject, source, controller, candidate, after)
                })
            };
            if watched
                && !(ability.body.is_ward_trigger()
                    && ward_trigger_suppressed(after, source.object.id()))
            {
                let is_instant_or_sorcery_only = source_kind == TargetSourceKind::InstantOrSorcery;
                let (related_player, related) = if (by_controller || is_instant_or_sorcery_only)
                    && !only_target
                    && source_kind != TargetSourceKind::AbilityOnly
                {
                    (controller, TriggerRelated::TargetedPermanent(*target))
                } else {
                    (*targeter, TriggerRelated::TargetingEntry(*entry))
                };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(related_player),
                    related,
                });
            }
        }
        TriggerEvent::PlayerTargeted {
            player,
            source_controller,
            source_kind,
        } => {
            let RulesOccurrence::PlayerTargeted {
                player: target_player,
                entry,
                controller: actor_controller,
                spell,
                instant_or_sorcery,
            } = value
            else {
                return Ok(());
            };
            if !player_scope_matches(*player, source, controller, *target_player, after) {
                return Ok(());
            }
            if let Some(rel) = source_controller
                && !player_matches(*rel, controller, *actor_controller, after)
            {
                return Ok(());
            }
            let kind_ok = match source_kind {
                TargetSourceKind::Any => true,
                TargetSourceKind::SpellOnly => *spell,
                TargetSourceKind::InstantOrSorcery => *instant_or_sorcery,
                TargetSourceKind::AbilityOnly | TargetSourceKind::BackupAbility => !*spell,
                TargetSourceKind::AuraSpell => *spell,
            };
            if !kind_ok {
                return Ok(());
            }
            members.push(TriggerCauseMember {
                occurrence: occurrence.id,
                related_player: Some(*actor_controller),
                related: TriggerRelated::TargetingEntry(*entry),
            });
        }
        TriggerEvent::SpellCast {
            caster,
            filter,
            self_cast,
            include_copy,
            min_mana_value,
        } => match value {
            RulesOccurrence::CopyCreated {
                entry,
                controller: copying_player,
                copiable_card_types,
                ..
            } if *include_copy
                && player_scope_matches(*caster, source, controller, *copying_player, after)
                && filter.matches_card_types(copiable_card_types) =>
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*copying_player),
                    related: TriggerRelated::SpellCopied {
                        entry: *entry,
                        card_types: copiable_card_types.clone(),
                    },
                });
            }
            RulesOccurrence::CastCompleted(cast) => {
                if !after.window.participants().contains(&cast.controller()) {
                    return Err(TriggerError::InvalidWorld);
                }
                let matched = if *self_cast {
                    let same = source.object.id() == cast.spell().object.id();
                    if same && controller != cast.controller() {
                        return Err(TriggerError::InvalidWorld);
                    }
                    same
                } else {
                    let caster_ok =
                        player_scope_matches(*caster, source, controller, cast.controller(), after);
                    if !caster_ok {
                        false
                    } else if let Some(min_mv) = min_mana_value
                        && *cast.mana_value() < i64::from(*min_mv).into()
                    {
                        false
                    } else {
                        matches_cast_spell_filter(*filter, source, controller, cast, after)
                    }
                };
                if matched {
                    let related_player =
                        if filter.special == SpellSpecialFilter::AssistedByAnotherPlayer {
                            cast.assisted_by().unwrap_or_else(|| cast.controller())
                        } else {
                            match filter.target_shape {
                                SpellTargetShape::TargetingPlayerOrObject {
                                    player: crate::program::PlayerRelation::Opponent,
                                    single_target_only: true,
                                    ..
                                } => after
                                    .window
                                    .entries()
                                    .iter()
                                    .find(|entry| entry.id() == cast.entry())
                                    .and_then(|entry| entry.targets().targets().first())
                                    .and_then(|target| match target.choice().target {
                                        crate::targets::TargetRef::Player(seat) => Some(seat),
                                        crate::targets::TargetRef::Object(obj_id) => {
                                            after.evaluated.get(obj_id).and_then(|p| p.controller)
                                        }
                                        crate::targets::TargetRef::Stack(_) => None,
                                    })
                                    .unwrap_or_else(|| cast.controller()),
                                _ => cast.controller(),
                            }
                        };
                    let mut cast_cause = cast.clone();
                    if let SpellTargetShape::TargetingObject(obj_filter)
                    | SpellTargetShape::TargetingOnlyObject(obj_filter) = filter.target_shape
                    {
                        cast_cause.matched_target_count = count_matching_spell_object_targets(
                            obj_filter, source, controller, cast, after,
                        );
                    }
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(related_player),
                        related: TriggerRelated::SpellCast(cast_cause),
                    });
                }
            }
            _ => {}
        },
        TriggerEvent::Enters {
            subject,
            from_zone,
            cast_origin,
            attached_to_creature,
        } => {
            let entering_id = match value {
                RulesOccurrence::ZoneChange(change)
                    if change.after.object.zone() == ObjectZone::Battlefield =>
                {
                    Some(change.after.object.id())
                }
                RulesOccurrence::TokenCreated { after: created, .. } => Some(created.object.id()),
                _ => None,
            };
            if let Some(entered) = entering_id
                && enters_trigger_suppressed(after, entered, source.object.id())
            {
                return Ok(());
            }
            if let Some(origin) = cast_origin {
                let caused_by_this_ability = || {
                    matches!(
                        event_cause,
                        EventCause::Instruction { entry, .. }
                            if after.window.stack_entry_by_id(*entry).is_some_and(|se| {
                                matches!(
                                    se.kind(),
                                    crate::stack_window::StackKind::TriggeredAbility { source: src }
                                        if src.id() == object
                                ) && se.triggered_ability_id() == Some(ability_id)
                            })
                    )
                };
                match (origin, value) {
                    (
                        CastEntryKind::NotCast | CastEntryKind::NotPutByThisAbility,
                        RulesOccurrence::TokenCreated {
                            creator,
                            after: created,
                            ..
                        },
                    ) => {
                        let ok = !matches!(origin, CastEntryKind::NotPutByThisAbility)
                            || !caused_by_this_ability();
                        if ok
                            && subject
                                .matches_appearance_with_names(source, controller, created, after)
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: created.object.controller().or(Some(controller)),
                                related: TriggerRelated::TokenCreated {
                                    creator: *creator,
                                    after: (**created).clone(),
                                },
                            });
                        }
                    }
                    (_, RulesOccurrence::ZoneChange(change))
                        if change.after.object.zone() == ObjectZone::Battlefield
                            && subject.matches_appearance_with_names(
                                source,
                                controller,
                                &change.after,
                                after,
                            ) =>
                    {
                        let is_self = *subject == ObjectFilter::self_object();
                        let ok = match *origin {
                            CastEntryKind::Cast { from_hand } => {
                                change.before.cast_origin.is_some_and(|(caster, hand)| {
                                    (!is_self || caster == controller) && (!from_hand || hand)
                                })
                            }
                            CastEntryKind::NotCast => change.before.cast_origin.is_none(),
                            CastEntryKind::Kicked => {
                                change.before.object.zone() == ObjectZone::Stack
                                    && after
                                        .characteristics
                                        .kicked
                                        .contains(&change.after.object.id())
                            }
                            CastEntryKind::Evoked => {
                                change.before.object.zone() == ObjectZone::Stack
                                    && after
                                        .characteristics
                                        .evoked
                                        .contains(&change.after.object.id())
                            }
                            CastEntryKind::Emerged => {
                                change.before.object.zone() == ObjectZone::Stack
                                    && after
                                        .characteristics
                                        .emerge_sacrificed_pt
                                        .contains_key(&change.after.object.id())
                            }
                            CastEntryKind::NotPutByThisAbility => !caused_by_this_ability(),
                        };
                        if ok {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: change
                                    .after
                                    .object
                                    .controller()
                                    .or(Some(controller)),
                                related: TriggerRelated::ZoneChange {
                                    before: change.before.clone(),
                                    after: change.after.clone(),
                                },
                            });
                        }
                    }
                    _ => {}
                }
                return Ok(());
            }
            if *from_zone != TriggerFromZone::Any {
                if let RulesOccurrence::ZoneChange(change) = value
                    && change.after.object.zone() == ObjectZone::Battlefield
                    && match from_zone {
                        TriggerFromZone::Graveyard => {
                            matches!(change.before.object.zone(), ObjectZone::Graveyard(_))
                        }
                        TriggerFromZone::ControllerGraveyard => {
                            change.before.object.zone() == ObjectZone::Graveyard(controller)
                        }
                        TriggerFromZone::OpponentGraveyard => {
                            matches!(
                                change.before.object.zone(),
                                ObjectZone::Graveyard(owner)
                                    if player_matches(
                                        PlayerRelation::Opponent,
                                        controller,
                                        owner,
                                        after
                                    )
                            )
                        }
                        TriggerFromZone::Hand => {
                            matches!(change.before.object.zone(), ObjectZone::Hand(_))
                        }
                        TriggerFromZone::Exile => change.before.object.zone() == ObjectZone::Exile,
                        TriggerFromZone::Library => {
                            matches!(change.before.object.zone(), ObjectZone::Library(_))
                        }
                        TriggerFromZone::Battlefield => {
                            change.before.object.zone() == ObjectZone::Battlefield
                        }
                        TriggerFromZone::NotGraveyardOrExile => !matches!(
                            change.before.object.zone(),
                            ObjectZone::Graveyard(_) | ObjectZone::Exile | ObjectZone::Battlefield
                        ),
                        TriggerFromZone::NotBattlefield => {
                            change.before.object.zone() != ObjectZone::Battlefield
                        }
                        TriggerFromZone::NotHand => {
                            !matches!(change.before.object.zone(), ObjectZone::Hand(_))
                        }
                        TriggerFromZone::Any => true,
                    }
                    && subject.matches_appearance_with_names(
                        source,
                        controller,
                        &change.after,
                        after,
                    )
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        },
                    });
                }
                return Ok(());
            }
            let entering = match value {
                RulesOccurrence::ZoneChange(change)
                    if change.after.object.zone() == ObjectZone::Battlefield
                        && change.before.object.zone() != ObjectZone::Battlefield =>
                {
                    &change.after
                }
                RulesOccurrence::TokenCreated { after: created, .. } => created.as_ref(),
                _ => return Ok(()),
            };
            if *attached_to_creature
                && !matches!(
                    entering.attached_to,
                    Some(crate::targets::TargetRef::Object(host))
                        if after.evaluated.get(host).is_some_and(|view| view.is_creature())
                )
            {
                return Ok(());
            }
            if !subject.matches_appearance_with_names(source, controller, entering, after) {
                return Ok(());
            }
            let player = entering
                .object
                .controller()
                .ok_or(TriggerError::InvalidWorld)?;
            let related = match value {
                RulesOccurrence::ZoneChange(change) => TriggerRelated::ZoneChange {
                    before: change.before.clone(),
                    after: change.after.clone(),
                },
                RulesOccurrence::TokenCreated { creator, after } => TriggerRelated::TokenCreated {
                    creator: *creator,
                    after: after.as_ref().clone(),
                },
                _ => return Ok(()),
            };
            members.push(TriggerCauseMember {
                occurrence: occurrence.id,
                related_player: Some(player),
                related,
            });
        }
        TriggerEvent::Exiled {
            subject,
            from_zone,
            by_controller_spell_or_ability,
        } => {
            let cause_ok = !*by_controller_spell_or_ability
                || match event_cause {
                    EventCause::Instruction { entry, .. } => after
                        .window
                        .entries()
                        .iter()
                        .chain(after.window.resolving())
                        .chain(before.window.entries().iter())
                        .chain(before.window.resolving())
                        .find(|item| item.id() == *entry)
                        .is_some_and(|item| item.controller() == controller),
                    _ => false,
                };
            if cause_ok
                && let RulesOccurrence::ZoneChange(change) = value
                && change.after.object.zone() == ObjectZone::Exile
                // CR 406.7 + CR 406.2: If an object in the exile zone becomes exiled again
                // (e.g., Pull from Eternity replaced by Rest in Peace), it does not change zones,
                // but it becomes a new object that has just been exiled, satisfying
                // "put into exile from anywhere" (TriggerFromZone::Any).
                && match from_zone {
                    TriggerFromZone::Any => true,
                    TriggerFromZone::Graveyard => {
                        matches!(change.before.object.zone(), ObjectZone::Graveyard(_))
                    }
                    TriggerFromZone::ControllerGraveyard => {
                        change.before.object.zone() == ObjectZone::Graveyard(controller)
                    }
                    TriggerFromZone::OpponentGraveyard => {
                        matches!(
                            change.before.object.zone(),
                            ObjectZone::Graveyard(owner)
                                if player_matches(
                                    PlayerRelation::Opponent,
                                    controller,
                                    owner,
                                    after
                                )
                        )
                    }
                    TriggerFromZone::Hand => {
                        matches!(change.before.object.zone(), ObjectZone::Hand(_))
                    }
                    TriggerFromZone::Exile => false,
                    TriggerFromZone::Library => {
                        matches!(change.before.object.zone(), ObjectZone::Library(_))
                    }
                    TriggerFromZone::Battlefield => {
                        change.before.object.zone() == ObjectZone::Battlefield
                    }
                    TriggerFromZone::NotGraveyardOrExile => !matches!(
                        change.before.object.zone(),
                        ObjectZone::Graveyard(_) | ObjectZone::Exile
                    ),
                    TriggerFromZone::NotBattlefield => {
                        change.before.object.zone() != ObjectZone::Battlefield
                    }
                    TriggerFromZone::NotHand => {
                        !matches!(change.before.object.zone(), ObjectZone::Hand(_))
                    }
                }
                && subject.matches_appearance_with_views(
                    source,
                    controller,
                    &change.before,
                    after,
                    before,
                )
            {
                let related_player = change
                    .before
                    .object
                    .controller()
                    .unwrap_or_else(|| change.before.object.owner());
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(related_player),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
        }
        TriggerEvent::ReturnedToHand { subject, from_zone } => {
            if let RulesOccurrence::ZoneChange(change) = value
                && match from_zone {
                    TriggerFromZone::Any => true,
                    TriggerFromZone::Battlefield => {
                        change.before.object.zone() == ObjectZone::Battlefield
                    }
                    TriggerFromZone::Graveyard => {
                        matches!(change.before.object.zone(), ObjectZone::Graveyard(_))
                    }
                    TriggerFromZone::ControllerGraveyard => {
                        change.before.object.zone() == ObjectZone::Graveyard(controller)
                    }
                    TriggerFromZone::OpponentGraveyard => {
                        matches!(
                            change.before.object.zone(),
                            ObjectZone::Graveyard(owner)
                                if player_matches(
                                    PlayerRelation::Opponent,
                                    controller,
                                    owner,
                                    after
                                )
                        )
                    }
                    TriggerFromZone::Hand => {
                        matches!(change.before.object.zone(), ObjectZone::Hand(_))
                    }
                    TriggerFromZone::Exile => change.before.object.zone() == ObjectZone::Exile,
                    TriggerFromZone::Library => {
                        matches!(change.before.object.zone(), ObjectZone::Library(_))
                    }
                    TriggerFromZone::NotBattlefield => {
                        change.before.object.zone() != ObjectZone::Battlefield
                    }
                    TriggerFromZone::NotHand => {
                        !matches!(change.before.object.zone(), ObjectZone::Hand(_))
                    }
                    TriggerFromZone::NotGraveyardOrExile => !matches!(
                        change.before.object.zone(),
                        ObjectZone::Graveyard(_) | ObjectZone::Exile
                    ),
                }
                && matches!(change.after.object.zone(), ObjectZone::Hand(_))
                && subject.matches_appearance_with_views(
                    source,
                    controller,
                    &change.before,
                    after,
                    before,
                )
            {
                let related_player = change
                    .before
                    .object
                    .controller()
                    .unwrap_or_else(|| change.before.object.owner());
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(related_player),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
        }
        TriggerEvent::LeavesGraveyard {
            subject,
            player: relation,
        } => {
            if let RulesOccurrence::ZoneChange(change) = value
                && let ObjectZone::Graveyard(owner) = change.before.object.zone()
                && change.after.object.zone() != ObjectZone::Graveyard(owner)
                && player_matches(*relation, controller, owner, after)
                && subject.matches_appearance_with_views(
                    source,
                    controller,
                    &change.before,
                    after,
                    before,
                )
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(owner),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
        }
        TriggerEvent::LeavesBattlefield { subject }
        | TriggerEvent::LeavesBattlefieldWithoutDying { subject } => {
            let without_dying = matches!(event, TriggerEvent::LeavesBattlefieldWithoutDying { .. });
            match value {
                RulesOccurrence::PermanentLeftGame { before: departed }
                    if subject.matches_appearance_with_views(
                        source, controller, departed, after, before,
                    ) =>
                {
                    let departing_controller = departed
                        .object
                        .controller()
                        .ok_or(TriggerError::InvalidWorld)?;
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(departing_controller),
                        related: TriggerRelated::LeftGame(departed.object.id()),
                    });
                }
                RulesOccurrence::ZoneChange(change)
                    if change.before.object.zone() == ObjectZone::Battlefield
                        && change.after.object.zone() != ObjectZone::Battlefield
                        && (!without_dying
                            || !matches!(change.after.object.zone(), ObjectZone::Graveyard(_)))
                        && subject.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        ) =>
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(
                            change
                                .before
                                .object
                                .controller()
                                .ok_or(TriggerError::InvalidWorld)?,
                        ),
                        related: TriggerRelated::ZoneChange {
                            before: change.before.clone(),
                            after: change.after.clone(),
                        },
                    });
                }
                _ => {}
            }
        }
        TriggerEvent::Dies { subject, mode } => {
            let RulesOccurrence::ZoneChange(change) = value else {
                return Ok(());
            };
            let zone_ok = if *mode == DiesTriggerMode::CommandZoneFromAnywhere {
                change.after.object.zone() == ObjectZone::Command
                    && change.before.object.zone() != ObjectZone::Command
            } else {
                change.before.object.zone() == ObjectZone::Battlefield
                    && (matches!(change.after.object.zone(), ObjectZone::Graveyard(_))
                        || (*mode == DiesTriggerMode::OrCommandZone
                            && change.after.object.zone() == ObjectZone::Command))
            };
            if !zone_ok {
                return Ok(());
            }
            if change.before.object.zone() == ObjectZone::Battlefield
                && matches!(change.after.object.zone(), ObjectZone::Graveyard(_))
                && dies_trigger_suppressed(
                    before,
                    before,
                    change.before.object.id(),
                    source.object.id(),
                )
            {
                return Ok(());
            }
            let (matched, related_player) = match mode {
                DiesTriggerMode::ToControllerGraveyard => {
                    let ok = change.after.object.zone() == ObjectZone::Graveyard(controller)
                        && change.before.is_creature()
                        && subject.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        );
                    (ok, Some(controller))
                }
                DiesTriggerMode::DamagedBySource => {
                    let ok = change.before.is_creature()
                        && before.characteristics.object_within_roi(
                            before.window.participants(),
                            controller,
                            change.before.object.id(),
                            change.before.object.controller(),
                            change.before.object.owner(),
                        )
                        && after
                            .characteristics
                            .creature_damage_pairs
                            .as_ref()
                            .is_some_and(|pairs| {
                                pairs.contains(&(object, change.before.object.id()))
                            });
                    (ok, None)
                }
                DiesTriggerMode::DamagedByAttachedHost => {
                    let ok = change.before.is_creature()
                        && subject.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        )
                        && matches!(
                            source.attached_to,
                            Some(crate::targets::TargetRef::Object(host))
                                if after
                                    .characteristics
                                    .creature_damage_pairs
                                    .as_ref()
                                    .is_some_and(|pairs| {
                                        pairs.contains(&(host, change.before.object.id()))
                                    })
                        );
                    (ok, None)
                }
                DiesTriggerMode::Blitz => {
                    let ok = source.object.id() == change.before.object.id();
                    (ok, None)
                }
                DiesTriggerMode::Permanent
                | DiesTriggerMode::OrCommandZone
                | DiesTriggerMode::CommandZoneFromAnywhere => {
                    let ok = subject.matches_appearance_with_views(
                        source,
                        controller,
                        &change.before,
                        after,
                        before,
                    );
                    (ok, None)
                }
                DiesTriggerMode::Destroyed => {
                    let ok = change.reason == ZoneReason::Destroyed
                        && subject.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        );
                    (ok, None)
                }
                DiesTriggerMode::DestroyedByOpponentSpellOrAbility => {
                    let destroying_controller = match event_cause {
                        EventCause::Instruction { entry, .. }
                        | EventCause::ActivatedAbilityCost { entry, .. } => after
                            .window
                            .entries()
                            .iter()
                            .chain(after.window.resolving())
                            .chain(before.window.entries().iter())
                            .chain(before.window.resolving())
                            .find(|item| item.id() == *entry)
                            .map(|item| item.controller()),
                        _ => None,
                    };
                    let ok = change.reason == ZoneReason::Destroyed
                        && destroying_controller.is_some_and(|actor| {
                            player_matches(PlayerRelation::Opponent, controller, actor, before)
                        })
                        && subject.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        );
                    (ok, ok.then_some(destroying_controller).flatten())
                }
                DiesTriggerMode::Creature => {
                    let ok = (change.before.is_creature()
                        || (*subject
                            == ObjectFilter::creature().controlled().nontoken().or_self()
                            && source.object.id() == change.before.object.id()))
                        && subject.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        );
                    (ok, None)
                }
                DiesTriggerMode::HauntedCreature => {
                    let ok = source.object.zone() == ObjectZone::Exile
                        && before
                            .characteristics
                            .haunting_target
                            .get(&source.object.id())
                            == Some(&change.before.object.id());
                    (ok, None)
                }
            };
            if matched {
                let player = match related_player {
                    Some(p) => p,
                    None => change
                        .before
                        .object
                        .controller()
                        .ok_or(TriggerError::InvalidWorld)?,
                };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(player),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
        }
        TriggerEvent::PutIntoGraveyard {
            subject,
            player: relation,
            from_library,
            own_turn_only,
            exclude_battlefield,
        } => {
            let RulesOccurrence::ZoneChange(change) = value else {
                return Ok(());
            };
            if *own_turn_only && !after.window.is_active_seat(controller) {
                return Ok(());
            }
            let ObjectZone::Graveyard(owner) = change.after.object.zone() else {
                return Ok(());
            };
            if *exclude_battlefield
                && matches!(change.before.object.zone(), ObjectZone::Battlefield)
            {
                return Ok(());
            }
            // CR 603.6c / 603.10: A "put into a graveyard from anywhere" trigger is not a
            // leaves-the-battlefield trigger, so dies-trigger suppression (e.g. Hushbringer) is
            // checked in the post-event game state (`after`), not via CR 603.10a look-back.
            if change.before.object.zone() == ObjectZone::Battlefield
                && source.object.zone() == ObjectZone::Battlefield
                && dies_trigger_suppressed(
                    after,
                    before,
                    change.before.object.id(),
                    source.object.id(),
                )
            {
                return Ok(());
            }
            if *from_library && change.before.object.zone() != ObjectZone::Library(owner) {
                return Ok(());
            }
            if change.after.object.card_id().is_some()
                && player_matches(*relation, controller, owner, after)
                && subject.matches_appearance_with_names(source, controller, &change.after, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(owner),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
        }
        TriggerEvent::DealsDamage {
            source: source_filter,
            recipient,
            combat_only,
        } => {
            let RulesOccurrence::DamageDealt {
                damage,
                kind,
                source_subtypes,
                ..
            } = value
            else {
                return Ok(());
            };
            if *combat_only && *kind != DamageKind::Combat {
                return Ok(());
            }
            if *recipient == DamageTriggerRecipient::Controller {
                if damage.target == DamageRecipient::Player(controller) {
                    let subtype_ok = match source_filter {
                        ObjectFilter::Clause(c) => match c.subtypes {
                            SubtypeFilter::Has(k) => source_subtypes.contains(&k),
                            SubtypeFilter::Lacks(k) => !source_subtypes.contains(&k),
                            SubtypeFilter::AnyOf(ks) => ks.iter().any(|k| source_subtypes.contains(k)),
                            SubtypeFilter::NoneOf(ks) => ks.iter().all(|k| !source_subtypes.contains(k)),
                            SubtypeFilter::AnyOfList(list) => list.iter().any(|item| {
                                matches!(item, crate::program::SingleSubtype::Creature(k) if source_subtypes.contains(k))
                            }),
                            SubtypeFilter::AllOfList(list) => list.iter().all(|item| {
                                matches!(item, crate::program::SingleSubtype::Creature(k) if source_subtypes.contains(k))
                            }),
                            SubtypeFilter::NoneOfList(list) => list.iter().all(|item| {
                                matches!(item, crate::program::SingleSubtype::Creature(k) if !source_subtypes.contains(k))
                            }),
                            SubtypeFilter::Any => true,
                            _ => false,
                        },
                        ObjectFilter::Either(_, _) | ObjectFilter::AnyOf { .. } => false,
                    };
                    if subtype_ok {
                        let related = damage_cause(damage, controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related,
                        });
                    }
                }
                return Ok(());
            }
            let (dealer, source_ok) = match damage.source.id() {
                crate::damage::DamageSourceId::Object(dealer) => {
                    let ok = if *source_filter == ObjectFilter::self_object() {
                        dealer == source.object.id()
                    } else if *source_filter == ObjectFilter::any().attached_to_self() {
                        source.attached_to == Some(crate::targets::TargetRef::Object(dealer))
                    } else if *source_filter == ObjectFilter::any().controlled() {
                        damage.source.controller() == controller
                    } else if matches!(
                        source_filter,
                        ObjectFilter::Clause(c)
                            if matches!(
                                c.source_relation,
                                crate::program::SourceRelation::OtherThanTriggerSource
                                    | crate::program::SourceRelation::OtherThanAbilitySource
                                    | crate::program::SourceRelation::OtherThanBound(_)
                            ) && (ObjectFilter::Clause(crate::program::ObjectClause {
                                source_relation: crate::program::SourceRelation::Any,
                                ..*c
                            }) == ObjectFilter::any().controlled()
                                || ObjectFilter::Clause(crate::program::ObjectClause {
                                    source_relation: crate::program::SourceRelation::Any,
                                    any_types: crate::program::CardTypeMask::EMPTY,
                                    ..*c
                                }) == ObjectFilter::any().controlled()
                                    && c.any_types == crate::program::CardTypeMask::PERMANENT)
                    ) {
                        let excluded = match source_filter {
                            ObjectFilter::Clause(c) => match c.source_relation {
                                crate::program::SourceRelation::OtherThanBound(oid) => oid,
                                _ => source.object.id(),
                            },
                            _ => source.object.id(),
                        };
                        dealer != excluded && damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else if *source_filter == ObjectFilter::any() {
                        true
                    } else {
                        damage_source_matches_object_filter(
                            *source_filter,
                            dealer,
                            damage,
                            source,
                            controller,
                            after,
                        )
                    };
                    (dealer, ok)
                }
                crate::damage::DamageSourceId::SpellCopy(_)
                | crate::damage::DamageSourceId::Emblem(_) => {
                    let ok = if *source_filter == ObjectFilter::any().controlled()
                        || matches!(
                            source_filter,
                            ObjectFilter::Clause(c)
                                if matches!(
                                    c.source_relation,
                                    crate::program::SourceRelation::OtherThanTriggerSource
                                        | crate::program::SourceRelation::OtherThanAbilitySource
                                        | crate::program::SourceRelation::OtherThanBound(_)
                                ) && (ObjectFilter::Clause(crate::program::ObjectClause {
                                    source_relation: crate::program::SourceRelation::Any,
                                    ..*c
                                }) == ObjectFilter::any().controlled()
                                    || ObjectFilter::Clause(crate::program::ObjectClause {
                                        source_relation: crate::program::SourceRelation::Any,
                                        any_types: crate::program::CardTypeMask::EMPTY,
                                        ..*c
                                    }) == ObjectFilter::any().controlled()
                                        && c.any_types == crate::program::CardTypeMask::PERMANENT)
                        ) {
                        damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else {
                        *source_filter == ObjectFilter::any()
                    };
                    (ObjectId::SENTINEL, ok)
                }
            };
            if !source_ok {
                return Ok(());
            }
            let is_subtype_filtered = matches!(
                source_filter,
                ObjectFilter::Clause(c) if matches!(c.subtypes, SubtypeFilter::Has(_))
            );
            match *recipient {
                DamageTriggerRecipient::Any => match damage.target {
                    DamageRecipient::Player(player) => {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                },
                DamageTriggerRecipient::Controller => {}
                DamageTriggerRecipient::Opponent => {
                    if let DamageRecipient::Player(player) = damage.target
                        && player_matches(PlayerRelation::Opponent, controller, player, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::DamageToOpponent {
                                source: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::OtherPlayer => {
                    if let DamageRecipient::Player(player) = damage.target
                        && player_matches(PlayerRelation::OtherPlayer, controller, player, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::DamageToOpponent {
                                source: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::EnchantedPlayer => {
                    if let DamageRecipient::Player(player) = damage.target
                        && source.attached_to == Some(crate::targets::TargetRef::Player(player))
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::SubtypeCombatDamage {
                                creature: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::AttachedPermanent => {
                    if let DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) = damage.target
                        && source.attached_to == Some(crate::targets::TargetRef::Object(id))
                    {
                        let src_ctrl = damage.source.controller();
                        let related = damage_cause(damage, src_ctrl);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(src_ctrl),
                            related,
                        });
                    }
                }
                DamageTriggerRecipient::ChallengeDeck => {
                    if let DamageRecipient::Player(player) = damage.target
                        && after.characteristics.challenge_deck_seat == Some(player)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::SubtypeCombatDamage {
                                creature: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::ChallengeHeroes => {
                    if let DamageRecipient::Player(player) = damage.target
                        && after
                            .characteristics
                            .challenge_deck_seat
                            .is_some_and(|cd| cd != player)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::SubtypeCombatDamage {
                                creature: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::Creature => {
                    if let DamageRecipient::Creature(creature) = damage.target
                        && let Some(player) =
                            after.evaluated.get(creature).and_then(|r| r.controller)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::Combatant(creature),
                        });
                    }
                }
                DamageTriggerRecipient::AnyPlayer => {
                    if let DamageRecipient::Player(player) = damage.target {
                        let related = if is_subtype_filtered {
                            TriggerRelated::SubtypeCombatDamage {
                                creature: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            }
                        } else {
                            TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            }
                        };
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related,
                        });
                    }
                }
                DamageTriggerRecipient::PlayerOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(player) => {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                    DamageRecipient::Creature(id)
                    | DamageRecipient::Planeswalker(id)
                    | DamageRecipient::Battle(id) => {
                        if let Some(seat) = after
                            .evaluated
                            .get(id)
                            .filter(|p| p.has_type(CardType::Planeswalker))
                            .and_then(|p| p.controller)
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(seat),
                                related: TriggerRelated::CombatDamageToPlaneswalker {
                                    planeswalker: id,
                                    attempt: damage.attempt,
                                    amount: damage.amount.clone(),
                                },
                            });
                        }
                    }
                },
                DamageTriggerRecipient::OpponentOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(player)
                        if player_matches(PlayerRelation::Opponent, controller, player, after) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::DamageToOpponent {
                                source: dealer,
                                player,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                    DamageRecipient::Planeswalker(id) => {
                        if let Some(seat) = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .filter(|&s| {
                                player_matches(PlayerRelation::Opponent, controller, s, after)
                            })
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(seat),
                                related: TriggerRelated::CombatDamageToPlaneswalker {
                                    planeswalker: id,
                                    attempt: damage.attempt,
                                    amount: damage.amount.clone(),
                                },
                            });
                        }
                    }
                    _ => {}
                },
                DamageTriggerRecipient::ControllerOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(player) if player == controller => {
                        let related = damage_cause(damage, controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related,
                        });
                    }
                    DamageRecipient::Planeswalker(id)
                        if after.evaluated.get(id).and_then(|p| p.controller)
                            == Some(controller) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::CombatDamageToPlaneswalker {
                                planeswalker: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                    _ => {}
                },
                DamageTriggerRecipient::Planeswalker => {
                    if let DamageRecipient::Planeswalker(id) = damage.target {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::Battle => {
                    if let DamageRecipient::Battle(id) = damage.target {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::PlayerOrBattle => match damage.target {
                    DamageRecipient::Player(player) => {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                    DamageRecipient::Battle(id) => {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                    _ => {}
                },
                DamageTriggerRecipient::PlaneswalkerOrBattle => match damage.target {
                    DamageRecipient::Planeswalker(id) => {
                        if let Some(seat) = after
                            .evaluated
                            .get(id)
                            .filter(|p| p.has_type(CardType::Planeswalker))
                            .and_then(|p| p.controller)
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(seat),
                                related: TriggerRelated::CombatDamageToPlaneswalker {
                                    planeswalker: id,
                                    attempt: damage.attempt,
                                    amount: damage.amount.clone(),
                                },
                            });
                        }
                    }
                    DamageRecipient::Battle(id) => {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                    _ => {}
                },
                DamageTriggerRecipient::OpponentOrBattle => match damage.target {
                    DamageRecipient::Player(player)
                        if player_matches(PlayerRelation::Opponent, controller, player, after) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                    DamageRecipient::Battle(id) => {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                    _ => {}
                },
                DamageTriggerRecipient::PlayerPlaneswalkerOrBattle => match damage.target {
                    DamageRecipient::Player(player) => {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                    DamageRecipient::Planeswalker(id) => {
                        if let Some(seat) = after
                            .evaluated
                            .get(id)
                            .filter(|p| p.has_type(CardType::Planeswalker))
                            .and_then(|p| p.controller)
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(seat),
                                related: TriggerRelated::CombatDamageToPlaneswalker {
                                    planeswalker: id,
                                    attempt: damage.attempt,
                                    amount: damage.amount.clone(),
                                },
                            });
                        }
                    }
                    DamageRecipient::Battle(id) => {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                    _ => {}
                },
                DamageTriggerRecipient::SelfObject => {
                    let hit_self = matches!(
                        damage.target,
                        DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id)
                            if id == source.object.id()
                    );
                    if hit_self {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: source.object.id(),
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::MatchingObject(filter) => {
                    if let Some(id) = damage_recipient_matches_object(
                        damage.target,
                        filter,
                        source,
                        controller,
                        after,
                    ) {
                        let seat = after
                            .evaluated
                            .get(id)
                            .and_then(|p| p.controller)
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::DamageDealtToPermanent {
                                recipient: id,
                                attempt: damage.attempt,
                                amount: damage.amount.clone(),
                            },
                        });
                    }
                }
                DamageTriggerRecipient::ControllerOrMatchingPermanent(filter) => {
                    let hit = damage.target == DamageRecipient::Player(controller)
                        || damage_recipient_matches_object(
                            damage.target,
                            filter,
                            source,
                            controller,
                            after,
                        )
                        .is_some();
                    if hit {
                        let src_ctrl = damage.source.controller();
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(src_ctrl),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player: src_ctrl,
                                attempt: damage.attempt,
                            },
                        });
                    }
                }
                DamageTriggerRecipient::SourceOwner => {
                    if let DamageRecipient::Player(player) = damage.target
                        && damage_source_owner(damage, after) == Some(player)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                }
                DamageTriggerRecipient::Grantor(seat) => {
                    if let DamageRecipient::Player(player) = damage.target
                        && seat == Some(player)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CombatDamageToPlayer {
                                source: dealer,
                                amount: damage.amount.clone(),
                                player,
                                attempt: damage.attempt,
                            },
                        });
                    }
                }
                DamageTriggerRecipient::TargetOfSource => {
                    if damage_recipient_is_target_of_source(damage, after) {
                        match damage.target {
                            DamageRecipient::Player(player) => {
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: Some(player),
                                    related: TriggerRelated::CombatDamageToPlayer {
                                        source: dealer,
                                        amount: damage.amount.clone(),
                                        player,
                                        attempt: damage.attempt,
                                    },
                                });
                            }
                            DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id) => {
                                let seat = after
                                    .evaluated
                                    .get(id)
                                    .and_then(|p| p.controller)
                                    .unwrap_or(controller);
                                members.push(TriggerCauseMember {
                                    occurrence: occurrence.id,
                                    related_player: Some(seat),
                                    related: TriggerRelated::DamageDealtToPermanent {
                                        recipient: id,
                                        attempt: damage.attempt,
                                        amount: damage.amount.clone(),
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        TriggerEvent::DealsNoncombatDamage {
            source: source_filter,
            recipient,
        } => {
            let RulesOccurrence::DamageDealt { damage, kind, .. } = value else {
                return Ok(());
            };
            if *kind != DamageKind::Noncombat {
                return Ok(());
            }
            let (dealer, source_ok) = match damage.source.id() {
                crate::damage::DamageSourceId::Object(dealer) => {
                    let ok = if *source_filter == ObjectFilter::self_object() {
                        dealer == source.object.id()
                    } else if *source_filter == ObjectFilter::any().attached_to_self() {
                        source.attached_to == Some(crate::targets::TargetRef::Object(dealer))
                    } else if *source_filter == ObjectFilter::any().controlled() {
                        damage.source.controller() == controller
                    } else if matches!(
                        source_filter,
                        ObjectFilter::Clause(c)
                            if matches!(
                                c.source_relation,
                                crate::program::SourceRelation::OtherThanTriggerSource
                                    | crate::program::SourceRelation::OtherThanAbilitySource
                                    | crate::program::SourceRelation::OtherThanBound(_)
                            ) && (ObjectFilter::Clause(crate::program::ObjectClause {
                                source_relation: crate::program::SourceRelation::Any,
                                ..*c
                            }) == ObjectFilter::any().controlled()
                                || ObjectFilter::Clause(crate::program::ObjectClause {
                                    source_relation: crate::program::SourceRelation::Any,
                                    any_types: crate::program::CardTypeMask::EMPTY,
                                    ..*c
                                }) == ObjectFilter::any().controlled()
                                    && c.any_types == crate::program::CardTypeMask::PERMANENT)
                    ) {
                        let excluded = match source_filter {
                            ObjectFilter::Clause(c) => match c.source_relation {
                                crate::program::SourceRelation::OtherThanBound(oid) => oid,
                                _ => source.object.id(),
                            },
                            _ => source.object.id(),
                        };
                        dealer != excluded && damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else if *source_filter == ObjectFilter::any() {
                        true
                    } else {
                        damage_source_matches_object_filter(
                            *source_filter,
                            dealer,
                            damage,
                            source,
                            controller,
                            after,
                        )
                    };
                    (dealer, ok)
                }
                crate::damage::DamageSourceId::SpellCopy(_)
                | crate::damage::DamageSourceId::Emblem(_) => {
                    let ok = if *source_filter == ObjectFilter::any().controlled()
                        || matches!(
                            source_filter,
                            ObjectFilter::Clause(c)
                                if matches!(
                                    c.source_relation,
                                    crate::program::SourceRelation::OtherThanTriggerSource
                                        | crate::program::SourceRelation::OtherThanAbilitySource
                                        | crate::program::SourceRelation::OtherThanBound(_)
                                ) && (ObjectFilter::Clause(crate::program::ObjectClause {
                                    source_relation: crate::program::SourceRelation::Any,
                                    ..*c
                                }) == ObjectFilter::any().controlled()
                                    || ObjectFilter::Clause(crate::program::ObjectClause {
                                        source_relation: crate::program::SourceRelation::Any,
                                        any_types: crate::program::CardTypeMask::EMPTY,
                                        ..*c
                                    }) == ObjectFilter::any().controlled()
                                        && c.any_types == crate::program::CardTypeMask::PERMANENT)
                        ) {
                        damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else {
                        *source_filter == ObjectFilter::any()
                    };
                    (ObjectId::SENTINEL, ok)
                }
            };
            if !source_ok {
                return Ok(());
            }
            let rec_ok = match *recipient {
                DamageTriggerRecipient::Any => true,
                DamageTriggerRecipient::AnyPlayer => {
                    matches!(damage.target, DamageRecipient::Player(_))
                }
                DamageTriggerRecipient::Opponent => {
                    matches!(damage.target, DamageRecipient::Player(p) if player_matches(PlayerRelation::Opponent, controller, p, after))
                }
                DamageTriggerRecipient::OtherPlayer => {
                    matches!(damage.target, DamageRecipient::Player(p) if player_matches(PlayerRelation::OtherPlayer, controller, p, after))
                }
                DamageTriggerRecipient::Controller => {
                    damage.target == DamageRecipient::Player(controller)
                }
                DamageTriggerRecipient::EnchantedPlayer => matches!(
                    damage.target,
                    DamageRecipient::Player(p)
                        if source.attached_to == Some(crate::targets::TargetRef::Player(p))
                ),
                DamageTriggerRecipient::AttachedPermanent => matches!(
                    damage.target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if source.attached_to == Some(crate::targets::TargetRef::Object(id))
                ),
                DamageTriggerRecipient::ChallengeDeck => matches!(
                    damage.target,
                    DamageRecipient::Player(p)
                        if after.characteristics.challenge_deck_seat == Some(p)
                ),
                DamageTriggerRecipient::ChallengeHeroes => matches!(
                    damage.target,
                    DamageRecipient::Player(p)
                        if after
                            .characteristics
                            .challenge_deck_seat
                            .is_some_and(|cd| cd != p)
                ),
                DamageTriggerRecipient::Creature => {
                    matches!(damage.target, DamageRecipient::Creature(_))
                }
                DamageTriggerRecipient::Planeswalker => {
                    matches!(damage.target, DamageRecipient::Planeswalker(_))
                }
                DamageTriggerRecipient::Battle => {
                    matches!(damage.target, DamageRecipient::Battle(_))
                }
                DamageTriggerRecipient::PlayerOrPlaneswalker => matches!(
                    damage.target,
                    DamageRecipient::Player(_) | DamageRecipient::Planeswalker(_)
                ),
                DamageTriggerRecipient::PlayerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Player(_) | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::PlaneswalkerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Planeswalker(_) | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::OpponentOrBattle => match damage.target {
                    DamageRecipient::Player(p) => {
                        player_matches(PlayerRelation::Opponent, controller, p, after)
                    }
                    DamageRecipient::Battle(_) => true,
                    _ => false,
                },
                DamageTriggerRecipient::PlayerPlaneswalkerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Player(_)
                        | DamageRecipient::Planeswalker(_)
                        | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::OpponentOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(p) => {
                        player_matches(PlayerRelation::Opponent, controller, p, after)
                    }
                    DamageRecipient::Planeswalker(id) => after
                        .evaluated
                        .get(id)
                        .and_then(|p| p.controller)
                        .is_some_and(|c| {
                            player_matches(PlayerRelation::Opponent, controller, c, after)
                        }),
                    _ => false,
                },
                DamageTriggerRecipient::ControllerOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(p) => p == controller,
                    DamageRecipient::Planeswalker(id) => {
                        after.evaluated.get(id).and_then(|p| p.controller) == Some(controller)
                    }
                    _ => false,
                },
                DamageTriggerRecipient::SelfObject => matches!(
                    damage.target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if id == source.object.id()
                ),
                DamageTriggerRecipient::MatchingObject(filter) => damage_recipient_matches_object(
                    damage.target,
                    filter,
                    source,
                    controller,
                    after,
                )
                .is_some(),
                DamageTriggerRecipient::ControllerOrMatchingPermanent(filter) => {
                    damage.target == DamageRecipient::Player(controller)
                        || damage_recipient_matches_object(
                            damage.target,
                            filter,
                            source,
                            controller,
                            after,
                        )
                        .is_some()
                }
                DamageTriggerRecipient::SourceOwner => matches!(
                    damage.target,
                    DamageRecipient::Player(p) if damage_source_owner(damage, after) == Some(p)
                ),
                DamageTriggerRecipient::Grantor(seat) => matches!(
                    damage.target,
                    DamageRecipient::Player(p) if seat == Some(p)
                ),
                DamageTriggerRecipient::TargetOfSource => {
                    damage_recipient_is_target_of_source(damage, after)
                }
            };
            if rec_ok {
                let (related_player, related) =
                    if *recipient == DamageTriggerRecipient::AttachedPermanent {
                        let src_ctrl = damage.source.controller();
                        (Some(src_ctrl), damage_cause(damage, src_ctrl))
                    } else {
                        match damage.target {
                            DamageRecipient::Player(p) => (
                                Some(p),
                                TriggerRelated::CombatDamageToPlayer {
                                    source: dealer,
                                    amount: damage.amount.clone(),
                                    player: p,
                                    attempt: damage.attempt,
                                },
                            ),
                            DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id) => (
                                after.evaluated.get(id).and_then(|p| p.controller),
                                TriggerRelated::DamageDealtToPermanent {
                                    recipient: id,
                                    attempt: damage.attempt,
                                    amount: damage.amount.clone(),
                                },
                            ),
                        }
                    };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player,
                    related,
                });
            }
        }
        TriggerEvent::PutOnStack {
            include_spells,
            include_abilities,
            single_target_only,
        } => {
            let candidate: Option<(StackEntryId, Option<SeatId>)> = match value {
                RulesOccurrence::CastCompleted(cast) if *include_spells => {
                    Some((cast.entry(), Some(cast.controller())))
                }
                RulesOccurrence::CopyCreated {
                    entry, controller, ..
                } if *include_spells => Some((*entry, Some(*controller))),
                RulesOccurrence::ActivatedAbility { entry, .. } if *include_abilities => {
                    let actor = after
                        .window
                        .entries()
                        .iter()
                        .chain(after.window.resolving())
                        .find(|item| item.id() == *entry)
                        .map(crate::stack_window::StackEntry::controller);
                    Some((*entry, actor))
                }
                RulesOccurrence::AbilityCopied {
                    entry, controller, ..
                } if *include_abilities => Some((*entry, Some(*controller))),
                RulesOccurrence::TriggeredAbilityPlaced {
                    entry,
                    ability_controller,
                    ..
                } if *include_abilities => Some((*entry, Some(*ability_controller))),
                _ => None,
            };
            if let Some((stack_entry, related_player)) = candidate {
                let target_ok = if *single_target_only {
                    after
                        .window
                        .entries()
                        .iter()
                        .chain(after.window.resolving())
                        .find(|item| item.id() == stack_entry)
                        .is_some_and(|item| item.targets().targets().len() == 1)
                } else {
                    true
                };
                if target_ok {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player,
                        related: TriggerRelated::TargetingEntry(stack_entry),
                    });
                }
            }
        }
        TriggerEvent::AbilityActivated {
            player: relation,
            source_filter,
            kind,
        } => {
            if let RulesOccurrence::ActivatedAbility {
                entry,
                source: act_src,
                ability,
            } = value
            {
                let actor = after
                    .window
                    .entries()
                    .iter()
                    .chain(after.window.resolving())
                    .find(|item| item.id() == *entry)
                    .map(crate::stack_window::StackEntry::controller)
                    .unwrap_or_else(|| act_src.controller().unwrap_or_else(|| act_src.owner()));
                let source_ok = if *source_filter == ObjectFilter::any() {
                    true
                } else if let Some(view) = after
                    .evaluated
                    .get(act_src.id())
                    .or_else(|| before.evaluated.get(act_src.id()))
                {
                    matches_evaluated_permanent(*source_filter, source, controller, view, after)
                } else if let Some(app) = after.appearance(act_src.id()).or_else(|| {
                    after
                        .window
                        .cards()
                        .iter()
                        .find(|o| o.card_id() == act_src.card_id())
                        .and_then(|o| after.appearance(o.id()))
                }) {
                    source_filter.matches_appearance_with_names(source, controller, &app, after)
                } else {
                    false
                };
                if player_matches(*relation, controller, actor, after)
                    && source_ok
                    && activated_ability_matches_kind(*kind, act_src, *ability, after)
                {
                    let related = if matches!(
                        *kind,
                        ActivatedAbilityKindFilter::Loyalty
                            | ActivatedAbilityKindFilter::Exhaust
                            | ActivatedAbilityKindFilter::HasXInCost
                            | ActivatedAbilityKindFilter::HasXManaInCost
                            | ActivatedAbilityKindFilter::WithTapCost { .. }
                    ) {
                        TriggerRelated::TargetingEntry(*entry)
                    } else {
                        TriggerRelated::ManaSource(act_src.id())
                    };
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(actor),
                        related,
                    });
                }
            } else if *kind == ActivatedAbilityKindFilter::ManaAbility
                && let RulesOccurrence::ManaProduced { production, .. } = value
            {
                let actor = production.controller;
                let source_ok = if *source_filter == ObjectFilter::any() {
                    true
                } else if let Some(view) = after
                    .evaluated
                    .get(production.source)
                    .or_else(|| before.evaluated.get(production.source))
                {
                    matches_evaluated_permanent(*source_filter, source, controller, view, after)
                } else if let Some(app) = after.appearance(production.source) {
                    source_filter.matches_appearance_with_names(source, controller, &app, after)
                } else {
                    false
                };
                if player_matches(*relation, controller, actor, after) && source_ok {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(actor),
                        related: TriggerRelated::ManaSource(production.source),
                    });
                }
            }
        }
        TriggerEvent::BecomesAttached {
            subject,
            target_filter,
        } => {
            if let RulesOccurrence::AttachmentChanged {
                source: att_id,
                before,
                after: Some(host_ref),
            } = value
                && before.as_ref() != Some(host_ref)
                && after.evaluated.get(*att_id).is_some_and(|view| {
                    matches_evaluated_permanent(*subject, source, controller, view, after)
                })
            {
                let target_ok = match target_filter {
                    None => true,
                    Some(tf) => match host_ref {
                        crate::targets::TargetRef::Object(hid) => {
                            after.evaluated.get(*hid).is_some_and(|view| {
                                matches_evaluated_permanent(*tf, source, controller, view, after)
                            })
                        }
                        _ => false,
                    },
                };
                if target_ok {
                    let host_player = match host_ref {
                        crate::targets::TargetRef::Player(p) => Some(*p),
                        crate::targets::TargetRef::Object(hid) => {
                            after.evaluated.get(*hid).and_then(|v| v.controller)
                        }
                        crate::targets::TargetRef::Stack(_) => None,
                    };
                    let related_obj = match host_ref {
                        crate::targets::TargetRef::Object(hid) => *hid,
                        _ => *att_id,
                    };
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: host_player.or(Some(controller)),
                        related: TriggerRelated::ManaSource(related_obj),
                    });
                }
            }
        }
        TriggerEvent::PutIntoLibrary { subject } => {
            if let RulesOccurrence::ZoneChange(change) = value
                && matches!(change.after.object.zone(), ObjectZone::Library(_))
                && !matches!(change.before.object.zone(), ObjectZone::Library(_))
                && subject.matches_appearance_with_views(
                    source,
                    controller,
                    &change.before,
                    after,
                    before,
                )
            {
                let owner = match change.after.object.zone() {
                    ObjectZone::Library(p) => p,
                    _ => controller,
                };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(owner),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
        }
        TriggerEvent::Exploits { subject } => {
            if let RulesOccurrence::KeywordActionPerformed {
                player: actor,
                action: PlayerTriggerAction::Sacrificed(_),
            } = value
                && *subject == ObjectFilter::self_object()
                && *actor == controller
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*actor),
                    related: TriggerRelated::StateTriggerSource(source.object.id()),
                });
            }
        }
        TriggerEvent::DayNightChanged => {
            // CR 730.2a: "Whenever day becomes night or night becomes day" does not
            // trigger on Neither -> Day or Neither -> Night transitions.
            if let RulesOccurrence::DayNightChanged { before, after: nxt } = value
                && matches!(
                    (before, nxt),
                    (
                        crate::day_night::DayNight::Day,
                        crate::day_night::DayNight::Night
                    ) | (
                        crate::day_night::DayNight::Night,
                        crate::day_night::DayNight::Day
                    )
                )
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(controller),
                    related: TriggerRelated::StateTriggerSource(source.object.id()),
                });
            }
        }
        TriggerEvent::ChoiceMade { category, player } => {
            if let RulesOccurrence::ChoiceMade {
                chooser,
                category: actual_category,
                chosen_count,
                ..
            } = value
                && category.is_none_or(|want| want == *actual_category)
                && (*category != Some(crate::toolbox::ChoiceCategory::Modal) || *chosen_count > 0)
            {
                let scope_ok = player_scope_matches(*player, source, controller, *chooser, after);
                if scope_ok {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*chooser),
                        related: TriggerRelated::StateTriggerSource(source.object.id()),
                    });
                }
            }
        }
        TriggerEvent::DealtDamage {
            subject,
            linked_player,
        } => {
            let RulesOccurrence::DamageDealt { damage, .. } = value else {
                return Ok(());
            };
            if *linked_player {
                let DamageRecipient::Player(recipient) = damage.target else {
                    return Ok(());
                };
                let Some(&[first, second]) = after
                    .characteristics
                    .chosen_entry_players
                    .get(&source.object.id())
                else {
                    return Ok(());
                };
                let player = if recipient == first {
                    second
                } else if recipient == second {
                    first
                } else {
                    return Ok(());
                };
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(player),
                    related: TriggerRelated::DamageReceived {
                        attempt: damage.attempt,
                        amount: damage.amount.clone(),
                        permanent: None,
                    },
                });
                return Ok(());
            }
            if let DamageRecipient::Creature(id)
            | DamageRecipient::Planeswalker(id)
            | DamageRecipient::Battle(id) = damage.target
            {
                if *subject == ObjectFilter::self_object() && id == source.object.id() {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::DamageReceived {
                            attempt: damage.attempt,
                            amount: damage.amount.clone(),
                            permanent: Some(id),
                        },
                    });
                } else if *subject == ObjectFilter::any().attached_to_self()
                    && source.attached_to == Some(crate::targets::TargetRef::Object(id))
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(controller),
                        related: TriggerRelated::AttachedCreatureDamaged {
                            creature: id,
                            attempt: damage.attempt,
                            amount: damage.amount.clone(),
                        },
                    });
                } else if after.evaluated.get(id).is_some_and(|view| {
                    matches_evaluated_permanent(*subject, source, controller, view, after)
                }) {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(id)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::DamageDealtToPermanent {
                            recipient: id,
                            attempt: damage.attempt,
                            amount: damage.amount.clone(),
                        },
                    });
                }
            }
        }
        TriggerEvent::StatusChanged { subject, kind } => match *kind {
            StatusTriggerKind::BecomesUnattached => {
                if let RulesOccurrence::AttachmentChanged {
                    source: att_id,
                    before: Some(prev_host),
                    after: next_host,
                } = value
                    && next_host.as_ref() != Some(prev_host)
                    && let Some(att_app) = after
                        .appearance(*att_id)
                        .or_else(|| before.appearance(*att_id))
                    && subject.matches_appearance_with_names(source, controller, &att_app, after)
                {
                    let host_player = match prev_host {
                        crate::targets::TargetRef::Player(p) => Some(*p),
                        crate::targets::TargetRef::Object(hid) => after
                            .evaluated
                            .get(*hid)
                            .or_else(|| before.evaluated.get(*hid))
                            .and_then(|v| v.controller),
                        crate::targets::TargetRef::Stack(_) => None,
                    };
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: host_player
                            .or_else(|| att_app.object.controller())
                            .or(Some(controller)),
                        related: match prev_host {
                            crate::targets::TargetRef::Object(hid) => {
                                TriggerRelated::ManaSource(*hid)
                            }
                            _ => TriggerRelated::ManaSource(*att_id),
                        },
                    });
                }
            }
            StatusTriggerKind::BecomesTapped => {
                if let RulesOccurrence::StatusChange { change, .. } = value
                    && change.before.zone() == ObjectZone::Battlefield
                    && change.after.zone() == ObjectZone::Battlefield
                    && change.before.id() == change.after.id()
                    && change.before.tapped() == Some(false)
                    && change.after.tapped() == Some(true)
                {
                    let obj = after
                        .appearance(change.after.id())
                        .ok_or(TriggerError::InvalidWorld)?;
                    if subject.matches_appearance_with_names(source, controller, &obj, after) {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(
                                obj.object.controller().ok_or(TriggerError::InvalidWorld)?,
                            ),
                            related: TriggerRelated::StatusChange(change.clone()),
                        });
                    }
                }
            }
            StatusTriggerKind::PlayerTaps(relation) => {
                if let RulesOccurrence::StatusChange { change, .. } = value
                    && change.before.zone() == ObjectZone::Battlefield
                    && change.after.zone() == ObjectZone::Battlefield
                    && change.before.id() == change.after.id()
                    && change.before.tapped() == Some(false)
                    && change.after.tapped() == Some(true)
                {
                    let obj = after
                        .appearance(change.after.id())
                        .ok_or(TriggerError::InvalidWorld)?;
                    if subject.matches_appearance_with_names(source, controller, &obj, after) {
                        let actor = match event_cause {
                            EventCause::AttackTaps { actor, .. } => *actor,
                            EventCause::Instruction { entry, .. }
                            | EventCause::ActivatedAbilityCost { entry, .. }
                            | EventCause::ActivatedAbilityCompleted { entry, .. }
                            | EventCause::CastObjectPayment { entry, .. }
                            | EventCause::CastAnnouncement { entry }
                            | EventCause::CastCompleted { entry } => after
                                .window
                                .entries()
                                .iter()
                                .chain(after.window.resolving())
                                .find(|item| item.id() == *entry)
                                .map(crate::stack_window::StackEntry::controller)
                                .or_else(|| obj.object.controller())
                                .ok_or(TriggerError::InvalidWorld)?,
                            EventCause::ManaAbilityCost {
                                source: mana_src, ..
                            } => after
                                .window
                                .cards()
                                .get(*mana_src)
                                .and_then(|o| o.controller())
                                .or_else(|| obj.object.controller())
                                .ok_or(TriggerError::InvalidWorld)?,
                            _ => obj.object.controller().ok_or(TriggerError::InvalidWorld)?,
                        };
                        if player_matches(relation, controller, actor, after) {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(actor),
                                related: TriggerRelated::StatusChange(change.clone()),
                            });
                        }
                    }
                }
            }
            StatusTriggerKind::BecomesUntapped => {
                if let RulesOccurrence::StatusChange { change, .. } = value
                    && change.before.zone() == ObjectZone::Battlefield
                    && change.after.zone() == ObjectZone::Battlefield
                    && change.before.id() == change.after.id()
                    && change.before.tapped() == Some(true)
                    && change.after.tapped() == Some(false)
                {
                    let obj = after
                        .appearance(change.after.id())
                        .ok_or(TriggerError::InvalidWorld)?;
                    if subject.matches_appearance_with_names(source, controller, &obj, after) {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(
                                obj.object.controller().ok_or(TriggerError::InvalidWorld)?,
                            ),
                            related: TriggerRelated::StatusChange(change.clone()),
                        });
                    }
                }
            }
            StatusTriggerKind::TurnsFaceUp => {
                if let RulesOccurrence::TurnedFaceUp {
                    before,
                    after: face_up,
                    ..
                }
                | RulesOccurrence::TurnedFaceUpByEffect {
                    before,
                    after: face_up,
                } = value
                    && subject.matches_appearance_with_names(source, controller, face_up, after)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: face_up.object.controller().or(Some(controller)),
                        related: TriggerRelated::StatusChange(ObjectStatusChange {
                            before: before.object.clone(),
                            after: face_up.object.clone(),
                        }),
                    });
                }
            }
            StatusTriggerKind::Transforms => {
                if let RulesOccurrence::Transformed {
                    after: transformed, ..
                } = value
                    && subject.matches_appearance_with_names(source, controller, transformed, after)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: transformed.object.controller().or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(transformed.object.id()),
                    });
                }
            }
            StatusTriggerKind::Phased { out: expected } => {
                if let RulesOccurrence::Phased { objects, out } = value
                    && expected == *out
                {
                    for &phased_id in objects {
                        let matched = if let Some(app) = after.appearance(phased_id) {
                            subject.matches_appearance_with_names(source, controller, &app, after)
                        } else if phased_id == source.object.id() {
                            subject.matches_appearance_with_names(source, controller, source, after)
                        } else {
                            false
                        };
                        if matched {
                            let rel_player = after
                                .evaluated
                                .get(phased_id)
                                .and_then(|v| v.controller)
                                .or(Some(controller));
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: rel_player,
                                related: TriggerRelated::Phased(phased_id),
                            });
                        }
                    }
                }
            }
            StatusTriggerKind::Mutated => {
                if let RulesOccurrence::Mutated { permanent } = value
                    && after.appearance(*permanent).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*permanent)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::Mutated(*permanent),
                    });
                }
            }
            StatusTriggerKind::ClassLevelReached(expected) => {
                if let RulesOccurrence::ClassLevelReached { object, level } = value
                    && *level == expected
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*object)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::CaseSolved => {
                if let RulesOccurrence::CaseSolved { object } = value
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*object)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::BecomesMonstrous => {
                if let RulesOccurrence::BecameMonstrous { object, .. } = value
                    && after.evaluated.get(*object).is_some_and(|v| {
                        matches_evaluated_permanent(*subject, source, controller, v, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after.evaluated.get(*object).and_then(|v| v.controller),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::BecomesRenowned => {
                if let RulesOccurrence::BecameRenowned { object } = value
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*object)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::Evolves => {
                if let RulesOccurrence::CreatureEvolved { object } = value
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*object)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::Enlisted => {
                if let RulesOccurrence::CreatureEnlisted {
                    object,
                    controller: enlist_ctrl,
                } = value
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*enlist_ctrl),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::Trained => {
                if let RulesOccurrence::CreatureTrained {
                    object,
                    controller: train_ctrl,
                } = value
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*train_ctrl),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::Mentored => {
                if let RulesOccurrence::CreatureMentored {
                    source: mentor,
                    target,
                } = value
                    && after.appearance(*mentor).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*target)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(*target),
                    });
                }
            }
            StatusTriggerKind::ChosenAsRingBearer => {
                if let RulesOccurrence::RingBearerChosen { player, bearer } = value
                    && after.appearance(*bearer).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*player),
                        related: TriggerRelated::StateTriggerSource(*bearer),
                    });
                }
            }
            StatusTriggerKind::Championed => {
                if let RulesOccurrence::ZoneChange(change) = value
                    && let ZoneReason::Champion {
                        source: champion_source,
                    } = change.reason
                    && champion_source == source.object.id()
                    && subject.matches_appearance_with_names(
                        source,
                        controller,
                        &change.before,
                        before,
                    )
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: before
                            .evaluated
                            .get(change.before.object.id())
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(change.after.object.id()),
                    });
                }
            }
            StatusTriggerKind::BecomesPlotted => {
                if let RulesOccurrence::ZoneChange(change) = value
                    && change.reason == ZoneReason::Plot
                    && let moved_id = change.after.object.id()
                    && after.appearance(moved_id).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(moved_id)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(moved_id),
                    });
                }
            }
            StatusTriggerKind::Crewed => {
                if let RulesOccurrence::PowerAbilityResolved {
                    source: vehicle,
                    kind: crate::activated::PowerAbility::Crew,
                    contributors,
                    ..
                } = value
                {
                    let matched_obj = if after.evaluated.get(*vehicle).is_some_and(|v| {
                        matches_evaluated_permanent(*subject, source, controller, v, after)
                    }) {
                        Some(*vehicle)
                    } else {
                        contributors.iter().copied().find(|cid| {
                            after.evaluated.get(*cid).is_some_and(|v| {
                                matches_evaluated_permanent(*subject, source, controller, v, after)
                            })
                        })
                    };
                    if let Some(id) = matched_obj {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: after.evaluated.get(id).and_then(|v| v.controller),
                            related: TriggerRelated::ManaSource(id),
                        });
                    }
                }
            }
            StatusTriggerKind::Saddled => {
                if let RulesOccurrence::PowerAbilityResolved {
                    source: mount,
                    kind: crate::activated::PowerAbility::Saddle,
                    ..
                } = value
                    && after.evaluated.get(*mount).is_some_and(|v| {
                        matches_evaluated_permanent(*subject, source, controller, v, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after.evaluated.get(*mount).and_then(|v| v.controller),
                        related: TriggerRelated::ManaSource(*mount),
                    });
                }
            }
            StatusTriggerKind::Explored | StatusTriggerKind::ExploredCard { .. } => {
                if let RulesOccurrence::Explored {
                    source: exp_src,
                    controller: exp_ctrl,
                    revealed_land,
                } = value
                    && match kind {
                        StatusTriggerKind::ExploredCard { land } => *revealed_land == Some(*land),
                        _ => true,
                    }
                    && after.evaluated.get(exp_src.id()).is_some_and(|v| {
                        matches_evaluated_permanent(*subject, source, controller, v, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(*exp_ctrl),
                        related: TriggerRelated::ManaSource(exp_src.id()),
                    });
                }
            }
            StatusTriggerKind::Regenerated => {
                if let RulesOccurrence::PermanentRegenerated { object: reg_id, .. } = value
                    && after.evaluated.get(*reg_id).is_some_and(|v| {
                        matches_evaluated_permanent(*subject, source, controller, v, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after.evaluated.get(*reg_id).and_then(|v| v.controller),
                        related: TriggerRelated::ManaSource(*reg_id),
                    });
                }
            }
            StatusTriggerKind::Fought => {
                if let RulesOccurrence::PermanentFought { object, .. } = value
                    && after.appearance(*object).is_some_and(|app| {
                        subject.matches_appearance_with_names(source, controller, &app, after)
                    })
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: after
                            .evaluated
                            .get(*object)
                            .and_then(|v| v.controller)
                            .or(Some(controller)),
                        related: TriggerRelated::StateTriggerSource(*object),
                    });
                }
            }
            StatusTriggerKind::Exerted => {
                if let RulesOccurrence::KeywordActionPerformed {
                    player: actor,
                    action: PlayerTriggerAction::Exerted,
                } = value
                {
                    if *subject == ObjectFilter::self_object() && *actor == controller {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    } else if *subject != ObjectFilter::self_object()
                        && let Some(exerted_id) = after
                            .characteristics
                            .exerted_objects_this_turn
                            .iter()
                            .copied()
                            .find(|id| {
                                after.evaluated.get(*id).is_some_and(|v| {
                                    v.controller == Some(*actor)
                                        && matches_evaluated_permanent(
                                            *subject, source, controller, v, after,
                                        )
                                })
                            })
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(exerted_id),
                        });
                    }
                }
            }
            StatusTriggerKind::LostControl(loser_relation) => {
                for before_obj in before.evaluated.objects.values() {
                    if before_obj.zone != ObjectZone::Battlefield {
                        continue;
                    }
                    let Some(prev_ctrl) = before_obj.controller else {
                        continue;
                    };
                    if !player_matches(loser_relation, controller, prev_ctrl, before) {
                        continue;
                    }
                    // CR 702.26d: phasing out does not cause a player to lose control.
                    if after.cards.phased_out_under(before_obj.object).is_some() {
                        continue;
                    }
                    let lost_control = match after.evaluated.get(before_obj.object) {
                        None => true,
                        Some(after_obj) => {
                            after_obj.zone != ObjectZone::Battlefield
                                || after_obj.controller != Some(prev_ctrl)
                        }
                    };
                    if !lost_control {
                        continue;
                    }
                    if members
                        .iter()
                        .any(|m| m.subject_object_id() == Some(before_obj.object))
                    {
                        continue;
                    }
                    let Some(before_app) = before.appearance(before_obj.object) else {
                        continue;
                    };
                    if subject.matches_appearance_with_names(
                        source,
                        controller,
                        &before_app,
                        before,
                    ) {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(prev_ctrl),
                            related: TriggerRelated::StateTriggerSource(before_obj.object),
                        });
                    }
                }
            }
            StatusTriggerKind::GainedControl(gainer_relation) => {
                for after_obj in after.evaluated.objects.values() {
                    if after_obj.zone != ObjectZone::Battlefield {
                        continue;
                    }
                    let Some(new_ctrl) = after_obj.controller else {
                        continue;
                    };
                    if !player_matches(gainer_relation, controller, new_ctrl, after) {
                        continue;
                    }
                    let Some(before_obj) = before.evaluated.get(after_obj.object) else {
                        continue;
                    };
                    if before_obj.zone != ObjectZone::Battlefield {
                        continue;
                    }
                    let Some(prev_ctrl) = before_obj.controller else {
                        continue;
                    };
                    if prev_ctrl == new_ctrl {
                        continue;
                    }
                    if members
                        .iter()
                        .any(|m| m.subject_object_id() == Some(after_obj.object))
                    {
                        continue;
                    }
                    let Some(after_app) = after.appearance(after_obj.object) else {
                        continue;
                    };
                    if subject.matches_appearance_with_names(source, controller, &after_app, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(prev_ctrl),
                            related: TriggerRelated::StateTriggerSource(after_obj.object),
                        });
                    }
                }
            }
        },
        TriggerEvent::PlayerAction { .. } | TriggerEvent::ScopedPlayerAction { .. } => {
            let (scope, action) = match event {
                TriggerEvent::PlayerAction { player, action } => {
                    (TriggerPlayerScope::Relation(*player), action)
                }
                TriggerEvent::ScopedPlayerAction { player, action } => (*player, action),
                _ => unreachable!(),
            };
            let relation = &scope;
            let player_matches = |scope: TriggerPlayerScope,
                                  controller: SeatId,
                                  seat: SeatId,
                                  view: &RulesView<'_>| {
                player_scope_matches(scope, source, controller, seat, view)
            };
            match action {
                PlayerTriggerAction::TokenCreatedFiltered(filter) => {
                    if let RulesOccurrence::TokenCreated {
                        creator,
                        after: appearance,
                    } = value
                        && player_matches(*relation, controller, *creator, after)
                        && filter
                            .matches_appearance_with_names(source, controller, appearance, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*creator),
                            related: TriggerRelated::TokenCreated {
                                creator: *creator,
                                after: appearance.as_ref().clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::Sacrificed(filter) => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && change.before.object.zone() == ObjectZone::Battlefield
                        && filter.matches_appearance_with_views(
                            source,
                            controller,
                            &change.before,
                            after,
                            before,
                        )
                    {
                        let actor = match change.reason {
                            ZoneReason::Sacrifice { player } => Some(player),
                            ZoneReason::SacrificeCost => change.before.object.controller(),
                            ZoneReason::StateBased(reasons)
                                if reasons.contains(StateBasedMoveReason::CompletedSaga) =>
                            {
                                change.before.object.controller()
                            }
                            _ => None,
                        };
                        if let Some(seat) =
                            actor.filter(|seat| player_matches(*relation, controller, *seat, after))
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(seat),
                                related: TriggerRelated::ZoneChange {
                                    before: change.before.clone(),
                                    after: change.after.clone(),
                                },
                            });
                        }
                    }
                }
                PlayerTriggerAction::Discarded
                | PlayerTriggerAction::DiscardedMatching(_)
                | PlayerTriggerAction::DiscardedByOpponent(_)
                | PlayerTriggerAction::Cycled { .. } => {
                    let RulesOccurrence::ZoneChange(change) = value else {
                        return Ok(());
                    };
                    let (player, cycled) = match change.reason {
                        ZoneReason::Discard { player }
                        | ZoneReason::TransmuteDiscard { player } => (player, false),
                        ZoneReason::CycleDiscard { player } => (player, true),
                        _ => return Ok(()),
                    };
                    let matched = match *action {
                        PlayerTriggerAction::Cycled { self_only: true } => {
                            cycled && change.after.object.id() == source.object.id()
                        }
                        PlayerTriggerAction::Cycled { self_only: false } => {
                            cycled && player_matches(*relation, controller, player, after)
                        }
                        PlayerTriggerAction::Discarded => {
                            player_matches(*relation, controller, player, after)
                        }
                        PlayerTriggerAction::DiscardedMatching(filter) => {
                            // CR 701.9c: If a discarded card moves to a hidden zone (e.g. top of
                            // library via Library of Leng) without being revealed as part of the
                            // discard, its characteristics are undefined and cannot satisfy a
                            // characteristic-filtered discard trigger (e.g. Hashaton).
                            !matches!(change.after.object.zone(), ObjectZone::Library(_))
                                && player_matches(*relation, controller, player, after)
                                && filter.matches_appearance_with_names(
                                    source,
                                    controller,
                                    &change.after,
                                    after,
                                )
                        }
                        PlayerTriggerAction::DiscardedByOpponent(opt_filter) => {
                            let cause_controller = match event_cause {
                                EventCause::Instruction { entry, .. } => after
                                    .window
                                    .entries()
                                    .iter()
                                    .chain(after.window.resolving())
                                    .find(|item| item.id() == *entry)
                                    .map(crate::stack_window::StackEntry::controller),
                                _ => None,
                            };
                            player_matches(*relation, controller, player, after)
                                && cause_controller.is_some_and(|actor| actor != player)
                                && opt_filter.is_none_or(|filter| {
                                    !matches!(change.after.object.zone(), ObjectZone::Library(_))
                                        && filter.matches_appearance_with_names(
                                            source,
                                            controller,
                                            &change.after,
                                            after,
                                        )
                                })
                        }
                        _ => false,
                    };
                    if matched {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::Discard {
                                player,
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::TokenCreated => {
                    if let RulesOccurrence::TokenCreated {
                        creator,
                        after: appearance,
                    } = value
                        && player_matches(*relation, controller, *creator, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*creator),
                            related: TriggerRelated::TokenCreated {
                                creator: *creator,
                                after: appearance.as_ref().clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::DrewCard { nth_each_turn } => match (nth_each_turn, value) {
                    (
                        Some(ordinal),
                        RulesOccurrence::CardDrawOrdinal {
                            player,
                            number,
                            card,
                        },
                    ) if player_matches(*relation, controller, *player, after)
                        && *number == i64::from(ordinal.get()).into() =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*player),
                            related: TriggerRelated::CardDrawn {
                                player: *player,
                                card: *card,
                            },
                        });
                    }
                    (None, RulesOccurrence::ZoneChange(change))
                        if let ZoneReason::Draw { player } = change.reason
                            && player_matches(*relation, controller, player, after) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CardDrawn {
                                player,
                                card: change.after.object.id(),
                            },
                        });
                    }
                    _ => {}
                },
                PlayerTriggerAction::DrewMatchingCard(filter) => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && let ZoneReason::Draw { player } = change.reason
                        && player_matches(*relation, controller, player, after)
                        && filter.matches_appearance_with_names(
                            source,
                            controller,
                            &change.after,
                            after,
                        )
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(player),
                            related: TriggerRelated::CardDrawn {
                                player,
                                card: change.after.object.id(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::Scried | PlayerTriggerAction::Surveilled => {
                    let expected = if matches!(action, PlayerTriggerAction::Scried) {
                        crate::effects::LibraryActionKind::Scry
                    } else {
                        crate::effects::LibraryActionKind::Surveil
                    };
                    if let RulesOccurrence::LibraryAction(lib) = value
                        && lib.requested.is_positive()
                        && lib.kind == expected
                        && player_matches(*relation, controller, lib.player, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(lib.player),
                            related: TriggerRelated::LibraryAction(lib.clone()),
                        });
                    }
                }
                PlayerTriggerAction::ArtifactTappedForMana => {
                    if let RulesOccurrence::ArtifactTappedForMana {
                        source: artifact,
                        actor,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*artifact),
                        });
                    }
                }
                PlayerTriggerAction::PermanentTappedForMana(filter) => {
                    if let RulesOccurrence::PermanentTappedForMana {
                        source: perm,
                        actor,
                        appearance,
                        produced_types,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        let matched = filter.any_clause(|&clause| {
                            let mut clause = clause;
                            if clause
                                .flags
                                .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
                            {
                                let produced_colors: BTreeSet<crate::characteristics::Color> =
                                    produced_types.iter().filter_map(|mt| mt.color()).collect();
                                if !matches_source_entry_color(
                                    source.object.id(),
                                    &produced_colors,
                                    after,
                                ) && !matches_source_entry_color(
                                    source.object.id(),
                                    &appearance.colors,
                                    after,
                                ) {
                                    return false;
                                }
                                clause.flags = clause
                                    .flags
                                    .without(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR);
                            }
                            ObjectFilter::Clause(clause).matches_appearance_with_names(
                                source, controller, appearance, after,
                            )
                        });
                        if matched {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*actor),
                                related: TriggerRelated::ManaSource(*perm),
                            });
                        }
                    }
                }
                PlayerTriggerAction::SagaFinalChapterResolved => {
                    if let RulesOccurrence::FinalSagaChapterCompleted {
                        saga,
                        controller: owner,
                        mana_value,
                    } = value
                        && player_matches(*relation, controller, *owner, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::FinalSagaChapter {
                                saga: *saga,
                                mana_value: mana_value.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::ChoseTargets => {
                    if let RulesOccurrence::TargetsChosen {
                        entry,
                        actor,
                        suppress_source_name,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        let suppressed = suppress_source_name.as_deref().is_some_and(|name| {
                            spellwake_contracts::names::EnglishCardName::new(name.to_owned())
                                .is_ok_and(|en| {
                                    after.evaluated.get(source.object.id()).is_some_and(|obj| {
                                        after.name_rules.has_name(&obj.current_names, &en)
                                    })
                                })
                        });
                        if !suppressed {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*actor),
                                related: TriggerRelated::TargetingEntry(*entry),
                            });
                        }
                    }
                }
                PlayerTriggerAction::CommittedCrime => {
                    // CR 700.13: A player commits a crime ONLY as they cast a spell, activate
                    // an ability, or put a triggered ability on the stack targeting an opponent
                    // (never a teammate) or an opponent's battlefield permanent, stack spell/ability,
                    // or graveyard card — at most once per qualifying cast/activation/placement.
                    let is_qualifying_cause = matches!(
                        event_cause,
                        EventCause::CastAnnouncement { .. }
                            | EventCause::ActivatedAbilityCompleted { .. }
                            | EventCause::TriggerTargetsBound { .. }
                    );
                    if !is_qualifying_cause {
                        return Ok(());
                    }
                    match value {
                        RulesOccurrence::PermanentTargeted {
                            object,
                            controller: actor,
                            ..
                        } if player_matches(*relation, controller, *actor, after)
                            && !members.iter().any(|m| m.related_player == Some(*actor))
                            && after.evaluated.get(*object).is_some_and(|o| {
                                let victim = o.controller.unwrap_or(o.owner);
                                matches!(
                                    o.zone,
                                    ObjectZone::Battlefield
                                        | ObjectZone::Stack
                                        | ObjectZone::Graveyard(_)
                                ) && victim != *actor
                                    && !crate::variants::are_teammates(after.teams, *actor, victim)
                            }) =>
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*actor),
                                related: TriggerRelated::ManaSource(*object),
                            });
                        }
                        RulesOccurrence::PlayerTargeted {
                            player,
                            entry,
                            controller: actor,
                            ..
                        } if *player != *actor
                            && !crate::variants::are_teammates(after.teams, *actor, *player)
                            && player_matches(*relation, controller, *actor, after)
                            && !members.iter().any(|m| m.related_player == Some(*actor)) =>
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*actor),
                                related: TriggerRelated::TargetingEntry(*entry),
                            });
                        }
                        RulesOccurrence::StackEntryTargeted {
                            target_controller,
                            entry,
                            controller: actor,
                            ..
                        } if *target_controller != *actor
                            && !crate::variants::are_teammates(
                                after.teams,
                                *actor,
                                *target_controller,
                            )
                            && player_matches(*relation, controller, *actor, after)
                            && !members.iter().any(|m| m.related_player == Some(*actor)) =>
                        {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*actor),
                                related: TriggerRelated::TargetingEntry(*entry),
                            });
                        }
                        _ => {}
                    }
                }
                PlayerTriggerAction::DrewCardExceptFirstInDrawStep => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && let ZoneReason::Draw { player } = change.reason
                        && player_matches(*relation, controller, player, after)
                    {
                        // CR 121.2: Determine this draw's exact ordinal within the draw step
                        // (including batched multi-draw replacements like Thought Reflection).
                        let prior_before_event = before
                            .characteristics
                            .cards_drawn_in_draw_step_counts
                            .get(&player)
                            .copied()
                            .unwrap_or(0);
                        let prior_in_event = event_occurrences
                            .iter()
                            .take_while(|o| o.id != occurrence.id)
                            .filter(|o| {
                                matches!(
                                    &o.value,
                                    RulesOccurrence::ZoneChange(z)
                                        if z.reason == ZoneReason::Draw { player }
                                )
                            })
                            .count();
                        let is_first_draw_step_card = after.step == Some(crate::turn::Step::Draw)
                            && after.window.is_active_seat(player)
                            && prior_before_event == 0
                            && prior_in_event == 0;
                        if !is_first_draw_step_card {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(player),
                                related: TriggerRelated::CardDrawn {
                                    player,
                                    card: change.after.object.id(),
                                },
                            });
                        }
                    }
                }
                PlayerTriggerAction::LandPlayed => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && matches!(change.reason, ZoneReason::LandPlay)
                        && let Some(actor) = change.after.object.controller()
                        && player_matches(*relation, controller, actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(actor),
                            related: TriggerRelated::ZoneChange {
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::LandPlayedFiltered { filter, from_zone } => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && matches!(change.reason, ZoneReason::LandPlay)
                        && let Some(actor) = change.after.object.controller()
                        && player_matches(*relation, controller, actor, after)
                        && match *from_zone {
                            TriggerFromZone::Any => true,
                            TriggerFromZone::Graveyard => {
                                matches!(change.before.object.zone(), ObjectZone::Graveyard(_))
                            }
                            TriggerFromZone::ControllerGraveyard => {
                                change.before.object.zone() == ObjectZone::Graveyard(controller)
                            }
                            TriggerFromZone::OpponentGraveyard => matches!(
                                change.before.object.zone(),
                                ObjectZone::Graveyard(owner)
                                    if player_matches(
                                        TriggerPlayerScope::Relation(PlayerRelation::Opponent),
                                        controller,
                                        owner,
                                        after
                                    )
                            ),
                            TriggerFromZone::Hand => {
                                matches!(change.before.object.zone(), ObjectZone::Hand(_))
                            }
                            TriggerFromZone::Exile => {
                                change.before.object.zone() == ObjectZone::Exile
                            }
                            TriggerFromZone::Library => {
                                matches!(change.before.object.zone(), ObjectZone::Library(_))
                            }
                            TriggerFromZone::Battlefield => {
                                change.before.object.zone() == ObjectZone::Battlefield
                            }
                            TriggerFromZone::NotGraveyardOrExile => !matches!(
                                change.before.object.zone(),
                                ObjectZone::Graveyard(_) | ObjectZone::Exile
                            ),
                            TriggerFromZone::NotBattlefield => {
                                change.before.object.zone() != ObjectZone::Battlefield
                            }
                            TriggerFromZone::NotHand => {
                                !matches!(change.before.object.zone(), ObjectZone::Hand(_))
                            }
                        }
                        && filter.matches_appearance_with_names(
                            source,
                            controller,
                            &change.after,
                            after,
                        )
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(actor),
                            related: TriggerRelated::ZoneChange {
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::Proliferated => {
                    if let RulesOccurrence::Proliferated { player: actor, .. } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::Discovered => {
                    if let RulesOccurrence::Discovered { player, value } = value
                        && player_matches(*relation, controller, *player, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*player),
                            related: TriggerRelated::ActionAmount(value.clone()),
                        });
                    }
                }
                PlayerTriggerAction::Explored => {
                    if let RulesOccurrence::Explored {
                        revealed_land: _,
                        source: exp_src,
                        controller: actor,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(exp_src.id()),
                        });
                    }
                }
                PlayerTriggerAction::ShuffledLibrary => {
                    if let RulesOccurrence::Shuffled(rec) = value
                        && player_matches(*relation, controller, rec.player, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(rec.player),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::SearchedLibrary => {
                    // CR 701.23b: Every library-search path emits exactly one authoritative
                    // `KeywordActionPerformed(SearchedLibrary)` occurrence per search (covering
                    // fail-to-find, multi-card, library-top, bind-only, and replacement searches).
                    if let RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: PlayerTriggerAction::SearchedLibrary,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::FlippedCoin { won: expected } => {
                    if let RulesOccurrence::CoinFlipped { player: actor, won } = value
                        && expected.is_none_or(|w| w == *won)
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::BecameMonarch => {
                    if let RulesOccurrence::MonarchChanged {
                        after: Some(actor), ..
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::SpellCountered => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && matches!(change.reason, ZoneReason::Countered)
                        && change.before.object.zone() == ObjectZone::Stack
                        && let Some(actor) = change.before.object.controller()
                        && player_matches(*relation, controller, actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(actor),
                            related: TriggerRelated::ZoneChange {
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::OwnSpellCountered => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && matches!(change.reason, ZoneReason::Countered)
                        && change.before.object.zone() == ObjectZone::Stack
                        && let Some((caster, _)) = change.before.cast_origin
                        && player_matches(*relation, controller, caster, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(caster),
                            related: TriggerRelated::ZoneChange {
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::SelfSpellCounteredOrFizzled => {
                    if let RulesOccurrence::ZoneChange(change) = value
                        && matches!(
                            change.reason,
                            ZoneReason::Countered | ZoneReason::AllTargetsIllegalExit
                        )
                        && change.before.object.zone() == ObjectZone::Stack
                        && (change.before.object.id() == source.object.id()
                            || change.after.object.id() == source.object.id())
                    {
                        let caster = change
                            .before
                            .cast_origin
                            .map(|(caster, _)| caster)
                            .or_else(|| change.before.object.controller())
                            .unwrap_or(controller);
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(caster),
                            related: TriggerRelated::ZoneChange {
                                before: change.before.clone(),
                                after: change.after.clone(),
                            },
                        });
                    }
                }
                PlayerTriggerAction::FinishedVoting => {
                    if matches!(value, RulesOccurrence::VotesCast { .. })
                        && after
                            .window
                            .participants()
                            .iter()
                            .any(|&seat| player_matches(*relation, controller, seat, after))
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    } else if let RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: PlayerTriggerAction::FinishedVoting,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::GainedEnergy => {
                    if let RulesOccurrence::PlayerCounterChanged {
                        player: actor,
                        kind: crate::effects::CounterKind::Energy,
                        before: old_cnt,
                        after: after_cnt,
                    } = value
                        && after_cnt > old_cnt
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::CounterDelta {
                                object: source.object.id(),
                                delta: after_cnt.minus(old_cnt),
                                kind: None,
                            },
                        });
                    }
                }
                PlayerTriggerAction::Saddled => {
                    if let RulesOccurrence::PowerAbilityResolved {
                        source: mount,
                        kind: crate::activated::PowerAbility::Saddle,
                        ..
                    } = value
                        && let Some(actor) = after.evaluated.get(*mount).and_then(|v| v.controller)
                        && player_matches(*relation, controller, actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(actor),
                            related: TriggerRelated::ManaSource(*mount),
                        });
                    }
                }
                PlayerTriggerAction::RolledDie { filter } => {
                    if let RulesOccurrence::DieRolled {
                        player: actor,
                        sides,
                        result,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        let matched = match filter {
                            None => true,
                            Some(crate::program::DieRollTriggerFilter::Exact(n)) => *n == *result,
                            Some(crate::program::DieRollTriggerFilter::AtLeast(n)) => *result >= *n,
                            Some(crate::program::DieRollTriggerFilter::ExactWithSides {
                                value,
                                sides: req_sides,
                            }) => *value == *result && *req_sides == *sides,
                            Some(crate::program::DieRollTriggerFilter::HighestNatural) => {
                                *sides > 0 && *result == *sides
                            }
                            Some(crate::program::DieRollTriggerFilter::NthThisTurn(n)) => {
                                let before_cnt = before
                                    .characteristics
                                    .dice_rolled_this_turn
                                    .get(actor)
                                    .copied()
                                    .unwrap_or(0);
                                let prior_in_event = u16::try_from(
                                    event_occurrences
                                        .iter()
                                        .take_while(|o| o.id != occurrence.id)
                                        .filter(|o| {
                                            matches!(
                                                &o.value,
                                                RulesOccurrence::DieRolled { player: p, .. } if p == actor
                                            )
                                        })
                                        .count(),
                                )
                                .unwrap_or(u16::MAX);
                                before_cnt.saturating_add(prior_in_event).saturating_add(1) == *n
                            }
                        };
                        if matched {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*actor),
                                related: TriggerRelated::DieRollResult(*result),
                            });
                        }
                    } else if let RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: PlayerTriggerAction::RolledDie { filter: seen },
                    } = value
                        && (filter.is_none() || *filter == *seen)
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::OpenedAttraction => {
                    if let RulesOccurrence::AttractionOpened {
                        player: actor,
                        attraction,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*attraction),
                        });
                    }
                }
                PlayerTriggerAction::VisitedAttraction => {
                    if let RulesOccurrence::AttractionVisited {
                        player: actor,
                        attraction,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*attraction),
                        });
                    }
                }
                PlayerTriggerAction::RolledToVisitAttractions => {
                    if let RulesOccurrence::RolledToVisitAttractions {
                        player: actor,
                        result,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::DieRollResult(*result),
                        });
                    }
                }
                PlayerTriggerAction::ClaimedAttractionPrize => {
                    if let RulesOccurrence::AttractionPrizeClaimed {
                        player: actor,
                        attraction,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*attraction),
                        });
                    }
                }
                PlayerTriggerAction::Planeswalked => {
                    if let RulesOccurrence::PlanarEvent {
                        event:
                            crate::program::PlanarTriggerEvent::PlaneswalkToSelf
                            | crate::program::PlanarTriggerEvent::EncounterPhenomenon,
                        plane,
                        player: actor,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*plane),
                        });
                    }
                }
                PlayerTriggerAction::RolledPlanarDie { blank_only } => {
                    if let RulesOccurrence::PlanarDieRolled {
                        player: actor,
                        outcome,
                    } = value
                        && (!*blank_only || *outcome == crate::variants::PlanarDieOutcome::Blank)
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::SetSchemeInMotion { non_ongoing_only } => {
                    if let RulesOccurrence::SchemeSetInMotion { scheme, archenemy } = value
                        && player_matches(*relation, controller, *archenemy, after)
                    {
                        let matches_ongoing_filter = !*non_ongoing_only
                            || after.evaluated.get(*scheme).is_some_and(|view| {
                                !view
                                    .current_supertypes
                                    .contains(&crate::program::Supertype::Ongoing)
                            });
                        if matches_ongoing_filter {
                            members.push(TriggerCauseMember {
                                occurrence: occurrence.id,
                                related_player: Some(*archenemy),
                                related: TriggerRelated::SchemeSetInMotion { scheme: *scheme },
                            });
                        }
                    }
                }
                PlayerTriggerAction::TookInitiative => {
                    if let RulesOccurrence::TookInitiative { player: actor } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                }
                PlayerTriggerAction::AssembledContraption => {
                    if let RulesOccurrence::ContraptionAssembled {
                        player: actor,
                        contraption,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*contraption),
                        });
                    }
                }
                PlayerTriggerAction::CrankedContraption => {
                    if let RulesOccurrence::ContraptionCranked {
                        player: actor,
                        contraption,
                    } = value
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::ManaSource(*contraption),
                        });
                    }
                }
                PlayerTriggerAction::CopiedSpellOrAbility(spell_filter) => match value {
                    RulesOccurrence::CopyCreated {
                        entry,
                        controller: copying_player,
                        copiable_card_types,
                        ..
                    } if player_matches(*relation, controller, *copying_player, after)
                        && spell_filter
                            .is_none_or(|f| f.matches_card_types(copiable_card_types)) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*copying_player),
                            related: TriggerRelated::SpellCopied {
                                entry: *entry,
                                card_types: copiable_card_types.clone(),
                            },
                        });
                    }
                    RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: PlayerTriggerAction::CopiedSpellOrAbility(None),
                    } if spell_filter.is_none()
                        && player_matches(*relation, controller, *actor, after) =>
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: TriggerRelated::StateTriggerSource(source.object.id()),
                        });
                    }
                    _ => {}
                },
                other @ (PlayerTriggerAction::Investigated
                | PlayerTriggerAction::Connived
                | PlayerTriggerAction::Foraged
                | PlayerTriggerAction::CollectedEvidence
                | PlayerTriggerAction::Foretold
                | PlayerTriggerAction::Exerted
                | PlayerTriggerAction::Plotted
                | PlayerTriggerAction::Clashed
                | PlayerTriggerAction::Exhausted
                | PlayerTriggerAction::Evolved
                | PlayerTriggerAction::RingTemptsYou
                | PlayerTriggerAction::Expend(_)
                | PlayerTriggerAction::Populated
                | PlayerTriggerAction::Ventured
                | PlayerTriggerAction::CompletedDungeon
                | PlayerTriggerAction::ManifestedDread
                | PlayerTriggerAction::PaidLife
                | PlayerTriggerAction::GaveGift
                | PlayerTriggerAction::WonClash
                | PlayerTriggerAction::Enlisted
                | PlayerTriggerAction::Trained
                | PlayerTriggerAction::KickedSpell
                | PlayerTriggerAction::ScryToBottom
                | PlayerTriggerAction::Waterbended
                | PlayerTriggerAction::Earthbent
                | PlayerTriggerAction::Firebended
                | PlayerTriggerAction::Airbended
                | PlayerTriggerAction::DiscardedAtRandom
                | PlayerTriggerAction::SelectedTargetsAtRandom
                | PlayerTriggerAction::ChoseModesAtRandom
                | PlayerTriggerAction::FlippedOneOrMoreCoins
                | PlayerTriggerAction::RolledOneOrMoreDice
                | PlayerTriggerAction::CrankedOneOrMoreContraptions) => {
                    if let RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: seen,
                    } = value
                        && seen == other
                        && player_matches(*relation, controller, *actor, after)
                    {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(*actor),
                            related: if *seen == PlayerTriggerAction::ScryToBottom {
                                TriggerRelated::ActionAmount(1.into())
                            } else {
                                TriggerRelated::StateTriggerSource(source.object.id())
                            },
                        });
                    }
                }
            }
        }
        TriggerEvent::LifeChanged {
            kind,
            player,
            exact_amount,
        } => {
            if let RulesOccurrence::LifeChanged(change) = value
                && change.kind == *kind
                && player_matches(*player, controller, change.player, after)
                && exact_amount.is_none_or(|n| change.amount == RulesInteger::from(i64::from(n)))
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(change.player),
                    related: TriggerRelated::LifeChanged(change.clone()),
                });
            }
        }
        TriggerEvent::LifeLossFromControllerSpellOrAbility {
            player,
            exact_amount,
        } => {
            let cause_ok = match event_cause {
                EventCause::Instruction { entry, .. } => after
                    .window
                    .entries()
                    .iter()
                    .chain(after.window.resolving())
                    .chain(before.window.entries().iter())
                    .chain(before.window.resolving())
                    .find(|item| item.id() == *entry)
                    .is_some_and(|item| item.controller() == controller),
                _ => false,
            };
            if cause_ok
                && let RulesOccurrence::LifeChanged(change) = value
                && change.kind == crate::life::LifeChangeKind::Loss
                && player_matches(*player, controller, change.player, after)
                && exact_amount.is_none_or(|n| change.amount == RulesInteger::from(i64::from(n)))
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(change.player),
                    related: TriggerRelated::LifeChanged(change.clone()),
                });
            }
        }
        TriggerEvent::PlayerLosesGame(relation) => {
            if let RulesOccurrence::PlayerLost { player, .. } = value
                && player_matches(*relation, controller, *player, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*player),
                    related: TriggerRelated::PlayerLost(*player),
                });
            }
        }
        TriggerEvent::ScopedPlayerLosesGame(scope) => {
            if let RulesOccurrence::PlayerLost { player, .. } = value
                && player_scope_matches(*scope, source, controller, *player, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*player),
                    related: TriggerRelated::PlayerLost(*player),
                });
            }
        }
        TriggerEvent::StepBegan { step, player } => {
            if let RulesOccurrence::StepBegan { position, active } = value
                && position.step == *step
            {
                let active_seats: Vec<SeatId> = if after.characteristics.uses_shared_team_turns
                    || after.window.allies.contains(active)
                {
                    let mut team: Vec<SeatId> = after
                        .window
                        .participants()
                        .iter()
                        .copied()
                        .filter(|seat| {
                            after.characteristics.is_active_seat(*active, *seat)
                                || (after.window.allies.contains(active)
                                    && after.window.allies.contains(seat))
                        })
                        .collect();
                    if team.is_empty() {
                        team.push(*active);
                    }
                    team
                } else {
                    vec![*active]
                };
                let matching_seats: Vec<SeatId> = active_seats
                    .into_iter()
                    .filter(|&seat| match *player {
                        TriggerPlayerScope::Relation(PlayerRelation::AnyParticipant) => true,
                        other => player_scope_matches(other, source, controller, seat, after),
                    })
                    .collect();
                if matching_seats.len() == 1 {
                    let seat = matching_seats[0];
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(seat),
                        related: TriggerRelated::Step {
                            position: *position,
                            active: seat,
                        },
                    });
                } else if matching_seats.len() > 1 {
                    // CR 805.4d: An ability that triggers at the beginning of "each player's" or
                    // "each opponent's" step triggers once per appropriate active teammate only if
                    // its intervening "if" clause or effect refers to "that player" / "that
                    // opponent"; otherwise it triggers only once for the active team.
                    let per_player = !matches!(*player, TriggerPlayerScope::OpponentsTeam)
                        && (intervening_if.is_some_and(condition_expr_refers_to_step_player)
                            || step_trigger_body_refers_to_step_player(&ability.body));
                    let emit_seats = if per_player {
                        matching_seats.as_slice()
                    } else {
                        &matching_seats[..1]
                    };
                    for &seat in emit_seats {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(seat),
                            related: TriggerRelated::Step {
                                position: *position,
                                active: seat,
                            },
                        });
                    }
                }
            }
        }
        TriggerEvent::Planar(expected_event) => {
            if let RulesOccurrence::PlanarEvent {
                event,
                plane,
                player,
            } = value
                && event == expected_event
                && *plane == source.object.id()
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*player),
                    related: TriggerRelated::Planar {
                        event: *event,
                        plane: *plane,
                    },
                });
            }
        }
        TriggerEvent::SchemeSetInMotion => {
            if let RulesOccurrence::SchemeSetInMotion { scheme, archenemy } = value
                && *scheme == source.object.id()
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*archenemy),
                    related: TriggerRelated::SchemeSetInMotion { scheme: *scheme },
                });
            }
        }
        // Tabletop honor-system events and compound disjunctions.
        TriggerEvent::ManualTabletopClaim {
            any_player_can_trigger,
            ..
        } => {
            if let RulesOccurrence::ManualTabletopClaim {
                source: occ_src,
                claimant,
                ..
            } = value
                && *occ_src == object
                && (*any_player_can_trigger || *claimant == controller)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*claimant),
                    related: TriggerRelated::StateTriggerSource(object),
                });
            }
        }
        TriggerEvent::PlayerAugmentsEnchantsOrMutates { player, filter } => {
            if let RulesOccurrence::AttachmentChanged {
                source: aura_id,
                after: Some(crate::targets::TargetRef::Object(host)),
                ..
            } = value
            {
                let is_aura = after.evaluated.get(*aura_id).is_some_and(|v| {
                    v.defined
                        .enchantment_subtypes
                        .contains(&crate::program::EnchantmentSubtype::Aura)
                });
                let actor_seat = after
                    .evaluated
                    .get(*aura_id)
                    .and_then(|v| v.controller)
                    .unwrap_or(controller);
                if is_aura
                    && player_scope_matches(*player, source, controller, actor_seat, after)
                    && let Some(host_app) = after.appearance(*host)
                    && filter.matches_appearance_with_names(source, controller, &host_app, after)
                {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(actor_seat),
                        related: TriggerRelated::StateTriggerSource(*host),
                    });
                }
            } else if let RulesOccurrence::Mutated { permanent } = value
                && let Some(actor_seat) = after.evaluated.get(*permanent).and_then(|v| v.controller)
                && player_scope_matches(*player, source, controller, actor_seat, after)
                && let Some(host_app) = after.appearance(*permanent)
                && filter.matches_appearance_with_names(source, controller, &host_app, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(actor_seat),
                    related: TriggerRelated::StateTriggerSource(*permanent),
                });
            }
        }
        TriggerEvent::PlayerPaysTax {
            payer,
            source: source_filter,
        } => {
            if let RulesOccurrence::TaxPaid {
                payer: p,
                source: tax_src,
                mana_paid,
            } = value
                && player_scope_matches(*payer, source, controller, *p, after)
                && tax_src.is_some_and(|sid| {
                    after.appearance(sid).is_some_and(|app| {
                        source_filter.matches_appearance_with_names(source, controller, &app, after)
                    })
                })
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*p),
                    related: TriggerRelated::ReflexiveTrigger {
                        chosen_x: Some(RulesInteger::from(i64::from(*mana_paid))),
                        subject: *tax_src,
                    },
                });
            }
        }
        TriggerEvent::SpellCausesCardAdvantage { spell_filter } => {
            if let RulesOccurrence::SpellCausedCardAdvantage {
                controller: spell_ctrl,
                spell,
            } = value
                && let Some(app) = after
                    .appearance(*spell)
                    .or_else(|| before.appearance(*spell))
                && spell_filter.matches_appearance_with_names(source, controller, &app, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*spell_ctrl),
                    related: TriggerRelated::StateTriggerSource(*spell),
                });
            }
        }
        TriggerEvent::AmbiguitySpellPlayed => {
            if let RulesOccurrence::CastCompleted(cast) = value
                && let Some(spell_obj) = after
                    .window
                    .entries()
                    .iter()
                    .chain(after.window.resolving())
                    .find(|item| item.id() == cast.entry())
                    .and_then(|item| match item.kind() {
                        crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    })
                && let Some(card) = after.window.cards().get(spell_obj)
                && let Some(cid) = card.card_id()
                && let Some(prog) = after.programs.get(&cid)
            {
                let counters_spell = match &prog.kind {
                    crate::program::ProgramKind::Spell(spell) => {
                        spell.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                crate::program::Instruction::StackOp(spec)
                                    if matches!(spec.op, crate::toolbox::StackOpKind::Counter { .. })
                            )
                        })
                    }
                    _ => false,
                };
                let enters_with_counters = !prog.entry_counter_abilities.is_empty();
                if counters_spell || enters_with_counters {
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player: Some(cast.controller()),
                        related: TriggerRelated::StateTriggerSource(spell_obj),
                    });
                }
            }
        }
        TriggerEvent::CounterTrackMoved {
            counter_type,
            from_position,
            to_position,
            player,
        } => {
            if let RulesOccurrence::CounterTrackMoved {
                source: occ_src,
                player: occ_player,
                counter_type: occ_ct,
                from_position: occ_from,
                to_position: occ_to,
            } = value
                && *occ_src == object
                && occ_ct.eq_ignore_ascii_case(counter_type)
                && from_position
                    .as_deref()
                    .is_none_or(|req| occ_from.as_deref() == Some(req))
                && to_position
                    .as_deref()
                    .is_none_or(|req| occ_to.as_deref() == Some(req))
                && player.is_none_or(|scope| {
                    occ_player
                        .is_some_and(|p| player_scope_matches(scope, source, controller, p, after))
                })
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: *occ_player,
                    related: TriggerRelated::StateTriggerSource(object),
                });
            }
        }
        TriggerEvent::ChecklistObjectiveCompleted { player } => {
            if let RulesOccurrence::ChecklistObjectiveCompleted {
                source: occ_src,
                player: p,
                ..
            } = value
                && *occ_src == object
                && player_scope_matches(*player, source, controller, *p, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*p),
                    related: TriggerRelated::StateTriggerSource(object),
                });
            }
        }
        TriggerEvent::NotedWordGuessed => {
            if let RulesOccurrence::NotedWordGuessed {
                source: occ_src,
                player: p,
            } = value
                && *occ_src == object
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*p),
                    related: TriggerRelated::StateTriggerSource(object),
                });
            }
        }
        TriggerEvent::PutHatStickerOn { subject } => {
            if let RulesOccurrence::StickerPut {
                object: target_obj,
                player: p,
                ..
            } = value
                && let Some(app) = after.appearance(*target_obj)
                && subject.matches_appearance_with_names(source, controller, &app, after)
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*p),
                    related: TriggerRelated::StateTriggerSource(*target_obj),
                });
            }
        }
        TriggerEvent::ThatManaIsSpent => {}
        TriggerEvent::DrawsSpecificCard { player } => {
            if let RulesOccurrence::CardDrawOrdinal {
                player: p,
                card: drawn_card,
                ..
            } = value
                && player_scope_matches(*player, source, controller, *p, after)
                && *drawn_card == object
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*p),
                    related: TriggerRelated::CardDrawn {
                        player: *p,
                        card: *drawn_card,
                    },
                });
            }
        }
        TriggerEvent::AnyOf(_) => {}
        TriggerEvent::DoorUnlocked {
            subject,
            fully_unlocked_only,
            door,
        } => {
            if let RulesOccurrence::DoorUnlocked {
                object,
                player,
                half,
                fully_unlocked,
            } = value
                && (!*fully_unlocked_only || *fully_unlocked)
                && door.is_none_or(|required| required == *half)
                && after.appearance(*object).is_some_and(|appearance| {
                    subject.matches_appearance_with_names(source, controller, &appearance, after)
                })
            {
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(*player),
                    related: TriggerRelated::ManaSource(*object),
                });
            }
        }
        TriggerEvent::EntersWithoutBeingPlayed { subject } => match value {
            RulesOccurrence::ZoneChange(change)
                if change.before.object.zone() != ObjectZone::Battlefield
                    && change.after.object.zone() == ObjectZone::Battlefield
                    && change.before.cast_origin.is_none()
                    && change.reason != ZoneReason::LandPlay
                    && !enters_trigger_suppressed(
                        after,
                        change.after.object.id(),
                        source.object.id(),
                    )
                    && subject.matches_appearance_with_names(
                        source,
                        controller,
                        &change.after,
                        after,
                    ) =>
            {
                let player = change
                    .after
                    .object
                    .controller()
                    .ok_or(TriggerError::InvalidWorld)?;
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(player),
                    related: TriggerRelated::ZoneChange {
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                });
            }
            RulesOccurrence::TokenCreated {
                creator,
                after: created,
            } if !enters_trigger_suppressed(after, created.object.id(), source.object.id())
                && subject.matches_appearance_with_names(source, controller, created, after) =>
            {
                let player = created
                    .object
                    .controller()
                    .ok_or(TriggerError::InvalidWorld)?;
                members.push(TriggerCauseMember {
                    occurrence: occurrence.id,
                    related_player: Some(player),
                    related: TriggerRelated::TokenCreated {
                        creator: *creator,
                        after: created.as_ref().clone(),
                    },
                });
            }
            _ => {}
        },
        TriggerEvent::DealsAtLeastDamage {
            source: source_filter,
            recipient,
            min_damage,
            exact,
            combat_only,
            batch_by_source,
        } => {
            let RulesOccurrence::DamageDealt {
                damage,
                kind,
                source_subtypes,
                ..
            } = value
            else {
                return Ok(());
            };
            match combat_only {
                Some(true) if *kind != DamageKind::Combat => return Ok(()),
                Some(false) if *kind != DamageKind::Noncombat => return Ok(()),
                _ => {}
            }
            let threshold = RulesInteger::from(i64::from(*min_damage));
            let amount_ok = if *exact {
                damage.amount == threshold
            } else {
                damage.amount >= threshold
            };
            if !amount_ok {
                return Ok(());
            }
            let source_ok = match damage.source.id() {
                crate::damage::DamageSourceId::Object(dealer) => {
                    if *source_filter == ObjectFilter::self_object() {
                        dealer == source.object.id()
                    } else if *source_filter == ObjectFilter::any().attached_to_self() {
                        source.attached_to == Some(crate::targets::TargetRef::Object(dealer))
                    } else if *source_filter == ObjectFilter::any().controlled() {
                        damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else if *source_filter == ObjectFilter::any() {
                        true
                    } else {
                        damage_source_matches_object_filter(
                            *source_filter,
                            dealer,
                            damage,
                            source,
                            controller,
                            after,
                        )
                    }
                }
                crate::damage::DamageSourceId::SpellCopy(_)
                | crate::damage::DamageSourceId::Emblem(_) => {
                    if *source_filter == ObjectFilter::any().controlled() {
                        damage.source.controller() == controller
                    } else if *source_filter == ObjectFilter::any().opposing() {
                        player_matches(
                            PlayerRelation::Opponent,
                            controller,
                            damage.source.controller(),
                            after,
                        )
                    } else if *source_filter == ObjectFilter::any() {
                        true
                    } else {
                        *recipient == DamageTriggerRecipient::Controller
                            && match source_filter {
                                ObjectFilter::Clause(c) => match c.subtypes {
                                    SubtypeFilter::Has(k) => source_subtypes.contains(&k),
                                    SubtypeFilter::Lacks(k) => !source_subtypes.contains(&k),
                                    SubtypeFilter::AnyOf(ks) => {
                                        ks.iter().any(|k| source_subtypes.contains(k))
                                    }
                                    SubtypeFilter::NoneOf(ks) => {
                                        ks.iter().all(|k| !source_subtypes.contains(k))
                                    }
                                    SubtypeFilter::AnyOfList(list) => list.iter().any(|item| {
                                        matches!(item, crate::program::SingleSubtype::Creature(k) if source_subtypes.contains(k))
                                    }),
                                    SubtypeFilter::AllOfList(list) => list.iter().all(|item| {
                                        matches!(item, crate::program::SingleSubtype::Creature(k) if source_subtypes.contains(k))
                                    }),
                                    SubtypeFilter::NoneOfList(list) => list.iter().all(|item| {
                                        matches!(item, crate::program::SingleSubtype::Creature(k) if !source_subtypes.contains(k))
                                    }),
                                    SubtypeFilter::Any => true,
                                    _ => false,
                                },
                                ObjectFilter::Either(_, _) | ObjectFilter::AnyOf { .. } => false,
                            }
                    }
                }
            };
            if !source_ok {
                return Ok(());
            }
            let rec_ok = match *recipient {
                DamageTriggerRecipient::Any => true,
                DamageTriggerRecipient::AnyPlayer => {
                    matches!(damage.target, DamageRecipient::Player(_))
                }
                DamageTriggerRecipient::Opponent => {
                    matches!(damage.target, DamageRecipient::Player(p) if player_matches(PlayerRelation::Opponent, controller, p, after))
                }
                DamageTriggerRecipient::OtherPlayer => {
                    matches!(damage.target, DamageRecipient::Player(p) if player_matches(PlayerRelation::OtherPlayer, controller, p, after))
                }
                DamageTriggerRecipient::Controller => {
                    damage.target == DamageRecipient::Player(controller)
                }
                DamageTriggerRecipient::EnchantedPlayer => matches!(
                    damage.target,
                    DamageRecipient::Player(p)
                        if source.attached_to == Some(crate::targets::TargetRef::Player(p))
                ),
                DamageTriggerRecipient::AttachedPermanent => matches!(
                    damage.target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if source.attached_to == Some(crate::targets::TargetRef::Object(id))
                ),
                DamageTriggerRecipient::ChallengeDeck => matches!(
                    damage.target,
                    DamageRecipient::Player(p)
                        if after.characteristics.challenge_deck_seat == Some(p)
                ),
                DamageTriggerRecipient::ChallengeHeroes => matches!(
                    damage.target,
                    DamageRecipient::Player(p)
                        if after
                            .characteristics
                            .challenge_deck_seat
                            .is_some_and(|cd| cd != p)
                ),
                DamageTriggerRecipient::Creature => {
                    matches!(damage.target, DamageRecipient::Creature(_))
                }
                DamageTriggerRecipient::Planeswalker => {
                    matches!(damage.target, DamageRecipient::Planeswalker(_))
                }
                DamageTriggerRecipient::Battle => {
                    matches!(damage.target, DamageRecipient::Battle(_))
                }
                DamageTriggerRecipient::PlayerOrPlaneswalker => matches!(
                    damage.target,
                    DamageRecipient::Player(_) | DamageRecipient::Planeswalker(_)
                ),
                DamageTriggerRecipient::PlayerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Player(_) | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::PlaneswalkerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Planeswalker(_) | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::OpponentOrBattle => match damage.target {
                    DamageRecipient::Player(p) => {
                        player_matches(PlayerRelation::Opponent, controller, p, after)
                    }
                    DamageRecipient::Battle(_) => true,
                    _ => false,
                },
                DamageTriggerRecipient::PlayerPlaneswalkerOrBattle => matches!(
                    damage.target,
                    DamageRecipient::Player(_)
                        | DamageRecipient::Planeswalker(_)
                        | DamageRecipient::Battle(_)
                ),
                DamageTriggerRecipient::OpponentOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(p) => {
                        player_matches(PlayerRelation::Opponent, controller, p, after)
                    }
                    DamageRecipient::Planeswalker(id) => after
                        .evaluated
                        .get(id)
                        .and_then(|p| p.controller)
                        .is_some_and(|c| {
                            player_matches(PlayerRelation::Opponent, controller, c, after)
                        }),
                    _ => false,
                },
                DamageTriggerRecipient::ControllerOrPlaneswalker => match damage.target {
                    DamageRecipient::Player(p) => p == controller,
                    DamageRecipient::Planeswalker(id) => {
                        after.evaluated.get(id).and_then(|p| p.controller) == Some(controller)
                    }
                    _ => false,
                },
                DamageTriggerRecipient::SelfObject => matches!(
                    damage.target,
                    DamageRecipient::Creature(id)
                        | DamageRecipient::Planeswalker(id)
                        | DamageRecipient::Battle(id)
                        if id == source.object.id()
                ),
                DamageTriggerRecipient::MatchingObject(filter) => damage_recipient_matches_object(
                    damage.target,
                    filter,
                    source,
                    controller,
                    after,
                )
                .is_some(),
                DamageTriggerRecipient::ControllerOrMatchingPermanent(filter) => {
                    damage.target == DamageRecipient::Player(controller)
                        || damage_recipient_matches_object(
                            damage.target,
                            filter,
                            source,
                            controller,
                            after,
                        )
                        .is_some()
                }
                DamageTriggerRecipient::SourceOwner => matches!(
                    damage.target,
                    DamageRecipient::Player(p) if damage_source_owner(damage, after) == Some(p)
                ),
                DamageTriggerRecipient::Grantor(seat) => matches!(
                    damage.target,
                    DamageRecipient::Player(p) if seat == Some(p)
                ),
                DamageTriggerRecipient::TargetOfSource => {
                    damage_recipient_is_target_of_source(damage, after)
                }
            };
            if rec_ok {
                if *batch_by_source {
                    let source_rel = TriggerRelated::DamageSource(damage.source.id());
                    if !members.iter().any(|m| m.related == source_rel) {
                        members.push(TriggerCauseMember {
                            occurrence: occurrence.id,
                            related_player: Some(controller),
                            related: source_rel,
                        });
                    }
                } else {
                    let (related_player, related) =
                        if *recipient == DamageTriggerRecipient::AttachedPermanent {
                            let src_ctrl = damage.source.controller();
                            (Some(src_ctrl), damage_cause(damage, src_ctrl))
                        } else {
                            match damage.target {
                                DamageRecipient::Player(p) => (Some(p), damage_cause(damage, p)),
                                DamageRecipient::Creature(id)
                                | DamageRecipient::Planeswalker(id)
                                | DamageRecipient::Battle(id) => (
                                    after
                                        .evaluated
                                        .get(id)
                                        .and_then(|p| p.controller)
                                        .or(Some(controller)),
                                    TriggerRelated::DamageDealtToPermanent {
                                        recipient: id,
                                        attempt: damage.attempt,
                                        amount: damage.amount.clone(),
                                    },
                                ),
                            }
                        };
                    members.push(TriggerCauseMember {
                        occurrence: occurrence.id,
                        related_player,
                        related,
                    });
                }
            }
        }
    }
    if deferred_if && members.len() > start_len {
        let mut kept = Vec::with_capacity(members.len() - start_len);
        for m in members.drain(start_len..) {
            let (eval_view, ctx) = if let TriggerRelated::ZoneChange { before: b, .. } = &m.related
                && b.object.zone() == ObjectZone::Battlefield
            {
                let mut c = member_event_context(&m, before);
                c.0 = Some(b.object.id());
                (before, c)
            } else {
                (after, member_event_context(&m, after))
            };
            if check_intervening_if_with_ctx(
                intervening_if,
                ability,
                source,
                controller,
                value,
                eval_view,
                ctx,
            ) {
                kept.push(m);
            }
        }
        members.extend(kept);
    }
    Ok(())
}

fn count_matching_spell_object_targets(
    obj_filter: crate::program::SpellTargetObjectFilter,
    source: &SupportedAppearance,
    controller: SeatId,
    cast: &CastOccurrence,
    after: &RulesView<'_>,
) -> usize {
    let full_filter = obj_filter.to_object_filter();
    let ctx = crate::characteristics::WorldEvalCtx {
        active_player: after.window.active_player(),
        step: after.step,
        participants: after.window.participants(),
        life: Some(after.life),
        combat: after.combat,
        cards: after.cards,
        programs: after.programs,
        state: after.characteristics,
        objects: &after.evaluated.objects,
        source: source.object.id(),
        controller,
        name_rules: after.name_rules,
        trigger_subject: Some(cast.spell().object.id()),
        related_player: Some(cast.controller()),
        defending_player: None,
        mana: None,
    };
    let mut matched = BTreeSet::new();
    if let Some(entry) = after
        .window
        .entries()
        .iter()
        .find(|entry| entry.id() == cast.entry())
    {
        for target in entry.targets().targets() {
            if let crate::targets::TargetRef::Object(obj_id) = target.choice().target
                && after.evaluated.get(obj_id).is_some_and(|p| {
                    crate::characteristics::matches_world_object_filter(&ctx, full_filter, p)
                })
            {
                matched.insert(obj_id);
            }
        }
    }
    matched.len()
}

fn matches_cast_spell_filter(
    filter: SpellFilter,
    source: &SupportedAppearance,
    controller: SeatId,
    cast: &CastOccurrence,
    after: &RulesView<'_>,
) -> bool {
    let zone_ok = match filter.cast_zone {
        SpellCastZoneFilter::Any => true,
        SpellCastZoneFilter::OwnLibrary => cast.cast_from_library == Some(controller),
        SpellCastZoneFilter::Graveyard => cast.cast_from_graveyard,
        SpellCastZoneFilter::Exile => cast.cast_from_exile,
        SpellCastZoneFilter::Hand => cast.cast_from_hand,
        SpellCastZoneFilter::NotOwnersHand => !cast
            .spell()
            .cast_origin
            .is_some_and(|(_, from_hand)| from_hand),
        SpellCastZoneFilter::ZoneMask(mask) => {
            ((mask & SpellCastZoneFilter::ZONE_HAND) != 0 && cast.cast_from_hand)
                || ((mask & SpellCastZoneFilter::ZONE_GRAVEYARD) != 0 && cast.cast_from_graveyard)
                || ((mask & SpellCastZoneFilter::ZONE_EXILE) != 0 && cast.cast_from_exile)
                || ((mask & SpellCastZoneFilter::ZONE_LIBRARY) != 0
                    && cast.cast_from_library.is_some())
                || ((mask & SpellCastZoneFilter::ZONE_COMMAND) != 0
                    && !cast.cast_from_hand
                    && !cast.cast_from_graveyard
                    && !cast.cast_from_exile
                    && cast.cast_from_library.is_none()
                    && cast.spell.commander_owner.is_some())
        }
        SpellCastZoneFilter::LinkedExile => {
            cast.cast_from_exile
                && cast.cast_original_object.is_some_and(|orig| {
                    let src = source.object.id();
                    after
                        .characteristics
                        .linked_exiles
                        .get(&src)
                        .is_some_and(|list| list.contains(&orig))
                        || after
                            .characteristics
                            .imprinted_cards
                            .get(&src)
                            .is_some_and(|list| list.contains(&orig))
                        || after
                            .characteristics
                            .ability_donors_in_exile
                            .get(&src)
                            .is_some_and(|list| list.contains(&orig))
                })
        }
    };
    if !zone_ok {
        return false;
    }
    if filter.card_only
        && after
            .window
            .entries()
            .iter()
            .find(|entry| entry.id() == cast.entry())
            .is_some_and(|entry| {
                matches!(
                    entry.kind(),
                    crate::stack_window::StackKind::SpellCopy { .. }
                )
            })
    {
        return false;
    }
    let target_shape_ok = match filter.target_shape {
        SpellTargetShape::Any => true,
        SpellTargetShape::SingleTarget => after
            .window
            .entries()
            .iter()
            .find(|entry| entry.id() == cast.entry())
            .is_some_and(|entry| entry.targets().targets().len() == 1),
        SpellTargetShape::TargetingOnlyObject(obj_filter) => {
            let full_filter = obj_filter.to_object_filter();
            let ctx = crate::characteristics::WorldEvalCtx {
                active_player: after.window.active_player(),
                step: after.step,
                participants: after.window.participants(),
                life: Some(after.life),
                combat: after.combat,
                cards: after.cards,
                programs: after.programs,
                state: after.characteristics,
                objects: &after.evaluated.objects,
                source: source.object.id(),
                controller,
                name_rules: after.name_rules,
                trigger_subject: Some(cast.spell().object.id()),
                related_player: Some(cast.controller()),
                defending_player: None,
                mana: None,
            };
            after
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == cast.entry())
                .is_some_and(|entry| {
                    // CR 115.9b: "targets only a single <object>" requires all target instances
                    // to point to the same single matching object.
                    matches!(
                        entry.targets().sole_distinct_target(),
                        Some(crate::targets::TargetRef::Object(obj_id))
                            if after.evaluated.get(obj_id).is_some_and(|p| {
                                crate::characteristics::matches_world_object_filter(
                                    &ctx,
                                    full_filter,
                                    p,
                                )
                            })
                    )
                })
        }
        SpellTargetShape::TargetingPlayerOrObject {
            player,
            object,
            single_target_only,
        } => {
            let full_filter = object.to_object_filter();
            let ctx = crate::characteristics::WorldEvalCtx {
                active_player: after.window.active_player(),
                step: after.step,
                participants: after.window.participants(),
                life: Some(after.life),
                combat: after.combat,
                cards: after.cards,
                programs: after.programs,
                state: after.characteristics,
                objects: &after.evaluated.objects,
                source: source.object.id(),
                controller,
                name_rules: after.name_rules,
                trigger_subject: Some(cast.spell().object.id()),
                related_player: Some(cast.controller()),
                defending_player: None,
                mana: None,
            };
            after
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == cast.entry())
                .is_some_and(|entry| {
                    let matches_ref = |tref: crate::targets::TargetRef| match tref {
                        crate::targets::TargetRef::Player(seat) => {
                            player_matches(player, controller, seat, after)
                        }
                        crate::targets::TargetRef::Object(obj_id) => {
                            after.evaluated.get(obj_id).is_some_and(|p| {
                                crate::characteristics::matches_world_object_filter(
                                    &ctx,
                                    full_filter,
                                    p,
                                )
                            })
                        }
                        crate::targets::TargetRef::Stack(_) => false,
                    };
                    if single_target_only {
                        entry
                            .targets()
                            .sole_distinct_target()
                            .is_some_and(matches_ref)
                    } else {
                        entry
                            .targets()
                            .targets()
                            .iter()
                            .any(|target| matches_ref(target.choice().target))
                    }
                })
        }
        SpellTargetShape::TargetingPlayer => after
            .window
            .entries()
            .iter()
            .find(|entry| entry.id() == cast.entry())
            .is_some_and(|entry| {
                entry.targets().targets().iter().any(|target| {
                    matches!(target.choice().target, crate::targets::TargetRef::Player(_))
                })
            }),
        SpellTargetShape::TargetingOnlyPlayer => after
            .window
            .entries()
            .iter()
            .find(|entry| entry.id() == cast.entry())
            .is_some_and(|entry| {
                matches!(
                    entry.targets().sole_distinct_target(),
                    Some(crate::targets::TargetRef::Player(_))
                )
            }),
        SpellTargetShape::TargetingPlayerRelation {
            player,
            single_target_only,
        } => {
            let matches_seat = |seat: SeatId| player_matches(player, controller, seat, after);
            after
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == cast.entry())
                .is_some_and(|entry| {
                    if single_target_only {
                        matches!(
                            entry.targets().sole_distinct_target(),
                            Some(crate::targets::TargetRef::Player(seat)) if matches_seat(seat)
                        )
                    } else {
                        entry.targets().targets().iter().any(|target| {
                            matches!(
                                target.choice().target,
                                crate::targets::TargetRef::Player(seat) if matches_seat(seat)
                            )
                        })
                    }
                })
        }
        SpellTargetShape::TargetingOnlySource => after
            .window
            .entries()
            .iter()
            .find(|entry| entry.id() == cast.entry())
            .is_some_and(|entry| {
                let targets = entry.targets().targets();
                !targets.is_empty()
                    && targets.iter().all(|target| {
                        target.choice().target
                            == crate::targets::TargetRef::Object(source.object.id())
                    })
            }),
        SpellTargetShape::TargetingEnchantedPlayer => after
            .evaluated
            .get(source.object.id())
            .and_then(|obj| obj.attached_to)
            .is_some_and(|attached| {
                matches!(attached, crate::targets::TargetRef::Player(_))
                    && after
                        .window
                        .entries()
                        .iter()
                        .find(|entry| entry.id() == cast.entry())
                        .is_some_and(|entry| {
                            entry
                                .targets()
                                .targets()
                                .iter()
                                .any(|target| target.choice().target == attached)
                        })
            }),
        SpellTargetShape::TargetingObject(obj_filter) => {
            count_matching_spell_object_targets(obj_filter, source, controller, cast, after) > 0
        }
    };
    if !target_shape_ok {
        return false;
    }
    if let Some(ordinal) = filter.ordinal_this_turn
        && !cast
            .ordinal_this_turn
            .as_ref()
            .is_some_and(|actual| *actual == i64::from(ordinal.get()).into())
    {
        return false;
    }
    if filter.object.requires_same_name_as_source()
        && !after
            .name_rules
            .shares_name(&cast.spell().current_names, &source.current_names)
    {
        return false;
    }
    let clause_matches_spell = |c: crate::program::ObjectClause| {
        if let Some(bound) = c.dynamic_stat_bound
            && bound.stat == crate::program::FilterStatKind::IsModal
            && let crate::program::DynamicBoundValue::Const(rhs) = bound.value
        {
            let is_modal = after
                .cards
                .get(cast.spell().object.id())
                .and_then(|phys| {
                    after.characteristics.copiable_definition_in_world(
                        phys,
                        after.cards,
                        after.programs,
                    )
                })
                .is_some_and(|(prog, _)| prog.is_modal_spell());
            if !bound.op.evaluate(
                &RulesInteger::from(i64::from(is_modal)),
                &RulesInteger::from(i64::from(rhs)),
            ) {
                return false;
            }
        }
        if let Some(bound) = c.dynamic_stat_bound
            && let (
                crate::program::FilterStatKind::Const(n),
                crate::program::DynamicBoundValue::CandidateColorManaSymbols(colors),
            ) = (bound.stat, bound.value)
        {
            let count = after
                .cards
                .get(cast.spell().object.id())
                .and_then(|phys| {
                    after.characteristics.copiable_definition_in_world(
                        phys,
                        after.cards,
                        after.programs,
                    )
                })
                .map(|(prog, _)| {
                    crate::characteristics::world_eval::program_color_mana_symbols(prog, colors)
                });
            let ok = count.is_some_and(|cnt| {
                bound.op.evaluate(
                    &RulesInteger::from(i64::from(n)),
                    &RulesInteger::from_usize(cnt),
                )
            });
            if !ok {
                return false;
            }
        }
        if let Some(bound) = c.dynamic_stat_bound
            && !matches!(
                (bound.stat, bound.value),
                (
                    crate::program::FilterStatKind::IsModal,
                    crate::program::DynamicBoundValue::Const(_)
                ) | (
                    crate::program::FilterStatKind::Const(_),
                    crate::program::DynamicBoundValue::CandidateColorManaSymbols(_)
                )
            )
        {
            let spell_prog = || {
                after.cards.get(cast.spell().object.id()).and_then(|phys| {
                    after.characteristics.copiable_definition_in_world(
                        phys,
                        after.cards,
                        after.programs,
                    )
                })
            };
            let spell_view = after.evaluated.get(cast.spell().object.id());
            let lhs: Option<RulesInteger> = match bound.stat {
                crate::program::FilterStatKind::Power => spell_view
                    .and_then(|v| v.power_toughness.as_ref())
                    .map(|pt| pt.derived.power.clone()),
                crate::program::FilterStatKind::Toughness => spell_view
                    .and_then(|v| v.power_toughness.as_ref())
                    .map(|pt| pt.derived.toughness.clone()),
                crate::program::FilterStatKind::ManaValue => Some(cast.mana_value().clone()),
                crate::program::FilterStatKind::Loyalty => {
                    spell_prog().and_then(|(prog, _)| prog.printed_loyalty.clone())
                }
                crate::program::FilterStatKind::TotalPowerAndToughness => spell_view
                    .and_then(|v| v.power_toughness.as_ref())
                    .map(|pt| pt.derived.power.plus(&pt.derived.toughness)),
                crate::program::FilterStatKind::ColorCount => {
                    Some(RulesInteger::from_usize(cast.spell().colors.len()))
                }
                crate::program::FilterStatKind::Const(n) => Some(RulesInteger::from(i64::from(n))),
                _ => None,
            };
            let rhs: Option<RulesInteger> = match bound.value {
                crate::program::DynamicBoundValue::Const(n) => {
                    Some(RulesInteger::from(i64::from(n)))
                }
                crate::program::DynamicBoundValue::EntryChosenNumber(None) => after
                    .characteristics
                    .entry_chosen_number(source.object.id())
                    .map(|n| RulesInteger::from(i64::from(n))),
                _ => None,
            };
            if !lhs.zip(rhs).is_some_and(|(l, r)| bound.op.evaluate(&l, &r)) {
                return false;
            }
        }
        if c.flags.contains(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN)
            || c.flags
                .contains(ObjectFilterFlags::PUT_INTO_GY_FROM_LIBRARY_THIS_TURN)
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
            && !matches_source_entry_color(source.object.id(), &cast.spell().colors, after)
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
            && !matches_source_entry_type(
                source.object.id(),
                &cast.spell().creature_subtypes,
                &cast.spell().planeswalker_subtypes,
                &cast.spell().land_subtypes,
                after,
            )
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE)
            && matches_source_entry_type(
                source.object.id(),
                &cast.spell().creature_subtypes,
                &cast.spell().planeswalker_subtypes,
                &cast.spell().land_subtypes,
                after,
            )
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD)
            && !after.evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Graveyard(controller)
                    && after
                        .name_rules
                        .shares_name(&cast.spell().current_names, &other.current_names)
            })
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_OBJECT_CONTROLLER_GRAVEYARD_CARD)
        {
            let spell_controller = cast
                .spell()
                .cast_origin
                .map(|(p, _)| p)
                .unwrap_or_else(|| cast.spell().object.owner());
            if !after.evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Graveyard(spell_controller)
                    && after
                        .name_rules
                        .shares_name(&cast.spell().current_names, &other.current_names)
            }) {
                return false;
            }
        }
        if c.flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE)
            && !after
                .characteristics
                .linked_exiles
                .get(&source.object.id())
                .is_some_and(|ids| {
                    ids.iter()
                        .filter_map(|oid| after.evaluated.get(*oid))
                        .any(|ex| {
                            after
                                .name_rules
                                .shares_name(&cast.spell().current_names, &ex.current_names)
                        })
                })
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LINKED_EXILE)
            && !(after
                .characteristics
                .linked_exiles
                .get(&source.object.id())
                .is_some_and(|ids| {
                    ids.iter()
                        .filter_map(|oid| after.evaluated.get(*oid))
                        .any(|ex| {
                            cast.spell()
                                .types
                                .iter()
                                .any(|t| ex.current_types.contains(t))
                        })
                })
                || after
                    .characteristics
                    .imprinted_cards
                    .get(&source.object.id())
                    .is_some_and(|ids| {
                        ids.iter()
                            .filter_map(|oid| after.evaluated.get(*oid))
                            .any(|ex| {
                                cast.spell()
                                    .types
                                    .iter()
                                    .any(|t| ex.current_types.contains(t))
                            })
                    }))
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_ANY_NONTOKEN_PERMANENT)
            && !after.evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && !other.is_token
                    && after
                        .name_rules
                        .shares_name(&cast.spell().current_names, &other.current_names)
            })
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_PERMANENT)
            && !after.evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && after
                        .name_rules
                        .shares_name(&cast.spell().current_names, &other.current_names)
            })
        {
            return false;
        }
        if c.flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT)
            && !after.evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(controller)
                    && other
                        .current_supertypes
                        .contains(&crate::program::Supertype::Legendary)
                    && after
                        .name_rules
                        .shares_name(&cast.spell().current_names, &other.current_names)
            })
        {
            return false;
        }
        if let Some(rel_pred) = c.relation_predicate {
            let Some(cand) = after.evaluated.get(cast.spell().object.id()) else {
                return false;
            };
            let mut refs: Vec<&crate::characteristics::ObjectCharacteristics> = Vec::new();
            match rel_pred.reference {
                crate::program::RelationReference::Source => {
                    if let Some(o) = after.evaluated.get(source.object.id()) {
                        refs.push(o);
                    }
                }
                crate::program::RelationReference::BattlefieldMatching {
                    card_type,
                    controller: ref_ctrl,
                    exclude_self,
                } => {
                    for (oid, o) in &after.evaluated.objects {
                        if o.zone != ObjectZone::Battlefield
                            || (exclude_self && *oid == cast.spell().object.id())
                        {
                            continue;
                        }
                        if let Some(ct) = card_type
                            && !o.current_types.contains(&ct)
                        {
                            continue;
                        }
                        let ctrl_ok = match ref_ctrl {
                            crate::program::ControllerFilter::Any => true,
                            crate::program::ControllerFilter::You => {
                                o.controller == Some(controller)
                            }
                            crate::program::ControllerFilter::Opponent => {
                                o.controller.is_some_and(|ctrl| {
                                    player_matches(
                                        PlayerRelation::Opponent,
                                        controller,
                                        ctrl,
                                        after,
                                    )
                                })
                            }
                            crate::program::ControllerFilter::Player(seat) => {
                                o.controller == Some(seat)
                            }
                            _ => false,
                        };
                        if ctrl_ok {
                            refs.push(o);
                        }
                    }
                }
                crate::program::RelationReference::GraveyardMatching {
                    card_type,
                    owner: ref_owner,
                } => {
                    for o in after.evaluated.objects.values() {
                        let ObjectZone::Graveyard(gy_owner) = o.zone else {
                            continue;
                        };
                        if let Some(ct) = card_type
                            && !o.current_types.contains(&ct)
                        {
                            continue;
                        }
                        let owner_ok = match ref_owner {
                            crate::program::ControllerFilter::Any => true,
                            crate::program::ControllerFilter::You => gy_owner == controller,
                            crate::program::ControllerFilter::Opponent => player_matches(
                                PlayerRelation::Opponent,
                                controller,
                                gy_owner,
                                after,
                            ),
                            crate::program::ControllerFilter::Player(seat) => gy_owner == seat,
                            _ => false,
                        };
                        if owner_ok {
                            refs.push(o);
                        }
                    }
                }
                crate::program::RelationReference::ExiledWithSource => {
                    let src_id = source.object.id();
                    for list in [
                        after.characteristics.imprinted_cards.get(&src_id),
                        after.characteristics.ability_donors_in_exile.get(&src_id),
                        after.characteristics.linked_exiles.get(&src_id),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        for &eid in list {
                            if let Some(o) = after.evaluated.get(eid)
                                && o.zone == ObjectZone::Exile
                            {
                                refs.push(o);
                            }
                        }
                    }
                }
                _ => {}
            }
            if !crate::characteristics::world_eval::eval_relation_predicate(
                cand,
                &refs,
                rel_pred,
                after.name_rules,
                controller,
                after.combat,
                Some(after.characteristics),
            ) {
                return false;
            }
        }
        let mut c = c;
        if let Some(name_rule) = c.name_rule
            && name_rule.needs_runtime_context()
        {
            let rule_ok = if matches!(
                name_rule,
                crate::program::NameRuleFilter::WordCountEqualsChosenNumber { slot: None, .. }
            ) {
                after
                    .characteristics
                    .entry_chosen_number(source.object.id())
                    .is_some_and(|chosen| {
                        name_rule.matches_with_chosen_number(
                            &cast.spell().current_names,
                            i64::from(chosen),
                        )
                    })
            } else if name_rule.needs_chosen_letter() && name_rule.letter_binding().is_none() {
                after
                    .characteristics
                    .object_state_track_ints
                    .get(&(source.object.id(), "chosen_letter".to_string()))
                    .and_then(RulesInteger::to_usize)
                    .and_then(crate::program::decode_chosen_letter)
                    .is_some_and(|ch| {
                        name_rule.matches_with_letter(&cast.spell().current_names, ch)
                    })
            } else {
                false
            };
            if !rule_ok {
                return false;
            }
            c.name_rule = None;
        }
        if let Some(pf) = c.printing {
            let spell_prog = after
                .cards
                .get(cast.spell().object.id())
                .and_then(|obj| obj.base_program(after.programs));
            let ok = spell_prog.is_some_and(|prog| {
                after
                    .characteristics
                    .matches_printing_filter_with_source(
                        pf,
                        prog,
                        Some(cast.spell().object.id()),
                        Some(source.object.id()),
                    )
                    .unwrap_or(false)
            });
            if !ok {
                return false;
            }
            c.printing = None;
        }
        if let Some(tf) = c.tabletop {
            if !after.characteristics.matches_tabletop_filter(
                tf,
                Some(cast.spell().object.id()),
                cast.spell().object.controller(),
                &cast.spell().colors,
            ) {
                return false;
            }
            c.tabletop = None;
        }
        if let crate::program::ManaValueFilter::ExactGenericOnly { min, max } = c.mana_value {
            let ok = after
                .cards
                .get(cast.spell().object.id())
                .and_then(|phys| {
                    after.characteristics.copiable_definition_in_world(
                        phys,
                        after.cards,
                        after.programs,
                    )
                })
                .is_some_and(|(prog, _)| prog.has_exact_generic_mana_cost_in(min, max));
            if !ok {
                return false;
            }
            c.mana_value = crate::program::ManaValueFilter::Any;
        }
        if let crate::program::ManaValueFilter::CompareAnchor { op, anchor } = c.mana_value {
            let Some(cand) = after.evaluated.get(cast.spell().object.id()) else {
                return false;
            };
            let ctx = crate::characteristics::WorldEvalCtx {
                active_player: after.window.active_player(),
                step: after.step,
                participants: after.window.participants(),
                life: Some(after.life),
                combat: after.combat,
                cards: after.cards,
                programs: after.programs,
                state: after.characteristics,
                objects: &after.evaluated.objects,
                source: source.object.id(),
                controller,
                name_rules: after.name_rules,
                trigger_subject: Some(cast.spell().object.id()),
                related_player: Some(cast.controller()),
                defending_player: None,
                mana: Some(after.mana),
            };
            let ok = crate::characteristics::eval_dynamic_stat_anchor(&ctx, cand, anchor)
                .is_some_and(|bound| op.evaluate(cast.mana_value(), &bound));
            if !ok {
                return false;
            }
            c.mana_value = crate::program::ManaValueFilter::Any;
        }
        SpellFilter {
            object: ObjectFilter::Clause(c),
            ..filter
        }
        .matches_spell_appearance(cast.spell())
    };
    let spell_ok = filter.object.any_clause(|&c| clause_matches_spell(c));
    if !spell_ok {
        return false;
    }
    match filter.special {
        SpellSpecialFilter::None => true,
        SpellSpecialFilter::ChosenEntryCreatureType => after
            .evaluated
            .get(source.object.id())
            .and_then(|object| object.entry_creature_type)
            .is_some_and(|kind| cast.spell().creature_subtypes.contains(&kind)),
        SpellSpecialFilter::AboveExperience => after
            .characteristics
            .experience
            .get(&controller)
            .map_or(cast.mana_value().is_positive(), |count| {
                cast.mana_value() > count
            }),
        SpellSpecialFilter::FirstSpellOfGame => {
            after
                .characteristics
                .spells_cast_by_player_this_game
                .get(&cast.controller())
                .copied()
                .unwrap_or(0)
                == 1
        }
        SpellSpecialFilter::AssistedByAnotherPlayer => cast.assisted_by().is_some(),
        SpellSpecialFilter::CopyableInstruction
        | SpellSpecialFilter::AuraOrEquipment
        | SpellSpecialFilter::SharesColorWithMostRecentSpell => false,
    }
}

/// Returns `true` when an active battlefield `SuppressEntersTriggers { ward_only: true }`
/// rule suppresses ward abilities of `trigger_source` (CR 702.21, e.g. Nowhere to Run).
fn ward_trigger_suppressed(after: &RulesView<'_>, trigger_source: ObjectId) -> bool {
    for (&suppressor_id, permanent) in &after.evaluated.objects {
        if permanent.zone != ObjectZone::Battlefield {
            continue;
        }
        let Some(suppressor_ctrl) = permanent.controller else {
            continue;
        };
        let suppressed = permanent.has_battlefield_rule(|rule| {
            let crate::characteristics::StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::SuppressEntersTriggers {
                        entering,
                        source,
                        ward_only: true,
                    },
                ..
            } = rule
            else {
                return false;
            };
            if !crate::characteristics::selector_matches_permanent(
                after.cards,
                &after.evaluated,
                suppressor_id,
                suppressor_ctrl,
                entering.as_ref(),
                trigger_source,
                after.name_rules,
            ) {
                return false;
            }
            if let Some(source_sel) = source
                && !crate::characteristics::selector_matches_permanent(
                    after.cards,
                    &after.evaluated,
                    suppressor_id,
                    suppressor_ctrl,
                    source_sel.as_ref(),
                    trigger_source,
                    after.name_rules,
                )
            {
                return false;
            }
            true
        });
        if suppressed {
            return true;
        }
    }
    false
}

/// Returns `true` when an active battlefield `SuppressEntersTriggers` rule suppresses
/// an enters-the-battlefield trigger on `trigger_source` caused by `entering_id`.
fn enters_trigger_suppressed(
    after: &RulesView<'_>,
    entering_id: ObjectId,
    trigger_source: ObjectId,
) -> bool {
    for (&suppressor_id, permanent) in &after.evaluated.objects {
        if permanent.zone != ObjectZone::Battlefield {
            continue;
        }
        let Some(suppressor_ctrl) = permanent.controller else {
            continue;
        };
        let suppressed = permanent.has_battlefield_rule(|rule| {
            let crate::characteristics::StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::SuppressEntersTriggers {
                        entering,
                        source,
                        ward_only: false,
                    },
                ..
            } = rule
            else {
                return false;
            };
            if !crate::characteristics::selector_matches_permanent(
                after.cards,
                &after.evaluated,
                suppressor_id,
                suppressor_ctrl,
                entering.as_ref(),
                entering_id,
                after.name_rules,
            ) {
                return false;
            }
            if let Some(source_sel) = source
                && !crate::characteristics::selector_matches_permanent(
                    after.cards,
                    &after.evaluated,
                    suppressor_id,
                    suppressor_ctrl,
                    source_sel.as_ref(),
                    trigger_source,
                    after.name_rules,
                )
            {
                return false;
            }
            true
        });
        if suppressed {
            return true;
        }
    }
    false
}

/// Returns `true` when an active battlefield `SuppressDiesTriggers` rule in `suppressor_view`
/// (`before` for LTB `Dies` per CR 603.10a; `after` for `PutIntoGraveyard` per CR 603.6c/603.10)
/// suppresses a trigger on `trigger_source` caused by `dying_id` (evaluated in `dying_view`).
fn dies_trigger_suppressed(
    suppressor_view: &RulesView<'_>,
    dying_view: &RulesView<'_>,
    dying_id: ObjectId,
    trigger_source: ObjectId,
) -> bool {
    for (&suppressor_id, permanent) in &suppressor_view.evaluated.objects {
        if permanent.zone != ObjectZone::Battlefield {
            continue;
        }
        let Some(suppressor_ctrl) = permanent.controller else {
            continue;
        };
        let suppressed =
            permanent.has_battlefield_rule(|rule| {
                let crate::characteristics::StaticContinuousAbility::Restriction {
                    rule:
                        crate::characteristics::StaticRestriction::SuppressDiesTriggers {
                            dying,
                            source,
                        },
                    ..
                } = rule
                else {
                    return false;
                };
                if !crate::characteristics::selector_matches_permanent(
                    dying_view.cards,
                    &dying_view.evaluated,
                    suppressor_id,
                    suppressor_ctrl,
                    dying.as_ref(),
                    dying_id,
                    dying_view.name_rules,
                ) {
                    return false;
                }
                if let Some(source_sel) = source
                    && !crate::characteristics::selector_matches_permanent(
                        suppressor_view.cards,
                        &suppressor_view.evaluated,
                        suppressor_id,
                        suppressor_ctrl,
                        source_sel.as_ref(),
                        trigger_source,
                        suppressor_view.name_rules,
                    )
                {
                    return false;
                }
                true
            });
        if suppressed {
            return true;
        }
    }
    false
}
