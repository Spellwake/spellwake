//! Strictly-typed [`Replacement`] parser for `v2`.

mod if_would;
mod if_would_ext;

use crate::v2::clause::parse_effect_sentence;
use crate::v2::filter::{parse_counter_kind, parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    DamageReplacement, ObjectFilter, PlayerObjectTriggerKind, PlayerRef, PlayerTriggerKind,
    Replacement, ReplacementRuleKind, SubjectRef, TriggerEvent, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::static_ability::cond_ext::{parse_static_condition, parse_static_value_expr};
use crate::v2::value::parse_value_expr;

pub(super) fn wrap_while_cond(
    while_cond: Option<crate::v2::ir::ConditionExpr>,
    inner: Replacement,
) -> Replacement {
    match while_cond {
        Some(condition) => Replacement::ConditionalEnters {
            condition,
            inner: Box::new(inner),
        },
        None => inner,
    }
}

pub(super) fn eat_period_eof(ts: &mut TokenStream<'_>) -> bool {
    let _ = ts.eat_period();
    ts.is_eof()
}

pub(super) fn parse_effect_sentences_commit(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    let mut out = Vec::new();
    while !ts.is_eof() {
        let start = ts.pos;
        let mut end = start;
        while end < ts.tokens.len()
            && !matches!(ts.tokens[end].kind, crate::v2::lexer::TokenKind::Period)
        {
            end += 1;
        }
        if end == start {
            let _ = ts.eat_period();
            continue;
        }
        let mut sub = ts.sub_stream(&ts.tokens[start..end], crate::v2::ir::ParseStage::Effect);
        if let Ok(effs) = parse_effect_sentence(&mut sub)
            && sub.is_eof()
        {
            out.extend(effs);
            ts.commit_substream_eof(end, &sub);
            let _ = ts.eat_period();
        } else {
            // Support `If you can't, <eff>` (`Nefarious Lich`)
            let mut sub2 = ts.sub_stream(&ts.tokens[start..end], crate::v2::ir::ParseStage::Effect);
            if sub2.eat_phrase(&["if", "you", "can't"])
                && sub2.eat_comma()
                && let Ok(effs) = parse_effect_sentence(&mut sub2)
                && !effs.is_empty()
                && sub2.is_eof()
            {
                out.push(crate::v2::ir::Effect::IfPrevious {
                    succeeded: false,
                    body: effs,
                });
                ts.commit_substream_eof(end, &sub2);
                let _ = ts.eat_period();
            } else {
                ts.restore(cp);
                return None;
            }
        }
    }
    if out.is_empty() {
        ts.restore(cp);
        return None;
    }
    Some(out)
}

fn grant_self_as_enters(compiled: crate::v2::ir::CompiledFaceV2) -> Replacement {
    Replacement::AsEnters(vec![crate::v2::ir::Effect::ApplyContinuous {
        effect: Box::new(crate::v2::ir::StaticAbility::GrantAbility {
            subject: SubjectRef::SelfObject,
            ability: Box::new(compiled),
            condition: None,
        }),
        duration: crate::v2::ir::Duration::Permanent,
    }])
}

pub(super) fn wrap_optional(
    optional: bool,
    body: Vec<crate::v2::ir::Effect>,
) -> Vec<crate::v2::ir::Effect> {
    if optional {
        vec![crate::v2::ir::Effect::Optional {
            actor: PlayerRef::You,
            body,
        }]
    } else {
        body
    }
}

/// Parse a strictly-typed [`Replacement`] sentence (`As ~ enters, ...`,
/// `If <event> would ..., <instead> instead`,
/// `The next <flt> you cast this turn enters with ...`).
pub fn parse_replacement(ts: &mut TokenStream<'_>) -> PResult<Replacement> {
    // 0. `As [~ | it] enters [or is turned face up] / is turned face up / transforms into ~ / becomes attached to a creature, <body (one or more sentences)>`
    {
        let cp = ts.checkpoint();
        let matched_as = ts.eat_word("as")
            && (ts.eat_tilde() || ts.eat_word("it"))
            && (ts.eat_any_phrase(&[
                &["enters", "or", "is", "turned", "face", "up"],
                &["is", "turned", "face", "up"],
                &["becomes", "attached", "to", "a", "creature"],
            ]) || ts.eat_word("enters")
                || (ts.eat_phrase(&["transforms", "into"]) && ts.eat_tilde()))
            && ts.eat_comma();
        if matched_as {
            // `As ~ enters, you may have it become a copy of <flt> [until end of turn] [, except ...] [. If/When you do, <effs>]`
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["you", "may", "have", "it", "become", "a", "copy", "of"]) {
                    let _ = ts.eat_word("any");
                    if let Ok(filter) = try_parse(ts, parse_object_filter) {
                        let until_eot = ts.eat_phrase(&["until", "end", "of", "turn"]);
                        let exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                        let mut rider = Vec::new();
                        let rcp = ts.checkpoint();
                        if ts.eat_period()
                            && (ts.eat_phrase(&["if", "you", "do"])
                                || ts.eat_phrase(&["when", "you", "do"]))
                            && ts.eat_comma()
                            && let Some(effs) = parse_effect_sentences_commit(ts)
                            && !effs.is_empty()
                        {
                            rider.extend(effs);
                        } else {
                            ts.restore(rcp);
                        }
                        if eat_period_eof(ts) {
                            if until_eot {
                                let mut body = vec![crate::v2::ir::Effect::MutateObject {
                                    subject: SubjectRef::SelfObject,
                                    mutation: crate::v2::ir::ObjectMutation::BecomeCopy {
                                        source: Box::new(SubjectRef::Group(Box::new(filter))),
                                        exceptions,
                                    },
                                    duration: crate::v2::ir::Duration::UntilEndOfTurn,
                                }];
                                body.extend(rider);
                                return Ok(Replacement::AsEnters(vec![
                                    crate::v2::ir::Effect::Optional {
                                        actor: PlayerRef::You,
                                        body,
                                    },
                                ]));
                            }
                            if !rider.is_empty() {
                                return Ok(Replacement::EnterAsCopyWithRider {
                                    optional: true,
                                    filter,
                                    exceptions,
                                    rider,
                                });
                            }
                            return Ok(Replacement::EnterAsCopy {
                                optional: true,
                                filter,
                                exceptions,
                            });
                        }
                    }
                }
                ts.restore(ccp);
            }
            // `As ~ enters [or is turned face up], it becomes your choice of <P/T ...>, ..., or <P/T ...>`
            {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["it", "becomes", "your", "choice", "of"])
                    && let Some(branches) = parse_as_enters_pt_choices(ts)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::AsEnters(vec![
                        crate::v2::ir::Effect::PromptChoice {
                            chooser: PlayerRef::You,
                            kind: crate::v2::ir::ChoiceKind::ChooseBranch(branches),
                        },
                    ]));
                }
                ts.restore(bcp);
            }
            // `As ~ enters, choose <flt> it could be attached to. If you do, it enters attached to <subj>.`
            {
                let gcp = ts.checkpoint();
                if ts.eat_word("choose")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["it", "could", "be", "attached", "to"])
                    && ts.eat_period()
                    && ts.eat_phrase(&["if", "you", "do"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["it", "enters", "attached", "to"])
                    && let Ok(tgt_subj) = try_parse(ts, parse_subject_ref)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::AsEnters(vec![
                        crate::v2::ir::Effect::PromptChoice {
                            chooser: PlayerRef::You,
                            kind: crate::v2::ir::ChoiceKind::ChooseObject(SubjectRef::Group(
                                Box::new(flt),
                            )),
                        },
                        crate::v2::ir::Effect::IfPrevious {
                            succeeded: true,
                            body: vec![crate::v2::ir::Effect::MutateObject {
                                subject: SubjectRef::SelfObject,
                                mutation: crate::v2::ir::ObjectMutation::AttachTo(Box::new(
                                    tgt_subj,
                                )),
                                duration: crate::v2::ir::Duration::Instant,
                            }],
                        },
                    ]));
                }
                ts.restore(gcp);
            }
            // `As ~ enters or is turned face up, you may choose <flt>. If you do, until ~ is turned face down, it becomes a copy of that creature[, except ...]` (`Vesuvan Shapeshifter`)
            {
                let vcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "may", "choose"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_period()
                    && ts.eat_phrase(&["if", "you", "do"])
                    && ts.eat_comma()
                    && ts.eat_word("until")
                    && (ts.eat_tilde() || ts.eat_word("it"))
                    && ts.eat_phrase(&["is", "turned", "face", "down"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["it", "becomes", "a", "copy", "of", "that", "creature"])
                {
                    let exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                    if eat_period_eof(ts) {
                        return Ok(Replacement::AsEnters(vec![
                            crate::v2::ir::Effect::Optional {
                                actor: PlayerRef::You,
                                body: vec![crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::ChooseObject(
                                        SubjectRef::Group(Box::new(flt)),
                                    ),
                                }],
                            },
                            crate::v2::ir::Effect::IfPrevious {
                                succeeded: true,
                                body: vec![crate::v2::ir::Effect::MutateObject {
                                    subject: SubjectRef::SelfObject,
                                    mutation: crate::v2::ir::ObjectMutation::BecomeCopy {
                                        source: Box::new(SubjectRef::Anaphora(
                                            crate::v2::ir::AnaphoraRef::ThatCreature,
                                        )),
                                        exceptions,
                                    },
                                    duration: crate::v2::ir::Duration::ForAsLongAs(Box::new(
                                        crate::v2::ir::ConditionExpr::Not(Box::new(
                                            crate::v2::ir::ConditionExpr::SubjectState {
                                                subject: Box::new(SubjectRef::SelfObject),
                                                state: crate::v2::ir::ObjectStateKind::FaceDown,
                                            },
                                        )),
                                    )),
                                }],
                            },
                        ]));
                    }
                }
                ts.restore(vcp);
            }
            // `As ~ enters, choose <choice1> [and <choice2>]`
            {
                let ch_cp = ts.checkpoint();
                if let Some(ch_effs) = parse_as_enters_characteristic_choice(ts)
                    && !ch_effs.is_empty()
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::AsEnters(ch_effs));
                }
                ts.restore(ch_cp);
            }
            let mut body = Vec::new();
            let mut s_idx = 0usize;
            while !ts.is_eof() {
                let start = ts.pos;
                let mut end = start;
                while end < ts.tokens.len()
                    && !matches!(ts.tokens[end].kind, crate::v2::lexer::TokenKind::Period)
                {
                    end += 1;
                }
                if end == start {
                    let _ = ts.eat_period();
                    continue;
                }
                let sl = &ts.tokens[start..end];
                let mut sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                if let Ok(effs) = parse_effect_sentence(&mut sub)
                    && sub.is_eof()
                {
                    body.extend(effs);
                    ts.commit_substream_eof(end, &sub);
                    let _ = ts.eat_period();
                    s_idx += 1;
                    continue;
                }
                if s_idx > 0 {
                    // `If you can't, put <subj> <dest> instead of onto the battlefield` (`Frankenstein's Monster`)
                    {
                        let mut cts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                        if cts.eat_phrase(&["if", "you", "can't"])
                            && cts.eat_comma()
                            && cts.eat_word("put")
                            && let Ok(subject) = try_parse(&mut cts, parse_subject_ref)
                            && let Ok((dest, _)) =
                                try_parse(&mut cts, crate::v2::filter::parse_zone_dest)
                            && cts.eat_phrase(&["instead", "of", "onto", "the", "battlefield"])
                            && cts.is_eof()
                        {
                            body.push(crate::v2::ir::Effect::IfPrevious {
                                succeeded: false,
                                body: vec![crate::v2::ir::Effect::ZoneOp {
                                    actor: PlayerRef::You,
                                    op: crate::v2::ir::ZoneOpKind::Move,
                                    subject,
                                    from: Vec::new(),
                                    to: Some(dest),
                                    modifiers: crate::v2::ir::EntryModifiers::default(),
                                    except: None,
                                    count: None,
                                }],
                            });
                            ts.commit_substream_eof(end, &cts);
                            let _ = ts.eat_period();
                            s_idx += 1;
                            continue;
                        }
                    }
                    // `For each <flt>, <subj> enters with (a|an) <k1>, <k2>, or <k3> counter on it`
                    {
                        let mut fts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                        if fts.eat_phrase(&["for", "each"])
                            && let Ok(flt) = try_parse(&mut fts, parse_object_filter)
                            && fts.eat_comma()
                            && let Ok(subject) = try_parse(&mut fts, parse_subject_ref)
                            && fts.eat_phrase(&["enters", "with"])
                            && fts.eat_any_word(&["a", "an"])
                            && let Ok(first_kind) = try_parse(&mut fts, parse_counter_kind)
                        {
                            let mut kinds = vec![first_kind];
                            while fts.eat_comma() || fts.eat_word("or") {
                                let _ = fts.eat_word("or");
                                let _ = fts.eat_any_word(&["a", "an"]);
                                if let Ok(k) = try_parse(&mut fts, parse_counter_kind) {
                                    kinds.push(k);
                                } else {
                                    break;
                                }
                            }
                            if kinds.len() >= 2
                                && fts.eat_any_word(&["counter", "counters"])
                                && fts.eat_phrase(&["on", "it"])
                                && fts.is_eof()
                            {
                                let branches = kinds
                                    .into_iter()
                                    .map(|kind| {
                                        vec![crate::v2::ir::Effect::MutateObject {
                                            subject: subject.clone(),
                                            mutation: crate::v2::ir::ObjectMutation::PutCounters {
                                                kind,
                                                count: ValueExpr::Const(1),
                                            },
                                            duration: crate::v2::ir::Duration::Instant,
                                        }]
                                    })
                                    .collect();
                                body.push(crate::v2::ir::Effect::ForEach {
                                    over: crate::v2::ir::ForEachDomain::Object(Box::new(flt)),
                                    body: vec![crate::v2::ir::Effect::PromptChoice {
                                        chooser: PlayerRef::You,
                                        kind: crate::v2::ir::ChoiceKind::ChooseBranch(branches),
                                    }],
                                });
                                ts.commit_substream_eof(end, &fts);
                                let _ = ts.eat_period();
                                s_idx += 1;
                                continue;
                            }
                        }
                    }
                    // `~'s power becomes <val_p> and its toughness becomes <val_t>`
                    {
                        let mut dts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                        if dts.eat_tilde()
                            && dts.eat_phrase(&["'s", "power", "becomes"])
                            && let Ok(p_val) = try_parse(&mut dts, parse_value_expr)
                            && dts.eat_phrase(&["and", "its", "toughness", "becomes"])
                        {
                            let sac_flt = ObjectFilter {
                                any_types: crate::ast::CardTypeMask::CREATURE,
                                predicates: vec![
                                    crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                                        crate::v2::ir::PriorActionKind::SacrificedThisWay,
                                    ),
                                ],
                                ..Default::default()
                            };
                            let t_val = if dts.eat_phrase(&["their", "total", "toughness"]) {
                                Some(ValueExpr::AggregateStat {
                                    op: crate::v2::ir::AggregateOp::Sum,
                                    stat: crate::ast::StatKind::Toughness,
                                    filter: Box::new(sac_flt),
                                })
                            } else {
                                try_parse(&mut dts, parse_value_expr).ok()
                            };
                            if let Some(toughness) = t_val
                                && dts.is_eof()
                            {
                                body.push(crate::v2::ir::Effect::MutateObject {
                                    subject: SubjectRef::SelfObject,
                                    mutation: crate::v2::ir::ObjectMutation::SetDynamicBasePT {
                                        power: p_val,
                                        toughness,
                                        add_types: crate::ast::CardTypeMask::EMPTY,
                                        keep_existing_types: true,
                                    },
                                    duration: crate::v2::ir::Duration::Permanent,
                                });
                                ts.commit_substream_eof(end, &dts);
                                let _ = ts.eat_period();
                                s_idx += 1;
                                continue;
                            }
                        }
                    }
                    // `If (the coin | it) comes up (heads | tails), ~ enters as a P/T <types> [with <kws>]` (`Molten Sentry`)
                    {
                        let mut mts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                        if mts.eat_word("if")
                            && (mts.eat_phrase(&["the", "coin", "comes", "up"])
                                || mts.eat_phrase(&["it", "comes", "up"]))
                        {
                            let is_heads = if mts.eat_word("heads") {
                                Some(true)
                            } else if mts.eat_word("tails") {
                                Some(false)
                            } else {
                                None
                            };
                            if let Some(heads) = is_heads
                                && mts.eat_comma()
                                && (mts.eat_tilde() || mts.eat_word("it"))
                                && mts.eat_phrase(&["enters", "as"])
                                && {
                                    let _ = mts.eat_any_word(&["a", "an"]);
                                    true
                                }
                                && let Some((p, t)) = mts.next_base_pt()
                            {
                                let mut subtypes = Vec::new();
                                let mut add_types = crate::ast::CardTypeMask::EMPTY;
                                while let Some(w) = mts.peek_word() {
                                    let low = w.to_ascii_lowercase();
                                    if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                                        mts.next_word();
                                        add_types = add_types.union(ct);
                                    } else if let Some(sub) = mts.vocab.lookup_subtype(&low) {
                                        mts.next_word();
                                        subtypes.push(sub.to_string());
                                    } else {
                                        break;
                                    }
                                }
                                let keywords = if mts.eat_word("with") {
                                    try_parse(&mut mts, crate::v2::filter::parse_keyword_list)
                                        .map(|(k, _)| k)
                                        .unwrap_or_default()
                                } else {
                                    Vec::new()
                                };
                                if mts.is_eof() {
                                    let base = crate::v2::ir::ConditionExpr::Flag(
                                        crate::v2::ir::ConditionFlag::WonCoinFlip,
                                    );
                                    let cond = if heads {
                                        base
                                    } else {
                                        crate::v2::ir::ConditionExpr::Not(Box::new(base))
                                    };
                                    body.push(crate::v2::ir::Effect::BranchCondition {
                                        condition: cond,
                                        then_body: vec![crate::v2::ir::Effect::MutateObject {
                                            subject: SubjectRef::SelfObject,
                                            mutation:
                                                crate::v2::ir::ObjectMutation::BecomeCreatureTypes {
                                                    subtypes,
                                                    add_types,
                                                    keep_existing_types: false,
                                                    base_pt: Some((p, t)),
                                                    keywords,
                                                },
                                            duration: crate::v2::ir::Duration::Permanent,
                                        }],
                                        else_body: Vec::new(),
                                    });
                                    ts.commit_substream_eof(end, &mts);
                                    let _ = ts.eat_period();
                                    s_idx += 1;
                                    continue;
                                }
                            }
                        }
                    }
                    let mut rts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Replacement);
                    if let Ok(rep) = parse_replacement(&mut rts)
                        && rts.is_eof()
                    {
                        body.push(crate::v2::ir::Effect::ApplyReplacement {
                            replacement: Box::new(rep),
                            duration: crate::v2::ir::Duration::Permanent,
                        });
                        ts.commit_substream_eof(end, &rts);
                        let _ = ts.eat_period();
                        s_idx += 1;
                        continue;
                    }
                    let mut sts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Static);
                    if let Ok(st) = crate::v2::static_ability::parse_static_ability(&mut sts)
                        && sts.is_eof()
                    {
                        body.push(crate::v2::ir::Effect::ApplyContinuous {
                            effect: Box::new(st),
                            duration: crate::v2::ir::Duration::Permanent,
                        });
                        ts.commit_substream_eof(end, &sts);
                        let _ = ts.eat_period();
                        s_idx += 1;
                        continue;
                    }
                }
                let mut err_sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                let _ = parse_effect_sentence(&mut err_sub)?;
                err_sub.expect_eof()?;
            }
            if body.is_empty() {
                ts.restore(cp);
                return Err(ts.err("empty `As ~ enters` body"));
            }
            return Ok(Replacement::AsEnters(body));
        }
        ts.restore(cp);
    }

    // 0a0. `As <flt> enters, <effect_sentence>` (`Displaced Dinosaurs`)
    {
        let acp = ts.checkpoint();
        if ts.eat_word("as")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("enters")
            && ts.eat_comma()
            && let Some(instead) = parse_effect_sentences_commit(ts)
            && !instead.is_empty()
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    exclude_from: None,
                    to: Some(crate::v2::ir::ZoneKind::Battlefield),
                    subject: SubjectRef::Group(Box::new(flt)),
                },
                instead,
            });
        }
        ts.restore(acp);
    }

    // 0a1. `[You may] reveal the first card you draw (each turn | on each of your turns) [as you draw it]. Whenever you reveal <flt> this way, <body...>`
    // (`Keranos, God of Storms`, `Primitive Etchings`, `Rowen`, `Inquisitor Eisenhorn`, `God-Eternal Kefnet`)
    {
        let rcp = ts.checkpoint();
        let optional = ts.eat_phrase(&["you", "may"]);
        if ts.eat_phrase(&["reveal", "the", "first", "card", "you", "draw"]) {
            let your_turn_only = if ts.eat_phrase(&["on", "each", "of", "your", "turns"]) {
                Some(true)
            } else if ts.eat_phrase(&["each", "turn"]) {
                Some(false)
            } else {
                None
            };
            if let Some(your_turn_only) = your_turn_only {
                let _ = ts.eat_phrase(&["as", "you", "draw", "it"]);
                if ts.eat_period() {
                    let mut branches: Vec<crate::v2::ir::Effect> = Vec::new();
                    while !ts.is_eof() {
                        if !ts.eat_phrase(&["whenever", "you", "reveal"]) {
                            branches.clear();
                            break;
                        }
                        let Ok(flt) = try_parse(ts, parse_object_filter) else {
                            branches.clear();
                            break;
                        };
                        if !(ts.eat_phrase(&["this", "way"]) && ts.eat_comma()) {
                            branches.clear();
                            break;
                        }
                        let mut branch_body: Vec<crate::v2::ir::Effect> = Vec::new();
                        while !ts.is_eof() && !ts.peek_phrase(&["whenever", "you", "reveal"]) {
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
                            if end == start {
                                let _ = ts.eat_period();
                                continue;
                            }
                            let sl = &ts.tokens[start..end];
                            let mut sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                            if let Ok(effs) = parse_effect_sentence(&mut sub)
                                && !effs.is_empty()
                                && sub.is_eof()
                            {
                                branch_body.extend(effs);
                                ts.commit_substream_eof(end, &sub);
                                let _ = ts.eat_period();
                                continue;
                            }
                            // `copy that card and you may cast the copy` (`God-Eternal Kefnet`)
                            let mut ksub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                            if ksub.eat_phrase(&["copy", "that", "card", "and"])
                                && ksub.eat_phrase(&["you", "may", "cast", "the", "copy"])
                                && ksub.is_eof()
                            {
                                branch_body.push(crate::v2::ir::Effect::CopyObject {
                                    actor: PlayerRef::You,
                                    subject: SubjectRef::Anaphora(
                                        crate::v2::ir::AnaphoraRef::ThatCard,
                                    ),
                                    count: ValueExpr::Const(1),
                                    modifiers: crate::v2::ir::EntryModifiers::default(),
                                    exceptions: Vec::new(),
                                });
                                branch_body.push(crate::v2::ir::Effect::Optional {
                                    actor: PlayerRef::You,
                                    body: vec![crate::v2::ir::Effect::MutatePlayer {
                                        player: PlayerRef::You,
                                        mutation:
                                            crate::v2::ir::PlayerMutation::GrantPlayPermission {
                                                cast_only: true,
                                                subject: Box::new(SubjectRef::Anaphora(
                                                    crate::v2::ir::AnaphoraRef::TheCopy,
                                                )),
                                                free: false,
                                            },
                                        duration: crate::v2::ir::Duration::Instant,
                                    }],
                                });
                                ts.commit_substream_eof(end, &ksub);
                                let _ = ts.eat_period();
                                continue;
                            }
                            // `That copy costs {M} less to cast` (`God-Eternal Kefnet`)
                            let mut csub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Static);
                            if csub.eat_phrase(&["that", "copy", "costs"])
                                && let Some(delta) = csub.eat_mana_cost()
                                && csub.eat_phrase(&["less", "to", "cast"])
                                && csub.is_eof()
                            {
                                branch_body.push(crate::v2::ir::Effect::ApplyContinuous {
                                    effect: Box::new(crate::v2::ir::StaticAbility::CostModifier {
                                        subject: ObjectFilter {
                                            any_spell: true,
                                            ..Default::default()
                                        },
                                        delta,
                                        less: true,
                                        scale: None,
                                        min_mana: None,
                                        condition: None,
                                    }),
                                    duration: crate::v2::ir::Duration::Instant,
                                });
                                ts.commit_substream_eof(end, &csub);
                                let _ = ts.eat_period();
                                continue;
                            }
                            branch_body.clear();
                            break;
                        }
                        if branch_body.is_empty() {
                            branches.clear();
                            break;
                        }
                        branches.push(crate::v2::ir::Effect::BranchCondition {
                            condition: crate::v2::ir::ConditionExpr::PriorActionMatched {
                                action: crate::v2::ir::PriorActionKind::RevealedThisWay,
                                filter: Box::new(flt),
                            },
                            then_body: vec![crate::v2::ir::Effect::ReflexiveTrigger(branch_body)],
                            else_body: Vec::new(),
                        });
                    }
                    if !branches.is_empty() && eat_period_eof(ts) {
                        let mut seq = vec![crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Reveal,
                            subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        }];
                        seq.extend(branches);
                        let inner = Replacement::EventInstead {
                            event: TriggerEvent::NthCardDrawn {
                                player: PlayerRef::You,
                                nth: 1,
                            },
                            instead: wrap_optional(optional, seq),
                        };
                        let cond = your_turn_only.then_some(crate::v2::ir::ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::IsYourTurn,
                        ));
                        return Ok(wrap_while_cond(cond, inner));
                    }
                }
            }
        }
        ts.restore(rcp);
    }

    // 0a. `Double all damage <subj> would deal.`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["double", "all", "damage"]) {
            let _ = ts.eat_word("that");
            if let Ok(src_flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["would", "deal"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::ModifyDamage {
                    source: Some(src_flt),
                    target: None,
                    add: 0,
                    factor: 2,
                });
            }
            ts.restore(dcp);
            if ts.eat_phrase(&["double", "all", "damage"])
                && ts.eat_tilde()
                && ts.eat_phrase(&["would", "deal"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::ModifyDamage {
                    source: None,
                    target: None,
                    add: 0,
                    factor: 2,
                });
            }
        }
        ts.restore(dcp);
    }

    // 0b. `You may have ~ enter [the battlefield] [tapped] as a copy of <flt> [, except ...] [. If/When you do, <effs>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "have"]) && ts.eat_tilde() && ts.eat_word("enter") {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            let enters_tapped = ts.eat_word("tapped");
            if ts.eat_phrase(&["as", "a", "copy", "of"]) {
                let _ = ts.eat_word("any");
                if let Ok(filter) = try_parse(ts, parse_object_filter) {
                    let exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                    let mut rider = Vec::new();
                    if enters_tapped {
                        rider.push(crate::v2::ir::Effect::MutateObject {
                            subject: SubjectRef::SelfObject,
                            mutation: crate::v2::ir::ObjectMutation::Tap,
                            duration: crate::v2::ir::Duration::Instant,
                        });
                    }
                    let rcp = ts.checkpoint();
                    if ts.eat_period()
                        && (ts.eat_phrase(&["if", "you", "do"])
                            || ts.eat_phrase(&["when", "you", "do"]))
                        && ts.eat_comma()
                        && let Some(effs) = parse_effect_sentences_commit(ts)
                        && !effs.is_empty()
                    {
                        rider.extend(effs);
                    } else {
                        ts.restore(rcp);
                    }
                    if eat_period_eof(ts) {
                        if !rider.is_empty() {
                            return Ok(Replacement::EnterAsCopyWithRider {
                                optional: true,
                                filter,
                                exceptions,
                                rider,
                            });
                        }
                        return Ok(Replacement::EnterAsCopy {
                            optional: true,
                            filter,
                            exceptions,
                        });
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 0b2. `You may have ~ enter tapped. If you do, <effs>` (`Mariposa Military Base`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "have"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["enter", "tapped"])
            && ts.eat_period()
            && ts.eat_phrase(&["if", "you", "do"])
            && ts.eat_comma()
            && let Some(effs) = parse_effect_sentences_commit(ts)
            && !effs.is_empty()
            && eat_period_eof(ts)
        {
            let mut body = vec![crate::v2::ir::Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: crate::v2::ir::ObjectMutation::Tap,
                duration: crate::v2::ir::Duration::Instant,
            }];
            body.extend(effs);
            return Ok(Replacement::AsEnters(vec![
                crate::v2::ir::Effect::Optional {
                    actor: PlayerRef::You,
                    body,
                },
            ]));
        }
        ts.restore(cp);
    }

    // 0c. `[All] damage that would ...`
    {
        let cp = ts.checkpoint();
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["damage", "that", "would", "reduce"])
            && let Ok(crate::v2::ir::ValueExpr::PlayerStat {
                player: PlayerRef::You,
                stat: crate::ast::PlayerStatKind::LifeTotal,
            }) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["to", "less", "than"])
            && let Some(floor) = ts.next_number(false)
            && ts.eat_phrase(&["reduces", "it", "to"])
            && ts.next_number(false) == Some(floor)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::Rule(ReplacementRuleKind::LifeFloor(floor)));
        }
        ts.restore(cp);
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "by"])
            && let Ok(src) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["can't", "be", "prevented"])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::DamageRule(
                DamageReplacement::UnpreventableBySource(src),
            ));
        }
        ts.restore(cp);
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(from) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["is", "dealt", "to"])
            && let Ok(to) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::DamageRule(DamageReplacement::RedirectAll {
                from,
                to,
            }));
        }
        ts.restore(cp);
    }

    // 1. `If ... would ...`
    {
        let if_cp = ts.checkpoint();
        if ts.eat_word("if")
            && let Ok(rep) = try_parse(ts, if_would::parse_if_would_replacement)
        {
            return Ok(rep);
        }
        ts.restore(if_cp);
    }

    // 2a0. `The first time <player> would draw a card / create one or more tokens (each turn | during each of your turns), [you may] <instead>`
    {
        let cp = ts.checkpoint();
        let first_time_cond =
            || crate::v2::ir::ConditionExpr::Flag(crate::v2::ir::ConditionFlag::FirstTimeEachTurn);
        if ts.eat_phrase(&["the", "first", "time"])
            && let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_word("would")
        {
            // `The first time you would draw a card each turn except the first card <p> draw during each of your draw steps, <p> draw <N> cards instead.`
            {
                let rcp = ts.checkpoint();
                if ts.eat_phrase(&["draw", "a", "card", "each", "turn"])
                    && ts.eat_word("except")
                    && ts.eat_phrase(&["the", "first", "card"])
                    && try_parse(ts, crate::v2::filter::parse_player_ref).is_ok()
                    && ts.eat_any_word(&["draw", "draws"])
                    && ts.eat_phrase(&["during", "each", "of", "your", "draw", "steps"])
                    && ts.eat_comma()
                    && try_parse(ts, crate::v2::filter::parse_player_ref).is_ok()
                    && ts.eat_any_word(&["draw", "draws"])
                    && let Some(n) = ts.next_number(false)
                    && n >= 2
                    && let Ok(factor) = u8::try_from(n)
                    && ts.eat_phrase(&["cards", "instead"])
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::ConditionalEnters {
                        condition: first_time_cond(),
                        inner: Box::new(Replacement::PlayerRule {
                            player: PlayerRef::You,
                            rule: crate::v2::ir::PlayerReplacementKind::DrawMultiply {
                                factor,
                                except_first_draw_step: true,
                            },
                        }),
                    });
                }
                ts.restore(rcp);
            }
            let ev = if ts.eat_phrase(&["draw", "a", "card"]) {
                Some(TriggerEvent::PlayerAction {
                    player: PlayerRef::You,
                    action: PlayerTriggerKind::CardDrawn,
                })
            } else if ts.eat_phrase(&["create", "one", "or", "more", "tokens"]) {
                Some(TriggerEvent::PlayerObjectEvent {
                    player: PlayerRef::You,
                    kind: PlayerObjectTriggerKind::CreatesTokens,
                    filter: Some(ObjectFilter {
                        token: Some(true),
                        ..Default::default()
                    }),
                })
            } else {
                None
            };
            let turn_cond = if ts.eat_phrase(&["during", "each", "of", "your", "turns"]) {
                Some(crate::v2::ir::ConditionExpr::And(
                    Box::new(first_time_cond()),
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                ))
            } else if ts.eat_phrase(&["each", "turn"]) {
                Some(first_time_cond())
            } else {
                None
            };
            if let Some(event) = ev
                && let Some(cond) = turn_cond
                && ts.eat_comma()
            {
                let optional = ts.eat_phrase(&["you", "may"]);
                let m_cp = ts.checkpoint();
                if ts.eat_word("instead") {
                    if let Some(instead) = parse_effect_sentences_commit(ts) {
                        return Ok(Replacement::ConditionalEnters {
                            condition: cond,
                            inner: Box::new(Replacement::EventInstead {
                                event,
                                instead: wrap_optional(optional, instead),
                            }),
                        });
                    }
                    // `choose <flt> and create that many tokens that are copies of <subj>`
                    let ecp = ts.checkpoint();
                    if ts.eat_word("choose")
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                        && ts.eat_word("and")
                        && ts.eat_phrase(&["create", "that", "many", "tokens"])
                        && ts.eat_phrase(&["that", "are", "copies", "of"])
                        && let Ok(copy_src) = try_parse(ts, parse_subject_ref)
                        && eat_period_eof(ts)
                    {
                        let body = vec![
                            crate::v2::ir::Effect::PromptChoice {
                                chooser: PlayerRef::You,
                                kind: crate::v2::ir::ChoiceKind::ChooseObject(SubjectRef::Group(
                                    Box::new(flt),
                                )),
                            },
                            crate::v2::ir::Effect::CreateToken {
                                controller: PlayerRef::You,
                                count: ValueExpr::PriorActionCount(
                                    crate::v2::ir::PriorActionKind::ThatMany,
                                ),
                                spec: crate::v2::ir::TokenSpec::CopyOf {
                                    source: Box::new(copy_src),
                                    exceptions: Vec::new(),
                                },
                                modifiers: crate::v2::ir::EntryModifiers::default(),
                            },
                        ];
                        return Ok(Replacement::ConditionalEnters {
                            condition: cond,
                            inner: Box::new(Replacement::EventInstead {
                                event,
                                instead: wrap_optional(optional, body),
                            }),
                        });
                    }
                    ts.restore(ecp);
                }
                ts.restore(m_cp);
                if let Ok(instead) = parse_instead_clause(ts)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::ConditionalEnters {
                        condition: cond,
                        inner: Box::new(Replacement::EventInstead {
                            event,
                            instead: wrap_optional(optional, instead),
                        }),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 2a1. `The next <val> damage that would be dealt to <from> this turn is dealt to <to> instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next"])
            && let Ok(amount) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(from) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["is", "dealt", "to"])
                && let Ok(to) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("instead")
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::DamageRule(DamageReplacement::RedirectNext {
                        amount,
                        from,
                        to,
                    }));
                }
            }
        }
        ts.restore(cp);
    }

    // 2a. `The next time ... [this turn], <instead>` (damage redirect/prevent/replace, draw replacement, lose-game replacement)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next", "time"]) {
            // 2a-draw: `The next time you would draw a card this turn, <instead>`
            {
                let dcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "would", "draw", "a", "card"]) {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && let Ok(instead) = parse_instead_clause(ts)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: PlayerTriggerKind::CardDrawn,
                            },
                            instead,
                        });
                    }
                }
                ts.restore(dcp);
            }
            // 2a-lose: `The next time you would lose the game this turn, <instead>`
            {
                let lcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "would", "lose", "the", "game"]) {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && let Ok(instead) = parse_instead_clause(ts)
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
                ts.restore(lcp);
            }
            // 2a-dmg-to: `The next time [combat] damage would be dealt to <tgt> this turn, <instead>`
            {
                let d2cp = ts.checkpoint();
                let combat_only = ts.eat_word("combat");
                if ts.eat_phrase(&["damage", "would", "be", "dealt", "to"])
                    && let Ok(tgt) = try_parse(ts, parse_subject_ref)
                {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && let Ok(instead) = parse_instead_clause(ts)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::DealtDamage {
                                subject: tgt,
                                combat_only,
                            },
                            instead,
                        });
                    }
                }
                ts.restore(d2cp);
            }
            let mut src_flt = ObjectFilter::default();
            let mut parsed_source = false;
            {
                let scp = ts.checkpoint();
                if ts.eat_word("a") || ts.eat_word("an") {
                    if let Some(w) = ts.peek_word()
                        && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
                    {
                        ts.next_word();
                        src_flt.any_colors = src_flt.any_colors.union(c);
                    } else if let Some(w) = ts.peek_word()
                        && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
                    {
                        ts.next_word();
                        src_flt.any_types = src_flt.any_types.union(ct);
                    }
                    if ts.eat_word("source") {
                        parsed_source = true;
                        let _ = ts.eat_phrase(&["of", "your", "choice"]);
                        if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
                            src_flt
                                .predicates
                                .push(crate::v2::ir::FilterPredicate::OfChosenColor);
                        } else if ts.eat_phrase(&["you", "control"]) {
                            src_flt.controller = Some(crate::ast::ControllerRelation::You);
                        }
                    }
                }
                if !parsed_source {
                    ts.restore(scp);
                }
            }
            if !parsed_source && let Ok(f) = try_parse(ts, parse_object_filter) {
                src_flt = f;
                parsed_source = true;
            }
            if parsed_source && ts.eat_phrase(&["would", "deal", "damage"]) {
                let target = if ts.eat_word("to") {
                    opt(ts, parse_subject_ref)
                } else {
                    None
                };
                let _ = ts.eat_phrase(&["this", "turn"]);
                if ts.eat_comma() {
                    // `prevent half that damage, rounded down/up`
                    {
                        let hcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "half", "that", "damage"]) {
                            let rounding = if ts.eat_rounded_modifier() == Some(true) {
                                crate::ast::Rounding::Up
                            } else {
                                crate::ast::Rounding::Down
                            };
                            if eat_period_eof(ts) {
                                return Ok(Replacement::DamageRule(
                                    DamageReplacement::PreventFixed {
                                        source: Some(src_flt),
                                        target,
                                        amount: ValueExpr::Div {
                                            expr: Box::new(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            denom: 2,
                                            rounding,
                                        },
                                    },
                                ));
                            }
                        }
                        ts.restore(hcp);
                    }
                    // `that damage is dealt to <to> instead` (only when unfiltered source & explicit target)
                    if src_flt == ObjectFilter::default()
                        && let Some(from) = target.clone()
                    {
                        let rcp = ts.checkpoint();
                        if ts.eat_any_phrase(&[
                            &["that", "damage", "is", "dealt", "to"],
                            &["that", "source", "deals", "that", "damage", "to"],
                            &["that", "creature", "deals", "that", "damage", "to"],
                            &["it", "deals", "that", "damage", "to"],
                        ]) && let Ok(to) = try_parse(ts, parse_subject_ref)
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::DamageRule(DamageReplacement::RedirectAll {
                                from,
                                to,
                            }));
                        }
                        ts.restore(rcp);
                    }
                    {
                        let pcp = ts.checkpoint();
                        if ts.eat_word("prevent")
                            && let Ok(amount) = try_parse(ts, parse_value_expr)
                            && ts.eat_phrase(&["of", "that", "damage"])
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::DamageRule(DamageReplacement::PreventFixed {
                                source: Some(src_flt),
                                target,
                                amount,
                            }));
                        }
                        ts.restore(pcp);
                    }
                    if let Ok(instead) = parse_instead_clause(ts) {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(Replacement::DamageRule(DamageReplacement::ReplaceNext {
                            source: Some(src_flt),
                            target,
                            instead,
                        }));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 2. `The next <flt> you cast this turn enters with [a number of] [additional] <kind> counters on it equal to <val>`
    if ts.eat_phrase(&["the", "next"]) {
        let flt = parse_object_filter(ts)?;
        if ts.eat_phrase(&["you", "cast", "this", "turn", "enters", "with"])
            || ts.eat_phrase(&["this", "turn", "enters", "with"])
        {
            let _ = ts.eat_phrase(&["a", "number", "of"]);
            let additional = ts.eat_word("additional");
            let kind = parse_counter_kind(ts)?;
            if (ts.eat_word("counters") || ts.eat_word("counter"))
                && ts.eat_phrase(&["on", "it", "equal", "to"])
            {
                let count = parse_value_expr(ts)?;
                let _ = ts.eat_period();
                ts.expect_eof()?;
                return Ok(Replacement::EntersWithCounters {
                    subject: Some(SubjectRef::Group(Box::new(flt))),
                    kind,
                    count,
                    additional,
                });
            }
        }
        return Err(ts.err("unsupported `The next ... enters with ...` replacement"));
    }

    // 3. `~ escapes with ...` / `~ enters tapped [unless <cond>]` / `~ enters with ...`
    if ts.eat_tilde() || ts.eat_word("it") {
        if ts.eat_phrase(&["escapes", "with"]) {
            if let Some(quoted) = ts.next_quoted()
                && let Ok(compiled) = ts.compile_quoted_permanent_ability(quoted)
            {
                let _ = ts.eat_period();
                ts.expect_eof()?;
                return Ok(grant_self_as_enters(compiled));
            }
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["your", "choice", "of"])
                    && ts.eat_any_word(&["a", "an"])
                    && let Ok(kind1) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_word("or")
                    && ts.eat_any_word(&["a", "an"])
                    && let Ok(kind2) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_phrase(&["on", "it"])
                {
                    let _ = ts.eat_period();
                    ts.expect_eof()?;
                    return Ok(Replacement::Rule(
                        ReplacementRuleKind::EntersWithChoiceCounter { kind1, kind2 },
                    ));
                }
                ts.restore(ccp);
            }
            let count = if ts.eat_any_word(&["a", "an"]) {
                ValueExpr::Const(1)
            } else {
                parse_value_expr(ts)?
            };
            let kind = parse_counter_kind(ts)?;
            if ts.eat_any_word(&["counters", "counter"]) && ts.eat_phrase(&["on", "it"]) {
                let _ = ts.eat_word("instead");
                let _ = ts.eat_period();
                let esc =
                    Replacement::Rule(ReplacementRuleKind::EscapesWithCounters { kind, count });
                if ts.is_eof() {
                    return Ok(esc);
                }
                // `. When it enters this way, <effs>` (`Pharika's Spawn`)
                let wcp = ts.checkpoint();
                if ts.eat_phrase(&["when", "it", "enters", "this", "way"])
                    && ts.eat_comma()
                    && let Some(effs) = parse_effect_sentences_commit(ts)
                    && !effs.is_empty()
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::Compound(vec![
                        esc,
                        Replacement::ConditionalEnters {
                            condition: crate::v2::ir::ConditionExpr::EventCheck(
                                crate::v2::ir::EventCheckKind::KeywordCostPaid(
                                    crate::v2::ir::KeywordKind::Escape,
                                ),
                            ),
                            inner: Box::new(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::ReflexiveTrigger(effs),
                            ])),
                        },
                    ]));
                }
                ts.restore(wcp);
                ts.expect_eof()?;
            }
        }
        if ts.eat_phrase(&["enters", "tapped"]) {
            // Support `~ enters tapped [and] with N <kind> counters on it`
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["and", "with"]) || ts.eat_word("with") {
                let count_opt = if ts.eat_word("a") || ts.eat_word("an") {
                    Some(ValueExpr::Const(1))
                } else {
                    try_parse(ts, parse_value_expr).ok()
                };
                if let Some(count) = count_opt
                    && let Ok(kind) = try_parse(ts, parse_counter_kind)
                    && (ts.eat_word("counters") || ts.eat_word("counter"))
                    && ts.eat_phrase(&["on", "it"])
                {
                    let _ = ts.eat_period();
                    ts.expect_eof()?;
                    return Ok(Replacement::Compound(vec![
                        Replacement::EntersTapped { unless: None },
                        Replacement::EntersWithCounters {
                            subject: None,
                            kind,
                            count,
                            additional: false,
                        },
                    ]));
                }
                ts.restore(wcp);
            }
            let unless = if ts.eat_word("unless") {
                Some(parse_static_condition(ts)?)
            } else {
                None
            };
            let _ = ts.eat_period();
            ts.expect_eof()?;
            return Ok(Replacement::EntersTapped { unless });
        }
        if ts.eat_phrase(&["enters", "with"]) {
            // `~ enters with your choice of a/an <k1> counter or a/an <k2> counter on it`
            // `~ enters with your choice of a/an <k1>, <k2>, or <k3> counter on it` (`Denry Klin`)
            // `~ enters with your choice of two different counters on it from among <k1>, <k2>, and <k3>` (`Grimdancer`)
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["your", "choice", "of"]) {
                    // `two different counters on it from among <k1>, <k2>, and <k3>`
                    let gcp = ts.checkpoint();
                    if let Some(n) = ts.next_number(false)
                        && let Ok(n_u8) = u8::try_from(n)
                        && n_u8 >= 2
                        && ts.eat_phrase(&["different", "counters", "on", "it", "from", "among"])
                    {
                        let mut kinds = Vec::new();
                        while let Ok(k) = try_parse(ts, parse_counter_kind) {
                            kinds.push(k);
                            let sep = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_conj = ts.eat_any_word(&["and", "or"]);
                            if !had_comma && !had_conj {
                                ts.restore(sep);
                                break;
                            }
                        }
                        if kinds.len() >= usize::from(n_u8) && eat_period_eof(ts) {
                            let modes = kinds
                                .into_iter()
                                .map(|kind| crate::v2::ir::ModalMode {
                                    body: vec![crate::v2::ir::Effect::MutateObject {
                                        subject: SubjectRef::SelfObject,
                                        mutation: crate::v2::ir::ObjectMutation::PutCounters {
                                            kind,
                                            count: ValueExpr::Const(1),
                                        },
                                        duration: crate::v2::ir::Duration::Instant,
                                    }],
                                })
                                .collect();
                            return Ok(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::Modal {
                                        count: crate::v2::ir::ChoiceCount::Exact(n_u8),
                                        modes,
                                    },
                                },
                            ]));
                        }
                    }
                    ts.restore(gcp);
                    if (ts.eat_word("a") || ts.eat_word("an"))
                        && let Ok(kind1) = try_parse(ts, parse_counter_kind)
                    {
                        let two_cp = ts.checkpoint();
                        if (ts.eat_word("counter") || ts.eat_word("counters"))
                            && ts.eat_word("or")
                            && (ts.eat_word("a") || ts.eat_word("an"))
                            && let Ok(kind2) = try_parse(ts, parse_counter_kind)
                            && (ts.eat_word("counter") || ts.eat_word("counters"))
                            && ts.eat_phrase(&["on", "it"])
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::Rule(
                                ReplacementRuleKind::EntersWithChoiceCounter { kind1, kind2 },
                            ));
                        }
                        ts.restore(two_cp);
                        let mut kinds = vec![kind1];
                        while ts.eat_comma() || ts.eat_word("or") {
                            let _ = ts.eat_word("or");
                            let _ = ts.eat_any_word(&["a", "an"]);
                            if let Ok(k) = try_parse(ts, parse_counter_kind) {
                                kinds.push(k);
                            } else {
                                break;
                            }
                        }
                        if kinds.len() >= 2
                            && ts.eat_any_word(&["counter", "counters"])
                            && ts.eat_phrase(&["on", "it"])
                            && eat_period_eof(ts)
                        {
                            let branches = kinds
                                .into_iter()
                                .map(|kind| {
                                    vec![crate::v2::ir::Effect::MutateObject {
                                        subject: SubjectRef::SelfObject,
                                        mutation: crate::v2::ir::ObjectMutation::PutCounters {
                                            kind,
                                            count: ValueExpr::Const(1),
                                        },
                                        duration: crate::v2::ir::Duration::Instant,
                                    }]
                                })
                                .collect();
                            return Ok(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::ChooseBranch(branches),
                                },
                            ]));
                        }
                    }
                }
                ts.restore(ccp);
            }
            // `~ enters with <kws> and with <count> <kind> counters on it [, where X is ...]`
            let mut leading_kws: Option<Vec<crate::v2::ir::KeywordSpec>> = None;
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
            if let Ok(rep) = parse_enters_with_counters_body(ts, leading_kws) {
                return Ok(rep);
            }
        }
    }

    // 4. `<flt> enter as a copy of <subj>` (`Essence of the Wild`, `Infinite Reflection`)
    {
        let cp = ts.checkpoint();
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["enter", "as", "a", "copy", "of"])
            && let Ok(source) = try_parse(ts, parse_subject_ref)
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    exclude_from: None,
                    to: Some(crate::v2::ir::ZoneKind::Battlefield),
                    subject: SubjectRef::Group(Box::new(flt)),
                },
                instead: vec![crate::v2::ir::Effect::MutateObject {
                    subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                    mutation: crate::v2::ir::ObjectMutation::BecomeCopy {
                        source: Box::new(source),
                        exceptions: Vec::new(),
                    },
                    duration: crate::v2::ir::Duration::Permanent,
                }],
            });
        }
        ts.restore(cp);
    }

    Err(ts.err("expected replacement effect"))
}

