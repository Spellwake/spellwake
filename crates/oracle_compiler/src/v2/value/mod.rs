//! Strictly-typed recursive [`ValueExpr`] parser for `v2`.

mod for_each;
use crate::ast::{
    CardTypeMask, ColorMask, CombatState, CompareOp, ControllerRelation, PlayerStatKind, Rounding,
    StatKind,
};
use crate::v2::filter::{
    parse_counter_kind, parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AggregateOp, AnaphoraRef, ConditionExpr, CounterKind, EventCheckKind, FilterFlags,
    FilterPredicate, KeywordKind, ManaSymbol, ObjectFilter, PlayerConditionKind, PlayerRef,
    PriorActionKind, SubjectRef, TargetCount, TurnEventKind, ValueExpr, VarName, ZoneKind,
    ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};
pub use for_each::parse_for_each_expr;

fn eat_table<T: Copy>(ts: &mut TokenStream<'_>, table: &[(&[&str], T)]) -> Option<T> {
    table
        .iter()
        .find_map(|&(phrase, val)| ts.eat_phrase(phrase).then_some(val))
}

pub(super) fn parse_commander_cast_count(
    ts: &mut TokenStream<'_>,
    unit: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    let _ = ts.eat_word("previous");
    if !ts.eat_word(unit) {
        ts.restore(cp);
        return None;
    }
    let icp = ts.checkpoint();
    if ts.eat_phrase(&["it's", "been", "cast"])
        && ts.eat_phrase(&["from", "the", "command", "zone", "this", "game"])
    {
        return Some(ValueExpr::CommanderCastCount(PlayerRef::You));
    }
    ts.restore(icp);
    if let Some(player) = eat_turn_event_actor(ts)
        && ts.eat_word("cast")
        && (ts.eat_tilde()
            || (ts.eat_any_word(&["your", "their", "a"]) && ts.eat_word("commander")))
        && ts.eat_phrase(&["from", "the", "command", "zone", "this", "game"])
    {
        return Some(ValueExpr::CommanderCastCount(player));
    }
    ts.restore(cp);
    None
}

fn parse_stat_word(ts: &mut TokenStream<'_>) -> Option<StatKind> {
    if ts.eat_phrase(&["mana", "value"]) {
        Some(StatKind::ManaValue)
    } else if ts.eat_word("power") {
        Some(StatKind::Power)
    } else if ts.eat_word("toughness") {
        Some(StatKind::Toughness)
    } else {
        None
    }
}

fn obj_stat(subject: SubjectRef, stat: StatKind) -> ValueExpr {
    ValueExpr::ObjectStat {
        subject: Box::new(subject),
        stat,
    }
}

fn player_stat(player: PlayerRef, stat: PlayerStatKind) -> ValueExpr {
    ValueExpr::PlayerStat { player, stat }
}

fn turn_event(event: TurnEventKind, player: Option<PlayerRef>) -> ValueExpr {
    ValueExpr::EventCountThisTurn {
        event,
        player,
        exclude_first: false,
    }
}

fn eat_min_count_prefix(ts: &mut TokenStream<'_>) -> Option<u16> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
    {
        return Some(u16::try_from(n.max(1)).unwrap_or(1));
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more"])
    {
        return Some(u16::try_from(n.max(1)).unwrap_or(1));
    }
    ts.restore(cp);
    if ts.eat_any_word(&["a", "an"]) {
        return Some(1);
    }
    ts.restore(cp);
    None
}

/// Parse the relative-clause predicate after `opponent(s) who ` or `player(s) who `.
pub(crate) fn parse_player_who_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let p = PlayerRef::ThatPlayer;
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["controls", "control"]) {
            if ts.eat_phrase(&["at", "least"])
                && let Some(n) = ts.next_number(false)
                && ts.eat_word("more")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "you"])
            {
                let mut their_flt = flt.clone();
                their_flt.controller = Some(ControllerRelation::ThatPlayer);
                let mut your_flt = flt;
                your_flt.controller = Some(ControllerRelation::You);
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::Count(Box::new(their_flt))),
                    op: CompareOp::Ge,
                    rhs: Box::new(ValueExpr::Add(
                        Box::new(ValueExpr::Count(Box::new(your_flt))),
                        Box::new(ValueExpr::Const(n)),
                    )),
                });
            }
            ts.restore(cp);
            if ts.eat_any_word(&["controls", "control"])
                && ts.eat_word("more")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "you"])
            {
                return Ok(ConditionExpr::ControlsMoreThan {
                    player: p,
                    other: PlayerRef::You,
                    filter: Box::new(flt),
                });
            }
            ts.restore(cp);
            if ts.eat_any_word(&["controls", "control"])
                && ts.eat_word("fewer")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "you"])
            {
                return Ok(ConditionExpr::ControlsMoreThan {
                    player: PlayerRef::You,
                    other: p,
                    filter: Box::new(flt),
                });
            }
            ts.restore(cp);
            if ts.eat_any_word(&["controls", "control"]) {
                let min_count = eat_min_count_prefix(ts).unwrap_or(1);
                let _ = ts.eat_phrase(&["of", "those"]);
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ConditionExpr::Controls {
                        player: p,
                        filter: Box::new(flt),
                        min_count,
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["has", "have"]) {
            if ts.eat_any_phrase(&[
                &["more", "cards", "in", "hand", "than", "you"],
                &["more", "cards", "in", "their", "hand", "than", "you"],
            ]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::CardsInHand)),
                    op: CompareOp::Gt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::CardsInHand)),
                });
            }
            if ts.eat_any_phrase(&[
                &["fewer", "cards", "in", "hand", "than", "you"],
                &["fewer", "cards", "in", "their", "hand", "than", "you"],
            ]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::CardsInHand)),
                    op: CompareOp::Lt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::CardsInHand)),
                });
            }
            if ts.eat_phrase(&["more", "life", "than", "you"]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::LifeTotal)),
                    op: CompareOp::Gt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::LifeTotal)),
                });
            }
            if ts.eat_phrase(&["less", "life", "than", "you"]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::LifeTotal)),
                    op: CompareOp::Lt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::LifeTotal)),
                });
            }
            {
                let fcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && ts.eat_word("or")
                {
                    let op = if ts.eat_any_word(&["fewer", "less"]) {
                        Some(CompareOp::Le)
                    } else if ts.eat_any_word(&["more", "greater"]) {
                        Some(CompareOp::Ge)
                    } else {
                        None
                    };
                    if let Some(op) = op {
                        if ts.eat_phrase(&["cards", "in"]) {
                            let _ = ts.eat_word("their");
                            if ts.eat_word("hand") {
                                return Ok(ConditionExpr::Compare {
                                    lhs: Box::new(player_stat(p, PlayerStatKind::CardsInHand)),
                                    op,
                                    rhs: Box::new(ValueExpr::Const(n)),
                                });
                            }
                        } else if ts.eat_word("life") {
                            return Ok(ConditionExpr::Compare {
                                lhs: Box::new(player_stat(p, PlayerStatKind::LifeTotal)),
                                op,
                                rhs: Box::new(ValueExpr::Const(n)),
                            });
                        }
                    }
                }
                ts.restore(fcp);
            }
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
            {
                let acp = ts.checkpoint();
                if !(ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde()) {
                    ts.restore(acp);
                }
                return Ok(ConditionExpr::PlayerHasCounters {
                    player: p,
                    kind,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    if ts.eat_any_phrase(&[&["is", "poisoned"], &["are", "poisoned"]]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::Poisoned,
        });
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("drew") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if ts.eat_any_word(&["cards", "card"])
                && (ts.eat_phrase(&["this", "turn"]) || ts.eat_phrase(&["this", "way"]))
            {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::CardDrawn,
                    filter: None,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        let negated =
            ts.eat_phrase(&["didn't", "discard"]) || ts.eat_phrase(&["did", "not", "discard"]);
        if negated || ts.eat_word("discarded") {
            let min_count = eat_min_count_prefix(ts)
                .or_else(|| {
                    ts.next_number(false)
                        .and_then(|n| u16::try_from(n.max(1)).ok())
                })
                .unwrap_or(1);
            let bare_cp = ts.checkpoint();
            if ts.eat_any_word(&["cards", "card"])
                && (ts.eat_phrase(&["this", "turn"]) || ts.eat_phrase(&["this", "way"]))
            {
                let cond = ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::CardDiscarded,
                    filter: None,
                    min_count,
                };
                return Ok(if negated {
                    ConditionExpr::Not(Box::new(cond))
                } else {
                    cond
                });
            }
            ts.restore(bare_cp);
            if let Ok(flt) = try_parse(ts, parse_object_filter) {
                let has_prior = flt.predicates.iter().any(|pred| {
                    matches!(
                        pred,
                        FilterPredicate::AffectedByPriorAction(PriorActionKind::DiscardedThisWay)
                    )
                });
                if has_prior || ts.eat_phrase(&["this", "way"]) || ts.eat_phrase(&["this", "turn"])
                {
                    let cond = ConditionExpr::PlayerTurnEvent {
                        player: p,
                        event: TurnEventKind::CardDiscarded,
                        filter: Some(Box::new(flt)),
                        min_count,
                    };
                    return Ok(if negated {
                        ConditionExpr::Not(Box::new(cond))
                    } else {
                        cond
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("lost") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if ts.eat_phrase(&["life", "this", "turn"]) {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::LifeLost,
                    filter: None,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("gained") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if ts.eat_phrase(&["life", "this", "turn"]) {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::LifeGained,
                    filter: None,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("cast") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::SpellCast,
                    filter: Some(Box::new(flt)),
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("had") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_word("enter")
            {
                let _ = ts.eat_phrase(&["the", "battlefield"]);
                let _ = ts.eat_phrase(&["under", "their", "control"]);
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(ConditionExpr::PermanentEnteredThisTurn {
                        filter: Box::new(flt),
                        controller: p,
                        min_count,
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["was", "dealt"], &["were", "dealt"]]) {
            let combat_only = ts.eat_word("combat");
            if ts.eat_word("damage") {
                if ts.eat_word("by") && try_parse(ts, parse_subject_ref).is_ok() {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or") && try_parse(ts, parse_subject_ref).is_err() {
                        ts.restore(ocp);
                    }
                }
                if ts.eat_phrase(&["this", "turn"]) || ts.eat_phrase(&["this", "way"]) {
                    return Ok(ConditionExpr::PlayerCheck {
                        player: p,
                        kind: PlayerConditionKind::DealtDamageThisTurn { combat_only },
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("controlled") {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Ok(flt) = try_parse(ts, parse_object_filter) {
                if ts.eat_phrase(&["returned", "this", "way"]) {
                    return Ok(ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ReturnedThisWay,
                        filter: Box::new(flt),
                    });
                }
                if let Some(action) = flt.predicates.iter().find_map(|pred| match pred {
                    FilterPredicate::AffectedByPriorAction(kind) => Some(*kind),
                    _ => None,
                }) {
                    return Ok(ConditionExpr::PriorActionMatched {
                        action,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(cp);
    }
    if ts.eat_any_phrase(&[
        &["has", "lost", "the", "game"],
        &["have", "lost", "the", "game"],
        &["lost", "the", "game"],
    ]) {
        return Ok(ConditionExpr::EventCheck(EventCheckKind::PlayersLostGame(
            1,
        )));
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["searches", "searched"])
            && ts.eat_word("a")
            && ts.eat_word("library")
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::SearchedThisWay),
            ));
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("copied")
            && ts.eat_any_word(&["the", "that"])
            && ts.eat_word("spell")
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::ThatMany),
            ));
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("investigated") && ts.eat_phrase(&["this", "way"]) {
            return Ok(ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::ThatMany),
            ));
        }
        ts.restore(cp);
    }
    Err(ts.err("expected player condition after `who`"))
}

fn eat_cmp_op_prefix(ts: &mut TokenStream<'_>) -> Option<CompareOp> {
    const TABLE: &[(&[&str], CompareOp)] = &[
        (&["greater", "than", "or", "equal", "to"], CompareOp::Ge),
        (&["less", "than", "or", "equal", "to"], CompareOp::Le),
        (&["greater", "than"], CompareOp::Gt),
        (&["more", "than"], CompareOp::Gt),
        (&["less", "than"], CompareOp::Lt),
        (&["at", "least"], CompareOp::Ge),
        (&["at", "most"], CompareOp::Le),
        (&["equal", "to"], CompareOp::Eq),
    ];
    eat_table(ts, TABLE)
}

/// Parse the relative-clause predicate after `(opponent|player)(s) whose `.
pub(super) fn parse_player_whose_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["life", "total", "is"]) {
        let half_cp = ts.checkpoint();
        if let Some(op) = eat_cmp_op_prefix(ts) {
            if matches!(op, CompareOp::Lt | CompareOp::Le)
                && ts.eat_word("half")
                && ts.eat_phrase(&["their", "starting", "life", "total"])
            {
                return Ok(ConditionExpr::PlayerCheck {
                    player: PlayerRef::ThatPlayer,
                    kind: PlayerConditionKind::LifeAtMostHalfStarting,
                });
            }
            if let Ok(rhs) = try_parse(ts, parse_value_expr) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(
                        PlayerRef::ThatPlayer,
                        PlayerStatKind::LifeTotal,
                    )),
                    op,
                    rhs: Box::new(rhs),
                });
            }
        }
        ts.restore(half_cp);
        if let Ok(rhs) = try_parse(ts, parse_value_expr) {
            let op = if ts.eat_phrase(&["or", "less"]) || ts.eat_phrase(&["or", "fewer"]) {
                CompareOp::Le
            } else if ts.eat_phrase(&["or", "greater"]) || ts.eat_phrase(&["or", "more"]) {
                CompareOp::Ge
            } else {
                CompareOp::Eq
            };
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(player_stat(
                    PlayerRef::ThatPlayer,
                    PlayerStatKind::LifeTotal,
                )),
                op,
                rhs: Box::new(rhs),
            });
        }
    }
    ts.restore(cp);
    Err(ts.err("expected player condition after `whose`"))
}

