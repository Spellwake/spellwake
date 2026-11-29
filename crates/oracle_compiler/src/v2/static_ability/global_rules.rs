//! Global, combat-rule, trigger-doubler, and extended keyword static abilities for `v2`.

use crate::ast::{CardTypeMask, CompareOp, StatKind};
use crate::v2::cost::parse_cost_list;
use crate::v2::filter::{parse_keyword_list, parse_object_filter};
use crate::v2::ir::{
    AnaphoraRef, CastPermissionMode, ConditionExpr, Cost, FilterPredicate, KeywordKind,
    KeywordParam, KeywordSpec, ObjectFilter, PlayerRef, RuleRestrictionKind, StatBound,
    StaticAbility, StaticFlagKind, SubjectRef, TriggerModifierKind, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, try_parse};

fn grant_self_keywords(
    keywords: Vec<KeywordSpec>,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    StaticAbility::GrantKeywords {
        subject: SubjectRef::SelfObject,
        keywords,
        condition,
    }
}

/// Parse global static abilities and extended standalone keyword lines that do not follow
/// the standard `<subject> <predicate>` shape. Fails closed whenever exact IR semantics
/// cannot be preserved.
pub(super) fn parse_global_static_ability(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    let cp = ts.checkpoint();

    // 1. `Rather than pay the mana cost for a spell, its controller may <cost>`
    if ts.eat_phrase(&[
        "rather", "than", "pay", "the", "mana", "cost", "for", "a", "spell",
    ]) && ts.eat_comma()
        && ts.eat_phrase(&["its", "controller", "may"])
        && let Ok(costs) = try_parse(ts, parse_cost_list)
        && !costs.is_empty()
    {
        return Ok(StaticAbility::ZoneCastPermission {
            player: PlayerRef::EachPlayer,
            filter: Some(ObjectFilter {
                any_spell: true,
                ..Default::default()
            }),
            subject: None,
            zone: None,
            mode: CastPermissionMode::AlternativeCost(costs),
            condition,
        });
    }
    ts.restore(cp);

    // 2. `Spells with the chosen names can't be cast` / `lands with the chosen names can't be played`
    if ts.eat_phrase(&[
        "spells", "with", "the", "chosen", "names", "can't", "be", "cast",
    ]) {
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::All(Box::new(ObjectFilter {
                any_spell: true,
                predicates: vec![FilterPredicate::OfChosenName],
                ..Default::default()
            }))),
            rule: RuleRestrictionKind::CantBeCast,
            condition,
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&[
        "lands", "with", "the", "chosen", "names", "can't", "be", "played",
    ]) {
        return Ok(StaticAbility::CantCastSpellsMatching {
            player: PlayerRef::EachPlayer,
            filter: ObjectFilter {
                any_types: CardTypeMask::LAND,
                predicates: vec![FilterPredicate::OfChosenName],
                ..Default::default()
            },
            condition,
        });
    }
    ts.restore(cp);

    // 2b. `For each <flt>, <player assign-damage-as-unblocked clause>` (`Invasion of Ikoria`, `Ruxa`, `Siege Behemoth`)
    if ts.eat_phrase(&["for", "each"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_comma()
        && let Ok(StaticAbility::SubjectRule {
            rule: crate::v2::ir::SubjectStaticRule::AssignDamageAsUnblocked,
            ..
        }) = try_parse(ts, |s| {
            super::player_rules::parse_player_static_ability(s, condition.clone())
        })
    {
        return Ok(StaticAbility::SubjectRule {
            subject: SubjectRef::Each(Box::new(flt)),
            rule: crate::v2::ir::SubjectStaticRule::AssignDamageAsUnblocked,
            condition,
        });
    }
    ts.restore(cp);

    // 2c. `Except for <exc1> [and <exc2>], <subj> can't <rule>`
    if ts.eat_phrase(&["except", "for"])
        && let Ok(exc1) = try_parse(ts, parse_object_filter)
    {
        let mut exc = exc1;
        let ecp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(exc2) = try_parse(ts, parse_object_filter)
        {
            exc = ObjectFilter {
                predicates: vec![FilterPredicate::AnyOf(vec![exc, exc2])],
                ..Default::default()
            };
        } else {
            ts.restore(ecp);
        }
        if ts.eat_comma()
            && let Ok(mut main_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("can't")
            && let Ok(rule) = try_parse(ts, super::subject_rules_ext::parse_cant_rule)
        {
            main_flt
                .predicates
                .push(FilterPredicate::Exclude(Box::new(SubjectRef::Group(
                    Box::new(exc),
                ))));
            return Ok(StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::All(Box::new(main_flt))),
                rule,
                condition,
            });
        }
    }
    ts.restore(cp);

    // 3. `Activated abilities of the chosen permanent can't be activated [unless they're mana abilities]`
    if ts.eat_phrase(&[
        "activated",
        "abilities",
        "of",
        "the",
        "chosen",
        "permanent",
        "can't",
        "be",
        "activated",
    ]) {
        let except_mana = super::eat_except_mana_abilities(ts);
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
            rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana },
            condition,
        });
    }
    ts.restore(cp);

    // 4. `Fortified land has <kws>`
    if ts.eat_phrase(&["fortified", "land", "has"])
        && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
    {
        return Ok(StaticAbility::GrantKeywords {
            subject: SubjectRef::Anaphora(AnaphoraRef::EnchantedPermanent),
            keywords,
            condition,
        });
    }
    ts.restore(cp);

    // 5. `If <flt> being dealt damage causes a triggered ability of <perm_flt> to trigger, that ability triggers an additional time`
    if ts.eat_word("if")
        && let Ok(event_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&[
            "being",
            "dealt",
            "damage",
            "causes",
            "a",
            "triggered",
            "ability",
            "of",
        ])
        && let Ok(permanent_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["to", "trigger"])
        && ts.eat_comma()
        && ts.eat_phrase(&["that", "ability", "triggers", "an", "additional", "time"])
    {
        return Ok(StaticAbility::TriggerModifier {
            kind: TriggerModifierKind::AdditionalTriggers,
            filter: event_filter,
            permanent_filter: Some(permanent_filter),
            extra_count: 1,
        });
    }
    ts.restore(cp);

    // 5b. `If you cast it any time a sorcery couldn't have been cast, ...` (`Spider Climb` cycle)
    if condition.is_none()
        && let Some(st) = parse_flash_sacrifice_at_cleanup(ts)
    {
        return Ok(st);
    }
    ts.restore(cp);

    // 5c. `The same is true for <keywords>`
    if condition.is_none()
        && let Some(st) = parse_same_is_true_for(ts)
    {
        return Ok(st);
    }
    ts.restore(cp);

    // 5d. `Counters can't be put on <subj1>[, <subj2>, ... or <subjN>]` (`Solemnity`)
    if ts.eat_phrase(&["counters", "can't", "be", "put"])
        && ts.eat_word("on")
        && let Ok(first) = try_parse(ts, crate::v2::filter::parse_subject_ref)
    {
        let mut items = vec![first];
        loop {
            let icp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or") || ts.eat_word("and");
            if !had_comma && !had_or {
                ts.restore(icp);
                break;
            }
            if let Ok(next) = try_parse(ts, crate::v2::filter::parse_subject_ref) {
                items.push(next);
            } else {
                ts.restore(icp);
                break;
            }
        }
        let subject = if items.len() == 1 {
            items.into_iter().next().expect("non-empty items")
        } else {
            SubjectRef::Compound(items)
        };
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(subject),
            rule: RuleRestrictionKind::CantHaveCountersPutOn,
            condition,
        });
    }
    ts.restore(cp);

    // 6. Extended standalone keyword lines where exact parameters are preserved in `KeywordParam`
    if let Some(st) = try_parse_extended_keyword_line(ts, condition) {
        return Ok(st);
    }
    ts.restore(cp);

    Err(ts.err("not a global static ability"))
}

