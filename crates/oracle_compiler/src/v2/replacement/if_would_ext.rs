//! Extended `If ... would ...` replacement effect parser for `v2` (extracted from `if_would.rs`).

use crate::v2::clause::parse_effect_sentence;
use crate::v2::filter::{parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    DamageReplacement, ObjectFilter, PlayerRef, PlayerReplacementKind, PlayerTriggerKind,
    Replacement, ReplacementRuleKind, SubjectRef, TriggerEvent, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::static_ability::cond_ext::parse_static_condition;
use crate::v2::value::parse_value_expr;

use super::{
    eat_period_eof, parse_effect_sentences_commit, parse_instead_clause, wrap_optional,
    wrap_while_cond,
};

/// Parse extended `If ... would ...` replacement effects (damage-to, destroyed, draw-step skip,
/// forced discard, draw, prevent-fixed damage, mill doubling, lose-game, explore-again, etc.).
pub(super) fn parse_if_would_ext(ts: &mut TokenStream<'_>) -> PResult<Replacement> {
    // 1f. `If [combat|noncombat] damage would be dealt to <subj> [while <cond>], prevent that damage [and/, <eff>] | <instead>.`
    {
        let cp = ts.checkpoint();
        let combat_only = ts.eat_word("combat");
        let noncombat_only = !combat_only && ts.eat_word("noncombat");
        if ts.eat_phrase(&["damage", "would", "be", "dealt", "to"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            let cond = if ts.eat_word("while") {
                opt(ts, parse_static_condition)
            } else {
                None
            };
            if ts.eat_comma() {
                if ts.eat_phrase(&["prevent", "that", "damage"]) {
                    let mut rider = Vec::new();
                    if ts.eat_word("and") || ts.eat_comma() {
                        let _ = ts.eat_word("and");
                        let rcp = ts.checkpoint();
                        if ts.eat_phrase(&[
                            "an", "opponent", "of", "your", "choice", "gains", "control", "of",
                        ]) && (ts.eat_word("it") || ts.eat_tilde())
                        {
                            rider.push(crate::v2::ir::Effect::MutateObject {
                                subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                                mutation: crate::v2::ir::ObjectMutation::GainControl {
                                    controller: PlayerRef::AnyOpponent,
                                },
                                duration: crate::v2::ir::Duration::Permanent,
                            });
                        } else {
                            ts.restore(rcp);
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
                            } else {
                                // `remove that many <kind> counters from it, then give <player> a <kind2> counter for each <kind> counter removed this way` (`Bloatfly Swarm`)
                                let mut bsub = ts.sub_stream(
                                    &ts.tokens[start..end],
                                    crate::v2::ir::ParseStage::Effect,
                                );
                                if bsub.eat_phrase(&["remove", "that", "many"])
                                    && let Ok(kind1) =
                                        try_parse(&mut bsub, crate::v2::filter::parse_counter_kind)
                                    && bsub.eat_any_word(&["counters", "counter"])
                                    && bsub.eat_phrase(&["from", "it"])
                                    && bsub.eat_comma()
                                    && bsub.eat_phrase(&["then", "give"])
                                    && let Ok(player) =
                                        try_parse(&mut bsub, crate::v2::filter::parse_player_ref)
                                    && bsub.eat_any_word(&["a", "an"])
                                    && let Ok(kind2) =
                                        try_parse(&mut bsub, crate::v2::filter::parse_counter_kind)
                                    && bsub.eat_any_word(&["counter", "counters"])
                                    && bsub.eat_phrase(&["for", "each"])
                                    && let Ok(kind3) =
                                        try_parse(&mut bsub, crate::v2::filter::parse_counter_kind)
                                    && kind3 == kind1
                                    && bsub.eat_any_word(&["counter", "counters"])
                                    && bsub.eat_phrase(&["removed", "this", "way"])
                                    && bsub.is_eof()
                                {
                                    rider.push(crate::v2::ir::Effect::MutateObject {
                                        subject: SubjectRef::Anaphora(
                                            crate::v2::ir::AnaphoraRef::It,
                                        ),
                                        mutation: crate::v2::ir::ObjectMutation::RemoveCounters {
                                            kind: kind1,
                                            count: Some(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            all: false,
                                        },
                                        duration: crate::v2::ir::Duration::Instant,
                                    });
                                    rider.push(crate::v2::ir::Effect::MutatePlayer {
                                        player,
                                        mutation: crate::v2::ir::PlayerMutation::GainCounters {
                                            kind: kind2,
                                            count: ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::CountersRemovedThisWay,
                                            ),
                                        },
                                        duration: crate::v2::ir::Duration::Instant,
                                    });
                                    ts.commit_substream_eof(end, &bsub);
                                }
                            }
                        }
                    }
                    if ts.eat_period()
                        && !ts.is_eof()
                        && !ts.peek_phrase(&["when", "damage", "is", "prevented"])
                        && !ts.peek_phrase(&["whenever", "damage", "is", "prevented"])
                        && let Some(r2) = parse_effect_sentences_commit(ts)
                    {
                        rider.extend(r2);
                    }
                    if eat_period_eof(ts) {
                        if noncombat_only {
                            let mut instead = vec![crate::v2::ir::Effect::PreventDamage {
                                amount: None,
                                combat_only: false,
                                source: None,
                                target: Some(target.clone()),
                                duration: crate::v2::ir::Duration::Instant,
                            }];
                            instead.extend(rider);
                            return Ok(wrap_while_cond(
                                cond,
                                Replacement::EventInstead {
                                    event: TriggerEvent::DealsDamage {
                                        combat_only: false,
                                        noncombat_only: true,
                                        source: None,
                                        target: Some(target),
                                    },
                                    instead,
                                },
                            ));
                        } else if combat_only {
                            if !rider.is_empty() {
                                return Ok(wrap_while_cond(
                                    cond,
                                    Replacement::DamageRule(
                                        DamageReplacement::PreventSourceWithRider {
                                            source: ObjectFilter::default(),
                                            target: Some(target),
                                            combat_only: true,
                                            rider,
                                        },
                                    ),
                                ));
                            }
                        } else if rider.is_empty() {
                            return Ok(wrap_while_cond(
                                cond,
                                Replacement::DamageRule(DamageReplacement::PreventAll { target }),
                            ));
                        } else {
                            return Ok(Replacement::DamageRule(
                                DamageReplacement::PreventWithRider {
                                    target,
                                    condition: cond,
                                    rider,
                                },
                            ));
                        }
                    }
                } else if !noncombat_only {
                    // Single or multi-sentence instead clause
                    let m_cp = ts.checkpoint();
                    if let Some(rep) = try_parse_multi_sentence_instead(
                        ts,
                        TriggerEvent::DealtDamage {
                            subject: target.clone(),
                            combat_only,
                        },
                    ) {
                        return Ok(wrap_while_cond(cond, rep));
                    }
                    ts.restore(m_cp);
                    if let Ok(instead) = parse_instead_clause(ts)
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::DealtDamage {
                                    subject: target,
                                    combat_only,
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

    // 1f1. `If <subj> would be destroyed, regenerate it / <instead>.`
    {
        let dcp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["would", "be", "destroyed"])
            && ts.eat_comma()
        {
            if ts.eat_word("regenerate")
                && (ts.eat_word("it") || ts.eat_word("them") || ts.eat_tilde())
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::Dies {
                            subject: subject.clone(),
                        },
                        instead: vec![crate::v2::ir::Effect::MutateObject {
                            subject,
                            mutation: crate::v2::ir::ObjectMutation::StateAction(
                                crate::v2::ir::ObjectStateAction::Regenerate,
                            ),
                            duration: crate::v2::ir::Duration::Instant,
                        }],
                    });
                }
            } else if let Ok(instead) = parse_instead_clause(ts) {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::Dies { subject },
                        instead,
                    });
                }
            }
        }
        ts.restore(dcp);
    }

    // 1f2. `If you would begin your <step>, [you may] skip that step instead. [If you do, <effect>.]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "begin", "your"]) {
            let step = if ts.eat_phrase(&["untap", "step"]) {
                Some(crate::ast::TurnStepAst::UntapStep)
            } else if ts.eat_phrase(&["upkeep", "step"]) || ts.eat_word("upkeep") {
                Some(crate::ast::TurnStepAst::Upkeep)
            } else if ts.eat_phrase(&["draw", "step"]) {
                Some(crate::ast::TurnStepAst::DrawStep)
            } else if ts.eat_phrase(&["end", "step"]) {
                Some(crate::ast::TurnStepAst::EndStep)
            } else {
                None
            };
            if let Some(step) = step
                && ts.eat_comma()
            {
                let optional = ts.eat_phrase(&["you", "may"]);
                if ts.eat_phrase(&["skip", "that", "step", "instead"]) {
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::PlayerRule {
                            player: PlayerRef::You,
                            rule: PlayerReplacementKind::SkipStep { step, optional },
                        });
                    }
                    if ts.eat_phrase(&["if", "you", "do"])
                        && ts.eat_comma()
                        && let Some(effs) = parse_effect_sentences_commit(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::StepBegins {
                                step,
                                owner: crate::v2::ir::StepOwner::Your,
                            },
                            instead: wrap_optional(optional, effs),
                        });
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1f3. Forced discard replacements (`If a spell or ability an opponent controls causes you to discard ~ / a card, <instead>.`
    //       and `If an effect causes you to discard a card, discard it, but you may put it on top of your library instead of into your graveyard.` (`Library of Leng`))
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["an", "effect", "causes", "you", "to", "discard"])
            && ts.eat_phrase(&["a", "card"])
            && ts.eat_comma()
            && ts.eat_phrase(&["discard", "it"])
            && ts.eat_comma()
            && ts.eat_phrase(&["but", "you", "may", "put", "it", "on", "top"])
            && ts.eat_word("of")
            && let Ok(lib) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && lib.zone == crate::v2::ir::ZoneKind::Library
            && ts.eat_phrase(&["instead", "of", "into"])
            && let Ok(gy) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && gy.zone == crate::v2::ir::ZoneKind::Graveyard
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::ForcedDiscard {
                    player: PlayerRef::You,
                    subject: SubjectRef::Group(Box::new(ObjectFilter {
                        any_card: true,
                        ..Default::default()
                    })),
                },
                instead: vec![
                    crate::v2::ir::Effect::ZoneOp {
                        actor: PlayerRef::You,
                        op: crate::v2::ir::ZoneOpKind::Discard {
                            hand: false,
                            random: false,
                        },
                        subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                        from: Vec::new(),
                        to: None,
                        modifiers: crate::v2::ir::EntryModifiers::default(),
                        except: None,
                        count: None,
                    },
                    crate::v2::ir::Effect::Optional {
                        actor: PlayerRef::You,
                        body: vec![crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Move,
                            subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                            from: Vec::new(),
                            to: Some(crate::v2::ir::ZoneDest {
                                zone: crate::v2::ir::ZoneKind::Library,
                                owner: lib.owner,
                                library_position: Some(crate::v2::ir::LibraryPosition::Top),
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        }],
                    },
                ],
            });
        }
        ts.restore(cp);
        if let Ok(cause) = try_parse(ts, parse_object_filter)
            && cause.any_spell
            && cause.is_ability
            && cause.controller == Some(crate::ast::ControllerRelation::Opponent)
            && ts.eat_phrase(&["causes", "you", "to", "discard"])
        {
            let disc_subj = if ts.eat_tilde() {
                Some(SubjectRef::SelfObject)
            } else if ts.eat_phrase(&["a", "card"]) {
                Some(SubjectRef::Group(Box::new(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                })))
            } else {
                None
            };
            if let Some(subject) = disc_subj
                && ts.eat_comma()
                && let Ok(instead) = parse_instead_clause(ts)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::ForcedDiscard {
                        player: PlayerRef::You,
                        subject,
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
    }

    // 1f2. `If <player> would draw two or more cards, instead you and that player each draw a card.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "draw", "two", "or", "more"])
            && ts.eat_word("cards")
            && ts.eat_comma()
            && ts.eat_word("instead")
            && ts.eat_phrase(&["you", "and", "that", "player"])
            && ts.eat_word("each")
            && ts.eat_phrase(&["draw", "a", "card"])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::PlayerRule {
                player,
                rule: PlayerReplacementKind::SplitOpponentsMultipleDraw,
            });
        }
        ts.restore(cp);
    }

    // 1g. `If <player> would draw a card [except the first one you draw ...] [while <cond>], <instead>.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "draw", "a", "card"])
        {
            let except_first_draw_step = {
                let ecp = ts.checkpoint();
                if ts.eat_phrase(&["except", "the", "first"])
                    && ts.eat_any_word(&["one", "card"])
                    && (if player == PlayerRef::You {
                        ts.eat_word("you")
                    } else {
                        ts.eat_word("they")
                    })
                    && ts.eat_word("draw")
                    && ts.eat_any_word(&["in", "during"])
                    && ts.eat_phrase(&["each", "of"])
                    && (if player == PlayerRef::You {
                        ts.eat_word("your")
                    } else {
                        ts.eat_word("their")
                    })
                    && ts.eat_phrase(&["draw", "steps"])
                {
                    true
                } else {
                    ts.restore(ecp);
                    false
                }
            };
            let while_cond = if except_first_draw_step {
                None
            } else if ts.eat_phrase(&["during", "your", "draw", "step"]) {
                Some(crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(
                            crate::ast::TurnStepAst::DrawStep,
                        ),
                    )),
                ))
            } else if ts.eat_phrase(&["while", "your", "library", "has", "no", "cards", "in", "it"])
            {
                Some(crate::v2::ir::ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::PlayerStat {
                        player: PlayerRef::You,
                        stat: crate::ast::PlayerStatKind::CardsInLibrary,
                    }),
                    op: crate::ast::CompareOp::Eq,
                    rhs: Box::new(ValueExpr::Const(0)),
                })
            } else if ts.eat_word("while") {
                opt(ts, parse_static_condition)
            } else {
                None
            };
            if ts.eat_comma() {
                // `draw two cards instead` / `you draw two cards instead` (DrawMultiply)
                if player == PlayerRef::You && while_cond.is_none() {
                    let m_cp = ts.checkpoint();
                    let _ = ts.eat_word("you");
                    if ts.eat_word("draw")
                        && let Some(n) = ts.next_number(false)
                        && n >= 2
                        && let Ok(factor) = u8::try_from(n)
                        && ts.eat_phrase(&["cards", "instead"])
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::PlayerRule {
                            player: PlayerRef::You,
                            rule: PlayerReplacementKind::DrawMultiply {
                                factor,
                                except_first_draw_step,
                            },
                        });
                    }
                    ts.restore(m_cp);
                }
                if except_first_draw_step && while_cond.is_none() {
                    let e_cp = ts.checkpoint();
                    // `instead that player skips that draw and <effs>` (`Notion Thief`)
                    if ts.eat_word("instead")
                        && ts.eat_any_phrase(&[
                            &["that", "player", "skips", "that", "draw", "and"],
                            &["they", "skip", "that", "draw", "and"],
                        ])
                        && let Some(instead) = parse_effect_sentences_commit(ts)
                        && !instead.is_empty()
                    {
                        return Ok(Replacement::PlayerRule {
                            player,
                            rule: PlayerReplacementKind::DrawExceptFirstInstead { instead },
                        });
                    }
                    ts.restore(e_cp);
                    if let Ok(instead) = parse_instead_clause(ts)
                        && !instead.is_empty()
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::PlayerRule {
                            player,
                            rule: PlayerReplacementKind::DrawExceptFirstInstead { instead },
                        });
                    }
                    ts.restore(e_cp);
                    if let Some(instead) = try_parse_multi_sentence_instead_effects(ts)
                        && !instead.is_empty()
                    {
                        return Ok(Replacement::PlayerRule {
                            player,
                            rule: PlayerReplacementKind::DrawExceptFirstInstead { instead },
                        });
                    }
                }
                if !except_first_draw_step {
                    // `instead (that player skips | they skip | you skip) that draw and <effs>` (`Plagiarize`)
                    let sk_cp = ts.checkpoint();
                    if ts.eat_word("instead")
                        && (ts.eat_any_phrase(&[
                            &["that", "player", "skips", "that", "draw", "and"],
                            &["they", "skip", "that", "draw", "and"],
                        ]) || (player == PlayerRef::You
                            && ts.eat_phrase(&["you", "skip", "that", "draw", "and"])))
                        && let Some(instead) = parse_effect_sentences_commit(ts)
                        && !instead.is_empty()
                    {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::PlayerAction {
                                    player,
                                    action: PlayerTriggerKind::CardDrawn,
                                },
                                instead,
                            },
                        ));
                    }
                    ts.restore(sk_cp);

                    // Mandatory skip draw (`that player skips that draw instead`, `skip that draw instead`)
                    let s_cp = ts.checkpoint();
                    let skipped = ts.eat_any_phrase(&[
                        &["that", "player", "skips", "that", "draw", "instead"],
                        &["they", "skip", "that", "draw", "instead"],
                    ]) || (player == PlayerRef::You
                        && ts.eat_any_phrase(&[
                            &["you", "skip", "that", "draw", "instead"],
                            &["skip", "that", "draw", "instead"],
                        ]));
                    if skipped && eat_period_eof(ts) {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::PlayerRule {
                                player,
                                rule: PlayerReplacementKind::SkipDraw,
                            },
                        ));
                    }
                    ts.restore(s_cp);

                    // Exile drawn card face up instead (`Uba Mask`)
                    let ex_cp = ts.checkpoint();
                    let exile_actor = ts.eat_phrase(&["that", "player", "exiles"])
                        || ts.eat_phrase(&["they", "exile"])
                        || (player == PlayerRef::You
                            && (ts.eat_phrase(&["you", "exile"]) || ts.eat_word("exile")));
                    if exile_actor
                        && ts.eat_word("that")
                        && ts.eat_phrase(&["card", "face", "up", "instead"])
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::PlayerRule {
                                player,
                                rule: PlayerReplacementKind::ExileDrawnCardsFaceUp,
                            },
                        ));
                    }
                    ts.restore(ex_cp);

                    // Optional skip draw (`you may skip that draw instead`) (`Obstinate Familiar`)
                    let os_cp = ts.checkpoint();
                    if player == PlayerRef::You
                        && ts.eat_phrase(&["you", "may", "skip", "that", "draw", "instead"])
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::PlayerAction {
                                    player: PlayerRef::You,
                                    action: PlayerTriggerKind::CardDrawn,
                                },
                                instead: vec![crate::v2::ir::Effect::Optional {
                                    actor: PlayerRef::You,
                                    body: vec![crate::v2::ir::Effect::ApplyReplacement {
                                        replacement: Box::new(Replacement::PlayerRule {
                                            player: PlayerRef::You,
                                            rule: PlayerReplacementKind::SkipDraw,
                                        }),
                                        duration: crate::v2::ir::Duration::Instant,
                                    }],
                                }],
                            },
                        ));
                    }
                    ts.restore(os_cp);

                    // `instead you may skip that draw. If you do, until your next turn, <player> can't be attacked except by <flt>.` (`Island Sanctuary`)
                    let is_cp = ts.checkpoint();
                    if player == PlayerRef::You
                        && ts.eat_word("instead")
                        && ts.eat_phrase(&["you", "may", "skip", "that", "draw"])
                        && ts.eat_period()
                        && ts.eat_phrase(&["if", "you", "do"])
                        && ts.eat_comma()
                        && ts.eat_phrase(&["until", "your", "next", "turn"])
                        && ts.eat_comma()
                        && let Ok(def_player) = try_parse(ts, crate::v2::filter::parse_player_ref)
                        && ts.eat_phrase(&["can't", "be", "attacked", "except", "by"])
                        && let Ok(exc_flt) = try_parse(ts, parse_object_filter)
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::PlayerAction {
                                    player: PlayerRef::You,
                                    action: PlayerTriggerKind::CardDrawn,
                                },
                                instead: vec![
                                    crate::v2::ir::Effect::Optional {
                                        actor: PlayerRef::You,
                                        body: vec![crate::v2::ir::Effect::ApplyReplacement {
                                            replacement: Box::new(Replacement::PlayerRule {
                                                player: PlayerRef::You,
                                                rule: PlayerReplacementKind::SkipDraw,
                                            }),
                                            duration: crate::v2::ir::Duration::Instant,
                                        }],
                                    },
                                    crate::v2::ir::Effect::IfPrevious {
                                        succeeded: true,
                                        body: vec![crate::v2::ir::Effect::ApplyContinuous {
                                            effect: Box::new(
                                                crate::v2::ir::StaticAbility::RuleRestriction {
                                                    subject: Some(SubjectRef::All(Box::new(
                                                        ObjectFilter {
                                                            any_types:
                                                                crate::ast::CardTypeMask::CREATURE,
                                                            predicates: vec![
                                                                crate::v2::ir::FilterPredicate::Exclude(
                                                                    Box::new(SubjectRef::Group(
                                                                        Box::new(exc_flt),
                                                                    )),
                                                                ),
                                                            ],
                                                            ..Default::default()
                                                        },
                                                    ))),
                                                    rule: crate::v2::ir::RuleRestrictionKind::CantAttackTarget(
                                                        Box::new(SubjectRef::Player(def_player)),
                                                    ),
                                                    condition: None,
                                                },
                                            ),
                                            duration: crate::v2::ir::Duration::UntilYourNextTurn,
                                        }],
                                    },
                                ],
                            },
                        ));
                    }
                    ts.restore(is_cp);

                    // `<actor> exiles the top card of (<zone_ref> | one of their opponents' libraries) [face down] instead.`
                    let sf_cp = ts.checkpoint();
                    if let Ok(exiler) = try_parse(ts, crate::v2::filter::parse_player_ref)
                        && ts.eat_any_word(&["exiles", "exile"])
                        && ts.eat_phrase(&["the", "top", "card", "of"])
                    {
                        let lib_zone =
                            if ts.eat_phrase(&["one", "of", "their", "opponents'", "libraries"]) {
                                Some(crate::v2::ir::ZoneRef {
                                    zone: crate::v2::ir::ZoneKind::Library,
                                    owner: crate::v2::ir::ZoneOwner::Opponent,
                                })
                            } else {
                                try_parse(ts, crate::v2::filter::parse_zone_ref)
                                    .ok()
                                    .filter(|z| z.zone == crate::v2::ir::ZoneKind::Library)
                            };
                        let face_down = ts.eat_phrase(&["face", "down"]);
                        if let Some(from_lib) = lib_zone
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::EventInstead {
                                    event: TriggerEvent::PlayerAction {
                                        player,
                                        action: PlayerTriggerKind::CardDrawn,
                                    },
                                    instead: vec![crate::v2::ir::Effect::ZoneOp {
                                        actor: exiler,
                                        op: crate::v2::ir::ZoneOpKind::Exile {
                                            face_down,
                                            counters: None,
                                        },
                                        subject: SubjectRef::Counted {
                                            filter: Box::new(ObjectFilter {
                                                any_card: true,
                                                ..Default::default()
                                            }),
                                            count: crate::v2::ir::CountSpec {
                                                count: ValueExpr::Const(1),
                                                up_to: false,
                                                any_number: false,
                                            },
                                        },
                                        from: vec![from_lib],
                                        to: Some(crate::v2::ir::ZoneDest {
                                            zone: crate::v2::ir::ZoneKind::Exile,
                                            owner: crate::v2::ir::ZoneOwner::Default,
                                            library_position: Some(
                                                crate::v2::ir::LibraryPosition::Top,
                                            ),
                                            library_order: None,
                                            under_control: None,
                                        }),
                                        modifiers: crate::v2::ir::EntryModifiers {
                                            face_down,
                                            ..Default::default()
                                        },
                                        except: None,
                                        count: None,
                                    }],
                                },
                            ));
                        }
                    }
                    ts.restore(sf_cp);

                    // `they reveal it instead. Then any other player may pay <N> life. If a player does, put that card into its owner's graveyard. Otherwise, that player draws a card.` (`Zur's Weirding`)
                    let zw_cp = ts.checkpoint();
                    if ts.eat_phrase(&["they", "reveal", "it", "instead"])
                        && ts.eat_period()
                        && ts.eat_phrase(&["then", "any", "other", "player", "may", "pay"])
                        && let Some(life_n) = ts.next_number(false)
                        && ts.eat_word("life")
                        && ts.eat_period()
                        && ts.eat_phrase(&["if", "a", "player", "does"])
                        && ts.eat_comma()
                        && ts.eat_phrase(&["put", "that", "card", "into", "its", "owner's"])
                        && ts.eat_word("graveyard")
                        && ts.eat_period()
                        && ts.eat_word("otherwise")
                        && ts.eat_comma()
                        && ts.eat_phrase(&["that", "player", "draws", "a", "card"])
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::PlayerAction {
                                    player,
                                    action: PlayerTriggerKind::CardDrawn,
                                },
                                instead: vec![
                                    crate::v2::ir::Effect::ZoneOp {
                                        actor: PlayerRef::ThatPlayer,
                                        op: crate::v2::ir::ZoneOpKind::Reveal,
                                        subject: SubjectRef::Anaphora(
                                            crate::v2::ir::AnaphoraRef::It,
                                        ),
                                        from: Vec::new(),
                                        to: None,
                                        modifiers: crate::v2::ir::EntryModifiers::default(),
                                        except: None,
                                        count: None,
                                    },
                                    crate::v2::ir::Effect::Optional {
                                        actor: PlayerRef::EachOtherPlayer,
                                        body: vec![crate::v2::ir::Effect::MutatePlayer {
                                            player: PlayerRef::EachOtherPlayer,
                                            mutation: crate::v2::ir::PlayerMutation::PayCost(
                                                crate::v2::ir::Cost::PayLife(ValueExpr::Const(
                                                    life_n,
                                                )),
                                            ),
                                            duration: crate::v2::ir::Duration::Instant,
                                        }],
                                    },
                                    crate::v2::ir::Effect::IfPrevious {
                                        succeeded: true,
                                        body: vec![crate::v2::ir::Effect::ZoneOp {
                                            actor: PlayerRef::ThatPlayer,
                                            op: crate::v2::ir::ZoneOpKind::Move,
                                            subject: SubjectRef::Anaphora(
                                                crate::v2::ir::AnaphoraRef::ThatCard,
                                            ),
                                            from: Vec::new(),
                                            to: Some(crate::v2::ir::ZoneDest {
                                                zone: crate::v2::ir::ZoneKind::Graveyard,
                                                owner: crate::v2::ir::ZoneOwner::ItsOwner,
                                                library_position: None,
                                                library_order: None,
                                                under_control: None,
                                            }),
                                            modifiers: crate::v2::ir::EntryModifiers::default(),
                                            except: None,
                                            count: None,
                                        }],
                                    },
                                    crate::v2::ir::Effect::IfPrevious {
                                        succeeded: false,
                                        body: vec![crate::v2::ir::Effect::ZoneOp {
                                            actor: PlayerRef::ThatPlayer,
                                            op: crate::v2::ir::ZoneOpKind::Draw,
                                            subject: SubjectRef::Player(PlayerRef::ThatPlayer),
                                            from: Vec::new(),
                                            to: None,
                                            modifiers: crate::v2::ir::EntryModifiers::default(),
                                            except: None,
                                            count: Some(crate::v2::ir::CountSpec {
                                                count: ValueExpr::Const(1),
                                                up_to: false,
                                                any_number: false,
                                            }),
                                        }],
                                    },
                                ],
                            },
                        ));
                    }
                    ts.restore(zw_cp);

                    let dcp = ts.checkpoint();
                    // `you may instead <effect sentences>`
                    if ts.eat_phrase(&["you", "may", "instead"]) {
                        // `put the top card of the pile you exiled <dest>`
                        let pt_cp = ts.checkpoint();
                        if ts.eat_word("put")
                            && ts.eat_phrase(&["the", "top", "card", "of"])
                            && ts.eat_phrase(&["the", "pile", "you", "exiled"])
                            && let Ok((mut dest, _)) =
                                try_parse(ts, crate::v2::filter::parse_zone_dest)
                            && eat_period_eof(ts)
                        {
                            if dest.library_position.is_none() {
                                dest.library_position = Some(crate::v2::ir::LibraryPosition::Top);
                            }
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::EventInstead {
                                    event: TriggerEvent::PlayerAction {
                                        player,
                                        action: PlayerTriggerKind::CardDrawn,
                                    },
                                    instead: vec![crate::v2::ir::Effect::Optional {
                                        actor: PlayerRef::You,
                                        body: vec![crate::v2::ir::Effect::ZoneOp {
                                            actor: PlayerRef::You,
                                            op: crate::v2::ir::ZoneOpKind::Move,
                                            subject: SubjectRef::Counted {
                                                filter: Box::new(ObjectFilter {
                                                    any_card: true,
                                                    flags:
                                                        crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                                                    predicates: vec![
                                                        crate::v2::ir::FilterPredicate::InChosenPile,
                                                    ],
                                                    ..Default::default()
                                                }),
                                                count: crate::v2::ir::CountSpec {
                                                    count: ValueExpr::Const(1),
                                                    up_to: false,
                                                    any_number: false,
                                                },
                                            },
                                            from: vec![crate::v2::ir::ZoneRef {
                                                zone: crate::v2::ir::ZoneKind::Exile,
                                                owner: crate::v2::ir::ZoneOwner::You,
                                            }],
                                            to: Some(dest),
                                            modifiers: crate::v2::ir::EntryModifiers::default(),
                                            except: None,
                                            count: None,
                                        }],
                                    }],
                                },
                            ));
                        }
                        ts.restore(pt_cp);
                        if let Some(effs) = parse_effect_sentences_commit(ts) {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::EventInstead {
                                    event: TriggerEvent::PlayerAction {
                                        player,
                                        action: PlayerTriggerKind::CardDrawn,
                                    },
                                    instead: vec![crate::v2::ir::Effect::Optional {
                                        actor: PlayerRef::You,
                                        body: effs,
                                    }],
                                },
                            ));
                        }
                    }
                    ts.restore(dcp);
                    if let Ok(instead) = parse_instead_clause(ts)
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::PlayerAction {
                                    player,
                                    action: PlayerTriggerKind::CardDrawn,
                                },
                                instead,
                            },
                        ));
                    }
                    ts.restore(dcp);
                    if let Some(rep) = try_parse_multi_sentence_instead(
                        ts,
                        TriggerEvent::PlayerAction {
                            player,
                            action: PlayerTriggerKind::CardDrawn,
                        },
                    ) {
                        return Ok(wrap_while_cond(while_cond, rep));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1g1. `If (<flt> | a source [you control]) would deal damage [to <tgt>], [you may] prevent <N> of that damage [, where X is <val>].`
    {
        let cp = ts.checkpoint();
        let src_flt_opt = if ts.eat_phrase(&["a", "source"]) {
            let mut flt = ObjectFilter::default();
            if ts.eat_phrase(&["you", "control"]) {
                flt.controller = Some(crate::ast::ControllerRelation::You);
            } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                flt.controller = Some(crate::ast::ControllerRelation::Opponent);
            }
            Some(flt)
        } else {
            try_parse(ts, parse_object_filter).ok()
        };
        if let Some(src_flt) = src_flt_opt
            && ts.eat_phrase(&["would", "deal", "damage"])
        {
            let target = if ts.eat_word("to") {
                if let Some(mut first_tgt) = opt(ts, parse_subject_ref) {
                    let mut tgts = vec![first_tgt.clone()];
                    loop {
                        let tcp = ts.checkpoint();
                        let _ = ts.eat_comma();
                        if !(ts.eat_word("or") || ts.eat_word("and/or")) {
                            ts.restore(tcp);
                            break;
                        }
                        let _ = ts.eat_phrase(&["one", "or", "more"]);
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
            if ts.eat_comma() {
                let optional = ts.eat_phrase(&["you", "may"]);
                if ts.eat_word("prevent")
                    && let Ok(mut amount) = try_parse(ts, parse_value_expr)
                    && ts.eat_phrase(&["of", "that", "damage"])
                {
                    let wcp = ts.checkpoint();
                    if ts.eat_comma()
                        && ts.eat_phrase(&["where", "x", "is"])
                        && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        amount = val;
                    } else {
                        ts.restore(wcp);
                    }
                    if eat_period_eof(ts) {
                        if optional {
                            return Ok(Replacement::EventInstead {
                                event: TriggerEvent::DealsDamage {
                                    combat_only: false,
                                    noncombat_only: false,
                                    source: Some(SubjectRef::Group(Box::new(src_flt))),
                                    target: target.clone(),
                                },
                                instead: vec![crate::v2::ir::Effect::Optional {
                                    actor: PlayerRef::You,
                                    body: vec![crate::v2::ir::Effect::PreventDamage {
                                        amount: Some(amount),
                                        combat_only: false,
                                        source: None,
                                        target,
                                        duration: crate::v2::ir::Duration::Instant,
                                    }],
                                }],
                            });
                        }
                        return Ok(Replacement::DamageRule(DamageReplacement::PreventFixed {
                            source: Some(src_flt),
                            target,
                            amount,
                        }));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1g2. Mill doubling (`If <player> would mill one or more cards, they mill twice that many cards instead.`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "mill", "one", "or", "more", "cards"])
            && ts.eat_comma()
            && ts.eat_phrase(&["they", "mill", "twice", "that", "many", "cards", "instead"])
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::MultiplyMill { factor: 2 },
                });
            }
        }
        ts.restore(cp);
    }

    // 1g5. Lose-the-game replacement (`If you would lose the game, <instead>.`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "lose", "the", "game"]) && ts.eat_comma() {
            // `instead shuffle your hand, your graveyard, and all permanents you own into your library, then draw <N> cards and your life total becomes <M>.` (`Lich's Mirror`)
            let lm_cp = ts.checkpoint();
            if ts.eat_phrase(&["instead", "shuffle", "your", "hand"])
                && ts.eat_comma()
                && ts.eat_phrase(&["your", "graveyard"])
                && ts.eat_comma()
                && ts.eat_phrase(&["and", "all", "permanents", "you", "own", "into"])
                && ts.eat_phrase(&["your", "library"])
                && ts.eat_comma()
                && ts.eat_phrase(&["then", "draw"])
                && let Some(draw_n) = ts.next_number(false)
                && ts.eat_any_word(&["cards", "card"])
                && ts.eat_phrase(&["and", "your", "life", "total", "becomes"])
                && let Some(life_m) = ts.next_number(false)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::PlayerAction {
                        player: PlayerRef::You,
                        action: PlayerTriggerKind::LosesGame,
                    },
                    instead: vec![
                        crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Shuffle,
                            subject: SubjectRef::Compound(vec![
                                SubjectRef::HandOf(PlayerRef::You),
                                SubjectRef::Group(Box::new(ObjectFilter {
                                    any_card: true,
                                    zones: vec![crate::v2::ir::ZoneRef {
                                        zone: crate::v2::ir::ZoneKind::Graveyard,
                                        owner: crate::v2::ir::ZoneOwner::You,
                                    }],
                                    ..Default::default()
                                })),
                                SubjectRef::All(Box::new(ObjectFilter {
                                    any_permanent: true,
                                    owner: Some(crate::ast::ControllerRelation::OwnerYou),
                                    ..Default::default()
                                })),
                            ]),
                            from: Vec::new(),
                            to: Some(crate::v2::ir::ZoneDest {
                                zone: crate::v2::ir::ZoneKind::Library,
                                owner: crate::v2::ir::ZoneOwner::You,
                                library_position: Some(crate::v2::ir::LibraryPosition::Shuffled),
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                        crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Draw,
                            subject: SubjectRef::Player(PlayerRef::You),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: Some(crate::v2::ir::CountSpec {
                                count: ValueExpr::Const(draw_n),
                                up_to: false,
                                any_number: false,
                            }),
                        },
                        crate::v2::ir::Effect::AdjustLife {
                            player: PlayerRef::You,
                            amount: ValueExpr::Const(life_m),
                            op: crate::v2::ir::LifeOp::Set,
                        },
                    ],
                });
            }
            ts.restore(lm_cp);
            if let Ok(instead) = parse_instead_clause(ts)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::PlayerAction {
                        player: PlayerRef::You,
                        action: PlayerTriggerKind::LosesGame,
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
    }

    // 1g5b. `If <player> would copy a spell one or more times, instead copy <subj> that many times plus an additional time. You may choose new targets for the additional copy.`
    {
        let cp = ts.checkpoint();
        if let Ok(caster) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "copy", "a", "spell"])
            && ts.eat_phrase(&["one", "or", "more", "times"])
            && ts.eat_comma()
            && ts.eat_phrase(&["instead", "copy"])
            && let Ok(copy_subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["that", "many", "times"])
            && ts.eat_phrase(&["plus", "an", "additional", "time"])
            && ts.eat_period()
            && ts.eat_phrase(&["you", "may", "choose", "new", "targets"])
            && ts.eat_phrase(&["for", "the", "additional", "copy"])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::SpellCopied {
                    caster,
                    spell: None,
                },
                instead: vec![
                    crate::v2::ir::Effect::CopyObject {
                        actor: caster,
                        subject: copy_subj,
                        count: ValueExpr::Add(
                            Box::new(ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::ThatMany,
                            )),
                            Box::new(ValueExpr::Const(1)),
                        ),
                        modifiers: crate::v2::ir::EntryModifiers::default(),
                        exceptions: Vec::new(),
                    },
                    crate::v2::ir::Effect::Optional {
                        actor: PlayerRef::You,
                        body: vec![crate::v2::ir::Effect::MutatePlayer {
                            player: PlayerRef::You,
                            mutation: crate::v2::ir::PlayerMutation::Retarget {
                                subject: Box::new(SubjectRef::Anaphora(
                                    crate::v2::ir::AnaphoraRef::TheCopy,
                                )),
                                new_target: None,
                            },
                            duration: crate::v2::ir::Duration::Instant,
                        }],
                    },
                ],
            });
        }
        ts.restore(cp);
    }

    // 1g4. Explore replacement (`If <flt> would explore, instead it explores, then it explores again.` or `<instead>.`)
    {
        let cp = ts.checkpoint();
        if let Ok(filter) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["would", "explore"])
            && ts.eat_comma()
        {
            let ex_cp = ts.checkpoint();
            if ts.eat_phrase(&["instead", "it", "explores"])
                && ts.eat_comma()
                && ts.eat_phrase(&["then", "it", "explores", "again"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::Rule(ReplacementRuleKind::ExploreAgain(filter)));
            }
            ts.restore(ex_cp);
            if let Ok(instead) = parse_instead_clause(ts)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::SubjectState {
                        subject: SubjectRef::Group(Box::new(filter)),
                        event: crate::v2::ir::SubjectTriggerKind::Explores,
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
    }

    // 1g6. `If a creature you control that's enchanted would die, <instead>.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "creature", "you", "control", "that's", "enchanted"])
            && ts.eat_phrase(&["would", "die"])
            && ts.eat_comma()
            && let Ok(instead) = parse_instead_clause(ts)
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::Dies {
                    subject: SubjectRef::Group(Box::new(ObjectFilter {
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        controller: Some(crate::ast::ControllerRelation::You),
                        flags: crate::v2::ir::FilterFlags::ENCHANTED,
                        ..Default::default()
                    })),
                },
                instead,
            });
        }
        ts.restore(cp);
    }

    // 1g8. `If you would proliferate, proliferate twice instead.` (`Tekuthal, Inquiry Dominus`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "proliferate"])
            && ts.eat_comma()
            && ts.eat_phrase(&["proliferate", "twice", "instead"])
            && eat_period_eof(ts)
        {
            let prolif = crate::v2::ir::Effect::MutatePlayer {
                player: PlayerRef::You,
                mutation: crate::v2::ir::PlayerMutation::Action(
                    crate::v2::ir::PlayerActionKind::Proliferate,
                ),
                duration: crate::v2::ir::Duration::Instant,
            };
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::PlayerAction {
                    player: PlayerRef::You,
                    action: PlayerTriggerKind::Proliferates,
                },
                instead: vec![prolif.clone(), prolif],
            });
        }
        ts.restore(cp);
    }

    // 1g9. `If <flt> would connive, <instead>` (`Leader, Super-Genius`)
    {
        let cp = ts.checkpoint();
        if let Ok(filter) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["would", "connive"])
            && ts.eat_comma()
            && let Ok(instead) = parse_instead_clause(ts)
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::SubjectState {
                    subject: SubjectRef::Group(Box::new(filter)),
                    event: crate::v2::ir::SubjectTriggerKind::Connives,
                },
                instead,
            });
        }
        ts.restore(cp);
    }

    // 1g10. `If <subj> would untap during (your | its controller's) untap step, <instead>` (`Freyalise's Winds`, `Bewitching Leechcraft`)
    {
        let cp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["would", "untap", "during"])
            && ts.eat_any_phrase(&[
                &["your", "untap", "step"],
                &["its", "controller's", "untap", "step"],
            ])
            && ts.eat_comma()
        {
            let ev = TriggerEvent::SubjectState {
                subject,
                event: crate::v2::ir::SubjectTriggerKind::BecomesUntapped,
            };
            let untap_cond = crate::v2::ir::ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::UntapStep),
            );
            let m_cp = ts.checkpoint();
            if let Some(rep) = try_parse_multi_sentence_instead(ts, ev.clone()) {
                return Ok(Replacement::ConditionalEnters {
                    condition: untap_cond,
                    inner: Box::new(rep),
                });
            }
            ts.restore(m_cp);
            if let Ok(instead) = parse_instead_clause(ts)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::ConditionalEnters {
                    condition: untap_cond,
                    inner: Box::new(Replacement::EventInstead { event: ev, instead }),
                });
            }
        }
        ts.restore(cp);
    }

    // 1g12. `If <player> who controls at least as many <flt> as <other> [do|does] would put <put_flt> <dest>, <actor> instead puts/put <subj> <dest2> [,] then sacrifices/sacrifice <sac_flt> [of their choice].` (`Land Equilibrium`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["who", "controls", "at", "least", "as", "many"])
            && let Ok(count_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("as")
            && let Ok(other) = try_parse(ts, crate::v2::filter::parse_player_ref)
        {
            let _ = ts.eat_any_word(&["do", "does"]);
            if ts.eat_phrase(&["would", "put"])
                && let Ok(mut put_flt) = try_parse(ts, parse_object_filter)
                && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
                && ts.eat_comma()
                && let Ok(actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
                && ts.eat_word("instead")
                && ts.eat_any_word(&["puts", "put"])
                && let Ok(put_subj) = try_parse(ts, parse_subject_ref)
                && let Ok((dest2, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
            {
                let _ = ts.eat_comma();
                if ts.eat_word("then")
                    && ts.eat_any_word(&["sacrifices", "sacrifice"])
                    && let Ok(sac_flt) = try_parse(ts, parse_object_filter)
                {
                    let _ = ts.eat_phrase(&["of", "their", "choice"]);
                    if eat_period_eof(ts) {
                        let mut lhs_flt = count_flt.clone();
                        lhs_flt.controller = Some(crate::ast::ControllerRelation::ThatPlayer);
                        let mut rhs_flt = count_flt;
                        rhs_flt.controller = Some(match other {
                            PlayerRef::You => crate::ast::ControllerRelation::You,
                            _ => crate::ast::ControllerRelation::ThatPlayer,
                        });
                        let condition = crate::v2::ir::ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::Count(Box::new(lhs_flt))),
                            op: crate::ast::CompareOp::Ge,
                            rhs: Box::new(ValueExpr::Count(Box::new(rhs_flt))),
                        };
                        if put_flt.controller.is_none() {
                            put_flt.controller = match player {
                                PlayerRef::AnyOpponent | PlayerRef::EachOpponent => {
                                    Some(crate::ast::ControllerRelation::Opponent)
                                }
                                PlayerRef::You => Some(crate::ast::ControllerRelation::You),
                                _ => None,
                            };
                        }
                        return Ok(Replacement::ConditionalEnters {
                            condition,
                            inner: Box::new(Replacement::EventInstead {
                                event: TriggerEvent::ZoneChange {
                                    from: None,
                                    exclude_from: None,
                                    to: Some(dest.zone),
                                    subject: SubjectRef::Group(Box::new(put_flt)),
                                },
                                instead: vec![
                                    crate::v2::ir::Effect::ZoneOp {
                                        actor,
                                        op: crate::v2::ir::ZoneOpKind::Move,
                                        subject: put_subj,
                                        from: Vec::new(),
                                        to: Some(dest2),
                                        modifiers: crate::v2::ir::EntryModifiers::default(),
                                        except: None,
                                        count: None,
                                    },
                                    crate::v2::ir::Effect::ZoneOp {
                                        actor,
                                        op: crate::v2::ir::ZoneOpKind::Sacrifice,
                                        subject: SubjectRef::Group(Box::new(sac_flt)),
                                        from: Vec::new(),
                                        to: None,
                                        modifiers: crate::v2::ir::EntryModifiers::default(),
                                        except: None,
                                        count: Some(crate::v2::ir::CountSpec {
                                            count: ValueExpr::Const(1),
                                            up_to: false,
                                            any_number: false,
                                        }),
                                    },
                                ],
                            }),
                        });
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1g13. `If a spell or ability you control would counter a spell, instead exile that spell and you may play that card without paying its mana cost.` (`Guile`)
    {
        let cp = ts.checkpoint();
        let counter_player = if ts.eat_phrase(&["a", "spell", "or", "ability"]) {
            if ts.eat_phrase(&["you", "control"]) {
                Some(PlayerRef::You)
            } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                Some(PlayerRef::AnyOpponent)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(player) = counter_player
            && ts.eat_phrase(&["would", "counter", "a", "spell"])
            && ts.eat_comma()
            && ts.eat_word("instead")
            && ts.eat_word("exile")
            && let Ok(exile_subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("and")
            && let Ok(play_actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_word("may")
        {
            let cast_only = if ts.eat_word("cast") {
                Some(true)
            } else if ts.eat_word("play") {
                Some(false)
            } else {
                None
            };
            if let Some(cast_only) = cast_only
                && let Ok(card_subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["without", "paying", "its", "mana", "cost"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::PlayerAction {
                        player,
                        action: PlayerTriggerKind::CountersSpell,
                    },
                    instead: vec![
                        crate::v2::ir::Effect::ZoneOp {
                            actor: player,
                            op: crate::v2::ir::ZoneOpKind::Exile {
                                face_down: false,
                                counters: None,
                            },
                            subject: exile_subj,
                            from: Vec::new(),
                            to: Some(crate::v2::ir::ZoneDest {
                                zone: crate::v2::ir::ZoneKind::Exile,
                                owner: crate::v2::ir::ZoneOwner::Default,
                                library_position: None,
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                        crate::v2::ir::Effect::Optional {
                            actor: play_actor,
                            body: vec![crate::v2::ir::Effect::MutatePlayer {
                                player: play_actor,
                                mutation: crate::v2::ir::PlayerMutation::GrantPlayPermission {
                                    cast_only,
                                    subject: Box::new(card_subj),
                                    free: true,
                                },
                                duration: crate::v2::ir::Duration::Instant,
                            }],
                        },
                    ],
                });
            }
        }
        ts.restore(cp);
    }

    Err(ts.err("not an extended if-would replacement"))
}

fn try_parse_multi_sentence_instead_effects(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    let first_dot = (ts.pos..ts.tokens.len())
        .find(|&idx| matches!(ts.tokens[idx].kind, crate::v2::lexer::TokenKind::Period))?;
    if first_dot + 1 >= ts.tokens.len() {
        return None;
    }
    let mut head_ts = ts.sub_stream(&ts.tokens[ts.pos..first_dot], ts.stage);
    let mut instead = if let Ok(effs) = parse_instead_clause(&mut head_ts)
        && head_ts.is_eof()
    {
        ts.commit_substream_eof(first_dot, &head_ts);
        effs
    } else {
        // `exile that many cards from <zone> instead` (`Nefarious Lich`)
        let mut h2 = ts.sub_stream(&ts.tokens[ts.pos..first_dot], ts.stage);
        if h2.eat_phrase(&["exile", "that", "many", "cards", "from"])
            && let Ok(z) = try_parse(&mut h2, crate::v2::filter::parse_zone_ref)
            && h2.eat_word("instead")
            && h2.is_eof()
        {
            ts.commit_substream_eof(first_dot, &h2);
            vec![crate::v2::ir::Effect::ZoneOp {
                actor: PlayerRef::You,
                op: crate::v2::ir::ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
                subject: SubjectRef::Counted {
                    filter: Box::new(ObjectFilter {
                        any_card: true,
                        zones: vec![z],
                        ..Default::default()
                    }),
                    count: crate::v2::ir::CountSpec {
                        count: ValueExpr::PriorActionCount(
                            crate::v2::ir::PriorActionKind::ThatMany,
                        ),
                        up_to: false,
                        any_number: false,
                    },
                },
                from: vec![z],
                to: Some(crate::v2::ir::ZoneDest {
                    zone: crate::v2::ir::ZoneKind::Exile,
                    owner: crate::v2::ir::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                }),
                modifiers: crate::v2::ir::EntryModifiers::default(),
                except: None,
                count: None,
            }]
        } else {
            ts.restore(cp);
            return None;
        }
    };
    let _ = ts.eat_period();
    if let Some(more) = parse_effect_sentences_commit(ts) {
        instead.extend(more);
        return Some(instead);
    }
    ts.restore(cp);
    None
}

fn try_parse_multi_sentence_instead(
    ts: &mut TokenStream<'_>,
    event: TriggerEvent,
) -> Option<Replacement> {
    let instead = try_parse_multi_sentence_instead_effects(ts)?;
    Some(Replacement::EventInstead { event, instead })
}
