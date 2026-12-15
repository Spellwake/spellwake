//! Activation/cast restriction, additional-combat, and temporary-static clause helpers for `v2`.

use crate::ast::{CardTypeMask, ColorMask, Rounding};
use crate::v2::clause::find_phrase_index;
use crate::v2::condition::parse_condition;
use crate::v2::filter::{parse_object_filter, parse_zone_ref};
use crate::v2::ir::{
    ActivationRestriction, ChoiceKind, CombatStepKind, CompiledFaceV2, CountSpec, CounterKind,
    Duration, Effect, EntryModifiers, LibraryPosition, ObjectFilter, ObjectMutation, ParseStage,
    PlayerActionKind, PlayerMutation, PlayerRef, Replacement, RuleRestrictionKind, StaticAbility,
    SubjectRef, ValueExpr, ZoneDest, ZoneKind, ZoneOpKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::static_ability::parse_static_ability;
use crate::vocab::{lookup_card_type, lookup_color};

pub(super) fn eat_additional_turn_step(
    ts: &mut TokenStream<'_>,
) -> Option<(crate::ast::TurnStepAst, bool)> {
    use crate::ast::TurnStepAst;
    const STEP_TABLE: &[(&[&str], TurnStepAst, bool)] = &[
        (&["upkeep", "steps"], TurnStepAst::Upkeep, false),
        (&["upkeep", "step"], TurnStepAst::Upkeep, false),
        (&["upkeeps"], TurnStepAst::Upkeep, false),
        (&["upkeep"], TurnStepAst::Upkeep, false),
        (&["untap", "steps"], TurnStepAst::UntapStep, false),
        (&["untap", "step"], TurnStepAst::UntapStep, false),
        (&["beginning", "phases"], TurnStepAst::UntapStep, true),
        (&["beginning", "phase"], TurnStepAst::UntapStep, true),
        (&["draw", "steps"], TurnStepAst::DrawStep, false),
        (&["draw", "step"], TurnStepAst::DrawStep, false),
        (
            &["precombat", "main", "phases"],
            TurnStepAst::PrecombatMain,
            false,
        ),
        (
            &["precombat", "main", "phase"],
            TurnStepAst::PrecombatMain,
            false,
        ),
        (
            &["postcombat", "main", "phases"],
            TurnStepAst::PostcombatMain,
            false,
        ),
        (
            &["postcombat", "main", "phase"],
            TurnStepAst::PostcombatMain,
            false,
        ),
        (&["main", "phases"], TurnStepAst::MainPhase, false),
        (&["main", "phase"], TurnStepAst::MainPhase, false),
        (&["end", "steps"], TurnStepAst::EndStep, false),
        (&["end", "step"], TurnStepAst::EndStep, false),
        (&["cleanup", "steps"], TurnStepAst::CleanupStep, false),
        (&["cleanup", "step"], TurnStepAst::CleanupStep, false),
    ];
    STEP_TABLE
        .iter()
        .find_map(|&(phrase, step, is_beg)| ts.eat_phrase(phrase).then_some((step, is_beg)))
}

pub(super) fn parse_additional_combat(ts: &mut TokenStream<'_>) -> PResult<Effect> {
    let _ = ts.eat_any_phrase(&[
        &["after", "the", "first", "combat", "phase", "this", "turn"],
        &["after", "this", "phase"],
        &["after", "this", "main", "phase"],
        &["after", "this", "combat", "phase"],
    ]);
    let _ = ts.eat_comma();
    if ts.eat_phrase(&["there", "are"]) {
        let cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["additional", "combat", "phases"])
        {
            let _ = ts.eat_phrase(&["after", "this", "phase"]);
            return Ok(Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Count(crate::v2::ir::ValueExpr::Const(n)),
                body: vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::AdditionalCombat {
                        followed_by_main: false,
                    },
                    Duration::UntilEndOfTurn,
                )],
            });
        }
        ts.restore(cp);
        if let Ok(count) = try_parse(ts, crate::v2::value::parse_value_expr)
            && ts.eat_word("additional")
            && let Some((step, is_beginning_phase)) = eat_additional_turn_step(ts)
        {
            let _ = ts.eat_any_phrase(&[
                &["after", "this", "phase"],
                &["after", "this", "step"],
                &["after", "this", "one"],
            ]);
            return Ok(Effect::AdditionalStep {
                player: None,
                step,
                is_beginning_phase,
                count,
            });
        }
        ts.restore(cp);
    }
    if ts.eat_any_phrase(&[
        &["there", "is", "an", "additional", "combat", "phase"],
        &["there's", "an", "additional", "combat", "phase"],
    ]) {
        let _ = ts.eat_phrase(&["after", "this", "phase"]);
        let fcp = ts.checkpoint();
        let _ = ts.eat_comma();
        let followed_by_main =
            ts.eat_phrase(&["followed", "by", "an", "additional", "main", "phase"]);
        if !followed_by_main {
            ts.restore(fcp);
        }
        return Ok(mutate_player(
            PlayerRef::You,
            PlayerMutation::AdditionalCombat { followed_by_main },
            Duration::UntilEndOfTurn,
        ));
    }
    {
        let scp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["there", "is", "an", "additional"],
            &["there's", "an", "additional"],
        ]) && let Some((step, is_beginning_phase)) = eat_additional_turn_step(ts)
        {
            let _ = ts.eat_any_phrase(&[
                &["after", "this", "phase"],
                &["after", "this", "step"],
                &["after", "this", "one"],
            ]);
            return Ok(Effect::AdditionalStep {
                player: None,
                step,
                is_beginning_phase,
                count: ValueExpr::Const(1),
            });
        }
        ts.restore(scp);
    }
    Err(ts.err("expected additional combat phase clause"))
}