/// Parse the predicate after `graveyard(s) with ` into a per-player condition.
pub(super) fn parse_graveyard_with_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["no", "cards"]) {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(player_stat(
                PlayerRef::ThatPlayer,
                PlayerStatKind::CardsInGraveyard,
            )),
            op: CompareOp::Eq,
            rhs: Box::new(ValueExpr::Const(0)),
        });
    }
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_any_word(&["cards", "card"])
    {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(player_stat(
                PlayerRef::ThatPlayer,
                PlayerStatKind::CardsInGraveyard,
            )),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["at", "most"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_any_word(&["cards", "card"])
    {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(player_stat(
                PlayerRef::ThatPlayer,
                PlayerStatKind::CardsInGraveyard,
            )),
            op: CompareOp::Le,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
        && ts.eat_word("or")
    {
        let op = if ts.eat_any_word(&["more", "greater"]) {
            Some(CompareOp::Ge)
        } else if ts.eat_any_word(&["fewer", "less"]) {
            Some(CompareOp::Le)
        } else {
            None
        };
        if let Some(op) = op
            && ts.eat_any_word(&["cards", "card"])
        {
            let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(player_stat(
                    PlayerRef::ThatPlayer,
                    PlayerStatKind::CardsInGraveyard,
                )),
                op,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
    }
    ts.restore(cp);
    if ts.eat_any_word(&["a", "an"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::ZoneHasCount {
            filter: Box::new(flt),
            zone: ZoneRef {
                zone: ZoneKind::Graveyard,
                owner: ZoneOwner::ThatPlayer,
            },
            min_count: 1,
        });
    }
    ts.restore(cp);
    Err(ts.err("expected graveyard condition after `with`"))
}

/// Parse combat-attacked relative tail on `(player|opponent)(s)`:
/// `being attacked`, `you're attacking`, `you attacked [this turn | this combat]`.
pub(super) fn parse_attacked_player_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["being", "attacked"],
        &["you're", "attacking"],
        &["you", "are", "attacking"],
    ]) {
        return Some(ConditionExpr::Controls {
            player: PlayerRef::You,
            filter: Box::new(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                combat: Some(crate::ast::CombatState::Attacking),
                ..Default::default()
            }),
            min_count: 1,
        });
    }
    if ts.eat_phrase(&["you", "attacked"]) {
        let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
        return Some(ConditionExpr::Controls {
            player: PlayerRef::You,
            filter: Box::new(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                predicates: vec![FilterPredicate::AttackedPlayerThisTurn(
                    PlayerRef::ThatPlayer,
                )],
                ..Default::default()
            }),
            min_count: 1,
        });
    }
    ts.restore(cp);
    None
}

fn parse_proper_card_name(ts: &mut TokenStream<'_>) -> Option<String> {
    const CONNECTORS: &[&str] = &[
        "of", "the", "in", "and", "to", "from", "for", "on", "at", "by", "with", "a", "an",
        "against",
    ];
    let mut parts: Vec<&str> = Vec::new();
    while let Some(w) = ts.peek_word() {
        let starts_upper = w.chars().next().is_some_and(char::is_uppercase);
        if starts_upper {
            parts.push(w);
            ts.next_word();
            continue;
        }
        if !parts.is_empty()
            && CONNECTORS.iter().any(|c| w.eq_ignore_ascii_case(c))
            && matches!(
                ts.peek_n(1).map(|t| &t.kind),
                Some(TokenKind::Word(next))
                    if next.chars().next().is_some_and(char::is_uppercase)
            )
        {
            parts.push(w);
            ts.next_word();
            continue;
        }
        break;
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn parse_that_are_branch(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["have", "an", "adventure"], &["has", "an", "adventure"]]) {
        return Some(ObjectFilter {
            flags: FilterFlags::HAS_ADVENTURE,
            ..Default::default()
        });
    }
    let _ = ts.eat_any_word(&["are", "is"]);
    if ts.eat_word("named") {
        if ts.eat_tilde() {
            return Some(ObjectFilter {
                predicates: vec![FilterPredicate::NamedSelf],
                ..Default::default()
            });
        }
        if let Some(name) = parse_proper_card_name(ts) {
            return Some(ObjectFilter {
                predicates: vec![FilterPredicate::Named(name)],
                ..Default::default()
            });
        }
        ts.restore(cp);
        return None;
    }
    if let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            ts.next_word();
            let _ = ts.eat_any_word(&["cards", "card"]);
            return Some(ObjectFilter {
                any_types: ct,
                ..Default::default()
            });
        }
        let subtype = ts
            .vocab
            .lookup_subtype(&low)
            .or_else(|| {
                low.strip_suffix('s')
                    .and_then(|s| ts.vocab.lookup_subtype(s))
            })
            .or_else(|| {
                low.strip_suffix("es")
                    .and_then(|s| ts.vocab.lookup_subtype(s))
            })
            .map(str::to_string);
        if let Some(sub) = subtype {
            ts.next_word();
            let _ = ts.eat_any_word(&["cards", "card"]);
            return Some(ObjectFilter {
                subtypes: vec![sub],
                ..Default::default()
            });
        }
    }
    ts.restore(cp);
    None
}

/// Consume a trailing disjunctive relative clause on a counted filter:
/// `that are instant cards, [are] sorcery cards, and/or have an Adventure`
/// or `that are Oozes or are named <Name>` — including when `parse_object_filter`
/// already consumed the leading `that are <type/subtype>` branch.
pub(super) fn eat_that_are_disjunction(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) {
    let cp = ts.checkpoint();
    if ts.eat_word("that") {
        let Some(first) = parse_that_are_branch(ts) else {
            ts.restore(cp);
            return;
        };
        let mut branches = vec![first];
        loop {
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_conj = ts.eat_any_word(&["or", "and/or"]);
            if !(had_comma || had_conj) {
                break;
            }
            if let Some(next_branch) = parse_that_are_branch(ts) {
                branches.push(next_branch);
            } else {
                ts.restore(sep_cp);
                break;
            }
        }
        flt.predicates.push(FilterPredicate::AnyOf(branches));
        return;
    }

    // Continuation when `parse_object_filter` already consumed `that are <type/subtype>`
    // (leaving e.g. `cards, [are] sorcery cards, and/or have an Adventure` or `or are named <Name>`).
    let has_extracted_branch =
        !flt.any_types.is_empty() || !flt.all_types.is_empty() || !flt.subtypes.is_empty();
    if !has_extracted_branch {
        return;
    }
    if !flt.any_types.is_empty() || !flt.all_types.is_empty() {
        let _ = ts.eat_any_word(&["cards", "card"]);
    }
    let mut extra_branches = Vec::new();
    loop {
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_conj = ts.eat_any_word(&["or", "and/or"]);
        if !(had_comma || had_conj) {
            break;
        }
        if let Some(next_branch) = parse_that_are_branch(ts) {
            extra_branches.push(next_branch);
        } else {
            ts.restore(sep_cp);
            break;
        }
    }
    if extra_branches.is_empty() {
        ts.restore(cp);
        return;
    }
    let first_branch = ObjectFilter {
        all_types: flt.all_types,
        any_types: flt.any_types,
        subtypes: std::mem::take(&mut flt.subtypes),
        subtypes_match_any: flt.subtypes_match_any,
        ..Default::default()
    };
    flt.all_types = CardTypeMask::EMPTY;
    flt.any_types = CardTypeMask::EMPTY;
    flt.subtypes_match_any = false;
    let mut branches = Vec::with_capacity(1 + extra_branches.len());
    branches.push(first_branch);
    branches.extend(extra_branches);
    flt.predicates.push(FilterPredicate::AnyOf(branches));
}

