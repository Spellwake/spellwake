//! Zone-operation and counter-placement player verb frames (`draw`, `discard`, `sacrifice`,
//! `create`, `destroy`, `exile`, `return`, `put`, `move`, `distribute`, `scry`/`surveil`/`shuffle`,
//! `search`, `reveal`, `look`, `separate`) for `v2`.

use crate::v2::clause::subject_verbs::parse_trailing_duration;
use crate::v2::clause::tokens::parse_token_creation;
use crate::v2::filter::{
    parse_counter_kind, parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_dest,
    parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ChoiceKind, CountSpec, CounterKind, Duration, Effect, ObjectFilter,
    ObjectMutation, ObjectStateAction, PlayerMutation, PlayerRef, ScaledPlayerAction, SubjectRef,
    ValueExpr, ZoneDest, ZoneKind, ZoneOpKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};

use super::{
    all_zone_cards_subject, counted_zone_op, exact_count, exile_zone_op, move_zone_op, mutate_obj,
    mutate_player, parse_from_zone_list, prompt_choice, shuffled_zone_dest, simple_zone_dest,
    simple_zone_op, zone_cards_subject,
};

const ZONE_VERBS: &[&str] = &[
    "draw",
    "draws",
    "discard",
    "discards",
    "sacrifice",
    "sacrifices",
    "create",
    "creates",
    "destroy",
    "destroys",
    "exile",
    "exiles",
    "return",
    "returns",
    "put",
    "puts",
    "place",
    "places",
    "move",
    "moves",
    "distribute",
    "distributes",
    "scry",
    "scries",
    "surveil",
    "surveils",
    "shuffle",
    "shuffles",
    "search",
    "searches",
    "reveal",
    "reveals",
    "look",
    "looks",
    "separate",
    "separates",
    "leave",
    "leaves",
    "ante",
    "antes",
    "combine",
    "combines",
];

const INSTEAD_OF_GY: &[&[&str]] = &[
    &[
        "instead",
        "of",
        "putting",
        "it",
        "into",
        "your",
        "graveyard",
    ],
    &[
        "instead",
        "of",
        "putting",
        "it",
        "into",
        "its",
        "owner's",
        "graveyard",
    ],
    &["instead", "of", "putting", "it", "into", "your", "hand"],
    &["instead", "of", "putting", "them", "into", "your", "hand"],
    &["instead", "of", "into", "that", "player's", "graveyard"],
    &["instead", "of", "into", "its", "owner's", "graveyard"],
    &["instead", "of", "into", "their", "graveyard"],
    &["instead", "of", "into", "your", "graveyard"],
];

/// Dispatch zone-operation and counter-manipulation verbs with a known player `actor`.
pub(super) fn try_parse_zone_verb_frame(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let w = ts.peek_word()?.to_ascii_lowercase();
    if !ZONE_VERBS.contains(&w.as_str()) {
        return None;
    }
    Some(parse_zone_verb_frame_inner(ts, actor))
}

