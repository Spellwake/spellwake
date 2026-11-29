//! Extended static-ability condition and scaling-expression parsers for `v2`.
//!
//! Wraps [`crate::v2::condition::parse_condition`] and [`crate::v2::value::parse_for_each_expr`]
//! with strictly-typed static-clause conditions and `for each` scales that faithfully match
//! existing `v2::ir` variants without proxy-enum substitution.

use crate::ast::{CompareOp, ControllerRelation, StatKind};
use crate::v2::condition::parse_condition;
use crate::v2::filter::{parse_counter_kind, parse_object_filter};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, ConditionFlag, FilterFlags, ObjectFilter, ObjectStateKind,
    PlayerConditionKind, PlayerRef, SharedProperty, SubjectConditionKind, SubjectRef,
    TurnEventKind, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};

fn prev_ate_not_named(ts: &TokenStream<'_>) -> bool {
    ts.pos >= 2
        && matches!(
            ts.tokens[ts.pos - 2].kind,
            crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("not")
        )
        && matches!(
            ts.tokens[ts.pos - 1].kind,
            crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("named")
        )
}

/// Parse a boolean condition for static/replacement clauses: tries the core condition parser
/// first, then falls back to strictly-typed static-specific boolean condition forms.
pub(crate) fn parse_static_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();
    if let Ok(c) = try_parse(ts, parse_condition) {
        let core_cp = ts.checkpoint();
        let core_end = ts.pos;
        // Check if a static-specific fallback consumes strictly MORE tokens than the core parse
        // (e.g. `~'s power is negative`, `~ is enchanted, equipped, and has a counter on it`,
        // `you control a permanent named ... or ...`, or `not named <CardName>`).
        let should_probe_longer = prev_ate_not_named(ts)
            || matches!(
                ts.peek().map(|t| &t.kind),
                Some(crate::v2::lexer::TokenKind::Comma)
            )
            || ts.peek_word().is_some_and(|w| {
                matches!(
                    w.to_ascii_lowercase().as_str(),
                    "'s" | "player"
                        | "this"
                        | "with"
                        | "of"
                        | "by"
                        | "or"
                        | "and"
                        | "that's"
                        | "not"
                )
            });
        if should_probe_longer {
            ts.restore(cp);
            if let Ok(fb) = try_parse(ts, parse_static_condition_fallback)
                && ts.pos > core_end
            {
                return Ok(fb);
            }
            ts.restore(core_cp);
        }
        // Ensure we didn't leave a dangling `and ...` / `or ...` that belongs to a static form
        let tail_cp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(rhs) = try_parse(ts, parse_static_condition_fallback)
        {
            return Ok(ConditionExpr::And(Box::new(c), Box::new(rhs)));
        }
        ts.restore(tail_cp);
        if ts.eat_word("or")
            && let Ok(rhs) = try_parse(ts, parse_static_condition_fallback)
        {
            return Ok(ConditionExpr::Or(Box::new(c), Box::new(rhs)));
        }
        ts.restore(tail_cp);
        return Ok(c);
    }
    ts.restore(cp);
    parse_static_condition_fallback(ts)
}

