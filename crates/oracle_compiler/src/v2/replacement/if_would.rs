//! `If <event> would ...` replacement effect parser for `v2`.

use crate::v2::clause::parse_effect_sentence;
use crate::v2::filter::{parse_counter_kind, parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    DamageReplacement, ObjectFilter, PlayerRef, PlayerReplacementKind, PlayerTriggerKind,
    Replacement, ReplacementRuleKind, SubjectRef, TokenReplacementKind, TriggerEvent, ValueExpr,
    ZoneKind,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::static_ability::cond_ext::parse_static_condition;
use crate::v2::value::parse_value_expr;

use super::{eat_period_eof, lookup_predefined_token, parse_instead_clause, wrap_while_cond};

fn eat_mana_override_cost(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ManaCost> {
    if let Some(mc) = ts.eat_mana_cost() {
        Some(mc)
    } else if ts.eat_phrase(&["colorless", "mana"]) {
        Some(crate::v2::ir::ManaCost {
            symbols: vec![crate::v2::ir::ManaSymbol::Colorless],
        })
    } else {
        None
    }
}

fn eat_token_multiplier(ts: &mut TokenStream<'_>) -> Option<u8> {
    if ts.eat_phrase(&["twice", "that", "many"]) {
        Some(2)
    } else if ts.eat_phrase(&["three", "times", "that", "many"]) {
        Some(3)
    } else {
        None
    }
}

fn is_anaphoric_same_target(orig: &SubjectRef, tail: &SubjectRef) -> bool {
    use crate::v2::ir::AnaphoraRef;
    if orig == tail {
        return true;
    }
    match (orig, tail) {
        (SubjectRef::Player(_), SubjectRef::Player(PlayerRef::ThatPlayer)) => true,
        (
            SubjectRef::Group(flt) | SubjectRef::All(flt) | SubjectRef::Each(flt),
            SubjectRef::Anaphora(
                AnaphoraRef::ThatPermanent
                | AnaphoraRef::ThatCreature
                | AnaphoraRef::It
                | AnaphoraRef::Them
                | AnaphoraRef::ThosePermanents
                | AnaphoraRef::ThoseCreatures,
            ),
        ) => {
            matches!(
                tail,
                SubjectRef::Anaphora(
                    AnaphoraRef::ThatPermanent
                        | AnaphoraRef::It
                        | AnaphoraRef::Them
                        | AnaphoraRef::ThosePermanents
                )
            ) || (flt.any_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
                || (flt.all_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
        }
        (
            SubjectRef::SelfObject | SubjectRef::Anaphora(_),
            SubjectRef::Anaphora(
                AnaphoraRef::It
                | AnaphoraRef::ThatPermanent
                | AnaphoraRef::ThatCreature
                | AnaphoraRef::SameTarget,
            ),
        ) => true,
        (SubjectRef::Compound(a), SubjectRef::Compound(b)) if a.len() == 2 && b.len() == 2 => {
            let has_anaphora = b.iter().any(|e| {
                matches!(
                    e,
                    SubjectRef::Anaphora(_) | SubjectRef::Player(PlayerRef::ThatPlayer)
                )
            });
            if !has_anaphora {
                return false;
            }
            let plain_permanent = ObjectFilter {
                any_permanent: true,
                ..Default::default()
            };
            let match_elem = |x: &SubjectRef, y: &SubjectRef| {
                is_anaphoric_same_target(x, y)
                    || matches!(
                        (x, y),
                        (
                            SubjectRef::Group(_) | SubjectRef::All(_) | SubjectRef::Each(_),
                            SubjectRef::Group(g)
                        ) if g.as_ref() == &plain_permanent
                    )
                    || matches!(
                        (x, y),
                        (
                            SubjectRef::Player(_),
                            SubjectRef::Player(PlayerRef::AnyPlayer)
                        )
                    )
            };
            (match_elem(&a[0], &b[0]) && match_elem(&a[1], &b[1]))
                || (match_elem(&a[0], &b[1]) && match_elem(&a[1], &b[0]))
        }
        _ => false,
    }
}

fn resolve_optional_to_target(
    ts: &mut TokenStream<'_>,
    existing: &Option<SubjectRef>,
    allow_or_noun: bool,
) -> PResult<Option<SubjectRef>> {
    let cp = ts.checkpoint();
    if !ts.eat_word("to") {
        return Ok(existing.clone());
    }
    let first = match try_parse(ts, parse_subject_ref) {
        Ok(s) => s,
        Err(e) => {
            ts.restore(cp);
            return Err(e);
        }
    };
    let tail = if allow_or_noun && ts.eat_word("or") {
        let second = if let Ok(s2) = try_parse(ts, parse_subject_ref) {
            s2
        } else if ts.eat_word("permanent") {
            SubjectRef::Group(Box::new(ObjectFilter {
                any_permanent: true,
                ..Default::default()
            }))
        } else if ts.eat_word("player") {
            SubjectRef::Player(PlayerRef::AnyPlayer)
        } else {
            ts.restore(cp);
            return Err(ts.err("expected target after `or` in damage replacement"));
        };
        SubjectRef::Compound(vec![first, second])
    } else {
        first
    };
    match existing {
        None => Ok(Some(tail)),
        Some(orig) if is_anaphoric_same_target(orig, &tail) => Ok(Some(orig.clone())),
        Some(_) => {
            ts.restore(cp);
            Err(ts.err("conflicting target in damage replacement"))
        }
    }
}

pub(super) fn parse_if_would_replacement(ts: &mut TokenStream<'_>) -> PResult<Replacement> {
    // 1a0. Opening hand battlefield start (`If ~ is in your opening hand, you may begin the game with it/~ on the battlefield.`)
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_phrase(&["is", "in", "your", "opening", "hand"])
            && ts.eat_comma()
            && ts.eat_phrase(&["you", "may", "begin", "the", "game", "with"])
            && (ts.eat_word("it") || ts.eat_tilde())
            && ts.eat_phrase(&["on", "the", "battlefield"])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::Rule(
                ReplacementRuleKind::OpeningHandOnBattlefield,
            ));
        }
        ts.restore(cp);
    }

    // 1a0c2. Subject `would` replacements
    {
        let cp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("would")
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["be", "dealt", "damage"])
                && ts.eat_comma()
                && ts.eat_phrase(&["prevent", "that", "damage", "and"])
                && let Ok(rider) = try_parse(ts, parse_effect_sentence)
                && !rider.is_empty()
                && eat_period_eof(ts)
            {
                return Ok(Replacement::DamageRule(
                    DamageReplacement::PreventWithRider {
                        target: subj,
                        condition: None,
                        rider,
                    },
                ));
            }
            ts.restore(wcp);
            if matches!(subj, SubjectRef::SelfObject)
                && ts.eat_word("die")
                && ts.eat_comma()
                && let Ok(instead) = try_parse(ts, parse_instead_clause)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::Dies {
                        subject: SubjectRef::SelfObject,
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
    }

    // 1a0c2b. `If you tap a [basic] land for mana, it produces (twice|three times) as much of that mana instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "tap", "a"]) {
            let basic_only = ts.eat_word("basic");
            if ts.eat_word("land")
                && ts.eat_phrase(&["for", "mana"])
                && ts.eat_comma()
                && ts.eat_phrase(&["it", "produces"])
            {
                let factor = if ts.eat_word("twice") {
                    Some(2u8)
                } else if ts.eat_phrase(&["three", "times"]) {
                    Some(3u8)
                } else {
                    None
                };
                if let Some(factor) = factor
                    && ts.eat_phrase(&["as", "much", "of", "that", "mana"])
                    && ts.eat_word("instead")
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::PlayerRule {
                        player: PlayerRef::You,
                        rule: PlayerReplacementKind::TapLandManaMultiply { basic_only, factor },
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 1a0c3. `If you would scry / roll dice / get counters / draw ...`
    {
        let ycp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would"]) {
            let ybody = ts.checkpoint();
            if ts.eat_word("roll")
                && ts.eat_phrase(&["one", "or", "more", "dice"])
                && ts.eat_comma()
                && ts.eat_word("instead")
                && ts.eat_word("roll")
                && ts.eat_phrase(&["that", "many", "dice", "plus"])
                && ts.next_number(false) == Some(1)
                && ts.eat_word("and")
                && ts.eat_phrase(&["ignore", "the", "lowest", "roll"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player: PlayerRef::You,
                    rule: PlayerReplacementKind::RollDicePlusOneIgnoreLowest,
                });
            }
            ts.restore(ybody);
            if ts.eat_phrase(&["scry", "a", "number", "of", "cards"]) && ts.eat_comma() {
                let s_cp = ts.checkpoint();
                if ts.eat_phrase(&["scry", "that", "many", "cards", "plus"])
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_word("instead")
                {
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: PlayerTriggerKind::Scry,
                            },
                            instead: vec![crate::v2::ir::Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: crate::v2::ir::PlayerMutation::ScaledAction {
                                    kind: crate::v2::ir::ScaledPlayerAction::Scry,
                                    amount: ValueExpr::Add(
                                        Box::new(ValueExpr::PriorActionCount(
                                            crate::v2::ir::PriorActionKind::ThatMany,
                                        )),
                                        Box::new(ValueExpr::Const(n)),
                                    ),
                                },
                                duration: crate::v2::ir::Duration::Instant,
                            }],
                        });
                    }
                }
                ts.restore(s_cp);
                if let Ok(instead) = parse_instead_clause(ts) {
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: PlayerTriggerKind::Scry,
                            },
                            instead,
                        });
                    }
                }
            }
            ts.restore(ybody);
            if ts.eat_phrase(&["get", "one", "or", "more"]) {
                let kind_opt = if matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(crate::v2::lexer::TokenKind::Mana(
                        crate::v2::ir::ManaSymbol::Energy
                    ))
                ) {
                    ts.next_tok();
                    Some(Some(crate::v2::ir::CounterKind::Energy))
                } else if ts.eat_word("counters") {
                    Some(None)
                } else {
                    None
                };
                if let Some(kind) = kind_opt
                    && ts.eat_comma()
                    && ts.eat_phrase(&["you", "get"])
                {
                    let (add, factor) = if ts.eat_phrase(&["twice", "that", "many"]) {
                        (0i16, 2u8)
                    } else if ts.eat_phrase(&["that", "many", "plus"])
                        && let Some(n) = ts.next_number(false)
                        && n > 0
                    {
                        (i16::try_from(n).unwrap_or(1), 1u8)
                    } else {
                        (0, 0)
                    };
                    if add != 0 || factor > 1 {
                        let _ = ts
                            .eat_phrase(&["of", "each", "of", "those", "kinds", "of", "counters"])
                            || ts.eat_phrase(&["of", "those", "counters"])
                            || (matches!(
                                ts.peek().map(|t| &t.kind),
                                Some(crate::v2::lexer::TokenKind::Mana(
                                    crate::v2::ir::ManaSymbol::Energy
                                ))
                            ) && ts.next_tok().is_some());
                        if ts.eat_word("instead") {
                            let _ = ts.eat_period();
                            if ts.is_eof() {
                                return Ok(Replacement::CounterRule {
                                    filter: ObjectFilter::default(),
                                    include_players: true,
                                    kind,
                                    add,
                                    factor,
                                });
                            }
                        }
                    }
                }
            }
            ts.restore(ybody);
            if ts.eat_phrase(&["draw", "one", "or", "more", "cards"])
                && ts.eat_comma()
                && {
                    let _ = ts.eat_word("you");
                    ts.eat_phrase(&["draw", "that", "many", "cards", "plus"])
                }
                && let Some(n) = ts.next_number(false)
                && ts.eat_word("instead")
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::PlayerAction {
                            player: PlayerRef::You,
                            action: PlayerTriggerKind::CardDrawn,
                        },
                        instead: vec![crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Draw,
                            subject: SubjectRef::Player(PlayerRef::You),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: Some(crate::v2::ir::CountSpec {
                                count: ValueExpr::Add(
                                    Box::new(ValueExpr::PriorActionCount(
                                        crate::v2::ir::PriorActionKind::ThatMany,
                                    )),
                                    Box::new(ValueExpr::Const(n)),
                                ),
                                up_to: false,
                                any_number: false,
                            }),
                        }],
                    });
                }
            }
        }
        ts.restore(ycp);
    }

    // 1a0c3b. `If a source would deal damage to ~, prevent that damage. <rider>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "source", "would", "deal", "damage", "to"])
            && ts.eat_tilde()
            && ts.eat_comma()
            && ts.eat_phrase(&["prevent", "that", "damage"])
            && ts.eat_period()
            && let Ok(rider) = try_parse(ts, parse_effect_sentence)
            && !rider.is_empty()
            && eat_period_eof(ts)
        {
            return Ok(Replacement::DamageRule(
                DamageReplacement::PreventWithRider {
                    target: SubjectRef::SelfObject,
                    condition: None,
                    rider,
                },
            ));
        }
        ts.restore(cp);
    }

    // 1a0c. `If ~ would leave the battlefield, exile it instead of putting it anywhere else.`
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_phrase(&["would", "leave", "the", "battlefield"])
            && ts.eat_comma()
            && ts.eat_phrase(&[
                "exile", "it", "instead", "of", "putting", "it", "anywhere", "else",
            ])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::Rule(
                ReplacementRuleKind::LeaveBattlefieldExileInstead,
            ));
        }
        ts.restore(cp);
    }

    // 1a0d. `If an opponent would lose life [during your turn], they lose twice that much life instead.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "lose", "life"])
        {
            let during_your_turn = ts.eat_phrase(&["during", "your", "turn"]);
            if ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["they", "lose", "twice", "that", "much", "life", "instead"],
                    &[
                        "that", "player", "loses", "twice", "that", "much", "life", "instead",
                    ],
                ])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::LoseLifeMultiply {
                        factor: 2,
                        during_your_turn,
                    },
                });
            }
        }
        ts.restore(cp);
    }

    // 1a0d2. Life-gain-to-loss and extra-turn-skip replacements
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref) {
            if ts.eat_phrase(&["would", "gain", "life"])
                && ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["that", "player", "loses", "that", "much", "life", "instead"],
                    &["they", "lose", "that", "much", "life", "instead"],
                ])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::LoseLifeInsteadOfGain(player));
            }
            ts.restore(cp);
            if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
                && ts.eat_phrase(&["would", "begin", "an", "extra", "turn"])
                && ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["that", "player", "skips", "that", "turn", "instead"],
                    &["they", "skip", "that", "turn", "instead"],
                ])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::SkipExtraTurn,
                });
            }
        }
        ts.restore(cp);
    }

    // 1a0f3. `If <player> would mill one or more cards, <player> mill(s) that many cards plus <N> instead.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "mill", "one", "or", "more", "cards"])
            && ts.eat_comma()
            && try_parse(ts, crate::v2::filter::parse_player_ref).is_ok()
            && (ts.eat_word("mill") || ts.eat_word("mills"))
            && ts.eat_phrase(&["that", "many", "cards", "plus"])
            && let Ok(extra) = try_parse(ts, parse_value_expr)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: crate::v2::ir::PlayerObjectTriggerKind::MillsCard,
                    filter: None,
                },
                instead: vec![crate::v2::ir::Effect::ZoneOp {
                    actor: player,
                    op: crate::v2::ir::ZoneOpKind::Mill,
                    subject: SubjectRef::Player(player),
                    from: vec![crate::v2::ir::ZoneRef {
                        zone: ZoneKind::Library,
                        owner: crate::v2::ir::ZoneOwner::ThatPlayer,
                    }],
                    to: None,
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    except: None,
                    count: Some(crate::v2::ir::CountSpec {
                        count: ValueExpr::Add(
                            Box::new(ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::ThatMany,
                            )),
                            Box::new(extra),
                        ),
                        up_to: false,
                        any_number: false,
                    }),
                }],
            });
        }
        ts.restore(cp);
    }

    // 1a0f. `If a land is tapped for mana, it produces [{M} | colorless mana] instead of any other type [and amount].`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "land", "is", "tapped", "for", "mana"])
            && ts.eat_comma()
            && ts.eat_phrase(&["it", "produces"])
            && let Some(mc) = eat_mana_override_cost(ts)
            && ts.eat_phrase(&["instead", "of", "any", "other", "type"])
        {
            let _ = ts.eat_phrase(&["and", "amount"]);
            if eat_period_eof(ts) {
                return Ok(Replacement::Rule(ReplacementRuleKind::ManaOverride(mc)));
            }
        }
        ts.restore(cp);
    }

    // 1a0b. Daybound enter (`If it's neither day nor night, it becomes day as ~ enters.`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["it's", "neither", "day", "nor", "night"])
            && ts.eat_comma()
            && ts.eat_phrase(&["it", "becomes", "day", "as"])
            && ts.eat_tilde()
            && ts.eat_word("enters")
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Ok(Replacement::Rule(ReplacementRuleKind::BecomesDayOnEnter));
            }
        }
        ts.restore(cp);
    }

    // 1a. Token creation replacements
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["an", "effect", "would", "create", "one", "or", "more"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.token == Some(true)
            && (flt.controller == Some(crate::ast::ControllerRelation::You)
                || ts.eat_phrase(&["under", "your", "control"]))
            && ts.eat_comma()
            && ts.eat_phrase(&["it", "creates"])
            && let Some(factor) = eat_token_multiplier(ts)
            && ts.eat_phrase(&["of", "those", "tokens", "instead"])
        {
            let _ = ts.eat_period();
            ts.expect_eof()?;
            return Ok(Replacement::TokenRule {
                controller: PlayerRef::You,
                filter: (!flt.any_types.is_empty()).then_some(flt),
                rule: TokenReplacementKind::Multiply(factor),
            });
        }
        ts.restore(cp);
        if ts.eat_phrase(&["one", "or", "more"]) {
            let filter = if ts.eat_word("creature") {
                Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                })
            } else if ts.eat_word("artifact") {
                Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ARTIFACT,
                    ..Default::default()
                })
            } else if ts.eat_word("enchantment") {
                Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ENCHANTMENT,
                    ..Default::default()
                })
            } else {
                None
            };
            if ts.eat_phrase(&["tokens", "would", "be", "created"]) {
                let controller = if ts.eat_phrase(&["under", "your", "control"]) {
                    PlayerRef::You
                } else {
                    PlayerRef::EachPlayer
                };
                if ts.eat_comma() {
                    if let Some(factor) = eat_token_multiplier(ts)
                        && ts.eat_phrase(&["of", "those", "tokens", "are", "created", "instead"])
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(Replacement::TokenRule {
                            controller,
                            filter,
                            rule: TokenReplacementKind::Multiply(factor),
                        });
                    }
                    {
                        let dcp = ts.checkpoint();
                        if ts.peek_phrase(&["that", "many"])
                            && let Ok((_, spec, _)) =
                                try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                            && ts.eat_phrase(&["are", "created", "instead"])
                        {
                            let _ = ts.eat_period();
                            if ts.is_eof() {
                                return Ok(Replacement::TokenRule {
                                    controller,
                                    filter,
                                    rule: TokenReplacementKind::Replace(Box::new(spec)),
                                });
                            }
                        }
                        ts.restore(dcp);
                    }
                    if ts.eat_phrase(&["those", "tokens", "plus"]) {
                        let t_cp = ts.checkpoint();
                        let _ = ts.eat_phrase(&["an", "additional"])
                            || ts.eat_word("a")
                            || ts.eat_word("an");
                        if let Some(w) = ts.peek_word()
                            && let Some(pt) = lookup_predefined_token(&w.to_ascii_lowercase())
                        {
                            ts.next_word();
                            if (ts.eat_word("token") || ts.eat_word("tokens"))
                                && ts.eat_phrase(&["are", "created", "instead"])
                            {
                                let _ = ts.eat_period();
                                if ts.is_eof() {
                                    return Ok(Replacement::TokenRule {
                                        controller,
                                        filter,
                                        rule: TokenReplacementKind::Bonus {
                                            spec: Box::new(crate::v2::ir::TokenSpec::Predefined(
                                                pt,
                                            )),
                                            count: ValueExpr::Const(1),
                                        },
                                    });
                                }
                            }
                        }
                        ts.restore(t_cp);
                        if let Ok((bonus_count, spec, _)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                            && ts.eat_phrase(&["are", "created", "instead"])
                        {
                            let _ = ts.eat_period();
                            if ts.is_eof() {
                                return Ok(Replacement::TokenRule {
                                    controller,
                                    filter,
                                    rule: TokenReplacementKind::Bonus {
                                        spec: Box::new(spec),
                                        count: bonus_count,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["you", "would", "create", "one", "or", "more"]) {
            let mut filter: Option<ObjectFilter> = None;
            if let Some(w) = ts.peek_word()
                && let Some(pt) = lookup_predefined_token(&w.to_ascii_lowercase())
            {
                ts.next_word();
                filter = Some(ObjectFilter {
                    token: Some(true),
                    subtypes: vec![format!("{pt:?}")],
                    ..Default::default()
                });
            } else if ts.eat_word("artifact") {
                filter = Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ARTIFACT,
                    ..Default::default()
                });
            } else if ts.eat_word("creature") {
                filter = Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                });
            } else if ts.eat_word("enchantment") {
                filter = Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ENCHANTMENT,
                    ..Default::default()
                });
            }
            if (ts.eat_word("tokens") || ts.eat_word("token")) && ts.eat_comma() {
                // `you may instead create <tok1> or <tok2>` (`Jinnie Fay, Jetmir's Second`)
                {
                    let jf_cp = ts.checkpoint();
                    if ts.eat_phrase(&["you", "may", "instead", "create"])
                        && let Ok((c1, spec1, mods1)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && ts.eat_word("or")
                        && let Ok((c2, spec2, mods2)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerObjectEvent {
                                player: PlayerRef::You,
                                kind: crate::v2::ir::PlayerObjectTriggerKind::CreatesTokens,
                                filter: filter.or(Some(ObjectFilter {
                                    token: Some(true),
                                    ..Default::default()
                                })),
                            },
                            instead: vec![crate::v2::ir::Effect::Optional {
                                actor: PlayerRef::You,
                                body: vec![crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::ChooseBranch(vec![
                                        vec![crate::v2::ir::Effect::CreateToken {
                                            controller: PlayerRef::You,
                                            count: c1,
                                            spec: spec1,
                                            modifiers: mods1,
                                        }],
                                        vec![crate::v2::ir::Effect::CreateToken {
                                            controller: PlayerRef::You,
                                            count: c2,
                                            spec: spec2,
                                            modifiers: mods2,
                                        }],
                                    ]),
                                }],
                            }],
                        });
                    }
                    ts.restore(jf_cp);
                }
                if ts.eat_phrase(&["instead", "create", "those", "tokens", "plus"]) {
                    if let Ok((bonus_count, spec, _)) =
                        try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                    {
                        let _ = ts.eat_period();
                        if ts.is_eof() {
                            return Ok(Replacement::TokenRule {
                                controller: PlayerRef::You,
                                filter,
                                rule: TokenReplacementKind::Bonus {
                                    spec: Box::new(spec),
                                    count: bonus_count,
                                },
                            });
                        }
                    }
                } else if ts.eat_phrase(&["instead", "create"])
                    && let Ok((_, spec1, _)) =
                        try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::TokenRule {
                        controller: PlayerRef::You,
                        filter,
                        rule: TokenReplacementKind::Replace(Box::new(spec1)),
                    });
                }
            }
        }
        ts.restore(cp);
        // `If you would create a <Predef1>, <Predef2>, or <Predef3> token, instead create one of each.` (`Academy Manufactor`)
        if ts.eat_phrase(&["you", "would", "create"]) && ts.eat_any_word(&["a", "an"]) {
            let mut predefs: Vec<crate::v2::ir::PredefinedToken> = Vec::new();
            while let Some(w) = ts.peek_word()
                && let Some(pt) = lookup_predefined_token(&w.to_ascii_lowercase())
            {
                ts.next_word();
                predefs.push(pt);
                let scp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_or = ts.eat_word("or");
                if !had_comma && !had_or {
                    ts.restore(scp);
                    break;
                }
            }
            if predefs.len() >= 2
                && ts.eat_word("token")
                && ts.eat_comma()
                && ts.eat_phrase(&["instead", "create", "one", "of", "each"])
                && eat_period_eof(ts)
            {
                let subtypes = predefs.iter().map(|pt| format!("{pt:?}")).collect();
                let instead = predefs
                    .into_iter()
                    .map(|pt| crate::v2::ir::Effect::CreateToken {
                        controller: PlayerRef::You,
                        count: ValueExpr::Const(1),
                        spec: crate::v2::ir::TokenSpec::Predefined(pt),
                        modifiers: crate::v2::ir::EntryModifiers::default(),
                    })
                    .collect();
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::PlayerObjectEvent {
                        player: PlayerRef::You,
                        kind: crate::v2::ir::PlayerObjectTriggerKind::CreatesTokens,
                        filter: Some(ObjectFilter {
                            token: Some(true),
                            subtypes,
                            subtypes_match_any: true,
                            ..Default::default()
                        }),
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
        // `If you would create a/an <Subtype|Predefined|Type> token, [instead] create <spec> [instead]`
        // and `If you would create a <Predefined> token, instead create a <same> token and <bonus>.`
        if ts.eat_phrase(&["you", "would", "create"]) && ts.eat_any_word(&["a", "an"]) {
            let mut filter: Option<ObjectFilter> = None;
            let mut matched_predefined: Option<crate::v2::ir::PredefinedToken> = None;
            if let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if let Some(pt) = lookup_predefined_token(&low) {
                    ts.next_word();
                    matched_predefined = Some(pt);
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        subtypes: vec![format!("{pt:?}")],
                        ..Default::default()
                    });
                } else if ts.eat_word("artifact") {
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        any_types: crate::ast::CardTypeMask::ARTIFACT,
                        ..Default::default()
                    });
                } else if ts.eat_word("creature") {
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    });
                } else if ts.eat_word("enchantment") {
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        any_types: crate::ast::CardTypeMask::ENCHANTMENT,
                        ..Default::default()
                    });
                } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                    let sub = sub.to_string();
                    ts.next_word();
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        subtypes: vec![sub],
                        ..Default::default()
                    });
                }
            }
            if filter.is_some() && ts.eat_word("token") && ts.eat_comma() {
                let leading_instead = ts.eat_word("instead");
                if ts.eat_word("create")
                    && let Ok((count1, spec1, _)) =
                        try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                {
                    if leading_instead
                        && ts.eat_word("and")
                        && count1 == ValueExpr::Const(1)
                        && matched_predefined.is_some_and(|pt| {
                            matches!(spec1, crate::v2::ir::TokenSpec::Predefined(p) if p == pt)
                        })
                        && let Ok((bonus_count, bonus_spec, _)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::TokenRule {
                            controller: PlayerRef::You,
                            filter,
                            rule: TokenReplacementKind::Bonus {
                                spec: Box::new(bonus_spec),
                                count: bonus_count,
                            },
                        });
                    }
                    if (leading_instead || ts.eat_word("instead")) && eat_period_eof(ts) {
                        return Ok(Replacement::TokenRule {
                            controller: PlayerRef::You,
                            filter,
                            rule: TokenReplacementKind::Replace(Box::new(spec1)),
                        });
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1b0. `If you would put one or more [<kind>] counters on <a permanent or player | flt>, put <twice that many | that many plus N> [of each of those kinds of counters | of those counters] on <that permanent [or player] | it> instead.`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "put", "one", "or", "more"]) {
            let kind = opt(ts, parse_counter_kind);
            if ts.eat_phrase(&["counters", "on"]) {
                let (flt_opt, include_players) =
                    if ts.eat_phrase(&["a", "permanent", "or", "player"]) {
                        (
                            Some(ObjectFilter {
                                any_permanent: true,
                                ..Default::default()
                            }),
                            true,
                        )
                    } else {
                        let f = try_parse(ts, parse_object_filter).ok();
                        let inc_p = f.is_some()
                            && (ts.eat_phrase(&["or", "on", "yourself"])
                                || ts.eat_phrase(&["or", "yourself"]));
                        (f, inc_p)
                    };
                if let Some(flt) = flt_opt
                    && ts.eat_comma()
                    && (ts.eat_phrase(&["you", "put"]) || ts.eat_word("put"))
                {
                    let mod_opt = if let Some(factor) = eat_token_multiplier(ts) {
                        Some((0i16, factor))
                    } else if ts.eat_phrase(&["that", "many", "plus"])
                        && let Some(n) = ts.next_number(false)
                        && let Ok(n16) = i16::try_from(n)
                        && n16 > 0
                    {
                        Some((n16, 1u8))
                    } else {
                        None
                    };
                    if let Some((add, factor)) = mod_opt {
                        let _ = ts.eat_any_phrase(&[
                            &["of", "each", "of", "those", "kinds", "of", "counters"],
                            &["of", "those", "counters"],
                        ]);
                        if ts.eat_word("on")
                            && (ts.eat_phrase(&["that", "permanent", "or", "player"])
                                || try_parse(ts, parse_subject_ref).is_ok())
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::CounterRule {
                                filter: flt,
                                include_players,
                                kind,
                                add,
                                factor,
                            });
                        }
                    }
                }
            }
        }
        ts.restore(ccp);
    }

    // 1a2. `If an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.` (Vorinclex)
    {
        let vcp = ts.checkpoint();
        if matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::AnyOpponent)
        ) && ts.eat_word("would")
            && ts.eat_word("put")
            && ts.eat_phrase(&["one", "or", "more", "counters"])
            && ts.eat_word("on")
            && ts.eat_phrase(&["a", "permanent", "or", "player"])
            && ts.eat_comma()
            && ts.eat_word("they")
            && ts.eat_word("put")
            && ts.eat_phrase(&["half", "that", "many"])
        {
            let _ = ts.eat_any_phrase(&[
                &["of", "each", "of", "those", "kinds", "of", "counters"],
                &["of", "those", "counters"],
            ]);
            if ts.eat_word("on")
                && ts.eat_phrase(&["that", "permanent", "or", "player"])
                && ts.eat_word("instead")
            {
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["rounded", "down"]) && eat_period_eof(ts) {
                    return Ok(Replacement::Rule(
                        crate::v2::ir::ReplacementRuleKind::HalveOpponentCounters,
                    ));
                }
            }
        }
        ts.restore(vcp);
    }

    // 1b. `If an effect would put one or more counters on <flt>, it puts twice that many of those counters on that permanent instead.`
    if ts.eat_phrase(&["an", "effect", "would", "put"])
        && ts.eat_phrase(&["one", "or", "more", "counters", "on"])
    {
        let flt = parse_object_filter(ts)?;
        if ts.eat_comma()
            && ts.eat_phrase(&["it", "puts"])
            && let Some(factor) = eat_token_multiplier(ts)
            && ts.eat_phrase(&["of", "those", "counters", "on"])
            && try_parse(ts, parse_subject_ref).is_ok()
            && ts.eat_word("instead")
        {
            let _ = ts.eat_period();
            ts.expect_eof()?;
            return Ok(Replacement::CounterRule {
                filter: flt,
                include_players: false,
                kind: None,
                add: 0,
                factor,
            });
        }
        return Err(ts.err("unsupported counter-doubling replacement clause"));
    }

    // 1c0b. `If <player> would gain life [this turn], that player gains no life instead.`
    {
        let ncp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "gain", "life"])
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_comma()
                && ts.eat_phrase(&["that", "player", "gains", "no", "life", "instead"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::ModifyLifeGain { add: 0, factor: 0 },
                });
            }
        }
        ts.restore(ncp);
    }

    // 1c. `If you would gain life [while <cond>], you gain that much life plus <N> / twice that much life instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "gain", "life"]) {
            let while_cond = if ts.eat_word("while") {
                opt(ts, parse_static_condition)
            } else {
                None
            };
            if ts.eat_comma() {
                let gcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "gain"]) {
                    if ts.eat_phrase(&["twice", "that", "much", "life", "instead"]) {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::PlayerRule {
                                player: PlayerRef::You,
                                rule: PlayerReplacementKind::ModifyLifeGain { add: 0, factor: 2 },
                            },
                        ));
                    }
                    if ts.eat_phrase(&["that", "much", "life", "plus"])
                        && let Some(n) = ts.next_number(false)
                        && n > 0
                        && ts.eat_word("instead")
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::PlayerRule {
                                player: PlayerRef::You,
                                rule: PlayerReplacementKind::ModifyLifeGain {
                                    add: i16::try_from(n).unwrap_or(1),
                                    factor: 1,
                                },
                            },
                        ));
                    }
                }
                ts.restore(gcp);
                if let Ok(instead) = parse_instead_clause(ts)
                    && eat_period_eof(ts)
                {
                    return Ok(wrap_while_cond(
                        while_cond,
                        Replacement::EventInstead {
                            event: TriggerEvent::LifeChanged {
                                player: PlayerRef::You,
                                gained: true,
                            },
                            instead,
                        },
                    ));
                }
            }
        }
        ts.restore(cp);
    }

    // 1d. `If one or more [<kind>] counters would be put on [a/an] <flt>, that many plus/minus <N> / twice that many [of those | <kind>] counters are put on it/that permanent/that creature instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "or", "more"]) {
            let kind = opt(ts, parse_counter_kind);
            if (ts.eat_word("counters") || ts.eat_word("counter"))
                && ts.eat_phrase(&["would", "be", "put", "on"])
            {
                let _ = ts.eat_word("a") || ts.eat_word("an") || ts.eat_word("any");
                let flt_opt = if ts.eat_tilde() {
                    Some(ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                        ..Default::default()
                    })
                } else {
                    try_parse(ts, parse_object_filter).ok()
                };
                if let Some(flt) = flt_opt
                    && ts.eat_comma()
                {
                    if ts.eat_phrase(&["twice", "that", "many"]) {
                        let _ = ts
                            .eat_phrase(&["of", "each", "of", "those", "kinds", "of", "counters"])
                            || ts.eat_phrase(&["of", "those", "counters"])
                            || (opt(ts, parse_counter_kind).is_some()
                                && (ts.eat_word("counters") || ts.eat_word("counter")));
                        if ts.eat_phrase(&["are", "put", "on", "it", "instead"])
                            || ts.eat_phrase(&["are", "put", "on", "that", "permanent", "instead"])
                            || ts.eat_phrase(&["are", "put", "on", "that", "creature", "instead"])
                        {
                            let _ = ts.eat_period();
                            ts.expect_eof()?;
                            return Ok(Replacement::CounterRule {
                                filter: flt,
                                include_players: false,
                                kind,
                                add: 0,
                                factor: 2,
                            });
                        }
                    } else if ts.eat_phrase(&["that", "many"]) {
                        {
                            let kcp = ts.checkpoint();
                            if !ts.peek_word().is_some_and(|w| {
                                w.eq_ignore_ascii_case("plus") || w.eq_ignore_ascii_case("minus")
                            }) && opt(ts, parse_counter_kind).is_some()
                                && (ts.eat_word("counters") || ts.eat_word("counter"))
                            {
                                // consumed optional `<kind> counter(s)` before `plus`/`minus`
                            } else {
                                ts.restore(kcp);
                            }
                        }
                        let sign: i16 = if ts.eat_word("plus") {
                            1
                        } else if ts.eat_word("minus") {
                            -1
                        } else {
                            0
                        };
                        if sign != 0
                            && let Some(n) = ts.next_number(false)
                            && n > 0
                        {
                            if !ts.eat_phrase(&[
                                "of", "each", "of", "those", "kinds", "of", "counters",
                            ]) && !ts.eat_phrase(&["of", "those", "counters"])
                            {
                                let k2cp = ts.checkpoint();
                                if !(opt(ts, parse_counter_kind).is_some()
                                    && (ts.eat_word("counters") || ts.eat_word("counter")))
                                {
                                    ts.restore(k2cp);
                                }
                            }
                            if ts.eat_phrase(&["are", "put", "on", "it", "instead"])
                                || ts.eat_phrase(&[
                                    "are",
                                    "put",
                                    "on",
                                    "that",
                                    "permanent",
                                    "instead",
                                ])
                                || ts.eat_phrase(&[
                                    "are", "put", "on", "that", "creature", "instead",
                                ])
                            {
                                let _ = ts.eat_period();
                                ts.expect_eof()?;
                                return Ok(Replacement::CounterRule {
                                    filter: flt,
                                    include_players: false,
                                    kind,
                                    add: sign * i16::try_from(n).unwrap_or(1),
                                    factor: 1,
                                });
                            }
                        }
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1e. `If <source> would deal [combat] damage [to <tgt>], <prevent | modify | instead>`
    {
        let cp = ts.checkpoint();
        let mut src_flt_opt: Option<ObjectFilter> = None;
        let mut src_is_self = false;
        {
            let scp = ts.checkpoint();
            let mut src_flt = ObjectFilter::default();
            let mut matched_src_word = false;
            let _ = ts.eat_word("a") || ts.eat_word("an") || ts.eat_word("any");
            if ts.eat_word("another") {
                src_flt.flags = src_flt
                    .flags
                    .union(crate::v2::ir::FilterFlags::EXCLUDE_SELF);
            }
            if ts.eat_word("noncreature") {
                src_flt.forbidden_types = src_flt
                    .forbidden_types
                    .union(crate::ast::CardTypeMask::CREATURE);
            }
            if let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                src_flt.any_colors = src_flt.any_colors.union(c);
            }
            if ts.eat_word("source") {
                matched_src_word = true;
                if ts.eat_phrase(&["you", "control"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::You);
                } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                } else if ts.eat_phrase(&[
                    "controlled",
                    "by",
                    "one",
                    "of",
                    "the",
                    "chosen",
                    "players",
                ]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::ChosenPlayer);
                }
            } else if ts.eat_phrase(&["instant", "or", "sorcery", "source"]) {
                matched_src_word = true;
                src_flt.any_types =
                    crate::ast::CardTypeMask::INSTANT.union(crate::ast::CardTypeMask::SORCERY);
                if ts.eat_phrase(&["you", "control"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::You);
                } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                }
            }
            if matched_src_word {
                src_flt_opt = Some(src_flt);
            } else {
                ts.restore(scp);
                if ts.eat_tilde() {
                    src_is_self = true;
                    src_flt_opt = Some(ObjectFilter::default());
                } else if ts.eat_any_word(&["enchanted", "equipped"]) {
                    let mut att_flt = ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::AttachedTo(Box::new(
                            SubjectRef::SelfObject,
                        ))],
                        ..Default::default()
                    };
                    if ts.eat_word("creature") {
                        att_flt.any_types = crate::ast::CardTypeMask::CREATURE;
                        src_flt_opt = Some(att_flt);
                    } else if ts.eat_word("permanent") {
                        att_flt.any_permanent = true;
                        src_flt_opt = Some(att_flt);
                    }
                } else if let Ok(mut f) = try_parse(ts, parse_object_filter) {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or")
                        && let Ok(f2) = try_parse(ts, parse_object_filter)
                    {
                        f = ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(vec![f, f2])],
                            ..Default::default()
                        };
                    } else {
                        ts.restore(ocp);
                    }
                    src_flt_opt = Some(f);
                }
            }
        }
        if let Some(src_flt) = src_flt_opt
            && ts.eat_phrase(&["would", "deal"])
        {
            let combat_only = ts.eat_word("combat");
            let noncombat_only = !combat_only && ts.eat_word("noncombat");
            let min_dmg = {
                let dcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more"])
                {
                    Some(n)
                } else {
                    ts.restore(dcp);
                    None
                }
            };
            if ts.eat_word("damage") {
                let _ = ts.eat_phrase(&["this", "turn"]);
                let target = if ts.eat_word("to") {
                    if ts.eat_phrase(&["one", "of", "your", "opponents"]) {
                        Some(SubjectRef::Player(PlayerRef::AnyOpponent))
                    } else if let Some(mut first_tgt) =
                        if ts.eat_phrase(&["the", "other", "chosen", "player"]) {
                            Some(SubjectRef::Player(PlayerRef::ChosenPlayer))
                        } else {
                            opt(ts, parse_subject_ref)
                        }
                    {
                        let mut tgts = vec![first_tgt.clone()];
                        loop {
                            let tcp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_or = ts.eat_word("or") || ts.eat_word("and/or");
                            if !had_comma && !had_or {
                                ts.restore(tcp);
                                break;
                            }
                            if had_comma && !had_or {
                                if ts.eat_word("battle") {
                                    tgts.push(SubjectRef::Group(Box::new(ObjectFilter {
                                        any_types: crate::ast::CardTypeMask::BATTLE,
                                        ..Default::default()
                                    })));
                                    continue;
                                }
                                if ts.eat_word("planeswalker") {
                                    tgts.push(SubjectRef::Group(Box::new(ObjectFilter {
                                        any_types: crate::ast::CardTypeMask::PLANESWALKER,
                                        ..Default::default()
                                    })));
                                    continue;
                                }
                                ts.restore(tcp);
                                break;
                            }
                            let _ = ts.eat_phrase(&["one", "or", "more"]);
                            if ts.eat_word("opponent") {
                                tgts.push(SubjectRef::Player(PlayerRef::AnyOpponent));
                                continue;
                            }
                            if ts.eat_word("player") {
                                tgts.push(SubjectRef::Player(PlayerRef::AnyPlayer));
                                continue;
                            }
                            if let Ok(next_tgt) = try_parse(ts, parse_subject_ref) {
                                tgts.push(next_tgt);
                                continue;
                            }
                            ts.restore(tcp);
                            break;
                        }
                        if tgts.len() > 1 {
                            first_tgt = SubjectRef::Compound(tgts);
                        }
                        Some(first_tgt)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let _ = ts.eat_phrase(&["this", "turn"]);
                let while_cond = if ts.eat_word("while") {
                    opt(ts, parse_static_condition)
                } else {
                    None
                };
                let dmg_source = if src_is_self {
                    None
                } else {
                    Some(src_flt.clone())
                };
                if ts.eat_comma() {
                    // `prevent half that damage, rounded up/down`
                    if !combat_only && !noncombat_only && min_dmg.is_none() {
                        let hcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "half", "that", "damage"]) {
                            let rounding = if ts.eat_rounded_modifier() == Some(true) {
                                crate::ast::Rounding::Up
                            } else {
                                crate::ast::Rounding::Down
                            };
                            if eat_period_eof(ts) {
                                return Ok(wrap_while_cond(
                                    while_cond,
                                    Replacement::DamageRule(DamageReplacement::PreventFixed {
                                        source: dmg_source,
                                        target,
                                        amount: ValueExpr::Div {
                                            expr: Box::new(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            denom: 2,
                                            rounding,
                                        },
                                    }),
                                ));
                            }
                        }
                        ts.restore(hcp);
                    }
                    // `prevent that damage` for filtered source without rider (e.g. `Rem Karolus`)
                    if !combat_only
                        && !noncombat_only
                        && min_dmg.is_none()
                        && let Some(tgt) = target.clone()
                        && (src_is_self || src_flt != ObjectFilter::default())
                    {
                        let pcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "that", "damage"]) && eat_period_eof(ts) {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::DamageRule(DamageReplacement::PreventAllBut {
                                    source: dmg_source,
                                    target: Some(tgt),
                                    remaining: 0,
                                }),
                            ));
                        }
                        ts.restore(pcp);
                    }
                    // `prevent that damage [and/, <rider>] [. <rider2>]`
                    if !noncombat_only && min_dmg.is_none() {
                        let pcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "that", "damage"]) {
                            let mut rider = Vec::new();
                            if ts.eat_word("and") || ts.eat_comma() {
                                let _ = ts.eat_word("and");
                                let start = ts.pos;
                                let mut end = start;
                                while end < ts.tokens.len()
                                    && !matches!(
                                        ts.tokens[end].kind,
                                        crate::v2::lexer::TokenKind::Period
                                    )
                                {
                                    end += 1;
                                }
                                let mut sub = ts.sub_stream(
                                    &ts.tokens[start..end],
                                    crate::v2::ir::ParseStage::Effect,
                                );
                                if let Ok(r) = parse_effect_sentence(&mut sub)
                                    && sub.is_eof()
                                {
                                    rider.extend(r);
                                    ts.commit_substream_eof(end, &sub);
                                }
                            }
                            if ts.eat_period() && !ts.is_eof() {
                                if let Some(r2) = super::parse_effect_sentences_commit(ts) {
                                    rider.extend(r2);
                                } else {
                                    // `<p1> and <p2> each draw half that many cards[, rounded up/down]`
                                    let sk_cp = ts.checkpoint();
                                    let p1_opt =
                                        if ts.eat_tilde() && ts.eat_phrase(&["'s", "controller"]) {
                                            Some(PlayerRef::ItsController)
                                        } else {
                                            try_parse(ts, crate::v2::filter::parse_player_ref).ok()
                                        };
                                    if let Some(p1) = p1_opt
                                        && ts.eat_word("and")
                                        && let Ok(p2) =
                                            try_parse(ts, crate::v2::filter::parse_player_ref)
                                        && ts.eat_phrase(&["each", "draw", "half"])
                                        && ts.eat_phrase(&["that", "many", "cards"])
                                    {
                                        let rounding = if ts.eat_rounded_modifier() == Some(true) {
                                            crate::ast::Rounding::Up
                                        } else {
                                            crate::ast::Rounding::Down
                                        };
                                        let half_cnt = ValueExpr::Div {
                                            expr: Box::new(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            denom: 2,
                                            rounding,
                                        };
                                        let mk_draw =
                                            |p: PlayerRef| crate::v2::ir::Effect::ZoneOp {
                                                actor: p,
                                                op: crate::v2::ir::ZoneOpKind::Draw,
                                                subject: SubjectRef::Player(p),
                                                from: Vec::new(),
                                                to: None,
                                                modifiers: crate::v2::ir::EntryModifiers::default(),
                                                except: None,
                                                count: Some(crate::v2::ir::CountSpec {
                                                    count: half_cnt.clone(),
                                                    up_to: false,
                                                    any_number: false,
                                                }),
                                            };
                                        rider.push(mk_draw(p1));
                                        rider.push(mk_draw(p2));
                                    } else {
                                        ts.restore(sk_cp);
                                    }
                                }
                            }
                            if eat_period_eof(ts) {
                                if !combat_only
                                    && !src_is_self
                                    && src_flt == ObjectFilter::default()
                                    && let Some(tgt) = target.clone()
                                {
                                    if rider.is_empty() {
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(
                                                DamageReplacement::PreventAll { target: tgt },
                                            ),
                                        ));
                                    }
                                    return Ok(Replacement::DamageRule(
                                        DamageReplacement::PreventWithRider {
                                            target: tgt,
                                            condition: while_cond,
                                            rider,
                                        },
                                    ));
                                }
                                if !rider.is_empty() {
                                    let source = if src_is_self {
                                        ObjectFilter {
                                            predicates: vec![
                                                crate::v2::ir::FilterPredicate::NamedSelf,
                                            ],
                                            ..Default::default()
                                        }
                                    } else {
                                        src_flt.clone()
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::DamageRule(
                                            DamageReplacement::PreventSourceWithRider {
                                                source,
                                                target,
                                                combat_only,
                                                rider,
                                            },
                                        ),
                                    ));
                                }
                            }
                        }
                        ts.restore(pcp);
                    }
                    if !combat_only && let Some(threshold) = min_dmg {
                        let ccp = ts.checkpoint();
                        if ts.eat_any_phrase(&[&["it", "deals"], &["that", "source", "deals"]])
                            && let Some(capped_to) = ts.next_number(false)
                            && ts.eat_word("damage")
                            && let Ok(resolved_target) =
                                resolve_optional_to_target(ts, &target, true)
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::DamageRule(DamageReplacement::Cap {
                                    source: dmg_source,
                                    target: resolved_target,
                                    threshold,
                                    capped_to,
                                }),
                            ));
                        }
                        ts.restore(ccp);
                    }
                    if !combat_only
                        && min_dmg.is_none()
                        && ts.eat_phrase(&["prevent", "all", "but"])
                        && let Some(n) = ts.next_number(false)
                        && ts.eat_phrase(&["of", "that", "damage"])
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::DamageRule(DamageReplacement::PreventAllBut {
                                source: dmg_source,
                                target,
                                remaining: u16::try_from(n).unwrap_or(1),
                            }),
                        ));
                    }
                    if !noncombat_only && min_dmg.is_none() {
                        let pcp = ts.checkpoint();
                        if ts.eat_word("prevent")
                            && let Ok(amount) = try_parse(ts, parse_value_expr)
                        {
                            let resolved_target = if ts.eat_phrase(&["of", "that", "damage"]) {
                                Some(target.clone())
                            } else if ts.eat_word("damage") {
                                let _ = ts.eat_any_phrase(&[
                                    &["that", "spell", "would", "deal"],
                                    &["that", "source", "would", "deal"],
                                ]);
                                resolve_optional_to_target(ts, &target, false).ok()
                            } else {
                                None
                            };
                            if let Some(resolved_target) = resolved_target {
                                let final_amount = if ts.eat_comma()
                                    && ts.eat_phrase(&["where", "x", "is"])
                                    && let Ok(val) = try_parse(ts, parse_value_expr)
                                {
                                    val
                                } else {
                                    amount
                                };
                                if eat_period_eof(ts) {
                                    let rule = if combat_only {
                                        DamageReplacement::PreventCombatFixed {
                                            source: dmg_source,
                                            target: resolved_target,
                                            amount: final_amount,
                                        }
                                    } else {
                                        DamageReplacement::PreventFixed {
                                            source: dmg_source,
                                            target: resolved_target,
                                            amount: final_amount,
                                        }
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::DamageRule(rule),
                                    ));
                                }
                            }
                        }
                        ts.restore(pcp);
                    }
                    if combat_only && min_dmg.is_none() {
                        let deals_cp = ts.checkpoint();
                        let leading_instead = ts.eat_word("instead");
                        let has_deals = ts.eat_any_phrase(&[
                            &["it", "deals"],
                            &["they", "deal"],
                            &["that", "source", "deals"],
                            &["that", "creature", "deals"],
                        ]);
                        if has_deals
                            && ts.eat_any_phrase(&[
                                &["double", "that", "damage"],
                                &["twice", "that", "much", "damage"],
                            ])
                            && let Ok(resolved_target) =
                                resolve_optional_to_target(ts, &target, true)
                            && (leading_instead || ts.eat_word("instead"))
                            && eat_period_eof(ts)
                        {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::DamageRule(DamageReplacement::DoubleCombatToPlayer {
                                    source: dmg_source,
                                    target: resolved_target,
                                }),
                            ));
                        }
                        ts.restore(deals_cp);
                    }
                    if !combat_only && min_dmg.is_none() {
                        let deals_cp = ts.checkpoint();
                        let leading_instead = ts.eat_word("instead");
                        if ts.eat_any_phrase(&[
                            &["it", "deals"],
                            &["they", "deal"],
                            &["that", "source", "deals"],
                        ]) {
                            if !noncombat_only && ts.eat_phrase(&["half", "that", "damage"]) {
                                let prevent_rounding = if ts.eat_rounded_modifier() == Some(true) {
                                    crate::ast::Rounding::Down
                                } else {
                                    crate::ast::Rounding::Up
                                };
                                let _ = ts.eat_comma();
                                if let Ok(resolved_target) =
                                    resolve_optional_to_target(ts, &target, true)
                                    && (leading_instead || ts.eat_word("instead"))
                                    && eat_period_eof(ts)
                                {
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::DamageRule(DamageReplacement::PreventFixed {
                                            source: dmg_source,
                                            target: resolved_target,
                                            amount: ValueExpr::Div {
                                                expr: Box::new(ValueExpr::PriorActionCount(
                                                    crate::v2::ir::PriorActionKind::ThatMany,
                                                )),
                                                denom: 2,
                                                rounding: prevent_rounding,
                                            },
                                        }),
                                    ));
                                }
                            }
                            if !noncombat_only && let Some(from) = target.clone() {
                                let rcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "damage", "to"])
                                    && let Ok(to) = try_parse(ts, parse_subject_ref)
                                    && (leading_instead || ts.eat_word("instead"))
                                    && eat_period_eof(ts)
                                {
                                    if !src_is_self && src_flt == ObjectFilter::default() {
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(
                                                DamageReplacement::RedirectAll { from, to },
                                            ),
                                        ));
                                    }
                                    let ev_src = if src_is_self {
                                        SubjectRef::SelfObject
                                    } else {
                                        SubjectRef::Group(Box::new(src_flt))
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::EventInstead {
                                            event: TriggerEvent::DealsDamage {
                                                combat_only: false,
                                                noncombat_only: false,
                                                source: Some(ev_src),
                                                target: Some(from),
                                            },
                                            instead: vec![crate::v2::ir::Effect::DealDamage {
                                                source: SubjectRef::Anaphora(
                                                    crate::v2::ir::AnaphoraRef::It,
                                                ),
                                                target: to,
                                                amount: ValueExpr::PriorActionCount(
                                                    crate::v2::ir::PriorActionKind::ThatMany,
                                                ),
                                                divided_by: None,
                                            }],
                                        },
                                    ));
                                }
                                ts.restore(rcp);
                            }
                            let factor_opt = if ts.eat_any_phrase(&[
                                &["double", "that", "damage"],
                                &["twice", "that", "much", "damage"],
                            ]) {
                                Some(2u8)
                            } else if ts.eat_phrase(&["triple", "that", "damage"]) {
                                Some(3u8)
                            } else {
                                None
                            };
                            if let Some(factor) = factor_opt
                                && let Ok(resolved_target) =
                                    resolve_optional_to_target(ts, &target, true)
                                && (leading_instead || ts.eat_word("instead"))
                            {
                                let _ = ts.eat_period();
                                ts.expect_eof()?;
                                if noncombat_only {
                                    let ev_src = if src_is_self {
                                        SubjectRef::SelfObject
                                    } else {
                                        SubjectRef::Group(Box::new(src_flt))
                                    };
                                    let dmg_target =
                                        resolved_target.clone().unwrap_or(SubjectRef::Anaphora(
                                            crate::v2::ir::AnaphoraRef::SameTarget,
                                        ));
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::EventInstead {
                                            event: TriggerEvent::DealsDamage {
                                                combat_only: false,
                                                noncombat_only: true,
                                                source: Some(ev_src),
                                                target: resolved_target,
                                            },
                                            instead: vec![crate::v2::ir::Effect::DealDamage {
                                                source: SubjectRef::Anaphora(
                                                    crate::v2::ir::AnaphoraRef::It,
                                                ),
                                                target: dmg_target,
                                                amount: ValueExpr::Mul(
                                                    Box::new(ValueExpr::PriorActionCount(
                                                        crate::v2::ir::PriorActionKind::ThatMany,
                                                    )),
                                                    Box::new(ValueExpr::Const(i32::from(factor))),
                                                ),
                                                divided_by: None,
                                            }],
                                        },
                                    ));
                                }
                                return Ok(wrap_while_cond(
                                    while_cond,
                                    Replacement::ModifyDamage {
                                        source: dmg_source,
                                        target: resolved_target,
                                        add: 0,
                                        factor,
                                    },
                                ));
                            }
                            {
                                let dcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "much", "damage", "plus"]) {
                                    if ts.eat_word("x") {
                                        let add = if ts.eat_comma()
                                            && ts.eat_phrase(&["where", "x", "is"])
                                            && let Ok(val) = try_parse(ts, parse_value_expr)
                                        {
                                            val
                                        } else {
                                            ValueExpr::Var(crate::v2::ir::VarName::X)
                                        };
                                        if let Ok(resolved_target) =
                                            resolve_optional_to_target(ts, &target, true)
                                            && (leading_instead || ts.eat_word("instead"))
                                            && eat_period_eof(ts)
                                        {
                                            let rule = if noncombat_only {
                                                DamageReplacement::ModifyNoncombat {
                                                    source: dmg_source,
                                                    target: resolved_target,
                                                    add,
                                                }
                                            } else {
                                                DamageReplacement::ModifyDynamic {
                                                    source: dmg_source,
                                                    target: resolved_target,
                                                    add,
                                                }
                                            };
                                            return Ok(wrap_while_cond(
                                                while_cond,
                                                Replacement::DamageRule(rule),
                                            ));
                                        }
                                    }
                                    ts.restore(dcp);
                                }
                            }
                            {
                                let dcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "much", "damage", "plus"]) {
                                    if ts.eat_phrase(&[
                                        "an", "amount", "of", "damage", "equal", "to",
                                    ]) && let Ok(add) = try_parse(ts, parse_value_expr)
                                        && let Ok(resolved_target) =
                                            resolve_optional_to_target(ts, &target, true)
                                        && (leading_instead || ts.eat_word("instead"))
                                        && eat_period_eof(ts)
                                    {
                                        let rule = if noncombat_only {
                                            DamageReplacement::ModifyNoncombat {
                                                source: dmg_source,
                                                target: resolved_target,
                                                add,
                                            }
                                        } else {
                                            DamageReplacement::ModifyDynamic {
                                                source: dmg_source,
                                                target: resolved_target,
                                                add,
                                            }
                                        };
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(rule),
                                        ));
                                    }
                                    ts.restore(dcp);
                                }
                            }
                            let sign_opt = if !noncombat_only
                                && ts.eat_phrase(&["that", "much", "damage", "minus"])
                            {
                                Some(-1i16)
                            } else if ts.eat_phrase(&["that", "much", "damage", "plus"]) {
                                Some(1i16)
                            } else {
                                None
                            };
                            if let Some(sign) = sign_opt
                                && let Some(n) = ts.next_number(false)
                                && n > 0
                                && let Ok(resolved_target) =
                                    resolve_optional_to_target(ts, &target, true)
                                && (leading_instead || ts.eat_word("instead"))
                            {
                                let _ = ts.eat_period();
                                ts.expect_eof()?;
                                let rep = if noncombat_only {
                                    Replacement::DamageRule(DamageReplacement::ModifyNoncombat {
                                        source: dmg_source,
                                        target: resolved_target,
                                        add: ValueExpr::Const(n),
                                    })
                                } else {
                                    Replacement::ModifyDamage {
                                        source: dmg_source,
                                        target: resolved_target,
                                        add: sign * i16::try_from(n).unwrap_or(1),
                                        factor: 1,
                                    }
                                };
                                return Ok(wrap_while_cond(while_cond, rep));
                            }
                        }
                        ts.restore(deals_cp);
                    }
                    // General damage replacement (`If a source you control would deal [combat] damage to ..., <instead>.`)
                    if min_dmg.is_none()
                        && let Ok(instead) = parse_instead_clause(ts)
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        let ev_src = if src_is_self {
                            SubjectRef::SelfObject
                        } else {
                            SubjectRef::Group(Box::new(src_flt))
                        };
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::DealsDamage {
                                    combat_only,
                                    noncombat_only,
                                    source: Some(ev_src),
                                    target,
                                },
                                instead,
                            },
                        ));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1f-1g. Extended `If ... would ...` replacements (delegated to `if_would_ext.rs`)
    if let Ok(rep) = try_parse(ts, super::if_would_ext::parse_if_would_ext) {
        return Ok(rep);
    }

    // 1h. `If <cond>, it/~ enters with ... / enters tapped`
    {
        let cp = ts.checkpoint();
        let cond_opt = if ts.eat_phrase(&["at", "least"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["mana", "of", "the", "same", "color"])
            && ts.eat_phrase(&["was", "spent", "to", "cast"])
            && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        {
            Some(crate::v2::ir::ConditionExpr::ColoredManaSpent {
                color: crate::ast::ColorMask(0b11111),
                min_count: u8::try_from(n).unwrap_or(3),
            })
        } else {
            ts.restore(cp);
            try_parse(ts, parse_static_condition).ok()
        };
        if let Some(condition) = cond_opt
            && ts.eat_comma()
            && (ts.eat_word("it") || ts.eat_tilde())
        {
            if ts.eat_phrase(&["enters", "tapped"]) {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::ConditionalEnters {
                        condition,
                        inner: Box::new(Replacement::EntersTapped { unless: None }),
                    });
                }
            } else if ts.eat_phrase(&["enters", "with"]) {
                let mut leading_kws = None;
                {
                    let lkw_cp = ts.checkpoint();
                    if let Ok((kws, _)) = try_parse(ts, crate::v2::keywords::parse_keyword_list)
                        && ts.eat_phrase(&["and", "with"])
                    {
                        leading_kws = Some(kws);
                    } else {
                        ts.restore(lkw_cp);
                    }
                }
                if let Ok(inner) = super::parse_enters_with_counters_body(ts, leading_kws) {
                    return Ok(Replacement::ConditionalEnters {
                        condition,
                        inner: Box::new(inner),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 1i. `If a <colors> permanent, spell, or card [not on the battlefield] would be put into <gy>, <instead>` (`Sanctifier en-Vec`)
    {
        let scp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"]) {
            let mut colors = crate::ast::ColorMask::EMPTY;
            while let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                colors = colors.union(c);
                let _ = ts.eat_word("or");
            }
            if !colors.is_empty() {
                let mut kind_alts = Vec::new();
                loop {
                    let kcp = ts.checkpoint();
                    if ts.eat_word("permanent") {
                        kind_alts.push(ObjectFilter {
                            any_permanent: true,
                            ..Default::default()
                        });
                    } else if ts.eat_word("spell") {
                        kind_alts.push(ObjectFilter {
                            any_spell: true,
                            ..Default::default()
                        });
                    } else if ts.eat_word("card") {
                        let not_bf = ts.eat_phrase(&["not", "on", "the", "battlefield"]);
                        kind_alts.push(ObjectFilter {
                            any_card: true,
                            flags: if not_bf {
                                crate::v2::ir::FilterFlags::NOT_ON_BATTLEFIELD
                            } else {
                                crate::v2::ir::FilterFlags::EMPTY
                            },
                            ..Default::default()
                        });
                    } else {
                        ts.restore(kcp);
                        break;
                    }
                    let sep_cp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_or = ts.eat_word("or");
                    if !had_comma && !had_or {
                        ts.restore(sep_cp);
                        break;
                    }
                }
                if kind_alts.len() >= 2
                    && ts.eat_phrase(&["would", "be", "put", "into"])
                    && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    && z.zone == ZoneKind::Graveyard
                    && ts.eat_comma()
                    && let Ok(instead) = parse_instead_clause(ts)
                    && eat_period_eof(ts)
                {
                    let flt = ObjectFilter {
                        any_colors: colors,
                        predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(kind_alts)],
                        ..Default::default()
                    };
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(ZoneKind::Graveyard),
                            subject: SubjectRef::Group(Box::new(flt)),
                        },
                        instead,
                    });
                }
            }
        }
        ts.restore(scp);
    }

    let mut subj = parse_subject_ref(ts)?;
    // Support trailing relative/owner/damage modifiers on subject (`Abandoned Sarcophagus`, `Anafenza`, `Kumano`)
    let mut subj_extra_cond: Option<crate::v2::ir::ConditionExpr> = None;
    if let SubjectRef::Group(ref mut flt) = subj {
        loop {
            let m_cp = ts.checkpoint();
            if ts.eat_phrase(&["that", "has"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                && ts.eat_word("ability")
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::HasNamedAbility(kw));
                continue;
            }
            ts.restore(m_cp);
            if ts.eat_phrase(&["an", "opponent", "owns"]) {
                flt.owner = Some(crate::ast::ControllerRelation::OwnerOpponent);
                continue;
            }
            ts.restore(m_cp);
            if ts.eat_phrase(&["dealt", "damage"]) {
                let saw_turn_first = ts.eat_phrase(&["this", "turn"]);
                if ts.eat_word("by") {
                    let host_opt: Option<SubjectRef> = if ts.eat_tilde() {
                        Some(SubjectRef::SelfObject)
                    } else if ts.eat_phrase(&["enchanted", "creature"]) {
                        Some(SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::EnchantedCreature,
                        ))
                    } else if ts.eat_phrase(&["equipped", "creature"]) {
                        Some(SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::EquippedCreature,
                        ))
                    } else if ts.eat_phrase(&["a", "source", "you"])
                        && ts.eat_any_word(&["control", "controlled"])
                    {
                        Some(SubjectRef::Group(Box::new(ObjectFilter {
                            controller: Some(crate::ast::ControllerRelation::You),
                            flags: crate::v2::ir::FilterFlags::LKI_PAST_TENSE,
                            ..Default::default()
                        })))
                    } else {
                        try_parse(ts, parse_object_filter)
                            .ok()
                            .map(|sf| SubjectRef::Group(Box::new(sf)))
                    };
                    if let Some(host) = host_opt {
                        let saw_turn_after = ts.eat_phrase(&["this", "turn"]);
                        if saw_turn_first || saw_turn_after {
                            flt.flags = flt
                                .flags
                                .union(crate::v2::ir::FilterFlags::DEALT_DAMAGE_THIS_TURN);
                            if matches!(host, SubjectRef::SelfObject) {
                                flt.predicates.push(
                                    crate::v2::ir::FilterPredicate::DealtDamageBySelfThisTurn,
                                );
                            } else {
                                let hc = crate::v2::ir::ConditionExpr::SubjectCheck {
                                    subject: Box::new(host),
                                    kind:
                                        crate::v2::ir::SubjectConditionKind::DealtDamageThisTurn {
                                            combat_only: false,
                                        },
                                };
                                subj_extra_cond = Some(match subj_extra_cond {
                                    Some(prev) => crate::v2::ir::ConditionExpr::And(
                                        Box::new(prev),
                                        Box::new(hc),
                                    ),
                                    None => hc,
                                });
                            }
                            continue;
                        }
                    }
                }
            }
            ts.restore(m_cp);
            break;
        }
    }
    if ts.eat_phrase(&["would", "enter", "the", "battlefield"])
        || ts.eat_phrase(&["would", "enter"])
    {
        if let SubjectRef::Group(ref mut flt) = subj
            && flt.controller.is_none()
        {
            let ucp = ts.checkpoint();
            if ts.eat_word("under") {
                let rel = if ts.eat_phrase(&["your", "control"]) {
                    Some(crate::ast::ControllerRelation::You)
                } else if ts.eat_phrase(&["an", "opponent's", "control"]) {
                    Some(crate::ast::ControllerRelation::Opponent)
                } else if ts.eat_phrase(&["opponents'", "control"])
                    || ts.eat_phrase(&["your", "opponents'", "control"])
                {
                    Some(crate::ast::ControllerRelation::Opponents)
                } else if ts.eat_phrase(&["that", "player's", "control"])
                    || ts.eat_phrase(&["their", "control"])
                {
                    Some(crate::ast::ControllerRelation::ThatPlayer)
                } else {
                    None
                };
                if let Some(ctrl) = rel {
                    flt.controller = Some(ctrl);
                } else {
                    ts.restore(ucp);
                }
            }
        }
        let _ = ts.eat_phrase(&["this", "turn"]);
        let enter_cond = if ts.eat_any_phrase(&[
            &["and", "it", "wasn't", "cast"],
            &["and", "they", "weren't", "cast"],
        ]) {
            if ts.eat_phrase(&["or", "no", "mana", "was", "spent"])
                && ts.eat_any_phrase(&[&["to", "cast", "it"], &["to", "cast", "them"]])
            {
                Some(crate::v2::ir::ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                    kind: crate::v2::ir::SubjectConditionKind::NotCastOrNoManaSpent,
                })
            } else {
                Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                    crate::v2::ir::ConditionExpr::SubjectCheck {
                        subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                        kind: crate::v2::ir::SubjectConditionKind::WasCast,
                    },
                )))
            }
        } else {
            None
        };
        if ts.eat_comma() {
            // `instead sacrifice each other permanent named <Name> you control, then put ~ onto the battlefield` (`Sheltered Valley`)
            {
                let sv_cp = ts.checkpoint();
                if ts.eat_phrase(&[
                    "instead",
                    "sacrifice",
                    "each",
                    "other",
                    "permanent",
                    "named",
                ]) && let Some(card_name) =
                    crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
                    && ts.eat_phrase(&["you", "control"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["then", "put"])
                    && ts.eat_tilde()
                    && ts.eat_phrase(&["onto", "the", "battlefield"])
                    && eat_period_eof(ts)
                {
                    let sac_flt = ObjectFilter {
                        any_permanent: true,
                        controller: Some(crate::ast::ControllerRelation::You),
                        flags: crate::v2::ir::FilterFlags::EXCLUDE_SELF,
                        predicates: vec![crate::v2::ir::FilterPredicate::Named(card_name)],
                        ..Default::default()
                    };
                    let instead = vec![
                        crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Sacrifice,
                            subject: SubjectRef::Each(Box::new(sac_flt)),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                        crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Move,
                            subject: SubjectRef::SelfObject,
                            from: Vec::new(),
                            to: Some(crate::v2::ir::ZoneDest {
                                zone: ZoneKind::Battlefield,
                                owner: crate::v2::ir::ZoneOwner::You,
                                library_position: None,
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                    ];
                    let ev_rep = Replacement::EventInstead {
                        event: TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(ZoneKind::Battlefield),
                            subject: subj,
                        },
                        instead,
                    };
                    return Ok(wrap_while_cond(enter_cond, ev_rep));
                }
                ts.restore(sv_cp);
            }
            // `it enters [the battlefield] under (your|an opponent's|that player's|their) control instead` (`Gather Specimens`)
            {
                let gs_cp = ts.checkpoint();
                if (ts.eat_word("it") || ts.eat_tilde())
                    && (ts.eat_phrase(&["enters", "the", "battlefield"]) || ts.eat_word("enters"))
                    && ts.eat_word("under")
                {
                    let ctrl_opt = if ts.eat_phrase(&["your", "control"]) {
                        Some((PlayerRef::You, crate::v2::ir::ZoneOwner::You))
                    } else if ts.eat_phrase(&["an", "opponent's", "control"]) {
                        Some((PlayerRef::AnyOpponent, crate::v2::ir::ZoneOwner::Opponent))
                    } else if ts.eat_phrase(&["that", "player's", "control"])
                        || ts.eat_phrase(&["their", "control"])
                    {
                        Some((PlayerRef::ThatPlayer, crate::v2::ir::ZoneOwner::ThatPlayer))
                    } else {
                        None
                    };
                    if let Some((actor, under_owner)) = ctrl_opt
                        && ts.eat_word("instead")
                        && eat_period_eof(ts)
                    {
                        let ev_rep = Replacement::EventInstead {
                            event: TriggerEvent::ZoneChange {
                                from: None,
                                exclude_from: None,
                                to: Some(ZoneKind::Battlefield),
                                subject: subj,
                            },
                            instead: vec![crate::v2::ir::Effect::ZoneOp {
                                actor,
                                op: crate::v2::ir::ZoneOpKind::Move,
                                subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                                from: Vec::new(),
                                to: Some(crate::v2::ir::ZoneDest {
                                    zone: ZoneKind::Battlefield,
                                    owner: crate::v2::ir::ZoneOwner::Default,
                                    library_position: None,
                                    library_order: None,
                                    under_control: Some(under_owner),
                                }),
                                modifiers: crate::v2::ir::EntryModifiers::default(),
                                except: None,
                                count: None,
                            }],
                        };
                        return Ok(wrap_while_cond(enter_cond, ev_rep));
                    }
                }
                ts.restore(gs_cp);
            }
            let instead = parse_instead_clause(ts)?;
            let _ = ts.eat_period();
            ts.expect_eof()?;
            let ev_rep = Replacement::EventInstead {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    exclude_from: None,
                    to: Some(crate::v2::ir::ZoneKind::Battlefield),
                    subject: subj,
                },
                instead,
            };
            return Ok(match enter_cond {
                Some(condition) => Replacement::ConditionalEnters {
                    condition,
                    inner: Box::new(ev_rep),
                },
                None => ev_rep,
            });
        }
    }
    if ts.eat_phrase(&["would", "die"]) {
        // `If <subj1> would die or <subj2> [not on the battlefield] would be put into <gy>, <instead>` (`Anafenza, the Foremost`)
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && let Ok(mut subj2) = try_parse(ts, parse_subject_ref)
        {
            if let SubjectRef::Group(ref mut flt2) = subj2
                && ts.eat_phrase(&["not", "on", "the", "battlefield"])
            {
                flt2.flags = flt2
                    .flags
                    .union(crate::v2::ir::FilterFlags::NOT_ON_BATTLEFIELD);
            }
            if ts.eat_phrase(&["would", "be", "put", "into"])
                && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                && z.zone == ZoneKind::Graveyard
                && ts.eat_comma()
                && let Ok(instead) = parse_instead_clause(ts)
                && eat_period_eof(ts)
            {
                let owner_constraint = match z.owner {
                    crate::v2::ir::ZoneOwner::Opponent | crate::v2::ir::ZoneOwner::Opponents => {
                        Some(Some(crate::ast::ControllerRelation::Opponent))
                    }
                    crate::v2::ir::ZoneOwner::You => {
                        Some(Some(crate::ast::ControllerRelation::OwnerYou))
                    }
                    crate::v2::ir::ZoneOwner::ThatPlayer => {
                        Some(Some(crate::ast::ControllerRelation::OwnerThatPlayer))
                    }
                    crate::v2::ir::ZoneOwner::TargetOpponent => {
                        Some(Some(crate::ast::ControllerRelation::TargetOpponent))
                    }
                    crate::v2::ir::ZoneOwner::TargetPlayer => {
                        Some(Some(crate::ast::ControllerRelation::TargetPlayer))
                    }
                    crate::v2::ir::ZoneOwner::DefendingPlayer => {
                        Some(Some(crate::ast::ControllerRelation::DefendingPlayer))
                    }
                    crate::v2::ir::ZoneOwner::Any
                    | crate::v2::ir::ZoneOwner::All
                    | crate::v2::ir::ZoneOwner::Default
                    | crate::v2::ir::ZoneOwner::ItsOwner
                    | crate::v2::ir::ZoneOwner::TheirOwners
                    | crate::v2::ir::ZoneOwner::EachPlayer => Some(None),
                    crate::v2::ir::ZoneOwner::ThatCreatureOwner => None,
                };
                let owner_applied = match owner_constraint {
                    Some(None) => true,
                    Some(Some(req_owner)) => match &mut subj2 {
                        SubjectRef::Group(flt2)
                        | SubjectRef::All(flt2)
                        | SubjectRef::Each(flt2) => {
                            if flt2.owner.is_none() {
                                flt2.owner = Some(req_owner);
                                true
                            } else {
                                flt2.owner == Some(req_owner)
                            }
                        }
                        _ => false,
                    },
                    None => false,
                };
                if owner_applied {
                    return Ok(Replacement::Compound(vec![
                        Replacement::EventInstead {
                            event: TriggerEvent::Dies { subject: subj },
                            instead: instead.clone(),
                        },
                        Replacement::EventInstead {
                            event: TriggerEvent::ZoneChange {
                                from: None,
                                exclude_from: None,
                                to: Some(ZoneKind::Graveyard),
                                subject: subj2,
                            },
                            instead,
                        },
                    ]));
                }
            }
        }
        ts.restore(ocp);
        let _ = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_comma() {
            let instead = parse_instead_clause(ts)?;
            let _ = ts.eat_period();
            ts.expect_eof()?;
            return Ok(wrap_while_cond(
                subj_extra_cond,
                Replacement::EventInstead {
                    event: TriggerEvent::Dies { subject: subj },
                    instead,
                },
            ));
        }
    }
    if ts.eat_phrase(&["would", "leave", "the", "battlefield"]) && {
        let _ = ts.eat_phrase(&["this", "turn"]);
        ts.eat_comma()
    } {
        let instead = parse_instead_clause(ts)?;
        let _ = ts.eat_period();
        ts.expect_eof()?;
        return Ok(Replacement::EventInstead {
            event: TriggerEvent::ZoneChange {
                from: Some(crate::v2::ir::ZoneKind::Battlefield),
                exclude_from: None,
                to: None,
                subject: subj,
            },
            instead,
        });
    }
    if ts.eat_phrase(&["would", "be", "put", "into"]) {
        let z = crate::v2::filter::parse_zone_ref(ts)?;
        if z.zone == crate::v2::ir::ZoneKind::Graveyard {
            let from = if ts.eat_phrase(&["from", "the", "battlefield"]) {
                Some(crate::v2::ir::ZoneKind::Battlefield)
            } else {
                let _ = ts.eat_phrase(&["from", "anywhere"]);
                None
            };
            let _ = ts.eat_phrase(&["this", "turn"]);
            let not_cycled_cond = if ts.eat_phrase(&["and", "it", "wasn't", "cycled"]) {
                Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                    crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::KeywordCostPaid(
                            crate::v2::ir::KeywordKind::Cycling,
                        ),
                    ),
                )))
            } else {
                None
            };
            if ts.eat_comma() {
                // Passive `instead <subj> is revealed and put on the bottom of <library>` (`Wheel of Sun and Moon`)
                let pcp = ts.checkpoint();
                if ts.eat_word("instead")
                    && let Ok(card_ref) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["is", "revealed", "and", "put", "on"])
                    && ts.eat_phrase(&["the", "bottom", "of"])
                    && let Ok(lib) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    && eat_period_eof(ts)
                {
                    return Ok(wrap_while_cond(
                        not_cycled_cond,
                        Replacement::EventInstead {
                            event: TriggerEvent::ZoneChange {
                                from,
                                exclude_from: None,
                                to: Some(ZoneKind::Graveyard),
                                subject: subj,
                            },
                            instead: vec![
                                crate::v2::ir::Effect::ZoneOp {
                                    actor: PlayerRef::ThatPlayer,
                                    op: crate::v2::ir::ZoneOpKind::Reveal,
                                    subject: card_ref.clone(),
                                    from: Vec::new(),
                                    to: None,
                                    modifiers: crate::v2::ir::EntryModifiers::default(),
                                    except: None,
                                    count: None,
                                },
                                crate::v2::ir::Effect::ZoneOp {
                                    actor: PlayerRef::ThatPlayer,
                                    op: crate::v2::ir::ZoneOpKind::Move,
                                    subject: card_ref,
                                    from: Vec::new(),
                                    to: Some(crate::v2::ir::ZoneDest {
                                        zone: lib.zone,
                                        owner: lib.owner,
                                        library_position: Some(
                                            crate::v2::ir::LibraryPosition::Bottom,
                                        ),
                                        library_order: None,
                                        under_control: None,
                                    }),
                                    modifiers: crate::v2::ir::EntryModifiers::default(),
                                    except: None,
                                    count: None,
                                },
                            ],
                        },
                    ));
                }
                ts.restore(pcp);
                let instead = parse_instead_clause(ts)?;
                let _ = ts.eat_period();
                ts.expect_eof()?;
                return Ok(wrap_while_cond(
                    not_cycled_cond,
                    Replacement::EventInstead {
                        event: TriggerEvent::ZoneChange {
                            from,
                            exclude_from: None,
                            to: Some(ZoneKind::Graveyard),
                            subject: subj,
                        },
                        instead,
                    },
                ));
            }
        }
    }
    Err(ts.err("unsupported `If ... would ...` replacement event"))
}