/// Parse the `Spider Climb` / `Necromancy` cycle companion sentence:
/// `"If you cast it any time a sorcery couldn't have been cast, the controller of the permanent it becomes sacrifices it at the beginning of the next cleanup step."`
pub(super) fn parse_flash_sacrifice_at_cleanup(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["if", "you", "cast", "it"])
        && ts.eat_word("any")
        && ts.eat_phrase(&["time", "a", "sorcery"])
        && ts.eat_word("couldn't")
        && ts.eat_phrase(&["have", "been", "cast"])
        && ts.eat_comma()
        && ts.eat_word("the")
        && ts.eat_phrase(&["controller", "of", "the", "permanent"])
        && ts.eat_word("it")
        && ts.eat_phrase(&["becomes", "sacrifices", "it", "at"])
        && ts.eat_word("the")
        && ts.eat_phrase(&["beginning", "of", "the", "next"])
        && ts.eat_word("cleanup")
        && ts.eat_word("step")
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::FlashSacrificeAtCleanup,
        ));
    }
    ts.restore(cp);
    None
}

/// Parse `"The same is true for <keyword_list>"`.
pub(super) fn parse_same_is_true_for(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "same", "is", "true", "for"])
        && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
        && !keywords.is_empty()
    {
        return Some(StaticAbility::SameIsTrueFor { keywords });
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_trigger_doubler(ts: &mut TokenStream<'_>) -> PResult<StaticAbility> {
    let cp = ts.checkpoint();
    // `Room abilities of <flt | dungeons you own> trigger an additional time`
    if ts.eat_phrase(&["room", "abilities", "of"]) {
        let flt_opt = if ts.eat_phrase(&["dungeons", "you", "own"]) {
            Some(ObjectFilter {
                is_ability: true,
                subtypes: vec!["Dungeon".to_string()],
                owner: Some(crate::ast::ControllerRelation::You),
                ..Default::default()
            })
        } else {
            try_parse(ts, parse_object_filter).ok().map(|mut f| {
                f.is_ability = true;
                f
            })
        };
        if let Some(filter) = flt_opt
            && ts.eat_phrase(&["trigger", "an", "additional", "time"])
        {
            return Ok(StaticAbility::TriggerModifier {
                kind: TriggerModifierKind::AdditionalOnAbility,
                filter,
                permanent_filter: None,
                extra_count: 1,
            });
        }
    }
    ts.restore(cp);

    // `If a triggered ability of <source_filter> [or <other>] triggers [while <cond>], that ability / it triggers an additional time`
    if ts.eat_phrase(&["if", "a", "triggered", "ability", "of"]) {
        let source_filter_opt = if ts.eat_tilde() {
            Some(ObjectFilter::default())
        } else {
            try_parse(ts, parse_object_filter).ok()
        };
        if let Some(mut source_filter) = source_filter_opt {
            if ts.eat_word("or") {
                let _ = ts.eat_any_word(&["another", "an", "a"]);
                if let Ok(other) = try_parse(ts, parse_object_filter) {
                    source_filter = ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![source_filter, other])],
                        ..Default::default()
                    };
                }
            }
            if ts.eat_word("triggers") {
                let while_cond = if ts.eat_word("while") {
                    try_parse(ts, super::cond_ext::parse_static_condition).ok()
                } else {
                    None
                };
                if ts.eat_comma()
                    && ts.eat_any_phrase(&[
                        &["that", "ability", "triggers", "an", "additional", "time"],
                        &["it", "triggers", "an", "additional", "time"],
                    ])
                {
                    let inner = StaticAbility::TriggerModifier {
                        kind: TriggerModifierKind::AdditionalOnAbility,
                        filter: source_filter,
                        permanent_filter: None,
                        extra_count: 1,
                    };
                    return Ok(match while_cond {
                        Some(condition) => StaticAbility::Conditional {
                            condition,
                            inner: Box::new(inner),
                        },
                        None => inner,
                    });
                }
            }
        }
    }
    ts.restore(cp);

    // Helper for `<permanent_filter> [or <perm_flt2>] to trigger, that ability triggers an additional time`
    let parse_doubler_tail = |ts: &mut TokenStream<'_>| -> Option<ObjectFilter> {
        let mut perm_flt = if ts.eat_tilde() {
            ObjectFilter {
                predicates: vec![FilterPredicate::NamedSelf],
                ..Default::default()
            }
        } else {
            try_parse(ts, parse_object_filter).ok()?
        };
        let ocp = ts.checkpoint();
        if ts.eat_word("or") {
            let other_opt = if ts.eat_phrase(&["an", "emblem", "you", "own"]) {
                Some(ObjectFilter {
                    subtypes: vec!["Emblem".to_string()],
                    owner: Some(crate::ast::ControllerRelation::OwnerYou),
                    ..Default::default()
                })
            } else {
                try_parse(ts, parse_object_filter).ok()
            };
            if let Some(other) = other_opt {
                perm_flt = ObjectFilter {
                    predicates: vec![FilterPredicate::AnyOf(vec![perm_flt, other])],
                    ..Default::default()
                };
            } else {
                ts.restore(ocp);
            }
        } else {
            ts.restore(ocp);
        }
        if ts.eat_phrase(&["to", "trigger"])
            && ts.eat_comma()
            && ts.eat_phrase(&["that", "ability", "triggers", "an", "additional", "time"])
        {
            Some(perm_flt)
        } else {
            None
        }
    };

    // `If turning <flt> face up causes a triggered ability of <perm_flt> to trigger, ...`
    if ts.eat_phrase(&["if", "turning"])
        && let Ok(event_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["face", "up"])
        && ts.eat_phrase(&["causes", "a", "triggered", "ability", "of"])
        && let Some(permanent_filter) = parse_doubler_tail(ts)
    {
        return Ok(StaticAbility::TriggerModifier {
            kind: TriggerModifierKind::AdditionalTriggers,
            filter: event_filter,
            permanent_filter: Some(permanent_filter),
            extra_count: 1,
        });
    }
    ts.restore(cp);

    // `If you casting [or copying] <flt> causes a triggered ability of <perm_flt> to trigger, ...`
    if ts.eat_phrase(&["if", "you", "casting"]) {
        let _ = ts.eat_phrase(&["or", "copying"]);
        if let Ok(mut event_filter) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["causes", "a", "triggered", "ability", "of"])
            && let Some(permanent_filter) = parse_doubler_tail(ts)
        {
            if event_filter.controller.is_none() {
                event_filter.controller = Some(crate::ast::ControllerRelation::You);
            }
            return Ok(StaticAbility::TriggerModifier {
                kind: TriggerModifierKind::AdditionalOnSpellCastOrCopy,
                filter: event_filter,
                permanent_filter: Some(permanent_filter),
                extra_count: 1,
            });
        }
    }
    ts.restore(cp);

    // `If <player> drawing a card causes a triggered ability of <perm_flt> to trigger, ...`
    if ts.eat_word("if")
        && try_parse(ts, crate::v2::filter::parse_player_ref).is_ok()
        && ts.eat_phrase(&["drawing", "a", "card"])
        && ts.eat_phrase(&["causes", "a", "triggered", "ability", "of"])
        && let Some(permanent_filter) = parse_doubler_tail(ts)
    {
        return Ok(StaticAbility::TriggerModifier {
            kind: TriggerModifierKind::AdditionalTriggers,
            filter: ObjectFilter {
                any_card: true,
                ..Default::default()
            },
            permanent_filter: Some(permanent_filter),
            extra_count: 1,
        });
    }
    ts.restore(cp);

    if ts.eat_word("if")
        && let Ok(mut event_filter) = try_parse(ts, parse_object_filter)
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && let Ok(f2) = try_parse(ts, parse_object_filter)
        {
            event_filter = ObjectFilter {
                predicates: vec![FilterPredicate::AnyOf(vec![event_filter, f2])],
                ..Default::default()
            };
        } else {
            ts.restore(ocp);
        }
        let kind_opt = if ts.eat_phrase(&["entering", "or", "leaving", "the", "battlefield"]) {
            Some(TriggerModifierKind::AdditionalOnEntersOrLeaves)
        } else if ts.eat_phrase(&["entering", "the", "battlefield"]) || ts.eat_word("entering") {
            Some(TriggerModifierKind::AdditionalOnEnters)
        } else if ts.eat_phrase(&["dealing", "combat", "damage", "to", "a", "player"]) {
            Some(TriggerModifierKind::AdditionalOnCombatDamageToPlayer)
        } else if ts.eat_word("dying") {
            Some(TriggerModifierKind::AdditionalOnDies)
        } else if ts.eat_word("attacking") {
            Some(TriggerModifierKind::AdditionalOnAttacks)
        } else {
            None
        };
        if let Some(kind) = kind_opt
            && ts.eat_phrase(&["causes", "a", "triggered", "ability", "of"])
            && let Some(permanent_filter) = parse_doubler_tail(ts)
        {
            return Ok(StaticAbility::TriggerModifier {
                kind,
                filter: event_filter,
                permanent_filter: Some(permanent_filter),
                extra_count: 1,
            });
        }
    }
    ts.restore(cp);
    Err(ts.err("not a trigger doubler"))
}

