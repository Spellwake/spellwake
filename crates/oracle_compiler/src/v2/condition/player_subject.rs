//! Player-headed and subject-headed [`ConditionExpr`] predicates for `v2`.

use crate::ast::{
    CardTypeMask, CombatState, CompareOp, ControllerRelation, PlayerStatKind, StatKind,
};
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_kind, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, ConditionFlag, EventCheckKind, FilterConditionKind, FilterFlags,
    FilterPredicate, ObjectFilter, ObjectStateKind, PlayerConditionKind, PlayerRef,
    PriorActionKind, SharedProperty, SubjectConditionKind, SubjectRef, TurnEventKind, ValueExpr,
    ZoneKind, ZoneMetricKind, ZoneOwner, ZoneRef,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

use super::{
    at_cond_boundary, cmp_cond, eat_optional_counter_kind, eat_prefix_cmp_op, eat_stat_kind,
    eat_suffix_cmp_op, eat_table, not_cond, obj_stat_val, player_check, player_stat_val,
    to_min_u16,
};

pub(super) fn parse_player_or_subject_condition(
    ts: &mut TokenStream<'_>,
) -> PResult<ConditionExpr> {
    // Player-headed conditions (`you control ...`, `you've gained life this turn`, `an opponent has cast a ... spell this turn`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            if ts.eat_any_word(&["control", "controls"]) {
                if player == PlayerRef::You && ts.eat_tilde() {
                    return Ok(ConditionExpr::Flag(ConditionFlag::ControlsSelf));
                }
                if ts.eat_word("more")
                    && let Ok(filter) = try_parse(ts, parse_object_filter)
                    && ts.eat_word("than")
                    && let Ok(other) = try_parse(ts, parse_player_ref)
                {
                    return Ok(ConditionExpr::ControlsMoreThan {
                        player,
                        other,
                        filter: Box::new(filter),
                    });
                }
                if ts.eat_word("no") {
                    if let Ok(filter) = try_parse(ts, parse_object_filter) {
                        return Ok(not_cond(ConditionExpr::Controls {
                            player,
                            filter: Box::new(filter),
                            min_count: 1,
                        }));
                    }
                    ts.restore(cp);
                } else if ts.eat_word("neither") {
                    if ts.eat_phrase(&["of", "them"]) {
                        return Ok(not_cond(ConditionExpr::ControlsSubject {
                            player,
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
                        }));
                    }
                    if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
                        filter.predicates.push(FilterPredicate::AmongPriorCards);
                        return Ok(not_cond(ConditionExpr::Controls {
                            player,
                            filter: Box::new(filter),
                            min_count: 1,
                        }));
                    }
                    ts.restore(cp);
                } else {
                    let _ = ts.eat_phrase(&["at", "least"]);
                    let (min_count, is_fewer) = if let Some(n) = ts.next_number(false) {
                        let fewer = ts.eat_phrase(&["or", "fewer"]);
                        if !fewer {
                            let _ = ts.eat_phrase(&["or", "more"]);
                        }
                        (to_min_u16(n), fewer)
                    } else {
                        let _ = ts.eat_any_word(&["a", "an"]);
                        (1, false)
                    };
                    if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
                        // Support `with (greater|lesser) <stat> than <subj>` (e.g. `a Villain with greater mana value than that creature`),
                        // including when `parse_object_filter` already consumed `with (greater|lesser|equal or ...) <stat>`.
                        {
                            let wcp = ts.checkpoint();
                            if ts.eat_word("with") {
                                let cmp_op = if ts.eat_word("greater") {
                                    Some(CompareOp::Gt)
                                } else if ts.eat_word("lesser") {
                                    Some(CompareOp::Lt)
                                } else {
                                    None
                                };
                                if let Some(op) = cmp_op
                                    && let Some(stat) = eat_stat_kind(ts)
                                    && ts.eat_word("than")
                                    && let Ok(other) = try_parse(ts, parse_subject_ref)
                                {
                                    filter.stat_bounds.push(crate::v2::ir::StatBound {
                                        stat,
                                        op,
                                        value: Box::new(obj_stat_val(other, stat)),
                                    });
                                } else {
                                    ts.restore(wcp);
                                }
                            } else if let Some(last_bound) = filter.stat_bounds.last_mut()
                                && matches!(*last_bound.value, ValueExpr::ObjectStat { .. })
                                && ts.eat_word("than")
                                && let Ok(other) = try_parse(ts, parse_subject_ref)
                            {
                                let stat = last_bound.stat;
                                let scp = ts.checkpoint();
                                let rhs_stat = if ts.eat_word("'s") {
                                    if let Some(s) = eat_stat_kind(ts) {
                                        s
                                    } else {
                                        ts.restore(scp);
                                        stat
                                    }
                                } else {
                                    stat
                                };
                                *last_bound.value = obj_stat_val(other, rhs_stat);
                            } else {
                                ts.restore(wcp);
                            }
                        }
                        // Support `you control a permanent of each color`
                        if ts.eat_phrase(&["of", "each", "color"]) {
                            return Ok(ConditionExpr::FilterCheck {
                                filter: Box::new(filter),
                                kind: FilterConditionKind::ColorsAmong,
                                value: 5,
                            });
                        }
                        let first_cond = if !is_fewer
                            && min_count == 1
                            && filter.any_types == CardTypeMask::LAND
                            && ts.eat_phrase(&["of", "each", "basic", "land", "type"])
                        {
                            cmp_cond(
                                ValueExpr::DomainCount(player),
                                CompareOp::Ge,
                                ValueExpr::Const(5),
                            )
                        } else if is_fewer {
                            not_cond(ConditionExpr::Controls {
                                player,
                                filter: Box::new(filter),
                                min_count: min_count.saturating_add(1),
                            })
                        } else {
                            ConditionExpr::Controls {
                                player,
                                filter: Box::new(filter),
                                min_count,
                            }
                        };
                        // Support `you control <flt1> and <flt2> [of each color]` or `you control <flt1> or <flt2>`
                        let acp = ts.checkpoint();
                        if ts.eat_word("and") {
                            let min2 = if let Some(n2) = ts.next_number(false) {
                                let _ = ts.eat_phrase(&["or", "more"]);
                                to_min_u16(n2)
                            } else {
                                1
                            };
                            if let Ok(flt2) = try_parse(ts, parse_object_filter) {
                                let rhs_cond = if ts.eat_phrase(&["of", "each", "color"]) {
                                    use crate::ast::ColorMask;
                                    let colors = [
                                        ColorMask::WHITE,
                                        ColorMask::BLUE,
                                        ColorMask::BLACK,
                                        ColorMask::RED,
                                        ColorMask::GREEN,
                                    ];
                                    let mut iter = colors.into_iter().map(|c| {
                                        let mut cf = flt2.clone();
                                        cf.any_colors = cf.any_colors.union(c);
                                        ConditionExpr::Controls {
                                            player,
                                            filter: Box::new(cf),
                                            min_count: min2,
                                        }
                                    });
                                    let first_c = iter.next().expect("non-empty 5 colors");
                                    iter.fold(first_c, |acc, item| {
                                        ConditionExpr::And(Box::new(acc), Box::new(item))
                                    })
                                } else {
                                    ConditionExpr::Controls {
                                        player,
                                        filter: Box::new(flt2),
                                        min_count: min2,
                                    }
                                };
                                return Ok(ConditionExpr::And(
                                    Box::new(first_cond),
                                    Box::new(rhs_cond),
                                ));
                            }
                        }
                        ts.restore(acp);
                        if ts.eat_word("or")
                            && let Ok(flt2) = try_parse(ts, parse_object_filter)
                            && at_cond_boundary(ts)
                        {
                            return Ok(ConditionExpr::Or(
                                Box::new(first_cond),
                                Box::new(ConditionExpr::Controls {
                                    player,
                                    filter: Box::new(flt2),
                                    min_count: 1,
                                }),
                            ));
                        }
                        ts.restore(acp);
                        return Ok(first_cond);
                    }
                    if !is_fewer
                        && min_count == 1
                        && let Ok(subj) = try_parse(ts, parse_subject_ref)
                    {
                        return Ok(ConditionExpr::ControlsSubject {
                            player,
                            subject: Box::new(subj),
                        });
                    }
                }
            }
            {
                let hcp = ts.checkpoint();
                if ts.eat_any_word(&["has", "have", "had"]) {
                    if ts.eat_phrase(&["more", "life", "than"]) {
                        let other_opt = try_parse(ts, parse_player_ref).ok().or_else(|| {
                            ts.eat_any_phrase(&[
                                &["another", "of", "your", "opponents"],
                                &["another", "opponent"],
                            ])
                            .then_some(PlayerRef::EachOtherOpponent)
                        });
                        if let Some(other) = other_opt {
                            return Ok(cmp_cond(
                                player_stat_val(player, PlayerStatKind::LifeTotal),
                                CompareOp::Gt,
                                player_stat_val(other, PlayerStatKind::LifeTotal),
                            ));
                        }
                    }
                    if ts.eat_any_phrase(&[
                        &["no", "cards", "in", "hand"],
                        &["no", "cards", "in", "their", "hand"],
                        &["no", "cards", "in", "your", "hand"],
                    ]) {
                        return Ok(cmp_cond(
                            player_stat_val(player, PlayerStatKind::CardsInHand),
                            CompareOp::Eq,
                            ValueExpr::Const(0),
                        ));
                    }
                    if ts.eat_any_phrase(&[
                        &["a", "card", "in", "hand"],
                        &["a", "card", "in", "their", "hand"],
                        &["a", "card", "in", "your", "hand"],
                    ]) {
                        return Ok(cmp_cond(
                            player_stat_val(player, PlayerStatKind::CardsInHand),
                            CompareOp::Ge,
                            ValueExpr::Const(1),
                        ));
                    }
                    let exact = ts.eat_word("exactly");
                    if let Some(n) = ts.next_number(false) {
                        let op = if exact {
                            CompareOp::Eq
                        } else {
                            eat_suffix_cmp_op(ts, true, true)
                        };
                        if ts.eat_any_phrase(&[
                            &["cards", "in", "their", "graveyard"],
                            &["cards", "in", "your", "graveyard"],
                            &["card", "in", "their", "graveyard"],
                        ]) {
                            let zone = ZoneRef {
                                zone: ZoneKind::Graveyard,
                                owner: if player == PlayerRef::You {
                                    ZoneOwner::You
                                } else {
                                    ZoneOwner::ThatPlayer
                                },
                            };
                            return Ok(cmp_cond(
                                ValueExpr::Count(Box::new(ObjectFilter {
                                    any_card: true,
                                    zones: vec![zone],
                                    ..Default::default()
                                })),
                                op,
                                ValueExpr::Const(n),
                            ));
                        }
                        if ts.eat_any_phrase(&[
                            &["cards", "in", "hand"],
                            &["card", "in", "hand"],
                            &["cards", "in", "their", "hand"],
                            &["cards", "in", "your", "hand"],
                        ]) {
                            return Ok(cmp_cond(
                                player_stat_val(player, PlayerStatKind::CardsInHand),
                                op,
                                ValueExpr::Const(n),
                            ));
                        }
                        if ts.eat_any_word(&["opponents", "opponent"]) {
                            return Ok(cmp_cond(
                                ValueExpr::OpponentsCount,
                                op,
                                ValueExpr::Const(n),
                            ));
                        }
                        if ts.eat_word("life") {
                            return Ok(cmp_cond(
                                player_stat_val(player, PlayerStatKind::LifeTotal),
                                op,
                                ValueExpr::Const(n),
                            ));
                        }
                        {
                            let fcp = ts.checkpoint();
                            if let Ok(flt) = try_parse(ts, parse_object_filter)
                                && !flt.zones.is_empty()
                            {
                                return Ok(cmp_cond(
                                    ValueExpr::Count(Box::new(flt)),
                                    op,
                                    ValueExpr::Const(n),
                                ));
                            }
                            ts.restore(fcp);
                        }
                        if op == CompareOp::Ge
                            && let Ok(kind) = try_parse(ts, parse_counter_kind)
                            && ts.eat_any_word(&["counters", "counter"])
                        {
                            return Ok(ConditionExpr::PlayerHasCounters {
                                player,
                                kind,
                                min_count: to_min_u16(n),
                            });
                        }
                    }
                }
                ts.restore(hcp);
            }
            if ts.eat_any_word(&["own", "owns"]) {
                let _ = ts.eat_phrase(&["at", "least"]);
                let min_count = if let Some(n) = ts.next_number(false) {
                    let _ = ts.eat_phrase(&["or", "more"]);
                    to_min_u16(n)
                } else {
                    1
                };
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    if let Some(zone) = flt.zones.pop() {
                        return Ok(ConditionExpr::ZoneHasCount {
                            filter: Box::new(flt),
                            zone,
                            min_count,
                        });
                    }
                    // `exiled cards ...` puts `AffectedByPriorAction(ExiledThisWay)` without `zones`
                    if flt.predicates.iter().any(|p| {
                        matches!(
                            p,
                            FilterPredicate::AffectedByPriorAction(PriorActionKind::ExiledThisWay)
                        )
                    }) {
                        let owner = match player {
                            PlayerRef::You => ZoneOwner::You,
                            PlayerRef::AnyOpponent | PlayerRef::EachOpponent => ZoneOwner::Opponent,
                            PlayerRef::ThatPlayer => ZoneOwner::ThatPlayer,
                            _ => ZoneOwner::EachPlayer,
                        };
                        return Ok(ConditionExpr::ZoneHasCount {
                            filter: Box::new(flt),
                            zone: ZoneRef {
                                zone: ZoneKind::Exile,
                                owner,
                            },
                            min_count,
                        });
                    }
                }
            }
            if ts.eat_any_phrase(&[&["don't", "have"], &["doesn't", "have"]]) {
                let hcp = ts.checkpoint();
                let _ = ts.eat_any_word(&["any", "a", "an"]);
                if let Ok(kind) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counters", "counter"])
                {
                    return Ok(not_cond(ConditionExpr::PlayerHasCounters {
                        player,
                        kind,
                        min_count: 1,
                    }));
                }
                ts.restore(hcp);
            }
            if ts.eat_any_phrase(&[&["don't", "control"], &["doesn't", "control"]]) {
                let _ = ts.eat_any_word(&["a", "an"]);
                if let Ok(filter) = try_parse(ts, parse_object_filter) {
                    return Ok(not_cond(ConditionExpr::Controls {
                        player,
                        filter: Box::new(filter),
                        min_count: 1,
                    }));
                }
                if let Ok(subj) = try_parse(ts, parse_subject_ref) {
                    return Ok(not_cond(ConditionExpr::ControlsSubject {
                        player,
                        subject: Box::new(subj),
                    }));
                }
            }
            if ts.eat_any_phrase(&[&["has", "cast"], &["cast"]]) {
                let min_count = if let Some(n) = ts.next_number(false) {
                    let _ = ts.eat_phrase(&["or", "more"]);
                    to_min_u16(n)
                } else {
                    1
                };
                let filter = opt(ts, parse_object_filter).map(Box::new);
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::SpellCast,
                        filter,
                        min_count,
                    });
                }
            }
            if ts.eat_phrase(&["attacked", "with", "creatures", "with", "total", "power"])
                && let Some(n) = ts.next_number(false)
                && ts.eat_any_phrase(&[&["or", "greater"], &["or", "more"]])
            {
                let _ = ts.eat_any_phrase(&[&["this", "combat"], &["this", "turn"]]);
                return Ok(player_check(
                    player,
                    PlayerConditionKind::AttackedWithTotalPower { min_power: n },
                ));
            }
            if ts.eat_phrase(&["gained", "and", "lost", "life", "this", "turn"]) {
                return Ok(ConditionExpr::And(
                    Box::new(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::LifeGained,
                        filter: None,
                        min_count: 1,
                    }),
                    Box::new(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::LifeLost,
                        filter: None,
                        min_count: 1,
                    }),
                ));
            }
            if ts.eat_phrase(&["gained", "or", "lost", "life", "this", "turn"]) {
                return Ok(ConditionExpr::Or(
                    Box::new(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::LifeGained,
                        filter: None,
                        min_count: 1,
                    }),
                    Box::new(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::LifeLost,
                        filter: None,
                        min_count: 1,
                    }),
                ));
            }
            if ts.eat_phrase(&["lost", "life", "last", "turn"]) {
                return Ok(player_check(player, PlayerConditionKind::LostLifeLastTurn));
            }
            if ts.eat_phrase(&["didn't", "cast", "a", "spell", "this", "turn"]) {
                return Ok(not_cond(ConditionExpr::PlayerTurnEvent {
                    player,
                    event: TurnEventKind::SpellCast,
                    filter: None,
                    min_count: 1,
                }));
            }
            if ts.eat_any_phrase(&[
                &["didn't", "cast", "it", "from", "your", "hand"],
                &["didn't", "cast", "it", "from", "their", "hand"],
            ]) {
                return Ok(not_cond(ConditionExpr::Flag(
                    ConditionFlag::WasCastFromHand,
                )));
            }
            if ts.eat_phrase(&["attacked", "with"]) {
                let acp = ts.checkpoint();
                if ts.eat_word("exactly")
                    && let Some(n) = ts.next_number(false)
                    && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
                {
                    flt.flags = flt.flags.union(FilterFlags::ATTACKED_THIS_TURN);
                    if flt.controller.is_none() {
                        flt.controller = controller_relation_for_player(player);
                    }
                    return Ok(cmp_cond(
                        ValueExpr::Count(Box::new(flt)),
                        CompareOp::Eq,
                        ValueExpr::Const(n),
                    ));
                }
                ts.restore(acp);
                let at_least = ts.eat_phrase(&["at", "least"]);
                let min_count = if let Some(n) = ts.next_number(false) {
                    if !at_least {
                        let _ = ts.eat_phrase(&["or", "more"]);
                    }
                    Some(to_min_u16(n))
                } else {
                    None
                };
                if let Some(mc) = min_count
                    && ts.eat_any_word(&["creatures", "creature"])
                    && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
                {
                    return Ok(player_check(
                        player,
                        PlayerConditionKind::AttackedWithCount { min_count: mc },
                    ));
                }
                ts.restore(acp);
                let _ = ts.eat_phrase(&["at", "least"]);
                let flt_min = if let Some(n) = ts.next_number(false) {
                    let _ = ts.eat_phrase(&["or", "more"]);
                    to_min_u16(n)
                } else {
                    1
                };
                if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
                {
                    flt.flags = flt.flags.union(FilterFlags::ATTACKED_THIS_TURN);
                    return Ok(ConditionExpr::Controls {
                        player,
                        filter: Box::new(flt),
                        min_count: flt_min,
                    });
                }
                ts.restore(acp);
            }
            if ts.eat_phrase(&["didn't", "attack"])
                && let Ok(defender) = try_parse(ts, parse_player_ref)
            {
                let _ =
                    ts.eat_any_phrase(&[&["this", "turn"], &["that", "turn"], &["this", "combat"]]);
                return Ok(not_cond(ConditionExpr::Controls {
                    player,
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        flags: FilterFlags::ATTACKED_THIS_TURN,
                        predicates: vec![FilterPredicate::AttackedPlayerThisTurn(defender)],
                        ..Default::default()
                    }),
                    min_count: 1,
                }));
            }
            if ts.eat_word("attacked")
                && let Ok(defender) = try_parse(ts, parse_player_ref)
            {
                let mut flt = ObjectFilter {
                    any_types: CardTypeMask::CREATURE,
                    flags: FilterFlags::ATTACKED_THIS_TURN,
                    ..Default::default()
                };
                if ts.eat_any_word(&["and/or", "or"])
                    && let Ok(extra_target) = try_parse(ts, parse_object_filter)
                {
                    flt.predicates
                        .push(FilterPredicate::TargetsSubject(Box::new(
                            SubjectRef::Compound(vec![
                                SubjectRef::Player(defender),
                                SubjectRef::Group(Box::new(extra_target)),
                            ]),
                        )));
                } else {
                    flt.predicates
                        .push(FilterPredicate::AttackedPlayerThisTurn(defender));
                }
                let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
                return Ok(ConditionExpr::Controls {
                    player,
                    filter: Box::new(flt),
                    min_count: 1,
                });
            }
            // `<player> (was|were) attacked [this turn|this combat] by [<N> or more] <flt> [this turn|this combat]`
            if ts.eat_any_phrase(&[&["was", "attacked"], &["were", "attacked"]]) {
                let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
                if ts.eat_word("by") {
                    let _ = ts.eat_phrase(&["at", "least"]);
                    let min_n = if let Some(n) = ts.next_number(false) {
                        let _ = ts.eat_phrase(&["or", "more"]);
                        n
                    } else {
                        1
                    };
                    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                        let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
                        flt.predicates
                            .push(FilterPredicate::AttackedPlayerThisTurn(player));
                        return Ok(cmp_cond(
                            ValueExpr::Count(Box::new(flt)),
                            CompareOp::Ge,
                            ValueExpr::Const(min_n),
                        ));
                    }
                }
            }
            {
                let dcp = ts.checkpoint();
                let neg_dealt = ts.eat_any_phrase(&[
                    &["wasn't", "dealt"],
                    &["weren't", "dealt"],
                    &["hasn't", "been", "dealt"],
                    &["haven't", "been", "dealt"],
                ]);
                let pos_dealt = !neg_dealt
                    && ts.eat_any_phrase(&[
                        &["was", "dealt"],
                        &["were", "dealt"],
                        &["has", "been", "dealt"],
                        &["have", "been", "dealt"],
                    ]);
                if neg_dealt || pos_dealt {
                    let by_cp = ts.checkpoint();
                    if !neg_dealt {
                        let by_combat = ts.eat_word("combat");
                        if ts.eat_phrase(&["damage", "by"]) {
                            let _ = ts.eat_phrase(&["at", "least"]);
                            let min_n = if let Some(n) = ts.next_number(false) {
                                let _ = ts.eat_phrase(&["or", "more"]);
                                n
                            } else {
                                1
                            };
                            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                                && ts.eat_phrase(&["this", "turn"])
                            {
                                flt.predicates
                                    .push(FilterPredicate::DealtDamageToPlayerThisTurn(player));
                                let count_cond = cmp_cond(
                                    ValueExpr::Count(Box::new(flt)),
                                    CompareOp::Ge,
                                    ValueExpr::Const(min_n),
                                );
                                return Ok(if by_combat {
                                    ConditionExpr::And(
                                        Box::new(player_check(
                                            player,
                                            PlayerConditionKind::DealtDamageThisTurn {
                                                combat_only: true,
                                            },
                                        )),
                                        Box::new(count_cond),
                                    )
                                } else {
                                    count_cond
                                });
                            }
                        }
                    }
                    ts.restore(by_cp);
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "this", "turn"]) {
                        let base = player_check(
                            player,
                            PlayerConditionKind::DealtDamageThisTurn { combat_only },
                        );
                        return Ok(if neg_dealt { not_cond(base) } else { base });
                    }
                }
                ts.restore(dcp);
            }
            if ts.eat_word("revealed")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "way"])
            {
                return Ok(ConditionExpr::FilterCheck {
                    filter: Box::new(flt),
                    kind: FilterConditionKind::RevealedThisWay,
                    value: 1,
                });
            }
            if ts.eat_word("had") {
                let min_count = if let Some(n) = ts.next_number(false) {
                    let _ = ts.eat_phrase(&["or", "more"]);
                    to_min_u16(n)
                } else {
                    1
                };
                if let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_any_phrase(&[
                        &[
                            "enter",
                            "the",
                            "battlefield",
                            "under",
                            "your",
                            "control",
                            "this",
                            "turn",
                        ],
                        &[
                            "enter",
                            "the",
                            "battlefield",
                            "under",
                            "their",
                            "control",
                            "this",
                            "turn",
                        ],
                        &["enter", "under", "your", "control", "this", "turn"],
                        &["enter", "under", "their", "control", "this", "turn"],
                        &["enter", "the", "battlefield", "this", "turn"],
                    ])
                {
                    return Ok(ConditionExpr::PermanentEnteredThisTurn {
                        filter: Box::new(flt),
                        controller: player,
                        min_count,
                    });
                }
            }
            if ts.eat_any_phrase(&[&["gained"], &["has", "gained"]]) {
                let min_count = ts
                    .next_number(false)
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(1);
                let _ = ts.eat_phrase(&["or", "more"]);
                if ts.eat_phrase(&["life", "this", "turn"]) {
                    return Ok(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::LifeGained,
                        filter: None,
                        min_count,
                    });
                }
            }
            if ts.eat_any_phrase(&[&["discarded"], &["has", "discarded"]]) {
                let min_count = if ts.eat_word("a") {
                    1
                } else {
                    ts.next_number(false)
                        .and_then(|n| u16::try_from(n).ok())
                        .unwrap_or(1)
                };
                let _ = ts.eat_phrase(&["or", "more"]);
                if ts.eat_any_word(&["card", "cards"]) && ts.eat_phrase(&["this", "turn"]) {
                    return Ok(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::CardDiscarded,
                        filter: None,
                        min_count,
                    });
                }
            }
            if ts.eat_any_phrase(&[&["lost"], &["has", "lost"], &["have", "lost"]]) {
                let lcp = ts.checkpoint();
                if let Some(op) = eat_prefix_cmp_op(ts, false, true)
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["life", "this", "turn"])
                {
                    return Ok(cmp_cond(
                        ValueExpr::EventCountThisTurn {
                            event: TurnEventKind::LifeLost,
                            player: Some(player),
                            exclude_first: false,
                        },
                        op,
                        ValueExpr::Const(n),
                    ));
                }
                ts.restore(lcp);
                let min_count = ts
                    .next_number(false)
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(1);
                let _ = ts.eat_phrase(&["or", "more"]);
                if ts.eat_phrase(&["life", "this", "turn"]) {
                    return Ok(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::LifeLost,
                        filter: None,
                        min_count,
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // `you've gained [N or more] life this turn`
    if ts.eat_phrase(&["you've", "gained"]) {
        let min_count = ts
            .next_number(false)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(1);
        let _ = ts.eat_phrase(&["or", "more"]);
        if ts.eat_phrase(&["life", "this", "turn"]) {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::You,
                event: TurnEventKind::LifeGained,
                filter: None,
                min_count,
            });
        }
    }

    // `you've drawn [more than] <N> [or more] cards this turn` / `you drew <N> [or more] cards this turn`
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["you've", "drawn"], &["you", "drew"]]) {
            let more_than = ts.eat_phrase(&["more", "than"]);
            if let Some(n) = ts.next_number(false) {
                let _ = ts.eat_phrase(&["or", "more"]);
                if ts.eat_any_word(&["cards", "card"]) && ts.eat_phrase(&["this", "turn"]) {
                    let min_val = if more_than { n.saturating_add(1) } else { n };
                    return Ok(ConditionExpr::PlayerTurnEvent {
                        player: PlayerRef::You,
                        event: TurnEventKind::CardDrawn,
                        filter: None,
                        min_count: to_min_u16(min_val),
                    });
                }
            }
        }
        ts.restore(dcp);
    }

    // `<subj> is in the command zone or on the battlefield`
    {
        let ecp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&[
                "is",
                "in",
                "the",
                "command",
                "zone",
                "or",
                "on",
                "the",
                "battlefield",
            ])
        {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(subj),
                kind: SubjectConditionKind::InCommandZoneOrBattlefield,
            });
        }
        ts.restore(ecp);
    }
    if ts.eat_phrase(&["it", "isn't", "a", "mana", "ability"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::IsNotManaAbility));
    }
    // `there are no <flt> [on the battlefield | in <zone>]`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["there", "are", "no"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let zone = flt.zones.pop().unwrap_or(ZoneRef {
                zone: ZoneKind::Battlefield,
                owner: ZoneOwner::Default,
            });
            return Ok(not_cond(ConditionExpr::ZoneHasCount {
                filter: Box::new(flt),
                zone,
                min_count: 1,
            }));
        }
        ts.restore(ncp);
    }
    // `no opponent controls <flt>`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["no", "opponent", "controls"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(not_cond(ConditionExpr::Controls {
                player: PlayerRef::AnyOpponent,
                filter: Box::new(flt),
                min_count: 1,
            }));
        }
        ts.restore(ncp);
    }
    // `<subj> had counters on it` / `<subj> has [a|an|<kind>] counters on it` / `<subj> doesn't have a <kind> counter on it`
    // / `<subj> has the chosen name` / `<subj> dealt [combat] damage this turn` / `<subj> hasn't/haven't dealt [combat] damage yet`
    // / `<subj> attacked [or blocked] this combat` / `<subj> didn't enter the battlefield this turn` / `<subj> was[n't] cast`
    {
        let scp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            if ts.eat_any_phrase(&[
                &["had", "counters", "on", "it"],
                &["had", "counters", "on", "them"],
            ]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::HadCountersOnIt,
                });
            }
            if ts.eat_any_phrase(&[
                &["has", "counters", "on", "it"],
                &["have", "counters", "on", "them"],
            ]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::HasCounters(None),
                });
            }
            {
                let hcp = ts.checkpoint();
                let neg_cnt = ts.eat_any_phrase(&[&["doesn't", "have"], &["don't", "have"]]);
                let pos_cnt = !neg_cnt && ts.eat_any_word(&["has", "have"]);
                if neg_cnt || pos_cnt {
                    let _ = ts.eat_any_word(&["any", "a", "an"]);
                    if let Ok(ck) = try_parse(ts, parse_counter_kind)
                        && ts.eat_any_word(&["counter", "counters"])
                        && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
                    {
                        let base = ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::HasCounters(Some(ck)),
                        };
                        return Ok(if neg_cnt { not_cond(base) } else { base });
                    }
                    ts.restore(hcp);
                    let _ = ts.eat_any_phrase(&[&["doesn't", "have"], &["don't", "have"]]);
                    let _ = !neg_cnt && ts.eat_any_word(&["has", "have"]);
                    let _ = ts.eat_any_word(&["any", "a", "an"]);
                    if ts.eat_any_word(&["counter", "counters"])
                        && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
                    {
                        let base = ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::HasCounters(None),
                        };
                        return Ok(if neg_cnt { not_cond(base) } else { base });
                    }
                }
                ts.restore(hcp);
            }
            if ts.eat_phrase(&["has", "the", "chosen", "name"]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::HasChosenName,
                });
            }
            {
                let neg_cast = ts.eat_phrase(&["wasn't", "cast"]);
                let pos_cast = !neg_cast && ts.eat_phrase(&["was", "cast"]);
                if (neg_cast || pos_cast)
                    && !ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("from")
                            || w.eq_ignore_ascii_case("for")
                            || w.eq_ignore_ascii_case("using")
                    })
                {
                    let _ = ts.eat_phrase(&["this", "way"]);
                    let base = ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::WasCast,
                    };
                    return Ok(if neg_cast { not_cond(base) } else { base });
                }
            }
            if ts.eat_any_phrase(&[
                &["didn't", "enter", "the", "battlefield"],
                &["didn't", "enter"],
            ]) {
                let _ = ts.eat_any_phrase(&[
                    &["under", "your", "control"],
                    &["under", "an", "opponent's", "control"],
                    &["under", "their", "control"],
                ]);
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(not_cond(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::EnteredThisTurn,
                    }));
                }
            }
            if ts.eat_phrase(&["didn't", "attack", "or", "block"]) {
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(not_cond(ConditionExpr::SubjectState {
                        subject: Box::new(subj),
                        state: ObjectStateKind::AttackedOrBlockedThisTurn,
                    }));
                }
                if ts.eat_phrase(&["this", "combat"]) {
                    return Ok(not_cond(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::AttackedThisCombat { or_blocked: true },
                    }));
                }
            }
            if ts.eat_any_phrase(&[
                &["didn't", "attack"],
                &["hasn't", "attacked"],
                &["haven't", "attacked"],
            ]) && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
            {
                return Ok(not_cond(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::AttackedThisCombat { or_blocked: false },
                }));
            }
            if ts.eat_phrase(&["attacked", "or", "blocked", "this", "combat"]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::AttackedThisCombat { or_blocked: true },
                });
            }
            if ts.eat_any_phrase(&[
                &["attacked", "this", "combat"],
                &["attacked", "this", "turn"],
                &["has", "already", "attacked", "this", "turn"],
                &["has", "attacked", "this", "turn"],
            ]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::AttackedThisCombat { or_blocked: false },
                });
            }
            if ts.eat_any_phrase(&[
                &["hasn't", "dealt", "combat", "damage", "yet"],
                &["haven't", "dealt", "combat", "damage", "yet"],
            ]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::HasntDealtDamageYet { combat_only: true },
                });
            }
            if ts.eat_any_phrase(&[
                &["hasn't", "dealt", "damage", "yet"],
                &["haven't", "dealt", "damage", "yet"],
            ]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::HasntDealtDamageYet { combat_only: false },
                });
            }
            if ts.eat_any_phrase(&[
                &["didn't", "deal"],
                &["hasn't", "dealt"],
                &["haven't", "dealt"],
            ]) {
                let combat_only = ts.eat_word("combat");
                if ts.eat_phrase(&["damage", "this", "turn"]) {
                    return Ok(not_cond(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::DealtDamageThisTurn { combat_only },
                    }));
                }
            }
            if ts.eat_word("dealt") {
                if let Some(min_d) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more", "damage", "this", "turn"])
                {
                    return Ok(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::DamageDealtThisTurn {
                            min_damage: to_min_u16(min_d),
                        },
                    });
                }
                let combat_only = ts.eat_word("combat");
                if ts.eat_phrase(&["damage", "this", "turn"]) {
                    return Ok(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::DealtDamageThisTurn { combat_only },
                    });
                }
            }
            // `<subj> (died | didn't die) [this turn]`
            {
                let dcp = ts.checkpoint();
                let neg_die = ts.eat_phrase(&["didn't", "die"]);
                let pos_die = !neg_die && ts.eat_word("died");
                if neg_die || pos_die {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if at_cond_boundary(ts) {
                        let base = ConditionExpr::SubjectMatches {
                            subject: Box::new(subj),
                            filter: Box::new(ObjectFilter {
                                flags: FilterFlags::DIED_THIS_TURN,
                                ..Default::default()
                            }),
                        };
                        return Ok(if neg_die { not_cond(base) } else { base });
                    }
                }
                ts.restore(dcp);
            }
            // `<subj> enters as <flt>`
            if ts.eat_phrase(&["enters", "as"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && at_cond_boundary(ts)
            {
                return Ok(ConditionExpr::SubjectMatches {
                    subject: Box::new(subj),
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(scp);
    }

    // `you've committed a crime this turn` / `you've discarded a card this turn` / `there are N colors among <flt>` / `there are N or more permanent types among cards in <zone>` / `~ or another <flt> entered ...`
    if ts.eat_phrase(&["you've", "committed", "a", "crime", "this", "turn"]) {
        return Ok(player_check(
            PlayerRef::You,
            PlayerConditionKind::CommittedCrimeThisTurn,
        ));
    }
    if ts.eat_any_phrase(&[
        &["you've", "discarded", "a", "card", "this", "turn"],
        &[
            "you've",
            "discarded",
            "one",
            "or",
            "more",
            "cards",
            "this",
            "turn",
        ],
    ]) {
        return Ok(ConditionExpr::PlayerTurnEvent {
            player: PlayerRef::You,
            event: TurnEventKind::CardDiscarded,
            filter: None,
            min_count: 1,
        });
    }
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["there", "are"])
            && let Some(n) = ts.next_number(false)
        {
            let _ = ts.eat_phrase(&["or", "more"]);
            if ts.eat_phrase(&["colors", "among"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Ok(ConditionExpr::FilterCheck {
                    filter: Box::new(flt),
                    kind: FilterConditionKind::ColorsAmong,
                    value: u16::from(u8::try_from(n.max(1)).unwrap_or(5)),
                });
            }
            if ts.eat_phrase(&["permanent", "types", "among", "cards", "in"])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(ConditionExpr::ZoneMetric {
                    zone,
                    kind: ZoneMetricKind::DistinctPermanentTypes,
                    min_count: u16::from(u8::try_from(n.max(1)).unwrap_or(4)),
                });
            }
        }
        ts.restore(tcp);
    }
    if ts.eat_phrase(&["a", "creature", "is", "attacking", "you"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::CreatureAttackingYou));
    }
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["you've", "sacrificed"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(ConditionExpr::SacrificedPermanentThisTurn {
                player: PlayerRef::You,
                filter: Box::new(flt),
            });
        }
        ts.restore(scp);
    }

    // `you've cast [<N> or more] <flt> this turn`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["you've", "cast"]) {
            let min_count = if let Some(n) = ts.next_number(false) {
                let _ = ts.eat_phrase(&["or", "more"]);
                to_min_u16(n)
            } else {
                1
            };
            let filter = opt(ts, parse_object_filter).map(Box::new);
            if ts.eat_phrase(&["this", "turn"]) {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: PlayerRef::You,
                    event: TurnEventKind::SpellCast,
                    filter,
                    min_count,
                });
            }
        }
        ts.restore(ccp);
    }

    // General numeric value comparison (`<val1> (is|remains) greater than / less than / less than or equal to / equal to <val2>`)
    {
        let cp = ts.checkpoint();
        if let Ok(lhs) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["is", "remains"])
        {
            if let Some(op) = eat_prefix_cmp_op(ts, true, false)
                && let Ok(rhs) = try_parse(ts, parse_value_expr)
            {
                return Ok(cmp_cond(lhs, op, rhs));
            }
            // Suffix form: `<val1> is <val2> or greater / or less`
            if let Ok(rhs) = try_parse(ts, parse_value_expr) {
                let suffix_op = eat_suffix_cmp_op(ts, true, false);
                return Ok(cmp_cond(lhs, suffix_op, rhs));
            }
        }
        ts.restore(cp);
    }

    // `a card is exiled with it/~` / `one or more cards are exiled with it/~`
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["a", "card", "is", "exiled", "with"],
            &["one", "or", "more", "cards", "are", "exiled", "with"],
        ]) && (ts.eat_word("it") || ts.eat_tilde())
        {
            return Ok(ConditionExpr::Flag(ConditionFlag::CardsExiledWithSelf));
        }
        ts.restore(ecp);
    }

    // Subject-headed conditions (`~ is in your graveyard`, `~ is untapped`, `<subj> has/doesn't have <kw>`, `it's a <filter>`)
    {
        let cp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            // `<subj> shares a color with the most common color among all permanents [or a color tied for most common]`
            {
                let mcp = ts.checkpoint();
                if ts.eat_phrase(&["shares", "a", "color", "with"]) {
                    if ts.eat_phrase(&[
                        "the",
                        "most",
                        "common",
                        "color",
                        "among",
                        "all",
                        "permanents",
                    ]) {
                        let _ = ts.eat_any_phrase(&[
                            &["or", "a", "color", "tied", "for", "most", "common"],
                            &["or", "is", "tied", "for", "most", "common"],
                        ]);
                        let colors = [
                            crate::ast::ColorMask::WHITE,
                            crate::ast::ColorMask::BLUE,
                            crate::ast::ColorMask::BLACK,
                            crate::ast::ColorMask::RED,
                            crate::ast::ColorMask::GREEN,
                        ];
                        let mut iter = colors.into_iter().map(|c| {
                            ConditionExpr::And(
                                Box::new(ConditionExpr::SubjectMatches {
                                    subject: Box::new(subj.clone()),
                                    filter: Box::new(ObjectFilter {
                                        any_colors: c,
                                        ..Default::default()
                                    }),
                                }),
                                Box::new(ConditionExpr::EventCheck(
                                    EventCheckKind::MostCommonColor(c),
                                )),
                            )
                        });
                        if let Some(first) = iter.next() {
                            let expr = iter.fold(first, |acc, item| {
                                ConditionExpr::Or(Box::new(acc), Box::new(item))
                            });
                            return Ok(expr);
                        }
                    }
                    if let Ok(other) = try_parse(ts, parse_subject_ref)
                        && at_cond_boundary(ts)
                    {
                        return Ok(ConditionExpr::SharesTypeWith {
                            subject: Box::new(subj),
                            other: Box::new(other),
                            kind: SharedProperty::Color,
                        });
                    }
                }
                ts.restore(mcp);
            }
            if ts.eat_phrase(&["targets", "only"]) {
                let tcp = ts.checkpoint();
                if let Ok(filter) = try_parse(ts, parse_object_filter)
                    && at_cond_boundary(ts)
                {
                    return Ok(ConditionExpr::And(
                        Box::new(ConditionExpr::SubjectMatches {
                            subject: Box::new(subj.clone()),
                            filter: Box::new(ObjectFilter {
                                flags: FilterFlags::SINGLE_TARGET,
                                ..Default::default()
                            }),
                        }),
                        Box::new(ConditionExpr::TargetsFilter {
                            subject: Box::new(subj),
                            filter: Box::new(filter),
                        }),
                    ));
                }
                ts.restore(tcp);
                if let Ok(target_subj) = try_parse(ts, parse_subject_ref)
                    && at_cond_boundary(ts)
                {
                    return Ok(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            flags: FilterFlags::SINGLE_TARGET,
                            predicates: vec![FilterPredicate::TargetsSubject(Box::new(
                                target_subj,
                            ))],
                            ..Default::default()
                        }),
                    });
                }
            }
            if ts.eat_word("targets") {
                let tcp = ts.checkpoint();
                let _ = ts.eat_phrase(&["one", "or", "more"]);
                if let Ok(filter) = try_parse(ts, parse_object_filter) {
                    let or_p_cp = ts.checkpoint();
                    let or_player = if ts.eat_any_phrase(&[
                        &["or", "a", "player"],
                        &["or", "player"],
                        &["and/or", "player"],
                    ]) {
                        Some(PlayerRef::AnyPlayer)
                    } else if ts.eat_any_phrase(&[
                        &["or", "an", "opponent"],
                        &["or", "opponent"],
                        &["and/or", "opponent"],
                    ]) {
                        Some(PlayerRef::AnyOpponent)
                    } else {
                        None
                    };
                    if let Some(p) = or_player {
                        return Ok(ConditionExpr::Or(
                            Box::new(ConditionExpr::TargetsFilter {
                                subject: Box::new(subj.clone()),
                                filter: Box::new(filter),
                            }),
                            Box::new(ConditionExpr::SubjectMatches {
                                subject: Box::new(subj),
                                filter: Box::new(ObjectFilter {
                                    predicates: vec![FilterPredicate::TargetsSubject(Box::new(
                                        SubjectRef::Player(p),
                                    ))],
                                    ..Default::default()
                                }),
                            }),
                        ));
                    }
                    ts.restore(or_p_cp);
                    return Ok(ConditionExpr::TargetsFilter {
                        subject: Box::new(subj),
                        filter: Box::new(filter),
                    });
                }
                ts.restore(tcp);
                if let Ok(target_subj) = try_parse(ts, parse_subject_ref) {
                    let first = ConditionExpr::SubjectMatches {
                        subject: Box::new(subj.clone()),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::TargetsSubject(Box::new(
                                target_subj,
                            ))],
                            ..Default::default()
                        }),
                    };
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or")
                        && let Ok(flt2) = try_parse(ts, parse_object_filter)
                        && at_cond_boundary(ts)
                    {
                        return Ok(ConditionExpr::Or(
                            Box::new(first),
                            Box::new(ConditionExpr::TargetsFilter {
                                subject: Box::new(subj),
                                filter: Box::new(flt2),
                            }),
                        ));
                    }
                    ts.restore(ocp);
                    if at_cond_boundary(ts) {
                        return Ok(first);
                    }
                }
            }
            if ts.eat_phrase(&["doesn't", "target"])
                && let Ok(filter) = try_parse(ts, parse_object_filter)
            {
                return Ok(not_cond(ConditionExpr::TargetsFilter {
                    subject: Box::new(subj),
                    filter: Box::new(filter),
                }));
            }
            if ts.eat_phrase(&["attacked", "or", "blocked", "this", "turn"]) {
                return Ok(ConditionExpr::SubjectState {
                    subject: Box::new(subj),
                    state: ObjectStateKind::AttackedOrBlockedThisTurn,
                });
            }
            if ts.eat_phrase(&["is", "paired", "with", "another", "creature"]) {
                return Ok(ConditionExpr::SubjectState {
                    subject: Box::new(subj),
                    state: ObjectStateKind::Paired,
                });
            }
            {
                let ecp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["entered", "the", "battlefield"], &["entered"]]) {
                    let ctrl_opt = if ts.eat_phrase(&["under", "your", "control"]) {
                        Some(PlayerRef::You)
                    } else if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
                        Some(PlayerRef::AnyOpponent)
                    } else if ts.eat_phrase(&["under", "their", "control"]) {
                        Some(PlayerRef::ThatPlayer)
                    } else {
                        None
                    };
                    if ts.eat_phrase(&["this", "turn"]) {
                        if let Some(controller) = ctrl_opt
                            && let SubjectRef::Group(flt)
                            | SubjectRef::All(flt)
                            | SubjectRef::Each(flt) = subj
                        {
                            return Ok(ConditionExpr::PermanentEnteredThisTurn {
                                filter: flt,
                                controller,
                                min_count: 1,
                            });
                        }
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::EnteredThisTurn,
                        });
                    }
                }
                ts.restore(ecp);
            }
            if ts.eat_any_phrase(&[
                &["is", "on", "the", "battlefield"],
                &["are", "on", "the", "battlefield"],
                &["remains", "on", "the", "battlefield"],
            ]) {
                let base = ConditionExpr::InZone {
                    subject: Box::new(subj.clone()),
                    zone: ZoneRef {
                        zone: ZoneKind::Battlefield,
                        owner: ZoneOwner::Default,
                    },
                };
                let ocp = ts.checkpoint();
                if ts.eat_phrase(&["or", "in"])
                    && let Ok(zone2) = try_parse(ts, parse_zone_ref)
                {
                    return Ok(ConditionExpr::Or(
                        Box::new(base),
                        Box::new(ConditionExpr::InZone {
                            subject: Box::new(subj),
                            zone: zone2,
                        }),
                    ));
                }
                ts.restore(ocp);
                return Ok(base);
            }
            if ts.eat_any_phrase(&[
                &["remains", "attached", "to"],
                &["is", "attached", "to"],
                &["was", "attached", "to"],
            ]) {
                if let Ok(target) = try_parse(ts, parse_object_filter) {
                    return Ok(ConditionExpr::SubjectAttachedTo {
                        subject: Box::new(subj),
                        target: Box::new(target),
                    });
                }
                if let Ok(host) = try_parse(ts, parse_subject_ref)
                    && at_cond_boundary(ts)
                {
                    return Ok(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::AttachedTo(Box::new(host))],
                            ..Default::default()
                        }),
                    });
                }
            }
            if ts.eat_any_phrase(&[&["remains", "exiled"], &["remain", "exiled"]]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::RemainsExiled,
                });
            }
            if ts.eat_phrase(&["remains", "tapped"]) {
                return Ok(ConditionExpr::SubjectState {
                    subject: Box::new(subj),
                    state: ObjectStateKind::Tapped,
                });
            }
            if ts.eat_phrase(&["remains", "untapped"]) {
                return Ok(ConditionExpr::SubjectState {
                    subject: Box::new(subj),
                    state: ObjectStateKind::Untapped,
                });
            }
            if ts.eat_phrase(&["is", "in"])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                let base = ConditionExpr::InZone {
                    subject: Box::new(subj.clone()),
                    zone,
                };
                if ts.eat_phrase(&["or", "on", "the", "battlefield"]) {
                    return Ok(ConditionExpr::Or(
                        Box::new(base),
                        Box::new(ConditionExpr::InZone {
                            subject: Box::new(subj),
                            zone: ZoneRef {
                                zone: ZoneKind::Battlefield,
                                owner: ZoneOwner::Default,
                            },
                        }),
                    ));
                }
                let ocp = ts.checkpoint();
                if ts.eat_phrase(&["or", "in"])
                    && let Ok(zone2) = try_parse(ts, parse_zone_ref)
                {
                    return Ok(ConditionExpr::Or(
                        Box::new(base),
                        Box::new(ConditionExpr::InZone {
                            subject: Box::new(subj),
                            zone: zone2,
                        }),
                    ));
                }
                ts.restore(ocp);
                return Ok(base);
            }
            if ts.eat_any_phrase(&[
                &["doesn't", "have"],
                &["don't", "have"],
                &["didn't", "have"],
            ]) {
                if let Some(cond) = parse_same_property_as_tail(ts, &subj, true) {
                    return Ok(cond);
                }
                if ts.eat_phrase(&["a", "basic", "land", "type"]) {
                    return Ok(not_cond(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::HasBasicLandType],
                            ..Default::default()
                        }),
                    }));
                }
                if let Ok(kw) = try_parse(ts, parse_keyword_kind) {
                    return Ok(not_cond(ConditionExpr::HasKeyword {
                        subject: Box::new(subj),
                        keyword: kw,
                    }));
                }
            }
            if ts.eat_any_word(&["has", "have", "had"]) {
                // `<subj> has the same <prop> as [one of [the]] <other> [or <other2>]`
                if let Some(cond) = parse_same_property_as_tail(ts, &subj, false) {
                    return Ok(cond);
                }
                // `<subj> has only one target`
                if ts.eat_phrase(&["only", "one", "target"]) {
                    return Ok(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            flags: FilterFlags::SINGLE_TARGET,
                            ..Default::default()
                        }),
                    });
                }
                // `<subj> has a basic land type`
                if ts.eat_phrase(&["a", "basic", "land", "type"]) {
                    return Ok(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::HasBasicLandType],
                            ..Default::default()
                        }),
                    });
                }
                // `<subj> has the (greatest|least) <stat> or is tied for [the] (greatest|least) [<stat>] [among <flt>]`
                if let Some(cond) = parse_extreme_stat_tied_tail(ts, &subj) {
                    return Ok(cond);
                }
                // `<subj> had/has no [<kind>] counters on it`
                {
                    let ncp = ts.checkpoint();
                    if ts.eat_word("no")
                        && let Some(kind) = eat_optional_counter_kind(ts)
                    {
                        let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                        return Ok(cmp_cond(
                            ValueExpr::CounterCount {
                                subject: Box::new(subj),
                                kind,
                            },
                            CompareOp::Eq,
                            ValueExpr::Const(0),
                        ));
                    }
                    ts.restore(ncp);
                }
                // `<subj> has mana value/power/toughness <cmp> <val>`
                {
                    let scp = ts.checkpoint();
                    if let Some(stat) = eat_stat_kind(ts) {
                        const SIMPLE_PREFIX_OPS: &[(&[&str], CompareOp)] = &[
                            (&["less", "than", "or", "equal", "to"], CompareOp::Le),
                            (&["greater", "than", "or", "equal", "to"], CompareOp::Ge),
                            (&["less", "than"], CompareOp::Lt),
                            (&["greater", "than"], CompareOp::Gt),
                        ];
                        if let Some(op) = eat_table(ts, SIMPLE_PREFIX_OPS)
                            && let Ok(rhs) = try_parse(ts, parse_value_expr)
                        {
                            return Ok(cmp_cond(obj_stat_val(subj, stat), op, rhs));
                        }
                        if let Ok(rhs) = try_parse(ts, parse_value_expr) {
                            let op = eat_suffix_cmp_op(ts, true, false);
                            return Ok(cmp_cond(obj_stat_val(subj, stat), op, rhs));
                        }
                    }
                    ts.restore(scp);
                }
                // `<subj> has dealt <N> or more damage this turn`
                {
                    let dcp = ts.checkpoint();
                    if ts.eat_word("dealt")
                        && let Some(min_d) = ts.next_number(false)
                        && ts.eat_phrase(&["or", "more", "damage", "this", "turn"])
                    {
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::DamageDealtThisTurn {
                                min_damage: to_min_u16(min_d),
                            },
                        });
                    }
                    ts.restore(dcp);
                }
                // `<subj> has [greater power [or toughness] than <other>]`
                {
                    let gcp = ts.checkpoint();
                    if ts.eat_word("greater") {
                        let stat = if ts.eat_any_phrase(&[
                            &["power", "or", "toughness"],
                            &["power", "and/or", "toughness"],
                        ]) {
                            None
                        } else if ts.eat_word("power") {
                            Some(StatKind::Power)
                        } else if ts.eat_word("toughness") {
                            Some(StatKind::Toughness)
                        } else {
                            None
                        };
                        if ts.eat_word("than")
                            && let Ok(other) = try_parse(ts, parse_subject_ref)
                        {
                            return Ok(ConditionExpr::HasGreaterStatThan {
                                subject: Box::new(subj),
                                other: Box::new(other),
                                stat,
                            });
                        }
                    }
                    ts.restore(gcp);
                }
                // `<subj> has [fewer than | at least | exactly | <a/an/N> [or more/less]] <kind> counter(s) on it`
                let hcp = ts.checkpoint();
                const CNT_PREFIX_OPS: &[(&[&str], CompareOp)] = &[
                    (&["fewer", "than"], CompareOp::Lt),
                    (&["at", "least"], CompareOp::Ge),
                    (&["exactly"], CompareOp::Eq),
                ];
                let prefix_op = eat_table(ts, CNT_PREFIX_OPS);
                if let Some(n) = ts.next_number(prefix_op.is_none()) {
                    let op = if let Some(pop) = prefix_op {
                        pop
                    } else if ts.eat_phrase(&["or", "more"]) {
                        CompareOp::Ge
                    } else if ts.eat_any_phrase(&[&["or", "less"], &["or", "fewer"]]) {
                        CompareOp::Le
                    } else {
                        CompareOp::Eq
                    };
                    if let Some(kind) = eat_optional_counter_kind(ts) {
                        let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                        return Ok(cmp_cond(
                            ValueExpr::CounterCount {
                                subject: Box::new(subj),
                                kind,
                            },
                            op,
                            ValueExpr::Const(n),
                        ));
                    }
                }
                ts.restore(hcp);
                if let Ok(kw) = try_parse(ts, parse_keyword_kind) {
                    return Ok(ConditionExpr::HasKeyword {
                        subject: Box::new(subj),
                        keyword: kw,
                    });
                }
            }
            if ts.eat_phrase(&["was", "cast", "from"])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(ConditionExpr::CastFromZone {
                    subject: Box::new(subj),
                    zone,
                });
            }
            let neg_past =
                ts.eat_any_phrase(&[&["wasn't"], &["was", "not"], &["weren't"], &["were", "not"]]);
            let neg_pres = !neg_past
                && ts.eat_any_phrase(&[&["isn't"], &["is", "not"], &["aren't"], &["are", "not"]]);
            let negated = neg_past || neg_pres;
            let pos_past = !negated && ts.eat_any_word(&["was", "were"]);
            let positive = pos_past || (!negated && ts.eat_any_word(&["is", "are"]));
            let past_tense = neg_past || pos_past;
            if (negated || positive)
                && let Some(cond) = parse_subject_copula_tail(ts, &subj, negated, past_tense)
            {
                return Ok(cond);
            }
        }
        ts.restore(cp);
    }

    // `it's/they're [not] ...`
    {
        let it_cp = ts.checkpoint();
        let subj_anaph = if ts.eat_word("it's") {
            Some(AnaphoraRef::It)
        } else if ts.eat_word("they're") {
            Some(AnaphoraRef::Them)
        } else {
            None
        };
        if let Some(anaph) = subj_anaph {
            let negated = ts.eat_word("not");
            let subj = SubjectRef::Anaphora(anaph);
            if let Some(cond) = parse_subject_copula_tail(ts, &subj, negated, false) {
                return Ok(cond);
            }
        }
        ts.restore(it_cp);
    }

    super::extended::parse_extended_condition(ts)
}

