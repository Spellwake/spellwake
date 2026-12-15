//! Global, combat-rule, trigger-doubler, and extended keyword static abilities for `v2`.

use crate::ast::{CardTypeMask, CompareOp, ControllerRelation, StatKind};
use crate::v2::cost::parse_cost_list;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, CastPermissionMode, CharacteristicKind, ChoiceKind, ConditionExpr, Cost,
    CountSpec, DraftLookTarget, DraftTiming, Duration, Effect, EntryModifiers, FilterFlags,
    FilterPredicate, KeywordKind, KeywordParam, KeywordSpec, NoteKind, ObjectFilter,
    ObjectMutation, ObjectStateAction, PlayerActionKind, PlayerMutation, PlayerRef,
    RuleRestrictionKind, StatBound, StaticAbility, StaticFlagKind, SubjectRef, TriggerModifierKind,
    ValueExpr, ZoneDest, ZoneKind, ZoneOpKind, ZoneOwner, ZoneRef,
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

    // 1b. `rather than pay ~'s mana cost, you may have <player> gain <N> life` (`Skyshroud Cutter`, `Invigorate`, `Reverent Silence`)
    if eat_rather_than_pay_self_mana_cost(ts)
        && let Some((player, amount)) = parse_have_player_gain_life(ts)
    {
        return Ok(StaticAbility::ZoneCastPermission {
            player: PlayerRef::You,
            filter: None,
            subject: Some(SubjectRef::SelfObject),
            zone: None,
            mode: CastPermissionMode::AlternativeCost(vec![Cost::HavePlayerGainLife {
                player,
                amount,
            }]),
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
            kind: TriggerModifierKind::AdditionalOnDealtDamage,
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

    // 5f. Restored Commander deckbuilding, Archenemy set-in-motion, Wave 8, and Wave 9 orthogonal global statics
    if let Some(st) = parse_commander_and_wave8_global_statics(ts, &condition) {
        return Ok(st);
    }
    ts.restore(cp);
    if let Some(st) = parse_wave9_global_statics(ts, &condition) {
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
                    total: false,
                    base: false,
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
        // `no cards with a silver, gold, orange, or purple expansion symbol` (`Lutri, Pauper Otter`)
        if ts.eat_phrase(&["no", "cards", "with", "a"]) {
            let mut symbol_colors = 0u8;
            while let Some(w) = ts.peek_word() {
                if matches!(
                    w.to_ascii_lowercase().as_str(),
                    "silver" | "gold" | "orange" | "purple"
                ) {
                    ts.next_word();
                    symbol_colors += 1;
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("or");
                } else {
                    break;
                }
            }
            if symbol_colors == 4 && ts.eat_phrase(&["expansion", "symbol"]) {
                return Some(StaticAbility::CompanionRestriction(Box::new(
                    ConditionExpr::StartingDeckNoExpansionSymbolColors,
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
        // `exactly <N> copies of each nonland card` (`Lutri, Second Time's the Charm`)
        if ts.eat_word("exactly")
            && let Some(n) = ts.next_number(false)
            && (ts.eat_word("copies") || ts.eat_word("copy"))
            && ts.eat_phrase(&["of", "each", "nonland", "card"])
            && let Ok(count) = u8::try_from(n)
        {
            let deck_subj = SubjectRef::All(Box::new(ObjectFilter {
                forbidden_types: CardTypeMask::LAND,
                ..Default::default()
            }));
            let pred_flt = ObjectFilter {
                predicates: vec![FilterPredicate::ExactCopyCount(count)],
                ..Default::default()
            };
            return Some(StaticAbility::CompanionRestriction(Box::new(
                ConditionExpr::SubjectMatches {
                    subject: Box::new(deck_subj),
                    filter: Box::new(pred_flt),
                },
            )));
        }
        ts.restore(c_cp);
        // `only <filter> [and land cards]` (`Keruga, the Macrosage`)
        if ts.eat_word("only")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            let also_lands = ts.eat_phrase(&["and", "land", "cards"]);
            let deck_subj = SubjectRef::All(Box::new(ObjectFilter {
                any_card: true,
                ..Default::default()
            }));
            let inner =
                StaticAbility::CompanionRestriction(Box::new(ConditionExpr::SubjectMatches {
                    subject: Box::new(deck_subj),
                    filter: Box::new(flt),
                }));
            return Some(if also_lands {
                StaticAbility::DeckAlsoAllowsLands {
                    inner: Box::new(inner),
                }
            } else {
                inner
            });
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
        if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            add_types = add_types.union(ct);
            ts.next_word();
        } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
            subtypes.push(sub.to_string());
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

pub(super) fn parse_ward_dont_trigger(
    ts: &mut TokenStream<'_>,
    preceding_subject: Option<&ObjectFilter>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["ward", "abilities", "of"]) {
        let flt_opt = if ts.eat_phrase(&["those", "creatures"]) {
            Some(
                preceding_subject
                    .filter(|f| !f.is_empty())
                    .cloned()
                    .unwrap_or_else(|| ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
            )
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

    // `A deck can have up to <N> cards named (~|<Name>)` (`Relentless Rats`, `Nazgûl`, `Seven Dwarves`)
    if ts.eat_phrase(&["a", "deck", "can", "have", "up", "to"])
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_phrase(&["cards", "named"])
    {
        if ts.eat_tilde() {
            return Some(StaticAbility::GlobalFlag(StaticFlagKind::DeckMaxCopies(n)));
        }
        if let Some(name) = super::cond_ext::parse_card_name_words(ts) {
            return Some(StaticAbility::DeckMaxCopiesNamed { max: n, name });
        }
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
    if let Some(ward) = parse_ward_dont_trigger(ts, None) {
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

    if let Some(st) = parse_stage4c_global_statics(ts) {
        return Some(st);
    }
    ts.restore(cp);

    if let Some(st) = parse_draft_phase_rule(ts) {
        return Some(st);
    }
    ts.restore(cp);

    None
}

fn eat_rather_than_pay_self_mana_cost(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["rather", "than", "pay"])
        && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        && ts.eat_phrase(&["'s", "mana", "cost"])
        && ts.eat_comma()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_have_player_gain_life(ts: &mut TokenStream<'_>) -> Option<(PlayerRef, ValueExpr)> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "may", "have"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("gain")
        && let Ok(amount) = try_parse(ts, super::cond_ext::parse_static_value_expr)
        && ts.eat_word("life")
    {
        return Some((player, amount));
    }
    ts.restore(cp);
    None
}

fn parse_stage4c_global_statics(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // `effects from spells named <Name1> count it as <card_flt> named <Name2>` (`Pardic Firecat`, `Diligent Farmhand`)
    if ts.eat_phrase(&["effects", "from", "spells", "named"])
        && let Some(spell_name) = super::cond_ext::parse_card_name_words(ts)
        && ts.eat_phrase(&["count", "it", "as"])
        && let Ok(card_flt) = try_parse(ts, parse_object_filter)
        && card_flt.any_card
        && ts.eat_word("named")
        && let Some(count_as) = super::cond_ext::parse_card_name_words(ts)
    {
        return Some(StaticAbility::EffectsCountAsNamed {
            spell_name,
            count_as,
        });
    }
    ts.restore(cp);

    // `Planeswalkers' loyalty abilities you activate cost an additional +<N> to activate` (`Carth the Lion`)
    if ts.eat_phrase(&["planeswalkers'", "loyalty", "abilities"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["activate", "cost", "an", "additional"])
    {
        let sign: i8 = match ts.peek().map(|t| &t.kind) {
            Some(crate::v2::lexer::TokenKind::Plus) => {
                let _ = ts.next_tok();
                1
            }
            Some(crate::v2::lexer::TokenKind::Minus) => {
                let _ = ts.next_tok();
                -1
            }
            _ => 0,
        };
        if sign != 0
            && let Some(n) = ts.next_number(false).and_then(|v| i8::try_from(v).ok())
            && ts.eat_phrase(&["to", "activate"])
        {
            return Some(StaticAbility::LoyaltyAbilitiesCostAdditionalDelta(
                sign.saturating_mul(n),
            ));
        }
    }
    ts.restore(cp);

    // `As you cascade, <effects>` (`Averna, the Chaos Bloom`)
    if ts.eat_phrase(&["as", "you", "cascade"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !body.is_empty()
    {
        return Some(StaticAbility::AsYouCascade(body));
    }
    ts.restore(cp);

    // `Spend only colored mana on X.` (`Emblazoned Golem`; trailing companion sentence parsed by `parse_max_mana_per_color_companion`)
    if ts.eat_phrase(&["spend", "only", "colored", "mana", "on", "x"]) {
        return Some(StaticAbility::SpendOnlyColoredManaOnX);
    }
    ts.restore(cp);

    None
}

fn parse_no_more_than_count(ts: &mut TokenStream<'_>) -> Option<i32> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["no", "more", "than"])
        && let Some(n) = ts.next_number(false)
    {
        return Some(n);
    }
    ts.restore(cp);
    None
}

fn eat_spent_this_way_tail(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["may", "be", "spent", "this", "way"])
}

/// Companion sentence for `Emblazoned Golem`:
/// `No more than one mana of each color may be spent this way.`
pub(super) fn parse_max_mana_per_color_companion(
    ts: &mut TokenStream<'_>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if parse_no_more_than_count(ts) == Some(1)
        && ts.eat_phrase(&["mana", "of", "each", "color"])
        && eat_spent_this_way_tail(ts)
    {
        return Some(StaticAbility::MaxOneManaPerColorSpentThisWay);
    }
    ts.restore(cp);
    None
}

/// Companion sentence for `Archdemon of Paliano`:
/// `After you draft three cards this way, turn ~ face down.`
pub(super) fn parse_after_draft_turn_face_down(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["after", "you", "draft"])
        && let Some(count) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_phrase(&["cards", "this", "way"])
        && ts.eat_comma()
        && let Some(act) = parse_draft_turn_face_down(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::AfterDraftingCount(count),
            body: vec![act],
        });
    }
    ts.restore(cp);
    None
}

fn parse_draft_turn_face_down(ts: &mut TokenStream<'_>) -> Option<Effect> {
    let cp = ts.checkpoint();
    if ts.eat_word("turn") && ts.eat_tilde() && ts.eat_phrase(&["face", "down"]) {
        return Some(Effect::MutateObject {
            subject: SubjectRef::SelfObject,
            mutation: ObjectMutation::StateAction(ObjectStateAction::TurnFaceDown),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    None
}

fn parse_draft_note_action(ts: &mut TokenStream<'_>) -> Option<Effect> {
    let cp = ts.checkpoint();
    if !ts.eat_word("note") {
        return None;
    }
    let kind = if ts.eat_phrase(&["its", "name"]) {
        Some(NoteKind::CardName)
    } else if ts.eat_phrase(&["its", "creature", "types"]) {
        Some(NoteKind::CreatureTypes)
    } else if ts.eat_phrase(&["the", "player", "who", "passed", "it", "to", "you"]) {
        Some(NoteKind::PlayerWhoPassed)
    } else if ts.eat_phrase(&["how", "many", "cards", "you've", "drafted"])
        && ts.eat_phrase(&["this", "draft", "round"])
    {
        let inc_cp = ts.checkpoint();
        if !(ts.eat_comma() && ts.eat_word("including") && ts.eat_tilde()) {
            ts.restore(inc_cp);
        }
        Some(NoteKind::CardsDraftedThisRound)
    } else {
        None
    };
    if let Some(kind) = kind {
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::NoteCharacteristic(kind),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    None
}

fn eat_unviewed_pack_qualifier(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["not", "being", "looked", "at"])
        && ts.eat_phrase(&["by", "another", "player"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_draft_pack_item(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if !ts.eat_word("any") {
        return false;
    }
    let unopened = ts.eat_word("unopened");
    if !ts.eat_phrase(&["booster", "pack"]) {
        ts.restore(cp);
        return false;
    }
    if unopened && ts.eat_phrase(&["in", "the", "draft"]) {
        return true;
    }
    if !unopened && eat_unviewed_pack_qualifier(ts) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_draft_next_card_target(ts: &mut TokenStream<'_>) -> Option<DraftLookTarget> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["from", "this", "booster", "pack"]) {
        return Some(DraftLookTarget::NextCardFromThisPack);
    }
    if ts.eat_phrase(&["by", "a", "player", "of", "your", "choice"]) {
        return Some(DraftLookTarget::NextCardByChosenPlayer);
    }
    ts.restore(cp);
    None
}

fn parse_draft_look_at_action(ts: &mut TokenStream<'_>) -> Option<Effect> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["look", "at"]) {
        return None;
    }
    // `the next card drafted from this booster pack` (`Cogwork Spy`)
    // `the next card drafted by a player of your choice` (`Illusionary Informant`)
    if ts.eat_phrase(&["the", "next", "card", "drafted"])
        && let Some(target) = parse_draft_next_card_target(ts)
    {
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::LookAtDraftPackOrNextCard(target),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    if !ts.eat_phrase(&["look", "at"]) {
        return None;
    }
    // `any unopened booster pack in the draft [or any booster pack not being looked at by another player]` (`Whispergear Sneak`)
    if parse_draft_pack_item(ts) {
        loop {
            let sep_cp = ts.checkpoint();
            if !ts.eat_word("or") {
                break;
            }
            if !parse_draft_pack_item(ts) {
                ts.restore(sep_cp);
                break;
            }
        }
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::LookAtDraftPackOrNextCard(
                DraftLookTarget::UnopenedOrUnviewedPack,
            ),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    None
}

fn parse_draft_action_atom(ts: &mut TokenStream<'_>) -> Option<Effect> {
    let cp = ts.checkpoint();
    if let Some(eff) = parse_draft_turn_face_down(ts) {
        return Some(eff);
    }
    if let Some(eff) = parse_draft_note_action(ts) {
        return Some(eff);
    }
    if let Some(eff) = parse_draft_look_at_action(ts) {
        return Some(eff);
    }
    // `draft an additional card from that booster pack` (`Cogwork Librarian`, `Leovold's Operative`)
    if ts.eat_phrase(&["draft", "an", "additional", "card"])
        && ts.eat_phrase(&["from", "that", "booster", "pack"])
    {
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::Action(PlayerActionKind::DraftAdditionalCard),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    // `draft each <flt> in that booster pack [, one at a time]` (`Agent of Acquisitions`)
    if ts.eat_phrase(&["draft", "each"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && (flt.zones.iter().any(|z| z.zone == ZoneKind::BoosterPack)
            || ts.eat_phrase(&["in", "that", "booster", "pack"]))
    {
        let ocp = ts.checkpoint();
        if !(ts.eat_comma() && ts.eat_phrase(&["one", "at", "a", "time"])) {
            ts.restore(ocp);
        }
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::Action(PlayerActionKind::DraftEntireBoosterPack),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    // `put ~ into that booster pack` (`Cogwork Librarian`)
    if ts.eat_word("put") && ts.eat_tilde() && ts.eat_phrase(&["into", "that", "booster", "pack"]) {
        return Some(Effect::ZoneOp {
            actor: PlayerRef::You,
            op: ZoneOpKind::Move,
            subject: SubjectRef::SelfObject,
            from: Vec::new(),
            to: Some(ZoneDest {
                zone: ZoneKind::BoosterPack,
                owner: ZoneOwner::Default,
                library_position: None,
                library_order: None,
                under_control: None,
            }),
            modifiers: EntryModifiers::default(),
            except: None,
            count: None,
        });
    }
    ts.restore(cp);
    // `pass the next booster pack without drafting <card_flt> from it` (`Leovold's Operative`)
    if ts.eat_phrase(&["pass", "the", "next", "booster", "pack"])
        && ts.eat_phrase(&["without", "drafting"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && (flt
            .predicates
            .iter()
            .any(|p| matches!(p, FilterPredicate::AmongPriorCards))
            || ts.eat_phrase(&["from", "it"]))
    {
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::Action(PlayerActionKind::PassNextBoosterWithoutDrafting),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    // `remove it from the draft face down/up` (`Cogwork Grinder`, `Animus of Predation`)
    if ts.eat_phrase(&["remove", "it", "from", "the", "draft"]) {
        if ts.eat_phrase(&["face", "down"]) {
            return Some(Effect::MutatePlayer {
                player: PlayerRef::You,
                mutation: PlayerMutation::Action(PlayerActionKind::RemoveFromDraftFaceDown),
                duration: Duration::Instant,
            });
        }
        if ts.eat_phrase(&["face", "up"]) {
            return Some(Effect::MutatePlayer {
                player: PlayerRef::You,
                mutation: PlayerMutation::Action(PlayerActionKind::RemoveFromDraftFaceUp),
                duration: Duration::Instant,
            });
        }
    }
    ts.restore(cp);
    // `add a booster pack to the draft` (`Lore Seeker`)
    if ts.eat_phrase(&["add", "a", "booster", "pack", "to", "the", "draft"]) {
        return Some(Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::Action(PlayerActionKind::AddBoosterPackToDraft),
            duration: Duration::Instant,
        });
    }
    ts.restore(cp);
    // `reveal it` / `reveal the next card you draft` (`Smuggler Captain`, `Aether Searcher`, etc.)
    if ts.eat_word("reveal") {
        if ts.eat_word("it") {
            return Some(Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Reveal,
                subject: SubjectRef::Anaphora(AnaphoraRef::It),
                from: Vec::new(),
                to: None,
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            });
        }
        if ts.eat_phrase(&["the", "next", "card", "you", "draft"]) {
            return Some(Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Reveal,
                subject: SubjectRef::Anaphora(AnaphoraRef::ThatCard),
                from: Vec::new(),
                to: None,
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            });
        }
    }
    ts.restore(cp);
    // `<player> can't draft <cards> for the rest of this draft round` (`Agent of Acquisitions`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["can't", "draft"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && ts.eat_phrase(&["for", "the", "rest", "of", "this", "draft", "round"])
    {
        return Some(Effect::ApplyContinuous {
            effect: Box::new(StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::Player(player)),
                rule: RuleRestrictionKind::CantDraftRestOfRound,
                condition: None,
            }),
            duration: Duration::RestOfDraftRound,
        });
    }
    ts.restore(cp);
    None
}

fn parse_draft_action_list(ts: &mut TokenStream<'_>) -> Vec<Effect> {
    let mut actions = Vec::new();
    let Some(first) = parse_draft_action_atom(ts) else {
        return actions;
    };
    actions.push(first);
    loop {
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_join = ts.eat_any_word(&["then", "and"]);
        if !had_comma && !had_join {
            ts.restore(sep_cp);
            break;
        }
        let _ = ts.eat_word("then");
        if let Some(act) = parse_draft_action_atom(ts) {
            actions.push(act);
        } else {
            ts.restore(sep_cp);
            break;
        }
    }
    actions
}

fn parse_draft_color_choice_seq(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    let parse_item = |s: &mut TokenStream<'_>| -> Option<Effect> {
        let icp = s.checkpoint();
        if let Ok(chooser) = try_parse(s, parse_player_ref)
            && s.eat_any_word(&["choose", "chooses"])
            && (s.eat_phrase(&["a", "third"]) || s.eat_any_word(&["a", "another"]))
            && s.eat_word("color")
        {
            return Some(Effect::PromptChoice {
                chooser,
                kind: ChoiceKind::ChooseCharacteristic(CharacteristicKind::Color),
            });
        }
        s.restore(icp);
        None
    };
    let Some(first) = parse_item(ts) else {
        ts.restore(cp);
        return None;
    };
    let mut effects = vec![first];
    loop {
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_then = ts.eat_any_word(&["then", "and"]);
        if !had_comma && !had_then {
            ts.restore(sep_cp);
            break;
        }
        let _ = ts.eat_word("then");
        if let Some(next_eff) = parse_item(ts) {
            effects.push(next_eff);
        } else {
            ts.restore(sep_cp);
            break;
        }
    }
    Some(effects)
}

fn parse_draft_guess_name_sentence(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "next", "time"])
        && let Ok(drafter) = try_parse(ts, parse_player_ref)
        && ts.eat_word("drafts")
        && let Ok(card_flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["from", "this", "booster", "pack"])
        && ts.eat_comma()
        && ts.eat_phrase(&["guess", "that", "card's", "name"])
    {
        let mut body = vec![Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::GuessCardNameOnDraft {
                drafter,
                filter: Box::new(card_flt.clone()),
            },
            duration: Duration::Instant,
        }];
        let s2_cp = ts.checkpoint();
        if ts.eat_period()
            && ts.eat_word("then")
            && let Ok(revealer) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["reveals", "the", "drafted", "card"])
        {
            let actor = if revealer == PlayerRef::ThatPlayer {
                drafter
            } else {
                revealer
            };
            body.push(Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Reveal,
                subject: SubjectRef::Group(Box::new(card_flt)),
                from: vec![ZoneRef {
                    zone: ZoneKind::BoosterPack,
                    owner: ZoneOwner::Default,
                }],
                to: None,
                modifiers: EntryModifiers::default(),
                except: None,
                count: Some(CountSpec {
                    count: ValueExpr::Const(1),
                    up_to: false,
                    any_number: false,
                }),
            });
        } else {
            ts.restore(s2_cp);
        }
        return Some(body);
    }
    ts.restore(cp);
    None
}

fn parse_draft_optional_if_you_do(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["you", "may"]) {
        return None;
    }
    let actions = parse_draft_action_list(ts);
    if actions.is_empty() {
        ts.restore(cp);
        return None;
    }
    let mut body = vec![Effect::Optional {
        actor: PlayerRef::You,
        body: actions,
    }];
    let follow_cp = ts.checkpoint();
    if ts.eat_period() && ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
        let follow = parse_draft_action_list(ts);
        if !follow.is_empty() {
            body.push(Effect::IfPrevious {
                succeeded: true,
                body: follow,
            });
            return Some(body);
        }
    }
    ts.restore(follow_cp);
    Some(body)
}

fn parse_draft_phase_rule(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // 1. `Reveal ~ as you draft it [and <actions> | . <sentence(s)>]`
    if ts.eat_word("reveal") && ts.eat_tilde() && ts.eat_phrase(&["as", "you", "draft", "it"]) {
        let mut body = Vec::new();
        if ts.eat_word("and") {
            let acts = parse_draft_action_list(ts);
            if !acts.is_empty() {
                body.extend(acts);
                return Some(StaticAbility::DraftPhaseRule {
                    timing: DraftTiming::RevealAsDraft,
                    body,
                });
            }
        } else if ts.eat_period() {
            let after_cp = ts.checkpoint();
            if ts.eat_phrase(&["after", "you", "draft"])
                && ts.eat_tilde()
                && ts.eat_comma()
                && let Some(opt_body) = parse_draft_optional_if_you_do(ts)
            {
                body.extend(opt_body);
                return Some(StaticAbility::DraftPhaseRule {
                    timing: DraftTiming::RevealAsDraft,
                    body,
                });
            }
            ts.restore(after_cp);
            if let Some(guess_body) = parse_draft_guess_name_sentence(ts) {
                body.extend(guess_body);
                return Some(StaticAbility::DraftPhaseRule {
                    timing: DraftTiming::RevealAsDraft,
                    body,
                });
            }
            if let Some(color_body) = parse_draft_color_choice_seq(ts) {
                body.extend(color_body);
                return Some(StaticAbility::DraftPhaseRule {
                    timing: DraftTiming::RevealAsDraft,
                    body,
                });
            }
            if let Some(opt_body) = parse_draft_optional_if_you_do(ts) {
                body.extend(opt_body);
                return Some(StaticAbility::DraftPhaseRule {
                    timing: DraftTiming::RevealAsDraft,
                    body,
                });
            }
            let acts = parse_draft_action_list(ts);
            if !acts.is_empty() {
                body.extend(acts);
                return Some(StaticAbility::DraftPhaseRule {
                    timing: DraftTiming::RevealAsDraft,
                    body,
                });
            }
        }
    }
    ts.restore(cp);

    // 2. `As you draft <flt>, you may <actions>[. If you do, <actions>]`
    if ts.eat_phrase(&["as", "you", "draft"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_comma()
        && let Some(body) = parse_draft_optional_if_you_do(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::AsYouDraft(flt),
            body,
        });
    }
    ts.restore(cp);

    // 3. `During the draft, you may turn ~ face down. If you do, <look_at>`
    if ts.eat_phrase(&["during", "the", "draft"])
        && ts.eat_comma()
        && let Some(body) = parse_draft_optional_if_you_do(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::DuringDraft,
            body,
        });
    }
    ts.restore(cp);

    // 4. `Before you shuffle your deck to start the game, you may reveal ~ from your deck and exile [<N> or more] <flt> you drafted that isn't/aren't in your deck`
    if eat_before_shuffle_timing(ts)
        && let Some(body) = parse_reveal_self_and_exile_drafted(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::BeforeShuffleToStart,
            body,
        });
    }
    ts.restore(cp);

    // 5. `Immediately after the draft, <draft pool exchange sentences>` (`Deal Broker`)
    if ts.eat_phrase(&["immediately", "after", "the", "draft"])
        && ts.eat_comma()
        && let Some(body) = parse_draft_pool_sentences(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::ImmediatelyAfterDraft,
            body,
        });
    }
    ts.restore(cp);

    // 6. `Instead of drafting <flt> from a booster pack, you may draft each ...` (`Agent of Acquisitions`)
    if ts.eat_phrase(&["instead", "of", "drafting"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && (flt.zones.iter().any(|z| z.zone == ZoneKind::BoosterPack)
            || ts.eat_phrase(&["from", "a", "booster", "pack"]))
        && ts.eat_comma()
        && let Some(body) = parse_draft_optional_if_you_do(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::InsteadOfDrafting,
            body,
        });
    }
    ts.restore(cp);

    // 7. `As you create your deck, circle <N> of the colors below` (`Cryptic Spires`)
    if ts.eat_phrase(&["as", "you", "create", "your", "deck"])
        && ts.eat_comma()
        && ts.eat_word("circle")
        && ts.next_number(false) == Some(2)
        && ts.eat_phrase(&["of", "the", "colors", "below"])
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: DraftTiming::AsYouCreateDeck,
            body: vec![Effect::MutatePlayer {
                player: PlayerRef::You,
                mutation: PlayerMutation::Action(PlayerActionKind::CircleTwoColors),
                duration: Duration::Instant,
            }],
        });
    }
    ts.restore(cp);

    None
}

fn eat_before_shuffle_timing(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["before", "you", "shuffle", "your", "deck"])
        && ts.eat_phrase(&["to", "start", "the", "game"])
        && ts.eat_comma()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_drafted_not_in_deck(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "drafted"])
        && ts.eat_any_phrase(&[
            &["that", "isn't", "in", "your", "deck"],
            &["that", "aren't", "in", "your", "deck"],
        ])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_reveal_self_and_exile_drafted(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["you", "may", "reveal"])
        || !ts.eat_tilde()
        || !ts.eat_phrase(&["from", "your", "deck"])
    {
        ts.restore(cp);
        return None;
    }
    if !ts.eat_phrase(&["and", "exile"]) {
        ts.restore(cp);
        return None;
    }
    let min_count = {
        let ncp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
        {
            Some(n)
        } else {
            ts.restore(ncp);
            None
        }
    };
    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        let already_drafted = flt
            .predicates
            .iter()
            .any(|p| matches!(p, FilterPredicate::DraftedNotInDeck));
        if already_drafted || eat_drafted_not_in_deck(ts) {
            if !already_drafted {
                flt.predicates.push(FilterPredicate::DraftedNotInDeck);
            }
            let count = min_count.map(|n| CountSpec {
                count: ValueExpr::Const(n),
                up_to: false,
                any_number: false,
            });
            return Some(vec![Effect::Optional {
                actor: PlayerRef::You,
                body: vec![
                    Effect::ZoneOp {
                        actor: PlayerRef::You,
                        op: ZoneOpKind::Reveal,
                        subject: SubjectRef::SelfObject,
                        from: vec![ZoneRef {
                            zone: ZoneKind::Library,
                            owner: ZoneOwner::You,
                        }],
                        to: None,
                        modifiers: EntryModifiers::default(),
                        except: None,
                        count: None,
                    },
                    Effect::ZoneOp {
                        actor: PlayerRef::You,
                        op: ZoneOpKind::Exile {
                            face_down: false,
                            counters: None,
                        },
                        subject: SubjectRef::Group(Box::new(flt)),
                        from: vec![ZoneRef {
                            zone: ZoneKind::DraftPool,
                            owner: ZoneOwner::You,
                        }],
                        to: None,
                        modifiers: EntryModifiers::default(),
                        except: None,
                        count,
                    },
                ],
            }]);
        }
    }
    ts.restore(cp);
    None
}

