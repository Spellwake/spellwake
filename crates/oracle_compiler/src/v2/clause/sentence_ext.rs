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
    SubjectRef, TriggerEvent, TriggerSpec, ValueExpr, ZoneKind,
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
    // 1. Reflexive triggers: `When they do, <body>`, `When you pay this cost one or more times, <body>`, ...
    {
        let cp = ts.checkpoint();
        let matched = ts.eat_any_phrase(&[
            &["when", "they", "do"],
            &["when", "that", "player", "does"],
            &["when", "a", "player", "does"],
            &["when", "an", "opponent", "does"],
            &["when", "it", "connives", "this", "way"],
            &["when", "it", "explores", "this", "way"],
            &["when", "it", "deals", "excess", "damage", "this", "way"],
            &[
                "when", "you", "pay", "this", "cost", "one", "or", "more", "times",
            ],
            &["when", "they", "rate", "the", "art"],
        ]);
        if matched
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::ReflexiveTrigger(body)]);
        }
        ts.restore(cp);
        // `When it stops touching it, <body>` (`Get Your Head in the Game`, after parenthetical stripping)
        if ts.eat_phrase(&["when", "it", "stops", "touching", "it"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::PhysicalTouch {
                        actor: PlayerRef::You,
                        body_part: crate::v2::ir::PhysicalBodyPart::SelfOnHead,
                        target: Box::new(SubjectRef::SelfObject),
                        negated: true,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
        // `At the end of those <N> seconds, <body>` (`Hot Fix`)
        if ts.eat_phrase(&["at", "the", "end", "of", "those"])
            && let Some(n) = ts.next_number(false)
            && let Ok(seconds) = u32::try_from(n)
            && ts.eat_any_word(&["seconds", "second"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::AfterTimedAction { seconds, body }]);
        }
        ts.restore(cp);
        // `(When|Whenever) you reveal (a|an|one or more) <flt> this way, <body>`
        if ts.eat_any_phrase(&[&["when", "you", "reveal"], &["whenever", "you", "reveal"]])
            && (ts.eat_phrase(&["one", "or", "more"]) || ts.eat_any_word(&["a", "an"]))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::PriorActionMatched {
                    action: PriorActionKind::RevealedThisWay,
                    filter: Box::new(flt),
                },
                then_body: vec![Effect::ReflexiveTrigger(body)],
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
        // `(When|Whenever) you sacrifice (a|an|one or more) <flt> this way, <body>` (CR 603.12 reflexive trigger)
        if ts.eat_any_phrase(&[
            &["when", "you", "sacrifice"],
            &["whenever", "you", "sacrifice"],
        ]) && (ts.eat_phrase(&["one", "or", "more"]) || ts.eat_any_word(&["a", "an"]))
            && let Ok(_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::ReflexiveTrigger(body)]);
        }
        ts.restore(cp);
        // Leading delayed step trigger inside an effect sentence:
        // `At the beginning of combat this turn, <body>`
        if ts.eat_phrase(&["at", "the", "beginning", "of", "combat", "this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Step {
                    step: TurnStepAst::BeginningOfCombat,
                    owner: StepOwner::Next,
                },
                body,
            }]);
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
        // `Whenever (either|any) of those creatures deals combat damage [to a player], <body>`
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
                        trigger_time_cond: None,
                    }),
                    body,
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
        // `When you next activate an [exhaust|loyalty|activated] ability [of <subj>] [that isn't a mana ability] [this turn] [by spending <val> or more mana to activate it], <body>`
        if ts.eat_phrase(&["when", "you", "next", "activate"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            let is_exhaust = ts.eat_word("exhaust");
            let is_loyalty = !is_exhaust && ts.eat_word("loyalty");
            if !is_exhaust && !is_loyalty {
                let _ = ts.eat_word("activated");
            }
            if ts.eat_word("ability") {
                let of_subj = if ts.eat_word("of") {
                    try_parse(ts, parse_subject_ref).ok()
                } else {
                    None
                };
                let non_mana_only = ts.eat_phrase(&["that", "isn't", "a", "mana", "ability"])
                    || crate::v2::static_ability::eat_except_mana_abilities(ts);
                let scoped_dur = if ts.eat_phrase(&["this", "turn"]) {
                    Some(Duration::UntilEndOfTurn)
                } else if ts.eat_phrase(&["this", "combat"]) {
                    Some(Duration::UntilEndOfCombat)
                } else {
                    None
                };
                let spend_cond = {
                    let bcp = ts.checkpoint();
                    if ts.eat_phrase(&["by", "spending"])
                        && let Ok(min_mana) = try_parse(ts, parse_value_expr)
                    {
                        let _ = ts.eat_phrase(&["or", "more"]);
                        if ts.eat_word("mana") {
                            let _ = ts.eat_phrase(&["to", "activate", "it"]);
                            Some(ConditionExpr::Compare {
                                lhs: Box::new(ValueExpr::ManaPaidThisWay),
                                op: crate::ast::CompareOp::Ge,
                                rhs: Box::new(min_mana),
                            })
                        } else {
                            ts.restore(bcp);
                            None
                        }
                    } else {
                        ts.restore(bcp);
                        None
                    }
                };
                if ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    let event = if is_exhaust {
                        if non_mana_only {
                            TriggerEvent::ActivateKeywordAbility {
                                player: PlayerRef::You,
                                category: crate::v2::ir::ActivationAbilityCategory::ExhaustNonMana,
                                source: of_subj,
                            }
                        } else {
                            match of_subj {
                                Some(src) => TriggerEvent::ActivateKeywordAbility {
                                    player: PlayerRef::You,
                                    category: crate::v2::ir::ActivationAbilityCategory::Exhaust,
                                    source: Some(src),
                                },
                                None => TriggerEvent::PlayerAction {
                                    player: PlayerRef::You,
                                    action: crate::v2::ir::PlayerTriggerKind::ActivateExhaust,
                                },
                            }
                        }
                    } else if is_loyalty {
                        match of_subj {
                            Some(subject) => TriggerEvent::ActivateLoyaltyAbilityOf {
                                player: PlayerRef::You,
                                subject,
                            },
                            None => TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: crate::v2::ir::PlayerTriggerKind::LoyaltyAbilityActivated,
                            },
                        }
                    } else if of_subj.is_some() {
                        TriggerEvent::AbilityActivatedMatching {
                            player: PlayerRef::You,
                            source: of_subj,
                            required_cost: None,
                        }
                    } else {
                        TriggerEvent::AbilityActivated {
                            player: PlayerRef::You,
                            non_mana_only,
                            has_x_mana_in_cost: false,
                        }
                    };
                    let delayed = Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::NextEvent(TriggerSpec {
                            events: vec![event],
                            intervening_if: spend_cond,
                            trigger_time_cond: None,
                        }),
                        body,
                    };
                    return Ok(vec![match scoped_dur {
                        Some(duration) => Effect::ScopedDuration {
                            duration,
                            body: vec![delayed],
                        },
                        None => delayed,
                    }]);
                }
            }
        }
        ts.restore(cp);
        // `When you next cast <spell_flt> [or cast <spell_flt2>] [or activate <ability_desc>] [this turn], <body>`
        if ts.eat_phrase(&["when", "you", "next", "cast"])
            && let Ok(spell1) = try_parse(ts, parse_object_filter)
            && !spell1.is_empty()
        {
            let mut events = vec![TriggerEvent::SpellCast {
                caster: PlayerRef::You,
                spell: Some(spell1),
                from_outside_hand: false,
            }];
            loop {
                let acp = ts.checkpoint();
                let _ = ts.eat_comma();
                let had_or = ts.eat_word("or");
                if ts.eat_word("cast")
                    && let Ok(spell2) = try_parse(ts, parse_object_filter)
                    && !spell2.is_empty()
                {
                    events.push(TriggerEvent::SpellCast {
                        caster: PlayerRef::You,
                        spell: Some(spell2),
                        from_outside_hand: false,
                    });
                    continue;
                }
                if had_or && ts.eat_word("activate") {
                    let _ = ts.eat_any_word(&["a", "an"]);
                    if ts.eat_phrase(&["loyalty", "ability"]) {
                        events.push(TriggerEvent::PlayerAction {
                            player: PlayerRef::You,
                            action: crate::v2::ir::PlayerTriggerKind::LoyaltyAbilityActivated,
                        });
                        continue;
                    }
                    if ts.eat_word("ability") {
                        let wcp = ts.checkpoint();
                        let required_cost = if ts.eat_word("with")
                            && let Some(mc) = ts.eat_mana_cost()
                            && !mc.symbols.is_empty()
                            && ts.eat_phrase(&["in", "its", "activation", "cost"])
                        {
                            Some(mc)
                        } else {
                            ts.restore(wcp);
                            None
                        };
                        if let Some(required_cost) = required_cost {
                            events.push(TriggerEvent::AbilityActivatedMatching {
                                player: PlayerRef::You,
                                source: None,
                                required_cost: Some(required_cost),
                            });
                        } else {
                            events.push(TriggerEvent::AbilityActivated {
                                player: PlayerRef::You,
                                non_mana_only: false,
                                has_x_mana_in_cost: false,
                            });
                        }
                        continue;
                    }
                }
                ts.restore(acp);
                break;
            }
            let scoped_dur = if ts.eat_phrase(&["this", "turn"]) {
                Some(Duration::UntilEndOfTurn)
            } else {
                None
            };
            if ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
            {
                let delayed = Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::NextEvent(TriggerSpec {
                        events,
                        intervening_if: None,
                        trigger_time_cond: None,
                    }),
                    body,
                };
                return Ok(vec![match scoped_dur {
                    Some(duration) => Effect::ScopedDuration {
                        duration,
                        body: vec![delayed],
                    },
                    None => delayed,
                }]);
            }
        }
        ts.restore(cp);
        // `When <player> cast(s) (~ | this spell) [from <zone>], <body>` (`Banish into Fable`)
        if ts.eat_word("when")
            && let Ok(caster) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["cast", "casts"])
            && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        {
            let mut zones = Vec::new();
            let zone_ok = if ts.eat_word("from") {
                if let Ok(zref) = try_parse(ts, parse_zone_ref) {
                    zones.push(zref);
                    true
                } else {
                    false
                }
            } else {
                true
            };
            if zone_ok
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                let mut spell_flt = ObjectFilter {
                    any_spell: true,
                    zones,
                    ..Default::default()
                };
                spell_flt
                    .predicates
                    .push(crate::v2::ir::FilterPredicate::NamedSelf);
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(TriggerSpec {
                        events: vec![TriggerEvent::SpellCast {
                            caster,
                            spell: Some(spell_flt),
                            from_outside_hand: false,
                        }],
                        intervening_if: None,
                        trigger_time_cond: None,
                    }),
                    body,
                }]);
            }
        }
        ts.restore(cp);
        // `When <player> cast(s) <spell_flt>, <body>`
        if ts.eat_word("when")
            && let Ok(caster) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["cast", "casts"])
            && let Ok(spell_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_comma()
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
                    trigger_time_cond: None,
                }),
                body,
            }]);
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
        // `The token has <kw> if it has <art_feature> in its art` (`D00-DL, Caricaturist`)
        if ts.eat_phrase(&["the", "token", "has"])
            && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
            && ts.eat_phrase(&["if", "it", "has"])
            && let Some(feat) = parse_sketch_art_feature(ts)
            && ts.eat_phrase(&["in", "its", "art"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::GrantKeywordIfArtFeature {
                target: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatToken)),
                grants: vec![(kw, feat)],
            }]);
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        // `The same is true for <kw1> and <art_feature1>, ..., and <kwN> and <art_featureN>` (`D00-DL, Caricaturist`)
        if ts.eat_phrase(&["the", "same", "is", "true", "for"]) {
            let mut grants = Vec::new();
            loop {
                let pair_cp = ts.checkpoint();
                if let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                    && ts.eat_word("and")
                    && let Some(feat) = parse_sketch_art_feature(ts)
                {
                    grants.push((kw, feat));
                } else {
                    ts.restore(pair_cp);
                    break;
                }
                let sep_cp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if !had_comma && !had_and {
                    ts.restore(sep_cp);
                    break;
                }
            }
            if !grants.is_empty() && ts.is_eof() {
                return Ok(vec![Effect::GrantKeywordIfArtFeature {
                    target: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatToken)),
                    grants,
                }]);
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "same", "is", "true", "for"])
            && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
            && !keywords.is_empty()
        {
            if ts.is_eof() {
                return Ok(vec![Effect::SameIsTrueFor { keywords }]);
            }
            // `, and the activated ability "<quoted>"` (`Oddric, Lunar Marquis`)
            let acp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["and", "the", "activated", "ability"])
                && let Some(quoted) = ts.next_quoted()
                && ts.is_eof()
                && let Ok(mut face) =
                    super::compile_quoted_face(ts, "~", "Creature", quoted.trim_end_matches('.'))
                && face.abilities.len() == 1
            {
                let ab = face.abilities.remove(0);
                return Ok(vec![
                    Effect::SameIsTrueFor { keywords },
                    Effect::SameIsTrueForAbility {
                        ability: Box::new(ab),
                    },
                ]);
            }
            ts.restore(acp);
        }
        ts.restore(cp);
    }

    // 1c. `If two or more <cards/creatures/permanents/players> [a player controls] are tied for [the] <extreme> [<stat>], <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "two", "or", "more"]) {
            let is_players = ts.eat_word("players");
            let subj_ok = is_players
                || ts.eat_any_word(&["cards", "creatures", "permanents"])
                || (ts.eat_word("players'") && ts.eat_word("cards"));
            if subj_ok {
                let _ = ts.eat_phrase(&["a", "player", "controls"]);
                if ts.eat_phrase(&["are", "tied", "for"]) {
                    let _ = ts.eat_word("the");
                    let is_fewest = ts.eat_word("fewest");
                    let greatest_opt = if is_fewest {
                        Some(false)
                    } else if ts.eat_any_word(&["greatest", "highest", "most"]) {
                        Some(true)
                    } else if ts.eat_any_word(&["least", "lowest"]) {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(greatest) = greatest_opt {
                        let explicit_stat = if ts.eat_word("power") {
                            Some(crate::ast::StatKind::Power)
                        } else if ts.eat_word("toughness") {
                            Some(crate::ast::StatKind::Toughness)
                        } else if ts.eat_phrase(&["mana", "value"]) {
                            Some(crate::ast::StatKind::ManaValue)
                        } else if ts.eat_phrase(&["life", "total"]) {
                            Some(crate::ast::StatKind::Power)
                        } else {
                            None
                        };
                        if ts.eat_comma()
                            && let Ok(body) = try_parse(ts, parse_sentence_top)
                        {
                            let condition = if is_players && is_fewest && explicit_stat.is_none() {
                                ConditionExpr::Flag(
                                    crate::v2::ir::ConditionFlag::PlayersTiedForFewest,
                                )
                            } else {
                                ConditionExpr::EventCheck(
                                    crate::v2::ir::EventCheckKind::TiedForExtremeStat {
                                        stat: explicit_stat
                                            .unwrap_or(crate::ast::StatKind::ManaValue),
                                        greatest,
                                    },
                                )
                            };
                            return Ok(vec![Effect::BranchCondition {
                                condition,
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

    // 1e. Excess damage conditions (`If excess damage was dealt to <subj> this way/turn, ...` /
    //     `If <subj> (is|was) dealt excess damage (this way | this turn), ...`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "excess", "damage", "was", "dealt", "to"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            let this_turn = if ts.eat_phrase(&["this", "turn"]) {
                Some(true)
            } else if ts.eat_phrase(&["this", "way"]) {
                Some(false)
            } else {
                None
            };
            if let Some(is_turn) = this_turn
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                let condition = if is_turn {
                    ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: crate::v2::ir::SubjectConditionKind::DealtExcessDamageThisTurn,
                    }
                } else {
                    ConditionExpr::DealtExcessDamageThisWay
                };
                return Ok(vec![Effect::BranchCondition {
                    condition,
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(cp);
        if ts.eat_word("if")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_word(&["was", "is"])
            && ts.eat_phrase(&["dealt", "excess", "damage"])
        {
            let this_turn = if ts.eat_phrase(&["this", "turn"]) {
                Some(true)
            } else if ts.eat_phrase(&["this", "way"]) {
                Some(false)
            } else {
                None
            };
            if let Some(is_turn) = this_turn
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
            {
                let condition = if is_turn {
                    ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: crate::v2::ir::SubjectConditionKind::DealtExcessDamageThisTurn,
                    }
                } else {
                    ConditionExpr::DealtExcessDamageThisWay
                };
                return Ok(vec![Effect::BranchCondition {
                    condition,
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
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
                        && let Ok(recipient) = try_parse(ts, parse_subject_ref)
                        && ts.eat_phrase(&["this", "turn"])
                        && ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_sentence_top)
                    {
                        let to_opponent_only = matches!(
                            recipient,
                            SubjectRef::Player(PlayerRef::AnyOpponent | PlayerRef::EachOpponent)
                        );
                        let kind = match min_dmg {
                            Some(min_damage) => {
                                crate::v2::ir::SubjectConditionKind::DamageDealtThisTurn {
                                    min_damage,
                                }
                            }
                            None => crate::v2::ir::SubjectConditionKind::DealtDamageThisTurn {
                                combat_only,
                                to_opponent_only,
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
                        kind: crate::v2::ir::SubjectConditionKind::AttackedThisTurn,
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
        } else if ts.eat_phrase(&["when", "that", "creature", "dies"])
            || ts.eat_phrase(&["when", "the", "creature", "dies"])
        {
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
                        trigger_time_cond: None,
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
                    &["your", "next", "main", "phase", "this", "turn"],
                    TurnStepAst::MainPhase,
                    StepOwner::YourNext,
                ),
                (
                    &["the", "next", "combat", "phase", "this", "turn"],
                    TurnStepAst::BeginningOfCombat,
                    StepOwner::NextThisTurn,
                ),
                (
                    &["the", "next", "combat", "this", "turn"],
                    TurnStepAst::BeginningOfCombat,
                    StepOwner::NextThisTurn,
                ),
                (
                    &["the", "next", "main", "phase", "this", "turn"],
                    TurnStepAst::MainPhase,
                    StepOwner::NextThisTurn,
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
            if ts.eat_phrase(&["during", "any", "turn", "you", "attacked", "with"]) {
                let min_count = if let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more"])
                {
                    u16::try_from(n.max(1)).unwrap_or(1u16)
                } else {
                    1u16
                };
                if let Ok(mut flt) = try_parse(ts, parse_object_filter)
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
        }
        ts.restore(cp);
    }

    // 4b. `Only creatures in the pile of ... can attack this turn`, `power-up abilities can't be activated`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["only", "creatures", "in", "the", "pile", "of"])
            && ts.eat_any_phrase(&[
                &["their", "choice"],
                &["that", "player's", "choice"],
                &["your", "choice"],
            ])
            && ts.eat_phrase(&["can", "attack", "this", "turn"])
            && ts.is_eof()
        {
            return Ok(vec![
                super::simple_zone_op(
                    PlayerRef::ThatPlayer,
                    crate::v2::ir::ZoneOpKind::ChoosePile,
                    SubjectRef::Anaphora(AnaphoraRef::OnePile),
                    Vec::new(),
                    None,
                ),
                apply_continuous(
                    StaticAbility::RuleRestriction {
                        subject: Some(SubjectRef::All(Box::new(ObjectFilter {
                            any_types: CardTypeMask::CREATURE,
                            predicates: vec![crate::v2::ir::FilterPredicate::Exclude(Box::new(
                                SubjectRef::Group(Box::new(ObjectFilter {
                                    any_types: CardTypeMask::CREATURE,
                                    predicates: vec![crate::v2::ir::FilterPredicate::InChosenPile],
                                    ..Default::default()
                                })),
                            ))],
                            ..Default::default()
                        }))),
                        rule: crate::v2::ir::RuleRestrictionKind::CantAttack,
                        condition: None,
                    },
                    Duration::UntilEndOfTurn,
                ),
            ]);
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

    // 8a. `It becomes night` / `It becomes day`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["it", "becomes", "night"]) && ts.is_eof() {
            return Ok(vec![player_action(
                PlayerRef::You,
                PlayerActionKind::BecomeNight,
                Duration::Permanent,
            )]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["it", "becomes", "day"]) && ts.is_eof() {
            return Ok(vec![player_action(
                PlayerRef::You,
                PlayerActionKind::BecomeDay,
                Duration::Permanent,
            )]);
        }
        ts.restore(cp);
    }

    // 8. Extended `It's` / `They're` type/color/PT/ability assertions
    {
        let cp = ts.checkpoint();
        let subj_opt = if ts.eat_word("they're") || ts.eat_phrase(&["each", "of", "them", "is"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::Them))
        } else if ts.eat_word("it's") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else {
            None
        };
        if let Some(subj) = subj_opt {
            if ts.eat_phrase(&["no", "longer", "suspected"]) {
                let mut out = vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(
                        crate::v2::ir::ObjectStateAction::NoLongerSuspected,
                    ),
                    Duration::Permanent,
                )];
                if ts.is_eof() {
                    return Ok(out);
                }
                if ts.eat_word("and")
                    && let Ok(rest) = try_parse(ts, parse_sentence_top)
                    && ts.is_eof()
                {
                    out.extend(rest);
                    return Ok(out);
                }
                ts.restore(cp);
            } else if ts.eat_phrase(&["no", "longer", "snow"]) {
                let mut out = vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(crate::v2::ir::ObjectStateAction::NoLongerSnow),
                    Duration::Permanent,
                )];
                if ts.is_eof() {
                    return Ok(out);
                }
                if ts.eat_word("and")
                    && let Ok(rest) = try_parse(ts, parse_sentence_top)
                    && ts.is_eof()
                {
                    out.extend(rest);
                    return Ok(out);
                }
                ts.restore(cp);
            } else if ts.eat_phrase(&["no", "longer", "goaded"]) {
                let mut out = vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(crate::v2::ir::ObjectStateAction::NoLongerGoaded),
                    Duration::Permanent,
                )];
                if ts.is_eof() {
                    return Ok(out);
                }
                if ts.eat_word("and")
                    && let Ok(rest) = try_parse(ts, parse_sentence_top)
                    && ts.is_eof()
                {
                    out.extend(rest);
                    return Ok(out);
                }
                ts.restore(cp);
            } else if ts.eat_word("goaded") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
                let mut out = vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(crate::v2::ir::ObjectStateAction::Goad),
                    duration,
                )];
                if ts.is_eof() {
                    return Ok(out);
                }
                if ts.eat_word("and")
                    && let Ok(rest) = try_parse(ts, parse_sentence_top)
                    && ts.is_eof()
                {
                    out.extend(rest);
                    return Ok(out);
                }
                ts.restore(cp);
            } else if ts.eat_word("attacking")
                && let Ok(tgt) = try_parse(ts, parse_subject_ref)
            {
                let mut out = vec![mutate_obj(
                    subj,
                    ObjectMutation::AttackingTarget(Box::new(tgt)),
                    Duration::UntilEndOfCombat,
                )];
                if ts.is_eof() {
                    return Ok(out);
                }
                if ts.eat_word("and")
                    && let Ok(rest) = try_parse(ts, parse_sentence_top)
                    && ts.is_eof()
                {
                    out.extend(rest);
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
                    let mut set_name: Option<String> = None;
                    if ts.eat_word("named") {
                        let mut words_acc: Vec<String> = Vec::new();
                        while words_acc.len() < 4
                            && let Some(w) = ts.peek_word()
                            && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                        {
                            if let Some(word) = ts.next_word() {
                                words_acc.push(word.to_owned());
                            }
                        }
                        if !words_acc.is_empty() {
                            set_name = Some(words_acc.join(" "));
                        }
                    }
                    let mut inline_kws = Vec::new();
                    let mut inline_abilities = Vec::new();
                    {
                        let wcp = ts.checkpoint();
                        if ts.eat_word("with") {
                            if let Some(q) = ts.next_quoted() {
                                if let Ok(compiled) = super::compile_quoted_permanent(ts, q) {
                                    inline_abilities.push(compiled);
                                    loop {
                                        let qcp = ts.checkpoint();
                                        let had_comma = ts.eat_comma();
                                        let had_and = ts.eat_word("and");
                                        if (had_comma || had_and)
                                            && let Some(q2) = ts.next_quoted()
                                            && let Ok(compiled2) =
                                                super::compile_quoted_permanent(ts, q2)
                                        {
                                            inline_abilities.push(compiled2);
                                            continue;
                                        }
                                        ts.restore(qcp);
                                        break;
                                    }
                                } else {
                                    ts.restore(wcp);
                                }
                            } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                                inline_kws = kws;
                                loop {
                                    let qcp = ts.checkpoint();
                                    let had_comma = ts.eat_comma();
                                    let had_and = ts.eat_word("and");
                                    if (had_comma || had_and)
                                        && let Some(q) = ts.next_quoted()
                                        && let Ok(compiled) = super::compile_quoted_permanent(ts, q)
                                    {
                                        inline_abilities.push(compiled);
                                        continue;
                                    }
                                    ts.restore(qcp);
                                    break;
                                }
                            } else {
                                ts.restore(wcp);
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
                    if loses_all_abilities {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::RemoveAllAbilities,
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
                    if let Some(name) = set_name {
                        out.push(apply_continuous(
                            StaticAbility::SetNameStatic {
                                subject: subj.clone(),
                                name,
                            },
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
        // `For any number of opponents, destroy target <flt>` (`Windgrace's Judgment`)
        if ts.eat_phrase(&["for", "any", "number", "of", "opponents"])
            && ts.eat_comma()
            && ts.eat_phrase(&["destroy", "target"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.is_eof()
        {
            flt.controller = Some(crate::ast::ControllerRelation::Opponent);
            flt.predicates
                .push(crate::v2::ir::FilterPredicate::ControlledByDifferentPlayers);
            return Ok(vec![super::simple_zone_op(
                PlayerRef::You,
                crate::v2::ir::ZoneOpKind::Destroy {
                    can_regenerate: true,
                },
                SubjectRef::TargetObject {
                    filter: Box::new(flt),
                    count: crate::v2::ir::TargetCount::AnyNumber,
                    another: false,
                },
                Vec::new(),
                None,
            )]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["if", "the", "amount", "of", "mana", "spent", "to", "cast"])
            && (ts.eat_word("it") || ts.eat_phrase(&["that", "spell"]))
            && ts.eat_any_phrase(&[
                &["was", "greater", "than", "its", "mana", "value"],
                &["is", "greater", "than", "its", "mana", "value"],
            ])
            && ts.eat_comma()
            && ts.eat_phrase(&["add", "an", "amount", "of"])
            && let Some(mana) = ts.next_mana()
            && ts.eat_phrase(&["equal", "to", "the", "difference"])
        {
            let mv = ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                stat: crate::ast::StatKind::ManaValue,
            };
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::ManaPaidThisWay),
                    op: crate::ast::CompareOp::Gt,
                    rhs: Box::new(mv.clone()),
                },
                then_body: vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::AddMana(crate::v2::ir::ManaSpec::Scaled {
                        base: Box::new(crate::v2::ir::ManaSpec::Exact(crate::v2::ir::ManaCost {
                            symbols: vec![mana],
                        })),
                        scale: ValueExpr::DifferenceBetween(
                            Box::new(ValueExpr::ManaPaidThisWay),
                            Box::new(mv),
                        ),
                    }),
                    Duration::Instant,
                )],
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&[
            "for", "each", "color", "among", "mana", "your", "lands", "could", "produce",
        ]) && ts.eat_comma()
            && ts.eat_phrase(&["you", "may", "choose", "that", "color"])
        {
            return Ok(vec![Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: crate::v2::ir::ChoiceKind::ChooseColorsFromLands(PlayerRef::You),
            }]);
        }
        ts.restore(cp);
        if ts.eat_phrase(&["for", "each", "of"]) {
            // `For each of <that creature's / its / ~'s> colors, <body>` (`Ego Fracture`)
            let subj_opt = if ts.eat_phrase(&["that", "creature's", "colors"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatCreature,
                ))
            } else if ts.eat_phrase(&["that", "permanent's", "colors"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatPermanent,
                ))
            } else if ts.eat_phrase(&["its", "colors"]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else if ts.eat_tilde() && ts.eat_phrase(&["'s", "colors"]) {
                Some(SubjectRef::SelfObject)
            } else {
                None
            };
            if let Some(subj) = subj_opt
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
            {
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::ColorsOfSubject(Box::new(subj)),
                    body,
                }]);
            }
            ts.restore(cp);
        }
        if ts.eat_phrase(&["for", "each"]) {
            // `for each opponent/player who has no speed, that player's/their speed becomes 1`
            let speed_players = if ts.eat_word("opponent") {
                Some(PlayerRef::EachOpponent)
            } else if ts.eat_word("player") {
                Some(PlayerRef::EachPlayer)
            } else {
                None
            };
            if let Some(target_players) = speed_players
                && ts.eat_phrase(&["who", "has", "no", "speed"])
                && ts.eat_comma()
                && (ts.eat_phrase(&["that", "player's", "speed", "becomes"])
                    || ts.eat_phrase(&["their", "speed", "becomes"]))
                && ts.next_number(false) == Some(1)
            {
                return Ok(vec![mutate_player(
                    target_players,
                    PlayerMutation::StartSpeedIfNone,
                    Duration::Instant,
                )]);
            }
            ts.restore(cp);
        }
        if ts.eat_phrase(&["for", "each"]) {
            // `For each mana from <flt> spent to cast (~ | this spell), <body>` (`Cataclysmic Prospecting`)
            if ts.eat_phrase(&["mana", "from"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["spent", "to", "cast"])
                && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
            {
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::EachUnitOfValue(ValueExpr::ManaSpentFromFilter(Box::new(
                        flt,
                    ))),
                    body,
                }]);
            }
            ts.restore(cp);
        }
        if ts.eat_phrase(&["for", "each"]) {
            // `For each flip you (win|won|lose|lost), <body>`
            if ts.eat_phrase(&["flip", "you"]) {
                let won_opt = if ts.eat_any_word(&["win", "won"]) {
                    Some(true)
                } else if ts.eat_any_word(&["lose", "lost"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(won) = won_opt
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::CoinFlipOutcome { won },
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each result of <N>, <body>`
                if ts.eat_phrase(&["result", "of"])
                    && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::DieResultValue(n),
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each (even|odd) result, <body>`
                let odd_opt = if ts.eat_phrase(&["odd", "result"]) {
                    Some(true)
                } else if ts.eat_phrase(&["even", "result"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(odd) = odd_opt
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::DieResultParity { odd },
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each different result, <body>`
                if ts.eat_phrase(&["different", "result"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::DistinctDieResult,
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each color pair, <body>`
                if ts.eat_phrase(&["color", "pair"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::ColorPair,
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each player/opponent being attacked, <body>`
                let opponents_only_opt = if ts.eat_phrase(&["opponent", "being", "attacked"]) {
                    Some(true)
                } else if ts.eat_phrase(&["player", "being", "attacked"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(opponents_only) = opponents_only_opt
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::PlayerBeingAttacked { opponents_only },
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each colored mana symbol in <subj>'s mana cost, <body>`
                if ts.eat_phrase(&["colored", "mana", "symbol", "in"]) {
                    let subj_opt = if ts.eat_word("its") {
                        Some(SubjectRef::Anaphora(AnaphoraRef::It))
                    } else if ts.eat_tilde() && ts.eat_word("'s") {
                        Some(SubjectRef::SelfObject)
                    } else if ts.eat_phrase(&["that", "spell's"]) {
                        Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell))
                    } else if ts.eat_phrase(&["that", "card's"]) {
                        Some(SubjectRef::Anaphora(AnaphoraRef::ThatCard))
                    } else if ts.eat_phrase(&["that", "creature's"]) {
                        Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
                    } else if ts.eat_phrase(&["that", "permanent's"]) {
                        Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent))
                    } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                        && ts.eat_word("'s")
                    {
                        Some(s)
                    } else {
                        None
                    };
                    if let Some(subj) = subj_opt
                        && ts.eat_phrase(&["mana", "cost"])
                        && ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_sentence_top)
                        && !body.is_empty()
                    {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::ColoredManaSymbolIn(Box::new(subj)),
                            body,
                        }]);
                    }
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each card [you/they] (manifested this way | put on top/bottom of <lib> | put into <zone> [this way]), <body>`
                if ts.eat_word("card") {
                    let player = if ts.eat_word("you") {
                        Some(PlayerRef::You)
                    } else if ts.eat_word("they") {
                        Some(PlayerRef::ThatPlayer)
                    } else {
                        None
                    };
                    let moved_opt = if ts.eat_phrase(&["manifested", "this", "way"]) {
                        Some((
                            crate::v2::ir::ZoneRef {
                                owner: crate::v2::ir::ZoneOwner::Any,
                                zone: ZoneKind::Battlefield,
                            },
                            None,
                            true,
                        ))
                    } else if ts.eat_word("put") {
                        if ts.eat_phrase(&["on", "top", "of"])
                            && let Ok(zr) = try_parse(ts, parse_zone_ref)
                        {
                            let _ = ts.eat_phrase(&["this", "way"]);
                            Some((zr, Some(crate::v2::ir::LibraryPosition::Top), false))
                        } else if ts.eat_phrase(&["on", "the", "bottom", "of"])
                            && let Ok(zr) = try_parse(ts, parse_zone_ref)
                        {
                            let _ = ts.eat_phrase(&["this", "way"]);
                            Some((zr, Some(crate::v2::ir::LibraryPosition::Bottom), false))
                        } else if ts.eat_phrase(&["onto", "the", "battlefield"]) {
                            let _ = ts.eat_phrase(&["this", "way"]);
                            Some((
                                crate::v2::ir::ZoneRef {
                                    owner: crate::v2::ir::ZoneOwner::Any,
                                    zone: ZoneKind::Battlefield,
                                },
                                None,
                                false,
                            ))
                        } else if ts.eat_phrase(&["into", "exile"]) {
                            let _ = ts.eat_phrase(&["this", "way"]);
                            Some((
                                crate::v2::ir::ZoneRef {
                                    owner: crate::v2::ir::ZoneOwner::Any,
                                    zone: ZoneKind::Exile,
                                },
                                None,
                                false,
                            ))
                        } else if ts.eat_word("into")
                            && let Ok(zr) = try_parse(ts, parse_zone_ref)
                        {
                            let _ = ts.eat_phrase(&["this", "way"]);
                            Some((zr, None, false))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some((zone, library_pos, manifested)) = moved_opt
                        && ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_sentence_top)
                        && !body.is_empty()
                    {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::CardMovedToZoneThisWay {
                                player,
                                zone,
                                library_pos,
                                manifested,
                            },
                            body,
                        }]);
                    }
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each vote <subj> received, <body>`
                if ts.eat_word("vote")
                    && let Ok(s) = try_parse(ts, parse_subject_ref)
                    && ts.eat_word("received")
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::VoteReceived(Box::new(s)),
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each <label> vote, <body>`
                let mut label_words = Vec::new();
                while label_words.len() < 3 {
                    let Some(w) = ts.peek_word() else {
                        break;
                    };
                    if w.eq_ignore_ascii_case("vote") {
                        break;
                    }
                    ts.next_word();
                    label_words.push(w.to_string());
                }
                if !label_words.is_empty()
                    && ts.eat_word("vote")
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::VoteFor(label_words.join(" ")),
                        body,
                    }]);
                }
            }
            ts.restore(cp);
            if ts.eat_phrase(&["for", "each"]) {
                // `For each <flt> (attacking|blocking) <subj>, <body>`
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    let atk_pred = if ts.eat_word("attacking")
                        && let Ok(tgt) = try_parse(ts, parse_subject_ref)
                    {
                        Some(crate::v2::ir::FilterPredicate::AttackingTarget(Box::new(
                            tgt,
                        )))
                    } else if ts.eat_word("blocking")
                        && let Ok(tgt) = try_parse(ts, parse_subject_ref)
                    {
                        Some(crate::v2::ir::FilterPredicate::BlockingTarget(Box::new(
                            tgt,
                        )))
                    } else {
                        None
                    };
                    if let Some(pred) = atk_pred
                        && ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_sentence_top)
                        && !body.is_empty()
                    {
                        flt.predicates.push(pred);
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::Object(Box::new(flt)),
                            body,
                        }]);
                    }
                }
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
                    let over = if kind == PriorActionKind::ExiledThisWay
                        && effects_reference_exiler_of_it(&body)
                    {
                        ForEachDomain::Object(Box::new(ObjectFilter {
                            any_card: true,
                            predicates: vec![
                                crate::v2::ir::FilterPredicate::AffectedByPriorAction(kind),
                            ],
                            ..Default::default()
                        }))
                    } else {
                        ForEachDomain::Count(ValueExpr::PriorActionCount(kind))
                    };
                    return Ok(vec![Effect::ForEach { over, body }]);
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
                    if let Ok((prior_effects, _)) = parse_player_verb_frame(&mut prior_ts, p)
                        && prior_ts.is_eof()
                    {
                        ts.commit_substream_eof(comma_idx + 1, &prior_ts);
                        if let Ok(body) = try_parse(ts, parse_sentence_top) {
                            let over = match prior_effects.as_slice() {
                                [
                                    Effect::ZoneOp {
                                        op:
                                            crate::v2::ir::ZoneOpKind::Discard { .. }
                                            | crate::v2::ir::ZoneOpKind::Sacrifice
                                            | crate::v2::ir::ZoneOpKind::Exile { .. }
                                            | crate::v2::ir::ZoneOpKind::Move,
                                        subject: SubjectRef::Group(filter),
                                        ..
                                    },
                                ] if !filter.all_types.is_empty()
                                    || !filter.any_types.is_empty()
                                    || !filter.forbidden_types.is_empty()
                                    || !filter.required_supertypes.is_empty()
                                    || !filter.forbidden_supertypes.is_empty()
                                    || !filter.subtypes.is_empty()
                                    || !filter.forbidden_subtypes.is_empty()
                                    || !filter.any_colors.is_empty()
                                    || !filter.forbidden_colors.is_empty()
                                    || filter.color_arity.is_some()
                                    || !filter.required_keywords.is_empty()
                                    || !filter.forbidden_keywords.is_empty()
                                    || !filter.stat_bounds.is_empty()
                                    || !filter.flags.is_empty()
                                    || !filter.predicates.is_empty()
                                    || filter.tapped.is_some()
                                    || filter.token.is_some()
                                    || filter.combat.is_some() =>
                                {
                                    ForEachDomain::EachPlayerWhoDidntMoveMatching {
                                        player: p,
                                        filter: filter.clone(),
                                    }
                                }
                                _ => ForEachDomain::EachPlayerWhoCant(p),
                            };
                            return Ok(vec![Effect::ForEach { over, body }]);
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
                // `For each <kind> counter put on <flt> this turn, <body>`
                if let Ok(kind) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_phrase(&["put", "on"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["this", "turn"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::CounterPutThisTurn {
                            kind,
                            filter: Box::new(flt),
                        },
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
        let ordinal_actor = if ts.eat_phrase(&["the", "first", "player"]) {
            Some(PlayerRef::FirstPlayer)
        } else if ts.eat_phrase(&["the", "second", "player"]) {
            Some(PlayerRef::SecondPlayer)
        } else {
            None
        };
        if let Some(actor) = ordinal_actor {
            let optional = ts.eat_word("may");
            if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
                let mut effs = if optional {
                    vec![Effect::Optional { actor, body }]
                } else {
                    body
                };
                // Allow chained `, <clause>` / `and <clause>` for ordinal-player clauses.
                let mcp = ts.checkpoint();
                if (ts.eat_comma() || ts.eat_word("and")) && !ts.is_eof() {
                    let _ = ts.eat_word("then") || ts.eat_word("and");
                    if let Ok(more) = try_parse(ts, parse_sentence_top) {
                        effs.extend(more);
                    } else if let Ok((more_v, ())) =
                        try_parse(ts, |s| parse_player_verb_frame(s, actor))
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
            && let Some(action) = if ts.eat_word("type") {
                Some(PlayerActionKind::SpendManaAsAnyType)
            } else if ts.eat_word("color") {
                Some(PlayerActionKind::SpendManaAsAnyColor)
            } else {
                None
            }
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
                action,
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
        if ts.eat_phrase(&["until", "a", "player", "planeswalks"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::ScopedDuration {
                duration: Duration::UntilAPlayerPlaneswalks,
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
                    trigger_time_cond: None,
                }),
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 15. Post-counter riders (`Delay`, `Desertion`, `Thranduil's Decree`, `Tishana's Tidebinder`, `Trickbind`)
    {
        let cp = ts.checkpoint();
        // `If an ability of <flt> is countered this way, <body>` (`Tishana's Tidebinder`)
        if ts.eat_phrase(&["if", "an", "ability", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["is", "countered", "this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::IfPrevious {
                succeeded: true,
                body: vec![Effect::BranchCondition {
                    condition: ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSource)),
                        filter: Box::new(flt),
                    },
                    then_body: body,
                    else_body: Vec::new(),
                }],
            }]);
        }
        ts.restore(cp);
        // `If a/an <flt>'s ability is countered this way, <body>` (`Trickbind`)
        if ts.eat_word("if")
            && ts.eat_any_word(&["a", "an"])
            && let Some(flt) = try_parse_possessive_filter_before_ability(ts)
            && ts.eat_phrase(&["is", "countered", "this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![Effect::IfPrevious {
                succeeded: true,
                body: vec![Effect::BranchCondition {
                    condition: ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSource)),
                        filter: Box::new(flt),
                    },
                    then_body: body,
                    else_body: Vec::new(),
                }],
            }]);
        }
        ts.restore(cp);
        // `If (the|that) spell is countered this way, <replacement_or_body>` (`Delay`, etc.)
        if ts.eat_any_phrase(&[
            &["if", "that", "spell", "is", "countered", "this", "way"],
            &["if", "the", "spell", "is", "countered", "this", "way"],
        ]) && ts.eat_comma()
        {
            let body_cp = ts.checkpoint();
            if let Some(body) = try_parse_countered_replacement_body(ts) {
                return Ok(vec![Effect::IfPrevious {
                    succeeded: true,
                    body,
                }]);
            }
            ts.restore(body_cp);
            if let Ok(body) = try_parse(ts, parse_sentence_top) {
                return Ok(vec![Effect::IfPrevious {
                    succeeded: true,
                    body,
                }]);
            }
        }
        ts.restore(cp);
        // `If a/an <flt> spell is countered this way, <replacement_or_body>` (`Desertion`, `Thranduil's Decree`)
        if ts.eat_word("if")
            && ts.eat_any_word(&["a", "an"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["is", "countered", "this", "way"])
            && ts.eat_comma()
        {
            let body_cp = ts.checkpoint();
            let then_body = try_parse_countered_replacement_body(ts).or_else(|| {
                ts.restore(body_cp);
                try_parse(ts, parse_sentence_top).ok()
            });
            if let Some(then_body) = then_body {
                return Ok(vec![Effect::IfPrevious {
                    succeeded: true,
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::SubjectMatches {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                            filter: Box::new(flt),
                        },
                        then_body,
                        else_body: Vec::new(),
                    }],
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
                && {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    true
                }
                && ts.eat_comma()
                && ts.eat_any_phrase(&[&["exile", "it", "instead"], &["exile", "them", "instead"]])
                && ts.is_eof()
            {
                return Ok(vec![apply_replacement(
                    Replacement::Rule(ReplacementRuleKind::CastSpellGraveyardExileInstead),
                    Duration::UntilEndOfTurn,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 20. `You may then <verb>`
    {
        let cp = ts.checkpoint();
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

    // 25. `If it wasn't sacrificed, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "it", "wasn't"])
            && ts.eat_word("sacrificed")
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

    // 26b. CR 407.1 ante deck-construction rule on spells (`Remove ~ from your deck before playing if you're not playing for ante`)
    {
        let cp = ts.checkpoint();
        if crate::v2::static_ability::is_remove_unless_ante_clause(ts) {
            return Ok(vec![apply_continuous(
                StaticAbility::GlobalFlag(StaticFlagKind::RemoveFromDeckUnlessPlayingForAnte),
                Duration::Permanent,
            )]);
        }
        ts.restore(cp);
    }

    // 26c. CR 407 ownership permanence note (`This change in ownership is permanent`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["this", "change", "in", "ownership", "is", "permanent"]) {
            return Ok(vec![Effect::RestrictionNote(
                crate::v2::ir::EffectRestrictionNote::OwnershipChangePermanent,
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
                    trigger_time_cond: None,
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

    // 28. Compound possessive player actor, `Overblaze`, `Transmute Artifact`, `Rhystic Scrying`,
    //     `Stronghold Gambit` owner loop, `Hive Mind`, and `Scheming Symmetry`
    {
        let cp = ts.checkpoint();
        // `If it's greater, you may pay <mana_cost>, where X is the difference` (`Transmute Artifact`)
        if ts.eat_phrase(&["if", "it's", "greater"])
            && ts.eat_comma()
            && ts.eat_phrase(&["you", "may", "pay"])
            && let Some(mc) = ts.eat_mana_cost()
            && ts.eat_comma()
            && ts.eat_phrase(&["where", "x", "is", "the", "difference"])
            && ts.is_eof()
        {
            let card_mv = ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCard)),
                stat: crate::ast::StatKind::ManaValue,
            };
            let sac_mv = ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::SacrificedObject)),
                stat: crate::ast::StatKind::ManaValue,
            };
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::Compare {
                    lhs: Box::new(card_mv.clone()),
                    op: crate::ast::CompareOp::Gt,
                    rhs: Box::new(sac_mv.clone()),
                },
                then_body: vec![Effect::BindVariable {
                    var: crate::v2::ir::VarName::X,
                    expr: ValueExpr::Sub(Box::new(card_mv), Box::new(sac_mv)),
                    body: vec![Effect::Optional {
                        actor: PlayerRef::You,
                        body: vec![mutate_player(
                            PlayerRef::You,
                            PlayerMutation::PayCost(crate::v2::ir::Cost::Mana(mc)),
                            Duration::Instant,
                        )],
                    }],
                }],
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
        // `if any player pays <cost>, <body>` (`Rhystic Scrying`)
        if ts.eat_phrase(&["if", "any", "player", "pays"])
            && let Ok(cost) = try_parse(ts, crate::v2::cost::parse_cost_atom)
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
        {
            return Ok(vec![
                Effect::Optional {
                    actor: PlayerRef::AnyPlayer,
                    body: vec![mutate_player(
                        PlayerRef::AnyPlayer,
                        PlayerMutation::PayCost(cost),
                        Duration::Instant,
                    )],
                },
                Effect::IfPrevious {
                    succeeded: true,
                    body,
                },
            ]);
        }
        ts.restore(cp);
        // `Each time <target_subj> would deal damage [to a permanent or player] [this turn],
        //  it deals double that damage [to that permanent or player] instead` (`Overblaze`)
        if ts.eat_phrase(&["each", "time"])
            && let Ok(target_subj @ SubjectRef::TargetObject { .. }) =
                try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["would", "deal", "damage"])
        {
            let _ = ts.eat_any_phrase(&[
                &["to", "a", "permanent", "or", "player"],
                &["to", "any", "target"],
            ]);
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_comma()
                && ts.eat_phrase(&["it", "deals"])
                && ts.eat_any_word(&["double", "twice"])
                && ts.eat_phrase(&["that", "damage"])
            {
                let _ = ts.eat_phrase(&["to", "that", "permanent", "or", "player"]);
                if ts.eat_word("instead") && ts.is_eof() {
                    let mut src_flt = match &target_subj {
                        SubjectRef::TargetObject { filter, .. } => filter.as_ref().clone(),
                        _ => ObjectFilter {
                            any_permanent: true,
                            ..Default::default()
                        },
                    };
                    src_flt
                        .predicates
                        .push(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ChosenThisWay,
                        ));
                    return Ok(vec![
                        super::prompt_choice(
                            PlayerRef::You,
                            crate::v2::ir::ChoiceKind::ChooseObject(target_subj),
                        ),
                        apply_replacement(
                            Replacement::ModifyDamage {
                                source: Some(src_flt),
                                target: None,
                                add: 0,
                                factor: 2,
                            },
                            Duration::UntilEndOfTurn,
                        ),
                    ]);
                }
            }
        }
        ts.restore(cp);
        // `The owner of each <flt> puts (it|that card) onto the battlefield` (`Stronghold Gambit`)
        if ts.eat_phrase(&["the", "owner", "of", "each"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let mut scope_flt = flt.clone();
            scope_flt.predicates.retain(|p| {
                !matches!(
                    p,
                    crate::v2::ir::FilterPredicate::LeastStat { .. }
                        | crate::v2::ir::FilterPredicate::GreatestStat { .. }
                )
            });
            for p in &mut flt.predicates {
                if let crate::v2::ir::FilterPredicate::LeastStat { scope, .. }
                | crate::v2::ir::FilterPredicate::GreatestStat { scope, .. } = p
                    && scope.is_empty()
                {
                    **scope = scope_flt.clone();
                }
            }
            if ts.eat_any_phrase(&[
                &["puts", "it", "onto", "the", "battlefield"],
                &["puts", "that", "card", "onto", "the", "battlefield"],
            ]) && ts.is_eof()
            {
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::Object(Box::new(flt)),
                    body: vec![super::move_zone_op(
                        PlayerRef::ItsOwner,
                        SubjectRef::Anaphora(AnaphoraRef::ThatCard),
                        Vec::new(),
                        super::simple_zone_dest(
                            crate::v2::ir::ZoneKind::Battlefield,
                            crate::v2::ir::ZoneOwner::ItsOwner,
                        ),
                        crate::v2::ir::EntryModifiers::default(),
                        None,
                    )],
                }]);
            }
        }
        ts.restore(cp);
        // `Each of those players [may] choose new targets for their copy` / `<verb>` (`Hive Mind`)
        if ts.eat_phrase(&["each", "of", "those", "players"]) {
            let optional = ts.eat_word("may");
            let body_opt = if ts.eat_phrase(&["choose", "new", "targets", "for", "their", "copy"]) {
                Some(vec![mutate_player(
                    PlayerRef::ThatPlayer,
                    PlayerMutation::Retarget {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::TheCopy)),
                        new_target: None,
                    },
                    Duration::Instant,
                )])
            } else {
                try_parse(ts, |s| {
                    super::parse_clause_seq(s, Some(PlayerRef::ThatPlayer))
                })
                .ok()
            };
            if let Some(body) = body_opt
                && ts.is_eof()
            {
                let inner = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThatPlayer,
                        body,
                    }]
                } else {
                    body
                };
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::PlayersMatching(Box::new(SubjectRef::Anaphora(
                        AnaphoraRef::Them,
                    ))),
                    body: inner,
                }]);
            }
        }
        ts.restore(cp);
        // `Each of them [may] <clause_seq>` (`Scheming Symmetry`)
        if ts.eat_phrase(&["each", "of", "them"]) {
            let optional = ts.eat_word("may");
            if let Ok(body) = try_parse(ts, |s| {
                super::parse_clause_seq(s, Some(PlayerRef::ThatPlayer))
            }) && ts.is_eof()
            {
                let inner = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThatPlayer,
                        body,
                    }]
                } else {
                    body
                };
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::PlayersMatching(Box::new(SubjectRef::Anaphora(
                        AnaphoraRef::Them,
                    ))),
                    body: inner,
                }]);
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["that", "permanent's", "controller", "or", "that", "player"])
            && let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            && ts.is_eof()
        {
            return Ok(body);
        }
        ts.restore(cp);
        // `Each of those tokens fights a different one of <subj>`
        if ts.eat_phrase(&["each", "of", "those", "tokens"])
            && ts.eat_any_word(&["fights", "fight"])
            && ts.eat_phrase(&["a", "different", "one", "of"])
            && let Ok(targets) = try_parse(ts, parse_subject_ref)
            && ts.is_eof()
        {
            return Ok(vec![Effect::FightDifferentTargets {
                fighters: SubjectRef::Anaphora(AnaphoraRef::TheCopies),
                targets,
            }]);
        }
        ts.restore(cp);
    }

    Err(ts.err("not an extended leading sentence"))
}

