//! Extended sentence-level and clause-level effect frames for `v2`.
//!
//! Keeps `clause/mod.rs` compact while providing strictly-typed compositional parsers for
//! reflexive triggers, scoped `During ...` clauses, `It's`/`They're` type predicates,
//! dynamic base P/T assignments, `For each` domains, player relative clauses, and
//! possessive compound player-actor clauses.

use crate::ast::{CardTypeMask, TurnStepAst};
use crate::v2::clause::player_verbs::parse_player_verb_frame;
use crate::v2::clause::subject_verbs::parse_trailing_duration;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, DelayedTriggerKind, Duration, Effect, ForEachDomain, LifeOp,
    ObjectFilter, ObjectMutation, ParseStage, PlayerActionKind, PlayerMutation, PlayerRef,
    PriorActionKind, Replacement, ReplacementRuleKind, StaticAbility, StaticFlagKind, StepOwner,
    SubjectRef, TriggerEvent, TriggerSpec, ValueExpr,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};

use super::{
    apply_continuous, apply_replacement, eat_type_color_subtype_run, find_phrase_index, mutate_obj,
    mutate_player, parse_sentence_top, player_action,
};

/// Parse extended leading sentence forms before general clause dispatch.
pub(super) fn parse_leading_sentence_ext(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    // 1. Reflexive triggers: `When they do, <body>`, `When you pay this cost one or more times, <body>`, `When/Whenever damage [...] is prevented this way [this turn], <body>`, ...
    {
        let cp = ts.checkpoint();
        let mut matched = ts.eat_any_phrase(&[
            &["when", "they", "do"],
            &["when", "that", "player", "does"],
            &["when", "a", "player", "does"],
            &["when", "an", "opponent", "does"],
            &["when", "it", "connives", "this", "way"],
            &["when", "it", "explores", "this", "way"],
            &["when", "it", "deals", "excess", "damage", "this", "way"],
        ]);
        if !matched {
            ts.restore(cp);
            matched = ts.eat_phrase(&["when", "you", "pay", "this"])
                && ts.eat_word("cost")
                && ts.eat_phrase(&["one", "or", "more", "times"]);
        }
        if !matched {
            ts.restore(cp);
            matched = ts.eat_phrase(&["when", "excess", "damage", "is", "dealt", "to"])
                && try_parse(ts, parse_subject_ref).is_ok()
                && ts.eat_phrase(&["this", "way"]);
        }
        if !matched {
            ts.restore(cp);
            matched = ts.eat_phrase(&["when", "you", "reveal"])
                && ts.eat_any_word(&["a", "an"])
                && try_parse(ts, parse_object_filter).is_ok()
                && ts.eat_phrase(&["this", "way"]);
        }
        if !matched {
            ts.restore(cp);
            matched = ts.eat_word("when")
                && try_parse(ts, parse_object_filter).is_ok()
                && ts.eat_phrase(&["is", "put", "onto", "the", "battlefield"])
                && ts.eat_phrase(&["this", "way"]);
        }
        if !matched {
            ts.restore(cp);
            matched = ts.eat_phrase(&["when", "one", "or", "more"])
                && try_parse(ts, parse_object_filter).is_ok()
                && ts.eat_any_phrase(&[
                    &["become", "attached", "to"],
                    &["becomes", "attached", "to"],
                ])
                && try_parse(ts, parse_subject_ref).is_ok()
                && ts.eat_phrase(&["this", "way"]);
        }
        if !matched {
            ts.restore(cp);
            matched = ts.eat_any_word(&["when", "whenever"]) && ts.eat_word("damage") && {
                if ts.eat_word("from") {
                    let _ = try_parse(ts, parse_object_filter);
                }
                ts.eat_phrase(&["is", "prevented", "this", "way"]) && {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    true
                }
            };
        }
        if matched
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::ReflexiveTrigger(body)]);
        }
        ts.restore(cp);
    }

    // 1a. Leading `unless <player> <cost>, <body>` (`Elder Spawn`)
    {
        let ucp = ts.checkpoint();
        if ts.eat_word("unless")
            && let Ok(payer) = try_parse(ts, parse_player_ref)
            && let Ok(cost) = try_parse(ts, crate::v2::cost::parse_cost_atom)
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::Unless {
                body,
                payer: Some(payer),
                cost: Some(cost),
                condition: None,
            }]);
        }
        ts.restore(ucp);
    }

    // 1a2. Extended inline delayed triggers inside effect clauses (`When/Whenever ...`)
    {
        let cp = ts.checkpoint();
        // `Whenever a card is drawn this way, <body>` (`Explosion of Riches`)
        if ts.eat_phrase(&["whenever", "a", "card", "is", "drawn", "this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::PlayerAction {
                        player: PlayerRef::AnyPlayer,
                        action: crate::v2::ir::PlayerTriggerKind::CardDrawn,
                    }],
                    intervening_if: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
        // `Whenever (either|any) of those creatures deals combat damage [to a player] [this combat | this turn], <body>`
        if ts.eat_any_phrase(&[
            &["whenever", "either", "of", "those", "creatures"],
            &["whenever", "any", "of", "those", "creatures"],
        ]) && ts.eat_phrase(&["deals", "combat", "damage"])
        {
            let target = if ts.eat_phrase(&["to", "a", "player"]) {
                Some(SubjectRef::Player(PlayerRef::AnyPlayer))
            } else {
                None
            };
            let _ = ts.eat_any_phrase(&[&["this", "combat"], &["this", "turn"]]);
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(TriggerSpec {
                        events: vec![TriggerEvent::DealsDamage {
                            combat_only: true,
                            noncombat_only: false,
                            source: Some(SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures)),
                            target,
                        }],
                        intervening_if: None,
                    }),
                    body,
                }]);
            }
        }
        ts.restore(cp);
        // `When you (win|lose) the flip, <body>` (`Breeches, the Blastmaker`)
        if ts.eat_phrase(&["when", "you"]) {
            let won = ts.eat_phrase(&["win", "the", "flip"]);
            let lost = !won && ts.eat_phrase(&["lose", "the", "flip"]);
            if (won || lost)
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                let base = ConditionExpr::Flag(crate::v2::ir::ConditionFlag::WonCoinFlip);
                let condition = if lost {
                    ConditionExpr::Not(Box::new(base))
                } else {
                    base
                };
                return Ok(vec![Effect::BranchCondition {
                    condition,
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(cp);
        // `When this ability resolves for the (second|third|fourth|fifth) time this turn, <body>` (`Gimli, Mournful Avenger`)
        if ts.eat_phrase(&["when", "this", "ability", "resolves", "for", "the"]) {
            let nth = if ts.eat_word("second") {
                Some(2u8)
            } else if ts.eat_word("third") {
                Some(3u8)
            } else if ts.eat_word("fourth") {
                Some(4u8)
            } else if ts.eat_word("fifth") {
                Some(5u8)
            } else {
                None
            };
            if let Some(n) = nth
                && ts.eat_phrase(&["time", "this", "turn"])
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::BranchCondition {
                    condition: ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::ResolutionCountThisTurn(n),
                    ),
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(cp);
        // `Whenever that creature is dealt damage by <flt> this turn, <body>` (`Glyph of Life`)
        if ts.eat_phrase(&[
            "whenever", "that", "creature", "is", "dealt", "damage", "by",
        ]) && try_parse(ts, parse_object_filter).is_ok()
            && ts.eat_phrase(&["this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::DealtDamage {
                        subject: SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
                        combat_only: false,
                    }],
                    intervening_if: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
        // `Whenever a creature dealt damage by that creature dies this turn, <body>` (`Touch of Moonglove`)
        if ts.eat_phrase(&["whenever", "a", "creature", "dealt", "damage", "by"])
            && try_parse(ts, parse_subject_ref).is_ok()
            && ts.eat_phrase(&["dies", "this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::Dies {
                        subject: SubjectRef::Group(Box::new(ObjectFilter {
                            any_types: CardTypeMask::CREATURE,
                            ..Default::default()
                        })),
                    }],
                    intervening_if: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
        // `When you cast ~ from your hand, <body>` (`Banish into Fable`)
        if ts.eat_phrase(&["when", "you", "cast"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["from", "your", "hand"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::SpellCast {
                        caster: PlayerRef::You,
                        spell: None,
                        from_outside_hand: false,
                    }],
                    intervening_if: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
        // `When you next activate an [exhaust|loyalty] ability [that isn't a mana ability] [dur] [by spending <N> or more mana to activate it], <body>`
        if ts.eat_phrase(&["when", "you", "next", "activate"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            let is_exhaust = ts.eat_word("exhaust");
            let is_loyalty = !is_exhaust && ts.eat_word("loyalty");
            if !is_exhaust && !is_loyalty {
                let _ = ts.eat_word("activated");
            }
            if ts.eat_word("ability") {
                let non_mana_only = ts.eat_phrase(&["that", "isn't", "a", "mana", "ability"])
                    || crate::v2::static_ability::eat_except_mana_abilities(ts);
                let _ = parse_trailing_duration(ts);
                let spend_cp = ts.checkpoint();
                if ts.eat_phrase(&["by", "spending"])
                    && ts.next_number(false).is_some()
                    && ts.eat_phrase(&["or", "more", "mana"])
                {
                    let _ = ts.eat_phrase(&["to", "activate", "it"]);
                } else {
                    ts.restore(spend_cp);
                }
                if ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    let event = if is_exhaust {
                        TriggerEvent::PlayerAction {
                            player: PlayerRef::You,
                            action: crate::v2::ir::PlayerTriggerKind::ActivateExhaust,
                        }
                    } else if is_loyalty {
                        TriggerEvent::PlayerAction {
                            player: PlayerRef::You,
                            action: crate::v2::ir::PlayerTriggerKind::LoyaltyAbilityActivated,
                        }
                    } else {
                        TriggerEvent::AbilityActivated {
                            player: PlayerRef::You,
                            non_mana_only,
                        }
                    };
                    return Ok(vec![Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Event(TriggerSpec {
                            events: vec![event],
                            intervening_if: None,
                        }),
                        body,
                    }]);
                }
            }
        }
        ts.restore(cp);
        // `When you next cast an instant spell, cast a sorcery spell, or activate a loyalty ability this turn, <body>` (`Repeated Reverberation`)
        if ts.eat_phrase(&["when", "you", "next", "cast", "an", "instant", "spell"])
            && ts.eat_comma()
            && ts.eat_phrase(&["cast", "a", "sorcery", "spell"])
            && ts.eat_comma()
            && ts.eat_phrase(&["or", "activate", "a", "loyalty", "ability"])
        {
            let _ = parse_trailing_duration(ts);
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(TriggerSpec {
                        events: vec![
                            TriggerEvent::SpellCast {
                                caster: PlayerRef::You,
                                spell: Some(ObjectFilter {
                                    any_types: CardTypeMask::INSTANT,
                                    any_spell: true,
                                    ..Default::default()
                                }),
                                from_outside_hand: false,
                            },
                            TriggerEvent::SpellCast {
                                caster: PlayerRef::You,
                                spell: Some(ObjectFilter {
                                    any_types: CardTypeMask::SORCERY,
                                    any_spell: true,
                                    ..Default::default()
                                }),
                                from_outside_hand: false,
                            },
                            TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: crate::v2::ir::PlayerTriggerKind::LoyaltyAbilityActivated,
                            },
                        ],
                        intervening_if: None,
                    }),
                    body,
                }]);
            }
        }
        ts.restore(cp);
        // `When <player> cast(s) <spell_flt> [for the first time] [dur], <body>` (`Medomai's Prophecy`, etc.)
        if ts.eat_word("when")
            && let Ok(caster) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["cast", "casts"])
            && let Ok(spell_flt) = try_parse(ts, parse_object_filter)
        {
            let _ = ts.eat_phrase(&["for", "the", "first", "time"]);
            let _ = parse_trailing_duration(ts);
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(TriggerSpec {
                        events: vec![TriggerEvent::SpellCast {
                            caster,
                            spell: Some(spell_flt),
                            from_outside_hand: false,
                        }],
                        intervening_if: None,
                    }),
                    body,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 1b. `The same is true for <keywords>` (`Bleeding Effect`, `Odric`, `Thunderous Orator`, `Majestic Myriarch`)
    {
        let cp = ts.checkpoint();
        if let Some(st) = crate::v2::static_ability::parse_keyword_cost_formula(ts)
            && ts.is_eof()
        {
            return Ok(vec![apply_continuous(st, Duration::Permanent)]);
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "same", "is", "true", "for"])
            && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
            && !keywords.is_empty()
            && ts.is_eof()
        {
            return Ok(vec![Effect::SameIsTrueFor { keywords }]);
        }
        ts.restore(cp);
    }

    // 1c. `If two or more <cards/creatures/permanents/players> [a player controls] are tied for [the] <extreme> [<stat>], <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "two", "or", "more"]) {
            let subj_ok = ts.eat_any_word(&["cards", "creatures", "permanents", "players"])
                || (ts.eat_word("players'") && ts.eat_word("cards"));
            if subj_ok {
                let _ = ts.eat_phrase(&["a", "player", "controls"]);
                if ts.eat_phrase(&["are", "tied", "for"]) {
                    let _ = ts.eat_word("the");
                    let greatest_opt = if ts.eat_any_word(&["greatest", "highest", "most"]) {
                        Some(true)
                    } else if ts.eat_any_word(&["least", "lowest", "fewest"]) {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(greatest) = greatest_opt {
                        let stat = if ts.eat_word("power") {
                            crate::ast::StatKind::Power
                        } else if ts.eat_word("toughness") {
                            crate::ast::StatKind::Toughness
                        } else if ts.eat_phrase(&["mana", "value"]) {
                            crate::ast::StatKind::ManaValue
                        } else if ts.eat_phrase(&["life", "total"]) {
                            crate::ast::StatKind::Power
                        } else {
                            crate::ast::StatKind::ManaValue
                        };
                        if ts.eat_comma()
                            && let Ok(body) = try_parse(ts, parse_sentence_top)
                        {
                            return Ok(vec![Effect::BranchCondition {
                                condition: ConditionExpr::EventCheck(
                                    crate::v2::ir::EventCheckKind::TiedForExtremeStat {
                                        stat,
                                        greatest,
                                    },
                                ),
                                then_body: body,
                                else_body: Vec::new(),
                            }]);
                        }
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1d. Dragons of Tarkir reveal/control condition, Behold condition, and activation-count condition
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "you", "revealed"])
            && ts.eat_any_word(&["a", "an"])
            && let Ok(rev_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("or")
            && ts.eat_any_word(&["controlled", "chose"])
            && ts.eat_any_word(&["a", "an"])
        {
            let ctrl_flt_opt = try_parse(ts, parse_object_filter).ok().or_else(|| {
                let w = ts.peek_word()?;
                let canon = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())?;
                ts.next_word();
                Some(ObjectFilter {
                    subtypes: vec![canon.to_string()],
                    ..Default::default()
                })
            });
            if let Some(ctrl_flt) = ctrl_flt_opt {
                let _ = ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde();
                if ts.eat_comma()
                    && let Some(then_body) = parse_conditional_body_with_optional_instead(ts)
                {
                    return Ok(vec![Effect::BranchCondition {
                        condition: ConditionExpr::Or(
                            Box::new(ConditionExpr::FilterCheck {
                                kind: crate::v2::ir::FilterConditionKind::RevealedThisWay,
                                filter: Box::new(rev_flt),
                                value: 1,
                            }),
                            Box::new(ConditionExpr::Controls {
                                player: PlayerRef::You,
                                filter: Box::new(ctrl_flt),
                                min_count: 1,
                            }),
                        ),
                        then_body,
                        else_body: Vec::new(),
                    }]);
                }
            }
        }
        ts.restore(cp);
        if ts.eat_word("if")
            && ts.eat_any_word(&["a", "an"])
            && let Ok(beheld_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["was", "beheld"])
            && ts.eat_comma()
            && let Some(then_body) = parse_conditional_body_with_optional_instead(ts)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::FilterCheck {
                    kind: crate::v2::ir::FilterConditionKind::RevealedThisWay,
                    filter: Box::new(beheld_flt),
                    value: 1,
                },
                then_body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["if", "this", "ability"])
            && ts.eat_word("has")
            && ts.eat_phrase(&["been", "activated"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "times"])
            && ts.eat_phrase(&["this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::EventCheck(
                    crate::v2::ir::EventCheckKind::ResolutionCountThisTurn(
                        u8::try_from(n.max(1)).unwrap_or(1),
                    ),
                ),
                then_body: body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
    }

    // 1e. Excess damage conditions (`If excess damage was dealt to <subj> this way, ...` /
    //     `If <subj> (is|was) dealt excess damage (this way | this turn), ...`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "excess", "damage", "was", "dealt", "to"])
            && try_parse(ts, parse_subject_ref).is_ok()
            && ts.eat_any_phrase(&[&["this", "way"], &["this", "turn"]])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::DealtExcessDamageThisWay,
                then_body: body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
        if ts.eat_word("if")
            && try_parse(ts, parse_subject_ref).is_ok()
            && ts.eat_any_word(&["was", "is"])
            && ts.eat_phrase(&["dealt", "excess", "damage"])
            && ts.eat_any_phrase(&[&["this", "way"], &["this", "turn"]])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::DealtExcessDamageThisWay,
                then_body: body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
    }

    // 1f. `If (~ | it | that creature) [has] dealt [<N> or more] [combat] damage to <subj> this turn, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if") {
            let subj_opt = if ts.eat_tilde() {
                Some(SubjectRef::SelfObject)
            } else if ts.eat_word("it") {
                Some(SubjectRef::Anaphora(AnaphoraRef::It))
            } else if ts.eat_phrase(&["that", "creature"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
            } else {
                None
            };
            if let Some(subj) = subj_opt {
                let _ = ts.eat_word("has");
                if ts.eat_word("dealt") {
                    let min_dmg = if let Some(n) = ts.next_number(false)
                        && ts.eat_phrase(&["or", "more"])
                    {
                        Some(u16::try_from(n.max(1)).unwrap_or(1))
                    } else {
                        None
                    };
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "to"])
                        && try_parse(ts, parse_subject_ref).is_ok()
                        && ts.eat_phrase(&["this", "turn"])
                        && ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_sentence_top)
                    {
                        let kind = match min_dmg {
                            Some(min_damage) => {
                                crate::v2::ir::SubjectConditionKind::DamageDealtThisTurn {
                                    min_damage,
                                }
                            }
                            None => crate::v2::ir::SubjectConditionKind::DealtDamageThisTurn {
                                combat_only,
                            },
                        };
                        return Ok(vec![Effect::BranchCondition {
                            condition: ConditionExpr::SubjectCheck {
                                subject: Box::new(subj),
                                kind,
                            },
                            then_body: body,
                            else_body: Vec::new(),
                        }]);
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1g. `If (~ | it | that creature) didn't attack [or come under your control] this turn, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if") {
            let subj_opt = if ts.eat_tilde() {
                Some(SubjectRef::SelfObject)
            } else if ts.eat_word("it") {
                Some(SubjectRef::Anaphora(AnaphoraRef::It))
            } else if ts.eat_phrase(&["that", "creature"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
            } else {
                None
            };
            if let Some(subj) = subj_opt
                && ts.eat_phrase(&["didn't", "attack"])
            {
                let or_entered = ts.eat_phrase(&["or", "come", "under", "your", "control"]);
                if ts.eat_phrase(&["this", "turn"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    let atk_cond = ConditionExpr::SubjectCheck {
                        subject: Box::new(subj.clone()),
                        kind: crate::v2::ir::SubjectConditionKind::AttackedThisCombat {
                            or_blocked: false,
                        },
                    };
                    let condition = if or_entered {
                        ConditionExpr::Not(Box::new(ConditionExpr::Or(
                            Box::new(atk_cond),
                            Box::new(ConditionExpr::SubjectCheck {
                                subject: Box::new(subj),
                                kind: crate::v2::ir::SubjectConditionKind::EnteredThisTurn,
                            }),
                        )))
                    } else {
                        ConditionExpr::Not(Box::new(atk_cond))
                    };
                    return Ok(vec![Effect::BranchCondition {
                        condition,
                        then_body: body,
                        else_body: Vec::new(),
                    }]);
                }
            }
        }
        ts.restore(cp);
    }

    // 1h. `If (one or more | a | an | that) <flt> (is|are|was|were) put into <zone> this way, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if") {
            let _ = ts.eat_phrase(&["one", "or", "more"]) || ts.eat_any_word(&["a", "an", "that"]);
            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_word(&["is", "are", "was", "were"])
                && ts.eat_phrase(&["put", "into"])
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
                && ts.eat_phrase(&["this", "way"])
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                flt.zones.push(zref);
                return Ok(vec![Effect::BranchCondition {
                    condition: ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ReturnedThisWay,
                        filter: Box::new(flt),
                    },
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(cp);
    }

    // 1i. `If two or more of those creatures are attacking you [and/or planeswalkers you control], <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "two", "or", "more", "of", "those", "creatures"])
            && ts.eat_word("are")
            && ts.eat_word("attacking")
            && ts.eat_word("you")
        {
            if ts.eat_any_word(&["and/or", "or"]) {
                let _ = opt(ts, parse_object_filter);
            }
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::BranchCondition {
                    condition: ConditionExpr::Controls {
                        player: PlayerRef::EachOpponent,
                        filter: Box::new(ObjectFilter {
                            any_types: CardTypeMask::CREATURE,
                            combat: Some(crate::ast::CombatState::Attacking),
                            ..Default::default()
                        }),
                        min_count: 2,
                    },
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(cp);
    }

    // 1j. `If you chose a creature other than ~ as your Ring-bearer, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "you", "chose", "a", "creature", "other", "than"])
            && ts.eat_tilde()
            && ts.eat_word("as")
            && ts.eat_word("your")
            && ts.eat_word("ring-bearer")
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::PriorActionMatched {
                    action: PriorActionKind::ChosenThisWay,
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        flags: crate::v2::ir::FilterFlags::EXCLUDE_SELF,
                        ..Default::default()
                    }),
                },
                then_body: body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
    }

    // 2. Delayed dies trigger: `When it/that creature dies [under your control] this turn, <body>`
    {
        let cp = ts.checkpoint();
        let subj = if ts.eat_phrase(&["when", "it", "dies"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_phrase(&["when", "that", "creature", "dies"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else {
            None
        };
        if let Some(subject) = subj {
            let _ = ts.eat_any_phrase(&[
                &["under", "your", "control"],
                &["under", "its", "controller's", "control"],
            ]);
            if ts.eat_phrase(&["this", "turn"])
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(TriggerSpec {
                        events: vec![TriggerEvent::Dies { subject }],
                        intervening_if: None,
                    }),
                    body,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 3. Extended `At the beginning of ...` delayed steps
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["at", "the", "beginning", "of"]) {
            const DELAYED_STEPS: &[(&[&str], TurnStepAst, StepOwner)] = &[
                (
                    &[
                        "the", "end", "step", "of", "that", "player's", "next", "turn",
                    ],
                    TurnStepAst::EndStep,
                    StepOwner::ThatPlayer,
                ),
                (
                    &["the", "end", "step", "of", "their", "next", "turn"],
                    TurnStepAst::EndStep,
                    StepOwner::ThatPlayer,
                ),
                (
                    &["the", "next", "main", "phase", "this", "turn"],
                    TurnStepAst::MainPhase,
                    StepOwner::Next,
                ),
                (
                    &["the", "next", "main", "phase"],
                    TurnStepAst::MainPhase,
                    StepOwner::Next,
                ),
                (
                    &["that", "player's", "next", "declare", "attackers", "step"],
                    TurnStepAst::BeginningOfCombat,
                    StepOwner::ThatPlayer,
                ),
                (
                    &["their", "next", "declare", "attackers", "step"],
                    TurnStepAst::BeginningOfCombat,
                    StepOwner::ThatPlayer,
                ),
            ];
            let step_owner = DELAYED_STEPS
                .iter()
                .find_map(|&(p, step, owner)| ts.eat_phrase(p).then_some((step, owner)));
            if let Some((step, owner)) = step_owner
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Step { step, owner },
                    body,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 4. Leading `During ...` scoped turns and untap steps
    {
        let cp = ts.checkpoint();
        if ts.eat_word("during") {
            let untap_owner = if ts.eat_phrase(&["your", "next", "untap", "step"]) {
                Some(StepOwner::YourNext)
            } else if ts.eat_any_phrase(&[
                &["that", "player's", "next", "untap", "step"],
                &["their", "next", "untap", "step"],
            ]) {
                Some(StepOwner::ThatPlayer)
            } else {
                None
            };
            if let Some(owner) = untap_owner {
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["as", "you", "untap", "your", "permanents"]) {
                    let _ = ts.eat_comma();
                }
                if let Ok(body) = try_parse(ts, parse_sentence_top) {
                    return Ok(vec![Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Step {
                            step: TurnStepAst::UntapStep,
                            owner,
                        },
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_word("during") {
                let dur = if ts.eat_any_phrase(&[
                    &["target", "player's", "next", "turn"],
                    &["target", "opponent's", "next", "turn"],
                    &["that", "player's", "next", "turn"],
                    &["their", "next", "turn"],
                    &["your", "next", "turn"],
                ]) {
                    Some(Duration::UntilEndOfNextTurn)
                } else if ts.eat_phrase(&["that", "turn"]) {
                    Some(Duration::UntilEndOfTurn)
                } else {
                    None
                };
                if let Some(duration) = dur
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    return Ok(vec![Effect::ScopedDuration { duration, body }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["during", "any", "turn", "you", "attacked", "with"]) {
                let is_self = ts.eat_tilde();
                let (flt_opt, min_count) = if is_self {
                    (Some(ObjectFilter::default()), 1u16)
                } else {
                    let mc = if let Some(n) = ts.next_number(false)
                        && ts.eat_phrase(&["or", "more"])
                    {
                        u16::try_from(n.max(1)).unwrap_or(1)
                    } else {
                        1u16
                    };
                    (try_parse(ts, parse_object_filter).ok(), mc)
                };
                if let Some(mut flt) = flt_opt
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    flt.flags = flt
                        .flags
                        .union(crate::v2::ir::FilterFlags::ATTACKED_THIS_TURN);
                    return Ok(vec![Effect::ScopedDuration {
                        duration: Duration::ForTheRestOfTheGame,
                        body: vec![Effect::BranchCondition {
                            condition: ConditionExpr::Controls {
                                player: PlayerRef::You,
                                filter: Box::new(flt),
                                min_count,
                            },
                            then_body: body,
                            else_body: Vec::new(),
                        }],
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["during", "any", "turn", "you", "put"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_phrase(&["counter", "on"])
                && ts.eat_tilde()
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::ScopedDuration {
                    duration: Duration::ForTheRestOfTheGame,
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::SubjectCheck {
                            subject: Box::new(SubjectRef::SelfObject),
                            kind: crate::v2::ir::SubjectConditionKind::HasCounters(Some(kind)),
                        },
                        then_body: body,
                        else_body: Vec::new(),
                    }],
                }]);
            }
        }
        ts.restore(cp);
    }

    // 4b. `After that turn, <body>`, `For one spell this turn, <body>`,
    //     `Until (that player's next end step | that player's next turn | the end of defending player's next turn), <body>`,
    //     `As many times as you choose, <body>`, `Repeat the following process <val> times`,
    //     `Only <subj> can attack during that combat phase`, `power-up abilities can't be activated`
    {
        let cp = ts.checkpoint();
        const EXTRA_SCOPED_UNTIL: &[(&[&str], Duration)] = &[
            (
                &["until", "that", "player's", "next", "end", "step"],
                Duration::UntilYourNextEndStep,
            ),
            (
                &["until", "that", "player's", "next", "turn"],
                Duration::UntilYourNextTurn,
            ),
            (
                &[
                    "until",
                    "the",
                    "end",
                    "of",
                    "defending",
                    "player's",
                    "next",
                    "turn",
                ],
                Duration::UntilEndOfNextTurn,
            ),
        ];
        for (phrase, duration) in EXTRA_SCOPED_UNTIL {
            if ts.eat_phrase(phrase)
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::ScopedDuration {
                    duration: duration.clone(),
                    body,
                }]);
            }
            ts.restore(cp);
        }
        if ts.eat_phrase(&["as", "many", "times", "as", "you", "choose"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::Optional {
                actor: PlayerRef::You,
                body,
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["repeat", "the", "following", "process"])
            && let Ok(val) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["times", "time"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::ForEach {
                over: ForEachDomain::Count(val),
                body: vec![player_action(
                    PlayerRef::You,
                    PlayerActionKind::RepeatProcessOnce,
                    Duration::Instant,
                )],
            }]);
        }
        ts.restore(cp);
        if ts.eat_word("only")
            && let Ok(allowed) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["can", "attack", "during", "that", "combat", "phase"])
            && ts.is_eof()
        {
            return Ok(vec![apply_continuous(
                StaticAbility::RuleRestriction {
                    subject: Some(SubjectRef::All(Box::new(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        predicates: vec![crate::v2::ir::FilterPredicate::Exclude(Box::new(
                            allowed,
                        ))],
                        ..Default::default()
                    }))),
                    rule: crate::v2::ir::RuleRestrictionKind::CantAttack,
                    condition: None,
                },
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["power-up", "abilities", "can't", "be", "activated"]) && ts.is_eof() {
            return Ok(vec![apply_continuous(
                StaticAbility::RuleRestriction {
                    subject: None,
                    rule: crate::v2::ir::RuleRestrictionKind::ActivatedAbilitiesCantBeActivated {
                        except_mana: false,
                    },
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["after", "that", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Step {
                    step: TurnStepAst::EndStep,
                    owner: StepOwner::ThatTurn,
                },
                body,
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["for", "one", "spell", "this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::ScopedDuration {
                duration: Duration::UntilEndOfTurn,
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 4c. `If you put [a/an | no] <flt> (onto the battlefield | into your hand | into your graveyard) this way, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "you", "put"]) {
            let negated = ts.eat_word("no");
            if !negated {
                let _ = ts.eat_any_word(&["a", "an"]);
            }
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                let dest_zone = if ts.eat_phrase(&["onto", "the", "battlefield"]) {
                    Some(crate::v2::ir::ZoneKind::Battlefield)
                } else if ts.eat_phrase(&["into", "your", "hand"]) {
                    Some(crate::v2::ir::ZoneKind::Hand)
                } else if ts.eat_phrase(&["into", "your", "graveyard"]) {
                    Some(crate::v2::ir::ZoneKind::Graveyard)
                } else {
                    None
                };
                if let Some(zone) = dest_zone
                    && ts.eat_phrase(&["this", "way"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    flt.zones.push(crate::v2::ir::ZoneRef {
                        zone,
                        owner: crate::v2::ir::ZoneOwner::You,
                    });
                    let base_cond = ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ReturnedThisWay,
                        filter: Box::new(flt),
                    };
                    let condition = if negated {
                        ConditionExpr::Not(Box::new(base_cond))
                    } else {
                        base_cond
                    };
                    return Ok(vec![Effect::BranchCondition {
                        condition,
                        then_body: body,
                        else_body: Vec::new(),
                    }]);
                }
            }
        }
        ts.restore(cp);
    }

    // 4d. `If one or more of them entered from <zone1> [or was/were cast from <zone2>], <body>`,
    //     `If one or more of the chosen permanents are still on the battlefield, <body>`, and
    //     `If one or more <kind> counters are moved/put this way, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "one", "or", "more", "of", "them"])
            && ts.eat_word("entered")
            && ts.eat_word("from")
            && let Ok(z1) = try_parse(ts, parse_zone_ref)
        {
            let mut cond = ConditionExpr::InZone {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
                zone: z1,
            };
            if ts.eat_any_phrase(&[
                &["or", "was", "cast", "from"],
                &["or", "were", "cast", "from"],
            ]) && let Ok(z2) = try_parse(ts, parse_zone_ref)
            {
                cond = ConditionExpr::Or(
                    Box::new(cond),
                    Box::new(ConditionExpr::CastFromZone {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
                        zone: z2,
                    }),
                );
            }
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::BranchCondition {
                    condition: cond,
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&[
            "if",
            "one",
            "or",
            "more",
            "of",
            "the",
            "chosen",
            "permanents",
        ]) && ts.eat_word("are")
            && ts.eat_phrase(&["still", "on", "the", "battlefield"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::InZone {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThosePermanents)),
                    zone: crate::v2::ir::ZoneRef {
                        zone: crate::v2::ir::ZoneKind::Battlefield,
                        owner: crate::v2::ir::ZoneOwner::Any,
                    },
                },
                then_body: body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["if", "one", "or", "more"])
            && try_parse(ts, parse_counter_kind).is_ok()
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_any_phrase(&[
                &["are", "moved", "this", "way"],
                &["are", "put", "on", "it", "this", "way"],
                &["are", "put", "this", "way"],
                &["were", "moved", "this", "way"],
                &["were", "put", "this", "way"],
            ])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::EventCheck(
                    crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::ThatMany),
                ),
                then_body: body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
    }

    // 6. `The new target must be <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "new", "target", "must", "be"])
            && let Ok(new_tgt) = try_parse(ts, parse_subject_ref)
            && ts.is_eof()
        {
            return Ok(vec![mutate_player(
                PlayerRef::You,
                PlayerMutation::Retarget {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                    new_target: Some(Box::new(new_tgt)),
                },
                Duration::Instant,
            )]);
        }
        ts.restore(cp);
    }

    // 7. `(The player whose turn it is | The active player) [may] <player_verb_frame>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "player", "whose", "turn", "it", "is"])
            || ts.eat_phrase(&["the", "active", "player"])
        {
            let optional = ts.eat_word("may");
            if let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ActivePlayer))
            {
                let effs = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::ActivePlayer,
                        body,
                    }]
                } else {
                    body
                };
                if ts.is_eof() {
                    return Ok(effs);
                }
                if let Ok(scale) = try_parse(ts, parse_extended_trailing_for_each)
                    && ts.is_eof()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::Count(scale),
                        body: effs,
                    }]);
                }
            }
        }
        ts.restore(cp);
    }

    // 8. Extended `It's` / `They're` type/color/PT/ability assertions
    {
        let cp = ts.checkpoint();
        let subj_opt = if ts.eat_word("they're") {
            Some(SubjectRef::Anaphora(AnaphoraRef::Them))
        } else if ts.eat_word("it's") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else {
            None
        };
        if let Some(subj) = subj_opt {
            if ts.eat_word("goaded") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
                let out = vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(crate::v2::ir::ObjectStateAction::Goad),
                    duration,
                )];
                if ts.is_eof() {
                    return Ok(out);
                }
                ts.restore(cp);
            } else {
                let is_still = ts.eat_word("still");
                let _ = ts.eat_any_word(&["a", "an"]);
                let base_pt = ts.next_base_pt();
                let (add_types, colors, subtypes) =
                    eat_type_color_subtype_run(ts, true, true, true);
                if base_pt.is_some() || !add_types.is_empty() || !subtypes.is_empty() {
                    if ts.eat_word("named") {
                        let mut nwords = 0usize;
                        while nwords < 4
                            && let Some(w) = ts.peek_word()
                            && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                        {
                            ts.next_word();
                            nwords += 1;
                        }
                    }
                    let mut inline_kws = Vec::new();
                    let mut inline_abilities = Vec::new();
                    if ts.eat_word("with") {
                        if let Some(q) = ts.next_quoted() {
                            if let Ok(compiled) = super::compile_quoted_permanent(ts, q) {
                                inline_abilities.push(compiled);
                            }
                        } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                            inline_kws = kws;
                            let qcp = ts.checkpoint();
                            let _ = ts.eat_comma();
                            if ts.eat_word("and")
                                && let Some(q) = ts.next_quoted()
                                && let Ok(compiled) = super::compile_quoted_permanent(ts, q)
                            {
                                inline_abilities.push(compiled);
                            } else {
                                ts.restore(qcp);
                            }
                        }
                    }
                    let mut keep_existing = is_still
                        || ts.eat_in_addition_to_other_types()
                        || ts.eat_any_phrase(&[
                            &["in", "addition", "to", "his", "other", "types"],
                            &["in", "addition", "to", "her", "other", "types"],
                        ]);
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                    let mut loses_all_abilities = false;
                    let mut trailing_kws = None;
                    let gcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[
                        &["and", "it", "loses", "all", "other", "abilities"],
                        &["and", "they", "lose", "all", "other", "abilities"],
                        &["and", "loses", "all", "other", "abilities"],
                        &["and", "has", "no", "abilities"],
                        &["and", "have", "no", "abilities"],
                        &["and", "loses", "all", "abilities"],
                        &["and", "lose", "all", "abilities"],
                    ]) {
                        loses_all_abilities = true;
                    } else if ts.eat_any_phrase(&[
                        &["and", "it", "loses", "all", "other", "card", "types"],
                        &["and", "they", "lose", "all", "other", "card", "types"],
                        &["and", "loses", "all", "other", "card", "types"],
                    ]) {
                        keep_existing = false;
                    } else if ts.eat_any_phrase(&[
                        &["and", "they", "gain"],
                        &["and", "it", "gains"],
                        &["and", "gains"],
                        &["and", "gain"],
                    ]) && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                    {
                        let gdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                        trailing_kws = Some((kws, gdur));
                    } else {
                        ts.restore(gcp);
                    }
                    let mut out = Vec::new();
                    if !colors.is_empty() {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::BecomeColors {
                                colors,
                                keep_existing_colors: keep_existing,
                            },
                            duration.clone(),
                        ));
                    }
                    out.push(mutate_obj(
                        subj.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types: keep_existing,
                            base_pt,
                            keywords: inline_kws,
                        },
                        duration.clone(),
                    ));
                    if loses_all_abilities {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::RemoveAllAbilities,
                            duration.clone(),
                        ));
                    }
                    for ab in inline_abilities {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::GrantAbility(Box::new(ab)),
                            duration.clone(),
                        ));
                    }
                    if let Some((kws, gdur)) = trailing_kws {
                        out.push(mutate_obj(subj, ObjectMutation::GrantKeywords(kws), gdur));
                    }
                    if ts.is_eof() {
                        return Ok(out);
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 9. `<subj>'s base toughness / base power and toughness ...`
    {
        let cp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("'s")
            && ts.eat_word("base")
        {
            let set_pt = |subj, power, toughness, duration| {
                mutate_obj(
                    subj,
                    ObjectMutation::SetDynamicBasePT {
                        power,
                        toughness,
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: true,
                    },
                    duration,
                )
            };
            if ts.eat_word("toughness")
                && ts.eat_any_phrase(&[
                    &["becomes", "equal", "to"],
                    &["become", "equal", "to"],
                    &["becomes"],
                    &["become"],
                ])
                && let Ok(toughness) = try_parse(ts, parse_value_expr)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![set_pt(
                    subject.clone(),
                    ValueExpr::ObjectStat {
                        subject: Box::new(subject),
                        stat: crate::ast::StatKind::Power,
                    },
                    toughness,
                    duration,
                )]);
            }
            if ts.eat_phrase(&["power", "and", "toughness"])
                && ts.eat_any_word(&["become", "becomes"])
            {
                if let Some((p, t)) = ts.next_base_pt() {
                    let mut duration =
                        parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    let mut out = vec![set_pt(
                        subject.clone(),
                        ValueExpr::Const(p),
                        ValueExpr::Const(t),
                        duration.clone(),
                    )];
                    let gcp = ts.checkpoint();
                    if ts.eat_any_phrase(&[
                        &["and", "they", "gain"],
                        &["and", "it", "gains"],
                        &["and", "gains"],
                        &["and", "gain"],
                    ]) && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                    {
                        let gdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                        if gdur != duration {
                            duration = gdur.clone();
                            if let Effect::MutateObject { duration: d, .. } = &mut out[0] {
                                *d = duration;
                            }
                        }
                        out.push(mutate_obj(
                            subject,
                            ObjectMutation::GrantKeywords(kws),
                            gdur,
                        ));
                    } else {
                        ts.restore(gcp);
                    }
                    if ts.is_eof() {
                        return Ok(out);
                    }
                } else if ts.eat_phrase(&["equal", "to", "the", "power", "and", "toughness", "of"])
                    && let Ok(other) = try_parse(ts, parse_subject_ref)
                {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok(vec![set_pt(
                        subject,
                        ValueExpr::ObjectStat {
                            subject: Box::new(other.clone()),
                            stat: crate::ast::StatKind::Power,
                        },
                        ValueExpr::ObjectStat {
                            subject: Box::new(other),
                            stat: crate::ast::StatKind::Toughness,
                        },
                        duration,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 10. Extended `For each ...` leading domains
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "each"]) {
            // `For each flip you (win|won|lose|lost), <body>`
            if ts.eat_phrase(&["flip", "you"])
                && ts.eat_any_word(&["win", "won", "lose", "lost"])
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::Count(ValueExpr::PriorActionCount(
                        PriorActionKind::ThatMany,
                    )),
                    body,
                }]);
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each [of those] color(s), <body>`
                if ts.eat_any_phrase(&[&["of", "those", "colors"], &["color"]])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::ColorAmong(Box::default()),
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                const PRIOR_DOMAINS: &[(&[&str], PriorActionKind)] = &[
                    (&["card", "drawn", "this", "way"], PriorActionKind::ThatMany),
                    (
                        &["card", "milled", "this", "way"],
                        PriorActionKind::MilledThisWay,
                    ),
                    (
                        &["card", "discarded", "this", "way"],
                        PriorActionKind::DiscardedThisWay,
                    ),
                    (
                        &["card", "exiled", "this", "way"],
                        PriorActionKind::ExiledThisWay,
                    ),
                    (
                        &["permanent", "sacrificed", "this", "way"],
                        PriorActionKind::SacrificedThisWay,
                    ),
                    (
                        &["creature", "sacrificed", "this", "way"],
                        PriorActionKind::SacrificedThisWay,
                    ),
                ];
                if let Some(kind) = PRIOR_DOMAINS
                    .iter()
                    .find_map(|&(p, k)| ts.eat_phrase(p).then_some(k))
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::Count(ValueExpr::PriorActionCount(kind)),
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"])
                && try_parse(ts, parse_counter_kind).is_ok()
                && ts.eat_word("counter")
                && ts.eat_any_phrase(&[
                    &["you", "put", "on", "a", "creature", "this", "way"],
                    &["you", "put", "on", "a", "permanent", "this", "way"],
                    &["put", "on", "a", "creature", "this", "way"],
                ])
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::Count(ValueExpr::PriorActionCount(
                        PriorActionKind::ThatMany,
                    )),
                    body,
                }]);
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                let _ = ts.eat_phrase(&["of", "those"]);
                let who_player = if ts.eat_any_word(&["opponents", "opponent"]) {
                    Some(PlayerRef::EachOpponent)
                } else if ts.eat_any_word(&["players", "player"]) {
                    Some(PlayerRef::EachPlayer)
                } else {
                    None
                };
                if let Some(p) = who_player
                    && ts.eat_any_phrase(&[&["who", "didn't"], &["who", "doesn't"]])
                    && let Some(comma_idx) = (ts.pos..ts.tokens.len())
                        .find(|&i| matches!(ts.tokens[i].kind, TokenKind::Comma))
                    && comma_idx > ts.pos
                {
                    let mut prior_end = comma_idx;
                    if prior_end >= ts.pos + 2
                        && matches!(ts.tokens[prior_end - 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("this"))
                        && matches!(ts.tokens[prior_end - 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("way"))
                    {
                        prior_end -= 2;
                    }
                    let prior_slice = &ts.tokens[ts.pos..prior_end];
                    let mut prior_ts = ts.sub_stream(prior_slice, ParseStage::Effect);
                    if parse_player_verb_frame(&mut prior_ts, p).is_ok() && prior_ts.is_eof() {
                        ts.commit_substream_eof(comma_idx + 1, &prior_ts);
                        if let Ok(body) = try_parse(ts, parse_sentence_top) {
                            return Ok(vec![Effect::ForEach {
                                over: ForEachDomain::EachPlayerWhoCant(p),
                                body,
                            }]);
                        }
                    }
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                let _ = ts.eat_phrase(&["of", "those"]);
                let is_who_player =
                    ts.eat_any_word(&["opponents", "opponent", "players", "player"]);
                if is_who_player
                    && ts.eat_word("who")
                    && let Ok(cond) = try_parse(ts, crate::v2::value::parse_player_who_condition)
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::EachOpponentWithCondition(cond),
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                let _ = ts.next_number(false);
                let _ = opt(ts, parse_counter_kind);
                if ts.eat_any_word(&["counter", "counters"]) && ts.eat_word("removed") {
                    let _ = ts.eat_phrase(&["this", "way"]);
                    if ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_sentence_top)
                    {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::Count(ValueExpr::PriorActionCount(
                                PriorActionKind::CountersRemovedThisWay,
                            )),
                            body,
                        }]);
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 11. `The first player [may] <verb>` / `The second player [may] <verb>` / `If the first player does, <body>`
    //     (`Oath of Mages`, `Oath of Lieges`, `Oath of Druids`, `Oath of Scholars`, `Oath of Ghouls`, `Cruel Entertainment`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "the", "first", "player", "does"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::IfPrevious {
                succeeded: true,
                body,
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["the", "first", "player"]) || ts.eat_phrase(&["the", "second", "player"])
        {
            let optional = ts.eat_word("may");
            if let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            {
                let mut effs = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThatPlayer,
                        body,
                    }]
                } else {
                    body
                };
                // Allow chained `, <clause>` / `and <clause>` (e.g. `Oath of Lieges`, `Oath of Scholars`, `Cruel Entertainment`)
                let mcp = ts.checkpoint();
                if (ts.eat_comma() || ts.eat_word("and")) && !ts.is_eof() {
                    let _ = ts.eat_word("then") || ts.eat_word("and");
                    if let Ok(more) = try_parse(ts, parse_sentence_top) {
                        effs.extend(more);
                    } else if let Ok((more_v, ())) =
                        try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                    {
                        effs.extend(more_v);
                    } else {
                        ts.restore(mcp);
                    }
                }
                if ts.is_eof() {
                    return Ok(effs);
                }
            }
        }
        ts.restore(cp);
    }

    // 12. `Mana of any (type|color) can be spent to cast ...`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["mana", "of", "any"])
            && ts.eat_any_word(&["type", "color"])
            && ts.eat_phrase(&["can", "be", "spent", "to", "cast"])
            && ts.eat_any_phrase(&[
                &["a", "spell", "this", "way"],
                &["spells", "this", "way"],
                &["that", "spell"],
                &["those", "spells"],
                &["it"],
                &["them"],
            ])
            && ts.is_eof()
        {
            return Ok(vec![player_action(
                PlayerRef::You,
                PlayerActionKind::SpendManaAsAnyType,
                Duration::UntilEndOfTurn,
            )]);
        }
        ts.restore(cp);
    }

    // 13. `Until end of combat [on your next turn], <body>` (`Fire Lord Ozai`, `Avatar Roku`, `Brazen Cannonade`)
    //     AND `At end of combat, <body>` (`Defiant Vanguard`, `Time Elemental`, `Fortune, Loyal Steed`)
    //     AND `At the beginning of each combat this turn, <body>` (`Full Throttle`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["until", "end", "of", "combat"]) {
            let next_turn = ts.eat_phrase(&["on", "your", "next", "turn"]);
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                return Ok(vec![Effect::ScopedDuration {
                    duration: if next_turn {
                        Duration::UntilEndOfNextTurn
                    } else {
                        Duration::UntilEndOfCombat
                    },
                    body,
                }]);
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["at", "end", "of", "combat"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Step {
                    step: TurnStepAst::EndOfCombat,
                    owner: StepOwner::Next,
                },
                body,
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&[
            "at",
            "the",
            "beginning",
            "of",
            "each",
            "combat",
            "this",
            "turn",
        ]) && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Step {
                    step: TurnStepAst::BeginningOfCombat,
                    owner: StepOwner::Each,
                },
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 14. `When you next attack this turn, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["when", "you", "next", "attack", "this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::Attacks {
                        subject: None,
                        player: Some(PlayerRef::You),
                        or_planeswalker: false,
                    }],
                    intervening_if: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 15. `If that spell is countered this way, ...` and `If a permanent's ability is countered this way, ...`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "a", "permanent's", "ability", "is", "countered"])
            && ts.eat_phrase(&["this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::IfPrevious {
                succeeded: true,
                body,
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["if", "that", "spell", "is", "countered", "this", "way"])
            && ts.eat_comma()
        {
            let dest_cp = ts.checkpoint();
            let dest_opt = if ts.eat_phrase(&["exile", "it", "instead"]) {
                Some(crate::v2::ir::ZoneDest {
                    zone: crate::v2::ir::ZoneKind::Exile,
                    owner: crate::v2::ir::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                })
            } else if ts.eat_any_phrase(&[&["put", "it"], &["put", "that", "card"]])
                && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
                && ts.eat_word("instead")
            {
                Some(dest)
            } else {
                None
            };
            if let Some(dest) = dest_opt {
                let _ = ts.eat_any_phrase(&[
                    &["of", "putting", "it", "into", "its", "owner's", "graveyard"],
                    &[
                        "of",
                        "putting",
                        "it",
                        "into",
                        "that",
                        "player's",
                        "graveyard",
                    ],
                    &["of", "into", "its", "owner's", "graveyard"],
                    &["of", "into", "that", "player's", "graveyard"],
                ]);
                let extra_after = if ts.eat_comma() && ts.eat_word("then") {
                    try_parse(ts, parse_sentence_top).ok()
                } else {
                    None
                };
                if ts.is_eof() {
                    let op = if dest.zone == crate::v2::ir::ZoneKind::Exile {
                        crate::v2::ir::ZoneOpKind::Exile {
                            face_down: false,
                            counters: None,
                        }
                    } else {
                        crate::v2::ir::ZoneOpKind::Move
                    };
                    let mut body = vec![Effect::ReplacePrevious(vec![Effect::ZoneOp {
                        actor: PlayerRef::You,
                        op,
                        subject: SubjectRef::Anaphora(AnaphoraRef::ThatSpell),
                        from: Vec::new(),
                        to: Some(dest),
                        modifiers: crate::v2::ir::EntryModifiers::default(),
                        except: None,
                        count: None,
                    }])];
                    if let Some(more) = extra_after {
                        body.extend(more);
                    }
                    return Ok(vec![Effect::IfPrevious {
                        succeeded: true,
                        body,
                    }]);
                }
            }
            ts.restore(dest_cp);
            if let Ok(body) = try_parse(ts, parse_sentence_top) {
                return Ok(vec![Effect::IfPrevious {
                    succeeded: true,
                    body,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 15b. `If (that spell | ...) would be put into ... graveyard, exile (it|them) instead`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if") {
            let subj_ok = ts.eat_any_phrase(&[
                &["that", "spell"],
                &["those", "spells"],
                &["a", "spell", "cast", "this", "way"],
                &[
                    "a",
                    "spell",
                    "cast",
                    "from",
                    "your",
                    "graveyard",
                    "this",
                    "way",
                ],
            ]) || (ts.eat_phrase(&["you", "cast"])
                && (ts.eat_tilde() || ts.eat_word("it"))
                && ts.eat_phrase(&["this", "way", "and", "it"]));
            if subj_ok
                && ts.eat_phrase(&["would", "be", "put", "into"])
                && ts.eat_any_phrase(&[
                    &["your", "graveyard"],
                    &["a", "graveyard"],
                    &["its", "owner's", "graveyard"],
                    &["their", "owners'", "graveyards"],
                ])
                && ts.eat_comma()
                && ts.eat_any_phrase(&[&["exile", "it", "instead"], &["exile", "them", "instead"]])
                && ts.is_eof()
            {
                return Ok(vec![apply_replacement(
                    Replacement::Rule(ReplacementRuleKind::LeaveBattlefieldExileInstead),
                    Duration::UntilEndOfTurn,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 20. `Any number of target players/opponents [other than that player] [may] each <verb>` AND `You may then <verb>`
    {
        let cp = ts.checkpoint();
        let target_group = if ts.eat_phrase(&["any", "number", "of", "target", "players"]) {
            let _ = ts.eat_phrase(&["other", "than", "that", "player"]);
            Some(PlayerRef::TargetPlayer)
        } else if ts.eat_phrase(&["any", "number", "of", "target", "opponents"]) {
            Some(PlayerRef::TargetOpponent)
        } else {
            None
        };
        if let Some(group_p) = target_group {
            let is_may = ts.eat_word("may");
            if ts.eat_word("each")
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                let inner = if is_may {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThatPlayer,
                        body,
                    }]
                } else {
                    body
                };
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::Player(group_p),
                    body: inner,
                }]);
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["you", "may", "then"])
            && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::You))
        {
            return Ok(vec![Effect::Optional {
                actor: PlayerRef::You,
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 21. `[Your | up to one target player's] life total becomes that number`
    {
        let cp = ts.checkpoint();
        let life_p = if ts.eat_phrase(&["your", "life", "total", "becomes"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&[
            "up", "to", "one", "target", "player's", "life", "total", "becomes",
        ]) {
            Some(PlayerRef::TargetPlayer)
        } else {
            None
        };
        if let Some(player) = life_p
            && ts.eat_phrase(&["that", "number"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::AdjustLife {
                player,
                amount: ValueExpr::Var(crate::v2::ir::VarName::X),
                op: LifeOp::Set,
            }]);
        }
        ts.restore(cp);
    }

    // 25. `If it wasn't (sacrificed | put onto the battlefield with this ability), <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "it", "wasn't"])
            && (ts.eat_word("sacrificed")
                || (ts.eat_phrase(&["put", "onto", "the", "battlefield"])
                    && ts.eat_phrase(&["with", "this", "ability"])))
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::IfPrevious {
                succeeded: false,
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 26. Global flag (`A deck can have any number of cards named ~`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&[
            "a", "deck", "can", "have", "any", "number", "of", "cards", "named",
        ]) && ts.eat_tilde()
            && ts.is_eof()
        {
            return Ok(vec![apply_continuous(
                StaticAbility::GlobalFlag(StaticFlagKind::AnyNumberInDeck),
                Duration::Permanent,
            )]);
        }
        ts.restore(cp);
    }

    // 27. Inline `If ... would ...` replacement + Haunt + Starting with
    if let Some(effs) = try_parse_inline_if_would(ts) {
        return Ok(effs);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["when", "the", "creature"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["haunts", "dies"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::SubjectState {
                        subject: SubjectRef::SelfObject,
                        event: crate::v2::ir::SubjectTriggerKind::DiesOrHauntedDies,
                    }],
                    intervening_if: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[
            &[
                "starting", "with", "the", "next", "opponent", "in", "turn", "order",
            ],
            &[
                "starting",
                "with",
                "you",
                "and",
                "proceeding",
                "in",
                "the",
                "chosen",
                "direction",
            ],
        ]) && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::StartingWith {
                player: PlayerRef::EachOpponent,
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 28. Compound possessive player actor
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["that", "permanent's", "controller", "or", "that", "player"])
            && let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            && ts.is_eof()
        {
            return Ok(body);
        }
        ts.restore(cp);
    }

    Err(ts.err("not an extended leading sentence"))
}

/// Inline `If ... would ...` replacement combinator for effect sentences.
/// Strictly delegates to `crate::v2::replacement::parse_replacement` and fails closed on error.
fn try_parse_inline_if_would(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    if !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("if"))
        || !ts.tokens[ts.pos..]
            .iter()
            .any(|t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("would")))
    {
        return None;
    }
    let cp = ts.checkpoint();
    if let Ok(rep) = try_parse(ts, crate::v2::replacement::parse_replacement)
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(rep, Duration::UntilEndOfTurn)]);
    }
    ts.restore(cp);
    None
}

/// Parse extended trailing `for each ...` / `once for each ...`
/// modifiers at the end of a sentence (called as fallback from `mod.rs` 11c).
pub(super) fn parse_extended_trailing_for_each(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    let cp = ts.checkpoint();
    let _ = ts.eat_word("once");
    if ts.eat_phrase(&["for", "each"]) {
        if let Ok(v) = try_parse(ts, |s| {
            // Re-run standard `parse_for_each_expr` when preceded by `once`
            s.restore(cp);
            let _ = s.eat_word("once");
            parse_for_each_expr(s)
        }) {
            return Ok(v);
        }
        if ts.eat_phrase(&["basic", "land", "type", "among", "lands"]) {
            if ts.eat_phrase(&["they", "control"]) || ts.eat_phrase(&["that", "player", "controls"])
            {
                return Ok(ValueExpr::DomainCount(PlayerRef::ThatPlayer));
            }
            if ts.eat_phrase(&["you", "control"]) {
                return Ok(ValueExpr::DomainCount(PlayerRef::You));
            }
        }
        if ts.eat_phrase(&["card", "type", "among", "those", "cards"]) {
            return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(ObjectFilter {
                any_card: true,
                predicates: vec![crate::v2::ir::FilterPredicate::AmongPriorCards],
                ..Default::default()
            })));
        }
        if ts.eat_any_phrase(&[
            &[
                "of",
                "your",
                "opponents",
                "who",
                "lost",
                "life",
                "this",
                "turn",
            ],
            &["opponent", "who", "lost", "life", "this", "turn"],
        ]) {
            return Ok(ValueExpr::PlayersWhoDidThisTurn {
                event: crate::v2::ir::TurnEventKind::LifeLost,
                opponents_only: true,
            });
        }
        if ts.eat_any_phrase(&[
            &["spell", "and", "ability", "countered", "this", "way"],
            &["spell", "countered", "this", "way"],
        ]) {
            return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
        }
        if ts.eat_any_phrase(&[
            &["counter", "removed", "this", "way"],
            &["counter", "removed"],
        ]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::CountersRemovedThisWay,
            ));
        }
        if ts.eat_phrase(&["card", "in"])
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                any_card: true,
                zones: vec![zr],
                ..Default::default()
            })));
        }
    }
    ts.restore(cp);
    Err(ts.err("not an extended trailing for-each modifier"))
}