fn controller_relation_for_player(player: PlayerRef) -> Option<ControllerRelation> {
    match player {
        PlayerRef::You => Some(ControllerRelation::You),
        PlayerRef::AnyOpponent | PlayerRef::EachOpponent => Some(ControllerRelation::Opponent),
        PlayerRef::ThatPlayer => Some(ControllerRelation::ThatPlayer),
        PlayerRef::DefendingPlayer => Some(ControllerRelation::DefendingPlayer),
        _ => None,
    }
}

fn parse_same_property_as_tail(
    ts: &mut TokenStream<'_>,
    subj: &SubjectRef,
    negated: bool,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    const SAME_PROPS: &[(&[&str], SharedProperty)] = &[
        (&["mana", "value"], SharedProperty::ManaValue),
        (&["power"], SharedProperty::Power),
        (&["toughness"], SharedProperty::Toughness),
        (&["color"], SharedProperty::Color),
        (&["name"], SharedProperty::Name),
        (&["card", "type"], SharedProperty::CardType),
        (&["creature", "type"], SharedProperty::CreatureType),
    ];
    if !ts.eat_phrase(&["the", "same"]) {
        return None;
    }
    let Some(kind) = eat_table(ts, SAME_PROPS) else {
        ts.restore(cp);
        return None;
    };
    if !ts.eat_word("as") {
        ts.restore(cp);
        return None;
    }
    let parse_other = |s: &mut TokenStream<'_>| -> Option<SubjectRef> {
        let ocp = s.checkpoint();
        let _ = s.eat_any_phrase(&[&["one", "of", "the"], &["one", "of"]]);
        if let Ok(flt) = try_parse(s, parse_object_filter) {
            return Some(SubjectRef::Group(Box::new(flt)));
        }
        s.restore(ocp);
        let _ = s.eat_any_phrase(&[&["one", "of", "the"], &["one", "of"]]);
        if let Ok(other) = try_parse(s, parse_subject_ref) {
            return Some(other);
        }
        s.restore(ocp);
        None
    };
    let Some(first) = parse_other(ts) else {
        ts.restore(cp);
        return None;
    };
    let mut cond = ConditionExpr::SharesTypeWith {
        subject: Box::new(subj.clone()),
        other: Box::new(first),
        kind,
    };
    loop {
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && let Some(next_other) = parse_other(ts)
        {
            cond = ConditionExpr::Or(
                Box::new(cond),
                Box::new(ConditionExpr::SharesTypeWith {
                    subject: Box::new(subj.clone()),
                    other: Box::new(next_other),
                    kind,
                }),
            );
            continue;
        }
        ts.restore(ocp);
        break;
    }
    Some(if negated { not_cond(cond) } else { cond })
}