fn try_parse_possessive_filter_before_ability(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    use crate::v2::lexer::Token;
    let cp = ts.checkpoint();
    let start_idx = ts.pos;
    for offset in 0..8 {
        let tok = ts.tokens.get(start_idx + offset)?;
        if let TokenKind::Word(w) = tok.kind
            && let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("\u{2019}s"))
            && !stem.is_empty()
            && ts.tokens.get(start_idx + offset + 1).is_some_and(
                |nt| matches!(nt.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("ability")),
            )
        {
            let mut synthetic: Vec<Token<'_>> = ts.tokens[start_idx..=start_idx + offset].to_vec();
            if let Some(last) = synthetic.last_mut() {
                last.kind = TokenKind::Word(stem);
            }
            let mut sub_ts = TokenStream::new(ts.source, &synthetic, ts.vocab, ts.stage);
            if let Ok(flt) = parse_object_filter(&mut sub_ts)
                && sub_ts.is_eof()
            {
                for _ in 0..=offset + 1 {
                    ts.next_tok();
                }
                return Some(flt);
            }
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_countered_replacement_body(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    // `exile (it|that card) [with <N> <kind> counter(s) on it] instead [of [putting it] into ... graveyard]`
    if ts.eat_word("exile")
        && let Some(subj) = if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_phrase(&["that", "card"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCard))
        } else {
            None
        }
    {
        let mut counters = None;
        if ts.eat_word("with") {
            let cnt_cp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
            {
                let _ = ts.eat_phrase(&["on", "it"]);
                counters = Some((kind, ValueExpr::Const(n)));
            } else {
                ts.restore(cnt_cp);
            }
        }
        if ts.eat_word("instead") {
            eat_instead_of_owner_graveyard(ts);
            let extra = if ts.eat_comma() && ts.eat_word("then") {
                try_parse(ts, parse_sentence_top).ok()
            } else {
                None
            };
            if ts.is_eof() {
                let mut body = vec![Effect::ReplacePrevious(vec![super::exile_zone_op(
                    PlayerRef::You,
                    subj,
                    Vec::new(),
                    false,
                    counters,
                    None,
                )])];
                if let Some(more) = extra {
                    body.extend(more);
                }
                return Some(body);
            }
        }
    }
    ts.restore(cp);
    // `put (it|that card) <zone_dest> instead [of [putting it] into ... graveyard]`
    if ts.eat_word("put")
        && let Some(subj) = if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_phrase(&["that", "card"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCard))
        } else {
            None
        }
        && let Ok((dest, mods)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        && ts.eat_word("instead")
    {
        eat_instead_of_owner_graveyard(ts);
        let extra = if ts.eat_comma() && ts.eat_word("then") {
            try_parse(ts, parse_sentence_top).ok()
        } else {
            None
        };
        if ts.is_eof() {
            let mut body = vec![Effect::ReplacePrevious(vec![super::move_zone_op(
                PlayerRef::You,
                subj,
                Vec::new(),
                dest,
                mods,
                None,
            )])];
            if let Some(more) = extra {
                body.extend(more);
            }
            return Some(body);
        }
    }
    ts.restore(cp);
    None
}

fn eat_instead_of_owner_graveyard(ts: &mut TokenStream<'_>) {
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
}

/// Inline `If ... would ...` replacement combinator for effect sentences.
/// Strictly delegates to `crate::v2::replacement::parse_replacement` and bridges
/// inline temporary replacements (`Gather Specimens`, `Plagiarize`) fail-closed.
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
    // `If <flt> would enter [the battlefield] [under an opponent's control] [this turn],
    //  it enters under your control instead` (`Gather Specimens`)
    if ts.eat_word("if")
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["would", "enter"])
    {
        let _ = ts.eat_phrase(&["the", "battlefield"]);
        if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
            flt.controller = Some(crate::ast::ControllerRelation::Opponent);
        } else if ts.eat_phrase(&["under", "your", "control"]) {
            flt.controller = Some(crate::ast::ControllerRelation::You);
        }
        let _ = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_comma()
            && ts.eat_phrase(&["it", "enters", "under", "your", "control", "instead"])
            && ts.is_eof()
        {
            return Some(vec![apply_replacement(
                Replacement::EventInstead {
                    event: TriggerEvent::ZoneChange {
                        from: None,
                        exclude_from: None,
                        to: Some(crate::v2::ir::ZoneKind::Battlefield),
                        subject: SubjectRef::Group(Box::new(flt)),
                        by_controller_spell_or_ability: false,
                        entered_tapped: None,
                    },
                    instead: vec![mutate_obj(
                        SubjectRef::Anaphora(AnaphoraRef::It),
                        ObjectMutation::GainControl {
                            controller: PlayerRef::You,
                        },
                        Duration::Permanent,
                    )],
                },
                Duration::UntilEndOfTurn,
            )]);
        }
    }
    ts.restore(cp);
    // `If <player> would draw a card, instead <player2> skips that draw [and <body>]` (`Plagiarize`)
    if ts.eat_word("if")
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["would", "draw", "a", "card"])
        && ts.eat_comma()
        && ts.eat_word("instead")
    {
        let skip_cp = ts.checkpoint();
        if let Ok(skip_p) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["skips", "that", "draw"])
        {
            let mut instead = vec![apply_replacement(
                Replacement::PlayerRule {
                    player: skip_p,
                    rule: crate::v2::ir::PlayerReplacementKind::SkipDraw,
                },
                Duration::Instant,
            )];
            let tail_ok = if ts.eat_word("and") {
                if let Ok(more) = try_parse(ts, parse_sentence_top) {
                    instead.extend(more);
                    ts.is_eof()
                } else {
                    false
                }
            } else {
                ts.is_eof()
            };
            if tail_ok {
                return Some(vec![apply_replacement(
                    Replacement::EventInstead {
                        event: TriggerEvent::PlayerAction {
                            player,
                            action: crate::v2::ir::PlayerTriggerKind::CardDrawn,
                        },
                        instead,
                    },
                    Duration::UntilEndOfTurn,
                )]);
            }
        }
        ts.restore(skip_cp);
        if let Ok(instead) = try_parse(ts, parse_sentence_top)
            && ts.is_eof()
        {
            return Some(vec![apply_replacement(
                Replacement::EventInstead {
                    event: TriggerEvent::PlayerAction {
                        player,
                        action: crate::v2::ir::PlayerTriggerKind::CardDrawn,
                    },
                    instead,
                },
                Duration::UntilEndOfTurn,
            )]);
        }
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
    // In `<prefix>, then <suffix> for each <scale>` (e.g. Recall: "Discard X cards, then return
    // a card from your graveyard to your hand for each card discarded this way."), the trailing
    // `for each` scales ONLY the post-`then` action; wrapping the prefix inside the loop would
    // evaluate `this way` before the prefix has executed (0 iterations -> silent no-op).
    let mut last_then_split: Option<(usize, usize)> = None;
    for i in 0..body_slice.len() {
        if matches!(body_slice[i].kind, TokenKind::Comma) {
            if i + 1 < body_slice.len()
                && matches!(body_slice[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("then"))
            {
                last_then_split = Some((i, i + 2));
            } else if i + 2 < body_slice.len()
                && matches!(body_slice[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("and"))
                && matches!(body_slice[i + 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("then"))
            {
                last_then_split = Some((i, i + 3));
            }
        }
    }
    if let Some((prefix_end, suffix_start)) = last_then_split
        && prefix_end > 0
        && suffix_start < body_slice.len()
    {
        let mut prefix_ts = ts.sub_stream(&body_slice[..prefix_end], ParseStage::Effect);
        if let Ok((mut prefix_effs, actor)) =
            super::parse_clause_seq_with_actor(&mut prefix_ts, None)
            && prefix_ts.is_eof()
        {
            let mut suffix_ts = ts.sub_stream(&body_slice[suffix_start..], ParseStage::Effect);
            if let Ok(suffix_effs) = super::parse_clause_seq(&mut suffix_ts, actor)
                && suffix_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &fe_ts);
                prefix_effs.push(Effect::ForEach {
                    over: ForEachDomain::Count(scale),
                    body: suffix_effs,
                });
                return Some(prefix_effs);
            }
        }
    }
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

    // 0. `<player> starting with <start_player> [may] <verb>` (`Mana-Charged Dragon` / Join forces)
    if ts.eat_phrase(&["starting", "with"])
        && let Ok(start_player) = try_parse(ts, parse_player_ref)
    {
        let optional = ts.eat_word("may");
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
            let inner = if optional {
                vec![Effect::Optional {
                    actor: player,
                    body,
                }]
            } else {
                body
            };
            return Ok((
                vec![Effect::StartingWith {
                    player: start_player,
                    body: inner,
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // 0b. `<player> who (has|have) (more than|fewer than|at least|exactly) <N> cards in [their] hand <verb>`
    // (`Your Nightmares Are Delicious`: `each opponent who has more than five cards in hand discards cards equal to the difference`)
    {
        if ts.eat_any_phrase(&[&["who", "has"], &["who", "have"]]) {
            let op = if ts.eat_phrase(&["more", "than"]) {
                Some(crate::ast::CompareOp::Gt)
            } else if ts.eat_phrase(&["fewer", "than"]) {
                Some(crate::ast::CompareOp::Lt)
            } else if ts.eat_phrase(&["at", "least"]) {
                Some(crate::ast::CompareOp::Ge)
            } else if ts.eat_word("exactly") {
                Some(crate::ast::CompareOp::Eq)
            } else {
                None
            };
            if let Some(op) = op
                && let Some(n) = ts.next_number(false)
                && ts.eat_any_phrase(&[
                    &["cards", "in", "their", "hand"],
                    &["card", "in", "their", "hand"],
                    &["cards", "in", "hand"],
                    &["card", "in", "hand"],
                ])
                && let Ok((body, ())) =
                    try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            {
                let cond = crate::v2::ir::ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::PlayerStat {
                        player: PlayerRef::ThatPlayer,
                        stat: crate::ast::PlayerStatKind::CardsInHand,
                    }),
                    op,
                    rhs: Box::new(ValueExpr::Const(n)),
                };
                let branch = Effect::BranchCondition {
                    condition: cond,
                    then_body: body,
                    else_body: Vec::new(),
                };
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::Player(player),
                        body: vec![branch],
                    }],
                    Some(player),
                ));
            }
        }
        ts.restore(cp);
    }

    // 0b2. `<player> except <excluded_player> <verb>` (`Glimmervoid Basin`: `Each player except that creature's controller creates a token...`)
    {
        if matches!(
            player,
            PlayerRef::EachPlayer | PlayerRef::EachOpponent | PlayerRef::EachOtherPlayer
        ) && ts.eat_word("except")
            && let Ok(excluded) = try_parse(ts, parse_player_ref)
            && let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::EachPlayerExcept {
                        base: player,
                        excluded,
                    },
                    body,
                }],
                Some(player),
            ));
        }
        ts.restore(cp);
    }

    // 0b3. `<player> who chose (a|the) (first|second|third) <flt> <verb>` (`Human—Time Lord Meta-Crisis`)
    {
        if ts.eat_phrase(&["who", "chose"]) {
            let ordinal = if ts.eat_any_phrase(&[&["a", "second"], &["the", "second"]]) {
                Some(2u8)
            } else if ts.eat_any_phrase(&[&["a", "first"], &["the", "first"]]) {
                Some(1u8)
            } else if ts.eat_any_phrase(&[&["a", "third"], &["the", "third"]]) {
                Some(3u8)
            } else {
                None
            };
            if let Some(ordinal) = ordinal
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && let Ok((body, ())) =
                    try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            {
                let cond = crate::v2::ir::ConditionExpr::PlayerChoseOrdinalObject {
                    player: PlayerRef::ThatPlayer,
                    ordinal,
                    filter: Box::new(flt),
                };
                let branch = Effect::BranchCondition {
                    condition: cond,
                    then_body: body,
                    else_body: Vec::new(),
                };
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::Player(player),
                        body: vec![branch],
                    }],
                    Some(player),
                ));
            }
        }
        ts.restore(cp);
    }

    // 0b4. `<player> who last chose <opt1> choose(s) <opt2>, and vice versa` (`Two Streams Facility`)
    {
        if ts.eat_phrase(&["who", "last", "chose"])
            && let Some(first) = crate::v2::filter::parse_named_choice_option_words(ts)
            && ts.eat_any_word(&["chooses", "choose"])
            && let Some(second) = crate::v2::filter::parse_named_choice_option_words(ts)
            && ts.eat_comma()
            && ts.eat_phrase(&["and", "vice", "versa"])
        {
            return Ok((
                vec![mutate_player(
                    player,
                    PlayerMutation::SwapNamedChoice { first, second },
                    Duration::Instant,
                )],
                Some(player),
            ));
        }
        ts.restore(cp);
    }

    // 1. `<player> who does/do (<verb> | can't ...)` (`The Second Doctor`, etc.)
    if ts.eat_phrase(&["who", "does"]) || ts.eat_phrase(&["who", "do"]) {
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::EachPlayerWhoDoes(player),
                    body,
                }],
                Some(player),
            ));
        }
        if ts.eat_word("can't")
            && let Ok(body) = try_parse(ts, |s| {
                super::subject_combat::parse_subject_cant(
                    s,
                    SubjectRef::Player(PlayerRef::ThatPlayer),
                )
            })
        {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::EachPlayerWhoDoes(player),
                    body,
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // 2. `<player> who (sacrificed | discarded | drew) (a card | one or more cards | a permanent | one or more permanents) this way [may] <verb>`
    if ts.eat_any_phrase(&[
        &["who", "sacrificed"],
        &["who", "discarded"],
        &["who", "drew"],
    ]) && ts.eat_any_phrase(&[
        &["a", "card"],
        &["one", "or", "more", "cards"],
        &["a", "permanent"],
        &["one", "or", "more", "permanents"],
    ]) && ts.eat_phrase(&["this", "way"])
    {
        let is_may = ts.eat_word("may");
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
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
    ts.restore(cp);

    // 3. `<player> who was dealt combat damage by <flt> this turn (<verb> | can't ...)`
    if ts.eat_phrase(&["who", "was", "dealt", "combat", "damage", "by"])
        && let Ok(src_flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["this", "turn"])
    {
        let body_opt = if let Ok((b, ())) =
            try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
            Some(b)
        } else if ts.eat_word("can't") {
            try_parse(ts, |s| {
                super::subject_combat::parse_subject_cant(
                    s,
                    SubjectRef::Player(PlayerRef::ThatPlayer),
                )
            })
            .ok()
        } else {
            None
        };
        if let Some(body) = body_opt {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::PlayersMatching(Box::new(
                        SubjectRef::PlayersDealtCombatDamageBy {
                            player,
                            source: Box::new(src_flt),
                            this_game: false,
                        },
                    )),
                    body,
                }],
                Some(player),
            ));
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

    // 6. `<player> who discarded <flt> <player_verb_frame>` (e.g. `Creeping Dread`)
    if ts.eat_phrase(&["who", "discarded"])
        && let Ok(mut cond_flt) = try_parse(ts, parse_object_filter)
        && !cond_flt
            .predicates
            .iter()
            .any(|p| matches!(p, crate::v2::ir::FilterPredicate::GreatestStat { .. }))
        && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
    {
        cond_flt.owner = Some(crate::ast::ControllerRelation::ThatPlayer);
        return Ok((
            vec![Effect::ForEach {
                over: ForEachDomain::Player(player),
                body: vec![Effect::BranchCondition {
                    condition: ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::DiscardedThisWay,
                        filter: Box::new(cond_flt),
                    },
                    then_body: body,
                    else_body: Vec::new(),
                }],
            }],
            Some(player),
        ));
    }
    ts.restore(cp);

    // 8. `<player> who cast <spell_flt> this turn [with the same name as <subj>] <player_verb_frame>` (`Grim Reminder`)
    if ts.eat_phrase(&["who", "cast"])
        && let Ok(mut spell_flt) = try_parse(ts, parse_object_filter)
        && spell_flt.any_spell
        && ts.eat_phrase(&["this", "turn"])
    {
        let mut valid = true;
        if ts.eat_phrase(&["with", "the", "same", "name", "as"]) {
            if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                spell_flt
                    .predicates
                    .push(crate::v2::ir::FilterPredicate::SharesPropertyWith {
                        property: crate::v2::ir::SharedProperty::Name,
                        reference: Box::new(ref_subj),
                        negated: false,
                    });
            } else {
                valid = false;
            }
        }
        if valid
            && let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(player),
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::PlayerTurnEvent {
                            player: PlayerRef::ThatPlayer,
                            event: crate::v2::ir::TurnEventKind::SpellCast,
                            filter: Some(Box::new(spell_flt)),
                            min_count: 1,
                        },
                        then_body: body,
                        else_body: Vec::new(),
                    }],
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // 9. `<player> who owns <prior-action flt> <player_verb_frame>` (`Kefka, Dancing Mad`)
    if ts.eat_phrase(&["who", "owns"])
        && let Ok(mut owned_flt) = try_parse(ts, parse_object_filter)
    {
        if ts.eat_phrase(&["this", "way"])
            && owned_flt.any_spell
            && owned_flt.controller == Some(crate::ast::ControllerRelation::You)
        {
            owned_flt.controller = None;
            owned_flt
                .predicates
                .push(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::CastThisWay,
                ));
        }
        if let Some(action) = owned_flt.predicates.iter().find_map(|p| match p {
            crate::v2::ir::FilterPredicate::AffectedByPriorAction(a) => Some(*a),
            _ => None,
        }) && let Ok((mut body, ())) =
            try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
            owned_flt.owner = Some(crate::ast::ControllerRelation::ThatPlayer);
            for eff in &mut body {
                if let Effect::AdjustLife { amount, .. } = eff
                    && let ValueExpr::ObjectStat { subject, stat } = amount
                    && matches!(
                        subject.as_ref(),
                        SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::It
                                | crate::v2::ir::AnaphoraRef::ThatSpell
                                | crate::v2::ir::AnaphoraRef::ThatCard
                        )
                    )
                {
                    let stat = *stat;
                    *amount = ValueExpr::AggregateStat {
                        op: crate::v2::ir::AggregateOp::Sum,
                        stat,
                        filter: Box::new(owned_flt.clone()),
                    };
                }
            }
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(player),
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::PriorActionMatched {
                            action,
                            filter: Box::new(owned_flt),
                        },
                        then_body: body,
                        else_body: Vec::new(),
                    }],
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // 10. `<player> who discarded <flt with GreatestStat> loses life equal to that mana value` (`Scythe Specter`)
    if ts.eat_phrase(&["who", "discarded"])
        && let Ok(mut cond_flt) = try_parse(ts, parse_object_filter)
        && let Some((stat, scope)) = cond_flt.predicates.iter().find_map(|p| match p {
            crate::v2::ir::FilterPredicate::GreatestStat { stat, scope } => {
                Some((*stat, scope.as_ref().clone()))
            }
            _ => None,
        })
        && ts.eat_phrase(&["loses", "life", "equal", "to", "that", "mana", "value"])
        && stat == crate::ast::StatKind::ManaValue
    {
        cond_flt.owner = Some(crate::ast::ControllerRelation::ThatPlayer);
        return Ok((
            vec![Effect::ForEach {
                over: ForEachDomain::Player(player),
                body: vec![Effect::BranchCondition {
                    condition: ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::DiscardedThisWay,
                        filter: Box::new(cond_flt),
                    },
                    then_body: vec![Effect::AdjustLife {
                        player: PlayerRef::ThatPlayer,
                        amount: ValueExpr::AggregateStat {
                            op: crate::v2::ir::AggregateOp::Max,
                            stat,
                            filter: Box::new(scope),
                        },
                        op: LifeOp::Lose,
                    }],
                    else_body: Vec::new(),
                }],
            }],
            Some(player),
        ));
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
        SubjectRef::Compound(parts) | SubjectRef::CompoundChoice { items: parts, .. } => parts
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

    // `that spell or ability's controller/owner [may] <verb>` / `their controller [may] <verb>`
    let actor_opt = if ts.eat_phrase(&["that", "spell", "or", "ability's", "controller"]) {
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

// ---------------------------------------------------------------------------
// Multi-sentence & inline compositional merge / finite-unrolling helpers
// ---------------------------------------------------------------------------

fn trim_trailing_period<'a, 'b>(
    slice: &'a [crate::v2::lexer::Token<'b>],
) -> &'a [crate::v2::lexer::Token<'b>] {
    if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        &slice[..slice.len() - 1]
    } else {
        slice
    }
}

