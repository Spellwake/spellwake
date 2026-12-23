//! Extended subject-headed static ability predicates, tail combinators, and `can't` restrictions.

use crate::ast::ColorMask;
use crate::v2::filter::{
    parse_keyword_kind, parse_keyword_list, parse_object_filter, parse_subject_ref,
};
use crate::v2::ir::{
    ConditionExpr, KeywordKind, KeywordSpec, ObjectFilter, ObjectStateKind, PlayerRef,
    RuleRestrictionKind, StaticAbility, SubjectRef, SubjectStaticRule, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

use super::cond_ext::{parse_static_condition, parse_static_scale_expr};
use super::wrap_compound;

pub(super) fn parse_has_abilities_of_stickers(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    let _ = ts.eat_word("all");
    let _ = ts.eat_word("the");
    if ts.eat_phrase(&["abilities", "of", "ability", "stickers", "on"]) {
        if ts.eat_tilde() || ts.eat_word("it") {
            return Some(StaticAbility::HasAbilitiesOfStickers {
                subject: subject.clone(),
                filter: None,
            });
        }
        if let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            let acp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(flt2) = try_parse(ts, parse_object_filter)
                && !flt2.is_empty()
            {
                flt = ObjectFilter {
                    predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(vec![flt, flt2])],
                    ..Default::default()
                };
            } else {
                ts.restore(acp);
            }
            return Some(StaticAbility::HasAbilitiesOfStickers {
                subject: subject.clone(),
                filter: Some(Box::new(flt)),
            });
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn eat_optional_named_static(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    parts: &mut Vec<StaticAbility>,
) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("named")
        && let Some(name) = super::cond_ext::parse_card_name_words(ts)
    {
        parts.push(StaticAbility::SetNameStatic {
            subject: subject.clone(),
            name,
        });
        return true;
    }
    ts.restore(cp);
    false
}

pub(super) fn eat_all_nonlegendary_creature_names(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["all", "names", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.forbidden_supertypes.0 & crate::ast::SupertypeMask::LEGENDARY.0) != 0
        && ((flt.any_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
            || (flt.all_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0)
    {
        let _ = ts.eat_any_phrase(&[
            &["in", "addition", "to", "its", "name"],
            &["in", "addition", "to", "their", "names"],
        ]);
        return true;
    }
    ts.restore(cp);
    false
}

pub(super) fn finish_subject_static(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    condition: &Option<ConditionExpr>,
    mut parts: Vec<StaticAbility>,
) -> PResult<StaticAbility> {
    parse_static_subject_tail(ts, subject, condition, &mut parts);
    Ok(wrap_compound(parts))
}

pub(super) fn try_compile_quoted_grant(
    ts: &TokenStream<'_>,
    quoted: &str,
    subject: &SubjectRef,
    condition: &Option<ConditionExpr>,
    trim_comma: bool,
) -> Option<StaticAbility> {
    let text = if trim_comma {
        quoted.trim_end_matches(',')
    } else {
        quoted
    };
    ts.compile_quoted_permanent_ability(text)
        .ok()
        .map(|ability| StaticAbility::GrantAbility {
            subject: subject.clone(),
            ability: Box::new(ability),
            condition: condition.clone(),
        })
}

pub(super) fn eat_doesnt_untap_during_untap_step(ts: &mut TokenStream<'_>, with_and: bool) -> bool {
    let cp = ts.checkpoint();
    let head = if with_and {
        ts.eat_any_phrase(&[
            &["and", "doesn't", "untap", "during"],
            &["and", "don't", "untap", "during"],
        ])
    } else {
        ts.eat_any_phrase(&[
            &["doesn't", "untap", "during"],
            &["don't", "untap", "during"],
        ])
    };
    if head
        && ts.eat_any_phrase(&[
            &["its", "controller's", "untap", "step"],
            &["their", "controllers'", "untap", "steps"],
            &["their", "untap", "step"],
            &["your", "untap", "step"],
        ])
    {
        return true;
    }
    ts.restore(cp);
    false
}

/// Parse extended subject-headed static predicates that have exact IR representations.
pub(super) fn parse_extended_subject_predicate(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    condition: &Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    let cp = ts.checkpoint();

    // 1. `<subj> can only attack or block alone` / `can only block alone` / `can only attack alone`
    if ts.eat_phrase(&["can", "only", "attack", "or", "block", "alone"]) {
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(subject.clone()),
            rule: RuleRestrictionKind::CanOnlyAttackOrBlockAlone,
            condition: condition.clone(),
        });
    }
    if ts.eat_phrase(&["can", "only", "block", "alone"]) {
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(subject.clone()),
            rule: RuleRestrictionKind::CanOnlyBlockAlone,
            condition: condition.clone(),
        });
    }
    if ts.eat_phrase(&["can", "only", "attack", "alone"]) {
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(subject.clone()),
            rule: RuleRestrictionKind::CantAttackUnless(Box::new(ConditionExpr::SubjectState {
                subject: Box::new(SubjectRef::SelfObject),
                state: ObjectStateKind::AttackingAlone,
            })),
            condition: condition.clone(),
        });
    }

    // 2. `<subj> has/have base power and toughness P/T, <kws> [, and "<quoted>"]`
    if ts.eat_any_word(&["has", "have"]) {
        let bp_cp = ts.checkpoint();
        if ts.eat_phrase(&["base", "power", "and", "toughness"])
            && let Some((power, toughness)) = ts.next_base_pt()
        {
            let mut parts = vec![StaticAbility::SetBasePT {
                subject: subject.clone(),
                power,
                toughness,
            }];
            loop {
                let t_cp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if !had_comma && !had_and {
                    ts.restore(t_cp);
                    break;
                }
                if let Some(quoted) = ts.next_quoted() {
                    if let Some(st) = try_compile_quoted_grant(ts, quoted, subject, condition, true)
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
                ts.restore(t_cp);
                break;
            }
            if parts.len() > 1 {
                return finish_subject_static(ts, subject, condition, parts);
            }
        }
        ts.restore(bp_cp);
    }
    ts.restore(cp);

    // 3. `<subj> gain(s) <kw_spec> as you cast them`
    if ts.eat_any_word(&["gain", "gains"])
        && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
        && ts.eat_phrase(&["as", "you", "cast", "them"])
    {
        return Ok(StaticAbility::GrantKeywords {
            subject: subject.clone(),
            keywords,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // 4. `Enchanted library is an artifact creature on the battlefield with power and toughness each equal to the number of cards in it. [It's still a library.]` (`Animate Library`)
    if *subject == SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::EnchantedLibrary)
        && ts.eat_word("is")
    {
        let _ = ts.eat_any_word(&["a", "an"]);
        let (types, _, _) = crate::v2::clause::eat_type_color_subtype_run(ts, false, false, false);
        if !types.is_empty() && parse_animated_library_pt_tail(ts) {
            let kcp = ts.checkpoint();
            let keeps_library =
                ts.eat_period() && ts.eat_phrase(&["it's", "still", "a", "library"]);
            if !keeps_library {
                ts.restore(kcp);
            }
            return Ok(super::player_rules::wrap_optional_cond(
                StaticAbility::AnimateLibrary {
                    subject: subject.clone(),
                    types,
                    on_battlefield: true,
                    pt: ValueExpr::Count(Box::new(ObjectFilter {
                        any_card: true,
                        zones: vec![crate::v2::ir::ZoneRef {
                            zone: crate::v2::ir::ZoneKind::Library,
                            owner: crate::v2::ir::ZoneOwner::You,
                        }],
                        ..Default::default()
                    })),
                    keeps_library,
                },
                condition.clone(),
            ));
        }
    }
    ts.restore(cp);

    // 5. `<subj> can block` (`Siege Elemental`: `Tapped creatures can block.`)
    if ts.eat_phrase(&["can", "block"]) && (ts.is_eof() || ts.eat_period()) {
        return Ok(super::player_rules::wrap_optional_cond(
            StaticAbility::CanBlock(subject.clone()),
            condition.clone(),
        ));
    }
    ts.restore(cp);

    // 6. `<subj> are tokens` (`Intangible Vibes`: `All creatures are tokens.`)
    if ts.eat_any_phrase(&[&["are", "tokens"], &["is", "a", "token"]]) {
        return Ok(super::player_rules::wrap_optional_cond(
            StaticAbility::ObjectsAreTokens(subject.clone()),
            condition.clone(),
        ));
    }
    ts.restore(cp);

    // 7. `<subj> assigns combat damage equal to its mana value rather than its power` (`Narod, the Beige Flower`)
    if ts.eat_any_word(&["assign", "assigns"])
        && ts.eat_phrase(&["combat", "damage", "equal", "to"])
        && parse_mana_value_rather_than_power(ts)
    {
        return Ok(StaticAbility::SubjectRule {
            subject: subject.clone(),
            rule: crate::v2::ir::SubjectStaticRule::AssignDamageByManaValue,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // 8. `<subj> counts as <N> <filter> for spells and effects that count the number of <filter2>` (`Five Kids in a Trenchcoat`)
    if ts.eat_phrase(&["counts", "as"])
        && let Some(n) = ts.next_number(false)
        && let Ok(count) = u16::try_from(n)
        && let Ok(as_flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&[
            "for", "spells", "and", "effects", "that", "count", "the", "number", "of",
        ])
        && let Ok(counted_flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(super::player_rules::wrap_optional_cond(
            StaticAbility::CountsAsMultipleObjects {
                subject: subject.clone(),
                count,
                as_filter: Box::new(as_flt),
                counted_filter: Box::new(counted_flt),
            },
            condition.clone(),
        ));
    }
    ts.restore(cp);

    Err(ts.err("not an extended subject predicate"))
}

/// Shared tail combinator for subject-headed static abilities:
/// chains `[, ] [and] has/have "<quoted>"`, `[, ] [and] has/have <kws>`,
/// `[, ] [and] can't <rule>`, `[, ] [and] [it] loses all [other] abilities`,
/// and `[, ] [and] is/are [a/an] <colors/subtypes/types> [in addition to ...]` onto `parts`.
pub(super) fn parse_static_subject_tail(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    condition: &Option<ConditionExpr>,
    parts: &mut Vec<StaticAbility>,
) {
    loop {
        let cp = ts.checkpoint();
        let prev_quoted = ts
            .pos
            .checked_sub(1)
            .and_then(|idx| ts.tokens.get(idx))
            .and_then(|t| match t.kind {
                crate::v2::lexer::TokenKind::Quoted(q) => Some(q.trim_end()),
                _ => None,
            });
        // Sentence-ending quoted ability followed by `It's a/an <Sub> in addition to its other types.`
        if prev_quoted.is_some_and(|q| q.ends_with('.'))
            && ts.eat_any_phrase(&[&["it's", "a"], &["it's", "an"]])
            && let Some(w) = ts.peek_word()
            && let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
        {
            let sub = sub.to_string();
            ts.next_word();
            if ts.eat_in_addition_to_other_types() {
                parts.push(StaticAbility::SetSubtypes {
                    subject: subject.clone(),
                    subtypes: vec![sub],
                    keep_existing: true,
                });
                continue;
            }
            ts.restore(cp);
        }
        let had_comma = ts.eat_comma() || prev_quoted.is_some_and(|q| q.ends_with(','));
        let had_and = ts.eat_word("and");
        if !had_comma && !had_and {
            ts.restore(cp);
            break;
        }
        // `[it/they] gain(s) "<quoted>"`
        if (ts.eat_any_phrase(&[&["they", "gain"], &["it", "gains"]])
            || ts.eat_any_word(&["gain", "gains"]))
            && let Some(quoted) = ts.next_quoted()
            && let Some(st) = try_compile_quoted_grant(ts, quoted, subject, condition, true)
        {
            parts.push(st);
            continue;
        }
        ts.restore(cp);
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        // `[it/they] has/have ...`
        {
            let has_cp = ts.checkpoint();
            let _ = ts.eat_any_word(&["it", "they"]);
            if ts.eat_any_word(&["has", "have"]) {
                if let Some(st) = parse_has_abilities_of_stickers(ts, subject) {
                    parts.push(st);
                    continue;
                }
                if eat_all_nonlegendary_creature_names(ts) {
                    parts.push(StaticAbility::HasAllNonlegendaryCreatureNames(
                        subject.clone(),
                    ));
                    continue;
                }
                let bp_cp = ts.checkpoint();
                if ts.eat_phrase(&["base", "power", "and"]) {
                    let _ = ts.eat_word("base");
                    if ts.eat_phrase(&["toughness", "each", "equal", "to"])
                        && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        parts.push(StaticAbility::DynamicBasePT {
                            subject: Some(subject.clone()),
                            power: Some(val.clone()),
                            toughness: Some(val),
                        });
                        continue;
                    }
                }
                ts.restore(bp_cp);
                {
                    let bs_cp = ts.checkpoint();
                    let stat_opt = if ts.eat_phrase(&["base", "power"]) {
                        Some(crate::ast::StatKind::Power)
                    } else if ts.eat_phrase(&["base", "toughness"]) {
                        Some(crate::ast::StatKind::Toughness)
                    } else {
                        None
                    };
                    if let Some(stat) = stat_opt
                        && let Some(value) = ts.next_number(false)
                    {
                        parts.push(StaticAbility::BaseStatSingle {
                            subject: subject.clone(),
                            stat,
                            value,
                        });
                        continue;
                    }
                    ts.restore(bs_cp);
                }
                if let Some(quoted) = ts.next_quoted() {
                    if let Some(st) = try_compile_quoted_grant(ts, quoted, subject, condition, true)
                    {
                        parts.push(st);
                        continue;
                    }
                } else if let Ok((keywords, _)) = try_parse(ts, parse_keyword_list) {
                    parts.push(StaticAbility::GrantKeywords {
                        subject: subject.clone(),
                        keywords,
                        condition: condition.clone(),
                    });
                    continue;
                }
            }
            ts.restore(has_cp);
        }
        // `[it/they] loses/lose all creature types` (`Curse of Conformity`)
        {
            let lose_ct_cp = ts.checkpoint();
            let _ = ts.eat_any_word(&["it", "they"]);
            if ts.eat_any_word(&["loses", "lose"]) && ts.eat_phrase(&["all", "creature", "types"]) {
                parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::LoseAllCreatureTypes,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(lose_ct_cp);
        }
        // `[it/they] loses/lose <kws>` (distinct from `loses all ...`)
        {
            let lose_cp = ts.checkpoint();
            let _ = ts.eat_any_word(&["it", "they"]);
            if ts.eat_any_word(&["loses", "lose"])
                && !ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("all"))
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            {
                parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::LoseKeywords(kws),
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(lose_cp);
        }
        // Bare quoted ability after `,` or `and`
        if let Some(quoted) = ts.next_quoted()
            && let Some(st) = try_compile_quoted_grant(ts, quoted, subject, condition, true)
        {
            parts.push(st);
            continue;
        }
        ts.restore(cp);
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        // `its name and creature type are the last chosen name and creature type`
        if eat_name_and_creature_type_last_chosen(ts) {
            parts.push(StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::SetNameAndCreatureTypeLastChosen,
                condition: condition.clone(),
            });
            continue;
        }
        // `can only attack or block alone` / `can only block alone` / `can only attack alone`
        if ts.eat_phrase(&["can", "only", "attack", "or", "block", "alone"]) {
            parts.push(StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::CanOnlyAttackOrBlockAlone,
                condition: condition.clone(),
            });
            continue;
        }
        if ts.eat_phrase(&["can", "only", "block", "alone"]) {
            parts.push(StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::CanOnlyBlockAlone,
                condition: condition.clone(),
            });
            continue;
        }
        if ts.eat_phrase(&["can", "only", "attack", "alone"]) {
            parts.push(StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::CantAttackUnless(Box::new(
                    ConditionExpr::SubjectState {
                        subject: Box::new(SubjectRef::SelfObject),
                        state: ObjectStateKind::AttackingAlone,
                    },
                )),
                condition: condition.clone(),
            });
            continue;
        }
        // `can block or be blocked only by <filter>` (`Over My Dead Bodies`)
        if ts.eat_phrase(&["can", "block", "or", "be", "blocked", "only", "by"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            parts.push(StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::CanBlockOrBeBlockedOnlyBy(Box::new(flt)),
                condition: condition.clone(),
            });
            continue;
        }
        // `can attack as though it/they didn't have defender`
        if ts.eat_phrase(&[
            "can", "attack", "as", "though", "it", "didn't", "have", "defender",
        ]) || ts.eat_phrase(&[
            "can", "attack", "as", "though", "they", "didn't", "have", "defender",
        ]) {
            parts.push(StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::CanAttackWithDefender,
                condition: condition.clone(),
            });
            continue;
        }
        // `can block creatures with <kw> [abilities] as though they didn't have <kw | those abilities>`
        if ts.eat_phrase(&["can", "block", "creatures", "with"])
            && let Ok(kw) = try_parse(ts, parse_keyword_kind)
        {
            let _ = ts.eat_word("abilities");
            if ts.eat_phrase(&["as", "though", "they", "didn't", "have"])
                && (ts.eat_phrase(&["those", "abilities"])
                    || try_parse(ts, parse_keyword_kind).is_ok_and(|k2| k2 == kw))
            {
                parts.push(StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::IgnoreKeywordForBlocking(kw),
                    condition: condition.clone(),
                });
                continue;
            }
        }
        ts.restore(cp);
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        // Trailing `[, ] [and] equip [<subtype|type>] {M}` after `"<quoted>"`
        // Guard against hijacking `and equip abilities you activate cost ...` (`Nahiri, Storm of Stone`).
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("equip"))
            && !ts.peek_phrase(&["equip", "abilities"])
        {
            if let Ok((keywords, _)) = try_parse(ts, parse_keyword_list) {
                parts.push(StaticAbility::GrantKeywords {
                    subject: subject.clone(),
                    keywords,
                    condition: condition.clone(),
                });
                continue;
            }
            let eq_cp = ts.checkpoint();
            if ts.eat_word("equip") {
                let eq_filter = if let Some(w) = ts.peek_word() {
                    let low = w.to_ascii_lowercase();
                    if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                        let owned = sub.to_string();
                        ts.next_word();
                        Some(ObjectFilter {
                            subtypes: vec![owned],
                            ..Default::default()
                        })
                    } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                        ts.next_word();
                        Some(ObjectFilter {
                            all_types: ct,
                            ..Default::default()
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(mc) = ts.eat_mana_cost() {
                    let cost = vec![crate::v2::ir::Cost::Mana(mc)];
                    let param = match eq_filter {
                        Some(flt) => {
                            crate::v2::ir::KeywordParam::FilterAndCost(Box::new(flt), cost)
                        }
                        None => crate::v2::ir::KeywordParam::Cost(cost),
                    };
                    parts.push(StaticAbility::GrantKeywords {
                        subject: subject.clone(),
                        keywords: vec![KeywordSpec {
                            kind: KeywordKind::Equip,
                            param: Some(param),
                        }],
                        condition: condition.clone(),
                    });
                    continue;
                }
            }
            ts.restore(eq_cp);
        }
        // `assigns combat damage equal to its toughness rather than its power`
        if ts.eat_any_word(&["assigns", "assign"])
            && ts.eat_phrase(&["combat", "damage", "equal", "to"])
            && let Ok(crate::v2::ir::ValueExpr::ObjectStat {
                stat: crate::ast::StatKind::Toughness,
                ..
            }) = try_parse(ts, crate::v2::value::parse_value_expr)
            && ts.eat_phrase(&["rather", "than"])
            && let Ok(crate::v2::ir::ValueExpr::ObjectStat {
                stat: crate::ast::StatKind::Power,
                ..
            }) = try_parse(ts, crate::v2::value::parse_value_expr)
        {
            parts.push(StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::AssignDamageByToughness,
                condition: condition.clone(),
            });
            continue;
        }
        // `attacks/blocks each combat if able` / `is/are goaded` / `can block an additional <N> creature(s)`
        if ts.eat_phrase(&["attacks", "each", "combat", "if", "able"])
            || ts.eat_phrase(&["attack", "each", "combat", "if", "able"])
        {
            parts.push(StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::MustAttack,
                condition: condition.clone(),
            });
            continue;
        }
        if ts.eat_phrase(&["blocks", "each", "combat", "if", "able"])
            || ts.eat_phrase(&["block", "each", "combat", "if", "able"])
        {
            parts.push(StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: SubjectStaticRule::MustBlockEachCombatIfAble,
                condition: condition.clone(),
            });
            continue;
        }
        if ts.eat_phrase(&["is", "goaded"]) || ts.eat_phrase(&["are", "goaded"]) {
            parts.push(StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::AreGoaded,
                condition: condition.clone(),
            });
            continue;
        }
        // `can block <filter> as though (it|they|~) had <kw>`
        {
            let bkw_cp = ts.checkpoint();
            if ts.eat_phrase(&["can", "block"])
                && let Ok(filter) = try_parse(ts, parse_object_filter)
                && (ts.eat_any_phrase(&[
                    &["as", "though", "it", "had"],
                    &["as", "though", "they", "had"],
                ]) || (ts.eat_phrase(&["as", "though"])
                    && ts.eat_tilde()
                    && ts.eat_word("had")))
                && let Ok(keyword) = try_parse(ts, parse_keyword_kind)
            {
                parts.push(StaticAbility::BlockAsThoughKeyword {
                    subject: subject.clone(),
                    filter,
                    keyword,
                });
                continue;
            }
            ts.restore(bkw_cp);
        }
        // `other players can't gain control of it/them/~`
        {
            let gc_cp = ts.checkpoint();
            if ts.eat_phrase(&["other", "players", "can't", "gain", "control", "of"])
                && (ts.eat_any_word(&["it", "them"]) || ts.eat_tilde())
            {
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule: RuleRestrictionKind::CantGainControlOfByOthers,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(gc_cp);
        }
        // `its/their activated abilities [with {T} in their costs] can't be activated`
        {
            let act_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["its", "activated", "abilities"],
                &["their", "activated", "abilities"],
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
            ts.restore(act_cp);
        }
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
                    if had_combat_before || had_combat_after || scale.is_some() || ts.is_eof() {
                        let rule = match scale {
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
                        parts.push(StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule,
                            condition: condition.clone(),
                        });
                        continue;
                    }
                }
            }
            ts.restore(bcp);
        }
        // `[it/they] can't <rule_list>`
        {
            let ccp = ts.checkpoint();
            let _ = ts.eat_word("it") || ts.eat_word("they");
            if ts.eat_word("can't")
                && let Ok(rules) = try_parse(ts, parse_cant_rule_list)
            {
                for rule in rules {
                    parts.push(StaticAbility::RuleRestriction {
                        subject: Some(subject.clone()),
                        rule,
                        condition: condition.clone(),
                    });
                }
                continue;
            }
            ts.restore(ccp);
        }
        // `[it/they] gets/get +P/+T [for each ...]`
        {
            let gcp = ts.checkpoint();
            let _ = ts.eat_word("it") || ts.eat_word("they");
            if (ts.eat_word("gets") || ts.eat_word("get"))
                && let Some((power, toughness)) = ts.next_pt_mod()
            {
                let scale = opt(ts, parse_static_scale_expr).map(Box::new);
                parts.push(StaticAbility::ContinuousModifyPT {
                    subject: subject.clone(),
                    power,
                    toughness,
                    grant_keywords: Vec::new(),
                    scale,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(gcp);
        }
        // `[it/they/~] has/have protection from <dynamic>`
        {
            let pd_cp = ts.checkpoint();
            let _ = ts.eat_any_word(&["it", "they"]) || ts.eat_tilde();
            if ts.eat_any_phrase(&[
                &["has", "protection", "from"],
                &["have", "protection", "from"],
            ]) && let Some(predicate) = parse_dynamic_protection_predicate(ts)
            {
                parts.push(StaticAbility::ProtectionFromDynamic {
                    subject: subject.clone(),
                    predicate,
                });
                continue;
            }
            ts.restore(pd_cp);
        }
        // `[it/they/~] must be blocked [by <N> or more creatures | by <flt>] if able`
        {
            let mb_cp = ts.checkpoint();
            let _ = ts.eat_any_word(&["it", "they"]) || ts.eat_tilde();
            if let Some(rule) = parse_must_be_blocked_rule(ts) {
                parts.push(StaticAbility::RuleRestriction {
                    subject: Some(subject.clone()),
                    rule,
                    condition: condition.clone(),
                });
                continue;
            }
            ts.restore(mb_cp);
        }
        // `[it/they] loses/lose all [other] abilities`
        {
            let lcp = ts.checkpoint();
            let _ = ts.eat_word("it") || ts.eat_word("they");
            if (ts.eat_phrase(&["loses", "all"]) || ts.eat_phrase(&["lose", "all"])) && {
                let _ = ts.eat_word("other");
                ts.eat_word("abilities")
            } {
                let except_mana = super::eat_except_mana_abilities(ts);
                parts.push(StaticAbility::RemoveAllAbilities {
                    subject: subject.clone(),
                    except_mana,
                });
                continue;
            }
            ts.restore(lcp);
        }
        ts.restore(cp);
        let cp2 = ts.checkpoint();
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        // `is/are named <Name>` or bare `named <Name>`
        if ts.eat_any_word(&["is", "are"]) && eat_optional_named_static(ts, subject, parts) {
            continue;
        }
        ts.restore(cp2);
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        if eat_optional_named_static(ts, subject, parts) {
            continue;
        }
        ts.restore(cp2);
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        // `is/are [a/an] <colors/subtypes/types> [in addition to ...]`
        if ts.eat_word("is") || ts.eat_word("are") {
            let _ = ts.eat_word("a") || ts.eat_word("an");
            let mut colors = ColorMask::EMPTY;
            let mut subtypes = Vec::new();
            let mut card_types = crate::ast::CardTypeMask::EMPTY;
            while let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if let Some(c) = crate::vocab::lookup_color(&low) {
                    ts.next_word();
                    colors = colors.union(c);
                } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                    ts.next_word();
                    subtypes.push(sub.to_string());
                } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                    ts.next_word();
                    card_types = card_types.union(ct);
                } else {
                    break;
                }
            }
            if !subtypes.is_empty() || !colors.is_empty() || !card_types.is_empty() {
                let keep_existing = ts.eat_in_addition_to_other_types();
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
                continue;
            }
        }
        ts.restore(cp2);
        break;
    }
}

