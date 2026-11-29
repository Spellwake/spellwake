//! Strictly-typed [`SubjectRef`] and anaphora parser for `v2`.

use crate::ast::{CardTypeMask, ControllerRelation};
use crate::v2::filter::{eat_phrase_groups, parse_object_filter, parse_player_ref, parse_zone_ref};
use crate::v2::ir::{
    AnaphoraRef, CountSpec, FilterFlags, FilterPredicate, ObjectFilter, PlayerRef, PriorActionKind,
    SubjectRef, TargetCount, ValueExpr,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};

/// Parse shared player-relative clauses (`who controls ...`, `[who was/were] dealt [combat] damage ...`)
/// for both targeted and untargeted player subjects.
fn try_parse_player_relative_subject(ts: &mut TokenStream<'_>, p: PlayerRef) -> Option<SubjectRef> {
    // `<player> who controls (the most|the fewest|<N> or more|a/an) <flt>`
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["who", "controls"]) || ts.eat_phrase(&["who", "control"]) {
            if ts.eat_phrase(&["the", "most"]) || ts.eat_word("most") {
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Some(SubjectRef::PlayerWhoControls {
                        player: PlayerRef::MostObjectsPlayer,
                        filter: Box::new(flt),
                        min_count: 0,
                    });
                }
            } else if ts.eat_phrase(&["the", "fewest"]) || ts.eat_word("fewest") {
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Some(SubjectRef::PlayerWhoControls {
                        player: PlayerRef::MostObjectsPlayer,
                        filter: Box::new(flt),
                        min_count: u16::MAX,
                    });
                }
            } else {
                let min_count = ts
                    .next_number(false)
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(1);
                let _ = ts.eat_phrase(&["or", "more"]);
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Some(SubjectRef::PlayerWhoControls {
                        player: p,
                        filter: Box::new(flt),
                        min_count,
                    });
                }
            }
        }
        ts.restore(wcp);
    }
    // `<player> [who was|who were] dealt combat damage [this turn|this game] by (~|<flt>) [this turn|this game]`
    {
        let dcp = ts.checkpoint();
        let _ = ts.eat_any_phrase(&[&["who", "was"], &["who", "were"]]);
        if ts.eat_phrase(&["dealt", "combat", "damage", "this", "game", "by"])
            && let Ok(src) = try_parse(ts, parse_object_filter)
        {
            return Some(SubjectRef::PlayersDealtCombatDamageBy {
                player: p,
                source: Box::new(src),
                this_game: true,
            });
        }
        ts.restore(dcp);
        let _ = ts.eat_any_phrase(&[&["who", "was"], &["who", "were"]]);
        if ts.eat_phrase(&["dealt", "combat", "damage", "this", "turn", "by"])
            && let Ok(src) = try_parse(ts, parse_object_filter)
        {
            return Some(SubjectRef::PlayersDealtCombatDamageBy {
                player: p,
                source: Box::new(src),
                this_game: false,
            });
        }
        ts.restore(dcp);
        let _ = ts.eat_any_phrase(&[&["who", "was"], &["who", "were"]]);
        if ts.eat_phrase(&["dealt", "combat", "damage", "by"]) {
            let src_opt = if ts.eat_tilde() {
                Some(ObjectFilter {
                    predicates: vec![FilterPredicate::NamedSelf],
                    ..Default::default()
                })
            } else {
                try_parse(ts, parse_object_filter).ok()
            };
            if let Some(src) = src_opt {
                let this_game = if ts.eat_phrase(&["this", "game"]) {
                    Some(true)
                } else if ts.eat_phrase(&["this", "turn"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(this_game) = this_game {
                    return Some(SubjectRef::PlayersDealtCombatDamageBy {
                        player: p,
                        source: Box::new(src),
                        this_game,
                    });
                }
            }
        }
        ts.restore(dcp);
    }
    if ts.eat_phrase(&["dealt", "damage", "this", "way"])
        || ts.eat_phrase(&["dealt", "combat", "damage", "this", "way"])
    {
        return Some(SubjectRef::PlayersDealtCombatDamageBy {
            player: p,
            source: Box::new(ObjectFilter::default()),
            this_game: false,
        });
    }
    None
}

fn parse_target_player_tail(
    ts: &mut TokenStream<'_>,
    opponent_only: bool,
    count: TargetCount,
    another: bool,
) -> SubjectRef {
    let target_player = || SubjectRef::TargetPlayer {
        opponent_only,
        count,
    };
    if count == TargetCount::Exact(1) {
        let p = if opponent_only {
            PlayerRef::TargetOpponent
        } else {
            PlayerRef::TargetPlayer
        };
        if let Some(rel) = try_parse_player_relative_subject(ts, p) {
            return rel;
        }
    }
    // Oxford list: `target opponent/player, <flt1>, or <flt2>`
    {
        let ocp = ts.checkpoint();
        if ts.eat_comma()
            && let Ok(flt1) = try_parse(ts, super::parse_object_filter_branch)
            && ts.eat_comma()
            && ts.eat_any_word(&["or", "and/or"])
            && let Ok(flt2) = try_parse(ts, parse_object_filter)
        {
            return SubjectRef::Compound(vec![
                target_player(),
                SubjectRef::TargetObject {
                    filter: Box::new(flt1),
                    count,
                    another,
                },
                SubjectRef::TargetObject {
                    filter: Box::new(flt2),
                    count,
                    another,
                },
            ]);
        }
        ts.restore(ocp);
    }
    let extra_type = if ts.eat_any_phrase(&[&["or", "planeswalker"], &["or", "planeswalkers"]]) {
        Some(CardTypeMask::PLANESWALKER)
    } else if ts.eat_any_phrase(&[&["or", "battle"], &["or", "battles"]]) {
        Some(CardTypeMask::BATTLE)
    } else {
        None
    };
    let base_target = if let Some(any_types) = extra_type {
        SubjectRef::Compound(vec![
            target_player(),
            SubjectRef::TargetObject {
                filter: Box::new(ObjectFilter {
                    any_types,
                    ..Default::default()
                }),
                count,
                another,
            },
        ])
    } else {
        target_player()
    };
    let ccp = ts.checkpoint();
    if ts.eat_word("and")
        && let Ok(other) = try_parse(ts, parse_trailing_target_conjunct)
    {
        return SubjectRef::Compound(vec![base_target, other]);
    }
    ts.restore(ccp);
    base_target
}

/// Strictly-typed [`SubjectRef`] parser (handles `~`, `any target`, `target ...`, `up to N target ...`,
/// `another target ...`, `all ...`, `each ...`, anaphoric references, and players).
pub fn parse_subject_ref(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    if ts.eat_tilde() {
        let cp = ts.checkpoint();
        if ts.eat_word("and") {
            if let Ok(other) = try_parse(ts, parse_trailing_target_conjunct) {
                return Ok(SubjectRef::Compound(vec![SubjectRef::SelfObject, other]));
            }
            {
                let ccp = ts.checkpoint();
                let up_to = ts.eat_phrase(&["up", "to"]);
                if let Some(n) = ts.next_number(false)
                    && n >= 1
                    && let Ok(other_flt) = try_parse(ts, parse_object_filter)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::SelfObject,
                        SubjectRef::Counted {
                            filter: Box::new(other_flt),
                            count: CountSpec {
                                count: ValueExpr::Const(n),
                                up_to,
                                any_number: false,
                            },
                        },
                    ]));
                }
                ts.restore(ccp);
            }
            if let Ok(other_flt) = try_parse(ts, parse_object_filter)
                && is_safe_compound_follow(ts)
            {
                return Ok(SubjectRef::Compound(vec![
                    SubjectRef::SelfObject,
                    SubjectRef::Group(Box::new(other_flt)),
                ]));
            }
        }
        ts.restore(cp);
        if ts.eat_word("or")
            && let Ok(other) = try_parse(ts, parse_trailing_target_conjunct)
            && is_safe_compound_follow(ts)
        {
            return Ok(SubjectRef::Compound(vec![SubjectRef::SelfObject, other]));
        }
        ts.restore(cp);
        return Ok(SubjectRef::SelfObject);
    }
    if ts.eat_phrase(&["any", "other", "target"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::Exact(1),
            another: true,
        });
    }
    if ts.eat_phrase(&["any", "number", "of", "other", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::AnyNumber,
            another: true,
        });
    }
    if ts.eat_phrase(&["any", "number", "of", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::AnyNumber,
            another: false,
        });
    }
    if ts.eat_any_phrase(&[
        &["one", ",", "two", ",", "or", "three", "targets"],
        &["up", "to", "three", "targets"],
    ]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::UpTo(3),
            another: false,
        });
    }
    if ts.eat_phrase(&["up", "to", "three", "other", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::UpTo(3),
            another: true,
        });
    }
    if ts.eat_any_phrase(&[
        &["one", "or", "two", "targets"],
        &["up", "to", "two", "targets"],
    ]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::UpTo(2),
            another: false,
        });
    }
    if ts.eat_any_phrase(&[
        &["one", "or", "two", "other", "targets"],
        &["up", "to", "two", "other", "targets"],
    ]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::UpTo(2),
            another: true,
        });
    }
    {
        let t_cp = ts.checkpoint();
        if ts.eat_phrase(&["up", "to"])
            && let Some(n) = ts.next_number(false)
            && n >= 1
            && let Ok(cnt) = u16::try_from(n)
        {
            let other = ts.eat_word("other");
            let is_bare_any_target = ts.eat_word("targets")
                || (cnt == 1
                    && ts.eat_word("target")
                    && (ts.is_eof()
                        || matches!(
                            ts.peek().map(|t| &t.kind),
                            Some(
                                TokenKind::Period
                                    | TokenKind::Comma
                                    | TokenKind::Semicolon
                                    | TokenKind::Quoted(_)
                            )
                        )
                        || ts.peek_word().is_some_and(|w| {
                            w.eq_ignore_ascii_case("and")
                                || w.eq_ignore_ascii_case("or")
                                || w.eq_ignore_ascii_case("for")
                                || w.eq_ignore_ascii_case("where")
                                || w.eq_ignore_ascii_case("if")
                                || w.eq_ignore_ascii_case("unless")
                                || w.eq_ignore_ascii_case("until")
                                || w.eq_ignore_ascii_case("equal")
                                || w.eq_ignore_ascii_case("instead")
                        })));
            if is_bare_any_target {
                return Ok(SubjectRef::AnyTargetCounted {
                    count: TargetCount::UpTo(cnt),
                    another: other,
                });
            }
        }
        ts.restore(t_cp);
        if ts.eat_phrase(&["one", ","])
            && ts.eat_phrase(&["two", ","])
            && ts.eat_phrase(&["or", "three", "targets"])
        {
            return Ok(SubjectRef::AnyTargetCounted {
                count: TargetCount::UpTo(3),
                another: false,
            });
        }
        ts.restore(t_cp);
        if ts.eat_word("one")
            && ts.eat_comma()
            && ts.eat_word("two")
            && ts.eat_comma()
            && ts.eat_phrase(&["or", "three", "targets"])
        {
            return Ok(SubjectRef::AnyTargetCounted {
                count: TargetCount::UpTo(3),
                another: false,
            });
        }
        ts.restore(t_cp);
        if ts.eat_phrase(&["up", "to", "x", "other", "targets"]) {
            return Ok(SubjectRef::AnyTargetCounted {
                count: TargetCount::UpToX,
                another: true,
            });
        }
        if ts.eat_phrase(&["up", "to", "x", "targets"]) {
            return Ok(SubjectRef::AnyTargetCounted {
                count: TargetCount::UpToX,
                another: false,
            });
        }
        if ts.eat_phrase(&["x", "other", "targets"]) {
            return Ok(SubjectRef::AnyTargetCounted {
                count: TargetCount::VariableX,
                another: true,
            });
        }
        if ts.eat_phrase(&["x", "targets"]) {
            return Ok(SubjectRef::AnyTargetCounted {
                count: TargetCount::VariableX,
                another: false,
            });
        }
        if let Some(n) = ts.next_number(false)
            && n >= 2
            && let Ok(cnt) = u16::try_from(n)
        {
            let other = ts.eat_word("other");
            if ts.eat_word("targets") {
                return Ok(SubjectRef::AnyTargetCounted {
                    count: TargetCount::Exact(cnt),
                    another: other,
                });
            }
        }
        ts.restore(t_cp);
    }
    if ts.eat_phrase(&["any", "target"]) {
        // `any target that isn't a <subtype | commander>`
        let ex_cp = ts.checkpoint();
        if ts.eat_phrase(&["that", "isn't"]) && ts.eat_any_word(&["a", "an"]) {
            let ex_flt = if ts.eat_word("commander") {
                Some(ObjectFilter {
                    flags: FilterFlags::NOT_COMMANDER,
                    ..Default::default()
                })
            } else {
                super::try_eat_subtype(ts).map(|sub| ObjectFilter {
                    forbidden_subtypes: vec![sub],
                    ..Default::default()
                })
            };
            if let Some(flt) = ex_flt {
                return Ok(SubjectRef::Compound(vec![
                    SubjectRef::TargetPlayer {
                        opponent_only: false,
                        count: TargetCount::Exact(1),
                    },
                    SubjectRef::TargetObject {
                        filter: Box::new(flt),
                        count: TargetCount::Exact(1),
                        another: false,
                    },
                ]));
            }
        }
        ts.restore(ex_cp);
        // `any target other than <object_subj>` (e.g. `any target other than that permanent`)
        if ts.eat_phrase(&["other", "than"])
            && let Ok(excl_subj) = try_parse(ts, parse_subject_ref)
            && !matches!(excl_subj, SubjectRef::Player(_))
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::TargetPlayer {
                    opponent_only: false,
                    count: TargetCount::Exact(1),
                },
                SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::Exclude(Box::new(excl_subj))],
                        ..Default::default()
                    }),
                    count: TargetCount::Exact(1),
                    another: false,
                },
            ]));
        }
        ts.restore(ex_cp);
        return Ok(SubjectRef::AnyTarget);
    }
    if ts.eat_phrase(&["both", "creatures"]) {
        return Ok(SubjectRef::BothPairedCreatures);
    }
    // `equipped creature` / `enchanted creature` / `enchanted permanent`
    if ts.eat_phrase(&["equipped", "creature"]) {
        let ecp = ts.checkpoint();
        if ts.eat_word("or")
            && ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("a")
                    || w.eq_ignore_ascii_case("an")
                    || w.eq_ignore_ascii_case("another")
            })
            && let Ok(extra) = try_parse(ts, parse_object_filter)
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Anaphora(AnaphoraRef::EquippedCreature),
                SubjectRef::Group(Box::new(extra)),
            ]));
        }
        ts.restore(ecp);
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature));
    }
    if ts.eat_phrase(&["enchanted", "creature"]) {
        let ecp = ts.checkpoint();
        if ts.eat_word("and")
            && ts.eat_word("other")
            && let Ok(extra) = try_parse(ts, parse_object_filter)
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature),
                SubjectRef::Group(Box::new(extra)),
            ]));
        }
        ts.restore(ecp);
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature));
    }
    if ts.eat_phrase(&["enchanted", "permanent"]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EnchantedPermanent));
    }

    // Targeted objects & targeted players (`up to two target ...`, `another target ...`, `any number of target ...`, `target ...`)
    {
        let cp = ts.checkpoint();
        let mut another = false;
        let count_opt = if ts.eat_phrase(&["up", "to"]) {
            if ts.eat_any_phrase(&[&["x"], &["that", "many"]]) {
                Some(TargetCount::UpToX)
            } else {
                ts.next_number(false)
                    .and_then(|n| u16::try_from(n).ok())
                    .map(TargetCount::UpTo)
            }
        } else if ts.eat_phrase(&["one", "or", "two"]) {
            Some(TargetCount::UpTo(2))
        } else if ts.eat_any_phrase(&[&["one", "or", "more"], &["any", "number", "of"]]) {
            Some(TargetCount::AnyNumber)
        } else if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("one"))
            && matches!(ts.peek_n(1).map(|t| &t.kind), Some(TokenKind::Comma))
            && matches!(ts.peek_n(2).map(|t| &t.kind), Some(TokenKind::Word(w)) if w.eq_ignore_ascii_case("two"))
            && matches!(ts.peek_n(3).map(|t| &t.kind), Some(TokenKind::Comma))
            && matches!(ts.peek_n(4).map(|t| &t.kind), Some(TokenKind::Word(w)) if w.eq_ignore_ascii_case("or"))
            && matches!(ts.peek_n(5).map(|t| &t.kind), Some(TokenKind::Word(w)) if w.eq_ignore_ascii_case("three"))
        {
            for _ in 0..6 {
                ts.next_tok();
            }
            Some(TargetCount::UpTo(3))
        } else if ts.eat_word("another") {
            another = true;
            Some(TargetCount::Exact(1))
        } else if ts.eat_word("x") {
            Some(TargetCount::VariableX)
        } else if let Some(n) = ts.next_number(false) {
            u16::try_from(n).ok().map(TargetCount::Exact)
        } else {
            None
        };

        if ts.eat_word("other") {
            another = true;
        }
        if ts.eat_word("target") {
            let count = count_opt.unwrap_or(TargetCount::Exact(1));
            if ts.eat_any_word(&["opponent", "opponents"]) {
                return Ok(parse_target_player_tail(ts, true, count, another));
            }
            if ts.eat_any_word(&["player", "players"]) {
                return Ok(parse_target_player_tail(ts, false, count, another));
            }
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                if another {
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                }
                if ts.eat_phrase(&["chosen", "at", "random"]) {
                    flt.flags = flt.flags.union(FilterFlags::AT_RANDOM);
                }
                // Support `, player, or planeswalker`
                {
                    let pp_cp = ts.checkpoint();
                    if ts.eat_comma()
                        && ts.eat_word("player")
                        && ts.eat_comma()
                        && ts.eat_phrase(&["or", "planeswalker"])
                    {
                        return Ok(SubjectRef::Compound(vec![
                            SubjectRef::TargetObject {
                                filter: Box::new(flt),
                                count,
                                another,
                            },
                            SubjectRef::TargetPlayer {
                                opponent_only: false,
                                count,
                            },
                            SubjectRef::TargetObject {
                                filter: Box::new(ObjectFilter {
                                    any_types: CardTypeMask::PLANESWALKER,
                                    ..Default::default()
                                }),
                                count,
                                another,
                            },
                        ]));
                    }
                    ts.restore(pp_cp);
                }
                // Support trailing `or player` / `or opponent` / `and/or player(s)`
                let p_cp = ts.checkpoint();
                let _ = ts.eat_comma();
                let trailing_opp = if ts.eat_any_phrase(&[
                    &["or", "player"],
                    &["or", "players"],
                    &["and/or", "player"],
                    &["and/or", "players"],
                ]) {
                    Some(false)
                } else if ts.eat_any_phrase(&[
                    &["or", "opponent"],
                    &["or", "opponents"],
                    &["and/or", "opponent"],
                    &["and/or", "opponents"],
                ]) {
                    Some(true)
                } else {
                    None
                };
                if let Some(opponent_only) = trailing_opp {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::TargetObject {
                            filter: Box::new(flt),
                            count,
                            another,
                        },
                        SubjectRef::TargetPlayer {
                            opponent_only,
                            count,
                        },
                    ]));
                }
                ts.restore(p_cp);
                let first_target = SubjectRef::TargetObject {
                    filter: Box::new(flt),
                    count,
                    another,
                };
                if ts.eat_any_phrase(&[&["or", "suspended", "card"], &["or", "suspended", "cards"]])
                {
                    let mut susp_flt = ObjectFilter {
                        any_card: true,
                        flags: FilterFlags::SUSPENDED,
                        ..Default::default()
                    };
                    super::post_modifiers::parse_filter_post_modifiers(ts, &mut susp_flt)?;
                    return Ok(SubjectRef::Compound(vec![
                        first_target,
                        SubjectRef::TargetObject {
                            filter: Box::new(susp_flt),
                            count,
                            another,
                        },
                    ]));
                }
                // Support `<target1>[, <target2>, ...][,] [and | and/or] [up to <N> | another | <N>] [other] target <fltN>`
                let mut targets = vec![first_target];
                loop {
                    let ccp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_and_or = ts.eat_word("and/or");
                    let had_conj = had_and_or || ts.eat_word("and");
                    if (had_comma || had_conj)
                        && let Ok(other) = try_parse(ts, parse_trailing_target_conjunct)
                    {
                        targets.push(other);
                        continue;
                    }
                    if had_and_or && let Ok(flt2) = try_parse(ts, parse_object_filter) {
                        targets.push(SubjectRef::TargetObject {
                            filter: Box::new(flt2),
                            count,
                            another,
                        });
                        continue;
                    }
                    // `target activated ability, triggered ability, or noncreature spell` (`Louisoix's Sacrifice`, `Tale's End`)
                    {
                        let com_or_cp = ts.checkpoint();
                        if had_comma
                            && !had_conj
                            && ts.eat_word("or")
                            && !ts.peek_word().is_some_and(is_clause_verb_word)
                            && let Ok(flt2) = try_parse(ts, parse_object_filter)
                            && is_safe_compound_follow(ts)
                        {
                            targets.push(SubjectRef::TargetObject {
                                filter: Box::new(flt2),
                                count,
                                another,
                            });
                            continue;
                        }
                        ts.restore(com_or_cp);
                    }
                    // `target Spirit, creature with disturb, or enchantment`
                    if had_comma
                        && !had_conj
                        && let Ok(flt2) = try_parse(ts, parse_object_filter)
                        && ts.eat_comma()
                        && ts.eat_any_word(&["or", "and/or"])
                        && let Ok(flt3) = try_parse(ts, parse_object_filter)
                    {
                        targets.push(SubjectRef::TargetObject {
                            filter: Box::new(flt2),
                            count,
                            another,
                        });
                        targets.push(SubjectRef::TargetObject {
                            filter: Box::new(flt3),
                            count,
                            another,
                        });
                        continue;
                    }
                    ts.restore(ccp);
                    // `target <flt1> or <flt2>`
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or")
                        && !ts.peek_word().is_some_and(is_clause_verb_word)
                        && let Ok(flt2) = try_parse(ts, parse_object_filter)
                        && (is_safe_compound_follow(ts)
                            || ts
                                .peek_word()
                                .is_some_and(|w| w.eq_ignore_ascii_case("except")))
                    {
                        targets.push(SubjectRef::TargetObject {
                            filter: Box::new(flt2),
                            count,
                            another,
                        });
                        continue;
                    }
                    ts.restore(ocp);
                    break;
                }
                if targets.len() > 1 {
                    return Ok(SubjectRef::Compound(targets));
                }
                return Ok(targets.remove(0));
            }
            if another && count == TargetCount::Exact(1) {
                return Ok(SubjectRef::AnyTargetCounted {
                    count: TargetCount::Exact(1),
                    another: true,
                });
            }
        }
        ts.restore(cp);
    }

    // `your commander`, `their hand`, `your hand`, `that player's hand`
    if ts.eat_phrase(&["your", "commander"]) {
        return Ok(SubjectRef::Group(Box::new(ObjectFilter {
            flags: FilterFlags::IS_COMMANDER,
            owner: Some(ControllerRelation::OwnerYou),
            ..Default::default()
        })));
    }
    let hand_owner = if ts.eat_any_phrase(&[&["their", "hand"], &["that", "player's", "hand"]]) {
        Some(PlayerRef::ThatPlayer)
    } else if ts.eat_phrase(&["your", "hand"]) {
        Some(PlayerRef::You)
    } else {
        None
    };
    if let Some(p) = hand_owner {
        let hcp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(other) = try_parse(ts, parse_trailing_target_conjunct)
        {
            return Ok(SubjectRef::Compound(vec![SubjectRef::HandOf(p), other]));
        }
        ts.restore(hcp);
        return Ok(SubjectRef::HandOf(p));
    }
    if ts.eat_phrase(&["target", "opponent's", "hand"]) {
        return Ok(SubjectRef::HandOf(PlayerRef::TargetOpponent));
    }
    if ts.eat_phrase(&["target", "player's", "hand"]) {
        return Ok(SubjectRef::HandOf(PlayerRef::TargetPlayer));
    }

    // `any number of <filter>`, `up to <N> <filter>`, or `<N> <filter>` (untargeted counted objects)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["any", "number", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(SubjectRef::Counted {
                filter: Box::new(flt),
                count: CountSpec {
                    count: ValueExpr::Const(0),
                    up_to: false,
                    any_number: true,
                },
            });
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        let up_to = ts.eat_phrase(&["up", "to"]);
        let cnt = if let Some(n) = ts.next_number(false) {
            Some(ValueExpr::Const(n))
        } else if ts.eat_word("x") {
            Some(ValueExpr::Var(crate::v2::ir::VarName::X))
        } else {
            None
        };
        if let Some(count) = cnt
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(SubjectRef::Counted {
                filter: Box::new(flt),
                count: CountSpec {
                    count,
                    up_to,
                    any_number: false,
                },
            });
        }
        ts.restore(cp);
    }

    // `all <filter>` (with optional guarded `[, all <filter2>, ...] [and] all <filterN>`)
    if ts.eat_word("all") {
        if ts.eat_word("players") {
            return Ok(SubjectRef::Player(PlayerRef::EachPlayer));
        }
        let flt = parse_object_filter(ts)?;
        let acp = ts.checkpoint();
        let mut items = vec![SubjectRef::All(Box::new(flt.clone()))];
        let mut saw_and = false;
        loop {
            let icp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if (had_comma || had_and)
                && ts.eat_word("all")
                && let Ok(next_flt) = try_parse(ts, parse_object_filter)
            {
                items.push(SubjectRef::All(Box::new(next_flt)));
                if had_and {
                    saw_and = true;
                    break;
                }
                continue;
            }
            ts.restore(icp);
            break;
        }
        if saw_and && items.len() >= 2 && is_safe_compound_follow(ts) {
            return Ok(SubjectRef::Compound(items));
        }
        ts.restore(acp);
        return Ok(SubjectRef::All(Box::new(flt)));
    }

    // Strictly-typed `the player [or planeswalker] that creature is attacking` MUST run before
    // `parse_player_ref` so `the player` does not greedily consume the head.
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["the", "player"]) {
            let _ = ts.eat_phrase(&["or", "planeswalker"]);
            if ts.eat_phrase(&["that", "creature", "is", "attacking"])
                || ts.eat_phrase(&["it", "is", "attacking"])
                || ts.eat_phrase(&["it's", "attacking"])
            {
                return Ok(SubjectRef::Player(PlayerRef::DefendingPlayer));
            }
        }
        ts.restore(acp);
    }

    // `each opponent dealt combat damage this game by <flt>` & `<player> who controls ...`
    {
        let cp = ts.checkpoint();
        if let Ok(p) = try_parse(ts, parse_player_ref) {
            if let Some(rel) = try_parse_player_relative_subject(ts, p) {
                return Ok(rel);
            }
            // Support `you and/and/or <flt>`, `you and <target_conjunct>`, `you and <player_ref>`,
            // and `<player> and <flt>` when safely followed
            {
                let ycp = ts.checkpoint();
                if p == PlayerRef::You
                    && ts.eat_word("and")
                    && let Ok(other) = try_parse(ts, parse_trailing_target_conjunct)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![SubjectRef::Player(p), other]));
                }
                ts.restore(ycp);
                if p == PlayerRef::You
                    && (ts.eat_word("and") || ts.eat_word("and/or"))
                    && let Ok(extra) = try_parse(ts, parse_object_filter)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Player(p),
                        SubjectRef::Group(Box::new(extra)),
                    ]));
                }
                ts.restore(ycp);
                if p != PlayerRef::You
                    && ts.eat_word("and")
                    && let Ok(extra) = try_parse(ts, parse_object_filter)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Player(p),
                        SubjectRef::Group(Box::new(extra)),
                    ]));
                }
                ts.restore(ycp);
                if p == PlayerRef::You
                    && ts.eat_word("and")
                    && let Ok(p2) = try_parse(ts, parse_player_ref)
                    && p2 != PlayerRef::You
                    && (is_safe_compound_follow(ts)
                        || ts.peek_word().is_some_and(|w| {
                            matches!(
                                w.to_ascii_lowercase().as_str(),
                                "may"
                                    | "draw"
                                    | "gain"
                                    | "lose"
                                    | "scry"
                                    | "surveil"
                                    | "mill"
                                    | "discard"
                                    | "sacrifice"
                                    | "exile"
                                    | "create"
                                    | "put"
                                    | "reveal"
                                    | "shuffle"
                                    | "search"
                                    | "choose"
                                    | "return"
                            )
                        }))
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Player(p),
                        SubjectRef::Player(p2),
                    ]));
                }
                ts.restore(ycp);
            }
            // Support `<player> and each <flt>` when safely terminated
            {
                let ecp = ts.checkpoint();
                if ts.eat_phrase(&["and", "each"])
                    && let Ok(extra) = try_parse(ts, parse_object_filter)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Player(p),
                        SubjectRef::Each(Box::new(extra)),
                    ]));
                }
                ts.restore(ecp);
            }
            // Support `<player> or a/an/another <object_filter>` (`you or another permanent you control`, `you or permanents you control`)
            let ocp = ts.checkpoint();
            if ts.eat_word("or")
                && ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("a")
                        || w.eq_ignore_ascii_case("an")
                        || w.eq_ignore_ascii_case("another")
                        || w.eq_ignore_ascii_case("permanent")
                        || w.eq_ignore_ascii_case("permanents")
                        || w.eq_ignore_ascii_case("creature")
                        || w.eq_ignore_ascii_case("creatures")
                        || w.eq_ignore_ascii_case("planeswalker")
                        || w.eq_ignore_ascii_case("planeswalkers")
                        || w.eq_ignore_ascii_case("battle")
                        || w.eq_ignore_ascii_case("battles")
                })
                && let Ok(extra) = try_parse(ts, parse_object_filter)
            {
                return Ok(SubjectRef::Compound(vec![
                    SubjectRef::Player(p),
                    SubjectRef::Group(Box::new(extra)),
                ]));
            }
            ts.restore(ocp);
            return Ok(SubjectRef::Player(p));
        }
        ts.restore(cp);
    }

    // `one of them` / `either of them` / `<N> of them` / `<N> of those/the [cards|creatures|permanents|copies|tokens]`
    // and `one of the top <N> cards of <zone>`
    {
        let cp = ts.checkpoint();
        let is_either = ts.eat_word("either");
        let n_opt = if is_either {
            Some(1)
        } else {
            ts.next_number(false)
        };
        if let Some(n) = n_opt {
            if ts.eat_any_phrase(&[
                &["of", "them"],
                &["of", "those", "cards"],
                &["of", "those", "creatures"],
                &["of", "those", "permanents"],
                &["of", "those", "copies"],
                &["of", "those", "tokens"],
                &["of", "the", "copies"],
                &["of", "the", "tokens"],
                &["of", "the", "chosen", "cards"],
                &["of", "the", "chosen", "creatures"],
                &["of", "the", "chosen", "permanents"],
                &["of", "those"],
            ]) {
                return Ok(SubjectRef::OneOfThem(ValueExpr::Const(n)));
            }
            if !is_either
                && ts.eat_phrase(&["of", "the", "top"])
                && ts.next_number(false).is_some()
                && ts.eat_any_word(&["cards", "card"])
                && ts.eat_word("of")
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                return Ok(SubjectRef::Counted {
                    filter: Box::new(ObjectFilter {
                        any_card: true,
                        zones: vec![zref],
                        ..Default::default()
                    }),
                    count: CountSpec {
                        count: ValueExpr::Const(n),
                        up_to: false,
                        any_number: false,
                    },
                });
            }
        }
        ts.restore(cp);
    }

    // `each of <subject>` (`each of up to two target creatures`) OR `each <filter>`
    if ts.eat_phrase(&["each", "of"]) {
        return parse_subject_ref(ts);
    }
    if ts.eat_word("each") {
        let flt = parse_object_filter(ts)?;
        // `each <subtype> and <supertyped_flt>` (e.g. `each Spider and legendary creature you control`)
        {
            let acp = ts.checkpoint();
            if !flt.subtypes.is_empty()
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.required_supertypes.is_empty()
                && flt.controller.is_none()
                && ts.eat_word("and")
                && ts.peek_word().is_some_and(|w| {
                    crate::vocab::lookup_supertype(&w.to_ascii_lowercase()).is_some()
                })
                && let Ok(flt2) = try_parse(ts, parse_object_filter)
                && !flt2.required_supertypes.is_empty()
            {
                let mut branch1 = flt;
                if branch1.controller.is_none() {
                    branch1.controller = flt2.controller;
                }
                if branch1.owner.is_none() {
                    branch1.owner = flt2.owner;
                }
                if branch1.zones.is_empty() {
                    branch1.zones.clone_from(&flt2.zones);
                }
                return Ok(SubjectRef::Each(Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::AnyOf(vec![branch1, flt2])],
                    ..Default::default()
                })));
            }
            ts.restore(acp);
        }
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["and", "each"])
            && let Ok(flt2) = try_parse(ts, parse_object_filter)
            && is_safe_compound_follow(ts)
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Each(Box::new(flt)),
                SubjectRef::Each(Box::new(flt2)),
            ]));
        }
        ts.restore(ecp);
        if ts.eat_phrase(&["and", "each", "player"]) && is_safe_compound_follow(ts) {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Each(Box::new(flt)),
                SubjectRef::Player(PlayerRef::EachPlayer),
            ]));
        }
        ts.restore(ecp);
        return Ok(SubjectRef::Each(Box::new(flt)));
    }

    // Strictly-typed anaphora references (including `that permanent or player`)
    if ts.eat_phrase(&["that", "permanent", "or", "player"]) {
        return Ok(SubjectRef::Compound(vec![
            SubjectRef::Anaphora(AnaphoraRef::ThatPermanent),
            SubjectRef::Player(PlayerRef::AnyPlayer),
        ]));
    }
    if let Some(an) = parse_anaphora(ts) {
        if ts.eat_phrase(&["and/or", "players"]) || ts.eat_phrase(&["or", "players"]) {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Anaphora(an),
                SubjectRef::Player(PlayerRef::EachPlayer),
            ]));
        }
        // Anaphora with trailing restrictive filter modifier (`those creatures with flying`,
        // `the chosen permanents you control`, `the copy they control`, `the chosen creatures that didn't attack this turn`)
        if matches!(
            an,
            AnaphoraRef::ThoseCreatures
                | AnaphoraRef::ThosePermanents
                | AnaphoraRef::ThoseCards
                | AnaphoraRef::TheCopies
                | AnaphoraRef::TheCopy
                | AnaphoraRef::SameTarget
        ) {
            let pcp = ts.checkpoint();
            let before_pos = ts.pos;
            let mut post_flt = match an {
                AnaphoraRef::ThoseCreatures => ObjectFilter {
                    any_types: CardTypeMask::CREATURE,
                    ..Default::default()
                },
                AnaphoraRef::ThoseCards => ObjectFilter {
                    any_card: true,
                    ..Default::default()
                },
                AnaphoraRef::TheCopy => ObjectFilter {
                    any_spell: true,
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::CreatedThisWay,
                    )],
                    ..Default::default()
                },
                AnaphoraRef::SameTarget => ObjectFilter {
                    any_permanent: true,
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::ChosenThisWay,
                    )],
                    ..Default::default()
                },
                _ => ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                },
            };
            if super::post_modifiers::parse_filter_post_modifiers(ts, &mut post_flt).is_ok()
                && ts.pos > before_pos
            {
                if matches!(
                    an,
                    AnaphoraRef::ThoseCreatures
                        | AnaphoraRef::ThosePermanents
                        | AnaphoraRef::ThoseCards
                        | AnaphoraRef::TheCopies
                ) && !post_flt.predicates.iter().any(|p| {
                    matches!(
                        p,
                        FilterPredicate::AffectedByPriorAction(_)
                            | FilterPredicate::AmongPriorCards
                    )
                }) && post_flt.zones.is_empty()
                    && post_flt.controller.is_none()
                {
                    post_flt.predicates.push(FilterPredicate::AmongPriorCards);
                }
                return Ok(SubjectRef::Group(Box::new(post_flt)));
            }
            ts.restore(pcp);
        }
        let acp = ts.checkpoint();
        if ts.eat_word("and") {
            if let Ok(other) = try_parse(ts, parse_trailing_target_conjunct)
                && is_safe_compound_follow(ts)
            {
                return Ok(SubjectRef::Compound(vec![SubjectRef::Anaphora(an), other]));
            }
            ts.restore(acp);
            if ts.eat_word("and")
                && let Ok(other_flt) = try_parse(ts, parse_object_filter)
                && is_safe_compound_follow(ts)
            {
                return Ok(SubjectRef::Compound(vec![
                    SubjectRef::Anaphora(an),
                    SubjectRef::Group(Box::new(other_flt)),
                ]));
            }
        }
        ts.restore(acp);
        return Ok(SubjectRef::Anaphora(an));
    }

    // `a source of your/their choice <relative/post-modifiers>` -> `Counted(1, flt)`
    {
        let scp = ts.checkpoint();
        let chooser = if ts.eat_phrase(&["a", "source", "of", "your", "choice"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["a", "source", "of", "their", "choice"]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(chooser) = chooser
            && ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("that")
                    || w.eq_ignore_ascii_case("with")
                    || w.eq_ignore_ascii_case("of")
            })
        {
            let mut flt = ObjectFilter {
                any_permanent: true,
                predicates: vec![FilterPredicate::OfChosenPlayer(chooser)],
                ..Default::default()
            };
            if let Ok(()) = super::post_modifiers::parse_filter_post_modifiers(ts, &mut flt)
                && flt.predicates.len() > 1
            {
                return Ok(SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: CountSpec {
                        count: ValueExpr::Const(1),
                        up_to: false,
                        any_number: false,
                    },
                });
            }
        }
        ts.restore(scp);
    }

    // Bare object filter group (`creatures you control`, `a Dragon creature card ...`, `a creature or player`,
    // and multi-item `an artifact, a creature, an enchantment, and a planeswalker ...`)
    let flt = parse_object_filter(ts)?;
    if ts.eat_phrase(&["or", "player"]) || ts.eat_phrase(&["or", "a", "player"]) {
        return Ok(SubjectRef::Compound(vec![
            SubjectRef::Group(Box::new(flt)),
            SubjectRef::Player(PlayerRef::AnyPlayer),
        ]));
    }
    // Checkpointed multi-item indefinite subject list (`a Cleric card, a Rogue card, a Warrior card, and/or a Wizard card ...`,
    // `an artifact, a creature, an enchantment, and a planeswalker from among ...`, `a Human you control and an artifact you control.`)
    {
        let mcp = ts.checkpoint();
        let mut items = vec![SubjectRef::Group(Box::new(flt.clone()))];
        let mut saw_conj = false;
        loop {
            let icp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_conj = ts.eat_word("and/or") || ts.eat_word("and") || ts.eat_word("or");
            if (had_comma || had_conj)
                && ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an"))
                && let Ok(next_flt) = try_parse(ts, parse_object_filter)
            {
                if had_conj {
                    saw_conj = true;
                    items.push(SubjectRef::Group(Box::new(next_flt)));
                    break;
                }
                // Bare `, a/an <flt>` only allowed if continued by another `,` or `and`/`or`/`and/or`
                if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
                    || ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("and")
                            || w.eq_ignore_ascii_case("or")
                            || w.eq_ignore_ascii_case("and/or")
                    })
                {
                    items.push(SubjectRef::Group(Box::new(next_flt)));
                    continue;
                }
            }
            ts.restore(icp);
            break;
        }
        if saw_conj && items.len() >= 2 {
            // Optional shared post-modifier tail on the list (`from among ...`, `of their choice`, etc.)
            let mut shared = ObjectFilter::default();
            let _ = super::post_modifiers::parse_filter_post_modifiers(ts, &mut shared);
            if !shared.is_empty() {
                for item in &mut items {
                    if let SubjectRef::Group(item_flt) = item {
                        if item_flt.controller.is_none() {
                            item_flt.controller = shared.controller;
                        }
                        if item_flt.owner.is_none() {
                            item_flt.owner = shared.owner;
                        }
                        item_flt.flags = item_flt.flags.union(shared.flags);
                        item_flt.zones.extend(shared.zones.iter().copied());
                        item_flt
                            .predicates
                            .extend(shared.predicates.iter().cloned());
                    }
                }
            }
            if items.len() >= 3
                || !shared.is_empty()
                || is_safe_compound_follow(ts)
                || ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and"))
            {
                return Ok(SubjectRef::Compound(items));
            }
        }
        ts.restore(mcp);
    }
    // Oxford-comma compound subject (`Auras, Equipment, and modified creatures you control gain ...`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_comma()
            && ts.eat_word("and")
            && let Ok(next_flt) = try_parse(ts, parse_object_filter)
            && is_safe_compound_follow(ts)
        {
            let mut first_flt = flt;
            if first_flt.controller.is_none() {
                first_flt.controller = next_flt.controller;
            }
            if first_flt.owner.is_none() {
                first_flt.owner = next_flt.owner;
            }
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Group(Box::new(first_flt)),
                SubjectRef::Group(Box::new(next_flt)),
            ]));
        }
        ts.restore(ocp);
    }
    // `<flt> and each <flt2>` (`the card you own exiled this way and each other card exiled this way ...`)
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["and", "each"])
            && let Ok(flt2) = try_parse(ts, parse_object_filter)
            && (is_safe_compound_follow(ts)
                || ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("without")))
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Group(Box::new(flt)),
                SubjectRef::Each(Box::new(flt2)),
            ]));
        }
        ts.restore(ecp);
    }
    // `<flt1> and <flt2> would ...` (`black sources and red sources would deal`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(flt2) = try_parse(ts, parse_object_filter)
            && ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("would"))
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Group(Box::new(flt)),
                SubjectRef::Group(Box::new(flt2)),
            ]));
        }
        ts.restore(wcp);
    }
    // `<flt> or (the top [<N>] card(s) of <zone> | the chosen <type> | the <flt2>)`
    // (`Cloak and Dagger, Entwined`, `Eladamri, Korvecdal`, `Monstrous Emergence`)
    {
        let or_cp = ts.checkpoint();
        if ts.eat_word("or") {
            let t_cp = ts.checkpoint();
            if ts.eat_phrase(&["the", "top"]) {
                let cnt = ts.next_number(false).unwrap_or(1);
                if ts.eat_any_word(&["card", "cards"])
                    && ts.eat_word("of")
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Group(Box::new(flt)),
                        SubjectRef::Counted {
                            filter: Box::new(ObjectFilter {
                                any_card: true,
                                zones: vec![zref],
                                ..Default::default()
                            }),
                            count: CountSpec {
                                count: ValueExpr::Const(cnt),
                                up_to: false,
                                any_number: false,
                            },
                        },
                    ]));
                }
            }
            ts.restore(t_cp);
            if ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("the") || w.eq_ignore_ascii_case("that"))
            {
                if let Some(an) = parse_anaphora(ts)
                    && !matches!(an, AnaphoraRef::It | AnaphoraRef::Them)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Group(Box::new(flt)),
                        SubjectRef::Anaphora(an),
                    ]));
                }
                ts.restore(t_cp);
                if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("the"))
                    && let Ok(flt2) = try_parse(ts, parse_object_filter)
                    && is_safe_compound_follow(ts)
                {
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::Group(Box::new(flt)),
                        SubjectRef::Group(Box::new(flt2)),
                    ]));
                }
            }
        }
        ts.restore(or_cp);
    }
    Ok(SubjectRef::Group(Box::new(flt)))
}