/// Parse extended mana-spend purposes inside `Spend this mana only to ...` and
/// `This mana can't be spent to ...`.
pub(super) fn try_parse_extra_mana_spend_purpose(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::ManaSpendPurpose> {
    use crate::v2::ir::ManaSpendPurpose;
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["foretell", "cards"], &["foretell", "a", "card"]]) {
        let _ = ts.eat_phrase(&["from", "your", "hand"]);
        return Some(ManaSpendPurpose::Foretell);
    }
    if ts.eat_any_phrase(&[
        &["gain", "a", "class", "level"],
        &["gain", "class", "levels"],
    ]) {
        return Some(ManaSpendPurpose::GainClassLevel);
    }
    if ts.eat_any_phrase(&[&["unlock", "a", "door"], &["unlock", "doors"]]) {
        return Some(ManaSpendPurpose::UnlockDoor);
    }
    if ts.eat_any_phrase(&[&["pay", "a", "morph", "cost"], &["pay", "morph", "costs"]]) {
        return Some(ManaSpendPurpose::PayMorphCost);
    }
    {
        let tcp = ts.checkpoint();
        if ts.eat_word("turn")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["face", "up"])
        {
            return Some(ManaSpendPurpose::TurnFaceUp(Some(Box::new(flt))));
        }
        ts.restore(tcp);
    }
    if ts.eat_phrase(&["pay", "a", "mana", "cost"]) && ts.eat_phrase(&["to", "turn"]) {
        if ts.eat_phrase(&["a", "manifested", "creature", "face", "up"]) {
            return Some(ManaSpendPurpose::TurnManifestedFaceUp);
        }
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["face", "up"])
        {
            return Some(ManaSpendPurpose::TurnFaceUp(Some(Box::new(flt))));
        }
    }
    ts.restore(cp);
    if ts.eat_phrase(&["activate", "this", "ability"]) {
        return Some(ManaSpendPurpose::ActivateThisAbilityWithColor);
    }
    if ts.eat_phrase(&["pay", "generic", "mana", "costs"]) {
        return Some(ManaSpendPurpose::GenericManaCosts);
    }
    if ts.eat_phrase(&["cast", "your", "second", "spell", "in", "a", "turn"]) {
        return Some(ManaSpendPurpose::CastNthSpellInTurn(2));
    }
    if ts.eat_phrase(&["pay", "un-costs"]) {
        return Some(ManaSpendPurpose::PayUnCosts);
    }
    const ACTIVATE_PURPOSES: &[&[&str]] = &[
        &["pay", "cumulative", "upkeep", "costs"],
        &["pay", "a", "disturb", "cost"],
        &["activate", "power-up", "abilities"],
        &["activate", "equip", "abilities"],
        &["activate", "an", "equip", "ability"],
    ];
    if ts.eat_any_phrase(ACTIVATE_PURPOSES) {
        return Some(ManaSpendPurpose::ActivateAbilities(None));
    }
    if ts.eat_any_phrase(&[
        &["pay", "a", "cost", "that", "contains"],
        &["pay", "costs", "that", "contain"],
    ]) && let Some(mc) = ts.eat_mana_cost()
    {
        if mc.symbols == [crate::v2::ir::ManaSymbol::Colorless] {
            return Some(ManaSpendPurpose::CostsContainingColorless);
        }
        if mc.symbols == [crate::v2::ir::ManaSymbol::VariableX] {
            return Some(ManaSpendPurpose::CostsContainingX);
        }
    }
    ts.restore(cp);
    if ts.eat_phrase(&["cast", "the", "last", "card", "exiled", "with"]) && ts.eat_tilde() {
        return Some(ManaSpendPurpose::CastLastExiledWithSelf);
    }
    ts.restore(cp);
    // `cast a Time Lord or Alien spell` / `activate an ability of a Time Lord or Alien`
    let time_lord_alien = |any_spell: bool| {
        let mut flt = ObjectFilter {
            any_spell,
            subtypes_match_any: true,
            ..Default::default()
        };
        flt.subtypes.push("Time Lord".to_string());
        flt.subtypes.push("Alien".to_string());
        flt
    };
    if ts.eat_phrase(&["cast", "a", "time", "lord", "or", "alien", "spell"]) {
        return Some(ManaSpendPurpose::CastSpells(Some(time_lord_alien(true))));
    }
    if ts.eat_any_phrase(&[
        &[
            "activate", "an", "ability", "of", "a", "time", "lord", "or", "alien",
        ],
        &[
            "activate",
            "abilities",
            "of",
            "a",
            "time",
            "lord",
            "or",
            "alien",
        ],
    ]) {
        return Some(ManaSpendPurpose::ActivateAbilities(Some(time_lord_alien(
            false,
        ))));
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_temporary_static_clause(ts: &mut TokenStream<'_>) -> PResult<Effect> {
    // `players and permanents can't be the targets of spells or activated abilities`
    if ts.eat_phrase(&[
        "players",
        "and",
        "permanents",
        "can't",
        "be",
        "the",
        "targets",
        "of",
    ]) {
        let src = if ts.eat_phrase(&["spells", "or", "activated", "abilities"]) {
            ObjectFilter {
                any_spell: true,
                is_ability: true,
                predicates: vec![crate::v2::ir::FilterPredicate::ActivatedAbilityOnly],
                ..Default::default()
            }
        } else {
            parse_object_filter(ts)?
        };
        return Ok(apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::Compound(vec![
                    SubjectRef::Player(PlayerRef::EachPlayer),
                    SubjectRef::All(Box::new(ObjectFilter {
                        any_permanent: true,
                        ..Default::default()
                    })),
                ])),
                rule: RuleRestrictionKind::CantBeTargetedBy(Box::new(src)),
                condition: None,
            },
            Duration::UntilEndOfTurn,
        ));
    }
    // `The next enchantment spell you cast this turn can't be countered`
    if ts.peek_phrase(&["the", "next"]) {
        return Ok(apply_continuous(
            parse_static_ability(ts)?,
            Duration::UntilEndOfTurn,
        ));
    }
    Err(ts.err("not a temporary static clause"))
}