/// Try splitting a sentence on trailing `once for each ...` or `for each ...`
/// when standard clause sequencing leaves those modifiers unconsumed.
pub(super) fn try_parse_trailing_for_each_sentence(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<Effect>> {
    let split_idx = find_phrase_index(ts.tokens, ts.pos, &["once", "for", "each"])
        .or_else(|| find_phrase_index(ts.tokens, ts.pos, &["for", "each"]))?;
    if split_idx <= ts.pos {
        return None;
    }
    let body_slice = &ts.tokens[ts.pos..split_idx];
    let fe_slice = &ts.tokens[split_idx..];
    let mut fe_ts = ts.sub_stream(fe_slice, ParseStage::Effect);
    let fe_cp = fe_ts.checkpoint();
    let scale = parse_for_each_expr(&mut fe_ts)
        .or_else(|_| {
            fe_ts.restore(fe_cp);
            parse_extended_trailing_for_each(&mut fe_ts)
        })
        .ok()?;
    if !fe_ts.is_eof() {
        return None;
    }
    let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
    let body = super::parse_clause_seq(&mut body_ts, None).ok()?;
    if !body_ts.is_eof() {
        return None;
    }
    ts.commit_substream_eof(ts.tokens.len(), &fe_ts);
    Some(vec![Effect::ForEach {
        over: ForEachDomain::Count(scale),
        body,
    }])
}

/// Parse `<player> who <relative> <verb>` forms inside `parse_single_clause`.
pub(super) fn parse_player_relative_clause(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> PResult<(Vec<Effect>, Option<PlayerRef>)> {
    let cp = ts.checkpoint();

    // 1. `<player> who does/do <verb>` and `<player> attacking that player (does the same | <verb>)`
    if ts.eat_phrase(&["attacking", "that", "player"]) {
        if ts.eat_phrase(&["does", "the", "same"]) {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(player),
                    body: vec![player_action(
                        PlayerRef::ThatPlayer,
                        PlayerActionKind::RepeatProcessOnce,
                        Duration::Instant,
                    )],
                }],
                Some(player),
            ));
        }
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(player),
                    body,
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);
    if (ts.eat_phrase(&["who", "does"]) || ts.eat_phrase(&["who", "do"]))
        && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player))
    {
        return Ok((
            vec![Effect::ForEach {
                over: ForEachDomain::EachPlayerWhoDoes(player),
                body,
            }],
            Some(player),
        ));
    }
    ts.restore(cp);

    // 2. `<player> who (sacrificed | discarded | drew) <flt> [this way] [may] <verb>`
    if ts.eat_any_phrase(&[
        &["who", "sacrificed"],
        &["who", "discarded"],
        &["who", "drew"],
    ]) {
        if let Some(tw_idx) = find_phrase_index(ts.tokens, ts.pos, &["this", "way"])
            && tw_idx > ts.pos
            && tw_idx + 2 < ts.tokens.len()
        {
            let obj_slice = &ts.tokens[ts.pos..tw_idx];
            let mut obj_ts = ts.sub_stream(obj_slice, ParseStage::Effect);
            if parse_subject_ref(&mut obj_ts).is_ok() && obj_ts.is_eof() {
                ts.commit_substream_eof(tw_idx + 2, &obj_ts);
                let is_may = ts.eat_word("may");
                if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
                    let inner = if is_may {
                        vec![Effect::Optional {
                            actor: PlayerRef::ThatPlayer,
                            body,
                        }]
                    } else {
                        body
                    };
                    return Ok((
                        vec![Effect::ForEach {
                            over: ForEachDomain::EachPlayerWhoDoes(player),
                            body: inner,
                        }],
                        Some(player),
                    ));
                }
            }
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[
            &["who", "sacrificed"],
            &["who", "discarded"],
            &["who", "drew"],
        ]) && try_parse(ts, parse_subject_ref).is_ok()
        {
            let is_may = ts.eat_word("may");
            if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
                let inner = if is_may {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThatPlayer,
                        body,
                    }]
                } else {
                    body
                };
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::EachPlayerWhoDoes(player),
                        body: inner,
                    }],
                    Some(player),
                ));
            }
        }
    }
    ts.restore(cp);

    // 3. `<player> who was dealt [combat] damage by <subj> this turn (<verb> | can't ...)`
    if ts.eat_phrase(&["who", "was", "dealt"]) {
        let _ = ts.eat_word("combat");
        if ts.eat_phrase(&["damage", "by"])
            && let Ok(src_subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["this", "turn"])
        {
            let body_opt =
                if let Ok((b, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
                    Some(b)
                } else if ts.eat_word("can't") {
                    try_parse(ts, |s| {
                        super::subject_combat::parse_subject_cant(s, SubjectRef::Player(player))
                    })
                    .ok()
                } else {
                    None
                };
            if let Some(body) = body_opt {
                let src_flt = match src_subj {
                    SubjectRef::Group(f) | SubjectRef::All(f) | SubjectRef::Each(f) => f,
                    _ => Box::default(),
                };
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::PlayersMatching(Box::new(
                            SubjectRef::PlayersDealtCombatDamageBy {
                                player,
                                source: src_flt,
                                this_game: false,
                            },
                        )),
                        body,
                    }],
                    Some(player),
                ));
            }
        }
    }
    ts.restore(cp);

    // 3b. `<player> other than (<player2> | ~'s owner | its controller) [each] [may] <verb>` (`Crown of Doom`, `Death by Dragons`)
    if ts.eat_phrase(&["other", "than"]) {
        let excluded_ok = (ts.eat_tilde() && ts.eat_phrase(&["'s", "owner"]))
            || (ts.eat_tilde() && ts.eat_phrase(&["'s", "controller"]))
            || ts.eat_any_phrase(&[&["its", "owner"], &["its", "controller"]])
            || try_parse(ts, crate::v2::filter::parse_player_ref).is_ok();
        if excluded_ok {
            let _ = ts.eat_word("each");
            let optional = ts.eat_word("may");
            let eff_player = if player == PlayerRef::EachPlayer {
                PlayerRef::EachOtherPlayer
            } else {
                player
            };
            if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, eff_player)) {
                let effs = if optional {
                    vec![Effect::Optional {
                        actor: eff_player,
                        body,
                    }]
                } else {
                    body
                };
                return Ok((effs, Some(eff_player)));
            }
        }
    }
    ts.restore(cp);

    // 4. `<player> who controls <N> or fewer <flt> [may] <verb>`
    if (ts.eat_phrase(&["who", "controls"]) || ts.eat_phrase(&["who", "control"]))
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "fewer"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let optional = ts.eat_word("may");
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
            let inner = if optional {
                vec![Effect::Optional {
                    actor: PlayerRef::ThatPlayer,
                    body,
                }]
            } else {
                body
            };
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(player),
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::Count(Box::new(flt))),
                            op: crate::ast::CompareOp::Le,
                            rhs: Box::new(ValueExpr::Const(n)),
                        },
                        then_body: inner,
                        else_body: Vec::new(),
                    }],
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // 5. `<player> who controls/control the most <flt> [may] <verb>` (`No Witnesses`, `Wild Mammoth`, `Thoughtbound Primoc`, `Tectonic Hellion`)
    if ts.eat_any_phrase(&[
        &["who", "controls", "the", "most"],
        &["who", "control", "the", "most"],
    ]) && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let optional = ts.eat_word("may");
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player))
            && !body.is_empty()
        {
            let inner = if optional {
                vec![Effect::Optional {
                    actor: PlayerRef::ThatPlayer,
                    body,
                }]
            } else {
                body
            };
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(player),
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::ControlsMoreThan {
                            player: PlayerRef::ThatPlayer,
                            other: PlayerRef::EachOtherPlayer,
                            filter: Box::new(flt),
                        },
                        then_body: inner,
                        else_body: Vec::new(),
                    }],
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    Err(ts.err("not an extended player relative clause"))
}

