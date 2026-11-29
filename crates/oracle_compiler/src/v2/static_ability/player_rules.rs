//! Player-headed static ability parsers for `v2`.

use crate::v2::cost::parse_cost_list;
use crate::v2::filter::{parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref};
use crate::v2::ir::{
    CastPermissionMode, ConditionExpr, FilterStaticKind, ObjectFilter, PlayerRef,
    PlayerRestrictionKind, RuleRestrictionKind, StaticAbility, StaticFlagKind, SubjectRef,
    SubjectStaticRule, VisibilityKind,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};

use super::cond_ext::parse_static_condition;
use super::{and_cond, merge_cond, parse_static_core, wrap_compound};

fn exile_zone() -> crate::v2::ir::ZoneRef {
    crate::v2::ir::ZoneRef {
        zone: crate::v2::ir::ZoneKind::Exile,
        owner: crate::v2::ir::ZoneOwner::Default,
    }
}

fn zone_cast_perm(
    player: PlayerRef,
    filter: Option<ObjectFilter>,
    zone: Option<crate::v2::ir::ZoneRef>,
    mode: CastPermissionMode,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    StaticAbility::ZoneCastPermission {
        player,
        filter,
        subject: None,
        zone,
        mode,
        condition,
    }
}

fn play_from_zone(
    player: PlayerRef,
    filter: Option<ObjectFilter>,
    zone: crate::v2::ir::ZoneRef,
    top_only: bool,
    lands: bool,
    spells: bool,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    zone_cast_perm(
        player,
        filter,
        Some(zone),
        CastPermissionMode::PlayFromZone {
            top_only,
            lands,
            spells,
        },
        condition,
    )
}

fn eat_each_turn_suffix(ts: &mut TokenStream<'_>) {
    let _ = ts.eat_any_phrase(&[
        &["on", "each", "of", "your", "turns"],
        &["on", "each", "of", "their", "turns"],
        &["during", "each", "of", "your", "turns"],
        &["during", "each", "of", "their", "turns"],
        &["each", "turn"],
    ]);
}

fn parse_optional_by_alt_cost(
    ts: &mut TokenStream<'_>,
    mode: &mut CastPermissionMode,
    allow_using_ability: bool,
) {
    if allow_using_ability && ts.eat_any_phrase(&[&["using", "their"], &["using", "its"]]) {
        let _ = ts.next_word();
        let _ = ts.eat_any_word(&["abilities", "ability"]);
    }
    if ts.eat_word("by") {
        let costs = parse_cost_list(ts).unwrap_or_default();
        let _ = ts.eat_in_addition_to_other_costs();
        if !costs.is_empty() {
            *mode = CastPermissionMode::AlternativeCost(costs);
        }
    }
}

fn parse_opening_hand_sentences(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{
        AnaphoraRef, CountSpec, Effect, EntryModifiers, LibraryPosition, SubjectRef, ValueExpr,
        ZoneDest, ZoneKind, ZoneOpKind, ZoneOwner,
    };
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
        let sl = &ts.tokens[start..end];
        let mut sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
        if let Ok(effs) = crate::v2::clause::parse_effect_sentence(&mut sub)
            && !effs.is_empty()
            && sub.is_eof()
        {
            out.extend(effs);
            ts.commit_substream_eof(end, &sub);
            let _ = ts.eat_period();
            continue;
        }
        // `<player> may put <subj> back on top of <library>`
        let mut sub2 = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
        if let Ok(actor) = try_parse(&mut sub2, parse_player_ref)
            && sub2.eat_phrase(&["may", "put"])
            && let Ok(subj) = try_parse(&mut sub2, crate::v2::filter::parse_subject_ref)
            && sub2.eat_phrase(&["back", "on", "top", "of"])
            && let Ok(z) = try_parse(&mut sub2, parse_zone_ref)
            && z.zone == ZoneKind::Library
            && sub2.is_eof()
        {
            out.push(Effect::Optional {
                actor,
                body: vec![Effect::ZoneOp {
                    actor,
                    op: ZoneOpKind::Move,
                    subject: subj,
                    from: Vec::new(),
                    to: Some(ZoneDest {
                        zone: ZoneKind::Library,
                        owner: z.owner,
                        library_position: Some(LibraryPosition::Top),
                        library_order: None,
                        under_control: None,
                    }),
                    modifiers: EntryModifiers::default(),
                    except: None,
                    count: Some(CountSpec {
                        count: ValueExpr::Const(1),
                        up_to: false,
                        any_number: false,
                    }),
                }],
            });
            ts.commit_substream_eof(end, &sub2);
            let _ = ts.eat_period();
            continue;
        }
        // `Exile the rest`
        let mut sub3 = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
        if sub3.eat_phrase(&["exile", "the", "rest"]) && sub3.is_eof() {
            out.push(Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
                subject: SubjectRef::Anaphora(AnaphoraRef::TheRest),
                from: Vec::new(),
                to: Some(ZoneDest {
                    zone: ZoneKind::Exile,
                    owner: ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                }),
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            });
            ts.commit_substream_eof(end, &sub3);
            let _ = ts.eat_period();
            continue;
        }
        ts.restore(cp);
        return None;
    }
    if out.is_empty() {
        ts.restore(cp);
        return None;
    }
    Some(out)
}