fn parse_draft_pool_sentence(ts: &mut TokenStream<'_>) -> Option<Effect> {
    let cp = ts.checkpoint();
    let actor = try_parse(ts, parse_player_ref).ok()?;
    if !ts.eat_word("may") {
        ts.restore(cp);
        return None;
    }
    let act_cp = ts.checkpoint();
    // `reveal <flt> in your card pool`
    if ts.eat_word("reveal")
        && let Ok(card_flt) = try_parse(ts, parse_object_filter)
        && (card_flt.zones.iter().any(|z| z.zone == ZoneKind::DraftPool)
            || ts.eat_phrase(&["in", "your", "card", "pool"]))
    {
        return Some(Effect::Optional {
            actor,
            body: vec![Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Reveal,
                subject: SubjectRef::Group(Box::new(card_flt)),
                from: vec![ZoneRef {
                    zone: ZoneKind::DraftPool,
                    owner: ZoneOwner::You,
                }],
                to: None,
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            }],
        });
    }
    ts.restore(act_cp);
    // `offer you <N> <flt> in their card pool [in exchange]`
    if ts.eat_phrase(&["offer", "you"])
        && let Some(n) = ts.next_number(false)
        && let Ok(offer_flt) = try_parse(ts, parse_object_filter)
        && offer_flt.any_card
        && (offer_flt
            .zones
            .iter()
            .any(|z| z.zone == ZoneKind::DraftPool)
            || ts.eat_phrase(&["in", "their", "card", "pool"]))
    {
        let _ = ts.eat_phrase(&["in", "exchange"]);
        return Some(Effect::Optional {
            actor,
            body: vec![Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Count(ValueExpr::Const(n)),
                body: vec![Effect::MutatePlayer {
                    player: actor,
                    mutation: PlayerMutation::Action(PlayerActionKind::OfferCardInPoolExchange),
                    duration: Duration::Instant,
                }],
            }],
        });
    }
    ts.restore(act_cp);
    // `accept any <N> offer`
    if ts.eat_phrase(&["accept", "any"]) && ts.next_number(false) == Some(1) && ts.eat_word("offer")
    {
        return Some(Effect::Optional {
            actor,
            body: vec![Effect::MutatePlayer {
                player: actor,
                mutation: PlayerMutation::Action(PlayerActionKind::AcceptOneOffer),
                duration: Duration::Instant,
            }],
        });
    }
    ts.restore(cp);
    None
}