fn parse_conditional_body_with_optional_instead(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let remaining = &ts.tokens[ts.pos..];
    let has_trailing_instead = remaining
        .last()
        .is_some_and(|t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("instead")));
    if has_trailing_instead && remaining.len() > 1 {
        let mut sub = ts.sub_stream(&remaining[..remaining.len() - 1], ParseStage::Effect);
        if let Ok(inner) = parse_sentence_top(&mut sub)
            && sub.is_eof()
            && !inner.is_empty()
        {
            ts.commit_substream_eof(ts.tokens.len(), &sub);
            return Some(vec![Effect::ReplacePrevious(inner)]);
        }
    }
    try_parse(ts, parse_sentence_top)
        .ok()
        .filter(|b| !b.is_empty())
}

fn substitute_first_target_anaphora_in_subject(
    subj: &mut SubjectRef,
    replacement: &SubjectRef,
) -> bool {
    match subj {
        SubjectRef::Anaphora(
            AnaphoraRef::It
            | AnaphoraRef::ThatCreature
            | AnaphoraRef::ThatPermanent
            | AnaphoraRef::ThatSpell
            | AnaphoraRef::ThatCard
            | AnaphoraRef::ThatObject,
        ) => {
            *subj = replacement.clone();
            true
        }
        SubjectRef::Compound(parts) => parts
            .iter_mut()
            .any(|p| substitute_first_target_anaphora_in_subject(p, replacement)),
        _ => false,
    }
}