/// `repeat the following process for each (opponent|player) [in turn order]` (`Protection Racket`).
pub(super) fn try_parse_repeat_process_for_each_header(
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<ForEachDomain> {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_phrase(&["repeat", "the", "following", "process", "for", "each"]) {
        return None;
    }
    let player = if ts.eat_word("opponent") {
        PlayerRef::EachOpponent
    } else if ts.eat_word("player") {
        PlayerRef::EachPlayer
    } else {
        return None;
    };
    let _ = ts.eat_phrase(&["in", "turn", "order"]);
    ts.is_eof().then_some(ForEachDomain::Player(player))
}

/// `Choose an order for <t1>, <t2>, and <t3>` (`Rite of Ruin`).
pub(super) fn try_parse_choose_type_order_header(
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<[CardTypeMask; 3]> {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_phrase(&["choose", "an", "order", "for"]) {
        return None;
    }
    let mut types = Vec::with_capacity(3);
    for idx in 0..3 {
        if idx > 0 {
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if !had_comma && !had_and {
                return None;
            }
        }
        let w = ts.next_word()?;
        let ct = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())?;
        types.push(ct);
    }
    if ts.is_eof() && types.len() == 3 {
        Some([types[0], types[1], types[2]])
    } else {
        None
    }
}

/// `Each player sacrifices <n1> [permanent] of their choice of the first type, ...` (`Rite of Ruin`).
pub(super) fn try_parse_ordered_sacrifice_body(
    types: [CardTypeMask; 3],
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<Effect> {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    let actor = try_parse(&mut ts, parse_player_ref).ok()?;
    let ordinals = ["first", "second", "third"];
    let mut counts = [0i32; 3];
    for (idx, ord) in ordinals.iter().enumerate() {
        if idx > 0 {
            let _ = ts.eat_comma();
            let _ = ts.eat_any_word(&["then", "and"]);
        }
        if !ts.eat_any_word(&["sacrifices", "sacrifice"]) {
            return None;
        }
        let n = ts.next_number(false)?;
        let _ = ts.eat_any_word(&["permanent", "permanents"]);
        if !ts.eat_phrase(&["of", "their", "choice", "of", "the"]) {
            return None;
        }
        if !ts.eat_word(ord) || !ts.eat_word("type") {
            return None;
        }
        counts[idx] = n;
    }
    if !ts.is_eof() {
        return None;
    }
    const PERMS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let branches = PERMS
        .iter()
        .map(|perm| {
            (0..3)
                .map(|slot| {
                    super::counted_zone_op(
                        actor,
                        crate::v2::ir::ZoneOpKind::Sacrifice,
                        SubjectRef::Group(Box::new(ObjectFilter {
                            any_types: types[perm[slot]],
                            ..Default::default()
                        })),
                        Vec::new(),
                        None,
                        Some(super::exact_count(ValueExpr::Const(counts[slot]))),
                    )
                })
                .collect()
        })
        .collect();
    Some(super::prompt_choice(
        PlayerRef::You,
        crate::v2::ir::ChoiceKind::ChooseBranch(branches),
    ))
}

/// `If that cost wasn't paid, <body>` (`Ingenious Mastery`).
pub(super) fn try_merge_if_that_cost_wasnt_paid(
    out: &mut Vec<Effect>,
    prev_start: usize,
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_phrase(&["if", "that", "cost", "wasn't", "paid"]) || !ts.eat_comma() {
        return false;
    }
    let Ok(body) = parse_sentence_top(&mut ts) else {
        return false;
    };
    if !ts.is_eof() || body.is_empty() {
        return false;
    }
    for eff in out[prev_start..].iter_mut().rev() {
        if let Effect::BranchCondition {
            condition: ConditionExpr::EventCheck(crate::v2::ir::EventCheckKind::ManaCostSpent(_)),
            else_body,
            ..
        } = eff
            && else_body.is_empty()
        {
            *else_body = body;
            return true;
        }
    }
    if let Some(Effect::BranchCondition { condition, .. }) = out.last() {
        let neg_cond = ConditionExpr::Not(Box::new(condition.clone()));
        out.push(Effect::BranchCondition {
            condition: neg_cond,
            then_body: body,
            else_body: Vec::new(),
        });
        return true;
    }
    out.push(Effect::IfPrevious {
        succeeded: false,
        body,
    });
    true
}

/// Fold `If you do, ...` / `If you don't, ...` inside a preceding `Transmute Artifact`
/// `BranchCondition(Gt, [BindVariable(X, Sub, [Optional(PayCost), ...])])`.
pub(super) fn try_fold_transmute_pay_followup(
    out: &mut [Effect],
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let Some(Effect::BranchCondition {
        condition:
            ConditionExpr::Compare {
                op: crate::ast::CompareOp::Gt,
                ..
            },
        then_body,
        ..
    }) = out.last_mut()
    else {
        return false;
    };
    let Some(Effect::BindVariable {
        var: crate::v2::ir::VarName::X,
        body: bind_body,
        ..
    }) = then_body.first_mut()
    else {
        return false;
    };
    if !matches!(
        bind_body.first(),
        Some(Effect::Optional {
            actor: PlayerRef::You,
            ..
        })
    ) {
        return false;
    }
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    let succeeded = if ts.eat_phrase(&["if", "you", "do"]) {
        true
    } else if ts.eat_phrase(&["if", "you", "don't"]) {
        false
    } else {
        return false;
    };
    if !ts.eat_comma() {
        return false;
    }
    let Ok(body) = parse_sentence_top(&mut ts) else {
        return false;
    };
    if !ts.is_eof() || body.is_empty() {
        return false;
    }
    bind_body.push(Effect::IfPrevious { succeeded, body });
    true
}

/// `If it is, <body>` after a reveal-until-chosen-name sentence (`Tunnel Vision`).
pub(super) fn try_merge_tunnel_vision_if_it_is(
    out: &mut Vec<Effect>,
    prev_start: usize,
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let has_reveal_chosen_name = out[prev_start..].iter().any(|eff| {
        matches!(
            eff,
            Effect::ZoneOp {
                op: crate::v2::ir::ZoneOpKind::ExileUntilReveal { filter },
                ..
            } if filter
                .predicates
                .contains(&crate::v2::ir::FilterPredicate::OfChosenName)
        )
    });
    if !has_reveal_chosen_name {
        return false;
    }
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_phrase(&["if", "it", "is"]) || !ts.eat_comma() {
        return false;
    }
    let Ok(body) = parse_sentence_top(&mut ts) else {
        return false;
    };
    if !ts.is_eof() || body.is_empty() {
        return false;
    }
    out.push(Effect::BranchCondition {
        condition: ConditionExpr::PriorActionMatched {
            action: PriorActionKind::RevealedThisWay,
            filter: Box::new(ObjectFilter {
                any_card: true,
                predicates: vec![crate::v2::ir::FilterPredicate::OfChosenName],
                ..Default::default()
            }),
        },
        then_body: body,
        else_body: Vec::new(),
    });
    true
}

fn subject_has_target(subj: &SubjectRef) -> bool {
    match subj {
        SubjectRef::AnyTarget
        | SubjectRef::AnyTargetCounted { .. }
        | SubjectRef::TargetPlayer { .. }
        | SubjectRef::TargetObject { .. } => true,
        SubjectRef::Player(PlayerRef::TargetPlayer | PlayerRef::TargetOpponent) => true,
        SubjectRef::Compound(parts) | SubjectRef::CompoundChoice { items: parts, .. } => {
            parts.iter().any(subject_has_target)
        }
        _ => false,
    }
}

fn effects_have_targets(effects: &[Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        Effect::ZoneOp {
            actor, subject, ..
        } => {
            matches!(actor, PlayerRef::TargetPlayer | PlayerRef::TargetOpponent)
                || subject_has_target(subject)
        }
        Effect::DealDamage { source, target, .. } => {
            subject_has_target(source) || subject_has_target(target)
        }
        Effect::MutateObject { subject, .. } | Effect::CopyObject { subject, .. } => {
            subject_has_target(subject)
        }
        Effect::AdjustLife { player, .. } | Effect::MutatePlayer { player, .. } => {
            matches!(player, PlayerRef::TargetPlayer | PlayerRef::TargetOpponent)
        }
        Effect::PromptChoice { chooser, kind } => {
            matches!(chooser, PlayerRef::TargetPlayer | PlayerRef::TargetOpponent)
                || matches!(kind, crate::v2::ir::ChoiceKind::ChooseObject(s) if subject_has_target(s))
        }
        Effect::Optional { body, .. }
        | Effect::ForEach { body, .. }
        | Effect::BindVariable { body, .. }
        | Effect::ScopedDuration { body, .. }
        | Effect::DelayedTrigger { body, .. }
        | Effect::IfPrevious { body, .. }
        | Effect::ReflexiveTrigger(body)
        | Effect::ReplacePrevious(body)
        | Effect::StartingWith { body, .. }
        | Effect::Unless { body, .. } => effects_have_targets(body),
        Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => effects_have_targets(then_body) || effects_have_targets(else_body),
        _ => false,
    })
}

/// `If <cond>, do all of the above` (`Multiple Choice`).
pub(super) fn try_expand_do_all_of_the_above(
    out: &mut Vec<Effect>,
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_word("if") {
        return false;
    }
    let Ok(condition) = try_parse(&mut ts, crate::v2::condition::parse_condition) else {
        return false;
    };
    if !ts.eat_comma() || !ts.eat_phrase(&["do", "all", "of", "the", "above"]) || !ts.is_eof() {
        return false;
    }
    let mut combined = Vec::new();
    for eff in out.iter() {
        let Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } = eff
        else {
            return false;
        };
        if !else_body.is_empty() || effects_have_targets(then_body) {
            return false;
        }
        combined.extend(then_body.iter().cloned());
    }
    if combined.is_empty() {
        return false;
    }
    out.push(Effect::BranchCondition {
        condition,
        then_body: combined,
        else_body: Vec::new(),
    });
    true
}