pub(super) fn parse_activation_restrictions(
    ts: &mut TokenStream<'_>,
) -> PResult<Vec<ActivationRestriction>> {
    {
        let nm_cp = ts.checkpoint();
        if ts.eat_phrase(&["activate", "no", "more", "than"]) {
            let count = if ts.eat_word("once") {
                Some(1u8)
            } else if ts.eat_word("twice") {
                Some(2u8)
            } else if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_word("times")
            {
                Some(n)
            } else {
                None
            };
            if let Some(n) = count
                && ts.eat_phrase(&["each", "turn"])
            {
                let res = if n == 1 {
                    ActivationRestriction::OnceEachTurn
                } else {
                    ActivationRestriction::MaxTimesPerTurn(n)
                };
                return Ok(vec![res]);
            }
        }
        ts.restore(nm_cp);
    }
    let valid_head = ts.eat_phrase(&["activate", "only"])
        || ts.eat_phrase(&["cast", "this", "spell", "only"])
        || {
            let cp = ts.checkpoint();
            if ts.eat_word("cast") && ts.eat_tilde() && ts.eat_word("only") {
                true
            } else {
                ts.restore(cp);
                false
            }
        };
    if !valid_head {
        return Err(ts.err("expected `Activate only` or `Cast ... only`"));
    }
    let mut out = Vec::new();
    let mut pending_or = false;
    loop {
        let start_len = out.len();
        if ts.eat_phrase(&["as", "a", "sorcery"]) {
            out.push(ActivationRestriction::AsSorcery);
        } else if ts.eat_phrase(&["as", "an", "instant"]) {
            out.push(ActivationRestriction::AsInstant);
        } else if ts.eat_phrase(&["during", "your", "upkeep"]) {
            out.push(ActivationRestriction::DuringYourUpkeep);
        } else if ts.eat_phrase(&["during", "any", "upkeep", "step"])
            || ts.eat_phrase(&["during", "any", "upkeep"])
            || ts.eat_phrase(&["during", "any", "player's", "upkeep"])
            || ts.eat_phrase(&["during", "each", "player's", "upkeep"])
            || ts.eat_phrase(&["during", "each", "upkeep"])
        {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::EventCheck(
                    crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::Upkeep),
                ),
            )));
        } else if ts.eat_phrase(&["during", "an", "opponent's", "upkeep"])
            || ts.eat_phrase(&["during", "each", "opponent's", "upkeep"])
        {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Not(Box::new(
                        crate::v2::ir::ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::IsYourTurn,
                        ),
                    ))),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::Upkeep),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "your", "draw", "step"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(
                            crate::ast::TurnStepAst::DrawStep,
                        ),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "your", "precombat", "main", "phase"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(
                            crate::ast::TurnStepAst::PrecombatMain,
                        ),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "your", "postcombat", "main", "phase"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(
                            crate::ast::TurnStepAst::PostcombatMain,
                        ),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "your", "main", "phase"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(
                            crate::ast::TurnStepAst::MainPhase,
                        ),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "your", "end", "step"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::EndStep),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "an", "opponent's", "end", "step"])
            || ts.eat_phrase(&["during", "each", "opponent's", "end", "step"])
        {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::And(
                    Box::new(crate::v2::ir::ConditionExpr::Not(Box::new(
                        crate::v2::ir::ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::IsYourTurn,
                        ),
                    ))),
                    Box::new(crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::EndStep),
                    )),
                ),
            )));
        } else if ts.eat_phrase(&["during", "any", "end", "step"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::EventCheck(
                    crate::v2::ir::EventCheckKind::DuringStep(crate::ast::TurnStepAst::EndStep),
                ),
            )));
        } else if ts.eat_phrase(&["during", "your", "declare", "attackers", "step"]) {
            out.push(ActivationRestriction::DuringYourTurn);
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareAttackers,
            ));
        } else if ts.eat_phrase(&["during", "your", "declare", "blockers", "step"]) {
            out.push(ActivationRestriction::DuringYourTurn);
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareBlockers,
            ));
        } else if ts.eat_phrase(&["during", "your", "turn"])
            || ts.eat_phrase(&["on", "your", "turn"])
        {
            out.push(ActivationRestriction::DuringYourTurn);
            if ts.eat_comma() && ts.eat_phrase(&["before", "attackers", "are", "declared"]) {
                out.push(ActivationRestriction::BeforeAttackers);
            } else if ts.eat_phrase(&["after", "their", "upkeep", "step"])
                || ts.eat_phrase(&["after", "the", "upkeep", "step"])
            {
                out.push(ActivationRestriction::OnlyIf(Box::new(
                    crate::v2::ir::ConditionExpr::Not(Box::new(
                        crate::v2::ir::ConditionExpr::EventCheck(
                            crate::v2::ir::EventCheckKind::DuringStep(
                                crate::ast::TurnStepAst::Upkeep,
                            ),
                        ),
                    )),
                )));
            }
        } else if ts.eat_phrase(&["during", "an", "opponent's", "turn"])
            || ts.eat_phrase(&["on", "an", "opponent's", "turn"])
            || ts.eat_phrase(&["during", "opponents'", "turns"])
        {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::Not(Box::new(crate::v2::ir::ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::IsYourTurn,
                ))),
            )));
            if ts.eat_comma() && ts.eat_phrase(&["before", "attackers", "are", "declared"]) {
                out.push(ActivationRestriction::BeforeAttackers);
            } else if ts.eat_phrase(&["after", "their", "upkeep", "step"])
                || ts.eat_phrase(&["after", "the", "upkeep", "step"])
            {
                out.push(ActivationRestriction::OnlyIf(Box::new(
                    crate::v2::ir::ConditionExpr::Not(Box::new(
                        crate::v2::ir::ConditionExpr::EventCheck(
                            crate::v2::ir::EventCheckKind::DuringStep(
                                crate::ast::TurnStepAst::Upkeep,
                            ),
                        ),
                    )),
                )));
            }
        } else if ts.eat_phrase(&["during", "combat", "on", "an", "opponent's", "turn"])
            || ts.eat_phrase(&["during", "combat", "on", "opponents'", "turns"])
        {
            out.push(ActivationRestriction::DuringCombat);
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::Not(Box::new(crate::v2::ir::ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::IsYourTurn,
                ))),
            )));
            let bcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["before", "blockers", "are", "declared"]) {
                out.push(ActivationRestriction::DuringCombatStep(
                    CombatStepKind::DeclareAttackers,
                ));
            } else {
                ts.restore(bcp);
            }
        } else if ts.eat_phrase(&["during", "combat", "on", "your", "turn"]) {
            out.push(ActivationRestriction::DuringCombat);
            out.push(ActivationRestriction::DuringYourTurn);
            let bcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["before", "blockers", "are", "declared"]) {
                out.push(ActivationRestriction::DuringCombatStep(
                    CombatStepKind::DeclareAttackers,
                ));
            } else {
                ts.restore(bcp);
            }
        } else if ts.eat_phrase(&["during", "the", "declare", "attackers", "step"]) {
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareAttackers,
            ));
            push_optional_turn_owner_restriction(ts, &mut out);
        } else if ts.eat_phrase(&["during", "the", "declare", "blockers", "step"]) {
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareBlockers,
            ));
            push_optional_turn_owner_restriction(ts, &mut out);
        } else if ts.eat_phrase(&["during", "the", "combat", "damage", "step"]) {
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::CombatDamage,
            ));
            push_optional_turn_owner_restriction(ts, &mut out);
        } else if ts.eat_phrase(&["during", "the", "end", "of", "combat", "step"]) {
            out.push(ActivationRestriction::DuringEndOfCombat);
            push_optional_turn_owner_restriction(ts, &mut out);
        } else if ts.eat_phrase(&["during", "combat", "before", "blockers", "are", "declared"]) {
            out.push(ActivationRestriction::DuringCombatBeforeBlockers);
        } else if ts.eat_phrase(&["during", "combat", "after", "blockers", "are", "declared"]) {
            out.push(ActivationRestriction::DuringCombat);
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareBlockers,
            ));
        } else if ts.eat_phrase(&["before", "the", "combat", "damage", "step"]) {
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareBlockers,
            ));
        } else if ts.eat_phrase(&["after", "combat"]) {
            out.push(ActivationRestriction::OnlyIf(Box::new(
                crate::v2::ir::ConditionExpr::EventCheck(
                    crate::v2::ir::EventCheckKind::DuringStep(
                        crate::ast::TurnStepAst::PostcombatMain,
                    ),
                ),
            )));
        } else if ts.eat_phrase(&["before", "combat"]) {
            out.push(ActivationRestriction::BeforeCombat);
        } else if ts.eat_any_phrase(&[
            &["before", "the", "end", "of", "combat", "step"],
            &["before", "attackers", "are", "declared"],
        ]) {
            out.push(ActivationRestriction::BeforeAttackers);
        } else if ts.eat_phrase(&["during", "combat"]) {
            out.push(ActivationRestriction::DuringCombat);
        } else if ts.eat_phrase(&["before", "blockers", "are", "declared"]) {
            out.push(ActivationRestriction::DuringCombatStep(
                CombatStepKind::DeclareAttackers,
            ));
        } else if ts.eat_phrase(&["once", "each", "turn"]) {
            out.push(ActivationRestriction::OnceEachTurn);
        } else if ts.eat_word("once") {
            out.push(ActivationRestriction::Once);
        } else if ts.eat_phrase(&["if", "you've", "controlled"])
            && ts.eat_tilde()
            && ts.eat_phrase(&[
                "continuously",
                "since",
                "the",
                "beginning",
                "of",
                "your",
                "most",
                "recent",
                "turn",
            ])
        {
            out.push(ActivationRestriction::ControlledContinuously);
        } else if ts.eat_word("if") {
            // Split before trailing `[,] and only ...` (`Activate only if <cond> [or if <cond2>][,] and only once each turn`)
            if let Some(ao_idx) = find_phrase_index(ts.tokens, ts.pos, &["and", "only"])
                && ao_idx > ts.pos
            {
                let end_idx = if matches!(ts.tokens[ao_idx - 1].kind, TokenKind::Comma) {
                    ao_idx - 1
                } else {
                    ao_idx
                };
                let cond_slice = &ts.tokens[ts.pos..end_idx];
                let mut cond_ts = ts.sub_stream(cond_slice, ParseStage::Effect);
                let mut cond = try_parse(&mut cond_ts, parse_condition)
                    .or_else(|_| super::exotic_patterns::parse_exotic_condition(&mut cond_ts))?;
                while cond_ts.eat_phrase(&["or", "if"]) {
                    let c2 = try_parse(&mut cond_ts, parse_condition).or_else(|_| {
                        super::exotic_patterns::parse_exotic_condition(&mut cond_ts)
                    })?;
                    cond = crate::v2::ir::ConditionExpr::Or(Box::new(cond), Box::new(c2));
                }
                cond_ts.expect_eof()?;
                ts.commit_substream_eof(end_idx, &cond_ts);
                out.push(ActivationRestriction::OnlyIf(Box::new(cond)));
            } else {
                let mut cond = try_parse(ts, parse_condition)
                    .or_else(|_| super::exotic_patterns::parse_exotic_condition(ts))?;
                while ts.eat_phrase(&["or", "if"]) {
                    let c2 = try_parse(ts, parse_condition)
                        .or_else(|_| super::exotic_patterns::parse_exotic_condition(ts))?;
                    cond = crate::v2::ir::ConditionExpr::Or(Box::new(cond), Box::new(c2));
                }
                out.push(ActivationRestriction::OnlyIf(Box::new(cond)));
            }
        } else if ts.eat_phrase(&["from", "sunrise", "to", "sunset"]) {
            out.push(ActivationRestriction::TimeOfDay {
                from_sunrise_to_sunset: true,
            });
        } else if ts.eat_phrase(&["from", "sunset", "to", "sunrise"]) {
            out.push(ActivationRestriction::TimeOfDay {
                from_sunrise_to_sunset: false,
            });
        } else {
            return Err(ts.err("expected timing restriction after `Activate only`"));
        }
        if pending_or {
            pending_or = false;
            if start_len > 0 && out.len() > start_len {
                let next = out.remove(start_len);
                let prev = out.remove(start_len - 1);
                out.insert(
                    start_len - 1,
                    ActivationRestriction::Or(Box::new(prev), Box::new(next)),
                );
            }
        }
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        if ts.eat_phrase(&["or", "only"]) || ts.eat_word("or") {
            pending_or = true;
            continue;
        }
        if ts.eat_phrase(&["and", "only"])
            || ts.eat_word("and")
            || (had_comma && ts.eat_word("only"))
        {
            continue;
        }
        ts.restore(sep_cp);
        break;
    }
    Ok(out)
}