fn parse_extreme_stat_tied_tail(
    ts: &mut TokenStream<'_>,
    subj: &SubjectRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_word("the") {
        return None;
    }
    let greatest = if ts.eat_word("greatest") {
        true
    } else if ts.eat_word("least") {
        false
    } else {
        ts.restore(cp);
        return None;
    };
    let Some(stat) = eat_stat_kind(ts) else {
        ts.restore(cp);
        return None;
    };
    let tied = ts.eat_any_phrase(&[
        &["or", "is", "tied", "for"],
        &["or", "was", "tied", "for"],
        &["or", "tied", "for"],
    ]);
    if !tied {
        ts.restore(cp);
        return None;
    }
    let _ = ts.eat_word("the");
    if !(if greatest {
        ts.eat_word("greatest")
    } else {
        ts.eat_word("least")
    }) {
        ts.restore(cp);
        return None;
    }
    if let Some(stat2) = eat_stat_kind(ts)
        && stat2 != stat
    {
        ts.restore(cp);
        return None;
    }
    if ts.eat_word("among") {
        if let Ok(scope) = try_parse(ts, parse_object_filter) {
            let pred = if greatest {
                FilterPredicate::GreatestStat {
                    stat,
                    scope: Box::new(scope),
                }
            } else {
                FilterPredicate::LeastStat {
                    stat,
                    scope: Box::new(scope),
                }
            };
            return Some(ConditionExpr::SubjectMatches {
                subject: Box::new(subj.clone()),
                filter: Box::new(ObjectFilter {
                    predicates: vec![pred],
                    ..Default::default()
                }),
            });
        }
        ts.restore(cp);
        return None;
    }
    Some(ConditionExpr::EventCheck(
        EventCheckKind::TiedForExtremeStat { stat, greatest },
    ))
}