/// Compositional helper for `[combat] damage [that would be] dealt by <flt>`.
fn parse_damage_dealt_by_source(ts: &mut TokenStream<'_>) -> Option<(bool, ObjectFilter)> {
    let cp = ts.checkpoint();
    let combat_only = ts.eat_word("combat");
    if ts.eat_word("damage")
        && ts.eat_any_phrase(&[&["that", "would", "be", "dealt", "by"], &["dealt", "by"]])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some((combat_only, flt));
    }
    ts.restore(cp);
    None
}

/// `If <cond>, this effect doesn't affect [combat] damage [that would be] dealt by <flt>` (`Undergrowth`).
pub(super) fn try_merge_undergrowth_exception(
    out: &mut Vec<Effect>,
    prev_start: usize,
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    if out.len() != prev_start + 1 {
        return false;
    }
    let Some(Effect::PreventDamage {
        amount: None,
        combat_only,
        source: None,
        target,
        duration,
        one_shot,
    }) = out.get(prev_start).cloned()
    else {
        return false;
    };
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_word("if") {
        return false;
    }
    let Ok(condition) = try_parse(&mut ts, crate::v2::condition::parse_condition) else {
        return false;
    };
    if !ts.eat_comma() || !ts.eat_phrase(&["this", "effect", "doesn't", "affect"]) {
        return false;
    }
    let Some((exc_combat_only, flt)) = parse_damage_dealt_by_source(&mut ts) else {
        return false;
    };
    if exc_combat_only != combat_only || !ts.is_eof() {
        return false;
    }
    let orig = out.pop().expect("checked length above");
    let excluded_prevent = Effect::PreventDamage {
        amount: None,
        combat_only,
        source: Some(SubjectRef::Group(Box::new(ObjectFilter {
            any_permanent: true,
            predicates: vec![crate::v2::ir::FilterPredicate::Exclude(Box::new(
                SubjectRef::Group(Box::new(flt)),
            ))],
            ..Default::default()
        }))),
        target,
        duration,
        one_shot,
    };
    out.push(Effect::BranchCondition {
        condition,
        then_body: vec![excluded_prevent],
        else_body: vec![orig],
    });
    true
}