pub(super) fn parse_enters_with_counters_body(
    ts: &mut TokenStream<'_>,
    leading_kws: Option<Vec<crate::v2::ir::KeywordSpec>>,
) -> PResult<Replacement> {
    let mut counter_entries: Vec<Replacement> = Vec::new();
    let mut deferred_equal_to = false;
    let mut pre_additional = false;
    loop {
        let mut additional = pre_additional;
        let count_opt = if pre_additional {
            pre_additional = false;
            if ts.eat_any_word(&["a", "an"]) {
                Some(ValueExpr::Const(1))
            } else if let Ok(v) = try_parse(ts, parse_value_expr) {
                Some(v)
            } else {
                Some(ValueExpr::Const(1))
            }
        } else if ts.eat_phrase(&["a", "number", "of"]) {
            deferred_equal_to = true;
            None
        } else if ts.eat_phrase(&["an", "additional"]) {
            additional = true;
            Some(ValueExpr::Const(1))
        } else if ts.eat_word("a") || ts.eat_word("an") {
            Some(ValueExpr::Const(1))
        } else {
            Some(parse_value_expr(ts)?)
        };
        if ts.eat_word("additional") {
            additional = true;
        }
        let kind = parse_counter_kind(ts)?;
        if !(ts.eat_word("counters") || ts.eat_word("counter")) {
            return Err(ts.err("expected `counter` or `counters`"));
        }
        let had_on_it = ts.eat_phrase(&["on", "it"]);
        let mut count = if let Some(c) = count_opt {
            if let Some(scale) = parse_enters_scale_expr(ts) {
                if c == ValueExpr::Const(1) {
                    scale
                } else {
                    ValueExpr::Mul(Box::new(c), Box::new(scale))
                }
            } else {
                c
            }
        } else if deferred_equal_to && ts.eat_phrase(&["equal", "to"]) {
            parse_static_value_expr(ts)?
        } else {
            return Err(
                ts.err("expected `equal to <val>` after `a number of <kind> counters on it`")
            );
        };
        {
            let wcp = ts.checkpoint();
            if ts.eat_comma() && ts.eat_phrase(&["where", "x", "is"]) {
                count = parse_static_value_expr(ts)?;
            } else {
                ts.restore(wcp);
            }
        }
        counter_entries.push(Replacement::EntersWithCounters {
            subject: None,
            kind,
            count,
            additional,
        });
        // Multi-counter list: `, a <kind> counter`, `and a <kind> counter`, `plus an additional <kind> counter on it`
        let next_cp = ts.checkpoint();
        if !had_on_it && (ts.eat_comma() || ts.eat_word("and")) {
            let _ = ts.eat_word("and");
            continue;
        }
        if had_on_it {
            let was_plus_add = ts.eat_phrase(&["plus", "an", "additional"]);
            if (was_plus_add || ts.eat_word("and"))
                && !ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("with"))
            {
                let probe_cp = ts.checkpoint();
                if ts.peek_word().is_some_and(|w| {
                    let l = w.to_ascii_lowercase();
                    l == "a"
                        || l == "an"
                        || l == "+1/+1"
                        || crate::vocab::parse_number_word(&l).is_some()
                }) || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(
                        crate::v2::lexer::TokenKind::Number(_)
                            | crate::v2::lexer::TokenKind::PtMod(_, _)
                    )
                ) {
                    pre_additional = was_plus_add;
                    continue;
                }
                ts.restore(probe_cp);
            }
        }
        ts.restore(next_cp);
        if !had_on_it {
            return Err(ts.err("expected `on it` after counters"));
        }
        break;
    }
    if let Some(kws) = leading_kws {
        counter_entries.push(Replacement::Rule(ReplacementRuleKind::EntersWithKeywords(
            kws,
        )));
    }
    let kwcp = ts.checkpoint();
    if ts.eat_phrase(&["and", "with"]) {
        if let Some(quoted) = ts.next_quoted() {
            if let Ok(compiled) = ts.compile_quoted_permanent_ability(quoted) {
                counter_entries.push(grant_self_as_enters(compiled));
            } else {
                ts.restore(kwcp);
            }
        } else if let Ok((kws, _)) = try_parse(ts, crate::v2::keywords::parse_keyword_list) {
            counter_entries.push(Replacement::Rule(ReplacementRuleKind::EntersWithKeywords(
                kws,
            )));
        } else {
            ts.restore(kwcp);
        }
    }
    let cond = if ts.eat_word("if") {
        Some(parse_static_condition(ts)?)
    } else if ts.eat_word("unless") {
        Some(crate::v2::ir::ConditionExpr::Not(Box::new(
            parse_static_condition(ts)?,
        )))
    } else {
        None
    };
    let _ = ts.eat_period();
    ts.expect_eof()?;
    let base = if counter_entries.len() == 1 {
        counter_entries.remove(0)
    } else {
        Replacement::Compound(counter_entries)
    };
    Ok(wrap_while_cond(cond, base))
}