/// Parse a comma/`or`-separated list of restriction rules after `can't`
/// (e.g. `attack, block, or crew Vehicles`, `attack, block, or transform`,
/// `be enchanted or equipped`), folding leading `[CantAttack, CantBlock]` into `CantAttackOrBlock`.
pub(super) fn parse_cant_rule_list(ts: &mut TokenStream<'_>) -> PResult<Vec<RuleRestrictionKind>> {
    let first = parse_cant_rule(ts)?;
    let mut rules = vec![first];
    loop {
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if !had_comma && !had_or {
            ts.restore(sep_cp);
            break;
        }
        if had_or
            && matches!(rules.last(), Some(RuleRestrictionKind::CantBeEnchanted))
            && ts.eat_word("equipped")
        {
            rules.push(RuleRestrictionKind::CantBeEquipped);
            continue;
        }
        if had_or
            && matches!(rules.last(), Some(RuleRestrictionKind::CantBeEquipped))
            && ts.eat_word("enchanted")
        {
            rules.push(RuleRestrictionKind::CantBeEnchanted);
            continue;
        }
        if let Ok(next_rule) = try_parse(ts, parse_cant_rule) {
            rules.push(next_rule);
            continue;
        }
        ts.restore(sep_cp);
        break;
    }
    if rules.len() >= 2
        && rules[0] == RuleRestrictionKind::CantAttack
        && rules[1] == RuleRestrictionKind::CantBlock
    {
        rules.drain(0..2);
        rules.insert(0, RuleRestrictionKind::CantAttackOrBlock);
    }
    Ok(rules)
}