/// `If <cond>, put (them|those cards|it|that card) <dest> instead of putting (them|it) into (your|their) hand` (`The Five Doctors`).
pub(super) fn try_merge_instead_of_hand_replacement(
    out: &mut [Effect],
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_word("if") {
        return false;
    }
    let Ok(condition) = try_parse(&mut ts, crate::v2::condition::parse_condition) else {
        return false;
    };
    if !ts.eat_comma() || !ts.eat_word("put") {
        return false;
    }
    if !ts.eat_any_phrase(&[&["those", "cards"], &["that", "card"], &["them"], &["it"]]) {
        return false;
    }
    let Ok((new_dest, new_mods)) = try_parse(&mut ts, crate::v2::filter::parse_zone_dest) else {
        return false;
    };
    if !ts.eat_phrase(&["instead", "of", "putting"])
        || !ts.eat_any_word(&["them", "it"])
        || !ts.eat_any_phrase(&[&["into", "your", "hand"], &["into", "their", "hand"]])
        || !ts.is_eof()
    {
        return false;
    }
    for eff in out.iter_mut().rev() {
        if let Effect::ZoneOp {
            op: crate::v2::ir::ZoneOpKind::Move | crate::v2::ir::ZoneOpKind::SearchLibrary { .. },
            to: Some(dest),
            ..
        } = eff
            && dest.zone == crate::v2::ir::ZoneKind::Hand
        {
            let orig = eff.clone();
            let mut alt = orig.clone();
            if let Effect::ZoneOp { to, modifiers, .. } = &mut alt {
                *to = Some(new_dest);
                if new_mods != crate::v2::ir::EntryModifiers::default() {
                    *modifiers = new_mods;
                }
            }
            *eff = Effect::BranchCondition {
                condition,
                then_body: vec![alt],
                else_body: vec![orig],
            };
            return true;
        }
    }
    false
}

/// `<TokenName> enters [the battlefield] tapped and attacking` (`Kari Zev, Skyship Raider`).
pub(super) fn try_merge_named_token_enters_modifiers(
    prev: &mut [Effect],
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let Some(Effect::CreateToken { modifiers, .. }) = prev.last_mut() else {
        return false;
    };
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    let mut name_words = 0usize;
    while name_words < 4
        && let Some(w) = ts.peek_word()
        && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
    {
        ts.next_word();
        name_words += 1;
    }
    if name_words == 0 || !ts.eat_word("enters") {
        return false;
    }
    let _ = ts.eat_phrase(&["the", "battlefield"]);
    let (tapped, attacking) = if ts.eat_phrase(&["tapped", "and", "attacking"]) {
        (true, true)
    } else if ts.eat_word("tapped") {
        (true, false)
    } else if ts.eat_word("attacking") {
        (false, true)
    } else {
        return false;
    };
    if !ts.is_eof() {
        return false;
    }
    modifiers.tapped |= tapped;
    modifiers.attacking |= attacking;
    true
}

/// `(When|Whenever) damage from <flt> is prevented this way [this turn], <body>`
/// (`Judgment of Alexander`, `Samite Ministration`).
pub(super) fn try_merge_prevent_damage_rider(
    prev: &mut [Effect],
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let Some(last) = prev.last_mut() else {
        return false;
    };
    let Effect::PreventDamage {
        amount: None,
        combat_only,
        source: prev_src,
        target,
        duration,
        ..
    } = last
    else {
        return false;
    };
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_any_phrase(&[&["whenever", "damage", "from"], &["when", "damage", "from"]]) {
        return false;
    }
    let Ok(flt) = try_parse(&mut ts, parse_object_filter) else {
        return false;
    };
    if !ts.eat_phrase(&["is", "prevented", "this", "way"]) {
        return false;
    }
    let _ = ts.eat_phrase(&["this", "turn"]);
    if !ts.eat_comma() {
        return false;
    }
    let Ok(rider_body) = parse_sentence_top(&mut ts) else {
        return false;
    };
    if !ts.is_eof() || rider_body.is_empty() {
        return false;
    }
    let src_filter = match prev_src {
        None => ObjectFilter::default(),
        Some(SubjectRef::Group(f) | SubjectRef::All(f) | SubjectRef::Each(f)) => f.as_ref().clone(),
        Some(SubjectRef::Anaphora(_)) => ObjectFilter {
            predicates: vec![crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ChosenThisWay,
            )],
            ..Default::default()
        },
        _ => return false,
    };
    let dur = duration.clone();
    let tgt = target.clone();
    let combat = *combat_only;
    *last = apply_replacement(
        Replacement::DamageRule(crate::v2::ir::DamageReplacement::PreventSourceWithRider {
            source: src_filter,
            target: tgt,
            combat_only: combat,
            rider: vec![Effect::BranchCondition {
                condition: ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSource)),
                    filter: Box::new(flt),
                },
                then_body: vec![Effect::ReflexiveTrigger(rider_body)],
                else_body: Vec::new(),
            }],
        }),
        dur,
    );
    true
}

/// Replace core object type/subtype/forbidden_subtype fields on `dst` from `new_flt`,
/// preserving contextual qualifiers (`zones`, `controller`, `owner`, prior-action predicates)
/// when `new_flt` leaves them unspecified.
fn apply_replacement_filter(dst: &mut ObjectFilter, new_flt: &ObjectFilter) {
    dst.all_types = new_flt.all_types;
    dst.any_types = new_flt.any_types;
    dst.forbidden_types = new_flt.forbidden_types;
    dst.required_supertypes = new_flt.required_supertypes;
    dst.forbidden_supertypes = new_flt.forbidden_supertypes;
    dst.subtypes = new_flt.subtypes.clone();
    dst.subtypes_match_any = new_flt.subtypes_match_any;
    dst.forbidden_subtypes = new_flt.forbidden_subtypes.clone();
    dst.any_permanent = new_flt.any_permanent;
    dst.any_card = new_flt.any_card || dst.any_card;
    if !new_flt.any_colors.is_empty() {
        dst.any_colors = new_flt.any_colors;
    }
    if !new_flt.zones.is_empty() {
        dst.zones = new_flt.zones.clone();
    }
    if new_flt.controller.is_some() {
        dst.controller = new_flt.controller;
    }
    if new_flt.owner.is_some() {
        dst.owner = new_flt.owner;
    }
    if !new_flt.stat_bounds.is_empty() {
        dst.stat_bounds = new_flt.stat_bounds.clone();
    }
}

fn replace_filter_in_value(val: &mut ValueExpr, new_flt: &ObjectFilter) -> bool {
    match val {
        ValueExpr::Count(f) => {
            apply_replacement_filter(f, new_flt);
            true
        }
        ValueExpr::Add(a, b)
        | ValueExpr::Sub(a, b)
        | ValueExpr::Mul(a, b)
        | ValueExpr::DifferenceBetween(a, b) => {
            let l = replace_filter_in_value(a, new_flt);
            let r = replace_filter_in_value(b, new_flt);
            l || r
        }
        _ => false,
    }
}

fn replace_filter_in_subject(subj: &mut SubjectRef, new_flt: &ObjectFilter) -> bool {
    match subj {
        SubjectRef::Group(f)
        | SubjectRef::All(f)
        | SubjectRef::Each(f)
        | SubjectRef::Counted { filter: f, .. }
        | SubjectRef::TargetObject { filter: f, .. } => {
            apply_replacement_filter(f, new_flt);
            true
        }
        _ => false,
    }
}

fn replace_filter_in_effects(effects: &mut [Effect], new_flt: &ObjectFilter) -> bool {
    let mut updated = false;
    for eff in effects.iter_mut() {
        match eff {
            Effect::ZoneOp { subject, .. } => {
                updated |= replace_filter_in_subject(subject, new_flt);
            }
            Effect::PromptChoice {
                kind: crate::v2::ir::ChoiceKind::ChooseObject(subj),
                ..
            } => {
                updated |= replace_filter_in_subject(subj, new_flt);
            }
            Effect::Optional { body, .. }
            | Effect::ScopedDuration { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. }
            | Effect::IfPrevious { body, .. } => {
                updated |= replace_filter_in_effects(body, new_flt);
            }
            Effect::ForEach { over, body } => {
                match over {
                    ForEachDomain::Count(v) | ForEachDomain::EachUnitOfValue(v) => {
                        updated |= replace_filter_in_value(v, new_flt);
                    }
                    ForEachDomain::Object(f) => {
                        apply_replacement_filter(f, new_flt);
                        updated = true;
                    }
                    _ => {}
                }
                updated |= replace_filter_in_effects(body, new_flt);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                updated |= replace_filter_in_effects(then_body, new_flt);
                updated |= replace_filter_in_effects(else_body, new_flt);
            }
            _ => {}
        }
    }
    updated
}

