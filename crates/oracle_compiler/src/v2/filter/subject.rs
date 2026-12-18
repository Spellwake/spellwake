//! Strictly-typed [`SubjectRef`] and anaphora parser for `v2`.

use crate::ast::{CardTypeMask, CombatState, CompareOp, ControllerRelation, PlayerStatKind};
use crate::v2::filter::{
    eat_phrase_groups, eat_phrase_table, parse_object_filter, parse_one_proper_card_name,
    parse_player_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, CountSpec, FilterFlags, FilterPredicate, ObjectFilter,
    PlayerConditionKind, PlayerRef, PriorActionKind, SharedProperty, SubjectRef, TargetCount,
    TurnEventKind, ValueExpr, ZoneKind, ZoneOwner, ZoneRef,
};
use crate::v2::ir::{PlayerTargetCount, PlayerTargetFilter, PlayerTargetScope};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};

fn try_parse_controller_of_subject(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["granting", "source", "'s", "controller"]) {
        return Some(SubjectRef::GrantingSource);
    }
    ts.restore(cp);
    if ts.eat_tilde() && ts.eat_phrase(&["'s", "controller"]) {
        return Some(SubjectRef::SelfObject);
    }
    ts.restore(cp);
    const POSS_CONTROLLERS: &[(&[&str], AnaphoraRef)] = &[
        (&["its", "controller"], AnaphoraRef::It),
        (&["their", "controller"], AnaphoraRef::Them),
        (
            &["that", "permanent's", "controller"],
            AnaphoraRef::ThatPermanent,
        ),
        (
            &["that", "creature's", "controller"],
            AnaphoraRef::ThatCreature,
        ),
        (&["that", "spell's", "controller"], AnaphoraRef::ThatSpell),
        (&["that", "card's", "controller"], AnaphoraRef::ThatCard),
        (&["that", "land's", "controller"], AnaphoraRef::ThatLand),
        (&["that", "source's", "controller"], AnaphoraRef::ThatSource),
        (
            &["enchanted", "creature's", "controller"],
            AnaphoraRef::EnchantedCreature,
        ),
        (
            &["enchanted", "permanent's", "controller"],
            AnaphoraRef::EnchantedPermanent,
        ),
        (
            &["equipped", "creature's", "controller"],
            AnaphoraRef::EquippedCreature,
        ),
    ];
    if let Some(anaph) = eat_phrase_table(ts, POSS_CONTROLLERS) {
        return Some(SubjectRef::Anaphora(anaph));
    }
    if ts.eat_phrase(&["the", "controller", "of"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
    {
        return Some(subj);
    }
    ts.restore(cp);
    None
}

fn eat_optional_tie_suffix(ts: &mut TokenStream<'_>, is_most: bool) {
    if is_most {
        let _ = ts.eat_any_phrase(&[
            &["or", "is", "tied", "for", "the", "most"],
            &["or", "is", "tied", "for", "most"],
            &["or", "tied", "for", "the", "most"],
            &["or", "tied", "for", "most"],
        ]);
    } else {
        let _ = ts.eat_any_phrase(&[
            &["or", "is", "tied", "for", "the", "fewest"],
            &["or", "is", "tied", "for", "fewest"],
            &["or", "tied", "for", "the", "fewest"],
            &["or", "tied", "for", "fewest"],
        ]);
    }
}

pub(super) fn try_eat_dealt_combat_damage_by_count_tail(
    ts: &mut TokenStream<'_>,
) -> Option<FilterPredicate> {
    let cp = ts.checkpoint();
    let min_count = if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && n >= 1
    {
        Some(u8::try_from(n).unwrap_or(u8::MAX))
    } else {
        ts.restore(cp);
        if let Some(n) = ts.next_number(false)
            && n >= 1
            && ts.eat_phrase(&["or", "more"])
        {
            Some(u8::try_from(n).unwrap_or(u8::MAX))
        } else {
            None
        }
    };
    if let Some(min_count) = min_count
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
    {
        return Some(FilterPredicate::DealtCombatDamageByCount {
            filter: Box::new(flt),
            min_count,
        });
    }
    ts.restore(cp);
    None
}

pub(super) fn try_eat_attacking_player_cond(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word("attacking")
        && let Ok(target) = try_parse(ts, parse_player_ref)
    {
        let pw_ctrl = if ts.eat_phrase(&["or", "a", "planeswalker", "you", "control"]) {
            Some(ControllerRelation::You)
        } else if ts.eat_any_phrase(&[
            &["or", "a", "planeswalker", "they", "control"],
            &["or", "a", "planeswalker", "that", "player", "controls"],
        ]) {
            Some(ControllerRelation::ThatPlayer)
        } else {
            None
        };
        let pred = if let Some(ctrl) = pw_ctrl {
            FilterPredicate::AnyOf(vec![
                ObjectFilter {
                    predicates: vec![FilterPredicate::AttackingTarget(Box::new(
                        SubjectRef::Player(target),
                    ))],
                    ..Default::default()
                },
                ObjectFilter {
                    predicates: vec![FilterPredicate::AttackingTarget(Box::new(
                        SubjectRef::Group(Box::new(ObjectFilter {
                            any_types: CardTypeMask::PLANESWALKER,
                            controller: Some(ctrl),
                            ..Default::default()
                        })),
                    ))],
                    ..Default::default()
                },
            ])
        } else {
            FilterPredicate::AttackingTarget(Box::new(SubjectRef::Player(target)))
        };
        let flt = ObjectFilter {
            any_types: CardTypeMask::CREATURE,
            combat: Some(CombatState::Attacking),
            predicates: vec![pred],
            ..Default::default()
        };
        return Some(ConditionExpr::Controls {
            player: PlayerRef::ThatPlayer,
            filter: Box::new(flt),
            min_count: 1,
        });
    }
    ts.restore(cp);
    None
}

fn eat_player_with_condition_tails(
    ts: &mut TokenStream<'_>,
    mut cond: ConditionExpr,
) -> ConditionExpr {
    loop {
        if ts.eat_any_phrase(&[
            &["as", "you", "activate", "this", "ability"],
            &["as", "you", "activated", "this", "ability"],
        ]) {
            continue;
        }
        if ts.eat_phrase(&["and", "is", "your", "opponent"]) {
            cond = ConditionExpr::And(
                Box::new(cond),
                Box::new(ConditionExpr::PlayerCheck {
                    player: PlayerRef::ThatPlayer,
                    kind: PlayerConditionKind::IsOpponentOfYou,
                }),
            );
            continue;
        }
        if ts.eat_phrase(&["and", "is", "their", "opponent"]) {
            cond = ConditionExpr::And(
                Box::new(cond),
                Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::IsOpponentOfThatPlayer],
                        ..Default::default()
                    }),
                }),
            );
            continue;
        }
        break;
    }
    cond
}

fn build_margin_compare(
    lhs: ValueExpr,
    rhs: ValueExpr,
    is_more: bool,
    margin: Option<i32>,
) -> ConditionExpr {
    match (is_more, margin) {
        (true, Some(n)) => ConditionExpr::Compare {
            lhs: Box::new(lhs),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Add(Box::new(rhs), Box::new(ValueExpr::Const(n)))),
        },
        (false, Some(n)) => ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::Add(Box::new(lhs), Box::new(ValueExpr::Const(n)))),
            op: CompareOp::Le,
            rhs: Box::new(rhs),
        },
        (true, None) => ConditionExpr::Compare {
            lhs: Box::new(lhs),
            op: CompareOp::Gt,
            rhs: Box::new(rhs),
        },
        (false, None) => ConditionExpr::Compare {
            lhs: Box::new(lhs),
            op: CompareOp::Lt,
            rhs: Box::new(rhs),
        },
    }
}

fn parse_player_whose_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["coin", "comes", "up"], &["coin", "came", "up"]]) {
        let heads = if ts.eat_word("heads") {
            Some(true)
        } else if ts.eat_word("tails") {
            Some(false)
        } else {
            None
        };
        if let Some(heads) = heads {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::PlayerCoinOutcome { heads }],
                    ..Default::default()
                }),
            });
        }
        ts.restore(cp);
    }
    if ts.eat_word("graveyard") && ts.eat_any_word(&["has", "had"]) {
        let margin = if ts.eat_phrase(&["at", "least"]) {
            ts.next_number(false)
        } else {
            None
        };
        let is_more = if ts.eat_word("more") {
            Some(true)
        } else if ts.eat_word("fewer") {
            Some(false)
        } else {
            None
        };
        if let Some(is_more) = is_more
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let _ = ts.eat_phrase(&["in", "it"]);
            if ts.eat_word("than") {
                let rhs_owner = if ts.eat_phrase(&["your", "graveyard"]) {
                    Some(ZoneOwner::You)
                } else if ts.eat_phrase(&["their", "graveyard"])
                    || ts.eat_phrase(&["that", "player's", "graveyard"])
                {
                    Some(ZoneOwner::ThatPlayer)
                } else if ts.eat_phrase(&["an", "opponent's", "graveyard"]) {
                    Some(ZoneOwner::Opponent)
                } else if ts.eat_phrase(&["target", "player's", "graveyard"]) {
                    Some(ZoneOwner::TargetPlayer)
                } else if ts.eat_phrase(&["target", "opponent's", "graveyard"]) {
                    Some(ZoneOwner::TargetOpponent)
                } else if ts.eat_phrase(&["defending", "player's", "graveyard"]) {
                    Some(ZoneOwner::DefendingPlayer)
                } else {
                    None
                };
                if let Some(rhs_owner) = rhs_owner {
                    let _ = ts.eat_any_word(&["does", "do", "did"]);
                    flt.predicates
                        .retain(|pr| !matches!(pr, FilterPredicate::AmongPriorCards));
                    let mut lhs_flt = flt.clone();
                    lhs_flt.zones.push(ZoneRef {
                        zone: ZoneKind::Graveyard,
                        owner: ZoneOwner::ThatPlayer,
                    });
                    let mut rhs_flt = flt;
                    rhs_flt.zones.push(ZoneRef {
                        zone: ZoneKind::Graveyard,
                        owner: rhs_owner,
                    });
                    return Ok(build_margin_compare(
                        ValueExpr::Count(Box::new(lhs_flt)),
                        ValueExpr::Count(Box::new(rhs_flt)),
                        is_more,
                        margin,
                    ));
                }
            }
        }
    }
    ts.restore(cp);
    Err(ts.err("expected player `whose` condition"))
}