fn eat_marked_on_subject(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["is", "marked", "on"])
        && let Ok(_subj) = try_parse(ts, parse_subject_ref)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_unless_single_source_lethal_marked(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["unless", "lethal", "damage", "dealt", "by"])
        && ts.eat_phrase(&["a", "single", "source"])
        && eat_marked_on_subject(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_commander_color_identity(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["your", "commander's", "color", "identity"])
}

pub(super) fn parse_dynamic_protection_predicate(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::FilterPredicate> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["each", "color", "that's", "not", "in"]) && eat_commander_color_identity(ts)
    {
        return Some(crate::v2::ir::FilterPredicate::ColorNotInCommanderIdentity(
            PlayerRef::You,
        ));
    }
    ts.restore(cp);
    if ts.eat_phrase(&[
        "each", "mana", "value", "other", "than", "the", "chosen", "number",
    ]) {
        return Some(crate::v2::ir::FilterPredicate::ManaValueOtherThanChosen);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["each", "mana", "value", "of", "the", "chosen", "quality"]) {
        return Some(crate::v2::ir::FilterPredicate::ManaValueOfChosenQuality);
    }
    ts.restore(cp);
    None
}

fn eat_last_chosen_name_and_type(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["the", "last", "chosen", "name", "and", "creature", "type"])
}