fn replace_mv_bound_in_effects(effects: &mut [Effect], base_flt: &ObjectFilter, mv: i32) -> bool {
    let mut updated = false;
    for eff in effects.iter_mut() {
        match eff {
            Effect::ZoneOp { subject, .. }
            | Effect::PromptChoice {
                kind: crate::v2::ir::ChoiceKind::ChooseObject(subject),
                ..
            } => {
                let flt_opt = match subject {
                    SubjectRef::Group(f)
                    | SubjectRef::All(f)
                    | SubjectRef::Counted { filter: f, .. }
                    | SubjectRef::TargetObject { filter: f, .. } => Some(f.as_mut()),
                    _ => None,
                };
                if let Some(flt) = flt_opt
                    && flt.any_types == base_flt.any_types
                    && flt.all_types == base_flt.all_types
                    && flt.forbidden_types == base_flt.forbidden_types
                    && flt.subtypes == base_flt.subtypes
                {
                    for sb in &mut flt.stat_bounds {
                        if sb.stat == crate::ast::StatKind::ManaValue
                            && sb.op == crate::ast::CompareOp::Eq
                        {
                            *sb.value = ValueExpr::Const(mv);
                            updated = true;
                        }
                    }
                }
            }
            Effect::Optional { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::ScopedDuration { body, .. } => {
                updated |= replace_mv_bound_in_effects(body, base_flt, mv);
            }
            _ => {}
        }
    }
    updated
}

fn parse_filter_list_for_repeat(ts: &mut TokenStream<'_>) -> Option<Vec<ObjectFilter>> {
    let cp = ts.checkpoint();
    let mut filters = Vec::new();
    loop {
        let item_cp = ts.checkpoint();
        if !filters.is_empty() {
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if !had_comma && !had_and {
                ts.restore(item_cp);
                break;
            }
            if had_comma && ts.eat_word("then") {
                ts.restore(item_cp);
                break;
            }
        }
        // Parse a single atomic filter noun without letting `and` consume multiple filters into one
        let mut stop_idx = ts.tokens.len();
        for idx in ts.pos..ts.tokens.len() {
            if matches!(ts.tokens[idx].kind, TokenKind::Comma)
                || matches!(ts.tokens[idx].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("and"))
            {
                stop_idx = idx;
                break;
            }
        }
        if stop_idx <= ts.pos {
            ts.restore(item_cp);
            break;
        }
        let mut sub_ts = ts.sub_stream(&ts.tokens[ts.pos..stop_idx], ParseStage::Effect);
        if let Ok(flt) = try_parse(&mut sub_ts, parse_object_filter)
            && sub_ts.is_eof()
        {
            ts.commit_substream_eof(stop_idx, &sub_ts);
            filters.push(flt);
            continue;
        }
        ts.restore(item_cp);
        break;
    }
    if filters.is_empty() {
        ts.restore(cp);
        None
    } else {
        Some(filters)
    }
}

fn replace_keyword_in_cond(
    cond: &mut ConditionExpr,
    old_kw: crate::v2::ir::KeywordKind,
    new_kw: crate::v2::ir::KeywordKind,
) -> bool {
    match cond {
        ConditionExpr::HasKeyword { keyword, .. } if *keyword == old_kw => {
            *keyword = new_kw;
            true
        }
        ConditionExpr::Not(inner) => replace_keyword_in_cond(inner, old_kw, new_kw),
        ConditionExpr::And(a, b) | ConditionExpr::Or(a, b) => {
            let l = replace_keyword_in_cond(a, old_kw, new_kw);
            let r = replace_keyword_in_cond(b, old_kw, new_kw);
            l || r
        }
        _ => false,
    }
}

fn replace_keyword_in_effects(
    effects: &mut [Effect],
    old_kw: crate::v2::ir::KeywordKind,
    new_kw: crate::v2::ir::KeywordKind,
) -> bool {
    let mut updated = false;
    for eff in effects.iter_mut() {
        match eff {
            Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } => {
                updated |= replace_keyword_in_cond(condition, old_kw, new_kw);
                updated |= replace_keyword_in_effects(then_body, old_kw, new_kw);
                updated |= replace_keyword_in_effects(else_body, old_kw, new_kw);
            }
            Effect::MutateObject {
                mutation:
                    ObjectMutation::PutCounters {
                        kind: crate::v2::ir::CounterKind::StunOrKeyword(kw),
                        ..
                    },
                ..
            } if *kw == old_kw => {
                *kw = new_kw;
                updated = true;
            }
            Effect::MutateObject {
                mutation: ObjectMutation::GrantKeywords(kws),
                ..
            } => {
                for ks in kws.iter_mut() {
                    if ks.kind == old_kw {
                        ks.kind = new_kw;
                        updated = true;
                    }
                }
            }
            _ => {}
        }
    }
    updated
}

fn find_first_keyword_in_cond(cond: &ConditionExpr) -> Option<crate::v2::ir::KeywordKind> {
    match cond {
        ConditionExpr::HasKeyword { keyword, .. } => Some(*keyword),
        ConditionExpr::Not(inner) => find_first_keyword_in_cond(inner),
        ConditionExpr::And(a, b) | ConditionExpr::Or(a, b) => {
            find_first_keyword_in_cond(a).or_else(|| find_first_keyword_in_cond(b))
        }
        _ => None,
    }
}

/// `Do the same for <kw_list>` (`Super-Adaptoid`).
pub(super) fn try_expand_do_the_same_for_keywords(
    out: &mut Vec<Effect>,
    prev_start: usize,
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if !ts.eat_phrase(&["do", "the", "same", "for"]) {
        return false;
    }
    let Ok((kws, _)) = try_parse(&mut ts, parse_keyword_list) else {
        return false;
    };
    if kws.is_empty() || !ts.is_eof() {
        return false;
    }
    let template = out[prev_start..].to_vec();
    if let Some(Effect::BranchCondition { condition, .. }) = template.first()
        && let Some(orig_kw) = find_first_keyword_in_cond(condition)
    {
        let mut expanded = Vec::with_capacity(template.len() * kws.len());
        for kw in &kws {
            let mut step = template.clone();
            if replace_keyword_in_effects(&mut step, orig_kw, kw.kind) {
                expanded.extend(step);
            }
        }
        if !expanded.is_empty() {
            out.extend(expanded);
            return true;
        }
    }
    out.push(Effect::SameIsTrueFor { keywords: kws });
    true
}

fn player_to_zone_owner(player: PlayerRef) -> crate::v2::ir::ZoneOwner {
    use crate::v2::ir::ZoneOwner;
    match player {
        PlayerRef::You => ZoneOwner::You,
        PlayerRef::TargetOpponent => ZoneOwner::TargetOpponent,
        PlayerRef::TargetPlayer => ZoneOwner::TargetPlayer,
        PlayerRef::EachOpponent | PlayerRef::AnyOpponent => ZoneOwner::Opponent,
        PlayerRef::EachPlayer => ZoneOwner::EachPlayer,
        PlayerRef::DefendingPlayer => ZoneOwner::DefendingPlayer,
        _ => ZoneOwner::ThatPlayer,
    }
}

fn player_to_controller_relation(player: PlayerRef) -> crate::ast::ControllerRelation {
    use crate::ast::ControllerRelation;
    match player {
        PlayerRef::You => ControllerRelation::You,
        PlayerRef::TargetOpponent => ControllerRelation::TargetOpponent,
        PlayerRef::TargetPlayer => ControllerRelation::TargetPlayer,
        PlayerRef::EachOpponent | PlayerRef::AnyOpponent => ControllerRelation::Opponent,
        PlayerRef::DefendingPlayer => ControllerRelation::DefendingPlayer,
        _ => ControllerRelation::ThatPlayer,
    }
}

fn player_to_owner_relation(player: PlayerRef) -> crate::ast::ControllerRelation {
    use crate::ast::ControllerRelation;
    match player {
        PlayerRef::You => ControllerRelation::OwnerYou,
        PlayerRef::TargetOpponent => ControllerRelation::TargetOpponent,
        PlayerRef::TargetPlayer => ControllerRelation::TargetPlayer,
        PlayerRef::EachOpponent | PlayerRef::AnyOpponent => ControllerRelation::OwnerOpponent,
        _ => ControllerRelation::OwnerThatPlayer,
    }
}

fn substitute_you_in_value(val: &mut ValueExpr, target_player: PlayerRef) -> bool {
    let target_owner = player_to_zone_owner(target_player);
    let sub_player = |p: &mut PlayerRef| {
        if *p == PlayerRef::You {
            *p = target_player;
        }
    };
    match val {
        ValueExpr::Const(_)
        | ValueExpr::Var(_)
        | ValueExpr::PriorActionCount(_)
        | ValueExpr::TimesKicked
        | ValueExpr::OpponentsCount
        | ValueExpr::SnowManaSpent
        | ValueExpr::ManaPaidThisWay
        | ValueExpr::ColorsOfManaSpent
        | ValueExpr::TargetsBeyondFirst
        | ValueExpr::MutatedCount
        | ValueExpr::HighestLifeTotal
        | ValueExpr::ConvokedCount
        | ValueExpr::VisitedAttractionsThisTurn => true,
        ValueExpr::Count(f)
        | ValueExpr::AggregateStat { filter: f, .. }
        | ValueExpr::ManaSpentFromFilter(f)
        | ValueExpr::DistinctCounterKinds(f)
        | ValueExpr::DistinctCardTypesAmong(f) => substitute_you_in_filter(f, target_player),
        ValueExpr::CounterCount { subject: s, .. }
        | ValueExpr::ColorCount(s)
        | ValueExpr::ObjectStat { subject: s, .. }
        | ValueExpr::ObjectIntensity(s)
        | ValueExpr::StatDifference(s) => substitute_you_in_subject(s, target_player),
        ValueExpr::PlayerCounterCount { player, .. }
        | ValueExpr::DomainCount(player)
        | ValueExpr::PartySize(player)
        | ValueExpr::PlayerStat { player, .. }
        | ValueExpr::Speed(player)
        | ValueExpr::CommanderCastCount(player)
        | ValueExpr::DamageDealtToPlayerThisTurn(player) => {
            sub_player(player);
            true
        }
        ValueExpr::DistinctCardTypes(zr) | ValueExpr::DistinctManaValues(zr) => {
            if zr.owner == crate::v2::ir::ZoneOwner::You {
                zr.owner = target_owner;
            }
            true
        }
        ValueExpr::EventCountThisTurn { player, .. } => {
            if let Some(p) = player {
                sub_player(p);
            }
            true
        }
        ValueExpr::Add(a, b)
        | ValueExpr::Sub(a, b)
        | ValueExpr::Mul(a, b)
        | ValueExpr::DifferenceBetween(a, b) => {
            substitute_you_in_value(a, target_player) && substitute_you_in_value(b, target_player)
        }
        ValueExpr::Div { expr, .. } => substitute_you_in_value(expr, target_player),
        ValueExpr::Devotion(_)
        | ValueExpr::DamageDealtToOpponentsThisTurn { .. }
        | ValueExpr::PlayersWhoDidThisTurn { .. }
        | ValueExpr::CountPlayersWithCondition { .. }
        | ValueExpr::CoinsHeadsCount
        | ValueExpr::CoinsTailsCount
        | ValueExpr::VotesCount { .. }
        | ValueExpr::ManaSymbolSpentOnX(_)
        | ValueExpr::MaxPlayerCount { .. }
        | ValueExpr::MinPlayerCount { .. }
        | ValueExpr::MaxOpponentEventThisTurn { .. }
        | ValueExpr::HighestOpponentLife
        | ValueExpr::LowestOpponentLife
        | ValueExpr::PlayerPriorActionCount { .. }
        | ValueExpr::CountersPutThisTurn { .. }
        | ValueExpr::ExiledUnderOpponentsControlThisTurn(_)
        | ValueExpr::DieRollDistinctResults
        | ValueExpr::PriorDifference
        | ValueExpr::HighBid
        | ValueExpr::PlayersBeingAttackedCount { .. }
        | ValueExpr::TargetCount
        | ValueExpr::MaxDamageDealtBySingleSourceThisTurn { .. }
        | ValueExpr::SharedCardTypesWithExiledBySelf
        | ValueExpr::GreatestNotedNumber
        | ValueExpr::ExtremeChosenNumber(_)
        | ValueExpr::ManaGroupSpentToCast(_)
        | ValueExpr::ExcessOverYourCount { .. }
        | ValueExpr::PlayersWhoLostGame
        | ValueExpr::ManaColorsSpentThisWay(_)
        | ValueExpr::OpponentsDealtDamageThisWay { .. }
        | ValueExpr::DevotionToChosenColor
        | ValueExpr::MinimumDeckSize => false,
        ValueExpr::StartingLifeTotal(player)
        | ValueExpr::HalfStartingLifeTotal { player, .. }
        | ValueExpr::EnergyTurnCount { player, .. }
        | ValueExpr::RingTemptedCount(player)
        | ValueExpr::PlayersAttackedThisCombat {
            attacker: player, ..
        }
        | ValueExpr::PlayersAttackedThisTurn {
            attacker: player, ..
        }
        | ValueExpr::AttackingPlayersTargetsCount {
            attacker: player, ..
        }
        | ValueExpr::TimesDescendedThisTurn(player)
        | ValueExpr::SpellsCastOutsideHandThisTurn(player)
        | ValueExpr::CrimesCommittedThisTurn(player)
        | ValueExpr::DungeonsCompleted { player, .. }
        | ValueExpr::UnspentManaCount { player, .. }
        | ValueExpr::CreaturesLeftBattlefieldThisTurn(player)
        | ValueExpr::RingBearerPower(player)
        | ValueExpr::ManaByPlayerThisWay { player, .. } => {
            sub_player(player);
            true
        }
        ValueExpr::ModesChosenCount(subject)
        | ValueExpr::ChromaInManaCost { subject, .. }
        | ValueExpr::ChromaInActivationCosts { subject, .. }
        | ValueExpr::DistinctSubtypesOfSubject(subject)
        | ValueExpr::DistinctCounterKindsOfSubject(subject)
        | ValueExpr::TotalTypesAndSubtypes(subject)
        | ValueExpr::GenericManaInCost(subject)
        | ValueExpr::TimesAttackedThisTurn(subject)
        | ValueExpr::MatchingChosenColorsCount(subject)
        | ValueExpr::KeywordNumericValue { subject, .. } => {
            substitute_you_in_subject(subject, target_player)
        }
        ValueExpr::CardsPutIntoGraveyardThisTurn { zone_owner, .. } => {
            if *zone_owner == crate::v2::ir::ZoneOwner::You {
                *zone_owner = target_owner;
            }
            true
        }
        ValueExpr::ChromaInZone { filter: f, .. }
        | ValueExpr::MaxSharedCreatureTypeCount(f)
        | ValueExpr::DistinctColorPairsAmong(f)
        | ValueExpr::DistinctSubtypesAmong { filter: f, .. }
        | ValueExpr::DistinctManaCostsAmong(f)
        | ValueExpr::KeywordsAmongListCount { filter: f, .. } => {
            substitute_you_in_filter(f, target_player)
        }
        ValueExpr::TargetsMatchingCount { spell, filter } => {
            substitute_you_in_subject(spell, target_player)
                && substitute_you_in_filter(filter, target_player)
        }
        ValueExpr::TokensCreatedThisTurn { player, filter }
        | ValueExpr::DistinctCardTypesSacrificedThisTurn { player, filter } => {
            sub_player(player);
            filter
                .as_mut()
                .is_none_or(|f| substitute_you_in_filter(f, target_player))
        }
        ValueExpr::PermanentsSacrificedThisTurn { player, filter }
        | ValueExpr::SpellsCastByPlayerThisTurn { player, filter } => {
            sub_player(player);
            substitute_you_in_filter(filter, target_player)
        }
        ValueExpr::DamageDealtToSubjectThisTurn { target, source } => {
            substitute_you_in_subject(target, target_player)
                && source
                    .as_mut()
                    .is_none_or(|f| substitute_you_in_filter(f, target_player))
        }
        // --- Stage 4C Final 422 ---
        ValueExpr::Pow { exp, .. } => substitute_you_in_value(exp, target_player),
        ValueExpr::Min(a, b) => {
            substitute_you_in_value(a, target_player) && substitute_you_in_value(b, target_player)
        }
        ValueExpr::CappedBy { expr, caps } => {
            substitute_you_in_value(expr, target_player)
                && caps
                    .iter_mut()
                    .all(|c| substitute_you_in_value(c, target_player))
        }
        ValueExpr::StickerStatTotal { filter, .. }
        | ValueExpr::DamageDealtBySourceThisTurn { source: filter, .. } => {
            substitute_you_in_filter(filter, target_player)
        }
        ValueExpr::CountersChangedThisWay { filter, .. } => filter
            .as_mut()
            .is_none_or(|f| substitute_you_in_filter(f, target_player)),
        ValueExpr::LetterCountInNameStickers { subject, .. }
        | ValueExpr::GreatestStoredResultsOfSameValue(subject)
        | ValueExpr::LifeLostWhenEntered(subject)
        | ValueExpr::ManaProducedBySubject(subject)
        | ValueExpr::LifeTotalBeforeDamage(subject)
        | ValueExpr::LoyaltyBeforeDamage(subject)
        | ValueExpr::TimesRegeneratedThisTurn(subject)
        | ValueExpr::DamageMarkedOn(subject)
        | ValueExpr::StickerCountOn { subject, .. } => {
            substitute_you_in_subject(subject, target_player)
        }
        ValueExpr::LifeTotalAtTurnStart(player)
        | ValueExpr::ItemsRevealed(player)
        | ValueExpr::NumberGuessed(player)
        | ValueExpr::PlayerStatDifferenceFromMax { player, .. } => {
            sub_player(player);
            true
        }
        ValueExpr::UniqueVowelsOnSticker
        | ValueExpr::DieRollResultIndex(_)
        | ValueExpr::DieRollMatchingCount { .. }
        | ValueExpr::FreshDieRoll { .. }
        | ValueExpr::CreaturesChosenBeforeIt
        | ValueExpr::AdditionalCostPaidCount(_)
        | ValueExpr::ThoseCardTypesCount => true,
        ValueExpr::HighestNotedNumberForCardsNamed(_)
        | ValueExpr::CardsRemovedFromDraftWithCardsNamed(_)
        | ValueExpr::LastNotedLifeTotal
        | ValueExpr::NotedTypesCount { .. }
        | ValueExpr::DilemmasFacedThisTurn
        | ValueExpr::HalfUnits(_)
        | ValueExpr::WordsInName(_)
        | ValueExpr::ManaPaidForTax
        | ValueExpr::ChosenNumber => false,
        ValueExpr::LinesOfRulesText(subject)
        | ValueExpr::UniqueVowelsInName(subject)
        | ValueExpr::LinesOfFlavorText(subject)
        | ValueExpr::CapitalLettersInRulesText(subject)
        | ValueExpr::PunctuationMarksInTextBox(subject)
        | ValueExpr::LetterCountInName(subject)
        | ValueExpr::NumberInTextBox(subject) => substitute_you_in_subject(subject, target_player),
        ValueExpr::CountWatermarks { filter, .. }
        | ValueExpr::MaxWordsInNameAmong(filter)
        | ValueExpr::DistinctExpansionSymbols(filter)
        | ValueExpr::MaxSimultaneousDistinctStackSourcesThisTurn(filter) => {
            substitute_you_in_filter(filter, target_player)
        }
        ValueExpr::TurnsTakenThisGame(player)
        | ValueExpr::CardsRevealedThisTurn { player }
        | ValueExpr::PlayerAge { player }
        | ValueExpr::PlayerAgeInDecades { player }
        | ValueExpr::PlayerHeightInFeet { player, .. }
        | ValueExpr::PlayerAmericanShoeSize { player, .. }
        | ValueExpr::MagicBrandedItemsWorn { player }
        | ValueExpr::DiceStackedAbove { player, .. } => {
            sub_player(player);
            true
        }
        ValueExpr::CountInThatBand
        | ValueExpr::Pi
        | ValueExpr::BingoRowsWithCounter(_)
        | ValueExpr::ChosenLetterOccurrencesInSpellName
        | ValueExpr::StoredDieResultsOnSource
        | ValueExpr::CurrentHourTwelveHour
        | ValueExpr::LettersInSpelledWord
        | ValueExpr::GamesLostToOpponentSinceLastWin
        | ValueExpr::FoldsOnNamedPermanent { .. }
        | ValueExpr::VisibleFromSeatCount { .. }
        | ValueExpr::OutsidePeopleWhoApplauded
        | ValueExpr::ChosenDieResult { .. }
        | ValueExpr::DeckChoiceSlotCount(_) => true,
        ValueExpr::DistinctArtists(flt) => substitute_you_in_filter(flt, target_player),
        ValueExpr::DiceInStack { target }
        | ValueExpr::CountPeopleWhoSigned { subject: target }
        | ValueExpr::UntouchedItemsInArt { subject: target } => {
            substitute_you_in_subject(target, target_player)
        }
        ValueExpr::Squared(inner) => substitute_you_in_value(inner, target_player),
        ValueExpr::PeopleWhoHighFived { player, .. } => {
            if *player == PlayerRef::You {
                *player = target_player;
            }
            true
        }
        ValueExpr::DistinctNonCreatureSubtypesInZone(zone) => {
            if zone.owner == crate::v2::ir::ZoneOwner::You {
                zone.owner = target_owner;
            }
            true
        }
    }
}