/// Parse extended restriction, ability-rule, and additional-cost sentences in effect bodies.
pub(super) fn parse_extra_restriction_or_cost_sentence(
    ts: &mut TokenStream<'_>,
) -> PResult<Vec<Effect>> {
    use crate::v2::parser::try_parse;

    // 1. `This ability ...` (triggers only once/if, costs {M} less/more if)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["this", "ability"]) {
            if ts.eat_phrase(&["can't", "cause", "the", "total", "number", "of"])
                && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_word("on")
                && (ts.eat_tilde() || ts.eat_word("it"))
                && ts.eat_phrase(&["to", "be", "greater", "than"])
                && let Some(max) = ts.next_number(false).and_then(|n| u16::try_from(n).ok())
                && ts.is_eof()
            {
                return Ok(vec![Effect::AbilityCounterCap { kind, max }]);
            }
            ts.restore(cp);
            if !ts.eat_phrase(&["this", "ability"]) {
                return Err(ts.err("expected `this ability`"));
            }
            if ts.eat_phrase(&["can't", "be", "copied"]) {
                let mut out = vec![Effect::MutateObject {
                    subject: SubjectRef::SelfObject,
                    mutation: crate::v2::ir::ObjectMutation::ApplyRule(
                        crate::v2::ir::RuleRestrictionKind::CantBeCopied,
                    ),
                    duration: Duration::Permanent,
                }];
                if ts.eat_phrase(&["and", "x", "can't", "be"]) && ts.next_number(false) == Some(0) {
                    out.push(Effect::MutatePlayer {
                        player: PlayerRef::You,
                        mutation: crate::v2::ir::PlayerMutation::Action(
                            crate::v2::ir::PlayerActionKind::XCantBeZero,
                        ),
                        duration: Duration::Instant,
                    });
                }
                if ts.is_eof() {
                    return Ok(out);
                }
                ts.restore(cp);
            }
            if ts.eat_phrase(&["triggers", "only", "once"]) && ts.is_eof() {
                return Ok(vec![Effect::Restriction(vec![ActivationRestriction::Once])]);
            }
            if ts.eat_phrase(&["triggers", "only", "if"])
                && let Ok(mut cond) = try_parse(ts, parse_condition)
            {
                if ts.eat_phrase(&["or", "if"])
                    && let Ok(c2) = try_parse(ts, parse_condition)
                {
                    cond = crate::v2::ir::ConditionExpr::Or(Box::new(cond), Box::new(c2));
                }
                if ts.is_eof() {
                    return Ok(vec![Effect::Restriction(vec![
                        ActivationRestriction::OnlyIf(Box::new(cond)),
                    ])]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["this", "ability", "costs"])
                && let Some(delta) = ts.eat_mana_cost()
            {
                let less = if ts.eat_phrase(&["less", "to", "activate"]) {
                    Some(true)
                } else if ts.eat_phrase(&["more", "to", "activate"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(less) = less
                    && ts.eat_word("if")
                    && let Ok(cond) = try_parse(ts, parse_condition)
                    && ts.is_eof()
                {
                    return Ok(vec![apply_continuous(
                        StaticAbility::ActivationCostModifier {
                            scope: crate::v2::ir::ActivationCostScope::ThisAbility,
                            activator: None,
                            delta,
                            less,
                            scale: None,
                            min_mana: None,
                            condition: Some(cond),
                        },
                        Duration::Permanent,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 2. `Only the player ~ is attacking may activate this ability ...`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["only", "the", "player"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["is", "attacking", "may", "activate", "this", "ability"])
        {
            let mut r = vec![ActivationRestriction::AllowedPlayer(
                PlayerRef::DefendingPlayer,
            )];
            if ts.eat_phrase(&[
                "and",
                "only",
                "during",
                "the",
                "declare",
                "attackers",
                "step",
            ]) {
                r.push(ActivationRestriction::DuringCombatStep(
                    CombatStepKind::DeclareAttackers,
                ));
            }
            if ts.is_eof() {
                return Ok(vec![Effect::Restriction(r)]);
            }
        }
        ts.restore(cp);
    }

    // 3. `As an additional cost to cast ~/<flt>, [you may] <cost>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["as", "an", "additional", "cost", "to", "cast"]) {
            let spell_filter = if ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]) {
                Some(None)
            } else if let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter) {
                Some(Some(flt))
            } else {
                None
            };
            if let Some(spell_filter) = spell_filter
                && ts.eat_comma()
            {
                let optional = ts.eat_phrase(&["you", "may"]);
                let body_cp = ts.checkpoint();
                if let Ok(costs) = try_parse(ts, crate::v2::cost::parse_cost_list)
                    && !costs.is_empty()
                    && ts.is_eof()
                {
                    return Ok(vec![apply_continuous(
                        StaticAbility::AdditionalCost {
                            costs,
                            optional,
                            spell_filter,
                        },
                        Duration::Instant,
                    )]);
                }
                if !optional && spell_filter.is_none() {
                    ts.restore(body_cp);
                    if let Ok(effs) = try_parse(ts, super::parse_sentence_top)
                        && ts.is_eof()
                    {
                        return Ok(effs);
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 4. `<player>'s maximum hand size is (reduced|increased) by <N> [dur]` (`Inspired Idea`)
    {
        let cp = ts.checkpoint();
        const HAND_SIZE_OWNER: &[(&[&str], PlayerRef)] = &[
            (&["your", "maximum", "hand", "size", "is"], PlayerRef::You),
            (
                &["each", "player's", "maximum", "hand", "size", "is"],
                PlayerRef::EachPlayer,
            ),
            (
                &["each", "opponent's", "maximum", "hand", "size", "is"],
                PlayerRef::EachOpponent,
            ),
            (
                &["that", "player's", "maximum", "hand", "size", "is"],
                PlayerRef::ThatPlayer,
            ),
            (
                &["their", "maximum", "hand", "size", "is"],
                PlayerRef::ThatPlayer,
            ),
        ];
        if let Some(player) = HAND_SIZE_OWNER
            .iter()
            .find_map(|&(p, who)| ts.eat_phrase(p).then_some(who))
        {
            let reduced = ts.eat_phrase(&["reduced", "by"]);
            let increased = !reduced && ts.eat_phrase(&["increased", "by"]);
            if (reduced || increased)
                && let Some(n) = ts.next_number(false).and_then(|v| i16::try_from(v).ok())
            {
                let dur = super::subject_verbs::parse_trailing_duration(ts)
                    .unwrap_or(Duration::Permanent);
                if ts.is_eof() {
                    let delta = if reduced { -n } else { n };
                    return Ok(vec![apply_continuous(
                        StaticAbility::HandSize {
                            player,
                            rule: crate::v2::ir::HandSizeRule::Delta(delta),
                        },
                        dur,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 6. `During your turn, ~ costs {M} less/more to cast` / `During turns other than yours, ~ costs {M} less/more to cast`
    {
        let cp = ts.checkpoint();
        let cond_opt = if ts.eat_phrase(&["during", "your", "turn"]) {
            Some(crate::v2::ir::ConditionExpr::Flag(
                crate::v2::ir::ConditionFlag::IsYourTurn,
            ))
        } else if ts.eat_phrase(&["during", "turns", "other", "than", "yours"]) {
            Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                crate::v2::ir::ConditionExpr::Flag(crate::v2::ir::ConditionFlag::IsYourTurn),
            )))
        } else {
            None
        };
        if let Some(cond) = cond_opt
            && ts.eat_comma()
            && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
            && ts.eat_word("costs")
            && let Some(delta) = ts.eat_mana_cost()
        {
            let less = if ts.eat_phrase(&["less", "to", "cast"]) {
                Some(true)
            } else if ts.eat_phrase(&["more", "to", "cast"]) {
                Some(false)
            } else {
                None
            };
            if let Some(less) = less
                && ts.is_eof()
            {
                return Ok(vec![apply_continuous(
                    StaticAbility::CostModifier {
                        subject: ObjectFilter::default(),
                        self_spell: true,
                        delta,
                        less,
                        scale: None,
                        min_mana: None,
                        condition: Some(cond),
                    },
                    Duration::Permanent,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 8. `This spell costs {M1} less/more to cast if <c1> and {M2} less/more to cast if <c2>` (`Assassin's Ink`)
    {
        let cp = ts.checkpoint();
        if (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"])) && ts.eat_word("costs") {
            let mut mods = Vec::new();
            loop {
                let m_cp = ts.checkpoint();
                if let Some(delta) = ts.eat_mana_cost() {
                    let less = if ts.eat_phrase(&["less", "to", "cast"]) {
                        Some(true)
                    } else if ts.eat_phrase(&["more", "to", "cast"]) {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(less) = less
                        && ts.eat_word("if")
                        && let Ok(cond) = try_parse(ts, parse_condition)
                    {
                        mods.push(apply_continuous(
                            StaticAbility::CostModifier {
                                subject: ObjectFilter::default(),
                                self_spell: true,
                                delta,
                                less,
                                scale: None,
                                min_mana: None,
                                condition: Some(cond),
                            },
                            Duration::Permanent,
                        ));
                        if ts.eat_word("and") {
                            continue;
                        }
                        break;
                    }
                }
                ts.restore(m_cp);
                break;
            }
            if mods.len() >= 2 && ts.is_eof() {
                return Ok(mods);
            }
        }
        ts.restore(cp);
    }

    // `<player> may activate this ability while <subj> is in any zone` (`Shellephant`)
    {
        let cp = ts.checkpoint();
        if let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["may", "activate", "this", "ability", "while"])
            && matches!(
                try_parse(ts, crate::v2::filter::parse_subject_ref),
                Ok(SubjectRef::SelfObject)
            )
            && ts.eat_phrase(&["is", "in", "any", "zone"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::Restriction(vec![
                ActivationRestriction::AnyZone,
            ])]);
        }
        ts.restore(cp);
    }

    // `Activate anywhere, anytime` (`_____`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["activate", "anywhere"])
            && ts.eat_comma()
            && ts.eat_word("anytime")
            && ts.is_eof()
        {
            return Ok(vec![Effect::Restriction(vec![
                ActivationRestriction::AnywhereAnytime,
            ])]);
        }
        ts.restore(cp);
    }

    // 9. `You can't activate this ability during combat` -> 7-way Or of all non-combat turn steps
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&[
            "you", "can't", "activate", "this", "ability", "during", "combat",
        ]) && ts.is_eof()
        {
            use crate::ast::TurnStepAst;
            use crate::v2::ir::{ConditionExpr, EventCheckKind};
            const NON_COMBAT_STEPS: [TurnStepAst; 7] = [
                TurnStepAst::UntapStep,
                TurnStepAst::Upkeep,
                TurnStepAst::DrawStep,
                TurnStepAst::PrecombatMain,
                TurnStepAst::PostcombatMain,
                TurnStepAst::EndStep,
                TurnStepAst::CleanupStep,
            ];
            let mut steps = NON_COMBAT_STEPS
                .into_iter()
                .map(|step| ConditionExpr::EventCheck(EventCheckKind::DuringStep(step)));
            if let Some(first) = steps.next() {
                let non_combat_cond = steps.fold(first, |acc, next| {
                    ConditionExpr::Or(Box::new(acc), Box::new(next))
                });
                return Ok(vec![Effect::Restriction(vec![
                    ActivationRestriction::OnlyIf(Box::new(non_combat_cond)),
                ])]);
            }
        }
        ts.restore(cp);
    }

    // `During that/this turn/combat, damage can't be prevented`
    {
        let cp = ts.checkpoint();
        let dur_opt = if ts.eat_phrase(&["during", "this", "turn"]) {
            Some(Duration::UntilEndOfTurn)
        } else if ts.eat_phrase(&["during", "that", "turn"]) {
            Some(Duration::UntilEndOfThatTurn)
        } else if ts.eat_phrase(&["during", "this", "combat"]) {
            Some(Duration::UntilEndOfCombat)
        } else if ts.eat_phrase(&["during", "that", "combat"]) {
            Some(Duration::DuringThatCombat)
        } else {
            None
        };
        if let Some(dur) = dur_opt
            && ts.eat_comma()
            && ts.eat_phrase(&["damage", "can't", "be", "prevented"])
            && ts.is_eof()
        {
            return Ok(vec![apply_continuous(
                StaticAbility::RuleRestriction {
                    subject: None,
                    rule: RuleRestrictionKind::DamageCantBePrevented,
                    condition: None,
                },
                dur,
            )]);
        }
        ts.restore(cp);
    }

    // `Only [the chosen] <filter> can attack during that/this combat [phase]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("only") {
            let flt_opt = if ts.eat_phrase(&["the", "chosen"]) {
                try_parse(ts, parse_object_filter).ok().map(|mut f| {
                    f.predicates
                        .push(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                            crate::v2::ir::PriorActionKind::ChosenThisWay,
                        ));
                    f
                })
            } else {
                try_parse(ts, parse_object_filter).ok()
            };
            if let Some(flt) = flt_opt
                && ts.eat_phrase(&["can", "attack"])
            {
                let dur_opt = if ts.eat_any_phrase(&[
                    &["during", "that", "combat", "phase"],
                    &["during", "that", "combat"],
                ]) {
                    Some(Duration::DuringThatCombat)
                } else if ts.eat_any_phrase(&[
                    &["during", "this", "combat", "phase"],
                    &["during", "this", "combat"],
                    &["this", "combat"],
                ]) {
                    Some(Duration::UntilEndOfCombat)
                } else if ts.eat_phrase(&["this", "turn"]) {
                    Some(Duration::UntilEndOfTurn)
                } else {
                    None
                };
                if let Some(duration) = dur_opt
                    && ts.is_eof()
                {
                    return Ok(vec![Effect::OnlyFilterCanAttack {
                        filter: flt,
                        duration,
                    }]);
                }
            }
        }
        ts.restore(cp);
    }

    // `You may activate [the] loyalty abilities [of <subj>] twice this turn rather than only once`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "activate"]) {
            let _ = ts.eat_word("the");
            let subj_opt = if ts.eat_phrase(&["loyalty", "abilities", "of"]) {
                try_parse(ts, crate::v2::filter::parse_subject_ref)
                    .ok()
                    .map(Some)
            } else if ts.eat_tilde() && ts.eat_phrase(&["'s", "loyalty", "abilities"]) {
                Some(Some(SubjectRef::SelfObject))
            } else if ts.eat_phrase(&["loyalty", "abilities"]) {
                Some(None)
            } else {
                None
            };
            if let Some(subj) = subj_opt {
                let additional_opt = if ts.eat_phrase(&["twice", "more", "this", "turn"]) {
                    Some(true)
                } else if ts.eat_phrase(&["twice", "this", "turn"])
                    && ts.eat_phrase(&["rather", "than", "only", "once"])
                {
                    Some(false)
                } else {
                    None
                };
                if let Some(additional) = additional_opt
                    && ts.is_eof()
                {
                    return Ok(vec![Effect::ActivateLoyaltyTwiceThisTurn {
                        subject: subj,
                        additional,
                    }]);
                }
            }
        }
        ts.restore(cp);
    }

    // `power-up abilities can't be activated` (also reachable inside `During that turn, ...`)
    {
        let cp = ts.checkpoint();
        let dur = if ts.eat_phrase(&["during", "that", "turn"]) && ts.eat_comma() {
            Duration::UntilEndOfThatTurn
        } else {
            Duration::UntilEndOfTurn
        };
        if ts.eat_phrase(&["power-up", "abilities", "can't", "be", "activated"]) && ts.is_eof() {
            return Ok(vec![apply_continuous(
                crate::v2::ir::StaticAbility::RuleRestriction {
                    subject: None,
                    rule: crate::v2::ir::RuleRestrictionKind::CategoryAbilitiesCantBeActivated(
                        crate::v2::ir::ActivationAbilityCategory::PowerUp,
                    ),
                    condition: None,
                },
                dur,
            )]);
        }
        ts.restore(cp);
    }

    // `Ignore this effect for each <filter>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["ignore", "this", "effect", "for", "each"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.is_eof()
        {
            return Ok(vec![Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Object(Box::new(flt)),
                body: vec![player_action(
                    PlayerRef::You,
                    PlayerActionKind::IgnoreThisEffect,
                    Duration::Instant,
                )],
            }]);
        }
        ts.restore(cp);
    }

    // `<player> may <cost> for that player to ignore this effect [until end of turn]`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_word("may")
            && let Ok(cost) = try_parse(ts, crate::v2::cost::parse_cost_atom)
            && ts.eat_any_phrase(&[
                &["for", "that", "player", "to", "ignore", "this", "effect"],
                &["for", "them", "to", "ignore", "this", "effect"],
                &["to", "ignore", "this", "effect"],
            ])
        {
            let duration =
                super::subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            if ts.is_eof() {
                return Ok(vec![apply_continuous(
                    StaticAbility::IgnoreEffectWithCost {
                        player,
                        cost,
                        duration: duration.clone(),
                        inner: None,
                    },
                    duration,
                )]);
            }
        }
        ts.restore(cp);
    }

    // `This cost is reduced by <mana> [for each <val>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["this", "cost", "is", "reduced", "by"])
            && let Some(delta) = ts.eat_mana_cost()
        {
            let scale = try_parse(ts, crate::v2::value::parse_for_each_expr).ok();
            if ts.is_eof() {
                return Ok(vec![Effect::CostReducedBy { delta, scale }]);
            }
        }
        ts.restore(cp);
    }

    // `You may discard ~ any time you could cast an instant`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "discard"])
            && let Ok(subject) = try_parse(ts, crate::v2::filter::parse_subject_ref)
            && ts.eat_phrase(&["any", "time"])
            && let Ok(p) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["could", "cast", "an", "instant"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::DiscardAnyTimeAsInstant { player: p, subject }]);
        }
        ts.restore(cp);
    }

    // Bidding termination sentence (`The bidding ends if the high bid stands`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "bidding", "ends", "if"])
            && ts.eat_phrase(&["the", "high", "bid", "stands"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::BiddingAction(
                crate::v2::ir::BiddingActionKind::EndIfHighBidStands,
            )]);
        }
        ts.restore(cp);
    }

    // --- Stage 4C restriction & note sentences ---
    // `Activate no more times each turn than <val>` (`Withering Wisps`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["activate", "no", "more", "times", "each", "turn", "than"])
            && let Ok(max) = try_parse(ts, crate::v2::value::parse_value_expr)
            && ts.is_eof()
        {
            return Ok(vec![Effect::ActivateLimitByValue { max }]);
        }
        ts.restore(cp);
    }

    // `Spend only mana of the chosen color to <purpose>` (`Throne of Eldraine`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&[
            "spend", "only", "mana", "of", "the", "chosen", "color", "to",
        ]) && let Some(purpose) = try_parse_extra_mana_spend_purpose(ts)
            && ts.is_eof()
        {
            return Ok(vec![mutate_player(
                PlayerRef::You,
                PlayerMutation::ManaRule(crate::v2::ir::ManaRuleKind::SpendPurpose(purpose)),
                Duration::Permanent,
            )]);
        }
        ts.restore(cp);
    }

    // `The new creature type can't be <subtype>` (`Artificial Evolution`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "new", "creature", "type", "can't", "be"])
            && let Some(w) = ts.next_word()
            && let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::NewSubtypeCantBe(sub.to_string()),
            )]);
        }
        ts.restore(cp);
    }

    // `The new targets can't be you or a permanent you control` (`Chef's Kiss`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "new", "targets", "can't", "be"])
            && let Ok(p) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && p == PlayerRef::You
            && ts.eat_word("or")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_permanent
            && flt.controller == Some(crate::ast::ControllerRelation::You)
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::NewTargetsCantBeYouOrControlled,
            )]);
        }
        ts.restore(cp);
    }

    // `Changing targets this way doesn't trigger abilities of permanents named <Name>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["changing", "targets", "this", "way", "doesn't", "trigger"])
            && ts.eat_phrase(&["abilities", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_permanent
        {
            let name_opt = flt
                .predicates
                .iter()
                .find_map(|p| match p {
                    crate::v2::ir::FilterPredicate::Named(n) => Some(n.clone()),
                    crate::v2::ir::FilterPredicate::NamedSelf => Some("~".to_string()),
                    _ => None,
                })
                .or_else(|| {
                    if ts.eat_word("named") {
                        if ts.eat_tilde() {
                            Some("~".to_string())
                        } else {
                            super::exotic_patterns::parse_proper_name_string(ts)
                        }
                    } else {
                        None
                    }
                });
            if let Some(name) = name_opt
                && ts.is_eof()
            {
                return Ok(vec![Effect::RestrictionNote(
                    crate::v2::ir::EffectRestrictionNote::ChangingTargetsDoesntTriggerNamed(name),
                )]);
            }
        }
        ts.restore(cp);
    }

    // `Only creatures can be enchanted this way` (`Retether`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["only", "creatures", "can", "be", "enchanted", "this", "way"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::OnlyCreaturesCanBeEnchanted,
            )]);
        }
        ts.restore(cp);
    }

    // `Only creatures in the chosen piles can block this turn` (`Stand or Fall`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("only")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ((flt.any_types.0 & CardTypeMask::CREATURE.0) != 0)
            && ts.eat_phrase(&["in", "the", "chosen", "piles", "can", "block"])
            && super::subject_combat::parse_trailing_duration(ts) == Some(Duration::UntilEndOfTurn)
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::OnlyChosenPilesCanBlockThisTurn,
            )]);
        }
        ts.restore(cp);
    }

    // `This ability still resolves if its target becomes illegal` (`Gilded Drake`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["this", "ability", "still", "resolves", "if"])
            && ts.eat_phrase(&["its", "target", "becomes", "illegal"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::ResolvesIfTargetBecomesIllegal,
            )]);
        }
        ts.restore(cp);
    }

    // `This effect can't reduce their speed below <N>` (`Spikeshell Harrier`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["this", "effect", "can't", "reduce"])
            && ts.eat_any_word(&["their", "your", "that"])
            && ts.eat_phrase(&["speed", "below"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::CantReduceSpeedBelow(n),
            )]);
        }
        ts.restore(cp);
    }

    // `Damage that would be dealt to <subj> this turn can't be prevented or dealt instead to <redir>` (`Whippoorwill`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(subj) = try_parse(ts, crate::v2::filter::parse_subject_ref)
            && super::subject_combat::parse_trailing_duration(ts) == Some(Duration::UntilEndOfTurn)
            && ts.eat_phrase(&["can't", "be", "prevented", "or", "dealt", "instead", "to"])
            && let Ok(redir) = try_parse(ts, crate::v2::filter::parse_subject_ref)
            && !matches!(redir, SubjectRef::SelfObject)
            && ts.is_eof()
        {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::DamageCantBePreventedOrRedirected(subj),
            )]);
        }
        ts.restore(cp);
    }

    // `While doing so, <player> can activate mana abilities only if they're from <lands1> and only if mana <p2> produce is spent to activate other mana abilities of <lands2> [<p3> controls] and/or to play <card>` (`Word of Command`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["while", "doing", "so"])
            && ts.eat_comma()
            && let Ok(p1) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && p1 == PlayerRef::ThatPlayer
            && ts.eat_phrase(&[
                "can",
                "activate",
                "mana",
                "abilities",
                "only",
                "if",
                "they're",
                "from",
            ])
            && let Ok(lands1) = try_parse(ts, parse_object_filter)
            && ((lands1.any_types.0 & CardTypeMask::LAND.0) != 0)
            && ts.eat_phrase(&["and", "only", "if", "mana"])
            && let Ok(p2) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && p2 == PlayerRef::ThatPlayer
            && ts.eat_phrase(&[
                "produce",
                "is",
                "spent",
                "to",
                "activate",
                "other",
                "mana",
                "abilities",
                "of",
            ])
            && let Ok(lands2) = try_parse(ts, parse_object_filter)
            && ((lands2.any_types.0 & CardTypeMask::LAND.0) != 0)
        {
            let ctrl_cp = ts.checkpoint();
            if let Ok(p3) = try_parse(ts, crate::v2::filter::parse_player_ref)
                && p3 == PlayerRef::ThatPlayer
                && ts.eat_any_word(&["controls", "control"])
            {
                // optional trailing controller relative
            } else {
                ts.restore(ctrl_cp);
            }
            if ts.eat_phrase(&["and/or", "to", "play"])
                && let Ok(card) = try_parse(ts, crate::v2::filter::parse_subject_ref)
                && !matches!(card, SubjectRef::Player(_))
                && ts.is_eof()
            {
                return Ok(vec![Effect::RestrictionNote(
                    crate::v2::ir::EffectRestrictionNote::LandManaAbilitiesOnlyForChosenCard,
                )]);
            }
        }
        ts.restore(cp);
    }

    // `prevent the next <val> damage this way [instead]` (`Pollen Remedy`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["prevent", "the", "next"])
            && let Ok(amount) = try_parse(ts, crate::v2::value::parse_value_expr)
            && ts.eat_phrase(&["damage", "this", "way"])
        {
            let _ = ts.eat_word("instead");
            if ts.is_eof() {
                return Ok(vec![Effect::RestrictionNote(
                    crate::v2::ir::EffectRestrictionNote::PreventDamageInsteadThisWay { amount },
                )]);
            }
        }
        ts.restore(cp);
    }

    Err(ts.err("not an extended restriction or cost sentence"))
}

