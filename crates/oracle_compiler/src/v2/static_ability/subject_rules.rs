//! Subject-headed static abilities (`<subj> gets +X/+Y`, `<subj> has <kws>`, `<subj> can't ...`, etc.) for `v2`.

use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_subject_ref,
};
use crate::v2::ir::{
    ConditionExpr, RuleRestrictionKind, StaticAbility, StaticFlagKind, SubjectStaticRule, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

use super::cond_ext::{parse_static_condition, parse_static_scale_expr};
use super::subject_rules_ext::{
    eat_doesnt_untap_during_untap_step, finish_subject_static, parse_cant_rule,
    parse_extended_subject_predicate, parse_static_subject_tail, try_compile_quoted_grant,
};
use super::{and_cond, wrap_compound};

fn is_subject_predicate_verb(w: &str, allow_also: bool) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "enter"
            | "enters"
            | "get"
            | "gets"
            | "have"
            | "has"
            | "can't"
            | "can"
            | "don't"
            | "doesn't"
            | "are"
            | "is"
            | "lose"
            | "loses"
            | "attack"
            | "attacks"
            | "must"
    ) || (allow_also && w.eq_ignore_ascii_case("also"))
}

fn eat_colors_subtypes_types_comma_and(
    ts: &mut TokenStream<'_>,
    allow_supertype: bool,
) -> (
    crate::ast::ColorMask,
    Vec<String>,
    crate::ast::CardTypeMask,
    crate::ast::SupertypeMask,
) {
    let mut colors = crate::ast::ColorMask::EMPTY;
    let mut subtypes = Vec::new();
    let mut card_types = crate::ast::CardTypeMask::EMPTY;
    let mut supertypes = crate::ast::SupertypeMask::EMPTY;
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(c) = crate::vocab::lookup_color(&low) {
            ts.next_word();
            colors = colors.union(c);
        } else if allow_supertype && let Some(st) = crate::vocab::lookup_supertype(&low) {
            ts.next_word();
            supertypes = supertypes.union(st);
        } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
            ts.next_word();
            subtypes.push(sub.to_string());
        } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            ts.next_word();
            card_types = card_types.union(ct);
        } else {
            break;
        }
        let sep_cp = ts.checkpoint();
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        let more = ts.peek_word().is_some_and(|nw| {
            let nl = nw.to_ascii_lowercase();
            crate::vocab::lookup_color(&nl).is_some()
                || (allow_supertype && crate::vocab::lookup_supertype(&nl).is_some())
                || ts.vocab.lookup_subtype(&nl).is_some()
                || crate::vocab::lookup_card_type(&nl).is_some()
        });
        if !more {
            ts.restore(sep_cp);
            break;
        }
    }
    (colors, subtypes, card_types, supertypes)
}

fn eat_colors_subtypes_types_and(
    ts: &mut TokenStream<'_>,
    allow_colorless: bool,
) -> (
    bool,
    crate::ast::ColorMask,
    Vec<String>,
    crate::ast::CardTypeMask,
) {
    let mut is_colorless = false;
    let mut colors = crate::ast::ColorMask::EMPTY;
    let mut subtypes = Vec::new();
    let mut card_types = crate::ast::CardTypeMask::EMPTY;
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if allow_colorless && low == "colorless" {
            ts.next_word();
            is_colorless = true;
        } else if let Some(c) = crate::vocab::lookup_color(&low) {
            ts.next_word();
            colors = colors.union(c);
        } else if low == "and" {
            let acp = ts.checkpoint();
            ts.next_word();
            if ts.peek_word().is_some_and(|nw| {
                let nl = nw.to_ascii_lowercase();
                crate::vocab::lookup_color(&nl).is_some()
                    || crate::vocab::lookup_card_type(&nl).is_some()
                    || ts.vocab.lookup_subtype(&nl).is_some()
            }) {
                continue;
            }
            ts.restore(acp);
            break;
        } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            ts.next_word();
            card_types = card_types.union(ct);
        } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
            ts.next_word();
            subtypes.push(sub.to_string());
        } else {
            break;
        }
    }
    (is_colorless, colors, subtypes, card_types)
}

fn eat_plus_x_slash_plus_y(ts: &mut TokenStream<'_>) -> bool {
    use crate::v2::lexer::TokenKind;
    let cp = ts.checkpoint();
    if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Plus))
        && ts.next_tok().is_some()
        && ts.eat_word("x")
        && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash))
        && ts.next_tok().is_some()
        && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Plus))
        && ts.next_tok().is_some()
        && ts.eat_word("y")
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_xy_component_val(
    ts: &mut TokenStream<'_>,
    allow_exiled_its_toughness: bool,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["half", "the", "number", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let rounding = if ts.eat_rounded_modifier() == Some(true) {
            crate::ast::Rounding::Up
        } else {
            crate::ast::Rounding::Down
        };
        return Some(ValueExpr::Div {
            expr: Box::new(ValueExpr::Count(Box::new(flt))),
            denom: 2,
            rounding,
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["the", "exiled", "creature", "card's", "power"]) {
        return Some(ValueExpr::ObjectStat {
            subject: Box::new(crate::v2::ir::SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::TheExiledCard,
            )),
            stat: crate::ast::StatKind::Power,
        });
    }
    ts.restore(cp);
    if allow_exiled_its_toughness && ts.eat_phrase(&["its", "toughness"]) {
        return Some(ValueExpr::ObjectStat {
            subject: Box::new(crate::v2::ir::SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::TheExiledCard,
            )),
            stat: crate::ast::StatKind::Toughness,
        });
    }
    ts.restore(cp);
    try_parse(ts, super::cond_ext::parse_static_value_expr).ok()
}