fn substitute_you_in_filter(flt: &mut ObjectFilter, target_player: PlayerRef) -> bool {
    let target_owner = player_to_zone_owner(target_player);
    let target_ctrl = player_to_controller_relation(target_player);
    let target_owner_rel = player_to_owner_relation(target_player);
    let sub_rel = |rel: &mut Option<crate::ast::ControllerRelation>| match rel {
        Some(crate::ast::ControllerRelation::You) => *rel = Some(target_ctrl),
        Some(crate::ast::ControllerRelation::OwnerYou) => *rel = Some(target_owner_rel),
        _ => {}
    };
    sub_rel(&mut flt.controller);
    sub_rel(&mut flt.owner);
    for zr in &mut flt.zones {
        if zr.owner == crate::v2::ir::ZoneOwner::You {
            zr.owner = target_owner;
        }
    }
    for sb in &mut flt.stat_bounds {
        if !substitute_you_in_value(&mut sb.value, target_player) {
            return false;
        }
    }
    for pred in &mut flt.predicates {
        use crate::v2::ir::FilterPredicate as Fp;
        match pred {
            Fp::AnyOf(flts) => {
                if !flts
                    .iter_mut()
                    .all(|f| substitute_you_in_filter(f, target_player))
                {
                    return false;
                }
            }
            Fp::HasAttached(inner) => {
                if !substitute_you_in_filter(inner, target_player) {
                    return false;
                }
            }
            Fp::AttachedTo(s)
            | Fp::Exclude(s)
            | Fp::TargetsSubject(s)
            | Fp::SharesPropertyWith { reference: s, .. }
            | Fp::CrewedBy(s)
            | Fp::CanEnchant(s)
            | Fp::CanBeEnchantedBy(s)
            | Fp::CouldTarget(s)
            | Fp::CouldBeTargetedBy(s)
            | Fp::AttackingTarget(s)
            | Fp::BlockingTarget(s)
            | Fp::BlockedByTarget(s)
            | Fp::SharesAnyCardTypeWith(s)
            | Fp::SharesChosenTypeWith(s)
            | Fp::PreviouslyDealtDamageBy { source: s, .. }
            | Fp::AttackingSameTargetAs { reference: s, .. } => {
                if !substitute_you_in_subject(s, target_player) {
                    return false;
                }
            }
            Fp::AttackedPlayerThisTurn(p)
            | Fp::DealtDamageToPlayerThisTurn(p)
            | Fp::DealtDamageToPlayer { player: p, .. }
            | Fp::OfChosenPlayer(p)
            | Fp::OfPlayerChoice(p)
            | Fp::ControlledByPlayerRef(p)
            | Fp::ControlledContinuouslySinceTurnStart(p)
            | Fp::ColorNotInCommanderIdentity(p)
            | Fp::CastByPlayerThisTurn(p)
            | Fp::SurveilledThisTurn(p)
            | Fp::EnteredSinceLastTurnEnded(p) => {
                if *p == PlayerRef::You {
                    *p = target_player;
                }
            }
            Fp::PutCountersOnThisTurn { by: opt_p, .. }
            | Fp::AttackedLastTurn(opt_p)
            | Fp::PutIntoHandThisWay { actor: opt_p } => {
                if let Some(p) = opt_p
                    && *p == PlayerRef::You
                {
                    *p = target_player;
                }
            }
            Fp::GreatestStat { scope: f, .. }
            | Fp::LeastStat { scope: f, .. }
            | Fp::DealtDamageBy { source: f, .. }
            | Fp::CardsAboveInGraveyard { filter: f, .. }
            | Fp::NotBlockedByOther { blocker: f, .. }
            | Fp::DealtCombatDamageByCount { filter: f, .. }
            | Fp::FromSource(f) => {
                if !substitute_you_in_filter(f, target_player) {
                    return false;
                }
            }
            Fp::OwnedAndControlledByYou
            | Fp::ExiledBySourceYouControlled { .. }
            | Fp::ControlledByPlayerMatching(_)
            | Fp::VotedSameChoiceAsYou
            | Fp::VotedDifferentChoiceFromYou => return false,
            Fp::AffectedByPriorAction(_)
            | Fp::NthSpellCastThisTurn(_)
            | Fp::ControlledByDifferentPlayers
            | Fp::FromOutsideHand
            | Fp::NotCastFromHand
            | Fp::NotOwnedByController
            | Fp::NotManaAbility
            | Fp::HasCounterKind(_)
            | Fp::HasNamedAbility(_)
            | Fp::HasManaAbility
            | Fp::HasBasicLandType
            | Fp::HasNameSticker
            | Fp::AmongPriorCards
            | Fp::OfChosenColor
            | Fp::OfChosenCreatureType
            | Fp::OfChosenName
            | Fp::ManaCostIn(_)
            | Fp::InChosenPile
            | Fp::DrawnThisTurn
            | Fp::NamedSelf
            | Fp::Named(_)
            | Fp::DealtDamageBySelfThisTurn
            | Fp::KickedWith(_)
            | Fp::Modal
            | Fp::SameController
            | Fp::OfThatColor
            | Fp::LesserManaValue { .. }
            | Fp::ManaValueParity { .. }
            | Fp::ManaValueOfChosenQuality
            | Fp::MinCardTypes(_)
            | Fp::MinCreatureTypes(_)
            | Fp::DoubleFaced
            | Fp::Prepared
            | Fp::Foretold
            | Fp::Plotted
            | Fp::WasTurnedFaceUpThisTurn
            | Fp::ConvokedSelf
            | Fp::SaddledSelfThisTurn
            | Fp::FoughtThisTurn
            | Fp::NotPutThereThisCombat
            | Fp::WithActivatedAbility { .. }
            | Fp::AttackingAlone
            | Fp::HasMostVotes
            | Fp::UsedToCraft
            | Fp::SharesAllCardTypes
            | Fp::SharesColorWithManaSpent
            | Fp::CouldProduceMana(_)
            | Fp::CastThisTurn
            | Fp::NotControlledContinuously
            | Fp::MinCounters { .. }
            | Fp::WithoutTapInActivationCost
            | Fp::ActivatedThisTurn
            | Fp::AttackedOrBlockedThisTurn
            | Fp::AttackedThisCombat
            | Fp::DealtCombatDamageThisTurn
            | Fp::PutOntoBattlefieldWithSelf
            | Fp::BlockedByOnlySelf
            | Fp::SharesColorWithMostRecentSpell
            | Fp::SharesColorWithManaProduced
            | Fp::ManaValueOtherThanChosen
            | Fp::TargetOfSpell
            | Fp::AlreadyChosen
            | Fp::NotAlreadyChosen
            | Fp::TappedLandForManaThisTurn
            | Fp::ExactColorCount(_)
            | Fp::NotExactColorCount(_)
            | Fp::MilledThisTurn
            | Fp::WithTapActivatedAbility
            | Fp::BandedWithSelf
            | Fp::SplicedOntoThatSpell
            | Fp::ExactlyThoseColors
            | Fp::IsTheCopy
            // --- Stage 4C Final 422 ---
            | Fp::OriginallyPrintedInExpansion(_)
            | Fp::OfNotedCharacteristic { .. }
            | Fp::ExiledWithCardsNamed(_)
            | Fp::DraftedNotInDeck
            | Fp::InSectorOfChoice
            | Fp::InSameSector
            | Fp::InPileWithChosenLabel
            | Fp::CounterPutNotRemovedWithSelf(_)
            | Fp::CausedGuessOrPileThisTurn
            | Fp::NotPhasedOutWithSelf
            | Fp::NotAttackedBySelfLastCombat
            | Fp::DealtDamageBySelfThisGame
            | Fp::CanBlockAdditionalCreatures
            | Fp::ManaCostPayableBySpentX
            | Fp::ExactColorsPlusOne
            | Fp::PowerOfChosenQuality
            | Fp::WithVotesAtLeast(_)
            | Fp::DidntAttackExceptSummoningSick
            | Fp::ChosenForOpponent
            | Fp::PlayerCoinOutcome { .. }
            | Fp::PlayerChoseNumber { .. }
            | Fp::PlayerChoseOption(_)
            | Fp::PlayerRevealedExtremeItems { .. }
            | Fp::PlayerExiledGreatestManaValue { .. }
            | Fp::PlayerDiscardedSharedCardType
            | Fp::PlayerWhoDid
            | Fp::PlayerNotedForCardsNamed(_)
            | Fp::PlayerDraftedCardsNamed(_)
            | Fp::AttackingSameTargetAsOpponent
            | Fp::ManaValueEqualToChosenNumber
            | Fp::CardOfEachColor { .. }
            | Fp::WithNotedCounters
            | Fp::WithFirstChosenType
            | Fp::DraftColorsForCardsNamed(_)
            | Fp::HasNonbasicLandType
            | Fp::InEachSector
            | Fp::OfChosenPlaneswalkerType
            | Fp::OfChosenKind
            | Fp::LoyaltyAbility
            | Fp::OrCouldProduceMana(_)
            | Fp::IsRingBearer
            | Fp::IsOpponentOfThatPlayer
            | Fp::RevealedBy(_) => {}
            Fp::WithSticker {
                max_ticket_cost, ..
            } => {
                if let Some(cost) = max_ticket_cost
                    && !substitute_you_in_value(cost, target_player)
                {
                    return false;
                }
            }
            Fp::BlockedOrWasBlockedThisTurn { by, only_by, .. } => {
                if let Some(f) = by
                    && !substitute_you_in_filter(f, target_player)
                {
                    return false;
                }
                if let Some(s) = only_by
                    && !substitute_you_in_subject(s, target_player)
                {
                    return false;
                }
            }
            Fp::CouldProduceAnyManaOf(s)
            | Fp::TappedToPayForAbilitiesThisTurn(s)
            | Fp::BlockedBySubjectThisTurn(s)
            | Fp::DealtDamageToSubjectThisTurn(s) => {
                if !substitute_you_in_subject(s, target_player) {
                    return false;
                }
            }
            Fp::HistoricalBlockerZoneOwner {
                controlled,
                blocker,
            } => {
                if !substitute_you_in_subject(controlled, target_player)
                    || !substitute_you_in_subject(blocker, target_player)
                {
                    return false;
                }
            }
            Fp::CycledOrDiscardedThisTurn(p)
            | Fp::CastBeforeThisTurn(p)
            | Fp::PlayerStatComparison { reference: p, .. } => {
                if *p == PlayerRef::You {
                    *p = target_player;
                }
            }
            Fp::PlayerFilterCountComparison {
                filter, reference, ..
            } => {
                if *reference == PlayerRef::You {
                    *reference = target_player;
                }
                if !substitute_you_in_filter(filter, target_player) {
                    return false;
                }
            }
            Fp::ActivatedAbilityOnly
            | Fp::CouldNotAttack
            | Fp::IsSaddled
            | Fp::AssimilatedWithSelf
            | Fp::NotOnBattlefieldOrStack
            | Fp::ControlledByPlayerWhoLastChose(_)
            | Fp::NotInZone(_)
            | Fp::NameContains(_)
            | Fp::ExactCopyCount(_)
            | Fp::HasOneOfChosenNames
            | Fp::HasOtherChosenName => {}
            Fp::DealtDamageToPlayerThisCombat { player, .. } => {
                if *player == PlayerRef::You {
                    *player = target_player;
                }
            }
            Fp::AnyOfFilters(alts) => {
                for alt in alts {
                    if !substitute_you_in_filter(alt, target_player) {
                        return false;
                    }
                }
            }
            Fp::NotTargetedBy(inner) => {
                if !substitute_you_in_filter(inner, target_player) {
                    return false;
                }
            }
            Fp::OrAttractionVisit
            | Fp::IsCombined
            | Fp::NotPutOntoBattlefieldWithThisAbilityThisTurn
            | Fp::HasFlavorText(_)
            | Fp::OnTopOfLibrary
            | Fp::HasChosenWordInText { .. }
            | Fp::HasHalfFraction
            | Fp::HasArtBy(_)
            | Fp::ShareAnArtist
            | Fp::HasWatermark(_)
            | Fp::HasBorder(_)
            | Fp::HasChosenBorder
            | Fp::HasChosenRarity
            | Fp::IsWordy
            | Fp::HasInArt(_)
            | Fp::CollectorNumberEqualsChosenValue
            | Fp::IsHosted
            | Fp::IsHaunted
            | Fp::TargetsSinglePlayer
            | Fp::IsTargeted
            | Fp::HasReminderText
            | Fp::WithoutReminderText
            | Fp::HasRarity(_)
            | Fp::NameStartsWithChosenLetter
            | Fp::NameContainsChosenLetter
            | Fp::MostLinesInTextBox
            | Fp::OrEmblemOrGameplayTracker
            | Fp::BannedOrRestrictedInConstructed
            | Fp::HasChosenWordInTextBox
            | Fp::LongestNameAmong
            | Fp::ChosenLetterInFirstWordOfName
            | Fp::CreatureSize(_)
            | Fp::FacingInArt(_)
            | Fp::OnOtherSideOfSource
            | Fp::NameWordCountParity { .. }
            | Fp::NameBeginsWithLetterInChosenRange
            | Fp::Alliterative
            | Fp::Premium
            | Fp::NameBeginsWithSameLetterAsExiled
            | Fp::HasChosenSetExpansionSymbol
            | Fp::ChosenObjectInArt
            | Fp::DoesNotShareArtWithControlledPermanent
            | Fp::HotArt
            | Fp::ChosenCharacterInNameFlavorOrArt
            | Fp::HasHat { .. }
            | Fp::HasLegsAtLeast(_)
            | Fp::NameBeginsWithEitherChosenLetter
            | Fp::IdenticalManaCostToAttached
            | Fp::CurrentlyLegalInFormat(_)
            | Fp::InWinningDeckOfEvent(_)
            | Fp::IndicatedNumeralInCharacteristics
            | Fp::OfTypeShowingOnSource
            | Fp::StuckTogetherFormingSelf
            | Fp::InAnyGameVisibleFromSeat
            | Fp::WithChosenKeywordOrAbilityWord
            | Fp::WithChosenItemInArt
            | Fp::HasArtFeature(_)
            | Fp::DoesNotShareColorWithControllerClothing
            | Fp::CastByPlayerWearing { .. }
            | Fp::TouchedByPhysicalDie
            | Fp::TouchedByThrownCard
            | Fp::CompletelyCoveredByDroppedCards => {}
            Fp::SharesCompleteWordInNameWith(subj)
            | Fp::AdjacentTo(subj)
            | Fp::TouchedBy { source: subj, .. } => {
                if !substitute_you_in_subject(subj, target_player) {
                    return false;
                }
            }
            Fp::FirstAlphabeticallyAmong(f)
            | Fp::LowestCollectorNumberAmong(f)
            | Fp::RefersToInRulesText(f) => {
                if !substitute_you_in_filter(f, target_player) {
                    return false;
                }
            }
            Fp::FlavorTextLinesCount(v) => {
                if !substitute_you_in_value(v, target_player) {
                    return false;
                }
            }
            Fp::WordsInNameCount { count, .. } => {
                if !substitute_you_in_value(count, target_player) {
                    return false;
                }
            }
            Fp::CausedDieRoll { roller } => {
                if *roller == PlayerRef::You {
                    *roller = target_player;
                }
            }
            Fp::NameLetterCountCompare { reference, .. } => {
                if !substitute_you_in_subject(reference, target_player) {
                    return false;
                }
            }
            Fp::MatchesDeckChoiceSlot(_) | Fp::IsAttachedHost => {}
        }
    }
    true
}

fn effects_reference_exiler_of_it(effects: &[Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        Effect::Optional { actor, body } => {
            *actor == PlayerRef::ExilerOfIt || effects_reference_exiler_of_it(body)
        }
        Effect::MutatePlayer { player, .. } => *player == PlayerRef::ExilerOfIt,
        Effect::ScopedDuration { body, .. }
        | Effect::IfPrevious { body, .. }
        | Effect::Unless { body, .. }
        | Effect::ForEach { body, .. } => effects_reference_exiler_of_it(body),
        Effect::ZoneOp { actor, .. } => *actor == PlayerRef::ExilerOfIt,
        _ => false,
    })
}

fn substitute_you_in_subject(subj: &mut SubjectRef, target_player: PlayerRef) -> bool {
    let sub_player = |p: &mut PlayerRef| {
        if *p == PlayerRef::You {
            *p = target_player;
        }
    };
    match subj {
        SubjectRef::Player(p) | SubjectRef::HandOf(p) => {
            sub_player(p);
            true
        }
        SubjectRef::Group(f)
        | SubjectRef::All(f)
        | SubjectRef::Each(f)
        | SubjectRef::TargetObject { filter: f, .. } => substitute_you_in_filter(f, target_player),
        SubjectRef::Counted { filter, count } => {
            substitute_you_in_filter(filter, target_player)
                && substitute_you_in_value(&mut count.count, target_player)
        }
        SubjectRef::Compound(items) | SubjectRef::CompoundChoice { items, .. } => items
            .iter_mut()
            .all(|s| substitute_you_in_subject(s, target_player)),
        SubjectRef::PlayersDealtCombatDamageBy { player, source, .. } => {
            sub_player(player);
            substitute_you_in_filter(source, target_player)
        }
        SubjectRef::PlayerWhoControls { player, filter, .. } => {
            sub_player(player);
            substitute_you_in_filter(filter, target_player)
        }
        SubjectRef::OneOfThem(v) => substitute_you_in_value(v, target_player),
        SubjectRef::TopCardOf(zr) | SubjectRef::BottomCardOf(zr) => {
            if zr.owner == crate::v2::ir::ZoneOwner::You {
                zr.owner = player_to_zone_owner(target_player);
            }
            true
        }
        SubjectRef::SelfObject
        | SubjectRef::GrantingSource
        | SubjectRef::Anaphora(_)
        | SubjectRef::AnyTarget
        | SubjectRef::AnyTargetCounted { .. }
        | SubjectRef::TargetPlayer { .. }
        | SubjectRef::BothPairedCreatures
        | SubjectRef::AttackedPlayerOrPlaneswalker { .. }
        | SubjectRef::LastChosenCard
        | SubjectRef::ExiledCardsUsedToCraft
        | SubjectRef::DroppedCards
        | SubjectRef::ClosestPermanentPointedTo
        | SubjectRef::CardFromOutsideGame => true,
        SubjectRef::PlayerWithCondition { .. } | SubjectRef::TargetPlayersWithCondition { .. } => {
            false
        }
        SubjectRef::PlayerOtherThanController { player, of } => {
            sub_player(player);
            substitute_you_in_subject(of, target_player)
        }
        SubjectRef::LastDamageSourceController {
            source, recipient, ..
        } => {
            sub_player(recipient);
            substitute_you_in_filter(source, target_player)
        }
    }
}