fn push_optional_turn_owner_restriction(
    ts: &mut TokenStream<'_>,
    out: &mut Vec<ActivationRestriction>,
) {
    if ts.eat_any_phrase(&[
        &["on", "an", "opponent's", "turn"],
        &["on", "opponents'", "turns"],
        &["during", "an", "opponent's", "turn"],
        &["during", "opponents'", "turns"],
    ]) {
        out.push(ActivationRestriction::OnlyIf(Box::new(
            crate::v2::ir::ConditionExpr::Not(Box::new(crate::v2::ir::ConditionExpr::Flag(
                crate::v2::ir::ConditionFlag::IsYourTurn,
            ))),
        )));
    } else if ts.eat_any_phrase(&[&["on", "your", "turn"], &["during", "your", "turn"]]) {
        out.push(ActivationRestriction::DuringYourTurn);
    }
}

// ---------------------------------------------------------------------------
// Shared clause-submodule IR constructors and token helpers
// ---------------------------------------------------------------------------

pub(in crate::v2) fn simple_zone_op(
    actor: PlayerRef,
    op: ZoneOpKind,
    subject: SubjectRef,
    from: Vec<ZoneRef>,
    to: Option<ZoneDest>,
) -> Effect {
    counted_zone_op(actor, op, subject, from, to, None)
}