fn substitute_first_target_anaphora(effects: &mut [Effect], replacement: &SubjectRef) -> bool {
    for eff in effects.iter_mut() {
        let replaced = match eff {
            Effect::ZoneOp { subject, .. }
            | Effect::MutateObject { subject, .. }
            | Effect::CopyObject { subject, .. } => {
                substitute_first_target_anaphora_in_subject(subject, replacement)
            }
            Effect::DealDamage { source, target, .. } => {
                substitute_first_target_anaphora_in_subject(source, replacement)
                    || substitute_first_target_anaphora_in_subject(target, replacement)
            }
            Effect::Optional { body, .. }
            | Effect::ScopedDuration { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::IfPrevious { body, .. } => {
                substitute_first_target_anaphora(body, replacement)
            }
            _ => false,
        };
        if replaced {
            return true;
        }
    }
    false
}

/// Parse a possessive `target <flt>'s` prefix where the lexer fused `'s` onto the noun
/// (e.g. `Target creature's owner`, `Target nonland permanent's owner`,
/// `Target artifact or creature's controller`) into a typed `SubjectRef::TargetObject`.
fn try_parse_fused_target_possessive(ts: &mut TokenStream<'_>) -> Option<(PlayerRef, SubjectRef)> {
    use crate::v2::lexer::{Token, TokenKind};
    let cp = ts.checkpoint();
    if !ts.eat_word("target") {
        return None;
    }
    let start_idx = ts.pos;
    // Scan up to 10 tokens to find `<word>'s` followed by `owner` or `controller`.
    let mut poss_offset: Option<(usize, &str, bool)> = None;
    for offset in 0..10 {
        let Some(tok) = ts.tokens.get(start_idx + offset) else {
            break;
        };
        if let TokenKind::Word(w) = tok.kind
            && let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("\u{2019}s"))
            && !stem.is_empty()
            && let Some(next_tok) = ts.tokens.get(start_idx + offset + 1)
        {
            if matches!(next_tok.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("owner")) {
                poss_offset = Some((offset, stem, true));
                break;
            }
            if matches!(next_tok.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("controller"))
            {
                poss_offset = Some((offset, stem, false));
                break;
            }
        }
    }
    let (offset, stem, is_owner) = poss_offset?;
    let mut synthetic: Vec<Token<'_>> = ts.tokens[start_idx..=start_idx + offset].to_vec();
    if let Some(last) = synthetic.last_mut() {
        last.kind = TokenKind::Word(stem);
    }
    let mut sub_ts = TokenStream::new(ts.source, &synthetic, ts.vocab, ts.stage);
    let Ok(flt) = parse_object_filter(&mut sub_ts) else {
        ts.restore(cp);
        return None;
    };
    if !sub_ts.is_eof() {
        ts.restore(cp);
        return None;
    }
    // Advance `ts` past the filter tokens + `owner`/`controller` cleanly via `next_tok`.
    for _ in 0..=offset + 1 {
        ts.next_tok();
    }
    let actor = if is_owner {
        PlayerRef::ItsOwner
    } else if flt.any_spell {
        PlayerRef::ThatSpellController
    } else {
        PlayerRef::ItsController
    };
    let target_subj = SubjectRef::TargetObject {
        filter: Box::new(flt),
        count: crate::v2::ir::TargetCount::Exact(1),
        another: false,
    };
    Some((actor, target_subj))
}