fn parse_static_condition_fallback(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();

    // `you've visited an Attraction this turn`
    if ts.eat_phrase(&["you've", "visited", "an", "attraction", "this", "turn"]) {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::VisitedAttractionsThisTurn),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(1)),
        });
    }

    // `you've played a land this turn`
    if ts.eat_phrase(&["you've", "played", "a", "land", "this", "turn"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: PlayerRef::You,
            kind: PlayerConditionKind::PlayedLandThisTurn,
        });
    }

    // `<player> (has|have) drawn [more than] <N> [or more] (cards|card) this turn` (`Even the Score`)
    {
        let dcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && (ts.eat_any_phrase(&[&["has", "drawn"], &["have", "drawn"]]) || ts.eat_word("drew"))
        {
            let more_than = ts.eat_phrase(&["more", "than"]);
            if let Some(n) = ts.next_number(false) {
                let _ = ts.eat_phrase(&["or", "more"]);
                if ts.eat_any_word(&["cards", "card"]) && ts.eat_phrase(&["this", "turn"]) {
                    let min_val = if more_than { n.saturating_add(1) } else { n };
                    return Ok(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::CardDrawn,
                        filter: None,
                        min_count: u16::try_from(min_val.max(1)).unwrap_or(u16::MAX),
                    });
                }
            }
        }
        ts.restore(dcp);
    }

    // `~'s power is negative`
    if ts.eat_tilde() && ts.eat_phrase(&["'s", "power", "is", "negative"]) {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::SelfObject),
                stat: StatKind::Power,
            }),
            op: CompareOp::Lt,
            rhs: Box::new(ValueExpr::Const(0)),
        });
    }
    ts.restore(cp);

    // `(~ | it) was cast this turn` (`Rock Jockey`)
    if (ts.eat_tilde() || ts.eat_word("it")) && ts.eat_phrase(&["was", "cast", "this", "turn"]) {
        return Ok(ConditionExpr::And(
            Box::new(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::SelfObject),
                kind: SubjectConditionKind::WasCast,
            }),
            Box::new(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::SelfObject),
                kind: SubjectConditionKind::EnteredThisTurn,
            }),
        ));
    }
    ts.restore(cp);

    // `(it's | ~ is) paired with a creature with soulbond` (`Flowering Lumberknot`)
    if (ts.eat_phrase(&["it's", "paired"]) || (ts.eat_tilde() && ts.eat_phrase(&["is", "paired"])))
        && ts.eat_phrase(&["with", "a", "creature", "with", "soulbond"])
    {
        return Ok(ConditionExpr::SubjectState {
            subject: Box::new(SubjectRef::SelfObject),
            state: ObjectStateKind::Paired,
        });
    }
    ts.restore(cp);

    // `(it | ~) has a/an <kind> counter on it` (`Bloatfly Swarm`)
    if (ts.eat_word("it") || ts.eat_tilde())
        && ts.eat_word("has")
        && ts.eat_any_word(&["a", "an"])
        && let Ok(kind) = try_parse(ts, parse_counter_kind)
        && ts.eat_any_word(&["counter", "counters"])
        && ts.eat_phrase(&["on", "it"])
    {
        return Ok(ConditionExpr::SubjectCheck {
            subject: Box::new(SubjectRef::SelfObject),
            kind: SubjectConditionKind::HasCounters(Some(kind)),
        });
    }
    ts.restore(cp);

    // `~ is enchanted, equipped, and has a counter on it`
    if (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_phrase(&["is", "enchanted"])
        && ts.eat_comma()
        && ts.eat_word("equipped")
        && ts.eat_comma()
        && ts.eat_phrase(&["and", "has", "a", "counter", "on", "it"])
    {
        let s = SubjectRef::SelfObject;
        return Ok(ConditionExpr::And(
            Box::new(ConditionExpr::And(
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(s.clone()),
                    state: ObjectStateKind::Enchanted,
                }),
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(s.clone()),
                    state: ObjectStateKind::Equipped,
                }),
            )),
            Box::new(ConditionExpr::SubjectCheck {
                subject: Box::new(s),
                kind: SubjectConditionKind::HasCounters(None),
            }),
        ));
    }
    ts.restore(cp);

    // `~ is enchanted by [exactly <N> | <N> or more] <flt>`
    if (ts.eat_tilde() || ts.eat_word("it")) && ts.eat_phrase(&["is", "enchanted", "by"]) {
        let exact = ts.eat_word("exactly");
        if let Some(n) = ts.next_number(false) {
            let or_more = !exact && ts.eat_phrase(&["or", "more"]);
            if (exact || or_more)
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AttachedTo(Box::new(
                        SubjectRef::SelfObject,
                    )));
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::Count(Box::new(flt))),
                    op: if exact { CompareOp::Eq } else { CompareOp::Ge },
                    rhs: Box::new(ValueExpr::Const(n)),
                });
            }
        }
    }
    ts.restore(cp);

    // `you control exactly <N> <flt>`
    if ts.eat_phrase(&["you", "control", "exactly"])
        && let Some(n) = ts.next_number(false)
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        if flt.controller.is_none() {
            flt.controller = Some(ControllerRelation::You);
        }
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Count(Box::new(flt))),
            op: CompareOp::Eq,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);

    // `you have max speed`
    if ts.eat_phrase(&["you", "have", "max", "speed"]) {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Speed(PlayerRef::You)),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(4)),
        });
    }

    // `an opponent has been dealt damage this turn`
    if ts.eat_phrase(&[
        "an", "opponent", "has", "been", "dealt", "damage", "this", "turn",
    ]) {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::DamageDealtToOpponentsThisTurn {
                noncombat_only: false,
            }),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(1)),
        });
    }

    // `you control more <flt> than defending player`
    if ts.eat_phrase(&["you", "control", "more"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["than", "defending", "player"])
    {
        return Ok(ConditionExpr::ControlsMoreThan {
            player: PlayerRef::You,
            other: PlayerRef::DefendingPlayer,
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);

    // `<N> or more colors of mana were spent to cast it/~`
    if let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&[
            "or", "more", "colors", "of", "mana", "were", "spent", "to", "cast",
        ])
        && (ts.eat_word("it") || ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
    {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::ColorsOfManaSpent),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);

    // `<N> or more <flt> are on the battlefield`
    if let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["are", "on", "the", "battlefield"])
    {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Count(Box::new(flt))),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);

    // `no permanents named (~ | <CardName>) are on the battlefield`
    if ts.eat_phrase(&["no", "permanents", "named"]) {
        let pred = if ts.eat_tilde() {
            Some(crate::v2::ir::FilterPredicate::NamedSelf)
        } else {
            parse_card_name_words(ts).map(crate::v2::ir::FilterPredicate::Named)
        };
        if let Some(p) = pred
            && ts.eat_phrase(&["are", "on", "the", "battlefield"])
        {
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::Count(Box::new(ObjectFilter {
                    any_permanent: true,
                    predicates: vec![p],
                    ..Default::default()
                }))),
                op: CompareOp::Eq,
                rhs: Box::new(ValueExpr::Const(0)),
            });
        }
    }
    ts.restore(cp);

    // `it/~ has <N> or fewer/more <kind> counters on it`
    if (ts.eat_word("it") || ts.eat_tilde())
        && ts.eat_word("has")
        && let Some(n) = ts.next_number(false)
    {
        let op_opt = if ts.eat_phrase(&["or", "fewer"]) {
            Some(CompareOp::Le)
        } else if ts.eat_phrase(&["or", "more"]) {
            Some(CompareOp::Ge)
        } else {
            None
        };
        if let Some(op) = op_opt
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_phrase(&["on", "it"])
        {
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::CounterCount {
                    subject: Box::new(SubjectRef::SelfObject),
                    kind,
                }),
                op,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
    }
    ts.restore(cp);

    // `its/their mana value is <N> or less/greater`
    if ts.eat_any_word(&["its", "their"])
        && ts.eat_phrase(&["mana", "value", "is"])
        && let Some(n) = ts.next_number(false)
    {
        let op = if ts.eat_phrase(&["or", "less"]) {
            CompareOp::Le
        } else if ts.eat_phrase(&["or", "greater"]) {
            CompareOp::Ge
        } else {
            CompareOp::Eq
        };
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                stat: StatKind::ManaValue,
            }),
            op,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);

    // `you control a commander that's a <type1> [or <type2>]`
    if ts.eat_phrase(&["you", "control", "a", "commander", "that's"]) {
        let _ = ts.eat_any_word(&["a", "an"]);
        let mut types = crate::ast::CardTypeMask::EMPTY;
        while let Some(w) = ts.peek_word() {
            if let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase()) {
                ts.next_word();
                types = types.union(ct);
                let ocp = ts.checkpoint();
                if ts.eat_word("or") {
                    let _ = ts.eat_any_word(&["a", "an"]);
                    continue;
                }
                ts.restore(ocp);
                break;
            }
            break;
        }
        if !types.is_empty() {
            return Ok(ConditionExpr::Controls {
                player: PlayerRef::You,
                filter: Box::new(ObjectFilter {
                    any_types: types,
                    controller: Some(ControllerRelation::You),
                    flags: FilterFlags::IS_COMMANDER,
                    ..Default::default()
                }),
                min_count: 1,
            });
        }
    }
    ts.restore(cp);

    // `<N> or more <flt> are blocking it/~`
    if let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["are", "blocking"])
        && (ts.eat_word("it") || ts.eat_tilde())
    {
        flt.combat = Some(crate::ast::CombatState::BlockingSelf);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Count(Box::new(flt))),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);

    // `at least <N> other <flt> attack/block`
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        let combat = if ts.eat_any_word(&["attack", "attacks"]) {
            Some(crate::ast::CombatState::Attacking)
        } else if ts.eat_any_word(&["block", "blocks"]) {
            Some(crate::ast::CombatState::Blocking)
        } else {
            None
        };
        if let Some(combat) = combat {
            flt.combat = Some(combat);
            flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::Count(Box::new(flt))),
                op: CompareOp::Ge,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
    }
    ts.restore(cp);

    // `<flt> [with greater power] also attacks/blocks`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        if ts.eat_phrase(&["with", "greater", "power"]) {
            flt.stat_bounds.push(crate::v2::ir::StatBound {
                stat: StatKind::Power,
                op: CompareOp::Gt,
                value: Box::new(ValueExpr::ObjectStat {
                    subject: Box::new(SubjectRef::SelfObject),
                    stat: StatKind::Power,
                }),
            });
        }
        if ts.eat_word("also") {
            let combat = if ts.eat_any_word(&["attacks", "attack"]) {
                Some(crate::ast::CombatState::Attacking)
            } else if ts.eat_any_word(&["blocks", "block"]) {
                Some(crate::ast::CombatState::Blocking)
            } else {
                None
            };
            if let Some(combat) = combat {
                flt.combat = Some(combat);
                flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::Count(Box::new(flt))),
                    op: CompareOp::Ge,
                    rhs: Box::new(ValueExpr::Const(1)),
                });
            }
        }
    }
    ts.restore(cp);

    // `<player> controls <N> or fewer/more <flt>`
    if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_any_word(&["controls", "control"])
        && let Some(n) = ts.next_number(false)
    {
        let op_opt = if ts.eat_phrase(&["or", "fewer"]) {
            Some(CompareOp::Le)
        } else if ts.eat_phrase(&["or", "more"]) {
            Some(CompareOp::Ge)
        } else {
            None
        };
        if let Some(op) = op_opt
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            flt.controller = Some(match player {
                PlayerRef::You => ControllerRelation::You,
                PlayerRef::ThatPlayer => ControllerRelation::ThatPlayer,
                PlayerRef::AnyOpponent | PlayerRef::EachOpponent => ControllerRelation::Opponent,
                _ => ControllerRelation::ThatPlayer,
            });
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::Count(Box::new(flt))),
                op,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
    }
    ts.restore(cp);

    // `<player> controls <flt> not named <CardName>`
    if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_any_word(&["controls", "control"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && (ts.eat_phrase(&["not", "named"]) || prev_ate_not_named(ts))
        && let Some(name) = parse_card_name_words(ts)
    {
        flt.predicates
            .push(crate::v2::ir::FilterPredicate::Exclude(Box::new(
                SubjectRef::Group(Box::new(ObjectFilter {
                    predicates: vec![crate::v2::ir::FilterPredicate::Named(name)],
                    ..Default::default()
                })),
            )));
        return Ok(ConditionExpr::Controls {
            player,
            filter: Box::new(flt),
            min_count: 1,
        });
    }
    ts.restore(cp);

    // `<flt> was exiled with ~['s delve ability]`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["was", "exiled", "with"])
        && ts.eat_tilde()
    {
        let _ = ts.eat_phrase(&["'s", "delve", "ability"]);
        flt.flags = flt.flags.union(FilterFlags::EXILED_WITH_SELF);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Count(Box::new(flt))),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(1)),
        });
    }
    ts.restore(cp);

    // `there are <N> or more card types among cards in your graveyard`
    if ts.eat_phrase(&["there", "are"])
        && let Some(n) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
        && ts.eat_phrase(&["or", "more", "card", "types"])
        && ts.eat_phrase(&["among", "cards", "in"])
        && let Ok(zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
    {
        return Ok(ConditionExpr::ZoneMetric {
            zone,
            kind: crate::v2::ir::ZoneMetricKind::DistinctCardTypes,
            min_count: n,
        });
    }
    ts.restore(cp);

    // `there's another <flt> on the battlefield`
    if ts.eat_phrase(&["there's", "another"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        let _ = ts.eat_phrase(&["on", "the", "battlefield"]);
        flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Count(Box::new(flt))),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(1)),
        });
    }
    ts.restore(cp);

    // `it's bargained` / `it was bargained` / `it's cast using teamwork`
    if ts.eat_any_phrase(&[&["it's", "bargained"], &["it", "was", "bargained"]]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::WasBargained));
    }
    if ts.eat_phrase(&["it's", "cast", "using", "teamwork"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::CastUsingTeamwork));
    }

    // `creatures you control have total toughness/power <N> or greater`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["have", "total"])
    {
        let stat = if ts.eat_word("toughness") {
            Some(StatKind::Toughness)
        } else if ts.eat_word("power") {
            Some(StatKind::Power)
        } else {
            None
        };
        if let Some(stat) = stat
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "greater"])
        {
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::AggregateStat {
                    op: crate::v2::ir::AggregateOp::Sum,
                    stat,
                    filter: Box::new(flt),
                }),
                op: CompareOp::Ge,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
    }
    ts.restore(cp);

    // `your life total is less than or equal to half your starting life total`
    if ts.eat_phrase(&["your", "life", "total", "is", "less"])
        && ts.eat_word("than")
        && ts.eat_phrase(&["or", "equal", "to", "half"])
        && ts.eat_word("your")
        && ts.eat_phrase(&["starting", "life", "total"])
    {
        return Ok(ConditionExpr::PlayerCheck {
            player: PlayerRef::You,
            kind: PlayerConditionKind::LifeAtMostHalfStarting,
        });
    }
    ts.restore(cp);

    // `your life total is at least <N> greater than your starting life total`
    if ts.eat_phrase(&["your", "life", "total", "is", "at", "least"])
        && let Some(margin) = ts.next_number(false)
        && ts.eat_phrase(&["greater", "than", "your", "starting", "life", "total"])
    {
        return Ok(ConditionExpr::PlayerCheck {
            player: PlayerRef::You,
            kind: PlayerConditionKind::LifeAboveStarting { margin },
        });
    }
    ts.restore(cp);

    // `<flt> [not named <CardName>] died this turn`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["not", "named"]) || prev_ate_not_named(ts) {
            if let Some(name) = parse_card_name_words(ts) {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::Exclude(Box::new(
                        SubjectRef::Group(Box::new(ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::Named(name)],
                            ..Default::default()
                        })),
                    )));
            } else {
                ts.restore(ncp);
            }
        }
        if ts.eat_phrase(&["died", "this", "turn"]) {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::EachPlayer,
                event: TurnEventKind::CreatureDied,
                filter: Some(Box::new(flt)),
                min_count: 1,
            });
        }
    }
    ts.restore(cp);

    // `they [all] share a color`
    if ts.eat_word("they") {
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["share", "a", "color"]) {
            return Ok(ConditionExpr::SharesTypeWith {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
                other: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
                kind: SharedProperty::Color,
            });
        }
    }
    ts.restore(cp);

    // `a library has <N> or fewer cards [in it]`
    if ts.eat_phrase(&["a", "library", "has"])
        && let Some(n) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
        && ts.eat_phrase(&["or", "fewer", "cards"])
    {
        let _ = ts.eat_phrase(&["in", "it"]);
        return Ok(ConditionExpr::LibraryHasAtMost { count: n });
    }
    ts.restore(cp);

    // `you control a permanent/creature named <Name> [or a permanent/creature named <Name2>]`
    if ts.eat_any_phrase(&[
        &["you", "control", "a", "permanent", "named"],
        &["you", "control", "a", "creature", "named"],
    ]) && let Some(cond) = parse_named_permanent_check_tail(ts)
    {
        return Ok(cond);
    }
    ts.restore(cp);

    Err(ts.err("expected boolean condition expression"))
}

