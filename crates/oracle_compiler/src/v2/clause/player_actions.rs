//! Mana addition, damage prevention, and standalone keyword-action verb helpers for `v2` clauses.

use crate::v2::clause::subject_verbs::parse_trailing_duration;
use crate::v2::filter::{parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    Duration, Effect, ForEachDomain, ManaColorDomain, ManaSpec, ObjectKeywordAction,
    ObjectMutation, ObjectStateAction, PlayerActionKind, PlayerMutation, PlayerRef,
    ScaledPlayerAction, SubjectRef, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::value::parse_value_expr;

use super::{
    apply_replacement, exact_count, exile_zone_op, move_zone_op, mutate_obj, mutate_player,
    player_action, prompt_choice, simple_zone_dest, zone_cards_subject,
};

fn eat_any_of_subject_colors(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["of", "any", "of"]) {
        return None;
    }
    let subj = if ts.eat_tilde() && ts.eat_word("'s") {
        Some(SubjectRef::SelfObject)
    } else if ts.eat_word("its") {
        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
    } else if ts.eat_phrase(&["that", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ))
    } else if ts.eat_phrase(&["that", "permanent's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatPermanent,
        ))
    } else if ts.eat_phrase(&["that", "land's"]) {
        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatLand))
    } else if ts.eat_phrase(&["the", "chosen", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ))
    } else if let Ok(s) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("'s")
    {
        Some(s)
    } else {
        None
    };
    if let Some(s) = subj
        && ts.eat_word("colors")
    {
        return Some(s);
    }
    ts.restore(cp);
    None
}

fn try_parse_mana_color_domain(ts: &mut TokenStream<'_>) -> Option<ManaColorDomain> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["in", "your", "commander's", "color", "identity"]) {
        return Some(ManaColorDomain::CommanderColorIdentity);
    }
    if ts.eat_phrase(&["that", "appears", "on", "your", "top"]) {
        return Some(ManaColorDomain::OnPlayerClothing {
            player: PlayerRef::You,
            garment: crate::v2::ir::ClothingKind::Top,
        });
    }
    if ts.eat_phrase(&["that", "a", "land", "an", "opponent", "controls"])
        && (ts.eat_phrase(&["could", "produce"]) || ts.eat_phrase(&["can", "produce"]))
    {
        return Some(ManaColorDomain::OpponentsLandCouldProduce);
    }
    if ts.eat_word("among")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some(ManaColorDomain::Among(Box::new(flt)));
    }
    ts.restore(cp);
    // Try `parse_subject_ref` BEFORE consuming a relative `"that"` so demonstrative
    // anaphora like `"that permanent produced"` / `"that land produced"` stay `Anaphora`
    // rather than losing `"that"` and degenerating to `Group(any_permanent)`.
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && (ts.eat_word("produced") || ts.eat_phrase(&["could", "produce"]))
    {
        return Some(ManaColorDomain::ProducedBySubject {
            subject: Box::new(subj),
            include_colorless: false,
        });
    }
    ts.restore(cp);
    if ts.eat_word("that")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && (ts.eat_word("produced") || ts.eat_phrase(&["could", "produce"]))
    {
        return Some(ManaColorDomain::ProducedBySubject {
            subject: Box::new(subj),
            include_colorless: false,
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["chosen", "as", "you", "drafted", "cards", "named"]) {
        let name = if ts.eat_tilde() {
            Some("~".to_string())
        } else {
            crate::v2::filter::parse_one_proper_card_name(ts)
        };
        if let Some(name) = name {
            return Some(ManaColorDomain::Among(Box::new(
                crate::v2::ir::ObjectFilter {
                    predicates: vec![crate::v2::ir::FilterPredicate::DraftColorsForCardsNamed(
                        name,
                    )],
                    ..Default::default()
                },
            )));
        }
        ts.restore(cp);
    }
    None
}

pub(super) fn eat_subject_possessive_mana_cost(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    let subj = if ts.eat_tilde() && ts.eat_word("'s") {
        Some(SubjectRef::SelfObject)
    } else if ts.eat_word("its") {
        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
    } else if ts.eat_phrase(&["enchanted", "permanent's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::EnchantedPermanent,
        ))
    } else if ts.eat_phrase(&["enchanted", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::EnchantedCreature,
        ))
    } else if ts.eat_phrase(&["equipped", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::EquippedCreature,
        ))
    } else if ts.eat_phrase(&["that", "permanent's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatPermanent,
        ))
    } else if ts.eat_phrase(&["that", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ))
    } else if ts.eat_phrase(&["that", "card's"]) {
        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard))
    } else if ts.eat_phrase(&["that", "spell's"]) {
        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell))
    } else if let Ok(s) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("'s")
    {
        Some(s)
    } else {
        None
    };
    if let Some(s) = subj
        && ts.eat_phrase(&["mana", "cost"])
    {
        return Some(s);
    }
    ts.restore(cp);
    // General possessive noun ending in `'s` before `mana cost` (e.g. `target creature's mana cost`)
    let start_idx = ts.pos;
    for offset in 0..8 {
        let Some(tok) = ts.tokens.get(start_idx + offset) else {
            break;
        };
        if let crate::v2::lexer::TokenKind::Word(w) = tok.kind
            && let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("\u{2019}s"))
            && !stem.is_empty()
            && ts.tokens.get(start_idx + offset + 1).is_some_and(|t1| {
                matches!(t1.kind, crate::v2::lexer::TokenKind::Word(w1) if w1.eq_ignore_ascii_case("mana"))
            })
            && ts.tokens.get(start_idx + offset + 2).is_some_and(|t2| {
                matches!(t2.kind, crate::v2::lexer::TokenKind::Word(w2) if w2.eq_ignore_ascii_case("cost"))
            })
        {
            let mut synthetic: Vec<crate::v2::lexer::Token<'_>> =
                ts.tokens[start_idx..=start_idx + offset].to_vec();
            if let Some(last) = synthetic.last_mut() {
                last.kind = crate::v2::lexer::TokenKind::Word(stem);
            }
            let mut sub_ts = TokenStream::new(ts.source, &synthetic, ts.vocab, ts.stage);
            if let Ok(s) = parse_subject_ref(&mut sub_ts)
                && sub_ts.is_eof()
            {
                for _ in 0..=offset + 2 {
                    ts.next_tok();
                }
                return Some(s);
            }
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_mana_addition(ts: &mut TokenStream<'_>) -> PResult<ManaSpec> {
    let _ = ts.eat_phrase(&["an", "additional"]);
    {
        let mc_cp = ts.checkpoint();
        if ts.eat_phrase(&["mana", "equal", "to"])
            && let Some(subj) = eat_subject_possessive_mana_cost(ts)
        {
            return Ok(ManaSpec::EqualToObjectManaCost(Box::new(subj)));
        }
        ts.restore(mc_cp);
    }
    {
        let tm_cp = ts.checkpoint();
        if ts.eat_phrase(&["twice", "that", "much"])
            && let Some(mc) = ts.eat_mana_cost()
        {
            return Ok(ManaSpec::Scaled {
                base: Box::new(ManaSpec::Exact(mc)),
                scale: ValueExpr::Mul(
                    Box::new(ValueExpr::Const(2)),
                    Box::new(ValueExpr::PriorActionCount(
                        crate::v2::ir::PriorActionKind::ThatMany,
                    )),
                ),
            });
        }
        ts.restore(tm_cp);
        if ts.eat_phrase(&["that", "much"])
            && let Some(mc) = ts.eat_mana_cost()
        {
            return Ok(ManaSpec::Scaled {
                base: Box::new(ManaSpec::Exact(mc)),
                scale: ValueExpr::PriorActionCount(
                    crate::v2::ir::PriorActionKind::DealtDamageThisWay,
                ),
            });
        }
        ts.restore(tm_cp);
    }
    {
        let amt_cp = ts.checkpoint();
        if ts.eat_phrase(&["an", "amount", "of", "mana", "of"]) {
            let chosen = ts.eat_phrase(&["the", "chosen", "color"]);
            let that_c = !chosen && ts.eat_phrase(&["that", "color"]);
            if (chosen || that_c) && ts.eat_phrase(&["equal", "to"]) {
                let amount_opt = if ts.eat_phrase(&["your", "devotion", "to", "that", "color"])
                    || ts.eat_phrase(&["your", "devotion", "to", "the", "chosen", "color"])
                {
                    Some(ValueExpr::DevotionToChosenColor)
                } else {
                    try_parse(ts, parse_value_expr).ok()
                };
                if let Some(amount) = amount_opt {
                    return Ok(if chosen {
                        ManaSpec::ChosenColor(amount)
                    } else {
                        ManaSpec::ThatColor(amount)
                    });
                }
            }
        }
        ts.restore(amt_cp);
    }
    if ts.eat_phrase(&["an", "amount", "of"])
        && let Some(mc) = ts.eat_mana_cost()
        && ts.eat_phrase(&["equal", "to"])
    {
        let scale = parse_value_expr(ts)?;
        return Ok(ManaSpec::Scaled {
            base: Box::new(ManaSpec::Exact(mc)),
            scale,
        });
    }
    if ts.eat_phrase(&[
        "one", "mana", "of", "either", "of", "the", "circled", "colors",
    ]) {
        return Ok(ManaSpec::CircledColors);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["one", "mana", "of"])
            && ts.eat_tilde()
            && ts.eat_word("'s")
            && ts.eat_phrase(&["last", "noted", "type"])
        {
            return Ok(ManaSpec::LastNotedMana {
                include_amount: false,
            });
        }
        ts.restore(lcp);
        if ts.eat_tilde()
            && ts.eat_word("'s")
            && ts.eat_phrase(&["last", "noted", "type", "and", "amount", "of", "mana"])
        {
            return Ok(ManaSpec::LastNotedMana {
                include_amount: true,
            });
        }
        ts.restore(lcp);
    }
    if ts.eat_phrase(&["one", "mana", "of", "the", "chosen", "color"]) {
        return Ok(ManaSpec::ChosenColor(ValueExpr::Const(1)));
    }
    if ts.eat_phrase(&["one", "mana", "of", "that", "color"]) {
        return Ok(ManaSpec::ThatColor(ValueExpr::Const(1)));
    }
    if ts.eat_phrase(&["one", "mana", "of", "any", "of", "the", "exiled"])
        && ts.eat_any_phrase(&[&["card's", "colors"], &["cards'", "colors"]])
    {
        return Ok(ManaSpec::ColorFromDomain {
            amount: ValueExpr::Const(1),
            domain: ManaColorDomain::ExiledWithSelf,
        });
    }
    {
        let prod_cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "mana", "of", "any", "type"]) {
            let after_type_cp = ts.checkpoint();
            if let Ok(subj) = try_parse(ts, parse_subject_ref)
                && (ts.eat_word("produced") || ts.eat_phrase(&["could", "produce"]))
            {
                return Ok(ManaSpec::ColorFromDomain {
                    amount: ValueExpr::Const(1),
                    domain: ManaColorDomain::ProducedBySubject {
                        subject: Box::new(subj),
                        include_colorless: true,
                    },
                });
            }
            ts.restore(after_type_cp);
            if ts.eat_word("that")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && (ts.eat_word("produced") || ts.eat_phrase(&["could", "produce"]))
            {
                return Ok(ManaSpec::ColorFromDomain {
                    amount: ValueExpr::Const(1),
                    domain: ManaColorDomain::ProducedBySubject {
                        subject: Box::new(subj),
                        include_colorless: true,
                    },
                });
            }
        }
        ts.restore(prod_cp);
    }
    if ts.eat_phrase(&["one", "mana", "of", "any", "color"]) {
        if let Some(domain) = try_parse_mana_color_domain(ts) {
            return Ok(ManaSpec::ColorFromDomain {
                amount: ValueExpr::Const(1),
                domain,
            });
        }
        let _ = ts.eat_any_phrase(&[
            &["they", "choose"],
            &["you", "choose"],
            &["of", "their", "choice"],
            &["of", "your", "choice"],
        ]);
        return Ok(ManaSpec::AnyColor {
            amount: ValueExpr::Const(1),
            single_color: true,
        });
    }
    {
        let cp = ts.checkpoint();
        if let Ok(amount) = try_parse(ts, parse_value_expr) {
            if let Some(mc) = ts.eat_mana_cost() {
                let first = ManaSpec::Scaled {
                    base: Box::new(ManaSpec::Exact(mc)),
                    scale: amount,
                };
                let ocp = ts.checkpoint();
                if ts.eat_word("or")
                    && let Ok(amt2) = try_parse(ts, parse_value_expr)
                    && let Some(mc2) = ts.eat_mana_cost()
                {
                    return Ok(ManaSpec::Either(
                        Box::new(first),
                        Box::new(ManaSpec::Scaled {
                            base: Box::new(ManaSpec::Exact(mc2)),
                            scale: amt2,
                        }),
                    ));
                }
                ts.restore(ocp);
                return Ok(first);
            }
            if ts.eat_word("mana") {
                if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
                    return Ok(ManaSpec::ChosenColor(amount));
                }
                if ts.eat_phrase(&["of", "that", "color"]) || ts.eat_phrase(&["of", "that", "type"])
                {
                    return Ok(ManaSpec::ThatColor(amount));
                }
                if ts.eat_phrase(&["of", "any", "of", "the", "exiled"])
                    && ts.eat_any_phrase(&[&["card's", "colors"], &["cards'", "colors"]])
                {
                    return Ok(ManaSpec::ColorFromDomain {
                        amount,
                        domain: ManaColorDomain::ExiledWithSelf,
                    });
                }
                if let Some(subj) = eat_any_of_subject_colors(ts) {
                    return Ok(ManaSpec::ColorFromDomain {
                        amount,
                        domain: ManaColorDomain::ProducedBySubject {
                            subject: Box::new(subj),
                            include_colorless: false,
                        },
                    });
                }
                if ts.eat_phrase(&["of", "any", "one", "color"])
                    || ts.eat_phrase(&["of", "any", "color"])
                {
                    let other_cp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(amount2) = try_parse(ts, parse_value_expr)
                        && ts.eat_phrase(&["mana", "of", "any", "other", "color"])
                    {
                        if amount == ValueExpr::Const(1) && amount2 == ValueExpr::Const(1) {
                            return Ok(ManaSpec::DifferentColors(ValueExpr::Const(2)));
                        }
                        if amount == amount2 {
                            return Ok(ManaSpec::DistinctColorsEach {
                                count_per_color: amount,
                                num_colors: 2,
                            });
                        }
                        ts.restore(cp);
                        return Err(ts.err(
                            "unsupported asymmetric `of any one color and <N> mana of any other color`",
                        ));
                    }
                    ts.restore(other_cp);
                    if let Some(domain) = try_parse_mana_color_domain(ts) {
                        return Ok(ManaSpec::ColorFromDomain { amount, domain });
                    }
                    let _ = ts.eat_any_phrase(&[
                        &["they", "choose"],
                        &["you", "choose"],
                        &["of", "their", "choice"],
                        &["of", "your", "choice"],
                    ]);
                    return Ok(ManaSpec::AnyColor {
                        amount,
                        single_color: true,
                    });
                }
                if ts.eat_phrase(&["in", "any", "combination", "of", "colors"]) {
                    return Ok(ManaSpec::AnyColor {
                        amount,
                        single_color: false,
                    });
                }
                {
                    let ccp = ts.checkpoint();
                    if ts.eat_phrase(&["in", "any", "combination", "of"]) {
                        let subj_opt = if ts.eat_word("its") {
                            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
                        } else if ts.eat_tilde() && ts.eat_word("'s") {
                            Some(SubjectRef::SelfObject)
                        } else if ts.eat_phrase(&["that", "card's"]) {
                            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard))
                        } else if ts.eat_phrase(&["that", "creature's"]) {
                            Some(SubjectRef::Anaphora(
                                crate::v2::ir::AnaphoraRef::ThatCreature,
                            ))
                        } else if ts.eat_phrase(&["that", "permanent's"]) {
                            Some(SubjectRef::Anaphora(
                                crate::v2::ir::AnaphoraRef::ThatPermanent,
                            ))
                        } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                            && ts.eat_word("'s")
                        {
                            Some(s)
                        } else {
                            None
                        };
                        if let Some(subj) = subj_opt
                            && ts.eat_word("colors")
                        {
                            return Ok(ManaSpec::AnyCombinationOfSubjectColors {
                                subject: Box::new(subj),
                                amount,
                            });
                        }
                    }
                    ts.restore(ccp);
                }
                if ts.eat_phrase(&["in", "any", "combination", "of"])
                    && let Some(first_mc) = ts.eat_mana_cost()
                {
                    let mut opts = vec![first_mc];
                    loop {
                        let ocp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_conj =
                            ts.eat_word("and/or") || ts.eat_word("or") || ts.eat_word("and");
                        if (had_comma || had_conj)
                            && let Some(next_mc) = ts.eat_mana_cost()
                        {
                            opts.push(next_mc);
                            continue;
                        }
                        ts.restore(ocp);
                        break;
                    }
                    return Ok(ManaSpec::AnyCombination {
                        amount,
                        choices: opts,
                    });
                }
                if ts.eat_phrase(&["of", "different", "colors"]) {
                    return Ok(ManaSpec::DifferentColors(amount));
                }
            }
        }
        ts.restore(cp);
    }
    if let Some(first) = ts.eat_mana_cost() {
        let mut choices = vec![first];
        let mut saw_or = false;
        let mut saw_and = false;
        loop {
            let cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            let had_and = !had_or && ts.eat_word("and");
            if (had_comma || had_or || had_and)
                && let Some(next_mc) = ts.eat_mana_cost()
            {
                saw_or |= had_or;
                saw_and |= had_and;
                choices.push(next_mc);
                continue;
            }
            ts.restore(cp);
            break;
        }
        let base = if choices.len() == 1 {
            ManaSpec::Exact(choices.remove(0))
        } else if saw_and && !saw_or {
            let mut combined = crate::v2::ir::ManaCost::default();
            for mc in choices {
                combined.symbols.extend(mc.symbols);
            }
            ManaSpec::Exact(combined)
        } else {
            ManaSpec::Choice(choices)
        };
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["or", "one", "mana", "of", "the", "chosen", "color"]) {
            return Ok(ManaSpec::Either(
                Box::new(base),
                Box::new(ManaSpec::ChosenColor(ValueExpr::Const(1))),
            ));
        }
        ts.restore(ocp);
        return Ok(base);
    }
    Err(ts.err("expected mana spec after `add`"))
}