fn try_parse_extended_keyword_line(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    let mut kws: Vec<KeywordSpec> = Vec::new();
    // Optional leading normal keywords separated by `,` or `;`
    if let Ok((lead, _)) = try_parse(ts, parse_keyword_list) {
        if ts.eat_comma() {
            kws.extend(lead);
        } else if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Semicolon)
        ) {
            ts.next_tok();
            kws.extend(lead);
        } else {
            ts.restore(cp);
        }
    }
    let body_cp = ts.checkpoint();

    // `Artifact landcycling {M}`
    if ts.eat_phrase(&["artifact", "landcycling"])
        && let Some(mc) = ts.eat_mana_cost()
    {
        kws.push(KeywordSpec {
            kind: KeywordKind::Typecycling,
            param: Some(KeywordParam::FilterAndCost(
                Box::new(ObjectFilter {
                    all_types: CardTypeMask::ARTIFACT.union(CardTypeMask::LAND),
                    ..Default::default()
                }),
                vec![Cost::Mana(mc)],
            )),
        });
        return Some(grant_self_keywords(kws, condition));
    }
    ts.restore(body_cp);

    // `<Type> offering`
    if let Some(w) = ts.peek_word()
        && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
    {
        ts.next_word();
        if ts.eat_word("offering") {
            kws.push(KeywordSpec {
                kind: KeywordKind::Offering,
                param: Some(KeywordParam::Filter(Box::new(ObjectFilter {
                    all_types: ct,
                    ..Default::default()
                }))),
            });
            return Some(grant_self_keywords(kws, condition));
        }
    }
    ts.restore(body_cp);

    // `Modular - Sunburst`
    if ts.eat_word("modular") && ts.eat_em_dash() && ts.eat_word("sunburst") {
        kws.push(KeywordSpec {
            kind: KeywordKind::Modular,
            param: None,
        });
        kws.push(KeywordSpec {
            kind: KeywordKind::Sunburst,
            param: None,
        });
        return Some(grant_self_keywords(kws, condition));
    }
    ts.restore(body_cp);

    // `protection from mana value <N> or less/greater`
    if ts.eat_phrase(&["protection", "from", "mana", "value"])
        && let Some(n) = ts.next_number(false)
    {
        let op = if ts.eat_phrase(&["or", "less"]) {
            Some(CompareOp::Le)
        } else if ts.eat_phrase(&["or", "greater"]) {
            Some(CompareOp::Ge)
        } else {
            None
        };
        if let Some(op) = op {
            kws.push(KeywordSpec {
                kind: KeywordKind::Protection,
                param: Some(KeywordParam::Filter(Box::new(ObjectFilter {
                    stat_bounds: vec![StatBound {
                        stat: StatKind::ManaValue,
                        op,
                        value: Box::new(ValueExpr::Const(n)),
                    }],
                    ..Default::default()
                }))),
            });
            return Some(grant_self_keywords(kws, condition));
        }
    }

    ts.restore(cp);
    None
}