fn is_clause_verb_word(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "pay"
            | "discard"
            | "sacrifice"
            | "draw"
            | "exile"
            | "destroy"
            | "return"
            | "put"
            | "create"
            | "tap"
            | "untap"
            | "gain"
            | "lose"
            | "reveal"
            | "shuffle"
            | "search"
            | "choose"
            | "counter"
            | "unlock"
            | "prevent"
            | "add"
            | "cast"
            | "play"
            | "activate"
            | "block"
            | "attack"
    )
}

fn is_safe_compound_follow(ts: &TokenStream<'_>) -> bool {
    if ts.peek_phrase(&["can", "be"]) {
        return true;
    }
    let Some(tok) = ts.peek() else {
        return true;
    };
    match &tok.kind {
        TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon => true,
        TokenKind::Word(w) => matches!(
            w.to_ascii_lowercase().as_str(),
            "each"
                | "until"
                | "this"
                | "for"
                | "equal"
                | "get"
                | "gain"
                | "don't"
                | "can't"
                | "phase"
                | "if"
                | "where"
                | "instead"
                | "to"
                | "onto"
                | "into"
        ),
        _ => false,
    }
}

fn parse_trailing_target_conjunct(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    if ts.eat_tilde() && is_safe_compound_follow(ts) {
        return Ok(SubjectRef::SelfObject);
    }
    if ts.eat_phrase(&["each", "player"]) {
        return Ok(SubjectRef::Player(PlayerRef::EachPlayer));
    }
    if ts.eat_phrase(&["each", "opponent"]) {
        return Ok(SubjectRef::Player(PlayerRef::EachOpponent));
    }
    if ts.eat_phrase(&["enchanted", "creature"]) && is_safe_compound_follow(ts) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature));
    }
    if ts.eat_phrase(&["equipped", "creature"]) && is_safe_compound_follow(ts) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature));
    }
    if ts.eat_phrase(&["that", "creature"]) && is_safe_compound_follow(ts) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::ThatCreature));
    }
    if (ts.eat_phrase(&["the", "chosen", "creatures"])
        || ts.eat_phrase(&["the", "chosen", "permanents"]))
        && is_safe_compound_follow(ts)
    {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::ThosePermanents));
    }
    if (ts.eat_phrase(&["another", "target", "opponent"]) || ts.eat_phrase(&["target", "opponent"]))
        && is_safe_compound_follow(ts)
    {
        return Ok(SubjectRef::TargetPlayer {
            opponent_only: true,
            count: TargetCount::Exact(1),
        });
    }
    if (ts.eat_phrase(&["another", "target", "player"]) || ts.eat_phrase(&["target", "player"]))
        && is_safe_compound_follow(ts)
    {
        return Ok(SubjectRef::TargetPlayer {
            opponent_only: false,
            count: TargetCount::Exact(1),
        });
    }
    // `the top [<N>] card(s) of <zone>`
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top"]) {
            let cnt = ts.next_number(false).unwrap_or(1);
            if (ts.eat_word("card") || ts.eat_word("cards"))
                && ts.eat_word("of")
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                return Ok(SubjectRef::Counted {
                    filter: Box::new(ObjectFilter {
                        any_card: true,
                        zones: vec![zref],
                        ..Default::default()
                    }),
                    count: CountSpec {
                        count: ValueExpr::Const(cnt),
                        up_to: false,
                        any_number: false,
                    },
                });
            }
        }
        ts.restore(tcp);
    }
    // `any number of <flt>`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["any", "number", "of"])
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("target"))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && is_safe_compound_follow(ts)
        {
            return Ok(SubjectRef::Counted {
                filter: Box::new(flt),
                count: CountSpec {
                    count: ValueExpr::Const(0),
                    up_to: false,
                    any_number: true,
                },
            });
        }
        ts.restore(acp);
    }
    if ts.eat_word("each") {
        let flt = parse_object_filter(ts)?;
        return Ok(SubjectRef::Each(Box::new(flt)));
    }
    if ts.eat_word("all") {
        let flt = parse_object_filter(ts)?;
        return Ok(SubjectRef::All(Box::new(flt)));
    }
    if ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("other"))
        && !ts.peek_n(1).is_some_and(
            |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("target")),
        )
    {
        let flt = parse_object_filter(ts)?;
        return Ok(SubjectRef::Group(Box::new(flt)));
    }
    let mut another = false;
    let count = if ts.eat_phrase(&["any", "number", "of"]) {
        TargetCount::AnyNumber
    } else if ts.eat_phrase(&["up", "to"]) {
        if ts.eat_word("x") {
            TargetCount::UpToX
        } else {
            let n = ts
                .next_number(false)
                .and_then(|v| u16::try_from(v).ok())
                .ok_or_else(|| ts.err("expected count after `up to`"))?;
            TargetCount::UpTo(n)
        }
    } else if ts.eat_word("another") {
        another = true;
        TargetCount::Exact(1)
    } else if ts.eat_word("x") {
        TargetCount::VariableX
    } else if let Some(n) = ts.next_number(false).and_then(|v| u16::try_from(v).ok()) {
        TargetCount::Exact(n)
    } else {
        TargetCount::Exact(1)
    };
    if ts.eat_word("other") {
        another = true;
    }
    if !ts.eat_word("target") {
        return Err(ts.err("expected `target` in trailing target conjunct"));
    }
    if ts.eat_word("opponent") || ts.eat_word("opponents") {
        return Ok(SubjectRef::TargetPlayer {
            opponent_only: true,
            count,
        });
    }
    if ts.eat_word("player") || ts.eat_word("players") {
        return Ok(SubjectRef::TargetPlayer {
            opponent_only: false,
            count,
        });
    }
    let mut flt = parse_object_filter(ts)?;
    if another {
        flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
    }
    Ok(SubjectRef::TargetObject {
        filter: Box::new(flt),
        count,
        another,
    })
}

