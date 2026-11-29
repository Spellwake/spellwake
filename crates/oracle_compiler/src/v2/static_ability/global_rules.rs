//! Global, combat-rule, trigger-doubler, and extended keyword static abilities for `v2`.

use crate::ast::{CardTypeMask, CompareOp, ControllerRelation, StatKind};
use crate::v2::cost::parse_cost_list;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, CastPermissionMode, ConditionExpr, Cost, FilterFlags, FilterPredicate,
    KeywordKind, KeywordParam, KeywordSpec, ObjectFilter, PlayerRef, RuleRestrictionKind,
    StatBound, StaticAbility, StaticFlagKind, SubjectRef, TriggerModifierKind, ValueExpr, ZoneKind,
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

    // 2. `Spells with the chosen names can't be cast [and lands with the chosen names can't be played]`
    if ts.eat_phrase(&[
        "spells", "with", "the", "chosen", "names", "can't", "be", "cast",
    ]) {
        let spell_ban = StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::All(Box::new(ObjectFilter {
                any_spell: true,
                predicates: vec![FilterPredicate::OfChosenName],
                ..Default::default()
            }))),
            rule: RuleRestrictionKind::CantBeCast,
            condition: condition.clone(),
        };
        if eat_and_lands_chosen_names_cant_play(ts) {
            return Ok(StaticAbility::Compound(vec![
                spell_ban,
                StaticAbility::PlayerCantPlayLandsMatching {
                    player: PlayerRef::EachPlayer,
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::LAND,
                        predicates: vec![FilterPredicate::OfChosenName],
                        ..Default::default()
                    }),
                    condition,
                },
            ]));
        }
        return Ok(spell_ban);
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

    // 5d. `[<counter>] counters can't be put on <subj1>[, <subj2>, ... or <subjN>]`
    {
        let ccp = ts.checkpoint();
        let specific_kind = try_parse(ts, parse_counter_kind).ok();
        if ts.eat_phrase(&["counters", "can't", "be", "put"])
            && ts.eat_word("on")
            && let Ok(first) = try_parse(ts, parse_subject_ref)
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
                if let Ok(next) = try_parse(ts, parse_subject_ref) {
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
            let rule = match specific_kind {
                Some(kind) => RuleRestrictionKind::CantHaveSpecificCounters(kind),
                None => RuleRestrictionKind::CantHaveCountersPutOn,
            };
            return Ok(StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule,
                condition,
            });
        }
        ts.restore(ccp);
    }
    ts.restore(cp);

    // 5e. Stage 4B Pillar 5 global static abilities
    if let Some(st) = parse_pillar5_global_statics(ts, &condition) {
        return Ok(st);
    }
    ts.restore(cp);

    // 6. Extended standalone keyword lines where exact parameters are preserved in `KeywordParam`
    if let Some(st) = try_parse_extended_keyword_line(ts, condition) {
        return Ok(st);
    }
    ts.restore(cp);

    Err(ts.err("not a global static ability"))
}

/// Parse `"If ~ leaves the battlefield, this effect continues until end of turn."`
pub(super) fn parse_continues_until_eot_if_leaves(
    ts: &mut TokenStream<'_>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_word("if")
        && (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_phrase(&["leaves", "the", "battlefield"])
        && ts.eat_comma()
        && eat_this_effect_continues_eot(ts)
    {
        return Some(StaticAbility::ContinuesUntilEndOfTurnIfLeaves);
    }
    ts.restore(cp);
    None
}

fn eat_this_effect_continues_eot(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["this", "effect", "continues", "until", "end", "of", "turn"])
}

fn parse_excluded_zone_list(ts: &mut TokenStream<'_>) -> Option<Vec<ZoneKind>> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["other", "than"]) {
        ts.restore(cp);
        return None;
    }
    let _ = ts.eat_any_phrase(&[
        &["a", "player's"],
        &["its", "owner's"],
        &["their", "owners'"],
        &["your"],
    ]);
    let mut zones = Vec::new();
    loop {
        let z_opt = if ts.eat_word("hand") {
            Some(ZoneKind::Hand)
        } else if ts.eat_word("library") {
            Some(ZoneKind::Library)
        } else if ts.eat_word("graveyard") {
            Some(ZoneKind::Graveyard)
        } else if ts.eat_word("exile") {
            Some(ZoneKind::Exile)
        } else if ts.eat_phrase(&["the", "battlefield"]) || ts.eat_word("battlefield") {
            Some(ZoneKind::Battlefield)
        } else if ts.eat_phrase(&["command", "zone"]) {
            Some(ZoneKind::CommandZone)
        } else {
            None
        };
        if let Some(z) = z_opt {
            zones.push(z);
        } else {
            break;
        }
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if !had_comma && !had_or {
            ts.restore(sep_cp);
            break;
        }
    }
    if zones.is_empty() {
        ts.restore(cp);
        None
    } else {
        Some(zones)
    }
}

fn eat_and_color_combinations(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["and", "each", "combination", "of", "colors"])
}