/// Consume trailing relative/turn/prior-action clauses on a counted [`ObjectFilter`]
/// shared by `the number of <flt>` and `for each <flt>`.
pub(super) fn eat_counted_filter_tails(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) {
    eat_that_are_disjunction(ts, flt);
    if flt.flags.contains(FilterFlags::GOADED) && ts.eat_phrase(&["this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ThatMany,
        ));
    } else if ts.eat_phrase(&["goaded", "this", "way"]) {
        flt.flags = flt.flags.union(FilterFlags::GOADED);
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ThatMany,
        ));
    }
    if ts.eat_phrase(&["that", "phased", "out", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ThatMany,
        ));
    }
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["shuffled", "into"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && ts.eat_phrase(&["this", "way"])
        {
            flt.zones.push(zref);
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ThatMany,
            ));
        } else {
            ts.restore(scp);
        }
    }
    if flt.any_spell
        && (ts.eat_phrase(&["and", "ability", "countered", "this", "way"])
            || ts.eat_phrase(&["and", "abilities", "countered", "this", "way"]))
    {
        flt.is_ability = true;
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ThatMany,
        ));
    } else if ts.eat_phrase(&["countered", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ThatMany,
        ));
    }
    if ts.eat_phrase(&["attacking", "them"]) {
        flt.combat = Some(CombatState::Attacking);
        flt.predicates.push(FilterPredicate::AttackedPlayerThisTurn(
            PlayerRef::ThatPlayer,
        ));
    }
    if ts.eat_any_phrase(&[
        &[
            "that",
            "entered",
            "the",
            "battlefield",
            "under",
            "your",
            "control",
            "this",
            "turn",
        ],
        &[
            "that", "entered", "under", "your", "control", "this", "turn",
        ],
    ]) {
        flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
        flt.controller = Some(ControllerRelation::You);
    }
    if ts.eat_phrase(&["that", "died", "under", "your", "control", "this", "turn"]) {
        flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
        flt.controller = Some(ControllerRelation::You);
    } else if ts.eat_phrase(&["that", "died", "this", "turn"]) {
        flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
    }
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["that", "were", "exiled"]) {
            let ctrl = if ts.eat_phrase(&["under", "your", "opponents'", "control"]) {
                Some(ControllerRelation::Opponent)
            } else if ts.eat_phrase(&["under", "your", "control"]) {
                Some(ControllerRelation::You)
            } else {
                None
            };
            if ts.eat_phrase(&["this", "turn"]) {
                if let Some(c) = ctrl {
                    flt.controller = Some(c);
                }
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::ExiledThisWay,
                ));
            } else {
                ts.restore(ecp);
            }
        }
    }
    {
        let scp = ts.checkpoint();
        let _ = ts.eat_any_phrase(&[&["that", "was"], &["that", "were"]]);
        if ts.eat_phrase(&["sacrificed", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::SacrificedThisWay,
            ));
        } else {
            ts.restore(scp);
        }
    }
    {
        let ycp = ts.checkpoint();
        let actor = if ts.eat_any_word(&["you've", "you"]) {
            let _ = ts.eat_word("have");
            Some(ControllerRelation::You)
        } else if ts.eat_any_word(&["they've", "they"])
            || ts.eat_phrase(&["that", "player", "has"])
            || ts.eat_phrase(&["that", "player"])
        {
            let _ = ts.eat_word("have");
            Some(ControllerRelation::ThatPlayer)
        } else if ts.eat_phrase(&["your", "opponents", "have"])
            || ts.eat_phrase(&["your", "opponents"])
        {
            Some(ControllerRelation::Opponent)
        } else {
            None
        };
        if let Some(ctrl) = actor {
            if ts.eat_phrase(&["sacrificed", "this", "turn"]) {
                flt.controller = Some(ctrl);
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::SacrificedThisWay,
                ));
            } else if ts.eat_phrase(&["created", "this", "turn"]) {
                flt.controller = Some(ctrl);
                flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
            } else if flt.any_spell && ts.eat_word("cast") {
                let before_it = ts.eat_phrase(&["before", "it"]);
                if ts.eat_phrase(&["this", "turn"]) {
                    flt.controller = Some(ctrl);
                    if before_it {
                        flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                    }
                    flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::CastThisWay,
                    ));
                } else {
                    ts.restore(ycp);
                }
            } else {
                ts.restore(ycp);
            }
        }
    }
    {
        let pcp = ts.checkpoint();
        let _ = ts.eat_phrase(&["that", "were"]);
        if ts.eat_phrase(&["put", "into"])
            && let Ok(z1) = try_parse(ts, parse_zone_ref)
        {
            let fcp = ts.checkpoint();
            if ts.eat_phrase(&["from", "anywhere"]) {
                // `from anywhere` accepted
            } else if ts.eat_word("from") {
                if let Ok(_fz1) = try_parse(ts, parse_zone_ref) {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or")
                        && try_parse(ts, parse_zone_ref).is_err()
                        && !ts.eat_any_word(&["library", "hand", "graveyard", "battlefield"])
                    {
                        ts.restore(ocp);
                    }
                } else {
                    ts.restore(fcp);
                }
            }
            if ts.eat_phrase(&["this", "turn"]) {
                flt.zones.push(z1);
            } else {
                ts.restore(pcp);
            }
        } else {
            ts.restore(pcp);
        }
    }
}

/// Parse `<player> [have/has]` before a past-participle turn-event verb (`drawn`, `discarded`, `cast`).
pub(super) fn eat_turn_event_actor(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    if ts.eat_word("you've") || ts.eat_phrase(&["you", "have"]) || ts.eat_word("you") {
        return Some(PlayerRef::You);
    }
    if ts.eat_word("they've")
        || ts.eat_phrase(&["they", "have"])
        || ts.eat_word("they")
        || ts.eat_phrase(&["that", "player", "has"])
        || ts.eat_phrase(&["that", "player"])
    {
        return Some(PlayerRef::ThatPlayer);
    }
    if ts.eat_phrase(&["a", "player", "has"]) {
        return Some(PlayerRef::AnyPlayer);
    }
    if ts.eat_phrase(&["an", "opponent", "has"]) || ts.eat_phrase(&["an", "opponent"]) {
        return Some(PlayerRef::AnyOpponent);
    }
    if let Ok(player) = try_parse(ts, parse_player_ref) {
        let _ = ts.eat_any_word(&["have", "has"]);
        return Some(player);
    }
    ts.restore(cp);
    None
}

