//! Boolean condition lowerers from `v2::ir::ConditionExpr` into toolbox `ConditionExpr`,
//! `ResolutionCondition`, and `StaticSourceCondition`.

use std::{collections::BTreeMap, num::NonZeroU16};

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    characteristics::Color,
    mana::ManaType,
    program::{
        AffectedPlayers, AttachedCountKind, BodyTarget, CombatFilter, Comparison, ControllerFilter,
        CounterSubjectRef, EntryProvenanceKind, EventValueKind, MatchObjectRef, ObjectClause,
        ObjectColorFilter, ObjectFilter as EngineObjectFilter, ObjectFilterFlags, ObjectStatKind,
        OpponentTurnStat, PhaseCheck, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
        SourceStateExpr, SourceZoneFilter, SourceZoneKind, StatAggregate,
        SupertypeMask as EngineSupertypeMask, TurnEventAggregate, TurnEventMetric, TurnEventQuery,
        ValueExpr as EngineValueExpr, ValueObjectRef, ValueZone,
    },
    toolbox::{ConditionExpr as EngineConditionExpr, ObjectQuery, QueryZone},
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms::{
        color_to_mana_type, lower_color_set, lower_compare_op, lower_counter_kind,
        lower_keyword_kind_plain, lower_source_zone_filter, lower_stat_kind, lower_step,
        lower_value_zone, lower_world_affected_players, lower_world_resolving_player,
        lower_zone_kind_to_source_zone_kind,
    },
    ctx::LowerCtx,
    error::{LowerResult, LoweringError},
    filter::{lower_object_filter, lower_permanent_selector, scan_filter_player_target},
    value::{
        lookup_party_roles, lower_value_expr, lower_value_object_ref, scan_subject_player_target,
        scan_value_expr_player_target, simplify_any_of_predicates, try_lower_died_this_turn_count,
        try_lower_graveyard_arrivals_count,
    },
};

fn scan_cond_player_target(player: v2::PlayerRef) -> Option<BodyTarget> {
    match player {
        v2::PlayerRef::TargetOpponent => Some(BodyTarget::SINGLE_OPPONENT),
        v2::PlayerRef::TargetPlayer => Some(BodyTarget::SINGLE_PLAYER),
        _ => None,
    }
}

fn scan_cond_zone_target(owner: v2::ZoneOwner) -> Option<BodyTarget> {
    match owner {
        v2::ZoneOwner::TargetOpponent => Some(BodyTarget::SINGLE_OPPONENT),
        v2::ZoneOwner::TargetPlayer => Some(BodyTarget::SINGLE_PLAYER),
        _ => None,
    }
}

/// Scan a [`v2::ConditionExpr`] for an embedded `TargetOpponent` or `TargetPlayer` reference
/// that must be registered on the enclosing [`crate::v2_lowering::ctx::BodyAcc`].
// Exported for effect and branch-condition callers registering targets embedded in conditions.
#[allow(dead_code)]
#[must_use]
pub(crate) fn scan_condition_player_target(cond: &v2::ConditionExpr) -> Option<BodyTarget> {
    match cond {
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            scan_condition_player_target(a).or_else(|| scan_condition_player_target(b))
        }
        v2::ConditionExpr::Not(inner) => scan_condition_player_target(inner),
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            scan_value_expr_player_target(lhs).or_else(|| scan_value_expr_player_target(rhs))
        }
        v2::ConditionExpr::Controls { player, filter, .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter } => {
            scan_cond_player_target(*player).or_else(|| scan_filter_player_target(filter))
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => scan_cond_player_target(*player)
            .or_else(|| scan_cond_player_target(*other))
            .or_else(|| scan_filter_player_target(filter)),
        v2::ConditionExpr::ControlsSubject { player, .. }
        | v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. } => scan_cond_player_target(*player),
        v2::ConditionExpr::PlayerTurnEvent { player, filter, .. } => {
            scan_cond_player_target(*player)
                .or_else(|| filter.as_deref().and_then(scan_filter_player_target))
        }
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter, controller, ..
        } => scan_cond_player_target(*controller).or_else(|| scan_filter_player_target(filter)),
        v2::ConditionExpr::ZoneHasCount { filter, zone, .. }
        | v2::ConditionExpr::TopCardMatches { zone, filter } => {
            scan_cond_zone_target(zone.owner).or_else(|| scan_filter_player_target(filter))
        }
        v2::ConditionExpr::ZoneMetric { zone, .. }
        | v2::ConditionExpr::InZone { zone, .. }
        | v2::ConditionExpr::CastFromZone { zone, .. } => scan_cond_zone_target(zone.owner),
        v2::ConditionExpr::SubjectMatches { filter, .. }
        | v2::ConditionExpr::SubjectAttachedTo { target: filter, .. }
        | v2::ConditionExpr::AttachedCount { filter, .. }
        | v2::ConditionExpr::TargetsFilter { filter, .. }
        | v2::ConditionExpr::PriorActionMatched { filter, .. }
        | v2::ConditionExpr::FilterCheck { filter, .. }
        | v2::ConditionExpr::CardsPutIntoGraveyardsThisTurn { filter, .. }
        | v2::ConditionExpr::SubjectEntersThisWay(filter) => scan_filter_player_target(filter),
        v2::ConditionExpr::ValueParity { expr, .. } => scan_value_expr_player_target(expr),
        v2::ConditionExpr::AttackedWithFilterThisTurn { player, filter, .. }
        | v2::ConditionExpr::SacrificedCountThisTurn { player, filter, .. } => {
            scan_cond_player_target(*player).or_else(|| scan_filter_player_target(filter))
        }
        v2::ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield { filter, zone, .. } => {
            scan_cond_zone_target(zone.owner).or_else(|| scan_filter_player_target(filter))
        }
        v2::ConditionExpr::CardsLeftGraveyardThisTurn { player, .. }
        | v2::ConditionExpr::RingTemptedAtLeast { player, .. }
        | v2::ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn { player, .. }
        | v2::ConditionExpr::PlayerWasDealtCombatDamageThisTurn { player, .. } => {
            scan_cond_player_target(*player)
        }
        v2::ConditionExpr::HasNegativePower(subject)
        | v2::ConditionExpr::DealtNoncombatDamageThisTurn(subject)
        | v2::ConditionExpr::AnySubjectStatEqualsChosenNumber {
            subjects: subject, ..
        } => scan_subject_player_target(subject),
        v2::ConditionExpr::MostCommonColorMatches { filter, .. }
        | v2::ConditionExpr::AttackedWithExactlyOneOther { filter, .. } => {
            scan_filter_player_target(filter)
        }
        v2::ConditionExpr::BothFiltersAttackedThisCombat(f1, f2) => {
            scan_filter_player_target(f1).or_else(|| scan_filter_player_target(f2))
        }
        _ => None,
    }
}

fn lower_chosen_mode_label_option(label: &str, ctx: &LowerCtx<'_>) -> LowerResult<u8> {
    if let Some(idx) = ctx.lookup_entry_choice_label(label) {
        return Ok(idx);
    }
    if label.eq_ignore_ascii_case("Khans") {
        Ok(0)
    } else if label.eq_ignore_ascii_case("Dragons") {
        Ok(1)
    } else {
        Err(LoweringError::Unsupported("v2:cond:chosen-mode-label"))
    }
}

fn lower_keyword_match_filter(keyword: v2::KeywordKind) -> LowerResult<EngineObjectFilter> {
    if let Some(flag) = lower_keyword_kind_to_filter_flag(keyword) {
        return Ok(EngineObjectFilter::any().with_flags(flag));
    }
    match lower_keyword_kind_plain(keyword) {
        Ok(ab) => Ok(EngineObjectFilter::any().with_keyword(ab)),
        Err(err) => {
            if let Some(tag) = crate::v2_lowering::filter::lower_keyword_tag(keyword) {
                let mut clause = spellwake_engine::program::ObjectClause::any();
                clause.required_keyword_tag = Some(tag);
                Ok(EngineObjectFilter::Clause(clause))
            } else {
                Err(err)
            }
        }
    }
}

const fn opponent_zone_to_value_zone(zone: v2::ZoneKind) -> Option<ValueZone> {
    match zone {
        v2::ZoneKind::Battlefield => Some(ValueZone::Battlefield),
        v2::ZoneKind::Graveyard => Some(ValueZone::Graveyard(ResolvingPlayer::Controller)),
        v2::ZoneKind::Hand | v2::ZoneKind::Program => {
            Some(ValueZone::Hand(ResolvingPlayer::Controller))
        }
        v2::ZoneKind::Library => Some(ValueZone::Library(ResolvingPlayer::Controller)),
        v2::ZoneKind::Exile => Some(ValueZone::Exile(Some(ResolvingPlayer::Controller))),
        v2::ZoneKind::CommandZone
        | v2::ZoneKind::Stack
        | v2::ZoneKind::OutsideTheGame
        | v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Ante
        | v2::ZoneKind::Sideboard
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
        | v2::ZoneKind::WhammyDeck => None,
    }
}

/// Returns `Some(true)` for existential (`AnyOpponent` / singular `Opponent` zone),
/// `Some(false)` for universal (`EachOpponent`), or `None` if `expr` is not an opponent-quantified scalar.
fn opponent_expr_existential(expr: &v2::ValueExpr) -> Option<bool> {
    match expr {
        v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::PlayerCounterCount { player, .. } => match player {
            v2::PlayerRef::AnyOpponent => Some(true),
            v2::PlayerRef::EachOpponent => Some(false),
            _ => None,
        },
        v2::ValueExpr::CounterCount { subject, .. } => match subject.as_ref() {
            v2::SubjectRef::Player(v2::PlayerRef::AnyOpponent) => Some(true),
            v2::SubjectRef::Player(v2::PlayerRef::EachOpponent) => Some(false),
            _ => None,
        },
        v2::ValueExpr::Count(filter)
            if filter.zones.len() == 1
                && !filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) =>
        {
            match filter.zones[0].owner {
                v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => Some(true),
                _ => None,
            }
        }
        _ => None,
    }
}

fn try_lower_opponent_extremum(
    expr: &v2::ValueExpr,
    want_max: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    match expr {
        v2::ValueExpr::PlayerStat {
            player: v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
            stat,
        } => {
            let lowered = match stat {
                ast::PlayerStatKind::LifeTotal => EngineValueExpr::PlayerStat(if want_max {
                    PlayerStatExpr::OpponentMaxLife
                } else {
                    PlayerStatExpr::OpponentMinLife
                }),
                ast::PlayerStatKind::CardsInHand => {
                    let zone = ValueZone::Hand(ResolvingPlayer::Controller);
                    let filter = Box::new(EngineObjectFilter::any());
                    if want_max {
                        EngineValueExpr::OpponentMaxCount { zone, filter }
                    } else {
                        EngineValueExpr::OpponentMinCount { zone, filter }
                    }
                }
                ast::PlayerStatKind::CardsInGraveyard => {
                    if want_max {
                        EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxGraveyardSize)
                    } else {
                        EngineValueExpr::OpponentMinCount {
                            zone: ValueZone::Graveyard(ResolvingPlayer::Controller),
                            filter: Box::new(EngineObjectFilter::any()),
                        }
                    }
                }
                ast::PlayerStatKind::CardsInLibrary => {
                    let zone = ValueZone::Library(ResolvingPlayer::Controller);
                    let filter = Box::new(EngineObjectFilter::any());
                    if want_max {
                        EngineValueExpr::OpponentMaxCount { zone, filter }
                    } else {
                        EngineValueExpr::OpponentMinCount { zone, filter }
                    }
                }
            };
            Ok(Some(lowered))
        }
        v2::ValueExpr::PlayerCounterCount {
            player: v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
            kind,
        } => {
            if !want_max {
                return Ok(None);
            }
            let ck = super::atoms::lower_counter_kind(kind)?;
            Ok(Some(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentMaxCounter(ck),
            )))
        }
        v2::ValueExpr::CounterCount { subject, kind }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Player(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent)
            ) =>
        {
            if !want_max {
                return Ok(None);
            }
            let ck = lower_counter_kind(kind)?;
            Ok(Some(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentMaxCounter(ck),
            )))
        }
        v2::ValueExpr::Count(filter)
            if filter.zones.len() == 1
                && !filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
                && matches!(
                    filter.zones[0].owner,
                    v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
                ) =>
        {
            let Some(zone) = opponent_zone_to_value_zone(filter.zones[0].zone) else {
                return Ok(None);
            };
            let mut cleaned = filter.as_ref().clone();
            cleaned.zones.clear();
            if want_max
                && filter.zones[0].zone == v2::ZoneKind::Graveyard
                && is_plain_any_card_filter(&cleaned)
            {
                return Ok(Some(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentMaxGraveyardSize,
                )));
            }
            let obj_filter = Box::new(lower_object_filter(&cleaned, ctx)?);
            Ok(Some(if want_max {
                EngineValueExpr::OpponentMaxCount {
                    zone,
                    filter: obj_filter,
                }
            } else {
                EngineValueExpr::OpponentMinCount {
                    zone,
                    filter: obj_filter,
                }
            }))
        }
        _ => Ok(None),
    }
}

fn is_plain_any_card_filter(f: &v2::ObjectFilter) -> bool {
    f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_spell
        && !f.is_ability
}

fn is_zero_const(expr: &v2::ValueExpr) -> bool {
    matches!(expr, v2::ValueExpr::Const(0))
}

fn is_nonneg_count_expr(expr: &v2::ValueExpr) -> bool {
    matches!(
        expr,
        v2::ValueExpr::PlayerStat {
            stat: ast::PlayerStatKind::CardsInHand
                | ast::PlayerStatKind::CardsInGraveyard
                | ast::PlayerStatKind::CardsInLibrary,
            ..
        } | v2::ValueExpr::Count(_)
            | v2::ValueExpr::PlayerCounterCount { .. }
            | v2::ValueExpr::CounterCount { .. }
    )
}

/// Returns `Some(true)` for existential (`AnyPlayer`), `Some(false)` for universal
/// (`EachPlayer`), or `None` if `expr` is not a player-quantified scalar over all players.
fn any_player_expr_existential(expr: &v2::ValueExpr) -> Option<bool> {
    match expr {
        v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::PlayerCounterCount { player, .. } => match player {
            v2::PlayerRef::AnyPlayer => Some(true),
            v2::PlayerRef::EachPlayer => Some(false),
            _ => None,
        },
        v2::ValueExpr::CounterCount { subject, .. } => match subject.as_ref() {
            v2::SubjectRef::Player(v2::PlayerRef::AnyPlayer) => Some(true),
            v2::SubjectRef::Player(v2::PlayerRef::EachPlayer) => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn controller_counter_subject(ck: spellwake_engine::effects::CounterKind) -> CounterSubjectRef {
    match ck {
        spellwake_engine::effects::CounterKind::Energy => CounterSubjectRef::ControllerEnergy,
        spellwake_engine::effects::CounterKind::Experience => {
            CounterSubjectRef::ControllerExperience
        }
        spellwake_engine::effects::CounterKind::Poison => CounterSubjectRef::ControllerPoison,
        other => CounterSubjectRef::PlayerCounter(ResolvingPlayer::Controller, other),
    }
}

fn try_lower_player_pair_extremum(
    expr: &v2::ValueExpr,
    want_max: bool,
) -> LowerResult<Option<(EngineValueExpr, EngineValueExpr)>> {
    match expr {
        v2::ValueExpr::PlayerStat {
            player: v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
            stat,
        } => {
            let pair = match stat {
                ast::PlayerStatKind::LifeTotal => (
                    EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    EngineValueExpr::PlayerStat(if want_max {
                        PlayerStatExpr::OpponentMaxLife
                    } else {
                        PlayerStatExpr::OpponentMinLife
                    }),
                ),
                ast::PlayerStatKind::CardsInHand => {
                    let zone = ValueZone::Hand(ResolvingPlayer::Controller);
                    let filter = Box::new(EngineObjectFilter::any());
                    (
                        EngineValueExpr::count_hand(ResolvingPlayer::Controller),
                        if want_max {
                            EngineValueExpr::OpponentMaxCount { zone, filter }
                        } else {
                            EngineValueExpr::OpponentMinCount { zone, filter }
                        },
                    )
                }
                ast::PlayerStatKind::CardsInGraveyard => {
                    let zone = ValueZone::Graveyard(ResolvingPlayer::Controller);
                    let filter = Box::new(EngineObjectFilter::any());
                    (
                        EngineValueExpr::count_graveyard(
                            ResolvingPlayer::Controller,
                            EngineObjectFilter::any(),
                        ),
                        if want_max {
                            EngineValueExpr::OpponentMaxCount { zone, filter }
                        } else {
                            EngineValueExpr::OpponentMinCount { zone, filter }
                        },
                    )
                }
                ast::PlayerStatKind::CardsInLibrary => {
                    let zone = ValueZone::Library(ResolvingPlayer::Controller);
                    let filter = Box::new(EngineObjectFilter::any());
                    (
                        EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLibrarySize(
                            ResolvingPlayer::Controller,
                        )),
                        if want_max {
                            EngineValueExpr::OpponentMaxCount { zone, filter }
                        } else {
                            EngineValueExpr::OpponentMinCount { zone, filter }
                        },
                    )
                }
            };
            Ok(Some(pair))
        }
        v2::ValueExpr::PlayerCounterCount {
            player: v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
            kind,
        } => {
            if !want_max {
                return Ok(None);
            }
            let ck = lower_counter_kind(kind)?;
            Ok(Some((
                EngineValueExpr::CounterCount {
                    subject: controller_counter_subject(ck),
                    kind: Some(ck),
                },
                EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxCounter(ck)),
            )))
        }
        v2::ValueExpr::CounterCount { subject, kind }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Player(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)
            ) =>
        {
            if !want_max {
                return Ok(None);
            }
            let ck = lower_counter_kind(kind)?;
            Ok(Some((
                EngineValueExpr::CounterCount {
                    subject: controller_counter_subject(ck),
                    kind: Some(ck),
                },
                EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxCounter(ck)),
            )))
        }
        _ => Ok(None),
    }
}

const fn is_quantified_player_ref(player: v2::PlayerRef) -> bool {
    matches!(
        player,
        v2::PlayerRef::AnyPlayer
            | v2::PlayerRef::EachPlayer
            | v2::PlayerRef::AnyOpponent
            | v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachOtherPlayer
            | v2::PlayerRef::EachOtherOpponent
    )
}

fn try_lower_most_player_stat_compare(
    lhs: &v2::ValueExpr,
    op: ast::CompareOp,
    rhs: &v2::ValueExpr,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Option<ResolutionCondition>> {
    let (player, stat, allow_tie) = match (lhs, op, rhs) {
        (
            v2::ValueExpr::PlayerStat { player, stat: s1 },
            ast::CompareOp::Gt | ast::CompareOp::Ge,
            v2::ValueExpr::PlayerStat {
                player: v2::PlayerRef::EachOtherPlayer,
                stat: s2,
            },
        ) if s1 == s2 && !is_quantified_player_ref(*player) => {
            (*player, *s1, op == ast::CompareOp::Ge)
        }
        (
            v2::ValueExpr::PlayerStat {
                player: v2::PlayerRef::EachOtherPlayer,
                stat: s1,
            },
            ast::CompareOp::Lt | ast::CompareOp::Le,
            v2::ValueExpr::PlayerStat { player, stat: s2 },
        ) if s1 == s2 && !is_quantified_player_ref(*player) => {
            (*player, *s1, op == ast::CompareOp::Le)
        }
        _ => return Ok(None),
    };
    let rp = lower_world_resolving_player(player, ctx)?;
    let expr = match stat {
        ast::PlayerStatKind::LifeTotal => PlayerStatExpr::PlayerHasMostLife {
            player: rp,
            allow_tie,
        },
        ast::PlayerStatKind::CardsInHand => PlayerStatExpr::PlayerControlsMost {
            player: rp,
            zone: ValueZone::Hand(ResolvingPlayer::Controller),
            filter: Box::new(EngineObjectFilter::any()),
            allow_tie,
        },
        ast::PlayerStatKind::CardsInGraveyard => PlayerStatExpr::PlayerControlsMost {
            player: rp,
            zone: ValueZone::Graveyard(ResolvingPlayer::Controller),
            filter: Box::new(EngineObjectFilter::any()),
            allow_tie,
        },
        ast::PlayerStatKind::CardsInLibrary => PlayerStatExpr::PlayerControlsMost {
            player: rp,
            zone: ValueZone::Library(ResolvingPlayer::Controller),
            filter: Box::new(EngineObjectFilter::any()),
            allow_tie,
        },
    };
    Ok(Some(rc_ge_one(EngineValueExpr::PlayerStat(expr))))
}

fn compare_is_at_least_one_or_zero(op: ast::CompareOp, n: i32) -> Option<bool> {
    match (op, n) {
        (ast::CompareOp::Ge, 1) | (ast::CompareOp::Gt, 0) => Some(true),
        (ast::CompareOp::Eq, 0) | (ast::CompareOp::Le, 0) | (ast::CompareOp::Lt, 1) => Some(false),
        _ => None,
    }
}

fn try_lower_special_threshold_compare(
    lhs: &v2::ValueExpr,
    op: ast::CompareOp,
    rhs: &v2::ValueExpr,
) -> Option<ResolutionCondition> {
    let (expr, norm_op, n) = match (lhs, rhs) {
        (e, v2::ValueExpr::Const(n)) => (e, op, *n),
        (v2::ValueExpr::Const(n), e) => {
            let flipped = match op {
                ast::CompareOp::Eq => ast::CompareOp::Eq,
                ast::CompareOp::Lt => ast::CompareOp::Gt,
                ast::CompareOp::Le => ast::CompareOp::Ge,
                ast::CompareOp::Gt => ast::CompareOp::Lt,
                ast::CompareOp::Ge => ast::CompareOp::Le,
            };
            (e, flipped, *n)
        }
        _ => return None,
    };
    match expr {
        v2::ValueExpr::DamageDealtToOpponentsThisTurn { noncombat_only } => {
            let want_nonzero = compare_is_at_least_one_or_zero(norm_op, n)?;
            let stat = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentDealtDamageThisTurn {
                noncombat_only: *noncombat_only,
            });
            Some(if want_nonzero {
                rc_ge_one(stat)
            } else {
                rc_eq_zero(stat)
            })
        }
        v2::ValueExpr::DamageDealtToPlayerThisTurn(v2::PlayerRef::AnyOpponent) => {
            let want_nonzero = compare_is_at_least_one_or_zero(norm_op, n)?;
            let stat = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentDealtDamageThisTurn {
                noncombat_only: false,
            });
            Some(if want_nonzero {
                rc_ge_one(stat)
            } else {
                rc_eq_zero(stat)
            })
        }
        v2::ValueExpr::EventCountThisTurn {
            event: v2::TurnEventKind::LifeLost,
            player: Some(v2::PlayerRef::AnyPlayer),
            exclude_first: false,
        } if matches!(norm_op, ast::CompareOp::Ge | ast::CompareOp::Gt)
            || (norm_op == ast::CompareOp::Eq && n == 0) =>
        {
            Some(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::MaxPlayerLifeLostThisTurn),
                comparison: lower_compare_op(norm_op),
                right: EngineValueExpr::literal(RulesInteger::from(i64::from(n))),
            })
        }
        v2::ValueExpr::EventCountThisTurn {
            event,
            player: Some(v2::PlayerRef::AnyOpponent),
            exclude_first: false,
        } => {
            let want_nonzero = compare_is_at_least_one_or_zero(norm_op, n)?;
            let opp_stat = match event {
                v2::TurnEventKind::LifeLost => OpponentTurnStat::LostLife,
                v2::TurnEventKind::LifeGained => OpponentTurnStat::GainedLife,
                v2::TurnEventKind::SpellCast => OpponentTurnStat::CastSpells,
                v2::TurnEventKind::CardDiscarded => OpponentTurnStat::Discarded,
                v2::TurnEventKind::CardDrawn => OpponentTurnStat::DrewCards,
                v2::TurnEventKind::CreatureDied => return None,
            };
            let stat = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentStatThisTurn(opp_stat));
            Some(if want_nonzero {
                rc_ge_one(stat)
            } else {
                rc_eq_zero(stat)
            })
        }
        v2::ValueExpr::MaxOpponentEventThisTurn {
            event: v2::TurnEventKind::CardDrawn,
        } => match norm_op {
            ast::CompareOp::Ge | ast::CompareOp::Gt => {
                let min_cards = if norm_op == ast::CompareOp::Gt {
                    n.saturating_add(1)
                } else {
                    n
                };
                let min_u8 = u8::try_from(min_cards).ok()?;
                if min_u8 == 0 {
                    return None;
                }
                Some(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsDrewAtLeastThisTurn(min_u8),
                )))
            }
            ast::CompareOp::Lt | ast::CompareOp::Le => {
                let min_cards = if norm_op == ast::CompareOp::Le {
                    n.saturating_add(1)
                } else {
                    n
                };
                let min_u8 = u8::try_from(min_cards).ok()?;
                if min_u8 == 0 {
                    return None;
                }
                Some(rc_eq_zero(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsDrewAtLeastThisTurn(min_u8),
                )))
            }
            ast::CompareOp::Eq if n == 0 => Some(rc_eq_zero(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentsDrewAtLeastThisTurn(1),
            ))),
            ast::CompareOp::Eq => None,
        },
        _ => None,
    }
}

fn lower_compare_condition(
    lhs: &v2::ValueExpr,
    op: ast::CompareOp,
    rhs: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    if matches!(
        (lhs, op, rhs),
        (
            v2::ValueExpr::PlayerStat {
                player: v2::PlayerRef::AnyPlayer,
                stat: ast::PlayerStatKind::LifeTotal
            },
            ast::CompareOp::Le,
            v2::ValueExpr::HalfStartingLifeTotal {
                player: v2::PlayerRef::ThatPlayer,
                ..
            }
        )
    ) {
        return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::PlayersAtMostHalfStartingLife,
        )));
    }
    if let Some(rc) = try_lower_most_player_stat_compare(lhs, op, rhs, ctx)? {
        return Ok(rc);
    }
    if let (v2::ValueExpr::Speed(lhs_p), v2::ValueExpr::Speed(v2::PlayerRef::EachOtherPlayer)) =
        (lhs, rhs)
    {
        let lhs_rp = if matches!(lhs_p, v2::PlayerRef::ThatPlayer)
            && ctx.has_object_target
            && !ctx.trigger_has_participant
        {
            ResolvingPlayer::TargetController
        } else {
            lower_world_resolving_player(*lhs_p, ctx)?
        };
        return Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerSpeed(AffectedPlayers::One(
                lhs_rp,
            ))),
            comparison: lower_compare_op(op),
            right: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerSpeed(
                AffectedPlayers::EachPlayerExcept(lhs_rp),
            )),
        });
    }
    if let (
        v2::ValueExpr::PlayerStat {
            player: v2::PlayerRef::AnyOpponent,
            stat: ast::PlayerStatKind::LifeTotal,
        },
        ast::CompareOp::Lt | ast::CompareOp::Le,
        v2::ValueExpr::HalfStartingLifeTotal {
            player: v2::PlayerRef::ThatPlayer | v2::PlayerRef::AnyOpponent,
            ..
        },
    ) = (lhs, op, rhs)
    {
        let anchor = if ctx.ward_payer_as_you {
            ResolvingPlayer::UniqueRelatedPlayer
        } else {
            ResolvingPlayer::Controller
        };
        let stat = if op == ast::CompareOp::Le {
            PlayerStatExpr::PlayersMatchingAnchorComparison {
                anchor,
                opponents_only: true,
                kind: spellwake_engine::program::AnchorPlayerComparison::AtMostHalfStartingLife,
            }
        } else if ctx.ward_payer_as_you {
            PlayerStatExpr::PlayersMatchingAnchorComparison {
                anchor,
                opponents_only: true,
                kind: spellwake_engine::program::AnchorPlayerComparison::BelowHalfStartingLife,
            }
        } else {
            PlayerStatExpr::OpponentsBelowHalfStartingLife
        };
        return Ok(rc_ge_one(EngineValueExpr::PlayerStat(stat)));
    }
    if let (
        v2::ValueExpr::EventCountThisTurn {
            event: v2::TurnEventKind::CardDrawn,
            player: Some(v2::PlayerRef::AnyOpponent),
            exclude_first: false,
        },
        ast::CompareOp::Ge | ast::CompareOp::Gt,
        v2::ValueExpr::Const(n),
    ) = (lhs, op, rhs)
    {
        let min_cards = if op == ast::CompareOp::Gt {
            n.saturating_add(1)
        } else {
            *n
        };
        if min_cards >= 1
            && let Ok(min_u8) = u8::try_from(min_cards)
        {
            return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentsDrewAtLeastThisTurn(min_u8),
            )));
        }
    }
    if let Some(rc) = try_lower_special_threshold_compare(lhs, op, rhs) {
        return Ok(rc);
    }
    let lhs_opp = opponent_expr_existential(lhs);
    let rhs_opp = opponent_expr_existential(rhs);
    if let (Some(existential), None) = (lhs_opp, rhs_opp) {
        let want_max = match op {
            ast::CompareOp::Ge | ast::CompareOp::Gt => Some(existential),
            ast::CompareOp::Le | ast::CompareOp::Lt => Some(!existential),
            ast::CompareOp::Eq if is_zero_const(rhs) && is_nonneg_count_expr(lhs) => {
                Some(!existential)
            }
            ast::CompareOp::Eq => None,
        };
        if let Some(want_max) = want_max
            && let Some(left) = try_lower_opponent_extremum(lhs, want_max, ctx)?
        {
            return Ok(ResolutionCondition {
                left,
                comparison: lower_compare_op(op),
                right: lower_value_expr(rhs, ctx)?,
            });
        }
    }
    if let (None, Some(existential)) = (lhs_opp, rhs_opp) {
        let want_max = match op {
            ast::CompareOp::Le | ast::CompareOp::Lt => Some(existential),
            ast::CompareOp::Ge | ast::CompareOp::Gt => Some(!existential),
            ast::CompareOp::Eq if is_zero_const(lhs) && is_nonneg_count_expr(rhs) => {
                Some(!existential)
            }
            ast::CompareOp::Eq => None,
        };
        if let Some(want_max) = want_max
            && let Some(right) = try_lower_opponent_extremum(rhs, want_max, ctx)?
        {
            return Ok(ResolutionCondition {
                left: lower_value_expr(lhs, ctx)?,
                comparison: lower_compare_op(op),
                right,
            });
        }
    }

    let lhs_any = any_player_expr_existential(lhs);
    let rhs_any = any_player_expr_existential(rhs);
    if let (Some(existential), None) = (lhs_any, rhs_any)
        && rhs_opp.is_none()
    {
        let want_max = match op {
            ast::CompareOp::Ge | ast::CompareOp::Gt => Some(existential),
            ast::CompareOp::Le | ast::CompareOp::Lt => Some(!existential),
            ast::CompareOp::Eq if is_zero_const(rhs) && is_nonneg_count_expr(lhs) => {
                Some(!existential)
            }
            ast::CompareOp::Eq => None,
        };
        if let Some(want_max) = want_max
            && let Some((ctrl_expr, opp_expr)) = try_lower_player_pair_extremum(lhs, want_max)?
        {
            let cmp = lower_compare_op(op);
            let right = lower_value_expr(rhs, ctx)?;
            let ctrl_rc = ResolutionCondition {
                left: ctrl_expr,
                comparison: cmp,
                right: right.clone(),
            };
            let opp_rc = ResolutionCondition {
                left: opp_expr,
                comparison: cmp,
                right,
            };
            return Ok(if existential {
                rc_or(ctrl_rc, opp_rc)
            } else {
                rc_and(ctrl_rc, opp_rc)
            });
        }
    }
    if let (None, Some(existential)) = (lhs_any, rhs_any)
        && lhs_opp.is_none()
    {
        let want_max = match op {
            ast::CompareOp::Le | ast::CompareOp::Lt => Some(existential),
            ast::CompareOp::Ge | ast::CompareOp::Gt => Some(!existential),
            ast::CompareOp::Eq if is_zero_const(lhs) && is_nonneg_count_expr(rhs) => {
                Some(!existential)
            }
            ast::CompareOp::Eq => None,
        };
        if let Some(want_max) = want_max
            && let Some((ctrl_expr, opp_expr)) = try_lower_player_pair_extremum(rhs, want_max)?
        {
            let cmp = lower_compare_op(op);
            let left = lower_value_expr(lhs, ctx)?;
            let ctrl_rc = ResolutionCondition {
                left: left.clone(),
                comparison: cmp,
                right: ctrl_expr,
            };
            let opp_rc = ResolutionCondition {
                left,
                comparison: cmp,
                right: opp_expr,
            };
            return Ok(if existential {
                rc_or(ctrl_rc, opp_rc)
            } else {
                rc_and(ctrl_rc, opp_rc)
            });
        }
    }

    Ok(ResolutionCondition {
        left: lower_value_expr(lhs, ctx)?,
        comparison: lower_compare_op(op),
        right: lower_value_expr(rhs, ctx)?,
    })
}

const fn negate_comparison(op: Comparison) -> Comparison {
    match op {
        Comparison::Equal => Comparison::NotEqual,
        Comparison::NotEqual => Comparison::Equal,
        Comparison::Less => Comparison::GreaterOrEqual,
        Comparison::LessOrEqual => Comparison::Greater,
        Comparison::Greater => Comparison::LessOrEqual,
        Comparison::GreaterOrEqual => Comparison::Less,
        Comparison::IsPrime => Comparison::IsPrime,
    }
}

fn negate_resolution_condition(mut rc: ResolutionCondition) -> ResolutionCondition {
    if rc.comparison == Comparison::IsPrime {
        rc.right = if rc.right == EngineValueExpr::literal(0) {
            EngineValueExpr::literal(1)
        } else {
            EngineValueExpr::literal(0)
        };
        return rc;
    }
    rc.comparison = negate_comparison(rc.comparison);
    rc
}

fn rc_ge_one(left: EngineValueExpr) -> ResolutionCondition {
    ResolutionCondition {
        left,
        comparison: Comparison::GreaterOrEqual,
        right: EngineValueExpr::literal(RulesInteger::from(1)),
    }
}

fn rc_eq_zero(left: EngineValueExpr) -> ResolutionCondition {
    ResolutionCondition {
        left,
        comparison: Comparison::Equal,
        right: EngineValueExpr::literal(RulesInteger::from(0)),
    }
}

fn rc_ge_u16(left: EngineValueExpr, min_count: u16) -> ResolutionCondition {
    ResolutionCondition {
        left,
        comparison: Comparison::GreaterOrEqual,
        right: EngineValueExpr::literal(RulesInteger::from(i64::from(min_count))),
    }
}

fn rc_and(a: ResolutionCondition, b: ResolutionCondition) -> ResolutionCondition {
    let zero = EngineValueExpr::literal(RulesInteger::from(0));
    let one = EngineValueExpr::literal(RulesInteger::from(1));
    let inner = EngineValueExpr::conditional(b.left, b.comparison, b.right, one, zero.clone());
    let combined = EngineValueExpr::conditional(a.left, a.comparison, a.right, inner, zero);
    rc_ge_one(combined)
}

fn rc_or(a: ResolutionCondition, b: ResolutionCondition) -> ResolutionCondition {
    let zero = EngineValueExpr::literal(RulesInteger::from(0));
    let one = EngineValueExpr::literal(RulesInteger::from(1));
    let inner = EngineValueExpr::conditional(b.left, b.comparison, b.right, one.clone(), zero);
    let combined = EngineValueExpr::conditional(a.left, a.comparison, a.right, one, inner);
    rc_ge_one(combined)
}

fn is_static_self_subject(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::SelfObject
            | v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::ThatSource
            )
    )
}

fn is_resolved_self_subject(subject: &v2::SubjectRef, ctx: &LowerCtx<'_>) -> bool {
    matches!(subject, v2::SubjectRef::SelfObject)
        || (!ctx.has_object_target
            && (!ctx.in_trigger || ctx.self_antecedent)
            && is_static_self_subject(subject))
}

fn lower_match_object_ref(
    subject: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<MatchObjectRef> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(MatchObjectRef::AbilitySource),
        v2::SubjectRef::TargetObject { .. } if ctx.has_object_target || ctx.has_spell_target => {
            Ok(MatchObjectRef::TargetObject)
        }
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
            if ctx.self_antecedent
                && !ctx.trigger_has_participant
                && !ctx.has_object_target
                && ctx.last_moved_binding.is_none() =>
        {
            Ok(MatchObjectRef::AbilitySource)
        }
        v2::SubjectRef::Anaphora(anaph) => match anaph {
            v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent => Ok(MatchObjectRef::AttachedHost),
            v2::AnaphoraRef::RevealedCard => Ok(MatchObjectRef::RevealedTop),
            v2::AnaphoraRef::DiscardedObject => Ok(MatchObjectRef::DiscardedCard),
            v2::AnaphoraRef::DestroyedObject => Ok(MatchObjectRef::DestructionTarget),
            v2::AnaphoraRef::SacrificedObject => Ok(MatchObjectRef::SacrificedCreature),
            v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard => {
                Ok(MatchObjectRef::LastMovedToExile)
            }
            v2::AnaphoraRef::SameTarget => Ok(MatchObjectRef::TargetObject),
            v2::AnaphoraRef::ThatSource => {
                if ctx.in_trigger && ctx.trigger_has_object_subject && !ctx.self_antecedent {
                    Ok(MatchObjectRef::TriggerSubject)
                } else {
                    Ok(MatchObjectRef::AbilitySource)
                }
            }
            v2::AnaphoraRef::Them
                if ctx.self_antecedent
                    && !ctx.trigger_has_participant
                    && !ctx.has_object_target
                    && ctx.last_moved_binding.is_none() =>
            {
                Ok(MatchObjectRef::AbilitySource)
            }
            anaph @ (v2::AnaphoraRef::It
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatObject) => {
                if matches!(
                    anaph,
                    v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::Them
                ) && ctx.last_reveal_binding.is_some()
                    && ctx.last_reveal_binding == ctx.last_moved_binding
                {
                    Ok(MatchObjectRef::LastAffected)
                } else if matches!(anaph, v2::AnaphoraRef::ThatLand)
                    && ctx.in_trigger
                    && ctx.trigger_has_object_subject
                {
                    // CR 603.4 / Emeria Shepherd: In a landfall trigger that also targets a
                    // nonland permanent card, "that land" refers to the triggering land, not
                    // the targeted nonland card.
                    Ok(MatchObjectRef::TriggerSubject)
                } else if ctx.has_object_target || ctx.has_spell_target {
                    Ok(MatchObjectRef::TargetObject)
                } else if ctx.last_moved_binding.is_some() {
                    Ok(MatchObjectRef::LastAffected)
                } else if ctx.attached_host_antecedent {
                    Ok(MatchObjectRef::AttachedHost)
                } else if ctx.in_trigger
                    && ctx.last_antecedent_is_source
                    && matches!(anaph, v2::AnaphoraRef::It)
                {
                    Ok(MatchObjectRef::AbilitySource)
                } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                    Ok(MatchObjectRef::TriggerSubject)
                } else if ctx.in_trigger {
                    if matches!(
                        anaph,
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                    ) && (ctx.last_antecedent_is_source || ctx.self_antecedent)
                    {
                        Ok(MatchObjectRef::AbilitySource)
                    } else {
                        Err(LoweringError::Unsupported(
                            "v2:cond:unbound-trigger-match-anaphora",
                        ))
                    }
                } else {
                    Ok(MatchObjectRef::AbilitySource)
                }
            }
            _ => Err(LoweringError::Unsupported("v2:cond:match-anaphora")),
        },
        _ => Err(LoweringError::Unsupported("v2:cond:match-subject")),
    }
}

fn try_lower_subject_to_query_for_cond(
    subject: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> Option<ObjectQuery> {
    match subject {
        v2::SubjectRef::SelfObject => Some(ObjectQuery::Source),
        v2::SubjectRef::TargetObject { .. } if ctx.has_object_target => Some(ObjectQuery::Targets),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens
            | v2::AnaphoraRef::ChosenObject
            | v2::AnaphoraRef::TheCopy,
        ) => {
            if let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding) {
                Some(ObjectQuery::Bound(binding))
            } else if matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatLand))
                && ctx.in_trigger
                && ctx.trigger_has_object_subject
            {
                Some(ObjectQuery::TriggerSubject)
            } else if ctx.has_object_target {
                Some(ObjectQuery::Targets)
            } else if ctx.in_trigger
                && ctx.last_antecedent_is_source
                && matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
            {
                Some(ObjectQuery::Source)
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                Some(ObjectQuery::TriggerSubject)
            } else {
                None
            }
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedPermanent,
        ) => Some(ObjectQuery::AttachedHost),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::RevealedCard) => Some(ObjectQuery::Revealed),
        _ => None,
    }
}

fn lower_subject_matches_filter_rc(
    subject: &v2::SubjectRef,
    filter: EngineObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    if let Ok(subj) = lower_match_object_ref(subject, ctx) {
        return Ok(rc_ge_one(EngineValueExpr::object_matches(subj, filter)));
    }
    if let Some(query) = try_lower_subject_to_query_for_cond(subject, ctx) {
        return Ok(rc_ge_one(EngineValueExpr::QueryCount(Box::new(
            ObjectQuery::Filtered {
                source: Box::new(query),
                filter: Box::new(filter),
            },
        ))));
    }
    Err(LoweringError::Unsupported("v2:cond:match-subject"))
}

fn lower_counter_subject_ref(
    subject: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<CounterSubjectRef> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(CounterSubjectRef::AbilitySource),
        v2::SubjectRef::TargetObject { .. } if ctx.has_object_target => {
            Ok(CounterSubjectRef::TargetObject)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent,
        ) => Ok(CounterSubjectRef::AttachedHost),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
            Ok(CounterSubjectRef::TargetObject)
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource) => {
            Ok(CounterSubjectRef::AbilitySource)
        }
        v2::SubjectRef::Anaphora(
            anaph @ (v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject),
        ) => {
            if ctx.has_object_target {
                Ok(CounterSubjectRef::TargetObject)
            } else if ctx.attached_host_antecedent {
                Ok(CounterSubjectRef::AttachedHost)
            } else if ctx.in_trigger
                && ctx.last_antecedent_is_source
                && matches!(anaph, v2::AnaphoraRef::It)
            {
                Ok(CounterSubjectRef::AbilitySource)
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                Ok(CounterSubjectRef::TriggerSubject)
            } else if ctx.in_trigger {
                if matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                ) && (ctx.last_antecedent_is_source || ctx.self_antecedent)
                {
                    Ok(CounterSubjectRef::AbilitySource)
                } else {
                    Err(LoweringError::Unsupported(
                        "v2:cond:unbound-trigger-counter-subject",
                    ))
                }
            } else {
                Ok(CounterSubjectRef::AbilitySource)
            }
        }
        _ => Err(LoweringError::Unsupported("v2:cond:counter-subject")),
    }
}

fn is_loop_object_anaphora(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatCard
                | v2::AnaphoraRef::ThatSpell
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThatLand
                | v2::AnaphoraRef::ThatObject
        )
    )
}

fn lower_object_state_filter(state: v2::ObjectStateKind) -> LowerResult<EngineObjectFilter> {
    match state {
        v2::ObjectStateKind::Tapped => Ok(EngineObjectFilter::any().tapped()),
        v2::ObjectStateKind::Untapped => {
            Ok(EngineObjectFilter::Clause(ObjectClause::any().untapped()))
        }
        v2::ObjectStateKind::Attacking => {
            Ok(EngineObjectFilter::any().combat(CombatFilter::Attacking))
        }
        v2::ObjectStateKind::Blocking => {
            Ok(EngineObjectFilter::any().combat(CombatFilter::Blocking))
        }
        v2::ObjectStateKind::AttackingOrBlocking => {
            Ok(EngineObjectFilter::any().combat(CombatFilter::AttackingOrBlocking))
        }
        v2::ObjectStateKind::Blocked => Ok(EngineObjectFilter::any().combat(CombatFilter::Blocked)),
        v2::ObjectStateKind::Unblocked => {
            Ok(EngineObjectFilter::any().combat(CombatFilter::Unblocked))
        }
        v2::ObjectStateKind::Equipped => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::EQUIPPED))
        }
        v2::ObjectStateKind::Enchanted => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::ENCHANTED))
        }
        v2::ObjectStateKind::Modified => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::MODIFIED))
        }
        v2::ObjectStateKind::FaceDown => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::FACE_DOWN))
        }
        v2::ObjectStateKind::Saddled => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::SADDLED))
        }
        v2::ObjectStateKind::Monstrous => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::MONSTROUS))
        }
        v2::ObjectStateKind::Paired => Ok(EngineObjectFilter::any().with_relation_predicate(
            spellwake_engine::program::ObjectRelationPredicate {
                property: spellwake_engine::program::SharedObjectProperty::PairedWith,
                reference:
                    spellwake_engine::program::RelationReference::AnotherBattlefieldPermanent,
                negated: false,
                match_all: false,
            },
        )),
        v2::ObjectStateKind::AttackedOrBlockedThisTurn => Err(LoweringError::Unsupported(
            "v2:cond:state-attacked-or-blocked-non-self",
        )),
        v2::ObjectStateKind::AttackingAlone => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::ATTACKING_ALONE))
        }
        // --- Stage 4B Pillar 5 ---
        v2::ObjectStateKind::Prepared => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::PREPARED))
        }
        v2::ObjectStateKind::RingBearer => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::IS_RING_BEARER))
        }
        v2::ObjectStateKind::Legendary => {
            let mut clause = ObjectClause::any();
            clause.required_supertypes = EngineSupertypeMask::LEGENDARY;
            Ok(EngineObjectFilter::Clause(clause))
        }
        v2::ObjectStateKind::Token => {
            let mut clause = ObjectClause::any();
            clause.token = Some(true);
            Ok(EngineObjectFilter::Clause(clause))
        }
        v2::ObjectStateKind::Haunted => {
            Ok(EngineObjectFilter::any().with_flags(ObjectFilterFlags::IS_HAUNTED))
        }
    }
}

fn lower_group_zone_count_expr(
    flt: &v2::ObjectFilter,
    extra_flags: ObjectFilterFlags,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let mut cleaned = flt.clone();
    if cleaned.zones.is_empty() {
        let mut ef = lower_object_filter(&cleaned, ctx)?;
        if extra_flags != ObjectFilterFlags::EMPTY {
            ef = ef.with_flags(extra_flags);
        }
        return Ok(EngineValueExpr::Count {
            zone: ValueZone::Battlefield,
            filter: Box::new(ef),
            controller_scope: None,
        });
    }
    if cleaned.zones.len() != 1 {
        return Err(LoweringError::Unsupported("v2:cond:group-multi-zone"));
    }
    let z = cleaned.zones.remove(0);
    if matches!(z.owner, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) {
        let opp_vz = opponent_zone_to_value_zone(z.zone)
            .ok_or(LoweringError::Unsupported("v2:value-zone:unsupported-zone"))?;
        let mut ef = lower_object_filter(&cleaned, ctx)?;
        if extra_flags != ObjectFilterFlags::EMPTY {
            ef = ef.with_flags(extra_flags);
        }
        return Ok(EngineValueExpr::OpponentMaxCount {
            zone: opp_vz,
            filter: Box::new(ef),
        });
    }
    let vz = lower_value_zone(z, ctx)?;
    let mut ef = lower_object_filter(&cleaned, ctx)?;
    if extra_flags != ObjectFilterFlags::EMPTY {
        ef = ef.with_flags(extra_flags);
    }
    Ok(EngineValueExpr::Count {
        zone: vz,
        filter: Box::new(ef),
        controller_scope: None,
    })
}

fn try_intersect_v2_filters(
    a: &v2::ObjectFilter,
    b: &v2::ObjectFilter,
) -> Option<v2::ObjectFilter> {
    if !b.zones.is_empty() {
        return None;
    }
    if a.controller.is_some() && b.controller.is_some() && a.controller != b.controller {
        return None;
    }
    if a.owner.is_some() && b.owner.is_some() && a.owner != b.owner {
        return None;
    }
    if a.combat.is_some() && b.combat.is_some() && a.combat != b.combat {
        return None;
    }
    if a.tapped.is_some() && b.tapped.is_some() && a.tapped != b.tapped {
        return None;
    }
    if a.token.is_some() && b.token.is_some() && a.token != b.token {
        return None;
    }
    if a.color_arity.is_some() && b.color_arity.is_some() && a.color_arity != b.color_arity {
        return None;
    }
    if !a.any_colors.is_empty() && !b.any_colors.is_empty() && a.any_colors != b.any_colors {
        return None;
    }
    if !a.subtypes.is_empty()
        && !b.subtypes.is_empty()
        && a.subtypes != b.subtypes
        && (a.subtypes_match_any || b.subtypes_match_any)
    {
        return None;
    }
    if !a.required_keywords.is_empty()
        && !b.required_keywords.is_empty()
        && a.required_keywords != b.required_keywords
        && (a.keywords_match_any || b.keywords_match_any)
    {
        return None;
    }

    let mut out = a.clone();
    out.all_types = out.all_types.union(b.all_types);
    if !b.any_types.is_empty() {
        if out.any_types.is_empty() {
            out.any_types = b.any_types;
        } else if (out.any_types.0 & b.any_types.0) == out.any_types.0 {
            // `out.any_types` is already a subset of `b.any_types`.
        } else if (out.any_types.0 & b.any_types.0) == b.any_types.0 {
            out.any_types = b.any_types;
        } else if out.any_types.0.count_ones() == 1 && b.any_types.0.count_ones() == 1 {
            out.all_types = out.all_types.union(out.any_types).union(b.any_types);
            out.any_types = ast::CardTypeMask::EMPTY;
        } else if out.any_types != b.any_types {
            return None;
        }
    }
    out.forbidden_types = out.forbidden_types.union(b.forbidden_types);
    out.required_supertypes = out.required_supertypes.union(b.required_supertypes);
    out.forbidden_supertypes = out.forbidden_supertypes.union(b.forbidden_supertypes);
    if out.subtypes.is_empty() {
        out.subtypes = b.subtypes.clone();
        out.subtypes_match_any = b.subtypes_match_any;
    } else if !b.subtypes.is_empty() && out.subtypes != b.subtypes {
        for st in &b.subtypes {
            if !out
                .subtypes
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(st))
            {
                out.subtypes.push(st.clone());
            }
        }
    }
    out.forbidden_subtypes
        .extend(b.forbidden_subtypes.iter().cloned());
    if out.any_colors.is_empty() {
        out.any_colors = b.any_colors;
    }
    out.forbidden_colors = out.forbidden_colors.union(b.forbidden_colors);
    if out.color_arity.is_none() {
        out.color_arity = b.color_arity;
    }
    if out.controller.is_none() {
        out.controller = b.controller;
    }
    if out.owner.is_none() {
        out.owner = b.owner;
    }
    if out.combat.is_none() {
        out.combat = b.combat;
    }
    if out.tapped.is_none() {
        out.tapped = b.tapped;
    }
    if out.token.is_none() {
        out.token = b.token;
    }
    if out.required_keywords.is_empty() {
        out.required_keywords = b.required_keywords.clone();
        out.keywords_match_any = b.keywords_match_any;
    } else if !b.required_keywords.is_empty() && out.required_keywords != b.required_keywords {
        for kw in &b.required_keywords {
            if !out.required_keywords.contains(kw) {
                out.required_keywords.push(*kw);
            }
        }
    }
    out.forbidden_keywords
        .extend(b.forbidden_keywords.iter().copied());
    out.stat_bounds.extend(b.stat_bounds.iter().cloned());
    out.flags = out.flags.union(b.flags);
    out.predicates.extend(b.predicates.iter().cloned());
    out.any_permanent |= b.any_permanent;
    out.any_card |= b.any_card;
    out.any_spell |= b.any_spell;
    out.is_ability |= b.is_ability;
    Some(out)
}

fn extract_group_or_counted_subject(subject: &v2::SubjectRef) -> Option<(&v2::ObjectFilter, u16)> {
    match subject {
        v2::SubjectRef::Group(flt) => Some((flt, 1)),
        v2::SubjectRef::Counted { filter, count }
            if !count.up_to
                && !count.any_number
                && let v2::ValueExpr::Const(n) = count.count
                && n >= 1 =>
        {
            u16::try_from(n)
                .ok()
                .map(|min_count| (filter.as_ref(), min_count))
        }
        _ => None,
    }
}

fn try_negate_single_predicate_filter(
    base: &v2::ObjectFilter,
    pred: &v2::ObjectFilter,
) -> Option<v2::ObjectFilter> {
    if !pred.zones.is_empty()
        || pred.controller.is_some()
        || pred.owner.is_some()
        || pred.combat.is_some()
        || pred.color_arity.is_some()
        || !pred.forbidden_colors.is_empty()
        || !pred.forbidden_subtypes.is_empty()
        || !pred.forbidden_supertypes.is_empty()
        || !pred.forbidden_keywords.is_empty()
        || !pred.stat_bounds.is_empty()
        || !pred.flags.is_empty()
        || !pred.predicates.is_empty()
        || pred.is_ability
    {
        return None;
    }

    let has_any_colors = !pred.any_colors.is_empty();
    let has_pos_types = !pred.all_types.is_empty() || !pred.any_types.is_empty();
    let has_forb_types = !pred.forbidden_types.is_empty();
    let has_req_super = !pred.required_supertypes.is_empty();
    let has_subtypes = !pred.subtypes.is_empty();
    let has_tapped = pred.tapped.is_some();
    let has_token = pred.token.is_some();
    let has_req_kw = !pred.required_keywords.is_empty();

    let active_count = usize::from(has_any_colors)
        + usize::from(has_pos_types)
        + usize::from(has_forb_types)
        + usize::from(has_req_super)
        + usize::from(has_subtypes)
        + usize::from(has_tapped)
        + usize::from(has_token)
        + usize::from(has_req_kw);
    if active_count != 1 {
        return None;
    }

    let mut out = base.clone();
    if has_any_colors {
        out.forbidden_colors = out.forbidden_colors.union(pred.any_colors);
        return Some(out);
    }
    if has_pos_types {
        let types = pred.all_types.union(pred.any_types);
        if types.0.count_ones() != 1 {
            return None;
        }
        out.forbidden_types = out.forbidden_types.union(types);
        return Some(out);
    }
    if has_forb_types {
        if pred.forbidden_types.0.count_ones() != 1 {
            return None;
        }
        out.all_types = out.all_types.union(pred.forbidden_types);
        return Some(out);
    }
    if has_req_super {
        if pred.required_supertypes.0.count_ones() != 1 {
            return None;
        }
        out.forbidden_supertypes = out.forbidden_supertypes.union(pred.required_supertypes);
        return Some(out);
    }
    if has_subtypes {
        if pred.subtypes.len() != 1 {
            return None;
        }
        out.forbidden_subtypes.push(pred.subtypes[0].clone());
        return Some(out);
    }
    if let Some(tapped) = pred.tapped {
        if out.tapped.is_some() {
            return None;
        }
        out.tapped = Some(!tapped);
        return Some(out);
    }
    if let Some(token) = pred.token {
        if out.token.is_some() {
            return None;
        }
        out.token = Some(!token);
        return Some(out);
    }
    if has_req_kw {
        if pred.required_keywords.len() != 1 {
            return None;
        }
        out.forbidden_keywords.push(pred.required_keywords[0]);
        return Some(out);
    }
    None
}

fn is_plain_prior_action_cards_filter(f: &v2::ObjectFilter) -> bool {
    f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && !f.any_permanent
        && !f.any_spell
        && !f.is_ability
        && matches!(
            f.predicates.as_slice(),
            [v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::RevealedThisWay
                    | v2::PriorActionKind::ExiledThisWay
                    | v2::PriorActionKind::MilledThisWay
                    | v2::PriorActionKind::DrawnThisWay
                    | v2::PriorActionKind::DiscardedThisWay
                    | v2::PriorActionKind::ReturnedThisWay
                    | v2::PriorActionKind::SacrificedThisWay
                    | v2::PriorActionKind::SearchedThisWay
            )]
        )
}

fn resolve_shares_group_flag(
    other_flt: &v2::ObjectFilter,
    kind: v2::SharedProperty,
) -> Option<ObjectFilterFlags> {
    let no_extra = other_flt.forbidden_types.is_empty()
        && other_flt.forbidden_supertypes.is_empty()
        && other_flt.subtypes.is_empty()
        && other_flt.forbidden_subtypes.is_empty()
        && other_flt.any_colors.is_empty()
        && other_flt.forbidden_colors.is_empty()
        && other_flt.color_arity.is_none()
        && other_flt.owner.is_none()
        && other_flt.combat.is_none()
        && other_flt.tapped.is_none()
        && other_flt.required_keywords.is_empty()
        && other_flt.forbidden_keywords.is_empty()
        && other_flt.stat_bounds.is_empty()
        && other_flt.predicates.is_empty()
        && !other_flt.any_spell
        && !other_flt.is_ability;
    if !no_extra {
        return None;
    }

    let bf_zone_ok = other_flt.zones.is_empty()
        || (other_flt.zones.len() == 1 && other_flt.zones[0].zone == v2::ZoneKind::Battlefield);
    let types = other_flt.all_types.union(other_flt.any_types);

    match kind {
        v2::SharedProperty::Name => {
            if types.is_empty()
                && other_flt.required_supertypes.is_empty()
                && other_flt.controller.is_none()
                && other_flt.token.is_none()
                && other_flt.flags.is_empty()
                && !other_flt.any_permanent
                && matches!(
                    other_flt.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Graveyard,
                        owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                    }]
                )
            {
                return Some(ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD);
            }
            if types.is_empty()
                && other_flt.required_supertypes.is_empty()
                && other_flt.controller == Some(ast::ControllerRelation::You)
                && other_flt.token.is_none()
                && other_flt.flags.is_empty()
                && other_flt.any_permanent
                && bf_zone_ok
            {
                return Some(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_PERMANENT);
            }
            if types.is_empty()
                && other_flt.required_supertypes == ast::SupertypeMask::LEGENDARY
                && other_flt.controller == Some(ast::ControllerRelation::You)
                && other_flt.token.is_none()
                && other_flt.flags.is_empty()
                && other_flt.any_permanent
                && bf_zone_ok
            {
                return Some(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT);
            }
            if types.is_empty()
                && other_flt.required_supertypes.is_empty()
                && other_flt.controller.is_none()
                && other_flt.token == Some(false)
                && other_flt.flags.is_empty()
                && other_flt.any_permanent
                && bf_zone_ok
            {
                return Some(ObjectFilterFlags::SAME_NAME_AS_ANY_NONTOKEN_PERMANENT);
            }
            if types.is_empty()
                && other_flt.required_supertypes.is_empty()
                && other_flt.controller.is_none()
                && other_flt.token.is_none()
                && other_flt.flags == v2::FilterFlags::EXILED_WITH_SELF
                && !other_flt.any_permanent
                && (other_flt.zones.is_empty()
                    || (other_flt.zones.len() == 1
                        && other_flt.zones[0].zone == v2::ZoneKind::Exile))
            {
                return Some(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE);
            }
            None
        }
        v2::SharedProperty::CreatureType => {
            if types == ast::CardTypeMask::CREATURE
                && other_flt.required_supertypes.is_empty()
                && other_flt.controller == Some(ast::ControllerRelation::You)
                && other_flt.token.is_none()
                && other_flt.flags.is_empty()
                && !other_flt.any_permanent
                && !other_flt.any_card
                && bf_zone_ok
            {
                Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_CONTROLLED_CREATURE)
            } else {
                None
            }
        }
        v2::SharedProperty::Color => {
            if types == ast::CardTypeMask::CREATURE
                && other_flt.required_supertypes == ast::SupertypeMask::LEGENDARY
                && other_flt.controller == Some(ast::ControllerRelation::You)
                && other_flt.token.is_none()
                && other_flt.flags.is_empty()
                && !other_flt.any_permanent
                && !other_flt.any_card
                && bf_zone_ok
            {
                Some(ObjectFilterFlags::SHARES_COLOR_WITH_CONTROLLED_LEGENDARY_CREATURE)
            } else {
                None
            }
        }
        v2::SharedProperty::CardType => {
            if types.is_empty()
                && other_flt.required_supertypes.is_empty()
                && other_flt.controller.is_none()
                && other_flt.token.is_none()
                && other_flt.flags == v2::FilterFlags::EXILED_WITH_SELF
                && !other_flt.any_permanent
                && (other_flt.zones.is_empty()
                    || (other_flt.zones.len() == 1
                        && other_flt.zones[0].zone == v2::ZoneKind::Exile))
            {
                return Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LINKED_EXILE);
            }
            None
        }
        _ => None,
    }
}

fn resolve_shares_other_flag(
    other: &v2::SubjectRef,
    kind: v2::SharedProperty,
    ctx: &LowerCtx<'_>,
    bound_subject: bool,
) -> Option<ObjectFilterFlags> {
    let is_source_ref = matches!(
        other,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
    ) || (!bound_subject
        && !ctx.has_object_target
        && !ctx.in_trigger
        && matches!(
            other,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatObject
            )
        ));
    if is_source_ref {
        return match kind {
            v2::SharedProperty::Color => Some(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE),
            v2::SharedProperty::CreatureType => {
                Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE)
            }
            v2::SharedProperty::CardType => Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE),
            v2::SharedProperty::Name => Some(ObjectFilterFlags::SAME_NAME_AS_SOURCE),
            _ => None,
        };
    }

    match other {
        v2::SubjectRef::Anaphora(anaph) => {
            let is_target_anaph = matches!(
                anaph,
                v2::AnaphoraRef::SameTarget
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatObject
            );
            if is_target_anaph
                && (ctx.has_object_target || matches!(anaph, v2::AnaphoraRef::SameTarget))
                && !(bound_subject && matches!(anaph, v2::AnaphoraRef::It))
            {
                return match kind {
                    v2::SharedProperty::Color => Some(ObjectFilterFlags::SHARES_COLOR_WITH_TARGET),
                    v2::SharedProperty::CreatureType => {
                        Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TARGET)
                    }
                    v2::SharedProperty::CardType => {
                        Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TARGET)
                    }
                    v2::SharedProperty::Name => Some(ObjectFilterFlags::SAME_NAME_AS_TARGET),
                    _ => None,
                };
            }
            let is_trigger_anaph = matches!(
                anaph,
                v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatObject
            ) || (!bound_subject && matches!(anaph, v2::AnaphoraRef::It));
            if is_trigger_anaph
                && ctx.in_trigger
                && (bound_subject || ctx.last_moved_binding.is_none())
            {
                return match kind {
                    v2::SharedProperty::Color => Some(ObjectFilterFlags::SHARES_COLOR_WITH_TRIGGER),
                    v2::SharedProperty::CreatureType => {
                        Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TRIGGER)
                    }
                    v2::SharedProperty::CardType => {
                        Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TRIGGER)
                    }
                    v2::SharedProperty::Name => Some(ObjectFilterFlags::SAME_NAME_AS_TRIGGER),
                    _ => None,
                };
            }
            if !bound_subject
                && matches!(
                    anaph,
                    v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard
                )
                && ctx.link_exiles_to_source
                && ctx.last_moved_binding.is_none()
            {
                return match kind {
                    v2::SharedProperty::CardType => {
                        Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LINKED_EXILE)
                    }
                    v2::SharedProperty::Name => Some(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE),
                    _ => None,
                };
            }
            if !bound_subject
                && matches!(
                    anaph,
                    v2::AnaphoraRef::SacrificedObject
                        | v2::AnaphoraRef::ExiledObject
                        | v2::AnaphoraRef::TheExiledCard
                        | v2::AnaphoraRef::DiscardedObject
                        | v2::AnaphoraRef::RevealedCard
                )
            {
                return match kind {
                    v2::SharedProperty::Color => {
                        Some(ObjectFilterFlags::SHARES_COLOR_WITH_LAST_SACRIFICED)
                    }
                    v2::SharedProperty::CreatureType => {
                        Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_LAST_MOVED)
                    }
                    v2::SharedProperty::CardType => {
                        Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LAST_MOVED)
                    }
                    v2::SharedProperty::Name => Some(ObjectFilterFlags::SAME_NAME_AS_LAST_MOVED),
                    _ => None,
                };
            }
            None
        }
        v2::SubjectRef::Group(other_flt) => resolve_shares_group_flag(other_flt, kind),
        _ => None,
    }
}

/// Map a `v2::KeywordKind` with an engine [`ObjectFilterFlags`] printed-keyword bit to that flag.
#[must_use]
pub(crate) const fn lower_keyword_kind_to_filter_flag(
    kind: v2::KeywordKind,
) -> Option<ObjectFilterFlags> {
    match kind {
        v2::KeywordKind::Toxic => Some(ObjectFilterFlags::HAS_TOXIC),
        v2::KeywordKind::Flashback => Some(ObjectFilterFlags::HAS_FLASHBACK),
        v2::KeywordKind::Cycling => Some(ObjectFilterFlags::HAS_CYCLING),
        v2::KeywordKind::Mutate => Some(ObjectFilterFlags::HAS_MUTATE),
        v2::KeywordKind::Foretell => Some(ObjectFilterFlags::HAS_FORETELL),
        v2::KeywordKind::Suspend => Some(ObjectFilterFlags::HAS_SUSPEND),
        v2::KeywordKind::Plot => Some(ObjectFilterFlags::HAS_PLOT),
        v2::KeywordKind::Madness => Some(ObjectFilterFlags::HAS_MADNESS),
        v2::KeywordKind::Miracle => Some(ObjectFilterFlags::HAS_MIRACLE),
        v2::KeywordKind::Dash => Some(ObjectFilterFlags::HAS_DASH),
        v2::KeywordKind::Blitz => Some(ObjectFilterFlags::HAS_BLITZ),
        v2::KeywordKind::Warp => Some(ObjectFilterFlags::HAS_WARP),
        v2::KeywordKind::Evoke => Some(ObjectFilterFlags::HAS_EVOKE),
        v2::KeywordKind::Awaken => Some(ObjectFilterFlags::HAS_AWAKEN),
        v2::KeywordKind::Freerunning => Some(ObjectFilterFlags::HAS_FREERUNNING),
        v2::KeywordKind::Prowl => Some(ObjectFilterFlags::HAS_PROWL),
        v2::KeywordKind::Bestow => Some(ObjectFilterFlags::HAS_BESTOW),
        v2::KeywordKind::Harmonize => Some(ObjectFilterFlags::HAS_HARMONIZE),
        v2::KeywordKind::Escape => Some(ObjectFilterFlags::HAS_ESCAPE),
        v2::KeywordKind::Offspring => Some(ObjectFilterFlags::HAS_OFFSPRING),
        _ => None,
    }
}

const fn zone_owner_to_card_owner(owner: v2::ZoneOwner) -> Option<ast::ControllerRelation> {
    match owner {
        v2::ZoneOwner::You => Some(ast::ControllerRelation::OwnerYou),
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
            Some(ast::ControllerRelation::OwnerOpponent)
        }
        v2::ZoneOwner::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
        v2::ZoneOwner::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
        v2::ZoneOwner::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
        v2::ZoneOwner::EnchantedPlayer => Some(ast::ControllerRelation::EnchantedPlayer),
        v2::ZoneOwner::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
        _ => None,
    }
}

const fn zone_owner_to_bf_controller(owner: v2::ZoneOwner) -> Option<ast::ControllerRelation> {
    match owner {
        v2::ZoneOwner::You => Some(ast::ControllerRelation::You),
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
            Some(ast::ControllerRelation::Opponent)
        }
        v2::ZoneOwner::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
        v2::ZoneOwner::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
        v2::ZoneOwner::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
        v2::ZoneOwner::EnchantedPlayer => Some(ast::ControllerRelation::EnchantedPlayer),
        v2::ZoneOwner::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
        _ => None,
    }
}

fn is_revealed_card_subject(subj: &v2::SubjectRef) -> bool {
    match subj {
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::RevealedCard) => true,
        v2::SubjectRef::Group(f) => {
            if !f.any_card || f.predicates.len() != 1 {
                return false;
            }
            if !matches!(
                f.predicates[0],
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::RevealedThisWay)
            ) {
                return false;
            }
            let mut probe = (**f).clone();
            probe.any_card = false;
            probe.predicates.clear();
            probe.is_empty()
        }
        _ => false,
    }
}

fn split_shares_stat_predicate(
    filter: &v2::ObjectFilter,
) -> Option<(v2::SharedProperty, v2::SubjectRef, bool, v2::ObjectFilter)> {
    let pos = filter.predicates.iter().position(|p| {
        matches!(
            p,
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::ManaValue
                    | v2::SharedProperty::Power
                    | v2::SharedProperty::Toughness,
                ..
            }
        )
    })?;
    let mut remaining = filter.clone();
    let v2::FilterPredicate::SharesPropertyWith {
        property,
        reference,
        negated,
    } = remaining.predicates.remove(pos)
    else {
        return None;
    };
    Some((property, *reference, negated, remaining))
}

fn try_lower_prior_action_condition_expr(
    action: v2::PriorActionKind,
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineConditionExpr>> {
    match action {
        v2::PriorActionKind::ReturnedThisWay if filter.zones.len() == 1 => {
            let z = filter.zones[0];
            if !matches!(
                z.zone,
                v2::ZoneKind::Graveyard
                    | v2::ZoneKind::Exile
                    | v2::ZoneKind::Hand
                    | v2::ZoneKind::Battlefield
                    | v2::ZoneKind::Library
            ) {
                return Ok(None);
            }
            let Some(slot) = ctx.last_moved_binding else {
                return Ok(None);
            };
            if !ctx.last_zone_put.is_some_and(|(lz, _)| lz == z.zone) {
                return Ok(None);
            }
            let mut cleaned = filter.clone();
            cleaned.zones.remove(0);
            if z.zone == v2::ZoneKind::Battlefield {
                if cleaned.controller.is_none() {
                    cleaned.controller = zone_owner_to_bf_controller(z.owner);
                }
            } else if cleaned.owner.is_none() {
                cleaned.owner = zone_owner_to_card_owner(z.owner);
            }
            let simplified = simplify_any_of_predicates(&cleaned);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            Ok(Some(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(slot)),
                filter: Box::new(obj_filter),
            }))
        }
        v2::PriorActionKind::SearchedThisWay if filter.zones.is_empty() => {
            let query = if matches!(
                ctx.last_zone_put,
                Some((
                    _,
                    crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded
                ))
            ) {
                ObjectQuery::LastMoved
            } else {
                ctx.last_moved_binding
                    .map_or(ObjectQuery::LastMoved, ObjectQuery::Bound)
            };
            let simplified = simplify_any_of_predicates(filter);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            Ok(Some(EngineConditionExpr::AnyMatch {
                query: Box::new(query),
                filter: Box::new(obj_filter),
            }))
        }
        v2::PriorActionKind::CreatedThisWay if filter.zones.is_empty() => {
            let simplified = simplify_any_of_predicates(filter);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            Ok(Some(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::CreatedTokens),
                filter: Box::new(obj_filter),
            }))
        }
        v2::PriorActionKind::MilledThisWay
        | v2::PriorActionKind::DrawnThisWay
        | v2::PriorActionKind::ExiledThisWay
        | v2::PriorActionKind::DiscardedThisWay
        | v2::PriorActionKind::RevealedThisWay
        | v2::PriorActionKind::SacrificedThisWay
        | v2::PriorActionKind::DestroyedThisWay
        | v2::PriorActionKind::ReturnedThisWay
        | v2::PriorActionKind::ChosenThisWay
        | v2::PriorActionKind::TappedThisWay
        | v2::PriorActionKind::LookedAtScryingThisWay
            if filter.zones.is_empty()
                && let Some(slot) = match action {
                    v2::PriorActionKind::RevealedThisWay => {
                        ctx.last_reveal_binding.or(ctx.last_moved_binding)
                    }
                    v2::PriorActionKind::MilledThisWay => {
                        ctx.bindings.last_milled_binding.or(ctx.last_moved_binding)
                    }
                    v2::PriorActionKind::DrawnThisWay => {
                        ctx.bindings.last_drawn_binding.or(ctx.last_moved_binding)
                    }
                    v2::PriorActionKind::DiscardedThisWay => ctx
                        .bindings
                        .last_discarded_binding
                        .or(ctx.last_moved_binding),
                    v2::PriorActionKind::ChosenThisWay => ctx
                        .bindings
                        .last_player_chosen_object_binding
                        .or(ctx.last_moved_binding),
                    _ => ctx.last_moved_binding,
                } =>
        {
            if let Some(ext_idx) = filter.predicates.iter().position(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::GreatestStat { .. }
                        | v2::FilterPredicate::LeastStat { .. }
                )
            }) {
                let (stat, greatest, scope) = match &filter.predicates[ext_idx] {
                    v2::FilterPredicate::GreatestStat { stat, scope } => (*stat, true, scope),
                    v2::FilterPredicate::LeastStat { stat, scope } => (*stat, false, scope),
                    _ => unreachable!(),
                };
                let scope_matches_action = scope.zones.is_empty()
                    && !scope.predicates.is_empty()
                    && scope.predicates.iter().all(|p| {
                        matches!(p, v2::FilterPredicate::AmongPriorCards)
                            || matches!(p, v2::FilterPredicate::AffectedByPriorAction(k) if *k == action)
                    });
                let flag = match (stat, greatest) {
                    (ast::StatKind::Power, true) => Some(ObjectFilterFlags::GREATEST_POWER),
                    (ast::StatKind::Power, false) => Some(ObjectFilterFlags::LEAST_POWER),
                    (ast::StatKind::Toughness, true) => Some(ObjectFilterFlags::GREATEST_TOUGHNESS),
                    (ast::StatKind::Toughness, false) => Some(ObjectFilterFlags::LEAST_TOUGHNESS),
                    (ast::StatKind::ManaValue, true) => {
                        Some(ObjectFilterFlags::GREATEST_MANA_VALUE)
                    }
                    (ast::StatKind::ManaValue, false) => Some(ObjectFilterFlags::LEAST_MANA_VALUE),
                    (ast::StatKind::Loyalty, _) => None,
                };
                if scope_matches_action && let Some(ext_flag) = flag {
                    let mut cleaned_scope = scope.as_ref().clone();
                    cleaned_scope.predicates.clear();
                    let scope_ef = lower_object_filter(&cleaned_scope, ctx)?;
                    if let EngineObjectFilter::Clause(mut scope_clause) = scope_ef {
                        scope_clause.flags = scope_clause.flags.union(ext_flag);
                        let mut cleaned_outer = filter.clone();
                        cleaned_outer.predicates.remove(ext_idx);
                        let outer_ef = lower_object_filter(&cleaned_outer, ctx)?;
                        return Ok(Some(EngineConditionExpr::AnyMatch {
                            query: Box::new(ObjectQuery::BoundFiltered {
                                binding: slot,
                                filter: Box::new(EngineObjectFilter::Clause(scope_clause)),
                            }),
                            filter: Box::new(outer_ef),
                        }));
                    }
                }
            }
            let simplified = simplify_any_of_predicates(filter);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            Ok(Some(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(slot)),
                filter: Box::new(obj_filter),
            }))
        }
        v2::PriorActionKind::NotChosenThisWay => {
            if let Some(binding) = ctx.last_unchosen_binding {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                return Ok(Some(EngineConditionExpr::AnyMatch {
                    query: Box::new(ObjectQuery::Bound(binding)),
                    filter: Box::new(obj_filter),
                }));
            }
            if let Some(chosen_slot) = ctx.last_moved_binding
                && filter.zones.is_empty()
                && !(filter.any_card && filter.all_types.is_empty() && filter.any_types.is_empty())
            {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                return Ok(Some(EngineConditionExpr::AnyMatch {
                    query: Box::new(ObjectQuery::difference(
                        ObjectQuery::zone(QueryZone::Battlefield, EngineObjectFilter::any()),
                        ObjectQuery::Bound(chosen_slot),
                    )),
                    filter: Box::new(obj_filter),
                }));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// Lower a [`v2::ConditionExpr`] into a toolbox [`EngineConditionExpr`].
pub(crate) fn lower_condition_expr(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineConditionExpr> {
    match cond {
        v2::ConditionExpr::And(a, b) => Ok(EngineConditionExpr::And(vec![
            lower_condition_expr(a, ctx)?,
            lower_condition_expr(b, ctx)?,
        ])),
        v2::ConditionExpr::Or(a, b) => Ok(EngineConditionExpr::Or(vec![
            lower_condition_expr(a, ctx)?,
            lower_condition_expr(b, ctx)?,
        ])),
        v2::ConditionExpr::Not(inner) => Ok(EngineConditionExpr::Not(Box::new(
            lower_condition_expr(inner, ctx)?,
        ))),
        v2::ConditionExpr::EventCheck(v2::EventCheckKind::PriorObjectEvent(
            v2::PriorActionKind::RevealedThisWay,
        )) if ctx.last_reveal_binding.is_some() || ctx.last_succeeded_binding.is_some() => {
            if let Some(rev) = ctx.last_reveal_binding {
                Ok(EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::QueryCount(Box::new(ObjectQuery::Bound(
                        rev,
                    )))),
                    op: spellwake_engine::program::Comparison::GreaterOrEqual,
                    right: Box::new(EngineValueExpr::literal(1)),
                })
            } else if let Some(binding) = ctx.last_succeeded_binding {
                Ok(EngineConditionExpr::BoundBool(binding))
            } else {
                Err(LoweringError::Unsupported("v2:stage4c:cond"))
            }
        }
        v2::ConditionExpr::EachCouldExchangeBlockers {
            subject,
            as_attackers,
        } => {
            let Some(query) = try_lower_subject_to_query_for_cond(subject, ctx) else {
                return Err(LoweringError::Unsupported("v2:stage4c:cond"));
            };
            Ok(EngineConditionExpr::EachCouldExchangeBlockers {
                subject: Box::new(query),
                as_attackers: *as_attackers,
            })
        }
        v2::ConditionExpr::PlayerPaidOnlyCost { cost, .. } => {
            let Some((_, slot)) = ctx
                .last_paid_cost_option_bindings
                .iter()
                .find(|(c, _)| c == cost.as_ref())
            else {
                return Err(LoweringError::Unsupported("v2:stage4c:cond"));
            };
            Ok(EngineConditionExpr::BoundBool(*slot))
        }
        v2::ConditionExpr::CoolnessAtLeast { player, percent } => {
            let ps = match player {
                v2::PlayerRef::You => spellwake_engine::toolbox::PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                ),
                v2::PlayerRef::ActivePlayer => {
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::ActivePlayer,
                    )
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:wave3-player-choice-condition",
                    ));
                }
            };
            Ok(EngineConditionExpr::compare(
                EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(ps)),
                        name: "coolness".to_owned(),
                    },
                )),
                Comparison::GreaterOrEqual,
                EngineValueExpr::literal(spellwake_contracts::RulesInteger::from(i64::from(
                    *percent,
                ))),
            ))
        }
        v2::ConditionExpr::ObjectSwitchState { subject, on } => {
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject => ObjectQuery::Source,
                _ => {
                    let Some(q) = try_lower_subject_to_query_for_cond(subject, ctx) else {
                        return Err(LoweringError::Unsupported(
                            "v2:cond:wave3-player-choice-condition",
                        ));
                    };
                    q
                }
            };
            Ok(EngineConditionExpr::compare(
                EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(query)),
                        name: "switch_on".to_owned(),
                    },
                )),
                Comparison::Equal,
                EngineValueExpr::literal(if *on { 1 } else { 0 }),
            ))
        }
        v2::ConditionExpr::Flag(v2::ConditionFlag::WonCoinFlip)
        | v2::ConditionExpr::PlayerCheck {
            kind: v2::PlayerConditionKind::WonCoinFlip,
            ..
        } if ctx.bindings.last_tabletop_yes_no_binding.is_some() => {
            let slot = ctx
                .bindings
                .last_tabletop_yes_no_binding
                .expect("checked is_some");
            Ok(EngineConditionExpr::BoundBool(slot))
        }
        v2::ConditionExpr::PlayerCheck {
            kind: v2::PlayerConditionKind::GuessedCorrectly,
            ..
        } if ctx.bindings.last_guess_correct_binding.is_some() => {
            let slot = ctx
                .bindings
                .last_guess_correct_binding
                .expect("checked is_some");
            Ok(EngineConditionExpr::BoundBool(slot))
        }
        v2::ConditionExpr::PlayerCheck {
            kind: v2::PlayerConditionKind::LostCoinFlip,
            ..
        } if ctx.bindings.last_tabletop_yes_no_binding.is_some() => {
            let slot = ctx
                .bindings
                .last_tabletop_yes_no_binding
                .expect("checked is_some");
            Ok(EngineConditionExpr::Not(Box::new(
                EngineConditionExpr::BoundBool(slot),
            )))
        }
        v2::ConditionExpr::ChosenFaceDownCardIsSelf => {
            let Some(chosen_slot) = ctx
                .bindings
                .last_chosen_face_down_binding
                .or(ctx.last_moved_binding)
            else {
                return Err(LoweringError::Unsupported("v2:cond:wave5"));
            };
            Ok(EngineConditionExpr::from_resolution(rc_ge_one(
                EngineValueExpr::QueryCount(Box::new(ObjectQuery::Intersect(
                    Box::new(ObjectQuery::Bound(chosen_slot)),
                    Box::new(ObjectQuery::Source),
                ))),
            )))
        }
        v2::ConditionExpr::BystanderChoseSameObject { .. } => {
            ctx.require_tabletop_honor_system()?;
            let (Some(p_slot), Some(b_slot)) = (
                ctx.bindings.last_player_chosen_object_binding,
                ctx.last_moved_binding,
            ) else {
                return Err(LoweringError::Unsupported("v2:cond:wave5"));
            };
            Ok(EngineConditionExpr::from_resolution(rc_ge_one(
                EngineValueExpr::PlayerStat(PlayerStatExpr::BoundObjectsOverlap(p_slot, b_slot)),
            )))
        }
        v2::ConditionExpr::BystanderAnswered { expected } => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx
                .bindings
                .last_bystander_binding
                .or(ctx.bindings.last_tabletop_yes_no_binding)
            else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            };
            let base = EngineConditionExpr::BoundBool(slot);
            Ok(if *expected {
                base
            } else {
                EngineConditionExpr::Not(Box::new(base))
            })
        }
        v2::ConditionExpr::StackedDiceAtLeast { min_dice, .. } => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx.bindings.last_tabletop_number_binding else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            };
            Ok(EngineConditionExpr::compare(
                EngineValueExpr::BoundInt(slot),
                Comparison::GreaterOrEqual,
                EngineValueExpr::literal(spellwake_contracts::RulesInteger::from(i64::from(
                    *min_dice,
                ))),
            ))
        }
        v2::ConditionExpr::ClearedJumpedObjects => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx.bindings.last_tabletop_number_binding else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            };
            Ok(EngineConditionExpr::compare(
                EngineValueExpr::BoundInt(slot),
                Comparison::Greater,
                EngineValueExpr::literal(0),
            ))
        }
        v2::ConditionExpr::OpponentGuessedWrong => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx.bindings.last_tabletop_yes_no_binding else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            };
            Ok(EngineConditionExpr::Not(Box::new(
                EngineConditionExpr::BoundBool(slot),
            )))
        }
        v2::ConditionExpr::RolledAnyOf(vals) => {
            if vals.is_empty() {
                return Err(LoweringError::Unsupported("v2:cond:wave5"));
            }
            ctx.bindings
                .last_rolled_any_of_values
                .extend(vals.iter().copied());
            let die = EngineValueExpr::EventValue(EventValueKind::LastDieRoll);
            let clauses: Vec<EngineConditionExpr> = vals
                .iter()
                .map(|&v| {
                    EngineConditionExpr::compare(
                        die.clone(),
                        Comparison::Equal,
                        EngineValueExpr::literal(spellwake_contracts::RulesInteger::from(
                            i64::from(v),
                        )),
                    )
                })
                .collect();
            Ok(if clauses.len() == 1 {
                clauses.into_iter().next().expect("checked non-empty")
            } else {
                EngineConditionExpr::Or(clauses)
            })
        }
        v2::ConditionExpr::RolledAnyOtherTotal => {
            if ctx.bindings.last_rolled_any_of_values.is_empty() {
                return Err(LoweringError::Unsupported("v2:cond:wave5"));
            }
            let die = EngineValueExpr::EventValue(EventValueKind::LastDieRoll);
            let clauses: Vec<EngineConditionExpr> = ctx
                .bindings
                .last_rolled_any_of_values
                .iter()
                .map(|&v| {
                    EngineConditionExpr::compare(
                        die.clone(),
                        Comparison::Equal,
                        EngineValueExpr::literal(spellwake_contracts::RulesInteger::from(
                            i64::from(v),
                        )),
                    )
                })
                .collect();
            let any_prior = if clauses.len() == 1 {
                clauses.into_iter().next().expect("checked non-empty")
            } else {
                EngineConditionExpr::Or(clauses)
            };
            Ok(EngineConditionExpr::Not(Box::new(any_prior)))
        }
        v2::ConditionExpr::RolledNotedTotal => Ok(EngineConditionExpr::compare(
            EngineValueExpr::EventValue(EventValueKind::LastDieRoll),
            Comparison::Equal,
            EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                        ObjectQuery::Source,
                    )),
                    name: "noted_die_roll_total".to_owned(),
                },
            )),
        )),
        v2::ConditionExpr::GuessedCorrectly { .. }
            if ctx.bindings.last_secret_guess_pair.is_some() =>
        {
            let (secret_slot, guess_slot) = ctx.bindings.last_secret_guess_pair.unwrap();
            Ok(EngineConditionExpr::Resolution(Box::new(
                ResolutionCondition {
                    left: EngineValueExpr::BoundInt(secret_slot),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::BoundInt(guess_slot),
                },
            )))
        }
        v2::ConditionExpr::DroppedCardsCompletelyCover { .. }
        | v2::ConditionExpr::ThrownCardTouches { .. }
        | v2::ConditionExpr::GuessedCorrectly { .. }
        | v2::ConditionExpr::SpelledWordCorrectly { .. }
        | v2::ConditionExpr::BystanderGuessInCardName
        | v2::ConditionExpr::SangSongWhileSearchingAndShuffling { .. } => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx
                .bindings
                .last_tabletop_yes_no_binding
                .or(ctx.bindings.last_bystander_binding)
            else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            };
            Ok(EngineConditionExpr::BoundBool(slot))
        }
        v2::ConditionExpr::TopCardMatches { zone, filter }
            if filter
                .predicates
                .contains(&v2::FilterPredicate::OfChosenKind) =>
        {
            if !matches!(zone.zone, v2::ZoneKind::Library | v2::ZoneKind::Graveyard) {
                return Err(LoweringError::Unsupported("v2:cond:top-card-non-library"));
            }
            let Some(is_land_slot) = ctx.last_chosen_land_nonland_binding else {
                return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
            };
            let rp = match zone.owner {
                v2::ZoneOwner::Default | v2::ZoneOwner::You => ResolvingPlayer::Controller,
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                    ResolvingPlayer::TargetPlayer
                }
                v2::ZoneOwner::DefendingPlayer => ResolvingPlayer::DefendingPlayer,
                v2::ZoneOwner::ThatPlayer => {
                    lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?
                }
                v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::TheirOwners
                | v2::ZoneOwner::ThatCreatureOwner => {
                    lower_world_resolving_player(v2::PlayerRef::ItsOwner, ctx)?
                }
                v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => {
                    lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)?
                }
                v2::ZoneOwner::EnchantedPlayer => ResolvingPlayer::EnchantedPlayer,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:top-card-ambiguous-owner",
                    ));
                }
            };
            let mut land_ast = filter.as_ref().clone();
            land_ast.zones.clear();
            land_ast
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::OfChosenKind));
            let mut nonland_ast = land_ast.clone();
            land_ast.all_types = land_ast.all_types.union(ast::CardTypeMask::LAND);
            nonland_ast.forbidden_types =
                nonland_ast.forbidden_types.union(ast::CardTypeMask::LAND);
            let land_filter = lower_object_filter(&land_ast, ctx)?;
            let nonland_filter = lower_object_filter(&nonland_ast, ctx)?;
            let top_ref = if zone.zone == v2::ZoneKind::Graveyard {
                MatchObjectRef::GraveyardTop(rp)
            } else {
                MatchObjectRef::LibraryTop(rp)
            };
            Ok(EngineConditionExpr::Or(vec![
                EngineConditionExpr::And(vec![
                    EngineConditionExpr::BoundBool(is_land_slot),
                    EngineConditionExpr::from_resolution(rc_ge_one(
                        EngineValueExpr::object_matches(top_ref, land_filter),
                    )),
                ]),
                EngineConditionExpr::And(vec![
                    EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(
                        is_land_slot,
                    ))),
                    EngineConditionExpr::from_resolution(rc_ge_one(
                        EngineValueExpr::object_matches(top_ref, nonland_filter),
                    )),
                ]),
            ]))
        }
        v2::ConditionExpr::PlayerCheck {
            player: v2::PlayerRef::You,
            kind: v2::PlayerConditionKind::HasInitiativeOrAttackingHasInitiative,
        } => Ok(EngineConditionExpr::PlayerCount {
            selector: Box::new(spellwake_engine::toolbox::PlayerSelector::WithDesignation {
                base: Box::new(spellwake_engine::toolbox::PlayerSelector::Union(vec![
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::toolbox::PlayerSelector::AttackedByController,
                ])),
                designation: spellwake_engine::toolbox::PlayerDesignation::Initiative,
            }),
            op: Comparison::GreaterOrEqual,
            count: 1,
        }),
        v2::ConditionExpr::PlayerCheck {
            player: _,
            kind: v2::PlayerConditionKind::PlayedOrCastThisWay { .. },
        } => {
            if let Some((tag_key, tag_zone)) = &ctx.delayed_tag_key {
                Ok(EngineConditionExpr::Not(Box::new(
                    EngineConditionExpr::NonEmpty(Box::new(ObjectQuery::Tagged {
                        key: tag_key.clone(),
                        value: Some(spellwake_engine::toolbox::TagValue::Unit),
                        zone: tag_zone.clone(),
                        filter: None,
                    })),
                )))
            } else if let Some(binding) = ctx.last_moved_binding {
                Ok(EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::QueryCount(Box::new(
                        ObjectQuery::BoundFiltered {
                            binding,
                            filter: Box::new(EngineObjectFilter::any()),
                        },
                    ))),
                    op: Comparison::Equal,
                    right: Box::new(EngineValueExpr::literal(0)),
                })
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:player:unsupported-pillar5",
                ))
            }
        }
        v2::ConditionExpr::SourcesDealtDamageThisTurn {
            controller,
            min_count,
        } => {
            let ctrl = match controller {
                v2::PlayerRef::You => ControllerFilter::You,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    ControllerFilter::Opponent
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => ControllerFilter::Any,
                _ => return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5")),
            };
            Ok(EngineConditionExpr::TurnDamageSources {
                source_filter: Box::new(match ctrl {
                    ControllerFilter::You => EngineObjectFilter::any().controlled(),
                    ControllerFilter::Opponent => EngineObjectFilter::any().not_controlled(),
                    _ => EngineObjectFilter::any(),
                }),
                recipient_player: None,
                recipient_object: None,
                combat_only: false,
                min_count: *min_count,
                min_damage: 1,
            })
        }
        v2::ConditionExpr::DealtDamageByFilterCountThisTurn { filter, min_count } => {
            let sf = lower_object_filter(filter, ctx)?;
            Ok(EngineConditionExpr::TurnDamageSources {
                source_filter: Box::new(sf),
                recipient_player: Some(Box::new(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                )),
                recipient_object: None,
                combat_only: false,
                min_count: *min_count,
                min_damage: 1,
            })
        }
        v2::ConditionExpr::DealtDamageByAnyOf {
            target,
            source,
            combat_only,
        } => {
            let sf = lower_object_filter(source, ctx)?;
            let (recipient_player, recipient_object) = match target.as_ref() {
                v2::SubjectRef::Player(p) => {
                    let ps = match p {
                        v2::PlayerRef::You => spellwake_engine::toolbox::PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ),
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            spellwake_engine::toolbox::PlayerSelector::Group(
                                spellwake_engine::program::AffectedPlayers::EachOpponent,
                            )
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            spellwake_engine::toolbox::PlayerSelector::Group(
                                spellwake_engine::program::AffectedPlayers::EachPlayer,
                            )
                        }
                        v2::PlayerRef::ActivePlayer => {
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::ActivePlayer,
                            )
                        }
                        v2::PlayerRef::ThatPlayer => {
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::UniqueRelatedPlayer,
                            )
                        }
                        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent => {
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::TargetPlayer,
                            )
                        }
                        _ => {
                            return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                        }
                    };
                    (Some(Box::new(ps)), None)
                }
                v2::SubjectRef::SelfObject => (None, Some(Box::new(ObjectQuery::Source))),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EnchantedPermanent
                    | v2::AnaphoraRef::EquippedCreature,
                ) => (None, Some(Box::new(ObjectQuery::AttachedHost))),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject,
                ) => {
                    let q = if ctx.in_trigger {
                        ObjectQuery::TriggerSubject
                    } else if ctx.has_object_target {
                        ObjectQuery::Targets
                    } else if ctx.self_antecedent {
                        ObjectQuery::Source
                    } else {
                        return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                    };
                    (None, Some(Box::new(q)))
                }
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f)
                    if f.zones.is_empty() =>
                {
                    let tf = lower_object_filter(f, ctx)?;
                    (
                        None,
                        Some(Box::new(ObjectQuery::ZoneScan {
                            zone: spellwake_engine::toolbox::QueryZone::Battlefield,
                            filter: Box::new(tf),
                            slice: spellwake_engine::toolbox::QuerySlice::All,
                        })),
                    )
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                }
            };
            Ok(EngineConditionExpr::TurnDamageSources {
                source_filter: Box::new(sf),
                recipient_player,
                recipient_object,
                combat_only: *combat_only,
                min_count: 1,
                min_damage: 1,
            })
        }
        v2::ConditionExpr::FilterCheck {
            filter,
            kind: v2::FilterConditionKind::AllShareCardType,
            ..
        } => {
            if filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
                let mut cleaned = (**filter).clone();
                cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
                cleaned.zones.retain(|z| z.zone != v2::ZoneKind::Exile);
                if !cleaned.zones.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:filter-check:all-share-card-type",
                    ));
                }
                let ef = lower_object_filter(&cleaned, ctx)?;
                Ok(EngineConditionExpr::AllShareCardType {
                    subject: Box::new(ObjectQuery::filtered(
                        ObjectQuery::LinkedExile { group: None },
                        ef,
                    )),
                })
            } else if filter.zones.is_empty() {
                let has_prior_action = filter.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(_)
                            | v2::FilterPredicate::AmongPriorCards
                    )
                });
                if has_prior_action {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:filter-check:all-share-card-type",
                    ));
                }
                let ef = lower_object_filter(filter, ctx)?;
                Ok(EngineConditionExpr::AllShareCardType {
                    subject: Box::new(ObjectQuery::zone(QueryZone::Battlefield, ef)),
                })
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:filter-check:all-share-card-type",
                ))
            }
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::WasCast,
        } if matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::It)
        ) =>
        {
            if let Some(slot) = ctx.bindings.last_played_as_spell_binding {
                Ok(EngineConditionExpr::BoundBool(slot))
            } else {
                Ok(EngineConditionExpr::from_resolution(
                    lower_subject_check_condition(
                        subject,
                        &v2::SubjectConditionKind::WasCast,
                        ctx,
                    )?,
                ))
            }
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::WouldDestroy(flt),
        } => {
            if let Some(query) = try_lower_subject_to_query_for_cond(subject, ctx) {
                let ef = lower_object_filter(flt, ctx)?;
                Ok(EngineConditionExpr::SpellWouldDestroy {
                    subject: Box::new(query),
                    filter: Box::new(ef),
                })
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:subject:unsupported-pillar5",
                ))
            }
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::HasCounterOfThatKind,
        } => {
            if let Some(kind_binding) = ctx.last_chosen_counter_kind_binding
                && let Some(query) = try_lower_subject_to_query_for_cond(subject, ctx)
            {
                Ok(EngineConditionExpr::ObjectHasBoundCounterKind {
                    query: Box::new(query),
                    kind_binding,
                })
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:subject:unsupported-pillar5",
                ))
            }
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::DamageDealtThisTurn { min_damage },
        } if matches!(subject.as_ref(), v2::SubjectRef::Group(_)) => {
            let v2::SubjectRef::Group(flt) = subject.as_ref() else {
                unreachable!()
            };
            let sf = lower_object_filter(flt.as_ref(), ctx)?;
            Ok(EngineConditionExpr::TurnDamageSources {
                source_filter: Box::new(sf),
                recipient_player: None,
                recipient_object: None,
                combat_only: false,
                min_count: 1,
                min_damage: *min_damage,
            })
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if let v2::SubjectRef::Player(player) = subject.as_ref()
                && filter.flags.is_empty()
                && filter.any_types.is_empty()
                && filter.all_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.controller.is_none()
                && filter.zones.is_empty()
                && matches!(
                    filter.predicates.as_slice(),
                    [v2::FilterPredicate::PlayerChoseNumber { .. }
                        | v2::FilterPredicate::PlayerChoseOption(_)]
                ) =>
        {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:filter:pred"))?;
            match filter.predicates.as_slice() {
                [
                    v2::FilterPredicate::PlayerChoseNumber {
                        highest,
                        lowest,
                        negated,
                        exact_that_number,
                    },
                ] => {
                    let track_name = if *highest || *exact_that_number {
                        "secret_chose_max"
                    } else if *lowest {
                        "secret_chose_min"
                    } else {
                        return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                    };
                    let (cmp, rhs) = if *negated {
                        (Comparison::Equal, 0)
                    } else {
                        (Comparison::GreaterOrEqual, 1)
                    };
                    Ok(EngineConditionExpr::from_resolution(ResolutionCondition {
                        left: EngineValueExpr::StateTrackInt(Box::new(
                            spellwake_engine::toolbox::StateTrackKeySpec {
                                scope: spellwake_engine::toolbox::StateTrackScope::Player(
                                    Box::new(spellwake_engine::toolbox::PlayerSelector::Resolving(
                                        rp,
                                    )),
                                ),
                                name: track_name.to_owned(),
                            },
                        )),
                        comparison: cmp,
                        right: EngineValueExpr::literal(rhs),
                    }))
                }
                [v2::FilterPredicate::PlayerChoseOption(opt)] => {
                    Ok(EngineConditionExpr::from_resolution(ResolutionCondition {
                        left: EngineValueExpr::StateTrackInt(Box::new(
                            spellwake_engine::toolbox::StateTrackKeySpec {
                                scope: spellwake_engine::toolbox::StateTrackScope::Player(
                                    Box::new(spellwake_engine::toolbox::PlayerSelector::Resolving(
                                        rp,
                                    )),
                                ),
                                name: format!("secret_chose_{opt}"),
                            },
                        )),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::literal(1),
                    }))
                }
                _ => unreachable!(),
            }
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if let Some((property, reference, negated, remaining)) =
                split_shares_stat_predicate(filter) =>
        {
            let mut rc = lower_shares_type_condition(subject, &reference, property, ctx)?;
            if negated {
                rc = negate_resolution_condition(rc);
            }
            let stat_cond = EngineConditionExpr::Compare {
                left: Box::new(rc.left),
                op: rc.comparison,
                right: Box::new(rc.right),
            };
            if remaining.is_empty() {
                Ok(stat_cond)
            } else {
                let rest_cond = lower_condition_expr(
                    &v2::ConditionExpr::SubjectMatches {
                        subject: subject.clone(),
                        filter: Box::new(remaining),
                    },
                    ctx,
                )?;
                Ok(EngineConditionExpr::And(vec![rest_cond, stat_cond]))
            }
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if let Some(binding) = ctx.in_loop_object
                && is_loop_object_anaphora(subject) =>
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(binding)),
                filter: Box::new(obj_filter),
            })
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if let Some(binding) = ctx.last_moved_binding
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)
                        if is_plain_prior_action_cards_filter(flt)
                ) =>
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(EngineConditionExpr::AllMatch {
                query: Box::new(ObjectQuery::Bound(binding)),
                filter: Box::new(obj_filter),
                require_non_empty: false,
            })
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if let Some(slot) = ctx.last_moved_binding
                && filter.flags != v2::FilterFlags::NOT_ON_BATTLEFIELD
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )
                && (!ctx.has_object_target
                    || filter.any_card
                    || matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard)
                    )) =>
        {
            let simplified = simplify_any_of_predicates(filter);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            Ok(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(slot)),
                filter: Box::new(obj_filter),
            })
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::All(sf) | v2::SubjectRef::Each(sf)
                    if sf.zones.is_empty()
                        || matches!(sf.zones.as_slice(), [v2::ZoneRef { zone: v2::ZoneKind::Battlefield, .. }])
            ) =>
        {
            let (v2::SubjectRef::All(sf) | v2::SubjectRef::Each(sf)) = subject.as_ref() else {
                unreachable!();
            };
            let mut sf_clean = sf.as_ref().clone();
            sf_clean.zones.clear();
            let subj_f = lower_object_filter(&sf_clean, ctx)?;
            let pred_f = lower_object_filter(filter, ctx)?;
            Ok(EngineConditionExpr::AllMatch {
                query: Box::new(ObjectQuery::zone(QueryZone::Battlefield, subj_f)),
                filter: Box::new(pred_f),
                require_non_empty: false,
            })
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Group(sf)
                    if sf.zones.is_empty()
                        || matches!(sf.zones.as_slice(), [v2::ZoneRef { zone: v2::ZoneKind::Battlefield, .. }])
            ) =>
        {
            let v2::SubjectRef::Group(sf) = subject.as_ref() else {
                unreachable!();
            };
            let mut sf_clean = sf.as_ref().clone();
            sf_clean.zones.clear();
            let subj_f = lower_object_filter(&sf_clean, ctx)?;
            let pred_f = lower_object_filter(filter, ctx)?;
            Ok(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::zone(QueryZone::Battlefield, subj_f)),
                filter: Box::new(pred_f),
            })
        }
        v2::ConditionExpr::PriorActionMatched { action, filter } => {
            if let Some(lowered) = try_lower_prior_action_condition_expr(*action, filter, ctx)? {
                return Ok(lowered);
            }
            let rc = lower_resolution_condition(cond, ctx)?;
            Ok(EngineConditionExpr::Compare {
                left: Box::new(rc.left),
                op: rc.comparison,
                right: Box::new(rc.right),
            })
        }
        v2::ConditionExpr::SharesTypeWith {
            subject,
            other,
            kind,
        } if let Some(binding) = ctx.last_moved_binding
            && matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::RevealedCard
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::ThoseCards
                )
            )
            && let Some(flag) = resolve_shares_other_flag(other, *kind, ctx, true) =>
        {
            Ok(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(binding)),
                filter: Box::new(EngineObjectFilter::any().with_flags(flag)),
            })
        }
        v2::ConditionExpr::HasKeyword { subject, keyword }
            if let Some(binding) = ctx.in_loop_object
                && is_loop_object_anaphora(subject) =>
        {
            let filter = lower_keyword_match_filter(*keyword)?;
            Ok(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(binding)),
                filter: Box::new(filter),
            })
        }
        v2::ConditionExpr::SubjectState { subject, state }
            if let Some(binding) = ctx.in_loop_object
                && is_loop_object_anaphora(subject) =>
        {
            let filter = lower_object_state_filter(*state)?;
            Ok(EngineConditionExpr::AnyMatch {
                query: Box::new(ObjectQuery::Bound(binding)),
                filter: Box::new(filter),
            })
        }
        v2::ConditionExpr::Compare { lhs, op, rhs } => {
            let rc = lower_compare_condition(lhs, *op, rhs, ctx)?;
            Ok(EngineConditionExpr::Compare {
                left: Box::new(rc.left),
                op: rc.comparison,
                right: Box::new(rc.right),
            })
        }
        v2::ConditionExpr::EventCheck(v2::EventCheckKind::DidntPutInZone(zone)) => {
            match ctx.last_zone_put {
                Some((z, crate::v2_lowering::ctx::ZonePutTracker::BoundBool(slot)))
                    if z == *zone =>
                {
                    Ok(EngineConditionExpr::Not(Box::new(
                        EngineConditionExpr::BoundBool(slot),
                    )))
                }
                Some((z, crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded))
                    if z == *zone =>
                {
                    Ok(EngineConditionExpr::Compare {
                        left: Box::new(EngineValueExpr::EventValue(
                            EventValueKind::LastActionSucceeded,
                        )),
                        op: Comparison::Equal,
                        right: Box::new(EngineValueExpr::literal(0)),
                    })
                }
                _ if ctx.last_moved_binding.is_some() => {
                    let mref = match zone {
                        v2::ZoneKind::Battlefield => MatchObjectRef::LastMovedToBattlefield,
                        v2::ZoneKind::Hand => MatchObjectRef::LastMovedToHand,
                        v2::ZoneKind::Graveyard => MatchObjectRef::LastMovedToGraveyard,
                        v2::ZoneKind::Exile => MatchObjectRef::LastMovedToExile,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:cond:event:didnt-put-in-zone",
                            ));
                        }
                    };
                    Ok(EngineConditionExpr::Compare {
                        left: Box::new(EngineValueExpr::object_matches(
                            mref,
                            EngineObjectFilter::any(),
                        )),
                        op: Comparison::Equal,
                        right: Box::new(EngineValueExpr::literal(0)),
                    })
                }
                _ => Err(LoweringError::Unsupported(
                    "v2:cond:event:didnt-put-in-zone",
                )),
            }
        }
        other => {
            let rc = lower_resolution_condition(other, ctx)?;
            Ok(EngineConditionExpr::Compare {
                left: Box::new(rc.left),
                op: rc.comparison,
                right: Box::new(rc.right),
            })
        }
    }
}

/// Lower a [`v2::ConditionExpr`] into a scalar [`ResolutionCondition`].
pub(crate) fn lower_resolution_condition(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match cond {
        v2::ConditionExpr::Compare { lhs, op, rhs } => lower_compare_condition(lhs, *op, rhs, ctx),
        v2::ConditionExpr::Not(inner) => {
            let mut rc = lower_resolution_condition(inner, ctx)?;
            rc = negate_resolution_condition(rc);
            Ok(rc)
        }
        v2::ConditionExpr::And(a, b) => {
            let ra = lower_resolution_condition(a, ctx)?;
            let rb = lower_resolution_condition(b, ctx)?;
            Ok(rc_and(ra, rb))
        }
        v2::ConditionExpr::Or(a, b) => {
            let ra = lower_resolution_condition(a, ctx)?;
            let rb = lower_resolution_condition(b, ctx)?;
            Ok(rc_or(ra, rb))
        }
        v2::ConditionExpr::Controls {
            player,
            filter,
            min_count,
        } => lower_controls_condition(*player, filter, *min_count, ctx),
        v2::ConditionExpr::ControlsSubject { player, subject } => {
            lower_controls_subject_condition(*player, subject, ctx)
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => lower_controls_more_than_condition(*player, *other, filter, ctx),
        v2::ConditionExpr::HasKeyword { subject, keyword } => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                let mut merged = subj_flt.clone();
                let extra_flags = if let Some(flag) = lower_keyword_kind_to_filter_flag(*keyword) {
                    flag
                } else {
                    if !merged.required_keywords.is_empty() && merged.keywords_match_any {
                        return Err(LoweringError::Unsupported("v2:cond:match-subject"));
                    }
                    if !merged.required_keywords.contains(keyword) {
                        merged.required_keywords.push(*keyword);
                    }
                    ObjectFilterFlags::EMPTY
                };
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(&merged, extra_flags, ctx)?,
                    min_count,
                ));
            }
            let filter = lower_keyword_match_filter(*keyword)?;
            lower_subject_matches_filter_rc(subject, filter, ctx)
        }
        v2::ConditionExpr::SubjectState { subject, state } => {
            lower_subject_state_condition(subject, *state, ctx)
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if filter.combat == Some(ast::CombatState::Attacking)
                && matches!(
                    filter.predicates.as_slice(),
                    [v2::FilterPredicate::AttackingTarget(inner)]
                        if matches!(
                            inner.as_ref(),
                            v2::SubjectRef::Group(inner_f)
                                if inner_f.combat == Some(ast::CombatState::Blocking)
                                    && inner_f.predicates.is_empty()
                        )
                ) =>
        {
            let mut normalized = filter.as_ref().clone();
            normalized.combat = Some(ast::CombatState::AttackingOrBlocking);
            normalized.predicates.clear();
            let obj_filter = lower_object_filter(&normalized, ctx)?;
            let mref = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(mref, obj_filter)))
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if filter.is_source
                && filter.any_permanent
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
                ) =>
        {
            // A damage source can be a spell on the stack.
            let mut damage_source = filter.clone();
            damage_source.any_permanent = false;
            let matcher = lower_object_filter(&damage_source, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                MatchObjectRef::TriggerSubject,
                matcher,
            )))
        }
        v2::ConditionExpr::SubjectMatches { subject, filter } => {
            if let Some((property, reference, negated, remaining)) =
                split_shares_stat_predicate(filter)
            {
                let mut stat_rc = lower_shares_type_condition(subject, &reference, property, ctx)?;
                if negated {
                    stat_rc = negate_resolution_condition(stat_rc);
                }
                if remaining.is_empty() {
                    return Ok(stat_rc);
                }
                let rest_rc = lower_resolution_condition(
                    &v2::ConditionExpr::SubjectMatches {
                        subject: subject.clone(),
                        filter: Box::new(remaining),
                    },
                    ctx,
                )?;
                return Ok(rc_and(rest_rc, stat_rc));
            }
            if let v2::SubjectRef::Player(player_ref) = subject.as_ref()
                && filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && filter.flags.is_empty()
                && let [v2::FilterPredicate::NameBeginsWithSameLetterAsExiled] =
                    filter.predicates.as_slice()
            {
                ctx.require_tabletop_honor_system()?;
                let rp = lower_world_resolving_player(*player_ref, ctx)?;
                return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(
                        rp,
                        ctx.last_moved_binding,
                    ),
                )));
            }
            if let v2::SubjectRef::Player(player_ref) = subject.as_ref()
                && filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && (filter.flags.is_empty() || filter.flags == v2::FilterFlags::AT_RANDOM)
                && let [v2::FilterPredicate::NotAttackedBySelfLastCombat] =
                    filter.predicates.as_slice()
            {
                let rp = lower_world_resolving_player(*player_ref, ctx)?;
                return Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::AttackedBySourceLastCombat(
                        rp,
                    )),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(RulesInteger::from(0)),
                });
            }
            if let v2::SubjectRef::Player(player_ref) = subject.as_ref()
                && filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && filter.flags.is_empty()
                && let [v2::FilterPredicate::PlayerDiscardedSharedCardType] =
                    filter.predicates.as_slice()
            {
                let rp = lower_world_resolving_player(*player_ref, ctx)?;
                return Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(
                        PlayerStatExpr::DiscardedSharedCardTypeWithController(rp),
                    ),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::literal(RulesInteger::from(1)),
                });
            }
            if let v2::SubjectRef::Player(player_ref) = subject.as_ref()
                && filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && filter.flags.is_empty()
                && let [v2::FilterPredicate::PlayerCoinOutcome { heads }] =
                    filter.predicates.as_slice()
            {
                return lower_player_check_condition(
                    *player_ref,
                    v2::PlayerConditionKind::CoinOutcome { heads: *heads },
                    ctx,
                );
            }
            if let v2::SubjectRef::Player(player_ref) = subject.as_ref()
                && filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && filter.flags.is_empty()
                && filter.predicates.len() == 1
                && let Some(metric) = {
                    let vote_anchor = if ctx.ward_payer_as_you {
                        ResolvingPlayer::UniqueRelatedPlayer
                    } else {
                        ResolvingPlayer::Controller
                    };
                    match &filter.predicates[0] {
                        v2::FilterPredicate::TappedLandForManaThisTurn => {
                            Some(spellwake_engine::program::TurnEventMetric::TappedLandForMana)
                        }
                        v2::FilterPredicate::VotedSameChoiceAsYou => Some(
                            spellwake_engine::program::TurnEventMetric::VotedRelativeToPlayer {
                                anchor: vote_anchor,
                                same_choice: true,
                            },
                        ),
                        v2::FilterPredicate::VotedDifferentChoiceFromYou => Some(
                            spellwake_engine::program::TurnEventMetric::VotedRelativeToPlayer {
                                anchor: vote_anchor,
                                same_choice: false,
                            },
                        ),
                        _ => None,
                    }
                }
            {
                let players = match player_ref {
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        if ctx.ward_payer_as_you {
                            AffectedPlayers::OpponentsOf(ResolvingPlayer::UniqueRelatedPlayer)
                        } else {
                            AffectedPlayers::EachOpponent
                        }
                    }
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                        AffectedPlayers::EachPlayer
                    }
                    other => AffectedPlayers::One(lower_world_resolving_player(*other, ctx)?),
                };
                return Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    spellwake_engine::program::TurnEventQuery::new(
                        metric,
                        players,
                        spellwake_engine::program::TurnEventAggregate::Sum,
                    ),
                ))));
            }
            if let v2::SubjectRef::Player(player_ref) = subject.as_ref()
                && filter.combat == Some(ast::CombatState::Attacking)
                && filter.controller.is_none()
                && filter.zones.is_empty()
            {
                let ctrl_rel = match player_ref {
                    v2::PlayerRef::You => Some(ast::ControllerRelation::You),
                    v2::PlayerRef::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
                    v2::PlayerRef::ActivePlayer => Some(ast::ControllerRelation::ActivePlayer),
                    v2::PlayerRef::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
                    v2::PlayerRef::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        Some(ast::ControllerRelation::Opponents)
                    }
                    _ => None,
                };
                if let Some(ctrl) = ctrl_rel {
                    let mut atk_flt = filter.as_ref().clone();
                    atk_flt.controller = Some(ctrl);
                    if atk_flt.any_types.is_empty() && atk_flt.all_types.is_empty() {
                        atk_flt.any_types = ast::CardTypeMask::CREATURE;
                    }
                    return Ok(rc_ge_one(lower_group_zone_count_expr(
                        &atk_flt,
                        ObjectFilterFlags::EMPTY,
                        ctx,
                    )?));
                }
            }
            if filter.flags == v2::FilterFlags::NOT_ON_BATTLEFIELD
                && is_resolved_self_subject(subject, ctx)
            {
                let mut probe = filter.as_ref().clone();
                probe.flags = v2::FilterFlags::EMPTY;
                if probe.is_empty() {
                    return Ok(rc_eq_zero(EngineValueExpr::SourceState(
                        SourceStateExpr::InZone(SourceZoneKind::Battlefield),
                    )));
                }
            }
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject)
                && let Some(merged) = try_intersect_v2_filters(subj_flt, filter)
            {
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(&merged, ObjectFilterFlags::EMPTY, ctx)?,
                    min_count,
                ));
            }
            if let v2::SubjectRef::All(subj_flt) | v2::SubjectRef::Each(subj_flt) = subject.as_ref()
                && let Some(negated) = try_negate_single_predicate_filter(subj_flt, filter)
            {
                return Ok(rc_eq_zero(lower_group_zone_count_expr(
                    &negated,
                    ObjectFilterFlags::EMPTY,
                    ctx,
                )?));
            }
            let simplified = simplify_any_of_predicates(filter);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            lower_subject_matches_filter_rc(subject, obj_filter, ctx)
        }
        v2::ConditionExpr::SubjectAttachedTo { subject, target } => {
            if is_resolved_self_subject(subject, ctx) {
                let obj_filter = lower_object_filter(target, ctx)?;
                return Ok(rc_ge_one(EngineValueExpr::object_matches(
                    MatchObjectRef::AttachedHost,
                    obj_filter,
                )));
            }
            let is_attached_host_target = (target.flags.contains(v2::FilterFlags::ENCHANTED)
                || target.flags.contains(v2::FilterFlags::EQUIPPED))
                && target.predicates.is_empty()
                && target.stat_bounds.is_empty()
                && target.controller.is_none()
                && target.owner.is_none()
                && target.zones.is_empty();
            if is_attached_host_target
                && let Some((flt, min_count)) = extract_group_or_counted_subject(subject)
            {
                let exclude_source = flt.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
                let mut cleaned = flt.clone();
                cleaned.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
                let ef = lower_object_filter(&cleaned, ctx)?;
                return Ok(rc_ge_u16(
                    EngineValueExpr::AttachedCount(AttachedCountKind::MatchingOnHost {
                        host: ValueObjectRef::AttachedHost,
                        filter: Box::new(ef),
                        exclude_source,
                    }),
                    min_count,
                ));
            }
            let host_flag = if is_bare_card_type_filter(target, ast::CardTypeMask::CREATURE) {
                ObjectFilterFlags::ATTACHED_TO_CREATURE
            } else if is_bare_card_type_filter(target, ast::CardTypeMask::LAND) {
                ObjectFilterFlags::ATTACHED_TO_LAND
            } else if is_bare_controlled_creature_filter(target) {
                ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE
            } else if is_bare_controlled_permanent_filter(target) {
                ObjectFilterFlags::ATTACHED_TO_CONTROLLED_PERMANENT
            } else {
                return Err(LoweringError::Unsupported("v2:cond:subject-attached-to"));
            };
            if let Some((flt, min_count)) = extract_group_or_counted_subject(subject) {
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(flt, host_flag, ctx)?,
                    min_count,
                ));
            }
            lower_subject_matches_filter_rc(
                subject,
                EngineObjectFilter::any().with_flags(host_flag),
                ctx,
            )
        }
        v2::ConditionExpr::AttachedCount {
            subject,
            filter,
            min_count,
        } => lower_attached_count_condition(subject, filter, *min_count, ctx),
        v2::ConditionExpr::SharesTypeWith {
            subject,
            other,
            kind,
        } => lower_shares_type_condition(subject, other, *kind, ctx),
        v2::ConditionExpr::HasGreaterStatThan {
            subject,
            other,
            stat,
        } => {
            let make_cmp =
                |s: ast::StatKind, ctx: &mut LowerCtx<'_>| -> LowerResult<ResolutionCondition> {
                    let lhs = lower_value_expr(
                        &v2::ValueExpr::ObjectStat {
                            subject: subject.clone(),
                            stat: s,
                        },
                        ctx,
                    )?;
                    let rhs = lower_value_expr(
                        &v2::ValueExpr::ObjectStat {
                            subject: other.clone(),
                            stat: s,
                        },
                        ctx,
                    )?;
                    Ok(ResolutionCondition {
                        left: lhs,
                        comparison: Comparison::Greater,
                        right: rhs,
                    })
                };
            match stat {
                Some(s) => make_cmp(*s, ctx),
                None => Ok(rc_or(
                    make_cmp(ast::StatKind::Power, ctx)?,
                    make_cmp(ast::StatKind::Toughness, ctx)?,
                )),
            }
        }
        v2::ConditionExpr::TargetsFilter { subject, filter } => {
            if ctx.has_object_target
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatSource
                        )
                )
            {
                let obj_filter = lower_object_filter(filter, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    MatchObjectRef::TargetObject,
                    obj_filter,
                )))
            } else if let Ok(subj) = lower_match_object_ref(subject, ctx) {
                let obj_filter = lower_object_filter(filter, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::ObjectTargets {
                            subject: subj,
                            filter: Some(Box::new(obj_filter)),
                        },
                        AffectedPlayers::One(ResolvingPlayer::Controller),
                        TurnEventAggregate::Sum,
                    ),
                ))))
            } else {
                Err(LoweringError::Unsupported("v2:cond:targets-filter"))
            }
        }
        v2::ConditionExpr::ManaCostContains { subject, symbol } => {
            let cost_flag = match symbol {
                v2::ManaSymbol::VariableX => ObjectFilterFlags::HAS_X_IN_COST,
                v2::ManaSymbol::AnyPhyrexian => ObjectFilterFlags::HAS_PHYREXIAN_IN_COST,
                _ => return Err(LoweringError::Unsupported("v2:cond:mana-cost-contains")),
            };
            if let Some((flt, min_count)) = extract_group_or_counted_subject(subject) {
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(flt, cost_flag, ctx)?,
                    min_count,
                ));
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(cost_flag),
            )))
        }
        v2::ConditionExpr::SubjectCombatWith { subject, other } => {
            if other.flags.contains(v2::FilterFlags::LKI_PAST_TENSE) {
                return Err(LoweringError::Unsupported("v2:cond:subject-combat-with"));
            }
            let combat_filter = if is_resolved_self_subject(subject, ctx) {
                CombatFilter::BlockingOrBlockedBySource
            } else if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                )
            ) || (ctx.attached_host_antecedent && is_loop_object_anaphora(subject))
            {
                CombatFilter::BlockingOrBlockedByAttachedHost
            } else if ctx.has_object_target && is_loop_object_anaphora(subject) {
                CombatFilter::BlockingOrBlockedByTarget
            } else if ctx.in_trigger
                && ctx.trigger_has_object_subject
                && is_loop_object_anaphora(subject)
            {
                CombatFilter::BlockingOrBlockedByTrigger
            } else {
                return Err(LoweringError::Unsupported("v2:cond:subject-combat-with"));
            };
            let ef = lower_object_filter(other, ctx)?.combat(combat_filter);
            Ok(rc_ge_one(EngineValueExpr::count_battlefield(ef)))
        }
        v2::ConditionExpr::InZone { subject, zone } => {
            if let Some((flt, min_count)) = extract_group_or_counted_subject(subject) {
                if !flt.zones.is_empty() {
                    return Err(LoweringError::Unsupported("v2:cond:in-zone-non-self"));
                }
                let mut cleaned = flt.clone();
                let mut exclude_target = false;
                if ctx.is_spell_body && cleaned.flags.contains(v2::FilterFlags::EXCLUDE_SELF) {
                    cleaned.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
                    exclude_target = true;
                }
                if zone.zone == v2::ZoneKind::Battlefield {
                    match zone.owner {
                        v2::ZoneOwner::Default
                        | v2::ZoneOwner::Any
                        | v2::ZoneOwner::All
                        | v2::ZoneOwner::EachPlayer => {}
                        v2::ZoneOwner::ItsOwner
                        | v2::ZoneOwner::TheirOwners
                        | v2::ZoneOwner::ItsController
                        | v2::ZoneOwner::TheirControllers
                        | v2::ZoneOwner::ThatCreatureOwner => {
                            return Err(LoweringError::Unsupported("v2:cond:in-zone-owner"));
                        }
                        other => {
                            let Some(req_ctrl) = zone_owner_to_bf_controller(other) else {
                                return Err(LoweringError::Unsupported("v2:cond:in-zone-owner"));
                            };
                            if let Some(existing) = cleaned.controller {
                                let compatible = existing == req_ctrl
                                    || (req_ctrl == ast::ControllerRelation::Opponent
                                        && existing == ast::ControllerRelation::Opponents);
                                if !compatible {
                                    return Err(LoweringError::Unsupported(
                                        "v2:cond:in-zone-owner",
                                    ));
                                }
                            } else {
                                cleaned.controller = Some(req_ctrl);
                            }
                        }
                    }
                    let prev_has_obj_target = ctx.has_object_target;
                    if exclude_target {
                        ctx.has_object_target = true;
                    }
                    let obj_filter_res = lower_object_filter(&cleaned, ctx);
                    ctx.has_object_target = prev_has_obj_target;
                    let mut obj_filter = obj_filter_res?;
                    if exclude_target {
                        obj_filter = obj_filter.with_flags(ObjectFilterFlags::OTHER_THAN_TARGET);
                    }
                    return Ok(rc_ge_u16(
                        EngineValueExpr::Count {
                            zone: ValueZone::Battlefield,
                            filter: Box::new(obj_filter),
                            controller_scope: None,
                        },
                        min_count,
                    ));
                }
                let linked_exile = zone.zone == v2::ZoneKind::Exile
                    && cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF);
                if !linked_exile
                    && matches!(
                        zone.owner,
                        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
                    )
                {
                    let opp_vz = opponent_zone_to_value_zone(zone.zone)
                        .ok_or(LoweringError::Unsupported("v2:value-zone:unsupported-zone"))?;
                    let obj_filter = lower_object_filter(&cleaned, ctx)?;
                    return Ok(rc_ge_u16(
                        EngineValueExpr::OpponentMaxCount {
                            zone: opp_vz,
                            filter: Box::new(obj_filter),
                        },
                        min_count,
                    ));
                }
                let vz = if linked_exile {
                    cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
                    ValueZone::LinkedExile
                } else {
                    lower_value_zone(*zone, ctx)?
                };
                let obj_filter = lower_object_filter(&cleaned, ctx)?;
                return Ok(rc_ge_u16(
                    EngineValueExpr::Count {
                        zone: vz,
                        filter: Box::new(obj_filter),
                        controller_scope: None,
                    },
                    min_count,
                ));
            }
            if zone.zone == v2::ZoneKind::Hand
                && zone.owner == v2::ZoneOwner::SelfOwnersOpponent
                && is_resolved_self_subject(subject, ctx)
            {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::InOwnersOpponentHand,
                )));
            }
            if !matches!(
                zone.owner,
                v2::ZoneOwner::Default
                    | v2::ZoneOwner::You
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::All
                    | v2::ZoneOwner::ItsOwner
            ) {
                return Err(LoweringError::Unsupported("v2:cond:in-zone-owner"));
            }
            let sz = lower_zone_kind_to_source_zone_kind(zone.zone)?;
            if is_resolved_self_subject(subject, ctx) {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::InZone(sz),
                )));
            }
            let subj = match subject.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThoseCards
                    | v2::AnaphoraRef::Them,
                ) if ctx.last_moved_binding.is_some() => MatchObjectRef::LastAffected,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThoseCards
                    | v2::AnaphoraRef::Them,
                ) if ctx.has_object_target => MatchObjectRef::TargetObject,
                _ => lower_match_object_ref(subject, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:cond:in-zone-non-self"))?,
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectInZone {
                        subject: subj,
                        zone: sz,
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionExpr::CastFromZone { subject, zone } => {
            if is_resolved_self_subject(subject, ctx) {
                let state = match zone.zone {
                    v2::ZoneKind::Graveyard => SourceStateExpr::CastFromGraveyard,
                    v2::ZoneKind::Exile => SourceStateExpr::CastFromExile,
                    v2::ZoneKind::Hand => SourceStateExpr::WasCast {
                        by_controller: false,
                        from_hand: true,
                    },
                    v2::ZoneKind::Library => {
                        return Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                            TurnEventQuery::new(
                                TurnEventMetric::ObjectEntryProvenance {
                                    subject: MatchObjectRef::AbilitySource,
                                    kind: EntryProvenanceKind::EnteredOrCastFrom(
                                        SourceZoneKind::Library,
                                    ),
                                },
                                AffectedPlayers::One(ResolvingPlayer::Controller),
                                TurnEventAggregate::Sum,
                            ),
                        ))));
                    }
                    _ => return Err(LoweringError::Unsupported("v2:cond:cast-from-zone")),
                };
                return Ok(rc_ge_one(EngineValueExpr::SourceState(state)));
            }
            let sz = lower_zone_kind_to_source_zone_kind(zone.zone)
                .map_err(|_| LoweringError::Unsupported("v2:cond:cast-from-zone"))?;
            let subj = match subject.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThoseCards
                    | v2::AnaphoraRef::ThoseTokens,
                ) if ctx.in_trigger && ctx.trigger_has_object_subject => {
                    MatchObjectRef::TriggerSubject
                }
                _ => lower_match_object_ref(subject, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:cond:cast-from-zone-subject"))?,
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectEntryProvenance {
                        subject: subj,
                        kind: EntryProvenanceKind::EnteredOrCastFrom(sz),
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionExpr::ZoneHasCount {
            filter,
            zone,
            min_count,
        } => {
            if let Some(arrivals) = try_lower_graveyard_arrivals_count(filter, *zone, ctx)? {
                return Ok(rc_ge_u16(arrivals, *min_count));
            }
            if let Some(died_count) = try_lower_died_this_turn_count(filter, Some(*zone), ctx)? {
                return Ok(rc_ge_u16(died_count, *min_count));
            }
            let mut cleaned = simplify_any_of_predicates(filter);
            cleaned.zones.clear();
            let linked_exile = zone.zone == v2::ZoneKind::Exile
                && cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF);
            if !linked_exile
                && matches!(
                    zone.owner,
                    v2::ZoneOwner::Opponent
                        | v2::ZoneOwner::Opponents
                        | v2::ZoneOwner::SingleOpponent
                        | v2::ZoneOwner::SinglePlayer
                )
            {
                let opp_vz = opponent_zone_to_value_zone(zone.zone)
                    .ok_or(LoweringError::Unsupported("v2:value-zone:unsupported-zone"))?;
                let obj_filter = lower_object_filter(&cleaned, ctx)?;
                let count_expr = if zone.owner == v2::ZoneOwner::SinglePlayer {
                    EngineValueExpr::AnyPlayerMaxCount {
                        zone: opp_vz,
                        filter: Box::new(obj_filter),
                    }
                } else {
                    EngineValueExpr::OpponentMaxCount {
                        zone: opp_vz,
                        filter: Box::new(obj_filter),
                    }
                };
                return Ok(rc_ge_u16(count_expr, *min_count));
            }
            let vz = if linked_exile {
                cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
                ValueZone::LinkedExile
            } else {
                lower_value_zone(*zone, ctx)?
            };
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::Count {
                    zone: vz,
                    filter: Box::new(obj_filter),
                    controller_scope: None,
                },
                *min_count,
            ))
        }
        v2::ConditionExpr::TopCardMatches { zone, filter } => {
            if !matches!(zone.zone, v2::ZoneKind::Library | v2::ZoneKind::Graveyard) {
                return Err(LoweringError::Unsupported("v2:cond:top-card-non-library"));
            }
            let rp = match zone.owner {
                v2::ZoneOwner::Default | v2::ZoneOwner::You => ResolvingPlayer::Controller,
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                    ResolvingPlayer::TargetPlayer
                }
                v2::ZoneOwner::DefendingPlayer => ResolvingPlayer::DefendingPlayer,
                v2::ZoneOwner::ThatPlayer => {
                    lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?
                }
                v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::TheirOwners
                | v2::ZoneOwner::ThatCreatureOwner => {
                    lower_world_resolving_player(v2::PlayerRef::ItsOwner, ctx)?
                }
                v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => {
                    lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)?
                }
                v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Opponents
                | v2::ZoneOwner::SingleOpponent
                | v2::ZoneOwner::EachPlayer
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::SinglePlayer
                | v2::ZoneOwner::All => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:top-card-ambiguous-owner",
                    ));
                }
                v2::ZoneOwner::EnchantedPlayer => ResolvingPlayer::EnchantedPlayer,
                v2::ZoneOwner::ChallengeDeck(_) => ResolvingPlayer::ChallengeDeck,
                v2::ZoneOwner::ThoseOpponents
                | v2::ZoneOwner::ThosePlayers
                | v2::ZoneOwner::TargetPlayers(_)
                | v2::ZoneOwner::TargetOpponents(_)
                | v2::ZoneOwner::UpToOneTargetOpponent
                | v2::ZoneOwner::PlayerToRight
                | v2::ZoneOwner::PlayerToLeft
                | v2::ZoneOwner::SelfOwnersOpponent
                | v2::ZoneOwner::HandContainingSelf => {
                    return Err(LoweringError::Unsupported("v2:stage4c:zone-owner"));
                }
            };
            let mut cleaned = filter.as_ref().clone();
            cleaned.zones.clear();
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            let top_ref = if zone.zone == v2::ZoneKind::Graveyard {
                MatchObjectRef::GraveyardTop(rp)
            } else {
                MatchObjectRef::LibraryTop(rp)
            };
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                top_ref, obj_filter,
            )))
        }
        v2::ConditionExpr::LibraryHasAtMost { count } => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::MinLibrarySize),
            comparison: Comparison::LessOrEqual,
            right: EngineValueExpr::literal(RulesInteger::from(i64::from(*count))),
        }),
        v2::ConditionExpr::DealtExcessDamageThisWay => {
            if ctx.last_damage_was_self || !ctx.in_trigger {
                Ok(rc_ge_one(EngineValueExpr::EventValue(
                    EventValueKind::ExcessDamageDealtThisResolution,
                )))
            } else if ctx.trigger_damage_event.is_some() {
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::DamageReceivedThisTurn {
                        subject: ValueObjectRef::TriggerSubject,
                        excess_only: true,
                    },
                )))
            } else {
                Err(LoweringError::Unsupported("v2:cond:dealt-excess-damage"))
            }
        }
        v2::ConditionExpr::ZoneMetric {
            zone,
            kind,
            min_count,
        } => match kind {
            v2::ZoneMetricKind::DistinctCardTypes => {
                if zone.zone == v2::ZoneKind::Graveyard
                    && let Some(expr) =
                        super::value::lower_graveyard_distinct_card_types(zone.owner, ctx)
                {
                    Ok(rc_ge_u16(expr, *min_count))
                } else {
                    Err(LoweringError::Unsupported("v2:cond:zone-metric-distinct"))
                }
            }
            v2::ZoneMetricKind::IsEmpty => {
                if matches!(
                    zone.owner,
                    v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
                ) {
                    let opp_vz = opponent_zone_to_value_zone(zone.zone)
                        .ok_or(LoweringError::Unsupported("v2:value-zone:unsupported-zone"))?;
                    return Ok(rc_eq_zero(EngineValueExpr::OpponentMinCount {
                        zone: opp_vz,
                        filter: Box::new(EngineObjectFilter::any()),
                    }));
                }
                let vz = lower_value_zone(*zone, ctx)?;
                Ok(rc_eq_zero(EngineValueExpr::Count {
                    zone: vz,
                    filter: Box::new(EngineObjectFilter::any()),
                    controller_scope: None,
                }))
            }
            v2::ZoneMetricKind::DistinctPermanentTypes => Err(LoweringError::Unsupported(
                "v2:cond:zone-metric-permanent-types",
            )),
        },
        v2::ConditionExpr::PlayerTurnEvent {
            player,
            event,
            filter,
            min_count,
        } => lower_player_turn_event_condition(*player, *event, filter.as_deref(), *min_count, ctx),
        v2::ConditionExpr::PlayerHasCounters {
            player,
            kind,
            min_count,
        } => {
            let ck = lower_counter_kind(kind)?;
            if *player == v2::PlayerRef::AnyPlayer {
                let ctrl = rc_ge_u16(
                    EngineValueExpr::CounterCount {
                        subject: controller_counter_subject(ck),
                        kind: Some(ck),
                    },
                    *min_count,
                );
                let opp = rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxCounter(ck)),
                    *min_count,
                );
                return Ok(rc_or(ctrl, opp));
            }
            if *player == v2::PlayerRef::AnyOpponent {
                return Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxCounter(ck)),
                    *min_count,
                ));
            }
            let subj = if *player == v2::PlayerRef::You {
                controller_counter_subject(ck)
            } else {
                CounterSubjectRef::PlayerCounter(lower_world_resolving_player(*player, ctx)?, ck)
            };
            Ok(rc_ge_u16(
                EngineValueExpr::CounterCount {
                    subject: subj,
                    kind: Some(ck),
                },
                *min_count,
            ))
        }
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter,
            controller,
            min_count,
        } => lower_permanent_entered_this_turn_condition(filter, *controller, *min_count, ctx),
        v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter } => {
            if matches!(
                player,
                v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOtherPlayer
                    | v2::PlayerRef::EachOtherOpponent
            ) {
                return Err(LoweringError::Unsupported("v2:cond:sacrificed-quantifier"));
            }
            let players = lower_world_affected_players(*player, ctx)?;
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::SacrificedMatchingThisTurn {
                    players,
                    filter: Box::new(obj_filter),
                },
            )))
        }
        v2::ConditionExpr::PriorActionMatched { action, filter } => match action {
            v2::PriorActionKind::ReturnedThisWay if filter.zones.len() == 1 => {
                let mut cleaned = filter.as_ref().clone();
                let z = cleaned.zones.remove(0);
                let match_ref = match z.zone {
                    v2::ZoneKind::Graveyard => {
                        if cleaned.owner.is_none() {
                            cleaned.owner = zone_owner_to_card_owner(z.owner);
                        }
                        MatchObjectRef::LastMovedToGraveyard
                    }
                    v2::ZoneKind::Exile => {
                        if cleaned.owner.is_none() {
                            cleaned.owner = zone_owner_to_card_owner(z.owner);
                        }
                        MatchObjectRef::LastMovedToExile
                    }
                    v2::ZoneKind::Hand => {
                        if cleaned.owner.is_none() {
                            cleaned.owner = zone_owner_to_card_owner(z.owner);
                        }
                        MatchObjectRef::LastMovedToHand
                    }
                    v2::ZoneKind::Battlefield => {
                        if cleaned.controller.is_none() {
                            cleaned.controller = zone_owner_to_bf_controller(z.owner);
                        }
                        MatchObjectRef::LastMovedToBattlefield
                    }
                    v2::ZoneKind::Library
                        if let Some(binding) = ctx.last_moved_binding
                            && ctx
                                .last_zone_put
                                .is_some_and(|(lz, _)| lz == v2::ZoneKind::Library) =>
                    {
                        if cleaned.owner.is_none() {
                            cleaned.owner = zone_owner_to_card_owner(z.owner);
                        }
                        let simplified = simplify_any_of_predicates(&cleaned);
                        let obj_filter = lower_object_filter(&simplified, ctx)?;
                        return Ok(rc_ge_one(EngineValueExpr::BoundCount {
                            binding,
                            filter: Some(Box::new(obj_filter)),
                        }));
                    }
                    _ => {
                        return Err(LoweringError::Unsupported("v2:cond:prior-action-matched"));
                    }
                };
                let simplified = simplify_any_of_predicates(&cleaned);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    match_ref, obj_filter,
                )))
            }
            v2::PriorActionKind::LookedAtScryingThisWay
                if let Some(binding) = ctx.last_moved_binding =>
            {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::BoundCount {
                    binding,
                    filter: Some(Box::new(obj_filter)),
                }))
            }
            v2::PriorActionKind::ExiledThisWay
            | v2::PriorActionKind::SacrificedThisWay
            | v2::PriorActionKind::DestroyedThisWay
            | v2::PriorActionKind::DiscardedThisWay
            | v2::PriorActionKind::RevealedThisWay
            | v2::PriorActionKind::ReturnedThisWay
            | v2::PriorActionKind::MilledThisWay
            | v2::PriorActionKind::DrawnThisWay
            | v2::PriorActionKind::SearchedThisWay
            | v2::PriorActionKind::CreatedThisWay
            | v2::PriorActionKind::ChosenThisWay
            | v2::PriorActionKind::ShuffledThisWay
            | v2::PriorActionKind::PutIntoHandThisWay => {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                let prior_binding = match action {
                    v2::PriorActionKind::RevealedThisWay => {
                        ctx.last_reveal_binding.or(ctx.last_moved_binding)
                    }
                    v2::PriorActionKind::MilledThisWay => {
                        ctx.bindings.last_milled_binding.or(ctx.last_moved_binding)
                    }
                    v2::PriorActionKind::DrawnThisWay => {
                        ctx.bindings.last_drawn_binding.or(ctx.last_moved_binding)
                    }
                    v2::PriorActionKind::DiscardedThisWay => ctx
                        .bindings
                        .last_discarded_binding
                        .or(ctx.last_moved_binding),
                    v2::PriorActionKind::ChosenThisWay => ctx
                        .bindings
                        .last_player_chosen_object_binding
                        .or(ctx.last_moved_binding),
                    _ => ctx.last_moved_binding,
                };
                if filter.zones.is_empty()
                    && !matches!(
                        action,
                        v2::PriorActionKind::CreatedThisWay | v2::PriorActionKind::SearchedThisWay
                    )
                    && let Some(binding) = prior_binding
                {
                    Ok(rc_ge_one(EngineValueExpr::BoundCount {
                        binding,
                        filter: Some(Box::new(obj_filter)),
                    }))
                } else {
                    Ok(rc_ge_one(EngineValueExpr::LastActionMatchingCount(
                        Box::new(obj_filter),
                    )))
                }
            }
            v2::PriorActionKind::TappedThisWay => {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                if filter.zones.is_empty()
                    && let Some(binding) = ctx.last_moved_binding
                {
                    Ok(rc_ge_one(EngineValueExpr::BoundCount {
                        binding,
                        filter: Some(Box::new(obj_filter)),
                    }))
                } else {
                    Ok(rc_ge_one(EngineValueExpr::object_matches(
                        MatchObjectRef::LastAffected,
                        obj_filter,
                    )))
                }
            }
            v2::PriorActionKind::DamagePreventedThisWay if filter.is_empty() => Ok(rc_ge_one(
                EngineValueExpr::EventValue(EventValueKind::DamagePreventedThisWay),
            )),
            v2::PriorActionKind::DealtDamageThisWay if filter.is_empty() => Ok(rc_ge_one(
                EngineValueExpr::EventValue(EventValueKind::DealtDamageThisWay {
                    combat_only: false,
                    player_only: false,
                    opponent_only: false,
                }),
            )),
            v2::PriorActionKind::DealtDamageThisWay if ctx.last_damage_was_self => {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?
                    .with_flags(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
                Ok(rc_ge_one(EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                    controller_scope: None,
                }))
            }
            v2::PriorActionKind::EnergyPaidThisWay if filter.is_empty() => Ok(rc_ge_one(
                EngineValueExpr::EventValue(EventValueKind::PaidEnergy),
            )),
            v2::PriorActionKind::CountersRemovedThisWay if filter.is_empty() => {
                if ctx.last_moved_binding.is_some() {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::LastActionSucceeded,
                    )))
                } else if ctx.last_counter_removed_cost
                    || (!ctx.is_spell_body && !ctx.in_trigger && ctx.self_antecedent)
                {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::PaidNamedCounters,
                    )))
                } else if matches!(
                    ctx.trigger_event_kind,
                    Some(crate::v2_lowering::ctx::TriggerEventKind::Counter)
                ) {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::TriggerEventCount,
                    )))
                } else {
                    Err(LoweringError::Unsupported("v2:cond:prior-action-matched"))
                }
            }
            v2::PriorActionKind::ExcessDamageThisWay
                if ctx.last_damage_was_self || !ctx.in_trigger =>
            {
                if filter.is_empty() {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::ExcessDamageDealtThisResolution,
                    )))
                } else {
                    let simplified = simplify_any_of_predicates(filter);
                    let obj_filter = lower_object_filter(&simplified, ctx)?;
                    Ok(rc_ge_one(EngineValueExpr::BoundCount {
                        binding: spellwake_engine::toolbox::BindingId::EXCESS_DAMAGE_RECIPIENTS,
                        filter: Some(Box::new(obj_filter)),
                    }))
                }
            }
            v2::PriorActionKind::NotChosenThisWay
                if let Some(binding) = ctx.last_unchosen_binding =>
            {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::BoundCount {
                    binding,
                    filter: Some(Box::new(obj_filter)),
                }))
            }
            v2::PriorActionKind::GoadedThisWay
            | v2::PriorActionKind::CounteredThisWay
            | v2::PriorActionKind::GainedControlThisWay
            | v2::PriorActionKind::PhasedOutThisWay => {
                if filter.is_empty() {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::LastActionSucceeded,
                    )))
                } else if filter.zones.is_empty() {
                    let simplified = simplify_any_of_predicates(filter);
                    let obj_filter = lower_object_filter(&simplified, ctx)?;
                    if let Some(binding) = ctx.last_moved_binding {
                        Ok(rc_ge_one(EngineValueExpr::BoundCount {
                            binding,
                            filter: Some(Box::new(obj_filter)),
                        }))
                    } else {
                        Ok(rc_ge_one(EngineValueExpr::object_matches(
                            MatchObjectRef::LastAffected,
                            obj_filter,
                        )))
                    }
                } else {
                    Err(LoweringError::Unsupported("v2:cond:prior-action-matched"))
                }
            }
            v2::PriorActionKind::CastThisWay | v2::PriorActionKind::PlayedOrCastThisWay => {
                if filter.is_empty() {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::LastActionSucceeded,
                    )))
                } else if filter.zones.is_empty() {
                    let simplified = simplify_any_of_predicates(filter);
                    let obj_filter = lower_object_filter(&simplified, ctx)?;
                    if let Some(binding) = ctx.last_moved_binding {
                        Ok(rc_ge_one(EngineValueExpr::BoundCount {
                            binding,
                            filter: Some(Box::new(obj_filter)),
                        }))
                    } else {
                        Ok(rc_ge_one(EngineValueExpr::LastActionMatchingCount(
                            Box::new(obj_filter),
                        )))
                    }
                } else {
                    Err(LoweringError::Unsupported("v2:cond:prior-action-matched"))
                }
            }
            v2::PriorActionKind::LifeGainedThisWay | v2::PriorActionKind::LifeLostThisWay
                if filter.is_empty() =>
            {
                if ctx.in_trigger
                    && matches!(
                        ctx.trigger_event_kind,
                        Some(crate::v2_lowering::ctx::TriggerEventKind::LifeChange)
                    )
                    && ctx.last_moved_binding.is_none()
                {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::TriggeringLifeChange,
                    )))
                } else {
                    Ok(rc_ge_one(EngineValueExpr::EventValue(
                        EventValueKind::LastActionCount,
                    )))
                }
            }
            v2::PriorActionKind::CountersRemovedThisWay
                if !filter.is_empty() && filter.zones.is_empty() =>
            {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                if let Some(binding) = ctx.last_moved_binding {
                    Ok(rc_ge_one(EngineValueExpr::BoundCount {
                        binding,
                        filter: Some(Box::new(obj_filter)),
                    }))
                } else {
                    Ok(rc_ge_one(EngineValueExpr::object_matches(
                        MatchObjectRef::LastAffected,
                        obj_filter,
                    )))
                }
            }
            v2::PriorActionKind::DealtDamageThisWay
                if !filter.is_empty() && filter.zones.is_empty() && !ctx.last_damage_was_self =>
            {
                let simplified = simplify_any_of_predicates(filter);
                let obj_filter = lower_object_filter(&simplified, ctx)?;
                if let Some(binding) = ctx.last_moved_binding {
                    Ok(rc_ge_one(EngineValueExpr::BoundCount {
                        binding,
                        filter: Some(Box::new(obj_filter)),
                    }))
                } else {
                    Ok(rc_ge_one(EngineValueExpr::object_matches(
                        MatchObjectRef::LastAffected,
                        obj_filter,
                    )))
                }
            }
            _ => Err(LoweringError::Unsupported("v2:cond:prior-action-matched")),
        },
        v2::ConditionExpr::ColoredManaSpent { color, min_count } => {
            let set = lower_color_set(*color);
            let mut iter = set.into_iter().map(|c| {
                rc_ge_u16(
                    EngineValueExpr::SourceState(SourceStateExpr::ManaTypeSpentToCast(
                        color_to_mana_type(c),
                    )),
                    u16::from(*min_count),
                )
            });
            let Some(first) = iter.next() else {
                return Err(LoweringError::Unsupported("v2:cond:empty-mana-spent"));
            };
            Ok(iter.fold(first, rc_or))
        }
        v2::ConditionExpr::Flag(flag) => lower_condition_flag(*flag, ctx),
        v2::ConditionExpr::PlayerCheck { player, kind } => {
            lower_player_check_condition(*player, *kind, ctx)
        }
        v2::ConditionExpr::SubjectCheck { subject, kind } => {
            lower_subject_check_condition(subject, kind, ctx)
        }
        v2::ConditionExpr::FilterCheck {
            filter,
            kind,
            value,
        } => lower_filter_check_condition(filter, *kind, *value, ctx),
        v2::ConditionExpr::EventCheck(kind) => lower_event_check_condition(kind, ctx),
        // --- Stage 4B Pillar 5 ---
        v2::ConditionExpr::ValueParity { expr, odd } => {
            const TWO: NonZeroU16 = match NonZeroU16::new(2) {
                Some(v) => v,
                None => unreachable!(),
            };
            let val = lower_value_expr(expr, ctx)?;
            let abs_val = EngineValueExpr::conditional(
                val.clone(),
                Comparison::GreaterOrEqual,
                EngineValueExpr::literal(0),
                val.clone(),
                EngineValueExpr::Sub(Box::new(EngineValueExpr::literal(0)), Box::new(val)),
            );
            let half_up = EngineValueExpr::div_const(abs_val.clone(), TWO, true);
            let half_down = EngineValueExpr::div_const(abs_val, TWO, false);
            Ok(ResolutionCondition {
                left: half_up,
                comparison: if *odd {
                    Comparison::NotEqual
                } else {
                    Comparison::Equal
                },
                right: half_down,
            })
        }
        v2::ConditionExpr::RingTemptedAtLeast { player, min_count } => {
            if *player == v2::PlayerRef::You && *min_count <= 4 {
                Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::RingLevel),
                    u16::from(*min_count),
                ))
            } else {
                Err(LoweringError::Unsupported("v2:cond:ring-tempted-at-least"))
            }
        }
        v2::ConditionExpr::CardsPutIntoGraveyardsThisTurn { filter, min_count } => {
            let mut cleaned = simplify_any_of_predicates(filter);
            let controller = match cleaned.zones.as_slice() {
                [] => None,
                [z] if z.zone == v2::ZoneKind::Graveyard => match z.owner {
                    v2::ZoneOwner::Default | v2::ZoneOwner::You => {
                        Some(ResolvingPlayer::Controller)
                    }
                    v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
                    v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
                        v2::PlayerRef::ThatPlayer,
                        ctx,
                    )?),
                    v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                        Some(ResolvingPlayer::TargetPlayer)
                    }
                    v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
                    v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:cond:cards-put-into-graveyards-this-turn",
                        ));
                    }
                },
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:cards-put-into-graveyards-this-turn",
                    ));
                }
            };
            cleaned.zones.clear();
            let ef = lower_object_filter(&cleaned, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter: Box::new(ef),
                    from_battlefield_only: false,
                    controller,
                }),
                *min_count,
            ))
        }
        v2::ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield {
            filter,
            zone,
            min_count,
        } => {
            if zone.zone != v2::ZoneKind::Graveyard {
                return Err(LoweringError::Unsupported(
                    "v2:cond:cards-put-into-gy-excl-bf",
                ));
            }
            let controller = match zone.owner {
                v2::ZoneOwner::Default | v2::ZoneOwner::You => Some(ResolvingPlayer::Controller),
                v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
                v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
                    v2::PlayerRef::ThatPlayer,
                    ctx,
                )?),
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                    Some(ResolvingPlayer::TargetPlayer)
                }
                v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
                v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:cards-put-into-gy-excl-bf",
                    ));
                }
            };
            let mut cleaned = simplify_any_of_predicates(filter);
            if !cleaned.zones.is_empty() && cleaned.zones.as_slice() != [*zone] {
                return Err(LoweringError::Unsupported(
                    "v2:cond:cards-put-into-gy-excl-bf",
                ));
            }
            cleaned.zones.clear();
            let ef = lower_object_filter(&cleaned, ctx)?;
            let all_arrivals =
                EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter: Box::new(ef),
                    from_battlefield_only: false,
                    controller,
                });
            let bf_arrivals =
                EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter: Box::new(ef),
                    from_battlefield_only: true,
                    controller,
                });
            Ok(rc_ge_u16(
                EngineValueExpr::Sub(Box::new(all_arrivals), Box::new(bf_arrivals)),
                *min_count,
            ))
        }
        v2::ConditionExpr::AttackedWithFilterThisTurn {
            player,
            filter,
            min_count,
        } => {
            if matches!(
                player,
                v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOtherPlayer
                    | v2::PlayerRef::EachOtherOpponent
            ) || (matches!(
                player,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::AnyPlayer
            ) && *min_count > 1)
            {
                return Err(LoweringError::Unsupported(
                    "v2:cond:attacked-with-filter-quantifier",
                ));
            }
            let players = lower_world_affected_players(*player, ctx)?;
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::AttackedMatchingThisTurn {
                    players,
                    filter: Box::new(obj_filter),
                }),
                *min_count,
            ))
        }
        v2::ConditionExpr::CardsLeftGraveyardThisTurn { player, min_count } => {
            if *player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:cards-left-gy-this-turn-other",
                ));
            }
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::CardsLeftGraveyardThisTurn),
                *min_count,
            ))
        }
        v2::ConditionExpr::SacrificedCountThisTurn {
            player,
            filter,
            min_count,
        } => {
            if matches!(
                player,
                v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOtherPlayer
                    | v2::PlayerRef::EachOtherOpponent
            ) || (matches!(
                player,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::AnyPlayer
            ) && *min_count > 1)
            {
                return Err(LoweringError::Unsupported("v2:cond:sacrificed-quantifier"));
            }
            let players = lower_world_affected_players(*player, ctx)?;
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::SacrificedMatchingThisTurn {
                    players,
                    filter: Box::new(obj_filter),
                }),
                *min_count,
            ))
        }
        v2::ConditionExpr::SubjectEntersThisWay(filter) => {
            let simplified = simplify_any_of_predicates(filter);
            let obj_filter = lower_object_filter(&simplified, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                MatchObjectRef::LastMovedToBattlefield,
                obj_filter,
            )))
        }
        v2::ConditionExpr::HasNegativePower(subject) => {
            let power = lower_value_expr(
                &v2::ValueExpr::ObjectStat {
                    subject: subject.clone(),
                    stat: ast::StatKind::Power,
                },
                ctx,
            )?;
            Ok(ResolutionCondition {
                left: power,
                comparison: Comparison::Less,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn { player, none } => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            let expr =
                EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentsDealtDamageThisTurn(rp));
            if *none {
                Ok(rc_eq_zero(expr))
            } else {
                Ok(rc_ge_one(expr))
            }
        }
        v2::ConditionExpr::DealtNoncombatDamageThisTurn(subj)
            if matches!(
                subj.as_ref(),
                v2::SubjectRef::Player(v2::PlayerRef::AnyOpponent)
            ) =>
        {
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentDealtDamageThisTurn {
                    noncombat_only: true,
                },
            )))
        }
        v2::ConditionExpr::CardsWithDifferentManaValues { action, min_count } => {
            let zone = match action {
                v2::PriorActionKind::ExiledThisWay => {
                    if let Some(binding) = ctx.last_moved_binding {
                        ValueZone::Bound(binding)
                    } else if ctx.link_exiles_to_source {
                        ValueZone::LinkedExile
                    } else {
                        return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                    }
                }
                v2::PriorActionKind::RevealedThisWay
                | v2::PriorActionKind::MilledThisWay
                | v2::PriorActionKind::DrawnThisWay
                | v2::PriorActionKind::DiscardedThisWay => {
                    if let Some(binding) = ctx.last_moved_binding {
                        ValueZone::Bound(binding)
                    } else {
                        ValueZone::LastMoved
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                }
            };
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::DistinctManaValuesMatching {
                    zone,
                    filter: Box::new(EngineObjectFilter::any()),
                }),
                u16::from(*min_count),
            ))
        }
        v2::ConditionExpr::MostCommonColorMatches { filter, tied_ok } => {
            let mut cleaned = filter.as_ref().clone();
            if cleaned.zones.len() == 1 && cleaned.zones[0].zone == v2::ZoneKind::Battlefield {
                let z = cleaned.zones.remove(0);
                if let Some(req_ctrl) = zone_owner_to_bf_controller(z.owner) {
                    if cleaned.controller.is_some() && cleaned.controller != Some(req_ctrl) {
                        return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                    }
                    cleaned.controller = Some(req_ctrl);
                } else if !matches!(
                    z.owner,
                    v2::ZoneOwner::Default
                        | v2::ZoneOwner::Any
                        | v2::ZoneOwner::All
                        | v2::ZoneOwner::EachPlayer
                ) {
                    return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                }
            }
            if !cleaned.zones.is_empty()
                || !cleaned.any_colors.is_empty()
                || !cleaned.forbidden_colors.is_empty()
                || cleaned.color_arity.is_some()
            {
                return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
            }
            let base_ef = lower_object_filter(&cleaned, ctx)?;
            let chosen_count = EngineValueExpr::count_battlefield(
                base_ef.with_flags(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR),
            );
            let colors = [
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ];
            if *tied_ok {
                colors
                    .into_iter()
                    .map(|c| ResolutionCondition {
                        left: chosen_count.clone(),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::count_battlefield(
                            base_ef.with_color(ObjectColorFilter::has(c)),
                        ),
                    })
                    .reduce(rc_and)
                    .ok_or(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
            } else {
                let sum_ge = colors
                    .into_iter()
                    .map(|c| {
                        EngineValueExpr::conditional(
                            EngineValueExpr::count_battlefield(
                                base_ef.with_color(ObjectColorFilter::has(c)),
                            ),
                            Comparison::GreaterOrEqual,
                            chosen_count.clone(),
                            EngineValueExpr::literal(1),
                            EngineValueExpr::literal(0),
                        )
                    })
                    .reduce(|a, b| EngineValueExpr::Add(Box::new(a), Box::new(b)))
                    .ok_or(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?;
                Ok(ResolutionCondition {
                    left: sum_ge,
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(1),
                })
            }
        }
        v2::ConditionExpr::BothFiltersAttackedThisCombat(f1, f2) => {
            if !f1.zones.is_empty() || !f2.zones.is_empty() {
                return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
            }
            let ef1 = lower_object_filter(f1, ctx)?.combat(CombatFilter::Attacking);
            let ef2 = lower_object_filter(f2, ctx)?.combat(CombatFilter::Attacking);
            let mut union_clauses = Vec::new();
            union_clauses.extend(ef1.iter_clauses().copied());
            union_clauses.extend(ef2.iter_clauses().copied());
            let Some(union_filter) = EngineObjectFilter::any_of(&union_clauses) else {
                return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
            };
            let has_both = rc_and(
                rc_ge_one(EngineValueExpr::count_battlefield(ef1)),
                rc_ge_one(EngineValueExpr::count_battlefield(ef2)),
            );
            Ok(rc_and(
                has_both,
                rc_ge_u16(EngineValueExpr::count_battlefield(union_filter), 2),
            ))
        }
        v2::ConditionExpr::AttackedWithExactlyOneOther {
            filter,
            this_combat: true,
        } => {
            if !filter.zones.is_empty() {
                return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
            }
            let mut f = filter.as_ref().clone();
            if f.controller.is_none() {
                f.controller = Some(ast::ControllerRelation::You);
            }
            let ef = lower_object_filter(&f, ctx)?.combat(CombatFilter::Attacking);
            Ok(ResolutionCondition {
                left: EngineValueExpr::count_battlefield(ef),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(1),
            })
        }
        v2::ConditionExpr::OwnsSubject(subj) => lower_subject_matches_filter_rc(
            subj,
            EngineObjectFilter::Clause(spellwake_engine::program::ObjectClause {
                owner: ControllerFilter::OwnerYou,
                ..spellwake_engine::program::ObjectClause::any()
            }),
            ctx,
        ),
        v2::ConditionExpr::SubjectHasAnotherActivatedAbility(subj) => {
            lower_subject_matches_filter_rc(
                subj,
                EngineObjectFilter::any()
                    .with_flags(ObjectFilterFlags::HAS_ANOTHER_ACTIVATED_ABILITY),
                ctx,
            )
        }
        v2::ConditionExpr::SubjectAttackingOrBlockingAlone(subj) => Ok(rc_or(
            lower_subject_matches_filter_rc(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::ATTACKING_ALONE),
                ctx,
            )?,
            lower_subject_matches_filter_rc(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::BLOCKING_ALONE),
                ctx,
            )?,
        )),
        v2::ConditionExpr::VoteOutcome {
            option_name,
            tied_wins,
        } => {
            let idx = ctx
                .lookup_vote_option_label(option_name)
                .ok_or(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?;
            let won = ResolutionCondition {
                left: EngineValueExpr::EventValue(EventValueKind::WinningVoteOption),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(i64::from(idx)),
            };
            if *tied_wins {
                let tied = ResolutionCondition {
                    left: EngineValueExpr::EventValue(EventValueKind::WinningVoteOption),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(RulesInteger::from(-1_i64)),
                };
                Ok(rc_or(won, tied))
            } else {
                Ok(won)
            }
        }
        v2::ConditionExpr::PlayerChoseOption {
            player,
            option_name,
        } => {
            if let Some(idx) = ctx.lookup_vote_option_label(option_name)
                && !matches!(
                    player,
                    v2::PlayerRef::EachPlayer
                        | v2::PlayerRef::EachOpponent
                        | v2::PlayerRef::EachOtherPlayer
                        | v2::PlayerRef::EachOtherOpponent
                        | v2::PlayerRef::AnyOpponent
                        | v2::PlayerRef::AnyPlayer
                )
            {
                Ok(ResolutionCondition {
                    left: EngineValueExpr::EventValue(EventValueKind::ChosenOptionIndex),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(i64::from(idx)),
                })
            } else if ctx.bindings.last_option_choice_binding.is_some()
                && let Some(chooser) = ctx.bindings.last_option_chooser
                && !matches!(
                    chooser,
                    v2::PlayerRef::EachPlayer
                        | v2::PlayerRef::EachOpponent
                        | v2::PlayerRef::EachOtherPlayer
                        | v2::PlayerRef::EachOtherOpponent
                        | v2::PlayerRef::AnyOpponent
                        | v2::PlayerRef::AnyPlayer
                )
                && (*player == chooser || matches!(player, v2::PlayerRef::ThatPlayer))
                && let Some(idx) = ctx.lookup_last_option_label(option_name)
            {
                Ok(ResolutionCondition {
                    left: EngineValueExpr::EventValue(EventValueKind::ChosenOptionIndex),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(i64::from(idx)),
                })
            } else if ctx.bindings.last_option_choice_binding.is_none()
                && *player == v2::PlayerRef::You
                && let Some(idx) = ctx.lookup_entry_choice_label(option_name)
            {
                Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::EntryOptionChosen(idx),
                )))
            } else {
                Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
            }
        }
        v2::ConditionExpr::PutObjectsIntoZoneThisWay {
            player: _,
            filter,
            dest,
            tapped,
            op,
            count,
        } => {
            let zone_slot = ctx.last_moved_to_zone(*dest);
            if !*tapped && filter.is_empty() {
                let left = match zone_slot {
                    Some(binding) => EngineValueExpr::BoundCount {
                        binding,
                        filter: None,
                    },
                    None => EngineValueExpr::EventValue(EventValueKind::LastActionCount),
                };
                Ok(ResolutionCondition {
                    left,
                    comparison: lower_compare_op(*op),
                    right: EngineValueExpr::literal(i64::from(*count)),
                })
            } else if filter.zones.is_empty()
                && matches!(
                    dest,
                    v2::ZoneKind::Battlefield
                        | v2::ZoneKind::Hand
                        | v2::ZoneKind::Graveyard
                        | v2::ZoneKind::Exile
                )
            {
                let simplified = simplify_any_of_predicates(filter);
                let mut ef = lower_object_filter(&simplified, ctx)?;
                if *tapped {
                    if *dest != v2::ZoneKind::Battlefield {
                        return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                    }
                    ef = ef.tapped();
                }
                let left = match zone_slot {
                    Some(binding) => EngineValueExpr::BoundCount {
                        binding,
                        filter: Some(Box::new(ef)),
                    },
                    None => EngineValueExpr::LastActionMatchingCount(Box::new(ef)),
                };
                Ok(ResolutionCondition {
                    left,
                    comparison: lower_compare_op(*op),
                    right: EngineValueExpr::literal(i64::from(*count)),
                })
            } else {
                Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
            }
        }
        v2::ConditionExpr::CounterPutOnPermanentThisTurn { kind, subject }
            if !matches!(kind, v2::CounterKind::Any)
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                        if f.any_permanent
                            && matches!(f.controller, Some(ast::ControllerRelation::You))
                            && f.all_types.is_empty()
                            && f.any_types.is_empty()
                            && f.forbidden_types.is_empty()
                            && f.subtypes.is_empty()
                            && f.predicates.is_empty()
                ) =>
        {
            let ck = lower_counter_kind(kind)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    ResolvingPlayer::Controller,
                    spellwake_engine::program::TrackedPlayerStat::AnyCounterPutOnControlledPermanentThisTurn(ck),
                ),
            )))
        }
        v2::ConditionExpr::CounterPutOnPermanentThisTurn { kind, subject } => {
            let ck = if matches!(kind, v2::CounterKind::Any) {
                None
            } else {
                Some(lower_counter_kind(kind)?)
            };
            let hist = spellwake_engine::program::ObjectTurnHistory::CountersPutThisTurn {
                kind: ck,
                exact_once: false,
                by_controller: false,
            };
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                if !subj_flt.zones.is_empty() {
                    return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                }
                let ef = lower_object_filter(subj_flt, ctx)?.with_turn_history(hist);
                Ok(rc_ge_u16(EngineValueExpr::count_battlefield(ef), min_count))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().with_turn_history(hist),
                )))
            }
        }
        v2::ConditionExpr::DealtNoncombatDamageThisTurn(subj) => {
            if let v2::SubjectRef::Player(p) = subj.as_ref()
                && let Ok(rp) = lower_world_resolving_player(*p, ctx)
            {
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::TrackedStat(
                        rp,
                        spellwake_engine::program::TrackedPlayerStat::DealtNoncombatDamageThisTurn,
                    ),
                )))
            } else if let Ok(obj_ref) = lower_match_object_ref(subj, ctx) {
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    obj_ref,
                    EngineObjectFilter::any().with_turn_history(
                        spellwake_engine::program::ObjectTurnHistory::DealtDamageBy {
                            card_types: spellwake_engine::program::CardTypeMask::EMPTY,
                            subtype: None,
                            controlled_by_you: false,
                            combat_filter: Some(false),
                        },
                    ),
                )))
            } else {
                Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
            }
        }
        v2::ConditionExpr::UnlockedDoorsAtLeast {
            player,
            min_count,
            different_names: false,
        } => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?;
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::UnlockedDoors,
                )),
                u16::from(*min_count),
            ))
        }
        v2::ConditionExpr::UnlockedDoorsAtLeast {
            player,
            min_count,
            different_names: true,
        } => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?;
            let room_filter = EngineObjectFilter::Clause(spellwake_engine::program::ObjectClause {
                subtypes: spellwake_engine::program::SubtypeFilter::Enchantment(
                    spellwake_engine::program::EnchantmentSubtype::Room,
                ),
                ..spellwake_engine::program::ObjectClause::default()
            });
            let query = ObjectQuery::zone(
                QueryZone::BattlefieldControlledBy(Box::new(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                )),
                room_filter,
            );
            Ok(rc_ge_u16(
                EngineValueExpr::QueryAggregate {
                    query: Box::new(query),
                    op: spellwake_engine::program::QueryAggregateOp::DistinctNames,
                },
                u16::from(*min_count),
            ))
        }
        v2::ConditionExpr::DidntDiscardCountThisWay {
            player: v2::PlayerRef::You,
            filter,
            op,
            count,
        } if filter.is_empty() => Ok(ResolutionCondition {
            left: EngineValueExpr::EventValue(EventValueKind::LastActionCount),
            comparison: negate_comparison(lower_compare_op(*op)),
            right: EngineValueExpr::literal(i64::from(*count)),
        }),
        v2::ConditionExpr::DidntDiscardCountThisWay { .. } => {
            Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
        }
        v2::ConditionExpr::PutCountersCountThisWay {
            player: v2::PlayerRef::You,
            kind,
            filter,
            op,
            count,
        } => {
            let engine_kind = match kind {
                Some(ck) => Some(super::atoms::lower_counter_kind(ck)?),
                None => None,
            };
            let engine_filter = if filter.is_empty() {
                None
            } else {
                Some(Box::new(lower_object_filter(filter, ctx)?))
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::LastCountersPlaced {
                    kind: engine_kind,
                    filter: engine_filter,
                },
                comparison: lower_compare_op(*op),
                right: EngineValueExpr::literal(i64::from(*count)),
            })
        }
        v2::ConditionExpr::PutCountersCountThisWay { .. } => {
            Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
        }
        v2::ConditionExpr::PutCountersOnObjectsThisWay {
            player: v2::PlayerRef::You,
            kind: None,
            filter,
            op,
            count,
        } if filter.is_empty() => Ok(ResolutionCondition {
            left: EngineValueExpr::EventValue(EventValueKind::LastActionCount),
            comparison: lower_compare_op(*op),
            right: EngineValueExpr::literal(i64::from(*count)),
        }),
        v2::ConditionExpr::PutCountersOnObjectsThisWay {
            player: v2::PlayerRef::You,
            kind: Some(_),
            filter,
            op,
            count,
        } if let Some(slot) = ctx.last_moved_binding => {
            let ef = if filter.is_empty() {
                None
            } else {
                Some(Box::new(lower_object_filter(filter, ctx)?))
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::BoundCount {
                    binding: slot,
                    filter: ef,
                },
                comparison: lower_compare_op(*op),
                right: EngineValueExpr::literal(i64::from(*count)),
            })
        }
        v2::ConditionExpr::PutCountersOnObjectsThisWay { .. } => {
            Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
        }
        v2::ConditionExpr::ValueIsPrime(expr) => {
            let val = lower_value_expr(expr, ctx)?;
            Ok(ResolutionCondition {
                left: val,
                comparison: Comparison::IsPrime,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionExpr::SourcesDealtDamageThisTurn {
            controller,
            min_count,
        } => {
            let (rp, source_controlled_by_player) = match controller {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    (ResolvingPlayer::Controller, false)
                }
                other => (
                    lower_world_resolving_player(*other, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?,
                    true,
                ),
            };
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::TurnDamageSourceCount {
                        source_types: spellwake_engine::program::CardTypeMask::EMPTY,
                        source_controlled_by_player,
                        recipient_is_player: false,
                        combat_only: false,
                    },
                )),
                *min_count,
            ))
        }
        v2::ConditionExpr::DealtDamageByFilterCountThisTurn { filter, min_count }
            if filter.forbidden_types.is_empty()
                && filter.required_supertypes.is_empty()
                && filter.forbidden_supertypes.is_empty()
                && filter.subtypes.is_empty()
                && filter.forbidden_subtypes.is_empty()
                && filter.any_colors.is_empty()
                && filter.forbidden_colors.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.flags.is_empty()
                && filter.predicates.is_empty()
                && filter.stat_bounds.is_empty() =>
        {
            let mut source_types = spellwake_engine::program::CardTypeMask::EMPTY;
            for ct in super::atoms::lower_card_type_set(filter.any_types) {
                source_types = source_types.with(ct);
            }
            for ct in super::atoms::lower_card_type_set(filter.all_types) {
                source_types = source_types.with(ct);
            }
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    ResolvingPlayer::Controller,
                    spellwake_engine::program::TrackedPlayerStat::TurnDamageSourceCount {
                        source_types,
                        source_controlled_by_player: false,
                        recipient_is_player: true,
                        combat_only: false,
                    },
                )),
                *min_count,
            ))
        }
        v2::ConditionExpr::CastAnotherSpellNamedThisGame(name)
            if name.eq_ignore_ascii_case(ctx.face_name) =>
        {
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    ResolvingPlayer::Controller,
                    spellwake_engine::program::TrackedPlayerStat::SpellsCastWithSourceNameThisGame,
                )),
                2,
            ))
        }
        v2::ConditionExpr::TwoCardsSharedPropertyMilled {
            property,
            nonland_only,
        } => {
            let prop = match property {
                v2::SharedProperty::Color => spellwake_engine::program::SharedObjectProperty::Color,
                v2::SharedProperty::CardType => {
                    spellwake_engine::program::SharedObjectProperty::CardType
                }
                v2::SharedProperty::PermanentType => {
                    spellwake_engine::program::SharedObjectProperty::PermanentType
                }
                v2::SharedProperty::CreatureType => {
                    spellwake_engine::program::SharedObjectProperty::CreatureType
                }
                v2::SharedProperty::LandType => {
                    spellwake_engine::program::SharedObjectProperty::LandType
                }
                v2::SharedProperty::Name => spellwake_engine::program::SharedObjectProperty::Name,
                v2::SharedProperty::ManaValue => {
                    spellwake_engine::program::SharedObjectProperty::ManaValue
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                }
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::LastActionPairShares {
                        property: prop,
                        nonland_only: *nonland_only,
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionExpr::CompletedNamedDungeon(dungeon) => {
            let engine_dungeon = match dungeon {
                v2::DungeonName::LostMineOfPhandelver => {
                    spellwake_engine::characteristics::DungeonId::LostMineOfPhandelver
                }
                v2::DungeonName::DungeonOfTheMadMage => {
                    spellwake_engine::characteristics::DungeonId::DungeonOfTheMadMage
                }
                v2::DungeonName::TombOfAnnihilation => {
                    spellwake_engine::characteristics::DungeonId::TombOfAnnihilation
                }
                v2::DungeonName::Undercity => {
                    spellwake_engine::characteristics::DungeonId::Undercity
                }
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::CompletedNamedDungeon(engine_dungeon),
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionExpr::CounterRemovedThisTurn { kind, subject } => {
            let ck = match kind {
                None | Some(v2::CounterKind::Any) => None,
                Some(other) => Some(super::atoms::lower_counter_kind(other)?),
            };
            let (players, obj_filter) = match subject.as_ref() {
                v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) => {
                    let players = match flt.controller {
                        None => AffectedPlayers::EachPlayer,
                        Some(ast::ControllerRelation::You) => {
                            AffectedPlayers::One(ResolvingPlayer::Controller)
                        }
                        Some(ast::ControllerRelation::Opponent) => AffectedPlayers::EachOpponent,
                        Some(_) => {
                            return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                        }
                    };
                    let mut cleaned = flt.clone();
                    cleaned.controller = None;
                    let ef = if cleaned.is_empty() {
                        None
                    } else {
                        Some(Box::new(lower_object_filter(&cleaned, ctx)?))
                    };
                    (players, ef)
                }
                _ => return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5")),
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::CountersRemoved {
                        kind: ck,
                        filter: obj_filter,
                    },
                    players,
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionExpr::SacrificedFilterToActivate(_) => {
            Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Global,
                    name: "last_activated_ability_permanents_sacrificed".to_owned(),
                },
            ))))
        }
        v2::ConditionExpr::EitherColorOtherIsnt => {
            // True when either of the two targeted creatures is a color the other isn't
            // (or fewer than two targets are still legal). Used in `Unless` (Dead Ringers),
            // which negates the condition so both targets are destroyed iff both are legal
            // and share the exact same color set.
            let exact_same_colors = EngineObjectFilter::any().with_relation_predicate(
                spellwake_engine::program::ObjectRelationPredicate {
                    property: spellwake_engine::program::SharedObjectProperty::ExactColorSet,
                    reference: spellwake_engine::program::RelationReference::Target,
                    negated: false,
                    match_all: true,
                },
            );
            Ok(ResolutionCondition {
                left: EngineValueExpr::QueryCount(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::filtered(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        exact_same_colors,
                    ),
                )),
                comparison: Comparison::Less,
                right: EngineValueExpr::literal(2),
            })
        }
        v2::ConditionExpr::PlayerPaysCost {
            player: v2::PlayerRef::You,
            cost,
            scale: None,
        } if matches!(cost.as_ref(), v2::Cost::Sacrifice { count, .. } if super::value::lower_value_const(count).is_some_and(|n| n > 0)) =>
        {
            let v2::Cost::Sacrifice { count, filter } = cost.as_ref() else {
                unreachable!()
            };
            let n = super::value::lower_value_const(count).expect("guarded above");
            let ef = lower_object_filter(filter, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::LastActionMatchingCount(Box::new(ef)),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(i64::from(n)),
            })
        }
        v2::ConditionExpr::PlayerPaysCost { .. }
        | v2::ConditionExpr::DeckNoCardExceedsDuplicateManaSymbol(_)
        | v2::ConditionExpr::DieRollExtremeResult { .. }
        | v2::ConditionExpr::DealtDamageByFilterCountThisTurn { .. }
        | v2::ConditionExpr::AttackedWithExactlyOneOther { .. }
        | v2::ConditionExpr::PlayerPutCardIntoZoneThisWay { .. }
        | v2::ConditionExpr::CastAnotherSpellNamedThisGame(_) => {
            Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
        }
        v2::ConditionExpr::FirstLandPlayedFilterThisTurn(filter) => {
            if super::value::is_plain_land_filter(filter) {
                let expected = if ctx.in_trigger { 1 } else { 0 };
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayedLandThisTurn),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(expected),
                })
            } else {
                Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"))
            }
        }
        v2::ConditionExpr::CastSpellOrPutPermanentLastTurn { player, .. } => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::CastSpellOrPutPermanentLastTurn,
                ),
            )))
        }
        v2::ConditionExpr::DealtDamageByAnyOf {
            target,
            source,
            combat_only,
        } => {
            let sf = lower_object_filter(source, ctx)?;
            match target.as_ref() {
                v2::SubjectRef::Player(p) => {
                    let players = match p {
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            AffectedPlayers::EachOpponent
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            AffectedPlayers::EachPlayer
                        }
                        other => AffectedPlayers::One(
                            lower_world_resolving_player(*other, ctx).map_err(|_| {
                                LoweringError::Unsupported("v2:cond:unsupported-pillar5")
                            })?,
                        ),
                    };
                    Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                        TurnEventQuery::new(
                            TurnEventMetric::DamageDealtToPlayer {
                                combat_only: *combat_only,
                                noncombat_only: false,
                                source_filter: Some(Box::new(sf)),
                                any_recipient: false,
                            },
                            players,
                            TurnEventAggregate::Sum,
                        ),
                    ))))
                }
                other => {
                    let vr = lower_value_object_ref(other, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?;
                    Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                        TurnEventQuery::new(
                            TurnEventMetric::DamageDealtToObject {
                                subject: vr,
                                combat_only: *combat_only,
                                noncombat_only: false,
                                source_filter: Some(Box::new(sf)),
                            },
                            AffectedPlayers::One(ResolvingPlayer::Controller),
                            TurnEventAggregate::Sum,
                        ),
                    ))))
                }
            }
        }
        v2::ConditionExpr::PermanentDestroyedByControllerThisTurn { by, .. } => {
            let players = match by {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    AffectedPlayers::EachOpponent
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                other => AffectedPlayers::One(
                    lower_world_resolving_player(*other, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:cond:unsupported-pillar5"))?,
                ),
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::DestroyedByControllerThisTurn,
                    players,
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionExpr::ReturnedToHandFromBattlefieldThisTurn { hand_owner, .. } => {
            let rp = match hand_owner {
                v2::ZoneOwner::You | v2::ZoneOwner::Default => ResolvingPlayer::Controller,
                _ => {
                    return Err(LoweringError::Unsupported("v2:cond:unsupported-pillar5"));
                }
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::ReturnedToHandFromBattlefieldThisTurn,
                ),
            )))
        }
        v2::ConditionExpr::EnteredUnderYourControlLastTurn(_) => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::EnteredUnderControlLastTurn,
            )),
        )),
        v2::ConditionExpr::PlayerWasDealtCombatDamageThisTurn {
            player: v2::PlayerRef::AnyOpponent,
            min_damage: 1,
        } => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::OpponentsDealtCombatDamageThisTurn,
        ))),
        v2::ConditionExpr::PlayerWasDealtCombatDamageThisTurn { player, min_damage } => {
            let players = match player {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    AffectedPlayers::EachOpponent
                }
                other => AffectedPlayers::One(
                    lower_world_resolving_player(*other, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?,
                ),
            };
            Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::DamageDealtToPlayer {
                        combat_only: true,
                        noncombat_only: false,
                        source_filter: None,
                        any_recipient: false,
                    },
                    players,
                    TurnEventAggregate::Max,
                ))),
                *min_damage,
            ))
        }
        v2::ConditionExpr::SubjectRegeneratedThisTurn(subj) => {
            let obj = lower_match_object_ref(subj, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                obj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::RegeneratedThisTurn,
                ),
            )))
        }
        v2::ConditionExpr::SubjectHasMinColoredManaSymbols { subject, min_count } => {
            let vr = lower_value_object_ref(subject, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            Ok(rc_ge_u16(
                EngineValueExpr::ObjectStat {
                    subject: vr,
                    stat: ObjectStatKind::ColoredManaSymbols,
                },
                u16::from(*min_count),
            ))
        }
        v2::ConditionExpr::SubjectAndOthersAttackedThisCombat {
            subject,
            min_others,
        } => {
            let subj = lower_match_object_ref(subject, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            let attacked_self = rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::ATTACKED_THIS_COMBAT),
            ));
            let others = EngineObjectFilter::creature()
                .with_flags(ObjectFilterFlags::ATTACKED_THIS_COMBAT)
                .other_than_ability_source();
            Ok(rc_and(
                attacked_self,
                rc_ge_u16(
                    EngineValueExpr::count_battlefield(others),
                    u16::from(*min_others),
                ),
            ))
        }
        v2::ConditionExpr::AnySubjectStatEqualsChosenNumber {
            subjects,
            power,
            toughness,
        } => {
            let vr = match subjects.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::Them,
                ) if ctx.in_trigger && ctx.trigger_has_object_subject => {
                    ValueObjectRef::TriggerSubject
                }
                _ => match lower_value_object_ref(subjects, ctx) {
                    Ok(v) => v,
                    Err(_) => return Err(LoweringError::Unsupported("v2:stage4c:cond")),
                },
            };
            let chosen = EngineValueExpr::EventValue(EventValueKind::ChosenNumber);
            match (*power, *toughness) {
                (true, false) => Ok(ResolutionCondition {
                    left: EngineValueExpr::ObjectStat {
                        subject: vr,
                        stat: ObjectStatKind::Power,
                    },
                    comparison: Comparison::Equal,
                    right: chosen,
                }),
                (false, true) => Ok(ResolutionCondition {
                    left: EngineValueExpr::ObjectStat {
                        subject: vr,
                        stat: ObjectStatKind::Toughness,
                    },
                    comparison: Comparison::Equal,
                    right: chosen,
                }),
                (true, true) => Ok(rc_or(
                    ResolutionCondition {
                        left: EngineValueExpr::ObjectStat {
                            subject: vr,
                            stat: ObjectStatKind::Power,
                        },
                        comparison: Comparison::Equal,
                        right: chosen.clone(),
                    },
                    ResolutionCondition {
                        left: EngineValueExpr::ObjectStat {
                            subject: vr,
                            stat: ObjectStatKind::Toughness,
                        },
                        comparison: Comparison::Equal,
                        right: chosen,
                    },
                )),
                (false, false) => Err(LoweringError::Unsupported("v2:stage4c:cond")),
            }
        }
        v2::ConditionExpr::EachOpponentChoseOption(opt) => {
            Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Global,
                    name: format!("secret_all_opponents_chose_{opt}"),
                },
            ))))
        }
        v2::ConditionExpr::LibraryContainsExactChosenCount { player, filter } => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            let ef = super::filter::lower_object_filter(filter, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::QueryCount(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::zone(
                        spellwake_engine::toolbox::QueryZone::Library(Box::new(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                        )),
                        ef,
                    ),
                )),
                comparison: Comparison::Equal,
                right: EngineValueExpr::EventValue(EventValueKind::ChosenNumber),
            })
        }
        v2::ConditionExpr::RevealedExactChosenCount { player: _, filter } => {
            let Some(slot) = ctx.last_moved_binding else {
                return Err(LoweringError::Unsupported("v2:stage4c:cond"));
            };
            let ef = super::filter::lower_object_filter(filter, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::BoundCount {
                    binding: slot,
                    filter: Some(Box::new(ef)),
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::EventValue(EventValueKind::ChosenNumber),
            })
        }
        v2::ConditionExpr::RolledExactValueCount {
            value, exact_count, ..
        } => Ok(ResolutionCondition {
            left: EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Global,
                    name: format!("last_roll_value_{value}"),
                },
            )),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(RulesInteger::from(i64::from(*exact_count))),
        }),
        v2::ConditionExpr::PlayerRemovedLoyaltyCountersToActivate { min_count, .. } => {
            Ok(rc_ge_u16(
                EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Global,
                        name: "last_loyalty_removed".to_owned(),
                    },
                )),
                *min_count,
            ))
        }
        v2::ConditionExpr::SubjectExploited(_, _) => Ok(rc_ge_one(EngineValueExpr::StateTrackInt(
            Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::TriggerSubject,
                )),
                name: "exploited".to_owned(),
            }),
        ))),
        v2::ConditionExpr::SubjectUnattachedFrom(flt) => {
            if let [sub] = flt.subtypes.as_slice()
                && let Some(ct) = ctx.lookup_creature_type(sub)
            {
                Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                            spellwake_engine::toolbox::ObjectQuery::Source,
                        )),
                        name: format!("unattached_from_subtype_{ct:?}"),
                    },
                ))))
            } else {
                Err(LoweringError::Unsupported("v2:stage4c:cond"))
            }
        }
        v2::ConditionExpr::EntersAsFilter(flt) => {
            let ef = lower_object_filter(flt, ctx)?;
            let count_expr = if let Some(binding) = ctx.last_moved_binding {
                EngineValueExpr::BoundCount {
                    binding,
                    filter: Some(Box::new(ef)),
                }
            } else {
                EngineValueExpr::LastActionMatchingCount(Box::new(ef))
            };
            Ok(rc_ge_one(count_expr))
        }
        v2::ConditionExpr::BlockingComposition {
            target,
            required,
            forbidden,
        } if matches!(
            target.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::It)
        ) =>
        {
            let req_ef = lower_object_filter(required, ctx)?
                .combat(spellwake_engine::program::CombatFilter::BlockingTrigger);
            let forb_ef = lower_object_filter(forbidden, ctx)?
                .combat(spellwake_engine::program::CombatFilter::BlockingTrigger);
            Ok(rc_and(
                rc_ge_one(EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(req_ef),
                    controller_scope: None,
                }),
                ResolutionCondition {
                    left: EngineValueExpr::Count {
                        zone: ValueZone::Battlefield,
                        filter: Box::new(forb_ef),
                        controller_scope: None,
                    },
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(0),
                },
            ))
        }
        v2::ConditionExpr::SourcesDealtNoncombatDamageThisTurn { filter, min_damage } => {
            let mut src_filter = (**filter).clone();
            if src_filter.any_types.is_empty() && src_filter.all_types.is_empty() {
                src_filter.any_permanent = false;
            }
            let sf = lower_object_filter(&src_filter, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::DamageDealtToPlayer {
                        combat_only: false,
                        noncombat_only: true,
                        source_filter: Some(Box::new(sf)),
                        any_recipient: true,
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ))),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(i64::from(*min_damage)),
            })
        }
        v2::ConditionExpr::CantPerformAction {
            player: v2::PlayerRef::You,
            sacrifice: false,
            subject,
        } if super::atoms::is_player_subject(subject)
            && ctx.bindings.last_player_choice_binding.is_some() =>
        {
            let slot = ctx
                .bindings
                .last_player_choice_binding
                .expect("checked is_some above");
            Ok(ResolutionCondition {
                left: EngineValueExpr::BoundCount {
                    binding: slot,
                    filter: None,
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(RulesInteger::from(0)),
            })
        }
        v2::ConditionExpr::PlayerGuessedForCardsNamed { player, name } => {
            let p = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DraftGuessedCorrectly {
                    player: p,
                    card_name: name.clone(),
                },
            )))
        }
        v2::ConditionExpr::RemovedFromDraftWithCardsNamed {
            player,
            name,
            filter,
        } => {
            let p = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            if filter.required_keywords.len() != 1 {
                return Err(LoweringError::Unsupported("v2:stage4c:cond"));
            }
            let kw = super::atoms::lower_keyword_kind_plain(filter.required_keywords[0])
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            let creature_only = (filter.any_types.0 & ast::CardTypeMask::CREATURE.0) != 0
                || (filter.all_types.0 & ast::CardTypeMask::CREATURE.0) != 0;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DraftRemovedWithKeyword {
                    player: p,
                    card_name: name.clone(),
                    keyword: kw,
                    creature_only,
                },
            )))
        }
        v2::ConditionExpr::CycledCardNamedThisGame { .. }
        | v2::ConditionExpr::BlockingComposition { .. }
        | v2::ConditionExpr::EachCouldExchangeBlockers { .. }
        | v2::ConditionExpr::PlayerPaidOnlyCost { .. }
        | v2::ConditionExpr::SubjectIsOnlyControllerChosenColor(_)
        | v2::ConditionExpr::SubjectNotTurnedFaceUp(_)
        | v2::ConditionExpr::CostPaidTimesAtLeast { .. }
        | v2::ConditionExpr::PutIntoZoneUntilFilterOrCount { .. }
        | v2::ConditionExpr::CantPerformAction { .. } => {
            Err(LoweringError::Unsupported("v2:stage4c:cond"))
        }
        v2::ConditionExpr::PlayerCycledThisTurn { player, min_count } => {
            let players = match player {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    AffectedPlayers::EachOpponent
                }
                other => AffectedPlayers::One(
                    lower_world_resolving_player(*other, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?,
                ),
            };
            Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::CardsCycled,
                    players,
                    TurnEventAggregate::Max,
                ))),
                *min_count,
            ))
        }
        v2::ConditionExpr::FilteredCardsLeftGraveyardThisTurn {
            player,
            filter,
            min_count,
        } => {
            let players = match player {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    AffectedPlayers::EachOpponent
                }
                other => AffectedPlayers::One(
                    lower_world_resolving_player(*other, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?,
                ),
            };
            let ef = if filter.is_empty() {
                None
            } else {
                Some(Box::new(lower_object_filter(filter, ctx).map_err(
                    |_| LoweringError::Unsupported("v2:stage4c:cond"),
                )?))
            };
            Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::GraveyardDepartures { filter: ef },
                    players,
                    TurnEventAggregate::Max,
                ))),
                *min_count,
            ))
        }
        v2::ConditionExpr::SubjectHadFilter(subj, filter) => {
            let mref = lower_match_object_ref(subj, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            let ef = lower_object_filter(filter, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(mref, ef)))
        }
        v2::ConditionExpr::CreatureLeftBattlefieldUnderControlThisTurn(player) => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond"))?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::CreaturesLeftBattlefieldThisTurn,
                ),
            )))
        }
        v2::ConditionExpr::SubjectBlockedOrBeenBlockedSinceLastUpkeep(subj) => {
            let mref = lower_match_object_ref(subj, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                mref,
                EngineObjectFilter::any()
                    .with_flags(ObjectFilterFlags::ATTACKED_OR_BLOCKED_SINCE_LAST_UPKEEP),
            )))
        }
        v2::ConditionExpr::ChosenModeLabel(label) => {
            let option_index = lower_chosen_mode_label_option(label, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::SourceState(
                SourceStateExpr::EntryOptionChosen(option_index),
            )))
        }
        v2::ConditionExpr::DamageEventRecipientDealtExact { .. } => Err(
            LoweringError::Unsupported("v2:cond:damage-event-recipient-dealt-exact"),
        ),
        v2::ConditionExpr::PlayerChoseOrdinalObject {
            player,
            ordinal,
            filter,
        } => {
            if ctx.in_loop_player
                && *player == v2::PlayerRef::ThatPlayer
                && *ordinal >= 1
                && let Some(key) = ctx.player_chosen_objects_track.clone()
            {
                let obj_filter = lower_object_filter(filter, ctx)?;
                let idx = usize::from(*ordinal - 1);
                Ok(rc_ge_one(EngineValueExpr::QueryCount(Box::new(
                    ObjectQuery::Filtered {
                        source: Box::new(ObjectQuery::StateTrackObjects {
                            key: Box::new(key),
                            index: Some(idx),
                        }),
                        filter: Box::new(obj_filter),
                    },
                ))))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ))
            }
        }
        v2::ConditionExpr::PlayerCount { op, count } => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::ActivePlayerCount),
            comparison: lower_compare_op(*op),
            right: lower_value_expr(count, ctx)?,
        }),
        v2::ConditionExpr::PlayerHasEmblems { player, min_count } => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::EmblemCount(rp)),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(i64::from(*min_count)),
            })
        }
        v2::ConditionExpr::MaximumHandSizeNot { player, size } => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::HasMaxHandSizeOtherThan {
                    player: rp,
                    size: *size,
                },
            )))
        }
        v2::ConditionExpr::WasPlayedFromZone { subject, zone } => {
            if !matches!(
                subject.as_ref(),
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            }
            let szf = match (zone.zone, zone.owner) {
                (v2::ZoneKind::Hand, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
                    SourceZoneFilter::Hand
                }
                (v2::ZoneKind::Graveyard, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
                    SourceZoneFilter::Graveyard
                }
                (v2::ZoneKind::Graveyard, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                    SourceZoneFilter::OpponentGraveyard
                }
                (v2::ZoneKind::Graveyard, v2::ZoneOwner::Any | v2::ZoneOwner::All) => {
                    SourceZoneFilter::AnyGraveyard
                }
                (
                    v2::ZoneKind::Exile,
                    v2::ZoneOwner::Default
                    | v2::ZoneOwner::You
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::All,
                ) => SourceZoneFilter::Exile,
                (v2::ZoneKind::Exile, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                    SourceZoneFilter::OpponentExile
                }
                (v2::ZoneKind::Library, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
                    SourceZoneFilter::YourLibrary
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:wave3-player-choice-condition",
                    ));
                }
            };
            Ok(rc_ge_one(EngineValueExpr::SourceState(
                SourceStateExpr::PlayedFromZone(szf),
            )))
        }
        v2::ConditionExpr::ObjectHasNonKeywordAbilities(subject) => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::HasNonKeywordAbilities,
            }))
        }
        v2::ConditionExpr::ControlsAllAlphabetLetters(player) => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControlsAllAlphabetLetters(rp),
            )))
        }
        v2::ConditionExpr::NotStartingPlayer(player) => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::IsStartingPlayer(rp)),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionExpr::StartingLibraryOverMinimum { player, min_excess } => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::StartingLibraryOverMinimum {
                    player: rp,
                    excess: *min_excess,
                },
            )))
        }
        v2::ConditionExpr::LostGameThisMatch(player) => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::HasLostGameThisMatch(rp),
            )))
        }
        v2::ConditionExpr::PlayerWayBehind(player) => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::IsWayBehind(rp),
            )))
        }
        v2::ConditionExpr::PlayerAfraidOf { player, of } => {
            let victim = lower_world_resolving_player(*player, ctx)?;
            let scary = lower_world_resolving_player(*of, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::IsAfraidOf {
                    player: victim,
                    source_player: scary,
                },
            )))
        }
        v2::ConditionExpr::RolledAnyOf(values) => {
            let mut iter = values.iter().map(|&n| ResolutionCondition {
                left: EngineValueExpr::EventValue(EventValueKind::LastDieRoll),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(i64::from(n)),
            });
            let first = iter.next().ok_or(LoweringError::Unsupported(
                "v2:cond:wave3-player-choice-condition",
            ))?;
            Ok(iter.fold(first, rc_or))
        }
        v2::ConditionExpr::ControlledCreatureAttackedAloneThisTurn { player, filter } => {
            let rp = match player {
                v2::PlayerRef::You => ResolvingPlayer::Controller,
                v2::PlayerRef::ActivePlayer => ResolvingPlayer::ActivePlayer,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:wave3-player-choice-condition",
                    ));
                }
            };
            let ef = lower_object_filter(filter, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControlledCreatureAttackedAloneThisTurn {
                    player: rp,
                    filter: Box::new(ef),
                },
            )))
        }
        v2::ConditionExpr::BountyTargetDealtCombatDamageThisTurn(kind) => {
            let mapped = match kind {
                v2::BountyTargetKind::NearestOpponentLeft => {
                    spellwake_engine::program::BountyTargetKind::NearestOpponentLeft
                }
                v2::BountyTargetKind::NearestOpponentRight => {
                    spellwake_engine::program::BountyTargetKind::NearestOpponentRight
                }
                v2::BountyTargetKind::MostLifeOrTied => {
                    spellwake_engine::program::BountyTargetKind::MostLifeOrTied
                }
                v2::BountyTargetKind::MostCardsInHandOrTied => {
                    spellwake_engine::program::BountyTargetKind::MostCardsInHandOrTied
                }
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::BountyTargetDealtCombatDamageThisTurn(mapped),
            )))
        }
        v2::ConditionExpr::ObjectArtBy { subject, artist } => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            let expected = match artist {
                v2::ArtistSpec::Named(s) => Some(s.clone()),
                v2::ArtistSpec::Chosen => None,
                v2::ArtistSpec::OfYourChoice => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:wave3-player-choice-condition",
                    ));
                }
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ObjectPrintingPredicate {
                    subject: obj_ref,
                    predicate: spellwake_engine::program::ObjectPrintingPredicate::ArtBy(expected),
                },
            )))
        }
        v2::ConditionExpr::ObjectHasWatermark { subject, watermark } => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            let expected = match watermark {
                v2::WatermarkSpec::Named(s) => Some(s.clone()),
                v2::WatermarkSpec::Chosen => None,
                v2::WatermarkSpec::Any => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:wave3-player-choice-condition",
                    ));
                }
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ObjectPrintingPredicate {
                    subject: obj_ref,
                    predicate: spellwake_engine::program::ObjectPrintingPredicate::HasWatermark(
                        expected,
                    ),
                },
            )))
        }
        v2::ConditionExpr::ControlDistinctCreaturesFromList { player, count } => {
            let Some(subtypes) = ctx.card_preceding_subtype_list.clone() else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            };
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(
                    PlayerStatExpr::ControlDistinctCreatureTypesFromList {
                        player: rp,
                        subtypes,
                    },
                ),
                comparison: Comparison::GreaterOrEqual,
                right: lower_value_expr(count, ctx)?,
            })
        }
        v2::ConditionExpr::ObjectRefersToAnyCounter(subject) => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::RefersToAnyCounter,
            }))
        }
        v2::ConditionExpr::ObjectHasRarity { subject, rarities } => {
            if rarities.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            }
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            let mut mask = 0u8;
            for r in rarities {
                let er = match r {
                    v2::CardRarity::Common => spellwake_engine::program::CardRarity::Common,
                    v2::CardRarity::Uncommon => spellwake_engine::program::CardRarity::Uncommon,
                    v2::CardRarity::Rare => spellwake_engine::program::CardRarity::Rare,
                    v2::CardRarity::MythicRare => spellwake_engine::program::CardRarity::MythicRare,
                };
                mask |= er.mask_bit();
            }
            Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::HasRarityMask(mask),
            }))
        }
        v2::ConditionExpr::DoesntShareExpansionSymbolWith { subject, others } => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            let mut check_battlefield = false;
            let mut check_graveyard = false;
            for f in others {
                if f.zones.is_empty() || f.zones.iter().any(|z| z.zone == v2::ZoneKind::Battlefield)
                {
                    check_battlefield = true;
                }
                if f.zones.iter().any(|z| z.zone == v2::ZoneKind::Graveyard) {
                    check_graveyard = true;
                }
            }
            if !check_battlefield && !check_graveyard {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ObjectPrintingPredicate {
                    subject: obj_ref,
                    predicate: spellwake_engine::program::ObjectPrintingPredicate::DoesntShareExpansionSymbolWithController {
                        check_battlefield,
                        check_graveyard,
                    },
                },
            )))
        }
        v2::ConditionExpr::PlayerHasNoCardsWithChosenNameInHand(player) => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            let mut clause = spellwake_engine::program::ObjectClause::any();
            clause.flags = clause
                .flags
                .union(spellwake_engine::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME);
            let flt = EngineObjectFilter::from_clause(clause);
            Ok(ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: ValueZone::Hand(rp),
                    filter: Box::new(flt),
                    controller_scope: None,
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionExpr::PlayerDidNotRevealHand(_) => Ok(ResolutionCondition {
            left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(0),
        }),
        v2::ConditionExpr::PlayerDidNotTapPermanentThisTurn { player, filter } => {
            let nonland_only = filter.forbidden_types == ast::CardTypeMask::LAND;
            let only_basic = filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && (filter.forbidden_types.is_empty()
                    || filter.forbidden_types == ast::CardTypeMask::LAND)
                && filter.subtypes.is_empty()
                && filter.predicates.is_empty();
            if !only_basic {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            }
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::TappedPermanentThisTurn {
                    player: rp,
                    nonland_only,
                }),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionExpr::ItemInArt { item } => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::ObjectPrintingPredicate {
                subject: ValueObjectRef::LastMoved,
                predicate: spellwake_engine::program::ObjectPrintingPredicate::HasArtTag(
                    item.clone(),
                ),
            },
        ))),
        v2::ConditionExpr::DieRollResultNotStoredOnSource => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::DieRollResultNotStoredOnSource),
        )),
        v2::ConditionExpr::ObjectCreatureTypeOnBuddyList => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList),
        )),
        v2::ConditionExpr::NotedLetterNotAlreadyNoted => {
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::NotedLetterNotAlreadyNoted(ctx.bindings.last_chosen_letter),
            )))
        }
        v2::ConditionExpr::RevealedTotalManaValue { .. }
        | v2::ConditionExpr::SharesManaValueWithUncrossedDigit
        | v2::ConditionExpr::AllChosenDigitsCrossedOut { .. } => {
            crate::v2_lowering::wave5_r4_a::try_lower_r4_a_condition(cond, ctx).unwrap_or(Err(
                LoweringError::Unsupported("v2:cond:wave3-player-choice-condition"),
            ))
        }
        v2::ConditionExpr::ZoneCardCount { zone, op, value } => {
            let vz = crate::v2_lowering::atoms::lower_value_zone(*zone, ctx)?;
            let rhs = crate::v2_lowering::value::lower_value_expr(value, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: vz,
                    filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                    controller_scope: None,
                },
                comparison: crate::v2_lowering::atoms::lower_compare_op(*op),
                right: rhs,
            })
        }
        v2::ConditionExpr::PlayerLastChoseNamedOption { .. }
        | v2::ConditionExpr::StartingDeckNoExpansionSymbolColors => Err(
            LoweringError::Unsupported("v2:cond:wave3-player-choice-condition"),
        ),
        v2::ConditionExpr::CoolnessAtLeast { player, percent } => {
            let ps = match player {
                v2::PlayerRef::You => spellwake_engine::toolbox::PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                ),
                v2::PlayerRef::ActivePlayer => {
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::ActivePlayer,
                    )
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:wave3-player-choice-condition",
                    ));
                }
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(ps)),
                        name: "coolness".to_owned(),
                    },
                )),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(spellwake_contracts::RulesInteger::from(
                    i64::from(*percent),
                )),
            })
        }
        v2::ConditionExpr::ObjectSwitchState { subject, on } => {
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject => ObjectQuery::Source,
                _ => {
                    let Some(q) = try_lower_subject_to_query_for_cond(subject, ctx) else {
                        return Err(LoweringError::Unsupported(
                            "v2:cond:wave3-player-choice-condition",
                        ));
                    };
                    q
                }
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(query)),
                        name: "switch_on".to_owned(),
                    },
                )),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(if *on { 1 } else { 0 }),
            })
        }
        v2::ConditionExpr::CurrentSeason(season) => {
            ctx.require_tabletop_honor_system()?;
            let eng = match season {
                v2::Season::Spring => spellwake_engine::characteristics::CalendarSeason::Spring,
                v2::Season::Summer => spellwake_engine::characteristics::CalendarSeason::Summer,
                v2::Season::Autumn => spellwake_engine::characteristics::CalendarSeason::Autumn,
                v2::Season::Winter => spellwake_engine::characteristics::CalendarSeason::Winter,
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CurrentSeasonIs(eng),
            )))
        }
        v2::ConditionExpr::SinglePlayerWonMostGamesToday => {
            ctx.require_tabletop_honor_system()?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::SinglePlayerWonMostGamesToday,
            )))
        }
        v2::ConditionExpr::PlayerWearingHat { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerFlag {
                    player: Some(rp),
                    flag: spellwake_engine::program::TabletopPlayerFlag::WearingHat,
                    negated: false,
                },
            )))
        }
        v2::ConditionExpr::ObjectHasHat { subject } => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::HasHat,
            }))
        }
        v2::ConditionExpr::PlayerStanding { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerFlag {
                    player: Some(rp),
                    flag: spellwake_engine::program::TabletopPlayerFlag::Standing,
                    negated: false,
                },
            )))
        }
        v2::ConditionExpr::PlayerEating { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerFlag {
                    player: Some(rp),
                    flag: spellwake_engine::program::TabletopPlayerFlag::Eating,
                    negated: false,
                },
            )))
        }
        v2::ConditionExpr::DarkOutdoors => {
            ctx.require_tabletop_honor_system()?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DarkOutdoors,
            )))
        }
        v2::ConditionExpr::HeldAboveBattlefield { subject } => {
            ctx.require_tabletop_honor_system()?;
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::HeldAboveBattlefield,
            }))
        }
        v2::ConditionExpr::PlayerHeightComparison {
            player,
            other,
            taller,
        } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            let other_rp = match other {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => None,
                o => Some(lower_world_resolving_player(*o, ctx)?),
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerHeightComparison {
                    player: rp,
                    other: other_rp,
                    taller: *taller,
                },
            )))
        }
        v2::ConditionExpr::CanSeePlayerFromSeat { viewer, target } => {
            ctx.require_tabletop_honor_system()?;
            let v_rp = lower_world_resolving_player(*viewer, ctx)?;
            let t_rp = lower_world_resolving_player(*target, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopCanSeePlayer {
                    viewer: v_rp,
                    target: t_rp,
                },
            )))
        }
        v2::ConditionExpr::AllChecklistItemsMarked { expected_count } => {
            if let Some(needed) = expected_count {
                Ok(ResolutionCondition {
                    left: EngineValueExpr::StateTrackInt(Box::new(
                        spellwake_engine::toolbox::StateTrackKeySpec {
                            scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                                ObjectQuery::Source,
                            )),
                            name: "v2:checklist_checked_count".to_owned(),
                        },
                    )),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::literal(RulesInteger::from(i64::from(*needed))),
                })
            } else {
                let subject = lower_value_object_ref(&v2::SubjectRef::SelfObject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                    subject,
                    stat: ObjectStatKind::ChecklistAllMarked,
                }))
            }
        }
        v2::ConditionExpr::ChosenFaceDownCardIsSelf
        | v2::ConditionExpr::RolledAnyOtherTotal
        | v2::ConditionExpr::RolledNotedTotal
        | v2::ConditionExpr::NamedCardsCorrectly
        | v2::ConditionExpr::BystanderAnswered { .. }
        | v2::ConditionExpr::BystanderChoseSameObject { .. }
        | v2::ConditionExpr::BystanderGuessInCardName => {
            Err(LoweringError::Unsupported("v2:cond:wave5"))
        }
        v2::ConditionExpr::FlipTurnedOver {
            object,
            must_land_face_up: _,
            negated,
        } if matches!(
            object.as_ref(),
            v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
        ) =>
        {
            let expr = EngineValueExpr::PlayerStat(PlayerStatExpr::PhysicalFlipTurnedOver);
            if *negated {
                Ok(ResolutionCondition {
                    left: expr,
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(RulesInteger::from(0)),
                })
            } else {
                Ok(rc_ge_one(expr))
            }
        }
        v2::ConditionExpr::MorePeopleInRoomOfDifferentGender { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerFlag {
                    player: Some(rp),
                    flag: spellwake_engine::program::TabletopPlayerFlag::MoreDifferentGenderInRoom,
                    negated: false,
                },
            )))
        }
        v2::ConditionExpr::HandsTouchingAtLeast { target, min_hands } => {
            ctx.require_tabletop_honor_system()?;
            let obj_ref = lower_value_object_ref(target, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::ObjectStat {
                    subject: obj_ref,
                    stat: ObjectStatKind::HandsTouchingCount,
                },
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(i64::from(*min_hands)),
            })
        }
        v2::ConditionExpr::PlayerTouchingOwnHand { player, negated } => {
            ctx.require_tabletop_honor_system()?;
            let rp = match player {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => None,
                p => Some(lower_world_resolving_player(*p, ctx)?),
            };
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerFlag {
                    player: rp,
                    flag: spellwake_engine::program::TabletopPlayerFlag::TouchingOwnHand,
                    negated: *negated,
                },
            )))
        }
        v2::ConditionExpr::ArtCracksCompletelyCovered { subject } => {
            ctx.require_tabletop_honor_system()?;
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::ArtCracksCovered,
            }))
        }
        v2::ConditionExpr::PlayerSees { player, subject } => {
            ctx.require_tabletop_honor_system()?;
            if !matches!(subject.as_ref(), v2::SubjectRef::SelfObject) {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            }
            let _ = lower_world_resolving_player(*player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ObjectVisibleToOpponents,
            )))
        }
        v2::ConditionExpr::SubjectHasNoBodyPart { subject, part } => {
            if !matches!(
                subject.as_ref(),
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                ));
            }
            let label = match part {
                v2::BodyPartKind::Arm => "arm",
                v2::BodyPartKind::Leg => "leg",
                v2::BodyPartKind::Hand => "hand",
                v2::BodyPartKind::Finger => "finger",
            };
            let key = spellwake_engine::effects::CustomCounterKey::from_label(label).ok_or(
                LoweringError::Unsupported("v2:cond:wave3-player-choice-condition"),
            )?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::CounterCount {
                    subject: CounterSubjectRef::AbilitySource,
                    kind: Some(spellwake_engine::effects::CounterKind::Custom(key)),
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionExpr::FlipTurnedOver { .. }
        | v2::ConditionExpr::CaughtWithOneHand { .. }
        | v2::ConditionExpr::PlayerTouchingCards { .. }
        | v2::ConditionExpr::PlayerSwatsTableWithinSeconds { .. }
        | v2::ConditionExpr::ExternalObjectHasTrait(_)
        | v2::ConditionExpr::BystanderLaughed
        | v2::ConditionExpr::DroppedCardsCompletelyCover { .. }
        | v2::ConditionExpr::ThrownCardTouches { .. }
        | v2::ConditionExpr::StackedDiceAtLeast { .. }
        | v2::ConditionExpr::ClearedJumpedObjects
        | v2::ConditionExpr::SangSongWhileSearchingAndShuffling { .. }
        | v2::ConditionExpr::OpponentGuessedWrong
        | v2::ConditionExpr::GuessedCorrectly { .. }
        | v2::ConditionExpr::SpelledWordCorrectly { .. } => Err(LoweringError::Unsupported(
            "v2:cond:wave3-player-choice-condition",
        )),
    }
}

fn is_bare_controlled_creature_filter(f: &v2::ObjectFilter) -> bool {
    if f.controller != Some(ast::ControllerRelation::You) {
        return false;
    }
    let mut stripped = f.clone();
    stripped.controller = None;
    is_bare_card_type_filter(&stripped, ast::CardTypeMask::CREATURE)
}

fn is_bare_controlled_permanent_filter(f: &v2::ObjectFilter) -> bool {
    f.controller == Some(ast::ControllerRelation::You)
        && f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.is_ability
}

fn is_bare_card_type_filter(f: &v2::ObjectFilter, kind: ast::CardTypeMask) -> bool {
    let matches_type = (f.all_types == kind && f.any_types.is_empty())
        || (f.any_types == kind && f.all_types.is_empty());
    matches_type
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
}

fn is_plain_creature_filter_ignoring_flags_and_zones(f: &v2::ObjectFilter) -> bool {
    let is_creature = (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
        || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty());
    is_creature
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
}

fn lower_controls_condition(
    player: v2::PlayerRef,
    filter: &v2::ObjectFilter,
    min_count: u16,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    if min_count == 1
        && !matches!(
            player,
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::AnyPlayer
        )
    {
        let names: Vec<&str> = filter
            .predicates
            .iter()
            .filter_map(|p| match p {
                v2::FilterPredicate::Named(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        if names.len() >= 2 {
            let mut checks = Vec::with_capacity(names.len());
            for name in names {
                let mut single = filter.clone();
                single
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::Named(_)));
                single
                    .predicates
                    .push(v2::FilterPredicate::Named(name.to_string()));
                checks.push(lower_controls_condition(player, &single, 1, ctx)?);
            }
            return checks
                .into_iter()
                .reduce(rc_and)
                .ok_or(LoweringError::Unsupported("v2:filter:pred:multiple-names"));
        }
    }
    let battlefield_zone_ok = filter.zones.is_empty()
        || (filter.zones.len() == 1 && filter.zones[0].zone == v2::ZoneKind::Battlefield);
    let ctrl_ok = filter.controller.is_none()
        || (player == v2::PlayerRef::You
            && filter.controller == Some(ast::ControllerRelation::You));
    if battlefield_zone_ok && ctrl_ok {
        if filter.flags == v2::FilterFlags::DIFFERENT_POWERS
            && is_plain_creature_filter_ignoring_flags_and_zones(filter)
        {
            let rp = match player {
                v2::PlayerRef::You => ResolvingPlayer::Controller,
                other => lower_world_resolving_player(other, ctx)?,
            };
            return Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::ControlledDistinctCreaturePowers(rp)),
                min_count,
            ));
        }
        if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
            let mut cleaned = filter.clone();
            cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
            cleaned.zones.clear();
            cleaned.controller = None;
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            let rp = match player {
                v2::PlayerRef::You => ResolvingPlayer::Controller,
                other => lower_world_resolving_player(other, ctx)?,
            };
            return Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::ControlledDistinctNames {
                    player: rp,
                    filter: Box::new(obj_filter),
                }),
                min_count,
            ));
        }
    }
    if min_count == 1
        && let Some(pos) = filter
            .predicates
            .iter()
            .position(|p| matches!(p, v2::FilterPredicate::GreatestStat { .. }))
    {
        let mut cleaned = filter.clone();
        cleaned.zones.clear();
        let v2::FilterPredicate::GreatestStat { stat, scope } = cleaned.predicates.remove(pos)
        else {
            unreachable!()
        };
        let scope_default = scope.as_ref() == &v2::ObjectFilter::default();
        let scope_matches_cleaned = {
            let mut scope_no_zones = scope.as_ref().clone();
            scope_no_zones.zones.clear();
            scope_no_zones == cleaned
        };
        if scope_default || scope_matches_cleaned {
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            let rp = match player {
                v2::PlayerRef::You => ResolvingPlayer::Controller,
                other => lower_world_resolving_player(other, ctx)?,
            };
            return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControlsGreatestStat {
                    player: rp,
                    filter: Box::new(obj_filter),
                    stat: lower_stat_kind(stat),
                },
            )));
        }
    }
    let mut cleaned = filter.clone();
    cleaned.zones.clear();
    let obj_filter = lower_object_filter(&cleaned, ctx)?;

    match player {
        v2::PlayerRef::You => Ok(rc_ge_u16(
            EngineValueExpr::count_battlefield(obj_filter.controlled()),
            min_count,
        )),
        v2::PlayerRef::YourTeam => Ok(rc_ge_u16(
            EngineValueExpr::count_battlefield(obj_filter.your_team()),
            min_count,
        )),
        v2::PlayerRef::AnyOpponent => Ok(rc_ge_u16(
            EngineValueExpr::OpponentMaxCount {
                zone: ValueZone::Battlefield,
                filter: Box::new(obj_filter),
            },
            min_count,
        )),
        v2::PlayerRef::EachOtherOpponent if ctx.in_trigger => Ok(rc_ge_u16(
            EngineValueExpr::count_battlefield(obj_filter.other_opposing()),
            min_count,
        )),
        v2::PlayerRef::EachOpponent => Ok(rc_ge_u16(
            EngineValueExpr::OpponentMinCount {
                zone: ValueZone::Battlefield,
                filter: Box::new(obj_filter),
            },
            min_count,
        )),
        v2::PlayerRef::AnyPlayer => Ok(rc_or(
            rc_ge_u16(
                EngineValueExpr::count_battlefield(obj_filter.controlled()),
                min_count,
            ),
            rc_ge_u16(
                EngineValueExpr::OpponentMaxCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                },
                min_count,
            ),
        )),
        v2::PlayerRef::EachPlayer => Ok(rc_and(
            rc_ge_u16(
                EngineValueExpr::count_battlefield(obj_filter.controlled()),
                min_count,
            ),
            rc_ge_u16(
                EngineValueExpr::OpponentMinCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                },
                min_count,
            ),
        )),
        v2::PlayerRef::EachOtherPlayer if min_count == 1 => Ok(rc_ge_u16(
            EngineValueExpr::count_battlefield(obj_filter.not_controlled()),
            1,
        )),
        other => {
            let rp = lower_world_resolving_player(other, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::count_player_battlefield(rp, obj_filter),
                min_count,
            ))
        }
    }
}

fn lower_controls_subject_condition(
    player: v2::PlayerRef,
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    if player == v2::PlayerRef::You
        && let v2::SubjectRef::Each(flt) | v2::SubjectRef::All(flt) = subject
        && flt.controller.is_none()
    {
        let mut opp_flt = flt.as_ref().clone();
        opp_flt.controller = Some(ast::ControllerRelation::Opponents);
        return Ok(rc_eq_zero(lower_group_zone_count_expr(
            &opp_flt,
            ObjectFilterFlags::EMPTY,
            ctx,
        )?));
    }
    let subj = lower_match_object_ref(subject, ctx)?;
    if matches!(player, v2::PlayerRef::ChosenPlayer) {
        let mut clause = ObjectClause::any();
        clause.flags = clause
            .flags
            .union(ObjectFilterFlags::CONTROLLED_BY_CHOSEN_PLAYER);
        return Ok(rc_ge_one(EngineValueExpr::object_matches(
            subj,
            EngineObjectFilter::Clause(clause),
        )));
    }
    let ctrl = match player {
        v2::PlayerRef::You => ControllerFilter::You,
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => ControllerFilter::Opponent,
        v2::PlayerRef::EachOtherPlayer => ControllerFilter::NotYou,
        v2::PlayerRef::TargetPlayer => ControllerFilter::TargetPlayer,
        v2::PlayerRef::TargetOpponent => ControllerFilter::TargetOpponent,
        v2::PlayerRef::DefendingPlayer => ControllerFilter::DefendingPlayer,
        v2::PlayerRef::ActivePlayer => ControllerFilter::ActivePlayer,
        v2::PlayerRef::ThatPlayer => {
            if ctx.in_trigger && ctx.trigger_has_participant {
                ControllerFilter::RelatedPlayer
            } else if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer) {
                ControllerFilter::TargetPlayer
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:controls-subject-player",
                ));
            }
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:cond:controls-subject-player",
            ));
        }
    };
    let mut clause = ObjectClause::any();
    clause.controller = ctrl;
    Ok(rc_ge_one(EngineValueExpr::object_matches(
        subj,
        EngineObjectFilter::Clause(clause),
    )))
}

fn lower_controls_more_than_condition(
    player: v2::PlayerRef,
    other: v2::PlayerRef,
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    if other == v2::PlayerRef::EachOtherPlayer
        && !is_quantified_player_ref(player)
        && filter.controller.is_none()
    {
        let mut cleaned = filter.clone();
        cleaned.zones.clear();
        let obj_filter = lower_object_filter(&cleaned, ctx)?;
        let rp = lower_world_resolving_player(player, ctx)?;
        return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::PlayerControlsMost {
                player: rp,
                zone: ValueZone::Battlefield,
                filter: Box::new(obj_filter),
                allow_tie: false,
            },
        )));
    }
    let is_opp_quant =
        |p: v2::PlayerRef| matches!(p, v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent);
    if is_opp_quant(player) && is_opp_quant(other) {
        return Err(LoweringError::Unsupported("v2:player:any-opponent"));
    }

    let mut cleaned = filter.clone();
    cleaned.zones.clear();
    let obj_filter = lower_object_filter(&cleaned, ctx)?;

    let side = |p: v2::PlayerRef, is_left: bool| -> LowerResult<EngineValueExpr> {
        match p {
            v2::PlayerRef::You => Ok(EngineValueExpr::count_battlefield(obj_filter.controlled())),
            v2::PlayerRef::AnyOpponent => Ok(if is_left {
                EngineValueExpr::OpponentMaxCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                }
            } else {
                EngineValueExpr::OpponentMinCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                }
            }),
            v2::PlayerRef::EachOpponent => Ok(if is_left {
                EngineValueExpr::OpponentMinCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                }
            } else {
                EngineValueExpr::OpponentMaxCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(obj_filter),
                }
            }),
            other_p => {
                let rp = lower_world_resolving_player(other_p, ctx)?;
                Ok(EngineValueExpr::count_player_battlefield(rp, obj_filter))
            }
        }
    };

    Ok(ResolutionCondition {
        left: side(player, true)?,
        comparison: Comparison::Greater,
        right: side(other, false)?,
    })
}

fn lower_subject_state_condition(
    subject: &v2::SubjectRef,
    state: v2::ObjectStateKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    if is_resolved_self_subject(subject, ctx) {
        match state {
            v2::ObjectStateKind::AttackingAlone => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::AttackingAlone,
                )));
            }
            v2::ObjectStateKind::Saddled => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::Saddled,
                )));
            }
            v2::ObjectStateKind::Paired => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::Paired,
                )));
            }
            v2::ObjectStateKind::Monstrous => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::Monstrous,
                )));
            }
            v2::ObjectStateKind::AttackedOrBlockedThisTurn => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::AttackedOrBlockedThisTurn,
                )));
            }
            v2::ObjectStateKind::Prepared => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::Prepared,
                )));
            }
            v2::ObjectStateKind::RingBearer => {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::IsRingBearer,
                )));
            }
            _ => {}
        }
    }

    if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
        let mut merged = subj_flt.clone();
        let mut extra_flags = ObjectFilterFlags::EMPTY;
        match state {
            v2::ObjectStateKind::Tapped if merged.tapped.is_none() => {
                merged.tapped = Some(true);
            }
            v2::ObjectStateKind::Untapped if merged.tapped.is_none() => {
                merged.tapped = Some(false);
            }
            v2::ObjectStateKind::Attacking if merged.combat.is_none() => {
                merged.combat = Some(ast::CombatState::Attacking);
            }
            v2::ObjectStateKind::Blocking if merged.combat.is_none() => {
                merged.combat = Some(ast::CombatState::Blocking);
            }
            v2::ObjectStateKind::Blocked if merged.combat.is_none() => {
                merged.combat = Some(ast::CombatState::Blocked);
            }
            v2::ObjectStateKind::Unblocked if merged.combat.is_none() => {
                merged.combat = Some(ast::CombatState::Unblocked);
            }
            v2::ObjectStateKind::Equipped => {
                merged.flags = merged.flags.union(v2::FilterFlags::EQUIPPED);
            }
            v2::ObjectStateKind::Enchanted => {
                merged.flags = merged.flags.union(v2::FilterFlags::ENCHANTED);
            }
            v2::ObjectStateKind::Modified => {
                merged.flags = merged.flags.union(v2::FilterFlags::MODIFIED);
            }
            v2::ObjectStateKind::FaceDown => {
                merged.flags = merged.flags.union(v2::FilterFlags::FACE_DOWN);
            }
            v2::ObjectStateKind::Saddled => {
                extra_flags = ObjectFilterFlags::SADDLED;
            }
            v2::ObjectStateKind::Monstrous => {
                extra_flags = ObjectFilterFlags::MONSTROUS;
            }
            v2::ObjectStateKind::Prepared => {
                extra_flags = ObjectFilterFlags::PREPARED;
            }
            v2::ObjectStateKind::Legendary => {
                merged.required_supertypes = merged
                    .required_supertypes
                    .union(ast::SupertypeMask::LEGENDARY);
            }
            v2::ObjectStateKind::Token if merged.token.is_none() => {
                merged.token = Some(true);
            }
            v2::ObjectStateKind::AttackedOrBlockedThisTurn if min_count == 1 => {
                return Ok(rc_or(
                    rc_ge_one(lower_group_zone_count_expr(
                        &merged,
                        ObjectFilterFlags::ATTACKED_THIS_TURN,
                        ctx,
                    )?),
                    rc_ge_one(lower_group_zone_count_expr(
                        &merged,
                        ObjectFilterFlags::BLOCKED_THIS_TURN,
                        ctx,
                    )?),
                ));
            }
            v2::ObjectStateKind::AttackingAlone => {
                extra_flags = ObjectFilterFlags::ATTACKING_ALONE;
            }
            v2::ObjectStateKind::RingBearer => {
                extra_flags = ObjectFilterFlags::IS_RING_BEARER;
            }
            _ => return Err(LoweringError::Unsupported("v2:cond:match-subject")),
        }
        return Ok(rc_ge_u16(
            lower_group_zone_count_expr(&merged, extra_flags, ctx)?,
            min_count,
        ));
    }

    if let v2::SubjectRef::All(subj_flt) | v2::SubjectRef::Each(subj_flt) = subject
        && subj_flt.tapped.is_none()
        && matches!(
            state,
            v2::ObjectStateKind::Tapped | v2::ObjectStateKind::Untapped
        )
    {
        let mut opposite = subj_flt.as_ref().clone();
        opposite.tapped = Some(state == v2::ObjectStateKind::Untapped);
        return Ok(rc_eq_zero(lower_group_zone_count_expr(
            &opposite,
            ObjectFilterFlags::EMPTY,
            ctx,
        )?));
    }

    let subj = lower_match_object_ref(subject, ctx)?;
    if state == v2::ObjectStateKind::AttackedOrBlockedThisTurn {
        return Ok(rc_or(
            rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::ATTACKED_THIS_TURN),
            )),
            rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::BLOCKED_THIS_TURN),
            )),
        ));
    }
    let filter = lower_object_state_filter(state)?;
    Ok(rc_ge_one(EngineValueExpr::object_matches(subj, filter)))
}

fn lower_attached_count_condition(
    subject: &v2::SubjectRef,
    filter: &v2::ObjectFilter,
    min_count: u16,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    let simple = filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.zones.is_empty()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && filter.predicates.is_empty();

    if simple {
        if is_resolved_self_subject(subject, ctx) {
            if filter.subtypes.len() == 1 && filter.subtypes[0].eq_ignore_ascii_case("equipment") {
                return Ok(rc_ge_u16(
                    EngineValueExpr::AttachedCount(AttachedCountKind::EquipmentOnSource),
                    min_count,
                ));
            }
            if filter.is_empty()
                || (filter.subtypes.len() == 2
                    && filter
                        .subtypes
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case("aura"))
                    && filter
                        .subtypes
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case("equipment")))
            {
                return Ok(rc_ge_u16(
                    EngineValueExpr::AttachedCount(AttachedCountKind::AurasAndEquipmentOnSource),
                    min_count,
                ));
            }
        }
        if matches!(subject, v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer))
            && filter.subtypes.len() == 1
            && filter.subtypes[0].eq_ignore_ascii_case("curse")
        {
            return Ok(rc_ge_u16(
                EngineValueExpr::AttachedCount(AttachedCountKind::CursesOnRelatedPlayer),
                min_count,
            ));
        }
    }

    let attach_flag = if is_resolved_self_subject(subject, ctx) {
        ObjectFilterFlags::ATTACHED_TO_SOURCE
    } else if matches!(subject, v2::SubjectRef::Player(v2::PlayerRef::You)) {
        ObjectFilterFlags::ATTACHED_TO_CONTROLLER
    } else if matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
                | v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent
        )
    ) {
        ObjectFilterFlags::ATTACHED_TO_HOST
    } else if matches!(
        subject,
        v2::SubjectRef::TargetObject { .. } | v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget)
    ) && ctx.has_object_target
    {
        ObjectFilterFlags::ATTACHED_TO_TARGET
    } else if is_loop_object_anaphora(subject) {
        if ctx.in_loop_object.is_some() {
            ObjectFilterFlags::ATTACHED_TO_LOOP_OBJECT
        } else if ctx.has_object_target {
            ObjectFilterFlags::ATTACHED_TO_TARGET
        } else if ctx.attached_host_antecedent {
            ObjectFilterFlags::ATTACHED_TO_HOST
        } else if ctx.in_trigger && ctx.trigger_has_object_subject {
            ObjectFilterFlags::ATTACHED_TO_TRIGGER
        } else {
            return Err(LoweringError::Unsupported("v2:cond:attached-count-subject"));
        }
    } else if let v2::SubjectRef::Group(f) = subject
        && is_bare_controlled_creature_filter(f)
    {
        ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE
    } else if let v2::SubjectRef::Group(f) = subject
        && is_bare_controlled_permanent_filter(f)
    {
        ObjectFilterFlags::ATTACHED_TO_CONTROLLED_PERMANENT
    } else {
        return Err(LoweringError::Unsupported("v2:cond:attached-count-subject"));
    };

    let mut cleaned = simplify_any_of_predicates(filter);
    if cleaned.zones.len() == 1 && cleaned.zones[0].zone == v2::ZoneKind::Battlefield {
        let z = cleaned.zones.remove(0);
        if let Some(req_ctrl) = zone_owner_to_bf_controller(z.owner) {
            if cleaned.controller.is_some() && cleaned.controller != Some(req_ctrl) {
                return Err(LoweringError::Unsupported("v2:cond:attached-count-filter"));
            }
            cleaned.controller = Some(req_ctrl);
        } else if !matches!(
            z.owner,
            v2::ZoneOwner::Default
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer
        ) {
            return Err(LoweringError::Unsupported("v2:cond:attached-count-filter"));
        }
    }
    if !cleaned.zones.is_empty() {
        return Err(LoweringError::Unsupported("v2:cond:attached-count-filter"));
    }
    let ef = lower_object_filter(&cleaned, ctx)?.with_flags(attach_flag);
    Ok(rc_ge_u16(EngineValueExpr::count_battlefield(ef), min_count))
}

fn lower_shares_type_condition(
    subject: &v2::SubjectRef,
    other: &v2::SubjectRef,
    kind: v2::SharedProperty,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    let shared_stat = match kind {
        v2::SharedProperty::ManaValue => Some(ast::StatKind::ManaValue),
        v2::SharedProperty::Power => Some(ast::StatKind::Power),
        v2::SharedProperty::Toughness => Some(ast::StatKind::Toughness),
        _ => None,
    };
    if let Some(stat) = shared_stat {
        let lhs = if matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
            && is_revealed_card_subject(other)
            && ctx.last_moved_binding.is_some()
        {
            // When comparing `it` against the revealed card (e.g. Counterbalance), `other` is the
            // revealed card in `last_moved_binding`, so `it` resolves to the outer spell, target,
            // or trigger antecedent rather than comparing the revealed card to itself.
            let lhs_ref = if ctx.trigger_is_spell_cast {
                ValueObjectRef::TriggeringSpell
            } else if ctx.has_object_target {
                ValueObjectRef::TargetObject
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                ValueObjectRef::TriggerSubject
            } else {
                return Err(LoweringError::Unsupported("v2:cond:shares-type-with"));
            };
            EngineValueExpr::ObjectStat {
                subject: lhs_ref,
                stat: lower_stat_kind(stat),
            }
        } else {
            lower_value_expr(
                &v2::ValueExpr::ObjectStat {
                    subject: Box::new(subject.clone()),
                    stat,
                },
                ctx,
            )?
        };
        let rhs = if is_revealed_card_subject(other)
            && let Some(slot) = ctx.last_moved_binding
        {
            EngineValueExpr::ObjectStat {
                subject: ValueObjectRef::BoundObject(slot),
                stat: lower_stat_kind(stat),
            }
        } else {
            lower_value_expr(
                &v2::ValueExpr::ObjectStat {
                    subject: Box::new(other.clone()),
                    stat,
                },
                ctx,
            )?
        };
        return Ok(ResolutionCondition {
            left: lhs,
            comparison: Comparison::Equal,
            right: rhs,
        });
    }

    let subj = lower_match_object_ref(subject, ctx)?;
    let explicit_self = matches!(
        subject,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
    );

    if let v2::SubjectRef::Group(other_flt) = other {
        // Guard against ambiguous `Anaphora(It)` defaulting to `AbilitySource` when it actually
        // refers to a card in hand, library, or stack (for example, Cemetery Illuminator or Retraced Image).
        if subj == MatchObjectRef::AbilitySource && !explicit_self {
            return Err(LoweringError::Unsupported("v2:cond:shares-type-with"));
        }
        if subj != MatchObjectRef::RevealedTop
            && let Some(flag) = resolve_shares_group_flag(other_flt, kind)
        {
            return Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(flag),
            )));
        }
        let sym_flag = match (subj, kind) {
            (MatchObjectRef::TargetObject, v2::SharedProperty::Color) => {
                Some(ObjectFilterFlags::SHARES_COLOR_WITH_TARGET)
            }
            (MatchObjectRef::TargetObject, v2::SharedProperty::CreatureType) => {
                Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TARGET)
            }
            (MatchObjectRef::TargetObject, v2::SharedProperty::CardType) => {
                Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TARGET)
            }
            (MatchObjectRef::TargetObject, v2::SharedProperty::Name) => {
                Some(ObjectFilterFlags::SAME_NAME_AS_TARGET)
            }
            (MatchObjectRef::AbilitySource, v2::SharedProperty::Color) if explicit_self => {
                Some(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE)
            }
            (MatchObjectRef::AbilitySource, v2::SharedProperty::CreatureType) if explicit_self => {
                Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE)
            }
            (MatchObjectRef::AbilitySource, v2::SharedProperty::CardType) if explicit_self => {
                Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE)
            }
            (MatchObjectRef::AbilitySource, v2::SharedProperty::Name) if explicit_self => {
                Some(ObjectFilterFlags::SAME_NAME_AS_SOURCE)
            }
            (MatchObjectRef::TriggerSubject, v2::SharedProperty::Color)
                if ctx.last_moved_binding.is_none() =>
            {
                Some(ObjectFilterFlags::SHARES_COLOR_WITH_TRIGGER)
            }
            (MatchObjectRef::TriggerSubject, v2::SharedProperty::CreatureType)
                if ctx.last_moved_binding.is_none() =>
            {
                Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TRIGGER)
            }
            (MatchObjectRef::TriggerSubject, v2::SharedProperty::CardType)
                if ctx.last_moved_binding.is_none() =>
            {
                Some(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TRIGGER)
            }
            (MatchObjectRef::TriggerSubject, v2::SharedProperty::Name)
                if ctx.last_moved_binding.is_none() =>
            {
                Some(ObjectFilterFlags::SAME_NAME_AS_TRIGGER)
            }
            _ => None,
        };
        if let Some(flag) = sym_flag {
            return Ok(rc_ge_one(lower_group_zone_count_expr(
                other_flt, flag, ctx,
            )?));
        }
        let shared_prop = match kind {
            v2::SharedProperty::Color => {
                Some(spellwake_engine::program::SharedObjectProperty::Color)
            }
            v2::SharedProperty::CardType => {
                Some(spellwake_engine::program::SharedObjectProperty::CardType)
            }
            v2::SharedProperty::PermanentType => {
                Some(spellwake_engine::program::SharedObjectProperty::PermanentType)
            }
            v2::SharedProperty::CreatureType => {
                Some(spellwake_engine::program::SharedObjectProperty::CreatureType)
            }
            v2::SharedProperty::LandType => {
                Some(spellwake_engine::program::SharedObjectProperty::LandType)
            }
            v2::SharedProperty::Name => Some(spellwake_engine::program::SharedObjectProperty::Name),
            v2::SharedProperty::ManaValue => {
                Some(spellwake_engine::program::SharedObjectProperty::ManaValue)
            }
            _ => None,
        };
        if let Some(property) = shared_prop {
            let has_prior = other_flt.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(_)
                        | v2::FilterPredicate::AmongPriorCards
                )
            });
            let excludes_self_anaphora = other_flt.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                || other_flt.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::Exclude(other_subj)
                            if other_subj.as_ref() == subject
                    )
                });
            let rel_ref = if has_prior && excludes_self_anaphora {
                Some(if let Some(binding) = ctx.last_moved_binding {
                    spellwake_engine::program::RelationReference::AnotherInBound(binding)
                } else {
                    spellwake_engine::program::RelationReference::AnotherInLastMoved
                })
            } else if other_flt.any_spell
                && other_flt.zones.is_empty()
                && other_flt.stat_bounds.is_empty()
                && !other_flt.predicates.is_empty()
                && other_flt
                    .predicates
                    .iter()
                    .all(|p| matches!(p, v2::FilterPredicate::CastThisTurn))
            {
                Some(spellwake_engine::program::RelationReference::SpellCastThisTurn)
            } else if other_flt.any_permanent
                && other_flt.zones.is_empty()
                && other_flt.predicates.is_empty()
                && other_flt.stat_bounds.is_empty()
            {
                Some(
                    if other_flt.controller == Some(ast::ControllerRelation::You) {
                        spellwake_engine::program::RelationReference::AnotherSameControllerPermanent
                    } else {
                        spellwake_engine::program::RelationReference::AnotherBattlefieldPermanent
                    },
                )
            } else {
                None
            };
            if let Some(reference) = rel_ref {
                let mut clause = spellwake_engine::program::ObjectClause::any();
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property,
                        reference,
                        negated: false,
                        match_all: false,
                    });
                return Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::from_clause(clause),
                )));
            }
        }
        return Err(LoweringError::Unsupported("v2:cond:shares-type-with"));
    }

    let flag = resolve_shares_other_flag(other, kind, ctx, false)
        .ok_or(LoweringError::Unsupported("v2:cond:shares-type-with"))?;
    Ok(rc_ge_one(EngineValueExpr::object_matches(
        subj,
        EngineObjectFilter::any().with_flags(flag),
    )))
}

fn lower_player_turn_event_condition(
    player: v2::PlayerRef,
    event: v2::TurnEventKind,
    filter: Option<&v2::ObjectFilter>,
    min_count: u16,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match event {
        v2::TurnEventKind::SpellCast => {
            if let Some(f) = filter {
                let mut cleaned = f.clone();
                let from_zone = match cleaned.zones.as_slice() {
                    [] => None,
                    [only] => {
                        let z = *only;
                        cleaned.zones.clear();
                        Some(lower_source_zone_filter(z)?)
                    }
                    _ => {
                        return Err(LoweringError::Unsupported("v2:cond:spell-cast-multi-zone"));
                    }
                };
                let obj_filter = lower_object_filter(&cleaned, ctx)?;
                let (players, aggregate) = match player {
                    v2::PlayerRef::AnyOpponent => {
                        (AffectedPlayers::EachOpponent, TurnEventAggregate::Max)
                    }
                    v2::PlayerRef::AnyPlayer => {
                        (AffectedPlayers::EachPlayer, TurnEventAggregate::Max)
                    }
                    v2::PlayerRef::EachOpponent => {
                        (AffectedPlayers::EachOpponent, TurnEventAggregate::Min)
                    }
                    v2::PlayerRef::EachPlayer => {
                        (AffectedPlayers::EachPlayer, TurnEventAggregate::Min)
                    }
                    v2::PlayerRef::EachOtherPlayer => {
                        (AffectedPlayers::EachOtherPlayer, TurnEventAggregate::Min)
                    }
                    other => (
                        lower_world_affected_players(other, ctx)?,
                        TurnEventAggregate::Sum,
                    ),
                };
                return Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::SpellsCast {
                            filter: Some(Box::new(obj_filter)),
                            from_zone,
                        },
                        players,
                        aggregate,
                    ))),
                    min_count,
                ));
            }
            match player {
                v2::PlayerRef::You => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerSpellsCastThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent if min_count == 1 => {
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::CastSpells),
                    )))
                }
                v2::PlayerRef::AnyPlayer if min_count == 1 => Ok(rc_ge_one(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::SpellsCastMatchingThisTurn {
                        players: AffectedPlayers::EachPlayer,
                        filter: Box::new(EngineObjectFilter::any()),
                        from_zone: None,
                    }),
                )),
                v2::PlayerRef::AnyOpponent => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::SpellsCast {
                            filter: None,
                            from_zone: None,
                        },
                        AffectedPlayers::EachOpponent,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::AnyPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::SpellsCast {
                            filter: None,
                            from_zone: None,
                        },
                        AffectedPlayers::EachPlayer,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::EachOpponent => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::SpellsCast {
                            filter: None,
                            from_zone: None,
                        },
                        AffectedPlayers::EachOpponent,
                        TurnEventAggregate::Min,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::EachPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::SpellsCast {
                            filter: None,
                            from_zone: None,
                        },
                        AffectedPlayers::EachPlayer,
                        TurnEventAggregate::Min,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::EachOtherPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::SpellsCast {
                            filter: None,
                            from_zone: None,
                        },
                        AffectedPlayers::EachOtherPlayer,
                        TurnEventAggregate::Min,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::EachOtherOpponent => {
                    Err(LoweringError::Unsupported("v2:cond:spell-cast-quantifier"))
                }
                other => {
                    let rp = lower_world_resolving_player(other, ctx)?;
                    Ok(rc_ge_u16(
                        EngineValueExpr::PlayerStat(PlayerStatExpr::SpellsCastMatchingThisTurn {
                            players: AffectedPlayers::One(rp),
                            filter: Box::new(EngineObjectFilter::any()),
                            from_zone: None,
                        }),
                        min_count,
                    ))
                }
            }
        }
        v2::TurnEventKind::CardDrawn => {
            if filter.is_some() {
                return Err(LoweringError::Unsupported("v2:cond:filtered-card-drawn"));
            }
            match player {
                v2::PlayerRef::You => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::CardsDrawnThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent if min_count == 1 => {
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::DrewCards),
                    )))
                }
                v2::PlayerRef::AnyOpponent => {
                    let n = u8::try_from(min_count)
                        .map_err(|_| LoweringError::Unsupported("v2:cond:card-drawn-player"))?;
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::OpponentsDrewAtLeastThisTurn(n),
                    )))
                }
                other => {
                    let rp = lower_world_resolving_player(other, ctx)?;
                    Ok(rc_ge_u16(
                        EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerCardsDrawnThisTurn(rp)),
                        min_count,
                    ))
                }
            }
        }
        v2::TurnEventKind::CardDiscarded => {
            if filter.is_some() {
                return Err(LoweringError::Unsupported("v2:cond:filtered-discard"));
            }
            match player {
                v2::PlayerRef::You => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerDiscardedThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent if min_count == 1 => {
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::Discarded),
                    )))
                }
                v2::PlayerRef::AnyOpponent => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::CardsDiscarded,
                        AffectedPlayers::EachOpponent,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::AnyPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::CardsDiscarded,
                        AffectedPlayers::EachPlayer,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                other => {
                    let rp = lower_world_resolving_player(other, ctx)?;
                    Ok(rc_ge_u16(
                        EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                            TurnEventMetric::CardsDiscarded,
                            AffectedPlayers::One(rp),
                            TurnEventAggregate::Sum,
                        ))),
                        min_count,
                    ))
                }
            }
        }
        v2::TurnEventKind::LifeGained => {
            if filter.is_some() {
                return Err(LoweringError::Unsupported("v2:cond:filtered-life-gained"));
            }
            match player {
                v2::PlayerRef::You => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeGainedThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent if min_count == 1 => {
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::GainedLife),
                    )))
                }
                v2::PlayerRef::AnyOpponent => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeGained,
                        AffectedPlayers::EachOpponent,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::AnyPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeGained,
                        AffectedPlayers::EachPlayer,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::YourTeam => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeGained,
                        AffectedPlayers::YourTeam,
                        TurnEventAggregate::Sum,
                    ))),
                    min_count,
                )),
                other => {
                    let rp = lower_world_resolving_player(other, ctx)?;
                    Ok(rc_ge_u16(
                        EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                            TurnEventMetric::LifeGained,
                            AffectedPlayers::One(rp),
                            TurnEventAggregate::Sum,
                        ))),
                        min_count,
                    ))
                }
            }
        }
        v2::TurnEventKind::LifeLost => {
            if filter.is_some() {
                return Err(LoweringError::Unsupported("v2:cond:filtered-life-lost"));
            }
            match player {
                v2::PlayerRef::You => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent if min_count == 1 => {
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::LostLife),
                    )))
                }
                v2::PlayerRef::AnyPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::MaxPlayerLifeLostThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeLost,
                        AffectedPlayers::EachOpponent,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::EachOtherPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeLost,
                        AffectedPlayers::EachOtherPlayer,
                        TurnEventAggregate::Max,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::YourTeam => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeLost,
                        AffectedPlayers::YourTeam,
                        TurnEventAggregate::Sum,
                    ))),
                    min_count,
                )),
                v2::PlayerRef::EachOpponent => Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LifeLost,
                        AffectedPlayers::EachOpponent,
                        TurnEventAggregate::Min,
                    ))),
                    min_count,
                )),
                other => {
                    let rp = lower_world_resolving_player(other, ctx)?;
                    Ok(rc_ge_u16(
                        EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                            TurnEventMetric::LifeLost,
                            AffectedPlayers::One(rp),
                            TurnEventAggregate::Sum,
                        ))),
                        min_count,
                    ))
                }
            }
        }
        v2::TurnEventKind::CreatureDied => {
            if let Some(f) = filter {
                if player == v2::PlayerRef::AnyOpponent && min_count == 1 && f.controller.is_none()
                {
                    let obj_filter = lower_object_filter(f, ctx)?.opposing();
                    return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                            filter: Box::new(obj_filter),
                            from_battlefield_only: true,
                            controller: None,
                        },
                    )));
                }
                let controller = match player {
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => None,
                    other => Some(lower_world_resolving_player(other, ctx)?),
                };
                let obj_filter = lower_object_filter(f, ctx)?;
                return Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(
                        PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                            filter: Box::new(obj_filter),
                            from_battlefield_only: true,
                            controller,
                        },
                    ),
                    min_count,
                ));
            }
            match player {
                v2::PlayerRef::You => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::ControlledCreatureDiedThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::CreaturesDiedThisTurn),
                    min_count,
                )),
                v2::PlayerRef::AnyOpponent if min_count == 1 => {
                    Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                            filter: Box::new(EngineObjectFilter::creature().opposing()),
                            from_battlefield_only: true,
                            controller: None,
                        },
                    )))
                }
                other => {
                    let rp = lower_world_resolving_player(other, ctx)?;
                    Ok(rc_ge_u16(
                        EngineValueExpr::PlayerStat(
                            PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                                filter: Box::new(EngineObjectFilter::creature()),
                                from_battlefield_only: true,
                                controller: Some(rp),
                            },
                        ),
                        min_count,
                    ))
                }
            }
        }
    }
}

fn subtract_self_entered_contribution(
    base_entered: EngineValueExpr,
    base_filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let self_match_filter = lower_object_filter(base_filter, ctx)?;
    let self_matches =
        EngineValueExpr::object_matches(MatchObjectRef::AbilitySource, self_match_filter);
    let self_contrib = EngineValueExpr::conditional(
        EngineValueExpr::SourceState(SourceStateExpr::EnteredThisTurn),
        Comparison::GreaterOrEqual,
        EngineValueExpr::literal(1),
        self_matches,
        EngineValueExpr::literal(0),
    );
    Ok(EngineValueExpr::Sub(
        Box::new(base_entered),
        Box::new(self_contrib),
    ))
}

fn lower_permanent_entered_this_turn_condition(
    filter: &v2::ObjectFilter,
    controller: v2::PlayerRef,
    min_count: u16,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    let mut normalized = filter.clone();
    if normalized.zones.len() == 1
        && normalized.zones[0].zone == v2::ZoneKind::Battlefield
        && normalized.zones[0].owner == v2::ZoneOwner::Default
    {
        normalized.zones.clear();
    }
    let effective_controller = match (controller, normalized.controller) {
        (
            v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer | v2::PlayerRef::You,
            Some(ast::ControllerRelation::You),
        ) => {
            normalized.controller = None;
            v2::PlayerRef::You
        }
        (
            v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent,
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents),
        ) => {
            normalized.controller = None;
            v2::PlayerRef::AnyOpponent
        }
        _ => controller,
    };

    let exclude_self = normalized.flags == v2::FilterFlags::EXCLUDE_SELF;
    if exclude_self {
        normalized.flags = v2::FilterFlags::EMPTY;
    }

    if !exclude_self
        && effective_controller == v2::PlayerRef::EachPlayer
        && min_count == 1
        && normalized.zones.len() == 1
        && normalized.zones[0].zone != v2::ZoneKind::Battlefield
        && !ctx.has_object_target
        && (!ctx.in_trigger || ctx.self_antecedent)
    {
        let mut without_zones = normalized.clone();
        without_zones.zones.clear();
        if without_zones == v2::ObjectFilter::default() {
            let sz = lower_source_zone_filter(normalized.zones[0])?;
            return Ok(rc_ge_one(EngineValueExpr::SourceState(
                SourceStateExpr::EnteredFromZone(sz),
            )));
        }
    }

    let filter = &normalized;

    let forbidden_only_extras = filter.all_types.is_empty()
        && filter.any_types.is_empty()
        && !filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.subtypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.zones.is_empty()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && filter.predicates.is_empty();

    if forbidden_only_extras && effective_controller == v2::PlayerRef::You {
        let excluded_opt = if filter.forbidden_types == ast::CardTypeMask::LAND {
            Some(EngineValueExpr::PlayerStat(
                PlayerStatExpr::LandsEnteredThisTurn(ResolvingPlayer::Controller),
            ))
        } else {
            let forb = crate::v2_lowering::atoms::lower_card_type_set(filter.forbidden_types);
            if forb.len() == 1
                && let Some(ct) = forb.into_iter().next()
            {
                Some(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::EnteredTypeThisTurn(ct),
                ))
            } else {
                None
            }
        };
        if let Some(excluded) = excluded_opt {
            let complement_entered = EngineValueExpr::Sub(
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::EnteredPermanentThisTurn,
                )),
                Box::new(excluded),
            );
            let count_expr = if exclude_self {
                subtract_self_entered_contribution(complement_entered, filter, ctx)?
            } else {
                complement_entered
            };
            return Ok(rc_ge_u16(count_expr, min_count));
        }
    }

    let is_token_only = filter.all_types.is_empty()
        && filter.any_types.is_empty()
        && filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.subtypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.zones.is_empty()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_some()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && filter.predicates.is_empty();

    if is_token_only && effective_controller == v2::PlayerRef::You {
        let base = if filter.token == Some(true) {
            EngineValueExpr::PlayerStat(PlayerStatExpr::CreatedTokensThisTurn)
        } else {
            EngineValueExpr::Sub(
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::EnteredPermanentThisTurn,
                )),
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CreatedTokensThisTurn,
                )),
            )
        };
        let count_expr = if exclude_self {
            subtract_self_entered_contribution(base, filter, ctx)?
        } else {
            base
        };
        return Ok(rc_ge_u16(count_expr, min_count));
    }

    let plain_no_extras = filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.subtypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.zones.is_empty()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && filter.predicates.is_empty();

    if plain_no_extras {
        let is_land = (filter.all_types == ast::CardTypeMask::LAND && filter.any_types.is_empty())
            || (filter.any_types == ast::CardTypeMask::LAND && filter.all_types.is_empty());
        let is_creature = (filter.all_types == ast::CardTypeMask::CREATURE
            && filter.any_types.is_empty())
            || (filter.any_types == ast::CardTypeMask::CREATURE && filter.all_types.is_empty());

        if is_land {
            if !exclude_self
                && effective_controller == v2::PlayerRef::AnyOpponent
                && let Ok(n) = u8::try_from(min_count)
            {
                return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(n),
                )));
            }
            let rp = lower_world_resolving_player(effective_controller, ctx)?;
            let base = EngineValueExpr::PlayerStat(PlayerStatExpr::LandsEnteredThisTurn(rp));
            if exclude_self {
                if effective_controller != v2::PlayerRef::You {
                    if ctx.in_trigger {
                        let needed = min_count.checked_add(1).ok_or(LoweringError::Unsupported(
                            "v2:cond:filtered-entered-this-turn",
                        ))?;
                        return Ok(rc_ge_u16(base, needed));
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:cond:filtered-entered-this-turn",
                    ));
                }
                let count_expr = subtract_self_entered_contribution(base, filter, ctx)?;
                return Ok(rc_ge_u16(count_expr, min_count));
            }
            return Ok(rc_ge_u16(base, min_count));
        }
        if !exclude_self
            && effective_controller == v2::PlayerRef::AnyOpponent
            && is_creature
            && min_count == 1
        {
            return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::CreatureEntered),
            )));
        }
        if effective_controller == v2::PlayerRef::You {
            let base_opt = if filter.all_types.is_empty() && filter.any_types.is_empty() {
                Some(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::EnteredPermanentThisTurn,
                ))
            } else {
                let all = crate::v2_lowering::atoms::lower_card_type_set(filter.all_types);
                let any = crate::v2_lowering::atoms::lower_card_type_set(filter.any_types);
                if all.len() == 1
                    && any.is_empty()
                    && let Some(ct) = all.iter().next().copied()
                {
                    Some(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::EnteredTypeThisTurn(ct),
                    ))
                } else if any.len() == 1
                    && all.is_empty()
                    && let Some(ct) = any.into_iter().next()
                {
                    Some(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::EnteredTypeThisTurn(ct),
                    ))
                } else {
                    None
                }
            };
            if let Some(base) = base_opt {
                let count_expr = if exclude_self {
                    subtract_self_entered_contribution(base, filter, ctx)?
                } else {
                    base
                };
                return Ok(rc_ge_u16(count_expr, min_count));
            }
        }
    }

    let trigger_exclude_self_ok = !exclude_self
        || !ctx.in_trigger
        || (effective_controller == v2::PlayerRef::You
            && (ctx.self_antecedent || ctx.trigger_has_participant));
    let mut normalized_bf = normalized.clone();
    if normalized_bf.zones.len() == 1 && normalized_bf.zones[0].zone == v2::ZoneKind::Battlefield {
        let z = normalized_bf.zones.remove(0);
        if let Some(req_ctrl) = zone_owner_to_bf_controller(z.owner) {
            if normalized_bf.controller.is_none() {
                normalized_bf.controller = Some(req_ctrl);
            }
        } else if !matches!(
            z.owner,
            v2::ZoneOwner::Default
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer
        ) {
            normalized_bf.zones.push(z);
        }
    }
    if normalized_bf.zones.is_empty() && trigger_exclude_self_ok {
        let mut entered_filter = normalized_bf;
        if exclude_self {
            entered_filter.flags.0 |= v2::FilterFlags::EXCLUDE_SELF.0;
        }
        if effective_controller == v2::PlayerRef::AnyPlayer && !exclude_self {
            let ef = lower_object_filter(&entered_filter, ctx)?.entered_this_turn();
            return Ok(rc_ge_u16(EngineValueExpr::count_battlefield(ef), min_count));
        }
        if effective_controller == v2::PlayerRef::AnyOpponent && !exclude_self {
            if matches!(
                entered_filter.controller,
                Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
            ) {
                entered_filter.controller = None;
            }
            let ef = lower_object_filter(&entered_filter, ctx)?.entered_this_turn();
            return Ok(rc_ge_u16(
                EngineValueExpr::OpponentMaxCount {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(ef),
                },
                min_count,
            ));
        }
        let rp = match effective_controller {
            v2::PlayerRef::You => ResolvingPlayer::Controller,
            other => lower_world_resolving_player(other, ctx)?,
        };
        if (effective_controller == v2::PlayerRef::You
            && entered_filter.controller == Some(ast::ControllerRelation::You))
            || (effective_controller == v2::PlayerRef::ThatPlayer
                && entered_filter.controller == Some(ast::ControllerRelation::ThatPlayer))
        {
            entered_filter.controller = None;
        }
        let ef = lower_object_filter(&entered_filter, ctx)?;
        return Ok(rc_ge_u16(
            EngineValueExpr::PlayerStat(PlayerStatExpr::FilteredEnteredThisTurn {
                player: rp,
                filter: Box::new(ef),
            }),
            min_count,
        ));
    }

    if ctx.in_trigger && min_count == 1 && filter.zones.len() == 1 {
        let origin = match filter.zones[0].zone {
            v2::ZoneKind::Graveyard => Some(SourceZoneKind::Graveyard),
            v2::ZoneKind::Exile => Some(SourceZoneKind::Exile),
            v2::ZoneKind::Hand => Some(SourceZoneKind::Hand),
            v2::ZoneKind::Library => Some(SourceZoneKind::Library),
            _ => None,
        };
        if let Some(origin_zone) = origin {
            return Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectEntryProvenance {
                        subject: MatchObjectRef::TriggerSubject,
                        kind: EntryProvenanceKind::EnteredOrCastFrom(origin_zone),
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))));
        }
    }

    if !plain_no_extras {
        return Err(LoweringError::Unsupported(
            "v2:cond:filtered-entered-this-turn",
        ));
    }

    Err(LoweringError::Unsupported(
        "v2:cond:permanent-entered-this-turn",
    ))
}

fn lower_condition_flag(
    flag: v2::ConditionFlag,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match flag {
        v2::ConditionFlag::PermanentDiedThisTurn => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(EngineObjectFilter::any()),
                from_battlefield_only: true,
                controller: None,
            },
        ))),
        v2::ConditionFlag::PermanentLeftThisTurn => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::PermanentLeftBattlefieldThisTurn,
        ))),
        v2::ConditionFlag::HasCitysBlessing => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::ControllerHasDesignation(
                spellwake_engine::characteristics::ThresholdDesignation::CitysBlessing,
            ),
        ))),
        v2::ConditionFlag::HasInitiative => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::HasInitiative,
        ))),
        v2::ConditionFlag::GiftWasPromised => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::GiftPromised,
        ))),
        v2::ConditionFlag::WasBargained => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::Bargained,
        ))),
        v2::ConditionFlag::WonCoinFlip => Ok(rc_ge_one(EngineValueExpr::EventValue(
            EventValueKind::LastCoinFlipWon,
        ))),
        v2::ConditionFlag::TributeNotPaid => Ok(rc_eq_zero(EngineValueExpr::SourceState(
            SourceStateExpr::TributePaid,
        ))),
        v2::ConditionFlag::AdditionalCostPaid => Ok(rc_ge_one(EngineValueExpr::EventValue(
            EventValueKind::AdditionalCostPaid,
        ))),
        v2::ConditionFlag::ManaSpentNoColor => Ok(rc_eq_zero(EngineValueExpr::SourceState(
            SourceStateExpr::ColorsSpentToCast,
        ))),
        v2::ConditionFlag::IsFirstCombatPhase => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::CombatPhasesThisTurn),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(RulesInteger::from(1)),
        }),
        v2::ConditionFlag::PaidEmergeCost => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::PaidEmergeCost,
        ))),
        v2::ConditionFlag::ControlsSelf => Ok(rc_ge_one(EngineValueExpr::object_matches(
            MatchObjectRef::AbilitySource,
            EngineObjectFilter::any().controlled(),
        ))),
        v2::ConditionFlag::IsYourTurn => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::PlayerIsActivePlayer(ResolvingPlayer::Controller),
        ))),
        v2::ConditionFlag::IsDay => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::DayNightState),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(RulesInteger::from(1)),
        }),
        v2::ConditionFlag::IsNight => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::DayNightState),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(RulesInteger::from(2)),
        }),
        v2::ConditionFlag::CreatureAttackingYou => {
            Ok(rc_ge_one(EngineValueExpr::CountAttackingController))
        }
        v2::ConditionFlag::CardsExiledWithSelf => Ok(rc_ge_one(EngineValueExpr::Count {
            zone: ValueZone::LinkedExile,
            filter: Box::new(EngineObjectFilter::any()),
            controller_scope: None,
        })),
        v2::ConditionFlag::NoCreaturesAttackedThisTurn => Ok(rc_eq_zero(
            EngineValueExpr::PlayerStat(PlayerStatExpr::AttackedMatchingThisTurn {
                players: AffectedPlayers::EachPlayer,
                filter: Box::new(EngineObjectFilter::creature()),
            }),
        )),
        v2::ConditionFlag::NoCreaturesOnBattlefield => Ok(rc_eq_zero(
            EngineValueExpr::count_battlefield(EngineObjectFilter::creature()),
        )),
        v2::ConditionFlag::WasKicked => Ok(rc_ge_one(EngineValueExpr::EventValue(
            EventValueKind::KickerCount(0),
        ))),
        v2::ConditionFlag::WasCastFromHand => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::WasCast {
                by_controller: false,
                from_hand: true,
            },
        ))),
        v2::ConditionFlag::YouCastIt => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::WasCast {
                by_controller: true,
                from_hand: false,
            },
        ))),
        v2::ConditionFlag::CastDuringYourMainPhase => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::CastDuringMainPhase,
        ))),
        v2::ConditionFlag::CastAsInstantOnly => {
            Err(LoweringError::Unsupported("v2:cond:cast-as-instant-only"))
        }
        v2::ConditionFlag::SpellWarpedThisTurn => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::AnySpellWarpedThisTurn,
        ))),
        v2::ConditionFlag::EvidenceWasCollected => Ok(rc_ge_one(EngineValueExpr::SourceState(
            SourceStateExpr::EvidenceCollected,
        ))),
        v2::ConditionFlag::ControlledTargetPermanent => {
            Ok(rc_ge_one(EngineValueExpr::LastActionMatchingCount(
                Box::new(EngineObjectFilter::any().controlled()),
            )))
        }
        v2::ConditionFlag::IsTheirTurn | v2::ConditionFlag::IsNotTheirTurn => {
            let role = if ctx.in_loop_player {
                ResolvingPlayer::LoopPlayer
            } else if let Some(rp) = ctx.last_player_target {
                rp
            } else if ctx.in_trigger {
                if ctx.trigger_has_participant {
                    ResolvingPlayer::UniqueRelatedPlayer
                } else {
                    ResolvingPlayer::TriggerSubjectController
                }
            } else if ctx.has_object_target {
                ResolvingPlayer::TargetController
            } else {
                return Err(LoweringError::Unsupported("v2:cond:their-turn"));
            };
            let expr = EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerIsActivePlayer(role));
            if matches!(flag, v2::ConditionFlag::IsTheirTurn) {
                Ok(rc_ge_one(expr))
            } else {
                Ok(rc_eq_zero(expr))
            }
        }
        v2::ConditionFlag::HasEnduringStory => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::ControllerHasDesignation(
                spellwake_engine::characteristics::ThresholdDesignation::EnduringStory,
            ),
        ))),
        v2::ConditionFlag::CastUsingTeamwork => Ok(rc_ge_one(EngineValueExpr::EventValue(
            EventValueKind::AdditionalCostPaid,
        ))),
        v2::ConditionFlag::FirstTimeEachTurn => Err(LoweringError::Unsupported(
            "v2:cond:flag:first-time-each-turn",
        )),
        v2::ConditionFlag::IsNotManaAbility => Err(LoweringError::Unsupported(
            "v2:cond:flag:is-not-mana-ability",
        )),
        v2::ConditionFlag::LesserManaValueSpell => {
            // CR 601.2 / 202.3: candidate revealed card must be a nonland card (castable spell)
            // with mana value strictly less than the triggering spell's mana value.
            let is_nonland = rc_ge_one(EngineValueExpr::object_matches(
                MatchObjectRef::RevealedTop,
                EngineObjectFilter::nonland(),
            ));
            let lesser_mv = ResolutionCondition {
                left: EngineValueExpr::ObjectStat {
                    subject: ValueObjectRef::RevealedTop,
                    stat: ObjectStatKind::ManaValue,
                },
                comparison: Comparison::Less,
                right: EngineValueExpr::ObjectStat {
                    subject: ValueObjectRef::TriggeringSpell,
                    stat: ObjectStatKind::ManaValue,
                },
            };
            Ok(rc_and(is_nonland, lesser_mv))
        }
        v2::ConditionFlag::NoOtherCreatureHasGreaterPower => {
            let other_creatures = EngineObjectFilter::creature().other_than_ability_source();
            Ok(rc_or(
                rc_eq_zero(EngineValueExpr::count_battlefield(other_creatures)),
                ResolutionCondition {
                    left: EngineValueExpr::ObjectStat {
                        subject: ValueObjectRef::AbilitySource,
                        stat: ObjectStatKind::Power,
                    },
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::Aggregate {
                        filter: Box::new(other_creatures),
                        stat: ObjectStatKind::Power,
                        op: StatAggregate::Max,
                    },
                },
            ))
        }
        v2::ConditionFlag::CreatureCardPutIntoGraveyardThisTurn => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(EngineObjectFilter::creature()),
                from_battlefield_only: false,
                controller: Some(ResolvingPlayer::Controller),
            }),
        )),
        // --- Stage 4B Pillar 5 ---
        v2::ConditionFlag::CoinCameUpHeads => Ok(rc_ge_one(EngineValueExpr::EventValue(
            EventValueKind::LastCoinFlipWon,
        ))),
        v2::ConditionFlag::CastOrActivatedFromGraveyardThisTurn => Ok(rc_or(
            rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players: AffectedPlayers::One(ResolvingPlayer::Controller),
                    filter: Box::new(EngineObjectFilter::any()),
                    from_zone: Some(SourceZoneFilter::AnyGraveyard),
                },
            )),
            rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(ResolvingPlayer::Controller),
            )),
        )),
        v2::ConditionFlag::CardsPutIntoExileThisTurn => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::CardsExiledThisTurn,
        ))),
        v2::ConditionFlag::ActivatedLoyaltyAbilityThisTurn => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::LoyaltyActivatedThisTurn),
        )),
        v2::ConditionFlag::HaventActivatedExhaustThisTurn => Ok(rc_eq_zero(
            EngineValueExpr::PlayerStat(PlayerStatExpr::ExhaustActivatedThisTurn),
        )),
        v2::ConditionFlag::IsDefendingPlayer => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::ControllerIsDefending,
        ))),
        v2::ConditionFlag::WonAllCoinFlips => Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
            TurnEventQuery::new(
                TurnEventMetric::LastCoinFlipsMatch {
                    heads: true,
                    min_count: 1,
                },
                AffectedPlayers::One(ResolvingPlayer::Controller),
                TurnEventAggregate::Sum,
            ),
        )))),
        v2::ConditionFlag::HasAnotherUnattackedOpponent => {
            let attacker = if ctx.in_trigger && ctx.trigger_has_participant {
                ResolvingPlayer::UniqueRelatedPlayer
            } else {
                ResolvingPlayer::ActivePlayer
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::HasAnotherUnattackedOpponent,
                    AffectedPlayers::One(attacker),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionFlag::StartedTurnUntapped => Ok(rc_ge_one(EngineValueExpr::object_matches(
            MatchObjectRef::AbilitySource,
            EngineObjectFilter::any().with_turn_history(
                spellwake_engine::program::ObjectTurnHistory::StartedTurnUntapped,
            ),
        ))),
        v2::ConditionFlag::SnowManaOfSpellColorSpent => {
            let subj = if ctx.in_trigger {
                MatchObjectRef::TriggerSubject
            } else {
                MatchObjectRef::AbilitySource
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectEntryProvenance {
                        subject: subj,
                        kind: EntryProvenanceKind::WasCastWithSnowManaOfOwnColor,
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionFlag::LifePaidToActivate => Ok(rc_ge_one(EngineValueExpr::StateTrackInt(
            Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: "last_activated_ability_life_paid".to_owned(),
            }),
        ))),
        v2::ConditionFlag::BentAllFourElementsThisTurn => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::DistinctElementalBendsThisTurn),
            comparison: Comparison::GreaterOrEqual,
            right: EngineValueExpr::literal(4),
        }),
        v2::ConditionFlag::YouControlAllListed => {
            let Some(filters) = ctx.listed_control_filters.as_ref() else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:flag:unsupported-pillar5",
                ));
            };
            if filters.len() < 2 {
                return Err(LoweringError::Unsupported(
                    "v2:cond:flag:unsupported-pillar5",
                ));
            }
            let mut iter = filters.iter().map(|f| {
                rc_ge_one(EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(*f),
                    controller_scope: None,
                })
            });
            let first = iter.next().ok_or(LoweringError::Unsupported(
                "v2:cond:flag:unsupported-pillar5",
            ))?;
            Ok(iter.fold(first, rc_and))
        }
        v2::ConditionFlag::NotStartingPlayer => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::IsStartingPlayer(
                ResolvingPlayer::Controller,
            )),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(0),
        }),
        v2::ConditionFlag::AllExiledCardsChosen
        | v2::ConditionFlag::CanMakeExchange
        | v2::ConditionFlag::CastAnotherSpellWithSameNameThisGame
        | v2::ConditionFlag::AllDefendingCreaturesBlockSelf => Err(LoweringError::Unsupported(
            "v2:cond:flag:unsupported-pillar5",
        )),
        v2::ConditionFlag::HaventAddedManaWithThisAbility => Ok(ResolutionCondition {
            left: EngineValueExpr::SourceState(
                spellwake_engine::program::SourceStateExpr::AbilityResolvedCountThisTurn,
            ),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(0),
        }),
        v2::ConditionFlag::PermanentEnteredFaceDownThisTurn => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::PermanentEnteredFaceDownThisTurn,
            )),
        )),
        v2::ConditionFlag::TurnedPermanentFaceUpThisTurn => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::TurnedPermanentFaceUpThisTurn,
            )),
        )),
        v2::ConditionFlag::NotDealtCombatDamageSinceLastTurn => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::DealtCombatDamageSinceLastTurn,
            )),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(0),
        }),
        v2::ConditionFlag::TwoCreaturesPutOntoBattlefieldThisWay => Ok(rc_ge_u16(
            EngineValueExpr::EventValue(EventValueKind::LastActionCount),
            2,
        )),
        v2::ConditionFlag::ScriedOrSurveilledThisTurn => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::ScriedOrSurveilledThisTurn,
            )),
        )),
        v2::ConditionFlag::OpponentSearchedLibraryThisTurn => Ok(rc_ge_one(
            EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentStatThisTurn(
                spellwake_engine::program::OpponentTurnStat::SearchedLibrary,
            )),
        )),
        v2::ConditionFlag::IsFirstSpellCastThisGame => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::SpellsCastThisGame,
            )),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(0),
        }),
        v2::ConditionFlag::AnotherPlayerSpentManaToCast => Err(LoweringError::Unsupported(
            "v2:cond:flag:another-player-spent-mana-to-cast",
        )),
        v2::ConditionFlag::WasMonarchAtTurnStart => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::WasMonarchAtTurnStart,
            ),
        ))),
        v2::ConditionFlag::PlayedOrCastOutsideHandThisTurn => Ok(rc_ge_one(EngineValueExpr::Sub(
            Box::new(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControllerSpellsCastThisTurn,
            )),
            Box::new(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CastSpellsFromHandThisTurn,
            )),
        ))),
        v2::ConditionFlag::AttackedPlayerIsPoisoned => {
            Ok(rc_ge_one(EngineValueExpr::CounterCount {
                subject: CounterSubjectRef::PlayerCounter(
                    ResolvingPlayer::DefendingPlayer,
                    spellwake_engine::effects::CounterKind::Poison,
                ),
                kind: Some(spellwake_engine::effects::CounterKind::Poison),
            }))
        }
        v2::ConditionFlag::NoOnePutCardOntoBattlefield => {
            Ok(rc_eq_zero(EngineValueExpr::object_matches(
                MatchObjectRef::LastMovedToBattlefield,
                EngineObjectFilter::any(),
            )))
        }
        v2::ConditionFlag::IsYourCombatPhase => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::IsInPhase {
                phase: PhaseCheck::Combat,
                player: Some(ResolvingPlayer::Controller),
            },
        ))),
        v2::ConditionFlag::BothCoinsHeads => Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
            TurnEventQuery::new(
                TurnEventMetric::LastCoinFlipsMatch {
                    heads: true,
                    min_count: 2,
                },
                AffectedPlayers::One(ResolvingPlayer::Controller),
                TurnEventAggregate::Sum,
            ),
        )))),
        v2::ConditionFlag::BothCoinsTails => Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
            TurnEventQuery::new(
                TurnEventMetric::LastCoinFlipsMatch {
                    heads: false,
                    min_count: 2,
                },
                AffectedPlayers::One(ResolvingPlayer::Controller),
                TurnEventAggregate::Sum,
            ),
        )))),
        v2::ConditionFlag::TwoOrMoreExiledSameName => Ok(rc_ge_one(EngineValueExpr::TurnEvent(
            Box::new(TurnEventQuery::new(
                TurnEventMetric::LastActionPairShares {
                    property: spellwake_engine::program::SharedObjectProperty::Name,
                    nonland_only: false,
                },
                AffectedPlayers::One(ResolvingPlayer::Controller),
                TurnEventAggregate::Sum,
            )),
        ))),
        v2::ConditionFlag::ThatPlayerIsYou => {
            let rp = lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:cond-flag"))?;
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::SamePlayer {
                        other: ResolvingPlayer::Controller,
                    },
                    AffectedPlayers::One(rp),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::ConditionFlag::NoCreatureGotVotes => {
            let Some(slot) = ctx.vote_most_binding else {
                return Err(LoweringError::Unsupported("v2:stage4c:cond-flag"));
            };
            Ok(rc_eq_zero(EngineValueExpr::BoundCount {
                binding: slot,
                filter: None,
            }))
        }
        v2::ConditionFlag::WonBidding => Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: "controller_won_bid".to_owned(),
            },
        )))),
        v2::ConditionFlag::ChoicesMatch => Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: "secret_choices_match".to_owned(),
            },
        )))),
        v2::ConditionFlag::IsFirstEndStepOfTurn => Ok(ResolutionCondition {
            left: EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::StepCountThisTurn(spellwake_engine::turn::Step::End),
                AffectedPlayers::One(ResolvingPlayer::Controller),
                TurnEventAggregate::Sum,
            ))),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(RulesInteger::from(1)),
        }),
        v2::ConditionFlag::PlayersTiedForFewest if ctx.bindings.has_secret_number_choice => {
            Ok(ResolutionCondition {
                left: EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Global,
                        name: "secret_chose_min_count".to_owned(),
                    },
                )),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(RulesInteger::from(2)),
            })
        }
        v2::ConditionFlag::PlayersTiedForFewest => {
            Err(LoweringError::Unsupported("v2:stage4c:cond-flag"))
        }
        v2::ConditionFlag::BothTargetsStillLegal
        | v2::ConditionFlag::PlayerDoesEither
        | v2::ConditionFlag::FaceUpDuringDraft
        | v2::ConditionFlag::WasEmbalmed
        | v2::ConditionFlag::CardsTiedForGreatest
        | v2::ConditionFlag::SpellOrAbilityHasXInCost
        | v2::ConditionFlag::TwoOrMorePlayersTiedForGreatest => {
            Err(LoweringError::Unsupported("v2:stage4c:cond-flag"))
        }
        // This refers to the entering spell and is consumed by the entry trigger.
        v2::ConditionFlag::ItEmerged => Err(LoweringError::Unsupported("v2:emerged-outside-entry")),
        v2::ConditionFlag::NotPutOntoBattlefieldWithThisAbility => {
            let Some(bf_slot) = ctx.last_moved_to_zone(v2::ZoneKind::Battlefield) else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:flag:not-put-by-this-ability",
                ));
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::BoundCount {
                    binding: bf_slot,
                    filter: None,
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::ConditionFlag::YouAreOneOfThosePlayers => {
            Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ),
                    )),
                    name: "secret_chose_max".to_owned(),
                },
            ))))
        }
        v2::ConditionFlag::IsCombatPhase => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::IsInPhase {
                phase: spellwake_engine::program::PhaseCheck::Combat,
                player: None,
            },
        ))),
        v2::ConditionFlag::IsMainPhase => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::IsInPhase {
                phase: spellwake_engine::program::PhaseCheck::Main,
                player: None,
            },
        ))),
        v2::ConditionFlag::WasStartingPlayer => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
            PlayerStatExpr::IsStartingPlayer(ResolvingPlayer::Controller),
        ))),
        v2::ConditionFlag::EveryCardInPoolStartedInLibraryOrCommandZone => {
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::AllPoolCardsInLibraryOrCommand(ResolvingPlayer::Controller),
            )))
        }
        v2::ConditionFlag::RolledDoubles => Ok(rc_ge_one(EngineValueExpr::StateTrackInt(
            Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: "last_roll_doubles".to_owned(),
            }),
        ))),
        v2::ConditionFlag::DieRollTotalMatchesEarlierRollThisTurn => {
            Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Global,
                    name: "last_roll_matched_earlier_this_turn".to_owned(),
                },
            ))))
        }
    }
}

fn lower_player_check_condition(
    player: v2::PlayerRef,
    kind: v2::PlayerConditionKind,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match kind {
        v2::PlayerConditionKind::AttackedThisTurn => match player {
            v2::PlayerRef::You => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControllerAttackedThisTurn,
            ))),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::Attacked),
            ))),
            v2::PlayerRef::AnyPlayer => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::AttackedMatchingThisTurn {
                    players: AffectedPlayers::EachPlayer,
                    filter: Box::new(EngineObjectFilter::creature()),
                },
            ))),
            v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachPlayer
            | v2::PlayerRef::EachOtherPlayer
            | v2::PlayerRef::EachOtherOpponent => Err(LoweringError::Unsupported(
                "v2:cond:player:attacked-this-turn-quantifier",
            )),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::AttackedMatchingThisTurn {
                        players: AffectedPlayers::One(rp),
                        filter: Box::new(EngineObjectFilter::creature()),
                    },
                )))
            }
        },
        v2::PlayerConditionKind::IsMonarch => match player {
            v2::PlayerRef::You => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControllerIsMonarch,
            ))),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentIsMonarch,
            ))),
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(rc_eq_zero(
                EngineValueExpr::PlayerStat(PlayerStatExpr::NoMonarch),
            )),
            other => {
                let rp = lower_world_resolving_player(other, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:cond:player:monarch"))?;
                Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::IsMonarch,
                        AffectedPlayers::One(rp),
                        TurnEventAggregate::Sum,
                    ),
                ))))
            }
        },
        v2::PlayerConditionKind::HasFullParty => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:cond:player:full-party"));
            }
            let roles = lookup_party_roles(ctx)?;
            Ok(rc_ge_u16(EngineValueExpr::PartyCount(Box::new(roles)), 4))
        }
        v2::PlayerConditionKind::Poisoned => match player {
            v2::PlayerRef::You => Ok(rc_ge_one(EngineValueExpr::CounterCount {
                subject: CounterSubjectRef::ControllerPoison,
                kind: Some(spellwake_engine::effects::CounterKind::Poison),
            })),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::AnyOpponentPoisoned,
            ))),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::CounterCount {
                    subject: CounterSubjectRef::PlayerCounter(
                        rp,
                        spellwake_engine::effects::CounterKind::Poison,
                    ),
                    kind: Some(spellwake_engine::effects::CounterKind::Poison),
                }))
            }
        },
        v2::PlayerConditionKind::CardsLeftGraveyardThisTurn => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:cards-left-gy-other",
                ));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CardsLeftGraveyardThisTurn,
            )))
        }
        v2::PlayerConditionKind::LandEnteredThisTurn => match player {
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(1),
            ))),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::LandsEnteredThisTurn(rp),
                )))
            }
        },
        v2::PlayerConditionKind::CompletedDungeon => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:completed-dungeon-other",
                ));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CompletedDungeons,
            )))
        }
        v2::PlayerConditionKind::DescendedThisTurn => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:cond:player:descended-other"));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DescendedThisTurn,
            )))
        }
        v2::PlayerConditionKind::CastSpellFromHandThisTurn => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:cast-from-hand-other",
                ));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CastSpellsFromHandThisTurn,
            )))
        }
        v2::PlayerConditionKind::ControlsCommander => match player {
            v2::PlayerRef::You => Ok(rc_ge_one(EngineValueExpr::count_battlefield(
                EngineObjectFilter::any().controlled().commander(),
            ))),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::OpponentMaxCount {
                zone: ValueZone::Battlefield,
                filter: Box::new(EngineObjectFilter::any().commander()),
            })),
            v2::PlayerRef::EachOpponent => Ok(rc_ge_one(EngineValueExpr::OpponentMinCount {
                zone: ValueZone::Battlefield,
                filter: Box::new(EngineObjectFilter::any().commander()),
            })),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::count_player_battlefield(
                    rp,
                    EngineObjectFilter::any().commander(),
                )))
            }
        },
        v2::PlayerConditionKind::CommittedCrimeThisTurn => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:cond:player:crime-other"));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CommittedCrimeThisTurn,
            )))
        }
        v2::PlayerConditionKind::HasBegunExtraTurnThisGame => {
            let rp = lower_world_resolving_player(player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::ExtraTurnsBegunThisGame,
                ),
            )))
        }
        v2::PlayerConditionKind::LostLifeLastTurn => match player {
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentLostLifeLastTurn,
            ))),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::PlayerLifeLostLastTurn(rp),
                )))
            }
        },
        v2::PlayerConditionKind::LostLifeThisTurn => match player {
            v2::PlayerRef::You => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControllerLifeLostThisTurn,
            ))),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::LostLife),
            ))),
            v2::PlayerRef::EachOtherPlayer => Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::LifeLost,
                    AffectedPlayers::EachOtherPlayer,
                    TurnEventAggregate::Max,
                ),
            )))),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::LifeLost,
                        AffectedPlayers::One(rp),
                        TurnEventAggregate::Sum,
                    ),
                ))))
            }
        },
        v2::PlayerConditionKind::PlayedLandThisTurn => match player {
            v2::PlayerRef::You => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayedLandThisTurn,
            ))),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::PlayedLand),
            ))),
            _ => Err(LoweringError::Unsupported(
                "v2:cond:player:played-land-other",
            )),
        },
        v2::PlayerConditionKind::NoOpponentHasMoreLifeThan => {
            let rp = lower_world_resolving_player(player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayerHasMostLife {
                    player: rp,
                    allow_tie: true,
                },
            )))
        }
        v2::PlayerConditionKind::ControlsMostCreatures => {
            let rp = lower_world_resolving_player(player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayerControlsMost {
                    player: rp,
                    zone: ValueZone::Battlefield,
                    filter: Box::new(EngineObjectFilter::creature()),
                    allow_tie: false,
                },
            )))
        }
        v2::PlayerConditionKind::DealtDamageThisWay => match player {
            v2::PlayerRef::AnyPlayer => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::DealtDamageThisWay {
                    combat_only: false,
                    player_only: true,
                    opponent_only: false,
                },
            ))),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::DealtDamageThisWay {
                    combat_only: false,
                    player_only: true,
                    opponent_only: true,
                },
            ))),
            _ => Err(LoweringError::Unsupported(
                "v2:cond:player:dealt-damage-this-way",
            )),
        },
        v2::PlayerConditionKind::DealtDamageThisTurn { combat_only } => match player {
            v2::PlayerRef::AnyOpponent if combat_only => Ok(rc_ge_one(
                EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentsDealtCombatDamageThisTurn),
            )),
            v2::PlayerRef::AnyOpponent if !combat_only => Ok(rc_ge_one(
                EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentDealtDamageThisTurn {
                    noncombat_only: false,
                }),
            )),
            other => {
                let (players, aggregate) = match other {
                    v2::PlayerRef::AnyPlayer => {
                        (AffectedPlayers::EachPlayer, TurnEventAggregate::Max)
                    }
                    p => (
                        lower_world_affected_players(p, ctx)?,
                        TurnEventAggregate::Sum,
                    ),
                };
                Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::DamageDealtToPlayer {
                            combat_only,
                            noncombat_only: false,
                            source_filter: None,
                            any_recipient: false,
                        },
                        players,
                        aggregate,
                    ),
                ))))
            }
        },
        v2::PlayerConditionKind::LifeAboveStarting { margin } => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:life-above-starting-other",
                ));
            }
            let threshold = EngineValueExpr::Add(
                Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(
                    ResolvingPlayer::Controller,
                ))),
                Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                    margin,
                )))),
            );
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                comparison: Comparison::GreaterOrEqual,
                right: threshold,
            })
        }
        v2::PlayerConditionKind::AttackedWithCount { min_count } => match player {
            v2::PlayerRef::You => Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::AttackingCreaturesThisTurn),
                min_count,
            )),
            v2::PlayerRef::AnyOpponent if min_count == 1 => {
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentStatThisTurn(OpponentTurnStat::Attacked),
                )))
            }
            v2::PlayerRef::AnyPlayer if min_count == 1 => Ok(rc_ge_one(
                EngineValueExpr::PlayerStat(PlayerStatExpr::AttackedMatchingThisTurn {
                    players: AffectedPlayers::EachPlayer,
                    filter: Box::new(EngineObjectFilter::creature()),
                }),
            )),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::AttackedWith { filter: None },
                    AffectedPlayers::EachOpponent,
                    TurnEventAggregate::Max,
                ))),
                min_count,
            )),
            v2::PlayerRef::AnyPlayer => Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::AttackedWith { filter: None },
                    AffectedPlayers::EachPlayer,
                    TurnEventAggregate::Max,
                ))),
                min_count,
            )),
            v2::PlayerRef::EachOpponent => Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::AttackedWith { filter: None },
                    AffectedPlayers::EachOpponent,
                    TurnEventAggregate::Min,
                ))),
                min_count,
            )),
            v2::PlayerRef::EachPlayer => Ok(rc_ge_u16(
                EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::AttackedWith { filter: None },
                    AffectedPlayers::EachPlayer,
                    TurnEventAggregate::Min,
                ))),
                min_count,
            )),
            v2::PlayerRef::EachOtherPlayer | v2::PlayerRef::EachOtherOpponent => Err(
                LoweringError::Unsupported("v2:cond:player:attacked-with-count-quantifier"),
            ),
            other => {
                let rp = lower_world_resolving_player(other, ctx)?;
                Ok(rc_ge_u16(
                    EngineValueExpr::PlayerStat(PlayerStatExpr::AttackedMatchingThisTurn {
                        players: AffectedPlayers::One(rp),
                        filter: Box::new(EngineObjectFilter::creature()),
                    }),
                    min_count,
                ))
            }
        },
        v2::PlayerConditionKind::AttackedThisStep => {
            let role = lower_world_resolving_player(player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    role,
                    spellwake_engine::program::TrackedPlayerStat::AttackedThisStep,
                ),
            )))
        }
        v2::PlayerConditionKind::PlayedFromExileThisTurn => {
            let (players, aggregate) = match player {
                v2::PlayerRef::AnyOpponent => {
                    (AffectedPlayers::EachOpponent, TurnEventAggregate::Max)
                }
                v2::PlayerRef::AnyPlayer => (AffectedPlayers::EachPlayer, TurnEventAggregate::Max),
                other => (
                    lower_world_affected_players(other, ctx)?,
                    TurnEventAggregate::Sum,
                ),
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(TurnEventMetric::PlayedFromExile, players, aggregate),
            ))))
        }
        v2::PlayerConditionKind::NoOtherCreaturesAttacking => {
            let combat_filter = match player {
                v2::PlayerRef::ThatPlayer | v2::PlayerRef::DefendingPlayer if ctx.in_trigger => {
                    CombatFilter::AttackingRelatedPlayer
                }
                v2::PlayerRef::You => CombatFilter::AttackingController,
                v2::PlayerRef::AnyOpponent => CombatFilter::AttackingOpponent,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:player:no-other-attacking",
                    ));
                }
            };
            let mut clause = ObjectClause::creature();
            clause.combat = combat_filter;
            clause.source_relation = if ctx.in_trigger {
                spellwake_engine::program::SourceRelation::OtherThanTriggerSubject
            } else {
                spellwake_engine::program::SourceRelation::OtherThanAbilitySource
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(EngineObjectFilter::Clause(clause)),
                    controller_scope: None,
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(RulesInteger::from(0)),
            })
        }
        v2::PlayerConditionKind::AttackedWithTotalPower { min_power } => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:attacked-total-power",
                ));
            }
            Ok(ResolutionCondition {
                left: EngineValueExpr::Aggregate {
                    filter: Box::new(EngineObjectFilter::creature().controlled().attacking()),
                    stat: ObjectStatKind::Power,
                    op: StatAggregate::Sum,
                },
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(RulesInteger::from(i64::from(min_power))),
            })
        }
        v2::PlayerConditionKind::SurveilledThisTurn => {
            let (players, aggregate) = match player {
                v2::PlayerRef::AnyOpponent => {
                    (AffectedPlayers::EachOpponent, TurnEventAggregate::Max)
                }
                v2::PlayerRef::AnyPlayer => (AffectedPlayers::EachPlayer, TurnEventAggregate::Max),
                other => (
                    lower_world_affected_players(other, ctx)?,
                    TurnEventAggregate::Sum,
                ),
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(TurnEventMetric::Surveilled, players, aggregate),
            ))))
        }
        v2::PlayerConditionKind::LifeAtMostHalfStarting => match player {
            v2::PlayerRef::You => Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife).scaled(2),
                comparison: Comparison::LessOrEqual,
                right: EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(
                    ResolvingPlayer::Controller,
                )),
            }),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor: if ctx.ward_payer_as_you {
                        ResolvingPlayer::UniqueRelatedPlayer
                    } else {
                        ResolvingPlayer::Controller
                    },
                    opponents_only: true,
                    kind: spellwake_engine::program::AnchorPlayerComparison::AtMostHalfStartingLife,
                },
            ))),
            other => {
                let rp = lower_world_resolving_player(other, ctx).map_err(|_| {
                    LoweringError::Unsupported("v2:cond:player:life-at-most-half-starting-other")
                })?;
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(rp)).scaled(2),
                    comparison: Comparison::LessOrEqual,
                    right: EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(rp)),
                })
            }
        },
        // --- Stage 4B Pillar 5 ---
        v2::PlayerConditionKind::RolledDiceThisTurn(n) => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:rolled-dice-other",
                ));
            }
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::DiceRolledThisTurn),
                u16::from(n),
            ))
        }
        v2::PlayerConditionKind::RolledDieResult { op, value } => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:rolled-die-result-other",
                ));
            }
            Ok(ResolutionCondition {
                left: EngineValueExpr::EventValue(EventValueKind::LastDieRoll),
                comparison: lower_compare_op(op),
                right: EngineValueExpr::literal(RulesInteger::from(i64::from(value))),
            })
        }
        v2::PlayerConditionKind::WonCoinFlip => {
            if player != v2::PlayerRef::You {
                let _ = lower_world_resolving_player(player, ctx)?;
            }
            Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::LastCoinFlipWon,
            )))
        }
        v2::PlayerConditionKind::LostCoinFlip => {
            if player != v2::PlayerRef::You {
                let _ = lower_world_resolving_player(player, ctx)?;
            }
            Ok(rc_eq_zero(EngineValueExpr::EventValue(
                EventValueKind::LastCoinFlipWon,
            )))
        }
        v2::PlayerConditionKind::WonCoinFlips { op, count } => {
            if player != v2::PlayerRef::You {
                let _ = lower_world_resolving_player(player, ctx)?;
            }
            Ok(ResolutionCondition {
                left: EngineValueExpr::EventValue(EventValueKind::CoinFlipsWon),
                comparison: lower_compare_op(op),
                right: EngineValueExpr::literal(RulesInteger::from(i64::from(count))),
            })
        }
        v2::PlayerConditionKind::CreatedTokenThisTurn => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:created-token-other",
                ));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CreatedTokensThisTurn,
            )))
        }
        v2::PlayerConditionKind::HasInitiative => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:cond:player:has-initiative-other",
                ));
            }
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::HasInitiative,
            )))
        }
        v2::PlayerConditionKind::ControlsMorePermanentsThanEachOther => {
            let rp = lower_world_resolving_player(player, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayerControlsMost {
                    player: rp,
                    zone: ValueZone::Battlefield,
                    filter: Box::new(EngineObjectFilter::any()),
                    allow_tie: false,
                },
            )))
        }
        v2::PlayerConditionKind::LifeLessThanHalfStarting => match player {
            v2::PlayerRef::You => Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife).scaled(2),
                comparison: Comparison::Less,
                right: EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(
                    ResolvingPlayer::Controller,
                )),
            }),
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                if ctx.ward_payer_as_you {
                    PlayerStatExpr::PlayersMatchingAnchorComparison {
                        anchor: ResolvingPlayer::UniqueRelatedPlayer,
                        opponents_only: true,
                        kind:
                            spellwake_engine::program::AnchorPlayerComparison::BelowHalfStartingLife,
                    }
                } else {
                    PlayerStatExpr::OpponentsBelowHalfStartingLife
                },
            ))),
            other => {
                let rp = lower_world_resolving_player(other, ctx).map_err(|_| {
                    LoweringError::Unsupported("v2:cond:player:life-less-than-half-starting-other")
                })?;
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(rp)).scaled(2),
                    comparison: Comparison::Less,
                    right: EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(rp)),
                })
            }
        },
        v2::PlayerConditionKind::ReceivedNoVotes => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(rc_eq_zero(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                    )),
                    name: "vote_count".to_owned(),
                },
            ))))
        }
        v2::PlayerConditionKind::RolledDoubles => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                    )),
                    name: "last_roll_doubles".to_owned(),
                },
            ))))
        }
        v2::PlayerConditionKind::GuessedCorrectly
            if ctx.bindings.last_secret_guess_pair.is_some() =>
        {
            let (secret_slot, guess_slot) = ctx.bindings.last_secret_guess_pair.unwrap();
            Ok(ResolutionCondition {
                left: EngineValueExpr::BoundInt(secret_slot),
                comparison: Comparison::Equal,
                right: EngineValueExpr::BoundInt(guess_slot),
            })
        }
        v2::PlayerConditionKind::GuessedCorrectly
        | v2::PlayerConditionKind::AttackingPlayer(_)
        | v2::PlayerConditionKind::HasInitiativeOrAttackingHasInitiative
        | v2::PlayerConditionKind::ExiledTwoCardsWithSameName
        | v2::PlayerConditionKind::PlayedOrCastThisWay { .. } => Err(LoweringError::Unsupported(
            "v2:cond:player:unsupported-pillar5",
        )),
        v2::PlayerConditionKind::ChoseLowestNumber => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(rc_ge_one(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                    )),
                    name: "secret_chose_min".to_owned(),
                },
            ))))
        }
        v2::PlayerConditionKind::HadNoCardsInHandAtTurnStart => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::EmptyHandAtTurnStart,
                ),
            )))
        }
        v2::PlayerConditionKind::DealtNoncombatDamageLastTurn => match player {
            v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentStatThisTurn(
                    spellwake_engine::program::OpponentTurnStat::DealtNoncombatDamageLastTurn,
                ),
            ))),
            _ => Err(LoweringError::Unsupported(
                "v2:cond:player:unsupported-pillar5",
            )),
        },
        v2::PlayerConditionKind::AttackedYouLastTurn => match player {
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent => Ok(rc_ge_one(
                EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentStatThisTurn(
                    spellwake_engine::program::OpponentTurnStat::AttackedControllerLastTurn,
                )),
            )),
            _ => {
                let rp = lower_world_resolving_player(player, ctx).map_err(|_| {
                    LoweringError::Unsupported("v2:cond:player:unsupported-pillar5")
                })?;
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::TrackedStat(
                        rp,
                        spellwake_engine::program::TrackedPlayerStat::AttackedControllerLastTurn,
                    ),
                )))
            }
        },
        v2::PlayerConditionKind::AttackedYouThisTurn {
            combat_only: _,
            include_planeswalkers,
        } => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::AttackedControllerThisTurn {
                        include_planeswalkers,
                    },
                ),
            )))
        }
        v2::PlayerConditionKind::HasUnspentMana(n) => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::UnspentMana(None),
                )),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(i64::from(n)),
            })
        }
        v2::PlayerConditionKind::IsOpponentOfYou => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:cond:player:unsupported-pillar5"))?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::IsOpponentOfController,
                ),
            )))
        }
        v2::PlayerConditionKind::WithinFirstThreeTurns => Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::OwnTurnNumberIfActive,
            )),
            comparison: Comparison::LessOrEqual,
            right: EngineValueExpr::literal(3),
        }),
        v2::PlayerConditionKind::HasMoreLifeThanAnotherOpponent => match player {
            v2::PlayerRef::AnyOpponent => Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxLife),
                comparison: Comparison::Greater,
                right: EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMinLife),
            }),
            v2::PlayerRef::ThatPlayer
            | v2::PlayerRef::TargetOpponent
            | v2::PlayerRef::DefendingPlayer
            | v2::PlayerRef::EnchantedPlayer => {
                let rp = lower_world_resolving_player(player, ctx)?;
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(rp)),
                    comparison: Comparison::Greater,
                    right: EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMinLife),
                })
            }
            _ => Err(LoweringError::Unsupported(
                "v2:cond:player:unsupported-pillar5",
            )),
        },
        v2::PlayerConditionKind::CoinOutcome { heads } => {
            let rp = lower_world_resolving_player(player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:player-cond"))?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::LastCoinFlipOutcome(rp)),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(if heads { 1 } else { 0 }),
            })
        }
        v2::PlayerConditionKind::DrewCardLastTurn => {
            let rp = lower_world_resolving_player(player, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::CardsDrawnLastTurn(rp)),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(1),
            })
        }
        v2::PlayerConditionKind::CastSpellSinceYourLastTurnEnded => match player {
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(
                    PlayerStatExpr::AnyOpponentCastSpellSinceControllerLastTurnEnded,
                ),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(1),
            }),
            _ => {
                let rp = lower_world_resolving_player(player, ctx)?;
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(
                        PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(rp),
                    ),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::literal(1),
                })
            }
        },
        v2::PlayerConditionKind::PlaneswalkedToSelfThisTurn => {
            let rp = lower_world_resolving_player(player, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlaneswalkedToSourceThisTurn(rp)),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(1),
            })
        }
    }
}

fn lower_subject_check_condition(
    subject: &v2::SubjectRef,
    kind: &v2::SubjectConditionKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match kind {
        v2::SubjectConditionKind::EnteredThisTurn => {
            if is_resolved_self_subject(subject, ctx) {
                Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::EnteredThisTurn,
                )))
            } else if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                let mut merged = subj_flt.clone();
                merged.flags = merged.flags.union(v2::FilterFlags::ENTERED_THIS_TURN);
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(&merged, ObjectFilterFlags::EMPTY, ctx)?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().entered_this_turn(),
                )))
            }
        }
        v2::SubjectConditionKind::WasCast => {
            if is_resolved_self_subject(subject, ctx) {
                Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::WasCast {
                        by_controller: false,
                        from_hand: false,
                    },
                )))
            } else if let Ok(subj) = lower_match_object_ref(subject, ctx) {
                Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::ObjectEntryProvenance {
                            subject: subj,
                            kind: EntryProvenanceKind::WasCast,
                        },
                        AffectedPlayers::One(ResolvingPlayer::Controller),
                        TurnEventAggregate::Sum,
                    ),
                ))))
            } else {
                Err(LoweringError::Unsupported("v2:cond:subject:was-cast"))
            }
        }
        v2::SubjectConditionKind::HasCounters(opt_ck) => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                let mut merged = subj_flt.clone();
                match opt_ck {
                    None | Some(v2::CounterKind::Any) => {
                        merged.flags = merged.flags.union(v2::FilterFlags::WITH_ANY_COUNTER);
                    }
                    Some(other) => {
                        merged
                            .predicates
                            .push(v2::FilterPredicate::HasCounterKind(other.clone()));
                    }
                }
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(&merged, ObjectFilterFlags::EMPTY, ctx)?,
                    min_count,
                ));
            }
            let ck = match opt_ck {
                None | Some(v2::CounterKind::Any) => None,
                Some(other) => Some(lower_counter_kind(other)?),
            };
            let subj = lower_counter_subject_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::CounterCount {
                subject: subj,
                kind: ck,
            }))
        }
        v2::SubjectConditionKind::HasChosenName => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                let mut merged = subj_flt.clone();
                merged.predicates.push(v2::FilterPredicate::OfChosenName);
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(&merged, ObjectFilterFlags::EMPTY, ctx)?,
                    min_count,
                ));
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::MATCHES_CHOSEN_NAME),
            )))
        }
        v2::SubjectConditionKind::DealtDamageThisTurn {
            combat_only,
            to_opponent_only,
        } => {
            let vr = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DamageDealtThisTurn {
                    subject: vr,
                    to_opponent_only: *to_opponent_only,
                    combat_only: *combat_only,
                },
            )))
        }
        v2::SubjectConditionKind::DamageDealtThisTurn { min_damage } => {
            let vr = lower_value_object_ref(subject, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::DamageDealtThisTurn {
                    subject: vr,
                    to_opponent_only: false,
                    combat_only: false,
                }),
                *min_damage,
            ))
        }
        v2::SubjectConditionKind::AttackedThisCombat { or_blocked } => {
            if is_resolved_self_subject(subject, ctx) && *or_blocked {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::AttackedOrBlockedThisCombat,
                )));
            }
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject)
                && subj_flt.combat.is_none()
            {
                let mut merged = subj_flt.clone();
                merged.combat = Some(if *or_blocked {
                    ast::CombatState::AttackingOrBlocking
                } else {
                    ast::CombatState::Attacking
                });
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(&merged, ObjectFilterFlags::EMPTY, ctx)?,
                    min_count,
                ));
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            let filter = if *or_blocked {
                EngineObjectFilter::any().attacking_or_blocking()
            } else {
                EngineObjectFilter::any().attacking()
            };
            Ok(rc_ge_one(EngineValueExpr::object_matches(subj, filter)))
        }
        v2::SubjectConditionKind::HasntDealtDamageYet { combat_only } => {
            let vr = if matches!(subject, v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer))
                && (ctx.self_antecedent || (!ctx.in_trigger && ctx.last_player_target.is_none()))
            {
                ValueObjectRef::AbilitySource
            } else {
                lower_value_object_ref(subject, ctx)?
            };
            Ok(rc_eq_zero(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DamageDealtThisTurn {
                    subject: vr,
                    to_opponent_only: false,
                    combat_only: *combat_only,
                },
            )))
        }
        v2::SubjectConditionKind::RemainsExiled => {
            if is_resolved_self_subject(subject, ctx) {
                Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::InZone(SourceZoneKind::Exile),
                )))
            } else {
                Err(LoweringError::Unsupported("v2:cond:subject:remains-exiled"))
            }
        }
        v2::SubjectConditionKind::OnTopOfLibrary(owner) => {
            let player = match owner {
                v2::ZoneOwner::You | v2::ZoneOwner::Default => ResolvingPlayer::Controller,
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                    ResolvingPlayer::TargetPlayer
                }
                v2::ZoneOwner::DefendingPlayer => ResolvingPlayer::DefendingPlayer,
                v2::ZoneOwner::ThatPlayer => {
                    lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?
                }
                v2::ZoneOwner::ItsOwner | v2::ZoneOwner::ThatCreatureOwner => {
                    lower_world_resolving_player(v2::PlayerRef::ItsOwner, ctx)?
                }
                v2::ZoneOwner::ItsController => {
                    lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)?
                }
                v2::ZoneOwner::EnchantedPlayer => ResolvingPlayer::EnchantedPlayer,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:subject:on-top-of-library-owner",
                    ));
                }
            };
            let is_prior_reveal = ctx.last_reveal_binding.is_some()
                && ctx.last_reveal_binding == ctx.last_moved_binding;
            let subj = match subject {
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::RevealedCard) => {
                    MatchObjectRef::RevealedTop
                }
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::It)
                    if is_prior_reveal =>
                {
                    MatchObjectRef::RevealedTop
                }
                _ => lower_match_object_ref(subject, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:cond:subject:on-top-of-library"))?,
            };
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectOnTopOfLibrary { subject: subj },
                    AffectedPlayers::One(player),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::SubjectConditionKind::InCommandZoneOrBattlefield => {
            if is_resolved_self_subject(subject, ctx) {
                Ok(rc_or(
                    rc_ge_one(EngineValueExpr::SourceState(SourceStateExpr::InZone(
                        SourceZoneKind::Command,
                    ))),
                    rc_ge_one(EngineValueExpr::SourceState(SourceStateExpr::InZone(
                        SourceZoneKind::Battlefield,
                    ))),
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:subject:command-or-battlefield",
                ))
            }
        }
        v2::SubjectConditionKind::NotCastOrNoManaSpent => {
            if is_resolved_self_subject(subject, ctx) {
                Ok(rc_eq_zero(EngineValueExpr::SourceState(
                    SourceStateExpr::ManaSpentToCast,
                )))
            } else if ctx.in_trigger
                && !ctx.has_object_target
                && matches!(
                    subject,
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatSpell
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::ThatObject
                    )
                )
            {
                Ok(rc_eq_zero(EngineValueExpr::EventValue(
                    EventValueKind::TriggeringSpellManaSpent,
                )))
            } else if let Ok(subj) = lower_match_object_ref(subject, ctx) {
                Ok(rc_eq_zero(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::ObjectEntryProvenance {
                            subject: subj,
                            kind: EntryProvenanceKind::WasCastWithMana,
                        },
                        AffectedPlayers::One(ResolvingPlayer::Controller),
                        TurnEventAggregate::Sum,
                    ),
                ))))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:subject:not-cast-or-no-mana",
                ))
            }
        }
        v2::SubjectConditionKind::HadCountersOnIt => {
            let counter_subj = match subject {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::It,
                ) if ctx.has_object_target => CounterSubjectRef::TargetObject,
                v2::SubjectRef::SelfObject => CounterSubjectRef::AbilitySource,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:subject:had-counters-on-it",
                    ));
                }
            };
            if counter_subj == CounterSubjectRef::TargetObject {
                ctx.had_counters_target = true;
            }
            Ok(rc_ge_one(EngineValueExpr::CounterCount {
                subject: counter_subj,
                kind: None,
            }))
        }
        v2::SubjectConditionKind::AttackedBattleThisTurn => {
            let flt = EngineObjectFilter::any().with_turn_history(
                spellwake_engine::program::ObjectTurnHistory::AttackedBattleThisTurn,
            );
            lower_subject_matches_filter_rc(subject, flt, ctx)
        }
        v2::SubjectConditionKind::DealtExcessDamageThisTurn => {
            if let v2::SubjectRef::Group(flt) = subject {
                let mut mask = spellwake_engine::program::CardTypeMask::EMPTY;
                let combined = flt.all_types.union(flt.any_types);
                for (ast_bit, eng_ct) in [
                    (
                        ast::CardTypeMask::CREATURE,
                        spellwake_engine::characteristics::CardType::Creature,
                    ),
                    (
                        ast::CardTypeMask::PLANESWALKER,
                        spellwake_engine::characteristics::CardType::Planeswalker,
                    ),
                    (
                        ast::CardTypeMask::BATTLE,
                        spellwake_engine::characteristics::CardType::Battle,
                    ),
                    (
                        ast::CardTypeMask::ARTIFACT,
                        spellwake_engine::characteristics::CardType::Artifact,
                    ),
                    (
                        ast::CardTypeMask::ENCHANTMENT,
                        spellwake_engine::characteristics::CardType::Enchantment,
                    ),
                    (
                        ast::CardTypeMask::LAND,
                        spellwake_engine::characteristics::CardType::Land,
                    ),
                ] {
                    if (combined.0 & ast_bit.0) != 0 {
                        mask = mask.with(eng_ct);
                    }
                }
                match flt.controller {
                    Some(
                        ast::ControllerRelation::Opponent | ast::ControllerRelation::OwnerOpponent,
                    ) => Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::TrackedStat(
                            ResolvingPlayer::Controller,
                            spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                card_types: mask,
                                opponents_only: true,
                            },
                        ),
                    ))),
                    Some(ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou) => {
                        Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::TrackedStat(
                                ResolvingPlayer::Controller,
                                spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                    card_types: mask,
                                    opponents_only: false,
                                },
                            ),
                        )))
                    }
                    None => Ok(rc_or(
                        rc_ge_one(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::TrackedStat(
                                ResolvingPlayer::Controller,
                                spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                    card_types: mask,
                                    opponents_only: true,
                                },
                            ),
                        )),
                        rc_ge_one(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::TrackedStat(
                                ResolvingPlayer::Controller,
                                spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                    card_types: mask,
                                    opponents_only: false,
                                },
                            ),
                        )),
                    )),
                    Some(ast::ControllerRelation::TargetPlayer) => {
                        Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::TrackedStat(
                                ResolvingPlayer::TargetPlayer,
                                spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                    card_types: mask,
                                    opponents_only: false,
                                },
                            ),
                        )))
                    }
                    Some(ast::ControllerRelation::TargetOpponent) => {
                        Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::TrackedStat(
                                ResolvingPlayer::TargetPlayer,
                                spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                    card_types: mask,
                                    opponents_only: false,
                                },
                            ),
                        )))
                    }
                    Some(ast::ControllerRelation::DefendingPlayer) => {
                        Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::TrackedStat(
                                ResolvingPlayer::DefendingPlayer,
                                spellwake_engine::program::TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
                                    card_types: mask,
                                    opponents_only: false,
                                },
                            ),
                        )))
                    }
                    Some(_) => Err(LoweringError::Unsupported("v2:cond:dealt-excess-damage")),
                }
            } else {
                let val_ref = lower_value_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::DamageReceivedThisTurn {
                        subject: val_ref,
                        excess_only: true,
                    },
                )))
            }
        }
        // --- Stage 4B Pillar 5 ---
        v2::SubjectConditionKind::DealtDamageBySelfThisTurn { combat_only } => {
            if *combat_only {
                return Err(LoweringError::Unsupported(
                    "v2:cond:subject:dealt-combat-damage-by-self",
                ));
            }
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN,
                        ctx,
                    )?,
                    min_count,
                ));
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any()
                    .with_flags(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN),
            )))
        }
        v2::SubjectConditionKind::AttackedOrBlockedSinceLastUpkeep => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::ATTACKED_OR_BLOCKED_SINCE_LAST_UPKEEP,
                        ctx,
                    )?,
                    min_count,
                ));
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any()
                    .with_flags(ObjectFilterFlags::ATTACKED_OR_BLOCKED_SINCE_LAST_UPKEEP),
            )))
        }
        v2::SubjectConditionKind::IsDeclaredAsAttacker => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(ResolutionCondition {
                left: EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any()
                        .with_flags(ObjectFilterFlags::NOT_DECLARED_AS_ATTACKER),
                ),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            })
        }
        v2::SubjectConditionKind::AttackedYouOrPlaneswalker => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                return Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::ATTACKED_CONTROLLER_THIS_TURN,
                        ctx,
                    )?,
                    min_count,
                ));
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any()
                    .with_flags(ObjectFilterFlags::ATTACKED_CONTROLLER_THIS_TURN),
            )))
        }
        v2::SubjectConditionKind::FirstTimeTappedThisTurn => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::TappedThisTurn {
                        exact_once: true,
                    },
                ),
            )))
        }
        v2::SubjectConditionKind::FirstTimeCountersPutThisTurn(None) => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::CountersPutThisTurn {
                        kind: None,
                        exact_once: true,
                        by_controller: false,
                    },
                ),
            )))
        }
        v2::SubjectConditionKind::FirstTimeCountersPutThisTurn(Some(
            v2::CounterKind::PlusOnePlusOne,
        )) => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::CountersPutThisTurn {
                        kind: Some(spellwake_engine::effects::CounterKind::PlusOne),
                        exact_once: true,
                        by_controller: false,
                    },
                ),
            )))
        }
        v2::SubjectConditionKind::FirstTimeCountersPutThisTurn(Some(_)) => Err(
            LoweringError::Unsupported("v2:cond:subject:unsupported-pillar5"),
        ),
        v2::SubjectConditionKind::AttackedLastTurn => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::ATTACKED_LAST_TURN,
                        ctx,
                    )?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().with_flags(ObjectFilterFlags::ATTACKED_LAST_TURN),
                )))
            }
        }
        v2::SubjectConditionKind::WasBlockedThisTurn => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::WAS_BLOCKED_THIS_TURN,
                        ctx,
                    )?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().with_flags(ObjectFilterFlags::WAS_BLOCKED_THIS_TURN),
                )))
            }
        }
        v2::SubjectConditionKind::CameUnderYourControlThisTurn => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::CAME_UNDER_CONTROL_THIS_TURN,
                        ctx,
                    )?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any()
                        .with_flags(ObjectFilterFlags::CAME_UNDER_CONTROL_THIS_TURN),
                )))
            }
        }
        v2::SubjectConditionKind::StatDifferentFromBase(stat) => {
            let flag = match stat {
                ast::StatKind::Power => ObjectFilterFlags::POWER_DIFFERENT_FROM_BASE,
                ast::StatKind::Toughness => ObjectFilterFlags::TOUGHNESS_DIFFERENT_FROM_BASE,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:subject:unsupported-pillar5",
                    ));
                }
            };
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(subj_flt, flag, ctx)?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().with_flags(flag),
                )))
            }
        }
        v2::SubjectConditionKind::PutCountersOnThisTurn {
            by: None,
            kind: None,
        } => {
            if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(
                        subj_flt,
                        ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN,
                        ctx,
                    )?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any()
                        .with_flags(ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN),
                )))
            }
        }
        v2::SubjectConditionKind::ProtectedByOpponent => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_flags(ObjectFilterFlags::PROTECTED_BY_OPPONENT),
            )))
        }
        v2::SubjectConditionKind::PutCountersOnThisTurn { by, kind } => {
            if kind.is_none()
                && matches!(by, None | Some(v2::PlayerRef::You))
                && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) =
                    subject
                && ((f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty())
                    || (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty()))
                && f.forbidden_types.is_empty()
                && f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.controller.is_none()
                && f.predicates.is_empty()
                && f.flags.is_empty()
            {
                return Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CountersPlacedOnCreaturesThisTurn,
                )));
            }
            if matches!(by, None | Some(v2::PlayerRef::You)) {
                let ck = match kind {
                    None | Some(v2::CounterKind::Any) => None,
                    Some(other) => Some(lower_counter_kind(other)?),
                };
                let hist = spellwake_engine::program::ObjectTurnHistory::CountersPutThisTurn {
                    kind: ck,
                    exact_once: false,
                    by_controller: matches!(by, Some(v2::PlayerRef::You)),
                };
                if let Some((subj_flt, min_count)) = extract_group_or_counted_subject(subject) {
                    let count_expr =
                        match lower_group_zone_count_expr(subj_flt, ObjectFilterFlags::EMPTY, ctx)?
                        {
                            EngineValueExpr::Count {
                                zone,
                                filter,
                                controller_scope,
                            } => EngineValueExpr::Count {
                                zone,
                                filter: Box::new(filter.with_turn_history(hist)),
                                controller_scope,
                            },
                            other => other,
                        };
                    return Ok(rc_ge_u16(count_expr, min_count));
                }
                let subj = lower_match_object_ref(subject, ctx)?;
                return Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().with_turn_history(hist),
                )));
            }
            Err(LoweringError::Unsupported(
                "v2:cond:subject:unsupported-pillar5",
            ))
        }
        v2::SubjectConditionKind::RegeneratesThisWay => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::RegeneratedThisTurn,
                ),
            )))
        }
        v2::SubjectConditionKind::WasCrewedByCount { op, count } => {
            let subj = lower_match_object_ref(subject, ctx)?;
            let cmp = match op {
                ast::CompareOp::Eq => Comparison::Equal,
                ast::CompareOp::Lt => Comparison::Less,
                ast::CompareOp::Le => Comparison::LessOrEqual,
                ast::CompareOp::Gt => Comparison::Greater,
                ast::CompareOp::Ge => Comparison::GreaterOrEqual,
            };
            Ok(ResolutionCondition {
                left: EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::ObjectCrewedBy {
                        subject: subj,
                        filter: None,
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ))),
                comparison: cmp,
                right: EngineValueExpr::literal(RulesInteger::from(i64::from(*count))),
            })
        }
        v2::SubjectConditionKind::CrewedByFilter(flt) => {
            let subj = lower_match_object_ref(subject, ctx)?;
            let ef = lower_object_filter(flt, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectCrewedBy {
                        subject: subj,
                        filter: Some(Box::new(ef)),
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::SubjectConditionKind::WasAttackedByFilterThisTurn(flt) => {
            let players = match subject {
                v2::SubjectRef::Player(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer) => {
                    AffectedPlayers::EachPlayer
                }
                v2::SubjectRef::Player(
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
                ) => AffectedPlayers::EachOpponent,
                v2::SubjectRef::Player(p) => {
                    AffectedPlayers::One(lower_world_resolving_player(*p, ctx).map_err(|_| {
                        LoweringError::Unsupported("v2:cond:subject:unsupported-pillar5")
                    })?)
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:subject:unsupported-pillar5",
                    ));
                }
            };
            let ef = lower_object_filter(flt, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::AttackedByFilter {
                        filter: Box::new(ef),
                    },
                    players,
                    TurnEventAggregate::Sum,
                ),
            ))))
        }
        v2::SubjectConditionKind::DealtDamageToPlayerThisWay {
            player: v2::PlayerRef::You,
            combat_only,
        } if is_resolved_self_subject(subject, ctx) => Ok(rc_ge_one(EngineValueExpr::EventValue(
            EventValueKind::DealtDamageThisWay {
                combat_only: *combat_only,
                player_only: false,
                opponent_only: false,
            },
        ))),
        v2::SubjectConditionKind::EnlistedThisCombat => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::EnlistedThisTurn,
                ),
            )))
        }
        v2::SubjectConditionKind::HadToAttack { .. } => {
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_turn_history(
                    spellwake_engine::program::ObjectTurnHistory::HadToAttackThisTurn,
                ),
            )))
        }
        v2::SubjectConditionKind::WasCastSpellCountered {
            by_controller: Some(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent),
            this_turn: true,
        } => {
            if let v2::SubjectRef::Group(flt) = subject {
                let mut cleaned = flt.clone();
                cleaned.controller = None;
                let ef = lower_object_filter(&cleaned, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                    TurnEventQuery::new(
                        TurnEventMetric::SpellCounteredByOpponent {
                            filter: Box::new(ef),
                        },
                        AffectedPlayers::One(ResolvingPlayer::Controller),
                        TurnEventAggregate::Sum,
                    ),
                ))))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:cond:subject:unsupported-pillar5",
                ))
            }
        }
        v2::SubjectConditionKind::WasCastSpellCountered { .. }
        | v2::SubjectConditionKind::DealtDamageToPlayerThisWay { .. }
        | v2::SubjectConditionKind::WouldDestroy(_)
        | v2::SubjectConditionKind::HasCounterOfThatKind
        | v2::SubjectConditionKind::HasAbilityText(_) => Err(LoweringError::Unsupported(
            "v2:cond:subject:unsupported-pillar5",
        )),
        v2::SubjectConditionKind::CardsAboveInGraveyard {
            zone_owner,
            filter,
            min_count,
            directly,
        } if matches!(
            zone_owner,
            v2::ZoneOwner::Default | v2::ZoneOwner::You | v2::ZoneOwner::ItsOwner
        ) && filter.forbidden_types.is_empty()
            && filter.required_supertypes.is_empty()
            && filter.forbidden_supertypes.is_empty()
            && filter.subtypes.is_empty()
            && filter.forbidden_subtypes.is_empty()
            && filter.any_colors.is_empty()
            && filter.forbidden_colors.is_empty()
            && filter.controller.is_none()
            && filter.owner.is_none()
            && filter.zones.is_empty()
            && filter.flags.is_empty()
            && filter.predicates.is_empty()
            && filter.stat_bounds.is_empty() =>
        {
            let mut card_types = spellwake_engine::program::CardTypeMask::EMPTY;
            for ct in super::atoms::lower_card_type_set(filter.any_types) {
                card_types = card_types.with(ct);
            }
            for ct in super::atoms::lower_card_type_set(filter.all_types) {
                card_types = card_types.with(ct);
            }
            let subj = lower_match_object_ref(subject, ctx)?;
            Ok(rc_ge_one(EngineValueExpr::object_matches(
                subj,
                EngineObjectFilter::any().with_graveyard_position(
                    spellwake_engine::program::GraveyardPositionFilter {
                        card_types,
                        min_count: *min_count,
                        directly_above: *directly,
                    },
                ),
            )))
        }
        v2::SubjectConditionKind::CardsAboveInGraveyard { .. } => Err(LoweringError::Unsupported(
            "v2:cond:subject:unsupported-pillar5",
        )),
        v2::SubjectConditionKind::PairedWithFilter(flt) => {
            if !is_resolved_self_subject(subject, ctx) || !flt.zones.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:cond:subject:unsupported-pillar5",
                ));
            }
            let ef = lower_object_filter(flt, ctx)?.with_flags(ObjectFilterFlags::PAIRED_WITH_SELF);
            Ok(rc_ge_one(EngineValueExpr::count_battlefield(ef)))
        }
        v2::SubjectConditionKind::AttackedThisTurn => {
            if is_resolved_self_subject(subject, ctx) {
                Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::AttackedThisTurn,
                )))
            } else if let Some((flt, min_count)) = extract_group_or_counted_subject(subject) {
                Ok(rc_ge_u16(
                    lower_group_zone_count_expr(flt, ObjectFilterFlags::ATTACKED_THIS_TURN, ctx)?,
                    min_count,
                ))
            } else {
                let subj = lower_match_object_ref(subject, ctx)?;
                Ok(rc_ge_one(EngineValueExpr::object_matches(
                    subj,
                    EngineObjectFilter::any().with_flags(ObjectFilterFlags::ATTACKED_THIS_TURN),
                )))
            }
        }
    }
}

fn lower_filter_check_condition(
    filter: &v2::ObjectFilter,
    kind: v2::FilterConditionKind,
    value: u16,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match kind {
        v2::FilterConditionKind::RevealedThisWay => {
            if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                let mut cleaned = filter.clone();
                cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                let base_query = ctx
                    .last_moved_binding
                    .map(spellwake_engine::toolbox::ObjectQuery::Bound)
                    .unwrap_or(spellwake_engine::toolbox::ObjectQuery::Revealed);
                let is_plain_card = cleaned.all_types.is_empty()
                    && cleaned.any_types.is_empty()
                    && cleaned.forbidden_types.is_empty()
                    && cleaned.subtypes.is_empty()
                    && cleaned.predicates.is_empty()
                    && cleaned.flags.is_empty()
                    && cleaned.controller.is_none();
                let query = if cleaned.is_empty() || (cleaned.any_card && is_plain_card) {
                    base_query
                } else {
                    let obj_filter = lower_object_filter(&cleaned, ctx)?;
                    spellwake_engine::toolbox::ObjectQuery::Filtered {
                        source: Box::new(base_query),
                        filter: Box::new(obj_filter),
                    }
                };
                return Ok(rc_ge_u16(
                    EngineValueExpr::QueryAggregate {
                        query: Box::new(query),
                        op: spellwake_engine::program::QueryAggregateOp::DistinctNames,
                    },
                    value.max(1),
                ));
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::LastActionMatchingCount(Box::new(obj_filter)),
                value.max(1),
            ))
        }
        v2::FilterConditionKind::ColorsAmong => {
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::DistinctColors {
                    filter: Box::new(obj_filter),
                },
                value,
            ))
        }
        v2::FilterConditionKind::OpponentControlsMoreBy => {
            let mut cleaned = filter.clone();
            cleaned.zones.clear();
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            let opp_max = EngineValueExpr::OpponentMaxCount {
                zone: ValueZone::Battlefield,
                filter: Box::new(obj_filter),
            };
            let you_count = EngineValueExpr::count_battlefield(obj_filter.controlled());
            let rhs = EngineValueExpr::Add(
                Box::new(you_count),
                Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                    value,
                )))),
            );
            Ok(ResolutionCondition {
                left: opp_max,
                comparison: Comparison::GreaterOrEqual,
                right: rhs,
            })
        }
        v2::FilterConditionKind::ManaSpentFrom => {
            let clean_base = filter.forbidden_types.is_empty()
                && filter.forbidden_supertypes.is_empty()
                && filter.forbidden_subtypes.is_empty()
                && filter.any_colors.is_empty()
                && filter.forbidden_colors.is_empty()
                && filter.color_arity.is_none()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && filter.tapped.is_none()
                && filter.token.is_none()
                && filter.required_keywords.is_empty()
                && filter.forbidden_keywords.is_empty()
                && filter.stat_bounds.is_empty()
                && filter.flags.is_empty()
                && !filter.any_card
                && !filter.any_spell
                && !filter.is_ability;
            if !clean_base {
                return Err(LoweringError::Unsupported(
                    "v2:cond:filter-check:mana-spent-from",
                ));
            }
            let threshold = value.max(1);
            if filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.required_supertypes.is_empty()
                && filter.subtypes.is_empty()
                && filter.predicates.as_slice() == [v2::FilterPredicate::NamedSelf]
            {
                let kind = EventValueKind::ManaSpentFromTrait {
                    source: spellwake_engine::program::ManaSourceTrait::AbilitySource,
                    triggering_spell: ctx.trigger_is_spell_cast,
                };
                return Ok(rc_ge_u16(EngineValueExpr::EventValue(kind), threshold));
            }
            if !filter.predicates.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:cond:filter-check:mana-spent-from",
                ));
            }
            if let Some(source) = super::value::extract_mana_source_trait_from_clean_filter(filter)
            {
                let kind = EventValueKind::ManaSpentFromTrait {
                    source,
                    triggering_spell: ctx.trigger_is_spell_cast,
                };
                return Ok(rc_ge_u16(EngineValueExpr::EventValue(kind), threshold));
            }
            Err(LoweringError::Unsupported(
                "v2:cond:filter-check:mana-spent-from",
            ))
        }
        v2::FilterConditionKind::CountersAmong => {
            let mut cleaned = simplify_any_of_predicates(filter);
            if cleaned.zones.len() == 1 && cleaned.zones[0].zone == v2::ZoneKind::Battlefield {
                let z = cleaned.zones.remove(0);
                if let Some(req_ctrl) = zone_owner_to_bf_controller(z.owner) {
                    if cleaned.controller.is_some() && cleaned.controller != Some(req_ctrl) {
                        return Err(LoweringError::Unsupported(
                            "v2:cond:filter-check:counters-among",
                        ));
                    }
                    cleaned.controller = Some(req_ctrl);
                } else if !matches!(
                    z.owner,
                    v2::ZoneOwner::Default
                        | v2::ZoneOwner::Any
                        | v2::ZoneOwner::All
                        | v2::ZoneOwner::EachPlayer
                ) {
                    return Err(LoweringError::Unsupported(
                        "v2:cond:filter-check:counters-among",
                    ));
                }
            }
            if !cleaned.zones.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:cond:filter-check:counters-among",
                ));
            }
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            Ok(rc_ge_u16(
                EngineValueExpr::PlayerStat(PlayerStatExpr::FilteredCounterTotal {
                    filter: Box::new(obj_filter),
                    kind: None,
                }),
                value,
            ))
        }
        v2::FilterConditionKind::AllShareCardType => Err(LoweringError::Unsupported(
            "v2:cond:filter-check:all-share-card-type",
        )),
    }
}

fn lower_event_check_condition(
    kind: &v2::EventCheckKind,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ResolutionCondition> {
    match kind {
        v2::EventCheckKind::PriorObjectEvent(act) => match act {
            v2::PriorActionKind::ExiledThisWay
            | v2::PriorActionKind::SacrificedThisWay
            | v2::PriorActionKind::DestroyedThisWay
            | v2::PriorActionKind::DiscardedThisWay
            | v2::PriorActionKind::RevealedThisWay
            | v2::PriorActionKind::ReturnedThisWay
            | v2::PriorActionKind::MilledThisWay
            | v2::PriorActionKind::DrawnThisWay
            | v2::PriorActionKind::SearchedThisWay
            | v2::PriorActionKind::CreatedThisWay
            | v2::PriorActionKind::TappedThisWay
            | v2::PriorActionKind::ChosenThisWay
            | v2::PriorActionKind::CountersRemovedThisWay
            | v2::PriorActionKind::ThatMany
            | v2::PriorActionKind::ShuffledThisWay
            | v2::PriorActionKind::PutIntoHandThisWay
            | v2::PriorActionKind::LifeLostThisWay
            | v2::PriorActionKind::LifeGainedThisWay
            | v2::PriorActionKind::CastThisWay
            | v2::PriorActionKind::PlayedOrCastThisWay
            | v2::PriorActionKind::CounteredThisWay
            | v2::PriorActionKind::GainedControlThisWay
            | v2::PriorActionKind::PhasedOutThisWay
            | v2::PriorActionKind::GoadedThisWay => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::LastActionSucceeded,
            ))),
            v2::PriorActionKind::DamagePreventedThisWay => Ok(rc_ge_one(
                EngineValueExpr::EventValue(EventValueKind::DamagePreventedThisWay),
            )),
            v2::PriorActionKind::DealtDamageThisWay => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::DealtDamageThisWay {
                    combat_only: false,
                    player_only: false,
                    opponent_only: false,
                },
            ))),
            v2::PriorActionKind::ExcessDamageThisWay
                if ctx.last_damage_was_self || !ctx.in_trigger =>
            {
                Ok(rc_ge_one(EngineValueExpr::EventValue(
                    EventValueKind::ExcessDamageDealtThisResolution,
                )))
            }
            _ => Err(LoweringError::Unsupported("v2:cond:event:prior-object")),
        },
        v2::EventCheckKind::ResolutionCountThisTurn(n) => Ok(ResolutionCondition {
            left: EngineValueExpr::SourceState(SourceStateExpr::AbilityResolvedCountThisTurn),
            comparison: Comparison::Equal,
            right: EngineValueExpr::literal(RulesInteger::from(i64::from(*n))),
        }),
        v2::EventCheckKind::DuringStep(step) => {
            if *step == ast::TurnStepAst::MainPhase {
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::IsInPhase {
                        phase: PhaseCheck::Main,
                        player: None,
                    },
                )))
            } else {
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::IsInStep {
                        step: lower_step(*step)?,
                        player: None,
                    },
                )))
            }
        }
        v2::EventCheckKind::TiedForExtremeStat { stat, greatest } => {
            if *greatest {
                Ok(rc_ge_one(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::ControlsGreatestStat {
                        player: ResolvingPlayer::Controller,
                        filter: Box::new(EngineObjectFilter::creature()),
                        stat: lower_stat_kind(*stat),
                    },
                )))
            } else {
                Ok(rc_ge_u16(
                    EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::LeastStatTieCount {
                            filter: Box::new(EngineObjectFilter::creature()),
                            stat: lower_stat_kind(*stat),
                        },
                        AffectedPlayers::One(ResolvingPlayer::Controller),
                        TurnEventAggregate::Sum,
                    ))),
                    2,
                ))
            }
        }
        v2::EventCheckKind::ManaCostSpent(mc) => {
            if !ctx.in_trigger && ctx.card_alternative_mana_cost.as_ref() == Some(mc) {
                return Ok(rc_ge_one(EngineValueExpr::SourceState(
                    SourceStateExpr::PaidAlternative,
                )));
            }
            if mc.symbols.is_empty() {
                return Err(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"));
            }
            let mut by_type: BTreeMap<ManaType, u16> = BTreeMap::new();
            let mut snow_count: u16 = 0;
            let mut generic_count: u16 = 0;
            let mut colored_total: u16 = 0;
            for sym in &mc.symbols {
                let mt = match sym {
                    v2::ManaSymbol::White => Some(ManaType::White),
                    v2::ManaSymbol::Blue => Some(ManaType::Blue),
                    v2::ManaSymbol::Black => Some(ManaType::Black),
                    v2::ManaSymbol::Red => Some(ManaType::Red),
                    v2::ManaSymbol::Green => Some(ManaType::Green),
                    v2::ManaSymbol::Colorless => Some(ManaType::Colourless),
                    v2::ManaSymbol::Snow => {
                        snow_count = snow_count
                            .checked_add(1)
                            .ok_or(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"))?;
                        None
                    }
                    v2::ManaSymbol::Generic(n) => {
                        generic_count = generic_count
                            .checked_add(*n)
                            .ok_or(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"))?;
                        None
                    }
                    _ => {
                        return Err(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"));
                    }
                };
                if let Some(mana_type) = mt {
                    colored_total = colored_total
                        .checked_add(1)
                        .ok_or(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"))?;
                    let entry = by_type.entry(mana_type).or_insert(0);
                    *entry = entry
                        .checked_add(1)
                        .ok_or(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"))?;
                }
            }
            if generic_count > 0 && snow_count > 0 {
                return Err(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"));
            }
            let mut checks = Vec::with_capacity(
                by_type.len() + usize::from(snow_count > 0) + usize::from(generic_count > 0),
            );
            let has_non_snow = !by_type.is_empty();
            for (mana_type, needed) in by_type {
                checks.push(rc_ge_u16(
                    EngineValueExpr::SourceState(SourceStateExpr::ManaTypeSpentToCast(mana_type)),
                    needed,
                ));
            }
            if generic_count > 0 {
                let total_needed = generic_count
                    .checked_add(colored_total)
                    .ok_or(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"))?;
                let expr = if ctx.trigger_is_spell_cast && !has_non_snow {
                    EngineValueExpr::EventValue(EventValueKind::TriggeringSpellManaSpent)
                } else {
                    EngineValueExpr::SourceState(SourceStateExpr::ManaSpentToCast)
                };
                checks.push(rc_ge_u16(expr, total_needed));
            }
            if snow_count > 0 {
                let expr = if ctx.trigger_is_spell_cast && !has_non_snow {
                    EngineValueExpr::EventValue(EventValueKind::ManaSpentFromTrait {
                        source: spellwake_engine::program::ManaSourceTrait::Snow,
                        triggering_spell: true,
                    })
                } else {
                    EngineValueExpr::SourceState(SourceStateExpr::ManaSpentFromTrait(
                        spellwake_engine::program::ManaSourceTrait::Snow,
                    ))
                };
                checks.push(rc_ge_u16(expr, snow_count));
            }
            checks
                .into_iter()
                .reduce(rc_and)
                .ok_or(LoweringError::Unsupported("v2:cond:event:mana-cost-spent"))
        }
        v2::EventCheckKind::KickedWith(mc) => {
            let idx = ctx
                .kicker_costs
                .iter()
                .position(|c| matches!(c, v2::Cost::Mana(c_mc) if c_mc == mc))
                .ok_or(LoweringError::Unsupported("v2:cond:event:kicked-with"))?;
            Ok(rc_ge_one(EngineValueExpr::SourceState(
                SourceStateExpr::KickedIndex(idx),
            )))
        }
        v2::EventCheckKind::KeywordCostPaid(kw) => match kw {
            v2::KeywordKind::Kicker | v2::KeywordKind::Multikicker => Ok(rc_ge_one(
                EngineValueExpr::EventValue(EventValueKind::KickerCount(0)),
            )),
            v2::KeywordKind::Bargain => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::Bargained,
            ))),
            v2::KeywordKind::Cleave => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::Cleaved,
            ))),
            v2::KeywordKind::Gift => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::GiftPromised,
            ))),

            v2::KeywordKind::Escape => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::Escaped,
            ))),
            v2::KeywordKind::Evoke
            | v2::KeywordKind::Dash
            | v2::KeywordKind::Blitz
            | v2::KeywordKind::Warp
            | v2::KeywordKind::Bestow
            | v2::KeywordKind::Surge
            | v2::KeywordKind::Spectacle
            | v2::KeywordKind::Prowl
            | v2::KeywordKind::Freerunning
            | v2::KeywordKind::Sneak
            | v2::KeywordKind::Mayhem
            | v2::KeywordKind::Mutate
            | v2::KeywordKind::WebSlinging
            | v2::KeywordKind::Harmonize
            | v2::KeywordKind::Emerge
            | v2::KeywordKind::Awaken
            | v2::KeywordKind::Impending
            | v2::KeywordKind::Madness
            | v2::KeywordKind::Miracle
            | v2::KeywordKind::Overload
            | v2::KeywordKind::Prototype
            | v2::KeywordKind::Disturb
            | v2::KeywordKind::MoreThanMeetsTheEye
            | v2::KeywordKind::Offering => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::PaidAlternative,
            ))),
            v2::KeywordKind::Foretell | v2::KeywordKind::Plot => Ok(rc_ge_one(
                EngineValueExpr::EventValue(EventValueKind::CastFromExile),
            )),
            v2::KeywordKind::Flashback
            | v2::KeywordKind::Aftermath
            | v2::KeywordKind::JumpStart
            | v2::KeywordKind::Retrace => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::CastFromGraveyard,
            ))),
            v2::KeywordKind::Buyback
            | v2::KeywordKind::Entwine
            | v2::KeywordKind::Spree
            | v2::KeywordKind::Tiered
            | v2::KeywordKind::Escalate
            | v2::KeywordKind::Offspring
            | v2::KeywordKind::Squad
            | v2::KeywordKind::Casualty
            | v2::KeywordKind::Conspire
            | v2::KeywordKind::Replicate
            | v2::KeywordKind::Teamwork => Ok(rc_ge_one(EngineValueExpr::EventValue(
                EventValueKind::AdditionalCostPaid,
            ))),
            v2::KeywordKind::Tribute => Ok(rc_ge_one(EngineValueExpr::SourceState(
                SourceStateExpr::TributePaid,
            ))),
            v2::KeywordKind::Devour => Ok(rc_ge_one(EngineValueExpr::TurnEvent(Box::new(
                TurnEventQuery::new(
                    TurnEventMetric::ObjectEntryProvenance {
                        subject: MatchObjectRef::AbilitySource,
                        kind: EntryProvenanceKind::DevouredCreature,
                    },
                    AffectedPlayers::One(ResolvingPlayer::Controller),
                    TurnEventAggregate::Sum,
                ),
            )))),
            _ => Err(LoweringError::Unsupported(
                "v2:cond:event:keyword-cost-paid",
            )),
        },
        v2::EventCheckKind::DidntPutInZone(zone) => {
            if let Some((z, crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded)) =
                ctx.last_zone_put
                && z == *zone
            {
                return Ok(rc_eq_zero(EngineValueExpr::EventValue(
                    EventValueKind::LastActionSucceeded,
                )));
            }
            if ctx.last_moved_binding.is_some() {
                let mref = match zone {
                    v2::ZoneKind::Battlefield => MatchObjectRef::LastMovedToBattlefield,
                    v2::ZoneKind::Hand => MatchObjectRef::LastMovedToHand,
                    v2::ZoneKind::Graveyard => MatchObjectRef::LastMovedToGraveyard,
                    v2::ZoneKind::Exile => MatchObjectRef::LastMovedToExile,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:cond:event:didnt-put-in-zone",
                        ));
                    }
                };
                return Ok(rc_eq_zero(EngineValueExpr::object_matches(
                    mref,
                    EngineObjectFilter::any(),
                )));
            }
            Err(LoweringError::Unsupported(
                "v2:cond:event:didnt-put-in-zone",
            ))
        }
        v2::EventCheckKind::MostCommonColor(mask) => {
            let set = lower_color_set(*mask);
            if set.len() != 1 {
                return Err(LoweringError::Unsupported(
                    "v2:cond:event:most-common-color",
                ));
            }
            let Some(target) = set.into_iter().next() else {
                return Err(LoweringError::Unsupported(
                    "v2:cond:event:most-common-color",
                ));
            };
            let target_count = EngineValueExpr::count_battlefield(
                EngineObjectFilter::any().with_color(ObjectColorFilter::has(target)),
            );
            let colors = [
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ];
            colors
                .into_iter()
                .filter(|&c| c != target)
                .map(|other| ResolutionCondition {
                    left: target_count.clone(),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::count_battlefield(
                        EngineObjectFilter::any().with_color(ObjectColorFilter::has(other)),
                    ),
                })
                .reduce(rc_and)
                .ok_or(LoweringError::Unsupported(
                    "v2:cond:event:most-common-color",
                ))
        }
        v2::EventCheckKind::PlayersLostGame(min_count) => Ok(rc_ge_u16(
            EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::PlayersLostGame,
            )),
            u16::from(*min_count),
        )),
        v2::EventCheckKind::SpellsCastLastTurn { op, count } => {
            if *op == ast::CompareOp::Eq && *count == 0 {
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::SpellsCastLastTurn),
                    comparison: Comparison::Equal,
                    right: EngineValueExpr::literal(0),
                })
            } else {
                Ok(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::MaxPlayerSpellsCastLastTurn),
                    comparison: lower_compare_op(*op),
                    right: EngineValueExpr::literal(i64::from(*count)),
                })
            }
        }
    }
}

/// Lower a [`v2::ConditionExpr`] into a static [`StaticSourceCondition`].
///
/// Uses direct native [`StaticSourceCondition`] variants whenever available, and falls back
/// to [`StaticSourceCondition::Eval`] only after verifying `is_world_evaluable()` so engine
/// admission validation never fails unexpectedly.
pub(crate) fn lower_static_source_condition(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineConditionExpr> {
    let prev_has_target = ctx.has_object_target;
    let prev_in_trigger = ctx.in_trigger;
    ctx.has_object_target = false;
    ctx.in_trigger = false;
    let result = lower_static_source_condition_inner(cond, ctx);
    ctx.has_object_target = prev_has_target;
    ctx.in_trigger = prev_in_trigger;
    result
}

fn lower_static_source_condition_inner(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineConditionExpr> {
    match cond {
        v2::ConditionExpr::Not(inner) => {
            Ok(lower_static_source_condition_inner(inner, ctx)?.negated())
        }
        v2::ConditionExpr::And(a, b) => Ok(EngineConditionExpr::and(
            lower_static_source_condition_inner(a, ctx)?,
            lower_static_source_condition_inner(b, ctx)?,
        )),
        v2::ConditionExpr::Or(a, b) => Ok(EngineConditionExpr::or(
            lower_static_source_condition_inner(a, ctx)?,
            lower_static_source_condition_inner(b, ctx)?,
        )),
        v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn) => {
            Ok(EngineConditionExpr::controllers_turn())
        }
        v2::ConditionExpr::Flag(v2::ConditionFlag::HasCitysBlessing) => {
            Ok(EngineConditionExpr::has_city_blessing())
        }
        v2::ConditionExpr::Flag(v2::ConditionFlag::HasEnduringStory) => {
            Ok(EngineConditionExpr::has_enduring_story())
        }
        v2::ConditionExpr::ChosenModeLabel(label) => Ok(EngineConditionExpr::from_resolution(
            rc_ge_one(EngineValueExpr::SourceState(
                SourceStateExpr::EntryOptionChosen(lower_chosen_mode_label_option(label, ctx)?),
            )),
        )),
        v2::ConditionExpr::SubjectState { subject, state } if is_static_self_subject(subject) => {
            match state {
                v2::ObjectStateKind::Tapped => Ok(EngineConditionExpr::source_is_tapped()),
                v2::ObjectStateKind::Untapped => Ok(EngineConditionExpr::source_is_untapped()),
                v2::ObjectStateKind::Equipped => Ok(EngineConditionExpr::source_is_equipped()),
                v2::ObjectStateKind::Enchanted => Ok(EngineConditionExpr::source_is_enchanted()),
                v2::ObjectStateKind::Paired => Ok(EngineConditionExpr::source_paired()),
                v2::ObjectStateKind::Prepared => Ok(EngineConditionExpr::source_is_prepared()),
                _ => lower_static_via_world_eval(cond, ctx),
            }
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::EnteredThisTurn,
        } if is_static_self_subject(subject) => Ok(EngineConditionExpr::source_entered_this_turn()),
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::HasCounters(opt_ck),
        } if is_static_self_subject(subject) => match opt_ck {
            None | Some(v2::CounterKind::Any) => {
                Ok(EngineConditionExpr::source_any_counter_at_least(1))
            }
            Some(other) => Ok(EngineConditionExpr::source_counter_at_least(
                lower_counter_kind(other)?,
                1,
            )),
        },
        v2::ConditionExpr::HasKeyword { subject, keyword } if is_static_self_subject(subject) => {
            if let Ok(ab) = lower_keyword_kind_plain(*keyword) {
                Ok(EngineConditionExpr::source_has_keyword(ab))
            } else {
                lower_static_via_world_eval(cond, ctx)
            }
        }
        v2::ConditionExpr::SubjectAttachedTo { subject, target }
            if is_static_self_subject(subject) =>
        {
            let subj = v2::SubjectRef::All(target.clone());
            if let Ok(sel) = lower_permanent_selector(&subj, ctx) {
                return Ok(EngineConditionExpr::AttachedHostMatches(Box::new(sel)));
            }
            lower_static_via_world_eval(cond, ctx)
        }
        v2::ConditionExpr::Controls {
            player: v2::PlayerRef::You,
            filter,
            min_count,
        } if *min_count >= 1 => {
            let subj = v2::SubjectRef::All(filter.clone());
            if let Ok(sel) = lower_permanent_selector(&subj, ctx) {
                return Ok(EngineConditionExpr::controls_selector_at_least(
                    sel, *min_count,
                ));
            }
            lower_static_via_world_eval(cond, ctx)
        }
        v2::ConditionExpr::Controls {
            player: v2::PlayerRef::AnyOpponent,
            filter,
            min_count,
        } if *min_count >= 1 => {
            let subj = v2::SubjectRef::All(filter.clone());
            if let Ok(sel) = lower_permanent_selector(&subj, ctx) {
                return Ok(EngineConditionExpr::opponent_controls_selector_at_least(
                    sel, *min_count,
                ));
            }
            lower_static_via_world_eval(cond, ctx)
        }
        v2::ConditionExpr::ZoneMetric {
            zone:
                v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::Default | v2::ZoneOwner::You,
                },
            kind: v2::ZoneMetricKind::DistinctCardTypes,
            min_count: 4,
        } => Ok(EngineConditionExpr::delirium()),
        v2::ConditionExpr::EventCheck(v2::EventCheckKind::MostCommonColor(mask)) => {
            let set = lower_color_set(*mask);
            if set.len() == 1
                && let Some(color) = set.into_iter().next()
            {
                return Ok(EngineConditionExpr::most_common_permanent_color(
                    color, true,
                ));
            }
            Err(LoweringError::Unsupported(
                "v2:static-cond:most-common-color",
            ))
        }
        _ => lower_static_via_world_eval(cond, ctx),
    }
}

fn lower_static_via_world_eval(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineConditionExpr> {
    let rc = lower_resolution_condition(cond, ctx)?;
    if !rc.is_world_evaluable() {
        return Err(LoweringError::Unsupported(
            "v2:static-cond:not-world-evaluable",
        ));
    }
    Ok(EngineConditionExpr::from_resolution(rc))
}

/// Lower `Unless { body: [ZoneOp(Exile, Each(flt))], condition: Or(SubjectMatches(It, Colorless), SubjectIsOnlyControllerChosenColor(It)) }`
/// (e.g. Selective Obliteration) into a single simultaneous `MoveZone` filtered by
/// `ObjectColorFilter::ControllerChosenColor { only_that_color: true, exclude_colorless: true, negated: true }`.
pub(super) fn try_lower_unless_controller_chosen_color(
    body: &[v2::Effect],
    cond: &v2::ConditionExpr,
    acc: &mut super::ctx::BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let [
        v2::Effect::ZoneOp {
            op:
                v2::ZoneOpKind::Exile {
                    face_down,
                    counters: None,
                },
            subject: v2::SubjectRef::Each(flt) | v2::SubjectRef::All(flt),
            from,
            to: None,
            except: None,
            count: None,
            ..
        },
    ] = body
    else {
        return Ok(false);
    };
    if !from.is_empty() {
        return Ok(false);
    }
    let is_colorless_it = |c: &v2::ConditionExpr| {
        matches!(
            c,
            v2::ConditionExpr::SubjectMatches { subject, filter }
                if matches!(subject.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
                    && filter.color_arity == Some(ast::ColorArity::Colorless)
                    && filter.predicates.is_empty()
        )
    };
    let is_only_chosen_it = |c: &v2::ConditionExpr| {
        matches!(
            c,
            v2::ConditionExpr::SubjectIsOnlyControllerChosenColor(subj)
                if matches!(subj.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
        )
    };
    let exclude_colorless = match cond {
        v2::ConditionExpr::Or(a, b)
            if (is_colorless_it(a) && is_only_chosen_it(b))
                || (is_only_chosen_it(a) && is_colorless_it(b)) =>
        {
            true
        }
        other if is_only_chosen_it(other) => false,
        _ => return Ok(false),
    };
    let mut ef = lower_object_filter(flt, ctx)?;
    ef = ef.map_clauses(|mut c| {
        c.color = spellwake_engine::program::ObjectColorFilter::ControllerChosenColor {
            only_that_color: true,
            exclude_colorless,
            negated: true,
        };
        c
    });
    let dest = spellwake_engine::toolbox::ZoneDest::Exile {
        face_down: *face_down,
        viewer: None,
        link_to_source: ctx.link_exiles_to_source,
        delayed_return: None,
        link_group: None,
    };
    acc.push(spellwake_engine::program::Instruction::ZoneOp(Box::new(
        spellwake_engine::toolbox::ZoneOpSpec::move_all(
            ObjectQuery::zone(spellwake_engine::toolbox::QueryZone::Battlefield, ef),
            dest,
        ),
    )));
    Ok(true)
}

pub(super) fn lower_branch_or_else(
    condition: &v2::ConditionExpr,
    then_body: &[v2::Effect],
    otherwise_body: &[v2::Effect],
    acc: &mut super::ctx::BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    use spellwake_engine::program::Instruction;
    let has_optional_cast = then_body.iter().any(|e| {
        matches!(
            e,
            v2::Effect::Optional { body, .. }
                if body.iter().any(|inner| matches!(
                    inner,
                    v2::Effect::MutatePlayer {
                        mutation: v2::PlayerMutation::GrantPlayPermission { .. },
                        ..
                    }
                ))
        )
    });
    if !has_optional_cast {
        return super::effect::lower_branch_condition(
            condition,
            then_body,
            otherwise_body,
            acc,
            ctx,
        );
    }
    let cast_slot = ctx.alloc_binding()?;
    let saved_len = acc.instructions.len();
    super::effect::lower_branch_condition(condition, then_body, &[], acc, ctx)?;
    let mut wired_cast = false;
    for ins in &mut acc.instructions[saved_len..] {
        if let Instruction::StackOp(spec) = ins
            && let spellwake_engine::toolbox::StackOpKind::ImmediateCast(imm) = &mut spec.op
            && imm.bind_succeeded.is_none()
        {
            imm.bind_succeeded = Some(cast_slot);
            wired_cast = true;
        }
    }
    if !wired_cast {
        acc.instructions.truncate(saved_len);
        return super::effect::lower_branch_condition(
            condition,
            then_body,
            otherwise_body,
            acc,
            ctx,
        );
    }
    acc.instructions.insert(
        saved_len,
        Instruction::BindEnv {
            binding: cast_slot,
            value: Box::new(spellwake_engine::toolbox::ExecValue::Bool(false)),
        },
    );
    for ins in &mut acc.instructions[saved_len + 1..] {
        match ins {
            Instruction::BranchCondition { destination, .. }
            | Instruction::Jump { destination } => *destination += 1,
            _ => {}
        }
    }
    let mut else_acc = super::ctx::BodyAcc::new();
    else_acc.target = acc.target.clone();
    else_acc.target_set = acc.target_set;
    super::effect::lower_effects_into(otherwise_body, &mut else_acc, ctx)?;
    if else_acc.target_set && !acc.target_set {
        acc.target = else_acc.target;
        acc.target_set = true;
    }
    let branch_idx = acc.instructions.len();
    let skip_dest = branch_idx + 1 + else_acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(spellwake_engine::toolbox::ConditionExpr::Not(Box::new(
            spellwake_engine::toolbox::ConditionExpr::BoundBool(cast_slot),
        ))),
        destination: skip_dest,
    });
    let base = acc.instructions.len();
    for mut ins in else_acc.instructions {
        match &mut ins {
            Instruction::BranchCondition { destination, .. }
            | Instruction::Jump { destination } => *destination += base,
            _ => {}
        }
        acc.push(ins);
    }
    Ok(())
}

pub(super) struct BranchThenScope {
    prev_paired: Option<spellwake_engine::program::RelationReference>,
    prev_excess_filter: Option<spellwake_engine::program::ObjectFilter>,
    prev_that_player_selector: Option<spellwake_engine::toolbox::PlayerSelector>,
    prev_last_moved_override: Option<(
        Option<spellwake_engine::toolbox::BindingId>,
        spellwake_engine::toolbox::BindingId,
    )>,
    prev_in_mana_spent_branch: bool,
}

fn cond_checks_mana_spent(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            matches!(
                lhs.as_ref(),
                v2::ValueExpr::ManaPaidThisWay | v2::ValueExpr::ManaGroupSpentToCast { .. }
            ) || matches!(
                rhs.as_ref(),
                v2::ValueExpr::ManaPaidThisWay | v2::ValueExpr::ManaGroupSpentToCast { .. }
            )
        }
        v2::ConditionExpr::EventCheck(v2::EventCheckKind::ManaCostSpent { .. }) => true,
        v2::ConditionExpr::And(lhs, rhs) => {
            cond_checks_mana_spent(lhs) || cond_checks_mana_spent(rhs)
        }
        _ => false,
    }
}

fn cond_checks_not_put_onto_battlefield(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Flag(v2::ConditionFlag::NotPutOntoBattlefieldWithThisAbility) => true,
        v2::ConditionExpr::And(lhs, rhs) => {
            cond_checks_not_put_onto_battlefield(lhs) || cond_checks_not_put_onto_battlefield(rhs)
        }
        _ => false,
    }
}

pub(super) fn push_branch_then_scope(
    cond: &v2::ConditionExpr,
    acc: &super::ctx::BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> BranchThenScope {
    let mut saved = BranchThenScope {
        prev_paired: ctx.paired_partner_antecedent,
        prev_excess_filter: ctx.excess_damage_filter,
        prev_that_player_selector: ctx.bindings.that_player_selector.clone(),
        prev_last_moved_override: None,
        prev_in_mana_spent_branch: ctx.in_mana_spent_branch,
    };
    if cond_checks_mana_spent(cond) {
        ctx.in_mana_spent_branch = true;
    }
    if cond_checks_not_put_onto_battlefield(cond)
        && let Some(rev_slot) = ctx.last_reveal_binding
        && ctx.last_moved_binding != Some(rev_slot)
    {
        saved.prev_last_moved_override = Some((ctx.last_moved_binding, rev_slot));
        ctx.last_moved_binding = Some(rev_slot);
    }
    if let Some(rel_ref) = paired_partner_relation_for_cond(cond, acc, ctx) {
        ctx.paired_partner_antecedent = Some(rel_ref);
    }
    if let v2::ConditionExpr::PriorActionMatched {
        action: v2::PriorActionKind::ExcessDamageThisWay,
        filter,
    } = cond
        && !filter.is_empty()
    {
        let simplified = simplify_any_of_predicates(filter);
        if let Ok(obj_filter) = lower_object_filter(&simplified, ctx) {
            ctx.excess_damage_filter = Some(obj_filter);
        }
    }
    if matches!(
        cond,
        v2::ConditionExpr::EventCheck(v2::EventCheckKind::PriorObjectEvent(
            v2::PriorActionKind::DealtDamageThisWay
        ))
    ) && !ctx.in_loop_player
        && ctx.bindings.that_player_selector.is_none()
        && acc.target_set
        && matches!(
            acc.target,
            spellwake_engine::program::BodyTarget::AnyTarget(_)
        )
    {
        ctx.bindings.that_player_selector = Some(spellwake_engine::toolbox::PlayerSelector::Bound(
            spellwake_engine::toolbox::BindingId::LAST_DAMAGED_PLAYERS,
        ));
    }
    saved
}

pub(super) fn pop_branch_then_scope(saved: BranchThenScope, ctx: &mut LowerCtx<'_>) {
    ctx.paired_partner_antecedent = saved.prev_paired;
    ctx.excess_damage_filter = saved.prev_excess_filter;
    ctx.bindings.that_player_selector = saved.prev_that_player_selector;
    ctx.in_mana_spent_branch = saved.prev_in_mana_spent_branch;
    if let Some((prev_moved, overridden)) = saved.prev_last_moved_override
        && ctx.last_moved_binding == Some(overridden)
    {
        ctx.last_moved_binding = prev_moved;
    }
}

pub(super) fn paired_partner_relation_for_cond(
    cond: &v2::ConditionExpr,
    acc: &super::ctx::BodyAcc,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_engine::program::RelationReference> {
    use spellwake_engine::program::RelationReference;
    let v2::ConditionExpr::SubjectState {
        subject,
        state: v2::ObjectStateKind::Paired,
    } = cond
    else {
        return None;
    };
    match subject.as_ref() {
        v2::SubjectRef::SelfObject => Some(RelationReference::Source),
        v2::SubjectRef::TargetObject { .. } => Some(RelationReference::Target),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        ) => {
            if acc.target_set && super::atoms::target_is_object_like(&acc.target) {
                Some(RelationReference::Target)
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                Some(RelationReference::TriggerSubject)
            } else if ctx.self_antecedent {
                Some(RelationReference::Source)
            } else {
                None
            }
        }
        _ => None,
    }
}