fn parse_draft_pool_sentences(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let mut effects = Vec::new();
    while let Some(eff) = parse_draft_pool_sentence(ts) {
        effects.push(eff);
        let p_cp = ts.checkpoint();
        if !ts.eat_period() {
            ts.restore(p_cp);
            break;
        }
    }
    if effects.is_empty() {
        None
    } else {
        Some(effects)
    }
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

    // `<Type/Subtype> offering`
    if let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        let flt_opt = if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            Some(ObjectFilter {
                all_types: ct,
                ..Default::default()
            })
        } else {
            ts.vocab.lookup_subtype(&low).map(|sub| ObjectFilter {
                subtypes: vec![sub.to_string()],
                ..Default::default()
            })
        };
        if let Some(flt) = flt_opt {
            ts.next_word();
            if ts.eat_word("offering") {
                kws.push(KeywordSpec {
                    kind: KeywordKind::Offering,
                    param: Some(KeywordParam::Filter(Box::new(flt))),
                });
                return Some(grant_self_keywords(kws, condition));
            }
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
                        total: false,
                        base: false,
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

/// Commander deckbuilding rules, Archenemy `As you set ~ in motion`, and Wave 8 global statics.
fn parse_commander_and_wave8_global_statics(
    ts: &mut TokenStream<'_>,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    use crate::v2::ir::{
        CommanderColorIdentityAllowance, CommanderDeckRuleKind, CommanderLandAllowance,
        ForbiddenActionKind,
    };
    let cp = ts.checkpoint();
    let wrap = |st: StaticAbility| super::player_rules::wrap_optional_cond(st, condition.clone());

    // `As you set ~ in motion, <effects>` (`Bow to My Command`)
    if ts.eat_phrase(&["as", "you", "set"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["in", "motion"])
        && ts.eat_comma()
        && let Ok(effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !effs.is_empty()
    {
        return Some(wrap(StaticAbility::AsSetInMotion(effs)));
    }
    ts.restore(cp);

    // `A deck with this commander ...` (`Grizzlegom`, `Maular`, `Seluma`, `Everforger`, `Unluckiest`, `Valko`, `Whtz`)
    if ts.eat_phrase(&["a", "deck", "with", "this", "commander"]) {
        if ts.eat_phrase(&["has", "no", "maximum", "deck", "size"]) {
            return Some(wrap(StaticAbility::CommanderDeckRule(
                CommanderDeckRuleKind::NoMaxDeckSize,
            )));
        }
        if ts.eat_phrase(&["can", "have", "any", "land", "cards"]) {
            return Some(wrap(StaticAbility::CommanderDeckRule(
                CommanderDeckRuleKind::AllowCards {
                    filter: Box::new(ObjectFilter::default()),
                    color_identity: CommanderColorIdentityAllowance::CommanderOnly,
                    land_allowance: CommanderLandAllowance::AnyLands,
                },
            )));
        }
        if ts.eat_phrase(&["can", "have"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["of", "any", "color", "identity"])
        {
            let land_allowance = if ts.eat_phrase(&["and", "any", "basic", "land", "cards"]) {
                CommanderLandAllowance::BasicLandsOnly
            } else if ts.eat_phrase(&["and", "any", "land", "cards"]) {
                CommanderLandAllowance::AnyLands
            } else {
                CommanderLandAllowance::None
            };
            return Some(wrap(StaticAbility::CommanderDeckRule(
                CommanderDeckRuleKind::AllowCards {
                    filter: Box::new(flt),
                    color_identity: CommanderColorIdentityAllowance::Any,
                    land_allowance,
                },
            )));
        }
    }
    ts.restore(cp);

    // `the color identity of <flt> in your deck can include <N> color(s) of your choice not in your commander's color identity, and your deck can have any basic land cards` (`Tolabow, Loch Rascal`)
    if ts.eat_phrase(&["the", "color", "identity", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["in", "your", "deck", "can", "include"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_any_word(&["color", "colors"])
        && ts.eat_phrase(&[
            "of",
            "your",
            "choice",
            "not",
            "in",
            "your",
            "commander's",
            "color",
            "identity",
        ])
    {
        let _ = ts.eat_comma();
        let land_allowance = if ts.eat_phrase(&[
            "and", "your", "deck", "can", "have", "any", "basic", "land", "cards",
        ]) {
            CommanderLandAllowance::BasicLandsOnly
        } else {
            CommanderLandAllowance::None
        };
        return Some(wrap(StaticAbility::CommanderDeckRule(
            CommanderDeckRuleKind::AllowCards {
                filter: Box::new(flt),
                color_identity: CommanderColorIdentityAllowance::ExtraChosenColors(n),
                land_allowance,
            },
        )));
    }
    ts.restore(cp);

    // `Combat damage uses the stack` (`Stack of Paperwork`)
    if ts.eat_phrase(&["combat", "damage", "uses", "the", "stack"]) {
        return Some(wrap(StaticAbility::CombatDamageUsesTheStack));
    }
    ts.restore(cp);

    // `The stack is now first in, first out instead of last in, first out` (`Queue of Beetles`)
    if parse_stack_fifo_rule(ts) {
        return Some(wrap(StaticAbility::StackIsFifo));
    }
    ts.restore(cp);

    // `Instead of taking turns as normal, players take their phases sequentially` (`Runed Terror`)
    if parse_sequential_phases_rule(ts) {
        return Some(wrap(StaticAbility::SequentialPhases));
    }
    ts.restore(cp);

    // `All targeted spells and abilities cost {N} less and have their targets chosen randomly` (`High Troller`)
    if ts.eat_phrase(&["all", "targeted", "spells", "and", "abilities", "cost"])
        && let Some(delta) = ts.eat_mana_cost()
        && ts.eat_phrase(&[
            "less", "and", "have", "their", "targets", "chosen", "randomly",
        ])
    {
        let targeted_filter = ObjectFilter {
            any_spell: true,
            is_ability: true,
            predicates: vec![FilterPredicate::IsTargeted],
            ..Default::default()
        };
        return Some(wrap(StaticAbility::Compound(vec![
            StaticAbility::CostModifier {
                subject: targeted_filter.clone(),
                self_spell: false,
                delta,
                less: true,
                scale: None,
                min_mana: None,
                condition: None,
            },
            StaticAbility::TargetsChosenRandomly(Box::new(targeted_filter)),
        ])));
    }
    ts.restore(cp);

    // `Before drawing your hand, you may start the game with ~ in your opening hand. If you do, draw one fewer card.` (`Rift`)
    if ts.eat_phrase(&["before", "drawing", "your", "hand"])
        && ts.eat_comma()
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "start", "the", "game", "with"])
        && let Ok(SubjectRef::SelfObject) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("in")
        && let Ok(z) = try_parse(ts, parse_zone_ref)
        && z.zone == ZoneKind::Hand
    {
        let mut rider = Vec::new();
        if ts.eat_period()
            && ts.eat_phrase(&["if", "you", "do"])
            && ts.eat_comma()
            && ts.eat_phrase(&["draw", "one", "fewer", "card"])
        {
            rider.push(Effect::DrawFewerStartingCards {
                player: PlayerRef::You,
                count: 1,
            });
        }
        return Some(wrap(StaticAbility::PregameStartInZone {
            zone: ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::You,
            },
            rider,
        }));
    }
    ts.restore(cp);

    // `Spells and abilities you control can't destroy, exile, target, or cause you to sacrifice ~` (`A Good Thing`)
    if let Ok(source_filter) = try_parse(ts, parse_object_filter)
        && !source_filter.is_empty()
        && ts.eat_word("can't")
    {
        let mut actions = Vec::new();
        loop {
            let acp = ts.checkpoint();
            let act = if ts.eat_word("destroy") {
                Some(ForbiddenActionKind::Destroy)
            } else if ts.eat_word("exile") {
                Some(ForbiddenActionKind::Exile)
            } else if ts.eat_word("target") {
                Some(ForbiddenActionKind::Target)
            } else if ts.eat_phrase(&["cause", "you", "to", "sacrifice"]) {
                Some(ForbiddenActionKind::CauseControllerToSacrifice)
            } else {
                None
            };
            if let Some(a) = act {
                actions.push(a);
                let _ = ts.eat_comma();
                let _ = ts.eat_word("or");
                continue;
            }
            ts.restore(acp);
            break;
        }
        if actions.len() >= 2
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(wrap(StaticAbility::CantAffectWithActions {
                source_filter: Box::new(source_filter),
                subject,
                actions,
            }));
        }
    }
    ts.restore(cp);

    None
}

/// Wave 9 orthogonal playtest and un-set global static ability rules.
fn parse_wave9_global_statics(
    ts: &mut TokenStream<'_>,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    let wrap = |st: StaticAbility| super::player_rules::wrap_optional_cond(st, condition.clone());

    // `Double any effect that doubles` (`Maro's Gone Nuts`)
    if ts.eat_phrase(&["double", "any", "effect", "that", "doubles"]) {
        return Some(wrap(StaticAbility::DoubleDoublingEffects));
    }
    ts.restore(cp);

    // `"Until end of turn" and "this turn" effects don't end` (`Staying Power`)
    if let Some(q1) = ts.next_quoted()
        && q1.eq_ignore_ascii_case("until end of turn")
        && ts.eat_word("and")
        && let Some(q2) = ts.next_quoted()
        && q2.eq_ignore_ascii_case("this turn")
        && ts.eat_phrase(&["effects", "don't", "end"])
    {
        return Some(wrap(StaticAbility::UntilEndOfTurnEffectsDontEnd));
    }
    ts.restore(cp);

    // `You choose all targets for all spells and abilities` (`Gleemax`)
    if ts.eat_phrase(&[
        "you",
        "choose",
        "all",
        "targets",
        "for",
        "all",
        "spells",
        "and",
        "abilities",
    ]) {
        return Some(wrap(StaticAbility::YouChooseAllTargets));
    }
    ts.restore(cp);

    // `Rather than choose the indicated number of modes for spells and abilities you control, you may choose one or more modes[. You can't choose any mode more than once]` (`Far Out`)
    if ts.eat_phrase(&["rather", "than", "choose", "the", "indicated"])
        && ts.eat_phrase(&["number", "of", "modes", "for"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_spell
        && flt.is_ability
        && ts.eat_comma()
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "choose", "one", "or", "more", "modes"])
    {
        let tail_cp = ts.checkpoint();
        let no_repeat_modes = if ts.eat_period()
            && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["can't", "choose", "any", "mode", "more", "than", "once"])
        {
            true
        } else {
            ts.restore(tail_cp);
            false
        };
        return Some(wrap(StaticAbility::ChooseAnyNumberOfModes {
            no_repeat_modes,
        }));
    }
    ts.restore(cp);

    // `A deck can have only <N> card(s) named <~ | CardName>` (`Once More with Feeling`)
    if ts.eat_phrase(&["a", "deck", "can", "have", "only"])
        && let Some(n) = ts.next_number(false)
        && n >= 1
        && let Ok(max) = u8::try_from(n)
        && ts.eat_any_word(&["card", "cards"])
        && ts.eat_word("named")
    {
        let name = if ts.eat_tilde() {
            Some("~".to_string())
        } else {
            super::cond_ext::parse_card_name_words(ts)
        };
        if let Some(name) = name {
            return Some(wrap(StaticAbility::DeckMaxCopiesNamed { max, name }));
        }
    }
    ts.restore(cp);

    // `Play cards as written. Ignore all errata` (`R&D's Secret Lair`)
    if ts.eat_phrase(&["play", "cards", "as", "written"])
        && ts.eat_period()
        && ts.eat_phrase(&["ignore", "all", "errata"])
    {
        return Some(wrap(StaticAbility::PlayCardsAsWrittenIgnoreErrata));
    }
    ts.restore(cp);

    // `The name ~ can't be chosen` (`Glimpse, the Unthinkable`)
    if ts.eat_phrase(&["the", "name"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["can't", "be", "chosen"])
    {
        return Some(wrap(StaticAbility::SelfNameCantBeChosen));
    }
    ts.restore(cp);

    // `You make all choices for <flt>` (`Spuzzem Strategist`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["make", "all", "choices", "for"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        return Some(wrap(StaticAbility::MakeAllChoicesFor {
            player,
            filter: Box::new(flt),
        }));
    }
    ts.restore(cp);

    // `While choosing targets as part of casting a spell or activating an ability, your opponents must choose at least one <Subtype> if able` (`Enroll in the Coalition`)
    if ts.eat_phrase(&["while", "choosing", "targets", "as", "part", "of"])
        && parse_casting_or_activating_clause(ts)
        && ts.eat_comma()
        && let Ok(PlayerRef::EachOpponent) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["must", "choose", "at", "least", "one"])
        && let Some(w) = ts.next_word()
        && let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
        && ts.eat_phrase(&["if", "able"])
    {
        return Some(wrap(StaticAbility::OpponentsMustTargetSubtypeIfAble {
            subtype: sub.to_string(),
        }));
    }
    ts.restore(cp);

    // `you may reveal it. If you do, <effect>` with leading opening-hand condition already stripped (`Impatient Iguana`)
    if condition
        .as_ref()
        .is_some_and(condition_mentions_opening_hand)
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "reveal", "it"])
        && ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && let Ok(effects) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !effects.is_empty()
    {
        return Some(StaticAbility::OpeningHandRevealAction {
            condition: condition.clone(),
            effects,
        });
    }
    ts.restore(cp);

    // `Any time you could mulligan and ~ is in your hand, you may reveal ~. If you do, <effect>` (`No-Regrets Egret`)
    if ts.eat_phrase(&["any", "time"])
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["could", "mulligan", "and"])
        && ts.eat_tilde()
        && ts.eat_word("is")
        && ts.eat_word("in")
        && let Ok(z) = try_parse(ts, parse_zone_ref)
        && z.zone == ZoneKind::Hand
        && ts.eat_comma()
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "reveal"])
        && (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && let Ok(effects) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !effects.is_empty()
    {
        return Some(wrap(StaticAbility::MulliganRevealAction { effects }));
    }
    ts.restore(cp);

    // `You can attack with ~ once each combat during each opponent's turn` (`Party Crasher`)
    if ts.eat_phrase(&["you", "can", "attack", "with"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&[
            "once",
            "each",
            "combat",
            "during",
            "each",
            "opponent's",
            "turn",
        ])
    {
        return Some(wrap(StaticAbility::CanAttackDuringOpponentsTurns {
            subject,
        }));
    }
    ts.restore(cp);

    // `Each <counter> counter on <flt> is also a <PredefinedToken> token` (`Icing Manipulator`)
    if ts.eat_word("each")
        && let Ok(counter) = try_parse(ts, parse_counter_kind)
        && ts.eat_word("counter")
        && ts.eat_word("on")
        && let Ok(host_filter) = try_parse(ts, parse_object_filter)
        && !host_filter.is_empty()
        && ts.eat_phrase(&["is", "also", "a"])
    {
        let token = if ts.eat_word("food") {
            Some(crate::v2::ir::PredefinedToken::Food)
        } else if ts.eat_word("treasure") {
            Some(crate::v2::ir::PredefinedToken::Treasure)
        } else if ts.eat_word("clue") {
            Some(crate::v2::ir::PredefinedToken::Clue)
        } else {
            None
        };
        if let Some(token) = token
            && ts.eat_word("token")
        {
            return Some(wrap(StaticAbility::CountersAreAlsoPredefinedTokens {
                counter,
                host_filter: Box::new(host_filter),
                token,
            }));
        }
    }
    ts.restore(cp);

    // `For each other card named <~ | CardName> you have with you outside the game, <subj> gets +P/+T` (`Cardboard Carapace`)
    if ts.eat_phrase(&["for", "each", "other", "card", "named"]) {
        let card_name = if ts.eat_tilde() {
            Some(None)
        } else {
            super::cond_ext::parse_card_name_words(ts).map(Some)
        };
        if let Some(card_name) = card_name
            && ts.eat_phrase(&["you", "have", "with", "you", "outside", "the", "game"])
            && ts.eat_comma()
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_word(&["gets", "get"])
            && let Some((
                crate::v2::ir::PtDelta::Fixed(power),
                crate::v2::ir::PtDelta::Fixed(toughness),
            )) = ts.next_pt_mod()
        {
            return Some(wrap(StaticAbility::GrantBonusPerOutsideCard {
                subject,
                card_name,
                power,
                toughness,
            }));
        }
    }
    ts.restore(cp);

    // `Only mana produced by abilities that caused you to lose life may be spent to cast spells this way` (`Yawgmoth's Day Planner`)
    if ts.eat_phrase(&["only", "mana", "produced", "by", "abilities"])
        && ts.eat_phrase(&["that", "caused"])
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["to", "lose", "life"])
        && ts.eat_phrase(&["may", "be", "spent", "to", "cast"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_spell
        && ts.eat_phrase(&["this", "way"])
    {
        return Some(wrap(StaticAbility::CastPermissionOnlyLifeLossMana));
    }
    ts.restore(cp);

    // `<subj> has all card names` (`Omnipresent Impostor`)
    if let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["has", "all", "card", "names"])
    {
        return Some(wrap(StaticAbility::HasAllCardNames { subject }));
    }
    ts.restore(cp);

    // `As <player> search <zone> for [one or more] <flt>, <player> may choose ~ as one of those cards` (`Omnipresent Impostor`)
    if ts.eat_word("as")
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_word("search")
        && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z.zone == crate::v2::ir::ZoneKind::Library
        && ts.eat_word("for")
        && {
            let _ = ts.eat_phrase(&["one", "or", "more"]);
            true
        }
        && let Ok(search_flt) = try_parse(ts, parse_object_filter)
        && !search_flt.is_empty()
        && ts.eat_comma()
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "choose"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["as", "one", "of", "those", "cards"])
    {
        return Some(wrap(StaticAbility::MayChooseSelfWhileSearchingLibrary {
            library_owner: z.owner,
            search_subject: Box::new(SubjectRef::All(Box::new(search_flt))),
        }));
    }
    ts.restore(cp);

    // `<subj> in all zones lose that keyword ability or ability word and all text tied to <subj>` (`Pithing Spyglass`)
    if let Ok(SubjectRef::All(filter)) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["in", "all", "zones", "lose", "that"])
        && eat_keyword_or_ability_word_phrase(ts)
        && ts.eat_phrase(&["and", "all", "text", "tied", "to"])
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(_))
        )
    {
        return Some(wrap(
            StaticAbility::LoseChosenKeywordOrAbilityWordAllZones { filter },
        ));
    }
    ts.restore(cp);

    // `<player> may play cards as though they were other cards of your choice with the same mana cost[. You can't choose the same card twice]` (`Richard Garfield, Ph.D.`)
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "play"])
        && let Ok(play_flt) = try_parse(ts, parse_object_filter)
        && play_flt.any_card
        && ts.eat_phrase(&["as", "though", "they", "were", "other"])
        && let Ok(other_flt) = try_parse(ts, parse_object_filter)
        && other_flt.any_card
        && {
            let _ = ts.eat_phrase(&["of", "your", "choice"]);
            ts.eat_phrase(&["with", "the", "same", "mana", "cost"])
        }
    {
        let ncp = ts.checkpoint();
        let _ = ts.eat_period();
        let no_repeat_names = if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["can't", "choose", "the", "same", "card", "twice"])
        {
            true
        } else {
            ts.restore(ncp);
            false
        };
        return Some(wrap(
            StaticAbility::MayPlayCardsAsOtherCardsWithSameManaCost {
                play_filter: Box::new(play_flt),
                other_filter: Box::new(other_flt),
                no_repeat_names,
            },
        ));
    }
    ts.restore(cp);

    // `The phases of each player's turn are reversed` (`Topsy Turvy`)
    if ts.eat_phrase(&["the", "phases", "of", "each", "player's", "turn"])
        && ts.eat_phrase(&["are", "reversed"])
    {
        return Some(wrap(StaticAbility::ReverseTurnPhases));
    }
    ts.restore(cp);

    // `the turn order is reversed` (`Topsy Turvy`)
    if ts.eat_phrase(&["the", "turn", "order", "is", "reversed"]) {
        return Some(wrap(StaticAbility::ReverseTurnOrder));
    }
    ts.restore(cp);

    // `As ~ enters, choose a consonant other than <letters>` (`Staff of the Letter Magus`)
    // `As ~ enters, choose a named Magic character` (`Vorthos, Steward of Myth`)
    // `As ~ enters, choose a number and a second number one higher or one lower than the first number` (`Look at Me, I'm R&D`)
    if ts.eat_word("as")
        && ts.eat_tilde()
        && ts.eat_word("enters")
        && ts.eat_comma()
        && ts.eat_word("choose")
    {
        let ch_cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "consonant", "other", "than"]) {
            let mut excluded = Vec::new();
            let mut pending_sep = None;
            while let Some(w) = ts.peek_word() {
                if w.len() == 1 && w.bytes().all(|b| b.is_ascii_alphabetic()) {
                    let c = w.as_bytes()[0].to_ascii_uppercase() as char;
                    ts.next_word();
                    excluded.push(c);
                    let sep_cp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_or = ts.eat_word("or");
                    if !had_comma && !had_or {
                        ts.restore(sep_cp);
                        pending_sep = None;
                        break;
                    }
                    pending_sep = Some(sep_cp);
                } else {
                    break;
                }
            }
            if let Some(sep_cp) = pending_sep {
                ts.restore(sep_cp);
            }
            if !excluded.is_empty() {
                return Some(wrap(StaticAbility::AsEntersChooseConsonantExcluding {
                    excluded,
                }));
            }
        }
        ts.restore(ch_cp);
        if ts.eat_phrase(&["a", "named", "magic", "character"]) {
            return Some(wrap(StaticAbility::AsEntersChooseNamedMagicCharacter));
        }
        ts.restore(ch_cp);
        if ts.eat_phrase(&["a", "number", "and", "a", "second", "number"])
            && parse_one_higher_or_lower_tail(ts)
        {
            return Some(wrap(StaticAbility::AsEntersChooseNumberAndAdjacent));
        }
    }
    ts.restore(cp);

    // `All instances of the first chosen number in the full text of each permanent, spell, and card in any zone are changed to the second chosen number` (`Look at Me, I'm R&D`)
    if ts.eat_phrase(&["all", "instances", "of", "the", "first", "chosen", "number"])
        && parse_full_text_all_zones_changed_to_second(ts)
    {
        return Some(wrap(StaticAbility::ChangeAllChosenNumberInstancesInText));
    }
    ts.restore(cp);

    // `You may uninstall a result from ~ to use it for a die you rolled` (`Socketed Sprocketer`)
    if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["may", "uninstall", "a", "result", "from"])
        && ts.eat_tilde()
        && parse_use_for_die_rolled_tail(ts)
    {
        return Some(wrap(StaticAbility::UninstallDieResultToReplaceRoll));
    }
    ts.restore(cp);

    // `~ enters turned on` / `~ enters turned off` (`Togglodyte`)
    if ts.eat_tilde() && ts.eat_phrase(&["enters", "turned"]) {
        if ts.eat_word("on") {
            return Some(wrap(StaticAbility::EntersWithSwitchState { on: true }));
        }
        if ts.eat_word("off") {
            return Some(wrap(StaticAbility::EntersWithSwitchState { on: false }));
        }
    }
    ts.restore(cp);

    // `Play with your libraries' top cards revealed` (`Split Screen`)
    if ts.eat_phrase(&[
        "play",
        "with",
        "your",
        "libraries'",
        "top",
        "cards",
        "revealed",
    ]) {
        return Some(wrap(StaticAbility::PlayWithLibrariesTopRevealed {
            player: PlayerRef::You,
        }));
    }
    ts.restore(cp);

    // `<attachments> attached to ~ affect <targets> as though those ... were attached to them` (`Solaflora, Intergalactic Icon`)
    if let Ok(attachment_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_word("affect")
        && let Ok(target_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["as", "though", "those"])
        && let Ok(echo_filter) = try_parse(ts, parse_object_filter)
        && echo_filter
            == (ObjectFilter {
                all_types: attachment_filter.all_types,
                any_types: attachment_filter.any_types,
                subtypes: attachment_filter.subtypes.clone(),
                subtypes_match_any: attachment_filter.subtypes_match_any,
                ..Default::default()
            })
        && ts.eat_phrase(&["were", "attached", "to", "them"])
    {
        return Some(wrap(StaticAbility::ShareAttachmentsWith {
            attachment_filter,
            target_filter,
        }));
    }
    ts.restore(cp);

    // `Counters and stickers on ~ affect <targets> as though those counters and stickers were on them` (`Solaflora, Intergalactic Icon`)
    if ts.eat_phrase(&["counters", "and", "stickers", "on"])
        && ts.eat_tilde()
        && ts.eat_word("affect")
        && let Ok(target_filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&[
            "as", "though", "those", "counters", "and", "stickers", "were", "on", "them",
        ])
    {
        return Some(wrap(StaticAbility::ShareCountersAndStickersWith {
            target_filter,
        }));
    }
    ts.restore(cp);

    // `Enchanted graveyard is a creature on the battlefield with base power and toughness each equal to the number of cards in it. It has the text boxes of all creature cards in it. It's still a graveyard` (`Animate Graveyard`)
    if ts.eat_phrase(&[
        "enchanted",
        "graveyard",
        "is",
        "a",
        "creature",
        "on",
        "the",
        "battlefield",
    ]) && parse_animate_graveyard_tail(ts)
    {
        return Some(wrap(StaticAbility::EnchantedGraveyardIsCreature));
    }
    ts.restore(cp);

    // `~ enters with a <counter>[!] counter on "<pos>"` (`Baron Von Count`)
    if ts.eat_tilde()
        && ts.eat_phrase(&["enters", "with", "a"])
        && let Some((counter_type, position)) = parse_counter_on_track_tail(ts)
    {
        return Some(wrap(StaticAbility::EntersWithCounterOnTrack {
            counter_type,
            each_player: false,
            position,
        }));
    }
    ts.restore(cp);

    // `After you say the chosen word for the first time each turn, an opponent may ring or imitate a bell within <N> seconds. When no opponent does, <effects>` (`Rings a Bell`)
    if eat_after_first_chosen_word_header(ts)
        && let Some(secs) = eat_bell_response_window(ts)
        && let Ok(on_no_response) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !on_no_response.is_empty()
    {
        return Some(wrap(StaticAbility::FirstTimeSayChosenWordChallenge {
            response_seconds: secs,
            on_no_response,
        }));
    }
    ts.restore(cp);

    // `Before any player casts <spell_flt>, that player may say "<word>." ...` (`Sorry`)
    if ts.eat_phrase(&["before", "any", "player", "casts"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_comma()
        && let Some(word) = eat_sorry_counter_tail(ts)
    {
        return Some(wrap(StaticAbility::BeforeCastSpellSayWordOrCounter {
            filter: Box::new(filter),
            word,
        }));
    }
    ts.restore(cp);

    // `[Once each turn,] while you're searching your library, you may pay <cost>, reveal ~ from your library and say "<phrase>" If you do, <effects>` (`Infernal Spawn of Infernal Spawn of Evil`)
    {
        let once_each_turn = ts.eat_phrase(&["once", "each", "turn"]) && ts.eat_comma();
        if ts.eat_phrase(&["while", "you're", "searching", "your", "library"])
            && ts.eat_comma()
            && ts.eat_phrase(&["you", "may", "pay"])
            && let Ok(cost) = try_parse(ts, crate::v2::cost::parse_cost_atom)
            && ts.eat_comma()
            && ts.eat_word("reveal")
            && ts.eat_tilde()
            && ts.eat_phrase(&["from", "your", "library"])
            && ts.eat_phrase(&["and", "say"])
            && let Some(phrase) = ts.next_quoted()
            && {
                let _ = ts.eat_period();
                ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma()
            }
            && let Ok(effects) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
            && !effects.is_empty()
        {
            return Some(wrap(StaticAbility::WhileSearchingLibraryAction {
                once_each_turn,
                cost: vec![cost],
                reveal_self: true,
                say_phrase: Some(phrase.to_owned()),
                effects,
            }));
        }
    }
    ts.restore(cp);

    // `— As you create your deck, choose an <A> and a <B> —` (`Convention Maro`)
    if ts.eat_em_dash()
        && ts.eat_phrase(&["as", "you", "create", "your", "deck"])
        && ts.eat_comma()
        && ts.eat_word("choose")
    {
        let mut slots = Vec::new();
        loop {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Some(w) = ts.peek_word()
                && w.len() == 1
                && let Some(ch) = w.chars().next()
                && ch.is_ascii_uppercase()
            {
                ts.next_word();
                slots.push(ch);
            } else {
                break;
            }
            if !ts.eat_word("and") && !ts.eat_comma() {
                break;
            }
        }
        if !slots.is_empty() && ts.eat_em_dash() {
            return Some(wrap(StaticAbility::DeckConstructionChoiceHeader { slots }));
        }
    }
    ts.restore(cp);

    // `<slot><idx> "<opt>" | <slot><idx> "<opt>" | ...` (`Convention Maro`)
    if let Some((slot, options)) = try_parse_deck_choice_row(ts) {
        return Some(wrap(StaticAbility::DeckConstructionChoiceRow {
            slot,
            options,
        }));
    }
    ts.restore(cp);

    // `~ enters with <N> arms and <M> legs` (`The Fallen Apart`)
    if ts.eat_tilde()
        && ts.eat_phrase(&["enters", "with"])
        && let Some(arms) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_any_word(&["arm", "arms"])
        && ts.eat_word("and")
        && let Some(legs) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_any_word(&["leg", "legs"])
    {
        return Some(wrap(StaticAbility::EntersWithBodyParts {
            subject: Box::new(SubjectRef::SelfObject),
            arms,
            legs,
        }));
    }
    ts.restore(cp);

    // `As ~ enters, choose a hand attached to an opponent's arm` (`Farewell to Arms`)
    if ts.eat_word("as")
        && ts.eat_tilde()
        && ts.eat_word("enters")
        && ts.eat_comma()
        && ts.eat_phrase(&[
            "choose",
            "a",
            "hand",
            "attached",
            "to",
            "an",
            "opponent's",
            "arm",
        ])
    {
        return Some(wrap(StaticAbility::AsEntersChooseBodyPart {
            owner: PlayerRef::AnyOpponent,
            part: crate::v2::ir::BodyPartKind::Hand,
        }));
    }
    ts.restore(cp);

    // `~ enters with up to <N> <kind> counters on it. Use your shoes as counters.` (`Shoe Tree`)
    if ts.eat_tilde()
        && ts.eat_phrase(&["enters", "with", "up", "to"])
        && let Some(n) = ts.next_number(false)
        && let Ok(max_count) = u32::try_from(n)
        && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
        && ts.eat_any_word(&["counter", "counters"])
        && ts.eat_phrase(&["on", "it"])
        && ts.eat_period()
        && ts.eat_phrase(&["use", "your", "shoes", "as", "counters"])
    {
        return Some(wrap(StaticAbility::EntersWithUpToPhysicalCounters {
            subject: Box::new(SubjectRef::SelfObject),
            kind,
            max_count,
            representation: crate::v2::ir::PhysicalRepresentation::YourShoes,
        }));
    }
    ts.restore(cp);

    // `As ~ enters, each player puts a <counter>[!] counter on "<pos>"` (`Water Gun Balloon Game`)
    if ts.eat_word("as")
        && ts.eat_tilde()
        && ts.eat_word("enters")
        && ts.eat_comma()
        && ts.eat_phrase(&["each", "player", "puts", "a"])
        && let Some((counter_type, position)) = parse_counter_on_track_tail(ts)
    {
        return Some(wrap(StaticAbility::EntersWithCounterOnTrack {
            counter_type,
            each_player: true,
            position,
        }));
    }
    ts.restore(cp);

    // `As ~ enters [the battlefield], choose one for each of the following` (`Catch of the Day`)
    if ts.eat_word("as")
        && ts.eat_tilde()
        && ts.eat_word("enters")
        && {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            ts.eat_comma()
        }
        && ts.eat_phrase(&["choose", "one", "for", "each", "of", "the", "following"])
    {
        return Some(wrap(StaticAbility::EntersChooseFromCategories));
    }
    ts.restore(cp);

    // `As ~ enters [the battlefield], secretly note a word with <min> to <max> letters` (`Hangman`)
    if ts.eat_word("as")
        && ts.eat_tilde()
        && ts.eat_word("enters")
        && {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            ts.eat_comma()
        }
        && ts.eat_phrase(&["secretly", "note", "a", "word", "with"])
        && let Some(min_n) = ts.next_number(true)
        && ts.eat_word("to")
        && let Some(max_n) = ts.next_number(true)
        && ts.eat_word("letters")
        && let (Ok(min_letters), Ok(max_letters)) = (u32::try_from(min_n), u32::try_from(max_n))
        && min_letters > 0
        && max_letters >= min_letters
    {
        return Some(wrap(StaticAbility::EntersSecretlyNoteWord {
            min_letters,
            max_letters,
        }));
    }
    ts.restore(cp);

    // `As ~ enters [the battlefield], you and an opponent each secretly choose <A> or <B>. Then those choices are revealed. If the choices match, ~ has that ability. Otherwise, it has <Fallback>` (`Buzzing Whack-a-Doodle`)
    if ts.eat_word("as")
        && ts.eat_tilde()
        && ts.eat_word("enters")
        && {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            ts.eat_comma()
        }
        && ts.eat_phrase(&["you", "and", "an", "opponent", "each", "secretly", "choose"])
        && let Some(opt_a) = ts.next_word()
        && ts.eat_word("or")
        && let Some(opt_b) = ts.next_word()
        && ts.eat_period()
        && let Some(fallback) = parse_secret_choice_reveal_tail(ts)
    {
        return Some(wrap(StaticAbility::EntersSecretChoiceMatch {
            options: vec![opt_a.to_owned(), opt_b.to_owned()],
            fallback_mode: fallback,
        }));
    }
    ts.restore(cp);

    // `You may choose not to untap ~ during your untap step. If you do, <effect>` (`Grand Marshal Macie`)
    if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["may", "choose", "not", "to", "untap"])
        && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
        && ts.eat_phrase(&["during", "your", "untap", "step"])
        && ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && let Ok(effect) = crate::v2::clause::parse_effect_sentence(ts)
        && !effect.is_empty()
    {
        return Some(wrap(StaticAbility::MayChooseNotToUntapWithEffect {
            effect,
        }));
    }
    ts.restore(cp);

    // `You may have ~ enter stuck to <filter>. If you do, all those creatures form a single creature` (`S.N.O.T.`)
    if ts.eat_phrase(&["you", "may", "have"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["enter", "stuck", "to"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && {
            let _ = ts.eat_period();
            ts.eat_phrase(&["if", "you", "do"])
        }
        && ts.eat_comma()
        && ts.eat_phrase(&[
            "all",
            "those",
            "creatures",
            "form",
            "a",
            "single",
            "creature",
        ])
    {
        return Some(wrap(StaticAbility::MayEnterStuckTo { filter }));
    }
    ts.restore(cp);

    // `~ consumes and confuses enchanted creature` (`Curse of the Fire Penguin`)
    if ts.eat_tilde() && ts.eat_phrase(&["consumes", "and", "confuses", "enchanted", "creature"]) {
        return Some(wrap(StaticAbility::ConsumesAndConfusesEnchantedCreature));
    }
    ts.restore(cp);

    // `You must speak in a voice other than your normal voice` (`Bronze Calendar`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["must", "speak", "in"])
        && let Some(voice) = parse_voice_restriction(ts)
    {
        return Some(wrap(StaticAbility::MustSpeakInVoice { player, voice }));
    }
    ts.restore(cp);

    // `Before the game starts, choose a keyword or ability word and write it below` (`Inspirational Antelope`)
    if ts.eat_phrase(&["before", "the", "game", "starts"])
        && ts.eat_comma()
        && parse_choose_keyword_and_write_below(ts)
    {
        return Some(wrap(StaticAbility::BeforeGameChooseKeywordOrAbilityWord));
    }
    ts.restore(cp);

    // `You may cast ~ during an opponent's combat phase` (`Throat Wolf`)
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "cast"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["during", "an", "opponent's", "combat", "phase"])
    {
        return Some(wrap(StaticAbility::MayCastDuringOpponentsCombat {
            subject,
        }));
    }
    ts.restore(cp);

    // `After each opponent's first combat phase of each turn, there is an additional combat phase. Only ~ can attack during that combat phase` (`Throat Wolf`)
    if ts.eat_phrase(&["after", "each", "opponent's"])
        && ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("first"))
        && {
            ts.next_word();
            ts.eat_phrase(&["combat", "phase", "of", "each", "turn"])
        }
        && ts.eat_comma()
        && ts.eat_phrase(&["there", "is", "an", "additional", "combat", "phase"])
        && ts.eat_period()
        && ts.eat_word("only")
        && let Ok(only_attacker) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["can", "attack", "during", "that", "combat", "phase"])
    {
        return Some(wrap(
            StaticAbility::AdditionalCombatAfterOpponentsFirstCombat { only_attacker },
        ));
    }
    ts.restore(cp);

    // `If <player> would flip a coin, <player> may instead roll a d20. 1-10 is tails and 11-20 is heads` (`Pokey, the Scallywagg`)
    if ts.eat_word("if")
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["would", "flip", "a", "coin"])
        && ts.eat_comma()
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "instead", "roll", "a", "d20"])
    {
        let tail_cp = ts.checkpoint();
        let _ = ts.eat_period();
        if ts.next_number(false) == Some(1)
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(crate::v2::lexer::TokenKind::Minus | crate::v2::lexer::TokenKind::EmDash)
            )
        {
            ts.next_tok();
            if ts.next_number(false) == Some(10)
                && ts.eat_phrase(&["is", "tails", "and"])
                && ts.next_number(false) == Some(11)
                && matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(crate::v2::lexer::TokenKind::Minus | crate::v2::lexer::TokenKind::EmDash)
                )
            {
                ts.next_tok();
                if ts.next_number(false) == Some(20) && ts.eat_phrase(&["is", "heads"]) {
                    return Some(wrap(StaticAbility::SwapCoinFlipWithD20));
                }
            }
        }
        ts.restore(tail_cp);
    }
    ts.restore(cp);

    // `If <player> would roll a d20, <player> may instead flip a coin. Tails is 1 and heads is 20` (`Pokey, the Scallywagg`)
    if ts.eat_word("if")
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["would", "roll", "a", "d20"])
        && ts.eat_comma()
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "instead", "flip", "a", "coin"])
    {
        let tail_cp = ts.checkpoint();
        let _ = ts.eat_period();
        if ts.eat_phrase(&["tails", "is"])
            && ts.next_number(false) == Some(1)
            && ts.eat_phrase(&["and", "heads", "is"])
            && ts.next_number(false) == Some(20)
        {
            return Some(wrap(StaticAbility::SwapD20WithCoinFlip));
        }
        ts.restore(tail_cp);
    }
    ts.restore(cp);

    // `<player> may have ~ enter as a copy of X different <flt>` (`It Came from Planet Glurg`)
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "have"])
        && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
        && ts.eat_phrase(&["enter", "as", "a", "copy", "of"])
        && matches!(
            try_parse(ts, crate::v2::value::parse_value_expr),
            Ok(ValueExpr::Var(crate::v2::ir::VarName::X))
        )
        && ts.eat_word("different")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
    {
        return Some(wrap(StaticAbility::EntersAsCopyOfXDifferentCreatures {
            filter: Box::new(flt),
        }));
    }
    ts.restore(cp);

    // `The number of loyalty counters on <subj> is equal to <val>` (`B.O.B.`)
    if ts.eat_phrase(&["the", "number", "of", "loyalty", "counters", "on"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["is", "equal", "to"])
        && let Ok(count) = try_parse(ts, super::cond_ext::parse_static_value_expr)
    {
        return Some(wrap(StaticAbility::LoyaltyEqualsCount { subject, count }));
    }
    ts.restore(cp);

    // `Each <flt> has a <cost> Adventure <types> named <Name> with "<quoted>"` (`Starting Town NPC`)
    if ts.eat_word("each")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["has", "a"])
        && let Some(mana_cost) = ts.eat_mana_cost()
        && ts.eat_word("adventure")
    {
        let mut card_types = crate::ast::CardTypeMask::default();
        while let Some(w) = ts.peek_word()
            && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
        {
            card_types = card_types.union(ct);
            ts.next_word();
        }
        if !card_types.is_empty()
            && ts.eat_word("named")
            && let Some(name) = super::cond_ext::parse_card_name_words(ts)
            && ts.eat_word("with")
            && let Some(quoted) = ts.next_quoted()
            && let Ok(body) = crate::v2::clause::parse_effect_body_str(quoted, ts.vocab)
            && !body.is_empty()
        {
            return Some(wrap(StaticAbility::GrantAdventureToCards {
                filter: Box::new(flt),
                mana_cost,
                name,
                card_types,
                body,
            }));
        }
    }
    ts.restore(cp);

    // `<flt> are mono and continuous` (`Orb of Origin`)
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["are", "mono", "and", "continuous"])
    {
        return Some(wrap(StaticAbility::ObjectsAreMonoAndContinuous(Box::new(
            flt,
        ))));
    }
    ts.restore(cp);

    // `<SubtypeA>s are <SubtypeB>s` (`Ruff, Underdog Champ`: `Hounds are Dogs`)
    if let Some(w1) = ts.next_word()
        && let Some(from) = ts.vocab.lookup_subtype(&w1.to_ascii_lowercase())
        && ts.eat_word("are")
        && let Some(w2) = ts.next_word()
        && let Some(to) = ts.vocab.lookup_subtype(&w2.to_ascii_lowercase())
    {
        return Some(wrap(StaticAbility::SubtypeCountsAsSubtype {
            from: from.to_string(),
            to: to.to_string(),
        }));
    }
    ts.restore(cp);

    None
}