fn eat_determined_by_power_not_toughness(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["is", "determined", "by", "their", "power"])
        && ts.eat_phrase(&["rather", "than", "their", "toughness"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_as_part_of_casting_or_activating(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["as", "part", "of"]) {
        ts.restore(cp);
        return None;
    }
    let mut filters = Vec::new();
    loop {
        let item_cp = ts.checkpoint();
        if ts.eat_any_word(&["casting", "activating"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            filters.push(flt);
            if ts.eat_word("or") {
                continue;
            }
            break;
        }
        ts.restore(item_cp);
        break;
    }
    if filters.is_empty() {
        ts.restore(cp);
        None
    } else if filters.len() == 1 {
        Some(filters.remove(0))
    } else {
        Some(ObjectFilter {
            predicates: vec![FilterPredicate::AnyOf(filters)],
            ..Default::default()
        })
    }
}

fn parse_while_choosing_targets_prefix(
    ts: &mut TokenStream<'_>,
) -> Option<(PlayerRef, Option<ObjectFilter>)> {
    let cp = ts.checkpoint();
    if ts.eat_word("while")
        && let Ok(p) = try_parse(ts, parse_player_ref)
        && matches!(
            p,
            PlayerRef::AnyOpponent
                | PlayerRef::EachOpponent
                | PlayerRef::AnyPlayer
                | PlayerRef::EachPlayer
        )
        && ts.eat_phrase(&["is", "choosing", "targets"])
    {
        let source_filter = parse_as_part_of_casting_or_activating(ts);
        if ts.eat_comma() {
            return Some((p, source_filter));
        }
    }
    ts.restore(cp);
    None
}

fn eat_in_its_mana_cost(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["in", "its", "mana", "cost"])
}

fn parse_deck_mana_symbol_limit(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["has", "more", "than"])
        && let Some(n) = ts.next_number(false)
        && let Ok(max_dup) = u8::try_from(n)
        && ts.eat_phrase(&["of", "the", "same", "mana", "symbol"])
    {
        let _ = eat_in_its_mana_cost(ts);
        return Some(ConditionExpr::DeckNoCardExceedsDuplicateManaSymbol(max_dup));
    }
    ts.restore(cp);
    None
}

fn parse_companion_deck_predicate(
    ts: &mut TokenStream<'_>,
    deck_flt: ObjectFilter,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    let deck_subj = SubjectRef::All(Box::new(deck_flt));

    // `has mana value <N> [or less | or greater]`
    if ts.eat_phrase(&["has", "mana", "value"])
        && let Some(n) = ts.next_number(false)
    {
        let op = if ts.eat_phrase(&["or", "less"]) {
            CompareOp::Le
        } else if ts.eat_phrase(&["or", "greater"]) {
            CompareOp::Ge
        } else {
            CompareOp::Eq
        };
        return Some(ConditionExpr::SubjectMatches {
            subject: Box::new(deck_subj),
            filter: Box::new(ObjectFilter {
                stat_bounds: vec![StatBound {
                    stat: StatKind::ManaValue,
                    op,
                    value: Box::new(ValueExpr::Const(n)),
                }],
                ..Default::default()
            }),
        });
    }
    ts.restore(cp);

    // `has a different/distinct name`
    if ts.eat_any_phrase(&[
        &["has", "a", "different", "name"],
        &["has", "a", "distinct", "name"],
    ]) {
        return Some(ConditionExpr::SubjectMatches {
            subject: Box::new(deck_subj),
            filter: Box::new(ObjectFilter {
                flags: FilterFlags::DIFFERENT_NAMES,
                ..Default::default()
            }),
        });
    }
    ts.restore(cp);

    // `has an activated ability`
    if ts.eat_phrase(&["has", "an", "activated", "ability"]) {
        return Some(ConditionExpr::SubjectMatches {
            subject: Box::new(deck_subj),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::WithActivatedAbility {
                    non_mana_only: false,
                }],
                ..Default::default()
            }),
        });
    }
    ts.restore(cp);

    // `shares a card type`
    if ts.eat_phrase(&["shares", "a", "card", "type"]) {
        return Some(ConditionExpr::SubjectMatches {
            subject: Box::new(deck_subj),
            filter: Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::SharesAllCardTypes],
                ..Default::default()
            }),
        });
    }
    ts.restore(cp);

    // `is [a|an] <subtype/type list>` or `is <filter>`
    if ts.eat_word("is") {
        let _ = ts.eat_any_word(&["a", "an"]);
        let list_cp = ts.checkpoint();
        let mut subtypes = Vec::new();
        let mut card_types = CardTypeMask::EMPTY;
        while let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                subtypes.push(sub.to_string());
                ts.next_word();
            } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                card_types = card_types.union(ct);
                ts.next_word();
                let _ = ts.eat_word("card");
            } else {
                break;
            }
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if !had_comma && !had_or {
                ts.restore(sep_cp);
                break;
            }
            let _ = ts.eat_any_word(&["a", "an"]);
        }
        if !subtypes.is_empty() || !card_types.is_empty() {
            let _ = ts.eat_any_word(&["card", "cards"]);
            return Some(ConditionExpr::SubjectMatches {
                subject: Box::new(deck_subj),
                filter: Box::new(ObjectFilter {
                    any_types: card_types,
                    subtypes_match_any: subtypes.len() > 1,
                    subtypes,
                    ..Default::default()
                }),
            });
        }
        ts.restore(list_cp);
        if let Ok(flt) = try_parse(ts, parse_object_filter) {
            return Some(ConditionExpr::SubjectMatches {
                subject: Box::new(deck_subj),
                filter: Box::new(flt),
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_companion_restriction(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_word("companion") {
        let _ = ts.eat_em_dash();
    }
    let body_cp = ts.checkpoint();

    // 1. `Your starting deck contains ...`
    if ts.eat_phrase(&["your", "starting", "deck", "contains"]) {
        let c_cp = ts.checkpoint();
        // `only cards with even/odd mana values [and land cards]`
        if ts.eat_phrase(&["only", "cards", "with"]) {
            let odd_opt = if ts.eat_word("odd") {
                Some(true)
            } else if ts.eat_word("even") {
                Some(false)
            } else {
                None
            };
            if let Some(odd) = odd_opt
                && ts.eat_phrase(&["mana", "values"])
            {
                let mut pred_flt = ObjectFilter {
                    predicates: vec![FilterPredicate::ManaValueParity { odd }],
                    ..Default::default()
                };
                if ts.eat_phrase(&["and", "land", "cards"]) {
                    pred_flt = ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![
                            pred_flt,
                            ObjectFilter {
                                any_types: CardTypeMask::LAND,
                                ..Default::default()
                            },
                        ])],
                        ..Default::default()
                    };
                }
                let deck_subj = SubjectRef::All(Box::new(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                }));
                return Some(StaticAbility::CompanionRestriction(Box::new(
                    ConditionExpr::SubjectMatches {
                        subject: Box::new(deck_subj),
                        filter: Box::new(pred_flt),
                    },
                )));
            }
        }
        ts.restore(c_cp);
        // `at least <N> cards more than the minimum deck size`
        if ts.eat_phrase(&["at", "least"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["cards", "more", "than", "the", "minimum", "deck", "size"])
        {
            return Some(StaticAbility::CompanionRestriction(Box::new(
                ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::PlayerStat {
                        player: PlayerRef::You,
                        stat: crate::ast::PlayerStatKind::CardsInLibrary,
                    }),
                    op: CompareOp::Ge,
                    rhs: Box::new(ValueExpr::Add(
                        Box::new(ValueExpr::MinimumDeckSize),
                        Box::new(ValueExpr::Const(n)),
                    )),
                },
            )));
        }
        ts.restore(c_cp);
        // `only <filter>`
        if ts.eat_word("only")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            let deck_subj = SubjectRef::All(Box::new(ObjectFilter {
                any_card: true,
                ..Default::default()
            }));
            return Some(StaticAbility::CompanionRestriction(Box::new(
                ConditionExpr::SubjectMatches {
                    subject: Box::new(deck_subj),
                    filter: Box::new(flt),
                },
            )));
        }
        ts.restore(cp);
        return None;
    }

    // 2. `Each <deck_flt> in your starting deck <pred>`
    if ts.eat_word("each")
        && let Ok(deck_flt) = try_parse(ts, parse_object_filter)
    {
        let ate_deck = ts.eat_phrase(&["in", "your", "starting", "deck"])
            || deck_flt.zones.iter().any(|z| z.zone == ZoneKind::Library);
        if ate_deck && let Some(cond) = parse_companion_deck_predicate(ts, deck_flt) {
            return Some(StaticAbility::CompanionRestriction(Box::new(cond)));
        }
    }
    ts.restore(body_cp);

    // 3. `No card in your starting deck has more than <N> of the same mana symbol [in its mana cost]`
    if ts.eat_phrase(&["no", "card", "in", "your", "starting", "deck"])
        && let Some(cond) = parse_deck_mana_symbol_limit(ts)
    {
        return Some(StaticAbility::CompanionRestriction(Box::new(cond)));
    }

    ts.restore(cp);
    None
}

