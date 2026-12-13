//! Subject-headed static abilities (`<subj> gets +X/+Y`, `<subj> has <kws>`, `<subj> can't ...`, etc.) for `v2`.

use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_subject_ref,
};
use crate::v2::ir::{
    ConditionExpr, PlayerRef, RuleRestrictionKind, StaticAbility, StaticFlagKind, SubjectRef,
    SubjectStaticRule, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

use super::cond_ext::{
    parse_player_who_condition, parse_static_condition, parse_static_scale_expr,
};
use super::subject_rules_ext::{
    eat_all_nonlegendary_creature_names, eat_doesnt_untap_during_untap_step,
    eat_optional_named_static, finish_subject_static, parse_cant_rule, parse_cant_rule_list,
    parse_dynamic_protection_predicate, parse_extended_subject_predicate,
    parse_has_abilities_of_stickers, parse_must_be_blocked_rule, parse_static_subject_tail,
    try_compile_quoted_grant,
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
    use crate::v2::ir::PtDelta;
    use crate::v2::lexer::TokenKind;
    let cp = ts.checkpoint();
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(TokenKind::PtMod(PtDelta::PlusX, PtDelta::PlusY))
    ) {
        let _ = ts.next_tok();
        return true;
    }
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
    allow_second_chosen_result: bool,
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
    if ts.eat_phrase(&["the", "first", "chosen", "result"]) {
        return Some(ValueExpr::ChosenDieResult { index: 1 });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["the", "second", "chosen", "result"])
        || (allow_second_chosen_result
            && ts.eat_phrase(&["the", "second"])
            && (ts.is_eof()
                || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(crate::v2::lexer::TokenKind::Period)
                )))
    {
        return Some(ValueExpr::ChosenDieResult { index: 2 });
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
    let mut subject = if ts.eat_any_word(&["he", "she"]) {
        crate::v2::ir::SubjectRef::SelfObject
    } else {
        parse_subject_ref(ts)?
    };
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

    // Optional `controlled by players who <cond>` qualifier on a filter subject
    {
        let cbp_cp = ts.checkpoint();
        if ts.eat_phrase(&["controlled", "by", "players", "who"])
            && let Ok(who_cond) =
                try_parse(ts, |s| parse_player_who_condition(s, PlayerRef::ThatPlayer))
            && ts
                .peek_word()
                .is_some_and(|w| is_subject_predicate_verb(w, false))
        {
            if let crate::v2::ir::SubjectRef::Group(ref mut flt)
            | crate::v2::ir::SubjectRef::All(ref mut flt)
            | crate::v2::ir::SubjectRef::Each(ref mut flt) = subject
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::ControlledByPlayerMatching(
                        Box::new(who_cond),
                    ));
            }
        } else {
            ts.restore(cbp_cp);
        }
    }

    // Optional `of a type you noted for cards named <Name>` qualifier on a filter subject (`Paliano Vanguard`)
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["of", "a", "type", "you", "noted"])
            && let Some(name) = super::cond_ext::parse_cards_named_ref(ts)
            && ts
                .peek_word()
                .is_some_and(|w| is_subject_predicate_verb(w, false))
        {
            if let crate::v2::ir::SubjectRef::Group(ref mut flt)
            | crate::v2::ir::SubjectRef::All(ref mut flt)
            | crate::v2::ir::SubjectRef::Each(ref mut flt) = subject
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::OfNotedCharacteristic {
                        kind: crate::v2::ir::CharacteristicKind::CreatureType,
                        for_cards_named: Some(name),
                    });
            }
        } else {
            ts.restore(ncp);
        }
    }

    // `Lands of the first chosen type are the second chosen type.` (`Illusionary Terrain`)
    {
        let has_first_chosen = match &subject {
            crate::v2::ir::SubjectRef::Group(flt)
            | crate::v2::ir::SubjectRef::All(flt)
            | crate::v2::ir::SubjectRef::Each(flt) => flt
                .predicates
                .iter()
                .any(|p| matches!(p, crate::v2::ir::FilterPredicate::WithFirstChosenType)),
            _ => false,
        };
        if has_first_chosen && ts.eat_phrase(&["are", "the", "second", "chosen", "type"]) {
            return Ok(StaticAbility::LandsOfFirstChosenTypeAreSecond);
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
                && let Some(expr_x) = parse_xy_component_val(ts, false, false)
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
                let x_is_first_die = matches!(&expr_x, ValueExpr::ChosenDieResult { index: 1 });
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["and", "y", "is"])
                    && let Some(expr_y) = parse_xy_component_val(ts, x_refs_exiled, x_is_first_die)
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
        let (power, toughness) = if let Some(pt) = ts.next_pt_mod() {
            pt
        } else if let Some(p) = parse_signed_power_only_delta(ts) {
            (p, crate::v2::ir::PtDelta::Fixed(0))
        } else {
            return Err(ts.err("expected P/T modifier after `get(s)`"));
        };
        // `-X/-Y. If <cond>, X is <x_if>. Otherwise, X is <x_else>. Y is equal to <y1> or [to] <y2>, whichever is smaller.` (`Snowblind`)
        if matches!(
            (power, toughness),
            (
                crate::v2::ir::PtDelta::MinusX | crate::v2::ir::PtDelta::PlusX,
                crate::v2::ir::PtDelta::MinusY | crate::v2::ir::PtDelta::PlusY
            )
        ) {
            let sb_cp = ts.checkpoint();
            if let Some((x_cond, x_if, x_else)) = parse_conditional_x_binding(ts)
                && let Some(y_expr) = parse_y_min_binding(ts)
            {
                let base_pt = StaticAbility::ContinuousModifyPT {
                    subject: subject.clone(),
                    power,
                    toughness,
                    grant_keywords: Vec::new(),
                    scale: None,
                    condition: condition.clone(),
                };
                let with_y = StaticAbility::BindVariable {
                    var: crate::v2::ir::VarName::Y,
                    expr: y_expr,
                    inner: Box::new(base_pt),
                };
                let if_branch = StaticAbility::Conditional {
                    condition: x_cond.clone(),
                    inner: Box::new(StaticAbility::BindVariable {
                        var: crate::v2::ir::VarName::X,
                        expr: x_if,
                        inner: Box::new(with_y.clone()),
                    }),
                };
                let else_branch = StaticAbility::Conditional {
                    condition: ConditionExpr::Not(Box::new(x_cond)),
                    inner: Box::new(StaticAbility::BindVariable {
                        var: crate::v2::ir::VarName::X,
                        expr: x_else,
                        inner: Box::new(with_y),
                    }),
                };
                return Ok(StaticAbility::Compound(vec![if_branch, else_branch]));
            }
            ts.restore(sb_cp);
        }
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
                } else if ts.eat_phrase(&["protection", "from"])
                    && let Some(predicate) = parse_dynamic_protection_predicate(ts)
                {
                    extra_parts.push(StaticAbility::ProtectionFromDynamic {
                        subject: subject.clone(),
                        predicate,
                    });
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
                && let Ok(rules) = try_parse(ts, parse_cant_rule_list)
            {
                for rule in rules {
                    extra_parts.push(StaticAbility::RuleRestriction {
                        subject: Some(subject.clone()),
                        rule,
                        condition: condition.clone(),
                    });
                }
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
                if ts.eat_any_word(&["creature", "creatures"]) {
                    let had_combat_before = ts.eat_phrase(&["each", "combat"]);
                    let block_scale = opt(ts, parse_static_scale_expr);
                    let had_combat_after = !had_combat_before && ts.eat_phrase(&["each", "combat"]);
                    if had_combat_before || had_combat_after || block_scale.is_some() || ts.is_eof()
                    {
                        let rule = match block_scale {
                            Some(expr) if extra <= 1 => {
                                SubjectStaticRule::CanBlockAdditionalExpr(expr)
                            }
                            Some(expr) => {
                                SubjectStaticRule::CanBlockAdditionalExpr(ValueExpr::Mul(
                                    Box::new(ValueExpr::Const(i32::from(extra))),
                                    Box::new(expr),
                                ))
                            }
                            None => SubjectStaticRule::CanBlockAdditional(extra),
                        };
                        extra_parts.push(StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule,
                            condition: condition.clone(),
                        });
                        continue;
                    }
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
                &["and", "its", "activated", "abilities"],
                &["and", "their", "activated", "abilities"],
            ]) {
                let tap_only = super::eat_with_tap_in_cost(ts);
                if ts.eat_phrase(&["can't", "be", "activated"]) {
                    let rule = if tap_only {
                        RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated
                    } else {
                        let except_mana = super::eat_except_mana_abilities(ts);
                        RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana }
                    };
                    extra_parts.push(StaticAbility::RuleRestriction {
                        subject: Some(subject.clone()),
                        rule,
                        condition: condition.clone(),
                    });
                    continue;
                }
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
                let (colors, subtypes, card_types, supertypes) =
                    eat_colors_subtypes_types_comma_and(ts, true);
                if !subtypes.is_empty()
                    || !colors.is_empty()
                    || !card_types.is_empty()
                    || !supertypes.is_empty()
                {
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
                    if !supertypes.is_empty() {
                        extra_parts.push(StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::SetSupertypes {
                                supertypes,
                                keep_existing: true,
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
            let rcp10b = ts.checkpoint();
            let had_comma10b = ts.eat_comma();
            if (ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                || (had_comma10b && ts.eat_any_word(&["has", "have"])))
                && ts.eat_phrase(&["protection", "from"])
                && let Some(predicate) = parse_dynamic_protection_predicate(ts)
            {
                extra_parts.push(StaticAbility::ProtectionFromDynamic {
                    subject: subject.clone(),
                    predicate,
                });
                continue;
            }
            ts.restore(rcp10b);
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
        let max_cap = {
            let mcp = ts.checkpoint();
            if ts.eat_comma()
                && ts.eat_phrase(&["to", "a", "maximum", "of"])
                && let Some(max) = ts.next_number(false)
            {
                Some(max)
            } else {
                ts.restore(mcp);
                None
            }
        };
        parse_static_subject_tail(ts, &subject, &condition, &mut extra_parts);
        let has_no_extras = grant_keywords.is_empty()
            && scale.is_none()
            && extra_parts.is_empty()
            && max_cap.is_none();
        let raw_base = StaticAbility::ContinuousModifyPT {
            subject: subject.clone(),
            power,
            toughness,
            grant_keywords,
            scale,
            condition: condition.clone(),
        };
        let base = if let Some(max) = max_cap {
            StaticAbility::PtModifierMaxCap {
                inner: Box::new(raw_base),
                max,
            }
        } else {
            raw_base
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

    // `<subj> can attack players who <cond> as though it/they didn't have defender`
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "attack", "players", "who"])
            && let Some(at_idx) = (ts.pos..ts.tokens.len().saturating_sub(1)).find(|&idx| {
                matches!(
                    (&ts.tokens[idx].kind, &ts.tokens[idx + 1].kind),
                    (
                        crate::v2::lexer::TokenKind::Word(w1),
                        crate::v2::lexer::TokenKind::Word(w2),
                    ) if w1.eq_ignore_ascii_case("as") && w2.eq_ignore_ascii_case("though")
                )
            })
            && at_idx > ts.pos
        {
            let mut cond_ts = ts.sub_stream(&ts.tokens[ts.pos..at_idx], ts.stage);
            if let Ok(player_cond) =
                parse_player_who_condition(&mut cond_ts, PlayerRef::DefendingPlayer)
                && cond_ts.is_eof()
            {
                ts.commit_substream_eof(at_idx, &cond_ts);
                if ts.eat_any_phrase(&[
                    &["as", "though", "it", "didn't", "have", "defender"],
                    &["as", "though", "they", "didn't", "have", "defender"],
                ]) {
                    return finish_subject_static(
                        ts,
                        &subject,
                        &condition,
                        vec![StaticAbility::CanAttackPlayersAsThoughNoDefender {
                            subject: subject.clone(),
                            condition: player_cond,
                        }],
                    );
                }
            }
        }
        ts.restore(pcp);
    }

    // `<subj> can attack and block as though <subj> were on <battlefield>` (`Over My Dead Bodies`)
    {
        let ab_cp = ts.checkpoint();
        if ts.eat_phrase(&["can", "attack", "and", "block", "as", "though"])
            && ts.eat_any_word(&["they", "it"])
            && ts.eat_phrase(&["were", "on"])
            && let Ok(zref) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && zref.zone == crate::v2::ir::ZoneKind::Battlefield
        {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::CanAttackAndBlockAsThoughOnBattlefield,
                    condition: condition.clone(),
                }],
            );
        }
        ts.restore(ab_cp);
    }

    // `<subj> is/are on <battlefield> under their/its owner's control in addition to being in <library>` (`Yet Another Aether Vortex`)
    {
        let av_cp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"])
            && ts.eat_word("on")
            && let Ok(bf) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && bf.zone == crate::v2::ir::ZoneKind::Battlefield
            && ts.eat_word("under")
            && ts.eat_any_word(&["their", "its"])
            && ts.eat_phrase(&["owner's", "control"])
            && ts.eat_phrase(&["in", "addition", "to", "being", "in"])
            && let Ok(lib) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && lib.zone == crate::v2::ir::ZoneKind::Library
        {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::AlsoOnBattlefieldUnderOwnersControl,
                    condition: condition.clone(),
                }],
            );
        }
        ts.restore(av_cp);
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
            let keep_existing = ts.eat_any_phrase(&[
                &["in", "addition", "to", "its", "other", "colors"],
                &["in", "addition", "to", "their", "other", "colors"],
            ]);
            let rule = if keep_existing {
                SubjectStaticRule::IsChosenColorWithKeep {
                    keep_existing: true,
                }
            } else {
                SubjectStaticRule::IsChosenColor
            };
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule,
                condition,
            });
        }
        ts.restore(mcp);
        if ts.eat_any_phrase(&[
            &["is", "no", "longer", "snow"],
            &["are", "no", "longer", "snow"],
        ]) {
            return Ok(StaticAbility::SubjectNoLongerSnow(subject));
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

    // `<subj> is a copy of <source>` / `<subj> are copies of <source>`
    {
        let cp_copy = ts.checkpoint();
        if (ts.eat_phrase(&["is", "a", "copy", "of"]) || ts.eat_phrase(&["are", "copies", "of"]))
            && let Ok(source) = try_parse(ts, parse_subject_ref)
        {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::IsCopyOf {
                    subject: subject.clone(),
                    source,
                }],
            );
        }
        ts.restore(cp_copy);
    }

    // `<subj> is/are named <Name>`
    {
        let ncp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"]) {
            let mut named_parts = Vec::new();
            if eat_optional_named_static(ts, &subject, &mut named_parts) {
                return finish_subject_static(ts, &subject, &condition, named_parts);
            }
        }
        ts.restore(ncp);
    }

    // `<subj> is/are [a/an] <P>/<T> [colors] [subtypes] <types> [named <Name>] [with <kws>] [that are still lands | in addition to ...]`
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
                let _ = eat_optional_named_static(ts, &subject, &mut parts);
                let mut kws = Vec::new();
                if ts.eat_word("with")
                    && let Ok((k, _)) = try_parse(ts, parse_keyword_list)
                {
                    kws = k;
                }
                let _ = eat_optional_named_static(ts, &subject, &mut parts);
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
                if eat_optional_named_static(ts, &subject, &mut parts) {
                    has_rich_tail = true;
                }
                if ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
                    && let Some((power, toughness)) = ts.next_base_pt()
                {
                    has_rich_tail = true;
                    parts.push(StaticAbility::SetBasePT {
                        subject: subject.clone(),
                        power,
                        toughness,
                    });
                    let _ = eat_optional_named_static(ts, &subject, &mut parts);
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
                        subject: Some(subject.clone()),
                        power: Some(val.clone()),
                        toughness: Some(val),
                    });
                }
                {
                    let wcp = ts.checkpoint();
                    if ts.eat_word("with") {
                        if let Some(quoted) = ts.next_quoted() {
                            if let Some(st) =
                                try_compile_quoted_grant(ts, quoted, &subject, &condition, true)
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
                let mut keep_existing = ts.eat_in_addition_to_other_types();
                let mut explicit_loses_types = false;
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
                        let mut ate_abilities = false;
                        loop {
                            if ts.eat_word("abilities") {
                                ate_any = true;
                                ate_abilities = true;
                            } else if ts.eat_word("types")
                                || ts.eat_any_phrase(&[&["card", "types"], &["creature", "types"]])
                            {
                                ate_any = true;
                                explicit_loses_types = true;
                            } else {
                                break;
                            }
                            let _ = ts.eat_comma();
                            let _ = ts.eat_word("and");
                        }
                        if ate_any {
                            has_rich_tail = true;
                            if ate_abilities {
                                let except_mana = super::eat_except_mana_abilities(ts);
                                parts.push(StaticAbility::RemoveAllAbilities {
                                    subject: subject.clone(),
                                    except_mana,
                                });
                            }
                            continue;
                        }
                    }
                    ts.restore(tcp);
                    break;
                }
                // CR 205.1b: An effect stating an object is an "artifact creature" retains its
                // prior card types, supertypes, and subtypes unless it explicitly removes them.
                if !explicit_loses_types
                    && (card_types.0 & crate::ast::CardTypeMask::ARTIFACT.0) != 0
                    && (card_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
                {
                    keep_existing = true;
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

    // `<subj> is/are every [nonbasic|basic] land type [in addition to ...]` / `is/are every creature type`
    {
        let ev_cp = ts.checkpoint();
        if ts.eat_any_word(&["are", "is"]) && ts.eat_word("every") {
            if ts.eat_phrase(&["nonbasic", "land", "type"]) {
                let keep_existing = ts.eat_in_addition_to_other_types();
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::EveryNonbasicLandType { keep_existing },
                    condition,
                });
            }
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
                let _ = eat_optional_named_static(ts, &subject, &mut parts);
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
                            subject: Some(subject.clone()),
                            power: Some(val.clone()),
                            toughness: Some(val),
                        });
                    }
                    let qcp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Some(quoted) = ts.next_quoted()
                        && let Some(st) =
                            try_compile_quoted_grant(ts, quoted, &subject, &condition, true)
                    {
                        parts.push(st);
                    } else {
                        ts.restore(qcp);
                    }
                    let _ = ts.eat_in_addition_to_other_types();
                    let _ = eat_optional_named_static(ts, &subject, &mut parts);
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
        if ts.eat_phrase(&["each", "of", "the", "chosen", "abilities"]) {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::HasChosenAbilities,
                    condition: condition.clone(),
                }],
            );
        }
        {
            let pd_cp = ts.checkpoint();
            if ts.eat_phrase(&["protection", "from"])
                && let Some(predicate) = parse_dynamic_protection_predicate(ts)
            {
                return finish_subject_static(
                    ts,
                    &subject,
                    &condition,
                    vec![StaticAbility::ProtectionFromDynamic {
                        subject: subject.clone(),
                        predicate,
                    }],
                );
            }
            ts.restore(pd_cp);
        }
        if eat_all_nonlegendary_creature_names(ts) {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::HasAllNonlegendaryCreatureNames(
                    subject.clone(),
                )],
            );
        }
        {
            let ca_cp = ts.checkpoint();
            if ts.eat_phrase(&["all", "activated", "abilities", "of"]) {
                let source_opt = if ts.eat_any_phrase(&[
                    &["that", "card"],
                    &["that", "creature"],
                    &["the", "exiled", "card"],
                    &["the", "last", "chosen", "card"],
                ]) {
                    Some(crate::v2::ir::ObjectFilter {
                        any_card: true,
                        ..Default::default()
                    })
                } else {
                    let _ = ts.eat_any_word(&["all", "each"]);
                    try_parse(ts, parse_object_filter).ok()
                };
                if let Some(source) = source_opt {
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
            }
            ts.restore(ca_cp);
        }
        // `<subj> has the full text of <source> [and has the text "<ability>"]` (`Volrath's Shapeshifter`)
        {
            let ft_cp = ts.checkpoint();
            if ts.eat_phrase(&["the", "full", "text", "of"])
                && let Ok(source) = try_parse(ts, parse_subject_ref)
            {
                let extra_ability = {
                    let ecp = ts.checkpoint();
                    if ts.eat_phrase(&["and", "has", "the", "text"])
                        && let Some(quoted) = ts.next_quoted()
                        && let Ok(face) =
                            ts.compile_quoted_permanent_ability(quoted.trim_end_matches(','))
                    {
                        Some(Box::new(face))
                    } else {
                        ts.restore(ecp);
                        None
                    }
                };
                return Ok(StaticAbility::HasFullTextOf {
                    subject,
                    source,
                    extra_ability,
                });
            }
            ts.restore(ft_cp);
        }
        // `<subj> has the power, toughness, and creature types of the last <flt>. [It's still a/an <Subtype>.]` (`Duplicant`)
        {
            let st_cp = ts.checkpoint();
            if ts.eat_phrase(&["the", "power"]) && ts.eat_comma() && ts.eat_word("toughness") {
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["and", "creature", "types", "of"]) {
                    let last_only = ts.eat_phrase(&["the", "last"]);
                    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                        && !flt.is_empty()
                    {
                        let ex_cp = ts.checkpoint();
                        if ts.eat_phrase(&["exiled", "with"])
                            && (ts.eat_word("it") || ts.eat_tilde())
                        {
                            flt.flags = flt
                                .flags
                                .union(crate::v2::ir::FilterFlags::EXILED_WITH_SELF);
                        } else {
                            ts.restore(ex_cp);
                        }
                        let mut keep_subtypes = Vec::new();
                        let ks_cp = ts.checkpoint();
                        if ts.eat_period()
                            && ts.eat_any_phrase(&[
                                &["it's", "still", "a"],
                                &["it's", "still", "an"],
                            ])
                            && let Some(w) = ts.peek_word()
                            && let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
                        {
                            keep_subtypes.push(sub.to_string());
                            ts.next_word();
                        } else {
                            ts.restore(ks_cp);
                        }
                        return Ok(StaticAbility::HasStatsAndTypesOf {
                            subject,
                            source: crate::v2::ir::SubjectRef::Group(Box::new(flt)),
                            keep_subtypes,
                            last_only,
                        });
                    }
                }
            }
            ts.restore(st_cp);
        }
        // `<subj> has [all] abilities of ability stickers on (~|it|<flt1> [and <flt2>])` (`Clandestine Chameleon`, `Pin Collection`)
        if let Some(st) = parse_has_abilities_of_stickers(ts, &subject) {
            return finish_subject_static(ts, &subject, &condition, vec![st]);
        }
        // `<subj> has [all|each|the] [loyalty | activated and triggered | activated] abilities of <source>`
        {
            let ha_cp = ts.checkpoint();
            let _ = ts.eat_any_word(&["all", "each", "the"]);
            let scope_opt = if ts.eat_phrase(&["loyalty", "abilities", "of"])
                || ts.eat_phrase(&["loyalty", "ability", "of"])
            {
                Some(crate::v2::ir::AbilityCopyScope::LoyaltyOnly)
            } else if ts.eat_phrase(&["activated", "and", "triggered", "abilities", "of"]) {
                Some(crate::v2::ir::AbilityCopyScope::ActivatedAndTriggered)
            } else if ts.eat_phrase(&["activated", "abilities", "of"])
                || ts.eat_phrase(&["activated", "ability", "of"])
            {
                Some(crate::v2::ir::AbilityCopyScope::ActivatedOnly)
            } else if ts.eat_phrase(&["abilities", "of"]) {
                Some(crate::v2::ir::AbilityCopyScope::All)
            } else {
                None
            };
            if let Some(scope) = scope_opt {
                let source_opt = if ts
                    .eat_phrase(&["the", "exiled", "cards", "used", "to", "craft"])
                    && (ts.eat_word("it") || ts.eat_tilde())
                {
                    Some(crate::v2::ir::SubjectRef::ExiledCardsUsedToCraft)
                } else {
                    try_parse(ts, parse_subject_ref).ok()
                };
                if let Some(source) = source_opt {
                    let exclude_loyalty = ts.eat_phrase(&["except", "for", "loyalty", "abilities"]);
                    return finish_subject_static(
                        ts,
                        &subject,
                        &condition,
                        vec![StaticAbility::HasAbilitiesOf {
                            subject: subject.clone(),
                            source,
                            scope,
                            exclude_loyalty,
                        }],
                    );
                }
            }
            ts.restore(ha_cp);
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
                        subject: Some(subject.clone()),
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
                let _ = eat_optional_named_static(ts, &subject, &mut parts);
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
                        subject: Some(subject.clone()),
                        power: Some(ValueExpr::Var(crate::v2::ir::VarName::X)),
                        toughness: Some(ValueExpr::Var(crate::v2::ir::VarName::X)),
                    }],
                );
            }
        }
        // `<subj> has/have base power/toughness <N>` (single stat, composes with `and has "<quoted>"`)
        {
            let bs_cp = ts.checkpoint();
            let single_stat = if ts.eat_phrase(&["base", "power"]) {
                Some(crate::ast::StatKind::Power)
            } else if ts.eat_phrase(&["base", "toughness"]) {
                Some(crate::ast::StatKind::Toughness)
            } else {
                None
            };
            if let Some(stat) = single_stat
                && let Some(value) = ts.next_number(false)
            {
                return finish_subject_static(
                    ts,
                    &subject,
                    &condition,
                    vec![StaticAbility::BaseStatSingle {
                        subject: subject.clone(),
                        stat,
                        value,
                    }],
                );
            }
            ts.restore(bs_cp);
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
                &["and", "attack", "each", "turn", "if", "able"],
                &["and", "attacks", "each", "turn", "if", "able"],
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

    // `<subj> untap(s) during each [other] player's untap step` (`Horizon Boughs`)
    {
        let ucp = ts.checkpoint();
        if ts.eat_any_word(&["untap", "untaps"]) {
            if ts.eat_phrase(&["during", "each", "other", "player's", "untap", "step"]) {
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::UntapDuringEachOtherUntap,
                    condition,
                });
            }
            if ts.eat_phrase(&["during", "each", "player's", "untap", "step"]) {
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::UntapDuringEachPlayerUntap,
                    condition,
                });
            }
        }
        ts.restore(ucp);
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
        if ts.eat_phrase(&["and", "can't", "be", "beamed", "up"]) {
            parts.push(StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::CantBeBeamedUp,
                condition: condition.clone(),
            });
            return finish_subject_static(ts, &subject, &condition, parts);
        }
        ts.restore(acp);
        let acp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[
            &["and", "its", "activated", "abilities"],
            &["and", "their", "activated", "abilities"],
        ]) {
            let tap_only = super::eat_with_tap_in_cost(ts);
            if ts.eat_phrase(&["can't", "be", "activated"]) {
                let rule = if tap_only {
                    RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated
                } else {
                    let except_mana = super::eat_except_mana_abilities(ts);
                    RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana }
                };
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject),
                    rule,
                    condition,
                });
            } else {
                ts.restore(acp);
            }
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
                rule: SubjectStaticRule::MustBlockEachCombatIfAble,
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
            rule: SubjectStaticRule::MustBlockEachCombatIfAble,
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
    // `<subj> attack(s) <player> [you noted for cards named <Name>] each combat if able`
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["attack", "attacks"])
            && let Ok(mut target_player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["you", "noted"])
                && let Some(name) = super::cond_ext::parse_cards_named_ref(ts)
                && !name.is_empty()
            {
                target_player = PlayerRef::NotedPlayer;
            } else {
                ts.restore(ncp);
            }
            if ts.eat_phrase(&["each", "combat", "if", "able"]) {
                return finish_subject_static(
                    ts,
                    &subject,
                    &condition,
                    vec![StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::MustAttackPlayer(target_player),
                        condition: condition.clone(),
                    }],
                );
            }
        }
        ts.restore(acp);
    }

    // `<subj> can be the targets of spells and abilities [you control] as though they/it didn't have hexproof`
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "be", "the"])
            && ts.eat_any_word(&["targets", "target"])
            && ts.eat_phrase(&["of", "spells", "and", "abilities"])
        {
            let by_you = ts.eat_phrase(&["you", "control"]);
            if eat_as_though_no_hexproof(ts) {
                let rule = if by_you {
                    RuleRestrictionKind::CanBeTargetedWithoutHexproof
                } else {
                    RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
                        by: crate::v2::ir::PlayerRef::EachPlayer,
                        hexproof: true,
                        shroud: false,
                    }
                };
                return Ok(StaticAbility::RuleRestriction {
                    subject: Some(subject),
                    rule,
                    condition,
                });
            }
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

    // `<subj> can block <filter> as though (it|they|~) had <kw>`
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "block"])
            && let Ok(filter) = try_parse(ts, parse_object_filter)
            && (ts.eat_any_phrase(&[
                &["as", "though", "it", "had"],
                &["as", "though", "they", "had"],
            ]) || (ts.eat_phrase(&["as", "though"]) && ts.eat_tilde() && ts.eat_word("had")))
            && let Ok(keyword) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
        {
            return finish_subject_static(
                ts,
                &subject,
                &condition,
                vec![StaticAbility::BlockAsThoughKeyword {
                    subject: subject.clone(),
                    filter,
                    keyword,
                }],
            );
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

    // `<subj> can block an additional [<N>] creature(s) each combat [for each <expr>]`
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "block", "an", "additional"]) {
            let extra = ts
                .next_number(false)
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(1);
            if ts.eat_any_word(&["creature", "creatures"]) {
                let had_combat_before = ts.eat_phrase(&["each", "combat"]);
                let scale = opt(ts, parse_static_scale_expr);
                let had_combat_after = !had_combat_before && ts.eat_phrase(&["each", "combat"]);
                if had_combat_before || had_combat_after || scale.is_some() {
                    let rule = match scale {
                        Some(expr) if extra <= 1 => SubjectStaticRule::CanBlockAdditionalExpr(expr),
                        Some(expr) => SubjectStaticRule::CanBlockAdditionalExpr(ValueExpr::Mul(
                            Box::new(ValueExpr::Const(i32::from(extra))),
                            Box::new(expr),
                        )),
                        None => SubjectStaticRule::CanBlockAdditional(extra),
                    };
                    return Ok(StaticAbility::SubjectRule {
                        subject,
                        rule,
                        condition,
                    });
                }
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
    // `<filter> enter(s) as a copy of <source>`
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["enter", "as", "a", "copy", "of"],
            &["enters", "as", "a", "copy", "of"],
        ]) && let Ok(source) = try_parse(ts, parse_subject_ref)
        {
            let filter_opt = match subject.clone() {
                crate::v2::ir::SubjectRef::Group(f)
                | crate::v2::ir::SubjectRef::All(f)
                | crate::v2::ir::SubjectRef::Each(f) => Some(*f),
                _ => None,
            };
            if let Some(filter) = filter_opt {
                return Ok(StaticAbility::EntersAsCopyOfStatic { filter, source });
            }
        }
        ts.restore(ccp);
    }
    if ts.eat_any_phrase(&[
        &["enters", "the", "battlefield", "tapped"],
        &["enter", "the", "battlefield", "tapped"],
        &["enters", "tapped"],
        &["enter", "tapped"],
    ]) {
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
    if ts.eat_any_phrase(&[
        &["enters", "the", "battlefield", "with"],
        &["enter", "the", "battlefield", "with"],
        &["enters", "with"],
        &["enter", "with"],
    ]) {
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

    // `<subj> must be blocked [by <N> or more creatures | by <flt>] if able`
    if let Some(rule) = parse_must_be_blocked_rule(ts) {
        return finish_subject_static(
            ts,
            &subject,
            &condition,
            vec![StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule,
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

    // `<subj> [saddles Mounts and] crews Vehicles (as though its power were <N> greater | using its toughness rather than its power)`
    // and `<subj> stations permanents using its toughness rather than its power`
    {
        let vcp = ts.checkpoint();
        if ts.eat_phrase(&["stations", "permanents"]) && eat_using_toughness_not_power(ts) {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::UseToughnessForAction {
                    crew: false,
                    saddle: false,
                    station: true,
                },
                condition,
            });
        }
        ts.restore(vcp);
        // `<subj> [stations Spacecraft/permanents] [and] [saddles Mounts] [and] [crews Vehicles] as though its/his/her/their/~'s power were doubled|tripled`
        {
            let mut station = false;
            let mut station_spacecraft_only = false;
            let mut saddle = false;
            let mut crew = false;
            loop {
                let act_cp = ts.checkpoint();
                if !station && ts.eat_any_word(&["station", "stations"]) {
                    if ts.eat_word("spacecraft") {
                        station = true;
                        station_spacecraft_only = true;
                    } else if ts.eat_word("permanents") {
                        station = true;
                        station_spacecraft_only = false;
                    } else {
                        ts.restore(act_cp);
                        break;
                    }
                } else if !saddle
                    && ts.eat_any_word(&["saddle", "saddles"])
                    && ts.eat_word("mounts")
                {
                    saddle = true;
                } else if !crew && ts.eat_any_word(&["crew", "crews"]) && ts.eat_word("vehicles") {
                    crew = true;
                } else {
                    ts.restore(act_cp);
                    break;
                }
                let sep_cp = ts.checkpoint();
                if !(ts.eat_word("and")
                    || (ts.eat_comma() && {
                        ts.eat_word("and");
                        true
                    }))
                {
                    ts.restore(sep_cp);
                    break;
                }
            }
            if (station || saddle || crew)
                && ts.eat_phrase(&["as", "though"])
                && ((ts.eat_any_word(&["its", "his", "her", "their"])
                    && ts.eat_phrase(&["power", "were"]))
                    || (ts.eat_tilde() && ts.eat_phrase(&["'s", "power", "were"])))
            {
                let factor = if ts.eat_word("doubled") {
                    Some(2u8)
                } else if ts.eat_word("tripled") {
                    Some(3u8)
                } else {
                    None
                };
                if let Some(factor) = factor {
                    return Ok(StaticAbility::SubjectRule {
                        subject,
                        rule: SubjectStaticRule::PowerMultiplierForAction {
                            crew,
                            saddle,
                            station,
                            station_spacecraft_only,
                            factor,
                        },
                        condition,
                    });
                }
                if let Some(bonus) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                    && bonus > 0
                    && ts.eat_word("greater")
                {
                    return Ok(StaticAbility::SubjectRule {
                        subject,
                        rule: SubjectStaticRule::PowerBonusForAction {
                            crew,
                            saddle,
                            station,
                            station_spacecraft_only,
                            bonus,
                        },
                        condition,
                    });
                }
            }
            ts.restore(vcp);
        }
        let saddle = eat_saddles_mounts_and(ts);
        if ts.eat_phrase(&["crews", "vehicles"]) && eat_using_toughness_not_power(ts) {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::UseToughnessForAction {
                    crew: true,
                    saddle,
                    station: false,
                },
                condition,
            });
        }
        ts.restore(vcp);
    }

    if let Some(w2) = parse_wave2_subject_predicate(ts, &subject, &condition) {
        return Ok(w2);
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
        let first_rules = parse_cant_rule_list(ts)?;
        let first_had_own_cond = ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if");
        let trailing_cond = if first_had_own_cond {
            Some(and_cond(condition.clone(), parse_static_condition(ts)?))
        } else {
            condition.clone()
        };
        let mut parts: Vec<StaticAbility> = first_rules
            .into_iter()
            .map(|rule| StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule,
                condition: trailing_cond.clone(),
            })
            .collect();
        // `<subj> can't attack <tgt1> or block <tgt2>`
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
                let next_rules = parse_cant_rule_list(ts)?;
                let next_cond = if first_had_own_cond
                    && (ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if"))
                {
                    Some(and_cond(condition.clone(), parse_static_condition(ts)?))
                } else {
                    condition.clone()
                };
                for next_rule in next_rules {
                    parts.push(StaticAbility::RuleRestriction {
                        subject: Some(subject.clone()),
                        rule: next_rule,
                        condition: next_cond.clone(),
                    });
                }
                continue;
            }
            let acp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "its", "activated", "abilities"],
                &["and", "their", "activated", "abilities"],
            ]) {
                let tap_only = super::eat_with_tap_in_cost(ts);
                if ts.eat_phrase(&["can't", "be", "activated"]) {
                    let rule = if tap_only {
                        RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated
                    } else {
                        let except_mana = super::eat_except_mana_abilities(ts);
                        RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana }
                    };
                    parts.push(StaticAbility::RuleRestriction {
                        subject: Some(subject.clone()),
                        rule,
                        condition: condition.clone(),
                    });
                    continue;
                }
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