pub(in crate::v2) fn counted_zone_op(
    actor: PlayerRef,
    op: ZoneOpKind,
    subject: SubjectRef,
    from: Vec<ZoneRef>,
    to: Option<ZoneDest>,
    count: Option<CountSpec>,
) -> Effect {
    Effect::ZoneOp {
        actor,
        op,
        subject,
        from,
        to,
        modifiers: EntryModifiers::default(),
        except: None,
        count,
    }
}

pub(in crate::v2) fn move_zone_op(
    actor: PlayerRef,
    subject: SubjectRef,
    from: Vec<ZoneRef>,
    to: ZoneDest,
    modifiers: EntryModifiers,
    count: Option<CountSpec>,
) -> Effect {
    Effect::ZoneOp {
        actor,
        op: ZoneOpKind::Move,
        subject,
        from,
        to: Some(to),
        modifiers,
        except: None,
        count,
    }
}

pub(in crate::v2) fn exile_zone_op(
    actor: PlayerRef,
    subject: SubjectRef,
    from: Vec<ZoneRef>,
    face_down: bool,
    counters: Option<(CounterKind, ValueExpr)>,
    count: Option<CountSpec>,
) -> Effect {
    Effect::ZoneOp {
        actor,
        op: ZoneOpKind::Exile {
            face_down,
            counters,
        },
        subject,
        from,
        to: None,
        modifiers: EntryModifiers {
            face_down,
            ..EntryModifiers::default()
        },
        except: None,
        count,
    }
}