fn parse_enters_scale_expr(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each", "creature", "that", "convoked", "it"]) {
        return Some(ValueExpr::ConvokedCount);
    }
    if ts.eat_phrase(&["for", "each", "counter", "removed", "this", "way"]) {
        return Some(ValueExpr::PriorActionCount(
            crate::v2::ir::PriorActionKind::CountersRemovedThisWay,
        ));
    }
    if ts.eat_phrase(&["for", "each", "other", "spell", "cast", "this", "turn"]) {
        return Some(ValueExpr::EventCountThisTurn {
            event: crate::v2::ir::TurnEventKind::SpellCast,
            player: None,
            exclude_first: true,
        });
    }
    if ts.eat_phrase(&["for", "each", "mana", "spent", "to", "cast", "it"]) {
        return Some(ValueExpr::ManaPaidThisWay);
    }
    if ts.eat_phrase(&["for", "each", "card", "exiled", "this", "way"]) {
        return Some(ValueExpr::PriorActionCount(
            crate::v2::ir::PriorActionKind::ExiledThisWay,
        ));
    }
    ts.restore(cp);
    opt(ts, crate::v2::value::parse_for_each_expr)
}

fn parse_as_enters_pt_choices(ts: &mut TokenStream<'_>) -> Option<Vec<Vec<crate::v2::ir::Effect>>> {
    let mut branches: Vec<Vec<crate::v2::ir::Effect>> = Vec::new();
    loop {
        let _ = ts.eat_word("a") || ts.eat_word("an");
        let (p, t) = ts.next_base_pt()?;
        let mut subtypes = Vec::new();
        let mut add_types = crate::ast::CardTypeMask::EMPTY;
        while let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                ts.next_word();
                add_types = add_types.union(ct);
            } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                ts.next_word();
                subtypes.push(sub.to_string());
            } else {
                break;
            }
        }
        let keywords = if ts.eat_word("with") {
            try_parse(ts, crate::v2::filter::parse_keyword_list)
                .map(|(k, _)| k)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let keep_existing_types = ts.eat_in_addition_to_other_types();
        branches.push(vec![crate::v2::ir::Effect::MutateObject {
            subject: SubjectRef::SelfObject,
            mutation: crate::v2::ir::ObjectMutation::BecomeCreatureTypes {
                subtypes,
                add_types,
                keep_existing_types,
                base_pt: Some((p, t)),
                keywords,
            },
            duration: crate::v2::ir::Duration::Permanent,
        }]);
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if had_comma || had_or {
            continue;
        }
        break;
    }
    if branches.len() >= 2 {
        Some(branches)
    } else {
        None
    }
}