/// Extended player-relative condition parser shared by `SubjectRef::PlayerWithCondition`
/// and `FilterPredicate::ControlledByPlayerMatching`.
pub(super) fn parse_extended_player_who_condition(
    ts: &mut TokenStream<'_>,
) -> PResult<ConditionExpr> {
    let p = PlayerRef::ThatPlayer;
    if ts.eat_any_phrase(&[
        &["received", "no", "votes"],
        &["got", "no", "votes"],
        &["didn't", "receive", "any", "votes"],
    ]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::ReceivedNoVotes,
        });
    }
    if ts.eat_any_phrase(&[
        &["didn't", "choose", "the", "lowest", "number"],
        &["did", "not", "choose", "the", "lowest", "number"],
    ]) {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::ChoseLowestNumber,
        })));
    }
    if ts.eat_phrase(&["chose", "the", "lowest", "number"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::ChoseLowestNumber,
        });
    }
    if ts.eat_phrase(&["chose", "that", "number"]) {
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Player(p)),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::PlayerChoseNumber {
                    highest: false,
                    lowest: false,
                    negated: false,
                    exact_that_number: true,
                }],
                ..Default::default()
            }),
        });
    }
    if ts.eat_phrase(&["revealed", "the", "fewest", "items"]) {
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Player(p)),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::PlayerRevealedExtremeItems { fewest: true }],
                ..Default::default()
            }),
        });
    }
    if ts.eat_phrase(&["revealed", "the", "most", "items"]) {
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Player(p)),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::PlayerRevealedExtremeItems { fewest: false }],
                ..Default::default()
            }),
        });
    }
    {
        let gcp = ts.checkpoint();
        let revealed = if ts.eat_word("exiled") {
            Some(false)
        } else if ts.eat_any_word(&["reveals", "revealed"]) {
            Some(true)
        } else {
            None
        };
        if let Some(revealed) = revealed
            && ts.eat_phrase(&["the", "card", "with", "the", "greatest"])
            && ts.eat_phrase(&["mana", "value"])
        {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(p)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::PlayerExiledGreatestManaValue { revealed }],
                    ..Default::default()
                }),
            });
        }
        ts.restore(gcp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_word("discarded")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.predicates.iter().any(|pr| {
                matches!(
                    pr,
                    FilterPredicate::SharesAnyCardTypeWith(_)
                        | FilterPredicate::SharesPropertyWith {
                            property: SharedProperty::CardType,
                            ..
                        }
                )
            })
        {
            let _ = ts.eat_phrase(&["you", "discarded"]);
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(p)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::PlayerDiscardedSharedCardType],
                    ..Default::default()
                }),
            });
        }
        ts.restore(dcp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["drafted", "a", "card", "named"])
            && let Some(name) = parse_one_proper_card_name(ts)
        {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(p)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::PlayerDraftedCardsNamed(name)],
                    ..Default::default()
                }),
            });
        }
        ts.restore(dcp);
    }
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("chose")
            && let Some(opt_word) = ts.peek_word()
        {
            let low = opt_word.to_ascii_lowercase();
            let reserved = matches!(
                low.as_str(),
                "a" | "an"
                    | "the"
                    | "that"
                    | "this"
                    | "one"
                    | "two"
                    | "more"
                    | "less"
                    | "no"
                    | "not"
                    | "to"
                    | "it"
                    | "them"
                    | "other"
                    | "another"
                    | "each"
                    | "any"
                    | "all"
                    | "some"
                    | "highest"
                    | "lowest"
                    | "same"
                    | "different"
                    | "color"
                    | "number"
                    | "creature"
                    | "card"
                    | "land"
                    | "artifact"
                    | "enchantment"
                    | "planeswalker"
                    | "permanent"
                    | "player"
                    | "opponent"
            );
            if !reserved && opt_word.chars().all(|c| c.is_ascii_alphabetic()) {
                ts.next_word();
                if is_safe_compound_follow(ts)
                    || ts.peek_word().is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "may"
                                | "draws"
                                | "draw"
                                | "creates"
                                | "create"
                                | "gains"
                                | "gain"
                                | "loses"
                                | "lose"
                                | "discards"
                                | "discard"
                                | "sacrifices"
                                | "sacrifice"
                                | "puts"
                                | "put"
                                | "exiles"
                                | "exile"
                                | "pays"
                                | "pay"
                                | "reveals"
                                | "reveal"
                                | "gets"
                                | "get"
                                | "takes"
                                | "take"
                                | "mills"
                                | "mill"
                        )
                    })
                {
                    return Ok(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(p)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::PlayerChoseOption(low)],
                            ..Default::default()
                        }),
                    });
                }
            }
        }
        ts.restore(ocp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["does", "did", "do"])
            && (is_safe_compound_follow(ts)
                || ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "may"
                            | "can't"
                            | "cannot"
                            | "draws"
                            | "draw"
                            | "creates"
                            | "create"
                            | "gains"
                            | "gain"
                            | "loses"
                            | "lose"
                            | "discards"
                            | "discard"
                            | "sacrifices"
                            | "sacrifice"
                            | "puts"
                            | "put"
                            | "exiles"
                            | "exile"
                            | "pays"
                            | "pay"
                            | "reveals"
                            | "reveal"
                            | "gets"
                            | "get"
                            | "scries"
                            | "scry"
                            | "surveils"
                            | "surveil"
                            | "mills"
                            | "mill"
                    )
                }))
        {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(p)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::PlayerWhoDid],
                    ..Default::default()
                }),
            });
        }
        ts.restore(dcp);
    }
    if ts.eat_any_phrase(&[
        &["attacked", "you", "during", "their", "last", "turn"],
        &["attacked", "you", "on", "their", "last", "turn"],
        &["attacked", "you", "last", "turn"],
    ]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedYouLastTurn,
        });
    }
    if ts.eat_any_phrase(&[
        &["didn't", "attack", "you", "during", "their", "last", "turn"],
        &["didn't", "attack", "you", "last", "turn"],
    ]) {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedYouLastTurn,
        })));
    }
    if ts.eat_phrase(&[
        "attacked",
        "you",
        "or",
        "a",
        "planeswalker",
        "you",
        "control",
        "this",
        "turn",
    ]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedYouThisTurn {
                combat_only: false,
                include_planeswalkers: true,
            },
        });
    }
    if ts.eat_phrase(&["attacked", "you", "this", "turn"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedYouThisTurn {
                combat_only: false,
                include_planeswalkers: false,
            },
        });
    }
    if ts.eat_phrase(&["attacked", "this", "turn"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedThisTurn,
        });
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["didn't", "attack", "you"]) {
            let include_planeswalkers =
                ts.eat_phrase(&["or", "a", "planeswalker", "you", "control"]);
            if ts.eat_phrase(&["this", "turn"]) {
                return Ok(ConditionExpr::Not(Box::new(ConditionExpr::PlayerCheck {
                    player: p,
                    kind: PlayerConditionKind::AttackedYouThisTurn {
                        combat_only: false,
                        include_planeswalkers,
                    },
                })));
            }
        }
        ts.restore(acp);
    }
    if ts.eat_phrase(&["didn't", "attack", "you", "this", "turn"]) {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedYouThisTurn {
                combat_only: false,
                include_planeswalkers: false,
            },
        })));
    }
    if ts.eat_phrase(&["didn't", "attack", "this", "turn"]) {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::AttackedThisTurn,
        })));
    }
    if ts.eat_any_phrase(&[
        &[
            "controls",
            "more",
            "permanents",
            "than",
            "each",
            "other",
            "player",
        ],
        &[
            "control",
            "more",
            "permanents",
            "than",
            "each",
            "other",
            "player",
        ],
    ]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::ControlsMorePermanentsThanEachOther,
        });
    }
    if ts.eat_any_phrase(&[&["is", "the", "monarch"], &["are", "the", "monarch"]]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::IsMonarch,
        });
    }
    if ts.eat_phrase(&["dealt", "noncombat", "damage", "last", "turn"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::DealtNoncombatDamageLastTurn,
        });
    }
    if ts.eat_any_phrase(&[
        &["voted", "for", "a", "choice", "you", "voted", "for"],
        &["voted", "for", "the", "same", "choice", "as", "you"],
    ]) {
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Player(p)),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::VotedSameChoiceAsYou],
                ..Default::default()
            }),
        });
    }
    if ts.eat_any_phrase(&[
        &[
            "voted", "for", "a", "choice", "you", "didn't", "vote", "for",
        ],
        &[
            "voted", "for", "a", "choice", "you", "did", "not", "vote", "for",
        ],
    ]) {
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Player(p)),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::VotedDifferentChoiceFromYou],
                ..Default::default()
            }),
        });
    }
    if ts.eat_phrase(&["tapped", "a", "land", "for", "mana"]) {
        let _ = ts.eat_phrase(&["this", "turn"]);
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Player(p)),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::TappedLandForManaThisTurn],
                ..Default::default()
            }),
        });
    }
    if ts.eat_phrase(&["didn't", "tap", "a", "land", "for", "mana", "this", "turn"]) {
        return Ok(ConditionExpr::Not(Box::new(
            ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(p)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::TappedLandForManaThisTurn],
                    ..Default::default()
                }),
            },
        )));
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["was", "dealt", "combat", "damage", "by"],
            &["were", "dealt", "combat", "damage", "by"],
        ]) && let Some(pred) = try_eat_dealt_combat_damage_by_count_tail(ts)
        {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(p)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![pred],
                    ..Default::default()
                }),
            });
        }
        ts.restore(dcp);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"])
            && let Some(cond) = try_eat_attacking_player_cond(ts)
        {
            return Ok(cond);
        }
        ts.restore(acp);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("created") {
            let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]);
            if ts.eat_any_word(&["tokens", "token"]) && ts.eat_phrase(&["this", "turn"]) {
                return Ok(ConditionExpr::PlayerCheck {
                    player: p,
                    kind: PlayerConditionKind::CreatedTokenThisTurn,
                });
            }
        }
        ts.restore(ccp);
    }
    // `controlled/owned one [or more] of those permanents/creatures/cards`
    if let Some(anaph) = eat_phrase_groups(
        ts,
        &[
            (
                &[
                    &[
                        "controlled",
                        "one",
                        "or",
                        "more",
                        "of",
                        "those",
                        "permanents",
                    ],
                    &["controlled", "one", "of", "those", "permanents"],
                ],
                AnaphoraRef::ThosePermanents,
            ),
            (
                &[
                    &[
                        "controlled",
                        "one",
                        "or",
                        "more",
                        "of",
                        "those",
                        "creatures",
                    ],
                    &["controlled", "one", "of", "those", "creatures"],
                ],
                AnaphoraRef::ThoseCreatures,
            ),
        ],
    ) {
        return Ok(ConditionExpr::ControlsSubject {
            player: p,
            subject: Box::new(SubjectRef::Anaphora(anaph)),
        });
    }
    if let Some(anaph) = eat_phrase_groups(
        ts,
        &[
            (
                &[
                    &["owned", "one", "or", "more", "of", "those", "permanents"],
                    &["owned", "one", "of", "those", "permanents"],
                ],
                AnaphoraRef::ThosePermanents,
            ),
            (
                &[
                    &["owned", "one", "or", "more", "of", "those", "cards"],
                    &["owned", "one", "of", "those", "cards"],
                ],
                AnaphoraRef::ThoseCards,
            ),
        ],
    ) {
        return Ok(ConditionExpr::OwnsSubject(Box::new(SubjectRef::Anaphora(
            anaph,
        ))));
    }
    // `controls/controlled [at least <N>] (more|fewer) <flt> than <other_subj> [do|does|did]` & `controls no <flt>` / `doesn't control <flt>`
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_word(&["controls", "control", "controlled"]) {
            if ts.eat_word("no")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Ok(ConditionExpr::Not(Box::new(ConditionExpr::Controls {
                    player: p,
                    filter: Box::new(flt),
                    min_count: 1,
                })));
            }
            let margin = if ts.eat_phrase(&["at", "least"]) {
                ts.next_number(false)
            } else {
                None
            };
            let is_more = ts.eat_word("more");
            let is_fewer = !is_more && ts.eat_word("fewer");
            if (is_more || is_fewer)
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_word("than")
                && let Ok(other_subj) = try_parse(ts, parse_subject_ref)
            {
                let _ = ts.eat_any_word(&["do", "does", "did"]);
                match other_subj {
                    SubjectRef::PlayerWithCondition { condition, .. } => {
                        if let ConditionExpr::Compare { rhs, .. } = *condition {
                            match *rhs {
                                ValueExpr::MaxPlayerCount {
                                    filter: rhs_flt,
                                    opponents_only,
                                } => {
                                    let mut their_flt = flt;
                                    their_flt.controller = Some(ControllerRelation::ThatPlayer);
                                    return Ok(build_margin_compare(
                                        ValueExpr::Count(Box::new(their_flt)),
                                        ValueExpr::MaxPlayerCount {
                                            filter: rhs_flt,
                                            opponents_only,
                                        },
                                        is_more,
                                        margin,
                                    ));
                                }
                                ValueExpr::MinPlayerCount {
                                    filter: rhs_flt,
                                    opponents_only,
                                } => {
                                    let mut their_flt = flt;
                                    their_flt.controller = Some(ControllerRelation::ThatPlayer);
                                    return Ok(build_margin_compare(
                                        ValueExpr::Count(Box::new(their_flt)),
                                        ValueExpr::MinPlayerCount {
                                            filter: rhs_flt,
                                            opponents_only,
                                        },
                                        is_more,
                                        margin,
                                    ));
                                }
                                _ => {}
                            }
                        }
                    }
                    SubjectRef::PlayerWhoControls {
                        player: PlayerRef::MostObjectsPlayer,
                        filter: rhs_flt,
                        ..
                    } => {
                        let mut their_flt = flt;
                        their_flt.controller = Some(ControllerRelation::ThatPlayer);
                        return Ok(build_margin_compare(
                            ValueExpr::Count(Box::new(their_flt)),
                            ValueExpr::MaxPlayerCount {
                                filter: rhs_flt,
                                opponents_only: false,
                            },
                            is_more,
                            margin,
                        ));
                    }
                    SubjectRef::Player(other_p) => {
                        if let Some(n) = margin {
                            let other_ctrl = match other_p {
                                PlayerRef::You => Some(ControllerRelation::You),
                                PlayerRef::TargetPlayer => Some(ControllerRelation::TargetPlayer),
                                PlayerRef::TargetOpponent => {
                                    Some(ControllerRelation::TargetOpponent)
                                }
                                PlayerRef::DefendingPlayer => {
                                    Some(ControllerRelation::DefendingPlayer)
                                }
                                PlayerRef::ActivePlayer => Some(ControllerRelation::ActivePlayer),
                                PlayerRef::ChosenPlayer => Some(ControllerRelation::ChosenPlayer),
                                PlayerRef::AnyOpponent => Some(ControllerRelation::Opponent),
                                PlayerRef::EachOpponent | PlayerRef::EachOtherOpponent => {
                                    Some(ControllerRelation::Opponents)
                                }
                                PlayerRef::EachOtherPlayer => Some(ControllerRelation::NotYou),
                                PlayerRef::PlayerToYourLeft => {
                                    Some(ControllerRelation::PlayerToLeft)
                                }
                                PlayerRef::PlayerToYourRight => {
                                    Some(ControllerRelation::PlayerToRight)
                                }
                                _ => None,
                            };
                            if let Some(other_ctrl) = other_ctrl {
                                let mut their_flt = flt.clone();
                                their_flt.controller = Some(ControllerRelation::ThatPlayer);
                                let mut other_flt = flt;
                                other_flt.controller = Some(other_ctrl);
                                return Ok(build_margin_compare(
                                    ValueExpr::Count(Box::new(their_flt)),
                                    ValueExpr::Count(Box::new(other_flt)),
                                    is_more,
                                    Some(n),
                                ));
                            }
                        } else if other_p == PlayerRef::ThatPlayer {
                            return Ok(ConditionExpr::SubjectMatches {
                                subject: Box::new(SubjectRef::Player(p)),
                                filter: Box::new(ObjectFilter {
                                    predicates: vec![
                                        FilterPredicate::PlayerFilterCountComparison {
                                            filter: Box::new(flt),
                                            op: if is_more {
                                                CompareOp::Gt
                                            } else {
                                                CompareOp::Lt
                                            },
                                            reference: other_p,
                                            is_opponent: false,
                                        },
                                    ],
                                    ..Default::default()
                                }),
                            });
                        } else {
                            return Ok(if is_more {
                                ConditionExpr::ControlsMoreThan {
                                    player: p,
                                    other: other_p,
                                    filter: Box::new(flt),
                                }
                            } else {
                                ConditionExpr::ControlsMoreThan {
                                    player: other_p,
                                    other: p,
                                    filter: Box::new(flt),
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
        ts.restore(ccp);
        if ts.eat_any_phrase(&[&["doesn't", "control"], &["don't", "control"]])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(ConditionExpr::Not(Box::new(ConditionExpr::Controls {
                player: p,
                filter: Box::new(flt),
                min_count: 1,
            })));
        }
        ts.restore(ccp);
    }
    // `has/have/had ...` life, hand, graveyard, and zone card-count comparisons
    {
        let hcp = ts.checkpoint();
        if ts.eat_any_word(&["has", "have", "had"]) {
            if ts.eat_phrase(&["less", "than", "half", "their", "starting", "life", "total"]) {
                return Ok(ConditionExpr::PlayerCheck {
                    player: p,
                    kind: PlayerConditionKind::LifeLessThanHalfStarting,
                });
            }
            // `<N> or (more|fewer|less|greater) cards in [their] (graveyard|library|hand)` / `at least <N> cards in ...` / `no cards in ...`
            {
                let zcp = ts.checkpoint();
                let count_op = if ts.eat_word("no") {
                    Some((CompareOp::Eq, 0))
                } else if ts.eat_phrase(&["at", "least"])
                    && let Some(n) = ts.next_number(false)
                {
                    Some((CompareOp::Ge, n))
                } else {
                    ts.restore(zcp);
                    if let Some(n) = ts.next_number(false)
                        && ts.eat_word("or")
                    {
                        if ts.eat_any_word(&["more", "greater"]) {
                            Some((CompareOp::Ge, n))
                        } else if ts.eat_any_word(&["fewer", "less"]) {
                            Some((CompareOp::Le, n))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some((op, n)) = count_op
                    && ts.eat_phrase(&["cards", "in"])
                {
                    let _ = ts.eat_word("their");
                    let stat = if ts.eat_word("graveyard") {
                        Some(PlayerStatKind::CardsInGraveyard)
                    } else if ts.eat_word("library") {
                        Some(PlayerStatKind::CardsInLibrary)
                    } else if ts.eat_word("hand") {
                        Some(PlayerStatKind::CardsInHand)
                    } else {
                        None
                    };
                    if let Some(stat) = stat {
                        return Ok(ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::PlayerStat { player: p, stat }),
                            op,
                            rhs: Box::new(ValueExpr::Const(n)),
                        });
                    }
                }
                ts.restore(zcp);
            }
            // `[at least <N>] (more|less) life than <player> [do|does|did]`
            {
                let lcp = ts.checkpoint();
                let margin = if ts.eat_phrase(&["at", "least"]) {
                    ts.next_number(false)
                } else {
                    None
                };
                let life_more = if ts.eat_phrase(&["more", "life", "than"]) {
                    Some(true)
                } else if ts.eat_phrase(&["less", "life", "than"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(is_more) = life_more
                    && let Ok(other) = try_parse(ts, parse_player_ref)
                {
                    let _ = ts.eat_any_word(&["do", "does", "did"]);
                    return Ok(build_margin_compare(
                        ValueExpr::PlayerStat {
                            player: p,
                            stat: PlayerStatKind::LifeTotal,
                        },
                        ValueExpr::PlayerStat {
                            player: other,
                            stat: PlayerStatKind::LifeTotal,
                        },
                        is_more,
                        margin,
                    ));
                }
                ts.restore(lcp);
            }
            // `[at least <N>] (more|fewer) cards in [their] hand than <player> [do|does|did]`
            {
                let hd_cp = ts.checkpoint();
                let margin = if ts.eat_phrase(&["at", "least"]) {
                    ts.next_number(false)
                } else {
                    None
                };
                let hand_more = if ts.eat_any_phrase(&[
                    &["more", "cards", "in", "their", "hand", "than"],
                    &["more", "cards", "in", "hand", "than"],
                ]) {
                    Some(true)
                } else if ts.eat_any_phrase(&[
                    &["fewer", "cards", "in", "their", "hand", "than"],
                    &["fewer", "cards", "in", "hand", "than"],
                ]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(is_more) = hand_more
                    && let Ok(other) = try_parse(ts, parse_player_ref)
                {
                    let _ = ts.eat_any_word(&["do", "does", "did"]);
                    return Ok(build_margin_compare(
                        ValueExpr::PlayerStat {
                            player: p,
                            stat: PlayerStatKind::CardsInHand,
                        },
                        ValueExpr::PlayerStat {
                            player: other,
                            stat: PlayerStatKind::CardsInHand,
                        },
                        is_more,
                        margin,
                    ));
                }
                ts.restore(hd_cp);
            }
            // `[at least <N>] (fewer|more) <flt> [in their graveyard] than <player> [do|does|did]`
            {
                let gcp = ts.checkpoint();
                let margin = if ts.eat_phrase(&["at", "least"]) {
                    ts.next_number(false)
                } else {
                    None
                };
                let is_more = if ts.eat_word("more") {
                    Some(true)
                } else if ts.eat_word("fewer") {
                    Some(false)
                } else {
                    None
                };
                if let Some(is_more) = is_more
                    && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                {
                    let ate_gy = ts.eat_phrase(&["in", "their", "graveyard"]);
                    let zone_kind = if ate_gy {
                        Some(ZoneKind::Graveyard)
                    } else {
                        flt.zones.first().map(|z| z.zone)
                    };
                    if let Some(zk) = zone_kind
                        && ts.eat_word("than")
                        && let Ok(other) = try_parse(ts, parse_player_ref)
                    {
                        let _ = ts.eat_any_word(&["do", "does", "did"]);
                        if flt.zones.is_empty() {
                            flt.zones.push(ZoneRef {
                                zone: zk,
                                owner: ZoneOwner::ThatPlayer,
                            });
                        }
                        let rhs_owner = match other {
                            PlayerRef::You => Some(ZoneOwner::You),
                            PlayerRef::TargetPlayer => Some(ZoneOwner::TargetPlayer),
                            PlayerRef::TargetOpponent => Some(ZoneOwner::TargetOpponent),
                            PlayerRef::DefendingPlayer => Some(ZoneOwner::DefendingPlayer),
                            PlayerRef::AnyOpponent => Some(ZoneOwner::Opponent),
                            PlayerRef::EachOpponent | PlayerRef::EachOtherOpponent => {
                                Some(ZoneOwner::Opponents)
                            }
                            PlayerRef::EachPlayer => Some(ZoneOwner::EachPlayer),
                            PlayerRef::AnyPlayer => Some(ZoneOwner::Any),
                            _ => None,
                        };
                        if let Some(rhs_owner) = rhs_owner {
                            let lhs_flt = flt.clone();
                            let mut rhs_flt = flt;
                            for z in &mut rhs_flt.zones {
                                z.owner = rhs_owner;
                            }
                            return Ok(build_margin_compare(
                                ValueExpr::Count(Box::new(lhs_flt)),
                                ValueExpr::Count(Box::new(rhs_flt)),
                                is_more,
                                margin,
                            ));
                        }
                    }
                }
                ts.restore(gcp);
            }
        }
        ts.restore(hcp);
    }
    // `[didn't|did not|has|have|hasn't|haven't] cast [at least <N> | <N> or more | a | an] <flt> this turn`
    {
        let ccp = ts.checkpoint();
        let negated =
            ts.eat_any_word(&["didn't", "hasn't", "haven't"]) || ts.eat_phrase(&["did", "not"]);
        let _ = !negated && ts.eat_any_word(&["has", "have"]);
        if ts.eat_word("cast") {
            let min_count = if ts.eat_phrase(&["at", "least"])
                && let Some(n) = ts.next_number(false)
            {
                u16::try_from(n.max(1)).unwrap_or(1)
            } else {
                let ncp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more"])
                {
                    u16::try_from(n.max(1)).unwrap_or(1)
                } else {
                    ts.restore(ncp);
                    1
                }
            };
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                let cond = ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::SpellCast,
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
        ts.restore(ccp);
    }
    // `[didn't|did not] <prior_action_verb> [<count>] <flt> [this way | this turn]`
    {
        let acp = ts.checkpoint();
        let negated = ts.eat_word("didn't") || ts.eat_phrase(&["did", "not"]);
        const PRIOR_VERBS: &[(&[&str], PriorActionKind)] = &[
            (&["sacrificed"], PriorActionKind::SacrificedThisWay),
            (&["sacrifice"], PriorActionKind::SacrificedThisWay),
            (&["discarded"], PriorActionKind::DiscardedThisWay),
            (&["discard"], PriorActionKind::DiscardedThisWay),
            (&["exiled"], PriorActionKind::ExiledThisWay),
            (&["exile"], PriorActionKind::ExiledThisWay),
            (&["revealed"], PriorActionKind::RevealedThisWay),
            (&["reveal"], PriorActionKind::RevealedThisWay),
            (&["milled"], PriorActionKind::MilledThisWay),
            (&["mill"], PriorActionKind::MilledThisWay),
            (&["returned"], PriorActionKind::ReturnedThisWay),
            (&["return"], PriorActionKind::ReturnedThisWay),
            (&["tapped"], PriorActionKind::TappedThisWay),
            (&["tap"], PriorActionKind::TappedThisWay),
            (&["destroyed"], PriorActionKind::DestroyedThisWay),
            (&["destroy"], PriorActionKind::DestroyedThisWay),
            (&["chose"], PriorActionKind::ChosenThisWay),
            (&["choose"], PriorActionKind::ChosenThisWay),
            (&["shuffled"], PriorActionKind::ShuffledThisWay),
            (&["shuffle"], PriorActionKind::ShuffledThisWay),
        ];
        if let Some(action) = eat_phrase_table(ts, PRIOR_VERBS) {
            let _ = ts.eat_phrase(&["at", "least"]);
            let min_count = if let Some(n) = ts.next_number(false) {
                let _ = ts.eat_phrase(&["or", "more"]);
                u16::try_from(n.max(1)).unwrap_or(1)
            } else {
                1
            };
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                {
                    let zcp = ts.checkpoint();
                    if ts.eat_word("into")
                        && let Ok(zr) = try_parse(ts, parse_zone_ref)
                    {
                        flt.zones.push(zr);
                    } else {
                        ts.restore(zcp);
                    }
                }
                if ts.eat_phrase(&["this", "turn"]) {
                    let turn_cond = match action {
                        PriorActionKind::DiscardedThisWay => Some(ConditionExpr::PlayerTurnEvent {
                            player: p,
                            event: TurnEventKind::CardDiscarded,
                            filter: Some(Box::new(flt)),
                            min_count,
                        }),
                        PriorActionKind::SacrificedThisWay => {
                            Some(ConditionExpr::SacrificedCountThisTurn {
                                player: p,
                                filter: Box::new(flt),
                                min_count,
                            })
                        }
                        _ => None,
                    };
                    if let Some(cond) = turn_cond {
                        return Ok(if negated {
                            ConditionExpr::Not(Box::new(cond))
                        } else {
                            cond
                        });
                    }
                } else if min_count == 1 && ts.eat_phrase(&["this", "way"]) {
                    let cond = ConditionExpr::PriorActionMatched {
                        action,
                        filter: Box::new(flt),
                    };
                    return Ok(if negated {
                        ConditionExpr::Not(Box::new(cond))
                    } else {
                        cond
                    });
                }
            }
        }
        ts.restore(acp);
    }
    crate::v2::value::parse_player_who_condition(ts)
}

/// Parse shared player-relative clauses (`who controls ...`, `[who was/were] dealt [combat] damage ...`,
/// `other than <controller>`, `who <cond>`) for both targeted and untargeted player subjects.
fn try_parse_player_relative_subject(ts: &mut TokenStream<'_>, p: PlayerRef) -> Option<SubjectRef> {
    let opponents_only = matches!(
        p,
        PlayerRef::AnyOpponent
            | PlayerRef::EachOpponent
            | PlayerRef::EachOtherOpponent
            | PlayerRef::TargetOpponent
            | PlayerRef::AnotherOpponent
    );
    // `<player> who controls (the most|the fewest|<N> or more|a/an) <flt>`
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["who", "controls"]) || ts.eat_phrase(&["who", "control"]) {
            if ts.eat_phrase(&["the", "most"]) || ts.eat_word("most") {
                if !matches!(p, PlayerRef::TargetPlayer | PlayerRef::TargetOpponent)
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    eat_optional_tie_suffix(ts, true);
                    let mut their_flt = flt.clone();
                    their_flt.controller = Some(ControllerRelation::ThatPlayer);
                    return Some(SubjectRef::PlayerWithCondition {
                        player: p,
                        condition: Box::new(ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::Count(Box::new(their_flt))),
                            op: CompareOp::Eq,
                            rhs: Box::new(ValueExpr::MaxPlayerCount {
                                filter: Box::new(flt),
                                opponents_only,
                            }),
                        }),
                    });
                }
            } else if ts.eat_phrase(&["the", "fewest"]) || ts.eat_word("fewest") {
                if !matches!(p, PlayerRef::TargetPlayer | PlayerRef::TargetOpponent)
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    eat_optional_tie_suffix(ts, false);
                    let mut their_flt = flt.clone();
                    their_flt.controller = Some(ControllerRelation::ThatPlayer);
                    return Some(SubjectRef::PlayerWithCondition {
                        player: p,
                        condition: Box::new(ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::Count(Box::new(their_flt))),
                            op: CompareOp::Eq,
                            rhs: Box::new(ValueExpr::MinPlayerCount {
                                filter: Box::new(flt),
                                opponents_only,
                            }),
                        }),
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
        if ts.eat_word("dealt") {
            let combat_only = ts.eat_word("combat");
            if ts.eat_phrase(&["damage", "by"]) {
                let is_self = ts.eat_tilde();
                let src_opt = if is_self {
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
                        if combat_only {
                            return Some(SubjectRef::PlayersDealtCombatDamageBy {
                                player: p,
                                source: Box::new(src),
                                this_game,
                            });
                        }
                        let pred = if is_self && this_game {
                            FilterPredicate::DealtDamageBySelfThisGame
                        } else {
                            FilterPredicate::DealtDamageBy {
                                source: Box::new(src),
                                combat_only: false,
                                this_turn: !this_game,
                            }
                        };
                        return Some(SubjectRef::PlayerWithCondition {
                            player: p,
                            condition: Box::new(ConditionExpr::SubjectMatches {
                                subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                                filter: Box::new(ObjectFilter {
                                    predicates: vec![pred],
                                    ..Default::default()
                                }),
                            }),
                        });
                    }
                }
            }
        }
        ts.restore(dcp);
    }
    // `<player> (it | ~) has dealt damage to this game` (`The Fallen`)
    {
        let fcp = ts.checkpoint();
        if (ts.eat_word("it") || ts.eat_tilde())
            && ts.eat_phrase(&["has", "dealt", "damage", "to"])
            && ts.eat_phrase(&["this", "game"])
        {
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::DealtDamageBySelfThisGame],
                        ..Default::default()
                    }),
                }),
            });
        }
        ts.restore(fcp);
    }
    // `<player> with (fewer|more) cards in hand than <player>` (`Tales of the Ancestors`)
    // `<player> with the (highest|lowest) number` (`Menacing Ogre`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_word("with") {
            if let Some(op) = eat_phrase_table(
                ts,
                &[
                    (&["fewer", "cards", "in", "hand", "than"], CompareOp::Lt),
                    (&["more", "cards", "in", "hand", "than"], CompareOp::Gt),
                ],
            ) && let Ok(reference) = try_parse(ts, parse_player_ref)
            {
                return Some(SubjectRef::PlayerWithCondition {
                    player: p,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::PlayerStatComparison {
                                stat: PlayerStatKind::CardsInHand,
                                op,
                                reference,
                            }],
                            ..Default::default()
                        }),
                    }),
                });
            }
            ts.restore(wcp);
            if ts.eat_phrase(&["with", "the", "highest", "number"]) {
                return Some(SubjectRef::PlayerWithCondition {
                    player: p,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::PlayerChoseNumber {
                                highest: true,
                                lowest: false,
                                negated: false,
                                exact_that_number: false,
                            }],
                            ..Default::default()
                        }),
                    }),
                });
            }
            if ts.eat_phrase(&["with", "the", "lowest", "number"]) {
                return Some(SubjectRef::PlayerWithCondition {
                    player: p,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::PlayerChoseNumber {
                                highest: false,
                                lowest: true,
                                negated: false,
                                exact_that_number: false,
                            }],
                            ..Default::default()
                        }),
                    }),
                });
            }
        }
        ts.restore(wcp);
    }
    // `<player> you noted for cards named <Name>` (`Cogwork Tracker`)
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["you", "noted", "for", "cards", "named"])
            && let Some(name) = parse_one_proper_card_name(ts)
        {
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::PlayerNotedForCardsNamed(name)],
                        ..Default::default()
                    }),
                }),
            });
        }
        ts.restore(ncp);
    }
    // `<player> [at random] that (~|it) didn't attack during (your|their) last combat` (`Territorial Hellkite`)
    {
        let rcp = ts.checkpoint();
        let at_random = ts.eat_phrase(&["at", "random"]);
        if ts.eat_word("that")
            && (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_phrase(&["didn't", "attack", "during"])
            && ts.eat_any_phrase(&[&["your", "last", "combat"], &["their", "last", "combat"]])
        {
            let flags = if at_random {
                FilterFlags::AT_RANDOM
            } else {
                FilterFlags::EMPTY
            };
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        flags,
                        predicates: vec![FilterPredicate::NotAttackedBySelfLastCombat],
                        ..Default::default()
                    }),
                }),
            });
        }
        ts.restore(rcp);
    }
    // `<player> that opponent is attacking` (`Tahngarth`)
    if ts.eat_phrase(&["that", "opponent", "is", "attacking"]) {
        return Some(SubjectRef::PlayerWithCondition {
            player: p,
            condition: Box::new(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::AttackingSameTargetAsOpponent],
                    ..Default::default()
                }),
            }),
        });
    }
    // `<player> chosen at random [from among your opponents]` (`Explosion of Riches`)
    if ts.eat_phrase(&["chosen", "at", "random"]) {
        let opponents_only = ts.eat_any_phrase(&[
            &["from", "among", "your", "opponents"],
            &["from", "among", "opponents"],
        ]);
        if !opponents_only {
            let _ = ts.eat_phrase(&["from", "among", "all", "players"]);
        }
        let narrowed_player = if opponents_only {
            match p {
                PlayerRef::AnyPlayer => PlayerRef::AnyOpponent,
                PlayerRef::TargetPlayer => PlayerRef::TargetOpponent,
                other => other,
            }
        } else {
            p
        };
        return Some(SubjectRef::PlayerWithCondition {
            player: narrowed_player,
            condition: Box::new(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                filter: Box::new(ObjectFilter {
                    flags: FilterFlags::AT_RANDOM,
                    ..Default::default()
                }),
            }),
        });
    }
    if ts.eat_phrase(&["dealt", "combat", "damage", "this", "way"]) {
        return Some(SubjectRef::PlayersDealtCombatDamageBy {
            player: p,
            source: Box::new(ObjectFilter::default()),
            this_game: false,
        });
    }
    // `<player> [who was|who were] dealt damage this way`
    {
        let dcp = ts.checkpoint();
        let _ = ts.eat_any_phrase(&[&["who", "was"], &["who", "were"]]);
        if ts.eat_phrase(&["dealt", "damage", "this", "way"]) {
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::DealtDamageThisWay,
                        )],
                        ..Default::default()
                    }),
                }),
            });
        }
        ts.restore(dcp);
    }
    // `<player> [who was|who were] previously dealt [combat] damage by <subj>`
    {
        let pd_cp = ts.checkpoint();
        let _ = ts.eat_any_phrase(&[&["who", "was"], &["who", "were"]]);
        if ts.eat_phrase(&["previously", "dealt"]) {
            let combat_only = ts.eat_word("combat");
            if ts.eat_phrase(&["damage", "by"])
                && let Ok(src) = try_parse(ts, parse_subject_ref)
            {
                return Some(SubjectRef::PlayerWithCondition {
                    player: p,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::PreviouslyDealtDamageBy {
                                source: Box::new(src),
                                combat_only,
                            }],
                            ..Default::default()
                        }),
                    }),
                });
            }
        }
        ts.restore(pd_cp);
    }
    // `<player> [who was|who were] dealt combat damage by <N> or more <flt> (this turn | this combat)`
    {
        let dcp = ts.checkpoint();
        let _ = ts.eat_any_phrase(&[&["who", "was"], &["who", "were"]]);
        if ts.eat_phrase(&["dealt", "combat", "damage", "by"])
            && let Some(pred) = try_eat_dealt_combat_damage_by_count_tail(ts)
        {
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![pred],
                        ..Default::default()
                    }),
                }),
            });
        }
        ts.restore(dcp);
    }
    // `<player> attacking <player>`
    if let Some(condition) = try_eat_attacking_player_cond(ts) {
        return Some(SubjectRef::PlayerWithCondition {
            player: p,
            condition: Box::new(condition),
        });
    }
    // `<player> (~ | that creature | it | you) attacked (this turn | this combat)`
    {
        let acp = ts.checkpoint();
        let attacker = if ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_phrase(&["that", "creature"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_word("you") {
            Some(SubjectRef::Player(PlayerRef::You))
        } else {
            None
        };
        if let Some(attacker) = attacker
            && ts.eat_word("attacked")
        {
            let this_combat = ts.eat_phrase(&["this", "combat"]);
            let this_turn = !this_combat && ts.eat_phrase(&["this", "turn"]);
            if this_combat || this_turn {
                let mut predicates = vec![FilterPredicate::AttackedPlayerThisTurn(
                    PlayerRef::ThatPlayer,
                )];
                let flags = if this_combat {
                    predicates.push(FilterPredicate::AttackedThisCombat);
                    FilterFlags::EMPTY
                } else {
                    FilterFlags::ATTACKED_THIS_TURN
                };
                return Some(SubjectRef::PlayerWithCondition {
                    player: p,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(attacker),
                        filter: Box::new(ObjectFilter {
                            flags,
                            predicates,
                            ..Default::default()
                        }),
                    }),
                });
            }
        }
        ts.restore(acp);
    }
    // `<player> other than (<controller> | <player_ref>)`
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["other", "than"]) {
            if let Some(of) = try_parse_controller_of_subject(ts) {
                return Some(SubjectRef::PlayerOtherThanController {
                    player: p,
                    of: Box::new(of),
                });
            }
            if let Ok(excluded_p) = try_parse(ts, parse_player_ref) {
                return Some(SubjectRef::PlayerWithCondition {
                    player: p,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::Exclude(Box::new(
                                SubjectRef::Player(excluded_p),
                            ))],
                            ..Default::default()
                        }),
                    }),
                });
            }
        }
        ts.restore(ocp);
    }
    // `<player> who <cond>` and `<player> whose <cond>` (after `PlayerWhoControls` and `PlayersDealtCombatDamageBy` fail/fall through)
    {
        let wcp = ts.checkpoint();
        if ts.eat_word("who")
            && let Ok(condition) = try_parse(ts, parse_extended_player_who_condition)
        {
            let condition = eat_player_with_condition_tails(ts, condition);
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(condition),
            });
        }
        ts.restore(wcp);
        if ts.eat_word("whose")
            && let Ok(condition) = try_parse(ts, parse_player_whose_condition)
        {
            let condition = eat_player_with_condition_tails(ts, condition);
            return Some(SubjectRef::PlayerWithCondition {
                player: p,
                condition: Box::new(condition),
            });
        }
        ts.restore(wcp);
    }
    None
}