fn parse_subject_copula_tail(
    ts: &mut TokenStream<'_>,
    subj: &SubjectRef,
    negated: bool,
    past_tense: bool,
) -> Option<ConditionExpr> {
    let bcp = ts.checkpoint();

    // 1. Prior-action passive event (`destroyed this way`, `dealt excess damage this way`, etc.)
    //    Only valid when `subj` is a single self/anaphoric reference and no destination zone is dropped.
    if matches!(
        subj,
        SubjectRef::SelfObject
            | SubjectRef::Anaphora(
                AnaphoraRef::It
                    | AnaphoraRef::ThatCard
                    | AnaphoraRef::ThatCreature
                    | AnaphoraRef::ThatPermanent
            )
    ) {
        if ts.eat_phrase(&["dealt", "excess", "damage", "this", "way"]) {
            let base = ConditionExpr::DealtExcessDamageThisWay;
            return Some(if negated { not_cond(base) } else { base });
        }
        if ts.eat_phrase(&["dealt", "damage", "this", "way"]) {
            let base = super::prior_event(PriorActionKind::DealtDamageThisWay);
            return Some(if negated { not_cond(base) } else { base });
        }
        if let Some((action, None)) = super::extended_extra::eat_passive_prior_action_this_way(ts) {
            let base = super::prior_event(action);
            return Some(if negated { not_cond(base) } else { base });
        }
        ts.restore(bcp);
    }

    // 2. Nth spell cast this turn (`the second [creature] spell you cast this turn`, Oxford list)
    if let Some(cond) = super::extended_extra::parse_nth_spell_tail(ts, subj.clone(), negated) {
        return Some(cond);
    }
    ts.restore(bcp);

    // 3. Relational / zone / combat predicates (`attached to`, `controlled by`, `attacking <player|flt>`, `blocking <flt>`, `in <zone>`, `on the battlefield/stack`)
    if ts.eat_phrase(&["attached", "to"]) {
        if let Ok(target) = try_parse(ts, parse_object_filter) {
            let base = ConditionExpr::SubjectAttachedTo {
                subject: Box::new(subj.clone()),
                target: Box::new(target),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
        if let Ok(host) = try_parse(ts, parse_subject_ref)
            && at_cond_boundary(ts)
        {
            let base = ConditionExpr::SubjectMatches {
                subject: Box::new(subj.clone()),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::AttachedTo(Box::new(host))],
                    ..Default::default()
                }),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(bcp);
    if ts.eat_phrase(&["controlled", "by"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
    {
        let base = ConditionExpr::ControlsSubject {
            player,
            subject: Box::new(subj.clone()),
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(bcp);
    if ts.eat_phrase(&["on", "the", "battlefield"]) {
        let mut base = ConditionExpr::InZone {
            subject: Box::new(subj.clone()),
            zone: ZoneRef {
                zone: ZoneKind::Battlefield,
                owner: ZoneOwner::Default,
            },
        };
        let ocp = ts.checkpoint();
        if !negated
            && ts.eat_phrase(&["or", "in"])
            && let Ok(zone2) = try_parse(ts, parse_zone_ref)
        {
            base = ConditionExpr::Or(
                Box::new(base),
                Box::new(ConditionExpr::InZone {
                    subject: Box::new(subj.clone()),
                    zone: zone2,
                }),
            );
        } else {
            ts.restore(ocp);
        }
        return Some(if negated { not_cond(base) } else { base });
    }
    if ts.eat_phrase(&["on", "the", "stack"]) {
        let base = ConditionExpr::InZone {
            subject: Box::new(subj.clone()),
            zone: ZoneRef {
                zone: ZoneKind::Stack,
                owner: ZoneOwner::Default,
            },
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    if ts.eat_word("in")
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
    {
        let base = ConditionExpr::InZone {
            subject: Box::new(subj.clone()),
            zone,
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(bcp);
    if ts.eat_word("attacking") {
        let acp = ts.checkpoint();
        if let Ok(defender) = try_parse(ts, parse_player_ref)
            && at_cond_boundary(ts)
        {
            let base = ConditionExpr::SubjectMatches {
                subject: Box::new(subj.clone()),
                filter: Box::new(ObjectFilter {
                    combat: Some(CombatState::Attacking),
                    predicates: vec![FilterPredicate::AttackedPlayerThisTurn(defender)],
                    ..Default::default()
                }),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
        ts.restore(acp);
        if let Ok(target_flt) = try_parse(ts, parse_object_filter)
            && at_cond_boundary(ts)
        {
            let base = ConditionExpr::SubjectMatches {
                subject: Box::new(subj.clone()),
                filter: Box::new(ObjectFilter {
                    combat: Some(CombatState::Attacking),
                    predicates: vec![FilterPredicate::TargetsSubject(Box::new(
                        SubjectRef::Group(Box::new(target_flt)),
                    ))],
                    ..Default::default()
                }),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
        ts.restore(bcp);
    }
    if !negated
        && ts.eat_any_phrase(&[
            &["blocking", "or", "blocked", "by"],
            &["blocked", "by"],
            &["blocking"],
        ])
        && let Ok(other) = try_parse(ts, parse_object_filter)
    {
        return Some(ConditionExpr::SubjectCombatWith {
            subject: Box::new(subj.clone()),
            other: Box::new(other),
        });
    }
    ts.restore(bcp);

    // 4. Chosen color (`[at least one of] the chosen color(s)`)
    {
        let _ = ts.eat_phrase(&["at", "least", "one", "of"]);
        if ts.eat_any_phrase(&[&["the", "chosen", "color"], &["the", "chosen", "colors"]]) {
            let base = ConditionExpr::SubjectMatches {
                subject: Box::new(subj.clone()),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::OfChosenColor],
                    ..Default::default()
                }),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
        ts.restore(bcp);
    }

    // 5. Typed object state (`tapped`, `untapped`, `attacking`, `enchanted [by N or more <flt>]`, etc.)
    if let Some(state) = parse_object_state(ts) {
        if state == ObjectStateKind::Enchanted {
            let ecp = ts.checkpoint();
            if ts.eat_word("by")
                && let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                let base = ConditionExpr::AttachedCount {
                    subject: Box::new(subj.clone()),
                    filter: Box::new(flt),
                    min_count: to_min_u16(n),
                };
                return Some(if negated { not_cond(base) } else { base });
            }
            ts.restore(ecp);
        }
        let mut base = ConditionExpr::SubjectState {
            subject: Box::new(subj.clone()),
            state,
        };
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && let Some(state2) = parse_object_state(ts)
        {
            base = ConditionExpr::Or(
                Box::new(base),
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(subj.clone()),
                    state: state2,
                }),
            );
        } else {
            ts.restore(ocp);
        }
        let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
        if at_cond_boundary(ts) {
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(bcp);

    // 6. Object filter (`is [not] <flt> [or <flt2>] [and <state>]`) — only commit at condition boundary
    //    so single-modifier filters like `destroyed` never shadow `destroyed this way` in downstream parsers!
    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        if past_tense {
            flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
        }
        let mut base = ConditionExpr::SubjectMatches {
            subject: Box::new(subj.clone()),
            filter: Box::new(flt),
        };
        let acp = ts.checkpoint();
        if ts.eat_word("and")
            && let Some(state) = parse_object_state(ts)
        {
            base = ConditionExpr::And(
                Box::new(base),
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(subj.clone()),
                    state,
                }),
            );
        } else {
            ts.restore(acp);
            loop {
                let ocp = ts.checkpoint();
                if ts.eat_word("or")
                    && let Ok(mut flt2) = try_parse(ts, parse_object_filter)
                {
                    if past_tense {
                        flt2.flags = flt2.flags.union(FilterFlags::LKI_PAST_TENSE);
                    }
                    base = ConditionExpr::Or(
                        Box::new(base),
                        Box::new(ConditionExpr::SubjectMatches {
                            subject: Box::new(subj.clone()),
                            filter: Box::new(flt2),
                        }),
                    );
                    continue;
                }
                ts.restore(ocp);
                break;
            }
        }
        if at_cond_boundary(ts) {
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(bcp);

    // 7. Bare color / color-arity adjective (`is [not] colorless / multicolored / red [or black]`)
    if let Some(mut flt) = super::extended_extra::parse_color_or_arity_filter(ts)
        && at_cond_boundary(ts)
    {
        if past_tense {
            flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
        }
        let base = ConditionExpr::SubjectMatches {
            subject: Box::new(subj.clone()),
            filter: Box::new(flt),
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(bcp);
    None
}

fn parse_object_state(ts: &mut TokenStream<'_>) -> Option<ObjectStateKind> {
    const OBJECT_STATES: &[(&[&str], ObjectStateKind)] = &[
        (&["tapped"], ObjectStateKind::Tapped),
        (&["untapped"], ObjectStateKind::Untapped),
        (&["attacking", "alone"], ObjectStateKind::AttackingAlone),
        (&["attacking"], ObjectStateKind::Attacking),
        (&["blocking"], ObjectStateKind::Blocking),
        (&["blocked"], ObjectStateKind::Blocked),
        (&["unblocked"], ObjectStateKind::Unblocked),
        (&["equipped"], ObjectStateKind::Equipped),
        (&["enchanted"], ObjectStateKind::Enchanted),
        (&["modified"], ObjectStateKind::Modified),
        (&["saddled"], ObjectStateKind::Saddled),
        (&["monstrous"], ObjectStateKind::Monstrous),
        (
            &["paired", "with", "a", "creature"],
            ObjectStateKind::Paired,
        ),
        (
            &["paired", "with", "another", "creature"],
            ObjectStateKind::Paired,
        ),
        (&["face", "down"], ObjectStateKind::FaceDown),
        (&["face-down"], ObjectStateKind::FaceDown),
    ];
    eat_table(ts, OBJECT_STATES)
}