pub(super) fn parse_prevent_damage(ts: &mut TokenStream<'_>) -> PResult<Effect> {
    // `Prevent [up to] <val> of that damage [to <subj>]`
    {
        let ucp = ts.checkpoint();
        let up_to = ts.eat_phrase(&["up", "to"]);
        if let Ok(amount) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["of", "that", "damage"])
        {
            let target = {
                let tcp = ts.checkpoint();
                if ts.eat_word("to") {
                    if let Ok(subj) = try_parse(ts, parse_subject_ref) {
                        Some(subj)
                    } else {
                        ts.restore(tcp);
                        None
                    }
                } else {
                    None
                }
            };
            return Ok(Effect::PreventUpToDamage {
                target,
                amount,
                up_to,
            });
        }
        ts.restore(ucp);
    }
    let (amount, combat_only) = if ts.eat_phrase(&["all", "combat", "damage"]) {
        (None, true)
    } else if ts.eat_phrase(&["all", "damage"]) {
        (None, false)
    } else if ts.eat_phrase(&["the", "next"]) {
        let amt = parse_value_expr(ts)?;
        let combat = ts.eat_word("combat");
        if !ts.eat_word("damage") {
            return Err(ts.err("expected `damage` after `prevent the next <N>`"));
        }
        (Some(amt), combat)
    } else {
        return Err(ts.err("expected `all [combat] damage` or `the next <N> damage`"));
    };

    let _ = ts.eat_phrase(&["that", "would", "be", "dealt"]);
    let mut source = None;
    let mut target = None;
    let mut duration = Duration::UntilEndOfTurn;

    // `Prevent all [combat] damage a source of your choice / <subj> would deal [to <tgt>] this turn` (`Pay No Heed`, `Guard Dogs`, `Resistance Fighter`)
    if ts.eat_phrase(&["a", "source", "of", "your", "choice", "would", "deal"])
        || ts.eat_phrase(&["a", "source", "of", "their", "choice", "would", "deal"])
        || ts.eat_phrase(&[
            "that", "a", "source", "of", "your", "choice", "would", "deal",
        ])
    {
        source = Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatObject));
    } else {
        let scp = ts.checkpoint();
        let _ = ts.eat_word("that");
        if let Ok(src) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["would", "deal"])
        {
            source = Some(src);
        } else {
            ts.restore(scp);
        }
    }

    loop {
        if ts.eat_phrase(&["this", "game"]) {
            duration = Duration::ForTheRestOfTheGame;
            continue;
        }
        if ts.eat_phrase(&["to", "and", "dealt", "by"]) {
            let subj = parse_subject_ref(ts)?;
            target = Some(subj.clone());
            source = Some(subj);
            continue;
        }
        if ts.eat_word("to") {
            let first = parse_subject_ref(ts)?;
            let acp = ts.checkpoint();
            if ts.eat_any_word(&["and", "or"])
                && let Ok(second) = try_parse(ts, parse_subject_ref)
                && is_prevent_target_continuation(ts)
            {
                target = Some(SubjectRef::Compound(vec![first, second]));
            } else {
                ts.restore(acp);
                target = Some(first);
            }
            continue;
        }
        if ts.eat_word("by") {
            if ts.eat_phrase(&["a", "source", "of", "your", "choice"])
                || ts.eat_phrase(&["a", "source", "of", "their", "choice"])
            {
                source = Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatObject));
            } else {
                source = Some(parse_subject_ref(ts)?);
            }
            continue;
        }
        // `except [combat] damage [that would be] dealt by <flt1> [(and|or) <fltN>]*`
        {
            let ecp = ts.checkpoint();
            if ts.eat_word("except") {
                let exc_combat = ts.eat_word("combat");
                if exc_combat == combat_only
                    && ts.eat_word("damage")
                    && (ts.eat_phrase(&["that", "would", "be", "dealt", "by"])
                        || ts.eat_phrase(&["dealt", "by"]))
                    && let Ok(flt1) = try_parse(ts, parse_object_filter)
                {
                    let mut preds = vec![crate::v2::ir::FilterPredicate::Exclude(Box::new(
                        SubjectRef::Group(Box::new(flt1)),
                    ))];
                    loop {
                        let acp = ts.checkpoint();
                        if ts.eat_any_word(&["and", "or"])
                            && let Ok(flt_n) = try_parse(ts, parse_object_filter)
                        {
                            preds.push(crate::v2::ir::FilterPredicate::Exclude(Box::new(
                                SubjectRef::Group(Box::new(flt_n)),
                            )));
                            continue;
                        }
                        ts.restore(acp);
                        break;
                    }
                    source = Some(SubjectRef::All(Box::new(crate::v2::ir::ObjectFilter {
                        any_permanent: true,
                        predicates: preds,
                        ..Default::default()
                    })));
                    continue;
                }
            }
            ts.restore(ecp);
        }
        if let Some(d) = parse_trailing_duration(ts) {
            duration = d;
            continue;
        }
        let dcp = ts.checkpoint();
        if ts.eat_comma() && ts.eat_phrase(&["divided", "as", "you", "choose"]) {
            continue;
        }
        ts.restore(dcp);
        break;
    }

    Ok(Effect::PreventDamage {
        amount,
        combat_only,
        source,
        target,
        duration,
        one_shot: false,
    })
}