fn eat_and_lands_chosen_names_cant_play(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&[
        "and", "lands", "with", "the", "chosen", "names", "can't", "be", "played",
    ])
}

fn eat_characteristic_kind_phrase(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::CharacteristicKind> {
    use crate::v2::ir::CharacteristicKind;
    const TABLE: &[(&[&str], CharacteristicKind)] = &[
        (
            &["a", "creature", "card", "name"],
            CharacteristicKind::CreatureCardName,
        ),
        (
            &["a", "nonland", "card", "name"],
            CharacteristicKind::NonlandCardName,
        ),
        (&["a", "card", "name"], CharacteristicKind::CardName),
        (&["a", "creature", "type"], CharacteristicKind::CreatureType),
        (&["a", "card", "type"], CharacteristicKind::CardType),
        (
            &["a", "basic", "land", "type"],
            CharacteristicKind::BasicLandType,
        ),
        (&["a", "land", "type"], CharacteristicKind::LandType),
        (&["a", "color", "word"], CharacteristicKind::ColorWord),
        (&["a", "color"], CharacteristicKind::Color),
    ];
    TABLE
        .iter()
        .find_map(|&(phrase, kind)| ts.eat_phrase(phrase).then_some(kind))
}

fn parse_as_becomes_attached_body(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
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
        let mut sub = ts.sub_stream(&ts.tokens[start..end], crate::v2::ir::ParseStage::Effect);
        if let Ok(effs) = crate::v2::clause::parse_effect_sentence(&mut sub)
            && !effs.is_empty()
            && sub.is_eof()
        {
            out.extend(effs);
            ts.commit_substream_eof(end, &sub);
            let _ = ts.eat_period();
            continue;
        }
        let mut sub2 = ts.sub_stream(&ts.tokens[start..end], crate::v2::ir::ParseStage::Effect);
        if sub2.eat_word("choose")
            && let Some(k1) = eat_characteristic_kind_phrase(&mut sub2)
            && sub2.eat_word("and")
            && let Some(k2) = eat_characteristic_kind_phrase(&mut sub2)
            && sub2.is_eof()
        {
            out.push(crate::v2::ir::Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: crate::v2::ir::ChoiceKind::ChooseCharacteristic(k1),
            });
            out.push(crate::v2::ir::Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: crate::v2::ir::ChoiceKind::ChooseCharacteristic(k2),
            });
            ts.commit_substream_eof(end, &sub2);
            let _ = ts.eat_period();
            continue;
        }
        ts.restore(cp);
        return None;
    }
    if out.is_empty() {
        ts.restore(cp);
        None
    } else {
        Some(out)
    }
}