/// Parse `among lands <player> control(s)` for Domain count expressions.
pub(super) fn eat_domain_lands_player(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    const TABLE: &[(&[&str], PlayerRef)] = &[
        (&["among", "lands", "you", "control"], PlayerRef::You),
        (
            &["among", "lands", "they", "control"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["among", "lands", "that", "player", "controls"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["among", "lands", "target", "player", "controls"],
            PlayerRef::TargetPlayer,
        ),
        (
            &["among", "lands", "target", "opponent", "controls"],
            PlayerRef::TargetOpponent,
        ),
        (
            &["among", "lands", "defending", "player", "controls"],
            PlayerRef::DefendingPlayer,
        ),
        (
            &["among", "lands", "its", "controller", "controls"],
            PlayerRef::ItsController,
        ),
    ];
    eat_table(ts, TABLE)
}

/// Parse a strictly-typed dynamic numeric [`ValueExpr`] (supports infix `plus` / `minus` / `in excess of`).
pub fn parse_value_expr(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    let mut lhs = parse_value_atom(ts)?;
    loop {
        if ts.eat_word("plus") {
            let rhs = parse_value_atom(ts)?;
            lhs = ValueExpr::Add(Box::new(lhs), Box::new(rhs));
            continue;
        }
        if ts.eat_word("minus") || ts.eat_phrase(&["in", "excess", "of"]) {
            let rhs = parse_value_atom(ts)?;
            lhs = ValueExpr::Sub(Box::new(lhs), Box::new(rhs));
            continue;
        }
        break;
    }
    Ok(lhs)
}

fn parse_value_atom(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    // `double that damage/amount`
    if ts.eat_phrase(&["double", "that", "damage"]) || ts.eat_phrase(&["double", "that", "amount"])
    {
        return Ok(ValueExpr::Mul(
            Box::new(ValueExpr::Const(2)),
            Box::new(ValueExpr::PriorActionCount(
                PriorActionKind::DealtDamageThisWay,
            )),
        ));
    }
    // `twice <expr>` / `<N> times <expr>` / `half <expr> [, rounded up/down]`
    if ts.eat_word("twice") {
        let rhs = parse_value_expr(ts)?;
        return Ok(ValueExpr::Mul(Box::new(ValueExpr::Const(2)), Box::new(rhs)));
    }
    if ts.eat_word("half") {
        const HALF_LIFE_PLAYERS: &[(&[&str], PlayerRef)] = &[
            (&["your", "life", "total"], PlayerRef::You),
            (&["your", "life"], PlayerRef::You),
            (&["their", "life", "total"], PlayerRef::ThatPlayer),
            (&["their", "life"], PlayerRef::ThatPlayer),
            (
                &["that", "player's", "life", "total"],
                PlayerRef::ThatPlayer,
            ),
            (&["that", "player's", "life"], PlayerRef::ThatPlayer),
            (
                &["target", "player's", "life", "total"],
                PlayerRef::TargetPlayer,
            ),
            (&["target", "player's", "life"], PlayerRef::TargetPlayer),
            (
                &["target", "opponent's", "life", "total"],
                PlayerRef::TargetOpponent,
            ),
            (&["target", "opponent's", "life"], PlayerRef::TargetOpponent),
        ];
        let hcp = ts.checkpoint();
        let expr = if let Some(p) = eat_table(ts, HALF_LIFE_PLAYERS) {
            player_stat(p, PlayerStatKind::LifeTotal)
        } else {
            ts.restore(hcp);
            parse_value_expr(ts)?
        };
        let rounding = match ts.eat_rounded_modifier() {
            Some(true) => Rounding::Up,
            Some(false) => Rounding::Down,
            None => {
                let _ = ts.eat_comma();
                Rounding::Down
            }
        };
        return Ok(ValueExpr::Div {
            expr: Box::new(expr),
            denom: 2,
            rounding,
        });
    }
    {
        let cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_word("times")
        {
            let rhs = parse_value_expr(ts)?;
            return Ok(ValueExpr::Mul(Box::new(ValueExpr::Const(n)), Box::new(rhs)));
        }
        ts.restore(cp);
    }
    // `the [amount of] excess damage dealt this way` / `that [amount of] excess damage` / `the excess`
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["that", "amount", "of", "excess", "damage"],
            &["that", "excess", "damage"],
        ]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::ExcessDamageThisWay,
            ));
        }
        if ts.eat_any_phrase(&[
            &["the", "amount", "of", "excess", "damage", "dealt"],
            &["the", "excess", "damage", "dealt"],
        ]) {
            let _ = ts.eat_any_phrase(&[
                &["to", "that", "creature"],
                &["to", "that", "permanent"],
                &["to", "it"],
                &["to", "them"],
            ]);
            if ts.eat_phrase(&["this", "way"]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::ExcessDamageThisWay,
                ));
            }
        }
        if ts.eat_phrase(&["the", "excess"])
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("damage"))
        {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::ExcessDamageThisWay,
            ));
        }
        ts.restore(ecp);
    }
    // `the power/toughness of the creature that died` (checked BEFORE generic `the <stat> of <subj>`)
    if ts.eat_phrase(&["the", "power", "of", "the", "creature", "that", "died"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Power,
        ));
    }
    if ts.eat_phrase(&["the", "toughness", "of", "the", "creature", "that", "died"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Toughness,
        ));
    }
    // `the [total] mana value/power/toughness of <subj | flt>`
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("the") {
            let is_total = ts.eat_word("total");
            if let Some(stat) = parse_stat_word(ts)
                && ts.eat_word("of")
            {
                if !is_total {
                    // Pick the longer parse between `parse_subject_ref` and `the + parse_object_filter`
                    // so `the toughness of the card returned this way` doesn't stop after `the card`!
                    let best_cp = ts.checkpoint();
                    let subj_res = try_parse(ts, parse_subject_ref).ok();
                    let subj_pos = ts.pos;
                    let subj_end_cp = ts.checkpoint();
                    ts.restore(best_cp);
                    let flt_res = if ts.eat_any_word(&["the", "all", "that"]) {
                        try_parse(ts, parse_object_filter).ok().map(|mut flt| {
                            let tcp = ts.checkpoint();
                            if (ts.eat_word("it") || ts.eat_tilde()) && ts.eat_word("targets") {
                                flt.predicates
                                    .push(FilterPredicate::TargetsSubject(Box::new(
                                        SubjectRef::SelfObject,
                                    )));
                            } else {
                                ts.restore(tcp);
                            }
                            flt
                        })
                    } else {
                        None
                    };
                    let flt_pos = ts.pos;
                    let picked = if let Some(flt) = flt_res
                        && flt_pos > subj_pos
                    {
                        Some(SubjectRef::Group(Box::new(flt)))
                    } else if let Some(subject) = subj_res {
                        ts.restore(subj_end_cp);
                        Some(subject)
                    } else {
                        None
                    };
                    if let Some(first_subj) = picked {
                        let or_cp = ts.checkpoint();
                        if ts.eat_word("or") {
                            let is_clause_verb = |w: &str| {
                                matches!(
                                    w.to_ascii_lowercase().as_str(),
                                    "'s" | "is"
                                        | "are"
                                        | "was"
                                        | "were"
                                        | "has"
                                        | "have"
                                        | "gets"
                                        | "get"
                                        | "gains"
                                        | "gain"
                                        | "deals"
                                        | "deal"
                                        | "can"
                                        | "can't"
                                        | "becomes"
                                        | "become"
                                        | "doesn't"
                                        | "don't"
                                )
                            };
                            let second_opt = if ts.eat_any_word(&["the", "that"]) {
                                try_parse(ts, parse_object_filter)
                                    .ok()
                                    .filter(|_| !ts.peek_word().is_some_and(is_clause_verb))
                                    .map(|f| SubjectRef::Group(Box::new(f)))
                            } else {
                                const BARE_ALT: &[(&[&str], AnaphoraRef)] = &[
                                    (&["card"], AnaphoraRef::ThatCard),
                                    (&["creature"], AnaphoraRef::ThatCreature),
                                    (&["permanent"], AnaphoraRef::ThatPermanent),
                                    (&["spell"], AnaphoraRef::ThatSpell),
                                ];
                                eat_table(ts, BARE_ALT)
                                    .filter(|_| !ts.peek_word().is_some_and(is_clause_verb))
                                    .map(SubjectRef::Anaphora)
                            };
                            if let Some(second_subj) = second_opt {
                                return Ok(obj_stat(
                                    SubjectRef::Compound(vec![first_subj, second_subj]),
                                    stat,
                                ));
                            }
                        }
                        ts.restore(or_cp);
                        return Ok(obj_stat(first_subj, stat));
                    }
                    ts.restore(best_cp);
                }
                let _ = ts.eat_any_word(&["all", "the", "those"]);
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    if flt.flags.contains(FilterFlags::GOADED) && ts.eat_phrase(&["this", "way"]) {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ThatMany,
                        ));
                    } else if ts.eat_phrase(&["goaded", "this", "way"]) {
                        flt.flags = flt.flags.union(FilterFlags::GOADED);
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ThatMany,
                        ));
                    } else if ts.eat_phrase(&["sacrificed", "this", "way"]) {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::SacrificedThisWay,
                        ));
                    } else if ts.eat_phrase(&["exiled", "this", "way"]) {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ExiledThisWay,
                        ));
                    } else if ts.eat_tilde() && ts.eat_word("targets") {
                        flt.predicates
                            .push(FilterPredicate::TargetsSubject(Box::new(
                                SubjectRef::SelfObject,
                            )));
                    }
                    return Ok(ValueExpr::AggregateStat {
                        op: AggregateOp::Sum,
                        stat,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(ocp);
    }
    if ts.eat_any_phrase(&[
        &["the", "damage", "prevented", "this", "way"],
        &["the", "amount", "of", "damage", "prevented", "this", "way"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DamagePreventedThisWay,
        ));
    }
    {
        let lcp = ts.checkpoint();
        if (ts.eat_phrase(&["the", "life", "paid", "as"])
            || ts.eat_phrase(&["the", "life", "you", "lost", "when"]))
            && (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_word("entered")
        {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::LifePaidAsEntered,
            ));
        }
        ts.restore(lcp);
    }
    if ts.eat_phrase(&["the", "damage", "dealt", "this", "way"])
        || (!ts.peek_phrase(&["the", "damage", "dealt", "to"])
            && ts.eat_phrase(&["the", "damage", "dealt"]))
        || (!ts.peek_phrase(&["the", "damage", "dealt"])
            && !ts.peek_phrase(&["the", "damage", "already"])
            && !ts.peek_phrase(&["the", "damage", "prevented"])
            && ts.eat_phrase(&["the", "damage"]))
    {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DealtDamageThisWay,
        ));
    }
    if ts.eat_phrase(&[
        "the", "total", "life", "lost", "by", "all", "players", "this", "turn",
    ]) {
        return Ok(turn_event(
            TurnEventKind::LifeLost,
            Some(PlayerRef::EachPlayer),
        ));
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "total", "amount", "of", "life"])
            && ts.eat_phrase(&["your", "opponents"])
            && {
                let _ = ts.eat_word("have");
                ts.eat_phrase(&["lost", "this", "turn"])
            }
        {
            return Ok(turn_event(
                TurnEventKind::LifeLost,
                Some(PlayerRef::EachOpponent),
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["the", "total", "life", "lost", "by"])
            && ts.eat_phrase(&["your", "opponents", "this", "turn"])
        {
            return Ok(turn_event(
                TurnEventKind::LifeLost,
                Some(PlayerRef::EachOpponent),
            ));
        }
        ts.restore(lcp);
    }
    const SPEED_TABLE: &[(&[&str], PlayerRef)] = &[
        (&["your", "speed"], PlayerRef::You),
        (
            &["each", "other", "player's", "speed"],
            PlayerRef::EachOtherPlayer,
        ),
        (&["that", "player's", "speed"], PlayerRef::ThatPlayer),
        (&["that", "opponent's", "speed"], PlayerRef::ThatPlayer),
        (&["their", "speed"], PlayerRef::ThatPlayer),
    ];
    if let Some(player) = eat_table(ts, SPEED_TABLE) {
        return Ok(ValueExpr::Speed(player));
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of"],
            &["the", "amount", "of"],
            &["the"],
        ]) {
            let noncombat_only = ts.eat_word("noncombat");
            if ts.eat_phrase(&["damage", "dealt", "to"])
                && ts.eat_phrase(&["your", "opponents", "this", "turn"])
            {
                return Ok(ValueExpr::DamageDealtToOpponentsThisTurn { noncombat_only });
            }
        }
        ts.restore(dcp);
    }
    {
        let mcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of", "mana"],
            &["the", "amount", "of", "mana"],
        ]) {
            let _ = try_parse(ts, parse_player_ref);
            if ts.eat_phrase(&["paid", "this", "way"]) {
                return Ok(ValueExpr::ManaPaidThisWay);
            }
        }
        ts.restore(mcp);
    }

    // `your life total` / `that player's life total` / `your devotion to <colors>`
    const LIFE_TOTAL_TABLE: &[(&[&str], PlayerRef)] = &[
        (&["your", "life", "total"], PlayerRef::You),
        (
            &["that", "player's", "life", "total"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["that", "opponent's", "life", "total"],
            PlayerRef::ThatPlayer,
        ),
        (&["their", "life", "total"], PlayerRef::ThatPlayer),
        (
            &["target", "player's", "life", "total"],
            PlayerRef::TargetPlayer,
        ),
        (
            &["target", "opponent's", "life", "total"],
            PlayerRef::TargetOpponent,
        ),
    ];
    if let Some(player) = eat_table(ts, LIFE_TOTAL_TABLE) {
        return Ok(player_stat(player, PlayerStatKind::LifeTotal));
    }
    if ts.eat_phrase(&["your", "devotion", "to"]) {
        let mut mask = ColorMask::EMPTY;
        loop {
            if let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                mask = mask.union(c);
                let _ = ts.eat_comma();
                let _ = ts.eat_word("and");
                continue;
            }
            break;
        }
        if !mask.is_empty() {
            return Ok(ValueExpr::Devotion(mask));
        }
    }

    // `the amount of {E} paid this way` / `the amount of life <player> gained/lost this turn` / `the amount of damage dealt this way`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "amount", "of"]) {
            if matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Snow))
            ) {
                ts.next_tok();
                if ts.eat_phrase(&["spent", "to", "cast"]) && (ts.eat_tilde() || ts.eat_word("it"))
                {
                    return Ok(ValueExpr::SnowManaSpent);
                }
            }
            if matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Energy))
            ) {
                ts.next_tok();
                if ts.eat_phrase(&["paid", "this", "way"]) {
                    return Ok(ValueExpr::PriorActionCount(
                        PriorActionKind::EnergyPaidThisWay,
                    ));
                }
                if let Ok(player) = try_parse(ts, parse_player_ref)
                    && ts.eat_any_word(&["have", "has"])
                {
                    return Ok(ValueExpr::PlayerCounterCount {
                        player,
                        kind: CounterKind::Energy,
                    });
                }
            }
            const LIFE_GAINED_TURN: &[(&[&str], PlayerRef)] = &[
                (&["life", "you", "gained", "this", "turn"], PlayerRef::You),
                (
                    &["life", "you've", "gained", "this", "turn"],
                    PlayerRef::You,
                ),
                (
                    &["life", "they", "gained", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "they've", "gained", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "that", "player", "gained", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
            ];
            if let Some(player) = eat_table(ts, LIFE_GAINED_TURN) {
                return Ok(turn_event(TurnEventKind::LifeGained, Some(player)));
            }
            const LIFE_LOST_TURN: &[(&[&str], PlayerRef)] = &[
                (&["life", "you", "lost", "this", "turn"], PlayerRef::You),
                (&["life", "you've", "lost", "this", "turn"], PlayerRef::You),
                (
                    &["life", "they", "lost", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "they've", "lost", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "that", "player", "lost", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "your", "opponents", "lost", "this", "turn"],
                    PlayerRef::EachOpponent,
                ),
            ];
            if let Some(player) = eat_table(ts, LIFE_LOST_TURN) {
                return Ok(turn_event(TurnEventKind::LifeLost, Some(player)));
            }
            if ts.eat_any_phrase(&[
                &["life", "you", "gained"],
                &["life", "gained", "this", "way"],
                &["life", "that", "player", "gained"],
                &["life", "they", "gained"],
            ]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::LifeGainedThisWay,
                ));
            }
            if ts.eat_any_phrase(&[
                &["life", "lost", "this", "way"],
                &["life", "you", "lost"],
                &["life", "they", "lost"],
                &["life", "that", "player", "lost"],
            ]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::LifeLostThisWay,
                ));
            }
            if ts.eat_phrase(&["mana", "spent", "to", "cast"])
                && try_parse(ts, parse_subject_ref).is_ok()
            {
                return Ok(ValueExpr::ManaPaidThisWay);
            }
            if ts.eat_any_phrase(&[&["damage", "dealt", "this", "way"], &["damage", "dealt"]]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::DealtDamageThisWay,
                ));
            }
        }
        ts.restore(cp);
    }

    // `the greatest/highest/least/lowest <stat> among <filter> [and <filter2>] [as you cast ~]`
    {
        let cp = ts.checkpoint();
        let agg = if ts.eat_any_phrase(&[&["the", "greatest"], &["the", "highest"]]) {
            Some(AggregateOp::Max)
        } else if ts.eat_any_phrase(&[&["the", "least"], &["the", "lowest"]]) {
            Some(AggregateOp::Min)
        } else {
            None
        };
        if let Some(op) = agg {
            if ts.eat_any_phrase(&[
                &["life", "total", "among", "all", "players"],
                &["life", "total", "among", "players"],
                &["life", "total", "among", "your", "opponents"],
                &["life", "total", "among", "opponents"],
            ]) {
                return Ok(if op == AggregateOp::Max {
                    ValueExpr::HighestLifeTotal
                } else {
                    player_stat(PlayerRef::LowestLifePlayer, PlayerStatKind::LifeTotal)
                });
            }
            if op == AggregateOp::Max
                && ts.eat_phrase(&["number", "of", "cards"])
                && try_parse(ts, parse_player_ref).is_ok()
                && ts.eat_phrase(&["discarded", "this", "way"])
            {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::DiscardedThisWay,
                ));
            }
            let stat = if ts.eat_phrase(&["mana", "value"]) {
                Some(StatKind::ManaValue)
            } else if ts.eat_word("power") {
                Some(StatKind::Power)
            } else if ts.eat_word("toughness") {
                Some(StatKind::Toughness)
            } else {
                None
            };
            if let Some(stat) = stat
                && ts.eat_any_word(&["among", "of"])
            {
                if ts.eat_word("them") {
                    return Ok(ValueExpr::AggregateStat {
                        op,
                        stat,
                        filter: Box::new(ObjectFilter {
                            any_permanent: true,
                            predicates: vec![FilterPredicate::AmongPriorCards],
                            ..Default::default()
                        }),
                    });
                }
                let _ = ts.eat_any_word(&["those", "the", "a", "an"]);
                const PRIOR_PRE_ADJ: &[(&str, PriorActionKind)] = &[
                    ("milled", PriorActionKind::MilledThisWay),
                    ("exiled", PriorActionKind::ExiledThisWay),
                    ("discarded", PriorActionKind::DiscardedThisWay),
                    ("sacrificed", PriorActionKind::SacrificedThisWay),
                    ("revealed", PriorActionKind::RevealedThisWay),
                    ("destroyed", PriorActionKind::DestroyedThisWay),
                ];
                let prior_adj = PRIOR_PRE_ADJ
                    .iter()
                    .find_map(|&(w, kind)| ts.eat_word(w).then_some(kind));
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    if let Some(kind) = prior_adj {
                        flt.predicates
                            .push(FilterPredicate::AffectedByPriorAction(kind));
                    }
                    let zcp = ts.checkpoint();
                    if ts.eat_word("on")
                        && ts.eat_phrase(&["the", "battlefield"])
                        && ts.eat_word("or")
                        && ts.eat_word("in")
                        && let Ok(other_zone) = try_parse(ts, parse_zone_ref)
                    {
                        flt.zones.push(ZoneRef {
                            zone: ZoneKind::Battlefield,
                            owner: ZoneOwner::Any,
                        });
                        flt.zones.push(other_zone);
                    } else {
                        ts.restore(zcp);
                    }
                    let acp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(other) = try_parse(ts, parse_object_filter)
                    {
                        flt = ObjectFilter {
                            predicates: vec![FilterPredicate::AnyOf(vec![flt, other])],
                            ..Default::default()
                        };
                    } else {
                        ts.restore(acp);
                    }
                    let _ = (ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde())
                        || ts.eat_phrase(&["as", "you", "activate", "this", "ability"]);
                    return Ok(ValueExpr::AggregateStat {
                        op,
                        stat,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // `the total power/toughness/mana value of [all | the | those] [sacrificed/discarded/exiled/milled/revealed/destroyed] <filter>`
    {
        let tot_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "total"])
            && let Some(stat) = parse_stat_word(ts)
            && ts.eat_word("of")
        {
            let _ = ts.eat_any_word(&["all", "the", "those"]);
            const TOTAL_PRIOR_ADJ: &[(&str, PriorActionKind)] = &[
                ("sacrificed", PriorActionKind::SacrificedThisWay),
                ("discarded", PriorActionKind::DiscardedThisWay),
                ("exiled", PriorActionKind::ExiledThisWay),
                ("milled", PriorActionKind::MilledThisWay),
                ("revealed", PriorActionKind::RevealedThisWay),
                ("destroyed", PriorActionKind::DestroyedThisWay),
            ];
            let prior_adj = TOTAL_PRIOR_ADJ
                .iter()
                .find_map(|&(w, kind)| ts.eat_word(w).then_some(kind));
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                if let Some(kind) = prior_adj {
                    flt.predicates
                        .push(FilterPredicate::AffectedByPriorAction(kind));
                }
                return Ok(ValueExpr::AggregateStat {
                    op: AggregateOp::Sum,
                    stat,
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(tot_cp);
    }
    if ts.eat_any_phrase(&[
        &[
            "the",
            "number",
            "of",
            "colors",
            "in",
            "your",
            "commanders'",
            "color",
            "identity",
        ],
        &[
            "the",
            "number",
            "of",
            "colors",
            "in",
            "your",
            "commander's",
            "color",
            "identity",
        ],
    ]) {
        return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Group(
            Box::new(ObjectFilter {
                flags: FilterFlags::IS_COMMANDER,
                owner: Some(ControllerRelation::OwnerYou),
                ..Default::default()
            }),
        ))));
    }
    if ts.eat_phrase(&["the", "amassed", "army's", "power"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Power,
        ));
    }
    // `the life <player> lost/gained this turn`
    {
        let lcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["the", "life"], &["the", "amount", "of", "life"]]) {
            let p_opt = if ts.eat_word("you've") {
                Some(PlayerRef::You)
            } else if ts.eat_word("they've") {
                Some(PlayerRef::ThatPlayer)
            } else {
                try_parse(ts, parse_player_ref).ok()
            };
            if let Some(player) = p_opt {
                if ts.eat_phrase(&["lost", "this", "turn"]) {
                    return Ok(turn_event(TurnEventKind::LifeLost, Some(player)));
                }
                if ts.eat_phrase(&["gained", "this", "turn"]) {
                    return Ok(turn_event(TurnEventKind::LifeGained, Some(player)));
                }
            }
        }
        ts.restore(lcp);
    }
    // `the life total of <player_ref>` (covers `a player with the most life`, `target player`, etc.)
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "life", "total", "of"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
        {
            return Ok(if player == PlayerRef::HighestLifePlayer {
                ValueExpr::HighestLifeTotal
            } else {
                player_stat(player, PlayerStatKind::LifeTotal)
            });
        }
        ts.restore(hcp);
    }
    // `the amount of damage <subj> dealt [to <tgt>]`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "amount", "of", "damage"])
            && (ts.eat_any_phrase(&[&["those", "creatures"], &["that", "creature"], &["it"]])
                || ts.eat_tilde())
            && ts.eat_word("dealt")
        {
            if ts.eat_word("to") {
                let _ = try_parse(ts, parse_subject_ref);
            }
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::DealtDamageThisWay,
            ));
        }
        ts.restore(dcp);
    }
    // `the [total] [amount of] damage [already] dealt to <player> [so far] this turn`
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of", "damage"],
            &["the", "amount", "of", "damage"],
            &["the", "damage"],
        ]) {
            let _ = ts.eat_word("already");
            if ts.eat_phrase(&["dealt", "to"])
                && let Ok(player) = try_parse(ts, parse_player_ref)
            {
                let _ = ts.eat_phrase(&["so", "far"]);
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(ValueExpr::DamageDealtToPlayerThisTurn(player));
                }
            }
        }
        ts.restore(dcp);
    }
    // `the difference between <subj>'s power and [its] toughness` OR `the difference between <val1> and <val2>`
    {
        let diff_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "difference", "between"]) {
            let inner_cp = ts.checkpoint();
            let subj_opt = if ts.eat_phrase(&["that", "creature's"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
            } else if ts.eat_phrase(&["target", "creature's"]) {
                Some(SubjectRef::TargetObject {
                    filter: Box::new(crate::v2::ir::ObjectFilter {
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                })
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(AnaphoraRef::It))
            } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                Some(s)
            } else {
                None
            };
            if let Some(subj) = subj_opt
                && ts.eat_word("power")
                && ts.eat_word("and")
            {
                let _ = ts.eat_word("its");
                if ts.eat_word("toughness") {
                    return Ok(ValueExpr::StatDifference(Box::new(subj)));
                }
            }
            ts.restore(inner_cp);
            if ts.eat_any_phrase(&[
                &["the", "chosen", "creatures'", "powers"],
                &["those", "creatures'", "powers"],
            ]) {
                let s = obj_stat(
                    SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures),
                    StatKind::Power,
                );
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(s.clone()),
                    Box::new(s),
                ));
            }
            if ts.eat_any_phrase(&[
                &["the", "chosen", "creatures'", "toughnesses"],
                &["those", "creatures'", "toughnesses"],
            ]) {
                let s = obj_stat(
                    SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures),
                    StatKind::Toughness,
                );
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(s.clone()),
                    Box::new(s),
                ));
            }
            if ts.eat_any_phrase(&[
                &["those", "players'", "life", "totals"],
                &["the", "chosen", "players'", "life", "totals"],
            ]) {
                let s = player_stat(PlayerRef::ThatPlayer, PlayerStatKind::LifeTotal);
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(s.clone()),
                    Box::new(s),
                ));
            }
            if let Ok(v1) = try_parse(ts, parse_value_expr)
                && ts.eat_word("and")
                && let Ok(v2) = try_parse(ts, parse_value_expr)
            {
                return Ok(ValueExpr::DifferenceBetween(Box::new(v1), Box::new(v2)));
            }
        }
        ts.restore(diff_cp);
    }

    if ts.eat_any_phrase(&[&["that", "amount"], &["that", "damage"]]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DealtDamageThisWay,
        ));
    }
    const DEFINITE_STAT_PHRASES: &[(&[&str], AnaphoraRef, StatKind)] = &[
        (
            &["the", "spell's", "mana", "value"],
            AnaphoraRef::ThatSpell,
            StatKind::ManaValue,
        ),
        (
            &["the", "milled", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["the", "discarded", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["the", "exiled", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["the", "creature's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["the", "creature's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
    ];
    for &(phrase, anaph, stat) in DEFINITE_STAT_PHRASES {
        if ts.eat_phrase(phrase) {
            return Ok(obj_stat(SubjectRef::Anaphora(anaph), stat));
        }
    }
    // `[the total | the] number of ...`
    if ts.eat_any_phrase(&[&["the", "total", "number", "of"], &["the", "number", "of"]]) {
        if (ts.eat_phrase(&["coins", "that", "came", "up"])
            || ts.eat_phrase(&["coins", "that", "comes", "up"]))
            && ts.eat_any_word(&["heads", "tails"])
        {
            return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
        }
        {
            let acp = ts.checkpoint();
            let _ = ts.eat_word("your");
            let is_opp = if ts.eat_word("opponents") {
                Some(true)
            } else if ts.eat_word("players") {
                Some(false)
            } else {
                None
            };
            if let Some(opponents_only) = is_opp {
                if let Some(cond) = parse_attacked_player_condition(ts) {
                    return Ok(ValueExpr::CountPlayersWithCondition {
                        opponents_only,
                        condition: Box::new(cond),
                    });
                }
                if ts.eat_word("whose")
                    && let Ok(cond) = try_parse(ts, parse_player_whose_condition)
                {
                    return Ok(ValueExpr::CountPlayersWithCondition {
                        opponents_only,
                        condition: Box::new(cond),
                    });
                }
            }
            ts.restore(acp);
        }
        {
            let gcp = ts.checkpoint();
            if ts.eat_phrase(&["graveyards", "with"])
                && let Ok(cond) = try_parse(ts, parse_graveyard_with_condition)
            {
                return Ok(ValueExpr::CountPlayersWithCondition {
                    opponents_only: false,
                    condition: Box::new(cond),
                });
            }
            ts.restore(gcp);
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["unlocked", "doors", "among"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(dcp);
        }
        {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["times", "this", "ability"])
                && ts.eat_word("has")
                && ts.eat_phrase(&["resolved", "this", "turn"])
            {
                return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
            }
            ts.restore(rcp);
        }
        if ts.eat_phrase(&["creatures", "that", "died", "this", "way"]) {
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                predicates: vec![FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::DestroyedThisWay,
                )],
                ..Default::default()
            })));
        }
        if let Some(val) = parse_commander_cast_count(ts, "times") {
            return Ok(val);
        }
        if ts.eat_phrase(&["creatures", "in", "your", "party"]) {
            return Ok(ValueExpr::PartySize(PlayerRef::You));
        }
        {
            let dev_cp = ts.checkpoint();
            if let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                if ts.eat_phrase(&["mana", "symbols", "in", "the", "mana", "costs", "of"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && flt.any_permanent
                    && flt.controller == Some(ControllerRelation::You)
                    && flt.zones.is_empty()
                    && flt.predicates.is_empty()
                    && flt.any_types.is_empty()
                    && flt.forbidden_types.is_empty()
                {
                    return Ok(ValueExpr::Devotion(c));
                }
            }
            ts.restore(dev_cp);
        }
        if ts.eat_phrase(&["counters", "removed", "this", "way"]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::CountersRemovedThisWay,
            ));
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["counters", "among"]) {
                if ts.eat_phrase(&["players", "and", "permanents"])
                    || ts.eat_phrase(&["permanents", "and", "players"])
                {
                    return Ok(ValueExpr::Add(
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::Player(PlayerRef::EachPlayer)),
                            kind: CounterKind::Any,
                        }),
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::All(Box::new(ObjectFilter {
                                any_permanent: true,
                                ..Default::default()
                            }))),
                            kind: CounterKind::Any,
                        }),
                    ));
                }
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::All(Box::new(flt))),
                        kind: CounterKind::Any,
                    });
                }
            }
            ts.restore(acp);
        }
        if ts.eat_phrase(&["different", "mana", "values", "among", "cards", "in"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ValueExpr::DistinctManaValues(zref));
        }
        {
            let mv_cp = ts.checkpoint();
            if ts.eat_phrase(&["different", "mana", "values", "among"])
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::SharesPropertyWith {
                        property: crate::v2::ir::SharedProperty::ManaValue,
                        reference: Box::new(SubjectRef::Each(Box::default())),
                        negated: true,
                    });
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(mv_cp);
        }
        {
            let dp_cp = ts.checkpoint();
            if ts.eat_phrase(&["different", "powers", "among"])
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                flt.flags = flt.flags.union(FilterFlags::DIFFERENT_POWERS);
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(dp_cp);
        }
        if ts.eat_phrase(&["cards", "in", "all", "players'", "hands"]) {
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                any_card: true,
                zones: vec![ZoneRef {
                    zone: ZoneKind::Hand,
                    owner: ZoneOwner::All,
                }],
                ..Default::default()
            })));
        }
        if ts.eat_phrase(&["colors", "among"]) {
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                let acp = ts.checkpoint();
                if ts.eat_word("and")
                    && let Ok(other) = try_parse(ts, parse_object_filter)
                {
                    flt = ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![flt, other])],
                        ..Default::default()
                    };
                } else {
                    ts.restore(acp);
                }
                return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Group(
                    Box::new(flt),
                ))));
            }
            if let Ok(subj) = try_parse(ts, parse_subject_ref) {
                return Ok(ValueExpr::ColorCount(Box::new(subj)));
            }
        }
        {
            let c2cp = ts.checkpoint();
            if ts.eat_word("colors")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_any_word(&["is", "are", "was", "were"])
            {
                return Ok(ValueExpr::ColorCount(Box::new(subj)));
            }
            ts.restore(c2cp);
        }
        {
            let kcp = ts.checkpoint();
            if ts.eat_word("times")
                && (ts.eat_tilde() || ts.eat_word("it") || ts.eat_phrase(&["that", "spell"]))
            {
                if ts.eat_phrase(&["was", "kicked"]) {
                    return Ok(ValueExpr::TimesKicked);
                }
                if ts.eat_phrase(&["has", "mutated"]) {
                    return Ok(ValueExpr::MutatedCount);
                }
            }
            ts.restore(kcp);
        }
        // `the number of different kinds of counters (among|on) <flt|subj>`
        {
            let dcp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["different", "kinds", "of", "counters", "among"],
                &["different", "kinds", "of", "counters", "on"],
            ]) {
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ValueExpr::DistinctCounterKinds(Box::new(flt)));
                }
                if ts.eat_tilde()
                    || ts.eat_any_phrase(&[
                        &["it"],
                        &["them"],
                        &["that", "creature"],
                        &["that", "permanent"],
                        &["target", "creature"],
                        &["target", "permanent"],
                    ])
                {
                    return Ok(ValueExpr::DistinctCounterKinds(Box::default()));
                }
            }
            ts.restore(dcp);
        }
        // `the number of <counter_kind> counters among <flt|players|players and permanents>`
        {
            let kcp = ts.checkpoint();
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_word("among")
            {
                if ts.eat_phrase(&["players", "and", "permanents"])
                    || ts.eat_phrase(&["permanents", "and", "players"])
                {
                    return Ok(ValueExpr::Add(
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::Player(PlayerRef::EachPlayer)),
                            kind: kind.clone(),
                        }),
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::All(Box::new(ObjectFilter {
                                any_permanent: true,
                                ..Default::default()
                            }))),
                            kind,
                        }),
                    ));
                }
                if ts.eat_word("players") || ts.eat_phrase(&["all", "players"]) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::Player(PlayerRef::EachPlayer)),
                        kind,
                    });
                }
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::All(Box::new(flt))),
                        kind,
                    });
                }
            }
            ts.restore(kcp);
        }
        // `the number of spells <player> [have/has] cast [from anywhere other than your/their hand] this turn [from anywhere other than your/their hand]`
        {
            let scp = ts.checkpoint();
            if ts.eat_word("spells") {
                let player = eat_turn_event_actor(ts);
                let outside_hand_filter = |p: Option<PlayerRef>| {
                    let ctrl = match p {
                        Some(PlayerRef::You) => Some(ControllerRelation::You),
                        Some(PlayerRef::ThatPlayer) => Some(ControllerRelation::ThatPlayer),
                        Some(PlayerRef::AnyOpponent | PlayerRef::EachOpponent) => {
                            Some(ControllerRelation::Opponent)
                        }
                        _ => None,
                    };
                    ValueExpr::Count(Box::new(ObjectFilter {
                        any_spell: true,
                        controller: ctrl,
                        predicates: vec![
                            FilterPredicate::FromOutsideHand,
                            FilterPredicate::AffectedByPriorAction(PriorActionKind::CastThisWay),
                        ],
                        ..Default::default()
                    }))
                };
                if ts.eat_phrase(&["cast", "this", "turn"]) {
                    let oh_cp = ts.checkpoint();
                    if ts.eat_phrase(&["from", "anywhere", "other", "than"])
                        && ts.eat_any_word(&["your", "their"])
                        && ts.eat_any_word(&["hand", "hands"])
                    {
                        return Ok(outside_hand_filter(player));
                    }
                    ts.restore(oh_cp);
                    return Ok(turn_event(TurnEventKind::SpellCast, player));
                }
                if ts.eat_word("cast")
                    && ts.eat_phrase(&["from", "anywhere", "other", "than"])
                    && ts.eat_any_word(&["your", "their"])
                    && ts.eat_any_word(&["hand", "hands"])
                    && ts.eat_phrase(&["this", "turn"])
                {
                    return Ok(outside_hand_filter(player));
                }
            }
            ts.restore(scp);
        }
        // `the number of counters on <subj>` / `the number of counters it had on it`
        {
            let bcp = ts.checkpoint();
            if ts.eat_any_word(&["counters", "counter"]) {
                if ts.eat_phrase(&["it", "had", "on", "it"]) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                        kind: CounterKind::Any,
                    });
                }
                if ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(subject),
                        kind: CounterKind::Any,
                    });
                }
            }
            ts.restore(bcp);
        }
        if ts.eat_phrase(&["colors", "of", "mana", "spent", "to", "cast"])
            && (ts.eat_tilde() || ts.eat_word("it"))
        {
            return Ok(ValueExpr::ColorsOfManaSpent);
        }
        if ts.eat_phrase(&["creatures", "that", "convoked"]) && ts.eat_tilde() {
            return Ok(ValueExpr::ConvokedCount);
        }
        if ts.eat_phrase(&["attractions", "you've", "visited", "this", "turn"]) {
            return Ok(ValueExpr::VisitedAttractionsThisTurn);
        }
        if ts.eat_phrase(&["opponents", "you", "have"]) {
            return Ok(ValueExpr::OpponentsCount);
        }
        {
            let pcp = ts.checkpoint();
            let opp_only =
                if ts.eat_any_phrase(&[&["your", "opponents", "who"], &["opponents", "who"]]) {
                    Some(true)
                } else if ts.eat_phrase(&["players", "who"]) {
                    Some(false)
                } else {
                    None
                };
            if let Some(opponents_only) = opp_only
                && let Ok(cond) = try_parse(ts, parse_player_who_condition)
            {
                return Ok(ValueExpr::CountPlayersWithCondition {
                    opponents_only,
                    condition: Box::new(cond),
                });
            }
            ts.restore(pcp);
        }
        // `the number of [your] opponents/players that were dealt [combat] damage this turn`
        // `the number of [your] opponents with <N> or more cards in hand`
        {
            let dcp = ts.checkpoint();
            let _ = ts.eat_word("your");
            let opp_only = if ts.eat_word("opponents") {
                Some(true)
            } else if ts.eat_word("players") {
                Some(false)
            } else {
                None
            };
            if let Some(opponents_only) = opp_only {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["that", "were", "dealt"]) {
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "this", "turn"]) {
                        return Ok(ValueExpr::CountPlayersWithCondition {
                            opponents_only,
                            condition: Box::new(ConditionExpr::PlayerCheck {
                                player: PlayerRef::ThatPlayer,
                                kind: PlayerConditionKind::DealtDamageThisTurn { combat_only },
                            }),
                        });
                    }
                }
                ts.restore(bcp);
                if ts.eat_word("with")
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more", "cards", "in", "hand"])
                {
                    return Ok(ValueExpr::CountPlayersWithCondition {
                        opponents_only,
                        condition: Box::new(ConditionExpr::Compare {
                            lhs: Box::new(player_stat(
                                PlayerRef::ThatPlayer,
                                PlayerStatKind::CardsInHand,
                            )),
                            op: CompareOp::Ge,
                            rhs: Box::new(ValueExpr::Const(n)),
                        }),
                    });
                }
                ts.restore(bcp);
                let _ = ts.eat_phrase(&["in", "the", "game"]);
                if !ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "who"
                            | "whose"
                            | "that"
                            | "with"
                            | "without"
                            | "dealt"
                            | "being"
                            | "you"
                            | "you're"
                            | "attacking"
                            | "named"
                            | "in"
                            | "other"
                            | "controls"
                            | "control"
                            | "controlling"
                            | "has"
                            | "have"
                            | "eliminated"
                            | "remaining"
                            | "still"
                    )
                }) {
                    return Ok(if opponents_only {
                        ValueExpr::OpponentsCount
                    } else {
                        ValueExpr::Add(
                            Box::new(ValueExpr::OpponentsCount),
                            Box::new(ValueExpr::Const(1)),
                        )
                    });
                }
            }
            ts.restore(dcp);
        }
        if ts.eat_phrase(&["cards", "in", "your", "hand"]) {
            return Ok(player_stat(PlayerRef::You, PlayerStatKind::CardsInHand));
        }
        {
            let hcp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "in", "the", "hand", "of"])
                && let Ok(player) = try_parse(ts, parse_player_ref)
            {
                return Ok(player_stat(player, PlayerStatKind::CardsInHand));
            }
            ts.restore(hcp);
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_word("cards") {
                if ts.eat_phrase(&["drawn", "this", "way"]) {
                    return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
                }
                if let Some(player) = eat_turn_event_actor(ts) {
                    if ts.eat_phrase(&["drawn", "this", "turn"]) {
                        return Ok(turn_event(TurnEventKind::CardDrawn, Some(player)));
                    }
                    if ts.eat_phrase(&["discarded", "this", "turn"]) {
                        return Ok(turn_event(TurnEventKind::CardDiscarded, Some(player)));
                    }
                }
            }
            ts.restore(dcp);
        }
        if ts.eat_phrase(&["cards", "looked", "at", "while", "scrying", "this", "way"]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::LookedAtScryingThisWay,
            ));
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["basic", "land", "types"])
                && let Some(player) = eat_domain_lands_player(ts)
            {
                return Ok(ValueExpr::DomainCount(player));
            }
            ts.restore(dcp);
        }
        if ts.eat_any_phrase(&[
            &["card", "types", "among", "cards", "in"],
            &["permanent", "types", "among", "cards", "in"],
        ]) {
            let zone = parse_zone_ref(ts)?;
            return Ok(ValueExpr::DistinctCardTypes(zone));
        }
        {
            let ctcp = ts.checkpoint();
            let _ = ts.eat_word("different");
            if ts.eat_phrase(&["card", "types", "among"]) {
                if ts.eat_word("them") {
                    return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(ObjectFilter {
                        any_card: true,
                        predicates: vec![FilterPredicate::AmongPriorCards],
                        ..Default::default()
                    })));
                }
                let had_those = ts.eat_any_word(&["those", "these"]);
                if !had_those {
                    let _ = ts.eat_word("the");
                }
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    if had_those {
                        flt.predicates.push(FilterPredicate::AmongPriorCards);
                    }
                    eat_counted_filter_tails(ts, &mut flt);
                    return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(flt)));
                }
            }
            ts.restore(ctcp);
        }
        {
            let ctcp = ts.checkpoint();
            if ts.eat_phrase(&["card", "types"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_word(&["has", "have"])
            {
                return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(flt)));
            }
            ts.restore(ctcp);
        }
        // `the number of <kind> counters on <subj>` / `the number of <kind> counters <player> have/has` / `removed this way`
        {
            let ccp = ts.checkpoint();
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
            {
                if ts.eat_phrase(&["removed", "this", "way"]) {
                    return Ok(ValueExpr::PriorActionCount(
                        PriorActionKind::CountersRemovedThisWay,
                    ));
                }
                if ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(subject),
                        kind,
                    });
                }
                if let Ok(player) = try_parse(ts, parse_player_ref)
                    && ts.eat_any_word(&["have", "has"])
                {
                    return Ok(ValueExpr::PlayerCounterCount { player, kind });
                }
            }
            ts.restore(ccp);
        }
        let fcp = ts.checkpoint();
        let foretold = ts.eat_word("foretold");
        let mut flt = match parse_object_filter(ts) {
            Ok(f) => f,
            Err(e) => {
                ts.restore(fcp);
                return Err(e);
            }
        };
        if foretold {
            flt.required_keywords.push(KeywordKind::Foretell);
            flt.flags = flt.flags.union(FilterFlags::FACE_DOWN);
        }
        eat_counted_filter_tails(ts, &mut flt);
        // Optional trailing `at that time` / `as you cast ~` / `as this ability resolves`
        let _ = ts.eat_any_phrase(&[
            &["at", "that", "time"],
            &["as", "this", "ability", "resolves"],
        ]) || (ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde());
        return Ok(ValueExpr::Count(Box::new(flt)));
    }

    // `the [tapped/sacrificed/exiled/...] <noun>'s <power|toughness|mana value>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["the", "that"]) {
            let anaph = if ts.eat_word("sacrificed") {
                AnaphoraRef::SacrificedObject
            } else if ts.eat_word("exiled") {
                AnaphoraRef::ExiledObject
            } else if ts.eat_word("destroyed") {
                AnaphoraRef::DestroyedObject
            } else if ts.eat_word("discarded") {
                AnaphoraRef::DiscardedObject
            } else if ts.eat_word("revealed") {
                AnaphoraRef::RevealedCard
            } else {
                let _ = ts.eat_any_word(&[
                    "tapped",
                    "attacking",
                    "blocking",
                    "blocked",
                    "unblocked",
                    "chosen",
                ]);
                AnaphoraRef::ThatObject
            };
            let _ = ts.eat_any_word(&["creature", "nonland", "instant", "sorcery"]);
            if let Some(noun) = ts.peek_word()
                && noun.ends_with("'s")
            {
                ts.next_word();
                if let Some(stat) = parse_stat_word(ts) {
                    return Ok(obj_stat(SubjectRef::Anaphora(anaph), stat));
                }
            }
        }
        ts.restore(cp);
    }

    // `its/their base power` / `its/their base toughness`
    const BASE_STAT_TABLE: &[(&[&str], StatKind)] = &[
        (&["its", "base", "power"], StatKind::Power),
        (&["their", "base", "power"], StatKind::Power),
        (&["its", "base", "toughness"], StatKind::Toughness),
        (&["their", "base", "toughness"], StatKind::Toughness),
    ];
    if let Some(stat) = eat_table(ts, BASE_STAT_TABLE) {
        return Ok(obj_stat(SubjectRef::Anaphora(AnaphoraRef::It), stat));
    }

    // `~'s power` / `~'s toughness` / `~'s loyalty` / `that creature's power` / `that creature's toughness`
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde() {
            let _ = ts.eat_word("'s");
            let self_stat = if ts.eat_word("power") {
                Some(obj_stat(SubjectRef::SelfObject, StatKind::Power))
            } else if ts.eat_word("toughness") {
                Some(obj_stat(SubjectRef::SelfObject, StatKind::Toughness))
            } else if ts.eat_word("loyalty") {
                Some(ValueExpr::CounterCount {
                    subject: Box::new(SubjectRef::SelfObject),
                    kind: CounterKind::Loyalty,
                })
            } else {
                None
            };
            if let Some(val) = self_stat {
                let tcp = ts.checkpoint();
                if !ts.eat_phrase(&["as", "this", "ability", "resolves"])
                    && !(ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde())
                {
                    ts.restore(tcp);
                }
                return Ok(val);
            }
        }
        ts.restore(cp);
    }
    const ANAPHORA_STAT_TABLE: &[(&[&str], AnaphoraRef, StatKind)] = &[
        (
            &["equipped", "creature's", "power"],
            AnaphoraRef::EquippedCreature,
            StatKind::Power,
        ),
        (
            &["enchanted", "creature's", "power"],
            AnaphoraRef::EnchantedCreature,
            StatKind::Power,
        ),
        (
            &["equipped", "creature's", "toughness"],
            AnaphoraRef::EquippedCreature,
            StatKind::Toughness,
        ),
        (
            &["enchanted", "creature's", "toughness"],
            AnaphoraRef::EnchantedCreature,
            StatKind::Toughness,
        ),
        (
            &["equipped", "creature's", "mana", "value"],
            AnaphoraRef::EquippedCreature,
            StatKind::ManaValue,
        ),
        (
            &["enchanted", "creature's", "mana", "value"],
            AnaphoraRef::EnchantedCreature,
            StatKind::ManaValue,
        ),
        (
            &["enchanted", "permanent's", "mana", "value"],
            AnaphoraRef::EnchantedPermanent,
            StatKind::ManaValue,
        ),
        (
            &["that", "creature's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "creature", "card's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "permanent's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "spell's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "card's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "creature's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "creature", "card's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "permanent's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "spell's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "card's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "nonland", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "creature", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "spell's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "creature's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "permanent's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "enchantment's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "artifact's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "planeswalker's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "saga's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
    ];
    for &(phrase, anaph, stat) in ANAPHORA_STAT_TABLE {
        if ts.eat_phrase(phrase) {
            return Ok(obj_stat(SubjectRef::Anaphora(anaph), stat));
        }
    }
    // `target [nonland] <noun>'s mana value/power/toughness`
    {
        let tcp = ts.checkpoint();
        if ts.eat_word("target") {
            let nonland = ts.eat_word("nonland");
            let mut flt_opt = if ts.eat_word("permanent's") {
                Some(ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                })
            } else if ts.eat_word("creature's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::CREATURE,
                    ..Default::default()
                })
            } else if ts.eat_word("spell's") {
                Some(ObjectFilter {
                    any_spell: true,
                    ..Default::default()
                })
            } else if ts.eat_word("artifact's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::ARTIFACT,
                    ..Default::default()
                })
            } else if ts.eat_word("enchantment's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::ENCHANTMENT,
                    ..Default::default()
                })
            } else if ts.eat_word("card's") {
                Some(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                })
            } else {
                None
            };
            if let Some(ref mut flt) = flt_opt
                && let Some(stat) = parse_stat_word(ts)
            {
                if nonland {
                    flt.forbidden_types = CardTypeMask::LAND;
                }
                return Ok(obj_stat(
                    SubjectRef::TargetObject {
                        filter: Box::new(flt.clone()),
                        count: TargetCount::Exact(1),
                        another: false,
                    },
                    stat,
                ));
            }
        }
        ts.restore(tcp);
    }

    // `its mana value` / `its power` / `its toughness` / `its loyalty` / `his/her power/toughness`
    if ts.eat_phrase(&["its", "loyalty"]) {
        return Ok(ValueExpr::CounterCount {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
            kind: CounterKind::Loyalty,
        });
    }
    const PRONOUN_STAT_TABLE: &[(&[&str], StatKind)] = &[
        (&["its", "mana", "value"], StatKind::ManaValue),
        (&["its", "power"], StatKind::Power),
        (&["his", "power"], StatKind::Power),
        (&["her", "power"], StatKind::Power),
        (&["its", "toughness"], StatKind::Toughness),
        (&["his", "toughness"], StatKind::Toughness),
        (&["her", "toughness"], StatKind::Toughness),
        (&["their", "toughness"], StatKind::Toughness),
        (&["their", "power"], StatKind::Power),
    ];
    if let Some(stat) = eat_table(ts, PRONOUN_STAT_TABLE) {
        return Ok(obj_stat(SubjectRef::Anaphora(AnaphoraRef::It), stat));
    }
    if ts.eat_phrase(&["that", "mana", "value"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatObject),
            StatKind::ManaValue,
        ));
    }
    if ts.eat_phrase(&["that", "power"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Power,
        ));
    }
    if ts.eat_phrase(&["that", "toughness"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Toughness,
        ));
    }

    if ts.eat_phrase(&["the", "life", "lost", "this", "way"]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::LifeLostThisWay,
        ));
    }
    if ts.eat_phrase(&["the", "life", "gained", "this", "way"]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::LifeGainedThisWay,
        ));
    }
    if ts.eat_phrase(&["the", "difference"])
        && !ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("between"))
    {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DifferenceThisWay,
        ));
    }
    if ts.eat_any_phrase(&[
        &["the", "total", "of", "those", "results"],
        &["the", "result"],
        &["that", "result"],
        &["the", "other", "result"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::DieRollResult));
    }
    if ts.eat_any_phrase(&[
        &["the", "last", "chosen", "number"],
        &["the", "chosen", "number"],
    ]) || (!ts.peek_phrase(&["that", "number", "of"]) && ts.eat_phrase(&["that", "number"]))
    {
        return Ok(ValueExpr::Var(VarName::X));
    }
    if ts.eat_phrase(&["their", "total", "power"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::Them),
            StatKind::Power,
        ));
    }
    if ts.eat_phrase(&["their", "total", "toughness"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::Them),
            StatKind::Toughness,
        ));
    }
    if ts.eat_phrase(&["their", "total", "mana", "value"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::Them),
            StatKind::ManaValue,
        ));
    }
    // `that many` / `that much`
    if ts.eat_any_phrase(&[&["that", "many"], &["that", "much"]]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
    }

    // `X`
    if ts.eat_word("x") {
        return Ok(ValueExpr::Var(VarName::X));
    }

    // Constant integer or number word (with optional `plus <val>`)
    if let Some(n) = ts.next_number(false) {
        let pcp = ts.checkpoint();
        if ts.eat_word("plus")
            && let Ok(rhs) = try_parse(ts, parse_value_expr)
        {
            return Ok(ValueExpr::Add(Box::new(ValueExpr::Const(n)), Box::new(rhs)));
        }
        ts.restore(pcp);
        return Ok(ValueExpr::Const(n));
    }

    Err(ts.err("expected numeric value expression"))
}