fn is_prevent_target_continuation(ts: &TokenStream<'_>) -> bool {
    if ts.is_eof() {
        return true;
    }
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(
            crate::v2::lexer::TokenKind::Period
                | crate::v2::lexer::TokenKind::Comma
                | crate::v2::lexer::TokenKind::Semicolon
        )
    ) {
        return true;
    }
    ts.peek_word().is_some_and(|w| {
        matches!(
            w.to_ascii_lowercase().as_str(),
            "this"
                | "until"
                | "by"
                | "except"
                | "from"
                | "if"
                | "that"
                | "instead"
                | "during"
                | "for"
        )
    })
}

fn wrap_optional_repeat_times(ts: &mut TokenStream<'_>, eff: Effect) -> Effect {
    if ts.eat_word("twice") {
        return Effect::ForEach {
            over: ForEachDomain::Count(ValueExpr::Const(2)),
            body: vec![eff],
        };
    }
    // `a number of times equal to (the difference | <val>)` (`Expand the Sphere`)
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["a", "number", "of", "times", "equal", "to"]) {
            let times = if ts.eat_phrase(&["the", "difference"]) {
                Some(ValueExpr::PriorActionCount(
                    crate::v2::ir::PriorActionKind::DifferenceThisWay,
                ))
            } else {
                try_parse(ts, parse_value_expr).ok()
            };
            if let Some(times) = times {
                return Effect::ForEach {
                    over: ForEachDomain::Count(times),
                    body: vec![eff],
                };
            }
        }
        ts.restore(ncp);
    }
    let cp = ts.checkpoint();
    let times_opt = if let Some(n) = ts.next_number(false) {
        Some(ValueExpr::Const(n))
    } else if ts.eat_word("x") {
        Some(ValueExpr::Var(crate::v2::ir::VarName::X))
    } else {
        try_parse(ts, parse_value_expr).ok()
    };
    if let Some(times) = times_opt
        && ts.eat_word("times")
    {
        return Effect::ForEach {
            over: ForEachDomain::Count(times),
            body: vec![eff],
        };
    }
    ts.restore(cp);
    eff
}