fn parse_as_enters_choice_item(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{CharacteristicKind, ChoiceKind, Effect};
    let mk_char = |kind: CharacteristicKind| Effect::PromptChoice {
        chooser: PlayerRef::You,
        kind: ChoiceKind::ChooseCharacteristic(kind),
    };
    let mk_player = |p: PlayerRef| Effect::PromptChoice {
        chooser: PlayerRef::You,
        kind: ChoiceKind::ChooseObject(SubjectRef::Player(p)),
    };

    if ts.eat_phrase(&["a", "basic", "land", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::BasicLandType)]);
    }
    if ts.eat_phrase(&["a", "land", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::LandType)]);
    }
    {
        let n_cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && n >= 2
            && let Ok(n_u8) = u8::try_from(n)
            && ts.eat_phrase(&["basic", "land", "types"])
        {
            return Some(vec![mk_char(CharacteristicKind::BasicLandTypes(n_u8))]);
        }
        ts.restore(n_cp);
    }
    if ts.eat_phrase(&["two", "colors"]) {
        return Some(vec![
            mk_char(CharacteristicKind::Color),
            mk_char(CharacteristicKind::Color),
        ]);
    }
    if ts.eat_phrase(&["two", "players"]) {
        return Some(vec![
            mk_player(PlayerRef::AnyPlayer),
            mk_player(PlayerRef::AnyPlayer),
        ]);
    }
    if ts.eat_phrase(&["a", "color", "word"]) {
        return Some(vec![mk_char(CharacteristicKind::ColorWord)]);
    }
    if ts.eat_phrase(&["a", "color"]) {
        return Some(vec![mk_char(CharacteristicKind::Color)]);
    }
    if ts.eat_phrase(&["a", "creature", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::CreatureType)]);
    }
    if ts.eat_phrase(&["a", "card", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::CardType)]);
    }
    if ts.eat_phrase(&["a", "nonbasic", "land", "card", "name"]) {
        return Some(vec![mk_char(CharacteristicKind::NonbasicLandCardName)]);
    }
    if ts.eat_phrase(&["a", "nonland", "card", "name"]) {
        return Some(vec![mk_char(CharacteristicKind::NonlandCardName)]);
    }
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "card", "name", "other"])
            && ts.eat_word("than")
            && ts.eat_word("a")
            && ts.eat_phrase(&["basic", "land", "card", "name"])
        {
            return Some(vec![mk_char(CharacteristicKind::NonbasicLandCardName)]);
        }
        ts.restore(bcp);
    }
    if ts.eat_phrase(&["a", "card", "name"]) {
        return Some(vec![mk_char(CharacteristicKind::CardName)]);
    }
    if ts.eat_phrase(&["a", "number"]) {
        return Some(vec![mk_char(CharacteristicKind::Number)]);
    }
    if ts.eat_phrase(&["odd", "or", "even"]) {
        return Some(vec![mk_char(CharacteristicKind::OddOrEven)]);
    }
    if ts.eat_phrase(&["an", "opponent"]) {
        return Some(vec![mk_player(PlayerRef::AnyOpponent)]);
    }
    if ts.eat_phrase(&["a", "player"]) {
        return Some(vec![mk_player(PlayerRef::AnyPlayer)]);
    }
    if let Some(w1) = ts.peek_word()
        && w1.chars().next().is_some_and(|c| c.is_ascii_uppercase())
    {
        let cp = ts.checkpoint();
        ts.next_word();
        if ts.eat_word("or")
            && let Some(w2) = ts.peek_word()
            && w2.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            ts.next_word();
            return Some(vec![mk_char(CharacteristicKind::BinaryMode)]);
        }
        ts.restore(cp);
    }
    None
}