fn substitute_you_in_effects(effects: &mut [Effect], target_player: PlayerRef) -> bool {
    let target_owner = player_to_zone_owner(target_player);
    let sub_player = |p: &mut PlayerRef| {
        if *p == PlayerRef::You {
            *p = target_player;
        }
    };
    let sub_owner = |o: &mut crate::v2::ir::ZoneOwner| {
        if *o == crate::v2::ir::ZoneOwner::You {
            *o = target_owner;
        }
    };
    for eff in effects.iter_mut() {
        match eff {
            Effect::ZoneOp {
                actor,
                op,
                subject,
                from,
                to,
                modifiers,
                except,
                count,
            } => {
                sub_player(actor);
                if let crate::v2::ir::ZoneOpKind::Exile {
                    counters: Some((_, cnt)),
                    ..
                } = op
                    && !substitute_you_in_value(cnt, target_player)
                {
                    return false;
                }
                if !substitute_you_in_subject(subject, target_player) {
                    return false;
                }
                for zr in from.iter_mut() {
                    sub_owner(&mut zr.owner);
                }
                if let Some(dest) = to {
                    sub_owner(&mut dest.owner);
                    if let Some(uc) = &mut dest.under_control {
                        sub_owner(uc);
                    }
                }
                if let Some(att) = &mut modifiers.attached_to
                    && !substitute_you_in_subject(att, target_player)
                {
                    return false;
                }
                if let Some(exc) = except
                    && !substitute_you_in_subject(exc, target_player)
                {
                    return false;
                }
                if let Some(cnt) = count
                    && !substitute_you_in_value(&mut cnt.count, target_player)
                {
                    return false;
                }
            }
            Effect::PromptChoice { chooser, kind } => {
                sub_player(chooser);
                match kind {
                    crate::v2::ir::ChoiceKind::ChooseObject(subj)
                    | crate::v2::ir::ChoiceKind::ChooseKeywordAndGrant { subject: subj, .. } => {
                        if !substitute_you_in_subject(subj, target_player) {
                            return false;
                        }
                    }
                    crate::v2::ir::ChoiceKind::ChooseCharacteristic(_) => {}
                    crate::v2::ir::ChoiceKind::ChooseBranch(branches)
                    | crate::v2::ir::ChoiceKind::VillainousChoice { options: branches } => {
                        if !branches
                            .iter_mut()
                            .all(|b| substitute_you_in_effects(b, target_player))
                        {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
            Effect::AdjustLife { player, amount, .. } => {
                sub_player(player);
                if !substitute_you_in_value(amount, target_player) {
                    return false;
                }
            }
            Effect::MutatePlayer {
                player, mutation, ..
            } => {
                sub_player(player);
                match mutation {
                    PlayerMutation::Action(_)
                    | PlayerMutation::AddMana(_)
                    | PlayerMutation::RollDie { .. }
                    | PlayerMutation::SkipNextStep(_)
                    | PlayerMutation::AdditionalLandPlay(_)
                    | PlayerMutation::AdditionalCombat { .. } => {}
                    PlayerMutation::GainCounters { count, .. }
                    | PlayerMutation::ScaledAction { amount: count, .. }
                    | PlayerMutation::Amass { amount: count, .. } => {
                        if !substitute_you_in_value(count, target_player) {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
            Effect::MutateObject {
                subject, mutation, ..
            } => {
                if !substitute_you_in_subject(subject, target_player) {
                    return false;
                }
                match mutation {
                    ObjectMutation::GainControl { controller } => sub_player(controller),
                    ObjectMutation::PutCounters { count, .. } => {
                        if !substitute_you_in_value(count, target_player) {
                            return false;
                        }
                    }
                    ObjectMutation::Tap
                    | ObjectMutation::Untap
                    | ObjectMutation::StateAction(_)
                    | ObjectMutation::GrantKeywords(_)
                    | ObjectMutation::RemoveKeywords(_)
                    | ObjectMutation::RemoveAllAbilities
                    | ObjectMutation::CantBeRegenerated
                    | ObjectMutation::BecomeColors { .. }
                    | ObjectMutation::BecomeCreatureTypes { .. }
                    | ObjectMutation::RetainTypes(_) => {}
                    _ => return false,
                }
            }
            Effect::CreateToken {
                controller,
                count,
                modifiers,
                ..
            } => {
                sub_player(controller);
                if !substitute_you_in_value(count, target_player) {
                    return false;
                }
                if let Some(att) = &mut modifiers.attached_to
                    && !substitute_you_in_subject(att, target_player)
                {
                    return false;
                }
            }
            Effect::Optional { actor, body } => {
                sub_player(actor);
                if !substitute_you_in_effects(body, target_player) {
                    return false;
                }
            }
            Effect::ScopedDuration { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ReflexiveTrigger(body) => {
                if !substitute_you_in_effects(body, target_player) {
                    return false;
                }
            }
            Effect::ForEach { over, body } => {
                let over_ok = match over {
                    ForEachDomain::Count(v) | ForEachDomain::EachUnitOfValue(v) => {
                        substitute_you_in_value(v, target_player)
                    }
                    ForEachDomain::Object(f)
                    | ForEachDomain::GraveyardWith(f)
                    | ForEachDomain::ColorAmong(f) => substitute_you_in_filter(f, target_player),
                    ForEachDomain::CardType => true,
                    _ => false,
                };
                if !over_ok || !substitute_you_in_effects(body, target_player) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// `[Then] <player> (does|do) the same` (`The Wedding of River Song`).
pub(super) fn try_expand_player_does_the_same(
    out: &mut Vec<Effect>,
    prev_start: usize,
    slice: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &crate::vocab::Vocabulary,
) -> bool {
    if prev_start >= out.len() {
        return false;
    }
    let mut ts = TokenStream::new(
        source,
        trim_trailing_period(slice),
        vocab,
        ParseStage::Effect,
    );
    if ts.eat_word("then") {
        let _ = ts.eat_comma();
    }
    let Ok(player) = try_parse(&mut ts, parse_player_ref) else {
        return false;
    };
    if !ts.eat_any_phrase(&[&["does", "the", "same"], &["do", "the", "same"]]) || !ts.is_eof() {
        return false;
    }
    let mut cloned = out[prev_start..].to_vec();
    if !substitute_you_in_effects(&mut cloned, player) {
        return false;
    }
    out.extend(cloned);
    true
}

/// Inline `, then do/does the same for ...`, `, then repeats this process for ...`,
/// `, +1/+1 if it has <kw>`, `, a card with <kw>`, and `, [and] so on for <kw_list>`
/// inside `parse_clause_seq`.
pub(super) fn try_parse_inline_do_same_or_repeat(
    ts: &mut TokenStream<'_>,
    prev_effects: &[Effect],
) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    let template = prev_effects.last()?;

    // 1. `<+P/+T> if it has <kw>` following a keyword-gated `ModifyPT` (`Akroma, Vision of Ixidor`)
    if let Effect::BranchCondition {
        condition: ConditionExpr::HasKeyword { subject, .. },
        then_body,
        ..
    } = template
        && let Some((p, t)) = ts.next_pt_mod()
        && ts.eat_phrase(&["if", "it", "has"])
        && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_spec)
    {
        let mut cloned_body = then_body.clone();
        for eff in &mut cloned_body {
            if let Effect::MutateObject {
                mutation:
                    ObjectMutation::ModifyPT {
                        power, toughness, ..
                    },
                ..
            } = eff
            {
                *power = p;
                *toughness = t;
            }
        }
        return Some(vec![Effect::BranchCondition {
            condition: ConditionExpr::HasKeyword {
                subject: subject.clone(),
                keyword: kw.kind,
            },
            then_body: cloned_body,
            else_body: Vec::new(),
        }]);
    }
    ts.restore(cp);

    // 2. `a card with <kw>` following `ChooseObject(Group(any_card + required_keywords))` (`Selective Adaptation`)
    if let Effect::PromptChoice {
        chooser,
        kind: crate::v2::ir::ChoiceKind::ChooseObject(SubjectRef::Group(prev_f)),
    } = template
        && prev_f.any_card
        && !prev_f.required_keywords.is_empty()
        && ts.eat_phrase(&["a", "card", "with"])
        && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_spec)
    {
        let mut flt = prev_f.as_ref().clone();
        flt.required_keywords = vec![kw.kind];
        return Some(vec![super::prompt_choice(
            *chooser,
            crate::v2::ir::ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(flt))),
        )]);
    }
    ts.restore(cp);

    // 3. `[and] so on for <kw_list>` (`Akroma, Vision of Ixidor`, `Selective Adaptation`)
    if ts.eat_any_phrase(&[&["and", "so", "on", "for"], &["so", "on", "for"]])
        && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
        && !kws.is_empty()
    {
        if let Effect::BranchCondition {
            condition: ConditionExpr::HasKeyword { subject, .. },
            then_body,
            ..
        } = template
        {
            return Some(
                kws.into_iter()
                    .map(|kw| Effect::BranchCondition {
                        condition: ConditionExpr::HasKeyword {
                            subject: subject.clone(),
                            keyword: kw.kind,
                        },
                        then_body: then_body.clone(),
                        else_body: Vec::new(),
                    })
                    .collect(),
            );
        }
        if let Effect::PromptChoice {
            chooser,
            kind: crate::v2::ir::ChoiceKind::ChooseObject(subj),
        } = template
        {
            let prev_f_opt = match subj {
                SubjectRef::Group(f) => Some(f.as_ref()),
                SubjectRef::Compound(items) | SubjectRef::CompoundChoice { items, .. } => {
                    match items.last() {
                        Some(SubjectRef::Group(f)) => Some(f.as_ref()),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(prev_f) = prev_f_opt
                && prev_f.any_card
                && !prev_f.required_keywords.is_empty()
            {
                return Some(
                    kws.into_iter()
                        .map(|kw| {
                            let mut flt = prev_f.clone();
                            flt.required_keywords = vec![kw.kind];
                            super::prompt_choice(
                                *chooser,
                                crate::v2::ir::ChoiceKind::ChooseObject(SubjectRef::Group(
                                    Box::new(flt),
                                )),
                            )
                        })
                        .collect(),
                );
            }
        }
        return Some(vec![Effect::SameIsTrueFor { keywords: kws }]);
    }
    ts.restore(cp);

    // 4. `(do|does) the same for <base_flt> with mana value(s) <N1>[, <N2>]* and <Nk>`
    //    (`Gruesome Menagerie`, `Queen Kayla bin-Kroog`)
    if ts.eat_any_phrase(&[
        &["do", "the", "same", "for"],
        &["does", "the", "same", "for"],
    ]) {
        let mv_cp = ts.checkpoint();
        let wmv_idx = find_phrase_index(ts.tokens, ts.pos, &["with", "mana", "values"])
            .or_else(|| find_phrase_index(ts.tokens, ts.pos, &["with", "mana", "value"]));
        if let Some(idx) = wmv_idx
            && idx > ts.pos
        {
            let mut flt_ts = ts.sub_stream(&ts.tokens[ts.pos..idx], ParseStage::Effect);
            if let Ok(base_flt) = try_parse(&mut flt_ts, parse_object_filter)
                && flt_ts.is_eof()
            {
                ts.commit_substream_eof(idx + 3, &flt_ts);
                let mut values = Vec::new();
                loop {
                    let vcp = ts.checkpoint();
                    if !values.is_empty() {
                        let had_comma = ts.eat_comma();
                        let had_and = ts.eat_word("and");
                        if !had_comma && !had_and {
                            ts.restore(vcp);
                            break;
                        }
                    }
                    if let Some(n) = ts.next_number(false) {
                        values.push(n);
                    } else {
                        ts.restore(vcp);
                        break;
                    }
                }
                if !values.is_empty() {
                    let mut expanded = Vec::with_capacity(values.len());
                    let mut all_ok = true;
                    for mv in values {
                        let mut step = vec![template.clone()];
                        if replace_mv_bound_in_effects(&mut step, &base_flt, mv) {
                            expanded.extend(step);
                        } else {
                            all_ok = false;
                            break;
                        }
                    }
                    if all_ok {
                        return Some(expanded);
                    }
                }
            }
        }
        ts.restore(mv_cp);
        // 5. `(do|does) the same for <flt1>[, <flt2>]*[,] and <fltk>` (`Estrid`, `Glimpse of Tomorrow`, `Warp World`)
        if let Some(filters) = parse_filter_list_for_repeat(ts) {
            let mut expanded = Vec::with_capacity(filters.len());
            let mut all_ok = true;
            for flt in &filters {
                let mut step = vec![template.clone()];
                if replace_filter_in_effects(&mut step, flt) {
                    expanded.extend(step);
                } else {
                    all_ok = false;
                    break;
                }
            }
            if all_ok {
                return Some(expanded);
            }
        }
    }
    ts.restore(cp);

    // 6. `(repeat|repeats) this process for <flt1>[, <flt2>]*[,] and <fltk>` (`Linessa, Zephyr Mage`)
    if ts.eat_any_phrase(&[
        &["repeats", "this", "process", "for"],
        &["repeat", "this", "process", "for"],
    ]) && let Some(filters) = parse_filter_list_for_repeat(ts)
    {
        let mut expanded = Vec::with_capacity(filters.len());
        let mut all_ok = true;
        for flt in &filters {
            let mut step = vec![template.clone()];
            if replace_filter_in_effects(&mut step, flt) {
                expanded.extend(step);
            } else {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            return Some(expanded);
        }
    }
    ts.restore(cp);
    None
}

/// `<prefix> equal to <val_a> or <val_b>, whichever is (greater|less)`
/// (`Prophet of the Scarab`, `Triumphant Chomp`, `Willowdusk, Essence Seer`).
pub(super) fn try_parse_whichever_is_greater_sentence(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<Effect>> {
    let rem = &ts.tokens[ts.pos..];
    if rem.len() < 7 {
        return None;
    }
    let tail_start = rem.len() - 4;
    let is_comma = matches!(rem[tail_start].kind, TokenKind::Comma);
    let is_whichever = matches!(
        rem[tail_start + 1].kind,
        TokenKind::Word(w) if w.eq_ignore_ascii_case("whichever")
    );
    let is_is = matches!(
        rem[tail_start + 2].kind,
        TokenKind::Word(w) if w.eq_ignore_ascii_case("is")
    );
    let is_greater = match rem[tail_start + 3].kind {
        TokenKind::Word(w) if w.eq_ignore_ascii_case("greater") => true,
        TokenKind::Word(w) if w.eq_ignore_ascii_case("less") => false,
        _ => return None,
    };
    if !is_comma || !is_whichever || !is_is {
        return None;
    }
    let eq_idx = find_phrase_index(ts.tokens, ts.pos, &["equal", "to"])?;
    let val_start = eq_idx + 2;
    let comma_abs = ts.pos + tail_start;
    if val_start >= comma_abs {
        return None;
    }
    for or_idx in (val_start + 1)..comma_abs {
        if !matches!(
            ts.tokens[or_idx].kind,
            TokenKind::Word(w) if w.eq_ignore_ascii_case("or")
        ) {
            continue;
        }
        let a_slice = &ts.tokens[val_start..or_idx];
        let b_slice = &ts.tokens[or_idx + 1..comma_abs];
        let mut a_ts = ts.sub_stream(a_slice, ParseStage::Effect);
        let mut b_ts = ts.sub_stream(b_slice, ParseStage::Effect);
        let Ok(val_a) = parse_value_expr(&mut a_ts) else {
            continue;
        };
        if !a_ts.is_eof() {
            continue;
        }
        let Ok(val_b) = parse_value_expr(&mut b_ts) else {
            continue;
        };
        if !b_ts.is_eof() {
            continue;
        }
        let prefix = &ts.tokens[ts.pos..val_start];
        let mut full_a = Vec::with_capacity(prefix.len() + a_slice.len());
        full_a.extend_from_slice(prefix);
        full_a.extend_from_slice(a_slice);
        let mut full_b = Vec::with_capacity(prefix.len() + b_slice.len());
        full_b.extend_from_slice(prefix);
        full_b.extend_from_slice(b_slice);
        let mut eff_a_ts = ts.sub_stream(&full_a, ParseStage::Effect);
        let mut eff_b_ts = ts.sub_stream(&full_b, ParseStage::Effect);
        if let Ok(eff_a) = parse_sentence_top(&mut eff_a_ts)
            && eff_a_ts.is_eof()
            && let Ok(eff_b) = parse_sentence_top(&mut eff_b_ts)
            && eff_b_ts.is_eof()
        {
            ts.commit_substream_eof(ts.tokens.len(), &eff_b_ts);
            return Some(vec![Effect::BranchCondition {
                condition: ConditionExpr::Compare {
                    lhs: Box::new(val_a),
                    op: if is_greater {
                        crate::ast::CompareOp::Ge
                    } else {
                        crate::ast::CompareOp::Le
                    },
                    rhs: Box::new(val_b),
                },
                then_body: eff_a,
                else_body: eff_b,
            }]);
        }
    }
    None
}

/// Parse `play/cast the top card of <zone> [dur]` (e.g. `Xanathar, Guild Kingpin`).
pub(super) fn try_parse_play_top_card_clause(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    let cast_only = if ts.eat_any_word(&["play", "plays"]) {
        false
    } else if ts.eat_any_word(&["cast", "casts"]) {
        true
    } else {
        return None;
    };
    if ts.eat_phrase(&["the", "top", "card", "of"])
        && let Ok(zref) = try_parse(ts, parse_zone_ref)
    {
        let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some(vec![apply_continuous(
            StaticAbility::ZoneCastPermission {
                player: actor,
                filter: None,
                subject: None,
                zone: Some(zref),
                mode: crate::v2::ir::CastPermissionMode::PlayFromZone {
                    top_only: true,
                    lands: !cast_only,
                    spells: true,
                },
                condition: None,
            },
            dur,
        )]);
    }
    ts.restore(cp);
    None
}

fn parse_sketch_art_feature(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ArtFeature> {
    use crate::v2::ir::ArtFeature;
    if ts.eat_word("wings") {
        Some(ArtFeature::Wings)
    } else if ts.eat_phrase(&["a", "sword"]) {
        Some(ArtFeature::Sword)
    } else if ts.eat_phrase(&["a", "shield"]) {
        Some(ArtFeature::Shield)
    } else if ts.eat_phrase(&["mean", "eyes"]) {
        Some(ArtFeature::MeanEyes)
    } else if ts.eat_word("horns") {
        Some(ArtFeature::Horns)
    } else if ts.eat_word("claws") {
        Some(ArtFeature::Claws)
    } else if ts.eat_word("fangs") {
        Some(ArtFeature::Fangs)
    } else if ts.eat_word("footwear") {
        Some(ArtFeature::Footwear)
    } else {
        None
    }
}