pub(super) fn parse_keyword_action_verb(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> PResult<Effect> {
    const SIMPLE_PLAYER_ACTIONS: &[(&[&str], PlayerActionKind)] = &[
        (
            &["take", "the", "initiative"],
            PlayerActionKind::TakeInitiative,
        ),
        (
            &["takes", "the", "initiative"],
            PlayerActionKind::TakeInitiative,
        ),
        (
            &["open", "an", "attraction"],
            PlayerActionKind::OpenAttraction,
        ),
        (
            &["opens", "an", "attraction"],
            PlayerActionKind::OpenAttraction,
        ),
        (
            &["repeat", "this", "process", "once"],
            PlayerActionKind::RepeatProcessOnce,
        ),
        (
            &["repeats", "this", "process", "once"],
            PlayerActionKind::RepeatProcessOnce,
        ),
        (&["win", "the", "game"], PlayerActionKind::WinGame),
        (&["wins", "the", "game"], PlayerActionKind::WinGame),
        (&["recruit"], PlayerActionKind::Recruit),
        (&["recruits"], PlayerActionKind::Recruit),
        (&["learn"], PlayerActionKind::Learn),
        (&["learns"], PlayerActionKind::Learn),
        (
            &["clash", "with", "an", "opponent"],
            PlayerActionKind::Clash,
        ),
        (
            &["clashes", "with", "an", "opponent"],
            PlayerActionKind::Clash,
        ),
        (
            &["clash", "with", "defending", "player"],
            PlayerActionKind::Clash,
        ),
        (
            &["clashes", "with", "defending", "player"],
            PlayerActionKind::Clash,
        ),
        (&["forage"], PlayerActionKind::Forage),
        (&["forages"], PlayerActionKind::Forage),
        (&["manifest", "dread"], PlayerActionKind::ManifestDread),
        (&["manifests", "dread"], PlayerActionKind::ManifestDread),
        (
            &["manifest", "the", "top", "card", "of", "your", "library"],
            PlayerActionKind::Manifest,
        ),
        (
            &["manifest", "the", "top", "card", "of", "their", "library"],
            PlayerActionKind::Manifest,
        ),
        (
            &["manifests", "the", "top", "card", "of", "your", "library"],
            PlayerActionKind::Manifest,
        ),
        (
            &["manifests", "the", "top", "card", "of", "their", "library"],
            PlayerActionKind::Manifest,
        ),
        (
            &["venture", "into", "the", "dungeon"],
            PlayerActionKind::VentureIntoDungeon,
        ),
        (
            &["ventures", "into", "the", "dungeon"],
            PlayerActionKind::VentureIntoDungeon,
        ),
        (
            &["venture", "into", "undercity"],
            PlayerActionKind::VentureIntoUndercity,
        ),
        (
            &["ventures", "into", "undercity"],
            PlayerActionKind::VentureIntoUndercity,
        ),
        (&["planeswalk"], PlayerActionKind::Planeswalk),
        (&["planeswalks"], PlayerActionKind::Planeswalk),
        (&["chaos", "ensues"], PlayerActionKind::ChaosEnsues),
        (
            &["decide", "whether", "to", "flip", "again"],
            PlayerActionKind::DecideWhetherToFlipAgain,
        ),
        (
            &["decides", "whether", "to", "flip", "again"],
            PlayerActionKind::DecideWhetherToFlipAgain,
        ),
    ];
    // `[simultaneously] planeswalk(s) to <subj> [, except don't planeswalk away from any plane]`
    // (`Norn's Seedcore`, `Spatial Merging`)
    {
        let pcp = ts.checkpoint();
        let simultaneous = ts.eat_word("simultaneously");
        if ts.eat_any_phrase(&[&["planeswalk", "to"], &["planeswalks", "to"]])
            && let Ok(destination) = try_parse(ts, parse_subject_ref)
        {
            let keep_current_planes = {
                let kcp = ts.checkpoint();
                if ts.eat_comma()
                    && ts.eat_any_phrase(&[
                        &[
                            "except",
                            "don't",
                            "planeswalk",
                            "away",
                            "from",
                            "any",
                            "plane",
                        ],
                        &[
                            "except",
                            "do",
                            "not",
                            "planeswalk",
                            "away",
                            "from",
                            "any",
                            "plane",
                        ],
                    ])
                {
                    true
                } else {
                    ts.restore(kcp);
                    false
                }
            };
            return Ok(mutate_player(
                actor,
                PlayerMutation::PlaneswalkTo {
                    destination: Box::new(destination),
                    keep_current_planes,
                    simultaneous,
                },
                Duration::Instant,
            ));
        }
        ts.restore(pcp);
    }
    // `chaos ensues on <subj>` (`The Fertile Lands of Saulvinia`)
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["chaos", "ensues", "on"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            return Ok(mutate_player(
                actor,
                PlayerMutation::TriggerChaosOn {
                    target: Box::new(target),
                },
                Duration::Instant,
            ));
        }
        ts.restore(ccp);
    }
    // Alchemy (`Intensity`): `[perpetually] (increase|decrease|set) <subj>'s intensity (by|to) <val>`
    {
        let icp = ts.checkpoint();
        let _ = ts.eat_word("perpetually");
        let op = if ts.eat_any_word(&["increase", "increases"]) {
            Some(crate::v2::ir::IntensityOp::Increase)
        } else if ts.eat_any_word(&["decrease", "decreases"]) {
            Some(crate::v2::ir::IntensityOp::Decrease)
        } else if ts.eat_any_word(&["set", "sets"]) {
            Some(crate::v2::ir::IntensityOp::Set)
        } else {
            None
        };
        if let Some(op) = op {
            let subj = if ts.eat_tilde() {
                let _ = ts.eat_word("'s");
                Some(SubjectRef::SelfObject)
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else if ts.eat_phrase(&["that", "creature's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatCreature,
                ))
            } else if ts.eat_phrase(&["that", "card's"]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard))
            } else if ts.eat_phrase(&["that", "permanent's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatPermanent,
                ))
            } else if ts.eat_phrase(&["that", "spell's"]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell))
            } else {
                None
            };
            let prep = match op {
                crate::v2::ir::IntensityOp::Set => "to",
                crate::v2::ir::IntensityOp::Increase | crate::v2::ir::IntensityOp::Decrease => "by",
            };
            if let Some(subject) = subj
                && ts.eat_word("intensity")
                && ts.eat_word(prep)
                && let Ok(amount) = try_parse(ts, parse_value_expr)
            {
                return Ok(Effect::AdjustIntensity {
                    subject: Box::new(subject),
                    op,
                    amount,
                });
            }
        }
        ts.restore(icp);
    }
    // CR 702.179: `increase(s) (your|their) speed by <val>` (`Start Your Engines!`)
    {
        let scp = ts.checkpoint();
        if ts.eat_any_word(&["increase", "increases"])
            && ts.eat_any_phrase(&[&["your", "speed", "by"], &["their", "speed", "by"]])
            && let Ok(amount) = try_parse(ts, parse_value_expr)
        {
            return Ok(mutate_player(
                actor,
                PlayerMutation::IncreaseSpeed(amount),
                Duration::Instant,
            ));
        }
        ts.restore(scp);
    }
    // `open(s) <val> attractions` (`Step Right Up`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_any_word(&["open", "opens"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["attractions", "attraction"])
        {
            return Ok(mutate_player(
                actor,
                PlayerMutation::OpenAttractions(count),
                Duration::Instant,
            ));
        }
        ts.restore(ocp);
    }
    // `claim(s) the prize[!]` (`Pick-a-Beeble`)
    if ts.eat_any_phrase(&[&["claim", "the", "prize"], &["claims", "the", "prize"]]) {
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Bang)
        ) {
            ts.next_tok();
        }
        return Ok(player_action(
            actor,
            PlayerActionKind::ClaimAttractionPrize,
            Duration::Instant,
        ));
    }
    // CR 701.26: `abandon(s) <subject> [unless <payer> <cost>]`
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["abandon", "abandons"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            let base = mutate_obj(
                subj,
                ObjectMutation::StateAction(ObjectStateAction::Abandon),
                Duration::Instant,
            );
            let ucp = ts.checkpoint();
            if ts.eat_word("unless") {
                let payer = try_parse(ts, crate::v2::filter::parse_player_ref).unwrap_or(actor);
                if let Ok(cost) = try_parse(ts, crate::v2::cost::parse_cost_atom) {
                    return Ok(Effect::Unless {
                        body: vec![base],
                        payer: Some(payer),
                        cost: Some(cost),
                        condition: None,
                    });
                }
                ts.restore(ucp);
            }
            return Ok(base);
        }
        ts.restore(acp);
    }
    // CR 701.25 / CR 904: `set(s) <val> scheme(s) in motion` / `set(s) that scheme in motion [again]`
    {
        let scp = ts.checkpoint();
        if ts.eat_any_word(&["set", "sets"]) {
            if ts.eat_phrase(&["that", "scheme", "in", "motion"]) {
                let again = ts.eat_word("again");
                return Ok(mutate_player(
                    actor,
                    PlayerMutation::SetSchemesInMotion {
                        count: ValueExpr::Const(1),
                        repeat_subject: Some(Box::new(SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::ThatObject,
                        ))),
                        again,
                    },
                    Duration::Instant,
                ));
            }
            if let Ok(count) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["scheme", "schemes"])
                && ts.eat_phrase(&["in", "motion"])
            {
                return Ok(mutate_player(
                    actor,
                    PlayerMutation::SetSchemesInMotion {
                        count,
                        repeat_subject: None,
                        again: false,
                    },
                    Duration::Instant,
                ));
            }
        }
        ts.restore(scp);
    }
    // `repeat this process <val> [more] time(s)`
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["repeat", "this", "process"],
            &["repeats", "this", "process"],
        ]) && let Ok(val) = try_parse(ts, parse_value_expr)
        {
            let _ = ts.eat_word("more");
            if ts.eat_any_word(&["times", "time"]) {
                return Ok(Effect::ForEach {
                    over: ForEachDomain::Count(val),
                    body: vec![player_action(
                        actor,
                        PlayerActionKind::RepeatProcessOnce,
                        Duration::Instant,
                    )],
                });
            }
        }
        ts.restore(rcp);
    }
    for &(phrase, action) in SIMPLE_PLAYER_ACTIONS {
        if ts.eat_phrase(phrase) {
            return Ok(wrap_optional_repeat_times(
                ts,
                player_action(actor, action, Duration::Instant),
            ));
        }
    }
    if ts.eat_any_phrase(&[
        &[
            "don't", "lose", "this", "mana", "as", "steps", "and", "phases", "end",
        ],
        &[
            "doesn't", "lose", "this", "mana", "as", "steps", "and", "phases", "end",
        ],
        &["don't", "lose", "this", "mana", "as", "steps", "end"],
        &["doesn't", "lose", "this", "mana", "as", "steps", "end"],
    ]) {
        return Ok(player_action(
            actor,
            PlayerActionKind::KeepManaAcrossSteps,
            Duration::UntilEndOfTurn,
        ));
    }
    {
        let kcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["don't", "lose", "unspent"],
            &["doesn't", "lose", "unspent"],
        ]) && let Some(w) = ts.next_word()
            && let Some(color) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            && ts.eat_any_phrase(&[
                &["mana", "as", "steps", "and", "phases", "end"],
                &["mana", "as", "steps", "end"],
            ])
        {
            return Ok(mutate_player(
                actor,
                PlayerMutation::ManaRule(crate::v2::ir::ManaRuleKind::KeepColorAcrossSteps(color)),
                Duration::UntilEndOfTurn,
            ));
        }
        ts.restore(kcp);
    }
    if ts.eat_any_phrase(&[&["end", "the", "turn"], &["ends", "the", "turn"]]) {
        return Ok(mutate_player(
            actor,
            PlayerMutation::SkipNextStep(crate::ast::TurnStepAst::CleanupStep),
            Duration::Instant,
        ));
    }
    if ts.eat_any_phrase(&[&["time", "travel"], &["time", "travels"]]) {
        let eff = mutate_player(
            actor,
            PlayerMutation::Action(crate::v2::ir::PlayerActionKind::TimeTravel),
            Duration::Instant,
        );
        return Ok(wrap_optional_repeat_times(ts, eff));
    }
    if ts.eat_any_word(&["airbend", "airbends"]) {
        let any_number = ts.eat_phrase(&["any", "number", "of"]);
        let subject = parse_subject_ref(ts)?;
        let mut eff = exile_zone_op(
            actor,
            subject,
            Vec::new(),
            false,
            None,
            any_number.then_some(crate::v2::ir::CountSpec {
                count: ValueExpr::Const(0),
                up_to: false,
                any_number: true,
            }),
        );
        if let Effect::ZoneOp { modifiers, .. } = &mut eff {
            modifiers.airbend = true;
        }
        return Ok(eff);
    }
    if ts.eat_any_word(&["cloak", "cloaks"]) {
        let (subject, from, count) = if ts.eat_phrase(&["the", "top", "card", "of"]) {
            let zref = crate::v2::filter::parse_zone_ref(ts)?;
            (
                zone_cards_subject(zref),
                vec![zref],
                Some(exact_count(ValueExpr::Const(1))),
            )
        } else {
            let subj = parse_subject_ref(ts)?;
            let mut f = Vec::new();
            if ts.eat_word("from")
                && let Ok(zr) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            {
                f.push(zr);
            }
            (subj, f, None)
        };
        return Ok(move_zone_op(
            actor,
            subject,
            from,
            simple_zone_dest(
                crate::v2::ir::ZoneKind::Battlefield,
                crate::v2::ir::ZoneOwner::Default,
            ),
            crate::v2::ir::EntryModifiers {
                face_down: true,
                cloak: true,
                ..crate::v2::ir::EntryModifiers::default()
            },
            count,
        ));
    }
    if ts.eat_any_word(&["skip", "skips"]) {
        if ts.eat_phrase(&[
            "each", "instance", "of", "the", "chosen", "step", "or", "phase",
        ]) {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(mutate_player(
                actor,
                PlayerMutation::SkipEachInstanceOfChosenStepOrPhase,
                dur,
            ));
        }
        const SKIP_NEXT_TURN_STEPS: &[(&[&str], crate::ast::TurnStepAst)] = &[
            (
                &["all", "combat", "phases", "of", "their", "next", "turn"],
                crate::ast::TurnStepAst::BeginningOfCombat,
            ),
            (
                &["all", "combat", "phases", "of", "your", "next", "turn"],
                crate::ast::TurnStepAst::BeginningOfCombat,
            ),
            (
                &["the", "untap", "step", "of", "that", "turn"],
                crate::ast::TurnStepAst::UntapStep,
            ),
            (
                &["the", "draw", "step", "of", "that", "turn"],
                crate::ast::TurnStepAst::DrawStep,
            ),
        ];
        for &(phrase, step) in SKIP_NEXT_TURN_STEPS {
            if ts.eat_phrase(phrase) {
                return Ok(mutate_player(
                    actor,
                    PlayerMutation::SkipNextStep(step),
                    Duration::UntilEndOfNextTurn,
                ));
            }
        }
        const SKIP_STEPS: &[(&[&str], crate::ast::TurnStepAst)] = &[
            (&["draw", "step"], crate::ast::TurnStepAst::DrawStep),
            (&["untap", "step"], crate::ast::TurnStepAst::UntapStep),
            (
                &["combat", "phase"],
                crate::ast::TurnStepAst::BeginningOfCombat,
            ),
        ];
        if ts.eat_any_phrase(&[&["your", "next"], &["their", "next"]]) {
            if ts.eat_word("turn") {
                return Ok(player_action(
                    actor,
                    PlayerActionKind::SkipNextTurn,
                    Duration::Instant,
                ));
            }
            if let Ok(cnt) = try_parse(ts, parse_value_expr)
                && ts.eat_word("turns")
            {
                return Ok(Effect::ForEach {
                    over: ForEachDomain::Count(cnt),
                    body: vec![player_action(
                        actor,
                        PlayerActionKind::SkipNextTurn,
                        Duration::Instant,
                    )],
                });
            }
            for &(phrase, step) in SKIP_STEPS {
                if ts.eat_phrase(phrase) {
                    let dur = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
                    return Ok(mutate_player(
                        actor,
                        PlayerMutation::SkipNextStep(step),
                        dur,
                    ));
                }
            }
        }
        if ts.eat_any_word(&["your", "their"]) {
            for &(phrase, step) in SKIP_STEPS {
                if ts.eat_phrase(phrase) {
                    let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok(mutate_player(
                        actor,
                        PlayerMutation::SkipNextStep(step),
                        dur,
                    ));
                }
            }
        }
    }
    if ts.eat_word("monstrosity") {
        let amt = parse_value_expr(ts)?;
        return Ok(mutate_obj(
            SubjectRef::SelfObject,
            ObjectMutation::KeywordAction {
                kind: ObjectKeywordAction::Monstrosity,
                amount: amt,
            },
            Duration::Permanent,
        ));
    }
    if ts.eat_any_word(&["empower", "empowers"])
        && let Some(w) = ts.peek_word()
        && let Some(pw) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
    {
        let planeswalker = pw.to_string();
        ts.next_word();
        let amount = parse_value_expr(ts)?;
        return Ok(mutate_player(
            actor,
            PlayerMutation::Empower {
                planeswalker,
                amount,
            },
            Duration::Instant,
        ));
    }
    if ts.eat_any_word(&["proliferate", "proliferates"]) {
        let _ = ts.eat_word("again");
        return Ok(wrap_optional_repeat_times(
            ts,
            player_action(actor, PlayerActionKind::Proliferate, Duration::Instant),
        ));
    }
    if ts.eat_any_word(&["investigate", "investigates"]) {
        let amt = if ts.eat_word("twice") {
            ValueExpr::Const(2)
        } else if ts.eat_phrase(&["an", "additional", "time"]) {
            ValueExpr::Const(1)
        } else {
            let cp = ts.checkpoint();
            let v = ts
                .next_number(false)
                .map(ValueExpr::Const)
                .or_else(|| {
                    ts.eat_word("x")
                        .then_some(ValueExpr::Var(crate::v2::ir::VarName::X))
                })
                .or_else(|| try_parse(ts, parse_value_expr).ok());
            if let Some(times) = v
                && ts.eat_word("times")
            {
                times
            } else {
                ts.restore(cp);
                ValueExpr::Const(1)
            }
        };
        return Ok(mutate_player(
            actor,
            PlayerMutation::ScaledAction {
                kind: ScaledPlayerAction::Investigate,
                amount: amt,
            },
            Duration::Instant,
        ));
    }
    if ts.eat_any_word(&["populate", "populates"]) {
        return Ok(wrap_optional_repeat_times(
            ts,
            player_action(actor, PlayerActionKind::Populate, Duration::Instant),
        ));
    }
    if ts.eat_any_word(&["behold", "beholds"]) {
        let flt = parse_object_filter(ts)?;
        return Ok(mutate_player(
            actor,
            PlayerMutation::Behold(flt),
            Duration::Instant,
        ));
    }
    if ts.eat_any_word(&["adapt", "adapts"]) {
        let n = ts
            .next_number(false)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| ts.err("expected number after `adapt`"))?;
        return Ok(mutate_obj(
            SubjectRef::SelfObject,
            ObjectMutation::KeywordAction {
                kind: ObjectKeywordAction::Adapt,
                amount: ValueExpr::Const(i32::from(n)),
            },
            Duration::Instant,
        ));
    }
    if ts.eat_any_word(&["amass", "amasses"]) {
        let subtype = if let Some(w) = ts.peek_word()
            && let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
        {
            ts.next_word();
            sub.to_string()
        } else {
            "Army".to_string()
        };
        let amount = parse_value_expr(ts)?;
        return Ok(mutate_player(
            actor,
            PlayerMutation::Amass { subtype, amount },
            Duration::Instant,
        ));
    }
    if ts.eat_phrase(&["the", "ring", "tempts", "you"]) {
        return Ok(player_action(
            PlayerRef::You,
            PlayerActionKind::RingTemptsYou,
            Duration::Instant,
        ));
    }
    // `discover(s) again for the same value` (`Curator of Sun's Creation`)
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["discover", "discovers"])
            && ts.eat_phrase(&["again", "for", "the", "same", "value"])
        {
            return Ok(mutate_player(
                actor,
                PlayerMutation::ScaledAction {
                    kind: ScaledPlayerAction::Discover,
                    amount: ValueExpr::PriorActionCount(crate::v2::ir::PriorActionKind::ThatMany),
                },
                Duration::Instant,
            ));
        }
        ts.restore(dcp);
    }
    const SCALED_ACTIONS: &[(&[&str], ScaledPlayerAction, bool)] = &[
        (&["earthbend"], ScaledPlayerAction::Earthbend, false),
        (&["earthbends"], ScaledPlayerAction::Earthbend, false),
        (&["blight"], ScaledPlayerAction::Blight, false),
        (&["blights"], ScaledPlayerAction::Blight, false),
        (&["incubate"], ScaledPlayerAction::Incubate, true),
        (&["incubates"], ScaledPlayerAction::Incubate, true),
        (&["discover"], ScaledPlayerAction::Discover, true),
        (&["discovers"], ScaledPlayerAction::Discover, true),
        (&["bolster"], ScaledPlayerAction::Bolster, false),
        (&["bolsters"], ScaledPlayerAction::Bolster, false),
        (&["support"], ScaledPlayerAction::Support, false),
        (&["supports"], ScaledPlayerAction::Support, false),
        (&["fateseal"], ScaledPlayerAction::Fateseal, false),
        (&["fateseals"], ScaledPlayerAction::Fateseal, false),
        (
            &["collect", "evidence"],
            ScaledPlayerAction::CollectEvidence,
            false,
        ),
    ];
    for &(phrase, kind, repeat) in SCALED_ACTIONS {
        if ts.eat_phrase(phrase) {
            let amount = parse_value_expr(ts)?;
            let eff = mutate_player(
                actor,
                PlayerMutation::ScaledAction { kind, amount },
                Duration::Instant,
            );
            return Ok(if repeat {
                wrap_optional_repeat_times(ts, eff)
            } else {
                eff
            });
        }
    }
    if ts.eat_any_phrase(&[
        &["end", "the", "combat", "phase"],
        &["ends", "the", "combat", "phase"],
    ]) {
        return Ok(player_action(
            actor,
            PlayerActionKind::EndCombatPhase,
            Duration::Instant,
        ));
    }
    if ts.eat_any_phrase(&[
        &["lock", "or", "unlock", "a", "door", "of"],
        &["locks", "or", "unlocks", "a", "door", "of"],
    ]) {
        let subject = parse_subject_ref(ts)?;
        return Ok(mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::LockOrUnlockDoor),
            Duration::Permanent,
        ));
    }
    if ts.eat_any_phrase(&[
        &["unlock", "a", "door", "of"],
        &["unlocks", "a", "door", "of"],
    ]) {
        let subject = parse_subject_ref(ts)?;
        return Ok(mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::UnlockDoor),
            Duration::Permanent,
        ));
    }
    const OBJECT_STATE_VERBS: &[(&[&str], ObjectStateAction, Duration)] = &[
        (
            &["flip", "flips"],
            ObjectStateAction::Flip,
            Duration::Permanent,
        ),
        (
            &["goad", "goads"],
            ObjectStateAction::Goad,
            Duration::UntilYourNextTurn,
        ),
        (
            &["detain", "detains"],
            ObjectStateAction::Detain,
            Duration::UntilYourNextTurn,
        ),
        (
            &["suspect", "suspects"],
            ObjectStateAction::Suspect,
            Duration::Permanent,
        ),
        (
            &["exert", "exerts"],
            ObjectStateAction::Exert,
            Duration::Instant,
        ),
        (
            &["harness", "harnesses"],
            ObjectStateAction::Harness,
            Duration::Permanent,
        ),
        (
            &["assimilate", "assimilates"],
            ObjectStateAction::Assimilate,
            Duration::Permanent,
        ),
    ];
    for (words, action, dur) in OBJECT_STATE_VERBS {
        if ts.eat_any_word(words) {
            let subject = {
                let ocp = ts.checkpoint();
                if ts.eat_phrase(&["one", "of", "the", "other"])
                    && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                {
                    flt.flags = flt.flags.union(crate::v2::ir::FilterFlags::EXCLUDE_SELF);
                    SubjectRef::Counted {
                        filter: Box::new(flt),
                        count: exact_count(ValueExpr::Const(1)),
                    }
                } else if ts.eat_phrase(&["one", "of", "the"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    SubjectRef::Counted {
                        filter: Box::new(flt),
                        count: exact_count(ValueExpr::Const(1)),
                    }
                } else {
                    ts.restore(ocp);
                    parse_subject_ref(ts)?
                }
            };
            return Ok(mutate_obj(
                subject,
                ObjectMutation::StateAction(*action),
                dur.clone(),
            ));
        }
    }
    Err(ts.err("not a keyword action verb"))
}