pub(in crate::v2) fn exact_count(count: ValueExpr) -> CountSpec {
    CountSpec {
        count,
        up_to: false,
        any_number: false,
    }
}

pub(in crate::v2) fn simple_zone_dest(zone: ZoneKind, owner: ZoneOwner) -> ZoneDest {
    ZoneDest {
        zone,
        owner,
        library_position: None,
        library_order: None,
        under_control: None,
    }
}

pub(in crate::v2) fn shuffled_zone_dest(zone: ZoneKind, owner: ZoneOwner) -> ZoneDest {
    ZoneDest {
        zone,
        owner,
        library_position: Some(LibraryPosition::Shuffled),
        library_order: None,
        under_control: None,
    }
}

pub(in crate::v2) fn zone_cards_subject(zref: ZoneRef) -> SubjectRef {
    SubjectRef::Group(Box::new(ObjectFilter {
        any_card: true,
        zones: vec![zref],
        ..Default::default()
    }))
}

pub(in crate::v2) fn all_zone_cards_subject(zref: ZoneRef) -> SubjectRef {
    SubjectRef::All(Box::new(ObjectFilter {
        any_card: true,
        zones: vec![zref],
        ..Default::default()
    }))
}

pub(in crate::v2) fn mutate_obj(
    subject: SubjectRef,
    mutation: ObjectMutation,
    duration: Duration,
) -> Effect {
    Effect::MutateObject {
        subject,
        mutation,
        duration,
    }
}

