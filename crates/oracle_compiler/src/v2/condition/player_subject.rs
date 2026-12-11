//! Player-headed and subject-headed [`ConditionExpr`] predicates for `v2`.

use crate::ast::{
    CardTypeMask, CombatState, CompareOp, ControllerRelation, PlayerStatKind, StatKind,
};
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_kind, parse_object_filter, parse_one_proper_card_name,
    parse_player_ref, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, ConditionFlag, CounterKind, EventCheckKind, FilterConditionKind,
    FilterFlags, FilterPredicate, ObjectFilter, ObjectStateKind, PlayerConditionKind, PlayerRef,
    PriorActionKind, SharedProperty, SubjectConditionKind, SubjectRef, TurnEventKind, ValueExpr,
    ZoneKind, ZoneMetricKind, ZoneOwner, ZoneRef,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

use super::{
    at_cond_boundary, cmp_cond, eat_optional_counter_kind, eat_prefix_cmp_op, eat_stat_kind,
    eat_suffix_cmp_op, eat_table, not_cond, obj_stat_val, parse_cond_player_ref, player_check,
    player_stat_val, to_min_u16,
};

pub(super) fn parse_player_or_subject_condition(
    ts: &mut TokenStream<'_>,
) -> PResult<ConditionExpr> {
    // `<subj> has no (arms|legs)` (`The Fallen Apart`)
    {
        let bcp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["has", "no"])
        {
            let part = if ts.eat_any_word(&["arm", "arms"]) {
                Some(crate::v2::ir::BodyPartKind::Arm)
            } else if ts.eat_any_word(&["leg", "legs"]) {
                Some(crate::v2::ir::BodyPartKind::Leg)
            } else {
                None
            };
            if let Some(part) = part {
                return Ok(ConditionExpr::SubjectHasNoBodyPart {
                    subject: Box::new(subject),
                    part,
                });
            }
        }
        ts.restore(bcp);
    }
    // Player-headed conditions (`you control ...`, `you've gained life this turn`, `an opponent has cast a ... spell this turn`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_cond_player_ref) {
            let after_player = ts.checkpoint();
            if ts.eat_any_word(&["see", "sees"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ConditionExpr::PlayerSees {
                    player,
                    subject: Box::new(subject),
                });
            }
            ts.restore(after_player);
            if player == PlayerRef::You
                && ts.eat_any_phrase(&[
                    &["didn't", "win", "the", "bid"],
                    &["didn't", "win", "the", "bidding"],
                    &["don't", "win", "the", "bid"],
                    &["don't", "win", "the", "bidding"],
                ])
            {
                return Ok(not_cond(ConditionExpr::Flag(ConditionFlag::WonBidding)));
            }
            if player == PlayerRef::You
                && ts.eat_any_phrase(&[&["win", "the", "bid"], &["won", "the", "bid"]])
            {
                return Ok(ConditionExpr::Flag(ConditionFlag::WonBidding));
            }
            if ts.eat_any_word(&["control", "controls"]) {
                {
                    let acp = ts.checkpoint();
                    if ts.eat_phrase(&["permanents", "with", "names", "that", "include", "all"])
                        && ts.next_number(false) == Some(26)
                        && ts.eat_phrase(&["letters", "of", "the", "english", "alphabet"])
                    {
                        return Ok(ConditionExpr::ControlsAllAlphabetLetters(player));
                    }
                    ts.restore(acp);
                }
                if player == PlayerRef::You && ts.eat_tilde() {
                    return Ok(ConditionExpr::Flag(ConditionFlag::ControlsSelf));
                }
                if let Some(cond) = try_parse_control_special_count(ts, player) {
                    return Ok(cond);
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
                        let base = not_cond(ConditionExpr::Controls {
                            player,
                            filter: Box::new(filter),
                            min_count: 1,
                        });
                        if ts.eat_phrase(&["and", "have", "no", "cards", "in", "hand"]) {
                            let empty_hand = not_cond(ConditionExpr::ZoneHasCount {
                                zone: ZoneRef {
                                    zone: ZoneKind::Hand,
                                    owner: if player == PlayerRef::You {
                                        ZoneOwner::You
                                    } else {
                                        ZoneOwner::ThatPlayer
                                    },
                                },
                                filter: Box::new(ObjectFilter {
                                    any_card: true,
                                    ..Default::default()
                                }),
                                min_count: 1,
                            });
                            return Ok(ConditionExpr::And(Box::new(base), Box::new(empty_hand)));
                        }
                        return Ok(base);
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
                    let is_strictly_fewer = ts.eat_phrase(&["fewer", "than"]);
                    let is_strictly_more = !is_strictly_fewer && ts.eat_phrase(&["more", "than"]);
                    if !is_strictly_fewer && !is_strictly_more {
                        let _ = ts.eat_phrase(&["at", "least"]);
                    }
                    let (min_count, is_fewer) = if is_strictly_fewer {
                        let Some(n) = ts.next_number(false) else {
                            ts.restore(cp);
                            return Err(ts.err("expected number after `fewer than`"));
                        };
                        let n_u16 = to_min_u16(n);
                        // `< n` is equivalent to `!(>= n)` which uses `min_count = n - 1` with `is_fewer` (+1 below).
                        if n_u16 == 0 {
                            ts.restore(cp);
                            return Err(ts.err("cannot control fewer than 0 permanents"));
                        }
                        (n_u16 - 1, true)
                    } else if is_strictly_more {
                        let Some(n) = ts.next_number(false) else {
                            ts.restore(cp);
                            return Err(ts.err("expected number after `more than`"));
                        };
                        (to_min_u16(n).saturating_add(1), false)
                    } else if let Some(n) = ts.next_number(false) {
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
                                        total: false,
                                        base: false,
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
                        // Support `you control <flt1>, <flt2>[, ...], and <fltN>` (`Urza's Fun House`)
                        let acp = ts.checkpoint();
                        if matches!(
                            ts.peek().map(|t| &t.kind),
                            Some(crate::v2::lexer::TokenKind::Comma)
                        ) {
                            let mut conds = vec![first_cond.clone()];
                            let mut saw_and = false;
                            while ts.eat_comma() {
                                let is_last = ts.eat_word("and");
                                let min_i = if let Some(n_i) = ts.next_number(false) {
                                    let _ = ts.eat_phrase(&["or", "more"]);
                                    to_min_u16(n_i)
                                } else {
                                    let _ = ts.eat_any_word(&["a", "an"]);
                                    1
                                };
                                let Ok(flt_i) = try_parse(ts, parse_object_filter) else {
                                    saw_and = false;
                                    break;
                                };
                                conds.push(ConditionExpr::Controls {
                                    player,
                                    filter: Box::new(flt_i),
                                    min_count: min_i,
                                });
                                if is_last {
                                    saw_and = true;
                                    break;
                                }
                            }
                            if saw_and && conds.len() >= 3 {
                                let mut iter = conds.into_iter();
                                let first = iter.next().expect("conds has at least 3 items");
                                let combined = iter.fold(first, |acc, item| {
                                    ConditionExpr::And(Box::new(acc), Box::new(item))
                                });
                                return Ok(combined);
                            }
                        }
                        ts.restore(acp);
                        // Support `you control <flt1> and <flt2> [of each color]` or `you control <flt1> or <flt2>`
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
                ts.restore(after_player);
            }
            {
                let hcp = ts.checkpoint();
                if ts.eat_any_word(&["had", "has", "have"]) {
                    if ts.eat_phrase(&["more", "life", "than"]) {
                        if ts.eat_phrase(&["another", "of", "your", "opponents"]) {
                            return Ok(player_check(
                                player,
                                PlayerConditionKind::HasMoreLifeThanAnotherOpponent,
                            ));
                        }
                        if let Ok(other) = try_parse(ts, parse_player_ref) {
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
                        if ts.eat_phrase(&["at", "the", "beginning", "of", "this", "turn"]) {
                            return Ok(player_check(
                                player,
                                PlayerConditionKind::HadNoCardsInHandAtTurnStart,
                            ));
                        }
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
                        &["one", "or", "more", "cards", "in", "hand"],
                    ]) {
                        if ts.eat_phrase(&["at", "the", "beginning", "of", "this", "turn"]) {
                            return Ok(not_cond(player_check(
                                player,
                                PlayerConditionKind::HadNoCardsInHandAtTurnStart,
                            )));
                        }
                        return Ok(cmp_cond(
                            player_stat_val(player, PlayerStatKind::CardsInHand),
                            CompareOp::Ge,
                            ValueExpr::Const(1),
                        ));
                    }
                    if let Some(cond) = try_parse_player_has_extra(ts, player) {
                        return Ok(cond);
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
                            return Ok(cmp_cond(
                                player_stat_val(player, PlayerStatKind::CardsInGraveyard),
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
                    let before_len = flt.predicates.len();
                    flt.predicates.retain(|p| {
                        !matches!(
                            p,
                            FilterPredicate::AffectedByPriorAction(PriorActionKind::ExiledThisWay)
                        )
                    });
                    if flt.predicates.len() < before_len {
                        let owner = match player {
                            PlayerRef::You => ZoneOwner::You,
                            PlayerRef::AnyOpponent | PlayerRef::EachOpponent => ZoneOwner::Opponent,
                            PlayerRef::ThatPlayer => ZoneOwner::ThatPlayer,
                            PlayerRef::AnyPlayer => ZoneOwner::Any,
                            PlayerRef::TargetOpponent => ZoneOwner::TargetOpponent,
                            PlayerRef::TargetPlayer => ZoneOwner::TargetPlayer,
                            PlayerRef::DefendingPlayer => ZoneOwner::DefendingPlayer,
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
                ts.restore(after_player);
            }
            if ts.eat_any_phrase(&[&["don't", "have"], &["doesn't", "have"]]) {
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
                ts.restore(after_player);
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
                ts.restore(after_player);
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
                ts.restore(after_player);
            }
            if ts.eat_phrase(&["attacked", "with", "creatures", "with", "total", "power"]) {
                if let Some(n) = ts.next_number(false)
                    && ts.eat_any_phrase(&[&["or", "greater"], &["or", "more"]])
                {
                    let _ = ts.eat_any_phrase(&[&["this", "combat"], &["this", "turn"]]);
                    return Ok(player_check(
                        player,
                        PlayerConditionKind::AttackedWithTotalPower { min_power: n },
                    ));
                }
                ts.restore(after_player);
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
            if ts.eat_any_phrase(&[
                &["didn't", "cast", "a", "spell", "this", "turn"],
                &["cast", "no", "spells", "this", "turn"],
            ]) {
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
                    && ts.eat_phrase(&["this", "turn"])
                {
                    return Ok(player_check(
                        player,
                        PlayerConditionKind::AttackedWithCount { min_count: mc },
                    ));
                }
                ts.restore(acp);
                if let Some(cond) = try_parse_attacked_with_filter_tail(ts, player) {
                    return Ok(cond);
                }
                ts.restore(after_player);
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
                    if ts.eat_phrase(&["noncombat", "damage", "this", "turn"]) {
                        let base = ConditionExpr::DealtNoncombatDamageThisTurn(Box::new(
                            SubjectRef::Player(player),
                        ));
                        return Ok(if neg_dealt { not_cond(base) } else { base });
                    }
                    {
                        let ncp = ts.checkpoint();
                        if let Some(n) = ts.next_number(false)
                            && ts.eat_phrase(&["or", "more", "combat", "damage", "this", "turn"])
                        {
                            let base = ConditionExpr::PlayerWasDealtCombatDamageThisTurn {
                                player,
                                min_damage: to_min_u16(n),
                            };
                            return Ok(if neg_dealt { not_cond(base) } else { base });
                        }
                        ts.restore(ncp);
                    }
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "this", "turn"]) {
                        let bcp = ts.checkpoint();
                        if ts.eat_word("by")
                            && let Ok(source) = try_parse(ts, parse_object_filter)
                        {
                            let base = ConditionExpr::DealtDamageByAnyOf {
                                target: Box::new(SubjectRef::Player(player)),
                                source: Box::new(source),
                                combat_only,
                            };
                            return Ok(if neg_dealt { not_cond(base) } else { base });
                        }
                        ts.restore(bcp);
                        let base = player_check(
                            player,
                            PlayerConditionKind::DealtDamageThisTurn { combat_only },
                        );
                        return Ok(if neg_dealt { not_cond(base) } else { base });
                    }
                    if ts.eat_phrase(&["damage", "by"])
                        && let Ok(source) = try_parse(ts, parse_object_filter)
                        && ts.eat_phrase(&["this", "turn"])
                    {
                        let base = ConditionExpr::DealtDamageByAnyOf {
                            target: Box::new(SubjectRef::Player(player)),
                            source: Box::new(source),
                            combat_only,
                        };
                        return Ok(if neg_dealt { not_cond(base) } else { base });
                    }
                }
                ts.restore(dcp);
            }
            if ts.eat_word("revealed") {
                if let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["this", "way"])
                {
                    return Ok(ConditionExpr::FilterCheck {
                        filter: Box::new(flt),
                        kind: FilterConditionKind::RevealedThisWay,
                        value: 1,
                    });
                }
                ts.restore(after_player);
            }
            if ts.eat_word("had") {
                if let Some(cond) = try_parse_player_had_cards_put_in_gy(ts, player) {
                    return Ok(cond);
                }
                let min_count = if let Some(n) = ts.next_number(false) {
                    let _ = ts.eat_phrase(&["or", "more"]);
                    to_min_u16(n)
                } else {
                    1
                };
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    if player == PlayerRef::You
                        && (flt.any_types.0 & CardTypeMask::CREATURE.0) != 0
                        && eat_enter_under_your_control_last_turn(ts)
                    {
                        return Ok(ConditionExpr::EnteredUnderYourControlLastTurn(Box::new(
                            flt,
                        )));
                    }
                    if ts.eat_any_phrase(&[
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
                    ]) {
                        return Ok(ConditionExpr::PermanentEnteredThisTurn {
                            filter: Box::new(flt),
                            controller: player,
                            min_count,
                        });
                    }
                }
                ts.restore(after_player);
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
                ts.restore(after_player);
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
                ts.restore(after_player);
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
                ts.restore(after_player);
            }
            if let Some(cond) = try_parse_player_extra_verb(ts, player) {
                return Ok(cond);
            }
        }
        ts.restore(cp);
    }

    if let Some(cond) = try_parse_you_ve_extra(ts) {
        return Ok(cond);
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
                    if ts.eat_any_word(&["counter", "counters"]) {
                        if ts.eat_phrase(&["of", "that", "kind"]) {
                            let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                            let base = ConditionExpr::SubjectCheck {
                                subject: Box::new(subj),
                                kind: SubjectConditionKind::HasCounterOfThatKind,
                            };
                            return Ok(if neg_cnt { not_cond(base) } else { base });
                        }
                        if ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]) {
                            let base = ConditionExpr::SubjectCheck {
                                subject: Box::new(subj),
                                kind: SubjectConditionKind::HasCounters(None),
                            };
                            return Ok(if neg_cnt { not_cond(base) } else { base });
                        }
                    }
                }
                ts.restore(hcp);
            }
            {
                let ncp = ts.checkpoint();
                let neg_name = ts.eat_any_phrase(&[&["doesn't", "have"], &["don't", "have"]]);
                let pos_name = !neg_name && ts.eat_any_word(&["has", "have"]);
                if (neg_name || pos_name)
                    && (ts.eat_phrase(&["the", "chosen", "name"])
                        || (ts.eat_phrase(&["the", "name"])
                            && ts.eat_any_phrase(&[
                                &["they", "chose"],
                                &["you", "chose"],
                                &["that", "player", "chose"],
                            ])))
                {
                    let base = ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::HasChosenName,
                    };
                    return Ok(if neg_name { not_cond(base) } else { base });
                }
                ts.restore(ncp);
            }
            {
                let dcp = ts.checkpoint();
                let neg_nc = ts
                    .eat_any_phrase(&[&["hasn't", "been", "dealt"], &["haven't", "been", "dealt"]]);
                let pos_nc = !neg_nc
                    && ts.eat_any_phrase(&[&["has", "been", "dealt"], &["have", "been", "dealt"]]);
                if (neg_nc || pos_nc) && ts.eat_phrase(&["noncombat", "damage", "this", "turn"]) {
                    let base = ConditionExpr::DealtNoncombatDamageThisTurn(Box::new(subj));
                    return Ok(if neg_nc { not_cond(base) } else { base });
                }
                ts.restore(dcp);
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
                if ts.eat_phrase(&["since", "your", "last", "upkeep"]) {
                    return Ok(not_cond(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::AttackedOrBlockedSinceLastUpkeep,
                    }));
                }
            }
            if ts.eat_any_phrase(&[
                &["didn't", "attack"],
                &["hasn't", "attacked"],
                &["haven't", "attacked"],
            ]) {
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(not_cond(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            flags: FilterFlags::ATTACKED_THIS_TURN,
                            ..Default::default()
                        }),
                    }));
                }
                if ts.eat_phrase(&["this", "combat"]) {
                    return Ok(not_cond(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::AttackedThisCombat { or_blocked: false },
                    }));
                }
                if eat_during_last_turn(ts) {
                    return Ok(not_cond(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::AttackedLastTurn,
                    }));
                }
            }
            {
                let ab_cp = ts.checkpoint();
                if ts.eat_phrase(&["attacked", "or", "blocked"]) {
                    if ts.eat_phrase(&["this", "combat"]) {
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::AttackedThisCombat { or_blocked: true },
                        });
                    }
                    if ts.eat_phrase(&["since", "your", "last", "upkeep"]) {
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::AttackedOrBlockedSinceLastUpkeep,
                        });
                    }
                }
                ts.restore(ab_cp);
            }
            if ts.eat_phrase(&["attacked", "this", "combat"]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::AttackedThisCombat { or_blocked: false },
                });
            }
            if ts.eat_any_phrase(&[
                &["attacked", "this", "turn"],
                &["has", "already", "attacked", "this", "turn"],
                &["has", "attacked", "this", "turn"],
            ]) {
                return Ok(ConditionExpr::SubjectMatches {
                    subject: Box::new(subj),
                    filter: Box::new(ObjectFilter {
                        flags: FilterFlags::ATTACKED_THIS_TURN,
                        ..Default::default()
                    }),
                });
            }
            {
                let alt_cp = ts.checkpoint();
                if ts.eat_word("attacked") && eat_during_last_turn(ts) {
                    return Ok(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::AttackedLastTurn,
                    });
                }
                ts.restore(alt_cp);
            }
            if ts.eat_phrase(&["enlisted", "a", "creature"])
                && ts.eat_any_phrase(&[&["this", "combat"], &["this", "turn"]])
            {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::EnlistedThisCombat,
                });
            }
            {
                let wcp = ts.checkpoint();
                let neg_would = ts.eat_phrase(&["wouldn't", "destroy"]);
                let pos_would = !neg_would && ts.eat_phrase(&["would", "destroy"]);
                if (neg_would || pos_would)
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    let base = ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::WouldDestroy(Box::new(flt)),
                    };
                    return Ok(if neg_would { not_cond(base) } else { base });
                }
                ts.restore(wcp);
            }
            {
                let dcp = ts.checkpoint();
                if ts.eat_any_word(&["deals", "deal", "dealt"]) {
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "to", "you", "this", "way"]) {
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::DealtDamageToPlayerThisWay {
                                player: PlayerRef::You,
                                combat_only,
                            },
                        });
                    }
                }
                ts.restore(dcp);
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
                        kind: SubjectConditionKind::DealtDamageThisTurn {
                            combat_only,
                            to_opponent_only: false,
                        },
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
                        kind: SubjectConditionKind::DealtDamageThisTurn {
                            combat_only,
                            to_opponent_only: false,
                        },
                    });
                }
            }
            // `<subj> came under your control this turn` / `<subj> regenerates this way` / `<subj> had to attack this combat`
            if ts.eat_phrase(&["came", "under", "your", "control", "this", "turn"]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::CameUnderYourControlThisTurn,
                });
            }
            if ts.eat_phrase(&["didn't", "come", "under", "your", "control", "this", "turn"]) {
                return Ok(not_cond(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::CameUnderYourControlThisTurn,
                }));
            }
            if ts.eat_any_phrase(&[
                &["regenerates", "this", "way"],
                &["regenerated", "this", "way"],
            ]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::RegeneratesThisWay,
                });
            }
            if ts.eat_any_phrase(&[
                &["doesn't", "regenerate", "this", "way"],
                &["didn't", "regenerate", "this", "way"],
            ]) {
                return Ok(not_cond(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::RegeneratesThisWay,
                }));
            }
            {
                let hcp = ts.checkpoint();
                if ts.eat_phrase(&["had", "to", "attack"]) {
                    let this_combat = ts.eat_phrase(&["this", "combat"]);
                    let this_turn = !this_combat && ts.eat_phrase(&["this", "turn"]);
                    if this_combat || this_turn {
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::HadToAttack { this_combat },
                        });
                    }
                    ts.restore(hcp);
                }
            }
            {
                let apw_cp = ts.checkpoint();
                if ts.eat_phrase(&["attacked", "you"])
                    && ts.eat_any_word(&["and/or", "or"])
                    && let Ok(pw_flt) = try_parse(ts, parse_object_filter)
                    && (pw_flt.any_types.0 & CardTypeMask::PLANESWALKER.0) != 0
                {
                    let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
                    return Ok(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::AttackedYouOrPlaneswalker,
                    });
                }
                ts.restore(apw_cp);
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
        }
        ts.restore(scp);
    }

    // `you've committed a crime this turn` / `you've discarded a card this turn` / `there are N colors among <flt>` / `there are N or more permanent types among cards in <zone>` / `~ or another <flt> entered ...`
    // `all <flt> share a card type` (e.g. `all cards exiled with this Saga share a card type`)
    {
        let all_cp = ts.checkpoint();
        if ts.eat_word("all")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["share", "a", "card", "type"])
        {
            return Ok(ConditionExpr::FilterCheck {
                filter: Box::new(flt),
                kind: FilterConditionKind::AllShareCardType,
                value: 0,
            });
        }
        ts.restore(all_cp);
    }
    if ts.eat_any_phrase(&[
        &["you", "faced", "a", "dilemma", "this", "turn"],
        &["you've", "faced", "a", "dilemma", "this", "turn"],
    ]) {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::DilemmasFacedThisTurn),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(1)),
        });
    }
    if ts.eat_any_phrase(&[
        &[
            "you", "haven't", "begun", "an", "extra", "turn", "this", "game",
        ],
        &[
            "you", "have", "not", "begun", "an", "extra", "turn", "this", "game",
        ],
    ]) {
        return Ok(not_cond(player_check(
            PlayerRef::You,
            PlayerConditionKind::HasBegunExtraTurnThisGame,
        )));
    }
    if ts.eat_any_phrase(&[
        &["you've", "begun", "an", "extra", "turn", "this", "game"],
        &[
            "you", "have", "begun", "an", "extra", "turn", "this", "game",
        ],
    ]) {
        return Ok(player_check(
            PlayerRef::You,
            PlayerConditionKind::HasBegunExtraTurnThisGame,
        ));
    }
    if ts.eat_any_phrase(&[
        &["you've", "committed", "a", "crime", "this", "turn"],
        &["you", "committed", "a", "crime", "this", "turn"],
    ]) {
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

    // `(the|that) number is [an] odd/even [number]`
    {
        let np_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["the", "number"], &["that", "number"]])
            && ts.eat_any_word(&["is", "was"])
        {
            let _ = ts.eat_any_word(&["a", "an"]);
            let odd_opt = if ts.eat_word("odd") {
                Some(true)
            } else if ts.eat_word("even") {
                Some(false)
            } else {
                None
            };
            if let Some(odd) = odd_opt {
                let _ = ts.eat_word("number");
                if at_cond_boundary(ts) {
                    return Ok(ConditionExpr::ValueParity {
                        expr: Box::new(ValueExpr::PriorActionCount(PriorActionKind::ThatMany)),
                        odd,
                    });
                }
            }
        }
        ts.restore(np_cp);
    }

    // General numeric value parity, primality, and comparison (`<val1> (is|was|remains) even/odd/a prime number/<cmp> <val2>`)
    {
        let cp = ts.checkpoint();
        if let Ok(lhs) = try_parse(ts, parse_value_expr) {
            let par_cp = ts.checkpoint();
            if ts.eat_any_word(&["is", "was", "remains"]) {
                let _ = ts.eat_any_word(&["a", "an"]);
                if ts.eat_word("even") {
                    let _ = ts.eat_word("number");
                    if at_cond_boundary(ts) {
                        return Ok(ConditionExpr::ValueParity {
                            expr: Box::new(lhs),
                            odd: false,
                        });
                    }
                } else if ts.eat_word("odd") {
                    let _ = ts.eat_word("number");
                    if at_cond_boundary(ts) {
                        return Ok(ConditionExpr::ValueParity {
                            expr: Box::new(lhs),
                            odd: true,
                        });
                    }
                } else if ts.eat_phrase(&["prime", "number"]) && at_cond_boundary(ts) {
                    return Ok(ConditionExpr::ValueIsPrime(Box::new(lhs)));
                }
            }
            ts.restore(par_cp);
            if ts.eat_any_word(&["is", "remains"]) {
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
                if ts.eat_any_phrase(&[
                    &["shares", "a", "color", "with"],
                    &["share", "a", "color", "with"],
                ]) {
                    if ts.eat_any_phrase(&[
                        &["the", "mana", "that", "land", "produced"],
                        &["the", "mana", "that", "permanent", "produced"],
                        &["the", "mana", "it", "produced"],
                        &["the", "mana", "produced", "this", "way"],
                    ]) {
                        return Ok(ConditionExpr::SubjectMatches {
                            subject: Box::new(subj),
                            filter: Box::new(ObjectFilter {
                                predicates: vec![FilterPredicate::SharesColorWithManaProduced],
                                ..Default::default()
                            }),
                        });
                    }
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
                if ts.eat_any_phrase(&[&["a", "single"], &["one"]])
                    && let Ok(filter) = try_parse(ts, parse_object_filter)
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
                    && !matches!(
                        target_subj,
                        SubjectRef::Group(_)
                            | SubjectRef::All(_)
                            | SubjectRef::Each(_)
                            | SubjectRef::Anaphora(
                                AnaphoraRef::Them
                                    | AnaphoraRef::ThoseCards
                                    | AnaphoraRef::ThoseCreatures
                                    | AnaphoraRef::ThosePermanents
                                    | AnaphoraRef::TheCopies
                            )
                            | SubjectRef::Player(
                                PlayerRef::EachPlayer
                                    | PlayerRef::EachOpponent
                                    | PlayerRef::EachOtherPlayer
                                    | PlayerRef::EachOtherOpponent
                                    | PlayerRef::AnyPlayer
                                    | PlayerRef::AnyOpponent
                            )
                    )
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
            {
                let pcp = ts.checkpoint();
                if ts.eat_phrase(&["is", "paired", "with", "another", "creature"])
                    && at_cond_boundary(ts)
                {
                    return Ok(ConditionExpr::SubjectState {
                        subject: Box::new(subj),
                        state: ObjectStateKind::Paired,
                    });
                }
                ts.restore(pcp);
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
            if ts.eat_any_phrase(&[
                &["is", "still", "on", "top", "of"],
                &["are", "still", "on", "top", "of"],
                &["is", "on", "top", "of"],
                &["remains", "on", "top", "of"],
            ]) && let Ok(zone) = try_parse(ts, parse_zone_ref)
                && zone.zone == ZoneKind::Library
            {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::OnTopOfLibrary(zone.owner),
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
            if ts.eat_phrase(&["remains", "haunted"]) {
                return Ok(ConditionExpr::SubjectState {
                    subject: Box::new(subj),
                    state: ObjectStateKind::Haunted,
                });
            }
            if ts.eat_phrase(&["is", "in"])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                if zone.zone == ZoneKind::Graveyard {
                    let wcp = ts.checkpoint();
                    if ts.eat_word("with")
                        && let Some(above_cond) = try_parse_cards_above_tail(ts, &subj, zone.owner)
                    {
                        return Ok(above_cond);
                    }
                    ts.restore(wcp);
                }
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
                {
                    let qcp = ts.checkpoint();
                    if let Some(quoted) = ts.next_quoted()
                        && let Ok(compiled) =
                            ts.compile_quoted_permanent_ability(quoted.trim().trim_end_matches(','))
                    {
                        return Ok(not_cond(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::HasAbilityText(Box::new(compiled)),
                        }));
                    }
                    ts.restore(qcp);
                }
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
                {
                    let qcp = ts.checkpoint();
                    if let Some(quoted) = ts.next_quoted()
                        && let Ok(compiled) =
                            ts.compile_quoted_permanent_ability(quoted.trim().trim_end_matches(','))
                    {
                        return Ok(ConditionExpr::SubjectCheck {
                            subject: Box::new(subj),
                            kind: SubjectConditionKind::HasAbilityText(Box::new(compiled)),
                        });
                    }
                    ts.restore(qcp);
                }
                // `<subj> has an (even|odd) number of [<kind>] counters on it/them`
                {
                    let pcp = ts.checkpoint();
                    let _ = ts.eat_any_word(&["a", "an"]);
                    let odd_opt = if ts.eat_word("even") {
                        Some(false)
                    } else if ts.eat_word("odd") {
                        Some(true)
                    } else {
                        None
                    };
                    if let Some(odd) = odd_opt
                        && ts.eat_phrase(&["number", "of"])
                        && let Some(kind) = eat_optional_counter_kind(ts)
                    {
                        let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                        return Ok(ConditionExpr::ValueParity {
                            expr: Box::new(ValueExpr::CounterCount {
                                subject: Box::new(subj),
                                kind,
                            }),
                            odd,
                        });
                    }
                    ts.restore(pcp);
                }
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
                let is_indefinite_article = prefix_op.is_none()
                    && ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an")
                    });
                if let Some(n) = ts.next_number(prefix_op.is_none()) {
                    let op = if let Some(pop) = prefix_op {
                        pop
                    } else if ts.eat_phrase(&["or", "more"]) || is_indefinite_article {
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
        if let Ok(mut flt) = try_parse(s, parse_object_filter) {
            if *subj != SubjectRef::SelfObject && flt.flags.contains(FilterFlags::EXCLUDE_SELF) {
                flt.flags = FilterFlags(flt.flags.0 & !FilterFlags::EXCLUDE_SELF.0);
                flt.predicates
                    .push(FilterPredicate::Exclude(Box::new(subj.clone())));
            }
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
    if tied {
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
    ts.restore(cp);
    None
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

    // 1a. Subject dealt excess damage this turn (`a creature or planeswalker an opponent controlled was dealt excess damage this turn`, etc.)
    if ts.eat_phrase(&["dealt", "excess", "damage", "this", "turn"]) {
        let base = ConditionExpr::SubjectCheck {
            subject: Box::new(subj.clone()),
            kind: SubjectConditionKind::DealtExcessDamageThisTurn,
        };
        return Some(if negated { not_cond(base) } else { base });
    }

    // 1b. Stage 4B Pillar 5 subject copula tails (declared as attacker, blocked/crewed/dealt damage/countered)
    if ts.eat_any_phrase(&[
        &["being", "declared", "as", "an", "attacker"],
        &["being", "declared", "as", "attackers"],
    ]) {
        let base = ConditionExpr::SubjectCheck {
            subject: Box::new(subj.clone()),
            kind: SubjectConditionKind::IsDeclaredAsAttacker,
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    if past_tense {
        if let Some(cond) = parse_subject_past_copula_tail(ts, subj, negated) {
            return Some(cond);
        }
        ts.restore(bcp);
    }

    // 2. First spell cast this game & Nth spell cast this turn
    if eat_the_first_spell_this_game(ts) {
        let base = ConditionExpr::Flag(ConditionFlag::IsFirstSpellCastThisGame);
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(bcp);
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
        if !negated && zone.zone == ZoneKind::Graveyard {
            let wcp = ts.checkpoint();
            if ts.eat_word("with")
                && let Some(above_cond) = try_parse_cards_above_tail(ts, subj, zone.owner)
            {
                return Some(above_cond);
            }
            ts.restore(wcp);
        }
        let base = ConditionExpr::InZone {
            subject: Box::new(subj.clone()),
            zone,
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(bcp);
    if ts.eat_word("attacking")
        && !ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("alone"))
    {
        let acp = ts.checkpoint();
        if let Ok(p) = try_parse(ts, parse_player_ref) {
            let ocp = ts.checkpoint();
            if ts.eat_any_word(&["or", "and/or"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && at_cond_boundary(ts)
            {
                let base = ConditionExpr::SubjectMatches {
                    subject: Box::new(subj.clone()),
                    filter: Box::new(ObjectFilter {
                        combat: Some(CombatState::Attacking),
                        predicates: vec![FilterPredicate::AttackingTarget(Box::new(
                            SubjectRef::Compound(vec![
                                SubjectRef::Player(p),
                                SubjectRef::Group(Box::new(flt)),
                            ]),
                        ))],
                        ..Default::default()
                    }),
                };
                return Some(if negated { not_cond(base) } else { base });
            }
            ts.restore(ocp);
            if at_cond_boundary(ts) {
                let base = ConditionExpr::SubjectMatches {
                    subject: Box::new(subj.clone()),
                    filter: Box::new(ObjectFilter {
                        combat: Some(CombatState::Attacking),
                        predicates: vec![FilterPredicate::AttackingTarget(Box::new(
                            SubjectRef::Player(p),
                        ))],
                        ..Default::default()
                    }),
                };
                return Some(if negated { not_cond(base) } else { base });
            }
        }
        ts.restore(acp);
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && at_cond_boundary(ts)
        {
            let base = ConditionExpr::SubjectMatches {
                subject: Box::new(subj.clone()),
                filter: Box::new(ObjectFilter {
                    combat: Some(CombatState::Attacking),
                    predicates: vec![FilterPredicate::AttackingTarget(Box::new(
                        SubjectRef::Group(Box::new(flt)),
                    ))],
                    ..Default::default()
                }),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(bcp);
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
        if at_cond_boundary(ts) {
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(bcp);

    // 5b. `is [not] paired with <filter>` (after bare `paired with a/another creature`)
    if ts.eat_phrase(&["paired", "with"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && at_cond_boundary(ts)
    {
        let base = ConditionExpr::SubjectCheck {
            subject: Box::new(subj.clone()),
            kind: SubjectConditionKind::PairedWithFilter(Box::new(flt)),
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(bcp);

    // 6. Object filter (`is [not] <flt> [or <flt2>] [and <state>]`) - only commit at condition boundary
    //    so single-modifier filters like `destroyed` never shadow `destroyed this way` in downstream parsers.
    if let Some(mut flt) = try_parse_filter_or_double_faced(ts) {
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
                    && let Some(mut flt2) = try_parse_filter_or_double_faced(ts)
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
        (
            &["attacking", "or", "blocking"],
            ObjectStateKind::AttackingOrBlocking,
        ),
        (&["attacking"], ObjectStateKind::Attacking),
        (&["blocking"], ObjectStateKind::Blocking),
        (&["blocked"], ObjectStateKind::Blocked),
        (&["unblocked"], ObjectStateKind::Unblocked),
        (&["equipped"], ObjectStateKind::Equipped),
        (&["enchanted"], ObjectStateKind::Enchanted),
        (&["modified"], ObjectStateKind::Modified),
        (&["saddled"], ObjectStateKind::Saddled),
        (&["monstrous"], ObjectStateKind::Monstrous),
        (&["prepared"], ObjectStateKind::Prepared),
        (&["your", "ring-bearer"], ObjectStateKind::RingBearer),
        (&["their", "ring-bearer"], ObjectStateKind::RingBearer),
        (&["a", "ring-bearer"], ObjectStateKind::RingBearer),
        (
            &["its", "controller's", "ring-bearer"],
            ObjectStateKind::RingBearer,
        ),
        (
            &["an", "opponent's", "ring-bearer"],
            ObjectStateKind::RingBearer,
        ),
        (&["a", "token"], ObjectStateKind::Token),
        (&["tokens"], ObjectStateKind::Token),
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

fn controller_for_player(player: PlayerRef) -> Option<ControllerRelation> {
    match player {
        PlayerRef::You => Some(ControllerRelation::You),
        PlayerRef::AnyOpponent | PlayerRef::EachOpponent => Some(ControllerRelation::Opponent),
        PlayerRef::ThatPlayer => Some(ControllerRelation::ThatPlayer),
        PlayerRef::DefendingPlayer => Some(ControllerRelation::DefendingPlayer),
        PlayerRef::TargetPlayer => Some(ControllerRelation::TargetPlayer),
        PlayerRef::TargetOpponent => Some(ControllerRelation::TargetOpponent),
        _ => None,
    }
}

fn try_parse_control_special_count(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if player == PlayerRef::You
        && ts.eat_word("all")
        && let Some(n) = ts.next_number(false)
        && n >= 2
        && at_cond_boundary(ts)
    {
        return Some(ConditionExpr::Flag(ConditionFlag::YouControlAllListed));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["a", "prime", "number", "of"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        if flt.controller.is_none() {
            flt.controller = controller_for_player(player);
        }
        return Some(ConditionExpr::ValueIsPrime(Box::new(ValueExpr::Count(
            Box::new(flt),
        ))));
    }
    ts.restore(cp);
    if ts.eat_any_word(&["a", "an"]) {
        let odd_opt = if ts.eat_word("even") {
            Some(false)
        } else if ts.eat_word("odd") {
            Some(true)
        } else {
            None
        };
        if let Some(odd) = odd_opt
            && ts.eat_phrase(&["number", "of"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if flt.controller.is_none() {
                flt.controller = controller_for_player(player);
            }
            return Some(ConditionExpr::ValueParity {
                expr: Box::new(ValueExpr::Count(Box::new(flt))),
                odd,
            });
        }
    }
    ts.restore(cp);
    None
}

fn eat_unattacked_opponent_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["another", "opponent"])
        && ts.eat_phrase(&["who", "isn't", "being", "attacked"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn try_parse_player_has_extra(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if eat_unattacked_opponent_tail(ts) {
        return Some(ConditionExpr::Flag(
            ConditionFlag::HasAnotherUnattackedOpponent,
        ));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["no", "unspent", "mana"]) {
        return Some(not_cond(player_check(
            player,
            PlayerConditionKind::HasUnspentMana(1),
        )));
    }
    if ts.eat_phrase(&["unspent", "mana"]) {
        return Some(player_check(player, PlayerConditionKind::HasUnspentMana(1)));
    }
    let at_least = ts.eat_phrase(&["at", "least"]);
    if let Some(n) = ts.next_number(false) {
        if !at_least {
            let _ = ts.eat_phrase(&["or", "more"]);
        }
        if ts.eat_phrase(&["unspent", "mana"]) {
            return Some(player_check(
                player,
                PlayerConditionKind::HasUnspentMana(to_min_u16(n)),
            ));
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_attacked_with_filter_tail(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    let at_least = ts.eat_phrase(&["at", "least"]);
    let min_count = if let Some(n) = ts.next_number(false) {
        if !at_least {
            let _ = ts.eat_phrase(&["or", "more"]);
        }
        to_min_u16(n)
    } else {
        1
    };
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
    {
        return Some(ConditionExpr::AttackedWithFilterThisTurn {
            player,
            filter: Box::new(flt),
            min_count,
        });
    }
    ts.restore(cp);
    None
}

fn eat_during_last_turn(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["during", "its", "controller's", "last", "turn"],
        &["during", "their", "controller's", "last", "turn"],
        &["during", "your", "last", "turn"],
        &["during", "their", "last", "turn"],
        &["during", "that", "player's", "last", "turn"],
        &["last", "turn"],
    ])
}

fn eat_attacked_by_filter_this_turn(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["attacked", "this", "turn", "by"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some(flt);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["attacked", "by"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(flt);
    }
    ts.restore(cp);
    None
}

fn eat_rolled_dice_count_this_turn(ts: &mut TokenStream<'_>) -> Option<u8> {
    let cp = ts.checkpoint();
    let at_least = ts.eat_phrase(&["at", "least"]);
    let count_opt = if let Some(n) = ts.next_number(false) {
        if !at_least {
            let _ = ts.eat_phrase(&["or", "more"]);
        }
        Some(u8::try_from(n.max(1)).unwrap_or(1))
    } else if ts.eat_any_word(&["a", "an"]) {
        Some(1)
    } else {
        None
    };
    if let Some(n) = count_opt
        && ts.eat_any_word(&["dice", "die"])
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(n);
    }
    ts.restore(cp);
    None
}

fn eat_enter_under_your_control_last_turn(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("enter") {
        let _ = ts.eat_phrase(&["the", "battlefield"]);
        if ts.eat_phrase(&["under", "your", "control"]) && ts.eat_phrase(&["last", "turn"]) {
            return true;
        }
    }
    ts.restore(cp);
    false
}

pub(super) fn eat_the_first_spell_this_game(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "first", "spell"])
        && ts.eat_any_phrase(&[
            &["you've", "cast"],
            &["you", "have", "cast"],
            &["you", "cast"],
        ])
        && ts.eat_phrase(&["this", "game"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn try_parse_cards_above_tail(
    ts: &mut TokenStream<'_>,
    subj: &SubjectRef,
    zone_owner: ZoneOwner,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    let at_least = ts.eat_phrase(&["at", "least"]);
    let min_count = if let Some(n) = ts.next_number(false) {
        if !at_least {
            let _ = ts.eat_phrase(&["or", "more"]);
        }
        u8::try_from(n.max(1)).unwrap_or(1)
    } else if !at_least && ts.eat_any_word(&["a", "an"]) {
        1
    } else {
        ts.restore(cp);
        return None;
    };
    if let Ok(flt) = try_parse(ts, parse_object_filter) {
        let directly = ts.eat_word("directly");
        if ts.eat_word("above") && (ts.eat_word("it") || ts.eat_tilde()) {
            return Some(ConditionExpr::SubjectCheck {
                subject: Box::new(subj.clone()),
                kind: SubjectConditionKind::CardsAboveInGraveyard {
                    zone_owner,
                    filter: Box::new(flt),
                    min_count,
                    directly,
                },
            });
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_player_wave2_verb(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    try_parse_player_wave2_relation_verb(ts, player)
        .or_else(|| try_parse_player_wave2_action_verb(ts, player))
}

fn try_parse_player_wave2_relation_verb(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    // `<player> is[n't] (your|an) opponent`
    {
        let neg = ts.eat_any_phrase(&[&["isn't"], &["is", "not"], &["aren't"], &["are", "not"]]);
        let pos = !neg && ts.eat_any_word(&["is", "are"]);
        if (neg || pos)
            && ts.eat_any_phrase(&[
                &["your", "opponent"],
                &["an", "opponent"],
                &["your", "opponents"],
            ])
            && at_cond_boundary(ts)
        {
            let base = player_check(player, PlayerConditionKind::IsOpponentOfYou);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    // `an opponent protects <subj>`
    if player == PlayerRef::AnyOpponent
        && ts.eat_word("protects")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && !matches!(subj, SubjectRef::Player(_))
    {
        return Some(ConditionExpr::SubjectCheck {
            subject: Box::new(subj),
            kind: SubjectConditionKind::ProtectedByOpponent,
        });
    }
    ts.restore(cp);
    // `an opponent [didn't] search(ed) <library> this turn`
    if player == PlayerRef::AnyOpponent {
        let neg = ts.eat_phrase(&["didn't", "search"]);
        let pos = !neg && ts.eat_any_phrase(&[&["searched"], &["has", "searched"]]);
        if (neg || pos)
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Library
            && ts.eat_phrase(&["this", "turn"])
        {
            let base = ConditionExpr::Flag(ConditionFlag::OpponentSearchedLibraryThisTurn);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    None
}

fn try_parse_player_wave2_action_verb(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    // `<player> [didn't] cast <spell_flt> or put <perm_flt> onto the battlefield during <poss> last turn`
    {
        let neg = ts.eat_phrase(&["didn't", "cast"]);
        let pos = !neg && ts.eat_word("cast");
        if (neg || pos)
            && let Ok(spell_flt) = try_parse(ts, parse_object_filter)
            && spell_flt.any_spell
            && ts.eat_phrase(&["or", "put"])
            && let Ok(perm_flt) = try_parse(ts, parse_object_filter)
            && perm_flt.any_permanent
            && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
            && dest.zone == ZoneKind::Battlefield
            && eat_during_last_turn(ts)
        {
            let base = ConditionExpr::CastSpellOrPutPermanentLastTurn {
                player,
                spell_filter: Box::new(spell_flt),
                permanent_filter: Box::new(perm_flt),
            };
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    // `you [don't or can't | can't | don't | can] make an exchange`
    if player == PlayerRef::You {
        let neg = ts.eat_any_phrase(&[&["don't", "or", "can't"], &["can't"], &["don't"]]);
        if !neg {
            let _ = ts.eat_word("can");
        }
        if ts.eat_phrase(&["make", "an", "exchange"]) {
            let base = ConditionExpr::Flag(ConditionFlag::CanMakeExchange);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    // `<player> [has|have] sacrificed (at least <N> | <N> or more) <flt> this turn`
    if ts.eat_any_phrase(&[
        &["sacrificed"],
        &["has", "sacrificed"],
        &["have", "sacrificed"],
    ]) {
        let at_least = ts.eat_phrase(&["at", "least"]);
        if let Some(n) = ts.next_number(false)
            && (at_least || ts.eat_phrase(&["or", "more"]))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Some(ConditionExpr::SacrificedCountThisTurn {
                player,
                filter: Box::new(flt),
                min_count: to_min_u16(n),
            });
        }
        ts.restore(cp);
    }
    None
}

fn try_parse_player_extra_verb(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    if let Some(cond) = try_parse_player_wave2_verb(ts, player) {
        return Some(cond);
    }
    let cp = ts.checkpoint();
    // `<player> didn't attack with [<N> or more] <flt> this turn`
    if ts.eat_phrase(&["didn't", "attack", "with"])
        && let Some(cond) = try_parse_attacked_with_filter_tail(ts, player)
    {
        return Some(not_cond(cond));
    }
    ts.restore(cp);
    // `<player> [didn't] attack(ed) you (and/or <pw> | that turn | during their last turn | last turn)`
    {
        let neg = ts.eat_phrase(&["didn't", "attack", "you"]);
        let pos = !neg && ts.eat_phrase(&["attacked", "you"]);
        if (neg || pos)
            && ts.eat_any_word(&["and/or", "or"])
            && let Ok(pw_flt) = try_parse(ts, parse_object_filter)
            && (pw_flt.any_types.0 & CardTypeMask::PLANESWALKER.0) != 0
        {
            let combat_only = ts.eat_phrase(&["this", "combat"]);
            if !combat_only {
                let _ = ts.eat_phrase(&["this", "turn"]);
            }
            let base = player_check(
                player,
                PlayerConditionKind::AttackedYouThisTurn {
                    combat_only,
                    include_planeswalkers: true,
                },
            );
            return Some(if neg { not_cond(base) } else { base });
        }
        if (neg || pos) && ts.eat_phrase(&["that", "turn"]) {
            let base = player_check(
                player,
                PlayerConditionKind::AttackedYouThisTurn {
                    combat_only: false,
                    include_planeswalkers: false,
                },
            );
            return Some(if neg { not_cond(base) } else { base });
        }
        if (neg || pos)
            && ts.eat_any_phrase(&[&["during", "their", "last", "turn"], &["last", "turn"]])
        {
            let base = player_check(player, PlayerConditionKind::AttackedYouLastTurn);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    // `<player> (was|were|have been|has been) attacked (this turn by <flt> | by <flt> this turn)`
    {
        let neg = ts.eat_any_phrase(&[
            &["wasn't"],
            &["weren't"],
            &["haven't", "been"],
            &["hasn't", "been"],
        ]);
        let pos =
            !neg && ts.eat_any_phrase(&[&["was"], &["were"], &["have", "been"], &["has", "been"]]);
        if (neg || pos)
            && let Some(flt) = eat_attacked_by_filter_this_turn(ts)
        {
            let base = ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Player(player)),
                kind: SubjectConditionKind::WasAttackedByFilterThisTurn(Box::new(flt)),
            };
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    // `<player> (was|were|wasn't|weren't) dealt noncombat damage last turn`
    {
        let neg = ts.eat_any_phrase(&[&["wasn't", "dealt"], &["weren't", "dealt"]]);
        let pos = !neg && ts.eat_any_phrase(&[&["was", "dealt"], &["were", "dealt"]]);
        if (neg || pos) && ts.eat_phrase(&["noncombat", "damage", "last", "turn"]) {
            let base = player_check(player, PlayerConditionKind::DealtNoncombatDamageLastTurn);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    // `<player> roll(s)/rolled doubles` / `<player> (rolled|has rolled|have rolled) <N> or more dice this turn`
    // / `<player> (rolled|has rolled|have rolled) [a|an] <N> [or higher] this turn`
    if ts.eat_any_phrase(&[&["roll", "doubles"], &["rolls", "doubles"]]) {
        return Some(player_check(player, PlayerConditionKind::RolledDoubles));
    }
    if ts.eat_any_phrase(&[
        &["rolled"],
        &["has", "rolled"],
        &["have", "rolled"],
        &["roll"],
        &["rolls"],
        &["a", "roll"],
    ]) {
        if ts.eat_word("doubles") {
            return Some(player_check(player, PlayerConditionKind::RolledDoubles));
        }
        if let Some(n) = eat_rolled_dice_count_this_turn(ts) {
            return Some(player_check(
                player,
                PlayerConditionKind::RolledDiceThisTurn(n),
            ));
        }
        let rcp = ts.checkpoint();
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Some(n) = ts.next_number(false) {
            // Disjunctive die-roll list (`you rolled 2, 3, or 12`, `you rolled 7 or 11`)
            if player == PlayerRef::You
                && let Ok(first_v) = u32::try_from(n)
                && first_v > 0
            {
                let list_cp = ts.checkpoint();
                let mut nums = vec![first_v];
                let mut saw_or = false;
                loop {
                    let sep_cp = ts.checkpoint();
                    let comma = ts.eat_comma();
                    let or_kw = ts.eat_word("or");
                    if (comma || or_kw)
                        && let Some(next_n) = ts.next_number(false)
                        && let Ok(next_v) = u32::try_from(next_n)
                        && next_v > 0
                    {
                        nums.push(next_v);
                        if or_kw {
                            saw_or = true;
                            break;
                        }
                        continue;
                    }
                    ts.restore(sep_cp);
                    break;
                }
                if nums.len() >= 2 && saw_or && at_cond_boundary(ts) {
                    return Some(ConditionExpr::RolledAnyOf(nums));
                }
                ts.restore(list_cp);
            }
            let op = if ts.eat_any_phrase(&[&["or", "higher"], &["or", "greater"], &["or", "more"]])
            {
                CompareOp::Ge
            } else if ts.eat_any_phrase(&[&["or", "lower"], &["or", "less"], &["or", "fewer"]]) {
                CompareOp::Le
            } else {
                CompareOp::Eq
            };
            if ts.eat_phrase(&["this", "turn"]) || at_cond_boundary(ts) {
                return Some(player_check(
                    player,
                    PlayerConditionKind::RolledDieResult {
                        op,
                        value: u8::try_from(n.max(1)).unwrap_or(1),
                    },
                ));
            }
        }
        ts.restore(rcp);
    }
    ts.restore(cp);
    // `<player> [didn't] create(d) (a token | one or more tokens) this turn`
    {
        let neg = ts.eat_phrase(&["didn't", "create"]);
        let pos =
            !neg && ts.eat_any_phrase(&[&["created"], &["has", "created"], &["have", "created"]]);
        if (neg || pos)
            && ts.eat_any_phrase(&[
                &["a", "token", "this", "turn"],
                &["one", "or", "more", "tokens", "this", "turn"],
                &["any", "tokens", "this", "turn"],
            ])
        {
            let base = player_check(player, PlayerConditionKind::CreatedTokenThisTurn);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }
    if ts.eat_any_phrase(&[&["received", "no", "votes"], &["got", "no", "votes"]]) {
        return Some(player_check(player, PlayerConditionKind::ReceivedNoVotes));
    }
    if ts.eat_phrase(&["didn't", "choose", "the", "lowest", "number"]) {
        return Some(not_cond(player_check(
            player,
            PlayerConditionKind::ChoseLowestNumber,
        )));
    }
    if ts.eat_phrase(&["chose", "the", "lowest", "number"]) {
        return Some(player_check(player, PlayerConditionKind::ChoseLowestNumber));
    }
    if ts.eat_any_word(&["guessed", "guess", "guesses"]) {
        if ts.eat_any_word(&["right", "correctly"]) {
            let ncp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["for", "a", "card", "named"], &["for", "cards", "named"]])
                && let Some(name) = parse_one_proper_card_name(ts)
            {
                return Some(ConditionExpr::PlayerGuessedForCardsNamed { player, name });
            }
            ts.restore(ncp);
            return Some(player_check(player, PlayerConditionKind::GuessedCorrectly));
        }
        if ts.eat_any_word(&["wrong", "incorrectly"]) {
            return Some(not_cond(player_check(
                player,
                PlayerConditionKind::GuessedCorrectly,
            )));
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_you_ve_extra(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you've", "rolled"]) {
        if let Some(n) = eat_rolled_dice_count_this_turn(ts) {
            return Some(player_check(
                PlayerRef::You,
                PlayerConditionKind::RolledDiceThisTurn(n),
            ));
        }
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Some(n) = ts.next_number(false) {
            let op = if ts.eat_any_phrase(&[&["or", "higher"], &["or", "greater"], &["or", "more"]])
            {
                CompareOp::Ge
            } else if ts.eat_any_phrase(&[&["or", "lower"], &["or", "less"], &["or", "fewer"]]) {
                CompareOp::Le
            } else {
                CompareOp::Eq
            };
            if ts.eat_phrase(&["this", "turn"]) {
                return Some(player_check(
                    PlayerRef::You,
                    PlayerConditionKind::RolledDieResult {
                        op,
                        value: u8::try_from(n.max(1)).unwrap_or(1),
                    },
                ));
            }
        }
    }
    ts.restore(cp);
    if ts.eat_phrase(&["you've", "cycled"]) {
        let ccp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["a", "card", "named"], &["cards", "named"]])
            && let Some(name) = parse_one_proper_card_name(ts)
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "times", "this", "game"])
        {
            return Some(ConditionExpr::CycledCardNamedThisGame {
                player: PlayerRef::You,
                name,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(ccp);
        let at_least = ts.eat_phrase(&["at", "least"]);
        if let Some(n) = ts.next_number(false)
            && (at_least || ts.eat_phrase(&["or", "more"]))
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_phrase(&["this", "turn"])
        {
            return Some(ConditionExpr::PlayerCycledThisTurn {
                player: PlayerRef::You,
                min_count: to_min_u16(n),
            });
        }
    }
    ts.restore(cp);
    if ts.eat_phrase(&["you've", "sacrificed"]) {
        let at_least = ts.eat_phrase(&["at", "least"]);
        if let Some(n) = ts.next_number(false)
            && (at_least || ts.eat_phrase(&["or", "more"]))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Some(ConditionExpr::SacrificedCountThisTurn {
                player: PlayerRef::You,
                filter: Box::new(flt),
                min_count: to_min_u16(n),
            });
        }
    }
    ts.restore(cp);
    if ts.eat_phrase(&["you've", "created"])
        && ts.eat_any_phrase(&[
            &["a", "token", "this", "turn"],
            &["one", "or", "more", "tokens", "this", "turn"],
        ])
    {
        return Some(player_check(
            PlayerRef::You,
            PlayerConditionKind::CreatedTokenThisTurn,
        ));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["you've", "been"])
        && let Some(flt) = eat_attacked_by_filter_this_turn(ts)
    {
        return Some(ConditionExpr::SubjectCheck {
            subject: Box::new(SubjectRef::Player(PlayerRef::You)),
            kind: SubjectConditionKind::WasAttackedByFilterThisTurn(Box::new(flt)),
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["you've", "attacked", "with"])
        && let Some(cond) = try_parse_attacked_with_filter_tail(ts, PlayerRef::You)
    {
        return Some(cond);
    }
    ts.restore(cp);
    // `you've / you [have|haven't|didn't] put [one or more | a | an] [<counter>] counter(s) on <subj> this turn`
    {
        let neg = ts.eat_any_phrase(&[&["you", "haven't", "put"], &["you", "didn't", "put"]]);
        let pos = !neg
            && ts.eat_any_phrase(&[&["you've", "put"], &["you", "have", "put"], &["you", "put"]]);
        if neg || pos {
            let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["any"], &["a"], &["an"]]);
            if let Some(raw_kind) = eat_optional_counter_kind(ts)
                && ts.eat_word("on")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["this", "turn"])
            {
                let kind_opt = match raw_kind {
                    CounterKind::Any => None,
                    other => Some(other),
                };
                let base = ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::PutCountersOnThisTurn {
                        by: Some(PlayerRef::You),
                        kind: kind_opt,
                    },
                };
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_countered_by_tail(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["by", "a", "spell", "or", "ability"])
        && let Ok(ctrl) = try_parse(ts, parse_player_ref)
        && matches!(
            ctrl,
            PlayerRef::AnyOpponent
                | PlayerRef::EachOpponent
                | PlayerRef::You
                | PlayerRef::ThatPlayer
                | PlayerRef::AnyPlayer
        )
        && ts.eat_any_word(&["controlled", "controls", "control"])
    {
        return Some(ctrl);
    }
    ts.restore(cp);
    None
}

fn parse_subject_past_copula_tail(
    ts: &mut TokenStream<'_>,
    subj: &SubjectRef,
    negated: bool,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word("blocked") && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]) {
        let base = ConditionExpr::SubjectCheck {
            subject: Box::new(subj.clone()),
            kind: SubjectConditionKind::WasBlockedThisTurn,
        };
        return Some(if negated { not_cond(base) } else { base });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["crewed", "by"]) {
        let ccp = ts.checkpoint();
        let exact = ts.eat_word("exactly");
        if let Some(n) = ts.next_number(false) {
            let op = if exact {
                CompareOp::Eq
            } else if ts.eat_phrase(&["or", "more"]) {
                CompareOp::Ge
            } else if ts.eat_any_phrase(&[&["or", "fewer"], &["or", "less"]]) {
                CompareOp::Le
            } else {
                CompareOp::Eq
            };
            if ts.eat_any_word(&["creatures", "creature"]) {
                let _ = ts.eat_phrase(&["this", "turn"]);
                let base = ConditionExpr::SubjectCheck {
                    subject: Box::new(subj.clone()),
                    kind: SubjectConditionKind::WasCrewedByCount {
                        op,
                        count: u8::try_from(n.max(1)).unwrap_or(1),
                    },
                };
                return Some(if negated { not_cond(base) } else { base });
            }
        }
        ts.restore(ccp);
        if let Ok(flt) = try_parse(ts, parse_object_filter) {
            let _ = ts.eat_phrase(&["this", "turn"]);
            let base = ConditionExpr::SubjectCheck {
                subject: Box::new(subj.clone()),
                kind: SubjectConditionKind::CrewedByFilter(Box::new(flt)),
            };
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(cp);
    if ts.eat_word("dealt") {
        if ts.eat_phrase(&["noncombat", "damage", "this", "turn"]) {
            let base = ConditionExpr::DealtNoncombatDamageThisTurn(Box::new(subj.clone()));
            return Some(if negated { not_cond(base) } else { base });
        }
        let combat_only = ts.eat_word("combat");
        if ts.eat_phrase(&["damage", "by"]) && ts.eat_tilde() && ts.eat_phrase(&["this", "turn"]) {
            let base = ConditionExpr::SubjectCheck {
                subject: Box::new(subj.clone()),
                kind: SubjectConditionKind::DealtDamageBySelfThisTurn { combat_only },
            };
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(cp);
    if ts.eat_word("countered") {
        let by_controller = parse_countered_by_tail(ts);
        let this_turn = ts.eat_phrase(&["this", "turn"]);
        if at_cond_boundary(ts) {
            let base = ConditionExpr::SubjectCheck {
                subject: Box::new(subj.clone()),
                kind: SubjectConditionKind::WasCastSpellCountered {
                    by_controller,
                    this_turn,
                },
            };
            return Some(if negated { not_cond(base) } else { base });
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_filter_or_double_faced(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    if let Ok(flt) = try_parse(ts, parse_object_filter) {
        return Some(flt);
    }
    let cp = ts.checkpoint();
    let _ = ts.eat_any_word(&["a", "an"]);
    if ts.eat_word("double-faced") {
        let mut flt = ObjectFilter {
            predicates: vec![FilterPredicate::DoubleFaced],
            ..Default::default()
        };
        if ts.eat_any_word(&["card", "cards"]) {
            flt.any_card = true;
        } else if ts.eat_any_word(&["permanent", "permanents"]) {
            flt.any_permanent = true;
        } else if ts.eat_any_word(&["spell", "spells"]) {
            flt.any_spell = true;
        }
        return Some(flt);
    }
    ts.restore(cp);
    None
}

fn try_parse_player_had_cards_put_in_gy(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    let prefix_op = if ts.eat_phrase(&["at", "least"]) {
        Some(CompareOp::Ge)
    } else if ts.eat_phrase(&["fewer", "than"]) {
        Some(CompareOp::Lt)
    } else if ts.eat_phrase(&["more", "than"]) {
        Some(CompareOp::Gt)
    } else {
        eat_prefix_cmp_op(ts, false, true)
    };
    let n = if let Some(n) = ts.next_number(false) {
        n
    } else if prefix_op.is_none() && ts.eat_any_word(&["a", "an"]) {
        1
    } else {
        ts.restore(cp);
        return None;
    };
    let op = prefix_op.unwrap_or_else(|| {
        if ts.eat_any_phrase(&[&["or", "fewer"], &["or", "less"]]) {
            CompareOp::Le
        } else {
            let _ = ts.eat_phrase(&["or", "more"]);
            CompareOp::Ge
        }
    });
    if !ts.eat_any_word(&["cards", "card"]) || !ts.eat_phrase(&["put", "into"]) {
        ts.restore(cp);
        return None;
    }
    let Ok(zone_ref) = try_parse(ts, parse_zone_ref) else {
        ts.restore(cp);
        return None;
    };
    if zone_ref.zone != ZoneKind::Graveyard {
        ts.restore(cp);
        return None;
    }
    let mut from = None;
    let mut exclude_from = None;
    if ts.eat_phrase(&["from", "anywhere"]) {
        if ts.eat_phrase(&["other", "than"])
            && let Ok(ex_zone) = try_parse(ts, parse_zone_ref)
        {
            exclude_from = Some(ex_zone.zone);
        }
    } else if ts.eat_word("from")
        && let Ok(src_zone) = try_parse(ts, parse_zone_ref)
    {
        from = Some(src_zone.zone);
    }
    if !ts.eat_phrase(&["this", "turn"]) {
        ts.restore(cp);
        return None;
    }
    let zone_owner = if !matches!(zone_ref.owner, ZoneOwner::Default | ZoneOwner::ThatPlayer) {
        zone_ref.owner
    } else {
        match player {
            PlayerRef::You => ZoneOwner::You,
            PlayerRef::AnyOpponent | PlayerRef::EachOpponent | PlayerRef::EachOtherOpponent => {
                ZoneOwner::Opponent
            }
            PlayerRef::TargetOpponent => ZoneOwner::TargetOpponent,
            PlayerRef::TargetPlayer => ZoneOwner::TargetPlayer,
            PlayerRef::DefendingPlayer => ZoneOwner::DefendingPlayer,
            PlayerRef::ThatPlayer => ZoneOwner::ThatPlayer,
            PlayerRef::AnyPlayer => ZoneOwner::Any,
            _ => zone_ref.owner,
        }
    };
    Some(cmp_cond(
        ValueExpr::CardsPutIntoGraveyardThisTurn {
            zone_owner,
            from,
            exclude_from,
        },
        op,
        ValueExpr::Const(n),
    ))
}
