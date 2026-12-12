//! Static spell cost-modifier and next-spell-modifier parsers for `v2`.

use crate::ast::{ControllerRelation, TurnStepAst};
use crate::v2::filter::{parse_keyword_list, parse_object_filter};
use crate::v2::ir::{
    CastPermissionMode, ConditionExpr, ConditionFlag, EventCheckKind, FilterPredicate,
    ObjectFilter, PlayerRef, RuleRestrictionKind, StaticAbility, SubjectRef,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};

use super::cond_ext::{parse_static_condition, parse_static_scale_expr};

/// Parse `The next/first <flt> you/they cast this/each turn can't be countered / can be cast ... / has <kws> / costs {M} less to cast`.
pub(super) fn parse_next_spell_modifier(
    ts: &mut TokenStream<'_>,
    mut condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["the", "next"], &["the", "first"]])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        // `The first card you foretell each turn costs {0} to foretell.` (`Ranar the Ever-Watchful`)
        if ts.eat_phrase(&["you", "foretell", "each", "turn", "costs"])
            && let Some(cost) = ts.eat_mana_cost()
            && ts.eat_phrase(&["to", "foretell"])
        {
            return Ok(StaticAbility::FirstCardForetellCost(cost));
        }
        let mut own_turn_only = false;
        let caster = if ts.eat_phrase(&["you", "cast", "during", "each", "of", "your", "turns"]) {
            own_turn_only = true;
            Some((PlayerRef::You, Some(ControllerRelation::You)))
        } else if ts.eat_any_phrase(&[
            &["you", "cast", "this", "turn"],
            &["you", "cast", "each", "turn"],
        ]) {
            Some((PlayerRef::You, Some(ControllerRelation::You)))
        } else if ts.eat_any_phrase(&[
            &["each", "player", "casts", "each", "turn"],
            &[
                "each", "player", "casts", "during", "each", "of", "their", "turns",
            ],
        ]) {
            Some((PlayerRef::EachPlayer, None))
        } else if ts.eat_any_phrase(&[
            &["they", "cast", "this", "turn"],
            &["they", "cast", "each", "turn"],
        ]) {
            Some((PlayerRef::ThatPlayer, Some(ControllerRelation::ThatPlayer)))
        } else if flt.controller.is_some()
            && ts.eat_phrase(&["during", "each", "of", "your", "turns"])
        {
            own_turn_only = true;
            let p = match flt.controller {
                Some(ControllerRelation::ThatPlayer) => PlayerRef::ThatPlayer,
                Some(ControllerRelation::EnchantedPlayer) => PlayerRef::EnchantedPlayer,
                _ => PlayerRef::You,
            };
            Some((p, flt.controller))
        } else if flt.controller.is_some()
            && ts.eat_any_phrase(&[&["this", "turn"], &["each", "turn"]])
        {
            let p = match flt.controller {
                Some(ControllerRelation::ThatPlayer) => PlayerRef::ThatPlayer,
                Some(ControllerRelation::EnchantedPlayer) => PlayerRef::EnchantedPlayer,
                _ => PlayerRef::You,
            };
            Some((p, flt.controller))
        } else {
            None
        };
        if own_turn_only {
            let turn_cond = ConditionExpr::Flag(ConditionFlag::IsYourTurn);
            condition = Some(match condition {
                Some(prev) => ConditionExpr::And(Box::new(prev), Box::new(turn_cond)),
                None => turn_cond,
            });
        }
        if let Some((player, ctrl)) = caster {
            flt.controller = ctrl;
            // Optional trailing `with mana value <N> [or greater | or less]` (e.g. `TARDIS Bay`).
            {
                let mv_cp = ts.checkpoint();
                if ts.eat_phrase(&["with", "mana", "value"])
                    && let Some(n) = ts.next_number(false)
                {
                    let op = if ts.eat_phrase(&["or", "greater"]) {
                        crate::ast::CompareOp::Ge
                    } else if ts.eat_phrase(&["or", "less"]) {
                        crate::ast::CompareOp::Le
                    } else {
                        crate::ast::CompareOp::Eq
                    };
                    flt.stat_bounds.push(crate::v2::ir::StatBound {
                        stat: crate::ast::StatKind::ManaValue,
                        op,
                        value: Box::new(crate::v2::ir::ValueExpr::Const(n)),
                        total: false,
                        base: false,
                    });
                } else {
                    ts.restore(mv_cp);
                }
            }
            if ts.eat_phrase(&["can't", "be", "countered"]) {
                return Ok(StaticAbility::NextSpellModifier {
                    filter: flt,
                    effect: Box::new(StaticAbility::RuleRestriction {
                        subject: None,
                        rule: RuleRestrictionKind::CantBeCountered,
                        condition,
                    }),
                });
            }
            if ts.eat_phrase(&["can", "be", "cast", "as", "though", "it", "had", "flash"]) {
                return Ok(StaticAbility::NextSpellModifier {
                    filter: flt.clone(),
                    effect: Box::new(StaticAbility::ZoneCastPermission {
                        player,
                        filter: Some(flt),
                        subject: None,
                        zone: None,
                        mode: CastPermissionMode::AsThoughFlash { extra_cost: None },
                        condition,
                    }),
                });
            }
            if ts.eat_any_phrase(&[
                &[
                    "can", "be", "cast", "without", "paying", "its", "mana", "cost",
                ],
                &[
                    "may", "be", "cast", "without", "paying", "its", "mana", "cost",
                ],
            ]) {
                return Ok(StaticAbility::NextSpellModifier {
                    filter: flt.clone(),
                    effect: Box::new(StaticAbility::ZoneCastPermission {
                        player,
                        filter: Some(flt),
                        subject: None,
                        zone: None,
                        mode: CastPermissionMode::WithoutPaying,
                        condition,
                    }),
                });
            }
            if ts.eat_phrase(&["that", "mana", "from"])
                && let Ok(source) = try_parse(ts, parse_object_filter)
                && !source.is_empty()
                && ts.eat_phrase(&["was", "spent", "to", "cast", "has"])
                && let Ok(keyword) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
            {
                return Ok(StaticAbility::FirstSpellWithManaSourceGainsKeyword { source, keyword });
            }
            if ts.eat_word("has")
                && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
            {
                return Ok(StaticAbility::NextSpellModifier {
                    filter: flt.clone(),
                    effect: Box::new(StaticAbility::GrantKeywords {
                        subject: SubjectRef::Group(Box::new(flt)),
                        keywords,
                        condition,
                    }),
                });
            }
            if ts.eat_word("costs")
                && let Some(delta) = ts.eat_mana_cost()
                && (ts.eat_phrase(&["less", "to", "cast"]) || ts.eat_word("less"))
            {
                let scale = opt(ts, parse_static_scale_expr);
                let cost_mod = StaticAbility::CostModifier {
                    subject: flt.clone(),
                    self_spell: false,
                    delta,
                    less: true,
                    scale,
                    min_mana: None,
                    condition: condition.clone(),
                };
                let effect = if ts.eat_phrase(&[
                    "and", "can", "be", "cast", "as", "though", "it", "had", "flash",
                ]) {
                    StaticAbility::Compound(vec![
                        cost_mod,
                        StaticAbility::ZoneCastPermission {
                            player,
                            filter: Some(flt.clone()),
                            subject: None,
                            zone: None,
                            mode: CastPermissionMode::AsThoughFlash { extra_cost: None },
                            condition,
                        },
                    ])
                } else {
                    cost_mod
                };
                return Ok(StaticAbility::NextSpellModifier {
                    filter: flt,
                    effect: Box::new(effect),
                });
            }
        }
    }
    ts.restore(cp);
    Err(ts.err("not a next-spell modifier"))
}