fn eat_queue_order(ts: &mut TokenStream<'_>, in_order: &str, out_order: &str) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word(in_order)
        && ts.eat_word("in")
        && ts.eat_comma()
        && ts.eat_word(out_order)
        && ts.eat_word("out")
    {
        true
    } else {
        ts.restore(cp);
        false
    }
}

fn parse_stack_fifo_rule(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "stack", "is", "now"])
        && eat_queue_order(ts, "first", "first")
        && ts.eat_phrase(&["instead", "of"])
        && eat_queue_order(ts, "last", "first")
    {
        true
    } else {
        ts.restore(cp);
        false
    }
}

fn parse_sequential_phases_rule(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["instead", "of", "taking", "turns", "as", "normal"])
        && ts.eat_comma()
        && let Ok(PlayerRef::EachPlayer) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["take", "their", "phases", "sequentially"])
    {
        true
    } else {
        ts.restore(cp);
        false
    }
}

fn eat_keyword_or_ability_word_phrase(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("keyword") {
        let _ = ts.eat_word("ability");
        if ts.eat_phrase(&["or", "ability", "word"]) {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn parse_casting_or_activating_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["casting", "a", "spell"])
        && ts.eat_word("or")
        && ts.eat_phrase(&["activating", "an", "ability"])
    {
        true
    } else {
        ts.restore(cp);
        false
    }
}

fn condition_mentions_opening_hand(cond: &ConditionExpr) -> bool {
    match cond {
        ConditionExpr::InZone { subject, zone } => {
            matches!(subject.as_ref(), SubjectRef::SelfObject) && zone.zone == ZoneKind::Hand
        }
        ConditionExpr::And(a, b) | ConditionExpr::Or(a, b) => {
            condition_mentions_opening_hand(a) || condition_mentions_opening_hand(b)
        }
        ConditionExpr::Not(inner) => condition_mentions_opening_hand(inner),
        _ => false,
    }
}

fn parse_one_higher_or_lower_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["one", "higher", "or", "one", "lower"])
        && ts.eat_phrase(&["than", "the", "first", "number"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_full_text_all_zones_changed_to_second(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["in", "the", "full", "text", "of", "each"])
        && parse_permanent_spell_card_list(ts)
        && ts.eat_phrase(&["in", "any", "zone"])
        && parse_changed_to_second_chosen_number(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_permanent_spell_card_list(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let mut saw_perm = false;
    let mut saw_spell = false;
    let mut saw_card = false;
    let mut pending_sep = None;
    while let Some(w) = ts.peek_word() {
        match w.to_ascii_lowercase().as_str() {
            "permanent" => saw_perm = true,
            "spell" => saw_spell = true,
            "card" => saw_card = true,
            _ => break,
        }
        ts.next_word();
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_and = ts.eat_word("and");
        if !had_comma && !had_and {
            ts.restore(sep_cp);
            pending_sep = None;
            break;
        }
        pending_sep = Some(sep_cp);
    }
    if let Some(sep_cp) = pending_sep {
        ts.restore(sep_cp);
    }
    if saw_perm && saw_spell && saw_card {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_changed_to_second_chosen_number(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["are", "changed", "to", "the", "second", "chosen", "number"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_use_for_die_rolled_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["to", "use", "it", "for", "a", "die"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_word("rolled")
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_animate_graveyard_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
        && parse_each_equal_to_cards_in_it(ts)
        && ts.eat_period()
        && parse_graveyard_text_boxes_sentence(ts)
        && ts.eat_period()
        && ts.eat_phrase(&["it's", "still", "a", "graveyard"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_each_equal_to_cards_in_it(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&[
        "each", "equal", "to", "the", "number", "of", "cards", "in", "it",
    ]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_graveyard_text_boxes_sentence(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["it", "has", "the", "text", "boxes", "of"])
        && parse_all_creature_cards_in_it(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_all_creature_cards_in_it(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["all", "creature", "cards", "in", "it"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_counter_on_track_tail(ts: &mut TokenStream<'_>) -> Option<(String, String)> {
    let cp = ts.checkpoint();
    if let Some(cname) = ts.next_word() {
        let mut counter_type = cname.to_ascii_lowercase();
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Bang)
        ) {
            let _ = ts.next_tok();
            counter_type.push('!');
        }
        if ts.eat_phrase(&["counter", "on"])
            && let Some(crate::v2::lexer::TokenKind::Quoted(raw_pos)) =
                ts.peek().map(|t| &t.kind).cloned()
        {
            let _ = ts.next_tok();
            let position = raw_pos.trim_end_matches([',', '.']).to_owned();
            if !position.is_empty() {
                return Some((counter_type, position));
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_secret_choice_reveal_tail(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["then", "those", "choices", "are", "revealed"])
        && ts.eat_period()
        && ts.eat_phrase(&["if", "the", "choices", "match"])
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
        && ts.eat_phrase(&["has", "that", "ability"])
        && ts.eat_period()
        && ts.eat_word("otherwise")
        && ts.eat_comma()
        && ts.eat_phrase(&["it", "has"])
        && let Some(fallback) = ts.next_word()
    {
        return Some(fallback.to_owned());
    }
    ts.restore(cp);
    None
}

/// Parse a `Gotcha` conditional ability:
/// `If <actor> <event>, you may say "<phrase>" When you do, <then_effects>.`
pub(crate) fn parse_gotcha_static(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    use crate::v2::ir::GotchaEvent;
    let cp = ts.checkpoint();
    if !ts.eat_word("if") {
        return None;
    }
    let Ok(actor) = try_parse(ts, parse_player_ref) else {
        ts.restore(cp);
        return None;
    };

    let (event, had_internal_comma) = if ts.eat_word("says") {
        if let Some(first) = ts.next_quoted() {
            let mut words = vec![first.trim_end_matches(',').to_string()];
            let mut internal_comma = first.ends_with(',');
            while ts.eat_word("or") {
                let Some(next_w) = ts.next_quoted() else {
                    ts.restore(cp);
                    return None;
                };
                internal_comma = next_w.ends_with(',');
                words.push(next_w.trim_end_matches(',').to_string());
            }
            (GotchaEvent::SaysAnyOfWords(words), internal_comma)
        } else if ts.eat_phrase(&["a", "number"]) {
            (GotchaEvent::SaysANumber, false)
        } else if ts.eat_phrase(&["a", "word", "that's", "in", "the", "name", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            (GotchaEvent::SaysWordInCardName(Box::new(flt)), false)
        } else {
            ts.restore(cp);
            return None;
        }
    } else if ts.eat_word("laughs") {
        (GotchaEvent::Laughs, false)
    } else if ts.eat_phrase(&["touches", "the", "table", "with", "their", "hand"]) {
        (GotchaEvent::TouchesTableWithHand, false)
    } else if ts.eat_phrase(&["touches", "their", "face"]) {
        (GotchaEvent::TouchesTheirFace, false)
    } else if ts.eat_phrase(&["audibly", "flicks", "the", "cards", "in", "their", "hand"]) {
        (GotchaEvent::AudiblyFlicksCardsInHand, false)
    } else {
        ts.restore(cp);
        return None;
    };

    if !had_internal_comma && !ts.eat_comma() {
        ts.restore(cp);
        return None;
    }
    if !ts.eat_phrase(&["you", "may", "say"]) {
        ts.restore(cp);
        return None;
    }
    let Some(phrase) = ts.next_quoted() else {
        ts.restore(cp);
        return None;
    };
    let _ = ts.eat_period();
    if !ts.eat_phrase(&["when", "you", "do"]) || !ts.eat_comma() {
        ts.restore(cp);
        return None;
    }
    let Ok(then_effects) = try_parse(ts, crate::v2::clause::parse_effect_sentence) else {
        ts.restore(cp);
        return None;
    };
    if then_effects.is_empty() {
        ts.restore(cp);
        return None;
    }
    Some(StaticAbility::Gotcha {
        actor,
        event,
        phrase: phrase.to_string(),
        then_effects,
    })
}

fn parse_voice_restriction(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::VoiceRestriction> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["a", "voice", "other", "than"])
        && ts.eat_any_word(&["your", "their"])
        && ts.eat_phrase(&["normal", "voice"])
    {
        return Some(crate::v2::ir::VoiceRestriction::OtherThanNormal);
    }
    ts.restore(cp);
    None
}

fn parse_choose_keyword_and_write_below(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["choose", "a"])
        && eat_keyword_or_ability_word_phrase(ts)
        && ts.eat_phrase(&["and", "write", "it", "below"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn try_parse_deck_choice_row(
    ts: &mut TokenStream<'_>,
) -> Option<(char, Vec<crate::v2::ir::DeckChoiceOption>)> {
    let cp = ts.checkpoint();
    let mut row_slot: Option<char> = None;
    let mut options = Vec::new();
    while let Some(tag) = ts.peek_word() {
        let mut chars = tag.chars();
        let Some(slot_ch) = chars.next().filter(char::is_ascii_uppercase) else {
            break;
        };
        let rest_digits = chars.as_str();
        let Ok(index) = rest_digits.parse::<u8>() else {
            break;
        };
        if let Some(expected_slot) = row_slot {
            if expected_slot != slot_ch {
                ts.restore(cp);
                return None;
            }
        } else {
            row_slot = Some(slot_ch);
        }
        ts.next_word();
        let Some(quoted) = ts.next_quoted() else {
            ts.restore(cp);
            return None;
        };
        let Some(value) = parse_deck_choice_option_value(quoted, ts.vocab) else {
            ts.restore(cp);
            return None;
        };
        options.push(crate::v2::ir::DeckChoiceOption { index, value });
        if !matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Pipe)
        ) {
            break;
        }
        ts.next_tok();
    }
    let slot = row_slot?;
    if options.len() >= 2 && ts.is_eof() {
        Some((slot, options))
    } else {
        ts.restore(cp);
        None
    }
}

fn parse_deck_choice_option_value(
    quoted: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<crate::v2::ir::DeckChoiceOptionValue> {
    use crate::v2::ir::{DeckChoiceOptionValue, FilterPredicate, ObjectFilter, ValueExpr};
    let toks = crate::v2::lexer::tokenize(quoted).ok()?;
    let mut sub = TokenStream::new(quoted, &toks, vocab, crate::v2::ir::ParseStage::Static);

    // Spell predicate: `is a/an <flt>` (e.g. `is an Elemental`)
    {
        let cp = sub.checkpoint();
        if sub.eat_word("is")
            && let Ok(flt) = try_parse(&mut sub, parse_object_filter)
            && sub.is_eof()
        {
            return Some(DeckChoiceOptionValue::SpellMatchesFilter(Box::new(flt)));
        }
        sub.restore(cp);
    }

    // Spell predicate: `has a watermark or landscape orientation`
    {
        let cp = sub.checkpoint();
        if sub.eat_phrase(&["has", "a", "watermark", "or", "landscape", "orientation"])
            && sub.is_eof()
        {
            return Some(DeckChoiceOptionValue::SpellHasWatermarkOrLandscapeOrientation);
        }
        sub.restore(cp);
    }

    // Spell predicate: `targets <flt>` (e.g. `targets a creature you control`)
    {
        let cp = sub.checkpoint();
        if sub.eat_word("targets")
            && let Ok(target_flt) = try_parse(&mut sub, parse_object_filter)
            && sub.is_eof()
        {
            let mut spell_flt = ObjectFilter::default();
            spell_flt
                .predicates
                .push(FilterPredicate::TargetsSubject(Box::new(
                    SubjectRef::Group(Box::new(target_flt)),
                )));
            return Some(DeckChoiceOptionValue::SpellMatchesFilter(Box::new(
                spell_flt,
            )));
        }
        sub.restore(cp);
    }

    // Count expression: `artists among <flt>` (e.g. `artists among nonland, nontoken permanents you control`)
    {
        let cp = sub.checkpoint();
        if sub.eat_phrase(&["artists", "among"])
            && let Ok(flt) = try_parse(&mut sub, parse_object_filter)
            && sub.is_eof()
        {
            return Some(DeckChoiceOptionValue::Count(ValueExpr::DistinctArtists(
                Box::new(flt),
            )));
        }
        sub.restore(cp);
    }

    // General count expression via `the number of <quoted>` (e.g. `cards in your hand`, `card types among cards in your graveyard`)
    let synthetic = format!("the number of {quoted}");
    if let Ok(syn_toks) = crate::v2::lexer::tokenize(&synthetic) {
        let mut syn_ts = TokenStream::new(
            &synthetic,
            &syn_toks,
            vocab,
            crate::v2::ir::ParseStage::Static,
        );
        if let Ok(val) = try_parse(&mut syn_ts, crate::v2::value::parse_value_expr)
            && syn_ts.is_eof()
        {
            return Some(DeckChoiceOptionValue::Count(val));
        }
    }

    None
}

fn eat_after_first_chosen_word_header(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("after")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["say", "the", "chosen", "word"])
        && eat_for_the_first_time_each_turn(ts)
        && ts.eat_comma()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_for_the_first_time_each_turn(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["for", "the", "first", "time", "each", "turn"])
}

fn eat_bell_response_window(ts: &mut TokenStream<'_>) -> Option<u16> {
    let cp = ts.checkpoint();
    if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyOpponent))
        && ts.eat_phrase(&["may", "ring", "or", "imitate", "a", "bell", "within"])
        && let Some(secs) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
        && ts.eat_any_word(&["second", "seconds"])
        && ts.eat_period()
        && ts.eat_phrase(&["when", "no", "opponent", "does"])
        && ts.eat_comma()
    {
        return Some(secs);
    }
    ts.restore(cp);
    None
}

fn eat_sorry_counter_tail(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::ThatPlayer))
        && ts.eat_phrase(&["may", "say"])
        && let Some(word_raw) = ts.next_quoted()
    {
        let word = word_raw.trim_end_matches('.').to_string();
        if ts.eat_phrase(&["if", "they", "don't"])
            && ts.eat_comma()
            && matches!(
                try_parse(ts, parse_player_ref),
                Ok(PlayerRef::AnyOtherPlayer)
            )
            && ts.eat_phrase(&["may", "say"])
            && ts
                .next_quoted()
                .is_some_and(|w2| w2.trim_end_matches('.').eq_ignore_ascii_case(&word))
            && ts.eat_phrase(&["as", "the", "spell", "is", "being", "cast"])
            && ts.eat_period()
            && eat_when_another_says_counter(ts, &word)
        {
            return Some(word);
        }
    }
    ts.restore(cp);
    None
}

fn eat_when_another_says_counter(ts: &mut TokenStream<'_>, word: &str) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("when")
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::EachOtherPlayer)
        )
        && ts.eat_word("says")
        && ts
            .next_quoted()
            .is_some_and(|w3| w3.trim_end_matches('.').eq_ignore_ascii_case(word))
        && ts.eat_phrase(&["this", "way"])
        && ts.eat_comma()
        && ts.eat_phrase(&["counter", "the", "spell"])
    {
        return true;
    }
    ts.restore(cp);
    false
}