fn parse_target_player_tail(
    ts: &mut TokenStream<'_>,
    opponent_only: bool,
    count: TargetCount,
    another: bool,
) -> SubjectRef {
    if count == TargetCount::Exact(1) && ts.eat_phrase(&["whose", "turn", "it", "is"]) {
        return SubjectRef::Player(if opponent_only {
            PlayerRef::Targeted {
                scope: PlayerTargetScope::Opponent,
                count: PlayerTargetCount::One,
                filter: PlayerTargetFilter::WhoseTurnItIs,
            }
        } else {
            PlayerRef::Targeted {
                scope: PlayerTargetScope::AnyPlayer,
                count: PlayerTargetCount::One,
                filter: PlayerTargetFilter::WhoseTurnItIs,
            }
        });
    }
    if count == TargetCount::AnyNumber
        && !opponent_only
        && ts.eat_phrase(&["other", "than", "that", "player"])
    {
        return SubjectRef::Player(PlayerRef::Targeted {
            scope: PlayerTargetScope::AnyPlayer,
            count: PlayerTargetCount::AnyNumber,
            filter: PlayerTargetFilter::OtherThanThatPlayer,
        });
    }
    let target_player = || SubjectRef::TargetPlayer {
        opponent_only,
        count,
    };
    let p = if opponent_only {
        PlayerRef::TargetOpponent
    } else {
        PlayerRef::TargetPlayer
    };
    let rel_cp = ts.checkpoint();
    if let Some(rel) = try_parse_player_relative_subject(ts, p) {
        if count == TargetCount::Exact(1) {
            return rel;
        }
        if let SubjectRef::PlayerWithCondition { condition, .. } = rel {
            return SubjectRef::TargetPlayersWithCondition {
                count,
                opponent_only,
                condition,
            };
        }
        ts.restore(rel_cp);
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
fn try_parse_top_cards_of_zone(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let tcp = ts.checkpoint();
    if ts.eat_phrase(&["the", "top"]) {
        let cnt = ts.next_number(false).unwrap_or(1);
        if (ts.eat_word("card") || ts.eat_word("cards"))
            && ts.eat_word("of")
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Some(SubjectRef::Counted {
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
    None
}

pub fn parse_subject_ref(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    if let Some(top_subj) = try_parse_top_cards_of_zone(ts) {
        return Ok(top_subj);
    }
    // `the controller of the last <source filter> that dealt [combat] damage to <player> this turn` (e.g. Suffocation).
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "controller", "of", "the", "last"])
            && let Ok(mut src_flt) = try_parse(ts, parse_object_filter)
        {
            let mut extracted: Option<(PlayerRef, bool)> = None;
            if let Some(pos) = src_flt.predicates.iter().position(|p| {
                matches!(
                    p,
                    FilterPredicate::DealtDamageToPlayer { .. }
                        | FilterPredicate::DealtDamageToSubjectThisTurn(_)
                )
            }) {
                match src_flt.predicates.remove(pos) {
                    FilterPredicate::DealtDamageToPlayer {
                        player,
                        combat_only,
                    } => {
                        extracted = Some((player, combat_only));
                    }
                    FilterPredicate::DealtDamageToSubjectThisTurn(subj) => {
                        if let SubjectRef::Player(p) = *subj {
                            extracted = Some((p, false));
                        }
                    }
                    _ => {}
                }
            } else {
                let dcp = ts.checkpoint();
                if ts.eat_phrase(&["that", "dealt"]) {
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "to"])
                        && let Ok(p) = try_parse(ts, parse_player_ref)
                        && ts.eat_phrase(&["this", "turn"])
                    {
                        extracted = Some((p, combat_only));
                    } else {
                        ts.restore(dcp);
                    }
                }
            }
            if let Some((recipient, combat_only)) = extracted {
                return Ok(SubjectRef::LastDamageSourceController {
                    source: Box::new(src_flt),
                    recipient,
                    combat_only,
                });
            }
        }
        ts.restore(cp);
    }
    // Definite plural `the cards from <zone>` (e.g. Head Games, Jester's Mask) denotes all cards in that zone.
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "cards", "from"])
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Ok(SubjectRef::All(Box::new(ObjectFilter {
                zones: vec![zone],
                any_card: true,
                ..ObjectFilter::default()
            })));
        }
        ts.restore(cp);
    }
    if ts.eat_phrase(&["granting", "source"]) {
        return Ok(SubjectRef::GrantingSource);
    }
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
        if ts.eat_word("and") {
            let up_to = ts.eat_phrase(&["up", "to"]);
            if let Some(n) = ts.next_number(false)
                && n >= 1
            {
                let other = ts.eat_word("other");
                if let Ok(mut extra) = try_parse(ts, parse_object_filter)
                    && is_safe_compound_follow(ts)
                {
                    if other {
                        extra.flags = extra.flags.union(FilterFlags::EXCLUDE_SELF);
                    }
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::SelfObject,
                        SubjectRef::Counted {
                            filter: Box::new(extra),
                            count: CountSpec {
                                count: ValueExpr::Const(n),
                                up_to,
                                any_number: false,
                            },
                        },
                    ]));
                }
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
    let any_target_obj_types = || {
        CardTypeMask::CREATURE
            .union(CardTypeMask::PLANESWALKER)
            .union(CardTypeMask::BATTLE)
    };
    if ts.eat_phrase(&["any", "other", "target"]) {
        if let Some(p) = super::try_eat_of_player_choice(ts) {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::PlayerWithCondition {
                    player: PlayerRef::TargetPlayer,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::OfPlayerChoice(p)],
                            ..Default::default()
                        }),
                    }),
                },
                SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: any_target_obj_types(),
                        flags: FilterFlags::EXCLUDE_SELF,
                        predicates: vec![FilterPredicate::OfPlayerChoice(p)],
                        ..Default::default()
                    }),
                    count: TargetCount::Exact(1),
                    another: true,
                },
            ]));
        }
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
    if ts.eat_phrase(&["one", ",", "two", ",", "or", "three", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::Range(1, 3),
            another: false,
        });
    }
    if ts.eat_phrase(&["up", "to", "three", "targets"]) {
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
    if ts.eat_phrase(&["one", "or", "two", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::Range(1, 2),
            another: false,
        });
    }
    if ts.eat_phrase(&["up", "to", "two", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::UpTo(2),
            another: false,
        });
    }
    if ts.eat_phrase(&["one", "or", "two", "other", "targets"]) {
        return Ok(SubjectRef::AnyTargetCounted {
            count: TargetCount::Range(1, 2),
            another: true,
        });
    }
    if ts.eat_phrase(&["up", "to", "two", "other", "targets"]) {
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
        if let Some(p) = super::try_eat_of_player_choice(ts) {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::PlayerWithCondition {
                    player: PlayerRef::TargetPlayer,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::OfPlayerChoice(p)],
                            ..Default::default()
                        }),
                    }),
                },
                SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: any_target_obj_types(),
                        predicates: vec![FilterPredicate::OfPlayerChoice(p)],
                        ..Default::default()
                    }),
                    count: TargetCount::Exact(1),
                    another: false,
                },
            ]));
        }
        // `any target that isn't a <subtype | commander>`
        let ex_cp = ts.checkpoint();
        if ts.eat_phrase(&["that", "isn't"]) && ts.eat_any_word(&["a", "an"]) {
            let ex_flt = if ts.eat_word("commander") {
                Some(ObjectFilter {
                    any_types: any_target_obj_types(),
                    flags: FilterFlags::NOT_COMMANDER,
                    ..Default::default()
                })
            } else {
                super::try_eat_subtype(ts).map(|sub| ObjectFilter {
                    any_types: any_target_obj_types(),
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
        // `any target other than <subj>`
        let oth_cp = ts.checkpoint();
        if ts.eat_phrase(&["other", "than"])
            && let Ok(excl_subj) = try_parse(ts, parse_subject_ref)
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::PlayerWithCondition {
                    player: PlayerRef::TargetPlayer,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::Exclude(Box::new(excl_subj.clone()))],
                            ..Default::default()
                        }),
                    }),
                },
                SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: any_target_obj_types(),
                        predicates: vec![FilterPredicate::Exclude(Box::new(excl_subj))],
                        ..Default::default()
                    }),
                    count: TargetCount::Exact(1),
                    another: false,
                },
            ]));
        }
        ts.restore(oth_cp);
        // `any target that (was|has been) dealt [combat] damage this turn`
        {
            let dmg_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["that", "was", "dealt"], &["that", "has", "been", "dealt"]]) {
                let combat_only = ts.eat_word("combat");
                if ts.eat_phrase(&["damage", "this", "turn"]) {
                    let obj_preds = if combat_only {
                        vec![FilterPredicate::DealtCombatDamageThisTurn]
                    } else {
                        Vec::new()
                    };
                    return Ok(SubjectRef::Compound(vec![
                        SubjectRef::PlayerWithCondition {
                            player: PlayerRef::TargetPlayer,
                            condition: Box::new(ConditionExpr::PlayerCheck {
                                player: PlayerRef::ThatPlayer,
                                kind: PlayerConditionKind::DealtDamageThisTurn { combat_only },
                            }),
                        },
                        SubjectRef::TargetObject {
                            filter: Box::new(ObjectFilter {
                                any_types: any_target_obj_types(),
                                flags: FilterFlags::DEALT_DAMAGE_THIS_TURN,
                                predicates: obj_preds,
                                ..Default::default()
                            }),
                            count: TargetCount::Exact(1),
                            another: false,
                        },
                    ]));
                }
            }
            ts.restore(dmg_cp);
        }
        {
            let nm_cp = ts.checkpoint();
            if ts.eat_phrase(&["whose", "name", "begins", "with"])
                && parse_same_letter_as_exiled_card(ts)
            {
                return Ok(SubjectRef::Compound(vec![
                    SubjectRef::TargetObject {
                        filter: Box::new(ObjectFilter {
                            any_types: any_target_obj_types(),
                            predicates: vec![FilterPredicate::NameBeginsWithSameLetterAsExiled],
                            ..Default::default()
                        }),
                        count: TargetCount::Exact(1),
                        another: false,
                    },
                    SubjectRef::PlayerWithCondition {
                        player: PlayerRef::TargetPlayer,
                        condition: Box::new(ConditionExpr::SubjectMatches {
                            subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                            filter: Box::new(ObjectFilter {
                                predicates: vec![FilterPredicate::NameBeginsWithSameLetterAsExiled],
                                ..Default::default()
                            }),
                        }),
                    },
                ]));
            }
            ts.restore(nm_cp);
        }
        // `any target without a hat` (`Goblin Girder Gang`)
        if ts.eat_phrase(&["without", "a", "hat"]) {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: any_target_obj_types(),
                        predicates: vec![FilterPredicate::HasHat { negated: true }],
                        ..Default::default()
                    }),
                    count: TargetCount::Exact(1),
                    another: false,
                },
                SubjectRef::PlayerWithCondition {
                    player: PlayerRef::TargetPlayer,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::HasHat { negated: true }],
                            ..Default::default()
                        }),
                    }),
                },
            ]));
        }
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
    if ts.eat_any_phrase(&[
        &["enchanted", "permanent"],
        &["enchanted", "land"],
        &["enchanted", "artifact"],
        &["enchanted", "enchantment"],
        &["enchanted", "planeswalker"],
        &["enchanted", "battle"],
        &["enchanted", "vehicle"],
        &["enchanted", "wall"],
        &["enchanted", "forest"],
        &["enchanted", "island"],
        &["enchanted", "mountain"],
        &["enchanted", "plains"],
        &["enchanted", "swamp"],
    ]) {
        let _ = ts.eat_word("creature");
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EnchantedPermanent));
    }
    if ts.eat_phrase(&["enchanted", "library"]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EnchantedLibrary));
    }
    if ts.eat_phrase(&["the", "second", "permanent"]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::SecondPermanent));
    }
    if ts.eat_phrase(&["the", "moved", "counter"]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::MovedCounter));
    }
    if ts.eat_phrase(&["each", "creature", "in", "that", "band"]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::EachCreatureInThatBand));
    }
    if ts.eat_phrase(&["the", "player", "with", "the", "lowest", "result"]) {
        return Ok(SubjectRef::Player(PlayerRef::PlayerWithLowestDieResult));
    }
    // Named challenge-deck boss permanent (`Xenagos Ascended` in Defeat a God).
    if ts.eat_phrase(&["xenagos", "ascended"]) {
        return Ok(SubjectRef::Group(Box::new(ObjectFilter {
            predicates: vec![FilterPredicate::Named("Xenagos Ascended".to_owned())],
            ..Default::default()
        })));
    }
    if ts.eat_phrase(&["this", "boss"]) {
        return Ok(SubjectRef::SelfObject);
    }
    if ts.eat_phrase(&["both", "of", "them"]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::Them));
    }
    if ts.eat_any_phrase(&[
        &["the", "first", "creature", "they", "chose"],
        &["the", "first", "creature", "you", "chose"],
        &["the", "first", "creature", "chosen"],
    ]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::FirstCreature));
    }
    if ts.eat_any_phrase(&[
        &["the", "second", "creature", "they", "chose"],
        &["the", "second", "creature", "you", "chose"],
        &["the", "second", "creature", "chosen"],
    ]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::SecondCreature));
    }
    if ts.eat_any_phrase(&[
        &["the", "token", "they", "created"],
        &["the", "token", "you", "created"],
    ]) {
        return Ok(SubjectRef::Anaphora(AnaphoraRef::ThatToken));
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
            Some(TargetCount::Range(1, 2))
        } else if ts.eat_phrase(&["one", "or", "more"]) {
            Some(TargetCount::OneOrMore)
        } else if ts.eat_phrase(&["any", "number", "of"]) {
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
            Some(TargetCount::Range(1, 3))
        } else if ts.eat_word("another") {
            another = true;
            Some(TargetCount::Exact(1))
        } else if ts.eat_word("x") {
            Some(TargetCount::VariableX)
        } else if ts.eat_word("y") {
            Some(TargetCount::NamedVariable('Y'))
        } else if ts.eat_word("z") {
            Some(TargetCount::NamedVariable('Z'))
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
                if ts.eat_any_phrase(&[&["or", "suspended", "card"], &["or", "suspended", "cards"]])
                {
                    let mut susp_flt = ObjectFilter {
                        any_card: true,
                        flags: FilterFlags::SUSPENDED,
                        ..Default::default()
                    };
                    super::post_modifiers::parse_filter_post_modifiers(ts, &mut susp_flt)?;
                    return Ok(SubjectRef::TargetObject {
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::AnyOf(vec![flt, susp_flt])],
                            ..Default::default()
                        }),
                        count,
                        another,
                    });
                }
                let first_target = SubjectRef::TargetObject {
                    filter: Box::new(flt),
                    count,
                    another,
                };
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
                    // Disjunctive single target `target activated ability, triggered ability, or noncreature spell`
                    // (`Louisoix's Sacrifice`, `Tale's End`): fold into `FilterPredicate::AnyOf` on the single
                    // `TargetObject` rather than pushing a second conjunctive target into `SubjectRef::Compound`.
                    {
                        let com_or_cp = ts.checkpoint();
                        if targets.len() == 1
                            && had_comma
                            && !had_conj
                            && ts.eat_word("or")
                            && !ts.peek_word().is_some_and(is_clause_verb_word)
                            && let Ok(flt2) = try_parse(ts, parse_object_filter)
                            && is_safe_compound_follow(ts)
                            && let Some(SubjectRef::TargetObject { filter, .. }) =
                                targets.first_mut()
                        {
                            let prev = std::mem::take(filter.as_mut());
                            let branches = if prev
                                == (ObjectFilter {
                                    predicates: prev.predicates.clone(),
                                    ..Default::default()
                                })
                                && prev.predicates.len() == 1
                                && matches!(prev.predicates[0], FilterPredicate::AnyOf(_))
                            {
                                match prev.predicates.into_iter().next() {
                                    Some(FilterPredicate::AnyOf(mut bs)) => {
                                        bs.push(flt2);
                                        bs
                                    }
                                    _ => vec![flt2],
                                }
                            } else {
                                vec![prev, flt2]
                            };
                            **filter = ObjectFilter {
                                predicates: vec![FilterPredicate::AnyOf(branches)],
                                ..Default::default()
                            };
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
                        if let [SubjectRef::TargetObject { filter, .. }] = targets.as_mut_slice() {
                            let first = std::mem::take(filter.as_mut());
                            filter
                                .predicates
                                .push(FilterPredicate::AnyOf(vec![first, flt2]));
                        } else {
                            targets.push(SubjectRef::TargetObject {
                                filter: Box::new(flt2),
                                count,
                                another,
                            });
                        }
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

    // `your commander`, `one of your commanders`, `their hand`, `your hand`, `that player's hand`
    if ts.eat_phrase(&["one", "of", "your", "commanders"]) {
        return Ok(SubjectRef::Counted {
            filter: Box::new(ObjectFilter {
                flags: FilterFlags::IS_COMMANDER,
                owner: Some(ControllerRelation::OwnerYou),
                ..Default::default()
            }),
            count: crate::v2::ir::CountSpec {
                count: ValueExpr::Const(1),
                up_to: false,
                any_number: false,
            },
        });
    }
    if ts.eat_phrase(&["your", "commander"]) {
        return Ok(SubjectRef::Group(Box::new(ObjectFilter {
            flags: FilterFlags::IS_COMMANDER,
            owner: Some(ControllerRelation::OwnerYou),
            ..Default::default()
        })));
    }
    if ts.eat_phrase(&["your", "ring-bearer"]) {
        return Ok(SubjectRef::Group(Box::new(ObjectFilter {
            subtypes: vec!["Ring-bearer".to_owned()],
            controller: Some(ControllerRelation::You),
            ..Default::default()
        })));
    }
    let hand_owner = if ts.eat_any_phrase(&[&["their", "hand"], &["that", "player's", "hand"]]) {
        Some(PlayerRef::ThatPlayer)
    } else if ts.eat_phrase(&["your", "hand"]) {
        Some(PlayerRef::You)
    } else if ts.eat_any_phrase(&[
        &["enchanted", "player's", "hand"],
        &["enchanted", "opponent's", "hand"],
    ]) {
        Some(PlayerRef::EnchantedPlayer)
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
            let had_all = ts.eat_word("all");
            if (had_comma || had_and)
                && (had_all || had_and)
                && let Ok(next_flt) = try_parse(ts, parse_object_filter)
                && !next_flt.is_empty()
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

    // Strictly-typed `the player [or planeswalker | , planeswalker, or battle] that creature is attacking`
    // MUST run before `parse_player_ref` so `the player` does not greedily consume the head.
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["the", "player"]) {
            let attacked_pw = if ts.eat_comma()
                && ts.eat_word("planeswalker")
                && ts.eat_comma()
                && ts.eat_phrase(&["or", "battle"])
            {
                Some(true)
            } else if ts.eat_phrase(&["or", "planeswalker"]) {
                Some(false)
            } else {
                None
            };
            if ts.eat_phrase(&["that", "creature", "is", "attacking"])
                || ts.eat_phrase(&["it", "is", "attacking"])
                || ts.eat_phrase(&["it's", "attacking"])
            {
                return Ok(match attacked_pw {
                    Some(include_battles) => {
                        SubjectRef::AttackedPlayerOrPlaneswalker { include_battles }
                    }
                    None => SubjectRef::Player(PlayerRef::DefendingPlayer),
                });
            }
        }
        ts.restore(acp);
    }

    // Strictly-typed `a random [other] (opponent|player)` (e.g. `Alexander, Ship's Fool`).
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "random"]) {
            let random_player = if ts.eat_phrase(&["other", "opponent"]) {
                Some(PlayerRef::EachOtherOpponent)
            } else if ts.eat_phrase(&["other", "player"]) {
                Some(PlayerRef::EachOtherPlayer)
            } else if ts.eat_word("opponent") {
                Some(PlayerRef::AnyOpponent)
            } else if ts.eat_word("player") {
                Some(PlayerRef::AnyPlayer)
            } else {
                None
            };
            if let Some(player) = random_player {
                return Ok(SubjectRef::PlayerWithCondition {
                    player,
                    condition: Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                        filter: Box::new(ObjectFilter {
                            flags: FilterFlags::AT_RANDOM,
                            ..Default::default()
                        }),
                    }),
                });
            }
        }
        ts.restore(rcp);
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
                    && ts.eat_phrase(&["and", "each", "opponent", "who"])
                    && let Ok(cond) = try_parse(ts, parse_extended_player_who_condition)
                {
                    let cond = eat_player_with_condition_tails(ts, cond);
                    let next_is_singular_clause_verb = ts.peek_word().is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "draws"
                                | "loses"
                                | "gains"
                                | "discards"
                                | "sacrifices"
                                | "exiles"
                                | "creates"
                                | "puts"
                                | "reveals"
                                | "shuffles"
                                | "searches"
                                | "chooses"
                                | "returns"
                                | "mills"
                                | "pays"
                                | "takes"
                                | "gets"
                                | "has"
                                | "is"
                        )
                    });
                    if !next_is_singular_clause_verb {
                        return Ok(SubjectRef::Compound(vec![
                            SubjectRef::Player(PlayerRef::You),
                            SubjectRef::PlayerWithCondition {
                                player: PlayerRef::EachOpponent,
                                condition: Box::new(cond),
                            },
                        ]));
                    }
                }
                ts.restore(ycp);
                if p == PlayerRef::You
                    && ts.eat_word("and")
                    && let Ok(p2) = try_parse(ts, parse_player_ref)
                    && p2 != PlayerRef::You
                {
                    let second =
                        try_parse_player_relative_subject(ts, p2).unwrap_or(SubjectRef::Player(p2));
                    if is_safe_compound_follow(ts)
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
                                    | "bid"
                            )
                        })
                    {
                        return Ok(SubjectRef::Compound(vec![SubjectRef::Player(p), second]));
                    }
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
            // Support `<player> (or|and/or) a/an/another <object_filter>` (`you or another permanent you control`, `you or permanents you control`)
            let ocp = ts.checkpoint();
            if ts.eat_any_word(&["or", "and/or"])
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
                &["of", "those", "lands"],
                &["of", "those", "artifacts"],
                &["of", "those", "enchantments"],
                &["of", "those", "planeswalkers"],
                &["of", "those", "copies"],
                &["of", "those", "tokens"],
                &["of", "the", "other", "creatures"],
                &["of", "the", "other", "permanents"],
                &["of", "the", "other", "cards"],
                &["of", "the", "copies"],
                &["of", "the", "tokens"],
                &["of", "the", "chosen", "cards"],
                &["of", "the", "chosen", "creatures"],
                &["of", "the", "chosen", "permanents"],
                &["of", "those"],
            ]) {
                if let Some(chooser) = super::try_eat_of_player_choice(ts) {
                    return Ok(SubjectRef::Counted {
                        filter: Box::new(ObjectFilter {
                            predicates: vec![
                                FilterPredicate::AmongPriorCards,
                                FilterPredicate::OfPlayerChoice(chooser),
                            ],
                            ..Default::default()
                        }),
                        count: CountSpec {
                            count: ValueExpr::Const(n),
                            up_to: false,
                            any_number: false,
                        },
                    });
                }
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

    if ts.eat_phrase(&["the", "last", "chosen", "card"]) {
        return Ok(SubjectRef::LastChosenCard);
    }
    if ts.eat_phrase(&["the", "cards", "you", "dropped"]) {
        return Ok(SubjectRef::DroppedCards);
    }
    if ts.eat_phrase(&[
        "the",
        "closest",
        "permanent",
        "the",
        "finger",
        "points",
        "to",
    ]) {
        return Ok(SubjectRef::ClosestPermanentPointedTo);
    }
    {
        let cr_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "exiled", "cards", "used", "to", "craft"],
            &["the", "exiled", "card", "used", "to", "craft"],
            &["exiled", "cards", "used", "to", "craft"],
        ]) && (ts.eat_word("it") || ts.eat_tilde())
        {
            return Ok(SubjectRef::ExiledCardsUsedToCraft);
        }
        ts.restore(cr_cp);
    }

    // Strictly-typed anaphora references (including `that permanent or player`)
    if ts.eat_phrase(&["that", "permanent", "or", "player"]) {
        return Ok(SubjectRef::Compound(vec![
            SubjectRef::Anaphora(AnaphoraRef::ThatPermanent),
            SubjectRef::Player(PlayerRef::AnyPlayer),
        ]));
    }
    let is_copies_word = ts.peek_phrase(&["the", "copies"]) || ts.peek_phrase(&["those", "copies"]);
    let anaph_start = ts.pos;
    if let Some(an) = parse_anaphora(ts) {
        let anaph_end = ts.pos;
        if ts.eat_phrase(&["and/or", "players"]) || ts.eat_phrase(&["or", "players"]) {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Anaphora(an),
                SubjectRef::Player(PlayerRef::EachPlayer),
            ]));
        }
        // Anaphora with trailing restrictive filter modifier (`those creatures with flying`,
        // `the chosen permanents you control`, `the copy they control`, `the copies you control`)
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
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::CreatedThisWay,
                    )],
                    ..Default::default()
                },
                AnaphoraRef::TheCopies if is_copies_word => ObjectFilter {
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::CreatedThisWay,
                    )],
                    ..Default::default()
                },
                AnaphoraRef::TheCopies => ObjectFilter {
                    any_permanent: true,
                    token: Some(true),
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::CreatedThisWay,
                    )],
                    ..Default::default()
                },
                AnaphoraRef::SameTarget => {
                    let mut flt = ObjectFilter {
                        predicates: vec![FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ChosenThisWay,
                        )],
                        ..Default::default()
                    };
                    let slice = &ts.tokens[anaph_start..anaph_end];
                    let has_or = slice.iter().any(
                        |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("or")),
                    );
                    if !has_or && let Some(TokenKind::Word(last)) = slice.last().map(|t| &t.kind) {
                        match last.to_ascii_lowercase().as_str() {
                            "card" | "cards" => flt.any_card = true,
                            "creature" | "creatures" => flt.any_types = CardTypeMask::CREATURE,
                            "permanent" | "permanents" => flt.any_permanent = true,
                            "land" | "lands" => flt.any_types = CardTypeMask::LAND,
                            "artifact" | "artifacts" => flt.any_types = CardTypeMask::ARTIFACT,
                            "enchantment" | "enchantments" => {
                                flt.any_types = CardTypeMask::ENCHANTMENT;
                            }
                            "spell" | "spells" => flt.any_spell = true,
                            "token" | "tokens" => {
                                flt.any_permanent = true;
                                flt.token = Some(true);
                            }
                            _ => {}
                        }
                    }
                    flt
                }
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
            if ts.eat_word("and") {
                let up_to = ts.eat_phrase(&["up", "to"]);
                if let Some(n) = ts.next_number(false)
                    && n >= 1
                {
                    let other = ts.eat_word("other");
                    if let Ok(mut extra) = try_parse(ts, parse_object_filter)
                        && is_safe_compound_follow(ts)
                    {
                        if other {
                            extra.flags = extra.flags.union(FilterFlags::EXCLUDE_SELF);
                        }
                        return Ok(SubjectRef::Compound(vec![
                            SubjectRef::Anaphora(an),
                            SubjectRef::Counted {
                                filter: Box::new(extra),
                                count: CountSpec {
                                    count: ValueExpr::Const(n),
                                    up_to,
                                    any_number: false,
                                },
                            },
                        ]));
                    }
                }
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
                predicates: vec![FilterPredicate::OfPlayerChoice(chooser)],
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
        // 0 = "and", 1 = "or", 2 = "and/or"
        let mut conj_kind: Option<u8> = None;
        loop {
            let icp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let cur_conj = if ts.eat_word("and/or") {
                Some(2u8)
            } else if ts.eat_word("and") {
                Some(0u8)
            } else if ts.eat_word("or") {
                Some(1u8)
            } else {
                None
            };
            if (had_comma || cur_conj.is_some())
                && ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an"))
                && let Ok(next_flt) = try_parse(ts, parse_object_filter)
            {
                if let Some(ck) = cur_conj {
                    conj_kind = Some(ck);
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
        if let Some(ck) = conj_kind
            && items.len() >= 2
        {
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
            } else if let Some(SubjectRef::Group(last_flt)) = items.last() {
                // When the final item's `parse_object_filter` already consumed a trailing
                // shared controller/owner/zone modifier (e.g., `an artifact, a creature, and a
                // land from among the permanents controlled by the player to their left`),
                // distribute that modifier to preceding bare items that lack one of their own.
                let last_ctrl_preds: Vec<_> = last_flt
                    .predicates
                    .iter()
                    .filter(|p| {
                        matches!(
                            p,
                            FilterPredicate::ControlledByPlayerRef(_)
                                | FilterPredicate::AmongPriorCards
                        )
                    })
                    .cloned()
                    .collect();
                let last_ctrl = last_flt.controller;
                let last_owner = last_flt.owner;
                let last_zones = last_flt.zones.clone();
                let has_trailing_scope = last_ctrl.is_some()
                    || last_owner.is_some()
                    || !last_zones.is_empty()
                    || !last_ctrl_preds.is_empty();
                let earlier_bare = items[..items.len() - 1].iter().all(|item| {
                    matches!(
                        item,
                        SubjectRef::Group(f)
                            if f.controller.is_none()
                                && f.owner.is_none()
                                && f.zones.is_empty()
                                && !f.predicates.iter().any(|p| {
                                    matches!(
                                        p,
                                        FilterPredicate::ControlledByPlayerRef(_)
                                            | FilterPredicate::AmongPriorCards
                                    )
                                })
                    )
                });
                if has_trailing_scope && earlier_bare {
                    let prefix_len = items.len() - 1;
                    for item in &mut items[..prefix_len] {
                        if let SubjectRef::Group(item_flt) = item {
                            item_flt.controller = last_ctrl;
                            item_flt.owner = last_owner;
                            item_flt.zones.extend(last_zones.iter().copied());
                            item_flt.predicates.extend(last_ctrl_preds.iter().cloned());
                        }
                    }
                }
            }
            if ck == 2
                || items.len() >= 3
                || !shared.is_empty()
                || is_safe_compound_follow(ts)
                || ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and"))
            {
                return Ok(match ck {
                    0 => SubjectRef::Compound(items),
                    1 => SubjectRef::CompoundChoice {
                        items,
                        and_or: false,
                    },
                    _ => SubjectRef::CompoundChoice {
                        items,
                        and_or: true,
                    },
                });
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
    // `<flt> or the top card of <zone>` (`Eladamri`) and `<flt> or <anaphora>` (`Cloak and Dagger`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["or", "the", "top", "card", "of"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Group(Box::new(flt)),
                SubjectRef::TopCardOf(zref),
            ]));
        }
        ts.restore(ocp);
        if ts.eat_word("or")
            && let Some(anaph) = parse_anaphora(ts)
            && is_safe_compound_follow(ts)
        {
            return Ok(SubjectRef::Compound(vec![
                SubjectRef::Group(Box::new(flt)),
                SubjectRef::Anaphora(anaph),
            ]));
        }
        ts.restore(ocp);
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

pub(crate) fn is_safe_compound_follow(ts: &TokenStream<'_>) -> bool {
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
    if ts.eat_phrase(&["granting", "source"]) && is_safe_compound_follow(ts) {
        return Ok(SubjectRef::GrantingSource);
    }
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
    if let Some(top_subj) = try_parse_top_cards_of_zone(ts) {
        return Ok(top_subj);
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
                &["the", "other", "cards", "they", "revealed", "this", "way"],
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
            AnaphoraRef::ReturnedObject,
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
                &["that", "attacking", "creature"],
                &["that", "blocking", "creature"],
                &["that", "blocked", "creature"],
                &["that", "artifact", "creature"],
                &["that", "enchantment", "creature"],
                &["the", "other", "attacking", "creature"],
                &["the", "other", "blocking", "creature"],
            ],
            AnaphoraRef::ThatCreature,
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
    // Event-referring anaphora (`the creature that died`, `the creature that attacked`, `the permanent that entered`)
    // Guarded against `this turn` / `this way` / `last turn` / `you` so general object filters keep handling those.
    {
        let ecp = ts.checkpoint();
        let ev_anaph = if ts.eat_any_phrase(&[
            &["the", "creature", "that", "died"],
            &["the", "creature", "that", "entered"],
            &["the", "creature", "that", "attacked"],
            &["the", "creature", "that", "blocked"],
        ]) {
            Some(AnaphoraRef::ThatCreature)
        } else if ts.eat_phrase(&["the", "creatures", "that", "attacked"]) {
            Some(AnaphoraRef::ThoseCreatures)
        } else if ts.eat_any_phrase(&[
            &["the", "permanent", "that", "died"],
            &["the", "permanent", "that", "entered"],
        ]) {
            Some(AnaphoraRef::ThatPermanent)
        } else {
            None
        };
        if let Some(a) = ev_anaph {
            let blocked = matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Tilde))
                || ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "this"
                            | "under"
                            | "the"
                            | "you"
                            | "last"
                            | "or"
                            | "it"
                            | "an"
                            | "a"
                            | "during"
                            | "alone"
                            | "another"
                            | "that"
                    )
                });
            if blocked {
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
        (&[&["the", "first", "creature"]], AnaphoraRef::FirstCreature),
        (
            &[&["the", "second", "creature"]],
            AnaphoraRef::SecondCreature,
        ),
        (
            &[
                &["the", "targeted", "creature"],
                &["the", "creature", "dealt", "damage"],
                &["that", "artifact", "creature"],
                &["that", "creature"],
                &["that", "host"],
            ],
            AnaphoraRef::ThatCreature,
        ),
        (
            &[
                &["that", "card", "or", "creature"],
                &["that", "creature", "or", "card"],
                &["that", "nonland", "card"],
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
    if ts.peek_phrase(&["the", "creature"])
        && match ts.peek_n(2).map(|t| &t.kind) {
            None
            | Some(
                TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon | TokenKind::Colon,
            ) => true,
            Some(TokenKind::Word(w)) => matches!(
                w.to_ascii_lowercase().as_str(),
                "dies"
                    | "attacks"
                    | "blocks"
                    | "deals"
                    | "can't"
                    | "cannot"
                    | "can"
                    | "becomes"
                    | "gets"
                    | "gains"
                    | "loses"
                    | "has"
                    | "doesn't"
                    | "didn't"
                    | "is"
                    | "isn't"
                    | "was"
                    | "wasn't"
                    | "phases"
                    | "would"
                    | "must"
                    | "may"
                    | "fights"
                    | "enters"
                    | "leaves"
                    | "untaps"
                    | "taps"
                    | "remains"
                    | "returns"
                    | "regenerates"
                    | "and"
                    | "or"
                    | "to"
                    | "onto"
                    | "into"
                    | "under"
                    | "until"
                    | "instead"
                    | "unless"
                    | "if"
            ),
            _ => false,
        }
    {
        ts.eat_phrase(&["the", "creature"]);
        return Some(AnaphoraRef::ThatCreature);
    }
    {
        let ncp = ts.checkpoint();
        if ts.eat_word("that")
            && ts.peek_word().is_some_and(|w| {
                w.len() > 4
                    && w[..4].eq_ignore_ascii_case("non-")
                    && w[4..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_uppercase())
            })
        {
            ts.next_word();
            if ts.eat_word("creature") {
                return Some(AnaphoraRef::ThatCreature);
            }
        }
        ts.restore(ncp);
    }
    const ANAPHORA_TAIL_2: &[(&[&[&str]], AnaphoraRef)] = &[
        (
            &[
                &["that", "spell"],
                &["that", "ability"],
                &["the", "spell", "you", "cast"],
                &["the", "spell", "they", "cast"],
                &["the", "spell", "that", "player", "cast"],
            ],
            AnaphoraRef::ThatSpell,
        ),
        (&[&["that", "token"]], AnaphoraRef::ThatToken),
        (&[&["that", "land"]], AnaphoraRef::ThatLand),
        (&[&["that", "plane"]], AnaphoraRef::ThatObject),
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

fn parse_same_letter_as_exiled_card(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "same", "letter", "as", "the", "exiled", "card"]) {
        return true;
    }
    ts.restore(cp);
    false
}