pub(in crate::v2) fn mutate_player(
    player: PlayerRef,
    mutation: PlayerMutation,
    duration: Duration,
) -> Effect {
    Effect::MutatePlayer {
        player,
        mutation,
        duration,
    }
}

pub(in crate::v2) fn player_action(
    player: PlayerRef,
    action: PlayerActionKind,
    duration: Duration,
) -> Effect {
    mutate_player(player, PlayerMutation::Action(action), duration)
}

pub(in crate::v2) fn prompt_choice(chooser: PlayerRef, kind: ChoiceKind) -> Effect {
    Effect::PromptChoice { chooser, kind }
}

pub(in crate::v2) fn apply_continuous(effect: StaticAbility, duration: Duration) -> Effect {
    Effect::ApplyContinuous {
        effect: Box::new(effect),
        duration,
    }
}

pub(in crate::v2) fn apply_replacement(replacement: Replacement, duration: Duration) -> Effect {
    Effect::ApplyReplacement {
        replacement: Box::new(replacement),
        duration,
    }
}

pub(in crate::v2) fn compile_quoted_face(
    ts: &TokenStream<'_>,
    name: &str,
    type_line: &str,
    oracle_text: &str,
) -> PResult<CompiledFaceV2> {
    let cleaned = oracle_text.trim().trim_end_matches(',');
    let compiled = crate::v2::card::compile_face_v2(
        crate::FaceInput {
            name,
            type_line,
            oracle_text: cleaned,
        },
        ts.vocab,
    );
    if compiled.is_ok() {
        Ok(compiled)
    } else {
        Err(compiled
            .errors
            .into_iter()
            .next()
            .unwrap_or_else(|| ts.err("failed to compile quoted ability text")))
    }
}

pub(in crate::v2) fn compile_quoted_permanent(
    ts: &TokenStream<'_>,
    quoted: &str,
) -> PResult<CompiledFaceV2> {
    compile_quoted_face(ts, "~", "Permanent", quoted)
}

pub(in crate::v2) fn eat_rounding(ts: &mut TokenStream<'_>, default: Rounding) -> Rounding {
    match ts.eat_rounded_modifier() {
        Some(true) => Rounding::Up,
        Some(false) => Rounding::Down,
        None => default,
    }
}

pub(in crate::v2) fn eat_in_addition_to_other_types_any(ts: &mut TokenStream<'_>) -> (bool, bool) {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["in", "addition", "to"])
        && ts.eat_any_word(&["its", "their", "his", "her"])
        && ts.eat_word("other")
    {
        let keep_colors = ts.eat_phrase(&["colors", "and"]);
        let _ = ts.eat_any_word(&["creature", "card", "land", "artifact", "permanent"]);
        if ts.eat_word("types") {
            return (true, keep_colors);
        }
    }
    ts.restore(cp);
    if ts.eat_in_addition_to_other_types() {
        return (true, false);
    }
    (false, false)
}

pub(in crate::v2) fn eat_type_color_subtype_run(
    ts: &mut TokenStream<'_>,
    allow_colors: bool,
    allow_colorless: bool,
    allow_and: bool,
) -> (CardTypeMask, ColorMask, Vec<String>) {
    let mut add_types = CardTypeMask::EMPTY;
    let mut colors = ColorMask::EMPTY;
    let mut subtypes = Vec::new();
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(ct) = lookup_card_type(&low) {
            ts.next_word();
            add_types = add_types.union(ct);
        } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
            ts.next_word();
            subtypes.push(sub.to_string());
        } else if allow_colors && let Some(c) = lookup_color(&low) {
            ts.next_word();
            colors = colors.union(c);
        } else if (allow_colorless && low == "colorless")
            || (allow_and
                && low == "and"
                && ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if {
                        let nl = nw.to_ascii_lowercase();
                        (allow_colors && lookup_color(&nl).is_some())
                            || lookup_card_type(&nl).is_some()
                            || ts.vocab.lookup_subtype(&nl).is_some()
                    })
                }))
        {
            ts.next_word();
        } else {
            break;
        }
    }
    (add_types, colors, subtypes)
}

pub(in crate::v2) fn parse_from_zone_list(ts: &mut TokenStream<'_>) -> PResult<Vec<ZoneRef>> {
    let mut from = Vec::new();
    if ts.eat_word("from") {
        let z1 = parse_zone_ref(ts)?;
        from.push(z1);
        loop {
            let zcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_conj = ts.eat_any_word(&["and/or", "or", "and"]);
            if had_comma || had_conj {
                let had_prep = ts.eat_word("from");
                if let Ok(mut z2) = try_parse(ts, parse_zone_ref) {
                    let is_exile_verb = !had_prep
                        && z2.zone == ZoneKind::Exile
                        && ts.peek().is_some_and(|t| match t.kind {
                            TokenKind::Tilde => true,
                            TokenKind::Word(w) => matches!(
                                w.to_ascii_lowercase().as_str(),
                                "it" | "them"
                                    | "that"
                                    | "those"
                                    | "this"
                                    | "these"
                                    | "all"
                                    | "each"
                                    | "target"
                                    | "a"
                                    | "an"
                                    | "the"
                                    | "your"
                                    | "their"
                            ),
                            _ => false,
                        });
                    if !is_exile_verb {
                        if z2.owner == ZoneOwner::Default
                            && matches!(
                                z2.zone,
                                ZoneKind::Graveyard | ZoneKind::Hand | ZoneKind::Library
                            )
                        {
                            z2.owner = z1.owner;
                        }
                        from.push(z2);
                        continue;
                    }
                }
            }
            ts.restore(zcp);
            break;
        }
    }
    Ok(from)
}