fn eat_name_and_creature_type_last_chosen(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["its", "name", "and", "creature", "type", "are"])
        && eat_last_chosen_name_and_type(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

pub(super) fn parse_must_be_blocked_rule(ts: &mut TokenStream<'_>) -> Option<RuleRestrictionKind> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["must", "be", "blocked"]) {
        if ts.eat_phrase(&["if", "able"]) {
            return Some(RuleRestrictionKind::MustBeBlocked);
        }
        if ts.eat_word("by") {
            let ecp = ts.checkpoint();
            if ts.eat_word("exactly")
                && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_any_word(&["creature", "creatures"])
                && ts.eat_phrase(&["if", "able"])
            {
                return Some(RuleRestrictionKind::MustBeBlockedByExactly(n));
            }
            ts.restore(ecp);
            let ncp = ts.checkpoint();
            if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_phrase(&["or", "more", "creatures"])
                && ts.eat_phrase(&["if", "able"])
            {
                return Some(RuleRestrictionKind::MustBeBlockedByAtLeast(n));
            }
            ts.restore(ncp);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && ts.eat_phrase(&["if", "able"])
            {
                return Some(RuleRestrictionKind::MustBeBlockedByFilter(Box::new(flt)));
            }
        }
    }
    ts.restore(cp);
    None
}