fn parse_named_permanent_check_tail(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let mut name = Vec::new();
    while name.len() < 8 {
        let step_cp = ts.checkpoint();
        if ts.eat_comma() {
            if matches!(
                ts.peek().map(|t| &t.kind),
                Some(crate::v2::lexer::TokenKind::Tilde)
            ) || ts
                .peek_word()
                .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            {
                continue;
            }
            ts.restore(step_cp);
            break;
        }
        if ts.eat_tilde() {
            let _ = ts.eat_word("'s");
            name.push("~".to_string());
            continue;
        }
        if let Some(w) = ts.peek_word()
            && (w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                || matches!(w.to_ascii_lowercase().as_str(), "of" | "the" | "in"))
        {
            ts.next_word();
            name.push(w.to_string());
        } else {
            break;
        }
    }
    if name.is_empty() {
        return None;
    }
    let first = ConditionExpr::Controls {
        player: PlayerRef::You,
        filter: Box::new(ObjectFilter {
            any_permanent: true,
            predicates: vec![crate::v2::ir::FilterPredicate::Named(name.join(" "))],
            ..Default::default()
        }),
        min_count: 1,
    };
    let ocp = ts.checkpoint();
    if (ts.eat_phrase(&["or", "a", "permanent", "named"])
        || ts.eat_phrase(&["or", "a", "creature", "named"]))
        && let Some(second) = parse_named_permanent_check_tail(ts)
    {
        return Some(ConditionExpr::Or(Box::new(first), Box::new(second)));
    }
    ts.restore(ocp);
    Some(first)
}