pub(super) fn parse_subject_static_ability(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    // 3. Subject-headed static abilities (`<subj> gets/get +X/+Y [and has/have <kws>]`,
    //    `<subj> can't be the targets of <flt>`, `<subj> can't attack`,
    //    `<flt1> and <flt2> enter tapped`, etc.)
    let mut subject = parse_subject_ref(ts)?;
    {
        let conj_cp = ts.checkpoint();
        let mut items = vec![subject.clone()];
        let mut chained = false;
        loop {
            let step_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if !had_comma && !had_and {
                ts.restore(step_cp);
                break;
            }
            if had_and {
                let _ = ts.eat_word("all");
            }
            if let Ok(next_subj) = try_parse(ts, parse_subject_ref) {
                items.push(next_subj);
                chained = true;
                if had_and {
                    break;
                }
                continue;
            }
            ts.restore(step_cp);
            break;
        }
        if chained {
            let _ = ts.eat_word("each");
            if ts
                .peek_word()
                .is_some_and(|w| is_subject_predicate_verb(w, false))
            {
                subject = crate::v2::ir::SubjectRef::Compound(items);
            } else {
                ts.restore(conj_cp);
            }
        } else {
            ts.restore(conj_cp);
        }
    }
    // Optional `each` after a compound subject (e.g. `~ and enchanted creature each get ...`)
    {
        let ecp = ts.checkpoint();
        if ts.eat_word("each")
            && !ts
                .peek_word()
                .is_some_and(|w| is_subject_predicate_verb(w, true))
        {
            ts.restore(ecp);
        }
    }

    // Optional `each player controls` qualifier on a filter subject (`Basic lands each player controls ...`)
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["each", "player", "controls"])
            && ts
                .peek_word()
                .is_some_and(|w| is_subject_predicate_verb(w, false))
        {
            if let crate::v2::ir::SubjectRef::Group(flt) = subject {
                subject = crate::v2::ir::SubjectRef::All(flt);
            }
        } else {
            ts.restore(ecp);
        }
    }

    // Try extended subject-headed predicates early
    if let Ok(ext) = try_parse(ts, |s| {
        parse_extended_subject_predicate(s, &subject, &condition)
    }) {
        return Ok(ext);
    }

    // `<subj> [also] gets/get [an additional] +X/+Y [instead] [for each <expr>] ...`
    let also_cp = ts.checkpoint();
    let _ = ts.eat_word("also");
    if ts.eat_any_word(&["gets", "get"]) {
        let _ = ts.eat_phrase(&["an", "additional"]);
        // `+X/+Y, where X is <val_x>[,] and Y is <val_y>` (`Aspect of Wolf`, `Phyrexian Ingester`)
        {
            let xy_cp = ts.checkpoint();
            if eat_plus_x_slash_plus_y(ts)
                && ts.eat_comma()
                && ts.eat_phrase(&["where", "x", "is"])
                && let Some(expr_x) = parse_xy_component_val(ts, false)
            {
                let x_refs_exiled = matches!(
                    &expr_x,
                    ValueExpr::ObjectStat { subject, .. }
                        if matches!(
                            subject.as_ref(),
                            crate::v2::ir::SubjectRef::Anaphora(
                                crate::v2::ir::AnaphoraRef::TheExiledCard
                            )
                        )
                );
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["and", "y", "is"])
                    && let Some(expr_y) = parse_xy_component_val(ts, x_refs_exiled)
                {
                    return Ok(StaticAbility::Compound(vec![
                        StaticAbility::BindVariable {
                            var: crate::v2::ir::VarName::X,
                            expr: expr_x,
                            inner: Box::new(StaticAbility::ContinuousModifyPT {
                                subject: subject.clone(),
                                power: crate::v2::ir::PtDelta::PlusX,
                                toughness: crate::v2::ir::PtDelta::Fixed(0),
                                grant_keywords: Vec::new(),
                                scale: None,
                                condition: condition.clone(),
                            }),
                        },
                        StaticAbility::BindVariable {
                            var: crate::v2::ir::VarName::X,
                            expr: expr_y,
                            inner: Box::new(StaticAbility::ContinuousModifyPT {
                                subject,
                                power: crate::v2::ir::PtDelta::Fixed(0),
                                toughness: crate::v2::ir::PtDelta::PlusX,
                                grant_keywords: Vec::new(),
                                scale: None,
                                condition,
                            }),
                        },
                    ]));
                }
            }
            ts.restore(xy_cp);
        }
        let (power, toughness) = ts
            .next_pt_mod()
            .ok_or_else(|| ts.err("expected P/T modifier after `get(s)`"))?;
        let _ = ts.eat_word("instead");
        let mut scale = opt(ts, parse_static_scale_expr).map(Box::new);
        let mut grant_keywords = Vec::new();
        let mut extra_parts = Vec::new();
        // `and +P/+T for each <expr>`
        {
            let acp = ts.checkpoint();
            if ts.eat_word("and")
                && let Some((p2, t2)) = ts.next_pt_mod()
            {
                let sc2 = opt(ts, parse_static_scale_expr).map(Box::new);
                extra_parts.push(StaticAbility::ContinuousModifyPT {
                    subject: subject.clone(),
                    power: p2,
                    toughness: t2,
                    grant_keywords: Vec::new(),
                    scale: sc2,
                    condition: condition.clone(),
                });
            } else {
                ts.restore(acp);
            }
        }
        {
            let kcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and", "have"], &["and", "has"]])
                || ts.eat_any_word(&["has", "have"])
            {
                if let Some(quoted) = ts.next_quoted() {
                    if let Some(st) =
                        try_compile_quoted_grant(ts, quoted, &subject, &condition, false)
                    {
                        extra_parts.push(st);
                    } else {
                        ts.restore(kcp);
                    }
                } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                    grant_keywords = kws;
                } else {
                    ts.restore(kcp);
                }
            } else {
                ts.restore(kcp);
            }
        }
        if scale.is_none() {
            scale = opt(ts, parse_static_scale_expr).map(Box::new);
        }
        loop {
            let rcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["and", "can't"])
                && let Ok(rule) = try_parse(ts, parse_cant_rule)
            {
                extra_parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp);
            let rcp2 = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "attacks", "each", "combat", "if", "able"],
                &["and", "attack", "each", "combat", "if", "able"],
                &["and", "attacks", "each", "turn", "if", "able"],
            ]) {
                extra_parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::MustAttack,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp2);
            let rcp3 = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "is", "all", "creature", "types"],
                &["and", "are", "all", "creature", "types"],
                &["and", "is", "every", "creature", "type"],
                &["and", "are", "every", "creature", "type"],
            ]) {
                extra_parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::AllCreatureTypes,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp3);
            let rcp3b = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["and", "can", "block", "an", "additional"]) {
                let extra = ts
                    .next_number(false)
                    .and_then(|n| u8::try_from(n).ok())
                    .unwrap_or(1);
                if ts.eat_any_word(&["creature", "creatures"])
                    && (ts.eat_phrase(&["each", "combat"]) || ts.is_eof())
                {
                    extra_parts.push(StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::CanBlockAdditional(extra),
                        condition: condition.clone(),
                    });
                    continue;
                }
            }
            ts.restore(rcp3b);
            let rcp4 = ts.checkpoint();
            let _ = ts.eat_comma();
            if eat_doesnt_untap_during_untap_step(ts, true) {
                extra_parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::DoesntUntap,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp4);
            let rcp5 = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &[
                    "and",
                    "its",
                    "activated",
                    "abilities",
                    "can't",
                    "be",
                    "activated",
                ],
                &[
                    "and",
                    "their",
                    "activated",
                    "abilities",
                    "can't",
                    "be",
                    "activated",
                ],
            ]) {
                let except_mana = super::eat_except_mana_abilities(ts);
                extra_parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana },
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp5);
            let rcp6 = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and", "is", "goaded"], &["and", "are", "goaded"]]) {
                extra_parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule: RuleRestrictionKind::AreGoaded,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp6);
            let rcp7 = ts.checkpoint();
            let had_comma7 = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "is", "a"],
                &["and", "is", "an"],
                &["and", "is"],
                &["and", "are"],
            ]) || (had_comma7
                && (ts.eat_any_phrase(&[&["is", "a"], &["is", "an"]])
                    || ts.eat_any_word(&["is", "are"])))
            {
                let (colors, subtypes, card_types, _) =
                    eat_colors_subtypes_types_comma_and(ts, false);
                if !subtypes.is_empty() || !colors.is_empty() || !card_types.is_empty() {
                    let keep_existing = ts.eat_in_addition_to_other_types()
                        || ts.eat_phrase(&["in", "addition", "to", "its", "other", "colors"]);
                    if !colors.is_empty() {
                        extra_parts.push(StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::SetColors {
                                colors,
                                keep_existing,
                            },
                            condition: condition.clone(),
                        });
                    }
                    if !card_types.is_empty() {
                        extra_parts.push(StaticAbility::SetCardTypes {
                            subject: subject.clone(),
                            card_types,
                            keep_existing,
                        });
                    }
                    if !subtypes.is_empty() {
                        extra_parts.push(StaticAbility::SetSubtypes {
                            subject: subject.clone(),
                            subtypes,
                            keep_existing,
                        });
                    }
                    continue;
                }
            }
            ts.restore(rcp7);
            let rcp8 = ts.checkpoint();
            let had_comma8 = ts.eat_comma();
            if (ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                || (had_comma8 && ts.eat_any_word(&["has", "have"])))
                && let Some(quoted) = ts.next_quoted()
                && let Some(st) = try_compile_quoted_grant(ts, quoted, &subject, &condition, false)
            {
                extra_parts.push(st);
                continue;
            }
            ts.restore(rcp8);
            let rcp9 = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "loses", "all", "abilities"],
                &["and", "lose", "all", "abilities"],
            ]) {
                let except_mana = super::eat_except_mana_abilities(ts);
                extra_parts.push(StaticAbility::RemoveAllAbilities {
                    subject: subject.clone(),
                    except_mana,
                });
                continue;
            }
            ts.restore(rcp9);
            let rcp10 = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_word("and")
                && let Some(quoted) = ts.next_quoted()
                && let Some(st) = try_compile_quoted_grant(ts, quoted, &subject, &condition, false)
            {
                extra_parts.push(st);
                continue;
            }
            ts.restore(rcp10);
            let rcp11 = ts.checkpoint();
            let had_comma11 = ts.eat_comma();
            if (ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                || (had_comma11 && ts.eat_any_word(&["has", "have"])))
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            {
                grant_keywords.extend(kws);
                continue;
            }
            ts.restore(rcp11);
            let rcp12 = ts.checkpoint();
            let had_comma12 = ts.eat_comma();
            if (ts.eat_any_phrase(&[&["and", "loses"], &["and", "lose"]])
                || (had_comma12 && ts.eat_any_word(&["loses", "lose"])))
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            {
                let cant_gain = ts.eat_any_phrase(&[
                    &["and", "can't", "have", "or", "gain"],
                    &["and", "cannot", "have", "or", "gain"],
                ]) && try_parse(ts, parse_keyword_list).is_ok();
                extra_parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: if cant_gain {
                        SubjectStaticRule::CantHaveOrGainKeywords(kws)
                    } else {
                        SubjectStaticRule::LoseKeywords(kws)
                    },
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(rcp12);
            break;
        }
        if scale.is_none() {
            scale = opt(ts, parse_static_scale_expr).map(Box::new);
        }
        parse_static_subject_tail(ts, &subject, &condition, &mut extra_parts);
        let has_no_extras = grant_keywords.is_empty() && scale.is_none() && extra_parts.is_empty();
        let base = StaticAbility::ContinuousModifyPT {
            subject: subject.clone(),
            power,
            toughness,
            grant_keywords,
            scale,
            condition: condition.clone(),
        };
        // `<subj> gets +P/+T as long as <cond>. Otherwise, <alt static>.`
        let ow_cp = ts.checkpoint();
        if has_no_extras
            && ts.eat_phrase(&["as", "long", "as"])
            && let Ok(c1) = try_parse(ts, parse_static_condition)
            && ts.eat_period()
            && ts.eat_word("otherwise")
            && ts.eat_comma()
        {
            let neg_cond = Some(and_cond(
                condition.clone(),
                ConditionExpr::Not(Box::new(c1.clone())),
            ));
            let pos_part = StaticAbility::ContinuousModifyPT {
                subject: subject.clone(),
                power,
                toughness,
                grant_keywords: Vec::new(),
                scale: None,
                condition: Some(and_cond(condition.clone(), c1)),
            };
            let alt_cp = ts.checkpoint();
            if ts.eat_any_word(&["it", "they"])
                && ts.eat_any_word(&["gets", "get"])
                && let Some((p2, t2)) = ts.next_pt_mod()
            {
                let mut kws2 = Vec::new();
                let kw_cp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]]) {
                    if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                        kws2 = kws;
                    } else {
                        ts.restore(kw_cp);
                    }
                }
                return Ok(StaticAbility::Compound(vec![
                    pos_part,
                    StaticAbility::ContinuousModifyPT {
                        subject,
                        power: p2,
                        toughness: t2,
                        grant_keywords: kws2,
                        scale: None,
                        condition: neg_cond,
                    },
                ]));
            }
            ts.restore(alt_cp);
            if ts.eat_any_word(&["it", "they"])
                && ts.eat_word("can't")
                && let Ok(rule) = try_parse(ts, parse_cant_rule)
            {
                let mut parts = vec![
                    pos_part,
                    StaticAbility::RuleRestriction {
                        subject: Some(subject.clone()),
                        rule,
                        condition: neg_cond.clone(),
                    },
                ];
                parse_static_subject_tail(ts, &subject, &neg_cond, &mut parts);
                return Ok(StaticAbility::Compound(parts));
            }
            ts.restore(alt_cp);
            if ts.eat_any_word(&["it", "they"])
                && ts.eat_any_word(&["has", "have"])
                && ts.eat_phrase(&["base", "power", "and", "toughness"])
                && let Some((bp, bt)) = ts.next_base_pt()
            {
                let mut parts = vec![
                    pos_part,
                    StaticAbility::Conditional {
                        condition: neg_cond.clone().unwrap_or(ConditionExpr::Not(Box::new(
                            ConditionExpr::Flag(crate::v2::ir::ConditionFlag::IsYourTurn),
                        ))),
                        inner: Box::new(StaticAbility::SetBasePT {
                            subject: subject.clone(),
                            power: bp,
                            toughness: bt,
                        }),
                    },
                ];
                parse_static_subject_tail(ts, &subject, &neg_cond, &mut parts);
                return Ok(StaticAbility::Compound(parts));
            }
            ts.restore(alt_cp);
            if ts.eat_any_word(&["it", "they"])
                && ts.eat_any_word(&["has", "have"])
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            {
                let mut parts = vec![
                    pos_part,
                    StaticAbility::GrantKeywords {
                        subject: subject.clone(),
                        keywords: kws,
                        condition: neg_cond.clone(),
                    },
                ];
                parse_static_subject_tail(ts, &subject, &neg_cond, &mut parts);
                return Ok(StaticAbility::Compound(parts));
            }
            ts.restore(alt_cp);
            if ts.eat_phrase(&["prevent", "all"]) {
                let combat_only = ts.eat_word("combat");
                let noncombat_only = !combat_only && ts.eat_word("noncombat");
                if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "by"])
                    && let Ok(src) = try_parse(ts, parse_subject_ref)
                {
                    let inner = StaticAbility::PreventDamageStatic {
                        combat_only,
                        noncombat_only,
                        source: Some(src),
                        target: None,
                    };
                    let alt = match neg_cond {
                        Some(c) => StaticAbility::Conditional {
                            condition: c,
                            inner: Box::new(inner),
                        },
                        None => inner,
                    };
                    return Ok(StaticAbility::Compound(vec![pos_part, alt]));
                }
            }
        }
        ts.restore(ow_cp);
        // Chained `as long as <cond>, [and] gets/has ...`
        let ala_cp = ts.checkpoint();
        if has_no_extras
            && ts.eat_phrase(&["as", "long", "as"])
            && let Ok(c1) = try_parse(ts, parse_static_condition)
            && ts.eat_comma()
        {
            let mut chain = vec![StaticAbility::ContinuousModifyPT {
                subject: subject.clone(),
                power,
                toughness,
                grant_keywords: Vec::new(),
                scale: None,
                condition: Some(and_cond(condition.clone(), c1)),
            }];
            loop {
                let item_cp = ts.checkpoint();
                let _ = ts.eat_comma();
                let _ = ts.eat_word("and");
                if ts.eat_any_word(&["gets", "get"])
                    && let Some((p2, t2)) = ts.next_pt_mod()
                    && ts.eat_phrase(&["as", "long", "as"])
                    && let Ok(c2) = try_parse(ts, parse_static_condition)
                {
                    chain.push(StaticAbility::ContinuousModifyPT {
                        subject: subject.clone(),
                        power: p2,
                        toughness: t2,
                        grant_keywords: Vec::new(),
                        scale: None,
                        condition: Some(and_cond(condition.clone(), c2)),
                    });
                    continue;
                }
                ts.restore(item_cp);
                let _ = ts.eat_comma();
                let _ = ts.eat_word("and");
                if ts.eat_any_word(&["has", "have"])
                    && let Ok((k2, _)) = try_parse(ts, parse_keyword_list)
                    && ts.eat_phrase(&["as", "long", "as"])
                    && let Ok(c2) = try_parse(ts, parse_static_condition)
                {
                    chain.push(StaticAbility::GrantKeywords {
                        subject: subject.clone(),
                        keywords: k2,
                        condition: Some(and_cond(condition.clone(), c2)),
                    });
                    continue;
                }
                ts.restore(item_cp);
                break;
            }
            if chain.len() > 1 {
                return Ok(StaticAbility::Compound(chain));
            }
        }
        ts.restore(ala_cp);
        if extra_parts.is_empty() {
            return Ok(base);
        }
        let mut all = vec![base];
        all.extend(extra_parts);
        return Ok(StaticAbility::Compound(all));
    }
    ts.restore(also_cp);

    // `<subj> isn't a <type>` / `<subj> aren't <types>`
    if ts.eat_any_word(&["isn't", "aren't"])
        || ts.eat_any_phrase(&[&["is", "not"], &["are", "not"]])
    {
        let _ = ts.eat_any_word(&["a", "an"]);
        let mut types = crate::ast::CardTypeMask::EMPTY;
        while let Some(w) = ts.peek_word() {
            if let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase()) {
                ts.next_word();
                types = types.union(ct);
                let sep_cp = ts.checkpoint();
                if ts.eat_any_word(&["or", "and"])
                    && ts.peek_word().is_some_and(|nw| {
                        crate::vocab::lookup_card_type(&nw.to_ascii_lowercase()).is_some()
                    })
                {
                    continue;
                }
                ts.restore(sep_cp);
                break;
            } else {
                break;
            }
        }
        if !types.is_empty() {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::RemoveTypes(types),
                    condition: condition.clone(),
                }],
            );
        }
    }

    // `<subj> assigns combat damage equal to its toughness rather than its power`
    {
        let t_cp = ts.checkpoint();
        if ts.eat_any_word(&["assigns", "assign"])
            && ts.eat_phrase(&["combat", "damage", "equal", "to"])
            && let Ok(crate::v2::ir::ValueExpr::ObjectStat {
                stat: crate::ast::StatKind::Toughness,
                ..
            }) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["rather", "than"])
            && let Ok(crate::v2::ir::ValueExpr::ObjectStat {
                stat: crate::ast::StatKind::Power,
                ..
            }) = try_parse(ts, parse_value_expr)
        {
            let mut parts = vec![StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::AssignDamageByToughness,
                condition: condition.clone(),
            }];
            if ts.eat_any_phrase(&[
                &[
                    "and", "can", "attack", "as", "though", "it", "didn't", "have", "defender",
                ],
                &[
                    "and", "can", "attack", "as", "though", "they", "didn't", "have", "defender",
                ],
            ]) {
                parts.push(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::CanAttackWithDefender,
                    condition,
                });
            }
            return Ok(wrap_compound(parts));
        }
        ts.restore(t_cp);
    }

    // `<subj> can attack as though it/they didn't have defender` / `can attack as though it/they had haste`
    if ts.eat_any_phrase(&[
        &[
            "can", "attack", "as", "though", "it", "didn't", "have", "defender",
        ],
        &[
            "can", "attack", "as", "though", "they", "didn't", "have", "defender",
        ],
    ]) {
        return finish_subject_static(
            ts,
            &subject,
            &condition,
            vec![StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::CanAttackWithDefender,
                condition: condition.clone(),
            }],
        );
    }
    if ts.eat_any_phrase(&[
        &["can", "attack", "as", "though", "it", "had", "haste"],
        &["can", "attack", "as", "though", "they", "had", "haste"],
    ]) {
        return Ok(StaticAbility::GrantKeywords {
            subject,
            keywords: vec![crate::v2::ir::KeywordSpec {
                kind: crate::v2::ir::KeywordKind::Haste,
                param: None,
            }],
            condition,
        });
    }

    // `<subj> is/are every basic land type [in addition to its/their other types]`
    if ts.eat_any_phrase(&[
        &["is", "every", "basic", "land", "type"],
        &["are", "every", "basic", "land", "type"],
    ]) {
        let keep_existing = ts.eat_in_addition_to_other_types();
        return Ok(StaticAbility::SetSubtypes {
            subject,
            subtypes: vec![
                "Plains".to_string(),
                "Island".to_string(),
                "Swamp".to_string(),
                "Mountain".to_string(),
                "Forest".to_string(),
            ],
            keep_existing,
        });
    }
    if ts.eat_any_phrase(&[
        &["has", "every", "creature", "type"],
        &["have", "every", "creature", "type"],
    ]) {
        return Ok(StaticAbility::SubjectRule {
            subject,
            rule: SubjectStaticRule::AllCreatureTypes,
            condition,
        });
    }

    // `<subj> is/are the chosen [creature] type in addition to its/their other [creature] types`
    {
        let mcp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"])
            && ts.eat_any_phrase(&[
                &["the", "chosen", "creature", "type"],
                &["the", "chosen", "type"],
            ])
            && ts.eat_in_addition_to_other_types()
        {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::AdditionalTypesChosen,
                condition,
            });
        }
        ts.restore(mcp);
        if ts.eat_any_word(&["is", "are"]) && ts.eat_phrase(&["the", "chosen", "color"]) {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::IsChosenColor,
                condition,
            });
        }
        ts.restore(mcp);
        if ts.eat_any_word(&["is", "are"]) && ts.eat_phrase(&["the", "chosen", "type"]) {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::IsChosenType,
                condition,
            });
        }
        ts.restore(mcp);
    }

    // `<subj> is/are goaded` / `<subj> is/are colorless` / `<subj> is/are all colors`
    if ts.eat_any_phrase(&[&["is", "goaded"], &["are", "goaded"]]) {
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(subject),
            rule: RuleRestrictionKind::AreGoaded,
            condition,
        });
    }
    if ts.eat_any_phrase(&[&["is", "colorless"], &["are", "colorless"]]) {
        let _ = ts.eat_phrase(&["sources", "of", "damage"]);
        return Ok(StaticAbility::SubjectRule {
            subject,
            rule: SubjectStaticRule::SetColors {
                colors: crate::ast::ColorMask::EMPTY,
                keep_existing: false,
            },
            condition,
        });
    }
    if ts.eat_any_phrase(&[&["is", "all", "colors"], &["are", "all", "colors"]]) {
        return Ok(StaticAbility::SubjectRule {
            subject,
            rule: SubjectStaticRule::SetColors {
                colors: crate::ast::ColorMask(0b11111),
                keep_existing: false,
            },
            condition,
        });
    }

    // `<subj> is/are [a/an] <P>/<T> [colors] [subtypes] <types> [with <kws>] [that are still lands | in addition to ...]`
    {
        let pcp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"])
            && {
                let _ = ts.eat_any_word(&["a", "an"]);
                true
            }
            && let Some((power, toughness)) = ts.next_base_pt()
        {
            let (_, colors, subtypes, card_types) = eat_colors_subtypes_types_and(ts, false);
            if !card_types.is_empty() || !subtypes.is_empty() {
                let mut parts = vec![StaticAbility::SetBasePT {
                    subject: subject.clone(),
                    power,
                    toughness,
                }];
                let mut kws = Vec::new();
                if ts.eat_word("with")
                    && let Ok((k, _)) = try_parse(ts, parse_keyword_list)
                {
                    kws = k;
                }
                let keep_existing = ts.eat_any_phrase(&[
                    &["that", "are", "still", "lands"],
                    &["that's", "still", "a", "land"],
                    &["that's", "still", "a", "planeswalker"],
                ]) || ts.eat_in_addition_to_other_types();
                if !colors.is_empty() {
                    parts.push(StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::SetColors {
                            colors,
                            keep_existing: false,
                        },
                        condition: condition.clone(),
                    });
                }
                if !card_types.is_empty() {
                    parts.push(StaticAbility::SetCardTypes {
                        subject: subject.clone(),
                        card_types,
                        keep_existing,
                    });
                }
                if !subtypes.is_empty() {
                    parts.push(StaticAbility::SetSubtypes {
                        subject: subject.clone(),
                        subtypes,
                        keep_existing,
                    });
                }
                if !kws.is_empty() {
                    parts.push(StaticAbility::GrantKeywords {
                        subject: subject.clone(),
                        keywords: kws,
                        condition: condition.clone(),
                    });
                }
                return finish_subject_static(ts, &subject, &condition, parts);
            }
        }
        ts.restore(pcp);
    }

    // `<subj> is a/an [colorless|colors] [subtypes] <types> [with base power and toughness P/T] [with "<quoted>"] ...`
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["is", "a"], &["is", "an"]]) || ts.eat_word("are") {
            let (is_colorless, colors, subtypes, card_types) =
                eat_colors_subtypes_types_and(ts, true);
            if !card_types.is_empty() || !subtypes.is_empty() {
                let mut parts = Vec::new();
                if is_colorless || !colors.is_empty() {
                    parts.push(StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::SetColors {
                            colors,
                            keep_existing: false,
                        },
                        condition: condition.clone(),
                    });
                }
                let mut has_rich_tail = is_colorless || !colors.is_empty();
                if ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
                    && let Some((power, toughness)) = ts.next_base_pt()
                {
                    has_rich_tail = true;
                    parts.push(StaticAbility::SetBasePT {
                        subject: subject.clone(),
                        power,
                        toughness,
                    });
                    // Optional `, <kws>` and `, and "<quoted>"`
                    loop {
                        let gcp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_and = ts.eat_word("and");
                        if !had_comma && !had_and {
                            ts.restore(gcp);
                            break;
                        }
                        if let Some(quoted) = ts.next_quoted() {
                            if let Some(st) =
                                try_compile_quoted_grant(ts, quoted, &subject, &condition, true)
                            {
                                parts.push(st);
                                continue;
                            }
                        } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                            parts.push(StaticAbility::GrantKeywords {
                                subject: subject.clone(),
                                keywords: kws,
                                condition: condition.clone(),
                            });
                            continue;
                        }
                        ts.restore(gcp);
                        break;
                    }
                }
                if ts.eat_phrase(&["with", "power", "and", "toughness", "each", "equal", "to"])
                    && let Ok(val) = try_parse(ts, parse_value_expr)
                {
                    has_rich_tail = true;
                    parts.push(StaticAbility::DynamicBasePT {
                        power: Some(val.clone()),
                        toughness: Some(val),
                    });
                }
                {
                    let wcp = ts.checkpoint();
                    if ts.eat_word("with") {
                        if let Some(quoted) = ts.next_quoted() {
                            if let Some(st) =
                                try_compile_quoted_grant(ts, quoted, &subject, &condition, false)
                            {
                                has_rich_tail = true;
                                parts.push(st);
                            } else {
                                ts.restore(wcp);
                            }
                        } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                            has_rich_tail = true;
                            parts.push(StaticAbility::GrantKeywords {
                                subject: subject.clone(),
                                keywords: kws,
                                condition: condition.clone(),
                            });
                        } else {
                            ts.restore(wcp);
                        }
                    }
                }
                let keep_existing = ts.eat_in_addition_to_other_types();
                // Trailing `and has <kws>`, `, and [it] loses all other abilities[, card types, and creature types]`
                loop {
                    let tcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                        && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                    {
                        has_rich_tail = true;
                        parts.push(StaticAbility::GrantKeywords {
                            subject: subject.clone(),
                            keywords: kws,
                            condition: condition.clone(),
                        });
                        continue;
                    }
                    ts.restore(tcp);
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[
                        &["and", "it", "loses", "all", "other"],
                        &["and", "loses", "all", "other"],
                        &["and", "they", "lose", "all", "other"],
                        &["and", "lose", "all", "other"],
                        &["and", "loses", "all"],
                        &["and", "lose", "all"],
                    ]) {
                        let mut ate_any = false;
                        while ts.eat_any_word(&["abilities", "types"])
                            || ts.eat_any_phrase(&[&["card", "types"], &["creature", "types"]])
                        {
                            ate_any = true;
                            let _ = ts.eat_comma();
                            let _ = ts.eat_word("and");
                        }
                        if ate_any {
                            has_rich_tail = true;
                            let except_mana = super::eat_except_mana_abilities(ts);
                            parts.push(StaticAbility::RemoveAllAbilities {
                                subject: subject.clone(),
                                except_mana,
                            });
                            continue;
                        }
                    }
                    ts.restore(tcp);
                    break;
                }
                if has_rich_tail {
                    if !card_types.is_empty() {
                        parts.push(StaticAbility::SetCardTypes {
                            subject: subject.clone(),
                            card_types,
                            keep_existing,
                        });
                    }
                    if !subtypes.is_empty() {
                        parts.push(StaticAbility::SetSubtypes {
                            subject: subject.clone(),
                            subtypes,
                            keep_existing,
                        });
                    }
                    return finish_subject_static(ts, &subject, &condition, parts);
                }
            }
        }
        ts.restore(ecp);
    }

    // `<subj> is/are every [basic] land type [in addition to ...]` / `is/are every creature type`
    {
        let ev_cp = ts.checkpoint();
        if ts.eat_any_word(&["are", "is"]) && ts.eat_word("every") {
            if ts.eat_any_phrase(&[&["basic", "land", "type"], &["land", "type"]]) {
                let _ = ts.eat_in_addition_to_other_types();
                return Ok(StaticAbility::SetSubtypes {
                    subject,
                    subtypes: vec![
                        "Plains".to_string(),
                        "Island".to_string(),
                        "Swamp".to_string(),
                        "Mountain".to_string(),
                        "Forest".to_string(),
                    ],
                    keep_existing: true,
                });
            }
            if ts.eat_phrase(&["creature", "type"]) {
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::AllCreatureTypes,
                    condition,
                });
            }
        }
        ts.restore(ev_cp);
    }

    // `<subj> is/are [also] [a/an] <Colors/Supertypes/Subtypes/Types> [in addition to its/their other types]`
    {
        let st_cp = ts.checkpoint();
        if ts.eat_any_word(&["are", "is"]) {
            let _ = ts.eat_word("also");
            let _ = ts.eat_any_word(&["a", "an"]);
            let (colors, subtypes, card_types, supertypes) =
                eat_colors_subtypes_types_comma_and(ts, true);
            if !subtypes.is_empty()
                || !card_types.is_empty()
                || !colors.is_empty()
                || !supertypes.is_empty()
            {
                let keep_existing = ts.eat_in_addition_to_other_types();
                let mut parts = Vec::new();
                if !colors.is_empty() {
                    parts.push(StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::SetColors {
                            colors,
                            keep_existing,
                        },
                        condition: condition.clone(),
                    });
                }
                if !supertypes.is_empty() {
                    parts.push(StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::SetSupertypes {
                            supertypes,
                            keep_existing: true,
                        },
                        condition: condition.clone(),
                    });
                }
                if !card_types.is_empty() {
                    parts.push(StaticAbility::SetCardTypes {
                        subject: subject.clone(),
                        card_types,
                        keep_existing,
                    });
                }
                if !subtypes.is_empty() {
                    parts.push(StaticAbility::SetSubtypes {
                        subject: subject.clone(),
                        subtypes,
                        keep_existing,
                    });
                }
                return finish_subject_static(ts, &subject, &condition, parts);
            }
        }
        ts.restore(st_cp);
    }

    // `<subj> lose(s) all land types and abilities` (`Alpine Moon`, `Lithoform Blight`)
    {
        let llt_cp = ts.checkpoint();
        if ts.eat_any_word(&["lose", "loses"])
            && ts.eat_phrase(&["all", "land", "types", "and", "abilities"])
        {
            let parts = vec![
                StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::LoseAllLandTypes,
                    condition: condition.clone(),
                },
                StaticAbility::RemoveAllAbilities {
                    subject: subject.clone(),
                    except_mana: false,
                },
            ];
            return finish_subject_static(ts, &subject, &condition, parts);
        }
        ts.restore(llt_cp);
    }
    // `<subj> lose(s) all abilities [except mana abilities]`
    {
        let lose_cp = ts.checkpoint();
        if ts.eat_any_word(&["lose", "loses"]) && ts.eat_phrase(&["all", "abilities"]) {
            let except_mana = super::eat_except_mana_abilities(ts);
            let mut parts = vec![StaticAbility::RemoveAllAbilities {
                subject: subject.clone(),
                except_mana,
            }];
            loop {
                let lcp = ts.checkpoint();
                let _ = ts.eat_comma();
                if ts.eat_any_phrase(&[
                    &["and", "have", "base", "power", "and", "toughness"],
                    &["and", "has", "base", "power", "and", "toughness"],
                ]) && let Some((power, toughness)) = ts.next_base_pt()
                {
                    parts.push(StaticAbility::SetBasePT {
                        subject: subject.clone(),
                        power,
                        toughness,
                    });
                    continue;
                }
                ts.restore(lcp);
                let lcp2 = ts.checkpoint();
                let _ = ts.eat_comma();
                if ts.eat_any_phrase(&[
                    &["and", "is", "a"],
                    &["and", "is", "an"],
                    &["and", "are"],
                    &["and", "becomes", "a"],
                    &["and", "becomes", "an"],
                ]) {
                    let (is_colorless, colors, subtypes, card_types) =
                        eat_colors_subtypes_types_and(ts, true);
                    if is_colorless || !colors.is_empty() {
                        parts.push(StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::SetColors {
                                colors,
                                keep_existing: false,
                            },
                            condition: condition.clone(),
                        });
                    }
                    if !subtypes.is_empty() || !card_types.is_empty() {
                        let keep = ts.eat_in_addition_to_other_types();
                        if !card_types.is_empty() {
                            parts.push(StaticAbility::SetCardTypes {
                                subject: subject.clone(),
                                card_types,
                                keep_existing: keep,
                            });
                        }
                        if !subtypes.is_empty() {
                            parts.push(StaticAbility::SetSubtypes {
                                subject: subject.clone(),
                                subtypes,
                                keep_existing: keep,
                            });
                        }
                    }
                    if ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
                        && let Some((power, toughness)) = ts.next_base_pt()
                    {
                        parts.push(StaticAbility::SetBasePT {
                            subject: subject.clone(),
                            power,
                            toughness,
                        });
                    } else if ts.eat_phrase(&[
                        "with",
                        "power",
                        "and",
                        "toughness",
                        "each",
                        "equal",
                        "to",
                    ]) && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        parts.push(StaticAbility::DynamicBasePT {
                            power: Some(val.clone()),
                            toughness: Some(val),
                        });
                    }
                    let _ = ts.eat_in_addition_to_other_types();
                    if parts.len() > 1 {
                        continue;
                    }
                }
                ts.restore(lcp2);
                let lcp3 = ts.checkpoint();
                let _ = ts.eat_comma();
                if eat_doesnt_untap_during_untap_step(ts, true) {
                    parts.push(StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::DoesntUntap,
                        condition: condition.clone(),
                    });
                    continue;
                }
                ts.restore(lcp3);
                break;
            }
            return finish_subject_static(ts, &subject, &condition, parts);
        }
        ts.restore(lose_cp);
    }

    // `<subj> [also] has/have ...`
    let has_verb = if ts.eat_any_word(&["has", "have"]) {
        true
    } else {
        let acp = ts.checkpoint();
        if ts.eat_word("also") && ts.eat_any_word(&["has", "have"]) {
            true
        } else {
            ts.restore(acp);
            false
        }
    };
    if has_verb {
        if ts.eat_phrase(&["all", "activated", "abilities", "of"]) {
            let source = if ts.eat_any_phrase(&[
                &["that", "card"],
                &["that", "creature"],
                &["the", "exiled", "card"],
                &["the", "last", "chosen", "card"],
            ]) {
                crate::v2::ir::ObjectFilter {
                    any_card: true,
                    ..Default::default()
                }
            } else {
                let _ = ts.eat_any_word(&["all", "each"]);
                parse_object_filter(ts)?
            };
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::CopyActivatedAbilities(source),
                    condition: condition.clone(),
                }],
            );
        }
        if ts.eat_phrase(&["the", "chosen", "creature", "type"])
            && ts.eat_in_addition_to_other_types()
        {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::AdditionalTypesChosen,
                condition,
            });
        }
        if ts.eat_phrase(&["base", "power", "and", "toughness"]) {
            if ts.eat_phrase(&["each", "equal", "to"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
            {
                return finish_subject_static(
                    ts,
                    &subject,
                    &condition,
                    vec![StaticAbility::DynamicBasePT {
                        power: Some(val.clone()),
                        toughness: Some(val),
                    }],
                );
            }
            if let Some((power, toughness)) = ts.next_base_pt() {
                let mut parts = vec![StaticAbility::SetBasePT {
                    subject: subject.clone(),
                    power,
                    toughness,
                }];
                if ts.eat_any_phrase(&[&["and", "are"], &["and", "is"]]) {
                    let mut subtypes = Vec::new();
                    while let Some(w) = ts.peek_word() {
                        if let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase()) {
                            ts.next_word();
                            subtypes.push(sub.to_string());
                            let _ = ts.eat_comma();
                            let _ = ts.eat_word("and");
                        } else {
                            break;
                        }
                    }
                    if !subtypes.is_empty() {
                        let keep_existing = ts.eat_in_addition_to_other_types();
                        parts.push(StaticAbility::SetSubtypes {
                            subject: subject.clone(),
                            subtypes,
                            keep_existing,
                        });
                    }
                }
                return finish_subject_static(ts, &subject, &condition, parts);
            }
            if ts.eat_word("x/x")
                || (ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("x"))
                    && matches!(
                        ts.peek_n(1).map(|t| &t.kind),
                        Some(crate::v2::lexer::TokenKind::Slash)
                    )
                    && matches!(
                        ts.peek_n(2).map(|t| &t.kind),
                        Some(crate::v2::lexer::TokenKind::Word(w)) if w.eq_ignore_ascii_case("x")
                    ))
            {
                if !ts.peek_word().is_none_or(|w| !w.eq_ignore_ascii_case("x")) {
                    ts.next_tok();
                    ts.next_tok();
                    ts.next_tok();
                }
                return finish_subject_static(
                    ts,
                    &subject,
                    &condition,
                    vec![StaticAbility::DynamicBasePT {
                        power: Some(ValueExpr::Var(crate::v2::ir::VarName::X)),
                        toughness: Some(ValueExpr::Var(crate::v2::ir::VarName::X)),
                    }],
                );
            }
        }
        if let Some(quoted) = ts.next_quoted() {
            let compiled = ts.compile_quoted_permanent_ability(quoted)?;
            let mut parts = vec![StaticAbility::GrantAbility {
                subject: subject.clone(),
                ability: Box::new(compiled),
                condition: condition.clone(),
            }];
            {
                let q2_cp = ts.checkpoint();
                if ts.eat_word("and")
                    && let Some(q2) = ts.next_quoted()
                    && let Some(st) = try_compile_quoted_grant(ts, q2, &subject, &condition, false)
                {
                    parts.push(st);
                } else {
                    ts.restore(q2_cp);
                }
            }
            return finish_subject_static(ts, &subject, &condition, parts);
        }
        // Avoid greedily consuming `and <kw> abilities ...` as a keyword
        let kw_limit = (ts.pos..ts.tokens.len().saturating_sub(2)).find(|&idx| {
            matches!(ts.tokens[idx].kind, crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("and"))
                && matches!(ts.tokens[idx + 2].kind, crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("abilities"))
        });
        let keywords = if let Some(lim) = kw_limit
            && lim > ts.pos
        {
            let mut sub = ts.sub_stream(&ts.tokens[ts.pos..lim], ts.stage);
            if let Ok((kws, _)) = parse_keyword_list(&mut sub)
                && sub.is_eof()
            {
                ts.commit_substream_eof(lim, &sub);
                kws
            } else {
                parse_keyword_list(ts)?.0
            }
        } else {
            parse_keyword_list(ts)?.0
        };
        let first_cond = if ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if") {
            Some(and_cond(condition.clone(), parse_static_condition(ts)?))
        } else {
            condition.clone()
        };
        let mut parts = vec![StaticAbility::GrantKeywords {
            subject: subject.clone(),
            keywords,
            condition: first_cond,
        }];
        loop {
            let hcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["and", "can't"])
                && let Ok(rule) = try_parse(ts, parse_cant_rule)
            {
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(hcp);
            {
                let kcp = ts.checkpoint();
                let _ = ts.eat_comma();
                let _ = ts.eat_word("and");
                let _ = ts.eat_any_word(&["has", "have"]);
                if let Ok((more_kws, _)) = try_parse(ts, parse_keyword_list)
                    && (ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if"))
                    && let Ok(c) = try_parse(ts, parse_static_condition)
                {
                    parts.push(StaticAbility::GrantKeywords {
                        subject: subject.clone(),
                        keywords: more_kws,
                        condition: Some(and_cond(condition.clone(), c)),
                    });
                    continue;
                }
                ts.restore(kcp);
            }
            {
                let qcp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if (had_comma || had_and)
                    && let Some(quoted) = ts.next_quoted()
                {
                    let cond_cp = ts.checkpoint();
                    let extra_cond = if ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if") {
                        if let Ok(c) = try_parse(ts, parse_static_condition) {
                            Some(and_cond(condition.clone(), c))
                        } else {
                            ts.restore(cond_cp);
                            condition.clone()
                        }
                    } else {
                        condition.clone()
                    };
                    if let Some(st) =
                        try_compile_quoted_grant(ts, quoted, &subject, &extra_cond, true)
                    {
                        parts.push(st);
                        continue;
                    }
                }
                ts.restore(qcp);
            }
            ts.restore(hcp);
            let lcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "loses", "all", "other", "abilities"],
                &["and", "lose", "all", "other", "abilities"],
                &["and", "it", "loses", "all", "other", "abilities"],
                &["and", "loses", "all", "abilities"],
                &["and", "lose", "all", "abilities"],
            ]) {
                let except_mana = super::eat_except_mana_abilities(ts);
                parts.push(StaticAbility::RemoveAllAbilities {
                    subject: subject.clone(),
                    except_mana,
                });
                continue;
            }
            ts.restore(lcp);
            if ts.eat_any_phrase(&[
                &[
                    "and", "can", "attack", "as", "though", "it", "didn't", "have", "defender",
                ],
                &[
                    "and", "can", "attack", "as", "though", "they", "didn't", "have", "defender",
                ],
            ]) {
                parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::CanAttackWithDefender,
                    condition: condition.clone(),
                });
                continue;
            }
            if ts.eat_any_phrase(&[
                &["and", "attack", "each", "combat", "if", "able"],
                &["and", "attacks", "each", "combat", "if", "able"],
            ]) {
                parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::MustAttack,
                    condition: condition.clone(),
                });
                continue;
            }
            break;
        }
        return finish_subject_static(ts, &subject, &condition, parts);
    }

    // `<subj> doesn't untap during its controller's untap step [and its activated abilities can't be activated]`
    if eat_doesnt_untap_during_untap_step(ts, false) {
        let mut parts = vec![StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: SubjectStaticRule::DoesntUntap,
            condition: condition.clone(),
        }];
        let acp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[
            &[
                "and",
                "its",
                "activated",
                "abilities",
                "can't",
                "be",
                "activated",
            ],
            &[
                "and",
                "their",
                "activated",
                "abilities",
                "can't",
                "be",
                "activated",
            ],
        ]) {
            let except_mana = super::eat_except_mana_abilities(ts);
            parts.push(StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana },
                condition,
            });
        } else {
            ts.restore(acp);
        }
        return Ok(wrap_compound(parts));
    }

    // `<subj> attacks or blocks / blocks / attacks each combat if able`
    if ts.eat_any_phrase(&[
        &["attacks", "or", "blocks", "each", "combat", "if", "able"],
        &["attack", "or", "block", "each", "combat", "if", "able"],
    ]) {
        return Ok(StaticAbility::Compound(vec![
            StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::MustAttack,
                condition: condition.clone(),
            },
            StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::AllMustBlock,
                condition,
            },
        ]));
    }
    if ts.eat_any_phrase(&[
        &["blocks", "each", "combat", "if", "able"],
        &["block", "each", "combat", "if", "able"],
    ]) {
        return Ok(StaticAbility::SubjectRule {
            subject,
            rule: SubjectStaticRule::AllMustBlock,
            condition,
        });
    }
    if ts.eat_any_phrase(&[
        &["attacks", "each", "combat", "if", "able"],
        &["attack", "each", "combat", "if", "able"],
        &["attacks", "each", "turn", "if", "able"],
        &["attack", "each", "turn", "if", "able"],
        &["also", "attacks", "if", "able"],
        &["also", "attack", "if", "able"],
        &["attacks", "if", "able"],
        &["attack", "if", "able"],
    ]) {
        let final_cond = if ts.eat_word("unless") {
            let u = ConditionExpr::Not(Box::new(parse_static_condition(ts)?));
            Some(and_cond(condition, u))
        } else {
            condition
        };
        return finish_subject_static(
            ts,
            &subject,
            &final_cond,
            vec![StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::MustAttack,
                condition: final_cond.clone(),
            }],
        );
    }

    // `<subj> can be the targets of spells and abilities you control as though they/it didn't have hexproof`
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "be", "the"])
            && ts.eat_any_word(&["targets", "target"])
            && ts.eat_word("of")
            && ts.eat_phrase(&["spells", "and", "abilities"])
            && ts.eat_word("you")
            && ts.eat_word("control")
            && ts.eat_phrase(&["as", "though"])
            && ts.eat_any_word(&["they", "it"])
            && ts.eat_phrase(&["didn't", "have", "hexproof"])
        {
            return Ok(StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule: RuleRestrictionKind::CanBeTargetedWithoutHexproof,
                condition,
            });
        }
        ts.restore(hcp);
    }

    // `<subj> can be blocked as though they/it didn't have (<kw> | those abilities | that ability)`
    {
        let ig_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &[
                "can", "be", "blocked", "as", "though", "they", "didn't", "have",
            ],
            &[
                "can", "be", "blocked", "as", "though", "it", "didn't", "have",
            ],
        ]) {
            if let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind) {
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::IgnoreKeywordForBlocking(kw),
                    condition,
                });
            }
            if (ts.eat_phrase(&["those", "abilities"]) || ts.eat_phrase(&["that", "ability"]))
                && let crate::v2::ir::SubjectRef::Group(ref flt)
                | crate::v2::ir::SubjectRef::All(ref flt)
                | crate::v2::ir::SubjectRef::Each(ref flt) = subject
            {
                let mut kws = flt.required_keywords.clone();
                for p in &flt.predicates {
                    if let crate::v2::ir::FilterPredicate::HasNamedAbility(kw) = p
                        && !kws.contains(kw)
                    {
                        kws.push(*kw);
                    }
                }
                if !kws.is_empty() {
                    let parts = kws
                        .into_iter()
                        .map(|kw| StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::IgnoreKeywordForBlocking(kw),
                            condition: condition.clone(),
                        })
                        .collect();
                    return Ok(super::wrap_compound(parts));
                }
            }
        }
        ts.restore(ig_cp);
    }

    // `<subj> can block creatures with <kw> as though they didn't have <kw> / as though it had <kw>`
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "block", "creatures", "with"])
            && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
            && ts.eat_any_phrase(&[
                &["as", "though", "they", "didn't", "have"],
                &["as", "though", "it", "had"],
            ])
            && try_parse(ts, crate::v2::filter::parse_keyword_kind).is_ok_and(|k2| k2 == kw)
        {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::IgnoreKeywordForBlocking(kw),
                condition,
            });
        }
        ts.restore(bcp);
    }

    // `<subj> can block only <flt>`
    if ts.eat_phrase(&["can", "block", "only"]) {
        let flt = parse_object_filter(ts)?;
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(subject),
            rule: RuleRestrictionKind::CanBlockOnly(Box::new(flt)),
            condition,
        });
    }

    // `<subj> can block any number of creatures`
    if ts.eat_phrase(&["can", "block", "any", "number", "of", "creatures"]) {
        return Ok(StaticAbility::SubjectRule {
            subject,
            rule: SubjectStaticRule::CanBlockAnyNumber,
            condition,
        });
    }

    // `<subj> can block an additional [<N>] creature(s) each combat`
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "block", "an", "additional"]) {
            let extra = ts
                .next_number(false)
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(1);
            if ts.eat_any_word(&["creature", "creatures"]) && ts.eat_phrase(&["each", "combat"]) {
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::CanBlockAdditional(extra),
                    condition,
                });
            }
        }
        ts.restore(bcp);
    }

    // `<subj> can be attached only to <flt>`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["can", "be", "attached", "only", "to"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Ok(flt) = try_parse(ts, parse_object_filter) {
                return Ok(StaticAbility::FilterRule {
                    filter: flt,
                    kind: crate::v2::ir::FilterStaticKind::AttachmentRestriction,
                });
            }
        }
        ts.restore(acp);
    }

    // `<subj> enter(s) tapped / untapped / under the control of an opponent`
    if ts.eat_any_phrase(&[&["enters", "untapped"], &["enter", "untapped"]]) {
        return Ok(StaticAbility::SubjectRule {
            subject,
            rule: SubjectStaticRule::EntersUntapped,
            condition,
        });
    }
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["enters", "under", "the", "control", "of"])
            && (ts.eat_phrase(&["an", "opponent", "of", "your", "choice"])
                || (matches!(
                    try_parse(ts, crate::v2::filter::parse_player_ref),
                    Ok(crate::v2::ir::PlayerRef::AnyOpponent)
                ) && ts.eat_phrase(&["of", "your", "choice"])))
        {
            return Ok(StaticAbility::GlobalFlag(
                StaticFlagKind::EntersUnderOpponentControl,
            ));
        }
        ts.restore(ocp);
    }
    if ts.eat_any_phrase(&[&["enters", "tapped"], &["enter", "tapped"]]) {
        let mut parts = vec![StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: SubjectStaticRule::EntersTapped,
            condition: condition.clone(),
        }];
        if eat_doesnt_untap_during_untap_step(ts, true) {
            parts.push(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::DoesntUntap,
                condition,
            });
        }
        return Ok(wrap_compound(parts));
    }
    if ts.eat_any_phrase(&[&["enters", "with"], &["enter", "with"]]) {
        let mut additional = ts.eat_phrase(&["an", "additional"]) || ts.eat_word("additional");
        let count_opt = if ts.eat_phrase(&["a", "number", "of"]) {
            None
        } else if ts.eat_any_word(&["a", "an"]) {
            Some(ValueExpr::Const(1))
        } else {
            Some(try_parse(ts, parse_value_expr).unwrap_or(ValueExpr::Const(1)))
        };
        if ts.eat_word("additional") {
            additional = true;
        }
        let kind = parse_counter_kind(ts)?;
        if ts.eat_any_word(&["counter", "counters"])
            && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
        {
            let count = if let Some(c) = count_opt {
                if let Some(scale) = opt(ts, parse_static_scale_expr) {
                    ValueExpr::Mul(Box::new(c), Box::new(scale))
                } else {
                    c
                }
            } else if ts.eat_phrase(&["equal", "to"]) {
                super::cond_ext::parse_static_value_expr(ts)?
            } else {
                return Err(ts.err("expected `equal to <val>` after `a number of counters`"));
            };
            // Optional `and as a <Subtype> in addition to its other types`
            let mut extra_sub: Option<StaticAbility> = None;
            {
                let m_cp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["and", "as", "a"], &["and", "as", "an"]])
                    && let Some(sub) = ts
                        .peek_word()
                        .and_then(|w| ts.vocab.lookup_subtype(&w.to_ascii_lowercase()))
                {
                    let sub_owned = sub.to_string();
                    ts.next_word();
                    let keep = ts.eat_in_addition_to_other_types();
                    extra_sub = Some(StaticAbility::SetSubtypes {
                        subject: subject.clone(),
                        subtypes: vec![sub_owned],
                        keep_existing: keep,
                    });
                } else {
                    ts.restore(m_cp);
                }
            }
            let final_cond = if ts.eat_word("if") {
                Some(and_cond(condition, parse_static_condition(ts)?))
            } else if ts.eat_word("unless") {
                Some(and_cond(
                    condition,
                    ConditionExpr::Not(Box::new(parse_static_condition(ts)?)),
                ))
            } else {
                condition
            };
            let base = StaticAbility::EntersWithCountersStatic {
                subject,
                kind,
                count,
                additional,
                condition: final_cond,
            };
            return Ok(if let Some(sub_st) = extra_sub {
                StaticAbility::Compound(vec![base, sub_st])
            } else {
                base
            });
        }
    }

    // `<subj> must be blocked if able`
    if ts.eat_phrase(&["must", "be", "blocked", "if", "able"]) {
        return finish_subject_static(
            ts,
            &subject,
            &condition,
            vec![StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::MustBeBlocked,
                condition: condition.clone(),
            }],
        );
    }

    // `<subj> can't attack unless <payer> <cost> [for each attacking creature]`
    {
        let ucp = ts.checkpoint();
        if ts.eat_phrase(&["can't", "attack", "unless"]) {
            let mut parsed_cost: Option<crate::v2::ir::Cost> = None;
            let pcp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["its", "controller", "pays"],
                &["their", "controller", "pays"],
                &["you", "pay"],
            ]) || ts.eat_word("you")
            {
                let lcp = ts.checkpoint();
                if let Ok(amt) = try_parse(ts, parse_value_expr)
                    && ts.eat_word("life")
                {
                    parsed_cost = Some(crate::v2::ir::Cost::PayLife(amt));
                } else {
                    ts.restore(lcp);
                    parsed_cost = try_parse(ts, crate::v2::cost::parse_cost_atom).ok();
                }
            } else {
                ts.restore(pcp);
                if ts.eat_any_phrase(&[
                    &["their", "controller", "sacrifices"],
                    &["its", "controller", "sacrifices"],
                ]) && let Ok(sac_flt) = try_parse(ts, parse_object_filter)
                {
                    let _ = ts.eat_phrase(&["of", "their", "choice"]);
                    parsed_cost = Some(crate::v2::ir::Cost::Sacrifice {
                        count: ValueExpr::Const(1),
                        filter: sac_flt,
                    });
                }
            }
            if let Some(cost) = parsed_cost {
                let per_creature = ts.eat_any_phrase(&[
                    &["for", "each", "of", "those", "creatures"],
                    &["for", "each", "attacking", "creature", "they", "control"],
                    &[
                        "for",
                        "each",
                        "creature",
                        "they",
                        "control",
                        "that's",
                        "attacking",
                    ],
                ]);
                return Ok(StaticAbility::AttackTax {
                    target: subject,
                    cost,
                    per_creature,
                });
            }
        }
        ts.restore(ucp);
    }

    // `<subj> can't attack <tgt> unless their/its controller pays <cost> [for each attacking creature]`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["can't", "attack"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("unless")
            && ts.eat_any_phrase(&[
                &["their", "controller", "pays"],
                &["its", "controller", "pays"],
            ])
        {
            let lcp = ts.checkpoint();
            let cost_opt = if let Ok(amt) = try_parse(ts, parse_value_expr)
                && ts.eat_word("life")
            {
                Some(crate::v2::ir::Cost::PayLife(amt))
            } else {
                ts.restore(lcp);
                try_parse(ts, crate::v2::cost::parse_cost_atom).ok()
            };
            if let Some(cost) = cost_opt {
                let (cost, scaled_per) = match cost {
                    crate::v2::ir::Cost::ScaledMana {
                        base,
                        scale:
                            crate::v2::ir::ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::ThatMany,
                            ),
                    } => (crate::v2::ir::Cost::Mana(base), true),
                    other => (other, false),
                };
                let per_creature = scaled_per
                    || ts.eat_any_phrase(&[
                        &["for", "each", "of", "those", "creatures"],
                        &["for", "each", "attacking", "creature", "they", "control"],
                    ])
                    || (ts.eat_phrase(&[
                        "for",
                        "each",
                        "creature",
                        "they",
                        "control",
                        "that's",
                        "attacking",
                    ]) && {
                        if ts.eat_word("you") {
                            let ocp = ts.checkpoint();
                            if ts.eat_word("or") {
                                let _ = ts.eat_word("a");
                                if !(ts.eat_any_word(&["planeswalker", "planeswalkers"])
                                    && ts.eat_phrase(&["you", "control"]))
                                {
                                    ts.restore(ocp);
                                }
                            }
                            true
                        } else {
                            let _ = ts.eat_word("a");
                            ts.eat_any_word(&["planeswalker", "planeswalkers"])
                                && ts.eat_phrase(&["you", "control"])
                        }
                    });
                return Ok(StaticAbility::AttackTax {
                    target,
                    cost,
                    per_creature,
                });
            }
        }
        ts.restore(acp);
    }

    // `<subj> [saddles Mounts and] crews Vehicles as though its power were <N> greater`
    {
        let vcp = ts.checkpoint();
        let _ = ts.eat_phrase(&["saddles", "mounts", "and"]);
        if ts.eat_phrase(&["crews", "vehicles", "as", "though", "its", "power", "were"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_word("greater")
        {
            return Ok(StaticAbility::GlobalFlag(StaticFlagKind::CrewPowerBonus(
                i32::from(n),
            )));
        }
        ts.restore(vcp);
    }

    // `<subj> lose[s] <keyword_list> [and can't have or gain <keyword_list>]`
    {
        let lkw_cp = ts.checkpoint();
        if ts.eat_any_word(&["lose", "loses"])
            && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            && !kws.is_empty()
        {
            let cant_gain = ts.eat_any_phrase(&[
                &["and", "can't", "have", "or", "gain"],
                &["and", "cannot", "have", "or", "gain"],
            ]) && try_parse(ts, parse_keyword_list).is_ok();
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: if cant_gain {
                        SubjectStaticRule::CantHaveOrGainKeywords(kws)
                    } else {
                        SubjectStaticRule::LoseKeywords(kws)
                    },
                    condition: condition.clone(),
                }],
            );
        }
        ts.restore(lkw_cp);
    }

    // `<subj> can't ... [as long as / if <cond>]`
    if ts.eat_word("can't") {
        let first_rule = parse_cant_rule(ts)?;
        let trailing_cond = if ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if") {
            Some(and_cond(condition.clone(), parse_static_condition(ts)?))
        } else {
            condition.clone()
        };
        let mut parts = vec![StaticAbility::RuleRestriction {
            subject: Some(subject.clone()),
            rule: first_rule,
            condition: trailing_cond,
        }];
        // `<subj> can't attack <tgt1> or block <tgt2>` (`Storm, Windrider`)
        {
            let ob_cp = ts.checkpoint();
            if ts.eat_phrase(&["or", "block"])
                && let Ok(blocked_subj) = try_parse(ts, parse_subject_ref)
            {
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule: RuleRestrictionKind::CantBlockSubject(Box::new(blocked_subj)),
                    condition: condition.clone(),
                });
            } else {
                ts.restore(ob_cp);
            }
        }
        loop {
            if ts.eat_phrase(&["and", "can't"]) {
                let next_rule = parse_cant_rule(ts)?;
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule: next_rule,
                    condition: condition.clone(),
                });
                continue;
            }
            let acp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "its", "activated", "abilities"],
                &["and", "their", "activated", "abilities"],
            ]) && ts.eat_phrase(&["can't", "be", "activated"])
            {
                let except_mana = super::eat_except_mana_abilities(ts);
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana },
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(acp);
            let hcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                && let Some(quoted) = ts.next_quoted()
                && let Some(st) = try_compile_quoted_grant(ts, quoted, &subject, &condition, false)
            {
                parts.push(st);
                continue;
            }
            ts.restore(hcp);
            let kcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
            {
                parts.push(StaticAbility::GrantKeywords {
                    subject: subject.clone(),
                    keywords,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(kcp);
            let lcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and", "loses"], &["and", "lose"]])
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            {
                parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::LoseKeywords(kws),
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(lcp);
            break;
        }
        return finish_subject_static(ts, &subject, &condition, parts);
    }

    Err(ts.err("expected static ability predicate"))
}