fn parse_zone_verb_frame_inner(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> PResult<(Vec<Effect>, ())> {
    let default_hand = || {
        vec![ZoneRef {
            zone: ZoneKind::Hand,
            owner: ZoneOwner::Default,
        }]
    };
    let default_bf = || {
        vec![ZoneRef {
            zone: ZoneKind::Battlefield,
            owner: ZoneOwner::Default,
        }]
    };
    // 7. `draw(s) ...`
    if ts.eat_any_word(&["draw", "draws"]) {
        if let Some(res) = super::zone_ext::try_parse_draw_ext(ts, actor) {
            return res;
        }
        let count = if ts.eat_any_phrase(&[
            &["a", "number", "of", "cards", "equal", "to"],
            &["cards", "equal", "to"],
        ]) {
            parse_value_expr(ts)?
        } else {
            let base = if ts.eat_any_word(&["a", "an"]) {
                ValueExpr::Const(1)
            } else {
                parse_value_expr(ts)?
            };
            let _ = ts.eat_any_word(&["additional", "more"]);
            if !ts.eat_any_word(&["card", "cards"]) {
                return Err(ts.err("expected `card(s)` after `draw`"));
            }
            // `draw <count> card(s) from (an opponent's | that player's) library` (`Very Cryptic Command`, `Spy Eye`)
            {
                let ocp = ts.checkpoint();
                let lib_owner = if ts.eat_phrase(&["from", "an", "opponent's", "library"]) {
                    Some(PlayerRef::AnyOpponent)
                } else if ts.eat_phrase(&["from", "that", "player's", "library"]) {
                    Some(PlayerRef::ThatPlayer)
                } else {
                    None
                };
                if let Some(library_owner) = lib_owner {
                    return Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::DrawFromLibrary {
                                count: base,
                                library_owner,
                            },
                            Duration::Instant,
                        )],
                        (),
                    ));
                }
                ts.restore(ocp);
            }
            let _ = ts.eat_rounded_modifier();
            let adjusted = if ts.eat_word("plus") {
                let rhs = {
                    let pcp = ts.checkpoint();
                    if ts.eat_any_phrase(&[
                        &["an", "additional", "card"],
                        &["one", "additional", "card"],
                    ]) {
                        if let Some(fe) = opt(ts, parse_for_each_expr) {
                            fe
                        } else if ts.eat_any_phrase(&[
                            &["for", "each", "time", "they've", "cast", "a", "commander"],
                            &["for", "each", "time", "you've", "cast", "a", "commander"],
                        ]) && ts
                            .eat_phrase(&["from", "the", "command", "zone", "this", "game"])
                        {
                            ValueExpr::CommanderCastCount(actor)
                        } else {
                            ts.restore(pcp);
                            parse_value_expr(ts)?
                        }
                    } else {
                        parse_value_expr(ts)?
                    }
                };
                ValueExpr::Add(Box::new(base), Box::new(rhs))
            } else if ts.eat_word("minus") {
                ValueExpr::Sub(Box::new(base), Box::new(parse_value_expr(ts)?))
            } else {
                let acp = ts.checkpoint();
                if ts.eat_any_phrase(&[
                    &["and", "an", "additional", "card"],
                    &["and", "one", "additional", "card"],
                ]) && let Some(fe) = opt(ts, parse_for_each_expr)
                {
                    ValueExpr::Add(Box::new(base), Box::new(fe))
                } else {
                    ts.restore(acp);
                    base
                }
            };
            if let Some(fe) = opt(ts, parse_for_each_expr) {
                if adjusted == ValueExpr::Const(1) {
                    fe
                } else {
                    ValueExpr::Mul(Box::new(adjusted), Box::new(fe))
                }
            } else {
                adjusted
            }
        };
        let draw_owner = if ts.eat_any_phrase(&[
            &[
                "from", "the", "library", "of", "the", "player", "to", "their", "right",
            ],
            &[
                "from", "the", "library", "of", "the", "player", "to", "your", "right",
            ],
        ]) {
            ZoneOwner::PlayerToRight
        } else if ts.eat_any_phrase(&[
            &[
                "from", "the", "library", "of", "the", "player", "to", "their", "left",
            ],
            &[
                "from", "the", "library", "of", "the", "player", "to", "your", "left",
            ],
        ]) {
            ZoneOwner::PlayerToLeft
        } else {
            ZoneOwner::Default
        };
        return Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::Draw,
                SubjectRef::Player(actor),
                vec![ZoneRef {
                    zone: ZoneKind::Library,
                    owner: draw_owner,
                }],
                Some(simple_zone_dest(ZoneKind::Hand, ZoneOwner::Default)),
                Some(exact_count(count)),
            )],
            (),
        ));
    }

    // 8. `discard(s) ...`
    if ts.eat_any_word(&["ante", "antes"]) {
        let subj = parse_subject_ref(ts)?;
        return Ok((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::Ante,
                subj,
                Vec::new(),
                Some(simple_zone_dest(ZoneKind::Ante, ZoneOwner::Default)),
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["discard", "discards"]) {
        if let Some(res) = super::zone_ext::try_parse_discard_ext(ts, actor) {
            return res;
        }
        if ts.eat_any_phrase(&[&["their", "hand"], &["their", "hands"], &["your", "hand"]]) {
            let ecp = ts.checkpoint();
            if !(ts.eat_period()
                && ts.eat_period()
                && ts.eat_period()
                && ts.eat_phrase(&["of", "cards"]))
            {
                ts.restore(ecp);
            }
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Discard {
                        hand: true,
                        random: false,
                    },
                    SubjectRef::Player(actor),
                    default_hand(),
                    None,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["any", "number", "of"]) {
            let flt = parse_object_filter(ts)?;
            return Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::Discard {
                        hand: false,
                        random: false,
                    },
                    SubjectRef::Group(Box::new(flt)),
                    default_hand(),
                    None,
                    Some(CountSpec {
                        count: ValueExpr::Const(0),
                        up_to: false,
                        any_number: true,
                    }),
                )],
                (),
            ));
        }
        let up_to = ts.eat_phrase(&["up", "to"]);
        {
            let dcp = ts.checkpoint();
            if !up_to && let Ok(subj) = try_parse(ts, parse_subject_ref) {
                let random = ts.eat_phrase(&["at", "random"]);
                if !matches!(subj, SubjectRef::Counted { .. })
                    && !ts.peek_phrase(&["for", "each"])
                    && !ts.peek_phrase(&["for", "every"])
                {
                    return Ok((
                        vec![simple_zone_op(
                            actor,
                            ZoneOpKind::Discard {
                                hand: false,
                                random,
                            },
                            subj,
                            default_hand(),
                            None,
                        )],
                        (),
                    ));
                }
            }
            ts.restore(dcp);
        }
        let (cnt, random) = if ts.eat_phrase(&["a", "number", "of", "cards", "equal", "to"]) {
            let v = parse_value_expr(ts)?;
            (v, ts.eat_phrase(&["at", "random"]))
        } else {
            let c = if ts.eat_word("a") {
                ValueExpr::Const(1)
            } else {
                parse_value_expr(ts)?
            };
            if !ts.eat_any_word(&["card", "cards"]) {
                return Err(ts.err("expected `card(s)` after `discard`"));
            }
            let r = ts.eat_phrase(&["at", "random"]);
            let c = if let Some(fe) = opt(ts, parse_for_each_expr) {
                if c == ValueExpr::Const(1) {
                    fe
                } else {
                    ValueExpr::Mul(Box::new(c), Box::new(fe))
                }
            } else {
                c
            };
            (c, r)
        };
        return Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::Discard {
                    hand: false,
                    random,
                },
                SubjectRef::Player(actor),
                default_hand(),
                None,
                Some(CountSpec {
                    count: cnt,
                    up_to,
                    any_number: false,
                }),
            )],
            (),
        ));
    }

    // 9. `sacrifice(s) ...`
    if ts.eat_any_word(&["sacrifice", "sacrifices"]) {
        if let Some(res) = super::zone_ext::try_parse_sacrifice_half(ts, actor) {
            return res;
        }
        if ts.eat_phrase(&["the", "rest"]) {
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Sacrifice,
                    SubjectRef::Anaphora(AnaphoraRef::TheRest),
                    default_bf(),
                    None,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["one", "of", "them"]) {
            let _ = ts.eat_any_phrase(&[&["of", "their", "choice"], &["of", "your", "choice"]]);
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Sacrifice,
                    SubjectRef::OneOfThem(ValueExpr::Const(1)),
                    default_bf(),
                    None,
                )],
                (),
            ));
        }
        let is_that_many = ts.peek_phrase(&["that", "many"]);
        let is_explicit_subject = !is_that_many
            && (matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Tilde))
                || ts.peek_phrase(&["granting", "source"])
                || ts.peek_phrase(&["the", "chosen"])
                || ts.peek_word().is_some_and(|w| {
                    ["it", "them", "all", "each", "that", "those"]
                        .iter()
                        .any(|&kw| w.eq_ignore_ascii_case(kw))
                }));
        if is_explicit_subject {
            let first_subj = parse_subject_ref(ts)?;
            let mut subjects = vec![first_subj];
            loop {
                let ccp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if (had_comma || had_and)
                    && !ts.peek_phrase(&["enchanted", "player"])
                    && let Ok(flt2) = try_parse(ts, parse_object_filter)
                {
                    subjects.push(SubjectRef::All(Box::new(flt2)));
                    continue;
                }
                ts.restore(ccp);
                break;
            }
            let subject = if subjects.len() == 1 {
                subjects.remove(0)
            } else {
                SubjectRef::Compound(subjects)
            };
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Sacrifice,
                    subject,
                    default_bf(),
                    None,
                )],
                (),
            ));
        }
        let one_or_more = ts.eat_phrase(&["one", "or", "more"]);
        let any_number = one_or_more || ts.eat_phrase(&["any", "number", "of"]);
        let up_to = !any_number && ts.eat_phrase(&["up", "to"]);
        let count = if one_or_more {
            ValueExpr::Const(1)
        } else if any_number {
            ValueExpr::Const(0)
        } else if ts.eat_any_word(&["a", "an"]) {
            ValueExpr::Const(1)
        } else {
            try_parse(ts, parse_value_expr).unwrap_or(ValueExpr::Const(1))
        };
        let _ = ts.eat_phrase(&["of", "those"]);
        let flt = parse_object_filter(ts)?;
        let _ = ts.eat_any_phrase(&[&["of", "their", "choice"], &["of", "your", "choice"]]);
        let count = if let Some(fe) = opt(ts, parse_for_each_expr) {
            if count == ValueExpr::Const(1) {
                fe
            } else {
                ValueExpr::Mul(Box::new(count), Box::new(fe))
            }
        } else {
            count
        };
        let mut out = vec![counted_zone_op(
            actor,
            ZoneOpKind::Sacrifice,
            SubjectRef::Group(Box::new(flt)),
            default_bf(),
            None,
            Some(CountSpec {
                count,
                up_to,
                any_number,
            }),
        )];
        loop {
            let scp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if had_comma || had_and {
                let c2 = if ts.eat_any_word(&["a", "an"]) {
                    ValueExpr::Const(1)
                } else {
                    try_parse(ts, parse_value_expr).unwrap_or(ValueExpr::Const(1))
                };
                if let Ok(flt2) = try_parse(ts, parse_object_filter) {
                    out.push(counted_zone_op(
                        actor,
                        ZoneOpKind::Sacrifice,
                        SubjectRef::Group(Box::new(flt2)),
                        default_bf(),
                        None,
                        Some(exact_count(c2)),
                    ));
                    continue;
                }
            }
            ts.restore(scp);
            break;
        }
        return Ok((out, ()));
    }

    // 10. `create(s) [your choice of] <token1> [, <token2>, and/or <token3>]`
    if ts.eat_any_word(&["create", "creates"]) {
        // `create a copy of the card with the (chosen|noted) name` (`Garth One-Eye`, `Magar`)
        {
            let ccp = ts.checkpoint();
            if ts.eat_phrase(&["a", "copy", "of", "the", "card", "with", "the"]) {
                let noted_opt = if ts.eat_word("noted") {
                    Some(true)
                } else if ts.eat_word("chosen") {
                    Some(false)
                } else {
                    None
                };
                if let Some(noted) = noted_opt
                    && ts.eat_word("name")
                {
                    return Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::CreateCopyOfCardWithName {
                                noted,
                                cast_free: false,
                            },
                            Duration::Instant,
                        )],
                        (),
                    ));
                }
            }
            ts.restore(ccp);
            // `create a copy of <subject>` (CR 707.12 card copy, e.g. `Q, Stacking the Deck`)
            if ts.eat_phrase(&["a", "copy", "of"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![Effect::CopyObject {
                        actor,
                        subject,
                        count: ValueExpr::Const(1),
                        modifiers: crate::v2::ir::EntryModifiers::default(),
                        exceptions: Vec::new(),
                    }],
                    (),
                ));
            }
            ts.restore(ccp);
        }
        // `create <val> <Card Name> token card(s) and (put them into <zone> | shuffle them into <zone|your deck>)`
        // (`Bone Rattler`, `Gunk Slug`, `Time Sidewalk`)
        {
            let tcp = ts.checkpoint();
            let count_opt = if ts.eat_any_word(&["a", "an"]) {
                Some(ValueExpr::Const(1))
            } else {
                try_parse(ts, parse_value_expr).ok()
            };
            if let Some(count) = count_opt {
                let mut name_parts = Vec::new();
                while name_parts.len() < 6 {
                    if ts
                        .peek_word()
                        .is_some_and(|w| w.eq_ignore_ascii_case("token"))
                    {
                        break;
                    }
                    if let Some(w) = ts.peek_word() {
                        let first_upper = w.chars().next().is_some_and(|c| c.is_ascii_uppercase());
                        if first_upper
                            || (!name_parts.is_empty()
                                && (w.eq_ignore_ascii_case("of")
                                    || w.eq_ignore_ascii_case("the")
                                    || w.eq_ignore_ascii_case("in")))
                        {
                            name_parts.push(w.to_string());
                            ts.next_tok();
                            continue;
                        }
                    }
                    break;
                }
                if !name_parts.is_empty()
                    && ts.eat_any_phrase(&[&["token", "cards"], &["token", "card"]])
                    && ts.eat_word("and")
                {
                    let shuffle_into = if ts
                        .eat_any_phrase(&[&["shuffle", "them", "into"], &["shuffle", "it", "into"]])
                    {
                        Some(true)
                    } else if ts.eat_any_phrase(&[&["put", "them", "into"], &["put", "it", "into"]])
                    {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(shuffle_into) = shuffle_into {
                        let dest_opt = if ts.eat_phrase(&["your", "deck"]) {
                            Some(ZoneRef {
                                zone: ZoneKind::Library,
                                owner: ZoneOwner::You,
                            })
                        } else if ts.eat_phrase(&["their", "deck"]) {
                            Some(ZoneRef {
                                zone: ZoneKind::Library,
                                owner: ZoneOwner::ThatPlayer,
                            })
                        } else {
                            try_parse(ts, parse_zone_ref).ok()
                        };
                        if let Some(destination) = dest_opt {
                            return Ok((
                                vec![Effect::CreateTokenCards {
                                    actor,
                                    count,
                                    card_name: name_parts.join(" "),
                                    destination,
                                    shuffle_into,
                                }],
                                (),
                            ));
                        }
                    }
                }
            }
            ts.restore(tcp);
        }
        // `create a copy of <CardName>` (`The Heron Moon`: `create a copy of Emrakul, the Promised End`)
        {
            let ccp = ts.checkpoint();
            if ts.eat_phrase(&["a", "copy", "of"])
                && let Some(card_name) =
                    crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
            {
                return Ok((vec![Effect::CreateCardCopy { actor, card_name }], ()));
            }
            ts.restore(ccp);
        }
        let is_choice = ts.eat_any_phrase(&[&["your", "choice", "of"], &["their", "choice", "of"]]);
        let (count, spec, modifiers) = parse_token_creation(ts)?;
        let mut out = vec![Effect::CreateToken {
            controller: actor,
            count,
            spec,
            modifiers,
        }];
        // Optional `, which you have <N> seconds to draw` (`D00-DL, Caricaturist`)
        {
            let dcp = ts.checkpoint();
            if ts.eat_comma()
                && ts.eat_phrase(&["which", "you", "have"])
                && let Some(secs) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
                && ts.eat_phrase(&["seconds", "to", "draw"])
            {
                out.push(Effect::TimedArtDrawing {
                    player: actor,
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatToken)),
                    seconds: secs,
                });
            } else {
                ts.restore(dcp);
            }
        }
        // Optional trailing combat obligation on the created token(s):
        // `that attacks <player> (each combat|this turn) if able`
        {
            let acp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["that", "attacks"], &["that", "attack"]])
                && let Ok(defender) = try_parse(ts, parse_player_ref)
            {
                let dur = if ts.eat_phrase(&["each", "combat"]) {
                    Some(Duration::Permanent)
                } else if ts.eat_phrase(&["this", "combat"]) {
                    Some(Duration::UntilEndOfCombat)
                } else if ts.eat_phrase(&["this", "turn"]) {
                    Some(Duration::UntilEndOfTurn)
                } else {
                    None
                };
                if let Some(duration) = dur
                    && ts.eat_phrase(&["if", "able"])
                {
                    out.push(mutate_obj(
                        SubjectRef::Anaphora(AnaphoraRef::ThatToken),
                        ObjectMutation::MustAttackTarget(Box::new(SubjectRef::Player(defender))),
                        duration,
                    ));
                } else {
                    ts.restore(acp);
                }
            } else {
                ts.restore(acp);
            }
        }
        let mut saw_or = is_choice;
        loop {
            let tcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            let had_and = !had_or && ts.eat_word("and");
            if (had_comma || had_and || had_or)
                && !ts.peek_phrase(&["that", "token"])
                && !ts.peek_phrase(&["those", "tokens"])
                && let Ok((c2, s2, m2)) = try_parse(ts, parse_token_creation)
            {
                if had_or {
                    saw_or = true;
                }
                out.push(Effect::CreateToken {
                    controller: actor,
                    count: c2,
                    spec: s2,
                    modifiers: m2,
                });
                continue;
            }
            ts.restore(tcp);
            break;
        }
        if saw_or && out.len() >= 2 {
            return Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseBranch(out.into_iter().map(|e| vec![e]).collect()),
                )],
                (),
            ));
        }
        return Ok((out, ()));
    }

    // 11. `destroy(s) <subj> [or <subj2>]`
    if ts.eat_any_word(&["destroy", "destroys"]) {
        let mk_destroy = |subj| {
            simple_zone_op(
                actor,
                ZoneOpKind::Destroy {
                    can_regenerate: true,
                },
                subj,
                Vec::new(),
                None,
            )
        };
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["any", "of", "them", "that", "are"])
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                return Ok((vec![mk_destroy(SubjectRef::All(Box::new(flt)))], ()));
            }
            ts.restore(acp);
        }
        let subject = parse_subject_ref(ts)?;
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && let Ok(subject2) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseBranch(vec![
                        vec![mk_destroy(subject)],
                        vec![mk_destroy(subject2)],
                    ]),
                )],
                (),
            ));
        }
        ts.restore(ocp);
        return Ok((vec![mk_destroy(subject)], ()));
    }

    // 12. `exile(s) ...`
    if ts.eat_any_word(&["exile", "exiles"]) {
        // `exile <subj> haunting <target> [<duration>]` (`Kaya, Ghost Haunter`)
        {
            let hcp = ts.checkpoint();
            if let Ok(subject) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("haunting")
                && let Ok(target) = try_parse(ts, parse_subject_ref)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok((
                    vec![Effect::ExileHaunting {
                        subject,
                        target,
                        duration,
                    }],
                    (),
                ));
            }
            ts.restore(hcp);
        }
        if let Some(res) = super::zone_ext::try_parse_exile_ext(ts, actor) {
            return res;
        }
        if ts.eat_any_phrase(&[&["their", "hand"], &["their", "hands"], &["your", "hand"]]) {
            let face_down = ts.eat_phrase(&["face", "down"]);
            let zr = ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::ThatPlayer,
            };
            return Ok((
                vec![exile_zone_op(
                    actor,
                    all_zone_cards_subject(zr),
                    vec![zr],
                    face_down,
                    None,
                    None,
                )],
                (),
            ));
        }
        if ts.eat_any_phrase(&[
            &["any", "number", "of", "target", "players'", "graveyards"],
            &["any", "number", "of", "target", "opponents'", "graveyards"],
            &["all", "opponents'", "graveyards"],
            &["all", "players'", "graveyards"],
        ]) {
            let zref = ZoneRef {
                zone: ZoneKind::Graveyard,
                owner: ZoneOwner::Opponents,
            };
            return Ok((
                vec![exile_zone_op(
                    actor,
                    all_zone_cards_subject(zref),
                    vec![zref],
                    false,
                    None,
                    None,
                )],
                (),
            ));
        }
        {
            let acp = ts.checkpoint();
            let one_or_more = ts.eat_phrase(&["one", "or", "more"]);
            let any_num = one_or_more || ts.eat_phrase(&["any", "number", "of"]);
            let up_to_twice_x = !any_num && ts.eat_phrase(&["up", "to", "twice", "x"]);
            if (any_num || up_to_twice_x)
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                let from = parse_from_zone_list(ts)?;
                let face_down =
                    ts.eat_phrase(&["face", "down"]) || super::zone_ext::eat_exile_pile_suffix(ts);
                let counters = parse_exile_with_counters(ts);
                let ex_dur = parse_trailing_duration(ts);
                let count_spec = if up_to_twice_x {
                    CountSpec {
                        count: ValueExpr::Mul(
                            Box::new(ValueExpr::Const(2)),
                            Box::new(ValueExpr::Var(crate::v2::ir::VarName::X)),
                        ),
                        up_to: true,
                        any_number: false,
                    }
                } else {
                    CountSpec {
                        count: ValueExpr::Const(if one_or_more { 1 } else { 0 }),
                        up_to: false,
                        any_number: true,
                    }
                };
                let eff =
                    exile_zone_op(actor, subject, from, face_down, counters, Some(count_spec));
                let eff = match ex_dur {
                    Some(duration) => Effect::ScopedDuration {
                        duration,
                        body: vec![eff],
                    },
                    None => eff,
                };
                return Ok((vec![eff], ()));
            }
            ts.restore(acp);
        }
        {
            let zcp = ts.checkpoint();
            if let Ok(zref) = try_parse(ts, parse_zone_ref)
                && zref.zone == ZoneKind::Graveyard
            {
                let mut zones = vec![zref];
                loop {
                    let lcp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_conj = ts.eat_any_word(&["and/or", "and", "or"]);
                    if (had_comma || had_conj)
                        && let Ok(mut z2) = try_parse(ts, parse_zone_ref)
                    {
                        if z2.owner == ZoneOwner::Default
                            && matches!(
                                z2.zone,
                                ZoneKind::Graveyard | ZoneKind::Hand | ZoneKind::Library
                            )
                        {
                            z2.owner = zref.owner;
                        }
                        zones.push(z2);
                        continue;
                    }
                    ts.restore(lcp);
                    break;
                }
                let subject = SubjectRef::All(Box::new(ObjectFilter {
                    any_card: true,
                    zones: zones.clone(),
                    ..Default::default()
                }));
                return Ok((
                    vec![exile_zone_op(actor, subject, zones, false, None, None)],
                    (),
                ));
            }
            ts.restore(zcp);
        }
        {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "from", "the", "top", "of"])
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
                && ts.eat_word("until")
                && let Ok(exiler) = try_parse(ts, parse_player_ref)
            {
                // `until <player> (has|have) exiled cards with total mana value <val> or greater [this way]` (`Tasha's Hideous Laughter`, `Dream Harvest`)
                {
                    let mv_cp = ts.checkpoint();
                    if ts.eat_any_word(&["has", "have"])
                        && ts.eat_phrase(&["exiled", "cards", "with", "total", "mana", "value"])
                        && let Ok(mv) = try_parse(ts, parse_value_expr)
                        && ts.eat_phrase(&["or", "greater"])
                    {
                        let _ = ts.eat_phrase(&["this", "way"]);
                        let target_player = player_from_zone_owner(zref.owner, exiler);
                        return Ok((
                            vec![Effect::ExileOrRevealUntil {
                                actor,
                                target_player,
                                reveal_only: false,
                                until_filter: None,
                                until_count: None,
                                or_total_cards: None,
                                until_total_mv: Some(mv),
                            }],
                            (),
                        ));
                    }
                    ts.restore(mv_cp);
                }
                if ts.eat_any_word(&["reveal", "reveals", "exile", "exiles"]) {
                    let count_spec = if !ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an")
                    }) {
                        opt(ts, parse_value_expr).map(exact_count)
                    } else {
                        None
                    };
                    if let Ok(flt) = try_parse(ts, parse_object_filter) {
                        return Ok((
                            vec![counted_zone_op(
                                actor,
                                ZoneOpKind::ExileUntilReveal {
                                    filter: Box::new(flt),
                                },
                                SubjectRef::Player(exiler),
                                vec![zref],
                                Some(simple_zone_dest(ZoneKind::Exile, ZoneOwner::Default)),
                                count_spec,
                            )],
                            (),
                        ));
                    }
                }
            }
            ts.restore(ecp);
            // `exile(s) cards from the (top|bottom) of <lib> until <cond>` (after `until <player> reveals/exiles <flt>`)
            let from_bottom = if ts.eat_phrase(&["cards", "from", "the", "top", "of"]) {
                Some(false)
            } else if ts.eat_phrase(&["cards", "from", "the", "bottom", "of"]) {
                Some(true)
            } else {
                None
            };
            if let Some(is_bottom) = from_bottom
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
                && zref.zone == ZoneKind::Library
                && ts.eat_word("until")
                && let Ok(condition) = try_parse(ts, crate::v2::condition::parse_condition)
            {
                let player_opt = match zref.owner {
                    ZoneOwner::You => Some(PlayerRef::You),
                    ZoneOwner::TargetPlayer => Some(PlayerRef::TargetPlayer),
                    ZoneOwner::TargetOpponent => Some(PlayerRef::TargetOpponent),
                    ZoneOwner::ThatPlayer => Some(if actor != PlayerRef::You {
                        actor
                    } else {
                        PlayerRef::ThatPlayer
                    }),
                    ZoneOwner::Opponent | ZoneOwner::SingleOpponent => Some(PlayerRef::AnyOpponent),
                    ZoneOwner::Opponents => Some(PlayerRef::EachOpponent),
                    ZoneOwner::DefendingPlayer => Some(PlayerRef::DefendingPlayer),
                    ZoneOwner::EachPlayer => Some(PlayerRef::EachPlayer),
                    ZoneOwner::ItsOwner => Some(PlayerRef::ItsOwner),
                    ZoneOwner::ItsController => Some(PlayerRef::ItsController),
                    ZoneOwner::ThoseOpponents => Some(PlayerRef::ThoseOpponents),
                    ZoneOwner::ThosePlayers => Some(PlayerRef::ThosePlayers),
                    ZoneOwner::EnchantedPlayer => Some(PlayerRef::EnchantedPlayer),
                    ZoneOwner::ChallengeDeck(c) => Some(PlayerRef::ChallengeDeck(c)),
                    ZoneOwner::Default
                    | ZoneOwner::Any
                    | ZoneOwner::SinglePlayer
                    | ZoneOwner::All
                    | ZoneOwner::TheirOwners
                    | ZoneOwner::TheirControllers
                    | ZoneOwner::ThatCreatureOwner
                    | ZoneOwner::TargetPlayers(_)
                    | ZoneOwner::TargetOpponents(_)
                    | ZoneOwner::UpToOneTargetOpponent
                    | ZoneOwner::PlayerToRight
                    | ZoneOwner::PlayerToLeft
                    | ZoneOwner::SelfOwnersOpponent
                    | ZoneOwner::HandContainingSelf => None,
                };
                if let Some(player) = player_opt {
                    let eff = if is_bottom {
                        Effect::ExileBottomUntilCondition { player, condition }
                    } else {
                        Effect::ExileTopUntilCondition { player, condition }
                    };
                    return Ok((vec![eff], ()));
                }
            }
            ts.restore(ecp);
        }
        {
            let ttop_cp = ts.checkpoint();
            if let Ok(count) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
                && ts.eat_phrase(&["from", "the", "top", "of"])
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                let face_down =
                    ts.eat_phrase(&["face", "down"]) || super::zone_ext::eat_exile_pile_suffix(ts);
                let counters = parse_exile_with_counters(ts);
                return Ok((
                    vec![exile_zone_op(
                        actor,
                        zone_cards_subject(zref),
                        vec![zref],
                        face_down,
                        counters,
                        Some(exact_count(count)),
                    )],
                    (),
                ));
            }
            ts.restore(ttop_cp);
        }
        {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["a", "number", "of", "cards", "from", "the", "top", "of"])
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
                && ts.eat_phrase(&["equal", "to"])
                && let Ok(count) = try_parse(ts, parse_value_expr)
            {
                return Ok((
                    vec![exile_zone_op(
                        actor,
                        zone_cards_subject(zref),
                        vec![zref],
                        false,
                        None,
                        Some(exact_count(count)),
                    )],
                    (),
                ));
            }
            ts.restore(ncp);
        }
        if ts.eat_phrase(&["the", "top"]) {
            let count = if ts.eat_word("card") {
                ValueExpr::Const(1)
            } else {
                let n = parse_value_expr(ts)?;
                if !ts.eat_any_word(&["card", "cards"]) {
                    return Err(ts.err("expected `card(s)` after `the top <N>`"));
                }
                n
            };
            if !ts.eat_word("of") {
                return Err(ts.err("expected `of` after `the top card(s)`"));
            }
            let zref = parse_zone_ref(ts)?;
            let face_down =
                ts.eat_phrase(&["face", "down"]) || super::zone_ext::eat_exile_pile_suffix(ts);
            let as_shields = ts.eat_phrase(&["as", "shields"]);
            let counters = parse_exile_with_counters(ts);
            let mut ex_eff = exile_zone_op(
                actor,
                zone_cards_subject(zref),
                vec![zref],
                face_down,
                counters,
                Some(exact_count(count)),
            );
            if as_shields && let Effect::ZoneOp { modifiers, .. } = &mut ex_eff {
                modifiers.as_shields = true;
            }
            let mut out = vec![ex_eff];
            // Multi-zone exile list (`exile the top card of their library, a card at random from their graveyard, and a card at random from their hand`)
            loop {
                let ecp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if (had_comma || had_and)
                    && let Ok(mut extra_subj) = try_parse(ts, parse_subject_ref)
                {
                    if ts.eat_phrase(&["at", "random"]) {
                        match &mut extra_subj {
                            SubjectRef::Group(f)
                            | SubjectRef::All(f)
                            | SubjectRef::Each(f)
                            | SubjectRef::Counted { filter: f, .. }
                            | SubjectRef::TargetObject { filter: f, .. } => {
                                f.flags = f.flags.union(crate::v2::ir::FilterFlags::AT_RANDOM);
                            }
                            _ => {}
                        }
                    }
                    let extra_from = parse_from_zone_list(ts).unwrap_or_default();
                    let item_has_zone = |s: &SubjectRef| match s {
                        SubjectRef::Group(f)
                        | SubjectRef::All(f)
                        | SubjectRef::Each(f)
                        | SubjectRef::Counted { filter: f, .. }
                        | SubjectRef::TargetObject { filter: f, .. } => !f.zones.is_empty(),
                        _ => false,
                    };
                    let extra_fd = ts.eat_phrase(&["face", "down"]);
                    match extra_subj {
                        SubjectRef::Compound(items)
                            if !items.is_empty()
                                && (!extra_from.is_empty() || items.iter().all(&item_has_zone)) =>
                        {
                            for item in items {
                                out.push(exile_zone_op(
                                    actor,
                                    item,
                                    extra_from.clone(),
                                    extra_fd,
                                    None,
                                    None,
                                ));
                            }
                            continue;
                        }
                        other if !extra_from.is_empty() || item_has_zone(&other) => {
                            out.push(exile_zone_op(
                                actor, other, extra_from, extra_fd, None, None,
                            ));
                            continue;
                        }
                        _ => {}
                    }
                }
                ts.restore(ecp);
                break;
            }
            return Ok((out, ()));
        }

        // Compound exile (`Exile ~ and those creature cards`, `Exile all enchantments from the battlefield, all instant cards from all graveyards, and all artifact cards from all hands`)
        let starts_indefinite_singular = ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an"));
        let first = match parse_subject_ref(ts)? {
            SubjectRef::Group(f) if starts_indefinite_singular => SubjectRef::Counted {
                filter: f,
                count: exact_count(ValueExpr::Const(1)),
            },
            other => other,
        };
        let mut subjects = vec![first];
        loop {
            let cp = ts.checkpoint();
            if ts.eat_comma() {
                let _ = ts.eat_word("and");
                if ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("all")
                        || w.eq_ignore_ascii_case("up")
                        || w.eq_ignore_ascii_case("target")
                }) && let Ok(next_s) = try_parse(ts, parse_subject_ref)
                {
                    subjects.push(next_s);
                    continue;
                }
            }
            ts.restore(cp);
            if ts.eat_word("and")
                && !ts.peek_phrase(&["that", "player"])
                && !ts.peek_phrase(&["that", "opponent"])
            {
                if ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("those")
                        || w.eq_ignore_ascii_case("that")
                        || w.eq_ignore_ascii_case("all")
                        || w.eq_ignore_ascii_case("up")
                }) && let Ok(next_s) = try_parse(ts, parse_subject_ref)
                {
                    subjects.push(next_s);
                    continue;
                }
                let cnt_cp = ts.checkpoint();
                if let Ok(next_s @ SubjectRef::Counted { .. }) = try_parse(ts, parse_subject_ref)
                    && ts
                        .peek_word()
                        .is_some_and(|w| w.eq_ignore_ascii_case("from"))
                {
                    subjects.push(next_s);
                    continue;
                }
                ts.restore(cnt_cp);
            }
            ts.restore(cp);
            break;
        }
        let subject = if subjects.len() == 1 {
            subjects.remove(0)
        } else {
            SubjectRef::Compound(subjects)
        };
        let alt_exile_subject = {
            let ocp = ts.checkpoint();
            if ts.eat_word("or")
                && let Ok(alt) = try_parse(ts, parse_subject_ref)
            {
                Some(alt)
            } else {
                ts.restore(ocp);
                None
            }
        };
        let from = parse_from_zone_list(ts)?;
        let extra_top_exile = super::zone_ext::try_eat_and_top_cards(ts);
        let face_down =
            ts.eat_phrase(&["face", "down"]) || super::zone_ext::eat_exile_pile_suffix(ts);
        let counters = parse_exile_with_counters(ts);
        let ex_dur = parse_trailing_duration(ts).or_else(|| {
            let ucp = ts.checkpoint();
            if ts.eat_word("until")
                && ts.eat_tilde()
                && ts.eat_phrase(&["leave", "the", "battlefield"])
            {
                Some(Duration::UntilSourceLeaves)
            } else {
                ts.restore(ucp);
                None
            }
        });
        let _ = ts.eat_word("again");
        let ate_instead_gy = ts.eat_any_phrase(&[
            &[
                "instead",
                "of",
                "putting",
                "it",
                "into",
                "its",
                "owner's",
                "graveyard",
            ],
            &[
                "instead",
                "of",
                "putting",
                "them",
                "into",
                "their",
                "owners'",
                "graveyards",
            ],
            &[
                "instead",
                "of",
                "putting",
                "it",
                "into",
                "your",
                "graveyard",
            ],
            &["instead", "of", "putting", "it", "into", "a", "graveyard"],
            &[
                "instead",
                "of",
                "putting",
                "it",
                "into",
                "their",
                "graveyard",
            ],
        ]);
        let ate_as_it_resolves = if ate_instead_gy {
            ts.eat_phrase(&["as", "it", "resolves"])
        } else {
            false
        };
        let eff = if ate_as_it_resolves && alt_exile_subject.is_none() {
            Effect::ZoneOp {
                actor,
                op: ZoneOpKind::ExileOnResolve,
                subject,
                from,
                to: None,
                modifiers: crate::v2::ir::EntryModifiers::default(),
                except: None,
                count: None,
            }
        } else if let Some(alt) = alt_exile_subject {
            prompt_choice(
                actor,
                ChoiceKind::ChooseBranch(vec![
                    vec![exile_zone_op(
                        actor,
                        subject,
                        from.clone(),
                        face_down,
                        counters.clone(),
                        None,
                    )],
                    vec![exile_zone_op(actor, alt, from, face_down, counters, None)],
                ]),
            )
        } else {
            exile_zone_op(actor, subject, from, face_down, counters, None)
        };
        let eff = match ex_dur {
            Some(duration) => Effect::ScopedDuration {
                duration,
                body: vec![eff],
            },
            None => eff,
        };
        let extra_exile_zone = {
            let zcp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
                && zr.zone == ZoneKind::Graveyard
            {
                Some(zr)
            } else {
                ts.restore(zcp);
                None
            }
        };
        let mut out_exile = vec![eff];
        super::zone_ext::push_extra_top_exile(&mut out_exile, actor, face_down, extra_top_exile);
        if let Some(zr) = extra_exile_zone {
            out_exile.push(exile_zone_op(
                actor,
                all_zone_cards_subject(zr),
                vec![zr],
                false,
                None,
                None,
            ));
        }
        return Ok((out_exile, ()));
    }

    // 13. `return(s) ...`
    if ts.eat_any_word(&["return", "returns"]) {
        if let Some(res) = super::zone_ext::try_parse_return_ext(ts, actor) {
            return res;
        }
        if ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("to")) {
            let (dest, modifiers) = parse_zone_dest(ts)?;
            let subject = parse_subject_ref(ts)?;
            return Ok((
                vec![move_zone_op(
                    actor,
                    subject,
                    Vec::new(),
                    dest,
                    modifiers,
                    None,
                )],
                (),
            ));
        }
        // Inverted `return from <zone> to <dest> <subj>` (`Agadeem's Awakening`)
        {
            let inv_cp = ts.checkpoint();
            if ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("from"))
                && let Ok(from) = try_parse(ts, parse_from_zone_list)
                && !from.is_empty()
                && let Ok((mut dest, mut modifiers)) = try_parse(ts, parse_zone_dest)
            {
                super::zone_ext::parse_trailing_under_control(ts, &mut dest);
                if let Ok(subject) = try_parse(ts, parse_subject_ref) {
                    super::zone_ext::parse_trailing_with_counters(ts, &mut modifiers);
                    let out = vec![move_zone_op(actor, subject, from, dest, modifiers, None)];
                    return Ok((out, ()));
                }
            }
            ts.restore(inv_cp);
        }
        let return_count = {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["up", "to"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
            {
                Some(CountSpec {
                    count: val,
                    up_to: true,
                    any_number: false,
                })
            } else if ts.eat_phrase(&["that", "many"]) {
                Some(exact_count(ValueExpr::PriorActionCount(
                    crate::v2::ir::PriorActionKind::ThatMany,
                )))
            } else if let Some(n) = ts.next_number(false)
                && !ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("target")
                        || w.eq_ignore_ascii_case("or")
                        || w.eq_ignore_ascii_case("of")
                        || w.eq_ignore_ascii_case("other")
                })
            {
                Some(exact_count(ValueExpr::Const(n)))
            } else {
                ts.restore(rcp);
                None
            }
        };
        let starts_indefinite_singular = return_count.is_none()
            && ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("a")
                    || w.eq_ignore_ascii_case("an")
                    || w.eq_ignore_ascii_case("another")
            });
        let first_subj = parse_subject_ref(ts)?;
        let subject = {
            let ccp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(second_subj) = try_parse(ts, parse_subject_ref)
                && ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("from")
                        || w.eq_ignore_ascii_case("to")
                        || w.eq_ignore_ascii_case("onto")
                })
            {
                SubjectRef::Compound(vec![first_subj, second_subj])
            } else {
                ts.restore(ccp);
                first_subj
            }
        };
        let return_count = if return_count.is_none()
            && starts_indefinite_singular
            && matches!(subject, SubjectRef::Group(_))
        {
            Some(exact_count(ValueExpr::Const(1)))
        } else {
            return_count
        };
        let mut from = parse_from_zone_list(ts)?;
        let mut except = {
            let ecp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_word("except") {
                let _ = ts.eat_word("for");
                Some(Box::new(parse_subject_ref(ts)?))
            } else {
                ts.restore(ecp);
                None
            }
        };
        let (mut dest, mut modifiers) = parse_zone_dest(ts)?;
        super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        let mut is_flipped = false;
        if ts.eat_phrase(&["face", "down"]) {
            modifiers.face_down = true;
            if ts.eat_phrase(&["and", "tapped"]) {
                modifiers.tapped = true;
            }
        } else if ts.eat_word("converted") {
            modifiers.transformed = true;
            super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        } else if dest.zone == ZoneKind::Battlefield && ts.eat_word("flipped") {
            is_flipped = true;
            super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        }
        let bf_mods = super::zone_ext::parse_trailing_battlefield_mods(
            ts,
            &subject,
            &mut dest,
            &mut modifiers,
        );
        if ts.eat_word("from") {
            from.push(parse_zone_ref(ts)?);
        }
        let face_choice = ts.eat_phrase(&["or", "face", "down"]);
        if except.is_none() {
            let ecp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_word("except") {
                let _ = ts.eat_word("for");
                if let Ok(ex_subj) = try_parse(ts, parse_subject_ref) {
                    except = Some(Box::new(ex_subj));
                } else {
                    ts.restore(ecp);
                }
            } else {
                ts.restore(ecp);
            }
        }
        let _ = ts.eat_any_phrase(INSTEAD_OF_GY);
        if face_choice {
            let mut m_down = modifiers.clone();
            m_down.face_down = true;
            let op_up = Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Move,
                subject: subject.clone(),
                from: from.clone(),
                to: Some(dest.clone()),
                modifiers,
                except: except.clone(),
                count: return_count.clone(),
            };
            let op_down = Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Move,
                subject,
                from,
                to: Some(dest),
                modifiers: m_down,
                except,
                count: return_count,
            };
            return Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseBranch(vec![vec![op_up], vec![op_down]]),
                )],
                (),
            ));
        }
        let first_ret = if dest.zone == ZoneKind::Battlefield && is_flipped {
            Effect::EntersFlipped {
                actor,
                subject,
                from,
                to: dest,
                modifiers,
            }
        } else if dest.zone == ZoneKind::Battlefield && modifiers.tapped && modifiers.attacking {
            Effect::EntersTappedAndAttacking {
                actor,
                subject,
                from,
                to: dest,
                defending: bf_mods.defending,
                or_planeswalker_or_battle: bf_mods.or_planeswalker_or_battle,
                modifiers,
                except,
                count: return_count,
            }
        } else if dest.zone == ZoneKind::Battlefield
            && let Some(blocked) = bf_mods.blocked
        {
            Effect::EntersBlocking {
                actor,
                subject,
                blocked,
                from,
                to: dest,
            }
        } else {
            Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Move,
                subject,
                from,
                to: Some(dest),
                modifiers,
                except,
                count: return_count,
            }
        };
        let mut out = vec![first_ret];
        out.extend(bf_mods.extra);
        // Optional chained `and [up to <val>] <subj2> <dest2>` (`Avatar Destiny`)
        {
            let r2_cp = ts.checkpoint();
            if ts.eat_word("and") {
                let c2 = {
                    let ccp = ts.checkpoint();
                    if ts.eat_phrase(&["up", "to"])
                        && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        Some(CountSpec {
                            count: val,
                            up_to: true,
                            any_number: false,
                        })
                    } else {
                        ts.restore(ccp);
                        None
                    }
                };
                if let Ok(s2) = try_parse(ts, parse_subject_ref)
                    && let Ok((mut d2, m2)) = try_parse(ts, parse_zone_dest)
                {
                    super::zone_ext::parse_trailing_under_control(ts, &mut d2);
                    out.push(move_zone_op(actor, s2, Vec::new(), d2, m2, c2));
                } else {
                    ts.restore(r2_cp);
                }
            }
        }
        return Ok((out, ()));
    }

    // 14. `put(s)` / `place(s) ...`
    if ts.eat_any_word(&["put", "puts", "place", "places"]) {
        // `put another of those counters on <subj>` (`Clockspinning`)
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["another", "of", "those", "counters", "on"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::AddChosenCounter,
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            ts.restore(acp);
        }
        // `put a/an [name|ability|art|power and toughness] sticker [with ticket cost <val> or less] [, a/an ... sticker, and/or a/an ... sticker] on <subj> [without paying that sticker's ticket cost]` (`Pin Collection`, `Animate Object`, etc.)
        {
            let scp = ts.checkpoint();
            let parse_one_sticker_kind =
                |ts: &mut TokenStream<'_>| -> Option<crate::v2::ir::StickerKind> {
                    let kcp = ts.checkpoint();
                    if ts.eat_any_word(&["a", "an"]) {
                        if ts.eat_phrase(&["name", "sticker"]) {
                            return Some(crate::v2::ir::StickerKind::Name);
                        }
                        if ts.eat_phrase(&["ability", "sticker"]) {
                            return Some(crate::v2::ir::StickerKind::Ability);
                        }
                        if ts.eat_phrase(&["art", "sticker"]) {
                            return Some(crate::v2::ir::StickerKind::Art);
                        }
                        if ts.eat_phrase(&["power", "and", "toughness", "sticker"]) {
                            return Some(crate::v2::ir::StickerKind::PowerToughness);
                        }
                        if ts.eat_word("sticker") {
                            return Some(crate::v2::ir::StickerKind::Any);
                        }
                    }
                    ts.restore(kcp);
                    None
                };
            if let Some(first_kind) = parse_one_sticker_kind(ts) {
                let mut kinds = vec![first_kind];
                let mut saw_list = false;
                let mut saw_and_or = false;
                loop {
                    let lcp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let is_and_or = ts.eat_word("and/or");
                    let is_and = !is_and_or && ts.eat_word("and");
                    if (had_comma || is_and_or || is_and)
                        && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or"))
                        && let Some(next_kind) = parse_one_sticker_kind(ts)
                    {
                        kinds.push(next_kind);
                        saw_list = true;
                        saw_and_or |= is_and_or;
                        continue;
                    }
                    ts.restore(lcp);
                    break;
                }
                let max_ticket_cost = if !saw_list {
                    let tcp = ts.checkpoint();
                    if ts.eat_phrase(&["with", "ticket", "cost"])
                        && let Ok(cost_val) = try_parse(ts, parse_value_expr)
                        && ts.eat_phrase(&["or", "less"])
                    {
                        Some(cost_val)
                    } else {
                        ts.restore(tcp);
                        None
                    }
                } else {
                    None
                };
                if ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    let free = ts.eat_any_phrase(&[
                        &["without", "paying", "that", "sticker's", "ticket", "cost"],
                        &["without", "paying", "its", "ticket", "cost"],
                    ]);
                    let effects = kinds
                        .into_iter()
                        .map(|kind| {
                            let mutation = if kind != crate::v2::ir::StickerKind::Any
                                || free
                                || max_ticket_cost.is_some()
                            {
                                ObjectMutation::PutSticker {
                                    kind,
                                    free,
                                    max_ticket_cost: max_ticket_cost.clone(),
                                }
                            } else {
                                ObjectMutation::StateAction(ObjectStateAction::PutSticker)
                            };
                            let eff = mutate_obj(subject.clone(), mutation, Duration::Permanent);
                            if saw_and_or {
                                Effect::Optional {
                                    actor,
                                    body: vec![eff],
                                }
                            } else {
                                eff
                            }
                        })
                        .collect();
                    return Ok((effects, ()));
                }
            }
            ts.restore(scp);
        }
        {
            let cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "number", "of"])
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
            {
                let parse_eq_count = |s: &mut TokenStream<'_>| {
                    let mcp = s.checkpoint();
                    if s.eat_phrase(&["the", "amount", "of", "mana"])
                        && let Ok(src) = try_parse(s, parse_subject_ref)
                        && s.eat_word("produced")
                    {
                        return Ok(ValueExpr::ManaProducedBySubject(Box::new(src)));
                    }
                    s.restore(mcp);
                    parse_value_expr(s)
                };
                let pair = if ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["equal", "to"])
                    && let Ok(count) = try_parse(ts, parse_eq_count)
                {
                    Some((subject, count))
                } else if ts.eat_phrase(&["equal", "to"])
                    && let Ok(count) = try_parse(ts, parse_eq_count)
                    && ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    Some((subject, count))
                } else {
                    None
                };
                if let Some((subject, count)) = pair {
                    return Ok((
                        vec![mutate_obj(
                            subject,
                            ObjectMutation::PutCounters { kind, count },
                            Duration::Instant,
                        )],
                        (),
                    ));
                }
            }
            ts.restore(cp);
        }
        // `put <val> of that counter on <subj>` (`By Gnome Means`)
        {
            let cp = ts.checkpoint();
            if let Ok(count) = try_parse(ts, parse_value_expr)
                && ts.eat_phrase(&["of", "that", "counter", "on"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::PutCounters {
                            kind: CounterKind::Chosen,
                            count,
                        },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            ts.restore(cp);
        }
        {
            let ccp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["your", "choice", "of"], &["their", "choice", "of"]]) {
                let mut pairs: Vec<(ValueExpr, CounterKind)> = Vec::new();
                loop {
                    let icp = ts.checkpoint();
                    let cnt = if ts.eat_any_word(&["a", "an"]) {
                        Some(ValueExpr::Const(1))
                    } else if let Ok(v) = try_parse(ts, parse_value_expr) {
                        Some(v)
                    } else if !pairs.is_empty() {
                        Some(ValueExpr::Const(1))
                    } else {
                        None
                    };
                    if let Some(c) = cnt
                        && let Ok(k) = try_parse(ts, parse_counter_kind)
                    {
                        let _ = ts.eat_any_word(&["counter", "counters"]);
                        pairs.push((c, k));
                        let sep_cp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_or = ts.eat_word("or");
                        if had_comma || had_or {
                            continue;
                        }
                        ts.restore(sep_cp);
                        break;
                    }
                    ts.restore(icp);
                    break;
                }
                if pairs.len() >= 2 && ts.eat_word("on") {
                    let subject = parse_subject_ref(ts)?;
                    let branches = pairs
                        .into_iter()
                        .map(|(count, kind)| {
                            vec![mutate_obj(
                                subject.clone(),
                                ObjectMutation::PutCounters { kind, count },
                                Duration::Instant,
                            )]
                        })
                        .collect();
                    return Ok((
                        vec![prompt_choice(actor, ChoiceKind::ChooseBranch(branches))],
                        (),
                    ));
                }
            }
            ts.restore(ccp);
        }
        {
            let cp = ts.checkpoint();
            let base_cnt = if ts.eat_any_word(&["a", "an", "another"]) {
                Some(ValueExpr::Const(1))
            } else {
                opt(ts, parse_value_expr)
            };
            let kind_opt = if ts.eat_any_phrase(&[
                &["counter", "of", "that", "kind"],
                &["counters", "of", "that", "kind"],
            ]) {
                Some(CounterKind::Any)
            } else if let Ok(k) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
            {
                Some(k)
            } else {
                None
            };
            if let Some(base) = base_cnt
                && let Some(kind) = kind_opt
            {
                let mut pairs = vec![(base, kind)];
                let mut choice_branches: Vec<Vec<CounterKind>> = Vec::new();
                let mut is_choice = false;
                loop {
                    let acp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let sep_or = ts.eat_word("or");
                    let sep_and = ts.eat_word("and");
                    if had_comma || sep_or || sep_and {
                        let fcp = ts.checkpoint();
                        if ts.eat_any_phrase(&[
                            &["a", "counter", "from", "among"],
                            &["your", "choice", "of", "a", "counter", "from", "among"],
                        ]) {
                            let mut opts = Vec::new();
                            while let Ok(k) = try_parse(ts, parse_counter_kind) {
                                opts.push(k);
                                let _ = ts.eat_comma();
                                let _ = ts.eat_any_word(&["or", "and"]);
                            }
                            if !opts.is_empty() {
                                choice_branches.push(opts);
                                continue;
                            }
                        }
                        ts.restore(fcp);
                        let c2 = if ts.eat_any_word(&["a", "an", "another"]) {
                            Some(ValueExpr::Const(1))
                        } else {
                            opt(ts, parse_value_expr)
                        };
                        if let Some(c2) = c2
                            && let Ok(k2) = try_parse(ts, parse_counter_kind)
                            && ts.eat_any_word(&["counter", "counters"])
                        {
                            if sep_or {
                                is_choice = true;
                            }
                            pairs.push((c2, k2));
                            continue;
                        }
                    }
                    ts.restore(acp);
                    break;
                }
                if ts.eat_word("on") {
                    let subject = if ts.eat_any_phrase(&[
                        &["either", "of", "them"],
                        &["either", "of", "those", "tokens"],
                        &["either", "of", "those", "creatures"],
                        &["either", "of", "those", "permanents"],
                    ]) {
                        SubjectRef::OneOfThem(ValueExpr::Const(1))
                    } else if ts.eat_phrase(&["the", "first", "creature"]) {
                        SubjectRef::Anaphora(AnaphoraRef::FirstCreature)
                    } else if ts.eat_phrase(&["the", "second", "creature"]) {
                        SubjectRef::Anaphora(AnaphoraRef::SecondCreature)
                    } else if ts.eat_phrase(&["your", "ring-bearer"]) {
                        SubjectRef::Group(Box::new(ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::IsRingBearer],
                            controller: Some(crate::ast::ControllerRelation::You),
                            ..Default::default()
                        }))
                    } else if ts.eat_phrase(&["their", "ring-bearer"]) {
                        SubjectRef::Group(Box::new(ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::IsRingBearer],
                            controller: Some(crate::ast::ControllerRelation::ThatPlayer),
                            ..Default::default()
                        }))
                    } else if let Some(any_subj) = {
                        let acp = ts.checkpoint();
                        if ts.eat_word("any")
                            && let Ok(flt) = try_parse(ts, parse_object_filter)
                            && !flt.is_empty()
                        {
                            Some(SubjectRef::Group(Box::new(flt)))
                        } else {
                            ts.restore(acp);
                            None
                        }
                    } {
                        any_subj
                    } else {
                        let full_cp = ts.checkpoint();
                        if ts.eat_tilde()
                            && ts
                                .peek_word()
                                .is_some_and(|w| w.eq_ignore_ascii_case("and"))
                        {
                            let after_tilde = ts.checkpoint();
                            ts.restore(full_cp);
                            let full_subj = parse_subject_ref(ts)?;
                            let looks_like_clause_split =
                                matches!(&full_subj, SubjectRef::Compound(_))
                                    && ts.peek_word().is_some_and(|w| {
                                        matches!(
                                            w.to_ascii_lowercase().as_str(),
                                            "can't"
                                                | "loses"
                                                | "lose"
                                                | "gains"
                                                | "gain"
                                                | "gets"
                                                | "get"
                                                | "draws"
                                                | "draw"
                                                | "discards"
                                                | "discard"
                                                | "sacrifices"
                                                | "sacrifice"
                                                | "becomes"
                                                | "become"
                                                | "is"
                                                | "are"
                                                | "has"
                                                | "have"
                                        )
                                    });
                            if looks_like_clause_split {
                                ts.restore(after_tilde);
                                SubjectRef::SelfObject
                            } else {
                                full_subj
                            }
                        } else {
                            ts.restore(full_cp);
                            let starts_indefinite_singular = ts.peek_word().is_some_and(|w| {
                                w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an")
                            });
                            match parse_subject_ref(ts)? {
                                SubjectRef::Group(f) if starts_indefinite_singular => {
                                    SubjectRef::Counted {
                                        filter: f,
                                        count: exact_count(ValueExpr::Const(1)),
                                    }
                                }
                                other => other,
                            }
                        }
                    };
                    let fe = opt(ts, parse_for_each_expr);
                    let mut out = Vec::with_capacity(pairs.len());
                    for (b, k) in pairs {
                        let count = if let Some(ref f) = fe {
                            if b == ValueExpr::Const(1) {
                                f.clone()
                            } else {
                                ValueExpr::Mul(Box::new(b), Box::new(f.clone()))
                            }
                        } else {
                            b
                        };
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::PutCounters { kind: k, count },
                            Duration::Instant,
                        ));
                    }
                    for opts in choice_branches {
                        let branches = opts
                            .into_iter()
                            .map(|k| {
                                vec![mutate_obj(
                                    subject.clone(),
                                    ObjectMutation::PutCounters {
                                        kind: k,
                                        count: ValueExpr::Const(1),
                                    },
                                    Duration::Instant,
                                )]
                            })
                            .collect();
                        out.push(prompt_choice(actor, ChoiceKind::ChooseBranch(branches)));
                    }
                    // Optional conditional guard on first placement (`Put a +1/+1 counter on it if it's a creature and a loyalty counter on it if it's a planeswalker`)
                    {
                        let icp = ts.checkpoint();
                        if ts.eat_word("if")
                            && let Ok(cond) = try_parse(ts, crate::v2::condition::parse_condition)
                        {
                            let body = std::mem::take(&mut out);
                            out.push(Effect::BranchCondition {
                                condition: cond,
                                then_body: body,
                                else_body: Vec::new(),
                            });
                        } else {
                            ts.restore(icp);
                        }
                    }
                    // Chained `, <c2> <k2> counter(s) [and <c3> <k3> counter(s)] on <subj2> [if <cond2>]` (`Arwen`, `Forge of Heroes`, `Incremental Blight/Growth`)
                    loop {
                        let ccp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_and = ts.eat_word("and");
                        if had_comma || had_and {
                            let mut next_pairs: Vec<(ValueExpr, CounterKind)> = Vec::new();
                            loop {
                                let np_cp = ts.checkpoint();
                                if !next_pairs.is_empty() && !ts.eat_word("and") {
                                    ts.restore(np_cp);
                                    break;
                                }
                                let c2 = if ts.eat_phrase(&["an", "additional"])
                                    || ts.eat_any_word(&["a", "an", "another"])
                                {
                                    Some(ValueExpr::Const(1))
                                } else {
                                    opt(ts, parse_value_expr)
                                };
                                if let Some(c2) = c2
                                    && let Ok(k2) = try_parse(ts, parse_counter_kind)
                                    && ts.eat_any_word(&["counter", "counters"])
                                {
                                    next_pairs.push((c2, k2));
                                    continue;
                                }
                                ts.restore(np_cp);
                                break;
                            }
                            if !next_pairs.is_empty() && ts.eat_word("on") {
                                let subj2_opt = if ts.eat_any_phrase(&[
                                    &["a", "second", "target"],
                                    &["a", "third", "target"],
                                ]) && let Ok(flt) =
                                    try_parse(ts, parse_object_filter)
                                {
                                    Some(SubjectRef::TargetObject {
                                        filter: Box::new(flt),
                                        count: crate::v2::ir::TargetCount::Exact(1),
                                        another: true,
                                    })
                                } else {
                                    try_parse(ts, parse_subject_ref).ok()
                                };
                                if let Some(subj2) = subj2_opt {
                                    let mut batch: Vec<Effect> = next_pairs
                                        .into_iter()
                                        .map(|(count, kind)| {
                                            mutate_obj(
                                                subj2.clone(),
                                                ObjectMutation::PutCounters { kind, count },
                                                Duration::Instant,
                                            )
                                        })
                                        .collect();
                                    let icp = ts.checkpoint();
                                    if ts.eat_word("if")
                                        && let Ok(cond2) =
                                            try_parse(ts, crate::v2::condition::parse_condition)
                                    {
                                        out.push(Effect::BranchCondition {
                                            condition: cond2,
                                            then_body: batch,
                                            else_body: Vec::new(),
                                        });
                                    } else {
                                        ts.restore(icp);
                                        out.append(&mut batch);
                                    }
                                    continue;
                                }
                            }
                        }
                        ts.restore(ccp);
                        break;
                    }
                    if is_choice {
                        return Ok((
                            vec![prompt_choice(
                                actor,
                                ChoiceKind::ChooseBranch(
                                    out.into_iter().map(|e| vec![e]).collect(),
                                ),
                            )],
                            (),
                        ));
                    }
                    {
                        let rcp = ts.checkpoint();
                        if out.len() == 1
                            && ts.eat_any_phrase(&[
                                &["or", "remove", "one", "from", "it"],
                                &["or", "remove", "a", "counter", "from", "it"],
                            ])
                        {
                            let put_eff = out.remove(0);
                            let kind = match &put_eff {
                                Effect::MutateObject {
                                    mutation: ObjectMutation::PutCounters { kind, .. },
                                    ..
                                } => kind.clone(),
                                _ => CounterKind::Any,
                            };
                            let rem_eff = mutate_obj(
                                subject.clone(),
                                ObjectMutation::RemoveCounters {
                                    kind,
                                    count: Some(ValueExpr::Const(1)),
                                    all: false,
                                },
                                Duration::Instant,
                            );
                            return Ok((
                                vec![prompt_choice(
                                    actor,
                                    ChoiceKind::ChooseBranch(vec![vec![put_eff], vec![rem_eff]]),
                                )],
                                (),
                            ));
                        }
                        ts.restore(rcp);
                    }
                    return Ok((out, ()));
                }
            }
            ts.restore(cp);
        }
        if ts.eat_phrase(&["its", "counters", "on"]) {
            let to = parse_subject_ref(ts)?;
            return Ok((
                vec![mutate_obj(
                    SubjectRef::SelfObject,
                    ObjectMutation::MoveCounters {
                        from: Box::new(SubjectRef::SelfObject),
                        to: Box::new(to),
                        kind: CounterKind::Any,
                        count: None,
                        any_number: false,
                    },
                    Duration::Instant,
                )],
                (),
            ));
        }
        if let Some(res) = super::zone_ext::try_parse_put_ext(ts, actor) {
            return res;
        }
        let (put_count, is_exact_put) = {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["up", "to"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
                && !ts.peek_phrase(&["of", "them"])
            {
                (
                    Some(CountSpec {
                        count: val,
                        up_to: true,
                        any_number: false,
                    }),
                    false,
                )
            } else if ts.eat_word("exactly")
                && let Ok(val) = try_parse(ts, parse_value_expr)
                && !ts.peek_phrase(&["of", "them"])
            {
                (Some(exact_count(val)), true)
            } else {
                ts.restore(pcp);
                (None, false)
            }
        };
        let is_random_put = ts.eat_phrase(&["a", "random"]) || ts.eat_word("random");
        let starts_indefinite_singular = !is_random_put
            && put_count.is_none()
            && ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an"));
        let mut subject = if let Ok(mut s) = try_parse(ts, parse_subject_ref) {
            if is_random_put && let SubjectRef::Group(ref mut flt) = s {
                flt.flags = flt.flags.union(crate::v2::ir::FilterFlags::AT_RANDOM);
            }
            s
        } else if ts.eat_word("one") {
            SubjectRef::OneOfThem(ValueExpr::Const(1))
        } else {
            return Err(ts.err("expected subject after `put`"));
        };
        let put_count = if put_count.is_none()
            && starts_indefinite_singular
            && matches!(subject, SubjectRef::Group(_))
        {
            Some(exact_count(ValueExpr::Const(1)))
        } else {
            put_count
        };
        if ts.eat_phrase(&["back", "in", "any", "order"]) {
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Move,
                    subject,
                    Vec::new(),
                    Some(ZoneDest {
                        zone: ZoneKind::Library,
                        owner: ZoneOwner::Default,
                        library_position: Some(crate::v2::ir::LibraryPosition::Top),
                        library_order: Some(crate::v2::ir::LibraryOrder::AnyOrder),
                        under_control: None,
                    }),
                )],
                (),
            ));
        }
        {
            let t_cp = ts.checkpoint();
            if ts.eat_phrase(&["on", "top"])
                && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("of"))
            {
                let order = if ts.eat_phrase(&["in", "any", "order"]) {
                    Some(crate::v2::ir::LibraryOrder::AnyOrder)
                } else if ts.eat_phrase(&["in", "a", "random", "order"]) {
                    Some(crate::v2::ir::LibraryOrder::RandomOrder)
                } else {
                    None
                };
                return Ok((
                    vec![simple_zone_op(
                        actor,
                        ZoneOpKind::Move,
                        subject,
                        Vec::new(),
                        Some(ZoneDest {
                            zone: ZoneKind::Library,
                            owner: ZoneOwner::Default,
                            library_position: Some(crate::v2::ir::LibraryPosition::Top),
                            library_order: order,
                            under_control: None,
                        }),
                    )],
                    (),
                ));
            }
            ts.restore(t_cp);
        }
        if ts.eat_any_phrase(&[
            &["from", "among", "the", "milled", "cards"],
            &["from", "among", "the", "exiled", "cards"],
            &["from", "among", "the", "revealed", "cards"],
            &["from", "among", "those", "cards"],
            &["from", "among", "them"],
        ]) {
            let pred = crate::v2::ir::FilterPredicate::AmongPriorCards;
            match &mut subject {
                SubjectRef::Group(f)
                | SubjectRef::All(f)
                | SubjectRef::Each(f)
                | SubjectRef::Counted { filter: f, .. }
                | SubjectRef::TargetObject { filter: f, .. } => {
                    if !f.predicates.contains(&pred) {
                        f.predicates.push(pred);
                    }
                }
                SubjectRef::OneOfThem(_) => {}
                _ => return Err(ts.err("cannot attach `from among` predicate to subject")),
            }
        }
        let mut from = parse_from_zone_list(ts)?;
        // Qualifying relative clause on graveyard owner (`from the graveyard of the player who controlled that creature the last time it became blocked by <subj>`)
        {
            let has_zone_src = !from.is_empty()
                || matches!(
                    &subject,
                    SubjectRef::Group(f)
                        | SubjectRef::All(f)
                        | SubjectRef::Each(f)
                        | SubjectRef::Counted { filter: f, .. }
                        | SubjectRef::TargetObject { filter: f, .. }
                        if !f.zones.is_empty()
                );
            if has_zone_src {
                let gcp = ts.checkpoint();
                let ctrl_subj = if ts.eat_phrase(&["who", "controlled", "that", "creature"]) {
                    Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
                } else if ts.eat_phrase(&["who", "controlled", "it"]) {
                    Some(SubjectRef::Anaphora(AnaphoraRef::It))
                } else {
                    None
                };
                if let Some(ctrl_subj) = ctrl_subj
                    && ts.eat_phrase(&["the", "last", "time", "it", "became", "blocked", "by"])
                    && let Ok(blocker) = try_parse(ts, parse_subject_ref)
                {
                    let pred = crate::v2::ir::FilterPredicate::HistoricalBlockerZoneOwner {
                        controlled: Box::new(ctrl_subj),
                        blocker: Box::new(blocker),
                    };
                    if let SubjectRef::Group(f)
                    | SubjectRef::All(f)
                    | SubjectRef::Each(f)
                    | SubjectRef::Counted { filter: f, .. }
                    | SubjectRef::TargetObject { filter: f, .. } = &mut subject
                    {
                        f.predicates.push(pred);
                    }
                } else {
                    ts.restore(gcp);
                }
            }
        }
        // `put <subj> into <library> just beneath the top <val> card(s) of that library`
        {
            let ucp = ts.checkpoint();
            if ts.eat_word("into")
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
                && zr.zone == ZoneKind::Library
                && ts.eat_phrase(&["just", "beneath", "the", "top"])
            {
                let depth_opt = if ts.eat_word("card") {
                    Some(ValueExpr::Const(1))
                } else if let Ok(d) = try_parse(ts, parse_value_expr)
                    && ts.eat_any_word(&["cards", "card"])
                {
                    Some(d)
                } else {
                    None
                };
                let tail_ok = ts.eat_any_phrase(&[&["of", "that", "library"], &["of", "it"]])
                    || (ts.eat_word("of")
                        && match try_parse(ts, parse_zone_ref) {
                            Ok(z) => z.zone == ZoneKind::Library,
                            Err(_) => false,
                        });
                if let Some(depth) = depth_opt
                    && tail_ok
                {
                    return Ok((
                        vec![Effect::PutCardUnderLibraryTop {
                            actor,
                            subject,
                            from,
                            owner: zr.owner,
                            depth,
                            count: put_count,
                        }],
                        (),
                    ));
                }
            }
            ts.restore(ucp);
        }
        if ts.peek_phrase(&["both", "on"]) {
            let _ = ts.eat_word("both");
        }
        let (mut dest, mut modifiers) = parse_zone_dest(ts)?;
        super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        let mut is_flipped = false;
        if ts.eat_phrase(&["face", "down"]) {
            modifiers.face_down = true;
            if ts.eat_phrase(&["and", "tapped"]) {
                modifiers.tapped = true;
            }
        } else if ts.eat_word("converted") {
            modifiers.transformed = true;
            super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        } else if dest.zone == ZoneKind::Battlefield && ts.eat_word("flipped") {
            is_flipped = true;
            super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        }
        let mut bf_mods = super::zone_ext::parse_trailing_battlefield_mods(
            ts,
            &subject,
            &mut dest,
            &mut modifiers,
        );
        let copy_orig_spell = dest.zone == ZoneKind::Stack
            && ts.eat_phrase(&["as", "a", "copy", "of", "the", "original", "spell"]);
        if ts.eat_word("from") {
            let first_from = parse_zone_ref(ts)?;
            let first_owner = first_from.owner;
            from.push(first_from);
            while ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or")) {
                let fcp = ts.checkpoint();
                let _ = ts.eat_word("or");
                if let Ok(mut next_from) = try_parse(ts, parse_zone_ref) {
                    if next_from.owner == ZoneOwner::Default {
                        next_from.owner = first_owner;
                    }
                    from.push(next_from);
                } else {
                    ts.restore(fcp);
                    break;
                }
            }
            if dest.zone == ZoneKind::Battlefield {
                let post_bf_mods = super::zone_ext::parse_trailing_battlefield_mods(
                    ts,
                    &subject,
                    &mut dest,
                    &mut modifiers,
                );
                bf_mods.extra.extend(post_bf_mods.extra);
                if bf_mods.defending.is_none() {
                    bf_mods.defending = post_bf_mods.defending;
                }
                bf_mods.or_planeswalker_or_battle |= post_bf_mods.or_planeswalker_or_battle;
                if bf_mods.blocked.is_none() {
                    bf_mods.blocked = post_bf_mods.blocked;
                }
            }
        }
        let _ = ts.eat_any_phrase(INSTEAD_OF_GY);
        if dest.zone == ZoneKind::Battlefield
            && matches!(subject, SubjectRef::Anaphora(AnaphoraRef::It))
            && from.is_empty()
            && put_count.is_none()
            && bf_mods.extra.is_empty()
            && bf_mods.defending.is_none()
            && bf_mods.blocked.is_none()
            && !bf_mods.or_planeswalker_or_battle
            && ts.eat_phrase(&["as", "a", "creature", "token"])
        {
            return Ok((
                vec![Effect::PutExternalObjectAsToken {
                    player: actor,
                    object_kind: crate::v2::ir::ExternalObjectKind::InanimateObject,
                    power: None,
                    toughness: None,
                    copy_characteristics: false,
                }],
                (),
            ));
        }
        let first_put = if dest.zone == ZoneKind::Battlefield && is_flipped {
            Effect::EntersFlipped {
                actor,
                subject: subject.clone(),
                from: from.clone(),
                to: dest,
                modifiers,
            }
        } else if dest.zone == ZoneKind::Battlefield && modifiers.tapped && modifiers.attacking {
            Effect::EntersTappedAndAttacking {
                actor,
                subject: subject.clone(),
                from: from.clone(),
                to: dest,
                defending: bf_mods.defending,
                or_planeswalker_or_battle: bf_mods.or_planeswalker_or_battle,
                modifiers,
                except: None,
                count: put_count.clone(),
            }
        } else if dest.zone == ZoneKind::Battlefield
            && let Some(blocked) = bf_mods.blocked
        {
            Effect::EntersBlocking {
                actor,
                subject: subject.clone(),
                blocked,
                from: from.clone(),
                to: dest,
            }
        } else if is_exact_put {
            Effect::ZoneOp {
                actor,
                op: ZoneOpKind::MoveExact,
                subject: subject.clone(),
                from: from.clone(),
                to: Some(dest),
                modifiers,
                except: None,
                count: put_count.clone(),
            }
        } else {
            move_zone_op(
                actor,
                subject.clone(),
                from.clone(),
                dest,
                modifiers,
                put_count.clone(),
            )
        };
        let mut out = super::zone_ext::maybe_wrap_put_or_dest(
            ts, actor, first_put, &subject, &from, &put_count,
        );
        if copy_orig_spell {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::BecomeCopyOfOriginalSpellOnStack,
                Duration::Instant,
            ));
        }
        out.extend(bf_mods.extra);
        let cp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(s2) = try_parse(ts, parse_subject_ref)
        {
            let from2 = if ts.eat_phrase(&["from", "anywhere"]) {
                Vec::new()
            } else {
                parse_from_zone_list(ts).unwrap_or_default()
            };
            if let Ok((mut d2, m2)) = try_parse(ts, parse_zone_dest) {
                super::zone_ext::parse_trailing_under_control(ts, &mut d2);
                out.push(move_zone_op(actor, s2, from2, d2, m2, None));
            } else {
                ts.restore(cp);
            }
        } else {
            ts.restore(cp);
        }
        return Ok((out, ()));
    }

    // 15. `move(s) [all | any number of | <cnt>] [<kind>] counter(s) from [among] <src> onto/to <dst>`
    if ts.eat_any_word(&["move", "moves"]) {
        if let Some(res) = super::zone_ext::try_parse_move_ext(ts) {
            return res;
        }
        let (count, any_number) = if ts.eat_phrase(&["any", "number", "of"]) {
            (None, true)
        } else if ts.eat_word("all") {
            (None, false)
        } else if ts.eat_any_word(&["a", "an"]) {
            (Some(ValueExpr::Const(1)), false)
        } else {
            (Some(parse_value_expr(ts)?), false)
        };
        let kind = if ts.eat_any_word(&["counter", "counters"]) {
            CounterKind::Any
        } else {
            let ck = parse_counter_kind(ts)?;
            if !ts.eat_any_word(&["counter", "counters"]) {
                return Err(ts.err("expected `counter(s)` after counter kind"));
            }
            ck
        };
        if !ts.eat_word("from") {
            return Err(ts.err("expected `from` in move counters"));
        }
        let from = parse_subject_ref(ts)?;
        if !ts.eat_any_word(&["onto", "to"]) {
            return Err(ts.err("expected `onto` or `to` in move counters"));
        }
        let to = parse_subject_ref(ts)?;
        return Ok((
            vec![mutate_obj(
                from.clone(),
                ObjectMutation::MoveCounters {
                    from: Box::new(from),
                    to: Box::new(to),
                    kind,
                    count,
                    any_number,
                },
                Duration::Instant,
            )],
            (),
        ));
    }

    // 16. `distribute [up to] [a number of | <val>] (<kind> counters | <sticker_kind> stickers) [equal to <val>] among <subj>`
    if ts.eat_any_word(&["distribute", "distributes"]) {
        let up_to = ts.eat_phrase(&["up", "to"]);
        // `distribute [up to] <N> [name|art|ability|power and toughness] stickers among <subj>` (`Roxi`)
        {
            let scp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && let Ok(max_count) = u8::try_from(n.max(1))
            {
                let skind = if ts.eat_phrase(&["name", "stickers"]) {
                    Some(crate::v2::ir::StickerKind::Name)
                } else if ts.eat_phrase(&["art", "stickers"]) {
                    Some(crate::v2::ir::StickerKind::Art)
                } else if ts.eat_phrase(&["ability", "stickers"]) {
                    Some(crate::v2::ir::StickerKind::Ability)
                } else if ts.eat_phrase(&["power", "and", "toughness", "stickers"]) {
                    Some(crate::v2::ir::StickerKind::PowerToughness)
                } else if ts.eat_word("stickers") {
                    Some(crate::v2::ir::StickerKind::Any)
                } else {
                    None
                };
                if let Some(kind) = skind
                    && ts.eat_word("among")
                    && let Ok(subject) = parse_distribute_target_subject(ts)
                {
                    return Ok((
                        vec![mutate_obj(
                            subject,
                            ObjectMutation::DistributeStickers {
                                kind,
                                max_count,
                                up_to,
                            },
                            Duration::Permanent,
                        )],
                        (),
                    ));
                }
            }
            ts.restore(scp);
        }
        let count_first = if ts.eat_phrase(&["a", "number", "of"]) {
            None
        } else if ts.eat_phrase(&["that", "many"]) {
            Some(ValueExpr::PriorActionCount(
                crate::v2::ir::PriorActionKind::ThatMany,
            ))
        } else {
            Some(parse_value_expr(ts)?)
        };
        let kind = parse_counter_kind(ts)?;
        if !ts.eat_any_word(&["counters", "counter"]) {
            return Err(ts.err("expected `counters` in distribute"));
        }
        let count = match count_first {
            Some(c) => c,
            None => {
                if !ts.eat_phrase(&["equal", "to"]) {
                    return Err(ts.err("expected `equal to` in distribute"));
                }
                parse_value_expr(ts)?
            }
        };
        if !ts.eat_word("among") {
            return Err(ts.err("expected `among` in distribute"));
        }
        let subject = parse_distribute_target_subject(ts)?;
        let mutation = ObjectMutation::DistributeCounters { kind, count, up_to };
        return Ok((vec![mutate_obj(subject, mutation, Duration::Instant)], ()));
    }

    // 17. `scry(ies) [a number of cards equal to] <N>` / `surveil(s) [a number of cards equal to] <N>` / `shuffle`
    if ts.eat_any_word(&["scry", "scries"]) {
        let _ = ts.eat_phrase(&["a", "number", "of", "cards", "equal", "to"]);
        let amount = parse_value_expr(ts)?;
        return Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::ScaledAction {
                    kind: ScaledPlayerAction::Scry,
                    amount,
                },
                Duration::Instant,
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["surveil", "surveils"]) {
        let _ = ts.eat_phrase(&["a", "number", "of", "cards", "equal", "to"]);
        let amount = parse_value_expr(ts)?;
        return Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::ScaledAction {
                    kind: ScaledPlayerAction::Surveil,
                    amount,
                },
                Duration::Instant,
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["shuffle", "shuffles"]) {
        if let Some(res) = super::zone_ext::try_parse_shuffle_ext(ts, actor) {
            return res;
        }
        // `shuffle(s) <count> <ProperName> card(s) into <zone>` (`Fludge, Gunk Guardian`: `shuffles three Gunk cards into their library`)
        {
            let tcp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && n >= 1
                && let Some(name_w) = ts.next_word()
                && name_w
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_uppercase())
                && ts.eat_any_word(&["card", "cards"])
                && ts.eat_word("into")
                && let Ok(destination) = try_parse(ts, parse_zone_ref)
            {
                return Ok((
                    vec![Effect::CreateTokenCards {
                        actor,
                        count: ValueExpr::Const(n),
                        card_name: name_w.to_owned(),
                        destination,
                        shuffle_into: true,
                    }],
                    (),
                ));
            }
            ts.restore(tcp);
        }
        {
            let scp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["their", "hand", "and", "graveyard"],
                &["your", "hand", "and", "graveyard"],
                &["their", "graveyard", "and", "hand"],
                &["your", "graveyard", "and", "hand"],
            ]) && ts.eat_word("into")
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                return Ok((
                    vec![simple_zone_op(
                        actor,
                        ZoneOpKind::Shuffle,
                        SubjectRef::HandOf(actor),
                        vec![
                            ZoneRef {
                                zone: ZoneKind::Hand,
                                owner: zref.owner,
                            },
                            ZoneRef {
                                zone: ZoneKind::Graveyard,
                                owner: zref.owner,
                            },
                        ],
                        Some(shuffled_zone_dest(ZoneKind::Library, zref.owner)),
                    )],
                    (),
                ));
            }
            ts.restore(scp);
        }
        {
            let scp = ts.checkpoint();
            if let Ok(from_z) = try_parse(ts, parse_zone_ref)
                && ts.eat_word("into")
                && let Ok(to_z) = try_parse(ts, parse_zone_ref)
            {
                return Ok((
                    vec![simple_zone_op(
                        actor,
                        ZoneOpKind::Shuffle,
                        all_zone_cards_subject(from_z),
                        vec![from_z],
                        Some(shuffled_zone_dest(to_z.zone, to_z.owner)),
                    )],
                    (),
                ));
            }
            ts.restore(scp);
        }
        {
            let rcp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["the", "rest", "of", "the", "revealed", "cards"],
                &["the", "rest", "of", "those", "cards"],
                &["the", "rest"],
            ]) && ts.eat_word("into")
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                return Ok((
                    vec![simple_zone_op(
                        actor,
                        ZoneOpKind::Shuffle,
                        SubjectRef::Anaphora(AnaphoraRef::TheRest),
                        Vec::new(),
                        Some(shuffled_zone_dest(zref.zone, zref.owner)),
                    )],
                    (),
                ));
            }
            ts.restore(rcp);
        }
        {
            let scp = ts.checkpoint();
            if let Ok(mut subject) = try_parse(ts, parse_subject_ref) {
                let mut from = Vec::new();
                {
                    let zcp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(fz) = try_parse(ts, parse_zone_ref)
                    {
                        subject = SubjectRef::Compound(vec![subject, all_zone_cards_subject(fz)]);
                    } else {
                        ts.restore(zcp);
                    }
                }
                if ts.eat_word("into")
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                {
                    if ts.eat_word("from")
                        && let Ok(fz) = try_parse(ts, parse_zone_ref)
                    {
                        from.push(fz);
                    }
                    let op = if ts.eat_word("transformed") {
                        ZoneOpKind::ShuffleTransformed
                    } else {
                        ZoneOpKind::Shuffle
                    };
                    return Ok((
                        vec![simple_zone_op(
                            actor,
                            op,
                            subject,
                            from,
                            Some(shuffled_zone_dest(zref.zone, zref.owner)),
                        )],
                        (),
                    ));
                }
            }
            ts.restore(scp);
        }
        let _ = ts.eat_any_phrase(&[
            &["your", "library"],
            &["their", "library"],
            &["their", "libraries"],
            &["that", "library"],
            &["that", "player's", "library"],
        ]);
        return Ok((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::Shuffle,
                SubjectRef::Player(actor),
                Vec::new(),
                None,
            )],
            (),
        ));
    }

    // 18. `search <zone> [, <zone>, and/or <zone>] for [all | any number of | up to | exactly] <N|X> <flt>`
    if ts.eat_any_word(&["search", "searches"]) {
        let mut searched_pile = false;
        let mut wrap_owner: Option<PlayerRef> = None;
        let mut libs = Vec::new();
        if ts.eat_any_phrase(&[&["the", "other", "pile"], &["that", "pile"]]) {
            searched_pile = true;
        } else {
            let gcp = ts.checkpoint();
            if ts.eat_word("the") {
                let mut bare_zones = Vec::new();
                loop {
                    let z_opt = if ts.eat_word("graveyard") {
                        Some(ZoneKind::Graveyard)
                    } else if ts.eat_word("hand") {
                        Some(ZoneKind::Hand)
                    } else if ts.eat_word("library") {
                        Some(ZoneKind::Library)
                    } else {
                        None
                    };
                    if let Some(zk) = z_opt {
                        bare_zones.push(zk);
                        let sep_cp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_conj = ts.eat_any_word(&["and/or", "and", "or"]);
                        if had_comma || had_conj {
                            continue;
                        }
                        ts.restore(sep_cp);
                    }
                    break;
                }
                if !bare_zones.is_empty()
                    && ts.eat_word("of")
                    && let Ok(owner_player) = try_parse(ts, parse_player_ref)
                {
                    wrap_owner = Some(owner_player);
                    for zk in bare_zones {
                        libs.push(ZoneRef {
                            zone: zk,
                            owner: ZoneOwner::ThatPlayer,
                        });
                    }
                } else {
                    ts.restore(gcp);
                }
            }
            if libs.is_empty() {
                let first_zone = parse_zone_ref(ts)?;
                let first_owner = first_zone.owner;
                libs.push(first_zone);
                loop {
                    let zcp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_conj = ts.eat_any_word(&["and/or", "and", "or"]);
                    if (had_comma || had_conj)
                        && let Ok(mut z2) = try_parse(ts, parse_zone_ref)
                    {
                        if z2.owner == ZoneOwner::Default
                            && matches!(
                                z2.zone,
                                ZoneKind::Graveyard | ZoneKind::Hand | ZoneKind::Library
                            )
                        {
                            z2.owner = first_owner;
                        }
                        libs.push(z2);
                        continue;
                    }
                    ts.restore(zcp);
                    break;
                }
            }
        }
        // `search <libs> and reveal (a|an) <flt>` (`Scavenger Hunt`)
        {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["and", "reveal"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                let mut effs = vec![counted_zone_op(
                    actor,
                    ZoneOpKind::SearchLibrary {
                        reveal: true,
                        shuffle: false,
                        exact: false,
                    },
                    SubjectRef::Group(Box::new(flt)),
                    libs,
                    None,
                    Some(CountSpec {
                        count: ValueExpr::Const(1),
                        up_to: true,
                        any_number: false,
                    }),
                )];
                if let Some(owner_player) = wrap_owner {
                    effs = vec![Effect::ForEach {
                        over: crate::v2::ir::ForEachDomain::Player(owner_player),
                        body: effs,
                    }];
                }
                return Ok((effs, ()));
            }
            ts.restore(rcp);
        }
        if !ts.eat_word("for") {
            return Err(ts.err("expected `for` in search library"));
        }
        if let Some(res) = super::zone_ext::try_parse_search_for_ext(ts, actor, &libs) {
            return res;
        }
        let any_number = ts.eat_phrase(&["any", "number", "of"]) || ts.eat_word("all");
        let up_to = !any_number && ts.eat_phrase(&["up", "to"]);
        let exact = !any_number && !up_to && ts.eat_word("exactly");
        let count = if any_number {
            ValueExpr::Const(0)
        } else if ts.eat_phrase(&["an", "additional"]) || ts.eat_any_word(&["a", "an", "any"]) {
            ValueExpr::Const(1)
        } else {
            try_parse(ts, parse_value_expr).unwrap_or(ValueExpr::Const(1))
        };
        let first_flt = parse_object_filter(ts)?;
        let mut flts = vec![first_flt];
        let mut saw_and = false;
        let mut saw_or = false;
        loop {
            let fcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let is_or = ts.eat_any_word(&["and/or", "or"]);
            let is_and = !is_or && ts.eat_word("and");
            let had_conj = is_or || is_and;
            if (had_comma || had_conj)
                && !ts.peek_phrase(&["put", "it"])
                && !ts.peek_phrase(&["put", "them"])
                && !ts.peek_phrase(&["put", "that"])
                && !ts.peek_phrase(&["put", "those"])
                && !ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "reveal" | "shuffle" | "exile" | "cast" | "play" | "then" | "combine"
                    )
                })
                && let Ok(next_flt) = try_parse(ts, parse_object_filter)
            {
                if is_and {
                    saw_and = true;
                } else if is_or {
                    saw_or = true;
                }
                flts.push(next_flt);
                continue;
            }
            ts.restore(fcp);
            break;
        }
        let search_subj = if flts.len() >= 2 && saw_and && !saw_or {
            if searched_pile {
                for f in &mut flts {
                    f.predicates
                        .push(crate::v2::ir::FilterPredicate::InChosenPile);
                }
            }
            SubjectRef::Compound(
                flts.into_iter()
                    .map(|f| SubjectRef::Group(Box::new(f)))
                    .collect(),
            )
        } else {
            let mut flt = if flts.len() == 1 {
                flts.remove(0)
            } else {
                ObjectFilter {
                    predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(flts)],
                    ..Default::default()
                }
            };
            if searched_pile {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::InChosenPile);
            }
            SubjectRef::Group(Box::new(flt))
        };
        // CR 701.19b: searching for cards with no stated quality ("a card", "two cards")
        // cannot fail to find unless the text explicitly says "up to" or "any number".
        let unrestricted_card_search = !up_to
            && !any_number
            && !searched_pile
            && matches!(
                &search_subj,
                SubjectRef::Group(f)
                    if **f == ObjectFilter {
                        any_card: true,
                        ..Default::default()
                    }
            );
        let exact = exact || unrestricted_card_search;
        let count_spec = Some(CountSpec {
            count,
            up_to: up_to || (!exact && !any_number),
            any_number,
        });
        if let Some(owner_player) = wrap_owner {
            let mut to_dest = None;
            let mut body = Vec::new();
            let ecp = ts.checkpoint();
            if ts.eat_comma()
                && ts.eat_any_phrase(&[&["exile", "those", "cards"], &["exile", "them"]])
            {
                to_dest = Some(simple_zone_dest(ZoneKind::Exile, ZoneOwner::Default));
            } else {
                ts.restore(ecp);
            }
            body.push(counted_zone_op(
                actor,
                ZoneOpKind::SearchLibrary {
                    reveal: false,
                    shuffle: false,
                    exact,
                },
                search_subj,
                libs,
                to_dest,
                count_spec,
            ));
            let scp = ts.checkpoint();
            if ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["then", "that", "player", "shuffles"],
                    &["then", "they", "shuffle"],
                ])
            {
                let _ =
                    ts.eat_any_phrase(&[&["their", "library"], &["that", "player's", "library"]]);
                body.push(simple_zone_op(
                    PlayerRef::ThatPlayer,
                    ZoneOpKind::Shuffle,
                    SubjectRef::Player(PlayerRef::ThatPlayer),
                    Vec::new(),
                    None,
                ));
            } else {
                ts.restore(scp);
            }
            return Ok((
                vec![Effect::ForEach {
                    over: crate::v2::ir::ForEachDomain::Player(owner_player),
                    body,
                }],
                (),
            ));
        }
        return Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::SearchLibrary {
                    reveal: false,
                    shuffle: false,
                    exact,
                },
                search_subj,
                libs,
                None,
                count_spec,
            )],
            (),
        ));
    }

    // 19. `reveal(s) ...`
    if ts.eat_any_word(&["combine", "combines"]) {
        let cp = ts.checkpoint();
        if let Ok(source) = try_parse(ts, parse_subject_ref) {
            let source_zone = if ts.eat_word("from") {
                try_parse(ts, parse_zone_ref).ok()
            } else {
                None
            };
            if ts.eat_word("with")
                && let Ok(host) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![Effect::CombineWithHost {
                        source: Box::new(source),
                        source_zone,
                        host: Box::new(host),
                    }],
                    (),
                ));
            }
        }
        ts.restore(cp);
        return Err(ts.err("expected `<source> with <host>` after `combine`"));
    }

    // 19. `reveal(s) ...`
    if ts.eat_any_word(&["reveal", "reveals"]) {
        if let Some(res) = super::zone_ext::try_parse_reveal_ext(ts, actor) {
            return res;
        }
        {
            let hcp = ts.checkpoint();
            let mut deferred = false;
            let cnt_opt = if ts.eat_phrase(&["a", "number", "of", "cards"]) {
                deferred = true;
                Some(ValueExpr::Const(1))
            } else if let Ok(v) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
            {
                Some(v)
            } else {
                None
            };
            if let Some(cnt) = cnt_opt {
                let is_top = ts.eat_phrase(&["from", "the", "top", "of"]);
                let has_from = is_top || ts.eat_word("from");
                if has_from && let Ok(zref) = try_parse(ts, parse_zone_ref) {
                    let final_cnt = if deferred && ts.eat_phrase(&["equal", "to"]) {
                        parse_value_expr(ts)?
                    } else {
                        cnt
                    };
                    return Ok((
                        vec![counted_zone_op(
                            actor,
                            if is_top {
                                ZoneOpKind::LookTop { reveal: true }
                            } else {
                                ZoneOpKind::Reveal
                            },
                            SubjectRef::Player(actor),
                            vec![zref],
                            None,
                            Some(exact_count(final_cnt)),
                        )],
                        (),
                    ));
                }
            }
            ts.restore(hcp);
        }
        // `reveal(s) cards from <zone> [at random] until <player> reveal(s) <flt>` (`Wormhole Warp`)
        {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "from"])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                let at_random = ts.eat_phrase(&["at", "random"]);
                if ts.eat_word("until")
                    && opt(ts, parse_player_ref).is_some()
                    && ts.eat_any_word(&["reveal", "reveals"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    return Ok((
                        vec![Effect::RevealFromZoneUntil {
                            actor,
                            zone,
                            at_random,
                            until_filter: Box::new(flt),
                        }],
                        (),
                    ));
                }
            }
            ts.restore(rcp);
        }
        {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "from", "the", "top", "of"])
                && let Some(zref) = if ts.eat_word("it") {
                    Some(ZoneRef {
                        zone: ZoneKind::Library,
                        owner: ZoneOwner::Default,
                    })
                } else {
                    try_parse(ts, parse_zone_ref).ok()
                }
                && ts.eat_word("until")
            {
                let mut count_spec = None;
                let flt_opt = if opt(ts, parse_player_ref).is_some()
                    && ts.eat_any_word(&["reveal", "reveals"])
                {
                    let deferred_num = ts.eat_phrase(&["a", "number", "of"]);
                    if !deferred_num && let Some(v) = opt(ts, parse_value_expr) {
                        count_spec = Some(exact_count(v));
                    }
                    let f = try_parse(ts, parse_object_filter).ok();
                    if deferred_num
                        && ts.eat_phrase(&["equal", "to"])
                        && let Ok(v) = try_parse(ts, parse_value_expr)
                    {
                        count_spec = Some(exact_count(v));
                    }
                    f
                } else {
                    // `until <flt> or <val> cards are revealed [, whichever comes first]` (`Thought Dissector`)
                    {
                        let td_cp = ts.checkpoint();
                        if let Ok(flt) = try_parse(ts, parse_object_filter)
                            && !flt.is_empty()
                            && ts.eat_word("or")
                            && let Ok(val) = try_parse(ts, parse_value_expr)
                            && ts.eat_any_word(&["cards", "card"])
                            && ts.eat_any_phrase(&[&["are", "revealed"], &["is", "revealed"]])
                        {
                            let wcp = ts.checkpoint();
                            if !(ts.eat_comma() && ts.eat_phrase(&["whichever", "comes", "first"]))
                            {
                                ts.restore(wcp);
                            }
                            let target_player = player_from_zone_owner(zref.owner, actor);
                            return Ok((
                                vec![Effect::ExileOrRevealUntil {
                                    actor,
                                    target_player,
                                    reveal_only: true,
                                    until_filter: Some(Box::new(flt)),
                                    until_count: None,
                                    or_total_cards: Some(val),
                                    until_total_mv: None,
                                }],
                                (),
                            ));
                        }
                        ts.restore(td_cp);
                    }
                    if let Some(v) = opt(ts, parse_value_expr) {
                        count_spec = Some(exact_count(v));
                    }
                    if let Ok(f) = try_parse(ts, parse_object_filter)
                        && ts.eat_any_phrase(&[&["is", "revealed"], &["are", "revealed"]])
                    {
                        let _ = ts.eat_any_phrase(&[
                            &["and", "exiles", "that", "card"],
                            &["and", "exile", "that", "card"],
                        ]);
                        Some(f)
                    } else {
                        None
                    }
                };
                if let Some(flt) = flt_opt {
                    return Ok((
                        vec![counted_zone_op(
                            actor,
                            ZoneOpKind::ExileUntilReveal {
                                filter: Box::new(flt),
                            },
                            SubjectRef::Player(actor),
                            vec![zref],
                            None,
                            count_spec,
                        )],
                        (),
                    ));
                }
            }
            ts.restore(rcp);
        }
        {
            let acp = ts.checkpoint();
            let add_cnt =
                if ts.eat_phrase(&["an", "additional", "card", "from", "the", "top", "of"]) {
                    Some(ValueExpr::Const(1))
                } else if let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["additional", "cards", "from", "the", "top", "of"])
                {
                    Some(ValueExpr::Const(n))
                } else {
                    None
                };
            if let Some(count) = add_cnt
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                return Ok((
                    vec![counted_zone_op(
                        actor,
                        ZoneOpKind::LookTop { reveal: true },
                        SubjectRef::Player(actor),
                        vec![zref],
                        None,
                        Some(exact_count(count)),
                    )],
                    (),
                ));
            }
            ts.restore(acp);
        }
        if ts.eat_phrase(&["the", "top"]) {
            let count = if ts.eat_word("card") {
                ValueExpr::Const(1)
            } else {
                let n = parse_value_expr(ts)?;
                if !ts.eat_any_word(&["cards", "card"]) {
                    return Err(ts.err("expected `card(s)` after `reveal the top`"));
                }
                n
            };
            let zref = if ts.eat_word("of") {
                parse_zone_ref(ts)?
            } else {
                ZoneRef {
                    zone: ZoneKind::Library,
                    owner: ZoneOwner::You,
                }
            };
            return Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::LookTop { reveal: true },
                    SubjectRef::Player(actor),
                    vec![zref],
                    None,
                    Some(exact_count(count)),
                )],
                (),
            ));
        }
        let subject = parse_subject_ref(ts)?;
        // Optional `or the top [<val>] card(s) of <zone>` (`Eladamri, Korvecdal`)
        {
            let ocp = ts.checkpoint();
            if ts.eat_phrase(&["or", "the", "top"]) {
                let top_cnt = if ts.eat_word("card") {
                    Some(ValueExpr::Const(1))
                } else if let Ok(n) = try_parse(ts, parse_value_expr)
                    && ts.eat_any_word(&["cards", "card"])
                {
                    Some(n)
                } else {
                    None
                };
                if let Some(cnt) = top_cnt
                    && ts.eat_word("of")
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                {
                    let rev1 = simple_zone_op(actor, ZoneOpKind::Reveal, subject, Vec::new(), None);
                    let rev2 = counted_zone_op(
                        actor,
                        ZoneOpKind::LookTop { reveal: true },
                        SubjectRef::Player(actor),
                        vec![zref],
                        None,
                        Some(exact_count(cnt)),
                    );
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseBranch(vec![vec![rev1], vec![rev2]]),
                        )],
                        (),
                    ));
                }
            }
            ts.restore(ocp);
        }
        let extra_top = super::zone_ext::try_eat_and_top_cards(ts);
        let mut out_rev = vec![simple_zone_op(
            actor,
            ZoneOpKind::Reveal,
            subject,
            Vec::new(),
            None,
        )];
        super::zone_ext::push_extra_top_reveal(&mut out_rev, actor, extra_top);
        return Ok((out_rev, ()));
    }
    if ts.eat_any_phrase(&[&["look", "at"], &["looks", "at"]]) {
        if let Some(res) = super::zone_ext::try_parse_look_ext(ts, actor) {
            return res;
        }
        if ts.eat_phrase(&["the", "bottom", "card", "of"]) {
            let zref = parse_zone_ref(ts)?;
            return Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::LookAt,
                    SubjectRef::BottomCardOf(zref),
                    vec![],
                    None,
                    None,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["the", "top"]) {
            let count = if ts.eat_word("card") {
                ValueExpr::Const(1)
            } else {
                let n = parse_value_expr(ts)?;
                if !ts.eat_any_word(&["cards", "card"]) {
                    return Err(ts.err("expected `card(s)` after `look at the top`"));
                }
                n
            };
            if !ts.eat_word("of") {
                return Err(ts.err("expected `of <library>` after `look at the top card(s)`"));
            }
            let zref = parse_zone_ref(ts)?;
            let _ = ts.eat_phrase(&["any", "time"]);
            return Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::LookTop { reveal: false },
                    SubjectRef::Player(actor),
                    vec![zref],
                    None,
                    Some(exact_count(count)),
                )],
                (),
            ));
        }
        let lcp = ts.checkpoint();
        if let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_phrase(&["from", "the", "top", "of"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::LookTop { reveal: false },
                    SubjectRef::Player(actor),
                    vec![zref],
                    None,
                    Some(exact_count(count)),
                )],
                (),
            ));
        }
        ts.restore(lcp);
        {
            let lp_cp = ts.checkpoint();
            if ts.eat_word("and") {
                let cast_only = if ts.eat_any_word(&["cast", "casts"]) {
                    Some(true)
                } else if ts.eat_any_word(&["play", "plays"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(cast_only) = cast_only
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    let free = ts.eat_any_phrase(&[
                        &["without", "paying", "its", "mana", "cost"],
                        &["without", "paying", "their", "mana", "costs"],
                    ]);
                    let dur = parse_trailing_duration(ts).unwrap_or(Duration::ForAsLongAsExiled);
                    let mut out = vec![
                        Effect::ScopedDuration {
                            duration: dur.clone(),
                            body: vec![simple_zone_op(
                                actor,
                                ZoneOpKind::LookAt,
                                subject.clone(),
                                Vec::new(),
                                None,
                            )],
                        },
                        mutate_player(
                            actor,
                            PlayerMutation::GrantPlayPermission {
                                cast_only,
                                subject: Box::new(subject),
                                free,
                            },
                            dur.clone(),
                        ),
                    ];
                    super::player_verbs_ext::parse_trailing_play_mana_rider(
                        ts, actor, dur, &mut out,
                    );
                    return Ok((out, ()));
                }
            }
            ts.restore(lp_cp);
        }
        {
            let zcp = ts.checkpoint();
            if let Ok(zref) = try_parse(ts, parse_zone_ref) {
                let mut out = vec![simple_zone_op(
                    actor,
                    ZoneOpKind::LookAt,
                    SubjectRef::Player(actor),
                    vec![zref],
                    None,
                )];
                loop {
                    let lcp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_and = ts.eat_word("and");
                    if !(had_comma || had_and) {
                        ts.restore(lcp);
                        break;
                    }
                    // Guard: do not consume a subsequent action verb clause (`and exile those cards...`).
                    if ts.peek_word().is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "exile"
                                | "exiles"
                                | "choose"
                                | "chooses"
                                | "discard"
                                | "discards"
                                | "put"
                                | "puts"
                                | "return"
                                | "returns"
                                | "reveal"
                                | "reveals"
                                | "draw"
                                | "draws"
                                | "sacrifice"
                                | "sacrifices"
                                | "destroy"
                                | "destroys"
                                | "create"
                                | "creates"
                                | "shuffle"
                                | "shuffles"
                                | "mill"
                                | "mills"
                                | "tap"
                                | "taps"
                                | "untap"
                                | "untaps"
                                | "cast"
                                | "casts"
                                | "play"
                                | "plays"
                                | "gain"
                                | "gains"
                                | "lose"
                                | "loses"
                                | "pay"
                                | "pays"
                                | "add"
                                | "adds"
                                | "search"
                                | "searches"
                                | "scry"
                                | "scries"
                                | "surveil"
                                | "surveils"
                                | "counter"
                                | "counters"
                                | "copy"
                                | "copies"
                                | "remove"
                                | "removes"
                                | "move"
                                | "moves"
                                | "attach"
                                | "attaches"
                                | "deal"
                                | "deals"
                                | "may"
                                | "then"
                                | "you"
                                | "they"
                        )
                    }) {
                        ts.restore(lcp);
                        break;
                    }
                    let item_cp = ts.checkpoint();
                    if ts.eat_phrase(&["the", "top"]) {
                        let cnt = if ts.eat_word("card") {
                            Some(ValueExpr::Const(1))
                        } else if let Ok(n) = try_parse(ts, parse_value_expr)
                            && ts.eat_any_word(&["cards", "card"])
                        {
                            Some(n)
                        } else {
                            None
                        };
                        if let Some(count) = cnt
                            && ts.eat_word("of")
                            && let Ok(z2) = try_parse(ts, parse_zone_ref)
                        {
                            out.push(counted_zone_op(
                                actor,
                                ZoneOpKind::LookTop { reveal: false },
                                SubjectRef::Player(actor),
                                vec![z2],
                                None,
                                Some(exact_count(count)),
                            ));
                            continue;
                        }
                    }
                    ts.restore(item_cp);
                    if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                        out.push(simple_zone_op(
                            actor,
                            ZoneOpKind::LookAt,
                            SubjectRef::Player(actor),
                            vec![z2],
                            None,
                        ));
                        continue;
                    }
                    ts.restore(item_cp);
                    if ts.eat_word("any")
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                    {
                        out.push(simple_zone_op(
                            actor,
                            ZoneOpKind::LookAt,
                            SubjectRef::All(Box::new(flt)),
                            Vec::new(),
                            None,
                        ));
                        continue;
                    }
                    ts.restore(item_cp);
                    if let Ok(subj) = try_parse(ts, parse_subject_ref)
                        && !matches!(subj, SubjectRef::Player(_))
                        && (ts.is_eof()
                            || matches!(
                                ts.peek().map(|t| &t.kind),
                                Some(TokenKind::Comma | TokenKind::Period | TokenKind::Semicolon)
                            )
                            || ts.peek_word().is_some_and(|w| {
                                w.eq_ignore_ascii_case("and")
                                    || w.eq_ignore_ascii_case("any")
                                    || w.eq_ignore_ascii_case("until")
                            }))
                    {
                        out.push(simple_zone_op(
                            actor,
                            ZoneOpKind::LookAt,
                            subj,
                            Vec::new(),
                            None,
                        ));
                        continue;
                    }
                    ts.restore(lcp);
                    break;
                }
                return Ok((out, ()));
            }
            ts.restore(zcp);
        }
        if let Ok(subject) = try_parse(ts, parse_subject_ref) {
            if ts.eat_phrase(&["any", "time"]) {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok((
                    vec![super::apply_continuous(
                        crate::v2::ir::StaticAbility::LookAtSubjectAnyTime {
                            player: actor,
                            subject,
                        },
                        dur,
                    )],
                    (),
                ));
            }
            let eff = simple_zone_op(actor, ZoneOpKind::LookAt, subject, Vec::new(), None);
            if let Some(dur) = parse_trailing_duration(ts) {
                return Ok((
                    vec![Effect::ScopedDuration {
                        duration: dur,
                        body: vec![eff],
                    }],
                    (),
                ));
            }
            return Ok((vec![eff], ()));
        }
        return Err(ts.err("expected target after `look at`"));
    }

    // 20. `separate(s) them into a face-down pile and a face-up pile`
    if ts.eat_any_word(&["separate", "separates"]) {
        let subject = parse_subject_ref(ts)?;
        if ts.eat_phrase(&[
            "into",
            "a",
            "face-down",
            "pile",
            "and",
            "a",
            "face-up",
            "pile",
        ]) {
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::SeparateIntoPiles {
                        pile_count: 2,
                        face_down_piles: 1,
                    },
                    subject,
                    Vec::new(),
                    None,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["into", "two", "piles"]) {
            return Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::SeparateIntoPiles {
                        pile_count: 2,
                        face_down_piles: 0,
                    },
                    subject,
                    Vec::new(),
                    None,
                )],
                (),
            ));
        }
        if let Some(res) = super::zone_ext::try_parse_separate_piles_ext(ts, actor, subject) {
            return res;
        }
        return Err(ts.err("expected pile specification after `separate`"));
    }

    // 21. `leave(s) <subj> in <zone> and put(s) the rest <dest>` (`Deliver Unto Evil`)
    if ts.eat_any_word(&["leave", "leaves"]) {
        let mut left_subj = parse_subject_ref(ts)?;
        let from_zone = if ts.eat_word("in") {
            parse_zone_ref(ts)?
        } else if let SubjectRef::Group(flt) | SubjectRef::All(flt) = &mut left_subj
            && !flt.zones.is_empty()
        {
            flt.zones.remove(0)
        } else {
            return Err(ts.err("expected `in <zone>` after `leave <subj>`"));
        };
        if !ts.eat_any_phrase(&[
            &["and", "put", "the", "rest"],
            &["and", "puts", "the", "rest"],
        ]) {
            return Err(ts.err("expected `and put the rest <dest>` after `leave`"));
        }
        let (mut dest, modifiers) = parse_zone_dest(ts)?;
        super::zone_ext::parse_trailing_under_control(ts, &mut dest);
        return Ok((
            vec![Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Move,
                subject: SubjectRef::Anaphora(AnaphoraRef::TheRest),
                from: vec![from_zone],
                to: Some(dest),
                modifiers,
                except: Some(Box::new(left_subj)),
                count: None,
            }],
            (),
        ));
    }

    Err(ts.err("expected player verb frame"))
}