/// Parse a damage-redirection replacement sentence (`[All | The next <N>] [combat] damage that would be dealt ... is dealt to <dest> instead`
/// or `Excess damage is dealt to <dest> instead`).
pub(crate) fn parse_damage_redirect_replacement(
    ts: &mut TokenStream<'_>,
) -> PResult<(crate::v2::ir::Replacement, Duration)> {
    let cp = ts.checkpoint();
    // `Excess damage is dealt to <dest> instead` (`Flame Spill`, `Gandalf's Sanction`, `Ram Through`, `Ravenous Tyrannosaurus`)
    if ts.eat_phrase(&["excess", "damage", "is", "dealt", "to"])
        && let Ok(to) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("instead")
    {
        return Ok((
            crate::v2::ir::Replacement::DamageRule(crate::v2::ir::DamageReplacement::RedirectAll {
                from: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatDamage),
                to,
            }),
            Duration::UntilEndOfTurn,
        ));
    }
    ts.restore(cp);

    // `[All | The next <val>] [combat] damage that would be dealt [this turn] [to <from>] [by <src>] [this turn] is dealt to <to> instead`
    // (`Shimian Night Stalker`, `Mirror Strike`, `Gideon's Sacrifice`, `Hazduhr the Abbot`, `Kor Dirge`, `Saving Grace`, `Weathered Bodyguards`)
    let next_amount = if ts.eat_phrase(&["the", "next"]) {
        match try_parse(ts, parse_value_expr) {
            Ok(v) => Some(v),
            Err(_) => {
                ts.restore(cp);
                return Err(ts.err("expected amount after `the next`"));
            }
        }
    } else {
        let _ = ts.eat_word("all");
        None
    };
    let _ = ts.eat_word("combat");
    if ts.eat_phrase(&["damage", "that", "would", "be", "dealt"])
        || ts.eat_phrase(&[
            "damage", "that", "a", "source", "of", "your", "choice", "would", "deal",
        ])
        || ts.eat_phrase(&[
            "damage", "that", "a", "source", "of", "their", "choice", "would", "deal",
        ])
    {
        let mut duration = Duration::Permanent;
        let mut from = SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatDamage);
        loop {
            if let Some(d) = parse_trailing_duration(ts) {
                duration = d;
                continue;
            }
            if ts.eat_word("to") {
                if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
                    // Optional compound `and <subj2>` (`to you and permanents you control`)
                    let acp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(tgt2) = try_parse(ts, parse_subject_ref)
                    {
                        from = SubjectRef::Compound(vec![tgt, tgt2]);
                    } else {
                        ts.restore(acp);
                        from = tgt;
                    }
                    continue;
                }
                break;
            }
            if ts.eat_word("by") {
                if ts.eat_phrase(&["a", "source", "of", "your", "choice"])
                    || ts.eat_phrase(&["a", "source", "of", "their", "choice"])
                    || try_parse(ts, parse_subject_ref).is_ok()
                {
                    continue;
                }
                break;
            }
            break;
        }
        if ts.eat_phrase(&["is", "dealt", "to"])
            && let Ok(to) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("instead")
        {
            let rep = match next_amount {
                Some(amount) => crate::v2::ir::Replacement::DamageRule(
                    crate::v2::ir::DamageReplacement::RedirectNext { amount, from, to },
                ),
                None => crate::v2::ir::Replacement::DamageRule(
                    crate::v2::ir::DamageReplacement::RedirectAll { from, to },
                ),
            };
            return Ok((rep, duration));
        }
    }
    ts.restore(cp);
    Err(ts.err("not a damage redirect sentence"))
}