fn try_eat_dem_subtype(ts: &mut TokenStream<'_>, dem: &str) -> bool {
    let scp = ts.checkpoint();
    if ts.eat_word(dem)
        && ts
            .peek_word()
            .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
        && super::try_eat_subtype(ts).is_some()
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && ts
                .peek_word()
                .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            && super::try_eat_subtype(ts).is_some()
        {
            // consumed second subtype
        } else {
            ts.restore(ocp);
        }
        return true;
    }
    ts.restore(scp);
    false
}

/// Parse a strictly-typed anaphora token/phrase.
pub fn parse_anaphora(ts: &mut TokenStream<'_>) -> Option<AnaphoraRef> {
    const ANAPHORA_HEAD: &[(&[&[&str]], AnaphoraRef)] = &[
        (
            &[
                &[
                    "the", "rest", "of", "the", "cards", "revealed", "this", "way",
                ],
                &["the", "rest", "of", "the", "cards", "exiled", "this", "way"],
                &["the", "rest", "of", "the", "cards", "milled", "this", "way"],
                &[
                    "the", "rest", "of", "the", "cards", "looked", "at", "this", "way",
                ],
                &["the", "rest", "of", "the", "exiled", "cards"],
                &["the", "rest", "of", "the", "revealed", "cards"],
                &["the", "rest", "of", "the", "milled", "cards"],
                &["the", "rest", "of", "those", "exiled", "cards"],
                &["the", "rest", "of", "those", "revealed", "cards"],
                &["the", "rest", "of", "the", "cards"],
                &["the", "rest", "of", "those", "cards"],
                &["the", "rest", "of", "them"],
                &["the", "rest"],
            ],
            AnaphoraRef::TheRest,
        ),
        (
            &[
                &["the", "copies"],
                &["those", "copies"],
                &["those", "tokens"],
                &["the", "tokens"],
            ],
            AnaphoraRef::TheCopies,
        ),
        (
            &[&["the", "creature", "it's", "attached", "to"]],
            AnaphoraRef::EnchantedCreature,
        ),
        (
            &[&["the", "permanent", "it's", "attached", "to"]],
            AnaphoraRef::EnchantedPermanent,
        ),
        (&[&["the", "copy"], &["that", "copy"]], AnaphoraRef::TheCopy),
    ];
    if let Some(a) = eat_phrase_groups(ts, ANAPHORA_HEAD) {
        return Some(a);
    }
    let next_is_that_at_3 = ts
        .peek_n(3)
        .is_some_and(|t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("that")));
    if ts.eat_phrase(&["the", "revealed", "card"])
        || (!next_is_that_at_3 && ts.eat_phrase(&["the", "revealed", "cards"]))
        || ts.eat_phrase(&["that", "revealed", "card"])
    {
        return Some(AnaphoraRef::RevealedCard);
    }
    const ANAPHORA_MID_1: &[(&[&[&str]], AnaphoraRef)] = &[
        (
            &[&["the", "blighted", "creature"]],
            AnaphoraRef::BlightedCreature,
        ),
        (&[&["that", "source"]], AnaphoraRef::ThatSource),
        (&[&["that", "damage"]], AnaphoraRef::ThatDamage),
        (
            &[
                &["the", "sacrificed", "creature"],
                &["the", "sacrificed", "creatures"],
                &["the", "sacrificed", "permanent"],
                &["the", "sacrificed", "permanents"],
                &["the", "sacrificed", "artifact"],
                &["the", "sacrificed", "land"],
                &["the", "sacrificed", "enchantment"],
            ],
            AnaphoraRef::SacrificedObject,
        ),
        (
            &[
                &["the", "returned", "creature"],
                &["the", "returned", "card"],
                &["the", "returned", "permanent"],
            ],
            AnaphoraRef::ThatObject,
        ),
    ];
    if let Some(a) = eat_phrase_groups(ts, ANAPHORA_MID_1) {
        return Some(a);
    }
    if ts.eat_any_phrase(&[
        &["the", "exiled", "creature"],
        &["the", "exiled", "permanent"],
        &["the", "exiled", "spell"],
    ]) || (!next_is_that_at_3 && ts.eat_phrase(&["the", "exiled", "cards"]))
    {
        return Some(AnaphoraRef::ExiledObject);
    }
    const ANAPHORA_MID_2: &[(&[&[&str]], AnaphoraRef)] = &[
        (
            &[
                &["the", "discarded", "card"],
                &["the", "discarded", "cards"],
            ],
            AnaphoraRef::DiscardedObject,
        ),
        (
            &[
                &["the", "destroyed", "creature"],
                &["the", "destroyed", "permanent"],
            ],
            AnaphoraRef::DestroyedObject,
        ),
        (
            &[
                &["the", "chosen", "creature", "or", "card"],
                &["the", "chosen", "card", "or", "creature"],
                &["the", "chosen", "creatures"],
                &["the", "chosen", "permanents"],
                &["the", "chosen", "lands"],
                &["the", "chosen", "artifacts"],
                &["the", "chosen", "enchantments"],
                &["the", "chosen", "spells"],
                &["the", "chosen", "tokens"],
                &["the", "chosen", "cards"],
                &["the", "chosen", "creature"],
                &["the", "chosen", "permanent"],
                &["the", "chosen", "card"],
                &["the", "chosen", "land"],
                &["the", "chosen", "artifact"],
                &["the", "chosen", "enchantment"],
                &["the", "chosen", "spell"],
                &["the", "chosen", "token"],
                &["the", "chosen", "object"],
                &["that", "chosen", "creature"],
                &["that", "chosen", "permanent"],
                &["that", "chosen", "card"],
            ],
            AnaphoraRef::SameTarget,
        ),
        (&[&["the", "copied", "creature"]], AnaphoraRef::ThatCreature),
        (
            &[&["the", "copied", "permanent"]],
            AnaphoraRef::ThatPermanent,
        ),
        (
            &[&["the", "exiled", "card"], &["that", "exiled", "card"]],
            AnaphoraRef::TheExiledCard,
        ),
        (
            &[
                &["that", "exiled", "creature"],
                &["that", "exiled", "permanent"],
                &["that", "exiled", "spell"],
                &["those", "exiled", "cards"],
                &["those", "exiled", "creatures"],
                &["those", "exiled", "permanents"],
                &["the", "other", "cards", "exiled", "this", "way"],
                &["the", "other", "card", "exiled", "this", "way"],
                &["the", "other", "exiled", "cards"],
                &["the", "other", "exiled", "card"],
            ],
            AnaphoraRef::ExiledObject,
        ),
        (
            &[
                &["the", "other", "cards", "revealed", "this", "way"],
                &["the", "other", "revealed", "cards"],
                &["the", "other", "revealed", "card"],
            ],
            AnaphoraRef::RevealedCard,
        ),
        (
            &[
                &["the", "other", "cards"],
                &["the", "other", "creatures"],
                &["the", "other", "permanents"],
            ],
            AnaphoraRef::ThoseCards,
        ),
        (
            &[
                &["the", "other", "card"],
                &["the", "other", "creature"],
                &["the", "other", "permanent"],
                &["the", "other", "one"],
            ],
            AnaphoraRef::ThatObject,
        ),
        (
            &[
                &["one", "pile"],
                &["that", "pile"],
                &["the", "chosen", "pile"],
            ],
            AnaphoraRef::OnePile,
        ),
        (
            &[&["the", "other", "pile"], &["the", "other"]],
            AnaphoraRef::OtherPile,
        ),
        (
            &[
                &["that", "attacking", "creature"],
                &["that", "blocking", "creature"],
                &["that", "blocked", "creature"],
            ],
            AnaphoraRef::ThatCreature,
        ),
        (
            &[
                &["those", "attacking", "creatures"],
                &["those", "blocking", "creatures"],
            ],
            AnaphoraRef::ThoseCreatures,
        ),
        (
            &[
                &["that", "nonland", "permanent", "card"],
                &["that", "permanent", "card"],
                &["that", "creature", "card"],
                &["that", "land", "card"],
                &["that", "artifact", "card"],
                &["that", "enchantment", "card"],
            ],
            AnaphoraRef::ThatCard,
        ),
        (
            &[
                &["those", "creature", "cards"],
                &["those", "land", "cards"],
                &["those", "permanent", "cards"],
                &["those", "nonland", "cards"],
                &["those", "artifact", "cards"],
                &["those", "enchantment", "cards"],
                &["those", "revealed", "cards"],
                &["those", "milled", "cards"],
                &["those", "discarded", "cards"],
            ],
            AnaphoraRef::ThoseCards,
        ),
    ];
    if let Some(a) = eat_phrase_groups(ts, ANAPHORA_MID_2) {
        return Some(a);
    }
    // Event-referring anaphora (`the creature that died`, `the permanent that entered`)
    // Guarded against `this turn` / `this way` so general object filters keep handling those.
    {
        let ecp = ts.checkpoint();
        let ev_anaph = if ts.eat_any_phrase(&[
            &["the", "creature", "that", "died"],
            &["the", "creature", "that", "entered"],
        ]) {
            Some(AnaphoraRef::ThatCreature)
        } else if ts.eat_any_phrase(&[
            &["the", "permanent", "that", "died"],
            &["the", "permanent", "that", "entered"],
        ]) {
            Some(AnaphoraRef::ThatPermanent)
        } else {
            None
        };
        if let Some(a) = ev_anaph {
            if ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("this")
                    || w.eq_ignore_ascii_case("under")
                    || w.eq_ignore_ascii_case("the")
            }) {
                ts.restore(ecp);
            } else {
                return Some(a);
            }
        }
    }
    // `that <CapitalizedSubtype> [or <CapitalizedSubtype>]` and `those <CapitalizedSubtype> [or <CapitalizedSubtype>]`
    if try_eat_dem_subtype(ts, "that") {
        return Some(AnaphoraRef::ThatPermanent);
    }
    if try_eat_dem_subtype(ts, "those") {
        return Some(AnaphoraRef::ThosePermanents);
    }
    const ANAPHORA_TAIL_1: &[(&[&[&str]], AnaphoraRef)] = &[
        (
            &[
                &["that", "creature", "or", "planeswalker"],
                &["that", "artifact", "or", "creature"],
                &["that", "creature", "or", "artifact"],
                &["that", "creature", "or", "enchantment"],
                &["that", "artifact", "or", "enchantment"],
                &["that", "permanent"],
                &["that", "artifact"],
                &["that", "enchantment"],
                &["that", "planeswalker"],
                &["that", "battle"],
            ],
            AnaphoraRef::ThatPermanent,
        ),
        (&[&["that", "creature"]], AnaphoraRef::ThatCreature),
        (
            &[
                &["that", "card", "or", "creature"],
                &["that", "creature", "or", "card"],
                &["that", "card"],
            ],
            AnaphoraRef::ThatCard,
        ),
    ];
    if let Some(a) = eat_phrase_groups(ts, ANAPHORA_TAIL_1) {
        return Some(a);
    }
    if ts.peek_phrase(&["the", "first", "card"]) && !ts.peek_n(3).is_some_and(|t| {
        matches!(
            t.kind,
            TokenKind::Word(w)
                if matches!(
                    w.to_ascii_lowercase().as_str(),
                    "you" | "you've" | "they" | "that" | "named" | "exiled" | "with" | "in" | "from" | "of"
                )
        )
    }) {
        ts.eat_phrase(&["the", "first", "card"]);
        return Some(AnaphoraRef::ThatCard);
    }
    if ts.peek_phrase(&["the", "first", "creature"])
        && !ts.peek_n(3).is_some_and(|t| {
            matches!(
                t.kind,
                TokenKind::Word(w)
                    if matches!(
                        w.to_ascii_lowercase().as_str(),
                        "spell"
                            | "spells"
                            | "card"
                            | "cards"
                            | "you"
                            | "you've"
                            | "they"
                            | "that"
                            | "with"
                            | "in"
                            | "from"
                            | "of"
                    )
            )
        })
    {
        ts.eat_phrase(&["the", "first", "creature"]);
        return Some(AnaphoraRef::EnchantedCreature);
    }
    if ts.peek_phrase(&["the", "card"]) && !ts.peek_n(2).is_some_and(|t| {
        matches!(
            t.kind,
            TokenKind::Word(w)
                if matches!(
                    w.to_ascii_lowercase().as_str(),
                    "you" | "you've" | "they" | "that" | "named" | "exiled" | "with" | "in" | "from"
                )
        )
    }) {
        ts.eat_phrase(&["the", "card"]);
        return Some(AnaphoraRef::ThatCard);
    }
    const ANAPHORA_TAIL_2: &[(&[&[&str]], AnaphoraRef)] = &[
        (
            &[&["that", "spell"], &["that", "ability"]],
            AnaphoraRef::ThatSpell,
        ),
        (&[&["that", "token"]], AnaphoraRef::ThatToken),
        (&[&["that", "land"]], AnaphoraRef::ThatLand),
        (&[&["those", "creatures"]], AnaphoraRef::ThoseCreatures),
        (
            &[
                &["those", "permanents"],
                &["those", "artifacts"],
                &["those", "lands"],
                &["those", "enchantments"],
                &["those", "planeswalkers"],
                &["those", "battles"],
            ],
            AnaphoraRef::ThosePermanents,
        ),
        (&[&["those", "cards"]], AnaphoraRef::ThoseCards),
        (
            &[&["it"], &["itself"], &["he"], &["she"], &["him"], &["her"]],
            AnaphoraRef::It,
        ),
        (&[&["them"]], AnaphoraRef::Them),
    ];
    eat_phrase_groups(ts, ANAPHORA_TAIL_2)
}
