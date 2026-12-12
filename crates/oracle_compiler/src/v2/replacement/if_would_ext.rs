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

fn eat_redirect_damage_to_you(ts: &mut TokenStream<'_>) -> Option<bool> {
    let cp = ts.checkpoint();
    let (matched_lead, optional) = if ts.eat_phrase(&["you", "may", "have", "that", "damage"]) {
        let _ = ts.eat_word("be");
        (ts.eat_phrase(&["dealt", "to"]), true)
    } else {
        (
            ts.eat_phrase(&["that", "damage", "is", "dealt", "to"]),
            false,
        )
    };
    if matched_lead
        && let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_word("instead")
        && eat_period_eof(ts)
    {
        return Some(optional);
    }
    ts.restore(cp);
    None
}

fn eat_put_top_of_exiled_pile(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["put", "the", "top", "card", "of"])
        && ts.eat_any_phrase(&[&["the", "pile", "you", "exiled"], &["that", "pile"]])
    {
        return true;
    }
    ts.restore(cp);
    false
}

/// Parse extended `If ... would ...` replacement effects (damage-to, destroyed, draw-step skip,
/// forced discard, draw, prevent-fixed damage, mill doubling, lose-game, explore-again, etc.).
pub(super) fn parse_if_would_ext(ts: &mut TokenStream<'_>) -> PResult<Replacement> {
    // 1f. `If [combat|noncombat] damage would be dealt to <subj> [while <cond>], prevent that damage [and/, <eff>] | <instead>.`
    {
        let cp = ts.checkpoint();
        let combat_only = ts.eat_word("combat");
        let noncombat_only = !combat_only && ts.eat_word("noncombat");
        if ts.eat_phrase(&["damage", "would", "be", "dealt", "to"])
            && let Ok(target) = try_parse(ts, |s| {
                let any_cp = s.checkpoint();
                if let Ok(subj) = try_parse(s, parse_subject_ref) {
                    return Ok(subj);
                }
                s.restore(any_cp);
                if s.eat_word("any") {
                    return parse_subject_ref(s);
                }
                Err(s.err("expected damage target"))
            })
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            let cond = if ts.eat_word("while") {
                opt(ts, parse_static_condition)
            } else {
                None
            };
            if ts.eat_comma() {
                if !combat_only
                    && !noncombat_only
                    && let Some(optional) = eat_redirect_damage_to_you(ts)
                {
                    return Ok(wrap_while_cond(
                        cond,
                        Replacement::RedirectDamageToPlayer {
                            from: target,
                            to: PlayerRef::You,
                            optional,
                        },
                    ));
                }
                // `instead that damage is dealt, but all other damage already dealt to (him|her|it|~) is healed.`
                if !combat_only && !noncombat_only {
                    let wcp = ts.checkpoint();
                    if ts.eat_word("instead")
                        && matches!(
                            try_parse(ts, parse_subject_ref),
                            Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatDamage))
                        )
                        && ts.eat_phrase(&["is", "dealt"])
                        && ts.eat_comma()
                        && ts.eat_phrase(&[
                            "but", "all", "other", "damage", "already", "dealt", "to",
                        ])
                        && matches!(
                            try_parse(ts, parse_subject_ref),
                            Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
                                | SubjectRef::SelfObject)
                        )
                        && ts.eat_phrase(&["is", "healed"])
                        && eat_period_eof(ts)
                    {
                        return Ok(wrap_while_cond(
                            cond,
                            Replacement::DamageHealsPreviousDamage { target },
                        ));
                    }
                    ts.restore(wcp);
                }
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
                            } else if let Some(r) = parse_remove_counters_then_give_rider(ts) {
                                rider.extend(r);
                            }
                        }
                    }
                    if ts.eat_period() && !ts.is_eof() {
                        let wdp_cp = ts.checkpoint();
                        if (ts.eat_phrase(&["when", "damage", "is", "prevented", "this", "way"])
                            || ts.eat_phrase(&[
                                "whenever",
                                "damage",
                                "is",
                                "prevented",
                                "this",
                                "way",
                            ]))
                            && ts.eat_comma()
                            && let Some(r2) = parse_effect_sentences_commit(ts)
                        {
                            rider.push(crate::v2::ir::Effect::DelayedTrigger {
                                trigger: crate::v2::ir::DelayedTriggerKind::WhenDamagePrevented,
                                body: r2,
                            });
                        } else {
                            ts.restore(wdp_cp);
                            if !ts.peek_phrase(&["when", "damage", "is", "prevented"])
                                && !ts.peek_phrase(&["whenever", "damage", "is", "prevented"])
                                && let Some(r2) = parse_effect_sentences_commit(ts)
                            {
                                rider.extend(r2);
                            }
                        }
                    }
                    if eat_period_eof(ts) {
                        if noncombat_only {
                            let mut instead = vec![crate::v2::ir::Effect::PreventDamage {
                                amount: None,
                                combat_only: false,
                                source: None,
                                target: Some(target.clone()),
                                duration: crate::v2::ir::Duration::Instant,
                                one_shot: false,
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

    // 1f3. Forced discard replacements (`If a spell or ability an opponent controls causes you to discard ~ / a card, <instead>.`)
    {
        let cp = ts.checkpoint();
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

                    let dcp = ts.checkpoint();
                    // `you may [instead] put the top card of the pile you exiled into your hand [instead]`
                    {
                        let pile_cp = ts.checkpoint();
                        if ts.eat_phrase(&["you", "may"]) {
                            let lead_instead = ts.eat_word("instead");
                            if eat_put_top_of_exiled_pile(ts)
                                && ts.eat_word("into")
                                && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                                && z.zone == crate::v2::ir::ZoneKind::Hand
                                && (lead_instead || ts.eat_word("instead"))
                                && eat_period_eof(ts)
                            {
                                return Ok(wrap_while_cond(
                                    while_cond,
                                    Replacement::PlayerRule {
                                        player,
                                        rule: PlayerReplacementKind::DrawFromExiledPile,
                                    },
                                ));
                            }
                        }
                        ts.restore(pile_cp);
                    }
                    // `you may instead <effect sentences>`
                    if ts.eat_phrase(&["you", "may", "instead"])
                        && let Some(effs) = parse_effect_sentences_commit(ts)
                    {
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
                                        one_shot: false,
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

    // 1g5a. `If ~ would be dealt damage, remove that many <kind> counters from it instead. If you can't, sacrifice it.` (`Underdark Beholder`)
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_phrase(&["would", "be", "dealt", "damage"])
            && ts.eat_comma()
            && ts.eat_phrase(&["remove", "that", "many"])
            && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_phrase(&["from", "it", "instead"])
        {
            let _ = ts.eat_period();
            if ts.eat_phrase(&["if", "you", "can't"])
                && ts.eat_comma()
                && ts.eat_phrase(&["sacrifice", "it"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::DamageRule(
                    crate::v2::ir::DamageReplacement::RemoveCountersInsteadOrSacrifice { kind },
                ));
            }
        }
        ts.restore(cp);
    }

    // 1g5. Lose-the-game replacement (`If you would lose the game, <instead>.`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "lose", "the", "game"]) && ts.eat_comma() {
            // `instead your life total becomes <N>, shuffle your graveyard into your library, you lose all poison counters, and you lose ~` (`Puresteel Angel`)
            {
                let pcp = ts.checkpoint();
                if ts.eat_phrase(&["instead", "your", "life", "total", "becomes"])
                    && let Some(life) = ts.next_number(false)
                    && ts.eat_comma()
                    && ts.eat_word("shuffle")
                    && let Ok(from_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    && from_z.zone == crate::v2::ir::ZoneKind::Graveyard
                    && ts.eat_word("into")
                    && let Ok(to_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    && to_z.zone == crate::v2::ir::ZoneKind::Library
                    && ts.eat_comma()
                    && let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && ts.eat_phrase(&["lose", "all"])
                    && let Ok(ck) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                    && ts.eat_any_word(&["counters", "counter"])
                    && ts.eat_comma()
                    && ts.eat_word("and")
                    && let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && ts.eat_word("lose")
                    && ts.eat_tilde()
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::PlayerRule {
                        player: PlayerRef::You,
                        rule: PlayerReplacementKind::LoseGameInstead(vec![
                            crate::v2::ir::Effect::AdjustLife {
                                player: PlayerRef::You,
                                amount: ValueExpr::Const(life),
                                op: crate::v2::ir::LifeOp::Set,
                            },
                            crate::v2::ir::Effect::ZoneOp {
                                actor: PlayerRef::You,
                                op: crate::v2::ir::ZoneOpKind::Shuffle,
                                subject: SubjectRef::All(Box::new(ObjectFilter {
                                    zones: vec![from_z],
                                    ..Default::default()
                                })),
                                from: vec![from_z],
                                to: Some(crate::v2::ir::ZoneDest {
                                    zone: to_z.zone,
                                    owner: to_z.owner,
                                    library_position: None,
                                    library_order: None,
                                    under_control: None,
                                }),
                                count: None,
                                modifiers: crate::v2::ir::EntryModifiers::default(),
                                except: None,
                            },
                            crate::v2::ir::Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: crate::v2::ir::PlayerMutation::LoseAllCounters(ck),
                                duration: crate::v2::ir::Duration::Instant,
                            },
                            crate::v2::ir::Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: crate::v2::ir::PlayerMutation::Action(
                                    crate::v2::ir::PlayerActionKind::LoseSelfEmblem,
                                ),
                                duration: crate::v2::ir::Duration::Instant,
                            },
                        ]),
                    });
                }
                ts.restore(pcp);
            }
            let icp = ts.checkpoint();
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
            ts.restore(icp);
            if let Some(instead) = parse_lose_game_shuffle_instead(ts)
                && !instead.is_empty()
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player: PlayerRef::You,
                    rule: PlayerReplacementKind::LoseGameInstead(instead),
                });
            }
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

    // 1g10. `If <subj> would untap during your untap step, <instead>` (`Bewitching Leechcraft`)
    {
        let cp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["would", "untap", "during", "your", "untap", "step"])
            && ts.eat_comma()
        {
            let ev = TriggerEvent::SubjectState {
                subject,
                event: crate::v2::ir::SubjectTriggerKind::BecomesUntapped,
            };
            let untap_cond = crate::v2::ir::ConditionExpr::And(
                Box::new(crate::v2::ir::ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::IsYourTurn,
                )),
                Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                    crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::UntapStep),
                )),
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

    if let Some(rep) = parse_wave2_if_would_ext(ts) {
        return Ok(rep);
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

fn parse_remove_counters_then_give_rider(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{
        AnaphoraRef, Duration, Effect, ObjectMutation, PlayerMutation, PriorActionKind,
    };
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["remove", "that", "many"])
        && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
        && ts.eat_any_word(&["counters", "counter"])
        && ts.eat_phrase(&["from", "it"])
    {
        let mut effs = vec![Effect::MutateObject {
            subject: SubjectRef::Anaphora(AnaphoraRef::It),
            mutation: ObjectMutation::RemoveCounters {
                kind: kind.clone(),
                count: Some(ValueExpr::PriorActionCount(PriorActionKind::ThatMany)),
                all: false,
            },
            duration: Duration::Instant,
        }];
        let gcp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_phrase(&["then", "give"])
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["a", "an"])
            && let Ok(give_kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_phrase(&["for", "each"])
            && let Ok(rem_kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
            && rem_kind == kind
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_phrase(&["removed", "this", "way"])
        {
            effs.push(Effect::MutatePlayer {
                player,
                mutation: PlayerMutation::GainCounters {
                    kind: give_kind,
                    count: ValueExpr::PriorActionCount(PriorActionKind::CountersRemovedThisWay),
                },
                duration: Duration::Permanent,
            });
            return Some(effs);
        }
        ts.restore(gcp);
        return Some(effs);
    }
    ts.restore(cp);
    None
}

fn parse_lose_game_shuffle_instead(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{
        Effect, EntryModifiers, ZoneDest, ZoneKind, ZoneOpKind, ZoneOwner, ZoneRef,
    };
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["instead", "shuffle"])
        && let Ok(z1) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z1.zone == ZoneKind::Hand
        && z1.owner == ZoneOwner::You
        && ts.eat_comma()
        && let Ok(z2) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && ts.eat_comma()
        && ts.eat_phrase(&["and", "all"])
        && let Ok(perm_flt) = try_parse(ts, parse_object_filter)
        && !perm_flt.is_empty()
        && ts.eat_word("into")
        && let Ok(dest_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && dest_z.zone == ZoneKind::Library
    {
        let dest = ZoneDest {
            zone: ZoneKind::Library,
            owner: dest_z.owner,
            library_position: None,
            library_order: None,
            under_control: None,
        };
        let mut effs = vec![
            Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Shuffle,
                subject: SubjectRef::HandOf(PlayerRef::You),
                from: vec![z1],
                to: Some(dest.clone()),
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            },
            Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Shuffle,
                subject: SubjectRef::Group(Box::new(ObjectFilter {
                    any_card: true,
                    zones: vec![z2],
                    ..Default::default()
                })),
                from: vec![z2],
                to: Some(dest.clone()),
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            },
            Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Shuffle,
                subject: SubjectRef::All(Box::new(perm_flt)),
                from: vec![ZoneRef {
                    zone: ZoneKind::Battlefield,
                    owner: ZoneOwner::Default,
                }],
                to: Some(dest),
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            },
        ];
        if ts.eat_comma()
            && ts.eat_word("then")
            && let Ok(tail) = try_parse(ts, parse_effect_sentence)
            && !tail.is_empty()
        {
            effs.extend(tail);
            return Some(effs);
        }
    }
    ts.restore(cp);
    None
}