fn parse_pillar5_global_statics(
    ts: &mut TokenStream<'_>,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // `Equip [em-dash] <cost>. Activate only <restriction>.`
    if ts.eat_word("equip") {
        let _ = ts.eat_em_dash();
        if let Ok(cost) = try_parse(ts, parse_cost_list)
            && !cost.is_empty()
            && ts.eat_period()
            && ts.peek_phrase(&["activate", "only"])
            && let Ok(effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
            && effs.len() == 1
            && let Some(crate::v2::ir::Effect::Restriction(mut rs)) = effs.into_iter().next()
            && rs.len() == 1
        {
            return Some(StaticAbility::EquipWithRestriction {
                cost,
                restriction: rs.remove(0),
            });
        }
    }
    ts.restore(cp);

    // `<keyword_spec>. Activate only <restriction>.` (e.g. `Crew 1. Activate only once each turn.`)
    if let Ok(keyword) = try_parse(ts, crate::v2::keywords::parse_keyword_spec_unrestricted)
        && ts.eat_period()
        && ts.peek_phrase(&["activate", "only"])
        && let Ok(effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && effs.len() == 1
        && let Some(crate::v2::ir::Effect::Restriction(mut rs)) = effs.into_iter().next()
        && rs.len() == 1
    {
        return Some(StaticAbility::KeywordWithRestriction {
            keyword,
            restriction: rs.remove(0),
        });
    }
    ts.restore(cp);

    // Companion deckbuilding restriction lines
    if let Some(st) = parse_companion_restriction(ts) {
        return Some(st);
    }
    ts.restore(cp);

    // `Counters remain on <subj> as it moves to any zone other than <zones>`
    if ts.eat_phrase(&["counters", "remain", "on"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_phrase(&[
            &["as", "it", "moves", "to", "any", "zone"],
            &["as", "they", "move", "to", "any", "zone"],
        ])
        && let Some(exclude_zones) = parse_excluded_zone_list(ts)
    {
        return Some(StaticAbility::CountersRemainOnZoneChange {
            subject,
            exclude_zones,
        });
    }
    ts.restore(cp);

    // `Your devotion to each color [and each combination of colors] is increased by <N>`
    if ts.eat_phrase(&["your", "devotion", "to", "each", "color"]) {
        let _ = eat_and_color_combinations(ts);
        if ts.eat_phrase(&["is", "increased", "by"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        {
            return Some(StaticAbility::GlobalFlag(StaticFlagKind::DevotionBonus(n)));
        }
    }
    ts.restore(cp);

    // `Lethal damage dealt to <flt> is determined by their power rather than their toughness`
    if ts.eat_phrase(&["lethal", "damage", "dealt", "to"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && eat_determined_by_power_not_toughness(ts)
    {
        return Some(StaticAbility::SubjectRule {
            subject: SubjectRef::All(Box::new(flt)),
            rule: crate::v2::ir::SubjectStaticRule::LethalDamageByPower,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `<filter> aren't/isn't put into their owners' graveyards for having 0 loyalty`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_any_word(&["aren't", "isn't"])
        && ts.eat_phrase(&["put", "into"])
        && let Ok(z) = try_parse(ts, parse_zone_ref)
        && z.zone == ZoneKind::Graveyard
        && ts.eat_phrase(&["for", "having"])
        && ts.next_number(false) == Some(0)
        && ts.eat_word("loyalty")
    {
        return Some(StaticAbility::DontDieForZeroLoyalty(flt));
    }
    ts.restore(cp);

    // `Plotting/Foretelling cards [from <zone>] costs {M} less/more [and can be done on any player's turn]`
    // and `All morph costs cost {M} more/less`
    {
        let kw_opt = if ts.eat_word("plotting") {
            Some((KeywordKind::Plot, false))
        } else if ts.eat_word("foretelling") {
            Some((KeywordKind::Foretell, false))
        } else if ts.eat_phrase(&["all", "morph", "costs"]) {
            Some((KeywordKind::Morph, true))
        } else if ts.eat_any_phrase(&[&["all", "buyback", "costs"], &["buyback", "costs"]]) {
            Some((KeywordKind::Buyback, true))
        } else {
            None
        };
        if let Some((keyword, is_all_costs)) = kw_opt {
            let mut zone = None;
            let head_ok = if is_all_costs {
                true
            } else if ts.eat_any_word(&["cards", "a"]) {
                let _ = ts.eat_word("card");
                if ts.eat_word("from") {
                    if let Ok(z) = try_parse(ts, parse_zone_ref)
                        && z.zone != ZoneKind::Stack
                    {
                        zone = Some(z);
                        true
                    } else {
                        false
                    }
                } else {
                    true
                }
            } else {
                false
            };
            if head_ok
                && ts.eat_any_word(&["costs", "cost"])
                && let Some(delta) = ts.eat_mana_cost()
            {
                let less = if ts.eat_word("less") {
                    Some(true)
                } else if ts.eat_word("more") {
                    Some(false)
                } else {
                    None
                };
                if let Some(less) = less {
                    let any_players_turn = eat_any_players_turn_tail(ts);
                    return Some(StaticAbility::KeywordCostModifier {
                        keyword,
                        delta,
                        less,
                        zone,
                        any_players_turn,
                    });
                }
            }
        }
    }
    ts.restore(cp);

    // `As ~ becomes attached to <flt>, <effects>`
    if ts.eat_word("as")
        && (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_phrase(&["becomes", "attached", "to"])
        && let Ok(att_flt) = try_parse(ts, parse_object_filter)
        && !att_flt.is_empty()
        && ts.eat_comma()
        && let Some(effects) = parse_as_becomes_attached_body(ts)
    {
        return Some(StaticAbility::AsBecomesAttached(effects));
    }
    ts.restore(cp);

    // `~ isn't legendary if it's a token`
    if (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_any_phrase(&[
            &["isn't", "legendary", "if", "it's", "a", "token"],
            &["isn't", "legendary", "if", "it", "is", "a", "token"],
        ])
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::NotLegendaryIfToken,
        ));
    }
    ts.restore(cp);

    // `While voting, you (may vote an additional time | get an additional vote)`
    if ts.eat_phrase(&["while", "voting"])
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_any_phrase(&[
            &["may", "vote", "an", "additional", "time"],
            &["get", "an", "additional", "vote"],
        ])
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::VoteAdditionalTime,
        ));
    }
    ts.restore(cp);

    // `Choose a color before the game begins. [~ is the chosen color.]`
    if ts.eat_phrase(&["choose", "a", "color", "before", "the", "game", "begins"]) {
        let tail_cp = ts.checkpoint();
        if ts.eat_period()
            && matches!(
                try_parse(ts, |s| super::parse_static_core(s, None)),
                Ok(StaticAbility::SubjectRule {
                    rule: crate::v2::ir::SubjectStaticRule::IsChosenColor,
                    ..
                })
            )
        {
            return Some(StaticAbility::Compound(vec![
                StaticAbility::GlobalFlag(StaticFlagKind::ChooseColorBeforeGame),
                StaticAbility::SubjectRule {
                    subject: SubjectRef::SelfObject,
                    rule: crate::v2::ir::SubjectStaticRule::IsChosenColor,
                    condition: None,
                },
            ]));
        }
        ts.restore(tail_cp);
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::ChooseColorBeforeGame,
        ));
    }
    ts.restore(cp);

    // `If ~ leaves the battlefield, this effect continues until end of turn.`
    if let Some(st) = parse_continues_until_eot_if_leaves(ts) {
        return Some(st);
    }
    ts.restore(cp);

    // `While an opponent is choosing targets ..., that player must choose at least one <filter> if able.`
    if let Some((player, source_filter)) = parse_while_choosing_targets_prefix(ts)
        && let Ok(_p2) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["must", "choose", "at", "least"])
        && ts.next_number(false) == Some(1)
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["if", "able"])
    {
        let inner = StaticAbility::EachPlayerMustRedirectTarget {
            player,
            source_filter,
            filter,
        };
        return Some(match condition.clone() {
            Some(c) => StaticAbility::Conditional {
                condition: c,
                inner: Box::new(inner),
            },
            None => inner,
        });
    }
    ts.restore(cp);

    parse_wave2_global_statics(ts, condition)
}

fn eat_any_players_turn_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "can", "be", "done", "on"])
        && ts.eat_phrase(&["any", "player's", "turn"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_quoted_single_cost(ts: &TokenStream<'_>, quoted: &str) -> Option<Cost> {
    let trimmed = quoted.trim().trim_end_matches('.');
    let tokens = crate::v2::lexer::tokenize(trimmed).ok()?;
    let mut sub = TokenStream::new(trimmed, &tokens, ts.vocab, crate::v2::ir::ParseStage::Cost);
    let mut costs = parse_cost_list(&mut sub).ok()?;
    if costs.len() == 1 && sub.is_eof() {
        Some(costs.remove(0))
    } else {
        None
    }
}

fn parse_cumulative_upkeep_body(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    // `Have <player> create <token>`
    if ts.eat_word("have")
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("create"))
        && let Ok(mut effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !effs.is_empty()
    {
        for eff in &mut effs {
            if let crate::v2::ir::Effect::CreateToken { controller, .. } = eff {
                *controller = player;
            }
        }
        return Some(effs);
    }
    ts.restore(cp);
    if let Ok(effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !effs.is_empty()
    {
        return Some(effs);
    }
    ts.restore(cp);
    None
}

fn eat_divide_combat_damage_sentence(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["can", "divide", "that", "creature's", "combat", "damage"])
        && eat_as_you_choose_among_blockers(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_as_you_choose_among_blockers(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["as", "you", "choose", "among", "any", "of"]) {
        let _ = ts.eat_word("the");
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            let _ = ts.eat_phrase(&["blocking", "it"]);
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn parse_additional_non_mana_scale(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    // `for each <color> mana symbol in their (mana|activation) costs`
    if ts.eat_phrase(&["for", "each"])
        && let Some(w) = ts.peek_word()
        && let Some(color) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
    {
        ts.next_word();
        if ts.eat_phrase(&["mana", "symbol", "in", "their"])
            && ts.eat_any_word(&["mana", "activation"])
            && ts.eat_any_word(&["costs", "cost"])
        {
            return Some(ValueExpr::ChromaInManaCost {
                color,
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
            });
        }
    }
    ts.restore(cp);
    if let Ok(scale) = try_parse(ts, super::cond_ext::parse_static_scale_expr) {
        return Some(scale);
    }
    ts.restore(cp);
    None
}

fn parse_as_enters_becomes_mutation(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::ObjectMutation> {
    let cp = ts.checkpoint();
    let _ = ts.eat_any_word(&["a", "an"]);
    let base_pt = ts.next_base_pt();
    let mut subtypes = Vec::new();
    let mut add_types = CardTypeMask::EMPTY;
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(sub) = ts.vocab.lookup_subtype(&low) {
            subtypes.push(sub.to_string());
            ts.next_word();
        } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            add_types = add_types.union(ct);
            ts.next_word();
        } else {
            break;
        }
    }
    if base_pt.is_none() && subtypes.is_empty() && add_types.is_empty() {
        ts.restore(cp);
        return None;
    }
    let keep_existing_types = ts.eat_phrase(&["in", "addition", "to", "its", "other", "types"]);
    Some(crate::v2::ir::ObjectMutation::BecomeCreatureTypes {
        subtypes,
        add_types,
        keep_existing_types,
        base_pt,
        keywords: Vec::new(),
    })
}

fn eat_source_had_wither(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["its", "source", "had"])
        && matches!(
            try_parse(ts, crate::v2::keywords::parse_keyword_kind),
            Ok(KeywordKind::Wither)
        )
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_wave2_global_statics(
    ts: &mut TokenStream<'_>,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // `Cumulative upkeep-<effect>`
    if ts.eat_phrase(&["cumulative", "upkeep"])
        && ts.eat_em_dash()
        && let Some(body) = parse_cumulative_upkeep_body(ts)
    {
        return Some(StaticAbility::CumulativeUpkeepAction { body });
    }
    ts.restore(cp);

    // `<kind> counters can't be removed from <flt>`
    if let Ok(kind) = try_parse(ts, parse_counter_kind)
        && ts.eat_phrase(&["counters", "can't", "be", "removed", "from"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        return Some(StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::Group(Box::new(flt))),
            rule: RuleRestrictionKind::CountersCantBeRemoved(kind),
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `Combat damage that would be dealt by <flt> can't be prevented`
    if ts.eat_phrase(&["combat", "damage", "that", "would", "be", "dealt", "by"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["can't", "be", "prevented"])
    {
        return Some(StaticAbility::RuleRestriction {
            subject: None,
            rule: RuleRestrictionKind::CombatDamageByFilterCantBePrevented(Box::new(flt)),
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `Combat damage can't be prevented`
    if ts.eat_phrase(&["combat", "damage", "can't", "be", "prevented"]) {
        return Some(StaticAbility::RuleRestriction {
            subject: None,
            rule: RuleRestrictionKind::CombatDamageCantBePrevented,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `Damage isn't removed from <subj> during cleanup steps`
    if ts.eat_phrase(&["damage", "isn't", "removed", "from"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["during", "cleanup", "steps"])
    {
        return Some(StaticAbility::RuleRestriction {
            subject: Some(subj),
            rule: RuleRestrictionKind::DamageNotRemovedDuringCleanup,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `damage doesn't cause <player> to lose life`
    if ts.eat_phrase(&["damage", "doesn't", "cause"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["to", "lose", "life"])
    {
        return Some(StaticAbility::RuleRestriction {
            subject: None,
            rule: RuleRestrictionKind::DamageDoesntCauseLifeLoss,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `All damage is dealt to you as though its source had infect`
    if ts.eat_phrase(&["all", "damage", "is", "dealt", "to"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && eat_as_though_source_had_infect(ts)
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::DamageToYouAsInfect,
        ));
    }
    ts.restore(cp);

    // `All damage is dealt as though its source had wither`
    if ts.eat_phrase(&["all", "damage", "is", "dealt", "as", "though"]) && eat_source_had_wither(ts)
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::DamageAsThoughWither,
        ));
    }
    ts.restore(cp);

    // `The attacking player chooses how each creature blocks each combat`
    if matches!(
        try_parse(ts, parse_player_ref),
        Ok(PlayerRef::AttackingPlayer)
    ) && ts.eat_phrase(&[
        "chooses", "how", "each", "creature", "blocks", "each", "combat",
    ]) {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::AttackingPlayerChoosesBlockers,
        ));
    }
    ts.restore(cp);

    // `Rather than the attacking player, you assign the combat damage of each creature attacking you[. You can divide ...]`
    if ts.eat_phrase(&["rather", "than"])
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::AttackingPlayer)
        )
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["assign", "the", "combat", "damage", "of"])
    {
        let _ = ts.eat_word("each");
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            let attacking_you_only = ts.eat_phrase(&["attacking", "you"]);
            let divide_as_chosen = eat_divide_combat_damage_sentence(ts);
            return Some(StaticAbility::AssignAttackerDamage {
                filter: flt,
                attacking_you_only,
                divide_as_chosen,
            });
        }
    }
    ts.restore(cp);

    // `Unlock costs you pay cost {1} less`
    if ts.eat_phrase(&["unlock", "costs", "you", "pay", "cost"])
        && let Some(delta) = ts.eat_mana_cost()
        && ts.eat_word("less")
    {
        return Some(StaticAbility::UnlockCostReduction(delta));
    }
    ts.restore(cp);

    // `The monarch controls enchanted creature` / `<player> controls enchanted <perm>`
    if let Ok(controller) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["controls", "enchanted"])
        && ts.eat_any_word(&["creature", "permanent", "artifact", "land", "enchantment"])
    {
        return Some(StaticAbility::ControlEnchanted { controller });
    }
    ts.restore(cp);

    // `As <filter> enters, it becomes <mutation>`
    if ts.eat_word("as")
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_word("enters")
        && ts.eat_comma()
        && ts.eat_phrase(&["it", "becomes"])
        && let Some(mutation) = parse_as_enters_becomes_mutation(ts)
    {
        return Some(StaticAbility::AsFilterEntersMutate { filter, mutation });
    }
    ts.restore(cp);

    // `Activated abilities [of <flt>] cost an additional "<cost>" to activate [for each <scale>]`
    if ts.eat_phrase(&["activated", "abilities"]) {
        let subject = if ts.eat_word("of") {
            match try_parse(ts, parse_object_filter) {
                Ok(f) if !f.is_empty() => f,
                _ => {
                    ts.restore(cp);
                    return None;
                }
            }
        } else {
            ObjectFilter {
                is_ability: true,
                ..Default::default()
            }
        };
        if ts.eat_phrase(&["cost", "an", "additional"])
            && let Some(quoted) = ts.next_quoted()
            && let Some(cost) = parse_quoted_single_cost(ts, quoted)
            && ts.eat_phrase(&["to", "activate"])
        {
            let scale = parse_additional_non_mana_scale(ts);
            return Some(StaticAbility::AdditionalNonManaCost {
                subject,
                is_activation: true,
                mana_abilities_only: false,
                self_only: false,
                cost,
                scale,
            });
        }
    }
    ts.restore(cp);

    // `<flt> cost(s) an additional "<cost>" to cast [for each <scale>]`
    if let Ok(subject) = try_parse(ts, parse_object_filter)
        && !subject.is_empty()
        && ts.eat_any_phrase(&[
            &["cost", "an", "additional"],
            &["costs", "an", "additional"],
        ])
        && let Some(quoted) = ts.next_quoted()
        && let Some(cost) = parse_quoted_single_cost(ts, quoted)
        && ts.eat_phrase(&["to", "cast"])
    {
        let scale = parse_additional_non_mana_scale(ts);
        return Some(StaticAbility::AdditionalNonManaCost {
            subject,
            is_activation: false,
            mana_abilities_only: false,
            self_only: false,
            cost,
            scale,
        });
    }
    ts.restore(cp);

    parse_wave3_global_statics(ts, condition)
}

fn eat_as_though_source_had_infect(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["as", "though", "its", "source", "had", "infect"])
}

fn eat_in_text_of_spells_and_permanents(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["in", "the", "text", "of", "spells", "and", "permanents"])
}

fn eat_changed_to_chosen_color_word(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["are", "changed", "to", "the", "chosen", "color", "word"])
}

fn eat_exile_hand_then_draw(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["may", "exile", "all", "the", "cards", "from"])
        && matches!(try_parse(ts, parse_zone_ref), Ok(z) if z.zone == ZoneKind::Hand)
        && ts.eat_comma()
        && ts.eat_phrase(&["then", "draw", "that", "many", "cards"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_increase_or_decrease_result(ts: &mut TokenStream<'_>) -> Option<i8> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["increase", "or", "decrease", "the", "result", "by"])
        && let Some(delta) = ts.next_number(false).and_then(|v| i8::try_from(v).ok())
    {
        return Some(delta);
    }
    ts.restore(cp);
    None
}

fn eat_do_this_only_once_each_turn(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period() && ts.eat_phrase(&["do", "this", "only", "once", "each", "turn"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_of_that_kind_on_it(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["of", "that", "kind", "on", "it"])
}

pub(super) fn parse_ward_dont_trigger(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["ward", "abilities", "of"]) {
        let flt_opt = if ts.eat_phrase(&["those", "creatures"]) {
            Some(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                ..Default::default()
            })
        } else if let Ok(f) = try_parse(ts, parse_object_filter)
            && !f.is_empty()
        {
            Some(f)
        } else {
            None
        };
        if let Some(filter) = flt_opt
            && ts.eat_phrase(&["don't", "trigger"])
        {
            return Some(StaticAbility::TriggerModifier {
                kind: TriggerModifierKind::WardDontTrigger,
                filter,
                permanent_filter: None,
                extra_count: 0,
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_wave3_global_statics(
    ts: &mut TokenStream<'_>,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // `X can't be 0`
    if ts.eat_phrase(&["x", "can't", "be"]) && ts.next_number(false) == Some(0) {
        return Some(StaticAbility::GlobalFlag(StaticFlagKind::XCantBeZero));
    }
    ts.restore(cp);

    // `For each <mana_sym> in a cost, you may pay <N> life rather than pay that mana`
    if ts.eat_phrase(&["for", "each"])
        && let Some(symbol) = ts.next_mana()
        && ts.eat_phrase(&["in", "a", "cost"])
        && ts.eat_comma()
        && ts.eat_phrase(&["you", "may", "pay"])
        && let Some(life) = ts.next_number(false).and_then(|n| u16::try_from(n).ok())
        && ts.eat_phrase(&["life", "rather", "than", "pay", "that", "mana"])
    {
        return Some(StaticAbility::PayLifeInsteadOfManaSymbol { symbol, life });
    }
    ts.restore(cp);

    // `A deck can have up to <N> cards named ~`
    if ts.eat_phrase(&["a", "deck", "can", "have", "up", "to"])
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_phrase(&["cards", "named"])
        && ts.eat_tilde()
    {
        return Some(StaticAbility::GlobalFlag(StaticFlagKind::DeckMaxCopies(n)));
    }
    ts.restore(cp);

    // `Your life total can't change` / `<player>'s life total(s) can't change`
    if ts.eat_phrase(&["your", "life", "total", "can't", "change"]) {
        return Some(StaticAbility::PlayerRestriction {
            player: PlayerRef::You,
            restriction: crate::v2::ir::PlayerRestrictionKind::LifeTotalCantChange,
            condition: condition.clone(),
        });
    }
    if ts.eat_phrase(&["players'", "life", "totals", "can't", "change"]) {
        return Some(StaticAbility::PlayerRestriction {
            player: PlayerRef::EachPlayer,
            restriction: crate::v2::ir::PlayerRestrictionKind::LifeTotalCantChange,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `Each spell that would cost less than <N> mana to cast costs <N> mana to cast`
    if ts.eat_phrase(&["each", "spell", "that", "would", "cost", "less", "than"])
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_phrase(&["mana", "to", "cast", "costs"])
        && ts.next_number(false).and_then(|v| u8::try_from(v).ok()) == Some(n)
        && ts.eat_phrase(&["mana", "to", "cast"])
    {
        return Some(StaticAbility::GlobalFlag(StaticFlagKind::MinimumSpellCost(
            n,
        )));
    }
    ts.restore(cp);

    // `A player losing unspent mana causes that player to lose that much life`
    if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyPlayer))
        && ts.eat_phrase(&["losing", "unspent", "mana", "causes"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::ThatPlayer))
        && ts.eat_phrase(&["to", "lose", "that", "much", "life"])
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::UnspentManaLossDealsDamage,
        ));
    }
    ts.restore(cp);

    // `Each power-up ability of <flt> can be activated an additional time`
    if ts.eat_phrase(&["each", "power-up", "ability", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["can", "be", "activated", "an", "additional", "time"])
    {
        return Some(StaticAbility::SubjectRule {
            subject: SubjectRef::All(Box::new(flt)),
            rule: crate::v2::ir::SubjectStaticRule::ExtraPowerUpActivation,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    // `All instances of color words in the text of spells and permanents are changed to the chosen color word`
    if ts.eat_phrase(&["all", "instances", "of", "color", "words"])
        && eat_in_text_of_spells_and_permanents(ts)
        && eat_changed_to_chosen_color_word(ts)
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::ChangeAllColorWordsToChosen,
        ));
    }
    ts.restore(cp);

    // `While you're searching your library, you may cast ~ from your library`
    if ts.eat_phrase(&["while", "you're", "searching", "your", "library"])
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["may", "cast"])
        && ts.eat_tilde()
        && ts.eat_word("from")
        && matches!(try_parse(ts, parse_zone_ref), Ok(z) if z.zone == ZoneKind::Library)
    {
        return Some(StaticAbility::CastWhileSearchingLibrary);
    }
    ts.restore(cp);

    // `Any time you could mulligan and ~ is in your hand, you may exile all the cards from your hand, then draw that many cards`
    if ts.eat_phrase(&["any", "time", "you", "could", "mulligan", "and"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["is", "in"])
        && matches!(try_parse(ts, parse_zone_ref), Ok(z) if z.zone == ZoneKind::Hand)
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && eat_exile_hand_then_draw(ts)
    {
        return Some(StaticAbility::MulliganExileHandDraw);
    }
    ts.restore(cp);

    // `After you roll a die, you may <cost>. If you do, increase or decrease the result by <N>. [Do this only once each turn.]`
    if ts.eat_phrase(&["after", "you", "roll", "a", "die"])
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_word("may")
        && let Ok(mut costs) = try_parse(ts, parse_cost_list)
        && costs.len() == 1
        && ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && let Some(delta) = eat_increase_or_decrease_result(ts)
    {
        let once_each_turn = eat_do_this_only_once_each_turn(ts);
        return Some(StaticAbility::AfterDieRollModifyResult {
            cost: costs.remove(0),
            delta,
            once_each_turn,
        });
    }
    ts.restore(cp);

    // `Ward abilities of (those creatures | <flt>) don't trigger`
    if let Some(ward) = parse_ward_dont_trigger(ts) {
        return Some(ward);
    }
    ts.restore(cp);

    // `Mana abilities of (~ | <flt>) cost an additional <cost> to activate`
    if ts.eat_phrase(&["mana", "abilities", "of"]) {
        let subj_opt = if ts.eat_tilde() {
            Some((ObjectFilter::default(), true))
        } else if let Ok(f) = try_parse(ts, parse_object_filter)
            && !f.is_empty()
        {
            Some((f, false))
        } else {
            None
        };
        if let Some((subject, self_only)) = subj_opt
            && ts.eat_phrase(&["cost", "an", "additional"])
        {
            let cost_opt = if let Some(quoted) = ts.next_quoted() {
                parse_quoted_single_cost(ts, quoted)
            } else {
                let lcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && ts.eat_word("life")
                {
                    Some(Cost::PayLife(ValueExpr::Const(n)))
                } else {
                    ts.restore(lcp);
                    if let Ok(mut cs) = try_parse(ts, parse_cost_list)
                        && cs.len() == 1
                    {
                        Some(cs.remove(0))
                    } else {
                        None
                    }
                }
            };
            if let Some(cost) = cost_opt
                && ts.eat_phrase(&["to", "activate"])
            {
                let scale = parse_additional_non_mana_scale(ts);
                return Some(StaticAbility::AdditionalNonManaCost {
                    subject,
                    is_activation: true,
                    mana_abilities_only: true,
                    self_only,
                    cost,
                    scale,
                });
            }
        }
    }
    ts.restore(cp);

    // `For each kind of counter on ~, <subj> enters with a counter of that kind on it`
    if ts.eat_phrase(&["for", "each", "kind", "of", "counter", "on"])
        && ts.eat_tilde()
        && ts.eat_comma()
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["enters", "with", "a", "counter"])
        && eat_of_that_kind_on_it(ts)
    {
        let inner = StaticAbility::EntersWithCopyOfEachCounterKindOnSelf { subject };
        return Some(match condition.clone() {
            Some(c) => StaticAbility::Conditional {
                condition: c,
                inner: Box::new(inner),
            },
            None => inner,
        });
    }
    ts.restore(cp);

    // `For each basic land type among <flt>, ~ has landwalk of that type`
    if ts.eat_phrase(&["for", "each", "basic", "land", "type", "among"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_comma()
        && ts.eat_tilde()
        && ts.eat_phrase(&["has", "landwalk", "of", "that", "type"])
    {
        let inner = StaticAbility::LandwalkOfBasicTypesAmong {
            subject: SubjectRef::SelfObject,
            filter: flt,
        };
        return Some(match condition.clone() {
            Some(c) => StaticAbility::Conditional {
                condition: c,
                inner: Box::new(inner),
            },
            None => inner,
        });
    }
    ts.restore(cp);

    // `The top card of <zone> has <kws>`
    if ts.eat_phrase(&["the", "top", "card", "of"])
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
        && ts.eat_word("has")
        && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
        && !keywords.is_empty()
    {
        return Some(StaticAbility::GrantKeywords {
            subject: SubjectRef::TopCardOf(zone),
            keywords,
            condition: condition.clone(),
        });
    }
    ts.restore(cp);

    None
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

    // `Room abilities of dungeons <player> own(s) trigger an additional time`
    if ts.eat_phrase(&["room", "abilities", "of"])
        && let Some(filter) = parse_dungeon_owner_filter(ts)
        && ts.eat_phrase(&["trigger", "an", "additional", "time"])
    {
        return Ok(StaticAbility::TriggerModifier {
            kind: TriggerModifierKind::AdditionalOnDungeonRoom,
            filter,
            permanent_filter: None,
            extra_count: 1,
        });
    }
    ts.restore(cp);

    // `If turning <flt> face up causes a triggered ability of <perm_flt> to trigger, that ability triggers an additional time`
    if ts.eat_phrase(&["if", "turning"])
        && let Ok(event_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["face", "up", "causes", "a", "triggered", "ability", "of"])
        && let Some(permanent_filter) = parse_doubler_tail(ts)
    {
        return Ok(StaticAbility::TriggerModifier {
            kind: TriggerModifierKind::AdditionalOnTurnFaceUp,
            filter: event_filter,
            permanent_filter: Some(permanent_filter),
            extra_count: 1,
        });
    }
    ts.restore(cp);

    // `If you casting or copying <flt> causes a triggered ability of <perm_flt> to trigger, ...`
    if ts.eat_phrase(&["if", "you", "casting", "or", "copying"])
        && let Ok(mut event_filter) = try_parse(ts, parse_object_filter)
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

fn parse_dungeon_owner_filter(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_word("dungeons")
        && let Ok(owner_player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["own", "owns"])
    {
        let owner = match owner_player {
            PlayerRef::You => Some(ControllerRelation::OwnerYou),
            PlayerRef::EachOpponent | PlayerRef::AnyOpponent => {
                Some(ControllerRelation::OwnerOpponent)
            }
            _ => None,
        };
        return Some(ObjectFilter {
            subtypes: vec!["Dungeon".to_string()],
            owner,
            ..Default::default()
        });
    }
    ts.restore(cp);
    None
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