fn parse_as_enters_characteristic_choice(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    let mut also_opponent = false;
    let lead_cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "and", "an", "opponent", "each"]) && ts.eat_word("choose") {
        also_opponent = true;
    } else {
        ts.restore(lead_cp);
        let _ = ts.eat_word("secretly");
        if !ts.eat_word("choose") {
            return None;
        }
    }
    let mut out = parse_as_enters_choice_item(ts)?;
    // Support compound choices such as `choose a color and an opponent` or
    // `choose a color and a creature type`.
    let acp = ts.checkpoint();
    if ts.eat_word("and") {
        if let Some(second) = parse_as_enters_choice_item(ts) {
            out.extend(second);
        } else {
            ts.restore(acp);
            return None;
        }
    }
    if also_opponent {
        let mut opp_effs = Vec::with_capacity(out.len());
        for eff in &out {
            if let crate::v2::ir::Effect::PromptChoice { kind, .. } = eff {
                opp_effs.push(crate::v2::ir::Effect::PromptChoice {
                    chooser: PlayerRef::AnyOpponent,
                    kind: kind.clone(),
                });
            }
        }
        out.extend(opp_effs);
    }
    Some(out)
}

pub(super) fn lookup_predefined_token(low: &str) -> Option<crate::v2::ir::PredefinedToken> {
    use crate::v2::ir::PredefinedToken;
    match low {
        "treasure" => Some(PredefinedToken::Treasure),
        "clue" => Some(PredefinedToken::Clue),
        "food" => Some(PredefinedToken::Food),
        "blood" => Some(PredefinedToken::Blood),
        "map" => Some(PredefinedToken::Map),
        "powerstone" => Some(PredefinedToken::Powerstone),
        "shard" => Some(PredefinedToken::Shard),
        "lander" => Some(PredefinedToken::Lander),
        "junk" => Some(PredefinedToken::Junk),
        "gold" => Some(PredefinedToken::Gold),
        "incubator" => Some(PredefinedToken::Incubator),
        "mutagen" => Some(PredefinedToken::Mutagen),
        _ => None,
    }
}