/// Parse auxiliary top-level effect sentences without bloating `clause/mod.rs`.
pub(crate) fn parse_extra_sentence_effect(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    // 1. Damage redirection
    {
        let rcp = ts.checkpoint();
        if let Ok((replacement, duration)) = try_parse(ts, parse_damage_redirect_replacement) {
            return Ok(vec![apply_replacement(replacement, duration)]);
        }
        ts.restore(rcp);
    }
    // 2. `Its power is equal to <v1> and its toughness is equal to <v2>`
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["its", "power", "is", "equal", "to"])
            && let Ok(power) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["and", "its", "toughness", "is", "equal", "to"])
            && let Ok(toughness) = try_parse(ts, parse_value_expr)
        {
            return Ok(vec![mutate_obj(
                SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                ObjectMutation::SetDynamicBasePT {
                    power,
                    toughness,
                    add_types: crate::ast::CardTypeMask::EMPTY,
                    keep_existing_types: true,
                },
                Duration::Permanent,
            )]);
        }
        ts.restore(pcp);
    }
    // 4. `copy the next <flt> you cast this turn when you cast it`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["copy", "the", "next"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["you", "cast", "this", "turn", "when", "you", "cast", "it"])
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: crate::v2::ir::DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                    events: vec![crate::v2::ir::TriggerEvent::SpellCast {
                        caster: PlayerRef::You,
                        spell: Some(flt),
                        from_outside_hand: false,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body: vec![Effect::CopyObject {
                    actor: PlayerRef::You,
                    subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell),
                    count: ValueExpr::Const(1),
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    exceptions: Vec::new(),
                }],
            }]);
        }
        ts.restore(ccp);
    }
    // 4a. `copy the next <flt> <player> (play|plays|cast|casts)` (`Event: Baxter's Experiments`)
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["copy", "the", "next"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && let Ok(caster) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["play", "plays", "cast", "casts"])
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: crate::v2::ir::DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                    events: vec![crate::v2::ir::TriggerEvent::SpellCast {
                        caster,
                        spell: Some(flt),
                        from_outside_hand: false,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body: vec![Effect::CopyObject {
                    actor: PlayerRef::You,
                    subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell),
                    count: ValueExpr::Const(1),
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    exceptions: Vec::new(),
                }],
            }]);
        }
        ts.restore(ccp);
    }
    // 4b. `After [this | the second main] phase [this turn], there's/there is an additional combat phase [followed by an additional main phase]`
    {
        let acp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["after", "this", "phase"],
            &["after", "the", "second", "main", "phase", "this", "turn"],
            &["after", "the", "second", "main", "phase"],
        ]) && ts.eat_comma()
            && ts.eat_any_phrase(&[
                &["there", "is", "an", "additional", "combat", "phase"],
                &["there's", "an", "additional", "combat", "phase"],
            ])
        {
            let followed_by_main =
                ts.eat_phrase(&["followed", "by", "an", "additional", "main", "phase"]);
            return Ok(vec![mutate_player(
                PlayerRef::You,
                PlayerMutation::AdditionalCombat { followed_by_main },
                Duration::UntilEndOfTurn,
            )]);
        }
        ts.restore(acp);
    }
    // 5. `The next time ...`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next", "time"]) {
            // 5a. `damage would be dealt to <from> this turn, that damage is dealt to <to> instead`
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["damage", "would", "be", "dealt", "to"])
                && let Ok(from) = try_parse(ts, parse_subject_ref)
            {
                let _ = ts.eat_phrase(&["and/or", "you"]);
                if ts.eat_phrase(&["this", "turn"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["that", "damage", "is", "dealt", "to"])
                    && let Ok(to) = try_parse(ts, parse_subject_ref)
                    && ts.eat_word("instead")
                {
                    return Ok(vec![apply_replacement(
                        crate::v2::ir::Replacement::DamageRule(
                            crate::v2::ir::DamageReplacement::RedirectNext {
                                amount: ValueExpr::Const(0),
                                from,
                                to,
                            },
                        ),
                        Duration::UntilEndOfTurn,
                    )]);
                }
            }
            ts.restore(dcp);
            // 5b. `<player> would draw a card this turn, instead <effect>`
            if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
                && ts.eat_phrase(&["would", "draw", "a", "card", "this", "turn"])
                && ts.eat_comma()
                && ts.eat_word("instead")
                && let Ok(instead) = try_parse(ts, super::parse_effect_sentence)
            {
                return Ok(vec![apply_replacement(
                    crate::v2::ir::Replacement::EventInstead {
                        event: crate::v2::ir::TriggerEvent::PlayerAction {
                            player,
                            action: crate::v2::ir::PlayerTriggerKind::CardDrawn,
                        },
                        instead,
                    },
                    Duration::UntilEndOfTurn,
                )]);
            }
            ts.restore(dcp);
            // 5b4. `one or more <flt> enter this turn, each enters with <val> additional <kind> counter(s) on it`
            if ts.eat_phrase(&["one", "or", "more"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["enter", "this", "turn"])
                && ts.eat_comma()
                && ts.eat_phrase(&["each", "enters", "with"])
                && let Ok(count) = try_parse(ts, parse_value_expr)
                && ts.eat_word("additional")
                && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_phrase(&["on", "it"])
            {
                return Ok(vec![apply_replacement(
                    crate::v2::ir::Replacement::EntersWithCounters {
                        subject: Some(SubjectRef::Group(Box::new(flt))),
                        kind,
                        count,
                        additional: true,
                    },
                    Duration::UntilEndOfTurn,
                )]);
            }
            ts.restore(dcp);
            // 5c. `<src | a source of your choice [of the chosen color/type]> would deal [combat] damage [to <tgt> [and/or <tgt2>]] this turn/combat, <instead>`
            let src_opt = if ts.eat_any_phrase(&[
                &["a", "source", "of", "your", "choice"],
                &["a", "source", "of", "their", "choice"],
            ]) {
                if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
                    Some(SubjectRef::Group(Box::new(crate::v2::ir::ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::OfChosenColor],
                        ..Default::default()
                    })))
                } else if ts.eat_any_phrase(&[
                    &["of", "the", "chosen", "creature", "type"],
                    &["of", "the", "chosen", "type"],
                ]) {
                    Some(SubjectRef::Group(Box::new(crate::v2::ir::ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::OfChosenCreatureType],
                        ..Default::default()
                    })))
                } else if ts.eat_phrase(&["with", "art", "by", "the", "chosen", "artist"]) {
                    Some(SubjectRef::Group(Box::new(crate::v2::ir::ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::HasArtBy(
                            crate::v2::ir::ArtistSpec::Chosen,
                        )],
                        ..Default::default()
                    })))
                } else {
                    Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSource))
                }
            } else if let Ok(s) = try_parse(ts, parse_subject_ref) {
                let _ = ts.eat_any_phrase(&[&["of", "your", "choice"], &["of", "their", "choice"]]);
                Some(s)
            } else {
                None
            };
            if let Some(src) = src_opt
                && ts.eat_phrase(&["would", "deal"])
            {
                let combat_only = ts.eat_word("combat");
                if ts.eat_word("damage") {
                    let tgt = if ts.eat_word("to") {
                        let _ = ts.eat_phrase(&["one", "or", "more"]);
                        if let Ok(t1) = try_parse(ts, parse_subject_ref) {
                            let tcp = ts.checkpoint();
                            if ts.eat_any_word(&["and/or", "and"])
                                && let Ok(t2) = try_parse(ts, parse_subject_ref)
                            {
                                Some(SubjectRef::Compound(vec![t1, t2]))
                            } else {
                                ts.restore(tcp);
                                Some(t1)
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
                        && ts.eat_comma()
                    {
                        if ts.eat_phrase(&["prevent", "all", "but"])
                            && let Some(rem) =
                                ts.next_number(false).and_then(|n| u16::try_from(n).ok())
                            && ts.eat_phrase(&["of", "that", "damage"])
                        {
                            return Ok(vec![apply_replacement(
                                crate::v2::ir::Replacement::DamageRule(
                                    crate::v2::ir::DamageReplacement::PreventAllBut {
                                        source: None,
                                        target: tgt,
                                        remaining: rem,
                                    },
                                ),
                                Duration::UntilEndOfTurn,
                            )]);
                        }
                        if ts.eat_phrase(&["prevent", "that", "damage"]) {
                            return Ok(vec![Effect::PreventDamage {
                                amount: None,
                                combat_only,
                                source: Some(src),
                                target: tgt,
                                duration: Duration::UntilEndOfTurn,
                                one_shot: true,
                            }]);
                        }
                        if ts.eat_phrase(&["it", "deals", "double", "that", "damage"]) {
                            if ts.eat_word("to") {
                                let _ = try_parse(ts, parse_subject_ref);
                            }
                            if ts.eat_word("instead") {
                                return Ok(vec![apply_replacement(
                                    crate::v2::ir::Replacement::ModifyDamage {
                                        source: None,
                                        target: tgt,
                                        add: 0,
                                        factor: 2,
                                    },
                                    Duration::UntilEndOfTurn,
                                )]);
                            }
                        }
                        if ts.eat_any_phrase(&[
                            &["it", "deals", "that", "damage", "to"],
                            &["that", "spell", "deals", "that", "damage", "to"],
                            &["that", "creature", "deals", "that", "damage", "to"],
                            &["that", "permanent", "deals", "that", "damage", "to"],
                            &["that", "source", "deals", "that", "damage", "to"],
                            &["that", "damage", "is", "dealt", "to"],
                        ]) {
                            let to_opt = if ts.eat_word("itself") {
                                Some(src.clone())
                            } else if ts.eat_any_phrase(&[
                                &["that", "source's", "controller"],
                                &["its", "controller"],
                            ]) {
                                Some(SubjectRef::Player(PlayerRef::ItsController))
                            } else if ts.eat_any_phrase(&[
                                &["that", "creature's", "controller"],
                                &["that", "permanent's", "controller"],
                            ]) {
                                Some(SubjectRef::Player(PlayerRef::ThatObjectController))
                            } else {
                                try_parse(ts, parse_subject_ref).ok()
                            };
                            if let Some(to) = to_opt
                                && ts.eat_word("instead")
                            {
                                return Ok(vec![apply_replacement(
                                    crate::v2::ir::Replacement::DamageRule(
                                        crate::v2::ir::DamageReplacement::RedirectNext {
                                            amount: ValueExpr::Const(0),
                                            from: tgt.unwrap_or(src),
                                            to,
                                        },
                                    ),
                                    Duration::UntilEndOfTurn,
                                )]);
                            }
                        }
                    }
                }
            }
            ts.restore(dcp);
            // 5d. General `The next time <player/subj> [would] <event> [this turn|this combat], [instead] <effects>`
            if let Some(eff) = try_parse_general_next_time_replacement(ts) {
                return Ok(vec![eff]);
            }
        }
        ts.restore(ncp);
    }
    // 6. `The next <flt> you (play|cast) this turn [of the chosen type] can be (played as though it had flash | cast without paying its mana cost)`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next"]) {
            let flt_opt = if ts.peek_phrase(&["spell", "you", "cast"])
                || ts.peek_phrase(&["spell", "you", "play"])
            {
                ts.eat_word("spell");
                Some(crate::v2::ir::ObjectFilter {
                    any_spell: true,
                    ..Default::default()
                })
            } else {
                try_parse(ts, parse_object_filter).ok()
            };
            if let Some(mut flt) = flt_opt
                && ts.eat_word("you")
                && ts.eat_any_word(&["play", "cast"])
                && ts.eat_phrase(&["this", "turn"])
            {
                if ts.eat_phrase(&["of", "the", "chosen", "type"]) {
                    flt.predicates
                        .push(crate::v2::ir::FilterPredicate::OfChosenCreatureType);
                }
                let mode = if ts.eat_any_phrase(&[
                    &["can", "be", "played", "as", "though", "it", "had", "flash"],
                    &["can", "be", "cast", "as", "though", "it", "had", "flash"],
                ]) {
                    Some(crate::v2::ir::CastPermissionMode::AsThoughFlash { extra_cost: None })
                } else if ts.eat_any_phrase(&[
                    &[
                        "can", "be", "cast", "without", "paying", "its", "mana", "cost",
                    ],
                    &[
                        "can", "be", "played", "without", "paying", "its", "mana", "cost",
                    ],
                ]) {
                    Some(crate::v2::ir::CastPermissionMode::WithoutPaying)
                } else {
                    None
                };
                if let Some(mode) = mode {
                    let inner = crate::v2::ir::StaticAbility::ZoneCastPermission {
                        player: PlayerRef::You,
                        filter: Some(flt.clone()),
                        subject: None,
                        zone: None,
                        mode,
                        condition: None,
                    };
                    return Ok(vec![super::apply_continuous(
                        crate::v2::ir::StaticAbility::NextSpellModifier {
                            filter: flt,
                            effect: Box::new(inner),
                        },
                        Duration::UntilEndOfTurn,
                    )]);
                }
            }
        }
        ts.restore(ncp);
    }
    // 7. `(A player | Another player | An opponent) of your choice [may] <player_verb_frame>` (`Victory Chimes`)
    {
        let pcp = ts.checkpoint();
        let choice_spec = if ts.eat_phrase(&["another", "player", "of", "your", "choice"]) {
            Some((PlayerRef::You, PlayerRef::EachOtherPlayer))
        } else if ts.eat_phrase(&["a", "player", "of", "your", "choice"]) {
            Some((PlayerRef::You, PlayerRef::AnyPlayer))
        } else if ts.eat_phrase(&["a", "player", "of", "their", "choice"]) {
            Some((PlayerRef::ThatPlayer, PlayerRef::AnyPlayer))
        } else if ts.eat_phrase(&["an", "opponent", "of", "your", "choice"]) {
            Some((PlayerRef::You, PlayerRef::AnyOpponent))
        } else {
            None
        };
        if let Some((chooser, domain_player)) = choice_spec {
            let optional = ts.eat_word("may");
            if let Ok((body, ())) = try_parse(ts, |s| {
                super::player_verbs::parse_player_verb_frame(s, PlayerRef::ChosenPlayer)
            }) {
                let mut out = vec![prompt_choice(
                    chooser,
                    crate::v2::ir::ChoiceKind::ChooseObject(SubjectRef::Player(domain_player)),
                )];
                if optional {
                    out.push(Effect::Optional {
                        actor: PlayerRef::ChosenPlayer,
                        body,
                    });
                } else {
                    out.extend(body);
                }
                return Ok(out);
            }
        }
        ts.restore(pcp);
    }
    // 8. `Rather than pay the mana cost of the next <flt> you cast this turn, you may pay <cost>` (`Marshland Bloodcaster`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["rather", "than", "pay", "the", "mana", "cost", "of"])
            && ts.eat_phrase(&["the", "next"])
        {
            let flt_opt = if ts.peek_phrase(&["spell", "you", "cast"]) {
                ts.eat_word("spell");
                Some(crate::v2::ir::ObjectFilter {
                    any_spell: true,
                    controller: Some(crate::ast::ControllerRelation::You),
                    ..Default::default()
                })
            } else {
                try_parse(ts, parse_object_filter).ok().map(|mut f| {
                    if f.controller.is_none() {
                        f.controller = Some(crate::ast::ControllerRelation::You);
                    }
                    f
                })
            };
            if let Some(flt) = flt_opt
                && ts.eat_phrase(&["you", "cast", "this", "turn"])
                && ts.eat_comma()
                && ts.eat_phrase(&["you", "may", "pay"])
            {
                let alt_cost = if ts.eat_phrase(&["life", "equal", "to"]) {
                    if ts.eat_phrase(&["that", "spell's", "mana", "value"]) {
                        Some(crate::v2::ir::Cost::PayLife(ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(
                                crate::v2::ir::AnaphoraRef::ThatSpell,
                            )),
                            stat: crate::ast::StatKind::ManaValue,
                        }))
                    } else {
                        try_parse(ts, parse_value_expr)
                            .ok()
                            .map(crate::v2::ir::Cost::PayLife)
                    }
                } else {
                    try_parse(ts, crate::v2::cost::parse_cost_atom).ok()
                };
                if let Some(cost) = alt_cost {
                    return Ok(vec![super::apply_continuous(
                        crate::v2::ir::StaticAbility::NextSpellModifier {
                            filter: flt,
                            effect: Box::new(crate::v2::ir::StaticAbility::AlternativeCost(vec![
                                cost,
                            ])),
                        },
                        Duration::UntilEndOfTurn,
                    )]);
                }
            }
        }
        ts.restore(rcp);
    }
    // 9. `As you cast <flt> [from <zone>] [this turn], they gain <keywords>` (`Yidris, Maelstrom Wielder`)
    {
        let ycp = ts.checkpoint();
        if ts.eat_phrase(&["as", "you", "cast"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if flt.controller.is_none() {
                flt.controller = Some(crate::ast::ControllerRelation::You);
            }
            if ts.eat_word("from")
                && let Ok(zr) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                && !flt.zones.contains(&zr)
            {
                flt.zones.push(zr);
            }
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            if ts.eat_comma()
                && ts.eat_any_phrase(&[&["they", "gain"], &["it", "gains"]])
                && let Ok((keywords, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
            {
                return Ok(vec![super::apply_continuous(
                    crate::v2::ir::StaticAbility::GrantKeywords {
                        subject: SubjectRef::All(Box::new(flt)),
                        keywords,
                        condition: None,
                    },
                    dur,
                )]);
            }
        }
        ts.restore(ycp);
    }
    // 10. `The next <flt1> [and the next <flt2>] you cast this turn [each] (have|has|gain|gains) <keywords>` (`Smoldering Stagecoach`)
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next"])
            && let Ok(mut flt1) = try_parse(ts, parse_object_filter)
        {
            if flt1.controller.is_none() {
                flt1.controller = Some(crate::ast::ControllerRelation::You);
            }
            let mut flts = vec![flt1];
            loop {
                let acp = ts.checkpoint();
                if ts.eat_phrase(&["and", "the", "next"])
                    && let Ok(mut flt2) = try_parse(ts, parse_object_filter)
                {
                    if flt2.controller.is_none() {
                        flt2.controller = Some(crate::ast::ControllerRelation::You);
                    }
                    flts.push(flt2);
                    continue;
                }
                ts.restore(acp);
                break;
            }
            if ts.eat_phrase(&["you", "cast", "this", "turn"])
                || (flts
                    .last()
                    .is_some_and(|f| f.controller == Some(crate::ast::ControllerRelation::You))
                    && ts.eat_phrase(&["this", "turn"]))
            {
                let _ = ts.eat_word("each");
                if ts.eat_any_word(&["have", "has", "gain", "gains"])
                    && let Ok((keywords, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
                {
                    let mut effs: Vec<Effect> = flts
                        .into_iter()
                        .map(|flt| {
                            let inner = crate::v2::ir::StaticAbility::GrantKeywords {
                                subject: SubjectRef::All(Box::new(flt.clone())),
                                keywords: keywords.clone(),
                                condition: None,
                            };
                            super::apply_continuous(
                                crate::v2::ir::StaticAbility::NextSpellModifier {
                                    filter: flt,
                                    effect: Box::new(inner),
                                },
                                Duration::UntilEndOfTurn,
                            )
                        })
                        .collect();
                    let acp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(extra) = try_parse(ts, super::parse_effect_sentence)
                    {
                        effs.extend(extra);
                    } else {
                        ts.restore(acp);
                    }
                    return Ok(effs);
                }
            }
        }
        ts.restore(scp);
    }
    // 12. `All players reveal (them | those numbers | those choices) simultaneously [and <rest>]` (`Goblin Game`, `Wheel of Misfortune`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["all", "players", "reveal"])
            && ts.eat_any_phrase(&[&["them"], &["those", "numbers"], &["those", "choices"]])
            && ts.eat_word("simultaneously")
        {
            let mut out = vec![player_action(
                PlayerRef::EachPlayer,
                PlayerActionKind::RevealChoicesSimultaneously,
                Duration::Instant,
            )];
            let acp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok((extra, ())) = try_parse(ts, |s| {
                    super::player_verbs::parse_player_verb_frame(s, PlayerRef::EachPlayer)
                })
            {
                out.extend(extra);
            } else {
                ts.restore(acp);
            }
            return Ok(out);
        }
        ts.restore(rcp);
    }
    // 13. `(Those choices | Those numbers | The choices) are revealed [, (and|then) <rest>]` (`Malik`, `Expert-Level Safe`, `Menacing Ogre`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["those", "choices", "are", "revealed"],
            &["those", "numbers", "are", "revealed"],
            &["the", "choices", "are", "revealed"],
        ]) {
            let mut out = vec![player_action(
                PlayerRef::EachPlayer,
                PlayerActionKind::RevealChoicesSimultaneously,
                Duration::Instant,
            )];
            let acp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_word(&["and", "then"])
                && let Ok(extra) = try_parse(ts, super::parse_effect_sentence)
            {
                out.extend(extra);
            } else {
                ts.restore(acp);
            }
            return Ok(out);
        }
        ts.restore(rcp);
    }
    // 14. `This effect can't reduce (their|your) speed below <N>` (`Spikeshell Harrier`)
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["this", "effect", "can't", "reduce"])
            && ts.eat_any_word(&["their", "your"])
            && ts.eat_phrase(&["speed", "below"])
            && let Some(floor) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::CantReduceSpeedBelow(floor),
            )]);
        }
        ts.restore(scp);
    }
    // 15. `This ability triggers only once each turn` (`Tyvar`)
    if ts.eat_phrase(&[
        "this", "ability", "triggers", "only", "once", "each", "turn",
    ]) {
        return Ok(vec![Effect::RestrictionNote(
            crate::v2::ir::EffectRestrictionNote::TriggerOnceEachTurn,
        )]);
    }
    // 16. `(Players | Each player) <same_way_action> [and <same_way_action>]* the same way` (`Balance`, `Restore Balance`, `Magus of the Balance`, `Balancing Act`, `Juxtapose`)
    {
        let sw_cp = ts.checkpoint();
        if (ts.eat_word("players") || ts.eat_phrase(&["each", "player"]))
            && let Some(first) = parse_same_way_action(ts)
        {
            let mut actions = vec![first];
            loop {
                let lcp = ts.checkpoint();
                if ts.eat_word("and")
                    && let Some(next_act) = parse_same_way_action(ts)
                {
                    actions.push(next_act);
                    continue;
                }
                ts.restore(lcp);
                break;
            }
            if ts.eat_phrase(&["the", "same", "way"]) {
                return Ok(vec![mutate_player(
                    PlayerRef::EachPlayer,
                    PlayerMutation::RepeatProcessSameWay { actions },
                    Duration::Instant,
                )]);
            }
        }
        ts.restore(sw_cp);
    }
    // 17. `Each defending player <player_verb_frame>` (`Raging River`)
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["each", "defending", "player"])
            && let Ok((body, ())) = try_parse(ts, |s| {
                super::player_verbs::parse_player_verb_frame(s, PlayerRef::EachDefendingPlayer)
            })
        {
            return Ok(body);
        }
        ts.restore(dcp);
    }
    // 17b. Bare anaphoric `each [may] <player_verb_frame>` (e.g. `If two or more players are tied for fewest, each loses half their life, rounded up.`)
    {
        let ecp = ts.checkpoint();
        if ts.eat_word("each") {
            let optional = ts.eat_word("may");
            if let Ok((body, ())) = try_parse(ts, |s| {
                super::player_verbs::parse_player_verb_frame(s, PlayerRef::ThosePlayers)
            }) && ts.is_eof()
            {
                let effs = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThosePlayers,
                        body,
                    }]
                } else {
                    body
                };
                return Ok(effs);
            }
        }
        ts.restore(ecp);
    }
    // 18. `For each defending player, <effect_sentence>` (`Stand or Fall`)
    {
        let fcp = ts.checkpoint();
        if ts.eat_phrase(&["for", "each", "defending", "player"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, super::parse_effect_sentence)
            && !body.is_empty()
        {
            return Ok(vec![Effect::ForEach {
                over: ForEachDomain::Player(PlayerRef::EachDefendingPlayer),
                body,
            }]);
        }
        ts.restore(fcp);
    }
    // 19. `Only creatures in the chosen piles can block [this turn]` (`Stand or Fall`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&[
            "only",
            "creatures",
            "in",
            "the",
            "chosen",
            "piles",
            "can",
            "block",
        ]) {
            let note = Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::OnlyChosenPilesCanBlockThisTurn,
            );
            let out = match parse_trailing_duration(ts) {
                None | Some(Duration::UntilEndOfTurn) => note,
                Some(duration) => Effect::ScopedDuration {
                    duration,
                    body: vec![note],
                },
            };
            return Ok(vec![out]);
        }
        ts.restore(ocp);
    }
    // 20. `(It's | <subj> is) attacking <target>` (`Midnight Crusader Shuttle`, `Tahngarth`)
    {
        let acp = ts.checkpoint();
        let subj_opt = if ts.eat_phrase(&["it's", "attacking"]) {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
        } else if let Ok(s) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["is", "attacking"])
        {
            Some(s)
        } else {
            None
        };
        if let Some(subj) = subj_opt
            && let Ok(tgt) = try_parse(ts, parse_subject_ref)
        {
            return Ok(vec![mutate_obj(
                subj,
                ObjectMutation::AttackingTarget(Box::new(tgt)),
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(acp);
    }
    // 21. `You and target spell's controller bid life` (`Mages' Contest`)
    if ts.eat_phrase(&[
        "you",
        "and",
        "target",
        "spell's",
        "controller",
        "bid",
        "life",
    ]) {
        let target_spell = SubjectRef::TargetObject {
            filter: Box::new(crate::v2::ir::ObjectFilter {
                any_spell: true,
                ..Default::default()
            }),
            count: crate::v2::ir::TargetCount::Exact(1),
            another: false,
        };
        return Ok(vec![mutate_player(
            PlayerRef::You,
            PlayerMutation::BidLife {
                target: Some(Box::new(target_spell)),
                initial_any_number: false,
            },
            Duration::Instant,
        )]);
    }
    // 22. `The player plays that card if able` (`Word of Command`)
    if ts.eat_phrase(&["the", "player", "plays", "that", "card", "if", "able"]) {
        return Ok(vec![mutate_player(
            PlayerRef::ThatPlayer,
            PlayerMutation::PlaysChosenCardIfAble,
            Duration::Instant,
        )]);
    }
    Err(ts.err("not an auxiliary effect sentence"))
}

fn parse_same_way_action(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::SameWayKind> {
    use crate::v2::ir::SameWayKind;
    if ts.eat_any_phrase(&[&["discard", "cards"], &["discards", "cards"]]) {
        Some(SameWayKind::DiscardCards)
    } else if ts.eat_any_phrase(&[&["sacrifice", "creatures"], &["sacrifices", "creatures"]]) {
        Some(SameWayKind::SacrificeCreatures)
    } else if ts.eat_any_phrase(&[
        &["exchange", "control", "of", "artifacts"],
        &["exchanges", "control", "of", "artifacts"],
    ]) {
        Some(SameWayKind::ExchangeArtifacts)
    } else {
        None
    }
}

fn try_parse_next_time_event(
    event_toks: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<(PlayerRef, crate::v2::ir::TriggerEvent)> {
    use crate::v2::ir::{PlayerTriggerKind, TriggerEvent, ZoneKind};
    use crate::v2::lexer::{Token, TokenKind};
    if event_toks.is_empty() {
        return None;
    }
    // Trim optional trailing `this turn` / `this combat` from event slice.
    let mut trimmed_end = event_toks.len();
    if trimmed_end >= 2
        && matches!(event_toks[trimmed_end - 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("this"))
        && matches!(event_toks[trimmed_end - 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("turn") || w.eq_ignore_ascii_case("combat"))
    {
        trimmed_end -= 2;
    }
    let slice = &event_toks[..trimmed_end];
    if slice.is_empty() {
        return None;
    }

    // Fast path: `<player> [would] draw a card` / `<player> [would] roll one or more dice`
    {
        let mut ets = TokenStream::new(source, slice, vocab, crate::v2::ir::ParseStage::Trigger);
        if let Ok(p) = try_parse(&mut ets, crate::v2::filter::parse_player_ref) {
            let _ = ets.eat_word("would");
            if ets.eat_phrase(&["draw", "a", "card"]) && ets.is_eof() {
                return Some((
                    p,
                    TriggerEvent::PlayerAction {
                        player: p,
                        action: PlayerTriggerKind::CardDrawn,
                    },
                ));
            }
            if (ets.eat_phrase(&["roll", "one", "or", "more", "dice"])
                || ets.eat_phrase(&["roll", "a", "die"])
                || ets.eat_phrase(&["rolls", "one", "or", "more", "dice"])
                || ets.eat_phrase(&["rolls", "a", "die"]))
                && ets.is_eof()
            {
                return Some((
                    p,
                    TriggerEvent::RolledDie {
                        player: p,
                        value: 0,
                        at_least: false,
                    },
                ));
            }
        }
    }

    // Fast path: `<subj> would be destroyed` / `<subj> [would] enter(s) [the battlefield]` / `<subj> adapt(s)`
    {
        let mut ets = TokenStream::new(source, slice, vocab, crate::v2::ir::ParseStage::Trigger);
        if let Ok(subj) = try_parse(&mut ets, parse_subject_ref) {
            if ets.eat_phrase(&["would", "be", "destroyed"]) && ets.is_eof() {
                return Some((PlayerRef::You, TriggerEvent::WouldBeDestroyed(subj)));
            }
            let ecp = ets.checkpoint();
            let _ = ets.eat_word("would");
            if ets.eat_any_word(&["enter", "enters"]) {
                let _ = ets.eat_phrase(&["the", "battlefield"]);
                if ets.is_eof() {
                    return Some((
                        PlayerRef::You,
                        TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(ZoneKind::Battlefield),
                            subject: subj,
                            by_controller_spell_or_ability: false,
                            entered_tapped: None,
                        },
                    ));
                }
            }
            ets.restore(ecp);
            if ets.eat_any_word(&["adapt", "adapts"]) && ets.is_eof() {
                return Some((
                    PlayerRef::You,
                    TriggerEvent::SubjectState {
                        subject: subj,
                        event: crate::v2::ir::SubjectTriggerKind::Adapts,
                    },
                ));
            }
        }
    }

    // Compositional path: synthesize `Whenever <event without "would">` and delegate to `parse_trigger_header`.
    let span0 = slice[0].span;
    let mut synth: Vec<Token<'_>> = Vec::with_capacity(slice.len() + 1);
    synth.push(Token {
        kind: TokenKind::Word("Whenever"),
        span: span0,
    });
    for tok in slice {
        if matches!(tok.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("would")) {
            continue;
        }
        synth.push(tok.clone());
    }
    let mut tts = TokenStream::new(source, &synth, vocab, crate::v2::ir::ParseStage::Trigger);
    if let Ok(spec) = crate::v2::trigger::parse_trigger_header(&mut tts)
        && tts.is_eof()
        && let Some(ev) = spec.events.into_iter().next()
    {
        let player = match &ev {
            TriggerEvent::SpellCast { caster, .. } => *caster,
            TriggerEvent::PlayerAction { player, .. }
            | TriggerEvent::PlayerObjectEvent { player, .. }
            | TriggerEvent::PlayerShufflesLibrary { player }
            | TriggerEvent::ActivateKeywordAbility { player, .. }
            | TriggerEvent::ActivateLoyaltyAbilityOf { player, .. }
            | TriggerEvent::ActivateAbilityWithoutTap { player, .. } => *player,
            _ => PlayerRef::You,
        };
        return Some((player, ev));
    }
    None
}

fn try_parse_general_next_time_replacement(ts: &mut TokenStream<'_>) -> Option<Effect> {
    use crate::v2::lexer::TokenKind;
    let cp = ts.checkpoint();
    for comma_idx in
        (ts.pos..ts.tokens.len()).filter(|&idx| matches!(ts.tokens[idx].kind, TokenKind::Comma))
    {
        if comma_idx <= ts.pos || comma_idx + 1 >= ts.tokens.len() {
            continue;
        }
        let event_slice = &ts.tokens[ts.pos..comma_idx];
        let has_would = event_slice
            .iter()
            .any(|t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("would")));
        let mut has_instead = false;
        let mut body_start = comma_idx + 1;
        if matches!(
            ts.tokens.get(body_start).map(|t| &t.kind),
            Some(TokenKind::Word(w)) if w.eq_ignore_ascii_case("instead")
        ) {
            has_instead = true;
            body_start += 1;
            if matches!(
                ts.tokens.get(body_start).map(|t| &t.kind),
                Some(TokenKind::Comma)
            ) {
                body_start += 1;
            }
        }
        let mut body_end = ts.tokens.len();
        if body_end > body_start
            && matches!(
                ts.tokens[body_end - 1].kind,
                TokenKind::Word(w) if w.eq_ignore_ascii_case("instead")
            )
        {
            has_instead = true;
            body_end -= 1;
        }
        let is_cr614_as_though_or_copy = {
            let b_words: Vec<&str> = ts.tokens[body_start..body_end]
                .iter()
                .take(4)
                .filter_map(|t| match t.kind {
                    TokenKind::Word(w) => Some(w),
                    _ => None,
                })
                .collect();
            (b_words.len() >= 4
                && b_words[0].eq_ignore_ascii_case("it")
                && b_words[1].eq_ignore_ascii_case("adapts")
                && b_words[2].eq_ignore_ascii_case("as")
                && b_words[3].eq_ignore_ascii_case("though"))
                || (b_words.len() >= 4
                    && (b_words[0].eq_ignore_ascii_case("they")
                        || b_words[0].eq_ignore_ascii_case("it"))
                    && (b_words[1].eq_ignore_ascii_case("enter")
                        || b_words[1].eq_ignore_ascii_case("enters"))
                    && b_words[2].eq_ignore_ascii_case("as")
                    && (b_words[3].eq_ignore_ascii_case("copies")
                        || b_words[3].eq_ignore_ascii_case("a")))
        };
        if !has_would && !has_instead && !is_cr614_as_though_or_copy {
            continue;
        }
        let Some((player, event)) = try_parse_next_time_event(event_slice, ts.source, ts.vocab)
        else {
            continue;
        };
        let duration = if comma_idx >= ts.pos + 2
            && matches!(ts.tokens[comma_idx - 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("this"))
        {
            match ts.tokens[comma_idx - 1].kind {
                TokenKind::Word(w) if w.eq_ignore_ascii_case("turn") => Duration::UntilEndOfTurn,
                TokenKind::Word(w) if w.eq_ignore_ascii_case("combat") => {
                    Duration::UntilEndOfCombat
                }
                _ => Duration::Permanent,
            }
        } else {
            Duration::Permanent
        };
        if body_end <= body_start {
            continue;
        }
        let mut body_ts = ts.sub_stream(
            &ts.tokens[body_start..body_end],
            crate::v2::ir::ParseStage::Effect,
        );
        if let Ok(instead) = super::parse_effect_sentence(&mut body_ts)
            && body_ts.is_eof()
            && !instead.is_empty()
        {
            ts.commit_substream_eof(ts.tokens.len(), &body_ts);
            return Some(Effect::NextTimeReplacement {
                player,
                event: Box::new(event),
                instead,
                duration,
            });
        }
    }
    ts.restore(cp);
    None
}