fn eat_has_at_least_that_many_cards(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["has", "at", "least", "that", "many", "cards"]) {
        let _ = ts.eat_phrase(&["in", "it"]);
        if ts.eat_comma() {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn eat_exile_that_many_from_top_instead(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["exile", "that", "many", "cards", "from"])
        && ts.eat_phrase(&["the", "top", "of"])
        && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z.zone == crate::v2::ir::ZoneKind::Library
        && z.owner == crate::v2::ir::ZoneOwner::You
        && ts.eat_word("instead")
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_period_if_you_do_comma(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period() && ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_skip_that_draw_if_you_do(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["instead", "you", "may", "skip", "that", "draw"])
        && eat_period_if_you_do_comma(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_during_your_draw_step_comma(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["during", "your", "draw", "step"]) && ts.eat_comma() {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_cant_be_attacked_except_rider(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["until", "your", "next", "turn"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::You)
        )
        && ts.eat_phrase(&["can't", "be", "attacked", "except", "by"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        loop {
            let kcp = ts.checkpoint();
            if ts.eat_any_word(&["and/or", "or"])
                && let Ok(kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
            {
                flt.required_keywords.push(kw);
                flt.keywords_match_any = true;
            } else {
                ts.restore(kcp);
                break;
            }
        }
        return Some(vec![crate::v2::ir::Effect::ApplyContinuous {
            effect: Box::new(crate::v2::ir::StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::Player(PlayerRef::You)),
                rule: crate::v2::ir::RuleRestrictionKind::CantBeAttackedExceptBy(Box::new(flt)),
                condition: None,
            }),
            duration: crate::v2::ir::Duration::UntilYourNextTurn,
        }]);
    }
    ts.restore(cp);
    None
}

fn eat_put_top_of_library_instead_of_gy(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["put", "it", "on", "top", "of"])
        && let Ok(z1) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z1.zone == crate::v2::ir::ZoneKind::Library
        && ts.eat_phrase(&["instead", "of", "into"])
        && let Ok(z2) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z2.zone == crate::v2::ir::ZoneKind::Graveyard
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_discard_it_but_top_instead(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["discard", "it"])
        && ts.eat_comma()
        && ts.eat_phrase(&["but", "you", "may"])
        && eat_put_top_of_library_instead_of_gy(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_would_untap_during_controllers_step(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["would", "untap", "during", "its"])
        && ts.eat_phrase(&["controller's", "untap", "step"])
        && ts.eat_comma()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_triggers_an_additional_time(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["that", "ability", "triggers", "an", "additional", "time"])
}

fn eat_causes_triggered_ability_of_perm(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["causes", "a", "triggered", "ability", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["to", "trigger"])
        && ts.eat_comma()
    {
        return Some(flt);
    }
    ts.restore(cp);
    None
}

fn parse_then_if_didnt_transform(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::Effect> {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_phrase(&["then", "if"])
        && (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_phrase(&["didn't", "transform", "this", "way"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_effect_sentence)
        && !body.is_empty()
    {
        return Some(crate::v2::ir::Effect::IfPrevious {
            succeeded: false,
            body,
        });
    }
    ts.restore(cp);
    None
}

fn parse_wave2_if_would_ext(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();

    // `If you would pay life while your library has at least that many cards in it, exile that many cards from the top of your library instead.`
    if ts.eat_phrase(&["you", "would", "pay", "life", "while"])
        && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z.zone == crate::v2::ir::ZoneKind::Library
        && z.owner == crate::v2::ir::ZoneOwner::You
        && eat_has_at_least_that_many_cards(ts)
        && eat_exile_that_many_from_top_instead(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::PlayerRule {
            player: PlayerRef::You,
            rule: PlayerReplacementKind::PayLifeExileTopInstead,
        });
    }
    ts.restore(cp);

    // `If an opponent would search a library, that player searches the top <N> cards of that library instead.`
    if matches!(
        try_parse(ts, crate::v2::filter::parse_player_ref),
        Ok(PlayerRef::AnyOpponent)
    ) && ts.eat_phrase(&["would", "search", "a", "library"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::ThatPlayer)
        )
        && ts.eat_phrase(&["searches", "the", "top"])
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_phrase(&["cards", "of", "that", "library", "instead"])
        && eat_period_eof(ts)
    {
        return Some(Replacement::PlayerRule {
            player: PlayerRef::AnyOpponent,
            rule: PlayerReplacementKind::SearchTopNInstead(n),
        });
    }
    ts.restore(cp);

    // `If you would draw a card during your draw step, instead you may skip that draw. If you do, <effects>.`
    if ts.eat_phrase(&["you", "would", "draw", "a", "card"])
        && eat_during_your_draw_step_comma(ts)
        && eat_skip_that_draw_if_you_do(ts)
    {
        let rcp = ts.checkpoint();
        if let Some(effs) = parse_cant_be_attacked_except_rider(ts)
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: PlayerReplacementKind::SkipDrawStepWithRider(effs),
            });
        }
        ts.restore(rcp);
        if let Some(effs) = parse_effect_sentences_commit(ts)
            && !effs.is_empty()
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: PlayerReplacementKind::SkipDrawStepWithRider(effs),
            });
        }
    }
    ts.restore(cp);

    // `If your life total would be reduced to 0 or less, instead <effects>[. Then if ~ didn't transform this way, <eff2>].`
    if ts.eat_phrase(&["your", "life", "total", "would", "be", "reduced", "to"])
        && ts.next_number(false) == Some(0)
        && ts.eat_phrase(&["or", "less"])
        && ts.eat_comma()
        && ts.eat_word("instead")
    {
        let start = ts.pos;
        let first_dot = (start..ts.tokens.len())
            .find(|&i| matches!(ts.tokens[i].kind, crate::v2::lexer::TokenKind::Period))
            .unwrap_or(ts.tokens.len());
        let mut head = ts.sub_stream(
            &ts.tokens[start..first_dot],
            crate::v2::ir::ParseStage::Effect,
        );
        if let Ok(mut effs) = parse_effect_sentence(&mut head)
            && !effs.is_empty()
            && head.is_eof()
        {
            ts.commit_substream_eof(first_dot, &head);
            if let Some(second) = parse_then_if_didnt_transform(ts) {
                effs.push(second);
            }
            if eat_period_eof(ts) {
                return Some(Replacement::PlayerRule {
                    player: PlayerRef::You,
                    rule: PlayerReplacementKind::LifeToZeroInstead(effs),
                });
            }
        }
    }
    ts.restore(cp);

    // `If an effect causes you to discard a card, discard it, but you may put it on top of your library instead of into your graveyard.`
    if ts.eat_phrase(&["an", "effect", "causes"])
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::You)
        )
        && ts.eat_phrase(&["to", "discard", "a", "card"])
        && ts.eat_comma()
        && eat_discard_it_but_top_instead(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::PlayerRule {
            player: PlayerRef::You,
            rule: PlayerReplacementKind::DiscardToLibraryTopOptional,
        });
    }
    ts.restore(cp);

    // `If a source would deal <N> or less damage to <target>, prevent that damage.`
    if ts.eat_phrase(&["a", "source", "would", "deal"])
        && let Some(max_damage) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
        && ts.eat_phrase(&["or", "less", "damage", "to"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && ts.eat_comma()
        && ts.eat_phrase(&["prevent", "that", "damage"])
        && eat_period_eof(ts)
    {
        return Some(Replacement::PreventDamageThreshold { max_damage, target });
    }
    ts.restore(cp);

    // `If a spell or ability you control would counter a spell, instead <rider>.`
    if let Ok(src_flt) = try_parse(ts, parse_object_filter)
        && !src_flt.is_empty()
        && ts.eat_phrase(&["would", "counter", "a", "spell"])
        && ts.eat_comma()
        && ts.eat_word("instead")
        && let Ok(rider) = try_parse(ts, parse_effect_sentence)
        && !rider.is_empty()
        && eat_period_eof(ts)
    {
        return Some(Replacement::CounterSpellExileInstead {
            source: src_flt,
            rider,
        });
    }
    ts.restore(cp);

    // `If a permanent with a <kind> counter on it would untap during its controller's untap step, remove all <kind> counters from it instead.`
    if ts.eat_phrase(&["a", "permanent", "with"])
        && ts.eat_any_word(&["a", "an"])
        && let Ok(counter) = try_parse(ts, crate::v2::filter::parse_counter_kind)
        && ts.eat_phrase(&["counter", "on", "it"])
        && eat_would_untap_during_controllers_step(ts)
        && ts.eat_phrase(&["remove", "all"])
        && let Ok(counter2) = try_parse(ts, crate::v2::filter::parse_counter_kind)
        && counter2 == counter
        && ts.eat_phrase(&["counters", "from", "it", "instead"])
        && eat_period_eof(ts)
    {
        return Some(Replacement::UntapRemoveCountersInstead { counter });
    }
    ts.restore(cp);

    // `If a player drawing a card causes a triggered ability of <flt> to trigger, that ability triggers an additional time.`
    if ts.eat_phrase(&["a", "player", "drawing", "a", "card"])
        && let Some(filter) = eat_causes_triggered_ability_of_perm(ts)
        && eat_triggers_an_additional_time(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::TriggerOnPlayerDrawAdditional { filter });
    }
    ts.restore(cp);

    // `If <player> gaining life causes a triggered ability of <flt> to trigger, that ability triggers an additional time.`
    if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_phrase(&["gaining", "life"])
        && let Some(filter) = eat_causes_triggered_ability_of_perm(ts)
        && eat_triggers_an_additional_time(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::TriggerOnPlayerGainLifeAdditional { player, filter });
    }
    ts.restore(cp);

    // `If a creature you control would connive, instead <effects>.`
    if let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_phrase(&["would", "connive"])
        && ts.eat_comma()
        && let Ok(instead) = try_parse(ts, parse_instead_clause)
        && !instead.is_empty()
        && eat_period_eof(ts)
    {
        return Some(Replacement::ConniveInstead { filter, instead });
    }
    ts.restore(cp);

    None
}