pub(super) fn parse_instead_clause(
    ts: &mut TokenStream<'_>,
) -> PResult<Vec<crate::v2::ir::Effect>> {
    // Support both leading `instead <effect>` and trailing `<effect> instead`
    if ts.eat_word("instead") {
        let start = ts.pos;
        let mut end = ts.tokens.len();
        if end > start && matches!(ts.tokens[end - 1].kind, crate::v2::lexer::TokenKind::Period) {
            end -= 1;
        }
        let body_slice = &ts.tokens[start..end];
        let mut sub = ts.sub_stream(body_slice, ts.stage);
        let effects = parse_effect_sentence(&mut sub)?;
        sub.expect_eof()?;
        if effects.is_empty() {
            return Err(ts.err("empty replacement `instead` clause"));
        }
        ts.commit_substream_eof(end, &sub);
        return Ok(effects);
    }
    let start = ts.pos;
    let mut end = ts.tokens.len();
    if end > start && matches!(ts.tokens[end - 1].kind, crate::v2::lexer::TokenKind::Period) {
        end -= 1;
    }
    let remaining = &ts.tokens[start..end];
    // Support trailing `instead of putting it/them anywhere else` / `instead of putting it/them into <zone> [as it resolves]`
    let mut instead_idx: Option<usize> = None;
    for i in (0..remaining.len()).rev() {
        if matches!(
            remaining[i].kind,
            crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("instead")
        ) {
            if i + 1 == remaining.len() {
                instead_idx = Some(i);
                break;
            }
            let tail = &remaining[i + 1..];
            let mut tail_ts = ts.sub_stream(tail, ts.stage);
            let ok_tail = (tail_ts.eat_phrase(&["of", "putting", "it", "anywhere", "else"])
                || tail_ts.eat_phrase(&["of", "putting", "them", "anywhere", "else"])
                || ((tail_ts.eat_phrase(&["of", "putting", "it", "into"])
                    || tail_ts.eat_phrase(&["of", "putting", "them", "into"]))
                    && try_parse(&mut tail_ts, crate::v2::filter::parse_zone_ref).is_ok()
                    && {
                        let _ = tail_ts.eat_phrase(&["as", "it", "resolves"]);
                        true
                    }))
                && tail_ts.is_eof();
            if ok_tail {
                instead_idx = Some(i);
                break;
            }
        }
    }
    let Some(idx) = instead_idx else {
        return Err(ts.err("expected trailing `instead` on replacement clause"));
    };
    let body_slice = &remaining[..idx];
    let mut sub = ts.sub_stream(body_slice, ts.stage);
    let effects = parse_effect_sentence(&mut sub)?;
    sub.expect_eof()?;
    if effects.is_empty() {
        return Err(ts.err("empty replacement `instead` clause"));
    }
    ts.commit_substream_eof(start + idx, &sub);
    if !ts.eat_word("instead") {
        return Err(ts.err("expected `instead`"));
    }
    if start + idx + 1 < end {
        let tail_start = ts.pos;
        let mut tail_ts = ts.sub_stream(&ts.tokens[tail_start..end], ts.stage);
        let ok_tail = (tail_ts.eat_phrase(&["of", "putting", "it", "anywhere", "else"])
            || tail_ts.eat_phrase(&["of", "putting", "them", "anywhere", "else"])
            || ((tail_ts.eat_phrase(&["of", "putting", "it", "into"])
                || tail_ts.eat_phrase(&["of", "putting", "them", "into"]))
                && try_parse(&mut tail_ts, crate::v2::filter::parse_zone_ref).is_ok()
                && {
                    let _ = tail_ts.eat_phrase(&["as", "it", "resolves"]);
                    true
                }))
            && tail_ts.is_eof();
        if !ok_tail {
            return Err(ts.err("unexpected trailing tokens after `instead`"));
        }
        ts.commit_substream_eof(end, &tail_ts);
    }
    Ok(effects)
}