/// Parse `[The first ]<filter> [<caster> cast(s)] [each turn] cost(s) {M} more/less to cast [for each <expr>]`.
pub(super) fn parse_cost_modifier(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    let _ = ts.eat_word("each");
    let mut nth_spell: Option<u8> = None;
    if ts.eat_phrase(&["the", "first"]) {
        nth_spell = Some(1);
    } else if ts.eat_phrase(&["the", "second"]) {
        nth_spell = Some(2);
    }

    let self_only = ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]);
    let (mut flt, is_self_spell): (ObjectFilter, bool) = if self_only || ts.eat_word("it") {
        (
            ObjectFilter {
                any_spell: true,
                ..Default::default()
            },
            self_only && nth_spell.is_none(),
        )
    } else if ts.eat_phrase(&["those", "spells"]) {
        (
            ObjectFilter {
                any_spell: true,
                ..Default::default()
            },
            false,
        )
    } else if ts.eat_phrase(&["your", "commander"]) {
        (
            ObjectFilter {
                any_spell: true,
                controller: Some(ControllerRelation::You),
                flags: crate::v2::ir::FilterFlags::IS_COMMANDER,
                ..Default::default()
            },
            false,
        )
    } else {
        let first = parse_object_filter(ts)?;
        // Support `<flt1> and <flt2> [you cast] cost ...`
        let acp = ts.checkpoint();
        let parsed = if ts.eat_word("and")
            && let Ok(second) = try_parse(ts, parse_object_filter)
        {
            ObjectFilter {
                predicates: vec![FilterPredicate::AnyOf(vec![first, second])],
                ..Default::default()
            }
        } else {
            ts.restore(acp);
            first
        };
        (parsed, false)
    };

    // Preserve caster relation explicitly!
    if ts.eat_phrase(&["you", "cast"]) {
        flt.controller = Some(ControllerRelation::You);
    } else if ts.eat_phrase(&["your", "opponents", "cast"]) || ts.eat_phrase(&["opponents", "cast"])
    {
        flt.controller = Some(ControllerRelation::Opponents);
    } else if ts.eat_phrase(&["an", "opponent", "casts"]) {
        flt.controller = Some(ControllerRelation::Opponent);
    } else if ts.eat_phrase(&["enchanted", "player", "casts"]) {
        flt.controller = Some(ControllerRelation::EnchantedPlayer);
    } else if ts.eat_phrase(&["players", "cast"]) {
        // Any player
    }
    let _ = ts.eat_phrase(&["each", "turn"]);

    let mut inline_cond: Option<ConditionExpr> = None;
    if ts.eat_phrase(&["during", "your", "turn"]) {
        inline_cond = Some(ConditionExpr::Flag(ConditionFlag::IsYourTurn));
    }

    // Optional relative clauses after caster (`that share(s) a <prop> with <subj>`, `that target(s) <subj>`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["that", "share", "a"], &["that", "shares", "a"]]) {
            let prop = if ts.eat_phrase(&["card", "type"]) {
                Some(crate::v2::ir::SharedProperty::CardType)
            } else if ts.eat_word("color") {
                Some(crate::v2::ir::SharedProperty::Color)
            } else if ts.eat_phrase(&["creature", "type"]) {
                Some(crate::v2::ir::SharedProperty::CreatureType)
            } else if ts.eat_phrase(&["permanent", "type"]) {
                Some(crate::v2::ir::SharedProperty::PermanentType)
            } else {
                None
            };
            if let Some(property) = prop
                && ts.eat_word("with")
                && let Ok(reference) = try_parse(ts, crate::v2::filter::parse_subject_ref)
            {
                flt.predicates.push(FilterPredicate::SharesPropertyWith {
                    property,
                    reference: Box::new(reference),
                    negated: false,
                });
            } else {
                ts.restore(rcp);
            }
        } else if ts.eat_any_phrase(&[&["that", "target"], &["that", "targets"]])
            && let Ok(tgt) = try_parse(ts, crate::v2::filter::parse_subject_ref)
        {
            flt.predicates
                .push(FilterPredicate::TargetsSubject(Box::new(tgt)));
        } else {
            ts.restore(rcp);
        }
    }

    if let Some(n) = nth_spell {
        flt.predicates
            .push(FilterPredicate::NthSpellCastThisTurn(n));
    }

    if !(ts.eat_word("cost") || ts.eat_word("costs")) {
        return Err(ts.err("expected `cost` or `costs` in cost modifier"));
    }

    // `<flt> cost(s) an additional <cost> to cast` (`Terror of the Peaks`)
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["an", "additional"]) {
            let cost_opt = if let Ok(amt) = try_parse(ts, crate::v2::value::parse_value_expr)
                && ts.eat_word("life")
            {
                Some(vec![crate::v2::ir::Cost::PayLife(amt)])
            } else {
                try_parse(ts, crate::v2::cost::parse_cost_list)
                    .ok()
                    .filter(|c| !c.is_empty())
            };
            if let Some(costs) = cost_opt
                && ts.eat_phrase(&["to", "cast"])
            {
                let mut final_cond = condition;
                if let Some(c) = inline_cond {
                    final_cond = Some(match final_cond {
                        Some(prev) => ConditionExpr::And(Box::new(prev), Box::new(c)),
                        None => c,
                    });
                }
                let inner = StaticAbility::AdditionalCost {
                    costs,
                    optional: false,
                    spell_filter: Some(flt),
                };
                return Ok(match final_cond {
                    Some(c) => StaticAbility::Conditional {
                        condition: c,
                        inner: Box::new(inner),
                    },
                    None => inner,
                });
            }
        }
        ts.restore(acp);
    }

    // `<flt> cost(s) <N> life more to cast [for each <scale>]`
    {
        let lcp = ts.checkpoint();
        if let Ok(amt) = try_parse(ts, crate::v2::value::parse_value_expr)
            && ts.eat_word("life")
            && ts.eat_phrase(&["more", "to", "cast"])
        {
            let scale = parse_cost_scale_expr(ts);
            let mut final_cond = condition;
            if let Some(c) = inline_cond {
                final_cond = Some(match final_cond {
                    Some(prev) => ConditionExpr::And(Box::new(prev), Box::new(c)),
                    None => c,
                });
            }
            let inner = StaticAbility::AdditionalNonManaCost {
                subject: flt,
                is_activation: false,
                mana_abilities_only: false,
                self_only,
                cost: crate::v2::ir::Cost::PayLife(amt),
                scale,
            };
            return Ok(match final_cond {
                Some(c) => StaticAbility::Conditional {
                    condition: c,
                    inner: Box::new(inner),
                },
                None => inner,
            });
        }
        ts.restore(lcp);
    }

    let delta = ts
        .eat_mana_cost()
        .ok_or_else(|| ts.err("expected mana delta in cost modifier"))?;

    let less = if ts.eat_phrase(&["less", "to", "cast"]) {
        true
    } else if ts.eat_phrase(&["more", "to", "cast"]) {
        false
    } else {
        return Err(ts.err("expected `less to cast` or `more to cast`"));
    };

    let scale = parse_cost_scale_expr(ts);
    let extra_cond = if ts.eat_word("if") {
        Some(parse_static_condition(ts)?)
    } else if ts.eat_phrase(&["during", "your", "end", "step"]) {
        Some(ConditionExpr::EventCheck(EventCheckKind::DuringStep(
            TurnStepAst::EndStep,
        )))
    } else if ts.eat_phrase(&["during", "your", "turn"]) {
        Some(ConditionExpr::Flag(ConditionFlag::IsYourTurn))
    } else if ts.eat_phrase(&["except", "during", "its", "controller's", "turn"])
        || ts.eat_phrase(&["except", "during", "their", "controllers'", "turns"])
    {
        Some(ConditionExpr::Not(Box::new(ConditionExpr::Flag(
            ConditionFlag::IsYourTurn,
        ))))
    } else {
        None
    };
    let mut final_cond = condition;
    for c in [inline_cond, extra_cond].into_iter().flatten() {
        final_cond = Some(match final_cond {
            Some(prev) => ConditionExpr::And(Box::new(prev), Box::new(c)),
            None => c,
        });
    }

    let first_mod = StaticAbility::CostModifier {
        subject: flt.clone(),
        self_spell: is_self_spell,
        delta,
        less,
        scale,
        min_mana: None,
        condition: final_cond.clone(),
    };
    // Optional second cost modifier conjunct (`and {M} less/more to cast [for each ...]`)
    let and_cp = ts.checkpoint();
    if ts.eat_word("and")
        && let Some(delta2) = ts.eat_mana_cost()
    {
        let less2 = if ts.eat_phrase(&["less", "to", "cast"]) {
            Some(true)
        } else if ts.eat_phrase(&["more", "to", "cast"]) {
            Some(false)
        } else {
            None
        };
        if let Some(less2) = less2 {
            let scale2 = parse_cost_scale_expr(ts);
            return Ok(StaticAbility::Compound(vec![
                first_mod,
                StaticAbility::CostModifier {
                    subject: flt,
                    self_spell: is_self_spell,
                    delta: delta2,
                    less: less2,
                    scale: scale2,
                    min_mana: None,
                    condition: final_cond,
                },
            ]));
        }
    }
    ts.restore(and_cp);

    Ok(first_mod)
}