fn bind_possessive_target_into_body(
    mut body: Vec<Effect>,
    actor: PlayerRef,
    optional: bool,
    target_subj: SubjectRef,
) -> Vec<Effect> {
    if substitute_first_target_anaphora(&mut body, &target_subj) {
        if optional {
            vec![Effect::Optional { actor, body }]
        } else {
            body
        }
    } else {
        let mut out = vec![Effect::PromptChoice {
            chooser: PlayerRef::You,
            kind: crate::v2::ir::ChoiceKind::ChooseObject(target_subj),
        }];
        if optional {
            out.push(Effect::Optional { actor, body });
        } else {
            out.extend(body);
        }
        out
    }
}

/// Parse compound possessive player actors:
/// `The owner/controller of target <flt> <verb>`, `Target <flt>'s owner/controller <verb>`,
/// `that spell or ability's controller <verb>`.
pub(super) fn parse_possessive_player_clause(
    ts: &mut TokenStream<'_>,
) -> PResult<(Vec<Effect>, Option<PlayerRef>)> {
    let cp = ts.checkpoint();

    // 1. `The owner/controller of <target_subj> [may] <verb>` (Chaos Warp, Cathartic Parting, Meletis Charlatan)
    {
        let is_owner = ts.eat_phrase(&["the", "owner", "of"]);
        let is_ctrl = !is_owner && ts.eat_phrase(&["the", "controller", "of"]);
        if (is_owner || is_ctrl)
            && let Ok(target_subj @ SubjectRef::TargetObject { .. }) =
                try_parse(ts, parse_subject_ref)
        {
            let is_spell = matches!(
                &target_subj,
                SubjectRef::TargetObject { filter, .. } if filter.any_spell
            );
            let actor = if is_owner {
                PlayerRef::ItsOwner
            } else if is_spell {
                PlayerRef::ThatSpellController
            } else {
                PlayerRef::ItsController
            };
            let optional = ts.eat_word("may");
            if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
                return Ok((
                    bind_possessive_target_into_body(body, actor, optional, target_subj),
                    Some(actor),
                ));
            }
        }
        ts.restore(cp);
    }

    // 2. `Target <flt>'s owner/controller [may] <verb>` (fused `'s`: Misleading Motes, Arcum Dagsson, Vanish from Sight)
    if let Some((actor, target_subj)) = try_parse_fused_target_possessive(ts) {
        let optional = ts.eat_word("may");
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
            return Ok((
                bind_possessive_target_into_body(body, actor, optional, target_subj),
                Some(actor),
            ));
        }
    }
    ts.restore(cp);

    // 3. `Target <flt> 's owner/controller [may] <verb>` (separate `'s` token)
    if ts.eat_word("target")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let actor_opt = if ts.eat_phrase(&["'s", "owner"]) {
            Some(PlayerRef::ItsOwner)
        } else if ts.eat_phrase(&["'s", "controller"]) {
            Some(if flt.any_spell {
                PlayerRef::ThatSpellController
            } else {
                PlayerRef::ItsController
            })
        } else {
            None
        };
        if let Some(actor) = actor_opt {
            let optional = ts.eat_word("may");
            if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
                let target_subj = SubjectRef::TargetObject {
                    filter: Box::new(flt),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                };
                return Ok((
                    bind_possessive_target_into_body(body, actor, optional, target_subj),
                    Some(actor),
                ));
            }
        }
    }
    ts.restore(cp);

    // `each of (that player's | its controller's) opponents [may] <verb>` (`Standstill`, `Heartwood Storyteller`, `Bounty Board`)
    // `that spell or ability's controller/owner [may] <verb>` / `their controller [may] <verb>`
    let actor_opt = if ts.eat_any_phrase(&[
        &["each", "of", "that", "player's", "opponents"],
        &["each", "of", "its", "controller's", "opponents"],
    ]) {
        Some(PlayerRef::EachOtherPlayer)
    } else if ts.eat_phrase(&["that", "spell", "or", "ability's", "controller"]) {
        Some(PlayerRef::ThatSpellController)
    } else if ts.eat_phrase(&["that", "spell", "or", "ability's", "owner"]) {
        Some(PlayerRef::ItsOwner)
    } else if ts.eat_phrase(&["their", "controller"]) {
        Some(PlayerRef::ItsController)
    } else {
        None
    };
    if let Some(actor) = actor_opt {
        let optional = ts.eat_word("may");
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
            let effs = if optional {
                vec![Effect::Optional { actor, body }]
            } else {
                body
            };
            return Ok((effs, Some(actor)));
        }
    }
    ts.restore(cp);

    // `All creatures able to block <subj> this turn do so` (as a clause inside compound sentences)
    if ts.eat_phrase(&["all", "creatures", "able", "to", "block"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_phrase(&[&["this", "turn", "do", "so"], &["do", "so"]])
    {
        return Ok((
            vec![apply_continuous(
                StaticAbility::SubjectRule {
                    subject,
                    rule: crate::v2::ir::SubjectStaticRule::AllMustBlock,
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )],
            None,
        ));
    }
    ts.restore(cp);

    Err(ts.err("not a possessive player clause"))
}