fn parse_exile_with_counters(ts: &mut TokenStream<'_>) -> Option<(CounterKind, ValueExpr)> {
    if !ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("with"))
    {
        return None;
    }
    let wcp = ts.checkpoint();
    ts.eat_word("with");
    if ts.eat_phrase(&["a", "number", "of"]) {
        if let Ok(ck) = try_parse(ts, parse_counter_kind)
            && (ts.eat_word("counters") || ts.eat_word("counter"))
            && ts.eat_phrase(&["on", "it", "equal", "to"])
            && let Ok(val) = try_parse(ts, parse_value_expr)
        {
            return Some((ck, val));
        }
        ts.restore(wcp);
        return None;
    }
    let val = if ts.eat_word("a") || ts.eat_word("an") {
        ValueExpr::Const(1)
    } else if let Ok(v) = try_parse(ts, parse_value_expr) {
        v
    } else {
        ts.restore(wcp);
        return None;
    };
    if let Ok(ck) = try_parse(ts, parse_counter_kind)
        && (ts.eat_word("counters") || ts.eat_word("counter"))
    {
        let _ = ts.eat_phrase(&["on", "it"]) || ts.eat_phrase(&["on", "them"]);
        return Some((ck, val));
    }
    ts.restore(wcp);
    None
}

fn parse_distribute_target_subject(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    let dcp = ts.checkpoint();
    let mut nums = Vec::new();
    if let Some(first_n) = ts.next_number(false) {
        nums.push(first_n);
        loop {
            let lcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if (had_comma || had_or)
                && let Some(n) = ts.next_number(false)
            {
                nums.push(n);
                continue;
            }
            ts.restore(lcp);
            break;
        }
        if nums.len() >= 2
            && let Some(&max_n) = nums.iter().max()
        {
            let another = ts.eat_word("other");
            let is_target = ts.eat_word("target");
            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                if another {
                    flt.flags = flt.flags.union(crate::v2::ir::FilterFlags::EXCLUDE_SELF);
                }
                if is_target {
                    return Ok(SubjectRef::TargetObject {
                        filter: Box::new(flt),
                        count: crate::v2::ir::TargetCount::Range(
                            u16::try_from(nums.iter().copied().min().unwrap_or(1).max(1))
                                .unwrap_or(1),
                            u16::try_from(max_n.max(1)).unwrap_or(1),
                        ),
                        another,
                    });
                }
                return Ok(SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: CountSpec {
                        count: ValueExpr::Const(max_n),
                        up_to: true,
                        any_number: false,
                    },
                });
            }
        }
    }
    ts.restore(dcp);
    parse_subject_ref(ts)
}

fn player_from_zone_owner(owner: ZoneOwner, fallback: PlayerRef) -> PlayerRef {
    match owner {
        ZoneOwner::TargetOpponent => PlayerRef::TargetOpponent,
        ZoneOwner::TargetPlayer => PlayerRef::TargetPlayer,
        ZoneOwner::ThatPlayer => PlayerRef::ThatPlayer,
        ZoneOwner::You => PlayerRef::You,
        ZoneOwner::Opponent => PlayerRef::AnyOpponent,
        ZoneOwner::Opponents => PlayerRef::EachOpponent,
        ZoneOwner::EachPlayer => PlayerRef::EachPlayer,
        ZoneOwner::DefendingPlayer => PlayerRef::DefendingPlayer,
        ZoneOwner::ThoseOpponents => PlayerRef::ThoseOpponents,
        ZoneOwner::ThosePlayers => PlayerRef::ThosePlayers,
        ZoneOwner::EnchantedPlayer => PlayerRef::EnchantedPlayer,
        _ => fallback,
    }
}