pub(crate) fn parse_card_name_words(ts: &mut TokenStream<'_>) -> Option<String> {
    let mut parts = Vec::new();
    while parts.len() < 10 {
        let step_cp = ts.checkpoint();
        if ts.eat_comma() {
            if ts
                .peek_word()
                .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            {
                if let Some(last) = parts.last_mut() {
                    *last = format!("{last},");
                }
                continue;
            }
            ts.restore(step_cp);
            break;
        }
        if let Some(w) = ts.peek_word()
            && (w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                || (!parts.is_empty()
                    && matches!(
                        w,
                        "of" | "the" | "in" | "to" | "for" | "with" | "from" | "on"
                    )))
        {
            ts.next_word();
            parts.push(w.to_string());
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn parse_instant_sorcery_or_adventure_filter(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    let mut alts: Vec<ObjectFilter> = Vec::new();
    let parse_one = |ts: &mut TokenStream<'_>| -> Option<ObjectFilter> {
        let ocp = ts.checkpoint();
        let _ = ts.eat_any_word(&["a", "an"]);
        if ts.eat_phrase(&["card", "that", "has", "an", "adventure"])
            || ts.eat_phrase(&["have", "an", "adventure"])
        {
            return Some(ObjectFilter {
                any_card: true,
                flags: FilterFlags::HAS_ADVENTURE,
                ..Default::default()
            });
        }
        ts.restore(ocp);
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Some(w) = ts.peek_word()
            && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
        {
            ts.next_word();
            let _ = ts.eat_any_word(&["card", "cards"]);
            return Some(ObjectFilter {
                any_types: ct,
                any_card: true,
                ..Default::default()
            });
        }
        ts.restore(ocp);
        None
    };
    let first = parse_one(ts)?;
    alts.push(first);
    loop {
        let scp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_conj = ts.eat_any_word(&["or", "and/or", "and"]);
        if !had_comma && !had_conj {
            ts.restore(scp);
            break;
        }
        if let Some(next) = parse_one(ts) {
            alts.push(next);
            continue;
        }
        ts.restore(scp);
        break;
    }
    if alts.len() >= 2 {
        Some(ObjectFilter {
            predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(alts)],
            ..Default::default()
        })
    } else {
        ts.restore(cp);
        None
    }
}

/// Parse a `for each ...` scaling expression for static abilities and cost modifiers.
pub(crate) fn parse_static_scale_expr(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each"]) {
        // `for each creature that convoked it`
        if ts.eat_phrase(&["creature", "that", "convoked", "it"]) {
            return Ok(ValueExpr::ConvokedCount);
        }
        // `for each color of the creature it targets`
        if ts.eat_phrase(&["color", "of", "the", "creature", "it", "targets"]) {
            return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Anaphora(
                AnaphoraRef::ThatCreature,
            ))));
        }
        // `for each card you own in <z1> and in <z2> that's <instant/sorcery/adventure>`
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["card", "you", "own", "in"])
                && let Ok(z1) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                && ts.eat_phrase(&["and", "in"])
                && let Ok(z2) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                && ts.eat_word("that's")
                && let Some(mut flt) = parse_instant_sorcery_or_adventure_filter(ts)
            {
                flt.owner = Some(ControllerRelation::You);
                flt.zones = vec![z1, z2];
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(acp);
        }
        // `for each other spell that player has cast this turn`
        if ts.eat_phrase(&[
            "other", "spell", "that", "player", "has", "cast", "this", "turn",
        ]) {
            return Ok(ValueExpr::EventCountThisTurn {
                event: TurnEventKind::SpellCast,
                player: Some(PlayerRef::ThatPlayer),
                exclude_first: true,
            });
        }
        // `for each <kind> counter on the creature it targets`
        {
            let kcp = ts.checkpoint();
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_phrase(&["counter", "on", "the", "creature", "it", "targets"])
            {
                return Ok(ValueExpr::CounterCount {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                    kind,
                });
            }
            ts.restore(kcp);
        }
        // `for each <flt> you already control`
        {
            let acp = ts.checkpoint();
            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["you", "already", "control"])
            {
                flt.controller = Some(ControllerRelation::You);
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(acp);
        }
    }
    ts.restore(cp);
    parse_for_each_expr(ts)
}