pub(super) fn parse_player_static_ability(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    // 0c. Player-headed static abilities (`You may look at the top card of ...`,
    //     `You may play lands and cast spells from ...`,
    //     `Each opponent can cast spells only any time they could cast a sorcery`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            // `<player> who ...` conditional player restrictions (`Ethersworn Canonist`, `Ward of Bones`)
            {
                let wcp = ts.checkpoint();
                if ts.eat_word("who") {
                    // `who has cast <flt> this turn can't cast additional <flt2>` (`Ethersworn Canonist`)
                    if ts.eat_phrase(&["has", "cast"])
                        && let Ok(flt1) = try_parse(ts, parse_object_filter)
                        && ts.eat_phrase(&["this", "turn", "can't", "cast", "additional"])
                        && let Ok(flt2) = try_parse(ts, parse_object_filter)
                    {
                        let cast_cond = ConditionExpr::PlayerTurnEvent {
                            player,
                            event: crate::v2::ir::TurnEventKind::SpellCast,
                            filter: Some(Box::new(flt1)),
                            min_count: 1,
                        };
                        return Ok(StaticAbility::CantCastSpellsMatching {
                            player,
                            filter: flt2,
                            condition: Some(and_cond(condition, cast_cond)),
                        });
                    }
                    ts.restore(wcp);
                    let _ = ts.eat_word("who");
                    // `who [has] cast a spell this turn can't attack with creatures` (`Angelic Arbiter`)
                    {
                        let ate_cast = ts.eat_any_phrase(&[
                            &["cast", "a", "spell", "this", "turn"],
                            &["has", "cast", "a", "spell", "this", "turn"],
                        ]);
                        if ate_cast {
                            let ctrl = match player {
                                PlayerRef::EachOpponent | PlayerRef::AnyOpponent => {
                                    Some(Some(crate::ast::ControllerRelation::Opponents))
                                }
                                PlayerRef::You => Some(Some(crate::ast::ControllerRelation::You)),
                                PlayerRef::EachPlayer | PlayerRef::AnyPlayer => Some(None),
                                _ => None,
                            };
                            if let Some(controller) = ctrl
                                && ts.eat_phrase(&["can't", "attack", "with", "creatures"])
                            {
                                return Ok(StaticAbility::RuleRestriction {
                                    subject: Some(SubjectRef::Each(Box::new(ObjectFilter {
                                        any_types: crate::ast::CardTypeMask::CREATURE,
                                        controller,
                                        ..Default::default()
                                    }))),
                                    rule: RuleRestrictionKind::CantAttackUnless(Box::new(
                                        ConditionExpr::Not(Box::new(
                                            ConditionExpr::PlayerTurnEvent {
                                                player: PlayerRef::ItsController,
                                                event: crate::v2::ir::TurnEventKind::SpellCast,
                                                filter: None,
                                                min_count: 1,
                                            },
                                        )),
                                    )),
                                    condition,
                                });
                            }
                        }
                    }
                    ts.restore(wcp);
                    let _ = ts.eat_word("who");
                    // `who attacked with a creature this turn can't cast spells` (`Angelic Arbiter`)
                    {
                        let ate_attacked =
                            ts.eat_phrase(&["attacked", "with", "a", "creature", "this", "turn"]);
                        if ate_attacked && ts.eat_phrase(&["can't", "cast", "spells"]) {
                            return Ok(StaticAbility::PlayerRestriction {
                                player,
                                restriction: PlayerRestrictionKind::CantCastSpells,
                                condition: Some(and_cond(
                                    condition,
                                    ConditionExpr::PlayerCheck {
                                        player,
                                        kind: crate::v2::ir::PlayerConditionKind::AttackedThisTurn,
                                    },
                                )),
                            });
                        }
                    }
                    ts.restore(wcp);
                    let _ = ts.eat_word("who");
                    // `who controls more <flt> than you can't (cast|play) <flt2> [. The same is true for <types>.]` (`Ward of Bones`)
                    if ts.eat_phrase(&["controls", "more"])
                        && let Ok(count_flt) = try_parse(ts, parse_object_filter)
                        && ts.eat_phrase(&["than", "you", "can't"])
                        && ts.eat_any_word(&["cast", "play"])
                        && let Ok(cast_flt) = try_parse(ts, parse_object_filter)
                    {
                        let more_cond = ConditionExpr::ControlsMoreThan {
                            player,
                            other: PlayerRef::You,
                            filter: Box::new(count_flt),
                        };
                        let mut parts = vec![StaticAbility::CantCastSpellsMatching {
                            player,
                            filter: cast_flt,
                            condition: Some(and_cond(condition.clone(), more_cond)),
                        }];
                        let scp = ts.checkpoint();
                        if ts.eat_period() && ts.eat_phrase(&["the", "same", "is", "true", "for"]) {
                            let mut extra_types = Vec::new();
                            while let Some(w) = ts.peek_word() {
                                if let Some(ct) =
                                    crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
                                {
                                    ts.next_word();
                                    extra_types.push(ct);
                                    let _ = ts.eat_comma();
                                    let _ = ts.eat_word("and");
                                } else {
                                    break;
                                }
                            }
                            if !extra_types.is_empty() {
                                for ct in extra_types {
                                    let cflt = ObjectFilter {
                                        any_types: ct,
                                        ..Default::default()
                                    };
                                    let sflt = ObjectFilter {
                                        any_types: ct,
                                        any_spell: true,
                                        ..Default::default()
                                    };
                                    let mc = ConditionExpr::ControlsMoreThan {
                                        player,
                                        other: PlayerRef::You,
                                        filter: Box::new(cflt),
                                    };
                                    parts.push(StaticAbility::CantCastSpellsMatching {
                                        player,
                                        filter: sflt,
                                        condition: Some(and_cond(condition.clone(), mc)),
                                    });
                                }
                            } else {
                                ts.restore(scp);
                            }
                        } else {
                            ts.restore(scp);
                        }
                        return Ok(wrap_compound(parts));
                    }
                }
                ts.restore(wcp);
            }
            // `<player> can cast no more than <N> spells each turn` (`Fires of Invention`)
            {
                let ncp = ts.checkpoint();
                if ts.eat_phrase(&["can", "cast", "no", "more", "than"])
                    && let Some(n) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
                    && ts.eat_phrase(&["spells", "each", "turn"])
                {
                    let cast_cond = ConditionExpr::PlayerTurnEvent {
                        player,
                        event: crate::v2::ir::TurnEventKind::SpellCast,
                        filter: None,
                        min_count: n,
                    };
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter: ObjectFilter {
                            any_spell: true,
                            ..Default::default()
                        },
                        condition: Some(and_cond(condition, cast_cond)),
                    });
                }
                ts.restore(ncp);
            }
            {
                let alt_cp = ts.checkpoint();
                let _ = ts.eat_word("may");
                if let Ok(costs) = try_parse(ts, parse_cost_list)
                    && ts.eat_any_phrase(&[
                        &["rather", "than", "pay"],
                        &["rather", "than", "paying"],
                    ])
                    && (ts.eat_any_phrase(&[
                        &["its", "mana", "cost"],
                        &["that", "spell's", "mana", "cost"],
                        &["this", "spell's", "mana", "cost"],
                    ]) || (ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"])))
                {
                    return Ok(StaticAbility::AlternativeCost(costs));
                }
                ts.restore(alt_cp);
            }
            // `You may activate equip abilities any time you could cast an instant.`
            {
                let eq_cp = ts.checkpoint();
                if player == PlayerRef::You && ts.eat_phrase(&["may", "activate", "equip"]) {
                    let plural = ts.eat_word("abilities");
                    if plural
                        && ts.eat_phrase(&["any", "time", "you", "could", "cast", "an", "instant"])
                    {
                        return Ok(zone_cast_perm(
                            PlayerRef::You,
                            Some(ObjectFilter {
                                is_ability: true,
                                required_keywords: vec![crate::v2::ir::KeywordKind::Equip],
                                ..Default::default()
                            }),
                            None,
                            CastPermissionMode::AsThoughFlash { extra_cost: None },
                            condition,
                        ));
                    }
                }
                ts.restore(eq_cp);
            }
            // `You may pay {0} rather than pay ...` (`Equip`, `Gavi`, `New Perspectives`, `Thick-Skinned Goblin`)
            {
                let eq_cp = ts.checkpoint();
                if player == PlayerRef::You
                    && ts.eat_phrase(&["may", "pay"])
                    && let Some(mc) = ts.eat_mana_cost()
                    && mc.symbols.as_slice() == [crate::v2::ir::ManaSymbol::Generic(0)]
                    && ts.eat_phrase(&["rather", "than", "pay"])
                {
                    if ts.eat_phrase(&["cycling", "costs"]) {
                        return Ok(zone_cast_perm(
                            PlayerRef::You,
                            Some(ObjectFilter {
                                is_ability: true,
                                required_keywords: vec![crate::v2::ir::KeywordKind::Cycling],
                                ..Default::default()
                            }),
                            None,
                            CastPermissionMode::WithoutPaying,
                            condition,
                        ));
                    }
                    if ts.eat_word("the") {
                        let sub_cp = ts.checkpoint();
                        if ts.eat_phrase(&["equip", "cost", "of", "the", "first"])
                            && ts.eat_word("equip")
                            && ts.eat_phrase(&["ability", "you", "activate"])
                        {
                            let your_turn_cond = if ts
                                .eat_phrase(&["during", "each", "of", "your", "turns"])
                                || ts.eat_phrase(&["on", "each", "of", "your", "turns"])
                            {
                                Some(ConditionExpr::Flag(
                                    crate::v2::ir::ConditionFlag::IsYourTurn,
                                ))
                            } else {
                                let _ = ts.eat_phrase(&["each", "turn"]);
                                None
                            };
                            return Ok(zone_cast_perm(
                                PlayerRef::You,
                                Some(ObjectFilter {
                                    is_ability: true,
                                    required_keywords: vec![crate::v2::ir::KeywordKind::Equip],
                                    ..Default::default()
                                }),
                                None,
                                CastPermissionMode::OncePerTurn {
                                    free: true,
                                    alt_cost: None,
                                },
                                merge_cond(condition, your_turn_cond),
                            ));
                        }
                        ts.restore(sub_cp);
                        if ts.eat_phrase(&["cycling", "cost", "of", "the", "first"])
                            && ts.eat_word("card")
                            && ts.eat_phrase(&["you", "cycle", "each", "turn"])
                        {
                            return Ok(zone_cast_perm(
                                PlayerRef::You,
                                Some(ObjectFilter {
                                    is_ability: true,
                                    required_keywords: vec![crate::v2::ir::KeywordKind::Cycling],
                                    ..Default::default()
                                }),
                                None,
                                CastPermissionMode::OncePerTurn {
                                    free: true,
                                    alt_cost: None,
                                },
                                condition,
                            ));
                        }
                        ts.restore(sub_cp);
                        if ts.eat_phrase(&["echo", "cost", "for"])
                            && ts.eat_word("permanents")
                            && ts.eat_phrase(&["you", "control"])
                        {
                            return Ok(zone_cast_perm(
                                PlayerRef::You,
                                Some(ObjectFilter {
                                    any_permanent: true,
                                    controller: Some(crate::ast::ControllerRelation::You),
                                    required_keywords: vec![crate::v2::ir::KeywordKind::Echo],
                                    ..Default::default()
                                }),
                                None,
                                CastPermissionMode::WithoutPaying,
                                condition,
                            ));
                        }
                    }
                }
                ts.restore(eq_cp);
            }
            if player == PlayerRef::You
                && ts.eat_phrase(&["may", "reveal"])
                && ts.eat_tilde()
                && ts.eat_phrase(&["from", "your", "opening", "hand"])
            {
                let _ = ts.eat_period();
                if ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
                    let oh_cp = ts.checkpoint();
                    // `at the beginning of [your] first upkeep, <sentences>` (`Devourer of Destiny`)
                    if ts.eat_phrase(&["at", "the", "beginning", "of"]) {
                        let owner = if ts.eat_phrase(&["your", "first", "upkeep"]) {
                            Some(crate::v2::ir::StepOwner::YourNext)
                        } else if ts.eat_phrase(&["the", "first", "upkeep"]) {
                            Some(crate::v2::ir::StepOwner::Next)
                        } else {
                            None
                        };
                        if let Some(owner) = owner
                            && ts.eat_comma()
                            && let Some(body) = parse_opening_hand_sentences(ts)
                        {
                            return Ok(StaticAbility::RevealOpeningHand {
                                effect: vec![crate::v2::ir::Effect::DelayedTrigger {
                                    trigger: crate::v2::ir::DelayedTriggerKind::Step {
                                        step: crate::ast::TurnStepAst::Upkeep,
                                        owner,
                                    },
                                    body,
                                }],
                            });
                        }
                    }
                    ts.restore(oh_cp);
                    if let Some(effs) = parse_opening_hand_sentences(ts) {
                        return Ok(StaticAbility::RevealOpeningHand { effect: effs });
                    }
                }
            }
            if player == PlayerRef::You
                && ts.eat_phrase(&["don't", "lose", "the", "game", "for", "having"])
                && ts.next_number(false) == Some(0)
                && ts.eat_phrase(&["or", "less", "life"])
            {
                return Ok(StaticAbility::GlobalFlag(
                    StaticFlagKind::DontLoseForZeroLife,
                ));
            }
            if player == PlayerRef::You && ts.eat_phrase(&["can't", "lose", "the", "game"]) {
                let first = StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::CantLoseGame,
                    condition: condition.clone(),
                };
                if ts.eat_phrase(&["and", "your", "opponents", "can't", "win", "the", "game"]) {
                    return Ok(StaticAbility::Compound(vec![
                        first,
                        StaticAbility::PlayerRestriction {
                            player: PlayerRef::EachOpponent,
                            restriction: PlayerRestrictionKind::CantWinGame,
                            condition,
                        },
                    ]));
                }
                return Ok(first);
            }
            if player == PlayerRef::You && ts.eat_phrase(&["have", "no", "maximum", "hand", "size"])
            {
                let first = StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::NoMaxHandSize,
                    condition,
                };
                if ts.eat_phrase(&["and", "don't", "lose", "the", "game", "for", "having"])
                    && ts.next_number(false) == Some(0)
                    && ts.eat_phrase(&["or", "less", "life"])
                {
                    return Ok(StaticAbility::Compound(vec![
                        first,
                        StaticAbility::GlobalFlag(StaticFlagKind::DontLoseForZeroLife),
                    ]));
                }
                return Ok(first);
            }
            // `You may <cost> rather than pay this spell's/~'s mana cost` OR `... rather than pay the mana cost for <flt>`
            {
                let alt_cp = ts.checkpoint();
                if player == PlayerRef::You
                    && ts.eat_word("may")
                    && let Ok(costs) = try_parse(ts, parse_cost_list)
                    && ts.eat_phrase(&["rather", "than", "pay"])
                {
                    if ts.eat_phrase(&["this", "spell's", "mana", "cost"]) {
                        return Ok(StaticAbility::AlternativeCost(costs));
                    }
                    if ts.eat_tilde() && ts.eat_word("'s") {
                        if ts.eat_phrase(&["mana", "cost"]) {
                            return Ok(StaticAbility::AlternativeCost(costs));
                        }
                        if let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                            && ts.eat_word("cost")
                        {
                            return Ok(StaticAbility::ZoneCastPermission {
                                player: PlayerRef::You,
                                filter: Some(ObjectFilter {
                                    is_ability: true,
                                    required_keywords: vec![kw],
                                    ..Default::default()
                                }),
                                subject: Some(SubjectRef::SelfObject),
                                zone: None,
                                mode: CastPermissionMode::AlternativeCost(costs),
                                condition,
                            });
                        }
                    }
                    if ts.eat_phrase(&["the", "mana", "cost", "for"])
                        && let Ok(filter) = try_parse(ts, parse_object_filter)
                    {
                        return Ok(zone_cast_perm(
                            PlayerRef::You,
                            Some(filter),
                            None,
                            CastPermissionMode::AlternativeCost(costs),
                            condition,
                        ));
                    }
                }
                ts.restore(alt_cp);
            }
            {
                let asgn_cp = ts.checkpoint();
                if ts.eat_phrase(&["may", "have"])
                    && let Ok(subj) = try_parse(ts, parse_subject_ref)
                    && ts.eat_any_phrase(&[
                        &[
                            "assign", "its", "combat", "damage", "as", "though", "it", "weren't",
                            "blocked",
                        ],
                        &[
                            "assign", "his", "combat", "damage", "as", "though", "he", "weren't",
                            "blocked",
                        ],
                        &[
                            "assign", "her", "combat", "damage", "as", "though", "she", "weren't",
                            "blocked",
                        ],
                    ])
                {
                    return Ok(StaticAbility::SubjectRule {
                        subject: subj,
                        rule: SubjectStaticRule::AssignDamageAsUnblocked,
                        condition,
                    });
                }
                ts.restore(asgn_cp);
            }
            let mcp = ts.checkpoint();
            if player == PlayerRef::You
                && ts.eat_phrase(&["may", "exert"])
                && ts.eat_tilde()
                && ts.eat_phrase(&["as", "it", "attacks"])
            {
                return Ok(StaticAbility::GlobalFlag(StaticFlagKind::MayExertOnAttack));
            }
            ts.restore(mcp);
            if player == PlayerRef::You
                && ts.eat_phrase(&["may", "choose", "not", "to", "untap"])
                && ts.eat_tilde()
                && ts.eat_phrase(&["during", "your", "untap", "step"])
            {
                return Ok(StaticAbility::SubjectRule {
                    subject: SubjectRef::SelfObject,
                    rule: SubjectStaticRule::MayNotUntap,
                    condition,
                });
            }
            ts.restore(mcp);
            if ts.eat_phrase(&["may", "look", "at"])
                && {
                    let _ = ts.eat_word("the");
                    let _ = ts.eat_word("face-down");
                    ts.eat_phrase(&["cards", "exiled", "with"])
                }
                && ts.eat_tilde()
            {
                return Ok(StaticAbility::VisibilityRule {
                    player,
                    kind: VisibilityKind::LookAtExiledWithSelf,
                });
            }
            ts.restore(mcp);
            // `Each player may look at cards they exiled with ~[, and ...]`
            if ts.eat_phrase(&["may", "look", "at", "cards", "they", "exiled", "with"])
                && ts.eat_tilde()
            {
                let first = StaticAbility::VisibilityRule {
                    player,
                    kind: VisibilityKind::LookAtExiledWithSelf,
                };
                let ccp = ts.checkpoint();
                if ts.eat_comma()
                    && ts.eat_word("and")
                    && let Ok(second) = try_parse(ts, |t| parse_static_core(t, condition.clone()))
                {
                    return Ok(StaticAbility::Compound(vec![first, second]));
                }
                ts.restore(ccp);
                return Ok(first);
            }
            ts.restore(mcp);
            if ts.eat_any_phrase(&[
                &["don't", "lose", "unspent"],
                &["doesn't", "lose", "unspent"],
            ]) {
                let mut colors = crate::ast::ColorMask::EMPTY;
                while let Some(w) = ts.peek_word() {
                    if let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase()) {
                        ts.next_word();
                        colors = colors.union(c);
                        let _ = ts.eat_comma();
                        let _ = ts.eat_any_word(&["and", "or"]);
                    } else {
                        break;
                    }
                }
                if ts.eat_phrase(&["mana", "as", "steps", "and", "phases", "end"]) {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::DontLoseUnspentMana(colors),
                        condition,
                    });
                }
            }
            ts.restore(mcp);
            if ts.eat_any_phrase(&[
                &["play", "with", "their", "hands", "revealed"],
                &["plays", "with", "their", "hand", "revealed"],
                &["play", "with", "your", "hand", "revealed"],
            ]) {
                return Ok(StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::PlaysWithHandRevealed,
                    condition,
                });
            }
            if ts.eat_any_phrase(&[
                &[
                    "play",
                    "with",
                    "the",
                    "top",
                    "card",
                    "of",
                    "their",
                    "libraries",
                    "revealed",
                ],
                &[
                    "plays", "with", "the", "top", "card", "of", "their", "library", "revealed",
                ],
                &[
                    "play", "with", "the", "top", "card", "of", "your", "library", "revealed",
                ],
            ]) {
                return Ok(StaticAbility::VisibilityRule {
                    player,
                    kind: VisibilityKind::PlayWithTopRevealed,
                });
            }
            {
                let mcp = ts.checkpoint();
                if ts.eat_phrase(&["can't", "cast", "more", "than", "one", "spell"]) {
                    let _ = ts.eat_phrase(&["this", "way"]);
                    if ts.eat_phrase(&["each", "turn"]) {
                        return Ok(StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantCastMoreThanOnePerTurn,
                            condition,
                        });
                    }
                }
                ts.restore(mcp);
            }
            {
                let ecp = ts.checkpoint();
                if ts.eat_phrase(&["can't", "cast"])
                    && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
                    && ts.eat_phrase(&["during", "your", "first"])
                {
                    let max_turn = if ts.eat_comma()
                        && ts.eat_word("second")
                        && ts.eat_comma()
                        && ts.eat_phrase(&["or", "third", "turns"])
                    {
                        Some(3u8)
                    } else if ts.eat_phrase(&["or", "second", "turns"]) {
                        Some(2u8)
                    } else if ts.eat_word("turn") {
                        Some(1u8)
                    } else {
                        None
                    };
                    if let Some(max_turn) = max_turn
                        && ts.eat_phrase(&["of", "the", "game"])
                    {
                        return Ok(StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantCastDuringEarlyTurns {
                                max_turn,
                            },
                            condition,
                        });
                    }
                }
                ts.restore(ecp);
            }
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["can't", "cast"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    return Ok(StaticAbility::RuleRestriction {
                        subject: Some(SubjectRef::Group(Box::new(flt))),
                        rule: RuleRestrictionKind::CantBeCast,
                        condition,
                    });
                }
                ts.restore(ccp);
            }
            if ts.eat_phrase(&["may", "look", "at", "the", "top", "card", "of"]) {
                let library = parse_zone_ref(ts)?;
                let _ = ts.eat_phrase(&["any", "time"]);
                let first = StaticAbility::VisibilityRule {
                    player,
                    kind: VisibilityKind::LookAtTop(library),
                };
                let ccp = ts.checkpoint();
                if ts.eat_comma() && ts.eat_word("and") {
                    if let Ok(second) = try_parse(ts, |t| parse_static_core(t, condition.clone())) {
                        return Ok(StaticAbility::Compound(vec![first, second]));
                    }
                    ts.restore(ccp);
                }
                return Ok(first);
            }
            if ts.eat_phrase(&["may", "play", "an", "additional", "land"]) {
                eat_each_turn_suffix(ts);
                return Ok(StaticAbility::AdditionalLandPlayStatic { player, extra: 1 });
            }
            {
                let alcp = ts.checkpoint();
                if ts.eat_phrase(&["may", "play"])
                    && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                    && ts.eat_phrase(&["additional", "lands"])
                {
                    eat_each_turn_suffix(ts);
                    return Ok(StaticAbility::AdditionalLandPlayStatic { player, extra: n });
                }
                ts.restore(alcp);
            }
            {
                let plself = ts.checkpoint();
                if ts.eat_phrase(&["may", "play"]) && ts.eat_tilde() && ts.eat_word("from") {
                    let top_only = ts.eat_phrase(&["the", "top", "of"]);
                    if let Ok(zone) = try_parse(ts, parse_zone_ref) {
                        return Ok(play_from_zone(
                            player, None, zone, top_only, true, true, condition,
                        ));
                    }
                }
                ts.restore(plself);
            }
            {
                let plflt = ts.checkpoint();
                if ts.eat_phrase(&["may", "play", "the", "top", "card", "of"])
                    && let Ok(zone) = try_parse(ts, parse_zone_ref)
                {
                    return Ok(play_from_zone(
                        player, None, zone, true, true, true, condition,
                    ));
                }
                ts.restore(plflt);
                if ts.eat_phrase(&["may", "play"])
                    && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                {
                    if ts.eat_word("from") {
                        let top_only = ts.eat_phrase(&["the", "top", "of"]);
                        if let Ok(zone) = try_parse(ts, parse_zone_ref) {
                            return Ok(play_from_zone(
                                player,
                                Some(flt),
                                zone,
                                top_only,
                                true,
                                false,
                                condition,
                            ));
                        }
                    } else if let Some(zone) = flt.zones.pop() {
                        return Ok(play_from_zone(
                            player,
                            Some(flt),
                            zone,
                            false,
                            true,
                            false,
                            condition,
                        ));
                    }
                }
                ts.restore(plflt);
            }
            {
                let actcp = ts.checkpoint();
                if player == PlayerRef::You && ts.eat_phrase(&["may", "activate"]) {
                    let wrap_loyalty = |cond: Option<ConditionExpr>| match cond {
                        Some(c) => StaticAbility::Conditional {
                            condition: c,
                            inner: Box::new(StaticAbility::GlobalFlag(
                                StaticFlagKind::LoyaltyAsInstant,
                            )),
                        },
                        None => StaticAbility::GlobalFlag(StaticFlagKind::LoyaltyAsInstant),
                    };
                    if ts.eat_phrase(&["loyalty", "abilities", "of"])
                        && (ts.eat_tilde() || try_parse(ts, parse_object_filter).is_ok())
                    {
                        let _ = ts.eat_phrase(&["on", "any", "player's", "turn"]);
                        if ts.eat_phrase(&["any", "time", "you", "could", "cast", "an", "instant"])
                        {
                            return Ok(wrap_loyalty(condition));
                        }
                    }
                    ts.restore(actcp);
                    let _ = ts.eat_phrase(&["may", "activate"]);
                    if ts.eat_tilde()
                        && ts.eat_phrase(&["'s", "loyalty", "abilities", "any", "time"])
                        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
                        && ts.eat_phrase(&["could", "cast", "an", "instant"])
                    {
                        return Ok(wrap_loyalty(condition));
                    }
                }
                ts.restore(actcp);
                if ts.eat_phrase(&["may", "pay"])
                    && let Some(mc) = ts.eat_mana_cost()
                    && ts.eat_phrase(&["to", "cast"])
                    && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
                {
                    return Ok(StaticAbility::AlternativeCost(vec![
                        crate::v2::ir::Cost::Mana(mc),
                    ]));
                }
                ts.restore(actcp);
                if condition.is_none()
                    && ts.eat_phrase(&["may", "activate", "abilities", "of"])
                    && let Ok(mut filter) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["as", "though", "those", "creatures", "had", "haste"])
                {
                    let player_ok = match player {
                        PlayerRef::EachPlayer => true,
                        PlayerRef::You
                            if filter.controller.is_none()
                                || filter.controller
                                    == Some(crate::ast::ControllerRelation::You) =>
                        {
                            filter.controller = Some(crate::ast::ControllerRelation::You);
                            true
                        }
                        _ => false,
                    };
                    if player_ok {
                        return Ok(StaticAbility::FilterRule {
                            filter,
                            kind: FilterStaticKind::ActivateAbilitiesAsHaste,
                        });
                    }
                }
                ts.restore(actcp);
            }
            {
                let spcp = ts.checkpoint();
                let spend_matched = (ts.eat_phrase(&["may", "spend", "mana", "as", "though"])
                    && ts.eat_any_phrase(&[
                        &["it", "were", "mana", "of", "any", "color"],
                        &["it", "were", "mana", "of", "any", "type"],
                    ]))
                    || ts.eat_any_phrase(&[
                        &["can", "spend", "mana", "of", "any", "type"],
                        &["can", "spend", "mana", "of", "any", "color"],
                    ]);
                if condition.is_none() && spend_matched {
                    // `to pay the activation costs of ~'s abilities` (`Manascape Refractor`)
                    if ts.eat_phrase(&["to", "pay", "the", "activation", "costs", "of"])
                        && ts.eat_tilde()
                        && ts.eat_phrase(&["'s", "abilities"])
                    {
                        return Ok(StaticAbility::FilterRule {
                            filter: ObjectFilter {
                                predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                                ..Default::default()
                            },
                            kind: FilterStaticKind::SpendManaAsAnyColorForAbilities,
                        });
                    }
                    // `to activate those abilities` (`Drana and Linvala`)
                    if ts.eat_phrase(&["to", "activate", "those", "abilities"]) {
                        return Ok(StaticAbility::FilterRule {
                            filter: ObjectFilter {
                                is_ability: true,
                                ..Default::default()
                            },
                            kind: FilterStaticKind::SpendManaAsAnyColorForAbilities,
                        });
                    }
                    let kind_opt = if ts.eat_phrase(&["to", "cast"]) {
                        Some(FilterStaticKind::SpendManaAsAnyColor)
                    } else if ts.eat_phrase(&["to", "activate", "abilities", "of"]) {
                        Some(FilterStaticKind::SpendManaAsAnyColorForAbilities)
                    } else {
                        None
                    };
                    if let Some(kind) = kind_opt {
                        let spell_filter = if kind == FilterStaticKind::SpendManaAsAnyColor
                            && (ts.eat_any_phrase(&[&["those", "spells"], &["that", "spell"]])
                                || ts.eat_word("it"))
                        {
                            Some(ObjectFilter {
                                any_spell: true,
                                ..Default::default()
                            })
                        } else {
                            try_parse(ts, parse_object_filter).ok()
                        };
                        if let Some(mut filter) = spell_filter {
                            let player_ok = match player {
                                PlayerRef::EachPlayer => true,
                                PlayerRef::You
                                    if filter.controller.is_none()
                                        || filter.controller
                                            == Some(crate::ast::ControllerRelation::You) =>
                                {
                                    filter.controller = Some(crate::ast::ControllerRelation::You);
                                    true
                                }
                                _ => false,
                            };
                            if player_ok {
                                let first = StaticAbility::FilterRule { filter, kind };
                                // Optional `or to activate abilities of <flt2>` (`Nathan Drake, Treasure Hunter`)
                                let ocp = ts.checkpoint();
                                if kind == FilterStaticKind::SpendManaAsAnyColor
                                    && ts.eat_phrase(&["or", "to", "activate", "abilities", "of"])
                                    && let Ok(act_flt) = try_parse(ts, parse_object_filter)
                                {
                                    return Ok(StaticAbility::Compound(vec![
                                        first,
                                        StaticAbility::FilterRule {
                                            filter: act_flt,
                                            kind: FilterStaticKind::SpendManaAsAnyColorForAbilities,
                                        },
                                    ]));
                                }
                                ts.restore(ocp);
                                return Ok(first);
                            }
                        }
                    } else if kind_opt.is_none()
                        && (ts.is_eof()
                            || (ts.peek().is_some_and(|t| {
                                matches!(t.kind, crate::v2::lexer::TokenKind::Period)
                            }) && ts.pos + 1 >= ts.tokens.len()))
                        && matches!(player, PlayerRef::You | PlayerRef::EachPlayer)
                    {
                        let filter = ObjectFilter {
                            controller: (player == PlayerRef::You)
                                .then_some(crate::ast::ControllerRelation::You),
                            ..Default::default()
                        };
                        return Ok(StaticAbility::FilterRule {
                            filter,
                            kind: FilterStaticKind::SpendManaAsAnyColor,
                        });
                    }
                }
                ts.restore(spcp);
            }
            {
                let pland_cp = ts.checkpoint();
                if ts.eat_any_phrase(&[
                    &["may", "play", "lands", "and", "cast"],
                    &["may", "play", "a", "land", "and", "cast"],
                    &["may", "play", "a", "land", "or", "cast"],
                ]) {
                    let mut absorbed_from_zone = false;
                    let spell_flt = if ts
                        .eat_any_phrase(&[&["spells", "from"], &["a", "spell", "from"]])
                    {
                        Some(None)
                    } else {
                        let s_cp = ts.checkpoint();
                        if let Ok(mut sf) = try_parse(ts, parse_object_filter) {
                            if ts.eat_word("from") {
                                Some(Some(sf))
                            } else if sf
                                .flags
                                .contains(crate::v2::ir::FilterFlags::EXILED_WITH_SELF)
                                || !sf.zones.is_empty()
                                || sf.predicates.iter().any(|p| {
                                    matches!(
                                        p,
                                        crate::v2::ir::FilterPredicate::AmongPriorCards
                                            | crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                                                crate::v2::ir::PriorActionKind::ExiledThisWay
                                            )
                                    )
                                })
                                || ts.peek_phrase(&["that", "have"])
                            {
                                let hcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "have"])
                                    && let Ok(kind) =
                                        try_parse(ts, crate::v2::filter::parse_counter_kind)
                                    && ts.eat_any_word(&["counter", "counters"])
                                    && ts.eat_phrase(&["on", "them"])
                                {
                                    sf.predicates
                                        .push(crate::v2::ir::FilterPredicate::HasCounterKind(kind));
                                } else {
                                    ts.restore(hcp);
                                }
                                absorbed_from_zone = true;
                                Some(Some(sf))
                            } else {
                                ts.restore(s_cp);
                                None
                            }
                        } else {
                            ts.restore(s_cp);
                            None
                        }
                    };
                    if let Some(mut spell_flt) = spell_flt {
                        if absorbed_from_zone {
                            let zone = spell_flt
                                .as_mut()
                                .and_then(|f| f.zones.pop())
                                .unwrap_or_else(exile_zone);
                            return Ok(play_from_zone(
                                player, spell_flt, zone, false, true, true, condition,
                            ));
                        }
                        if ts.eat_any_phrase(&[
                            &["among", "cards", "exiled", "with"],
                            &["among", "cards", "you", "own", "exiled", "with"],
                            &["among", "cards", "they", "exiled", "with"],
                        ]) && ts.eat_tilde()
                        {
                            let _ = ts.eat_phrase(&["this", "turn"]);
                            let mut exiled_flt = spell_flt.unwrap_or_default();
                            exiled_flt.flags = exiled_flt
                                .flags
                                .union(crate::v2::ir::FilterFlags::EXILED_WITH_SELF);
                            let base = play_from_zone(
                                player,
                                Some(exiled_flt),
                                exile_zone(),
                                false,
                                true,
                                true,
                                condition,
                            );
                            let sc_cp = ts.checkpoint();
                            if ts.eat_comma()
                                && ts.eat_word("and")
                                && let Ok(spend_player) = try_parse(ts, parse_player_ref)
                                && ts.eat_phrase(&["may", "spend", "mana", "as", "though"])
                                && ts.eat_any_phrase(&[
                                    &["it", "were", "mana", "of", "any", "color"],
                                    &["it", "were", "mana", "of", "any", "type"],
                                ])
                                && ts.eat_phrase(&["to", "cast"])
                                && ts.eat_any_phrase(&[
                                    &["that", "spell"],
                                    &["those", "spells"],
                                    &["them"],
                                ])
                            {
                                let ctrl = match (player, spend_player) {
                                    (PlayerRef::You, _) | (_, PlayerRef::You) => {
                                        Some(crate::ast::ControllerRelation::You)
                                    }
                                    (PlayerRef::ActivePlayer, _) | (_, PlayerRef::ActivePlayer) => {
                                        Some(crate::ast::ControllerRelation::ActivePlayer)
                                    }
                                    (PlayerRef::ThatPlayer, _) | (_, PlayerRef::ThatPlayer) => {
                                        Some(crate::ast::ControllerRelation::ThatPlayer)
                                    }
                                    _ => None,
                                };
                                return Ok(StaticAbility::Compound(vec![
                                    base,
                                    StaticAbility::FilterRule {
                                        filter: ObjectFilter {
                                            any_spell: true,
                                            controller: ctrl,
                                            flags: crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                                            ..Default::default()
                                        },
                                        kind: FilterStaticKind::SpendManaAsAnyColor,
                                    },
                                ]));
                            }
                            ts.restore(sc_cp);
                            return Ok(base);
                        }
                        if ts.eat_phrase(&["among", "those", "cards"]) {
                            return Ok(play_from_zone(
                                player,
                                spell_flt,
                                exile_zone(),
                                false,
                                true,
                                true,
                                condition,
                            ));
                        }
                        if ts.eat_phrase(&["among", "cards", "you", "exiled"]) {
                            let mut final_flt = spell_flt;
                            let hcp = ts.checkpoint();
                            if ts.eat_phrase(&["that", "have"])
                                && let Ok(kind) =
                                    try_parse(ts, crate::v2::filter::parse_counter_kind)
                                && ts.eat_any_word(&["counter", "counters"])
                                && ts.eat_phrase(&["on", "them"])
                            {
                                let mut f = final_flt.unwrap_or_default();
                                f.predicates
                                    .push(crate::v2::ir::FilterPredicate::HasCounterKind(kind));
                                final_flt = Some(f);
                            } else {
                                ts.restore(hcp);
                            }
                            let mut spend_flt = final_flt.clone().unwrap_or_else(|| ObjectFilter {
                                any_spell: true,
                                ..Default::default()
                            });
                            if spend_flt.zones.is_empty() {
                                spend_flt.zones.push(exile_zone());
                            }
                            let base = play_from_zone(
                                player,
                                final_flt,
                                exile_zone(),
                                false,
                                true,
                                true,
                                condition,
                            );
                            let sc_cp = ts.checkpoint();
                            if ts.eat_comma()
                                && ts.eat_word("and")
                                && let Ok(spend_player) = try_parse(ts, parse_player_ref)
                                && ts.eat_phrase(&["may", "spend", "mana", "as", "though"])
                                && ts.eat_any_phrase(&[
                                    &["it", "were", "mana", "of", "any", "color"],
                                    &["it", "were", "mana", "of", "any", "type"],
                                ])
                                && ts.eat_phrase(&["to", "cast"])
                                && ts.eat_any_phrase(&[
                                    &["that", "spell"],
                                    &["those", "spells"],
                                    &["them"],
                                ])
                            {
                                spend_flt.controller = match (player, spend_player) {
                                    (PlayerRef::You, _) | (_, PlayerRef::You) => {
                                        Some(crate::ast::ControllerRelation::You)
                                    }
                                    (PlayerRef::ActivePlayer, _) | (_, PlayerRef::ActivePlayer) => {
                                        Some(crate::ast::ControllerRelation::ActivePlayer)
                                    }
                                    (PlayerRef::ThatPlayer, _) | (_, PlayerRef::ThatPlayer) => {
                                        Some(crate::ast::ControllerRelation::ThatPlayer)
                                    }
                                    _ => None,
                                };
                                return Ok(StaticAbility::Compound(vec![
                                    base,
                                    StaticAbility::FilterRule {
                                        filter: spend_flt,
                                        kind: FilterStaticKind::SpendManaAsAnyColor,
                                    },
                                ]));
                            }
                            ts.restore(sc_cp);
                            return Ok(base);
                        }
                        if ts.eat_word("among")
                            && let Ok(mut among_flt) = try_parse(ts, parse_object_filter)
                        {
                            let zone = among_flt.zones.pop().unwrap_or_else(exile_zone);
                            return Ok(play_from_zone(
                                player,
                                spell_flt.or(Some(among_flt)),
                                zone,
                                false,
                                true,
                                true,
                                condition,
                            ));
                        }
                        let top_only = ts.eat_phrase(&["the", "top", "of"]);
                        if let Ok(zone) = try_parse(ts, parse_zone_ref) {
                            return Ok(play_from_zone(
                                player, spell_flt, zone, top_only, true, true, condition,
                            ));
                        }
                    }
                }
                ts.restore(pland_cp);
            }
            {
                let plcp = ts.checkpoint();
                if ts.eat_phrase(&["may", "play"])
                    && let Ok(mut play_flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["and", "cast"])
                    && let Ok(mut cast_flt) = try_parse(ts, parse_object_filter)
                {
                    let top_only = ts.eat_phrase(&["from", "the", "top", "of"]);
                    let zone = if top_only {
                        opt(ts, parse_zone_ref)
                    } else if ts.eat_word("from") {
                        let _ = ts.eat_phrase(&["the", "top", "of"]);
                        opt(ts, parse_zone_ref)
                    } else {
                        cast_flt.zones.pop().or_else(|| play_flt.zones.pop())
                    };
                    let is_land_filter = (play_flt.any_types.0 & crate::ast::CardTypeMask::LAND.0)
                        != 0
                        || (play_flt.all_types.0 & crate::ast::CardTypeMask::LAND.0) != 0;
                    let is_plain_land = play_flt
                        == ObjectFilter {
                            any_types: crate::ast::CardTypeMask::LAND,
                            ..Default::default()
                        }
                        || play_flt
                            == ObjectFilter {
                                all_types: crate::ast::CardTypeMask::LAND,
                                ..Default::default()
                            };
                    if let Some(zone) = zone {
                        if is_plain_land {
                            return Ok(play_from_zone(
                                player,
                                Some(cast_flt),
                                zone,
                                top_only,
                                true,
                                true,
                                condition,
                            ));
                        }
                        if is_land_filter {
                            return Ok(StaticAbility::Compound(vec![
                                play_from_zone(
                                    player,
                                    Some(play_flt),
                                    zone,
                                    top_only,
                                    true,
                                    false,
                                    condition.clone(),
                                ),
                                play_from_zone(
                                    player,
                                    Some(cast_flt),
                                    zone,
                                    top_only,
                                    false,
                                    true,
                                    condition,
                                ),
                            ]));
                        }
                    }
                }
                ts.restore(plcp);
            }
            if ts.eat_phrase(&["may", "play", "lands", "from"]) {
                if ts.eat_phrase(&["among", "cards", "exiled", "with"]) && ts.eat_tilde() {
                    return Ok(play_from_zone(
                        player,
                        None,
                        exile_zone(),
                        false,
                        true,
                        false,
                        condition,
                    ));
                }
                let top_only = ts.eat_phrase(&["the", "top", "of"]);
                let zone = parse_zone_ref(ts)?;
                return Ok(play_from_zone(
                    player, None, zone, top_only, true, false, condition,
                ));
            }
            if ts.eat_phrase(&["may", "play", "cards", "from"]) {
                if ts.eat_any_phrase(&[
                    &["among", "cards", "exiled", "with"],
                    &["among", "cards", "you", "own", "exiled", "with"],
                ]) && ts.eat_tilde()
                {
                    return Ok(play_from_zone(
                        player,
                        None,
                        exile_zone(),
                        false,
                        true,
                        true,
                        condition,
                    ));
                }
                if ts.eat_word("among")
                    && let Ok(mut among_flt) = try_parse(ts, parse_object_filter)
                {
                    let zone = among_flt.zones.pop().unwrap_or(crate::v2::ir::ZoneRef {
                        zone: crate::v2::ir::ZoneKind::Graveyard,
                        owner: crate::v2::ir::ZoneOwner::You,
                    });
                    return Ok(play_from_zone(
                        player,
                        Some(among_flt),
                        zone,
                        false,
                        true,
                        true,
                        condition,
                    ));
                }
                let top_only = ts.eat_phrase(&["the", "top", "of"]);
                let zone = parse_zone_ref(ts)?;
                return Ok(play_from_zone(
                    player, None, zone, top_only, true, true, condition,
                ));
            }
            if ts.eat_phrase(&["may", "play", "cards", "exiled", "with"]) && ts.eat_tilde() {
                let base = play_from_zone(player, None, exile_zone(), false, true, true, condition);
                let sc_cp = ts.checkpoint();
                if ts.eat_comma()
                    && ts.eat_word("and")
                    && try_parse(ts, parse_player_ref).is_ok()
                    && ts.eat_phrase(&["may", "spend", "mana", "as", "though"])
                    && ts.eat_any_phrase(&[
                        &["it", "were", "mana", "of", "any", "color"],
                        &["it", "were", "mana", "of", "any", "type"],
                    ])
                    && ts.eat_phrase(&["to", "cast"])
                    && ts.eat_any_phrase(&[&["those", "spells"], &["that", "spell"], &["them"]])
                {
                    let filter = ObjectFilter {
                        any_spell: true,
                        controller: (player == PlayerRef::You)
                            .then_some(crate::ast::ControllerRelation::You),
                        ..Default::default()
                    };
                    return Ok(StaticAbility::Compound(vec![
                        base,
                        StaticAbility::FilterRule {
                            filter,
                            kind: FilterStaticKind::SpendManaAsAnyColor,
                        },
                    ]));
                }
                ts.restore(sc_cp);
                return Ok(base);
            }
            {
                let sorc_cp = ts.checkpoint();
                if ts.eat_phrase(&["can", "cast", "spells", "only", "any", "time"])
                    && try_parse(ts, parse_player_ref).is_ok()
                    && ts.eat_phrase(&["could", "cast", "a", "sorcery"])
                {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CastOnlyAsSorcery,
                        condition,
                    });
                }
                ts.restore(sorc_cp);
            }
            // `<player> can cast spells [and activate abilities] only during their own turns / only during your turn`
            {
                let csc_cp = ts.checkpoint();
                if ts.eat_phrase(&["can", "cast", "spells"]) {
                    let also_act = ts.eat_phrase(&["and", "activate", "abilities"]);
                    if ts.eat_any_phrase(&[
                        &["only", "during", "their", "own", "turns"],
                        &["only", "during", "your", "turn"],
                    ]) {
                        let not_own = ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::IsYourTurn,
                        )));
                        let merged = Some(and_cond(condition.clone(), not_own));
                        let mut parts = vec![StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantCastSpells,
                            condition: merged.clone(),
                        }];
                        if also_act {
                            parts.push(StaticAbility::PlayerRestriction {
                                player,
                                restriction: PlayerRestrictionKind::CantActivateAbilities {
                                    except_mana: false,
                                },
                                condition: merged,
                            });
                        }
                        return Ok(wrap_compound(parts));
                    }
                }
                ts.restore(csc_cp);
            }
            if ts.eat_phrase(&["may", "cast"]) {
                // `You may cast the exiled card`
                if ts.eat_phrase(&["the", "exiled", "card"]) {
                    return Ok(StaticAbility::ZoneCastPermission {
                        player,
                        filter: None,
                        subject: Some(SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::TheExiledCard,
                        )),
                        zone: Some(exile_zone()),
                        mode: CastPermissionMode::CastFromZone,
                        condition,
                    });
                }
                // `You may cast ~ from your graveyard [or [from] exile]` / `You may cast ~|it as though it had flash [if ...]`
                let c_cp = ts.checkpoint();
                if ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]) || ts.eat_word("it") {
                    if ts.eat_phrase(&["without", "paying", "its", "mana", "cost"]) {
                        let base = StaticAbility::ZoneCastPermission {
                            player,
                            filter: None,
                            subject: Some(SubjectRef::SelfObject),
                            zone: None,
                            mode: CastPermissionMode::WithoutPaying,
                            condition: condition.clone(),
                        };
                        if ts.eat_phrase(&["and", "as", "though", "it", "had", "flash"]) {
                            return Ok(StaticAbility::Compound(vec![
                                base,
                                StaticAbility::ZoneCastPermission {
                                    player,
                                    filter: None,
                                    subject: Some(SubjectRef::SelfObject),
                                    zone: None,
                                    mode: CastPermissionMode::AsThoughFlash { extra_cost: None },
                                    condition,
                                },
                            ]));
                        }
                        return Ok(base);
                    }
                    if ts.eat_word("from") {
                        let mut zones = vec![parse_zone_ref(ts)?];
                        loop {
                            let zcp = ts.checkpoint();
                            if ts.eat_word("or") {
                                let _ = ts.eat_word("from");
                                if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                                    zones.push(z2);
                                    continue;
                                }
                            }
                            ts.restore(zcp);
                            break;
                        }
                        let mut mode = CastPermissionMode::CastFromZone;
                        let mut kw_filter: Option<ObjectFilter> = None;
                        // `using its <kw> ability` (`Brokkos`, `Detective's Phoenix`, `Sabin`, `Timeline Culler`)
                        {
                            let ucp = ts.checkpoint();
                            if ts.eat_phrase(&["using", "its"])
                                && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                                && ts.eat_word("ability")
                            {
                                kw_filter = Some(ObjectFilter {
                                    required_keywords: vec![kw],
                                    ..Default::default()
                                });
                            } else {
                                ts.restore(ucp);
                            }
                        }
                        if ts.eat_word("by") {
                            let costs = parse_cost_list(ts).unwrap_or_default();
                            let _ = ts
                                .eat_phrase(&["rather", "than", "paying", "its", "mana", "cost"])
                                || ts.eat_in_addition_to_other_costs();
                            if !costs.is_empty() {
                                mode = CastPermissionMode::AlternativeCost(costs);
                            }
                        }
                        // `, but not from anywhere else` (`Haakon, Stromgald Scourge`)
                        let not_anywhere_else = {
                            let ncp = ts.checkpoint();
                            if ts.eat_comma()
                                && ts.eat_phrase(&["but", "not", "from", "anywhere", "else"])
                            {
                                true
                            } else {
                                ts.restore(ncp);
                                false
                            }
                        };
                        // `if you pay {M} more to cast it [for each <expr>]` (`Risen Executioner`)
                        let extra_tax = {
                            let tcp = ts.checkpoint();
                            if ts.eat_phrase(&["if", "you", "pay"])
                                && let Some(delta) = ts.eat_mana_cost()
                                && ts.eat_phrase(&["more", "to", "cast", "it"])
                            {
                                let scale = opt(ts, super::cond_ext::parse_static_scale_expr);
                                Some((delta, scale))
                            } else {
                                ts.restore(tcp);
                                None
                            }
                        };
                        let extra_cond = if extra_tax.is_none() && ts.eat_word("if") {
                            opt(ts, parse_static_condition)
                        } else {
                            None
                        };
                        let merged = merge_cond(condition, extra_cond);
                        let mut perms: Vec<StaticAbility> = zones
                            .iter()
                            .copied()
                            .map(|zone| StaticAbility::ZoneCastPermission {
                                player,
                                filter: kw_filter.clone(),
                                subject: Some(SubjectRef::SelfObject),
                                zone: Some(zone),
                                mode: mode.clone(),
                                condition: merged.clone(),
                            })
                            .collect();
                        if not_anywhere_else && let Some(&first_zone) = zones.first() {
                            perms.push(StaticAbility::RuleRestriction {
                                subject: Some(SubjectRef::SelfObject),
                                rule: RuleRestrictionKind::CantBeCast,
                                condition: Some(ConditionExpr::Not(Box::new(
                                    ConditionExpr::InZone {
                                        subject: Box::new(SubjectRef::SelfObject),
                                        zone: first_zone,
                                    },
                                ))),
                            });
                        }
                        if let Some((delta, scale)) = extra_tax
                            && let Some(&first_zone) = zones.first()
                        {
                            perms.push(StaticAbility::CostModifier {
                                subject: ObjectFilter {
                                    any_spell: true,
                                    predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                                    ..Default::default()
                                },
                                delta,
                                less: false,
                                scale,
                                min_mana: None,
                                condition: Some(ConditionExpr::CastFromZone {
                                    subject: Box::new(SubjectRef::SelfObject),
                                    zone: first_zone,
                                }),
                            });
                        }
                        return Ok(wrap_compound(perms));
                    }
                    if ts.eat_phrase(&["as", "though", "it", "had", "flash"]) {
                        let any_spell_flt = Some(ObjectFilter {
                            any_spell: true,
                            ..Default::default()
                        });
                        if ts.eat_phrase(&["if", "you", "pay"])
                            && let Some(mc) = ts.eat_mana_cost()
                            && ts.eat_phrase(&["more", "to", "cast", "it"])
                        {
                            return Ok(zone_cast_perm(
                                player,
                                any_spell_flt,
                                None,
                                CastPermissionMode::AsThoughFlash {
                                    extra_cost: Some(Box::new(crate::v2::ir::Cost::Mana(mc))),
                                },
                                condition,
                            ));
                        }
                        // `if you behold <flt> as an additional cost to cast it` (`Molten Exhale`)
                        {
                            let bh_cp = ts.checkpoint();
                            if ts.eat_phrase(&["if", "you", "behold"])
                                && let Ok(flt) = try_parse(ts, parse_object_filter)
                                && ts.eat_phrase(&["as", "an", "additional", "cost", "to", "cast"])
                                && (ts.eat_word("it") || ts.eat_tilde())
                            {
                                return Ok(zone_cast_perm(
                                    player,
                                    any_spell_flt,
                                    None,
                                    CastPermissionMode::AsThoughFlash {
                                        extra_cost: Some(Box::new(crate::v2::ir::Cost::Behold(
                                            flt,
                                        ))),
                                    },
                                    condition,
                                ));
                            }
                            ts.restore(bh_cp);
                        }
                        // `by <cost> in addition to paying its other costs` (`Tegwyll's Scouring`)
                        {
                            let by_cp = ts.checkpoint();
                            if ts.eat_word("by") {
                                let cost_opt = if ts.eat_word("tapping") {
                                    let count = if let Some(n) = ts.next_number(true) {
                                        crate::v2::ir::ValueExpr::Const(n)
                                    } else {
                                        crate::v2::ir::ValueExpr::Const(1)
                                    };
                                    try_parse(ts, parse_object_filter).ok().map(|filter| {
                                        crate::v2::ir::Cost::TapUntapped { count, filter }
                                    })
                                } else {
                                    try_parse(ts, crate::v2::cost::parse_cost_atom).ok()
                                };
                                if let Some(extra_cost) = cost_opt
                                    && ts.eat_in_addition_to_other_costs()
                                {
                                    return Ok(zone_cast_perm(
                                        player,
                                        any_spell_flt,
                                        None,
                                        CastPermissionMode::AsThoughFlash {
                                            extra_cost: Some(Box::new(extra_cost)),
                                        },
                                        condition,
                                    ));
                                }
                            }
                            ts.restore(by_cp);
                        }
                        let cond = if ts.eat_phrase(&["as", "long", "as"]) || ts.eat_word("if") {
                            Some(parse_static_condition(ts)?)
                        } else {
                            None
                        };
                        return Ok(zone_cast_perm(
                            player,
                            any_spell_flt,
                            None,
                            CastPermissionMode::AsThoughFlash { extra_cost: None },
                            merge_cond(condition, cond),
                        ));
                    }
                }
                ts.restore(c_cp);
                // `You may cast the first <flt> you cast each turn as though it had flash`
                {
                    let f_cp = ts.checkpoint();
                    if ts.eat_phrase(&["the", "first"])
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                        && ts.eat_any_phrase(&[
                            &[
                                "you", "cast", "each", "turn", "as", "though", "it", "had", "flash",
                            ],
                            &["each", "turn", "as", "though", "it", "had", "flash"],
                        ])
                    {
                        return Ok(StaticAbility::NextSpellModifier {
                            filter: flt.clone(),
                            effect: Box::new(zone_cast_perm(
                                player,
                                Some(flt),
                                None,
                                CastPermissionMode::AsThoughFlash { extra_cost: None },
                                condition,
                            )),
                        });
                    }
                    ts.restore(f_cp);
                }
                // `You may cast spells that have a <kw> ability from <zone>` (`Abandoned Sarcophagus`)
                {
                    let acp = ts.checkpoint();
                    if ts.eat_phrase(&["spells", "that", "have"])
                        && ts.eat_any_word(&["a", "an"])
                        && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                        && ts.eat_phrase(&["ability", "from"])
                        && let Ok(zone) = try_parse(ts, parse_zone_ref)
                    {
                        return Ok(zone_cast_perm(
                            player,
                            Some(ObjectFilter {
                                any_spell: true,
                                predicates: vec![crate::v2::ir::FilterPredicate::HasNamedAbility(
                                    kw,
                                )],
                                ..Default::default()
                            }),
                            Some(zone),
                            CastPermissionMode::PlayFromZone {
                                top_only: false,
                                lands: false,
                                spells: true,
                            },
                            condition,
                        ));
                    }
                    ts.restore(acp);
                }
                if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
                    // Support `<flt1> and <flt2>`
                    {
                        let and_cp = ts.checkpoint();
                        if ts.eat_word("and")
                            && let Ok(mut other) = try_parse(ts, parse_object_filter)
                        {
                            let shared_zones = if !other.zones.is_empty() {
                                std::mem::take(&mut other.zones)
                            } else {
                                std::mem::take(&mut filter.zones)
                            };
                            filter = ObjectFilter {
                                zones: shared_zones,
                                predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(vec![
                                    filter, other,
                                ])],
                                ..Default::default()
                            };
                        } else {
                            ts.restore(and_cp);
                        }
                    }
                    if ts.eat_any_phrase(&[
                        &["without", "paying", "their", "mana", "costs"],
                        &["without", "paying", "its", "mana", "cost"],
                    ]) {
                        let base = StaticAbility::ZoneCastPermission {
                            player,
                            filter: None,
                            subject: Some(SubjectRef::Group(Box::new(filter.clone()))),
                            zone: None,
                            mode: CastPermissionMode::WithoutPaying,
                            condition: condition.clone(),
                        };
                        if ts.eat_any_phrase(&[
                            &["and", "as", "though", "they", "had", "flash"],
                            &["and", "as", "though", "it", "had", "flash"],
                        ]) {
                            return Ok(StaticAbility::Compound(vec![
                                base,
                                zone_cast_perm(
                                    player,
                                    Some(filter),
                                    None,
                                    CastPermissionMode::AsThoughFlash { extra_cost: None },
                                    condition,
                                ),
                            ]));
                        }
                        return Ok(base);
                    }
                    {
                        let by_cp = ts.checkpoint();
                        if ts.eat_word("by") {
                            let costs = parse_cost_list(ts).unwrap_or_default();
                            if !costs.is_empty()
                                && ts.eat_any_phrase(&[
                                    &["rather", "than", "paying", "their", "mana", "costs"],
                                    &["rather", "than", "paying", "its", "mana", "cost"],
                                ])
                            {
                                return Ok(zone_cast_perm(
                                    player,
                                    Some(filter),
                                    None,
                                    CastPermissionMode::AlternativeCost(costs),
                                    condition,
                                ));
                            }
                        }
                        ts.restore(by_cp);
                    }
                    if filter
                        .flags
                        .contains(crate::v2::ir::FilterFlags::EXILED_WITH_SELF)
                        || (ts.eat_any_phrase(&[
                            &["from", "among", "cards", "you", "own", "exiled", "with"],
                            &[
                                "from", "among", "the", "cards", "they", "don't", "own", "exiled",
                                "with",
                            ],
                            &["from", "among", "cards", "exiled", "with"],
                        ]) && ts.eat_tilde())
                    {
                        let mut mode = CastPermissionMode::PlayFromZone {
                            top_only: false,
                            lands: false,
                            spells: true,
                        };
                        parse_optional_by_alt_cost(ts, &mut mode, false);
                        let base = zone_cast_perm(
                            player,
                            Some(filter.clone()),
                            Some(exile_zone()),
                            mode,
                            condition.clone(),
                        );
                        let flash_cp = ts.checkpoint();
                        if ts.eat_word("and")
                            && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
                            && ts.eat_phrase(&[
                                "may", "cast", "them", "as", "though", "they", "had", "flash",
                            ])
                        {
                            return Ok(StaticAbility::Compound(vec![
                                base,
                                zone_cast_perm(
                                    player,
                                    Some(filter),
                                    None,
                                    CastPermissionMode::AsThoughFlash { extra_cost: None },
                                    condition,
                                ),
                            ]));
                        }
                        ts.restore(flash_cp);
                        return Ok(base);
                    }
                    if ts.eat_phrase(&["as", "though", "they", "had", "flash"]) {
                        return Ok(zone_cast_perm(
                            player,
                            Some(filter),
                            None,
                            CastPermissionMode::AsThoughFlash { extra_cost: None },
                            condition,
                        ));
                    }
                    if ts.eat_word("from") {
                        if ts.eat_word("among")
                            && let Ok(mut among_flt) = try_parse(ts, parse_object_filter)
                        {
                            let zone = among_flt.zones.pop().unwrap_or(crate::v2::ir::ZoneRef {
                                zone: crate::v2::ir::ZoneKind::Graveyard,
                                owner: crate::v2::ir::ZoneOwner::You,
                            });
                            let mut mode = CastPermissionMode::PlayFromZone {
                                top_only: false,
                                lands: false,
                                spells: true,
                            };
                            parse_optional_by_alt_cost(ts, &mut mode, false);
                            return Ok(zone_cast_perm(
                                player,
                                Some(filter),
                                Some(zone),
                                mode,
                                condition,
                            ));
                        }
                        let top_only = ts.eat_phrase(&["the", "top", "of"]);
                        if let Ok(zone) = try_parse(ts, parse_zone_ref) {
                            let mut mode = CastPermissionMode::PlayFromZone {
                                top_only,
                                lands: false,
                                spells: true,
                            };
                            parse_optional_by_alt_cost(ts, &mut mode, true);
                            return Ok(zone_cast_perm(
                                player,
                                Some(filter),
                                Some(zone),
                                mode,
                                condition,
                            ));
                        }
                    } else if let Some(zone) = filter.zones.pop() {
                        let mut mode = CastPermissionMode::PlayFromZone {
                            top_only: false,
                            lands: false,
                            spells: true,
                        };
                        parse_optional_by_alt_cost(ts, &mut mode, true);
                        return Ok(zone_cast_perm(
                            player,
                            Some(filter),
                            Some(zone),
                            mode,
                            condition,
                        ));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // Bare `Reveal ~ from your opening hand. If you do, [at the beginning of the/your first upkeep,] <effects>.`
    {
        let rcp = ts.checkpoint();
        if ts.eat_word("reveal")
            && ts.eat_tilde()
            && ts.eat_phrase(&["from", "your", "opening", "hand"])
        {
            let _ = ts.eat_period();
            if ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
                let oh_cp = ts.checkpoint();
                if ts.eat_phrase(&["at", "the", "beginning", "of"]) {
                    let owner = if ts.eat_phrase(&["your", "first", "upkeep"]) {
                        Some(crate::v2::ir::StepOwner::YourNext)
                    } else if ts.eat_phrase(&["the", "first", "upkeep"]) {
                        Some(crate::v2::ir::StepOwner::Next)
                    } else {
                        None
                    };
                    if let Some(owner) = owner
                        && ts.eat_comma()
                        && let Some(body) = parse_opening_hand_sentences(ts)
                    {
                        return Ok(StaticAbility::RevealOpeningHand {
                            effect: vec![crate::v2::ir::Effect::DelayedTrigger {
                                trigger: crate::v2::ir::DelayedTriggerKind::Step {
                                    step: crate::ast::TurnStepAst::Upkeep,
                                    owner,
                                },
                                body,
                            }],
                        });
                    }
                }
                ts.restore(oh_cp);
                if let Some(effs) = parse_opening_hand_sentences(ts) {
                    return Ok(StaticAbility::RevealOpeningHand { effect: effs });
                }
            }
        }
        ts.restore(rcp);
    }

    Err(ts.err("not a player-headed static ability"))
}