fn eat_as_though_no_hexproof(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["as", "though"])
        && ts.eat_any_word(&["they", "it"])
        && ts.eat_phrase(&["didn't", "have", "hexproof"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_saddles_mounts_and(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["saddles", "mounts", "and"])
}

fn eat_using_toughness_not_power(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&[
        "using",
        "its",
        "toughness",
        "rather",
        "than",
        "its",
        "power",
    ])
}

fn eat_during_each_of_your_turns(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["during", "each", "of", "your", "turns"])
}

fn eat_rather_than_once(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["rather", "than", "once"])
}

fn eat_power_were_positive(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if (ts.eat_any_word(&["its", "his", "her"]) || (ts.eat_tilde() && ts.eat_word("'s")))
        && ts.eat_phrase(&["power", "were", "positive"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_opponents_and_their_planeswalkers(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["your", "opponents", "and", "planeswalkers"])
        && ts.eat_phrase(&["your", "opponents", "control"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_as_though_creatures_had_haste(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["as", "though", "those", "creatures", "had", "haste"],
        &["as", "though", "they", "had", "haste"],
    ])
}

fn parse_wave2_subject_predicate(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // `<subj> can attack your opponents and planeswalkers your opponents control as though those creatures had haste`
    if ts.eat_phrase(&["can", "attack"])
        && eat_opponents_and_their_planeswalkers(ts)
        && eat_as_though_creatures_had_haste(ts)
    {
        return Some(StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: SubjectStaticRule::CanAttackOpponentsAsThoughHaste,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `Tapped creatures you control can block as though they were untapped`
    if ts.eat_phrase(&["can", "block", "as", "though", "they", "were", "untapped"]) {
        return Some(StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: SubjectStaticRule::CanBlockAsThoughUntapped,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `Creatures you control can boast twice during each of your turns rather than once`
    if ts.eat_phrase(&["can", "boast", "twice"])
        && eat_during_each_of_your_turns(ts)
        && eat_rather_than_once(ts)
    {
        return Some(StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: SubjectStaticRule::BoastTwicePerTurn,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `~ assigns combat damage as though ~'s/his/its power were positive`
    if ts.eat_any_word(&["assigns", "assign"])
        && ts.eat_phrase(&["combat", "damage", "as", "though"])
        && eat_power_were_positive(ts)
    {
        return Some(StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: SubjectStaticRule::AssignDamageAsPositivePower,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    None
}

fn parse_conditional_x_binding(
    ts: &mut TokenStream<'_>,
) -> Option<(ConditionExpr, ValueExpr, ValueExpr)> {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_word("if")
        && let Ok(x_cond) = try_parse(ts, parse_static_condition)
        && ts.eat_comma()
        && ts.eat_phrase(&["x", "is"])
        && let Ok(x_if) = try_parse(ts, super::cond_ext::parse_static_value_expr)
        && ts.eat_period()
        && ts.eat_word("otherwise")
        && ts.eat_comma()
        && ts.eat_phrase(&["x", "is"])
        && let Ok(x_else) = try_parse(ts, super::cond_ext::parse_static_value_expr)
    {
        return Some((x_cond, x_if, x_else));
    }
    ts.restore(cp);
    None
}

fn parse_signed_power_only_delta(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::PtDelta> {
    let cp = ts.checkpoint();
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(crate::v2::lexer::TokenKind::Plus)
    ) {
        ts.next_tok();
        if let Some(n) = ts.next_number(false)
            && let Ok(n16) = i16::try_from(n)
            && ts.eat_word("power")
        {
            return Some(crate::v2::ir::PtDelta::Fixed(n16));
        }
    }
    ts.restore(cp);
    None
}

fn parse_y_min_binding(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_phrase(&["y", "is", "equal", "to"])
        && let Ok(y1) = try_parse(ts, super::cond_ext::parse_static_value_expr)
        && ts.eat_word("or")
    {
        let _ = ts.eat_word("to");
        if let Ok(y2) = try_parse(ts, super::cond_ext::parse_static_value_expr)
            && ts.eat_comma()
            && ts.eat_phrase(&["whichever", "is", "smaller"])
        {
            return Some(ValueExpr::Min(Box::new(y1), Box::new(y2)));
        }
    }
    ts.restore(cp);
    None
}