/// Parse the strictly-typed restriction rule following `can't`.
/// Only exact 1-to-1 [`RuleRestrictionKind`] variants are accepted; everything else fails closed.
pub(crate) fn parse_cant_rule(ts: &mut TokenStream<'_>) -> PResult<RuleRestrictionKind> {
    if ts.eat_phrase(&["become", "untapped"]) {
        return Ok(RuleRestrictionKind::CantBecomeUntapped);
    }
    if ts.eat_phrase(&["become", "suspected"]) {
        return Ok(RuleRestrictionKind::CantBecomeSuspected);
    }
    if ts.eat_phrase(&["crew", "vehicles"]) {
        return Ok(RuleRestrictionKind::CantCrewVehicles);
    }
    if ts.eat_word("transform") {
        return Ok(RuleRestrictionKind::CantTransform);
    }
    if ts.eat_word("cause") {
        let ccp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_word("to")
        {
            let act_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["discard", "cards", "or", "sacrifice", "permanents"],
                &["sacrifice", "permanents", "or", "discard", "cards"],
                &["discard", "a", "card", "or", "sacrifice", "a", "permanent"],
            ]) {
                return Ok(RuleRestrictionKind::CantCauseDiscardOrSacrifice(player));
            }
            ts.restore(act_cp);
            if ts.eat_any_phrase(&[
                &["search", "their", "library"],
                &["search", "their", "libraries"],
                &["search", "your", "library"],
                &["search", "libraries"],
            ]) {
                return Ok(RuleRestrictionKind::CantCauseSearchLibrary(player));
            }
            ts.restore(act_cp);
            if ts.eat_word("sacrifice") {
                let include_exile = ts.eat_phrase(&["or", "exile"]);
                if let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    return Ok(RuleRestrictionKind::CantCauseSacrificeOrExile {
                        player,
                        include_exile,
                        filter: Some(Box::new(flt)),
                    });
                }
            }
        }
        ts.restore(ccp);
    }
    if ts.eat_word("have") {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["counters", "put", "on"])
            && (ts.eat_any_word(&["it", "them"]) || ts.eat_tilde())
        {
            return Ok(RuleRestrictionKind::CantHaveCountersPutOn);
        }
        ts.restore(hcp);
        if ts.eat_phrase(&["more", "than"])
            && let Some(max) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
            && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_word("on")
            && (ts.eat_any_word(&["it", "them"]) || ts.eat_tilde())
        {
            return Ok(RuleRestrictionKind::CantHaveMoreThanCounters { kind, max });
        }
        ts.restore(hcp);
        if let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_phrase(&["put", "on"])
            && (ts.eat_any_word(&["it", "them"]) || ts.eat_tilde())
        {
            return Ok(RuleRestrictionKind::CantHaveSpecificCounters(kind));
        }
        ts.restore(hcp);
    }
    if ts.eat_phrase(&["get", "counters"]) {
        return Ok(RuleRestrictionKind::CantHaveCountersPutOn);
    }
    if ts.eat_phrase(&["be", "copied"]) {
        return Ok(RuleRestrictionKind::CantBeCopied);
    }
    if ts.eat_phrase(&["be", "sacrificed"]) {
        return Ok(RuleRestrictionKind::CantBeSacrificed);
    }
    if ts.eat_phrase(&["produce", "mana"]) {
        return Ok(RuleRestrictionKind::CantProduceMana);
    }
    if ts.eat_phrase(&["be", "equipped"]) {
        return Ok(RuleRestrictionKind::CantBeEquipped);
    }
    if ts.eat_phrase(&["be", "regenerated"]) {
        let this_turn = ts.eat_phrase(&["this", "turn"]);
        return Ok(RuleRestrictionKind::CantBeRegenerated { this_turn });
    }
    if ts.eat_phrase(&["be", "turned", "face", "up"]) {
        let during_your_turn = ts.eat_phrase(&["during", "your", "turn"]);
        return Ok(RuleRestrictionKind::CantBeTurnedFaceUp { during_your_turn });
    }
    {
        let ld_cp = ts.checkpoint();
        if ts.eat_phrase(&["be", "destroyed", "by", "lethal", "damage"])
            && eat_unless_single_source_lethal_marked(ts)
        {
            return Ok(RuleRestrictionKind::CantBeDestroyedByMultipleSources);
        }
        ts.restore(ld_cp);
    }
    if ts.eat_phrase(&["phase", "out"]) {
        return Ok(RuleRestrictionKind::CantPhaseOut);
    }
    if ts.eat_phrase(&["phase", "in"]) {
        return Ok(RuleRestrictionKind::CantPhaseIn);
    }
    if ts.eat_phrase(&["be", "enchanted"]) {
        if ts.eat_word("by") {
            let flt = parse_object_filter(ts)?;
            return Ok(RuleRestrictionKind::CantBeEnchantedBy(Box::new(flt)));
        }
        return Ok(RuleRestrictionKind::CantBeEnchanted);
    }
    if ts.eat_phrase(&["be", "attacked"]) {
        return Ok(RuleRestrictionKind::CantAttackTarget(Box::new(
            SubjectRef::SelfObject,
        )));
    }
    if ts.eat_phrase(&["be", "the", "targets", "of"])
        || ts.eat_phrase(&["be", "the", "target", "of"])
    {
        let mut src = parse_object_filter(ts)?;
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["or", "abilities", "from"])
            && let Ok(mut src2) = try_parse(ts, parse_object_filter)
        {
            src2.is_ability = true;
            src = ObjectFilter {
                predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(vec![src, src2])],
                ..Default::default()
            };
        } else {
            ts.restore(ocp);
        }
        return Ok(RuleRestrictionKind::CantBeTargetedBy(Box::new(src)));
    }
    if ts.eat_phrase(&["attack", "or", "block"]) {
        if ts.eat_word("alone") {
            return Ok(RuleRestrictionKind::CantAttackOrBlockAlone);
        }
        if ts.eat_word("unless") {
            let cond = parse_static_condition(ts)?;
            return Ok(RuleRestrictionKind::CantAttackOrBlockUnless(Box::new(cond)));
        }
        return Ok(RuleRestrictionKind::CantAttackOrBlock);
    }
    if ts.eat_word("attack") {
        if ts.eat_word("alone") {
            return Ok(RuleRestrictionKind::CantAttackAlone);
        }
        if ts.eat_phrase(&["during", "extra", "turns"]) {
            return Ok(RuleRestrictionKind::CantAttackDuringExtraTurns);
        }
        if ts.eat_phrase(&[
            "a", "player", "it", "has", "already", "attacked", "this", "turn",
        ]) {
            return Ok(RuleRestrictionKind::CantAttackPlayerAlreadyAttackedThisTurn);
        }
        if ts.eat_phrase(&["unless", "defending", "player", "controls"]) {
            let flt = parse_object_filter(ts)?;
            return Ok(RuleRestrictionKind::CantAttackUnlessDefendingControls(
                Box::new(flt),
            ));
        }
        if ts.eat_word("unless") {
            let cond = parse_static_condition(ts)?;
            return Ok(RuleRestrictionKind::CantAttackUnless(Box::new(cond)));
        }
        if !ts.peek_word().is_some_and(|w| {
            w.eq_ignore_ascii_case("unless")
                || w.eq_ignore_ascii_case("alone")
                || w.eq_ignore_ascii_case("or")
                || w.eq_ignore_ascii_case("and")
                || w.eq_ignore_ascii_case("during")
                || w.eq_ignore_ascii_case("as")
                || w.eq_ignore_ascii_case("if")
                || w.eq_ignore_ascii_case("with")
        }) && let Ok(mut tgt) = try_parse(ts, parse_subject_ref)
        {
            if let SubjectRef::Compound(ref mut items) = tgt
                && let Some(SubjectRef::Group(flt)) = items.last_mut()
                && ts.eat_phrase(&["its", "owner", "controls"])
            {
                flt.controller = Some(crate::ast::ControllerRelation::OwnerThatPlayer);
            }
            let or_cp = ts.checkpoint();
            if ts.eat_word("or") {
                if let Ok(mut tgt2) = try_parse(ts, parse_subject_ref) {
                    if let SubjectRef::Group(ref mut flt) = tgt2
                        && ts.eat_phrase(&["its", "owner", "controls"])
                    {
                        flt.controller = Some(crate::ast::ControllerRelation::OwnerThatPlayer);
                    }
                    tgt = SubjectRef::Compound(vec![tgt, tgt2]);
                } else {
                    ts.restore(or_cp);
                }
            }
            return Ok(RuleRestrictionKind::CantAttackTarget(Box::new(tgt)));
        }
        if ts.eat_any_phrase(&[
            &[
                "during", "the", "first", "combat", "phase", "of", "a", "turn",
            ],
            &[
                "during", "the", "first", "combat", "phase", "of", "your", "turn",
            ],
        ]) {
            return Ok(RuleRestrictionKind::CantAttackUnless(Box::new(
                ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::IsFirstCombatPhase,
                ))),
            )));
        }
        return Ok(RuleRestrictionKind::CantAttack);
    }
    if ts.eat_word("block") {
        if ts.eat_phrase(&["or", "be", "blocked", "by"]) {
            let flt = parse_object_filter(ts)?;
            return Ok(RuleRestrictionKind::CantBlockOrBeBlockedBy(Box::new(flt)));
        }
        if ts.eat_word("alone") {
            return Ok(RuleRestrictionKind::CantBlockAlone);
        }
        if ts.eat_word("unless") {
            let cond = parse_static_condition(ts)?;
            return Ok(RuleRestrictionKind::CantBlockUnless(Box::new(cond)));
        }
        if !ts.peek_word().is_some_and(|w| {
            w.eq_ignore_ascii_case("unless")
                || w.eq_ignore_ascii_case("alone")
                || w.eq_ignore_ascii_case("or")
                || w.eq_ignore_ascii_case("and")
                || w.eq_ignore_ascii_case("during")
                || w.eq_ignore_ascii_case("as")
                || w.eq_ignore_ascii_case("if")
                || w.eq_ignore_ascii_case("with")
        }) && let Ok(blocked_subj) = try_parse(ts, parse_subject_ref)
        {
            return Ok(RuleRestrictionKind::CantBlockSubject(Box::new(
                blocked_subj,
            )));
        }
        return Ok(RuleRestrictionKind::CantBlock);
    }
    if ts.eat_phrase(&["be", "chosen"]) {
        return Ok(RuleRestrictionKind::CantBeChosen);
    }
    if ts.eat_phrase(&["be", "blocked"]) {
        if ts.eat_phrase(&["by", "more", "than"]) {
            let count = ts
                .next_number(false)
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(|| ts.err("expected a supported blocker count"))?;
            if !ts.eat_any_word(&["creature", "creatures"]) {
                return Err(ts.err("expected creature or creatures"));
            }
            return Ok(RuleRestrictionKind::CantBeBlockedByMoreThan(count));
        }
        if ts.eat_phrase(&["except", "by"]) {
            let ncp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more", "creatures"])
            {
                return Ok(RuleRestrictionKind::CantBeBlockedExceptByCount(
                    u8::try_from(n).map_err(|_| ts.err("unsupported blocker count"))?,
                ));
            }
            ts.restore(ncp);
            let flt = parse_object_filter(ts)?;
            return Ok(RuleRestrictionKind::CantBeBlockedExceptBy(Box::new(flt)));
        }
        if ts.eat_word("by") {
            let flt = parse_object_filter(ts)?;
            return Ok(RuleRestrictionKind::CantBeBlockedBy(Box::new(flt)));
        }
        return Ok(RuleRestrictionKind::CantBeBlocked);
    }
    if ts.eat_phrase(&["be", "countered"]) {
        if ts.eat_word("by") {
            let flt = parse_object_filter(ts)?;
            return Ok(RuleRestrictionKind::CantBeCounteredBy(Box::new(flt)));
        }
        return Ok(RuleRestrictionKind::CantBeCountered);
    }
    if ts.eat_phrase(&["be", "cast"]) {
        return Ok(RuleRestrictionKind::CantBeCast);
    }
    if ts.eat_word("die") {
        return Ok(RuleRestrictionKind::CantDie);
    }
    if ts.eat_phrase(&["leave", "the", "battlefield"]) {
        return Ok(RuleRestrictionKind::CantLeaveBattlefield);
    }
    if ts.eat_phrase(&["be", "beamed", "up"]) {
        if ts.eat_phrase(&["to", "cast", "a", "spell", "this", "way"]) {
            return Ok(RuleRestrictionKind::CantBeBeamedUpThisWay);
        }
        return Ok(RuleRestrictionKind::CantBeBeamedUp);
    }
    if ts.eat_any_phrase(&[&["enter", "the", "battlefield"], &["enter"]]) {
        let mut from_zones = Vec::new();
        if ts.eat_word("from")
            && let Ok(z1) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        {
            from_zones.push(z1.zone);
            while ts.eat_any_word(&["or", "and"]) {
                if let Ok(z2) = try_parse(ts, crate::v2::filter::parse_zone_ref) {
                    from_zones.push(z2.zone);
                } else {
                    break;
                }
            }
        }
        return Ok(RuleRestrictionKind::CantEnterBattlefield { from_zones });
    }
    Err(ts.err("expected restriction after `can't`"))
}