fn parse_cost_scale_expr(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ValueExpr> {
    use crate::v2::ir::{PriorActionKind, TurnEventKind, ValueExpr};
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each"])
        && let Ok(val) = try_parse(ts, crate::v2::value::parse_for_each_expr)
        && matches!(val, ValueExpr::CommanderCastCount(_))
    {
        return Some(val);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["for", "each", "other", "spell", "cast", "this", "turn"]) {
        return Some(ValueExpr::EventCountThisTurn {
            event: TurnEventKind::SpellCast,
            player: None,
            exclude_first: true,
        });
    }
    if ts.eat_phrase(&["for", "each", "permanent", "sacrificed", "this", "way"]) {
        return Some(ValueExpr::PriorActionCount(
            PriorActionKind::SacrificedThisWay,
        ));
    }
    if ts.eat_phrase(&["for", "each", "counter", "removed", "this", "way"]) {
        return Some(ValueExpr::PriorActionCount(
            PriorActionKind::CountersRemovedThisWay,
        ));
    }
    if ts.eat_phrase(&[
        "for",
        "each",
        "card",
        "you've",
        "cycled",
        "or",
        "discarded",
        "this",
        "turn",
    ]) {
        return Some(ValueExpr::EventCountThisTurn {
            event: TurnEventKind::CardDiscarded,
            player: Some(PlayerRef::You),
            exclude_first: false,
        });
    }
    if ts.eat_phrase(&[
        "for",
        "each",
        "card",
        "your",
        "opponents",
        "have",
        "drawn",
        "this",
        "turn",
    ]) {
        return Some(ValueExpr::EventCountThisTurn {
            event: TurnEventKind::CardDrawn,
            player: Some(PlayerRef::EachOpponent),
            exclude_first: false,
        });
    }
    if ts.eat_phrase(&[
        "for", "each", "creature", "you", "attacked", "with", "this", "turn",
    ]) {
        return Some(ValueExpr::Count(Box::new(ObjectFilter {
            any_types: crate::ast::CardTypeMask::CREATURE,
            controller: Some(ControllerRelation::You),
            flags: crate::v2::ir::FilterFlags::ATTACKED_THIS_TURN,
            ..Default::default()
        })));
    }
    ts.restore(cp);
    let scale_start = ts.pos;
    let mut parsed = opt(ts, parse_static_scale_expr)?;
    let scale_end = ts.pos;
    if let ValueExpr::Count(ref mut flt) = parsed
        && flt.controller == Some(ControllerRelation::ThatPlayer)
        && scale_end >= scale_start + 3
    {
        let tail = &ts.tokens[scale_end - 3..scale_end];
        let ends_with_its_controller_controls = matches!(
            (&tail[0].kind, &tail[1].kind, &tail[2].kind),
            (
                crate::v2::lexer::TokenKind::Word(w0),
                crate::v2::lexer::TokenKind::Word(w1),
                crate::v2::lexer::TokenKind::Word(w2),
            ) if (w0.eq_ignore_ascii_case("its") || w0.eq_ignore_ascii_case("their"))
                && w1.eq_ignore_ascii_case("controller")
                && w2.eq_ignore_ascii_case("controls")
        );
        if ends_with_its_controller_controls {
            flt.controller = Some(ControllerRelation::ItsController);
        }
    }
    Some(parsed)
}