/// Parse a static value expression for dynamic P/T and hand-size rules.
pub(crate) fn parse_static_value_expr(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    let cp = ts.checkpoint();
    // `the number of cards in the hand of <player_ref>` (`Adamaro, First to Desire`)
    if ts.eat_phrase(&["the", "number", "of", "cards", "in", "the", "hand", "of"])
        && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
    {
        return Ok(ValueExpr::PlayerStat {
            player,
            stat: crate::ast::PlayerStatKind::CardsInHand,
        });
    }
    ts.restore(cp);
    // `<N> minus the number of those card types` (`Winter, Misanthropic Guide`)
    if let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["minus", "the", "number", "of"])
        && ts.eat_phrase(&["those", "card", "types"])
    {
        return Ok(ValueExpr::Sub(
            Box::new(ValueExpr::Const(n)),
            Box::new(ValueExpr::DistinctCardTypes(crate::v2::ir::ZoneRef {
                zone: crate::v2::ir::ZoneKind::Graveyard,
                owner: crate::v2::ir::ZoneOwner::You,
            })),
        ));
    }
    ts.restore(cp);
    // `the number of cards in <zone> that are instant cards, sorcery cards, and/or have an Adventure`
    if ts.eat_phrase(&["the", "number", "of", "cards", "in"])
        && let Ok(zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && ts.eat_phrase(&["that", "are"])
        && let Some(mut flt) = parse_instant_sorcery_or_adventure_filter(ts)
    {
        flt.zones = vec![zone];
        return Ok(ValueExpr::Count(Box::new(flt)));
    }
    ts.restore(cp);
    parse_value_expr(ts)
}