fn parse_animated_library_pt_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("on")
        && matches!(
            try_parse(ts, crate::v2::filter::parse_zone_ref),
            Ok(z) if z.zone == crate::v2::ir::ZoneKind::Battlefield
        )
        && ts.eat_phrase(&["with", "power", "and", "toughness", "each", "equal", "to"])
        && parse_number_of_cards_in_it(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_number_of_cards_in_it(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["the", "number", "of", "cards", "in", "it"])
}

fn parse_mana_value_rather_than_power(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["its", "their"])
        && ts.eat_phrase(&["mana", "value", "rather", "than"])
        && ts.eat_any_word(&["its", "their"])
        && ts.eat_word("power")
    {
        return true;
    }
    ts.restore(cp);
    false
}

#[test]
fn blocker_counts_parse_exactly_or_fail_out_of_range() {
    use crate::v2::{ir::ParseStage, lexer::tokenize};
    use crate::vocab::Vocabulary;
    let vocab = Vocabulary::from_creature_members(&["Elf".to_string()]);
    let parse = |input: &str| {
        let tokens = tokenize(input)?;
        let mut stream = TokenStream::new(input, &tokens, &vocab, ParseStage::Static);
        let rule = parse_cant_rule(&mut stream)?;
        stream.expect_eof()?;
        Ok::<_, crate::v2::ir::ParseError>(rule)
    };
    for (count, words) in [
        (1, "one creature"),
        (2, "two creatures"),
        (255, "255 creatures"),
    ] {
        let input = format!("be blocked by more than {words}");
        assert!(
            matches!(parse(&input), Ok(RuleRestrictionKind::CantBeBlockedByMoreThan(n)) if n == count)
        );
    }
    assert!(parse("be blocked by more than 256 creatures").is_err());
    assert!(parse("be blocked except by 256 or more creatures").is_err());
}
